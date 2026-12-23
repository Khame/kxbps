// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Thin host for the restart prompt and its quit wiring.

import QtQuick

RestartDialog {
    id: dialog

    property var windowRoot

    onRestartRequested: {
        // Flag first, or closing hides it.
        windowRoot.quitting = true
        Qt.quit()
    }
}
