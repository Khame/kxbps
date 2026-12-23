// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Sidebar navigates, it does not decorate.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons
import "../Sections.js" as Sections
import "../Tint.js" as Tint

Rectangle {
    id: sidebar

    property var root
    property var installedBackend
    property var packagesView

    Layout.preferredWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
    Layout.minimumWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
    Layout.maximumWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
    Layout.fillHeight: true
    // Chrome colour, not data.
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    Kirigami.Theme.inherit: false
    color: Kirigami.Theme.backgroundColor

    // Separator follows the theme palette.
    Kirigami.Separator {
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Kirigami.Units.smallSpacing / 2
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: Kirigami.Units.smallSpacing
        anchors.rightMargin: Kirigami.Units.smallSpacing
        anchors.topMargin: Kirigami.Units.smallSpacing
        spacing: 0

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            text: i18nd("kxbps", "Filter")
            font.family: Kirigami.Theme.smallFont.family
            font.pixelSize: Kirigami.Theme.smallFont.pixelSize
            font.capitalization: Font.AllUppercase
            color: Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight
        }

        Repeater {
            model: root.filterEntries

            NavItem {
                required property var modelData
                Layout.fillWidth: true
                label: modelData.label
                iconName: modelData.icon
                badgeText: modelData.token === "updates" && installedBackend.updatesCount > 0
                           ? String(installedBackend.updatesCount)
                           : (modelData.token === "queued" && installedBackend.queueCount > 0
                              ? String(installedBackend.queueCount)
                              : (modelData.token === "orphans" && root.orphansCount > 0
                                 ? String(root.orphansCount) : ""))
                badgeAlert: modelData.alert === true
                highlighted: root.section === Sections.packages
                             && installedBackend.packages.filter === modelData.token
                onClicked: {
                    root.selectFilter(modelData.token)
                    if (modelData.focusSearch === true) {
                        packagesView.focusSearch()
                    }
                }
            }
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
        }

        Item {
            Layout.fillHeight: true
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            text: i18nd("kxbps", "Tools")
            font.family: Kirigami.Theme.smallFont.family
            font.pixelSize: Kirigami.Theme.smallFont.pixelSize
            font.capitalization: Font.AllUppercase
            color: Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight
        }

        NavItem {
            Layout.fillWidth: true
            label: i18nd("kxbps", "Mirrors")
            iconName: Icons.mirrors
            highlighted: root.section === Sections.mirrors
            onClicked: root.section = Sections.mirrors
        }

        NavItem {
            Layout.fillWidth: true
            label: i18nd("kxbps", "Repositories")
            iconName: Icons.repositories
            highlighted: root.section === Sections.repositories
            onClicked: root.section = Sections.repositories
        }

        NavItem {
            Layout.fillWidth: true
            label: i18nd("kxbps", "History")
            iconName: Icons.history
            highlighted: root.section === Sections.history
            onClicked: root.section = Sections.history
        }

        NavItem {
            Layout.fillWidth: true
            label: i18nd("kxbps", "Help")
            iconName: Icons.help
            highlighted: root.section === Sections.help
            onClicked: root.section = Sections.help
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
        }

        // Settings sits at the bottom.
        NavItem {
            Layout.fillWidth: true
            label: i18nd("kxbps", "Settings")
            iconName: Icons.settings
            highlighted: root.section === Sections.settings
            onClicked: root.section = Sections.settings
        }

        // Architecture is missing; show the read.
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.smallSpacing
            Layout.margins: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.smallSpacing

            Rectangle {
                Layout.preferredWidth: Kirigami.Units.smallSpacing * 1.5
                Layout.preferredHeight: Kirigami.Units.smallSpacing * 1.5
                radius: Layout.preferredWidth / 2
                color: installedBackend.error.length > 0 ? Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                                                         : Kirigami.Theme.positiveTextColor
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: i18nd("kxbps", "Void Linux")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
                elide: Text.ElideRight
            }
        }
    }
}
