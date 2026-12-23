const SETTINGS: &str = include_str!("../../qml/views/SettingsView.qml");
const MAIN: &str = include_str!("../../qml/Main.qml");
const SHIM: &str = include_str!("../appearance_shim.cpp");
const PREFS: &str = include_str!("../prefs_backend.rs");

#[test]
fn the_settings_selector_offers_the_three_modes() {
    assert!(SETTINGS.contains("Kirigami.FormData.label: i18nd(\"kxbps\", \"Appearance:\")"));
    assert!(SETTINGS.contains("Accessible.name: i18nd(\"kxbps\", \"Appearance\")"));
    assert!(SETTINGS.contains("readonly property var keys: [\"system\", \"light\", \"dark\"]"));
    assert!(SETTINGS.contains("i18nd(\"kxbps\", \"System\")"));
    assert!(SETTINGS.contains("i18nd(\"kxbps\", \"Light\")"));
    assert!(SETTINGS.contains("i18nd(\"kxbps\", \"Dark\")"));
    assert!(SETTINGS.contains("view.prefsBackend.appearance = keys[index]"));
    assert!(SETTINGS.contains("appearanceCombo.keys.indexOf(view.prefsBackend.appearance)"));
    assert!(SETTINGS.contains("errorAppearanceSchemeMissing"));
    assert!(SETTINGS.contains("appearanceErrorKey"));
}

#[test]
fn the_platform_path_is_app_local() {
    assert!(SHIM.contains("KDE_COLOR_SCHEME_PATH"));
    assert!(SHIM.contains("QEvent::ApplicationPaletteChange"));
    assert!(SHIM.contains("BreezeLight.colors"));
    assert!(SHIM.contains("BreezeDark.colors"));
    assert!(SHIM.contains("kxbps_appearance_available"));
    assert!(
        !SHIM.contains("kdeglobals"),
        "the desktop file stays untouched"
    );
    assert!(!SHIM.contains("writeEntry"), "nothing is persisted here");
    assert!(
        !MAIN.contains("Qt.styleHints"),
        "plasma-integration 6.8 ignores that request"
    );
    assert!(PREFS.contains("keys::APPEARANCE"));
    assert!(PREFS.contains("fn set_appearance"));
    assert!(PREFS.contains("qobject::apply_appearance"));
    assert!(PREFS.contains("appearance_error_key"));
}

#[test]
fn error_text_uses_the_readable_theme_mix() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("qml");
    let files = crate::qml_stamp::qml_files(&root).expect("the QML tree is readable");
    for file in files {
        let name = file.display().to_string();
        let text = std::fs::read_to_string(root.join(&file)).expect("read a QML file");
        if text.contains("negativeTextColor") {
            assert!(
                text.contains("Tint.errorText("),
                "{name} uses raw negativeTextColor"
            );
        }
    }
}
