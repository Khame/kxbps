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
        id: backend
        property string localError: ""
        property var localErrorArgs: []
    }

    property var installedBackend: backend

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

    TestCase {
        name: "ExtractedStartJob"
        when: windowShown

        function init() {
            root.stripMessage = ""
            root.stripMessageIsError = false
            root.job = null
            root.jobElapsed = 0
            root.showJobResult = false
            backend.localError = ""
            backend.localErrorArgs = []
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
            const started = { done: false }
            root.startJob(started, "")
            compare(root.stripMessage, "")
            verify(root.job === started)
            compare(root.jobElapsed, 0)
            verify(!root.showJobResult)
        }
    }
}
