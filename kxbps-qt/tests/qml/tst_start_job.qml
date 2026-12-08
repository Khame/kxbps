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
        function append(line) {
            lines.push(line)
        }
    }

    QtObject {
        id: backend
        property string localError: ""
        property var localErrorArgs: []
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

    function logOwnSentence(text) {
        if (text.length > 0) {
            installedBackend.checkLog.append("kxbps: " + text)
        }
    }

    function showStripMessage(text, isError) {
        root.stripMessageIsError = isError
        root.stripMessage = text
        if (isError) {
            root.logOwnSentence(text)
        }
    }

    function localErrorArrived() {
        if (installedBackend.localError.length === 0) {
            return
        }
        root.showStripMessage(root.localErrorText(), true)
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
        // Local error already logged.
        if (reason === "local") {
            root.stripMessageIsError = true
            root.stripMessage = text
            return
        }
        root.showStripMessage(text, true)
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
        root.logOwnSentence(root.jobLabel)
    }

    Connections {
        target: backend
        function onLocalErrorChanged() {
            root.localErrorArrived()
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
            log.lines = []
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

        function test_a_local_error_logs_once_across_apply() {
            backend.localErrorArgs = ["fixture failure"]
            backend.localError = "errorLocalIndex"
            compare(log.lines.length, 1)
            root.startJob(null, "local")
            compare(log.lines.length, 1)
            compare(log.lines[0],
                    "kxbps: " + i18nd("kxbps", "Could not index the package file: %1",
                                      "fixture failure"))
            verify(root.stripMessageIsError)
        }

        function test_a_local_error_logs_once_from_the_dialog() {
            backend.localErrorArgs = ["fixture failure"]
            backend.localError = "errorLocalIndex"
            compare(log.lines.length, 1)
            root.showRefusal("local")
            compare(log.lines.length, 1)
            compare(log.lines[0],
                    "kxbps: " + i18nd("kxbps", "Could not index the package file: %1",
                                      "fixture failure"))
        }

        function test_two_identical_local_errors_log_twice() {
            backend.localErrorArgs = ["fixture failure"]
            backend.localError = "errorLocalIndex"
            backend.localError = ""
            backend.localError = "errorLocalIndex"
            compare(log.lines.length, 2)
            compare(log.lines[0], log.lines[1])
        }

        function test_a_busy_refusal_logs_once() {
            root.startJob(null, "busy")
            compare(log.lines.length, 1)
            compare(log.lines[0],
                    "kxbps: " + i18nd("kxbps", "Another transaction is running"))
        }

        function test_a_failed_job_logs_once() {
            root.job = jobA
            jobA.done = true
            wait(0)
            compare(log.lines.length, 1)
            compare(log.lines[0],
                    "kxbps: " + i18nd("kxbps", "The transaction could not start"))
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
