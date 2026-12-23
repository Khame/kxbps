const VIEW: &str = include_str!("../../qml/views/RepositoriesView.qml");
const BACKEND: &str = include_str!("../mirror_backend.rs");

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
