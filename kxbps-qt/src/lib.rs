// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! QML-faicng bridge for KXbps.

// Keeps the extras crate linked.
#[allow(unused_imports)]
use cxx_qt_lib_extras as _;

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

pub mod autostart;
pub mod cache_scan;
pub mod cli;
pub mod history_view;
pub mod installed_backend;
pub mod instance;
pub mod job_backend;
pub mod log_model;
pub mod mirror_backend;
pub mod mirror_model;
pub mod mirror_system;
pub mod model_roles;
pub mod network;
pub mod notification;
pub mod package_model;
pub mod plan_backend;
pub mod prefs_backend;
pub mod qml_stamp;
pub mod qt_headers;
pub mod query_backend;
pub mod queue_model;
pub mod repo_extras;
#[cfg(test)]
mod test_support;
pub mod xbps_bridge;
pub mod xbps_plan;
pub mod xbps_runner;
pub mod xbps_snapshot;

/// Version for About, CLI and manual.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Warns when embedded QML is stale.
pub fn stale_qml_hint() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let dir = std::path::Path::new(option_env!("KXBPS_QML_DIR")?);
    let expected: u64 = option_env!("KXBPS_QML_HASH")?.parse().ok()?;
    let (actual, files) = qml_stamp::qml_tree_hash(dir)?;
    if actual == expected {
        return None;
    }
    Some(format!(
        "kxbps: the QML on disk changed after this binary was built ({files} files); run `cargo build` to embed it again"
    ))
}

/// What About reports about this build.
pub mod about {
    /// Product name and Qt platform plugin.
    pub fn platform_label(pretty: &str, plugin: &str) -> String {
        if plugin.is_empty() {
            pretty.to_string()
        } else {
            format!("{pretty} ({plugin})")
        }
    }

    /// The About clipboard block.
    pub fn libraries_text(version: &str, kf: &str, qt: &str, platform: &str) -> String {
        format!("KXbps {version}\nKDE Frameworks {kf}\nQt {qt}\n{platform}")
    }
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "C++" {
        include!("cxx-qt-lib/qqmlengine.h");
        type QQmlEngine = cxx_qt_lib::QQmlEngine;

        // Iplemented in k18n_shim.cpp.
        include!("k18n_shim.h");

        #[cxx_name = "kxbps_setup_i18n"]
        fn setup_i18n(engine: Pin<&mut QQmlEngine>);

        /// Caps the font before QML stats.
        #[cxx_name = "kxbps_set_compact_font"]
        fn set_compact_font();

        // Desktop fixed font.
        include!("font_shim.h");

        #[cxx_name = "kxbps_install_fonts"]
        fn install_fonts(engine: Pin<&mut QQmlEngine>);

        /// Stops underlined button mnemonics.
        include!("style_shim.h");

        #[cxx_name = "kxbps_set_plain_buttons"]
        fn set_plain_buttons();

        // The tray icon, impleemented in `src/tray_shim.h`.
        include!("tray_shim.h");

        #[cxx_name = "kxbps_install_tray"]
        fn install_tray(engine: Pin<&mut QQmlEngine>);

        // One instance per user.
        include!("instance_shim.h");

        #[cxx_name = "kxbps_acquire_instance"]
        fn acquire_instance(base: &QString, test_hooks: bool, error: Pin<&mut QString>) -> i32;

        #[cxx_name = "kxbps_install_instance"]
        fn install_instance(engine: Pin<&mut QQmlEngine>);

        #[cxx_name = "kxbps_start_instance"]
        fn start_instance();

        #[cxx_name = "kxbps_request_activation"]
        fn request_activation(
            base: &QString,
            request: &QString,
            timeout_ms: i32,
            error: Pin<&mut QString>,
        ) -> i32;

        #[cxx_name = "kxbps_test_quit_after"]
        fn test_quit_after(delay_ms: i32);

        // Qt Widgets owns the native tray.
        include!("backend_shim.h");

        // About reports the linked libraries.
        include!("about_shim.h");

        #[cxx_name = "kxbps_qt_version"]
        fn system_qt_version() -> QString;

        #[cxx_name = "kxbps_kf_version"]
        fn system_kf_version() -> QString;

        #[cxx_name = "kxbps_platform_pretty"]
        fn system_platform_pretty() -> QString;

        #[cxx_name = "kxbps_platform_plugin"]
        fn system_platform_plugin() -> QString;

        // `org.freedesktop.Notifications.Notify`, sent from `backend_shim.cpp`.
        #[cxx_name = "kxbps_notify"]
        fn notify(
            summary: &QString,
            body: &QString,
            icon: &QString,
            action: &QString,
            owner: Pin<&mut QObject>,
        );

        // One ActionInvoked connection per process.
        #[cxx_name = "kxbps_notification_watch_actions"]
        fn notification_watch_actions(owner: Pin<&mut QObject>);

        // Dock badge via Qt's badge number.
        #[cxx_name = "kxbps_set_badge"]
        fn set_badge_on_dock(count: i64);
    }

