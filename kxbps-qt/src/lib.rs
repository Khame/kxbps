// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! QML-facing bridge for KXbps.

// Keep the Quick Controls extras crate in the link graph: its initializer archive is
// only pulled in by the linker when some Rust code references the crate.
#[allow(unused_imports)]
use cxx_qt_lib_extras as _;

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

pub mod autostart;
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

/// The version every surface shows: the About dialog, `--version`, and the header of the
/// manual page.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A one-line warning when this binary embeds QML older than the tree.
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

/// The text the About page reports about this build.
pub mod about {
    /// `"Void Linux (xcb)"` — the product name and the Qt platform plugin.
    pub fn platform_label(pretty: &str, plugin: &str) -> String {
        if plugin.is_empty() {
            pretty.to_string()
        } else {
            format!("{pretty} ({plugin})")
        }
    }

    /// The block "Copy to clipboard" puts on the clipboard: one library per
    /// line, version after the name, the platform last.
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

        // Implemented in `src/k18n_shim.cpp`; `Pin<&mut T>` is passed as `T&`.
        include!("k18n_shim.h");

        #[cxx_name = "kxbps_setup_i18n"]
        fn setup_i18n(engine: Pin<&mut QQmlEngine>);

        /// Implemented in `src/k18n_shim.cpp`; caps the application font at
        /// 10 pt before the QML engine starts.
        #[cxx_name = "kxbps_set_compact_font"]
        fn set_compact_font();

        // Desktop fixed font.
        include!("font_shim.h");

        #[cxx_name = "kxbps_install_fonts"]
        fn install_fonts(engine: Pin<&mut QQmlEngine>);

        /// Implemented in `src/style_shim.cpp`; stops the desktop style from
        /// underlining button mnemonics.
        include!("style_shim.h");

        #[cxx_name = "kxbps_set_plain_buttons"]
        fn set_plain_buttons();

        // The tray icon, implemented in `src/tray_shim.h`.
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

        // Implemented in `src/backend_shim.cpp`; Qt Widgets owns the native
        // tray, so QML asks before it creates a `SystemTrayIcon`.
        include!("backend_shim.h");

        // Implemented in `src/about_shim.cpp`; the About page reports the
        // libraries this build actually links against, not a copied string.
        include!("about_shim.h");

        #[cxx_name = "kxbps_qt_version"]
        fn system_qt_version() -> QString;

        #[cxx_name = "kxbps_kf_version"]
        fn system_kf_version() -> QString;

        #[cxx_name = "kxbps_platform_pretty"]
        fn system_platform_pretty() -> QString;

        #[cxx_name = "kxbps_platform_plugin"]
        fn system_platform_plugin() -> QString;

        #[cxx_name = "kxbps_tray_available"]
        fn tray_available() -> bool;

        // `org.freedesktop.Notifications.Notify`, sent from `backend_shim.cpp`.
        #[cxx_name = "kxbps_notify"]
        fn notify(
            summary: &QString,
            body: &QString,
            icon: &QString,
            action: &QString,
            owner: Pin<&mut QObject>,
        );

        // Connects this object to the notification server's `ActionInvoked` signal once per
        // process; the signal calls `onNotificationAction`.
        #[cxx_name = "kxbps_notification_watch_actions"]
        fn notification_watch_actions(owner: Pin<&mut QObject>);

