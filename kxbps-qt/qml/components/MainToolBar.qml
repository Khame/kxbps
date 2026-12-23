// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// A toolbar only where it acts.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons
import "../Sections.js" as Sections

Rectangle {
    id: toolbar

    property var root
    property var installedBackend
    property var packagesView
    property var packageFileDialog
    property var mirrorBackend
    property var mirrorsView

    readonly property alias searchField: toolbarSearch

    Layout.fillWidth: true
    visible: root.section === Sections.packages || root.section === Sections.mirrors
    implicitHeight: toolbarLayout.implicitHeight
                    + Kirigami.Units.smallSpacing * 2
    // Toolbar is chrome.
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    Kirigami.Theme.inherit: false
    color: Kirigami.Theme.backgroundColor

    Kirigami.Separator {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
    }

    RowLayout {
        id: toolbarLayout
        anchors.fill: parent
        anchors.leftMargin: Kirigami.Units.largeSpacing
        anchors.rightMargin: Kirigami.Units.largeSpacing
        anchors.topMargin: Kirigami.Units.smallSpacing
        anchors.bottomMargin: Kirigami.Units.smallSpacing
        spacing: Kirigami.Units.smallSpacing

        // No menu; the siddebar navigates.
        ActionButton {
            icon.name: Icons.refresh
            caption: i18nd("kxbps", "Refresh")
            Accessible.name: i18nd("kxbps", "Refresh")
            enabled: !installedBackend.loading
            // Sync asks for the password.
            visible: !(installedBackend.packages
                      && installedBackend.packages.filter === "updates")
            onClicked: root.refreshAll()
        }

        Kirigami.SearchField {
            id: toolbarSearch
            Layout.fillWidth: true
            Layout.minimumWidth: Kirigami.Units.gridUnit * 6
            // The pattern belongs to packages.
            visible: root.section === Sections.packages
            placeholderText: i18nd("kxbps", "Search packages…")
            text: packagesView.searchText
            onTextChanged: packagesView.searchText = text
            onAccepted: packagesView.submitSearch()
        }

        // One group, one spacing.
        RowLayout {
            visible: root.section === Sections.packages
            Layout.alignment: Qt.AlignVCenter
            spacing: Kirigami.Units.smallSpacing

            // Below 60 gu, icons only.
            ActionButton {
                // Orphans queue removal, not update.
                visible: installedBackend.packages !== null
                         && installedBackend.packages.filter === "orphans"
                caption: i18nd("kxbps", "Mark all for removal")
                display: root.narrow ? QQC2.AbstractButton.IconOnly
                                     : QQC2.AbstractButton.TextBesideIcon
                Accessible.name: i18nd("kxbps", "Mark all for removal")
                icon.name: "checkmark"
                enabled: root.orphansToQueue > 0
                onClicked: installedBackend.queueAllOrphans()
            }

            ActionButton {
                // Updates owns this gesture.
                visible: installedBackend.packages !== null
                         && installedBackend.packages.filter === "updates"
                caption: i18nd("kxbps", "Mark all upgrades")
                display: root.narrow ? QQC2.AbstractButton.IconOnly
                                     : QQC2.AbstractButton.TextBesideIcon
                Accessible.name: i18nd("kxbps", "Mark all upgrades")
                icon.name: "checkmark"
                enabled: installedBackend.updatesCount > 0
                onClicked: installedBackend.queueAllUpdates()
            }

            // The queue page owns the pikcer.
            ActionButton {
                visible: installedBackend.packages !== null
                         && installedBackend.packages.filter === "queued"
                enabled: installedBackend.packages !== null
                         && !installedBackend.loading
                         && !root.jobRunning
                caption: i18nd("kxbps", "Install from file…")
                display: root.narrow ? QQC2.AbstractButton.IconOnly
                                     : QQC2.AbstractButton.TextBesideIcon
                Accessible.name: i18nd("kxbps", "Install a package from a file")
                icon.name: Icons.file
                onClicked: packageFileDialog.open()
            }

            ActionButton {
                caption: i18nd("kxbps", "Unmark all")
                display: root.narrow ? QQC2.AbstractButton.IconOnly
                                     : QQC2.AbstractButton.TextBesideIcon
                Accessible.name: i18nd("kxbps", "Unmark all")
                icon.name: Icons.clear
                enabled: installedBackend.queueCount > 0
                onClicked: installedBackend.clearQueue()
            }

            // Accent action: opens the dry run.
            ActionButton {
                caption: installedBackend.queueCount > 0
                         ? i18ndp("kxbps", "Apply (%1)", "Apply (%1)", installedBackend.queueCount)
                         : i18nd("kxbps", "Apply")
                icon.name: Icons.apply
                // Frame separates the accent action.
                flat: false
                highlighted: installedBackend.queueCount > 0
                enabled: installedBackend.queueCount > 0
                         && !root.operationRunning
                onClicked: root.reviewQueue()
            }
        }

        // No search here; stretch the row.
        Item {
            Layout.fillWidth: true
            visible: root.section === Sections.mirrors
        }

        RowLayout {
            visible: root.section === Sections.mirrors
            Layout.alignment: Qt.AlignVCenter
            spacing: Kirigami.Units.smallSpacing

            // Menu button: the native combo clips.
            ActionButton {
                id: regionFilter
                caption: {
                    const entries = mirrorsView.filterEntries()
                    const index = mirrorsView.filterIndex
                    return index >= 0 && index < entries.length
                           ? entries[index] + " \u25BE"
                           : "\u25BE"
                }
                // A filter, not an actin.
                Layout.rightMargin: Kirigami.Units.largeSpacing
                // Allign baselines, not boxes.
                Layout.alignment: Qt.AlignBaseline
                Accessible.name: i18nd("kxbps", "Mirror filter")
                onClicked: regionMenu.open()

                QQC2.Menu {
                    id: regionMenu
                    y: regionFilter.height
                    width: Math.max(regionFilter.width,
                                    Kirigami.Units.gridUnit * 9)

                    Repeater {
                        model: mirrorsView.filterEntries()

                        QQC2.MenuItem {
                            required property string modelData
                            required property int index
                            text: modelData
                            checkable: true
                            checked: index === mirrorsView.filterIndex
                            onTriggered: mirrorsView.applyFilter(index)
                        }
                    }
                }
            }

            // The batch covers visible rows.
            ActionButton {
                caption: i18nd("kxbps", "Check")
                Layout.alignment: Qt.AlignBaseline
                Accessible.name: i18nd("kxbps", "Check the listed mirrors")
                icon.name: "network-connect"
                enabled: !mirrorBackend.probing
                         && mirrorBackend.model.count > 0
                onClicked: mirrorBackend.probeAll()
            }

            // Root needs a confirmation first.
            ActionButton {
                caption: i18nd("kxbps", "Apply to system")
                Layout.alignment: Qt.AlignBaseline
                icon.name: Icons.apply
                // This one writes /etc/xbps.d.
                flat: false
                enabled: mirrorBackend.pending
                         && !mirrorBackend.probing
                         && !mirrorBackend.systemLoading
                         && !mirrorBackend.applyBusy
                         && mirrorBackend.helperReady
                onClicked: root.applySystemMirror()
            }
        }
    }
}