    // `auto_cxx_name` gives QML camelCase.
    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(i32, update_count)]
        type AppBackend = super::AppBackendRust;

        #[qinvokable]
        fn version(self: &AppBackend) -> QString;

        /// Qt runtime, shown in About.
        #[qinvokable]
        fn qt_version(self: &AppBackend) -> QString;

        /// Frameworks verion, shown in About.
        #[qinvokable]
        fn kf_version(self: &AppBackend) -> QString;

        /// Product and platform, in About.
        #[qinvokable]
        fn platform_name(self: &AppBackend) -> QString;

        /// About's clipboard block.
        #[qinvokable]
        fn libraries_text(self: &AppBackend) -> QString;

        /// Forwards a translated announcement.
        #[qinvokable]
        fn notify(
            self: Pin<&mut AppBackend>,
            summary: &QString,
            body: &QString,
            icon: &QString,
            action: &QString,
        );

        /// Publishes the badge, clears at zero.
        #[qinvokable]
        fn set_badge(self: &AppBackend, count: i32);

        // The server's answer: id or none.
        #[qinvokable]
        #[cxx_name = "rememberNotificationId"]
        fn remember_notification_id(self: Pin<&mut AppBackend>, id: &QString);

        // The popup's default action.
        #[qinvokable]
        #[cxx_name = "onNotificationAction"]
        fn on_notification_action(self: Pin<&mut AppBackend>, id: u32, key: &QString);

        /// The update popup was clicked.
        #[qsignal]
        fn notification_activated(self: Pin<&mut AppBackend>);
    }
}

/// Rust side of [`qobject::AppBackend`].
pub struct AppBackendRust {
    update_count: i32,
    /// Server ids, newest last.
    notification_ids: Vec<u32>,
}

/// Enough ids for a tray session.
const REMEMBERED_NOTIFICATION_IDS: usize = 10;

/// The badge number, neever negative.
fn badge_value(count: i32) -> i64 {
    i64::from(count.max(0))
}

impl Default for AppBackendRust {
    /// Tray answer fixed for the run.
    fn default() -> Self {
        Self {
            update_count: 0,
            notification_ids: Vec::new(),
        }
    }
}

impl qobject::AppBackend {
    /// Version in About.
    fn version(&self) -> cxx_qt_lib::QString {
        cxx_qt_lib::QString::from(crate::VERSION)
    }

    /// Qt runtime in use.
    fn qt_version(&self) -> cxx_qt_lib::QString {
        qobject::system_qt_version()
    }

    /// Frameworks version compiled against.
    fn kf_version(&self) -> cxx_qt_lib::QString {
        qobject::system_kf_version()
    }

    /// Product and platform plugin.
    fn platform_name(&self) -> cxx_qt_lib::QString {
        let pretty = qobject::system_platform_pretty().to_string();
        let plugin = qobject::system_platform_plugin().to_string();
        cxx_qt_lib::QString::from(crate::about::platform_label(&pretty, &plugin))
    }

    /// Clipboard block, one library per line.
    fn libraries_text(&self) -> cxx_qt_lib::QString {
        let kf = qobject::system_kf_version().to_string();
        let qt = qobject::system_qt_version().to_string();
        let platform = self.platform_name().to_string();
        cxx_qt_lib::QString::from(crate::about::libraries_text(
            crate::VERSION,
            &kf,
            &qt,
            &platform,
        ))
    }

    /// Forwards one announcement.
    fn notify(
        self: Pin<&mut Self>,
        summary: &cxx_qt_lib::QString,
        body: &cxx_qt_lib::QString,
        icon: &cxx_qt_lib::QString,
        action: &cxx_qt_lib::QString,
    ) {
        // C++ borrows it, never stores it.
        let this = cxx_qt::casting::Upcast::<cxx_qt::QObject>::upcast_pin(self);
        qobject::notify(summary, body, icon, action, this);
    }

