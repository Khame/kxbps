// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Footer: what the list shows.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons

ColumnLayout {
    id: footer

    property var view
    property var detailsDrawer

    Layout.fillWidth: true
    spacing: 0

    Kirigami.Separator {
        Layout.fillWidth: true
    }

    QQC2.Label {
        Layout.fillWidth: true
        Layout.leftMargin: Kirigami.Units.largeSpacing
        Layout.rightMargin: Kirigami.Units.largeSpacing
        Layout.topMargin: Kirigami.Units.smallSpacing
        Layout.bottomMargin: Kirigami.Units.smallSpacing
        text: view.footerText()
        color: Kirigami.Theme.disabledTextColor
        elide: Text.ElideRight
    }

    // The check runs on this page.
    RowLayout {
        visible: view.packages !== null && view.packages.filter === "updates"
        Layout.rightMargin: Kirigami.Units.largeSpacing
        Layout.topMargin: Kirigami.Units.smallSpacing
        Layout.bottomMargin: Kirigami.Units.smallSpacing
        spacing: Kirigami.Units.smallSpacing

        QQC2.BusyIndicator {
            visible: view.installedBackend.checking
            running: view.installedBackend.checking
            implicitWidth: Kirigami.Units.gridUnit * 1.5
            implicitHeight: Kirigami.Units.gridUnit * 1.5
        }

        ActionButton {
            enabled: !view.installedBackend.checking && !view.busy
            icon.name: Icons.refresh
            caption: view.installedBackend.checking
                     ? i18nd("kxbps", "Checking for updates…")
                     : i18nd("kxbps", "Check for updates")
            Accessible.name: i18nd("kxbps", "Check for updates")
            onClicked: {
                // The sync writes the index.
                view.syncStarted(view.installedBackend.syncIndexes())
            }
        }
    }

    // Narrow: facts open from a strip.
    QQC2.ItemDelegate {
        Layout.fillWidth: true
        visible: view.narrowDetails
        onClicked: detailsDrawer.open()

        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: i18nd("kxbps", "Details of %1", view.selectedName)
                elide: Text.ElideRight
            }

            QQC2.Label {
                text: i18nd("kxbps", "Show")
                color: Kirigami.Theme.disabledTextColor
            }
        }
    }
}
