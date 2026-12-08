import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../../qml/components"

Item {
    id: window
    width: 800
    height: 600

    QtObject {
        id: stubLog
        property int count: 0
        property var rows: []
        function joinedText(timestamps) {
            return rows.map(function(row) {
                return timestamps ? "12:00:00 " + row : row
            }).join("\n")
        }
        function add(line) {
            rows.push(line)
            count += 1
        }
    }

    QtObject {
        id: backend
        property int applyCalls: 0
        property var nextStarted: null
        property var released: []
        property string applyRefusal: ""
        property var checkLog: stubLog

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

    function findControl(item, predicate) {
        const children = item.children
        for (let i = 0; i < children.length; i++) {
            const child = children[i]
            if (predicate(child)) {
                return child
            }
            const found = window.findControl(child, predicate)
            if (found) {
                return found
            }
        }
        return null
    }

    function labelWith(text) {
        return window.findControl(planDialog.contentItem,
            (c) => c.text !== undefined && c.text === text)
    }

    // A dry run repeating only xbps.
    function diagnosticPlan() {
        const plan = window.plan()
        plan.hasRows = false
        plan.items = []
        plan.count = 0
        plan.errorKey = "errorXbpsExit"
        plan.errorArgs = ["xbps-install", "2", "ERROR: transaction failed"]
        return plan
    }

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
            strip.checkIsError = false
            strip.jobLabelIsDiagnostic = false
            stubLog.rows = []
            stubLog.count = 0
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

        function test_the_dialog_panel_shows_the_log() {
            stubLog.add("kxbps: xbps-install exited with 2: ERROR: transaction failed")
            planDialog.showPlan(window.diagnosticPlan())
            verify(planDialog.hasLog)
            planDialog.logOpen = true
            const area = window.findControl(planDialog.contentItem,
                (c) => c.readOnly === true && c.selectByMouse === true)
            verify(area !== null, "the dialog must carry a log view")
            verify(area.text.indexOf("ERROR: transaction failed") >= 0)
        }

        function test_the_panel_keeps_the_selection_on_a_new_line() {
            stubLog.add("first diagnostic line")
            planDialog.showPlan(window.diagnosticPlan())
            planDialog.logOpen = true
            wait(10)
            const area = window.findControl(planDialog.contentItem,
                (c) => c.readOnly === true && c.selectByMouse === true)
            verify(area !== null)
            area.select(0, 5)
            compare(area.selectedText, "first")
            stubLog.add("second diagnostic line")
            wait(20)
            compare(area.selectedText, "first", "a new line must not drop the selection")
            verify(area.text.indexOf("second diagnostic line") >= 0)
        }

        function test_the_panel_follows_the_timestamps_switch() {
            stubLog.add("kxbps: first line")
            planDialog.showPlan(window.diagnosticPlan())
            planDialog.logOpen = true
            planDialog.timestamps = true
            wait(10)
            const area = window.findControl(planDialog.contentItem,
                (c) => c.readOnly === true && c.selectByMouse === true)
            verify(area !== null)
            compare(area.text, stubLog.joinedText(true))
            planDialog.timestamps = false
            wait(10)
            compare(area.text, stubLog.joinedText(false))
            verify(area.text.indexOf("12:00:00") < 0)
        }

        function test_the_panel_opens_on_the_latest_line() {
            for (let i = 0; i < 40; i++) {
                stubLog.add("filler line " + i)
            }
            stubLog.add("kxbps: last failure")
            planDialog.showPlan(window.diagnosticPlan())
            planDialog.logOpen = true
            wait(30)
            const scroll = window.findControl(planDialog.contentItem,
                (c) => c.contentY !== undefined && c.contentHeight !== undefined)
            verify(scroll !== null)
            verify(scroll.contentY + scroll.height
                   >= scroll.contentHeight - Kirigami.Units.smallSpacing,
                   "the newest line must be in view")
        }

        function test_a_failed_job_shows_the_outcome_only() {
            strip.job = { done: true, failed: true, progress: 100, cancellable: false }
            strip.jobLabel = "xbps failed with exit code 2"
            strip.jobLabelIsDiagnostic = true
            strip.showResult = true
            compare(strip.statusText, i18nd("kxbps", "Operation failed. See the log."))
            verify(strip.statusIsError)
        }

        function test_a_recovery_warning_keeps_its_sentence() {
            strip.job = { done: true, failed: true, progress: 100, cancellable: false }
            strip.jobLabel = "The index for repository X could not be fetched, and the new configuration could not be removed."
            strip.jobLabelIsDiagnostic = false
            strip.showResult = true
            compare(strip.statusText, strip.jobLabel)
            verify(strip.statusIsError)
        }

        function test_a_failed_check_shows_the_consequence_only() {
            strip.checkMessage = "Could not read 2 of 3 repositories (2). Last successful check: 1 hour ago."
            strip.checkIsError = true
            compare(strip.statusText,
                    i18nd("kxbps", "The update check failed. See the log."))
            verify(strip.statusIsError)
        }

        function test_a_successful_check_keeps_its_sentence() {
            strip.checkMessage = i18nd("kxbps", "System is up to date")
            strip.checkIsError = false
            compare(strip.statusText, i18nd("kxbps", "System is up to date"))
            verify(!strip.statusIsError)
        }

        function test_a_diagnostic_error_keeps_the_plan_and_shows_a_short_line() {
            planDialog.showPlan(window.diagnosticPlan())
            verify(planDialog.plan !== null)
            verify(planDialog.diagnosticError(planDialog.plan))
            verify(!planDialog.canApply, "a failed dry run is not applicable")
            const short = i18nd("kxbps", "The dry run failed. See the log.")
            verify(window.labelWith(short) !== null)
            const raw = i18nd("kxbps", "%1 exited with %2: %3", "xbps-install", "2",
                              "ERROR: transaction failed")
            verify(window.labelWith(raw) === null, "the verdict is not repeated in the dialog")
            compare(planDialog.errorText(), raw, "the verdict is what the log receives")
        }

        function test_the_dialog_exposes_the_log_without_dropping_the_plan() {
            planDialog.showPlan(window.diagnosticPlan())
            const plan = planDialog.plan
            planDialog.logOpen = true
            verify(planDialog.logOpen)
            verify(planDialog.plan === plan, "the plan survives the log toggle")
            planDialog.logOpen = false
            verify(planDialog.plan === plan)
        }

        function test_an_actionable_error_stays_in_the_dialog() {
            const plan = window.plan()
            plan.errorKey = "errorNotInstalled"
            plan.errorArgs = ["bash"]
            planDialog.showPlan(plan)
            verify(!planDialog.diagnosticError(planDialog.plan))
            const sentence = i18nd("kxbps", "Not installed: %1", "bash")
            compare(planDialog.errorText(), sentence)
            verify(window.labelWith(sentence) !== null)
        }
    }
}
