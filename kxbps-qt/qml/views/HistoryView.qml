// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The transactions that ran, newest first: what changed, how it ended and what
// the commands were.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../components"

Item {
    id: view

    property var installedBackend
    property bool active: false

    property string searchText: ""
    property string appliedSearch: ""

    // The store keeps the oldest first; the page reads like a log, newest on top.
    readonly property var rows: {
        const all = installedBackend === null
                    ? [] : installedBackend.historyEntries.slice().reverse()
        const needle = appliedSearch.toLowerCase()
        if (needle.length === 0) {
            return all
        }
        return all.filter(row => view.matches(row, needle))
    }
    readonly property bool broken: installedBackend !== null && installedBackend.historyBroken
    property int currentIndex: -1
    readonly property var current: currentIndex >= 0 && currentIndex < rows.length
                                   ? rows[currentIndex] : null

    // A row matches on what the user can name it by: a package or a command.
    function matches(row, needle) {
        if (row.commands.some(line => line.toLowerCase().indexOf(needle) >= 0)) {
            return true
        }
        return JSON.parse(row.itemsJson).some(item =>
            item.name.toLowerCase().indexOf(needle) >= 0)
    }

    function resultText(key) {
        switch (key) {
        case "historyFailed":
            return i18nd("kxbps", "Failed")
        case "historyCancelled":
            return i18nd("kxbps", "Cancelled")
        case "historyTimedOut":
            return i18nd("kxbps", "Timed out")
        }
        return i18nd("kxbps", "Done")
    }

    function resultColor(key) {
        switch (key) {
        case "historyFailed":
            return Kirigami.Theme.negativeTextColor
        case "historyTimedOut":
            return Kirigami.Theme.negativeTextColor
        case "historyCancelled":
            return Kirigami.Theme.disabledTextColor
        }
        return Kirigami.Theme.positiveTextColor
    }

    function actionText(key) {
        switch (key) {
        case "install":
            return i18nd("kxbps", "Install")
        case "remove":
            return i18nd("kxbps", "Remove")
        case "update":
            return i18nd("kxbps", "Update")
        case "reinstall":
            return i18nd("kxbps", "Reinstall")
        }
        return key
    }

    // ISO order reads the same in every locale and sorts as text.
    function dateText(milliseconds) {
        return Qt.formatDateTime(new Date(milliseconds), "yyyy-MM-dd HH:mm")
    }

    function durationText(milliseconds) {
        return (milliseconds / 1000).toFixed(1) + " s"
    }

    readonly property var packages: current === null ? [] : JSON.parse(current.itemsJson)

    onAppliedSearchChanged: currentIndex = -1
    onSearchTextChanged: searchDebounce.restart()
    onRowsChanged: {
        // Reload clears the detail.
        currentIndex = -1
        Qt.callLater(function() {
            view.currentIndex = -1
        })
    }
    onCurrentChanged: {
        if (current === null) {
            return
        }
        detailScroll.contentY = 0
        Qt.callLater(function() {
            if (view.current !== null) {
                detailScroll.forceActiveFocus()
            }
        })
    }

    function back() {
        currentIndex = -1
        list.forceActiveFocus()
    }

    Shortcut {
        sequence: "Escape"
        enabled: view.active && view.current !== null
        onActivated: view.back()
    }

    Shortcut {
        sequence: "Up"
        enabled: view.active && view.current !== null
        onActivated: detailScroll.scrollBy(-Kirigami.Units.gridUnit * 2)
    }

    Shortcut {
        sequence: "Down"
        enabled: view.active && view.current !== null
        onActivated: detailScroll.scrollBy(Kirigami.Units.gridUnit * 2)
    }

    Shortcut {
        sequence: "PgUp"
        enabled: view.active && view.current !== null
        onActivated: detailScroll.scrollBy(-detailScroll.height)
    }

    Shortcut {
        sequence: "PgDown"
        enabled: view.active && view.current !== null
        onActivated: detailScroll.scrollBy(detailScroll.height)
    }

    Shortcut {
        sequence: "Home"
        enabled: view.active && view.current !== null
        onActivated: detailScroll.contentY = 0
    }

    Shortcut {
        sequence: "End"
        enabled: view.active && view.current !== null
        onActivated: detailScroll.contentY = Math.max(0, detailScroll.contentHeight
                                                      - detailScroll.height)
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        QQC2.TextField {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: view.current === null
            placeholderText: i18nd("kxbps", "Search packages or commands…")
            text: view.searchText
            onTextChanged: view.searchText = text
        }

        // The column titles carry the meaning of the three numbers; a header
        // word per column beats a legend under the table.
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.largeSpacing
            visible: view.current === null

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 9
                text: i18nd("kxbps", "Date")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }
            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                horizontalAlignment: Text.AlignRight
                text: i18nd("kxbps", "Install")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }
            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                horizontalAlignment: Text.AlignRight
                text: i18nd("kxbps", "Update")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }
            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                horizontalAlignment: Text.AlignRight
                text: i18nd("kxbps", "Remove")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }
            QQC2.Label {
                Layout.fillWidth: true
                text: i18nd("kxbps", "Result")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }
            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                horizontalAlignment: Text.AlignRight
                text: i18nd("kxbps", "Duration")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            visible: view.current === null
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: view.broken && view.current === null
            text: i18nd("kxbps", "The history file could not be read; the list starts empty.")
            color: Kirigami.Theme.negativeTextColor
            wrapMode: Text.WordWrap
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: view.current === null && view.rows.length === 0 && !view.broken
            text: view.appliedSearch.length === 0 ? i18nd("kxbps", "No transactions yet.")
                                                  : i18nd("kxbps", "Nothing matches.")
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            color: Kirigami.Theme.disabledTextColor
        }

        ListView {
            id: list

            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: view.current === null && view.rows.length > 0
            clip: true
            activeFocusOnTab: true
            model: view.rows
            currentIndex: view.currentIndex
            onCurrentIndexChanged: view.currentIndex = currentIndex

            delegate: QQC2.ItemDelegate {
                id: row

                required property int index
                required property var modelData

                width: list.width
                highlighted: ListView.isCurrentItem
                onClicked: view.currentIndex = row.index

                contentItem: RowLayout {
                    spacing: Kirigami.Units.largeSpacing

                    QQC2.Label {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 9
                        text: view.dateText(row.modelData.startedAt)
                    }
                    QQC2.Label {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                        horizontalAlignment: Text.AlignRight
                        text: row.modelData.installs
                        color: row.modelData.installs > 0 ? Kirigami.Theme.textColor
                                                          : Kirigami.Theme.disabledTextColor
                    }
                    QQC2.Label {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                        horizontalAlignment: Text.AlignRight
                        text: row.modelData.updates
                        color: row.modelData.updates > 0 ? Kirigami.Theme.textColor
                                                         : Kirigami.Theme.disabledTextColor
                    }
                    QQC2.Label {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                        horizontalAlignment: Text.AlignRight
                        text: row.modelData.removals
                        color: row.modelData.removals > 0 ? Kirigami.Theme.textColor
                                                          : Kirigami.Theme.disabledTextColor
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        text: view.resultText(row.modelData.result)
                        color: view.resultColor(row.modelData.result)
                        elide: Text.ElideRight
                    }
                    QQC2.Label {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                        horizontalAlignment: Text.AlignRight
                        text: view.durationText(row.modelData.durationMs)
                        color: Kirigami.Theme.disabledTextColor
                    }
                }
            }
        }

        // The detail replaces the list.
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: view.current !== null
            spacing: 0

            onVisibleChanged: {
                if (visible) {
                    Qt.callLater(function() {
                        if (view.current !== null) {
                            detailScroll.forceActiveFocus()
                        }
                    })
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                Layout.topMargin: Kirigami.Units.smallSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing

                ActionButton {
                    caption: i18nd("kxbps", "Back")
                    icon.name: "go-previous"
                    onClicked: view.back()
                }

                Item {
                    Layout.fillWidth: true
                }
            }

            Kirigami.Separator {
                Layout.fillWidth: true
            }

            Flickable {
                id: detailScroll

                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: width
                contentHeight: detailContent.implicitHeight
                              + Kirigami.Units.largeSpacing * 2
                flickableDirection: Flickable.VerticalFlick
                boundsBehavior: Flickable.StopAtBounds
                activeFocusOnTab: true
                focus: view.current !== null

                function scrollBy(dy) {
                    contentY = Math.max(0, Math.min(contentHeight - height,
                                                    contentY + dy))
                }

                Keys.onPressed: (event) => {
                    switch (event.key) {
                    case Qt.Key_Up:
                        scrollBy(-Kirigami.Units.gridUnit * 2)
                        break
                    case Qt.Key_Down:
                        scrollBy(Kirigami.Units.gridUnit * 2)
                        break
                    case Qt.Key_PageUp:
                        scrollBy(-height)
                        break
                    case Qt.Key_PageDown:
                        scrollBy(height)
                        break
                    case Qt.Key_Home:
                        contentY = 0
                        break
                    case Qt.Key_End:
                        contentY = Math.max(0, contentHeight - height)
                        break
                    default:
                        return
                    }
                    event.accepted = true
                }

                QQC2.ScrollBar.vertical: QQC2.ScrollBar {
                }

                TapHandler {
                    onTapped: detailScroll.forceActiveFocus()
                }

                ColumnLayout {
                    id: detailContent

                    x: Kirigami.Units.largeSpacing
                    y: Kirigami.Units.largeSpacing
                    width: detailScroll.width - Kirigami.Units.largeSpacing * 2
                    spacing: Kirigami.Units.smallSpacing

                    WheelHandler {
                        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                        onWheel: (event) => {
                            const step = event.angleDelta.y !== 0
                                         ? event.angleDelta.y / 2 : event.pixelDelta.y
                            if (step === 0) {
                                return
                            }
                            detailScroll.scrollBy(-step)
                            event.accepted = true
                        }
                    }

                    QQC2.Label {
                        visible: view.current !== null && view.current.commands.length > 0
                        text: i18nd("kxbps", "Commands")
                        font: Kirigami.Theme.smallFont
                        color: Kirigami.Theme.disabledTextColor
                    }

                    Repeater {
                        model: view.current === null ? [] : view.current.commands

                        QQC2.Label {
                            required property var modelData
                            Layout.fillWidth: true
                            text: modelData
                            font.family: fixedFontFamily
                            wrapMode: Text.WrapAnywhere
                        }
                    }

                    QQC2.Label {
                        Layout.topMargin: Kirigami.Units.smallSpacing
                        visible: view.current !== null && view.packages.length > 0
                        text: i18nd("kxbps", "Packages")
                        font: Kirigami.Theme.smallFont
                        color: Kirigami.Theme.disabledTextColor
                    }

                    Repeater {
                        model: view.packages

                        QQC2.Label {
                            required property var modelData
                            Layout.fillWidth: true
                            text: modelData.name + " · " + view.actionText(modelData.action)
                                  + (modelData.from ? "  " + modelData.from : "")
                                  + (modelData.to ? " → " + modelData.to : "")
                            wrapMode: Text.Wrap
                        }
                    }
                }
            }
        }
    }

    // Typing narrows the list once the pattern settles, like the package list.
    Timer {
        id: searchDebounce
        interval: 200
        onTriggered: view.appliedSearch = view.searchText
    }
}
