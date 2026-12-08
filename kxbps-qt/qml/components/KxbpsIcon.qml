// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Ikona z zestawu KXbps.
// One glyph from the KXbps set.
// Colour comes from Kirigami.

import QtQuick
import org.kde.kirigami as Kirigami

Kirigami.Icon {
    id: root

    // A name from `packaging/icons/actions`.
    // For example `installed` or `log`.
    property string symbolicName: ""

    source: symbolicName.length > 0
            ? "qrc:/qt/qml/org/kde/kxbps/icons/actions/kxbps-" + symbolicName + "-symbolic.svg"
            : ""
    isMask: true
    color: Kirigami.Theme.textColor
}
