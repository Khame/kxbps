// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// One body for both panels.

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

    // Cancels any queued scroll.
    property int followToken: 0
    // Pending scroll waits for layout.
    property bool followOnShow: false

    function copyText() {
        return view.lines === null || view.lines === undefined
                ? "" : view.lines.joinedText(view.timestamps)
    }

    function scrollToEnd() {
        contentY = Math.max(0, contentHeight - height)
        if (logArea.selectedText.length === 0) {
            logArea.cursorPosition = logArea.length
        }
    }

    // Drops pending automatic scroll.
    function cancelFollow() {
        followOnShow = false
        followToken += 1
    }

    // Angle or pixel wheel step.
    function wheelStep(angleDelta, pixelDelta) {
        return angleDelta !== 0 ? angleDelta / 2 : pixelDelta
    }

    // Scrolls once layout is usable.
    function followWhenReady(token) {
        Qt.callLater(function() {
            if (token !== view.followToken || !view.followOnShow) {
                return
            }
            if (view.height <= 0 || view.contentHeight <= 0) {
                return
            }
            view.followOnShow = false
            if (view.textArea.selectedText.length > 0) {
                return
            }
            if (view.contentHeight > view.height) {
                view.scrollToEnd()
            }
        })
    }

    // Newest line, unless selected.
    function showLatest() {
        if (logArea.selectedText.length > 0) {
            return
        }
        followOnShow = true
        followToken += 1
        followWhenReady(followToken)
    }

    onHeightChanged: if (followOnShow) followWhenReady(followToken)

    onContentHeightChanged: if (followOnShow) followWhenReady(followToken)

    onMovementStarted: cancelFollow()

    // Keeps selection and position.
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

        WheelHandler {
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onWheel: (event) => {
                view.cancelFollow()
                const step = view.wheelStep(event.angleDelta.y, event.pixelDelta.y)
                if (step === 0) {
                    return
                }
                view.contentY = Math.max(0, Math.min(view.contentHeight - view.height,
                                                     view.contentY - step))
                event.accepted = true
            }
        }

        Component.onCompleted: view.syncText()

        Connections {
            target: view.lines
            function onCountChanged() {
                view.syncText()
            }
        }
    }
}
