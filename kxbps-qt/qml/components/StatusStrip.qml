// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Bottom bar: state and log access.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons
import "../Tint.js" as Tint

Rectangle {
    id: bar

    property var job
    property string jobLabel
    // The log repeats this label.
    property bool jobLabelIsDiagnostic: false
    // Dry run in flight.
    property bool preparing: false
    // The result must not outlive it.
    property bool showResult: false
    // Why a transaction never started.
    property string message: ""
    property bool messageIsError: false
    // Last check sentence, below newer actions.
    property string checkMessage: ""
    property bool checkIsError: false
    // Whether the log drawer is open.
    property bool logOpen: false

    signal cancelRequested()
    signal logToggleRequested()

    readonly property bool running: job !== null && !job.done
    readonly property bool resultVisible: !running && showResult && job !== null && job.done

    // Outcome here, reason in the log.
    readonly property string resultText: {
        if (job !== null && job.failed === true && bar.jobLabelIsDiagnostic) {
            return i18nd("kxbps", "Operation failed. See the log.")
        }
        return bar.jobLabel
    }

    // Consequence here, failed read in log.
    readonly property string checkLine: {
        if (bar.checkIsError) {
            return i18nd("kxbps", "The update check failed. See the log.")
        }
        return bar.checkMessage
    }

    // Job, preparation, message, result, check.
    readonly property string statusText: {
        if (running) {
            return bar.jobLabel
        }
        if (bar.preparing) {
            return i18nd("kxbps", "Reading the plan…")
        }
        if (message.length > 0) {
            return message
        }
        if (resultVisible) {
            return bar.resultText
        }
        if (bar.checkLine.length > 0) {
            return bar.checkLine
        }
        return i18nd("kxbps", "Ready")
    }

    readonly property bool statusIsError: {
        if (running) {
            return job !== null && job.failed === true
        }
        if (bar.preparing) {
            return false
        }
        if (message.length > 0) {
            return messageIsError
        }
        if (resultVisible) {
            return job !== null && job.failed === true
        }
        return bar.checkLine.length > 0 && checkIsError
    }

    // Chrome, like toolbar and sidebar.
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    Kirigami.Theme.inherit: false
    color: Kirigami.Theme.backgroundColor

    // Grows with its buttons.
    implicitHeight: row.implicitHeight + Kirigami.Units.smallSpacing * 2

    Kirigami.Separator {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
    }

    RowLayout {
        id: row
        anchors.fill: parent
        anchors.leftMargin: Kirigami.Units.largeSpacing
        anchors.rightMargin: Kirigami.Units.smallSpacing
        anchors.topMargin: Kirigami.Units.smallSpacing
        anchors.bottomMargin: Kirigami.Units.smallSpacing
        spacing: Kirigami.Units.largeSpacing

        QQC2.BusyIndicator {
            visible: bar.preparing && !bar.running
            running: visible
            implicitWidth: Kirigami.Units.gridUnit * 1.5
            implicitHeight: Kirigami.Units.gridUnit * 1.5
        }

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
            color: bar.statusIsError ? Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                                     : Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight
        }

        ActionButton {
            // Cancel works only before xbps starts.
            visible: bar.running && (bar.job === null || bar.job.cancellable)
            caption: i18nd("kxbps", "Cancel")
            icon.name: "dialog-cancel"
            onClicked: bar.cancelRequested()
        }

        ActionButton {
            symbolName: Icons.log
            caption: i18nd("kxbps", "Log")
            Accessible.name: i18nd("kxbps", "Log")
            checkable: true
            checked: bar.logOpen
            onClicked: bar.logToggleRequested()
        }
    }
}
