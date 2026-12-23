// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Thin host for the status strip and its log toggle.

import QtQuick

StatusStrip {
    id: strip

    property var root
    property var logDrawer

    onCancelRequested: {
        if (root.job !== null) {
            root.job.cancel()
        }
    }
    onLogToggleRequested: logDrawer.toggleExpanded()
}
