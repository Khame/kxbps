// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// The ressize bar.

import QtQuick
import org.kde.kirigami as Kirigami

MouseArea {
    id: grip

    property var packagesView
    property string column
    property real value: 0
    property real minimum: Kirigami.Units.gridUnit * 5
    property real maximum: Kirigami.Units.gridUnit * 20
    property string nextColumn: ""
    property real nextValue: 0
    property real nextMinimum: Kirigami.Units.gridUnit * 5
    property real nextMaximum: Kirigami.Units.gridUnit * 20
    property real startWidth: 0
    property real startNextWidth: 0
    property real startX: 0

    width: packagesView.gutter
    height: parent === null ? 0 : parent.height
    z: 5
    hoverEnabled: true
    // Or the Flickable takes the drag.
    preventStealing: true
    cursorShape: Qt.SplitHCursor

    // A separator, not an accent.
    Kirigami.Separator {
        anchors.centerIn: parent
        width: Kirigami.Units.smallSpacing / 2
        height: parent.height * 0.8
        visible: !grip.containsMouse && !grip.pressed
    }

    // The accent appeears under the pointer.
    Rectangle {
        anchors.centerIn: parent
        width: Kirigami.Units.smallSpacing / 2
        height: parent.height * 0.8
        visible: grip.containsMouse || grip.pressed
        color: Kirigami.Theme.highlightColor
    }

    onPressed: (mouse) => {
        startWidth = value
        startNextWidth = nextValue
        startX = mapToItem(packagesView, mouse.x, mouse.y).x
    }
    onPositionChanged: (mouse) => {
        if (!pressed) {
            return
        }
        const dx = mapToItem(packagesView, mouse.x, mouse.y).x - startX
        packagesView.resizeColumns(column, nextColumn,
                           startWidth, startNextWidth, dx,
                           minimum, maximum, nextMinimum, nextMaximum)
    }
}
