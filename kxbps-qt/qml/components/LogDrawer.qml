// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Collapsible xbps log.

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
    /// One session log.
    property var lines
    property bool timestamps: false
    property bool expanded: false
    // User-dragged height.
    property real expandedHeight: Kirigami.Units.gridUnit * 10

    readonly property bool hasJob: job !== null && job !== undefined
    readonly property bool hasLines: lines !== null && lines !== undefined
                                     && lines.count > 0
    // Header height follows button.
    readonly property real headerHeight: Kirigami.Units.gridUnit * 2.2
                                          + Kirigami.Units.smallSpacing * 2
    // Collapsed takes no room.
    readonly property real collapsedHeight: 0
    readonly property real maximumHeight: Math.min(Kirigami.Units.gridUnit * 18,
                                                   (Window.window ? Window.window.height : Kirigami.Units.gridUnit * 36) * 0.6)
    // Header stays visible.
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

    // Restore readable body.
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

    // Opens on the failure line.
    function expandToLatest() {
        if (expanded) {
            return
        }
        expand()
        if (logView) {
            logView.showLatest()
        }
    }

    // A failure opens once.
    Connections {
        target: drawer.lines
        ignoreUnknownSignals: true
        function onFailureRevisionChanged() {
            drawer.expandToLatest()
        }
    }

    // A finished job shows the end.
    Connections {
        target: drawer.job
        ignoreUnknownSignals: true
        function onDoneChanged() {
            if (drawer.job !== null && drawer.job !== undefined
                    && drawer.job.done && logView) {
                logView.finish()
            }
        }
    }

    // Copy all text.
    function copyText() {
        return logView ? logView.copyText() : ""
    }

    QQC2.ItemDelegate {
        id: header
        anchors.left: parent.left
        anchors.right: parent.right
        // Header sits at bottom edge.
        anchors.bottom: parent.bottom
        height: drawer.headerHeight
        visible: drawer.expanded
        leftPadding: Kirigami.Units.largeSpacing
        rightPadding: Kirigami.Units.largeSpacing
        // Header fits the button.
        topPadding: Kirigami.Units.smallSpacing
        bottomPadding: Kirigami.Units.smallSpacing

        Accessible.role: Accessible.Button
        Accessible.name: i18nd("kxbps", "Log")

        // Flat header row.
        background: Rectangle {
            color: header.hovered
                   ? Tint.wash(Kirigami.Theme.highlightColor, Tint.hover)
                   : "transparent"
        }

        // Avoid double toggle.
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

            ActionButton {
                caption: i18nd("kxbps", "Copy to clipboard")
                icon.name: "edit-copy-symbolic"
                visible: drawer.hasLines
                // Keep focus on the window.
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
        // Platform double-click interval.
        interval: Qt.application.styleHints.mouseDoubleClickInterval
        onTriggered: drawer.toggleExpanded()
    }

    // Resize handle.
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

            // Scene cooordinates.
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
                // Only drags open.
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

        QQC2.Label {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 2
            visible: !drawer.hasLines
            text: i18nd("kxbps", "Nothing has run yet.")
            color: Kirigami.Theme.disabledTextColor
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
        }

        LogView {
            id: logView
            anchors.fill: parent
            anchors.margins: Kirigami.Units.smallSpacing
            visible: drawer.hasLines
            lines: drawer.lines
            timestamps: drawer.timestamps
        }
    }

    // Hidden clipboard helper.
    TextEdit {
        id: logClipboard
        visible: false
        readOnly: true
    }
}
