// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// One box, full-height bars.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0

Item {
    id: listBox

    property var packagesView
    readonly property alias listView: list
    readonly property alias scrollBar: listBar

    Layout.fillWidth: true
    Layout.fillHeight: true
    Layout.minimumHeight: 0
    visible: !packagesView.queueMode

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // The header is a fixed sibling.
        Item {
            id: headerRow
            Layout.fillWidth: true
            Layout.rightMargin: packagesView.listScrollBarSpace
            Layout.preferredHeight: packagesView.headerHeight

            Rectangle {
                anchors.fill: parent
                color: Kirigami.Theme.alternateBackgroundColor
            }

            Kirigami.Separator {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
            }

            RowLayout {
                anchors.fill: parent
                // Must match the delegate's insets.
                anchors.leftMargin: Kirigami.Units.mediumSpacing
                anchors.rightMargin: Kirigami.Units.mediumSpacing
                spacing: packagesView.gutter

                // The header needs the checkbox width.
                Item {
                    Layout.preferredWidth: packagesView.checkWidth
                    Layout.minimumWidth: packagesView.checkWidth
                    Layout.maximumWidth: packagesView.checkWidth
                }

                QQC2.Label {
                    Layout.preferredWidth: packagesView.effectiveNameWidth
                    Layout.minimumWidth: packagesView.effectiveNameWidth
                    Layout.maximumWidth: packagesView.effectiveNameWidth
                    rightPadding: Kirigami.Units.smallSpacing
                    text: i18nd("kxbps", "Package")
                    font.bold: true
                    color: Kirigami.Theme.disabledTextColor
                    elide: Text.ElideRight

                    MouseArea {
                        anchors.fill: parent
                        onClicked: {
                            const already = packagesView.packages.sort === "name"
                            packagesView.packages.sort = "name"
                            packagesView.packages.sortDescending = already
                                                           ? !packagesView.packages.sortDescending : false
                        }
                    }
                }

                QQC2.Label {
                    visible: packagesView.rowLayout === PackageDelegate.Wide
                    Layout.preferredWidth: packagesView.descriptionWidth
                    Layout.minimumWidth: packagesView.descriptionWidth
                    Layout.maximumWidth: packagesView.descriptionWidth
                    rightPadding: Kirigami.Units.smallSpacing
                    text: i18nd("kxbps", "Description")
                    font.bold: true
                    color: Kirigami.Theme.disabledTextColor
                    elide: Text.ElideRight
                }

                QQC2.Label {
                    visible: packagesView.rowLayout !== PackageDelegate.Narrow
                    Layout.preferredWidth: packagesView.installedWidth
                    Layout.minimumWidth: packagesView.installedWidth
                    Layout.maximumWidth: packagesView.installedWidth
                    horizontalAlignment: Text.AlignRight
                    text: i18nd("kxbps", "Installed")
                    font.bold: true
                    color: Kirigami.Theme.disabledTextColor
                    rightPadding: Kirigami.Units.smallSpacing
                }

                QQC2.Label {
                    visible: packagesView.showAvailable
                    Layout.preferredWidth: packagesView.availableColumnWidth
                    Layout.minimumWidth: packagesView.availableColumnWidth
                    Layout.maximumWidth: packagesView.availableColumnWidth
                    horizontalAlignment: Text.AlignRight
                    text: i18nd("kxbps", "Available")
                    font.bold: true
                    color: Kirigami.Theme.disabledTextColor
                    rightPadding: Kirigami.Units.smallSpacing
                }

                QQC2.Label {
                    visible: packagesView.rowLayout !== PackageDelegate.Narrow
                    Layout.preferredWidth: packagesView.sizeWidth
                    Layout.minimumWidth: packagesView.sizeWidth
                    Layout.maximumWidth: packagesView.sizeWidth
                    horizontalAlignment: Text.AlignRight
                    text: i18nd("kxbps", "Size")
                    font.bold: true
                    color: Kirigami.Theme.disabledTextColor
                    // A word needs a small inset.
                    rightPadding: Kirigami.Units.smallSpacing

                    // The model sorts every candidate.
                    MouseArea {
                        anchors.fill: parent
                        onClicked: {
                            const already = packagesView.packages.sort === "size"
                            packagesView.packages.sort = "size"
                            packagesView.packages.sortDescending = already
                                                           ? !packagesView.packages.sortDescending : true
                        }
                    }
                }

                QQC2.Label {
                    visible: packagesView.rowLayout === PackageDelegate.Wide
                    Layout.preferredWidth: packagesView.downloadWidth
                    Layout.minimumWidth: packagesView.downloadWidth
                    Layout.maximumWidth: packagesView.downloadWidth
                    horizontalAlignment: Text.AlignRight
                    text: i18nd("kxbps", "Download")
                    font.bold: true
                    color: Kirigami.Theme.disabledTextColor
                    rightPadding: Kirigami.Units.smallSpacing
                }

            }
        }

        // One grid for header and list.
        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            clip: true
            model: packagesView.packages
            currentIndex: -1
            // Arrow keys move the selection.
            onCurrentItemChanged: packagesView.select(currentItem)
            Keys.onDeletePressed: packagesView.removeSelectedFromQueue()
            // A reset drops the current row.
            onCountChanged: {
                if (currentIndex >= count) {
                    currentIndex = -1
                }
            }
            QQC2.ScrollBar.vertical: QQC2.ScrollBar {
                id: listBar
                policy: QQC2.ScrollBar.AsNeeded
            }


            delegate: PackageDelegate {
                width: list.width - packagesView.listScrollBarSpace
                installedBackend: packagesView.installedBackend
                layout: packagesView.rowLayout
                checkWidth: packagesView.checkWidth
                gutter: packagesView.gutter
                nameWidth: packagesView.effectiveNameWidth
                descriptionWidth: packagesView.descriptionWidth
                installedWidth: packagesView.installedWidth
                availableColumnWidth: packagesView.availableColumnWidth
                showAvailable: packagesView.showAvailable
                sizeWidth: packagesView.sizeWidth
                downloadWidth: packagesView.downloadWidth
                selected: packagesView.selectedName === packageName
                          && packagesView.selectedPkgver === packagePkgver
                onClicked: {
                    packagesView.select(this)
                    list.currentIndex = index
                }
            }

            // The empty state stays centred.
            ColumnLayout {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.largeSpacing * 2
                visible: packagesView.packages.count === 0
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Icon {
                    source: "settings"
                    isMask: true
                    color: Kirigami.Theme.disabledTextColor
                    implicitWidth: Kirigami.Units.iconSizes.medium
                    implicitHeight: Kirigami.Units.iconSizes.medium
                    Layout.alignment: Qt.AlignHCenter
                    visible: packagesView.listLoading
                    Accessible.ignored: true

                    RotationAnimator on rotation {
                        running: parent.visible
                        from: 0
                        to: 360
                        duration: 2500
                        loops: Animation.Infinite
                    }
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    color: Kirigami.Theme.disabledTextColor
                    text: packagesView.listLoading
                          ? (packagesView.packages.search.length > 0
                             ? i18nd("kxbps", "Searching the repositories…")
                             : i18nd("kxbps", "Loading the package list…"))
                          : packagesView.emptyText()
                }
            }
        }

    }

    // One bar per column edge.
    Item {
        id: gripLayer
        anchors.top: parent.top
        anchors.left: parent.left
        width: packagesView.tableWidth
        height: packagesView.headerHeight
        z: 10

        Repeater {
            // A fixed list, so bars persist.
            model: ["name", "description", "installed", "available", "size"]

            ColumnGrip {
                packagesView: listBox.packagesView
                readonly property var self: listBox.packagesView.columnInfo(modelData)
                readonly property var neighbour: listBox.packagesView.nextColumnInfo(modelData)

                visible: self !== null
                x: listBox.packagesView.columnEdge(modelData) - width / 2
                column: modelData
                value: self === null ? 0 : self.width
                minimum: self === null ? 0 : self.minimum
                maximum: self === null ? 0 : self.maximum
                nextColumn: neighbour === null ? "" : neighbour.key
                nextValue: neighbour === null ? 0 : neighbour.width
                nextMinimum: neighbour === null ? 0 : neighbour.minimum
                nextMaximum: neighbour === null ? 0 : neighbour.maximum
            }
        }
    }
}
