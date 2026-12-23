const DRAWER: &str = include_str!("../../qml/components/LogDrawer.qml");
const VIEW: &str = include_str!("../../qml/components/LogView.qml");
const MAIN: &str = concat!(
    include_str!("../../qml/Main.qml"),
    "\n",
    include_str!("../../qml/components/LogDrawerHost.qml")
);
const SETTINGS: &str = include_str!("../../qml/views/SettingsView.qml");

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
