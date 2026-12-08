// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The one dialog footer: the same padding, spacing and right alignment for every
// dialog. The buttons are `ActionButton`s, so a dialog action looks like every
// other button in the window.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

QQC2.Control {
    id: footer

    default property alias content: row.data
    padding: Kirigami.Units.largeSpacing

    contentItem: RowLayout {
        id: row
        spacing: Kirigami.Units.smallSpacing
    }
}