    /// Pbulishes the badge, or clears it.
    fn set_badge(&self, count: i32) {
        qobject::set_badge_on_dock(badge_value(count));
    }

    /// Keeps the id; none is dropped.
    fn remember_notification_id(mut self: Pin<&mut Self>, id: &cxx_qt_lib::QString) {
        let Some(id) = id.to_string().parse::<u32>().ok() else {
            return;
        };
        let data = self.as_mut().rust_mut().get_mut();
        if data.notification_ids.len() == REMEMBERED_NOTIFICATION_IDS {
            data.notification_ids.remove(0);
        }
        if !data.notification_ids.contains(&id) {
            data.notification_ids.push(id);
        }
    }

    /// Ours: id matches and default action.
    fn on_notification_action(mut self: Pin<&mut Self>, id: u32, key: &cxx_qt_lib::QString) {
        if key.to_string() != "default" {
            return;
        }
        let ours = {
            let data = self.as_mut().rust_mut().get_mut();
            match data.notification_ids.iter().position(|known| *known == id) {
                Some(at) => {
                    // A repeated click is ignored.
                    data.notification_ids.remove(at);
                    true
                }
                None => false,
            }
        };
        if ours {
            self.as_mut().notification_activated();
        }
    }
}

/// Registers the QML module.
pub fn init() {
    cxx_qt::init_qml_module!("org.kde.kxbps");
}

/// Makes `i18nd()` callable in QML.
pub fn setup_i18n(engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
    use cxx_qt::casting::Upcast;

    qobject::setup_i18n(Upcast::<cxx_qt_lib::QQmlEngine>::upcast_pin(engine));
}

/// Caps the font at 10 pt.
pub fn set_compact_font() {
    qobject::set_compact_font();
}

/// Installs the desktop fiexd font.
pub fn install_fonts(engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
    use cxx_qt::casting::Upcast;

    qobject::install_fonts(Upcast::<cxx_qt_lib::QQmlEngine>::upcast_pin(engine));
}

/// Stops underlined button mnemonics.
pub fn set_plain_buttons() {
    qobject::set_plain_buttons();
}

/// Installs the tray backend property.
pub fn install_tray(engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
    use cxx_qt::casting::Upcast;

    qobject::install_tray(Upcast::<cxx_qt_lib::QQmlEngine>::upcast_pin(engine));
}

/// Who owns the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ownership {
    /// This process owns it.
    Acquired,
    /// Another process owns it.
    Held,
    /// Proces nadrzędny ma klucz.
    HeldByParent,
    /// The lock is unsuable.
    Failed,
}

/// Test hooks stay compiled in; they act in debug builds and when
/// `KXBPS_TEST_HOOKS` is set, so the release check stage can run them.
fn hooks_enabled(debug: bool, flag: Option<&std::ffi::OsStr>) -> bool {
    debug || flag.is_some()
}

fn test_hooks() -> bool {
    hooks_enabled(
        cfg!(debug_assertions),
        std::env::var_os("KXBPS_TEST_HOOKS").as_deref(),
    )
}

#[cfg(test)]
#[path = "guards/hook_gate.rs"]
mod hook_gate;

/// Takes the one-instance lock.
pub fn acquire_instance(base: &str) -> (Ownership, String) {
    let mut error = QString::default();
    let ownership =
        match qobject::acquire_instance(&QString::from(base), test_hooks(), Pin::new(&mut error)) {
            0 => Ownership::Acquired,
            1 => Ownership::Held,
            3 => Ownership::HeldByParent,
            _ => Ownership::Failed,
        };
    (ownership, error.to_string())
}

/// Installs `instanceBackend`.
pub fn install_instance(engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
    use cxx_qt::casting::Upcast;

    qobject::install_instance(Upcast::<cxx_qt_lib::QQmlEngine>::upcast_pin(engine));
}

/// Starts the activation socket.
pub fn start_instance() {
    qobject::start_instance();
}

/// Asks the owner.
pub fn request_activation(base: &str, request: &str, timeout_ms: i32) -> Result<(), String> {
    let mut error = QString::default();
    match qobject::request_activation(
        &QString::from(base),
        &QString::from(request),
        timeout_ms,
        Pin::new(&mut error),
    ) {
        0 => Ok(()),
        _ => Err(error.to_string()),
    }
}

