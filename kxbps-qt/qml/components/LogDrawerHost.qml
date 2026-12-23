// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Thin host for the collapsible xbps log.

import QtQuick

LogDrawer {
    id: drawer

    property var root
    property var installedBackend
    property var prefsBackend

    job: root.job
    lines: installedBackend.checkLog
    timestamps: prefsBackend.logTimestamps
}