        // The dock badge, through stock Qt: `QGuiApplication::setBadgeNumber` publishes the
        // Unity `LauncherEntry.Update` signal that Plasma's task manager draws as a number
        #[cxx_name = "kxbps_set_badge"]
        fn set_badge_on_dock(count: i64);
    }

    // `auto_cxx_name` turns `update_count` into the QML-facing `updateCount`;
    // without it CXX-Qt exposes the raw snake_case name to QML.
    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(i32, update_count)]
        /// Whether this session has a tray host; constant for the run.
        #[qproperty(bool, tray_available, READ, CONSTANT)]
        type AppBackend = super::AppBackendRust;

        #[qinvokable]
        fn version(self: &AppBackend) -> QString;

        /// The Qt runtime the window is using, shown in About.
        #[qinvokable]
        fn qt_version(self: &AppBackend) -> QString;

        /// The KDE Frameworks version KXbps was built against, shown in About.
        #[qinvokable]
        fn kf_version(self: &AppBackend) -> QString;

        /// The product name and the Qt platform plugin, shown in About.
        #[qinvokable]
        fn platform_name(self: &AppBackend) -> QString;

        /// The "Copy to clipboard" block of the About page.
        #[qinvokable]
        fn libraries_text(self: &AppBackend) -> QString;

        /// Announces a set of available updates. The strings arrive already
        /// translated; this only forwards them to the session bus.
        #[qinvokable]
        fn notify(
            self: Pin<&mut AppBackend>,
            summary: &QString,
            body: &QString,
            icon: &QString,
            action: &QString,
        );

        /// Publishes the update count as the dock badge, or clears it when the
        /// count is zero. Called from QML whenever `updatesCount` moves.
        #[qinvokable]
        fn set_badge(self: &AppBackend, count: i32);

        // Called by `backend_shim.cpp`: the notification server answered a popup with its
        // id, or with `none` when the call failed.
        #[qinvokable]
        #[cxx_name = "rememberNotificationId"]
        fn remember_notification_id(self: Pin<&mut AppBackend>, id: &QString);

        // A D-Bus slot, called when the user clicks the popup's default action.
        #[qinvokable]
        #[cxx_name = "onNotificationAction"]
        fn on_notification_action(self: Pin<&mut AppBackend>, id: u32, key: &QString);

        /// The user clicked the update popup: the window should come back.
        #[qsignal]
        fn notification_activated(self: Pin<&mut AppBackend>);
    }
}

/// Rust side of [`qobject::AppBackend`].
pub struct AppBackendRust {
    update_count: i32,
    tray_available: bool,
    /// Ids the notification server handed out for this process's popups, newest last.
    notification_ids: Vec<u32>,
}

/// How many notification ids are remembered: enough for the popups a tray session produces
/// before the user acts.
const REMEMBERED_NOTIFICATION_IDS: usize = 10;

/// The number the dock badge shows: the update count, never negative.
fn badge_value(count: i32) -> i64 {
    i64::from(count.max(0))
}

impl Default for AppBackendRust {
    /// The tray answer is fixed for the run, so it is read once, when QML
    /// instantiates the backend (the application already exists by then).
    fn default() -> Self {
        Self {
            update_count: 0,
            tray_available: qobject::tray_available(),
            notification_ids: Vec::new(),
        }
    }
}

impl qobject::AppBackend {
    /// Application version shown in the About dialog.
    fn version(&self) -> cxx_qt_lib::QString {
        cxx_qt_lib::QString::from(crate::VERSION)
    }

    /// The Qt runtime the window is using.
    fn qt_version(&self) -> cxx_qt_lib::QString {
        qobject::system_qt_version()
    }

    /// The KDE Frameworks version this build was compiled against.
    fn kf_version(&self) -> cxx_qt_lib::QString {
        qobject::system_kf_version()
    }

    /// The product name and the Qt platform plugin.
    fn platform_name(&self) -> cxx_qt_lib::QString {
        let pretty = qobject::system_platform_pretty().to_string();
        let plugin = qobject::system_platform_plugin().to_string();
        cxx_qt_lib::QString::from(crate::about::platform_label(&pretty, &plugin))
    }

    /// The "Copy to clipboard" block: one library per line.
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

    /// Forwards one announcement to the desktop's notification service.
    fn notify(
        self: Pin<&mut Self>,
        summary: &cxx_qt_lib::QString,
        body: &cxx_qt_lib::QString,
        icon: &cxx_qt_lib::QString,
        action: &cxx_qt_lib::QString,
    ) {
        // The C++ side needs the generated `QObject` itself, and it never stores the
        // pointer: the async reply writes the id back through `rememberNotificationId`.
        let this = cxx_qt::casting::Upcast::<cxx_qt::QObject>::upcast_pin(self);
        qobject::notify(summary, body, icon, action, this);
    }

