// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The collapsible, resizable `xbps` log below the status strip; lines are raw
// output, untranslated except the header and state word.
//
// A plain Item and a MouseArea rather than `SplitView`: one split, handle
// clamps to the window so the package list never disappears.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import "../Tint.js" as Tint
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons

Item {
    id: drawer

    property var job
    /// The lines the update checks printed; a check has no job, so its output
    /// arrives here and the drawer shows it until a transaction exists.
    property var checkLines
    property bool expanded: false
    // The height the user dragged to; collapsed and clamped by the properties
    // below; not persisted.
    property real expandedHeight: Kirigami.Units.gridUnit * 10

    readonly property bool hasJob: job !== null
    readonly property bool hasLines: hasJob
                                      || (checkLines !== null && checkLines.count > 0)
    // The bar's height is the button plus one padding step above and below; a
    // round grid unit left it clipped.
    readonly property real headerHeight: Kirigami.Units.gridUnit * 1.6
                                          + Kirigami.Units.smallSpacing * 2
    // Collapsed, the drawer takes no room; the window's app bar carries the
    // toggle.
    readonly property real collapsedHeight: 0
    readonly property real maximumHeight: Math.min(Kirigami.Units.gridUnit * 18,
                                                   (Window.window ? Window.window.height : Kirigami.Units.gridUnit * 36) * 0.6)
    // The layout sizes the drawer from these, so the bar stays on screen when
    // the window is too short for the log body; the body gives way, not the
    // control.
    Layout.minimumHeight: expanded ? headerHeight : 0

    readonly property string stateWord: {
        if (!hasJob) {
            return i18nd("kxbps", "idle")
        }
        if (!job.done) {
            return i18nd("kxbps", "running")
        }
        if (job.failed) {
            return i18nd("kxbps", "failed")
        }
        return job.cancelled ? i18nd("kxbps", "cancelled") : i18nd("kxbps", "finished")
    }

    implicitHeight: expanded ? Math.max(headerHeight, Math.min(expandedHeight, maximumHeight))
                             : 0

    // Dragging to the minimum leaves `expandedHeight` at the header height;
    // expanding again restores a readable body, not just flips the flag.
    function expand() {
        if (expandedHeight <= collapsedHeight) {
            expandedHeight = Kirigami.Units.gridUnit * 10
        }
        expanded = true
    }

    function toggleExpanded() {
        if (expanded) {
            expanded = false
        } else {
            expand()
        }
    }

    // What "copy" hands over: the lines the list shows, as text; the model has
    // no change signal, so the text is read at the click.
    function copyText() {
        const model = drawer.hasJob ? drawer.job.lines : drawer.checkLines
        return model === null || model === undefined ? "" : model.joinedText()
    }

    QQC2.ItemDelegate {
        id: header
        anchors.left: parent.left
        anchors.right: parent.right
        // The drawer grows upward from the bottom edge, so its bar belongs at
        // that edge; the log opens above the control that opened it.
        anchors.bottom: parent.bottom
        height: drawer.headerHeight
        visible: drawer.expanded
        leftPadding: Kirigami.Units.largeSpacing
        rightPadding: Kirigami.Units.largeSpacing
        // The bar's height is the button plus these two steps; the style's
        // padding was larger than the room left for the control.
        topPadding: Kirigami.Units.smallSpacing
        bottomPadding: Kirigami.Units.smallSpacing

        Accessible.role: Accessible.Button
        Accessible.name: i18nd("kxbps", "Log")

        // The drawer header is part of the log surface, not a raised control;
        // the same flat row the sidebar uses.
        background: Rectangle {
            color: header.hovered
                   ? Tint.wash(Kirigami.Theme.highlightColor, Tint.hover)
                   : "transparent"
        }

        // A single click toggles after the double-click interval, so a double
        // click does not toggle twice.
        onClicked: toggleTimer.restart()
        onDoubleClicked: {
            toggleTimer.stop()
            drawer.toggleExpanded()
        }

        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing

            KxbpsIcon {
                Layout.preferredWidth: Kirigami.Units.iconSizes.small
                Layout.preferredHeight: Kirigami.Units.iconSizes.small
                symbolicName: Icons.log
            }

            QQC2.Label {
                text: i18nd("kxbps", "Log")
                font.bold: true
            }

            QQC2.Label {
                Layout.fillWidth: true
                text: drawer.stateWord
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }

            DenseButton {
                text: i18nd("kxbps", "Copy to clipboard")
                icon.name: "edit-copy-symbolic"
                visible: drawer.hasLines
                // The drawer opens with no transaction behind it; the button
                // must not take focus from the window when it appears.
                focusPolicy: Qt.TabFocus
                activeFocusOnTab: true
                onClicked: {
                    logClipboard.text = drawer.copyText()
                    logClipboard.selectAll()
                    logClipboard.copy()
                }
            }

            QQC2.Label {
                text: drawer.expanded ? i18nd("kxbps", "Hide") : i18nd("kxbps", "Show")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }
        }
    }

    Timer {
        id: toggleTimer
        // The platform's own double-click window, so a single click does not
        // fire a toggle mid-double-click.
        interval: Qt.application.styleHints.mouseDoubleClickInterval
        onTriggered: drawer.toggleExpanded()
    }

    // The resize handle on the top edge: dragging up shows more log, dragging
    // down hides it; double-click the header to toggle.
    Rectangle {
        id: handle
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        height: Kirigami.Units.smallSpacing
        color: Kirigami.Theme.alternateBackgroundColor
        visible: drawer.expanded
        z: 2

        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            height: 1
            color: Kirigami.Theme.disabledTextColor
        }

        MouseArea {
            id: dragArea
            anchors.fill: parent
            cursorShape: Qt.SizeVerCursor
            preventStealing: true

            // Scene coordinates: the handle moves up as the drawer grows, so
            // comparing local `mouse.y` would move the edge at half the cursor's
            // speed and detach it from the pointer.
            property real startSceneY: 0
            property real startHeight: 0

            onPressed: (mouse) => {
                dragArea.startSceneY = dragArea.mapToItem(null, mouse.x, mouse.y).y
                dragArea.startHeight = drawer.expanded ? drawer.expandedHeight : drawer.collapsedHeight
            }
            onPositionChanged: (mouse) => {
                if (!dragArea.pressed) {
                    return
                }
                const delta = dragArea.startSceneY - dragArea.mapToItem(null, mouse.x, mouse.y).y
                // A click without movement must not open the drawer; only a
                // drag up from the collapsed state does.
                if (delta <= 0 && !drawer.expanded) {
                    return
                }
                const next = Math.max(drawer.collapsedHeight,
                                      Math.min(drawer.maximumHeight, dragArea.startHeight + delta))
                drawer.expandedHeight = next
                drawer.expanded = next > drawer.collapsedHeight
            }
        }
    }

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.bottom: header.top
        visible: drawer.expanded
        clip: true
        color: Kirigami.Theme.alternateBackgroundColor

        // The drawer opens before any transaction ran; an inert control reads
        // as broken, so it says why it is empty.
        QQC2.Label {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 2
            visible: !drawer.hasLines
            text: i18nd("kxbps", "No transaction has run in this session yet.")
            color: Kirigami.Theme.disabledTextColor
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
        }

        ListView {
            id: logList
            anchors.fill: parent
            anchors.margins: Kirigami.Units.smallSpacing
            visible: drawer.hasLines
            clip: true
            model: drawer.hasJob ? drawer.job.lines : drawer.checkLines

            // Follows the last line until the user scrolls up, then stays put;
            // scrolling back to the end resumes.
            property bool follow: true

            // An immediate scroll stops one line short; one event-loop turn is
            // enough.
            onCountChanged: Qt.callLater(logList.positionViewAtEnd)
            onContentHeightChanged: if (logList.follow) Qt.callLater(logList.positionViewAtEnd)
            onMovementEnded: logList.follow = logList.atYEnd

            delegate: QQC2.Label {
                width: logList.width
                text: model.line
                font.family: "monospace"
                elide: Text.ElideRight
            }
        }
    }

    // QML has no clipboard API; a hidden TextEdit is what the About dialog uses
    // for the same job.
    TextEdit {
        id: logClipboard
        visible: false
        readOnly: true
    }
}
