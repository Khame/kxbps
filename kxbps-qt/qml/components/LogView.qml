// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// One body for both panels.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Flickable {
    id: view

    property var lines
    property bool timestamps: false

    // Follows new lines until scrolled.
    property bool following: true
    // One queued end scroll per batch.
    property bool scrollQueued: false

    readonly property alias textArea: logArea
    readonly property alias scrollBar: scrollBar

    clip: true
    flickableDirection: Flickable.VerticalFlick
    boundsBehavior: Flickable.StopAtBounds

    QQC2.ScrollBar.vertical: QQC2.ScrollBar {
        id: scrollBar
        policy: QQC2.ScrollBar.AsNeeded
        onPressedChanged: if (pressed) view.cancelFollow()
    }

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

    // Stops following on a user scroll.
    function cancelFollow() {
        following = false
    }

    // Angle or pixel wheel step.
    function wheelStep(angleDelta, pixelDelta) {
        return angleDelta !== 0 ? angleDelta / 2 : pixelDelta
    }

    // One queued end scroll per batch.
    function followLater() {
        if (scrollQueued) {
            return
        }
        scrollQueued = true
        Qt.callLater(function() {
            view.scrollQueued = false
            if (view.following && view.height > 0
                    && view.contentHeight > view.height) {
                view.scrollToEnd()
            }
        })
    }

    // Newest line; a selection survives.
    function showLatest() {
        following = true
        followLater()
    }

    // End of a job shows the end.
    function finish() {
        following = true
        followLater()
        scrollToEnd()
    }

    onHeightChanged: if (following) followLater()

    onContentHeightChanged: if (following) followLater()

    onDraggingChanged: if (dragging) cancelFollow()

    onFlickingChanged: if (flicking) cancelFollow()

    // Keeps selection and position.
    function syncText() {
        const all = view.copyText()
        if (all === logArea.text) {
            return
        }
        const y = contentY
        const start = logArea.selectionStart
        const end = logArea.selectionEnd
        const hasSelection = end > start
        // Appends only the new tail.
        if (all.startsWith(logArea.text)) {
            logArea.insert(logArea.length, all.substring(logArea.text.length))
        } else {
            logArea.text = all
            if (hasSelection) {
                logArea.select(Math.min(start, all.length), Math.min(end, all.length))
            }
        }
        if (following) {
            followLater()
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
        font.pointSize: Kirigami.Theme.defaultFont.pointSize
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
