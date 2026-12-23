const MAIN: &str = include_str!("../../qml/Main.qml");

#[test]
fn the_scheduled_check_leaves_the_snapshot_alone() {
    let marker = "function runScheduledCheck()";
    let start = MAIN
        .find(marker)
        .unwrap_or_else(|| panic!("Main.qml has no `{marker}`"))
        + marker.len();
    let body = &MAIN[start..];
    let end = body.find("\n    }").expect("the function never closes");
    assert!(
        !body[..end].contains("installedBackend.reload()"),
        "the minute timer reloads the whole snapshot"
    );
}
