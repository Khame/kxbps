import QtQuick
import QtTest
import org.kde.ki18n 1.0
import "../../qml/components"

Item {
    id: window
    width: 800
    height: 600

    QtObject {
        id: backend
        property int applyCalls: 0
        property var nextStarted: null
        property var released: []
        property string applyRefusal: ""

        function applyPlan(plan) {
            applyCalls += 1
            return nextStarted
        }

        function release(obj) {
            released.push(obj)
        }
    }

    function plan() {
        return {
            hasRows: true, isBlocked: false,
            items: [{ name: "bash", reason: "requested", action: "remove",
                      from: "5.2_1", to: "", sizeText: "1.2 MB" }],
            count: 1, titleKey: "planQueue", titleArgs: [],
            isRemoval: true, recursive: false, blocked: [],
            noteKey: "", errorKey: "", noticeKey: "",
            downloadText: "", diskDelta: 0, diskDeltaText: "0",
            names: ["bash"]
        }
    }

    property var started: null
    property string refusalReason: ""

    PlanDialog {
        id: planDialog
        installedBackend: backend
        onJobStarted: (job) => window.started = job
        onApplyRefused: (reason) => window.refusalReason = reason
    }

    StatusStrip {
        id: strip
        anchors.fill: parent
        job: null
        jobLabel: ""
        preparing: false
    }

    TestCase {
        name: "PlanBusy"
        when: windowShown

        function init() {
            planDialog.releasePlan()
            planDialog.close()
            backend.applyCalls = 0
            backend.nextStarted = null
            backend.released = []
            backend.applyRefusal = ""
            window.started = null
            window.refusalReason = ""
            planDialog.busy = false
            planDialog.loading = false
            strip.preparing = false
            strip.job = null
            strip.jobLabel = ""
            strip.showResult = false
            strip.message = ""
            strip.checkMessage = ""
        }

        function test_apply_refusal_keeps_the_plan_and_reports_the_reason() {
            planDialog.showPlan(window.plan())
            backend.applyRefusal = "local"
            backend.nextStarted = null
            planDialog.apply()
            compare(backend.applyCalls, 1)
            verify(planDialog.plan !== null)
            compare(window.refusalReason, "local")
            compare(window.started, null)
            compare(backend.released.length, 0)
        }

        function test_a_busy_refusal_reports_busy() {
            planDialog.showPlan(window.plan())
            backend.applyRefusal = "busy"
            backend.nextStarted = null
            planDialog.apply()
            compare(window.refusalReason, "busy")
            verify(planDialog.plan !== null)
            compare(window.started, null)
        }

        function test_a_retry_after_the_refusal_starts_the_job() {
            const job = { done: false }
            planDialog.showPlan(window.plan())
            backend.applyRefusal = "local"
            backend.nextStarted = null
            planDialog.apply()
            compare(window.refusalReason, "local")
            backend.applyRefusal = ""
            backend.nextStarted = job
            planDialog.apply()
            compare(backend.applyCalls, 2)
            verify(window.started === job)
            verify(planDialog.plan === null)
            compare(planDialog.refusalText, "")
        }

        function test_loading_disables_apply_and_the_option() {
            planDialog.showPlan(window.plan())
            verify(planDialog.canApply)
            planDialog.loading = true
            verify(!planDialog.canApply)
            planDialog.clearLoading()
            verify(planDialog.canApply)
        }

        function test_a_notice_plan_cannot_be_applied() {
            const plan = window.plan()
            plan.hasRows = false
            plan.items = []
            plan.count = 0
            plan.noticeKey = "emptyRemove"
            plan.noticeArgs = []
            planDialog.showPlan(plan)
            verify(!planDialog.canApply)
            verify(planDialog.noticeText().length > 0)
        }

        function test_a_running_transaction_disables_apply() {
            planDialog.showPlan(window.plan())
            planDialog.busy = true
            verify(!planDialog.canApply)
            planDialog.apply()
            compare(backend.applyCalls, 0)
            planDialog.busy = false
            verify(planDialog.canApply)
        }

        function test_preparing_is_the_strip_sentence() {
            strip.preparing = true
            compare(strip.statusText, i18nd("kxbps", "Reading the plan…"))
            verify(!strip.statusIsError)
        }

        function test_a_running_job_outranks_preparation() {
            strip.preparing = true
            strip.job = { done: false, failed: false, progress: 0, cancellable: false }
            strip.jobLabel = "Running xbps…"
            compare(strip.statusText, "Running xbps…")
            strip.job = null
            compare(strip.statusText, i18nd("kxbps", "Reading the plan…"))
        }

        function test_a_dry_run_message_outranks_a_finished_job() {
            strip.job = { done: true, failed: false, progress: 100, cancellable: false }
            strip.jobLabel = "Finished."
            strip.showResult = true
            strip.message = "Nothing to remove."
            compare(strip.statusText, "Nothing to remove.")
            strip.message = ""
            compare(strip.statusText, "Finished.")
        }
    }
}
