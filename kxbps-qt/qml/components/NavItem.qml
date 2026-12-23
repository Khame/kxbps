// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// One sidebar entry, a plian `ItemDelegate`.
// Highlight uses the theme colour.

// Navigation, not decoraiton.
// Icon, label, counter; `compact` drops the icon.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import "../Tint.js" as Tint

QQC2.ItemDelegate {
    id: item

    property string label
    // KXbps icon name; empty draws nothing.
    property string iconName: ""
    // Empty string hides the badge.
    property string badgeText: ""
    property bool badgeAlert: false
    // Flat row: no icon, small font.
    property bool compact: false
    // Reports state: no hover, no accent.
    property bool muted: false

    implicitHeight: item.compact ? Kirigami.Units.gridUnit * 1.5
                                : Kirigami.Units.gridUnit * 2
    leftPadding: Kirigami.Units.largeSpacing
    rightPadding: Kirigami.Units.largeSpacing

    Accessible.role: Accessible.PageTab
    Accessible.name: item.label
    Accessible.selected: item.highlighted

    // Default background looks raised.
    // Navigation is flat, with an accent.
    background: Rectangle {
        color: item.highlighted && !item.muted
               ? Tint.wash(Kirigami.Theme.highlightColor, Tint.selection)
               : (item.hovered && !item.muted
                  ? Tint.wash(Kirigami.Theme.highlightColor, Tint.hover)
                  : "transparent")
    }

    contentItem: RowLayout {
        spacing: Kirigami.Units.smallSpacing

        // Accent bar on the current entry.
        // Same signal as the highight colour.
        Rectangle {
            visible: item.highlighted && !item.muted
            Layout.preferredWidth: Math.round(Kirigami.Units.smallSpacing / 2)
            Layout.fillHeight: true
            Layout.leftMargin: -item.leftPadding
            color: Kirigami.Theme.highlightColor
        }

        KxbpsIcon {
            visible: !item.compact && item.iconName.length > 0
            Layout.preferredWidth: Kirigami.Units.iconSizes.small
            Layout.preferredHeight: Kirigami.Units.iconSizes.small
            symbolicName: item.iconName
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: item.label
            elide: Text.ElideRight
            font: item.compact ? Kirigami.Theme.smallFont : Kirigami.Theme.defaultFont
            color: item.muted ? Kirigami.Theme.disabledTextColor
                              : Kirigami.Theme.textColor
        }

        QQC2.Label {
            visible: item.badgeText.length > 0
            text: item.badgeText
            font: Kirigami.Theme.smallFont
            color: item.badgeAlert ? Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                                   : Kirigami.Theme.disabledTextColor
        }
    }
}
