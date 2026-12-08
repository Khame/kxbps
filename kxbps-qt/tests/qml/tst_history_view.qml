import QtQuick
import QtTest
import org.kde.ki18n 1.0
import "../../qml/views"

Item {
    id: window
    width: 900
    height: 700

    function record(result, startedAt) {
        return {
            startedAt: startedAt,
            durationMs: 1200,
            installs: 0,
            updates: 0,
            removals: 0,
            result: result,
            exitCode: 0,
            commands: ["xbps-install -S -y bash"],
            itemsJson: "[]"
        }
    }

    function fourEntries() {
        return [window.record("historyTimedOut", 1),
                window.record("historyCancelled", 2),
                window.record("historyFailed", 3),
                window.record("historyDone", 4)]
    }

    QtObject {
        id: backend
        property var historyEntries: window.fourEntries()
        property bool historyBroken: false
    }

    HistoryView {
        id: history
        anchors.fill: parent
        active: true
        installedBackend: backend
    }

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

    property var list: null
    property var backButton: null

    TestCase {
        name: "HistoryView"
        when: windowShown

        function initTestCase() {
            window.list = window.findControl(history,
                (c) => c.currentIndex !== undefined && c.delegate !== undefined
                       && c.count !== undefined)
            window.backButton = window.findControl(history, (c) => c.caption === "Back")
            verify(window.list !== null)
            verify(window.backButton !== null)
        }

        function init() {
            backend.historyEntries = window.fourEntries()
            history.currentIndex = -1
            history.searchText = ""
            history.appliedSearch = ""
            wait(0)
        }

        function test_result_text_maps_every_outcome() {
            compare(history.resultText("historyDone"), i18nd("kxbps", "Done"))
            compare(history.resultText("historyFailed"), i18nd("kxbps", "Failed"))
            compare(history.resultText("historyCancelled"), i18nd("kxbps", "Cancelled"))
            compare(history.resultText("historyTimedOut"), i18nd("kxbps", "Timed out"))
        }

        function test_selecting_a_row_opens_the_detail() {
            history.currentIndex = 1
            compare(history.current.result, "historyFailed")
            compare(history.rows[1].result, "historyFailed")
        }

        function test_back_clears_the_detail_and_focuses_the_list() {
            history.currentIndex = 1
            verify(history.current !== null)
            window.backButton.clicked()
            compare(history.currentIndex, -1)
            compare(history.current, null)
            verify(window.list.activeFocus)
            wait(0)
            compare(history.currentIndex, -1)
            compare(history.current, null)
        }

        function test_escape_clears_the_detail() {
            history.currentIndex = 2
            verify(history.current !== null)
            keyClick(Qt.Key_Escape)
            compare(history.currentIndex, -1)
            compare(history.current, null)
            verify(window.list.activeFocus)
        }

        function test_back_keeps_the_search() {
            history.searchText = "bash"
            history.appliedSearch = "bash"
            wait(0)
            compare(history.rows.length, 4)
            history.currentIndex = 0
            verify(history.current !== null)
            window.backButton.clicked()
            compare(history.searchText, "bash")
            compare(history.appliedSearch, "bash")
            compare(history.currentIndex, -1)
        }

        function test_empty_history_is_safe() {
            backend.historyEntries = []
            wait(0)
            compare(history.rows.length, 0)
            compare(history.current, null)
            history.back()
            compare(history.currentIndex, -1)
        }

        function test_a_reload_that_drops_the_entry_clears_the_selection() {
            history.currentIndex = 3
            verify(history.current !== null)
            backend.historyEntries = [window.record("historyDone", 9)]
            wait(0)
            compare(history.currentIndex, -1)
            compare(history.current, null)
        }

        function test_the_list_takes_keyboard_after_back() {
            history.currentIndex = 0
            window.backButton.clicked()
            verify(window.list.activeFocus)
            keyClick(Qt.Key_Down)
            compare(history.currentIndex, 0)
            verify(history.current !== null)
        }
    }
}
