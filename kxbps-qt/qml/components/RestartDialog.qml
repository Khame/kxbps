// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// One prompt per installed version.

import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0

Kirigami.Dialog {
    id: dialog

    property var installedBackend

    signal restartRequested

    title: i18nd("kxbps", "KXbps was updated")
    preferredWidth: Kirigami.Units.gridUnit * 26
    padding: Kirigami.Units.largeSpacing

    // Closing counts as "Later".
    onClosed: dialog.recordLater()

    function recordLater() {
        if (installedBackend !== null) {
            installedBackend.dismissRestart()
        }
    }

    function restart() {
        if (installedBackend === null || !installedBackend.restartNow()) {
            return
        }
        close()
        restartRequested()
    }

    footer: DialogFooter {
        Item {
            Layout.fillWidth: true
        }

        ActionButton {
            caption: i18nd("kxbps", "Later")
            onClicked: dialog.reject()
        }

        ActionButton {
            caption: i18nd("kxbps", "Restart now")
            onClicked: dialog.restart()
        }
    }
}
