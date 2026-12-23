// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Thin host for the About dialog and its backend bindings.

import QtQuick

AboutDialog {
    id: dialog

    property var appBackend

    version: dialog.appBackend ? dialog.appBackend.version() : ""
    qtVersion: dialog.appBackend ? dialog.appBackend.qtVersion() : ""
    kfVersion: dialog.appBackend ? dialog.appBackend.kfVersion() : ""
    platformName: dialog.appBackend ? dialog.appBackend.platformName() : ""
    librariesText: dialog.appBackend ? dialog.appBackend.librariesText() : ""
}