pub fn test_quit_after_start() {
    if !test_hooks() {
        return;
    }
    let Some(delay) = std::env::var("KXBPS_TEST_QUIT_AFTER_MS")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
    else {
        return;
    };
    qobject::test_quit_after(delay);
}

pub fn test_restart_after_start() {
    if !test_hooks() {
        return;
    }
    let Some(delay) = std::env::var("KXBPS_TEST_RESTART_AFTER_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
    else {
        return;
    };
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(delay));
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let _ = std::process::Command::new(exe)
            .env_remove("KXBPS_TEST_RESTART_AFTER_MS")
            .env_remove("KXBPS_TEST_QUIT_AFTER_MS")
            .env_remove("KXBPS_TEST_NAVIGATION")
            .env_remove("KXBPS_TEST_HOOKS")
            .spawn();
    });
}

/// The URI lives in four places.
#[cfg(test)]
#[path = "guards/uri_guard.rs"]
mod uri_guard;

/// A job changes the installed set.
#[cfg(test)]
#[path = "guards/settled_job_guard.rs"]
mod settled_job_guard;

/// The schedule must not reload the snapshot.
#[cfg(test)]
#[path = "guards/scheduled_check_guard.rs"]
mod scheduled_check_guard;

/// One operation at a time while applying.
#[cfg(test)]
#[path = "guards/plan_busy_guard.rs"]
mod plan_busy_guard;

/// The scheddule combo keeps its entries stable.
#[cfg(test)]
#[path = "guards/schedule_combo_guard.rs"]
mod schedule_combo_guard;

/// History detail scrolling and keyboard navigation.
#[cfg(test)]
#[path = "guards/history_navigation_guard.rs"]
mod history_navigation_guard;

/// Appearance choice, platform path and error report.
#[cfg(test)]
#[path = "guards/appearance_guard.rs"]
mod appearance_guard;

/// One catalogue snapshot for rows and probes.
#[cfg(test)]
#[path = "guards/mirror_catalog_snapshot_guard.rs"]
mod mirror_catalog_snapshot_guard;

/// Probe keys and write gate.
#[cfg(test)]
#[path = "guards/repo_probe_guard.rs"]
mod repo_probe_guard;

/// Slot-touching tests share one lock.
#[cfg(test)]
#[path = "guards/slot_isolation_guard.rs"]
mod slot_isolation_guard;

/// Badge shows the count; zero clears.
#[cfg(test)]
mod badge_value_tests {
    use super::badge_value;

    #[test]
    fn a_count_is_passed_through() {
        assert_eq!(badge_value(0), 0);
        assert_eq!(badge_value(1), 1);
        assert_eq!(badge_value(15), 15);
        assert_eq!(badge_value(i32::MAX), i64::from(i32::MAX));
    }

    #[test]
    fn a_negative_count_clears_the_badge_instead_of_drawing_it() {
        assert_eq!(badge_value(-1), 0);
        assert_eq!(badge_value(i32::MIN), 0);
    }
}

/// Two files repeat the version.
#[cfg(test)]
mod version_guard {
    use super::VERSION;

    #[test]
    fn the_manual_page_header_carries_the_version() {
        let man = include_str!("../../man/kxbps.1");
        assert!(
            man.contains(&format!("\"kxbps {VERSION}\"")),
            "man/kxbps.1 does not name kxbps {VERSION} in its .TH line"
        );
    }

    #[test]
    fn the_metainfo_lists_the_version() {
        let metainfo = include_str!("../../packaging/io.github.khame.kxbps.metainfo.xml");
        assert!(
            metainfo.contains(&format!("<release version=\"{VERSION}\"")),
            "the AppStream metadata has no release entry for {VERSION}"
        );
    }
}

/// Packaging guard.
#[cfg(test)]
mod packaging_guard {
    const INSTALL: &str = include_str!("../../packaging/install.sh");
    const POLICY: &str = include_str!("../../packaging/io.github.khame.kxbps.policy");

