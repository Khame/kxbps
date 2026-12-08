// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The thin bar at the bottom: what the tool is doing and the way into the xbps
// log; counts live in the page footer, so this bar answers one question only.
//
// A transaction owns the bar while it runs: progress, its sentence, a cancel
// that exists only before xbps starts; afterwards it keeps the result.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons

Rectangle {
    id: bar

    property var job
    property string jobLabel
    // False once the queue is used again; the last transaction's result must
    // not outlive its state.
    property bool showResult: false
    // Why a transaction never started: a dry run xbps refused, or one that
    // found nothing to do.
    property string message: ""
    property bool messageIsError: false
    // The last update check's sentence; below a running job and a dry-run
    // message, because the user's own action is more recent.
    property string checkMessage: ""
    property bool checkIsError: false
    // Whether the log drawer below is open.
    property bool logOpen: false

    signal cancelRequested()
    signal logToggleRequested()

    readonly property bool running: job !== null && !job.done
    readonly property bool resultVisible: !running && showResult && job !== null && job.done

    // One sentence, by precedence: the job, its result, the reason nothing
    // started, the last update check, or "Ready".
    readonly property string statusText: {
        if (running || resultVisible) {
            return bar.jobLabel
        }
        if (message.length > 0) {
            return message
        }
        if (checkMessage.length > 0) {
            return checkMessage
        }
        return i18nd("kxbps", "Ready")
    }

    readonly property bool statusIsError: {
        if (running || resultVisible) {
            return job !== null && job.failed === true
        }
        if (message.length > 0) {
            return messageIsError
        }
        return checkMessage.length > 0 && checkIsError
    }

    color: Kirigami.Theme.alternateBackgroundColor

    Kirigami.Separator {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Kirigami.Units.largeSpacing
        anchors.rightMargin: Kirigami.Units.smallSpacing
        spacing: Kirigami.Units.largeSpacing

        QQC2.ProgressBar {
            visible: bar.running
            Layout.preferredWidth: Kirigami.Units.gridUnit * 8
            from: 0
            to: 100
            value: bar.job !== null ? bar.job.progress : 0
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: bar.statusText
            font: Kirigami.Theme.smallFont
            color: bar.statusIsError ? Kirigami.Theme.negativeTextColor
                                     : Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight
        }

        DenseButton {
            // A cancel is only possible before xbps exists; hide it once it
            // runs.
            visible: bar.running && (bar.job === null || bar.job.cancellable)
            text: i18nd("kxbps", "Cancel")
            icon.name: "dialog-cancel"
            font: Kirigami.Theme.smallFont
            onClicked: bar.cancelRequested()
        }

        DenseButton {
            // The button draws its own row; a `QQuickIcon` from a file keeps
            // the SVG's `currentColor`, so glyph and label are painted here.
            text: ""
            font: Kirigami.Theme.smallFont
            Accessible.name: i18nd("kxbps", "Log")
            checkable: true
            checked: bar.logOpen
            onClicked: bar.logToggleRequested()

            contentItem: RowLayout {
                spacing: Kirigami.Units.smallSpacing

                KxbpsIcon {
                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                    Layout.preferredHeight: Kirigami.Units.iconSizes.small
                    symbolicName: Icons.log
                }

                QQC2.Label {
                    text: i18nd("kxbps", "Log")
                    font: Kirigami.Theme.smallFont
                    // The checked state only tints the background, so the text
                    // keeps the strip's colour; on a dark strip
                    // `highlightedTextColor` is the darker of the two.
                    color: Kirigami.Theme.textColor
                }
            }
        }
    }
}
