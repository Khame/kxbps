// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// One log body: the text, its selection and its scroll.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Flickable {
    id: view

    property var lines
    property bool timestamps: false

    readonly property alias textArea: logArea

    clip: true
    flickableDirection: Flickable.VerticalFlick
    boundsBehavior: Flickable.StopAtBounds

    // Invalidates a queued scroll.
    property int followToken: 0

    function copyText() {
        return view.lines === null || view.lines === undefined
                ? "" : view.lines.joinedText(view.timestamps)
    }

    function scrollToEnd() {
        contentY = Math.max(0, contentHeight - height)
    }

    // Puts the newest line in view, unless a selection is held.
    function showLatest() {
        if (logArea.selectedText.length > 0) {
            return
        }
        followToken += 1
        const token = followToken
        Qt.callLater(function() {
            if (token === view.followToken && logArea.selectedText.length === 0) {
                view.scrollToEnd()
            }
        })
    }

    // New lines keep the selection and the position.
    function syncText() {
        const all = view.copyText()
        if (all === logArea.text) {
            return
        }
        const atBottom = contentY + height >= contentHeight - Kirigami.Units.smallSpacing
        const y = contentY
        const start = logArea.selectionStart
        const end = logArea.selectionEnd
        const hasSelection = end > start
        logArea.text = all
        if (hasSelection) {
            logArea.select(Math.min(start, all.length), Math.min(end, all.length))
        }
        followToken += 1
        if (atBottom && !hasSelection) {
            const token = followToken
            Qt.callLater(function() {
                if (token === view.followToken && logArea.selectedText.length === 0) {
                    view.scrollToEnd()
                }
            })
        } else {
            contentY = y
        }
    }

    onTimestampsChanged: syncText()

    QQC2.TextArea.flickable: QQC2.TextArea {
        id: logArea
        readOnly: true
        selectByMouse: true
        persistentSelection: true
        wrapMode: TextEdit.Wrap
        textFormat: TextEdit.PlainText
        font.family: fixedFontFamily
        font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
        color: Kirigami.Theme.textColor
        selectionColor: Kirigami.Theme.highlightColor
        selectedTextColor: Kirigami.Theme.highlightedTextColor

        Component.onCompleted: view.syncText()

        Connections {
            target: view.lines
            function onCountChanged() {
                view.syncText()
            }
        }
    }
}
