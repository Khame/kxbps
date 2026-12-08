// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// A button that hugs its label; the Breeze style sizes from the grid unit, not
// the text, which left a tall empty box with the font capped at 10 pt.
// Buttons are flat; the window is a tool, so a framed chip on every toolbar
// item is noise, not affordance, and the one accent action asks for a frame.

import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

QQC2.Button {
    // The style sizes the box from the grid unit and hands the application font;
    // a toolbar label a step below the body text reads better.
    font.pointSize: Math.max(8, Math.round(Kirigami.Theme.defaultFont.pointSize * 0.85))
    implicitHeight: Kirigami.Units.gridUnit * 1.6
    padding: Kirigami.Units.smallSpacing
    flat: true
    // One icon size for every control; the sidebar draws its own icons at
    // `iconSizes.small`, not the style's default.
    icon.width: Kirigami.Units.iconSizes.small
    icon.height: Kirigami.Units.iconSizes.small
}
