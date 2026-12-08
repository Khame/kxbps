// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Wspólna stopka wszystkich dialogów.
// Same padding, spacing and right alignment.
// Buttons are `ActionButton`s.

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
