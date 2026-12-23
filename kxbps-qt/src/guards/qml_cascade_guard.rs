const BLOCKED: &str = include_str!("../../qml/components/BlockedDialog.qml");
const WINDOW: &str = concat!(
    include_str!("../../qml/Main.qml"),
    "\n",
    include_str!("../../qml/components/BlockedDialogHost.qml")
);

#[test]
fn the_dialog_emits_the_remove_inputs() {
    assert!(BLOCKED.contains("signal cascadeRequested(var names, bool recursive)"));
    assert!(!BLOCKED.contains("openRemoveNames"));
}

#[test]
fn the_window_keeps_the_cascade_request_pending() {
    let rest = WINDOW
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
        handler.contains("if (request !== 0)") && handler.contains("root.planPending = request"),
        "a refused cascade must not replace the pending request"
    );
    assert!(!handler.contains("planDialog.showPlan"));
}
