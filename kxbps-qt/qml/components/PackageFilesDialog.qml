// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The list of files one package owns.
//
// `xbps-query -f` answers from the installed database and `-R -f` from the
// repository index on disk, so the list exists for a package that is not
// installed too, without a network round trip. The details pane has no room
// for a list this long — some packages own thousands of paths — so it opens
// here.
//
// The dialog is sized in grid units and capped against the window: it takes
// most of the window, never all of it, and scales with the font. Every answer
// comes from the backend's worker thread; nothing here invents a row while the
// read is in flight.
//
// The actions work on paths that exist: a repository package lists files the
// system does not hold, and opening one would fail in the handler after the
// click. Copying a path stays available either way, since it is only text.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0

QQC2.Dialog {
    id: dialog

    property var catalogBackend
    // The selected package as `name-version_revision`.
    property string packageName: ""
    // The name without the version, for the heading.
    property string packageLabel: ""

    // The rows the filter lets through. Recomputed when the backend answers or
    // the filter changes, never on every `ListView` rebind: a package like
    // linux-firmware has thousands of paths.
    property var shownFiles: []

    // Indices into `shownFiles`; the last one is the row the buttons act on.
    property var selected: []
    property int anchorIndex: -1
    // The sentence for an action that could not start, empty when none failed.
    property string actionError: ""

    title: i18nd("kxbps", "Package files")
    modal: true
    closePolicy: QQC2.Popup.CloseOnEscape | QQC2.Popup.CloseOnPressOutside
    // Centred over the window, not over the pane: the pane is short and the
    // dialog would inherit its height.
    parent: QQC2.Overlay.overlay
    anchors.centerIn: parent
    // Most of the window: the list is what the dialog is for. Still capped, so
    // the window behind stays visible and this never becomes a second window.
    width: Math.min(Kirigami.Units.gridUnit * 100,
                    parent ? parent.width * 0.9 : Kirigami.Units.gridUnit * 100)
    height: Math.min(Kirigami.Units.gridUnit * 48,
                     parent ? parent.height * 0.85 : Kirigami.Units.gridUnit * 48)
    padding: Kirigami.Units.largeSpacing

    // The key names the failure; the sentence for the read itself is the one
    // only this window can write.
    XbpsErrors { id: xbpsErrors }

    function errorText(key, args) {
        const shared = xbpsErrors.text(key, args)
        if (shared.length > 0) {
            return shared
        }
        return i18nd("kxbps", "Could not run the query: %1",
                     args.length > 0 ? args[0] : "")
    }

    function refilter() {
        const source = dialog.catalogBackend ? dialog.catalogBackend.files : []
        const needle = filterField.text.trim().toLowerCase()
        // A new row set makes the old indices meaningless.
        dialog.selected = []
        dialog.anchorIndex = -1
        if (needle.length === 0) {
            dialog.shownFiles = source
            return
        }
        const kept = []
        for (let i = 0; i < source.length; ++i) {
            if (source[i].toLowerCase().indexOf(needle) >= 0) {
                kept.push(source[i])
            }
        }
        dialog.shownFiles = kept
    }

    function currentPath() {
        if (dialog.selected.length === 0) {
            return ""
        }
        return dialog.shownFiles[dialog.selected[dialog.selected.length - 1]]
    }

    // Whether the row the buttons act on names a path that exists now.
    readonly property bool currentExists: {
        const path = dialog.currentPath()
        return path.length > 0 && dialog.catalogBackend
                && dialog.catalogBackend.fileExists(path)
    }

    function selectRow(index, ctrl, shift) {
        if (index < 0 || index >= dialog.shownFiles.length) {
            return
        }
        let next = dialog.selected.slice()
        if (shift && dialog.anchorIndex >= 0) {
            const first = Math.min(dialog.anchorIndex, index)
            const last = Math.max(dialog.anchorIndex, index)
            next = []
            for (let i = first; i <= last; ++i) {
                next.push(i)
            }
        } else if (ctrl) {
            const at = next.indexOf(index)
            if (at >= 0) {
                next.splice(at, 1)
            } else {
                next.push(index)
            }
            dialog.anchorIndex = index
        } else {
            next = [index]
            dialog.anchorIndex = index
        }
        dialog.selected = next
        dialog.actionError = ""
        fileList.currentIndex = index
    }

    function moveCurrent(delta) {
        if (dialog.shownFiles.length === 0) {
            return
        }
        const from = dialog.selected.length > 0
                     ? dialog.selected[dialog.selected.length - 1]
                     : (delta > 0 ? -1 : dialog.shownFiles.length)
        const index = Math.max(0, Math.min(dialog.shownFiles.length - 1, from + delta))
        dialog.selectRow(index, false, false)
        fileList.positionViewAtIndex(index, ListView.Contain)
    }

    function openCurrent() {
        const path = dialog.currentPath()
        if (path.length === 0 || !dialog.catalogBackend
                || !dialog.catalogBackend.fileExists(path)) {
            return
        }
        if (dialog.catalogBackend.openFile(path)) {
            dialog.actionError = ""
        } else {
            dialog.actionError = i18nd("kxbps", "Could not open the file.")
        }
    }

    function showInFolder() {
        const path = dialog.currentPath()
        if (path.length === 0 || !dialog.catalogBackend) {
            return
        }
        if (dialog.catalogBackend.openDirectory(path)) {
            dialog.actionError = ""
        } else {
            dialog.actionError = i18nd("kxbps", "Could not open the folder.")
        }
    }

    function terminalHere() {
        const path = dialog.currentPath()
        if (path.length === 0 || !dialog.catalogBackend) {
            return
        }
        if (dialog.catalogBackend.openTerminal(path)) {
            dialog.actionError = ""
        } else {
            dialog.actionError = i18nd("kxbps", "Could not start the terminal.")
        }
    }

    function copySelected() {
        if (dialog.selected.length === 0 || !dialog.catalogBackend) {
            return
        }
        const paths = []
        for (let i = 0; i < dialog.selected.length; ++i) {
            paths.push(dialog.shownFiles[dialog.selected[i]])
        }
        clipboard.text = dialog.catalogBackend.pathsText(paths)
        clipboard.selectAll()
        clipboard.copy()
        dialog.actionError = ""
    }

    // Reading on open, not on construction: the dialog is built with the pane
    // and the package changes while it is closed.
    onOpened: {
        dialog.selected = []
        dialog.anchorIndex = -1
        dialog.actionError = ""
        dialog.refilter()
        if (dialog.packageName.length > 0) {
            dialog.catalogBackend.readPackageFiles(dialog.packageName)
        }
        filterField.forceActiveFocus()
    }

    Connections {
        target: dialog.catalogBackend
        function onFilesChanged() {
            dialog.refilter()
        }
    }

    // QML has no clipboard API; a hidden TextEdit is what the log drawer uses.
    TextEdit {
        id: clipboard
        visible: false
    }

    contentItem: ColumnLayout {
        spacing: Kirigami.Units.smallSpacing

        QQC2.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: dialog.packageLabel.length > 0
                  ? i18nd("kxbps", "Files owned by %1", dialog.packageLabel)
                  : i18nd("kxbps", "No package selected.")
            color: Kirigami.Theme.disabledTextColor
            font: Kirigami.Theme.smallFont
            elide: Text.ElideRight
        }

        Kirigami.SearchField {
            id: filterField
            Layout.fillWidth: true
            placeholderText: i18nd("kxbps", "Filter paths…")
            onTextChanged: dialog.refilter()
            // Enter hands the list the first match; the next Enter opens it.
            onAccepted: {
                if (dialog.shownFiles.length > 0) {
                    dialog.selectRow(0, false, false)
                    fileList.forceActiveFocus()
                }
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            visible: dialog.catalogBackend && dialog.catalogBackend.filesError.length > 0
            text: visible
                  ? dialog.errorText(dialog.catalogBackend.filesError,
                                     dialog.catalogBackend.filesErrorArgs)
                  : ""
            color: Kirigami.Theme.negativeTextColor
            font: Kirigami.Theme.smallFont
            wrapMode: Text.WordWrap
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing

            DenseButton {
                text: i18nd("kxbps", "Open")
                enabled: dialog.currentExists
                onClicked: dialog.openCurrent()
            }

            DenseButton {
                text: i18nd("kxbps", "Show in folder")
                enabled: dialog.currentExists
                onClicked: dialog.showInFolder()
            }

            DenseButton {
                text: i18nd("kxbps", "Terminal here")
                enabled: dialog.currentExists
                onClicked: dialog.terminalHere()
            }

            DenseButton {
                text: i18nd("kxbps", "Copy path")
                enabled: dialog.selected.length > 0
                onClicked: dialog.copySelected()
            }

            Item {
                Layout.fillWidth: true
            }

            QQC2.Label {
                visible: dialog.actionError.length > 0
                text: dialog.actionError
                color: Kirigami.Theme.negativeTextColor
                font: Kirigami.Theme.smallFont
                elide: Text.ElideRight
                Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            QQC2.BusyIndicator {
                anchors.centerIn: parent
                running: dialog.catalogBackend && dialog.catalogBackend.filesLoading
                visible: running
            }

            ListView {
                id: fileList
                anchors.fill: parent
                clip: true
                focus: true
                visible: !(dialog.catalogBackend && dialog.catalogBackend.filesLoading)
                         && dialog.shownFiles.length > 0
                model: dialog.shownFiles
                boundsBehavior: Flickable.StopAtBounds
                QQC2.ScrollBar.vertical: QQC2.ScrollBar {}

                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        dialog.openCurrent()
                        event.accepted = true
                    } else if (event.key === Qt.Key_C
                               && (event.modifiers & Qt.ControlModifier) !== 0) {
                        dialog.copySelected()
                        event.accepted = true
                    } else if (event.key === Qt.Key_Down) {
                        dialog.moveCurrent(1)
                        event.accepted = true
                    } else if (event.key === Qt.Key_Up) {
                        dialog.moveCurrent(-1)
                        event.accepted = true
                    }
                }

                delegate: Rectangle {
                    id: row
                    required property string modelData
                    required property int index

                    readonly property bool picked: dialog.selected.indexOf(index) >= 0

                    width: fileList.width
                    height: Math.max(Kirigami.Units.gridUnit * 1.4,
                                     pathLabel.implicitHeight + Kirigami.Units.smallSpacing)
                    color: picked
                           ? Kirigami.Theme.highlightColor
                           : (rowMouse.containsMouse
                              ? Kirigami.Theme.hoverColor
                              : "transparent")

                    QQC2.Label {
                        id: pathLabel
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.leftMargin: Kirigami.Units.smallSpacing
                        anchors.rightMargin: Kirigami.Units.smallSpacing
                        text: row.modelData
                        font.family: "monospace"
                        textFormat: Text.PlainText
                        elide: Text.ElideMiddle
                        color: row.picked
                               ? Kirigami.Theme.highlightedTextColor
                               : Kirigami.Theme.textColor
                    }

                    MouseArea {
                        id: rowMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton
                        onClicked: (mouse) => {
                            fileList.forceActiveFocus()
                            dialog.selectRow(row.index,
                                             (mouse.modifiers & Qt.ControlModifier) !== 0,
                                             (mouse.modifiers & Qt.ShiftModifier) !== 0)
                        }
                        onDoubleClicked: dialog.openCurrent()
                    }
                }
            }

            QQC2.Label {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.largeSpacing * 2
                visible: !(dialog.catalogBackend && dialog.catalogBackend.filesLoading)
                         && dialog.catalogBackend
                         && dialog.catalogBackend.filesError.length === 0
                         && dialog.shownFiles.length === 0
                text: filterField.text.length > 0
                      ? i18nd("kxbps", "No path matches the filter.")
                      : i18nd("kxbps", "The package owns no files.")
                color: Kirigami.Theme.disabledTextColor
                font: Kirigami.Theme.smallFont
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            visible: !!dialog.catalogBackend
            text: {
                if (!dialog.catalogBackend) {
                    return ""
                }
                const total = dialog.catalogBackend.files.length
                const shown = dialog.shownFiles.length
                if (filterField.text.trim().length > 0) {
                    return i18nd("kxbps", "%1 of %2 paths shown", shown, total)
                }
                return i18ndp("kxbps", "%1 path", "%1 paths", total)
            }
            color: Kirigami.Theme.disabledTextColor
            font: Kirigami.Theme.smallFont
        }
    }

    footer: RowLayout {
        spacing: Kirigami.Units.smallSpacing

        Item {
            Layout.fillWidth: true
        }

        DenseButton {
            text: i18nd("kxbps", "Close")
            onClicked: dialog.close()
        }
    }
}
