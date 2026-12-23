// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// The same hash the binary checks.
include!("src/qml_stamp.rs");
// KF6 header path, shared with the tests.
include!("src/qt_headers.rs");

/// Everry QML file the module carries.
const QML_FILES: &[&str] = &[
    "qml/Main.qml",
    "qml/views/PackagesView.qml",
    "qml/views/MirrorsView.qml",
    "qml/views/SettingsView.qml",
    "qml/views/HelpView.qml",
    "qml/views/RepositoriesView.qml",
    "qml/views/HistoryView.qml",
    "qml/components/AboutActionRow.qml",
    "qml/components/KxbpsIcon.qml",
    "qml/components/NavItem.qml",
    "qml/components/NavSidebar.qml",
    "qml/components/MainToolBar.qml",
    "qml/components/ColumnGrip.qml",
    "qml/components/PackagesList.qml",
    "qml/components/PackagesFooter.qml",
    "qml/components/PackageDelegate.qml",
    "qml/components/QueueDelegate.qml",
    "qml/components/MirrorDelegate.qml",
    "qml/components/ActionButton.qml",
    "qml/components/DialogFooter.qml",
    "qml/components/DetailsPane.qml",
    "qml/components/PackageFilesDialog.qml",
    "qml/components/StatusStrip.qml",
    "qml/components/StatusStripHost.qml",
    "qml/components/LogDrawer.qml",
    "qml/components/LogDrawerHost.qml",
    "qml/components/LogView.qml",
    "qml/components/CacheSection.qml",
    "qml/components/PlanDialog.qml",
    "qml/components/BlockedDialog.qml",
    "qml/components/BlockedDialogHost.qml",
    "qml/components/AboutDialog.qml",
    "qml/components/AboutDialogHost.qml",
    "qml/components/RestartDialog.qml",
    "qml/components/RestartDialogHost.qml",
    // The optional notification module import.
    "qml/components/Notifier.qml",
    // Sharred failure sentence for xbps reads.
    "qml/components/XbpsErrors.qml",
];

/// Qt's header directory for this build.
fn qt_headers() -> Option<std::path::PathBuf> {
    let qmake = std::env::var("QMAKE").unwrap_or_else(|_| "/usr/lib/qt6/bin/qmake6".to_owned());
    let output = std::process::Command::new(qmake)
        .args(["-query", "QT_INSTALL_HEADERS"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let path = String::from_utf8(output.stdout).ok()?;
    Some(std::path::PathBuf::from(path.trim()))
}

fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set");
    let qml_dir = std::path::Path::new(&manifest_dir).join("qml");

    let listed: Vec<std::path::PathBuf> = QML_FILES.iter().map(std::path::PathBuf::from).collect();
    let unlisted: Vec<String> = qml_files(&qml_dir)
        .unwrap_or_default()
        .into_iter()
        .map(|file| std::path::Path::new("qml").join(file))
        .filter(|file| !listed.contains(file))
        .map(|file| file.display().to_string())
        .collect();
    if !unlisted.is_empty() {
        panic!("QML files missing from build.rs: {}", unlisted.join(", "));
    }

    // Clippy reruns this script without relinking.
    if let Some((hash, _)) = qml_tree_hash(&qml_dir) {
        println!("cargo:rustc-env=KXBPS_QML_DIR={}", qml_dir.display());
        println!("cargo:rustc-env=KXBPS_QML_HASH={hash}");
    }

    // A replaced icon triggers a rebuild.
    println!("cargo:rerun-if-changed=../packaging/icons/app/kxbps.svg");
    println!("cargo:rerun-if-changed=../packaging/icons/app/kxbps-updates.svg");
    println!("cargo:rerun-if-changed=../packaging/icons/actions");
    // QML edits must reach the binary.
    println!("cargo:rerun-if-changed=qml");
    println!("cargo:rerun-if-changed=build.rs");

    // Makes `i18nd()` work in QML.
    let builder = cxx_qt_build::CxxQtBuilder::new_qml_module(
        cxx_qt_build::QmlModule::new("org.kde.kxbps").qml_files(QML_FILES),
    )
    .qt_module("Network")
    // Notifications go straight to D-Bus.
    .qt_module("DBus")
    // The tray menu lies over D-Bus.
    .qt_module("Widgets")
    // The icon comes from `packaging/`.
    .qrc("resources.qrc")
    // Bidge files stay flat in `src/`.
    .files([
        "src/lib.rs",
        "src/package_model.rs",
        "src/query_backend.rs",
        "src/installed_backend.rs",
        "src/plan_backend.rs",
        "src/prefs_backend.rs",
        "src/job_backend.rs",
        "src/queue_model.rs",
        "src/log_model.rs",
        "src/mirror_model.rs",
        "src/mirror_backend.rs",
        "src/xbps_bridge.rs",
        "src/network.rs",
    ])
    // `QFile` access to the protected `QAbstractItemModel` members.
    .cpp_file("src/k18n_shim.cpp")
    // Versions and platform name for About.
    .cpp_file("src/about_shim.cpp")
    // Desktop fixed font.
    .cpp_file("src/font_shim.cpp")
    // No underlines on button mnemonics.
    .cpp_file("src/style_shim.cpp")
    .cpp_file("src/appearance_shim.cpp")
    .cpp_file("src/model_shim.cpp")
    // The mirror model and network transport.
    .cpp_file("src/mirror_shim.cpp")
    // Child factories and QObject forwarders.
    .cpp_file("src/backend_shim.cpp")
    // The read-only xbps runner.
    .cpp_file("src/xbps_shim.cpp")
    // No QNetworkInformation binding in cxx-qt-lib.
    .cpp_file("src/network_shim.cpp")
    // The notification click slot, C++ side.
    .cpp_file("src/notification_watcher.h")
    // The tray over D-Bus, no popup.
    .cpp_file("src/tray_item.h")
    .cpp_file("src/tray_shim.cpp")
    // One lock and socket.
    .cpp_file("src/instance_item.h")
    .cpp_file("src/instance_shim.cpp");

    // Include paths go through `cc::Build`.
    let src_dir = format!("{manifest_dir}/src");
    let qt_include = qt_headers().unwrap_or_else(|| std::path::PathBuf::from("/usr/include/qt6"));
    let kf6_root = include_root(&qt_include);
    let builder = unsafe {
        builder.cc_builder(move |cc| {
            cc.include(kf6_root.join("KF6/KI18n"));
            // KF6 6.32: `KLocalizedQmlContext` lives in KI18nQml.
            cc.include(kf6_root.join("KF6/KI18nQml"));
            cc.include(kf6_root.join("KF6/KStatusNotifierItem"));
            // Add Qt's integration include ourselves.
            cc.include(qt_include.join("QtQmlIntegration"));
            cc.include(&src_dir);
        })
    };

    builder.build();

    // Not in the Qt module list.
    println!("cargo:rustc-link-lib=KF6I18nQml");
    println!("cargo:rustc-link-lib=KF6I18n");
    println!("cargo:rustc-link-lib=KF6StatusNotifierItem");

    // The bniary needs this link too.
    println!("cargo:rustc-link-arg=-lkxbps-qt-cxxqt-generated");
}
