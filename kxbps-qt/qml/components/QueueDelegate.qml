// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// One queue row: what Apply does.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import "../Tint.js" as Tint
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons

QQC2.ItemDelegate {
    id: row

    property var installedBackend

    // Real properties, not injected `model` bindiings.
    readonly property string packageName: model.name === undefined ? "" : model.name
    // Queue role is `action`, not `queuedAction`.
    // Same store, different row.
    readonly property string packageQueuedAction: model.action === undefined ? "" : model.action
    readonly property bool removal: row.packageQueuedAction === "remove"
    // From the read: version and bytes moved.
    readonly property string versionText: model.version !== undefined && model.version !== ""
                                           ? model.version : row.dash
    readonly property string sizeText: model.size !== undefined && model.size !== ""
                                       ? model.size : row.dash
    readonly property string actionWord: {
        switch (row.packageQueuedAction) {
        case "remove":
            return i18nd("kxbps", "Removal")
        case "update":
            return i18nd("kxbps", "Update")
        case "reinstall":
            return i18nd("kxbps", "Reinstall")
        }
        return i18nd("kxbps", "Installation")
    }
    // Minus leaves; plus arrives.
    readonly property string sign: row.removal ? "−" : "+"
    readonly property string dash: "—"

    implicitHeight: Kirigami.Units.gridUnit * 2.4
    height: implicitHeight
    leftPadding: Kirigami.Units.mediumSpacing
    rightPadding: Kirigami.Units.mediumSpacing
    topPadding: 0
    bottomPadding: 0

    Accessible.role: Accessible.ListItem
    Accessible.name: row.packageName
    Accessible.description: row.actionWord + " · " + row.versionText + " · " + row.sizeText
    background: Rectangle {
        color: row.hovered
               ? Tint.wash(Kirigami.Theme.highlightColor, Tint.hover)
               : "transparent"

        Kirigami.Separator {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
        }
    }

    contentItem: RowLayout {
        spacing: Kirigami.Units.largeSpacing

        QQC2.Label {
            // Fixed lane lines up the signs.
            Layout.preferredWidth: Kirigami.Units.gridUnit
            text: row.sign
            font.bold: true
            color: row.removal ? Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                               : Kirigami.Theme.positiveTextColor
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: row.packageName
            font.bold: true
            elide: Text.ElideRight
        }

        QQC2.Label {
            text: row.actionWord
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.disabledTextColor
        }

        QQC2.Label {
            Layout.preferredWidth: Kirigami.Units.gridUnit * 9
            horizontalAlignment: Text.AlignRight
            text: row.versionText
            elide: Text.ElideLeft
        }

        QQC2.Label {
            Layout.preferredWidth: Kirigami.Units.gridUnit * 6
            horizontalAlignment: Text.AlignRight
            text: row.sizeText
            elide: Text.ElideLeft
        }

        ActionButton {
            iconOnly: true
            caption: i18nd("kxbps", "Remove from the queue")
            icon.name: Icons.clear
            Accessible.name: i18nd("kxbps", "Remove %1 from the queue", row.packageName)
            onClicked: {
                if (row.installedBackend !== null && row.installedBackend !== undefined) {
                    row.installedBackend.removeQueued(row.packageName)
                }
            }
        }
    }
}
