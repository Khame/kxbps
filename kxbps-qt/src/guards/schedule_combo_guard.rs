const SETTINGS: &str = include_str!("../../qml/views/SettingsView.qml");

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