    fn policy_helpers() -> Vec<&'static str> {
        POLICY
            .lines()
            .filter_map(|line| {
                line.split_once(
                    "<annotate key=\"org.freedesktop.policykit.exec.path\">/usr/libexec/",
                )
                .and_then(|(_, rest)| rest.split_once("</annotate>"))
                .map(|(name, _)| name)
            })
            .collect()
    }

    fn installed_helpers() -> Vec<&'static str> {
        INSTALL
            .lines()
            .filter_map(|line| {
                line.split_once("\"$DESTDIR$LIBEXECDIR/")
                    .and_then(|(_, rest)| rest.split_once('"'))
                    .map(|(name, _)| name)
            })
            .collect()
    }

    #[test]
    fn every_policy_helper_is_installed() {
        let policy = policy_helpers();
        assert!(policy.contains(&"kxbps-transaction-apply"));
        let installed = installed_helpers();
        for helper in policy {
            assert!(
                installed.contains(&helper),
                "install.sh does not install {helper}"
            );
        }
    }

    #[test]
    fn the_installer_requires_the_transaction_helper() {
        assert!(
            INSTALL.contains("require_file \"$transaction_helper_bin\""),
            "install.sh does not require the transaction helper binary"
        );
    }

    #[test]
    fn release_verification_contract() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = root.join("packaging/void/test_verify_release.py");
        let output = std::process::Command::new("python3")
            .arg(script)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn the_testing_template_requires_the_transaction_helper() {
        use std::fs;
        use std::process::Command;

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = root.join("packaging/void/verify-release.py");
        let dir = std::env::temp_dir().join(format!("kxbps-verify-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let template = dir.join("template");
        let body = format!(
            "version={version}\nrevision=9\ndistfiles=\"kxbps-testing-${{version}}.tar.gz\"\nchecksum={checksum}\ndo_install() {{\n\tvinstall target/${{RUST_TARGET}}/release/kxbps-mirror-apply 755 usr/libexec\n\tvinstall target/${{RUST_TARGET}}/release/kxbps-repo-apply 755 usr/libexec\n\tvinstall target/${{RUST_TARGET}}/release/kxbps-transaction-apply 755 usr/libexec\n}}\n",
            version = env!("CARGO_PKG_VERSION"),
            checksum = "0".repeat(64),
        );
        fs::write(&template, &body).unwrap();

        let run = || {
            Command::new("python3")
                .arg(&script)
                .arg("--testing-template")
                .arg(&template)
                .output()
                .unwrap()
        };
        let complete = run();
        assert!(
            complete.status.success(),
            "{}",
            String::from_utf8_lossy(&complete.stderr)
        );

        let missing = body.replace(
            "\tvinstall target/${RUST_TARGET}/release/kxbps-transaction-apply 755 usr/libexec\n",
            "",
        );
        fs::write(&template, missing).unwrap();
        let incomplete = run();
        assert!(!incomplete.status.success());
        assert!(
            String::from_utf8_lossy(&incomplete.stderr).contains("kxbps-transaction-apply"),
            "{}",
            String::from_utf8_lossy(&incomplete.stderr)
        );

        fs::remove_dir_all(&dir).unwrap();
    }
}

/// Cascade removal wiring.
#[cfg(test)]
mod qml_cascade_guard {
    const BLOCKED: &str = include_str!("../qml/components/BlockedDialog.qml");
    const MAIN: &str = include_str!("../qml/Main.qml");

    #[test]
    fn the_dialog_emits_the_remove_inputs() {
        assert!(BLOCKED.contains("signal cascadeRequested(var names, bool recursive)"));
        assert!(!BLOCKED.contains("openRemoveNames"));
    }

    #[test]
    fn the_window_keeps_the_cascade_request_pending() {
        let rest = MAIN
            .split("onCascadeRequested:")
            .nth(1)
            .expect("Main.qml has no cascade handler");
        let end = rest
            .find("\n        }")
            .expect("the cascade handler never closes");
        let handler = &rest[..end];
        assert!(
            handler.contains("const request = installedBackend.openRemoveNames"),
            "the cascade handler must keep the backend request"
        );
        assert!(
            handler.contains("if (request !== 0)")
                && handler.contains("root.planPending = request"),
            "a refused cascade must not replace the pending request"
        );
        assert!(!handler.contains("planDialog.showPlan"));
    }
}

#[cfg(test)]
mod about_tests {
    use super::about::{libraries_text, platform_label};

    #[test]
    fn the_platform_label_puts_the_qt_plugin_in_brackets() {
        assert_eq!(platform_label("Void Linux", "xcb"), "Void Linux (xcb)");
        assert_eq!(
            platform_label("Void Linux", "wayland"),
            "Void Linux (wayland)"
        );
    }

    #[test]
    fn the_platform_label_drops_the_brackets_when_there_is_no_plugin() {
        assert_eq!(platform_label("Void Linux", ""), "Void Linux");
    }

    #[test]
    fn the_copied_block_puts_every_library_on_its_own_line() {
        assert_eq!(
            libraries_text("0.10.1", "6.30.0", "6.11.2", "Void Linux (xcb)"),
            "KXbps 0.10.1\nKDE Frameworks 6.30.0\nQt 6.11.2\nVoid Linux (xcb)"
        );
    }
}

#[cfg(test)]
mod about_runtime_tests {
    //! Two values from the linked libraries.

    #[test]
    fn the_qt_version_comes_from_the_runtime() {
        let version = super::qobject::system_qt_version().to_string();
        let major = version
            .split('.')
            .next()
            .and_then(|part| part.parse::<u32>().ok());
        assert!(
            major.is_some_and(|major| major >= 6),
            "unexpected Qt version: {version:?}"
        );
    }

    #[test]
    fn the_frameworks_version_comes_from_the_build() {
        let version = super::qobject::system_kf_version().to_string();
        let parts: Vec<&str> = version.split('.').collect();
        assert!(
            parts.len() >= 2 && parts[0].parse::<u32>().is_ok() && parts[1].parse::<u32>().is_ok(),
            "unexpected KDE Frameworks version: {version:?}"
        );
    }
}

/// One table for keys and help.
#[cfg(test)]
mod shortcut_guard {
    const MAIN: &str = include_str!("../qml/Main.qml");
    const HELP: &str = include_str!("../qml/views/HelpView.qml");

    /// One entry per row, joined.
    fn rows(source: &str) -> Vec<String> {
        let mut rows = Vec::new();
        let mut current: Option<String> = None;
        for line in source.lines() {
            let trimmed = line.trim();
            match current.as_mut() {
                None => {
                    if trimmed.starts_with("{ keys:") {
                        current = Some(trimmed.to_string());
                    }
                }
                Some(row) => {
                    row.push(' ');
                    row.push_str(trimmed);
                    if trimmed.trim_end_matches(',').ends_with('}') {
                        rows.push(current.take().unwrap());
                    }
                }
            }
        }
        rows
    }

    /// The key a row binds.
    fn key_of(row: &str) -> String {
        row.trim_start_matches("{ keys:")
            .split(',')
            .next()
            .unwrap()
            .trim()
            .to_string()
    }

    #[test]
    fn the_table_keeps_its_rows() {
        let rows = rows(MAIN);
        assert!(
            rows.len() >= 10,
            "the shortcut table lost entries: {rows:#?}"
        );
    }

    #[test]
    fn no_two_rows_share_a_key() {
        let mut keys: Vec<String> = rows(MAIN).iter().map(|row| key_of(row)).collect();
        let before = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(before, keys.len(), "two actions share one key: {keys:#?}");
    }

    #[test]
    fn every_description_goes_through_the_catalogs() {
        for row in rows(MAIN) {
            assert!(
                row.contains("i18nd(\"kxbps\","),
                "a shortcut description bypasses the catalogs: {row}"
            );
        }
    }

    #[test]
    fn the_cheat_sheet_renders_the_window_table() {
        assert!(
            HELP.contains("shortcutTable"),
            "the help page stopped reading the window's table"
        );
        assert!(
            HELP.contains("i18nd(\"kxbps\", \"Keyboard shortcuts\")"),
            "the cheat sheet lost its heading"
        );
    }

    // Keys that change state yield.
    fn is_state_changing(key: &str) -> bool {
        matches!(
            key,
            "StandardKey.Refresh" | "Ctrl+Return" | "StandardKey.Quit"
        )
    }

    #[test]
    fn state_changing_keys_are_blocked_while_a_job_runs() {
        for row in rows(MAIN) {
            let key = key_of(&row);
            if is_state_changing(&key) {
                assert!(
                    row.contains("busy: true"),
                    "the key {key} starts a change the job must guard: {row}"
                );
            }
        }
    }

    #[test]
    fn the_window_delegates_learn_the_job_state() {
        let enabled = MAIN
            .lines()
            .find(|line| line.contains("modelData.busy === true"))
            .expect("the window's `enabled` lost its busy guard");
        assert!(
            enabled.contains("operationRunning"),
            "the delegate reads the busy state without the job state: {enabled}"
        );
    }

    #[test]
    fn no_row_binds_a_bare_character_key() {
        for row in rows(MAIN) {
            let key = key_of(&row);
            assert!(
                key.chars().count() > 1,
                "a bare character binds a single key: {key}"
            );
        }
    }

    #[test]
    fn the_delete_key_guards_the_queue() {
        let view = include_str!("../qml/views/PackagesView.qml");
        assert!(
            view.contains("if (view.job !== null && !view.job.done) {"),
            "the delete key lost its job guard"
        );
    }
}

#[cfg(test)]
mod button_guard {
    use std::path::{Path, PathBuf};

    fn qml_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("qml")
    }

    #[test]
    fn no_button_outside_the_shared_component() {
        let root = qml_root();
        let files = crate::qml_stamp::qml_files(&root).expect("the QML tree is readable");
        for file in files {
            let name = file.display().to_string();
            let text = std::fs::read_to_string(root.join(&file)).expect("read a QML file");
            assert!(
                !text.contains("DenseButton"),
                "{name} still names DenseButton"
            );
            assert!(
                !text.contains("PaneButton"),
                "{name} still names PaneButton"
            );
            assert!(
                !text.contains("standardButtons"),
                "{name} still uses standardButtons"
            );
            assert!(
                !text.contains("customFooterActions"),
                "{name} still uses customFooterActions"
            );
            assert!(
                !text.contains("footerLeadingComponent"),
                "{name} still uses footerLeadingComponent"
            );
            if name != "components/ActionButton.qml" {
                assert!(
                    !text.contains("QQC2.Button"),
                    "{name} builds a raw QQC2.Button"
                );
                assert!(
                    !text.contains("QQC2.ToolButton"),
                    "{name} builds a raw QQC2.ToolButton"
                );
            }
        }
    }

    #[test]
    fn every_dialog_uses_the_shared_footer() {
        let root = qml_root();
        for name in [
            "components/AboutDialog.qml",
            "components/BlockedDialog.qml",
            "components/PackageFilesDialog.qml",
            "components/PlanDialog.qml",
            "components/RestartDialog.qml",
            "components/CacheSection.qml",
            "views/RepositoriesView.qml",
        ] {
            let text = std::fs::read_to_string(root.join(name)).expect("read a dialog");
            assert!(
                text.contains("footer: DialogFooter"),
                "{name} does not use the shared DialogFooter"
            );
        }
    }

    #[test]
    fn the_shared_component_keeps_the_style_contract() {
        let path = qml_root().join("components/ActionButton.qml");
        let text = std::fs::read_to_string(path).expect("ActionButton.qml");
        assert!(
            text.contains("Kirigami.Theme.colorSet"),
            "the button lost the Button colour set"
        );
        assert!(
            !text.contains("background:"),
            "the button paints its own background"
        );
        assert!(
            text.contains("Kirigami.Theme.defaultFont"),
            "the button lost the body font"
        );
        assert!(text.contains("flat: false"), "the button must stay framed");
        assert!(
            !text.contains("ActionButton.Toolbar"),
            "the flat toolbar variant came back"
        );
    }
}

