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

    function longRecord() {
        const items = []
        const names = []
        for (let i = 0; i < 40; i++) {
            const name = "package-" + i
            names.push(name)
            items.push({ name: name, action: "install", to: "1.0_" + i })
        }
        return {
            startedAt: 5,
            durationMs: 120000,
            installs: 40,
            updates: 0,
            removals: 0,
            result: "historyDone",
            exitCode: 0,
            commands: ["xbps-install -S -y " + names.join(" ")],
            itemsJson: JSON.stringify(items)
        }
    }

    function emptyRecord() {
        return {
            startedAt: 6,
            durationMs: 0,
            installs: 0,
            updates: 0,
            removals: 0,
            result: "historyDone",
            exitCode: 0,
            commands: [],
            itemsJson: "[]"
        }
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

    function findDetail() {
        return window.findControl(history, (c) => c.visible
            && c.flickableDirection !== undefined
            && c.contentY !== undefined
            && c.contentHeight !== undefined)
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
            window.backButton = window.findControl(history,
                (c) => c.caption === i18nd("kxbps", "Back"))
            verify(window.list !== null)
            verify(window.backButton !== null)
        }

        function init() {
            window.width = 900
            window.height = 700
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

        function test_clicking_a_row_opens_the_detail() {
            wait(0)
            const delegate = window.list.itemAtIndex(0)
            verify(delegate !== null)
            mouseClick(delegate)
            wait(0)
            compare(history.currentIndex, 0)
            verify(history.current !== null)
        }

        function test_opening_the_detail_focuses_it() {
            backend.historyEntries = [window.longRecord()]
            wait(0)
            history.currentIndex = 0
            wait(50)
            const detail = window.findDetail()
            verify(detail.activeFocus, "the detail must take focus")
            keyClick(Qt.Key_Down)
            wait(20)
            verify(detail.contentY > 0, "keys must scroll after opening")
        }

        function test_keys_scroll_without_detail_focus() {
            backend.historyEntries = [window.longRecord()]
            wait(0)
            history.currentIndex = 0
            wait(50)
            const detail = window.findDetail()
            window.backButton.forceActiveFocus()
            detail.contentY = 0
            keyClick(Qt.Key_End)
            wait(20)
            verify(detail.contentY > 0, "End must scroll without detail focus")
        }

        function test_a_long_detail_scrolls_with_wheel_and_keys() {
            backend.historyEntries = [window.longRecord()]
            wait(0)
            history.currentIndex = 0
            wait(50)
            const detail = window.findDetail()
            verify(detail !== null)
            verify(detail.contentHeight > detail.height, "the detail must overflow")
            const label = window.findControl(detail, (c) => c.text !== undefined
                                             && c.text.indexOf("package-0") === 0)
            verify(label !== null)
            detail.contentY = 0
            wait(0)
            mouseWheel(label, label.width / 2, label.height / 2, 0, -120)
            wait(20)
            verify(detail.contentY > 0, "the wheel must scroll the detail")
            detail.contentY = 0
            detail.forceActiveFocus()
            keyClick(Qt.Key_Down)
            wait(20)
            verify(detail.contentY > 0, "Down must scroll the detail")
            keyClick(Qt.Key_End)
            wait(20)
            verify(detail.contentY + detail.height >= detail.contentHeight - 1,
                   "End must reach the end of the detail")
        }

        function test_the_last_package_is_reachable() {
            backend.historyEntries = [window.longRecord()]
            wait(0)
            history.currentIndex = 0
            wait(50)
            const detail = window.findDetail()
            verify(detail !== null)
            detail.contentY = detail.contentHeight - detail.height
            wait(20)
            const last = window.findControl(detail, (c) => c.text !== undefined
                                             && c.text.indexOf("package-39") === 0)
            verify(last !== null, "the last package row exists")
            const pos = last.mapToItem(detail, 0, 0)
            verify(pos.y >= -1)
            verify(pos.y + last.height <= detail.height + 1,
                   "the last package must be inside the viewport")
        }

        function test_resizing_keeps_the_detail_reachable() {
            backend.historyEntries = [window.longRecord()]
            wait(0)
            history.currentIndex = 0
            wait(50)
            const detail = window.findDetail()
            window.height = 360
            wait(20)
            verify(detail.contentHeight > detail.height)
            detail.contentY = detail.contentHeight - detail.height
            wait(20)
            const last = window.findControl(detail, (c) => c.text !== undefined
                                             && c.text.indexOf("package-39") === 0)
            verify(last !== null)
            const pos = last.mapToItem(detail, 0, 0)
            verify(pos.y >= -1)
            verify(pos.y + last.height <= detail.height + 1)
        }

        function test_a_long_command_wraps() {
            backend.historyEntries = [window.longRecord()]
            wait(0)
            history.currentIndex = 0
            wait(50)
            const detail = window.findDetail()
            const command = window.findControl(detail, (c) => c.text !== undefined
                                                && c.text.indexOf("xbps-install") === 0)
            verify(command !== null)
            compare(command.wrapMode, Text.WrapAnywhere)
            verify(command.lineCount > 1, "the long command must wrap")
            verify(command.width <= detail.width)
        }

        function test_an_empty_detail_is_usable() {
            backend.historyEntries = [window.emptyRecord()]
            wait(0)
            history.currentIndex = 0
            wait(50)
            verify(history.current !== null)
            verify(window.backButton.visible)
            const detail = window.findDetail()
            verify(detail !== null)
            verify(detail.contentHeight <= detail.height + 1)
            window.backButton.clicked()
            compare(history.currentIndex, -1)
            verify(window.list.activeFocus)
        }
    }
}
