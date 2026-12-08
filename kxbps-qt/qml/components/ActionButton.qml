// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The one action button: the details pane's native KDE button, shared by every
// page. The style draws the fill and the border from the Button palette; this
// component only fixes the height, the font, the icon size and the optional
// KXbps glyph, so a button looks the same wherever it is used.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

QQC2.Button {
    id: actionButton

    // The label. The KDE style paints it, unless a KXbps glyph or an icon-only
    // button takes the content row.
    property string caption: ""
    // A glyph from the KXbps set, for example `Icons.log`.
    property string symbolName: ""
    // The style draws the icon alone; `caption` stays the accessible name.
    property bool iconOnly: false

    Kirigami.Theme.colorSet: Kirigami.Theme.Button
    Kirigami.Theme.inherit: false

    implicitHeight: Kirigami.Units.gridUnit * 2.2
    padding: Kirigami.Units.smallSpacing
    flat: false
    font: Kirigami.Theme.defaultFont
    display: iconOnly ? QQC2.AbstractButton.IconOnly
                      : QQC2.AbstractButton.TextBesideIcon

    text: (iconOnly || symbolName.length > 0) ? "" : caption
    Accessible.name: caption
    icon.width: Kirigami.Units.iconSizes.small
    icon.height: Kirigami.Units.iconSizes.small

    // A glyph from the KXbps set draws its own row: a `QQuickIcon` from a file
    // keeps the SVG's `currentColor`. With no glyph the Loader stays empty and
    // the style paints the caption and the icon, as it does for every button.
    contentItem: Loader {
        active: actionButton.symbolName.length > 0
        sourceComponent: symbolRow
    }

    Component {
        id: symbolRow

        RowLayout {
            spacing: Kirigami.Units.smallSpacing

            // The style centres the icon and the caption as one pair; two
            // spacers do the same here, so the glyph stays next to the word
            // instead of drifting to the edge.
            Item {
                Layout.fillWidth: true
            }

            KxbpsIcon {
                Layout.preferredWidth: Kirigami.Units.iconSizes.small
                Layout.preferredHeight: Kirigami.Units.iconSizes.small
                symbolicName: actionButton.symbolName
                color: actionButton.enabled ? Kirigami.Theme.textColor
                                            : Kirigami.Theme.disabledTextColor
            }

            QQC2.Label {
                text: actionButton.caption
                font: Kirigami.Theme.defaultFont
                color: actionButton.enabled ? Kirigami.Theme.textColor
                                            : Kirigami.Theme.disabledTextColor
                elide: Text.ElideRight
            }

            Item {
                Layout.fillWidth: true
            }
        }
    }
}