/// The log drawer opens on failures.
#[cfg(test)]
mod log_drawer_guard {
    const DRAWER: &str = include_str!("../qml/components/LogDrawer.qml");
    const VIEW: &str = include_str!("../qml/components/LogView.qml");
    const MAIN: &str = include_str!("../qml/Main.qml");
    const SETTINGS: &str = include_str!("../qml/views/SettingsView.qml");

    #[test]
    fn the_log_is_selectable_text() {
        assert!(VIEW.contains("QQC2.TextArea.flickable: QQC2.TextArea"));
        assert!(VIEW.contains("readOnly: true"));
        assert!(VIEW.contains("selectByMouse: true"));
        assert!(VIEW.contains("persistentSelection: true"));
        assert!(VIEW.contains("font.family: fixedFontFamily"));
        assert!(VIEW.contains("font.pointSize: Kirigami.Theme.defaultFont.pointSize"));
        assert!(!VIEW.contains("pointSize + 1"), "the log is body-sized");
        assert!(DRAWER.contains("LogView {"), "the drawer uses one body");
        assert!(!VIEW.contains("ListView"));
        assert!(!VIEW.contains("delegate:"));
    }

    #[test]
    fn incoming_lines_keep_selection_and_scroll() {
        assert!(VIEW.contains("selectionStart"));
        assert!(VIEW.contains("selectionEnd"));
        assert!(VIEW.contains("logArea.select(Math.min(start, all.length)"));
        assert!(VIEW.contains("if (following)"));
        assert!(VIEW.contains("contentY = y"));
        assert!(VIEW.contains("Qt.callLater(function()"));
        assert!(VIEW.contains("joinedText(view.timestamps)"));
    }

