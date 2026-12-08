import QtQuick
import QtTest
import "../../qml/components"

Item {
    id: window
    width: 800
    height: 600

    QtObject {
        id: backend
        property int openRemoveCalls: 0
        property var lastNames: null
        property var lastCascade: false
        property var lastRecursive: false
        property int nextRequest: 8
        property int makePlanCalls: 0
        property var nextPlan: null
        property bool applyCalled: false
        property var appliedPlan: null
        property var released: []
        property var startedJob: null
        signal planReady(string payloadJson, int request)

        function openRemoveNames(names, cascade, recursive) {
            openRemoveCalls += 1
            lastNames = names
            lastCascade = cascade
            lastRecursive = recursive
            return nextRequest
        }

        function makePlan(payloadJson) {
            makePlanCalls += 1
            return nextPlan
        }

        function applyPlan(plan) {
            applyCalled = true
            appliedPlan = plan
            return startedJob
        }

        function release(obj) {
            released.push(obj)
        }
    }

    property real planPending: 0
    property var lastStarted: null

    PlanDialog {
        id: planDialog
        installedBackend: backend
        onJobStarted: (started) => window.lastStarted = started
    }

    // Main.qml cascade wiring.
    BlockedDialog {
        id: blockedDialog
        installedBackend: backend
        onCascadeRequested: (names, recursive) => {
            const request = backend.openRemoveNames(names, true, recursive)
            if (request !== 0) {
                window.planPending = request
            }
        }
    }

    // Main.qml result wiring.
    Connections {
        target: backend
        function onPlanReady(payloadJson, request) {
            if (request !== window.planPending) {
                return
            }
            planDialog.clearLoading()
            window.planPending = 0
            const plan = backend.makePlan(payloadJson)
            if (plan === null) {
                return
            }
            planDialog.showPlan(plan)
        }
    }

    function blockedPlan() {
        return {
            hasRows: false, isBlocked: true, items: [], count: 0,
            titleKey: "planRemove", titleArgs: ["vim"], isRemoval: true,
            recursive: false,
            blocked: [{ name: "vim", neededBy: ["other"] }],
            noteKey: "", errorKey: "", noticeKey: "",
            downloadText: "", diskDelta: 0, diskDeltaText: "0",
            names: ["vim"]
        }
    }

    function cascadePlan() {
        return {
            hasRows: true, isBlocked: false,
            items: [{ name: "vim", reason: "requested", action: "remove",
                      from: "9.0", to: "", sizeText: "1.2 MB" }],
            count: 1, titleKey: "planCascade", titleArgs: [],
            isRemoval: true, recursive: false, blocked: [],
            noteKey: "", errorKey: "", noticeKey: "",
            downloadText: "", diskDelta: 0, diskDeltaText: "0",
            names: ["vim", "other"]
        }
    }

    function errorPlan() {
        return {
            hasRows: false, isBlocked: false, items: [], count: 0,
            titleKey: "", titleArgs: [], isRemoval: false, recursive: false,
            blocked: [], noteKey: "", errorKey: "errorUnknownPackage",
            errorArgs: ["vim"], noticeKey: "", downloadText: "",
            diskDelta: 0, diskDeltaText: "0", names: ["vim"]
        }
    }

    TestCase {
        name: "CascadePlan"
        when: windowShown

        function init() {
            planDialog.releasePlan()
            planDialog.close()
            blockedDialog.releasePlan()
            blockedDialog.close()
            backend.openRemoveCalls = 0
            backend.lastNames = null
            backend.lastCascade = false
            backend.lastRecursive = false
            backend.nextRequest = 8
            backend.makePlanCalls = 0
            backend.nextPlan = cascadePlan()
            backend.applyCalled = false
            backend.appliedPlan = null
            backend.released = []
            backend.startedJob = {
                done: false, failed: false, cancelled: false, progress: 0,
                cancellable: true, labelKey: "jobWorking", labelArg: ""
            }
            window.planPending = 0
            window.lastStarted = null
        }

        function test_cascade_starts_one_pending_request() {
            blockedDialog.showPlan(blockedPlan())
            blockedDialog.cascade()
            compare(backend.openRemoveCalls, 1)
            compare(backend.lastNames.join(","), "vim")
            compare(backend.lastCascade, true)
            compare(backend.lastRecursive, false)
            compare(window.planPending, 8)
            verify(planDialog.plan === null)
            compare(backend.makePlanCalls, 0)
        }

        function test_plan_ready_shows_the_returned_plan() {
            blockedDialog.showPlan(blockedPlan())
            blockedDialog.cascade()
            const expected = backend.nextPlan
            backend.planReady("{}", 8)
            compare(backend.makePlanCalls, 1)
            compare(window.planPending, 0)
            verify(planDialog.plan === expected)
            verify(planDialog.hasRows)
            verify(planDialog.canApply)
        }

        function test_apply_uses_the_shown_plan() {
            blockedDialog.showPlan(blockedPlan())
            blockedDialog.cascade()
            const expected = backend.nextPlan
            backend.planReady("{}", 8)
            planDialog.apply()
            verify(backend.applyCalled)
            verify(backend.appliedPlan === expected)
            verify(window.lastStarted === backend.startedJob)
            verify(planDialog.plan === null)
        }

        function test_stale_plan_ready_is_ignored() {
            blockedDialog.showPlan(blockedPlan())
            blockedDialog.cascade()
            backend.planReady("{}", 7)
            compare(backend.makePlanCalls, 0)
            compare(window.planPending, 8)
            verify(planDialog.plan === null)
        }

        function test_refused_cascade_keeps_the_active_request() {
            window.planPending = 5
            backend.nextRequest = 0
            blockedDialog.showPlan(blockedPlan())
            blockedDialog.cascade()
            compare(backend.openRemoveCalls, 1)
            compare(window.planPending, 5)
        }

        function test_error_plan_reaches_the_dialog_without_apply() {
            blockedDialog.showPlan(blockedPlan())
            backend.nextPlan = errorPlan()
            blockedDialog.cascade()
            const expected = backend.nextPlan
            backend.planReady("{}", 8)
            verify(planDialog.plan === expected)
            verify(!planDialog.canApply)
            verify(planDialog.errorText().length > 0)
        }
    }
}