    /// Publishes the update count as the dock badge, or clears it.
    fn set_badge(&self, count: i32) {
        qobject::set_badge_on_dock(badge_value(count));
    }

    /// Keeps the id the notification server answered with; `none` is a failed
    /// call and is dropped.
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

    /// A click on some popup: ours when the id matches one this process sent
    /// and the action is `default`.
    fn on_notification_action(mut self: Pin<&mut Self>, id: u32, key: &cxx_qt_lib::QString) {
        if key.to_string() != "default" {
            return;
        }
        let ours = {
            let data = self.as_mut().rust_mut().get_mut();
            match data.notification_ids.iter().position(|known| *known == id) {
                Some(at) => {
                    // One click per popup: a repeated action is ignored.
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

/// Registers the `org.kde.kxbps` QML module (types and QML resources).
pub fn init() {
    cxx_qt::init_qml_module!("org.kde.kxbps");
}

/// Installs the KI18n `KLocalizedContext` on the engine's root context so QML can call
/// `i18nd()` / `i18n()`.
pub fn setup_i18n(engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
    use cxx_qt::casting::Upcast;

    qobject::setup_i18n(Upcast::<cxx_qt_lib::QQmlEngine>::upcast_pin(engine));
}

/// Caps the application font at 10 pt.
pub fn set_compact_font() {
    qobject::set_compact_font();
}

/// Installs the desktop fixed font.
pub fn install_fonts(engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
    use cxx_qt::casting::Upcast;

    qobject::install_fonts(Upcast::<cxx_qt_lib::QQmlEngine>::upcast_pin(engine));
}

/// Stops the desktop style from underlining the keyboard mnemonic in a button label.
pub fn set_plain_buttons() {
    qobject::set_plain_buttons();
}

/// Creates the tray icon and installs it as the `trayBackend` context property.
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
    /// The lock is unusable.
    Failed,
}

/// Takes the one-instance lock.
pub fn acquire_instance(base: &str) -> (Ownership, String) {
    let mut error = QString::default();
    let ownership = match qobject::acquire_instance(
        &QString::from(base),
        cfg!(debug_assertions),
        Pin::new(&mut error),
    ) {
        0 => Ownership::Acquired,
        1 => Ownership::Held,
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

/// Test builds only.
#[cfg(debug_assertions)]
pub fn test_quit_after_start() {
    let Some(delay) = std::env::var("KXBPS_TEST_QUIT_AFTER_MS")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
    else {
        return;
    };
    qobject::test_quit_after(delay);
}

/// The module URI is spelled out in four independent literals that no compiler check
/// connects: `build.rs` (`QmlModule::new`), this file (`init_qml_module!`).
#[cfg(test)]
mod uri_guard {
    /// The double-quoted literal that follows `marker` in `source`.
    fn quoted_after(source: &str, marker: &str) -> String {
        let start = source
            .find(marker)
            .unwrap_or_else(|| panic!("`{marker}` not found"))
            + marker.len();
        let end = start
            + source[start..]
                .find('"')
                .unwrap_or_else(|| panic!("unterminated literal after `{marker}`"));
        source[start..end].to_string()
    }

    #[test]
    fn module_uri_is_the_same_in_every_literal() {
        let build_rs = include_str!("../build.rs");
        let lib_rs = include_str!("lib.rs");
        let main_rs = include_str!("main.rs");
        let main_qml = include_str!("../qml/Main.qml");

        let declared = quoted_after(build_rs, "QmlModule::new(\"");
        let registered = quoted_after(lib_rs, "init_qml_module!(\"");
        assert_eq!(declared, "org.kde.kxbps");
        assert_eq!(
            registered, declared,
            "the URI `init()` registers differs from the one `build.rs` declares"
        );

        // `cxx-qt-build` serves the module's resources below the URI with dots
        // turned into separators.
        let uri_path = declared.replace('.', "/");
        assert_eq!(
            quoted_after(main_rs, "QUrl::from(\""),
            format!("qrc:/qt/qml/{uri_path}/qml/Main.qml"),
            "the URL `main.rs` loads is not inside the registered module"
        );

        let import = main_qml
            .lines()
            .find(|line| line.trim_start().starts_with(&format!("import {declared}")))
            .unwrap_or_else(|| panic!("Main.qml does not import {declared}"));
        assert_eq!(
            import.trim(),
            format!("import {declared}"),
            "Main.qml imports a different module than the one `init()` registers"
        );
    }
}

/// A finished job changes the installed set, and the update list is built from it:
/// without a read after the job the page keeps showing what was just applied.
#[cfg(test)]
mod settled_job_guard {
    #[test]
    fn a_settled_job_reloads_the_installed_set() {
        let main_qml = include_str!("../qml/Main.qml");
        let marker = "function onDoneChanged()";
        let start = main_qml
            .find(marker)
            .unwrap_or_else(|| panic!("Main.qml has no `{marker}`"))
            + marker.len();
        let body = &main_qml[start..];
        let end = body.find("\n    }").expect("the handler never closes");
        assert!(
            body[..end].contains("installedBackend.reload()"),
            "a finished job leaves the update list stale: reload the installed set"
        );
    }
}

/// Item 33: one operation.
#[cfg(test)]
mod plan_busy_guard {
    const MAIN: &str = include_str!("../qml/Main.qml");
    const PLAN: &str = include_str!("../qml/components/PlanDialog.qml");
    const STRIP: &str = include_str!("../qml/components/StatusStrip.qml");
    const PACKAGES: &str = include_str!("../qml/views/PackagesView.qml");

    #[test]
    fn preparation_and_a_job_share_one_busy_state() {
        assert!(
            MAIN.contains(
                "readonly property bool operationRunning: installedBackend.planLoading || jobRunning"
            ),
            "the window must combine a pending plan and a running job"
        );
        assert!(
            MAIN.contains("enabled: modelData.run !== undefined")
                && MAIN.contains("&& !(root.operationRunning && modelData.busy === true)"),
            "the busy shortcuts must yield to preparation too"
        );
        assert!(
            MAIN.contains("&& !root.operationRunning"),
            "Apply must be disabled while an operation runs"
        );
        assert!(PACKAGES.contains("property bool busy: false"));
        assert!(
            PACKAGES.contains("enabled: !view.installedBackend.checking && !view.busy"),
            "the update check must yield to a plan or a transaction"
        );
    }

    #[test]
    fn the_worker_starts_only_after_admission() {
        const BACKEND: &str = include_str!("installed_backend.rs");
        assert!(
            BACKEND.contains(
                "let Some(request) = begin_plan(Pin::get_mut(self.as_mut().rust_mut())) else {\n            return 0;\n        };"
            ),
            "start_plan must return 0 before spawning when the slot is taken"
        );
        assert!(
            BACKEND.contains(
                "fn apply_plan(mut self: Pin<&mut Self>, plan: QObjectMutPtr) -> QObjectMutPtr {\n        set_apply_refusal(self.as_mut(), \"\");\n        set_local_error(self.as_mut(), \"\", &[]);\n        if !crate::job_backend::slot_free() {\n            set_apply_refusal(self.as_mut(), \"busy\");"
            ),
            "apply_plan must refuse before staging when a transaction runs"
        );
        for reason in ["\"busy\"", "\"local\"", "\"empty\""] {
            assert!(
                BACKEND.contains(&format!("set_apply_refusal(self.as_mut(), {reason})")),
                "apply_plan must report the {reason} reason"
            );
        }
        assert!(
            BACKEND.contains(
                "set_local_error(self.as_mut(), \"errorLocalIndex\", &[error.to_string()]);\n                    set_apply_refusal(self.as_mut(), \"local\");"
            ),
            "a missing data directory must keep its local reason"
        );
        assert!(
            BACKEND.contains(
                "set_local_error(self.as_mut(), &key, &args);\n                set_apply_refusal(self.as_mut(), \"local\");"
            ),
            "a staging failure must keep its local reason"
        );
    }

    #[test]
    fn the_queue_activation_refuses_while_an_operation_runs() {
        let rest = MAIN
            .split("function reviewQueue()")
            .nth(1)
            .expect("Main.qml has no reviewQueue");
        let end = rest.find("\n    }").expect("reviewQueue never closes");
        let body = &rest[..end];
        assert!(body.contains("root.operationRunning"));
        assert!(body.contains("const request = installedBackend.openQueuePlan(true)"));
        assert!(body.contains("if (request === 0)"));
        assert!(body.contains("root.planPending = request"));
        assert!(
            body.find("if (request === 0)").unwrap()
                < body.find("root.applyDirectly = direct").unwrap(),
            "the direct flag is set only for an admitted request"
        );
    }

    #[test]
    fn a_stale_plan_never_opens_or_applies() {
        let rest = MAIN
            .split("function onPlanReady(")
            .nth(1)
            .expect("Main.qml has no planReady handler");
        let end = rest.find("\n        }").expect("onPlanReady never closes");
        let handler = &rest[..end];
        assert!(handler.contains("if (request !== root.planPending)"));
        assert!(handler.contains("root.planPending = 0"));
        assert!(handler.contains("root.applyDirectly = false"));
    }

    #[test]
    fn closing_the_review_abandons_its_request() {
        let rest = MAIN
            .split("function onClosed()")
            .nth(1)
            .expect("Main.qml has no dialog close handler");
        let end = rest.find("\n        }").expect("onClosed never closes");
        let handler = &rest[..end];
        assert!(handler.contains("root.planPending = 0"));
        assert!(handler.contains("root.applyDirectly = false"));
    }

    #[test]
    fn the_pending_request_is_never_replaced_by_a_refusal() {
        for marker in ["onReplanRequested:", "onCascadeRequested:"] {
            let rest = MAIN.split(marker).nth(1).expect("handler missing");
            let end = rest.find("\n        }").expect("handler never closes");
            let handler = &rest[..end];
            assert!(
                handler.contains("if (request !== 0)"),
                "{marker} must keep the active request on refusal"
            );
            assert!(
                handler.contains("root.planPending = request"),
                "{marker} must assign only an accepted request"
            );
        }
    }

    #[test]
    fn the_mirror_apply_reports_busy_only_from_the_slot() {
        const MIRROR: &str = include_str!("mirror_backend.rs");
        assert!(MIRROR.contains("set_apply_refusal(self.as_mut(), \"busy\")"));
        assert!(MIRROR.contains("set_apply_refusal(self.as_mut(), \"\")"));
    }

    #[test]
    fn the_strip_says_reading_the_plan() {
        assert!(STRIP.contains("property bool preparing: false"));
        assert!(STRIP.contains("if (bar.preparing)"));
        assert!(STRIP.contains("i18nd(\"kxbps\", \"Reading the plan…\")"));
    }

    #[test]
    fn a_failure_is_one_log_entry_and_a_short_status() {
        assert!(STRIP.contains("i18nd(\"kxbps\", \"Operation failed. See the log.\")"));
        assert!(STRIP.contains("i18nd(\"kxbps\", \"The update check failed. See the log.\")"));
        assert!(
            STRIP.contains("if (job !== null && job.failed === true)"),
            "a failed transaction must not repeat its verdict in the strip"
        );
        assert!(STRIP.contains("if (bar.checkIsError)"));
        assert!(
            STRIP.contains("return bar.resultText"),
            "the result branch must use the short sentence"
        );
    }

    #[test]
    fn a_diagnostic_dry_run_keeps_the_plan_and_exposes_the_log() {
        assert!(PLAN.contains("function diagnosticError(value)"));
        assert!(PLAN.contains("i18nd(\"kxbps\", \"The dry run failed. See the log.\")"));
        assert!(PLAN.contains("i18nd(\"kxbps\", \"Show the log\")"));
        assert!(PLAN.contains("i18nd(\"kxbps\", \"Hide the log\")"));
        assert!(PLAN.contains("text: dialog.logText"));
        assert!(MAIN.contains("if (planDialog.diagnosticError(plan))"));
        assert!(MAIN.contains("root.logFailure(planDialog.errorTextFor(plan))"));
    }

    #[test]
    fn a_failed_read_has_one_surface() {
        assert!(
            !PACKAGES.contains("installedBackend.readError"),
            "the page header must not repeat the read's verdict"
        );
        assert!(PACKAGES.contains("i18nd(\"kxbps\", \"The search failed. See the log.\")"));
        assert!(MAIN.contains("function onReadErrorChanged"));
        assert!(
            MAIN.contains("i18nd(\"kxbps\", \"The package list could not be read. See the log.\")")
        );
    }

    #[test]
    fn a_stale_plan_cannot_be_applied() {
        assert!(
            PLAN.contains(
                "readonly property bool canApply: hasRows && !dialog.loading && !dialog.busy"
            ),
            "Apply must yield to a replan and to a running transaction"
        );
        assert!(PLAN.contains("if (started === null)"));
        assert!(
            PLAN.contains("applyRefused(installedBackend.applyRefusal)"),
            "the dialog must ask why the backend refused"
        );
        assert!(
            PLAN.contains("enabled: !dialog.loading"),
            "the removal option must not start a second plan"
        );
    }

    #[test]
    fn a_refusal_uses_its_reason() {
        let rest = MAIN
            .split("function startJob(")
            .nth(1)
            .expect("Main.qml has no startJob");
        let end = rest.find("\n    }").expect("startJob never closes");
        let body = &rest[..end];
        assert!(
            body.contains("root.showRefusal(refusal)"),
            "startJob must use the passed reason"
        );
        assert!(
            !body.contains("i18nd(\"kxbps\", \"Another transaction is running\")"),
            "startJob must not infer busy from null"
        );
        assert!(
            MAIN.contains("case \"local\":") && MAIN.contains("return root.localErrorText()"),
            "a local failure must keep its own sentence"
        );
        assert!(
            MAIN.contains("if (text.length === 0) {\n            return\n        }"),
            "a reasonless null must keep the existing sentence"
        );
        assert!(
            MAIN.contains("root.startJob(started, installedBackend.applyRefusal)"),
            "the queue path must pass the backend reason"
        );
        assert!(
            MAIN.contains("root.startJob(started, mirrorBackend.applyRefusal)"),
            "the mirror path must pass its reason"
        );
        assert!(
            MAIN.contains("onApplyRefused: (reason) => {")
                && MAIN.contains("planDialog.refusalText = root.refusalText(reason)")
                && MAIN.contains("root.showRefusal(reason)"),
            "the dialog must word the backend reason"
        );
    }
}

/// Item 28: stable combo model.
#[cfg(test)]
mod schedule_combo_guard {
    const SETTINGS: &str = include_str!("../qml/views/SettingsView.qml");

    #[test]
    fn the_combo_model_does_not_read_the_daily_time() {
        let model = SETTINGS
            .split("model: [")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .expect("the combo model");
        assert!(!model.contains("clockText"));
        assert!(!model.contains("dailyAt"));
        assert!(
            SETTINGS.contains("displayText: displayLabel(currentIndex)"),
            "the clock belongs in the display text"
        );
        assert!(
            SETTINGS.contains("onModelChanged: modelRevision += 1")
                && SETTINGS.contains("intervalCombo.modelRevision"),
            "a rebuilt model must reassert the stored index"
        );
        assert!(
            SETTINGS.contains("onActivated: (index) =>") && SETTINGS.contains("minutes[index]"),
            "the activated index must not be read back from currentIndex"
        );
    }
}

/// Item 29: history navigation.
#[cfg(test)]
mod history_navigation_guard {
    const VIEW: &str = include_str!("../qml/views/HistoryView.qml");
    const MAIN: &str = include_str!("../qml/Main.qml");

    #[test]
    fn escape_closes_the_history_detail_without_quitting() {
        assert!(VIEW.contains("function back()"));
        assert!(VIEW.contains("list.forceActiveFocus()"));
        assert!(VIEW.contains("sequence: \"Escape\""));
        assert!(VIEW.contains("enabled: view.active && view.current !== null"));
        assert!(VIEW.contains("onActivated: view.back()"));
        assert!(VIEW.contains("caption: i18nd(\"kxbps\", \"Back\")"));
        assert!(VIEW.contains("activeFocusOnTab: true"));
        assert!(MAIN.contains("id: historyView"));
        assert!(MAIN.contains("active: root.section === Sections.history"));
        assert!(
            MAIN.contains(
                "enabled: !(root.section === Sections.history && historyView.current !== null)"
            ),
            "the window Escape must yield while the detail is open"
        );
        assert!(
            MAIN.contains("modelData.enabled === undefined || modelData.enabled"),
            "the shortcut table must honour a row's enabled flag"
        );
    }
}

/// Probe keys and write gate.
#[cfg(test)]
mod repo_probe_guard {
    const VIEW: &str = include_str!("../qml/views/RepositoriesView.qml");
    const BACKEND: &str = include_str!("mirror_backend.rs");

    #[test]
    fn every_probe_key_has_a_sentence() {
        for key in [
            "plainHttp",
            "timeout",
            "noResponse",
            "errorRepoProbeStatus",
            "errorRepoProbeNotRepo",
            "errorRepoProbeInternal",
        ] {
            assert!(
                VIEW.contains(&format!("case \"{key}\":")),
                "RepositoriesView.probeText has no sentence for `{key}`"
            );
        }
    }

    #[test]
    fn the_two_step_add_writes_the_probed_url() {
        assert!(
            !VIEW.contains("probingUrl"),
            "the probe URL must come from the backend (`repoProbeUrl`), not a mutable view property"
        );
        let marker = "function onRepoProbeBusyChanged()";
        let start = VIEW
            .find(marker)
            .unwrap_or_else(|| panic!("RepositoriesView has no `{marker}`"))
            + marker.len();
        let body = &VIEW[start..];
        let end = body.find("\n        }").expect("the handler never closes");
        let handler = &body[..end];
        assert!(
            handler.contains("repoProbeOk"),
            "only an approved probe may start the privileged write"
        );
        assert!(
            handler.contains("addRepository(view.mirrorBackend.repoProbeUrl)"),
            "the privileged write must use the probed URL from the backend"
        );
    }

    /// Wire to tested gate.
    #[test]
    fn the_privileged_write_goes_through_the_tested_gate() {
        let start = BACKEND
            .find("fn add_repository(mut self: Pin<&mut Self>")
            .expect("the backend has no `add_repository` implementation");
        let body = &BACKEND[start..];
        let end = body
            .find("\n    }\n")
            .expect("`add_repository` never closes");
        let function = &body[..end];
        assert!(
            function.contains("start_repository_write(&mut approval, &value"),
            "`add_repository` must delegate the decision to `start_repository_write`"
        );
        assert!(
            function.contains("if started {"),
            "`add_repository` must return no job when the gate refuses"
        );
    }
}

/// Slot-touching tests share one lock.
#[cfg(test)]
mod slot_isolation_guard {
    const SOURCE: &str = include_str!("job_backend.rs");

    const TOUCHES: [&str; 7] = [
        "claim_slot()",
        "release_slot()",
        "claim_for_job(",
        ".claim()",
        ".release()",
        "slot_free()",
        "start_repository_write(",
    ];

    fn test_bodies() -> Vec<&'static str> {
        SOURCE
            .split("\n    #[test]\n")
            .skip(1)
            .map(|chunk| &chunk[..chunk.find("\n    }").unwrap_or(chunk.len())])
            .collect()
    }

    #[test]
    fn every_slot_touching_test_takes_the_shared_lock() {
        let mut seen = 0;
        for body in test_bodies() {
            if !TOUCHES.iter().any(|touch| body.contains(touch)) {
                continue;
            }
            seen += 1;
            assert!(
                body.contains("slot_test_guard()"),
                "a test that touches the process-wide slot must take `slot_test_guard()`:\n{body}"
            );
        }
        assert!(seen >= 7, "only {seen} slot tests were found");
    }
}

/// The dock badge shows the update count, and zero means "no badge".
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

/// The version lives in `Cargo.toml`, but two files cannot read it: the manual page and the
/// AppStream metadata are shipped as they are written.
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
    fn the_release_template_declares_the_check_tools() {
        const TEMPLATE: &str = include_str!("../../packaging/void/template");
        let line = TEMPLATE
            .lines()
            .find(|line| line.starts_with("checkdepends="))
            .expect("template has no checkdepends");
        let value = line
            .split('"')
            .nth(1)
            .expect("checkdepends value is not quoted");
        for tool in ["git", "python3"] {
            assert!(
                value.split_whitespace().any(|item| item == tool),
                "checkdepends does not name {tool}"
            );
        }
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
    //! The two values the About page reports from the libraries this build links against.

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

/// The window's shortcut table is the only place a key is declared: the
/// cheat sheet renders the same rows, so a key the table does not carry is a
/// key the help cannot show and the tests cannot guard.
#[cfg(test)]
mod shortcut_guard {
    const MAIN: &str = include_str!("../qml/Main.qml");
    const HELP: &str = include_str!("../qml/views/HelpView.qml");

    /// One entry per `{ keys: …` row, its lines joined into one string.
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

    /// The key a row binds, as the table writes it.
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

    // The keys that change the system state while the queue is only a queue.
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
            "views/RepositoriesView.qml",
            "views/SettingsView.qml",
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

/// Item 21: log drawer.
#[cfg(test)]
mod log_drawer_guard {
    const DRAWER: &str = include_str!("../qml/components/LogDrawer.qml");
    const MAIN: &str = include_str!("../qml/Main.qml");
    const SETTINGS: &str = include_str!("../qml/views/SettingsView.qml");

    #[test]
    fn the_log_is_selectable_text() {
        assert!(DRAWER.contains("QQC2.TextArea.flickable: QQC2.TextArea"));
        assert!(DRAWER.contains("readOnly: true"));
        assert!(DRAWER.contains("selectByMouse: true"));
        assert!(DRAWER.contains("persistentSelection: true"));
        assert!(DRAWER.contains("font.family: fixedFontFamily"));
        assert!(DRAWER.contains("Kirigami.Theme.defaultFont.pointSize + 1"));
        assert!(!DRAWER.contains("ListView"));
        assert!(!DRAWER.contains("delegate:"));
    }

    #[test]
    fn incoming_lines_keep_selection_and_scroll() {
        assert!(DRAWER.contains("selectionStart"));
        assert!(DRAWER.contains("selectionEnd"));
        assert!(DRAWER.contains("logArea.select(Math.min(start, all.length)"));
        assert!(DRAWER.contains("const atBottom"));
        assert!(DRAWER.contains("logScroll.contentY = y"));
        assert!(DRAWER.contains("Qt.callLater(function()"));
        assert!(DRAWER.contains("joinedText(drawer.timestamps)"));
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
    fn a_failure_opens_the_drawer_once() {
        assert!(DRAWER.contains("function onFailureRevisionChanged()"));
        assert!(DRAWER.contains("drawer.expand()"));
        assert!(!DRAWER.contains("function onCountChanged() {\n            drawer.expand()"));
    }

    #[test]
    fn the_log_timestamps_switch_is_wired() {
        assert!(DRAWER.contains("property bool timestamps: false"));
        assert!(DRAWER.contains("joinedText(drawer.timestamps)"));
        assert!(MAIN.contains("timestamps: prefsBackend.logTimestamps"));
        assert!(SETTINGS.contains("Show timestamps in the log"));
        assert!(SETTINGS.contains("prefsBackend.logTimestamps = checked"));
    }

    #[test]
    fn selection_blocks_queued_follow() {
        assert!(DRAWER.contains("property int followToken"));
        assert!(DRAWER.contains("const hasSelection = end > start"));
        assert!(DRAWER.contains("atBottom && !hasSelection"));
        assert!(DRAWER.contains("logArea.selectedText.length === 0"));
        assert!(DRAWER.contains("token === logScroll.followToken"));
    }
}

/// Item 23: the desktop's fonts.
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
            "components/LogDrawer.qml",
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