    #[test]
    fn failures_reach_the_log_once() {
        assert!(MAIN.contains("function logFailure"));
        assert!(MAIN.contains("checkLog.appendFailure(details)"));
        assert!(MAIN.contains("function onCheckErrorKeyChanged"));
        assert!(MAIN.contains("root.logFailure(root.checkText())"));
        assert!(MAIN.contains("root.logFailure(xbpsErrors.readText("));
        assert!(
            !MAIN.contains("logOwnSentence"),
            "one entry point writes a failure"
        );
    }

    #[test]
    fn a_refusal_stays_beside_its_control() {
        assert!(MAIN.contains("function showRefusal"));
        assert!(MAIN.contains("root.stripMessage = text"));
        assert!(
            !MAIN.contains("showStripMessage"),
            "a refusal is not a log entry"
        );
        assert!(MAIN.contains("function onLocalErrorChanged"));
        assert!(MAIN.contains("root.stripMessage = root.localErrorText()"));
    }

    #[test]
    fn a_failed_job_logs_its_sentence_once() {
        assert!(MAIN.contains("function logJobError"));
        assert!(MAIN.contains("if (job === null || !job.done || !job.failed)"));
        assert!(MAIN.contains("root.logFailure(root.jobLabel)"));
        assert!(MAIN.contains("target: root.job"));
        assert!(MAIN.contains("function onDoneChanged()"));
        assert!(MAIN.contains("root.logJobError()"));
    }

