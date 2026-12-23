// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// One mirror row.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import "../Tint.js" as Tint
import org.kde.ki18n 1.0

QQC2.ItemDelegate {
    id: delegate

    property var mirrorBackend
    /// View owns column widths.
    property var columns

    readonly property bool selected: model.url === mirrorBackend.currentMirror
    // Base URLs end in one slash.
    readonly property bool inUse: mirrorBackend.systemMirror.length > 0
                                  && model.url === mirrorBackend.systemMirror

    // Same row height as package table.
    height: Kirigami.Units.gridUnit * 2
    implicitHeight: height
    // Gutter matches package checkbox cell.
    leftPadding: Kirigami.Units.gridUnit * 2
    rightPadding: Kirigami.Units.largeSpacing
    topPadding: 0
    bottomPadding: 0
    // No highlight band aross row.
    background: Rectangle {
        color: delegate.selected
               ? Tint.wash(Kirigami.Theme.highlightColor, Tint.selection)
               : (delegate.hovered
                  ? Tint.wash(Kirigami.Theme.highlightColor, Tint.hover)
                  : "transparent")

        // Accent bar on leading edge.
        Rectangle {
            visible: delegate.selected
            anchors.left: parent.left
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            width: Kirigami.Units.smallSpacing / 2
            color: Kirigami.Theme.highlightColor
        }

        // Theme hairline between rows.
        Kirigami.Separator {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
        }
    }

    Accessible.role: Accessible.RadioButton
    Accessible.name: model.country.length > 0
                     ? i18nd("kxbps", "%1, %2", model.name, model.country)
                     : model.name
    Accessible.checked: delegate.selected
    // Badges read with the row.
    Accessible.description: {
        let parts = []
        if (delegate.selected) {
            parts.push(i18nd("kxbps", "Selected"))
        }
        if (delegate.inUse) {
            parts.push(i18nd("kxbps", "In use"))
        }
        parts.push(delegate.stateText(model.state, model.errorKey))
        return parts.join(", ")
    }

    // Row selects; Apply changes machine.
    onClicked: mirrorBackend.currentMirror = model.url

    function latencyText(state, ms) {
        return state === "ok" ? i18nd("kxbps", "%1 ms", ms) : ""
    }

    function stateText(state, errorKey) {
        switch (state) {
        case "idle":
            return i18nd("kxbps", "Not probed")
        case "running":
            return i18nd("kxbps", "Probing")
        case "ok":
            return i18nd("kxbps", "OK")
        }
        switch (errorKey) {
        case "plainHttp":
            return i18nd("kxbps", "Plain HTTP is not probed")
        case "timeout":
            return i18nd("kxbps", "Timed out")
        case "noResponse":
            return i18nd("kxbps", "No response")
        }
        return i18nd("kxbps", "Failed")
    }

    contentItem: RowLayout {
        spacing: Kirigami.Units.largeSpacing

        // Name and county on one line.
        RowLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            // Nested laoyut grows with children.
            Layout.maximumWidth: Number.POSITIVE_INFINITY
            spacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                text: model.name
                font.bold: true
                elide: Text.ElideRight
            }

            // Country follows name, not right edge.
            QQC2.Label {
                Layout.fillWidth: true
                text: model.country
                visible: text.length > 0
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
                elide: Text.ElideRight
            }
        }

        // The address xbps would be pointed at.
        QQC2.Label {
            Layout.preferredWidth: columns.addressWidth
            Layout.minimumWidth: columns.addressWidth
            Layout.maximumWidth: columns.addressWidth
            text: model.url
            color: Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight

            HoverHandler {
                id: addressHover
            }

            QQC2.ToolTip.visible: addressHover.hovered
            QQC2.ToolTip.text: model.url
            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
        }

        QQC2.Label {
            Layout.preferredWidth: columns.regionWidth
            Layout.minimumWidth: columns.regionWidth
            Layout.maximumWidth: columns.regionWidth
            // Region tokens are data, not UI copy.
            text: model.region
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.disabledTextColor
        }

        // Tier token, same as xmirror.
        QQC2.Label {
            Layout.preferredWidth: columns.tierWidth
            Layout.minimumWidth: columns.tierWidth
            Layout.maximumWidth: columns.tierWidth
            text: "T" + model.tier
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.disabledTextColor
        }

        Item {
            Layout.preferredWidth: columns.stateWidth
            Layout.minimumWidth: columns.stateWidth
            Layout.maximumWidth: columns.stateWidth
            Layout.fillHeight: true
            clip: true

            RowLayout {
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                spacing: Kirigami.Units.smallSpacing

                // State first, then badges.
                Rectangle {
                    implicitWidth: stateLabel.implicitWidth + Kirigami.Units.smallSpacing * 2
                    implicitHeight: stateLabel.implicitHeight + Kirigami.Units.smallSpacing
                    radius: height / 2
                    color: Kirigami.Theme.alternateBackgroundColor
                    border.width: 1
                    border.color: model.state === "fail" ? Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                                                         : Kirigami.Theme.disabledTextColor

                    QQC2.Label {
                        id: stateLabel
                        anchors.centerIn: parent
                        text: delegate.stateText(model.state, model.errorKey)
                        font: Kirigami.Theme.smallFont
                        color: model.state === "fail" ? Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                                                      : (model.state === "ok" ? Kirigami.Theme.positiveTextColor
                                                                              : Kirigami.Theme.disabledTextColor)
                    }
                }

                QQC2.Label {
                    visible: delegate.selected
                    text: i18nd("kxbps", "Selected")
                    font: Kirigami.Theme.smallFont
                    color: Kirigami.Theme.highlightColor
                }

                QQC2.Label {
                    visible: delegate.inUse
                    text: i18nd("kxbps", "In use")
                    font: Kirigami.Theme.smallFont
                    color: Kirigami.Theme.positiveTextColor
                }
            }
        }

        // Measured latency beside state.
        QQC2.Label {
            // Width matches the heading.
            Layout.preferredWidth: columns.latencyWidth
            Layout.minimumWidth: columns.latencyWidth
            Layout.maximumWidth: columns.latencyWidth
            horizontalAlignment: Text.AlignRight
            text: delegate.latencyText(model.state, model.latencyMs)
        }

    }
}
