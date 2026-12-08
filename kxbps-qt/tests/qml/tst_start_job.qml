import QtQuick
import QtTest
import org.kde.ki18n 1.0

Item {
    id: root
    width: 400
    height: 300

    property string stripMessage: ""
    property bool stripMessageIsError: false
    property var job: null
    property real jobElapsed: 0
    property bool showJobResult: false

    QtObject {
        id: logDrawer
        function expand() {}
    }

    QtObject {
        id: log
        property var lines: []
        property int failureRevision: 0
        function append(line) {
            lines.push(line)
        }
        function appendFailure(summary) {
            if (summary.length === 0) {
                return
            }
            lines.push("kxbps: " + summary)
            failureRevision += 1
        }
    }

    QtObject {
        id: backend
        property string localError: ""
        property var localErrorArgs: []
        property string checkErrorKey: ""
        property string checkSentence: ""
        property var checkLog: log
    }

    QtObject {
        id: jobA
        property bool done: false
        property bool failed: true
        property string labelKey: "jobStartFailed"
        property string labelArg: ""
    }

    QtObject {
        id: jobB
        property bool done: false
        property bool failed: true
        property string labelKey: "jobStartFailed"
        property string labelArg: ""
    }

    QtObject {
        id: startedJob
        property bool done: false
    }

    property var installedBackend: backend

    readonly property string jobLabel: {
        if (job === null) {
            return ""
        }
        switch (job.labelKey) {
        case "jobStartFailed":
            return i18nd("kxbps", "The transaction could not start")
        case "jobTimedOut":
            return i18nd("kxbps", "Transaction timed out")
        case "jobXbpsFailed":
            return job.labelArg.length > 0
                    ? i18nd("kxbps", "xbps failed with exit code %1", job.labelArg)
                    : i18nd("kxbps", "xbps failed")
        }
        return ""
    }

    // Extracted from Main.qml.
    function localErrorText() {
        const args = installedBackend.localErrorArgs
        const a = args.length > 0 ? args[0] : ""
        switch (installedBackend.localError) {
        case "errorLocalNotFile":
            return i18nd("kxbps", "That path is not a package file.")
        case "errorLocalName":
            return i18nd("kxbps", "The file name does not look like a package: %1", a)
        case "errorLocalIndex":
            return i18nd("kxbps", "Could not index the package file: %1", a)
        }
        return ""
    }

    function logFailure(details) {
        if (details.length > 0) {
            installedBackend.checkLog.appendFailure(details)
        }
    }

    function localErrorArrived() {
        if (installedBackend.localError.length === 0) {
            return
        }
        root.stripMessageIsError = true
        root.stripMessage = root.localErrorText()
    }

    function refusalText(reason) {
        switch (reason) {
        case "busy":
            return i18nd("kxbps", "Another transaction is running")
        case "local":
            return root.localErrorText()
        case "empty":
            return i18nd("kxbps", "The dry run returned nothing that could be applied.")
        }
        return ""
    }

    function showRefusal(reason) {
        const text = root.refusalText(reason)
        if (text.length === 0) {
            return
        }
        root.stripMessageIsError = true
        root.stripMessage = text
    }

    function startJob(started, refusal) {
        if (started === null) {
            root.showRefusal(refusal)
            return
        }
        job = started
        jobElapsed = 0
        showJobResult = false
        root.stripMessage = ""
        logDrawer.expand()
    }

    function logJobError() {
        if (job === null || !job.done || !job.failed) {
            return
        }
        root.logFailure(root.jobLabel)
    }

    function checkErrorArrived() {
        if (installedBackend.checkErrorKey.length === 0) {
            return
        }
        root.logFailure(installedBackend.checkSentence)
    }

    Connections {
        target: backend
        function onLocalErrorChanged() {
            root.localErrorArrived()
        }
        function onCheckErrorKeyChanged() {
            root.checkErrorArrived()
        }
    }

    Connections {
        target: root.job
        function onDoneChanged() {
            root.logJobError()
        }
    }

    TestCase {
        name: "ExtractedStartJob"
        when: windowShown

        function init() {
            root.job = null
            jobA.done = false
            jobA.labelKey = "jobStartFailed"
            jobB.done = false
            jobB.labelKey = "jobStartFailed"
            startedJob.done = false
            root.stripMessage = ""
            root.stripMessageIsError = false
            root.jobElapsed = 0
            root.showJobResult = false
            backend.localError = ""
            backend.localErrorArgs = []
            backend.checkErrorKey = ""
            backend.checkSentence = ""
            log.lines = []
            log.failureRevision = 0
        }

        function test_a_reasonless_null_keeps_the_local_error() {
            const cause = i18nd("kxbps", "Could not index the package file: %1",
                                "fixture failure")
            root.stripMessage = cause
            root.stripMessageIsError = true
            root.startJob(null)
            compare(root.stripMessage, cause)
            verify(root.stripMessageIsError)
        }

        function test_busy_overrides_an_old_local_error() {
            root.stripMessage = "old local failure"
            root.stripMessageIsError = true
            root.startJob(null, "busy")
            compare(root.stripMessage,
                    i18nd("kxbps", "Another transaction is running"))
            verify(root.stripMessageIsError)
        }

        function test_local_reason_shows_the_local_error() {
            backend.localError = "errorLocalIndex"
            backend.localErrorArgs = ["fixture failure"]
            root.startJob(null, "local")
            compare(root.stripMessage,
                    i18nd("kxbps", "Could not index the package file: %1",
                          "fixture failure"))
            verify(root.stripMessageIsError)
        }

        function test_empty_reason_shows_the_empty_sentence() {
            root.startJob(null, "empty")
            compare(root.stripMessage,
                    i18nd("kxbps", "The dry run returned nothing that could be applied."))
            verify(root.stripMessageIsError)
        }

        function test_a_started_job_clears_an_obsolete_error() {
            root.stripMessage = "old local failure"
            root.stripMessageIsError = true
            root.startJob(startedJob, "")
            compare(root.stripMessage, "")
            verify(root.job === startedJob)
            compare(root.jobElapsed, 0)
            verify(!root.showJobResult)
        }

        function test_a_local_error_stays_in_the_strip() {
            backend.localErrorArgs = ["fixture failure"]
            backend.localError = "errorLocalIndex"
            compare(log.lines.length, 0)
            compare(log.failureRevision, 0)
            compare(root.stripMessage,
                    i18nd("kxbps", "Could not index the package file: %1",
                          "fixture failure"))
            verify(root.stripMessageIsError)
        }

        function test_a_local_error_from_the_dialog_is_not_logged() {
            backend.localErrorArgs = ["fixture failure"]
            backend.localError = "errorLocalIndex"
            root.showRefusal("local")
            compare(log.lines.length, 0)
            compare(log.failureRevision, 0)
            compare(root.stripMessage,
                    i18nd("kxbps", "Could not index the package file: %1",
                          "fixture failure"))
        }

        function test_a_busy_refusal_stays_in_the_strip() {
            root.startJob(null, "busy")
            compare(root.stripMessage,
                    i18nd("kxbps", "Another transaction is running"))
            verify(root.stripMessageIsError)
            compare(log.lines.length, 0)
            compare(log.failureRevision, 0)
        }

        function test_a_failed_check_logs_one_sentence() {
            backend.checkSentence = "No network connection. The update list could not be refreshed."
            backend.checkErrorKey = "checkOffline"
            compare(log.lines.length, 1)
            compare(log.lines[0], "kxbps: " + backend.checkSentence)
            compare(log.failureRevision, 1)
        }

        function test_a_recovered_check_is_not_an_event() {
            backend.checkSentence = "sentence"
            backend.checkErrorKey = "checkOffline"
            backend.checkErrorKey = ""
            compare(log.failureRevision, 1, "only the failure is an event")
        }

        function test_a_failed_job_logs_once() {
            root.job = jobA
            jobA.done = true
            wait(0)
            compare(log.lines.length, 1)
            compare(log.lines[0],
                    "kxbps: " + i18nd("kxbps", "The transaction could not start"))
            compare(log.failureRevision, 1)
        }

        function test_two_identical_failed_jobs_log_twice() {
            root.job = jobA
            jobA.done = true
            wait(0)
            root.job = jobB
            jobB.done = true
            wait(0)
            compare(log.lines.length, 2)
            compare(log.lines[0], log.lines[1])
            compare(log.failureRevision, 2)
        }

        function test_a_timeout_logs_its_sentence() {
            jobB.labelKey = "jobTimedOut"
            root.job = jobB
            jobB.done = true
            wait(0)
            compare(log.lines.length, 1)
            compare(log.lines[0], "kxbps: " + i18nd("kxbps", "Transaction timed out"))
        }
    }
}
