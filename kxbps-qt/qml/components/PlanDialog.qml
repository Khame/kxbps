// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The confirmation surface for a resolved transaction plan.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0

Kirigami.Dialog {
    id: dialog

    property var installedBackend
    property var plan: null
    // A dry run is a process; until it answers the dialog says so instead of
    // showing an empty plan.
    property bool loading: false
    property string loadingText: ""
    // The transaction slot is busy.
    property bool busy: false
    // Why Apply did not start.
    property string refusalText: ""
    // Verdict inside the dialog, plan kept.
    property bool logOpen: false

    signal jobStarted(var startedJob)
    signal blockedRequested(var blockedPlan)
    // Backend refused; window words it.
    signal applyRefused(string reason)
    // The user changed the removal flag; the window runs a new dry run.
    signal replanRequested(var names, bool cascade, bool recursive, bool queue)

    readonly property bool hasRows: plan !== null && plan.hasRows
    // A plan with steps is what turns Apply on; while a dry run is in flight
    // there is nothing to apply and nothing to say yet.
    readonly property bool waiting: dialog.loading
    // `-R` only matters when a removal row is in the plan.
    readonly property bool isRemoval: plan !== null && plan.isRemoval

    function clearLoading() {
        loading = false
        refusalText = ""
        if (recursiveBox && plan !== null) {
            recursiveBox.checked = plan.recursive
        }
    }

    // Apply needs a free slot.
    readonly property bool canApply: hasRows && !dialog.loading && !dialog.busy
    readonly property bool showApplyFooter: hasRows || (plan !== null && plan.isBlocked)

    title: dialog.loading ? dialog.loadingText : dialog.titleText()
    preferredWidth: Kirigami.Units.gridUnit * 46
    // The list is the only thing that may scroll; the dialog never grows past
    // 70 % of the window.
    maximumHeight: (parent ? parent.height : Kirigami.Units.gridUnit * 36) * 0.7
    padding: Kirigami.Units.largeSpacing

    onClosed: dialog.releasePlan()

    function showPlan(value) {
        if (value === null) {
            return
        }
        loading = false
        refusalText = ""
        logOpen = false
        if (value !== plan) {
            dialog.releasePlan()
        }
        plan = value
        if (recursiveBox) {
            recursiveBox.checked = value.recursive
        }
        open()
    }

    function orphanCount() {
        if (plan === null) {
            return 0
        }
        let count = 0
        for (let i = 0; i < plan.items.length; ++i) {
            if (plan.items[i].reason === "orphan") {
                count += 1
            }
        }
        return count
    }

    // `-R` changes the plan, so the old list is stale: run the dry run again.
    function replan(recursive) {
        if (plan === null || !isRemoval) {
            return
        }
        loading = true
        loadingText = i18nd("kxbps", "Reading the plan…")
        replanRequested(plan.names, plan.titleKey === "planCascade", recursive,
                        plan.titleKey === "planQueue")
    }

    function releasePlan() {
        loading = false
        refusalText = ""
        if (plan === null) {
            return
        }
        const old = plan
        plan = null
        installedBackend.release(old)
    }

    function apply() {
        if (!canApply) {
            return
        }
        const started = installedBackend.applyPlan(plan)
        if (started === null) {
            applyRefused(installedBackend.applyRefusal)
            return
        }
        refusalText = ""
        const finished = plan
        plan = null
        installedBackend.release(finished)
        close()
        jobStarted(started)
    }

    // Hand the blocked plan to the BlockedDialog without releasing it here:
    // that dialog owns it from now on and releases it on close.
    function requestBlocked() {
        if (plan === null || !plan.isBlocked) {
            return
        }
        const blocked = plan
        plan = null
        close()
        blockedRequested(blocked)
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
        // A key the QML layer does not know yet must still name the action.
        return key
    }

    function reasonText(key) {
        switch (key) {
        case "requested":
            return i18nd("kxbps", "Selected by the user")
        case "dependency":
            return i18nd("kxbps", "Dependency")
        case "reverse":
            return i18nd("kxbps", "Dependent package")
        case "orphan":
            return i18nd("kxbps", "Orphan")
        }
        return key
    }

    function versionText(item) {
        if (item.from.length === 0 && item.to.length === 0) {
            return "—"
        }
        if (item.from.length === 0) {
            return "— → " + item.to
        }
        if (item.to.length === 0) {
            return item.from + " → —"
        }
        return item.from + " → " + item.to
    }

    function titleText() {
        if (plan === null) {
            return ""
        }
        switch (plan.titleKey) {
        case "planQueue":
            return i18nd("kxbps", "Apply queued changes")
        case "planSystem":
            return i18nd("kxbps", "System upgrade")
        case "planInstall":
            return i18nd("kxbps", "Install packages")
        case "planRemove":
            return i18nd("kxbps", "Remove %1", plan.titleArgs[0] || "")
        case "planCascade":
            return i18nd("kxbps", "Remove %1 and the packages that depend on it", plan.titleArgs[0] || "")
        }
        // Notices and errors carry no title key of their own.
        return plan.titleKey.length > 0 ? plan.titleKey
                                        : i18nd("kxbps", "Transaction plan")
    }

    // The sentences are built from a plan the caller passes in, so the window can reuse
    // them for the status strip when a silent dry run ends without a transaction.
    function noticeText() {
        return dialog.noticeTextFor(dialog.plan)
    }

    function noticeTextFor(value) {
        if (value === null) {
            return ""
        }
        switch (value.noticeKey) {
        case "emptyQueue":
            return i18nd("kxbps", "The queue does not change the system.")
        case "emptyInstall":
            return i18nd("kxbps", "Nothing to install.")
        case "emptySystem":
            return i18nd("kxbps", "The system is up to date.")
        case "emptyRemove":
            return i18nd("kxbps", "Nothing to remove.")
        }
        return value.noticeKey
    }

    function errorText() {
        return dialog.errorTextFor(dialog.plan)
    }

    // Session log, re-read on every line.
    readonly property string logText: {
        if (!dialog.installedBackend || !dialog.installedBackend.checkLog) {
            return ""
        }
        const log = dialog.installedBackend.checkLog
        log.count
        return log.joinedText(false)
    }

    // Repeat-only verdict logged; actionable stays.
    function diagnosticError(value) {
        return value !== null && value.errorKey.length > 0
                && value.errorKey.indexOf("errorXbps") === 0
    }

    function errorTextFor(value) {
        if (value === null) {
            return ""
        }
        switch (value.errorKey) {
        case "errorUnknownPackage":
            return i18nd("kxbps", "xbps does not know %1.", value.errorArgs[0] || "")
        case "errorNotInstalled":
            return i18nd("kxbps", "Not installed: %1", value.errorArgs[0] || "")
        case "errorXbpsStart":
            return i18nd("kxbps", "%1 could not be started: %2", value.errorArgs[0] || "",
                         value.errorArgs[1] || "")
        case "errorXbpsTimeout":
            return i18nd("kxbps", "%1 did not answer within %2 s.", value.errorArgs[0] || "",
                         value.errorArgs[1] || "")
        case "errorXbpsExit":
            return i18nd("kxbps", "%1 exited with %2: %3", value.errorArgs[0] || "",
                         value.errorArgs[1] || "", value.errorArgs[2] || "")
        case "errorXbpsOutput":
            return i18nd("kxbps", "%1 printed a line that cannot be read: %3 (line %2)",
                         value.errorArgs[0] || "", value.errorArgs[1] || "",
                         value.errorArgs[2] || "")
        case "errorLocalIndex":
            return i18nd("kxbps", "Could not index the package file: %1", value.errorArgs[0] || "")
        case "errorLocalNotFile":
            return i18nd("kxbps", "That path is not a package file.")
        case "errorLocalName":
            return i18nd("kxbps", "The file name does not look like a package: %1",
                         value.errorArgs[0] || "")
        }
        return value.errorKey
    }

    function noteText() {
        if (plan === null || plan.noteKey.length === 0) {
            return ""
        }
        if (plan.noteKey === "noteHeld") {
            return i18nd("kxbps", "Held packages skipped: %1", plan.noteArgs[0] || "")
        }
        return plan.noteKey
    }

    // One full sentence per sign: translated fragments must not be glued
    // together, because the sign and the wording around it differ per language.
    function diskText() {
        if (plan === null) {
            return ""
        }
        if (plan.diskDelta > 0) {
            return i18nd("kxbps", "Disk change: +%1", plan.diskDeltaText)
        }
        if (plan.diskDelta < 0) {
            return i18nd("kxbps", "Disk change: −%1", plan.diskDeltaText)
        }
        return i18nd("kxbps", "Disk change: 0")
    }

    ColumnLayout {
        id: content

        implicitWidth: Kirigami.Units.gridUnit * 44
        spacing: 0
        focus: true
        Keys.onReturnPressed: if (dialog.canApply) dialog.apply()
        Keys.onEnterPressed: if (dialog.canApply) dialog.apply()

        // One dry run answers in a moment; a block of text is enough, and the
        // Close action stays available if xbps is slow.
        QQC2.BusyIndicator {
            visible: dialog.waiting
            running: dialog.waiting
            Layout.alignment: Qt.AlignHCenter
        }

        QQC2.Label {
            visible: dialog.waiting
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            text: dialog.loadingText
            wrapMode: Text.WordWrap
            color: Kirigami.Theme.disabledTextColor
        }

        // Column header, repeated by the row delegate below.
        RowLayout {
            visible: dialog.hasRows
            Layout.fillWidth: true
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                Layout.fillWidth: true
                text: i18nd("kxbps", "Package")
                font.bold: true
                color: Kirigami.Theme.disabledTextColor
                elide: Text.ElideRight
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                Layout.minimumWidth: Kirigami.Units.gridUnit * 8
                Layout.maximumWidth: Kirigami.Units.gridUnit * 8
                text: i18nd("kxbps", "Action")
                font.bold: true
                color: Kirigami.Theme.disabledTextColor
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 14
                Layout.minimumWidth: Kirigami.Units.gridUnit * 14
                Layout.maximumWidth: Kirigami.Units.gridUnit * 14
                text: i18nd("kxbps", "Version")
                font.bold: true
                color: Kirigami.Theme.disabledTextColor
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 6
                Layout.minimumWidth: Kirigami.Units.gridUnit * 6
                Layout.maximumWidth: Kirigami.Units.gridUnit * 6
                horizontalAlignment: Text.AlignRight
                text: i18nd("kxbps", "Size")
                font.bold: true
                color: Kirigami.Theme.disabledTextColor
            }
        }

        // `-R` is a choice, so it sits above the list it changes.
        QQC2.CheckBox {
            id: recursiveBox
            visible: dialog.isRemoval
            enabled: !dialog.loading
            text: i18nd("kxbps", "Also remove unneeded dependencies")
            Layout.topMargin: Kirigami.Units.smallSpacing
            onToggled: dialog.replan(checked)
        }

        QQC2.Label {
            visible: dialog.isRemoval && dialog.orphanCount() > 0
            Layout.fillWidth: true
            text: i18ndp("kxbps", "%1 unneeded dependency goes too",
                         "%1 unneeded dependencies go too", dialog.orphanCount())
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.disabledTextColor
        }

        Repeater {
            model: dialog.hasRows ? dialog.plan.items : []

            delegate: RowLayout {
                required property var modelData
                Layout.fillWidth: true
                Layout.preferredHeight: Kirigami.Units.gridUnit * 2.2
                spacing: Kirigami.Units.smallSpacing

                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    spacing: 0

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: modelData.name
                        font.bold: true
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: dialog.reasonText(modelData.reason)
                        color: Kirigami.Theme.disabledTextColor
                        elide: Text.ElideRight
                    }
                }

                QQC2.Label {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 8
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 8
                    text: dialog.actionText(modelData.action)
                    elide: Text.ElideRight
                }

                QQC2.Label {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 14
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 14
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 14
                    text: dialog.versionText(modelData)
                    elide: Text.ElideRight
                }

                QQC2.Label {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 6
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 6
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 6
                    horizontalAlignment: Text.AlignRight
                    text: modelData.sizeText
                    elide: Text.ElideLeft
                }
            }
        }

        // A blocked plan has no steps: show what stands in the way, and offer
        // the confirmation surface that can turn it into a cascade.
        ColumnLayout {
            visible: dialog.plan !== null && dialog.plan.isBlocked
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.smallSpacing

            Repeater {
                model: dialog.plan !== null && dialog.plan.isBlocked ? dialog.plan.blocked : []

                delegate: ColumnLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: 0

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: modelData.name
                        font.bold: true
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: i18nd("kxbps", "Needed by: %1", modelData.neededBy.join(", "))
                        wrapMode: Text.WordWrap
                        color: Kirigami.Theme.disabledTextColor
                    }
                }
            }

            ActionButton {
                caption: i18nd("kxbps", "Review packages blocking removal")
                visible: dialog.plan !== null && dialog.plan.isBlocked
                enabled: dialog.plan !== null && dialog.plan.isBlocked
                onClicked: dialog.requestBlocked()
            }
        }

        QQC2.Label {
            visible: dialog.plan !== null && dialog.plan.noticeKey.length > 0
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            text: dialog.noticeText()
            wrapMode: Text.WordWrap
        }

        QQC2.Label {
            visible: dialog.plan !== null && dialog.plan.errorKey.length > 0
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            text: dialog.diagnosticError(dialog.plan)
                  ? i18nd("kxbps", "The dry run failed. See the log.")
                  : dialog.errorText()
            color: Kirigami.Theme.negativeTextColor
            wrapMode: Text.WordWrap
        }

        // Log opens inside the dialog.
        ActionButton {
            visible: dialog.diagnosticError(dialog.plan)
            Layout.topMargin: Kirigami.Units.smallSpacing
            caption: dialog.logOpen ? i18nd("kxbps", "Hide the log")
                                    : i18nd("kxbps", "Show the log")
            icon.name: "view-list-text"
            onClicked: dialog.logOpen = !dialog.logOpen
        }

        Rectangle {
            visible: dialog.diagnosticError(dialog.plan) && dialog.logOpen
            Layout.fillWidth: true
            Layout.preferredHeight: Kirigami.Units.gridUnit * 8
            Layout.topMargin: Kirigami.Units.smallSpacing
            color: Kirigami.Theme.alternateBackgroundColor

            QQC2.ScrollView {
                anchors.fill: parent
                anchors.margins: Kirigami.Units.smallSpacing
                clip: true

                QQC2.TextArea {
                    readOnly: true
                    selectByMouse: true
                    textFormat: TextEdit.PlainText
                    wrapMode: TextEdit.Wrap
                    font.family: fixedFontFamily
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
                    color: Kirigami.Theme.textColor
                    selectionColor: Kirigami.Theme.highlightColor
                    selectedTextColor: Kirigami.Theme.highlightedTextColor
                    text: dialog.logText
                }
            }
        }

        QQC2.Label {
            visible: dialog.plan !== null && dialog.plan.noteKey.length > 0
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            text: dialog.noteText()
            wrapMode: Text.WordWrap
            color: Kirigami.Theme.neutralTextColor
        }

        QQC2.Label {
            visible: dialog.busy || dialog.refusalText.length > 0
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            text: dialog.busy
                  ? i18nd("kxbps", "Another transaction is running")
                  : dialog.refusalText
            wrapMode: Text.WordWrap
            color: Kirigami.Theme.negativeTextColor
        }
    }

    footer: DialogFooter {
        ColumnLayout {
            visible: dialog.hasRows
            spacing: 0

            QQC2.Label {
                text: i18ndp("kxbps", "%1 package", "%1 packages",
                             dialog.plan !== null ? dialog.plan.count : 0)
                font: Kirigami.Theme.smallFont
            }

            QQC2.Label {
                text: i18nd("kxbps", "Download: %1",
                            dialog.plan !== null ? dialog.plan.downloadText : "")
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }

            QQC2.Label {
                text: dialog.diskText()
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
            }
        }

        Item {
            Layout.fillWidth: true
        }

        ActionButton {
            caption: i18nd("kxbps", "Cancel")
            visible: dialog.showApplyFooter
            onClicked: dialog.reject()
        }

        ActionButton {
            caption: i18nd("kxbps", "Apply")
            visible: dialog.showApplyFooter
            enabled: dialog.canApply
            onClicked: dialog.apply()
        }

        ActionButton {
            caption: i18nd("kxbps", "Close")
            visible: !dialog.showApplyFooter
            onClicked: dialog.close()
        }
    }

    onOpened: content.forceActiveFocus()
}
