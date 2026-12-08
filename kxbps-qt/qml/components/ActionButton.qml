// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// The one action button.
// Style draws fill and border.
// This fixes height, font, icon size.
// A KXbps glyph is optional.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

QQC2.Button {
    id: actionButton

    // The label; style paints it.
    // A glph or icon-only takes the row.
    property string caption: ""
    // A KXbps glyph, for example `Icons.log`.
    property string symbolName: ""
    // Icon only; `caption` stays the accessible name.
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

    // KXbps glyph draws its own row.
    // The SVG keeps `currentColor`.
    // No glyph: style paints caption and icon.
    contentItem: Loader {
        active: actionButton.symbolName.length > 0
        sourceComponent: symbolRow
    }

    Component {
        id: symbolRow

        RowLayout {
            spacing: Kirigami.Units.smallSpacing

            // Style centres icon and caption togetheer.
            // Spacers keep the glyph near the word.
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
