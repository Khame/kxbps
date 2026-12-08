import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../../qml/components"

Item {
    id: window
    width: 900
    height: 700

    QtObject {
        id: logSource
        property int count: 0
        property int failureRevision: 0
        property var rows: []

        function joinedText(timestamps) {
            return rows.map(function(row) {
                return timestamps ? row.stamp + " " + row.line : row.line
            }).join("\n")
        }

        function add(stamp, line) {
            rows.push({ stamp: stamp, line: line })
            count += 1
        }

        // One faiulre as recorded.
        function fail(stamp, summary) {
            add(stamp, "kxbps: " + summary)
            failureRevision += 1
        }

        function clear() {
            rows = []
            count = 0
        }
    }

    LogDrawer {
        id: drawer
        width: parent.width
        height: 320
        job: null
        lines: logSource
        expanded: true
        expandedHeight: 320
    }

    QtObject {
        id: wheelSource
        property int count: 0
        property var rows: []
        function joinedText(timestamps) {
            return rows.join("\n")
        }
        function add(line) {
            rows.push(line)
            count += 1
        }
    }

    LogView {
        id: wheelView
        y: 340
        width: 400
        height: 150
        lines: wheelSource
    }

    TextEdit {
        id: pasteProbe
        visible: false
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

    function seed() {
        logSource.clear()
        logSource.add("2026-12-04 13:45:01", "$ xbps-install -Su")
        logSource.add("13:45:02", "2 packages will be installed.")
        logSource.add("13:45:03", "[*] Downloading packages...")
        logSource.add("13:45:04", "done")
    }

    property var logArea: null
    property var logScroll: null
    property var copyAll: null
    property bool defaultTimestamps: true

    TestCase {
        name: "LogDrawer"
        when: windowShown

        function initTestCase() {
            window.defaultTimestamps = drawer.timestamps
            window.logArea = window.findControl(drawer,
                (c) => c.readOnly === true && c.selectByMouse === true
                       && c.selectedText !== undefined)
            window.logScroll = window.findControl(drawer,
                (c) => c.contentY !== undefined && c.contentHeight !== undefined
                       && c.flickableDirection !== undefined)
            window.copyAll = window.findControl(drawer,
                (c) => c.caption === i18nd("kxbps", "Copy to clipboard"))
            verify(window.logArea !== null)
            verify(window.logScroll !== null)
            verify(window.copyAll !== null)
        }

        function init() {
            window.seed()
            drawer.timestamps = true
            window.logArea.deselect()
            window.logScroll.following = true
            window.logScroll.contentY = 0
            wait(0)
        }

        function selectRows(startText, endText) {
            const start = window.logArea.positionToRectangle(
                window.logArea.text.indexOf(startText))
            const end = window.logArea.positionToRectangle(
                window.logArea.text.indexOf(endText) + endText.length)
            mousePress(window.logArea, start.x + 1, start.y + start.height / 2)
            mouseMove(window.logArea, end.x, end.y + end.height / 2)
            mouseRelease(window.logArea, end.x, end.y + end.height / 2)
            wait(10)
        }

        function resetWheel(count) {
            wheelView.cancelFollow()
            wheelSource.rows = []
            wheelSource.count = 0
            for (let i = 0; i < count; i++) {
                wheelSource.add("line " + i)
            }
            wheelView.height = 150
            wheelView.contentY = 0
            wheelView.textArea.deselect()
            wait(10)
        }

        function test_timestamps_default_off() {
            verify(!window.defaultTimestamps)
        }

        function test_text_keeps_order_and_timestamps() {
            compare(window.logArea.text, logSource.joinedText(true))
            compare(drawer.copyText(), logSource.joinedText(true))
            verify(window.logArea.text.indexOf("2026-12-04 13:45:01") === 0)
            verify(window.logArea.text.indexOf("13:45:04 done") > 0)
        }

        function test_timestamps_toggle_is_immediate_and_keeps_rows() {
            const count = logSource.count
            drawer.timestamps = false
            compare(window.logArea.text, logSource.joinedText(false))
            drawer.timestamps = true
            compare(window.logArea.text, logSource.joinedText(true))
            compare(logSource.count, count)
        }

        function test_toggling_timestamps_keeps_selection_and_scroll() {
            for (let i = 0; i < 30; i++) {
                logSource.add("13:46:" + ("0" + i).slice(-2), "filler line")
            }
            wait(10)
            window.logScroll.contentY = window.logScroll.contentHeight - window.logScroll.height
            wait(10)
            const start = window.logArea.text.indexOf("13:46:28")
            const end = window.logArea.text.indexOf("13:46:29") + "13:46:29".length
            window.logArea.select(start, end)
            wait(10)
            const y = window.logScroll.contentY
            drawer.timestamps = false
            wait(10)
            compare(window.logScroll.contentY, y)
            verify(window.logArea.text.length > 0)
        }

        function test_body_font_is_fixed_and_body_sized() {
            compare(window.logArea.font.family, fixedFontFamily)
            compare(window.logArea.font.pointSize,
                    Kirigami.Theme.defaultFont.pointSize)
        }

        function test_mouse_selection_spans_rows() {
            selectRows("$ xbps-install", "done")
            verify(window.logArea.selectedText.indexOf("$ xbps-install") >= 0)
            verify(window.logArea.selectedText.indexOf("13:45:04") >= 0)
            verify(window.logArea.selectedText.indexOf("done") >= 0)
            verify(window.logArea.selectedText.indexOf("\n") >= 0)
        }

        function test_ctrl_c_copies_the_selection() {
            selectRows("$ xbps-install", "Downloading")
            const selected = window.logArea.selectedText
            verify(selected.length > 0)
            window.logArea.forceActiveFocus()
            keyClick(Qt.Key_C, Qt.ControlModifier)
            pasteProbe.text = ""
            pasteProbe.paste()
            compare(pasteProbe.text, selected)
        }

        function test_ctrl_c_copies_plain_text_when_off() {
            drawer.timestamps = false
            selectRows("$ xbps-install", "installed.")
            const selected = window.logArea.selectedText
            verify(selected.indexOf("2026-12-04") < 0)
            window.logArea.forceActiveFocus()
            keyClick(Qt.Key_C, Qt.ControlModifier)
            pasteProbe.text = ""
            pasteProbe.paste()
            compare(pasteProbe.text, selected)
        }

        function test_copy_all_keeps_order_and_timestamps() {
            window.copyAll.clicked()
            pasteProbe.text = ""
            pasteProbe.paste()
            compare(pasteProbe.text, logSource.joinedText(true))
        }

        function test_copy_all_without_timestamps() {
            drawer.timestamps = false
            window.copyAll.clicked()
            pasteProbe.text = ""
            pasteProbe.paste()
            compare(pasteProbe.text, logSource.joinedText(false))
        }

        function test_incoming_line_keeps_selection() {
            selectRows("$ xbps-install", "installed.")
            const start = window.logArea.selectionStart
            const end = window.logArea.selectionEnd
            const selected = window.logArea.selectedText
            logSource.add("13:46:00", "new line")
            wait(10)
            compare(window.logArea.selectionStart, start)
            compare(window.logArea.selectionEnd, end)
            compare(window.logArea.selectedText, selected)
            verify(window.logArea.text.indexOf("13:46:00 new line") > 0)
        }

        function test_incoming_line_keeps_scroll_position() {
            for (let i = 0; i < 30; i++) {
                logSource.add("13:46:" + ("0" + i).slice(-2), "filler line")
            }
            wait(10)
            mouseWheel(window.logScroll, window.logScroll.width / 2,
                       window.logScroll.height / 2, 0, 120)
            wait(20)
            verify(!window.logScroll.following, "a wheel stops following")
            verify(window.logScroll.contentY > 0, "the wheel moved up")
            const y = window.logScroll.contentY
            logSource.add("13:47:00", "another line")
            wait(10)
            compare(window.logScroll.contentY, y)
            verify(window.logScroll.contentHeight > window.logScroll.height)
        }

        function test_selection_survives_scrolling() {
            for (let i = 0; i < 30; i++) {
                logSource.add("13:46:" + ("0" + i).slice(-2), "filler line")
            }
            wait(10)
            selectRows("$ xbps-install", "installed.")
            const selected = window.logArea.selectedText
            window.logScroll.contentY = window.logScroll.contentHeight - window.logScroll.height
            wait(10)
            compare(window.logArea.selectedText, selected)
        }

        function test_a_selection_does_not_stop_following() {
            for (let i = 0; i < 30; i++) {
                logSource.add("13:46:" + ("0" + i).slice(-2), "filler line")
            }
            wait(10)
            const start = window.logArea.text.indexOf("13:46:28")
            const end = window.logArea.text.indexOf("13:46:29") + "13:46:29".length
            window.logArea.select(start, end)
            wait(10)
            const selected = window.logArea.selectedText
            for (let i = 0; i < 10; i++) {
                logSource.add("13:48:" + ("0" + i).slice(-2), "incoming line")
            }
            wait(20)
            compare(window.logArea.selectedText, selected)
            verify(window.logScroll.contentY + window.logScroll.height
                   >= window.logScroll.contentHeight - Kirigami.Units.gridUnit,
                   "the newest line stays in view")
        }

        function test_queued_follow_keeps_the_selection() {
            for (let i = 0; i < 30; i++) {
                logSource.add("13:46:" + ("0" + i).slice(-2), "filler line")
            }
            wait(10)
            logSource.add("13:49:00", "queued line")
            const start = window.logArea.text.indexOf("13:46:20")
            window.logArea.select(start, start + 8)
            const selected = window.logArea.selectedText
            wait(20)
            verify(selected.length > 0)
            compare(window.logArea.selectedText, selected)
            verify(window.logScroll.contentY + window.logScroll.height
                   >= window.logScroll.contentHeight - Kirigami.Units.gridUnit,
                   "the queued follow still lands")
        }

        function test_a_failure_opens_the_drawer_once() {
            drawer.expanded = false
            wait(0)
            verify(!drawer.expanded)
            logSource.fail("13:50:00", "xbps failed with exit code 2")
            wait(10)
            verify(drawer.expanded)
        }

        function test_the_wheel_scrolls_the_body() {
            resetWheel(40)
            verify(wheelView.contentHeight > wheelView.height, "the body must overflow")
            mouseWheel(wheelView, wheelView.width / 2, wheelView.height / 2, 0, -120)
            wait(20)
            verify(wheelView.contentY > 0, "the wheel must scroll the body")
        }

        function test_wheel_step_reads_angle_then_pixels() {
            compare(wheelView.wheelStep(-120, 0), -60)
            compare(wheelView.wheelStep(0, 12), 12)
            compare(wheelView.wheelStep(0, 0), 0)
        }

        function test_opening_a_long_log_waits_for_layout() {
            resetWheel(40)
            wheelView.height = 0
            wheelView.contentY = 0
            wait(10)
            wheelView.showLatest()
            wait(10)
            wheelView.height = 150
            wait(30)
            verify(wheelView.contentY + wheelView.height
                   >= wheelView.contentHeight - Kirigami.Units.gridUnit,
                   "the newest line must be in view after layout")
        }

        function test_opening_keeps_the_selection_and_shows_the_end() {
            resetWheel(40)
            wheelView.height = 0
            wheelView.contentY = 0
            wait(10)
            wheelView.showLatest()
            wheelView.textArea.select(0, 4)
            wheelView.height = 150
            wait(30)
            compare(wheelView.textArea.selectedText, "line")
            verify(wheelView.contentY + wheelView.height
                   >= wheelView.contentHeight - Kirigami.Units.gridUnit,
                   "opening shows the end and keeps the selection")
        }

        function test_pending_show_yields_to_manual_scroll() {
            resetWheel(40)
            wheelView.height = 0
            wheelView.contentY = 0
            wait(10)
            wheelView.showLatest()
            verify(wheelView.following)
            wheelView.height = 150
            mouseWheel(wheelView, wheelView.width / 2, wheelView.height / 2, 0, 120)
            wait(30)
            verify(!wheelView.following, "manual scroll wins over pending show")
            compare(wheelView.contentY, 0)
        }

        function test_a_finished_job_shows_the_end_despite_selection() {
            for (let i = 0; i < 40; i++) {
                logSource.add("13:46:00", "filler line " + i)
            }
            wait(10)
            const start = window.logArea.text.indexOf("filler line 10")
            window.logArea.select(start, start + 5)
            const selected = window.logArea.selectedText
            mouseWheel(window.logScroll, window.logScroll.width / 2,
                       window.logScroll.height / 2, 0, 120)
            wait(20)
            verify(!window.logScroll.following)
            window.logScroll.finish()
            wait(20)
            compare(window.logArea.selectedText, selected)
            verify(window.logScroll.contentY + window.logScroll.height
                   >= window.logScroll.contentHeight - Kirigami.Units.gridUnit,
                   "the end is shown after the job ends")
        }

        function test_the_scrollbar_shows_when_the_body_overflows() {
            resetWheel(40)
            wait(10)
            verify(wheelView.scrollBar.size < 1, "a long log overflows")
            resetWheel(2)
            wait(10)
            verify(wheelView.scrollBar.size >= 1, "a short log fits")
        }

        function test_a_failure_opens_on_its_own_line() {
            for (let i = 0; i < 40; i++) {
                logSource.add("13:46:00", "filler line " + i)
            }
            wait(10)
            drawer.expanded = false
            wait(10)
            logSource.fail("13:51:00", "xbps failed with exit code 2")
            wait(20)
            verify(drawer.expanded)
            verify(window.logScroll.contentY + window.logScroll.height
                   >= window.logScroll.contentHeight - Kirigami.Units.smallSpacing,
                   "the summary must be in view")
        }

        function test_a_closed_drawer_survives_further_lines() {
            logSource.fail("13:50:00", "xbps failed with exit code 2")
            wait(10)
            verify(drawer.expanded)
            drawer.toggleExpanded()
            verify(!drawer.expanded)
            logSource.add("13:50:01", "[*] transaction failed")
            logSource.add("13:50:02", "ERROR: could not lock database")
            wait(10)
            verify(!drawer.expanded)
        }

        function test_a_second_failure_opens_the_drawer_again() {
            logSource.fail("13:50:00", "xbps failed with exit code 2")
            wait(10)
            drawer.toggleExpanded()
            verify(!drawer.expanded)
            logSource.fail("13:51:00", "xbps failed with exit code 2")
            wait(10)
            verify(drawer.expanded)
            compare(logSource.count, 6, "two events, two rows")
        }

        function test_opening_does_not_touch_the_selection() {
            logSource.fail("13:50:00", "xbps failed with exit code 2")
            wait(10)
            selectRows("$ xbps-install", "installed.")
            const selected = window.logArea.selectedText
            drawer.toggleExpanded()
            logSource.fail("13:51:00", "another failure")
            wait(10)
            compare(window.logArea.selectedText, selected)
        }
    }
}
