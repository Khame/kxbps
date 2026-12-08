// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// One entry of the navigation sidebar; a plain `QQC2.ItemDelegate` whose own
// `highlighted` background uses the theme highlight, so selection follows the
// palette in light and dark mode.

// The sidebar is navigation, not decoration; the row carries the icon, label
// and counter a navigation row needs, and `compact` is the icon-less variant.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import "../Tint.js" as Tint

QQC2.ItemDelegate {
    id: item

    property string label
    // A KXbps symbolic icon name, without the prefix and suffix; empty draws no
    // icon.
    property string iconName: ""
    // The counters are only interesting when non-zero, so an empty string
    // hides the badge instead of reserving room for a "0".
    property string badgeText: ""
    property bool badgeAlert: false
    // A flat row: no icon, small font, for a value the sidebar only reports.
    property bool compact: false
    // A row that reports state instead of navigating: no hover, no accent.
    property bool muted: false

    implicitHeight: item.compact ? Kirigami.Units.gridUnit * 1.5
                                : Kirigami.Units.gridUnit * 2
    leftPadding: Kirigami.Units.largeSpacing
    rightPadding: Kirigami.Units.largeSpacing

    Accessible.role: Accessible.PageTab
    Accessible.name: item.label
    Accessible.selected: item.highlighted

    // The default delegate background reads as a raised control; a navigation
    // entry is a flat bar with an accent when current.
    background: Rectangle {
        color: item.highlighted && !item.muted
               ? Tint.wash(Kirigami.Theme.highlightColor, Tint.selection)
               : (item.hovered && !item.muted
                  ? Tint.wash(Kirigami.Theme.highlightColor, Tint.hover)
                  : "transparent")
    }

    contentItem: RowLayout {
        spacing: Kirigami.Units.smallSpacing

        // The accent bar of the current entry, on the window edge; the same
        // signal the highlight colour gives.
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
            color: item.badgeAlert ? Kirigami.Theme.negativeTextColor
                                   : Kirigami.Theme.disabledTextColor
        }
    }
}