    #[test]
    fn a_failure_opens_on_its_own_line() {
        assert!(DRAWER.contains("function onFailureRevisionChanged()"));
        assert!(DRAWER.contains("drawer.expandToLatest()"));
        assert!(DRAWER.contains("logView.showLatest()"));
        assert!(VIEW.contains("function showLatest()"));
        let sync = VIEW
            .split("function syncText()")
            .nth(1)
            .expect("the body has no syncText");
        let body = &sync[..sync
            .find("Component.onCompleted")
            .expect("syncText never ends")];
        assert!(!body.contains("expand()"), "a line must not reopen it");
    }

    #[test]
    fn the_log_timestamps_switch_is_wired() {
        assert!(VIEW.contains("property bool timestamps: false"));
        assert!(VIEW.contains("joinedText(view.timestamps)"));
        assert!(DRAWER.contains("timestamps: drawer.timestamps"));
        assert!(MAIN.contains("timestamps: prefsBackend.logTimestamps"));
        assert!(SETTINGS.contains("Show timestamps in the log"));
        assert!(SETTINGS.contains("prefsBackend.logTimestamps = checked"));
    }

    #[test]
    fn a_selection_keeps_following() {
        assert!(VIEW.contains("property bool following: true"));
        assert!(VIEW.contains("property bool scrollQueued: false"));
        assert!(VIEW.contains("function followLater()"));
        assert!(VIEW.contains("const hasSelection = end > start"));
        assert!(!VIEW.contains("atBottom && !hasSelection"));
        assert!(VIEW.contains("onDraggingChanged: if (dragging) cancelFollow()"));
        assert!(VIEW.contains("onPressedChanged: if (pressed) view.cancelFollow()"));
    }
}

/// Content text uses the desktop font size.
#[cfg(test)]
mod font_guard {
    use std::path::{Path, PathBuf};

    fn qml_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("qml")
    }

    #[test]
    fn no_qml_file_hardcodes_monospace() {
        let root = qml_root();
        let files = crate::qml_stamp::qml_files(&root).expect("the QML tree is readable");
        for file in files {
            let text = std::fs::read_to_string(root.join(&file)).expect("read a QML file");
            assert!(
                !text.contains("\"monospace\""),
                "{} names the generic family",
                file.display()
            );
        }
    }

    #[test]
    fn fixed_width_content_reads_the_desktop_fixed_font() {
        let root = qml_root();
        for name in [
            "components/LogView.qml",
            "components/PackageFilesDialog.qml",
            "views/HelpView.qml",
            "views/HistoryView.qml",
        ] {
            let text = std::fs::read_to_string(root.join(name)).expect("read a fixed-width view");
            assert!(
                text.contains("font.family: fixedFontFamily"),
                "{name} does not read the desktop fixed font"
            );
        }
    }
}
