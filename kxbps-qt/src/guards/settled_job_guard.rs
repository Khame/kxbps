#[test]
fn a_settled_job_reloads_the_installed_set() {
    let main_qml = include_str!("../../qml/Main.qml");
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
