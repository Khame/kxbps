const MAIN: &str = concat!(
    include_str!("../../qml/Main.qml"),
    "\n",
    include_str!("../../qml/components/MainToolBar.qml")
);
const PLAN: &str = include_str!("../../qml/components/PlanDialog.qml");
const STRIP: &str = include_str!("../../qml/components/StatusStrip.qml");
const PACKAGES: &str = concat!(
    include_str!("../../qml/views/PackagesView.qml"),
    "\n",
    include_str!("../../qml/components/PackagesFooter.qml")
);
const VIEW: &str = include_str!("../../qml/components/LogView.qml");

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
    const BACKEND: &str = concat!(
        include_str!("../installed_backend.rs"),
        "\n",
        include_str!("../installed_backend/plan_invokables.rs")
    );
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
    const MIRROR: &str = concat!(
        include_str!("../mirror_backend.rs"),
        "\n",
        include_str!("../mirror_backend/system.rs")
    );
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
        STRIP.contains("job.failed === true && bar.jobLabelIsDiagnostic"),
        "only a diagnostic verdict goes neutral"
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
    assert!(PLAN.contains("LogView {"));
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
    assert!(MAIN.contains("readonly property string readFailureText"));
    assert!(
        MAIN.contains("root.stripMessage === root.readFailureText"),
        "a successful read must clear the old sentence"
    );
}

#[test]
fn a_recovery_warning_keeps_its_sentence() {
    assert!(STRIP.contains("property bool jobLabelIsDiagnostic"));
    assert!(STRIP.contains("bar.jobLabelIsDiagnostic"));
    assert!(MAIN.contains("job.labelKey === \"jobXbpsFailed\""));
    assert!(MAIN.contains("jobLabelIsDiagnostic: root.jobLabelIsDiagnostic"));
}

#[test]
fn the_dialog_log_shows_for_any_failure() {
    assert!(PLAN.contains("readonly property bool hasLog"));
    assert!(PLAN.contains("visible: dialog.hasLog"));
    assert!(
        !PLAN.contains("text: dialog.logText"),
        "the panel must not replace the whole text"
    );
    assert!(PLAN.contains("LogView {"));
}

#[test]
fn one_log_body_keeps_the_selection() {
    assert!(VIEW.contains("function syncText()"));
    assert!(VIEW.contains("logArea.select(Math.min(start, all.length)"));
    assert!(VIEW.contains("persistentSelection: true"));
    assert!(VIEW.contains("function showLatest()"));
}

#[test]
fn the_dialog_uses_the_shared_log_body() {
    assert!(PLAN.contains("LogView {"));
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
