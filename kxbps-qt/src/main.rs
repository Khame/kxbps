// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use cxx_qt_lib::{QQmlApplicationEngine, QQuickStyle, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use std::env;

fn main() {
    // `--help` and `--version` are answered before Qt starts: they must work over ssh and
    // without a display.
    let args: Vec<String> = std::env::args().collect();
    match kxbps_qt::cli::parse(&args) {
        kxbps_qt::cli::Cli::Help => {
            println!("{}", kxbps_qt::cli::usage());
            return;
        }
        kxbps_qt::cli::Cli::Version => {
            println!("{}", kxbps_qt::cli::version_line());
            return;
        }
        kxbps_qt::cli::Cli::Invalid(message) => {
            eprintln!("kxbps: {message}");
            eprintln!("Try 'kxbps --help' for more information.");
            std::process::exit(2);
        }
        kxbps_qt::cli::Cli::Run => {}
    }

    let state_dir = match kxbps_core::data_dir() {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("kxbps: cannot locate the state directory: {error}");
            std::process::exit(1);
        }
    };
    let base = kxbps_qt::instance::base(&state_dir);
    let base = base.to_string_lossy().into_owned();

    // `QApplication`, not `QGuiApplication`: `Qt.labs.platform`'s `SystemTrayIcon` is
    // backed by `QSystemTrayIcon` from Qt Widgets.
    let mut app = QApplication::new();

    let mut ownership = kxbps_qt::acquire_instance(&base);
    if ownership.0 == kxbps_qt::Ownership::HeldByParent {
        ownership = kxbps_qt::instance::wait_for_ownership(
            || kxbps_qt::acquire_instance(&base),
            kxbps_qt::instance::RESTART_WAIT,
            kxbps_qt::instance::RESTART_PAUSE,
        );
    }
    match ownership.0 {
        kxbps_qt::Ownership::Acquired => {}
        kxbps_qt::Ownership::Held | kxbps_qt::Ownership::HeldByParent => {
            let navigation = kxbps_qt::instance::navigation(&args);
            let request = kxbps_qt::instance::encode(&navigation);
            if let Err(message) = kxbps_qt::request_activation(&base, &request, 2000) {
                eprintln!("kxbps: another instance is running but did not answer: {message}");
            }
            return;
        }
        kxbps_qt::Ownership::Failed => {
            eprintln!("kxbps: cannot take the instance lock: {}", ownership.1);
            std::process::exit(1);
        }
    }

    // A rebuild that only ran `clippy` or `test` leaves the previous QML in the
    // binary; say it instead of letting the old layout look like the new one.
    if let Some(hint) = kxbps_qt::stale_qml_hint() {
        eprintln!("{hint}");
    }
    // Before the engine loads: Kirigami derives `gridUnit` from the font once,
    // and every row, icon and padding in the window follows it.
    kxbps_qt::set_compact_font();
    // Before the engine loads: the style decides how every button label is
    // painted, and the desktop style underlines the Alt mnemonic by default.
    kxbps_qt::set_plain_buttons();
    cxx_qt_lib::QGuiApplication::set_desktop_file_name(&QString::from("io.github.khame.kxbps"));
    if env::var("QT_QUICK_CONTROLS_STYLE").is_err() {
        QQuickStyle::set_style(&QString::from("org.kde.desktop"));
    }

    kxbps_qt::init();

    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        // Root context must carry KI18n's `KLocalizedContext` before the QML file
        // is compiled, or every `i18nd()` call is a `ReferenceError`.
        kxbps_qt::setup_i18n(engine.as_mut());
        // The activation object is `instanceBackend`.
        kxbps_qt::install_instance(engine.as_mut());
        // The tray is a StatusNotifierItem owned by C++; the window binds its
        // count and its two requests to the `trayBackend` context property.
        kxbps_qt::install_tray(engine.as_mut());
        kxbps_qt::install_fonts(engine.as_mut());
        engine.load(&QUrl::from("qrc:/qt/qml/org/kde/kxbps/qml/Main.qml"));
        kxbps_qt::start_instance();
        #[cfg(debug_assertions)]
        {
            kxbps_qt::test_quit_after_start();
            kxbps_qt::test_restart_after_start();
        }
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
