// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The repositories xbps reads: one row each, in xbps's own order, then the official extras
// that are not installed.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../Wire.js" as Wire
import "../components"

Item {
    id: view

    property var mirrorBackend

    // The job the window has to keep, like every other transaction: the backend
    // releases the previous one when it hands over the next.
    signal jobStarted(var startedJob)

    readonly property var rows: Wire.array(mirrorBackend ? mirrorBackend.repoRows : "[]")
    readonly property int repoCount: mirrorBackend !== null ? mirrorBackend.repoCount : 0
    readonly property bool busy: mirrorBackend !== null && mirrorBackend.applyBusy
    readonly property bool repoProbeBusy: mirrorBackend !== null && mirrorBackend.repoProbeBusy
    readonly property string repoProbeKey: mirrorBackend !== null ? mirrorBackend.repoProbeKey : ""
    readonly property string repoProbeUrl: mirrorBackend !== null ? mirrorBackend.repoProbeUrl : ""
    readonly property bool ready: mirrorBackend !== null && mirrorBackend.repoHelperReady
    // The row whose privileged job is running; its second line says so.
    property string pendingRow: ""
    // The file the removal dialog is asking about; null when it is closed.
    property var confirmRow: null
    property string newUrl: ""

    onBusyChanged: {
        if (!view.busy) {
            view.pendingRow = ""
        }
    }

    // A repository is one row: an extra is named by its id, a file by its URL.
    function rowKey(row) {
        return row.extraId.length > 0 ? row.extraId : row.url
    }

    // The official repositories keep the names Void gives them.
    function extraName(id) {
        switch (id) {
        case "debug":
            return "Debug"
        case "multilib":
            return "Multilib"
        case "multilib-nonfree":
            return "Multilib nonfree"
        case "nonfree":
            return "Nonfree"
        }
        return id
    }

    // An official repository is named; every other row is a URL and nothing
    // else, so the name is what the eye lands on and the URL follows under it.
    function title(row) {
        return row.kind === "extra" ? view.extraName(row.extraId) : row.url
    }

    // The URL xbps reads, the file that defines it, or the package that would
    // install it — whichever this row actually has.
    function subtitle(row) {
        if (row.kind === "extra") {
            return row.url.length > 0 ? row.url : row.package
        }
        return row.file.length > 0 ? row.file : row.package
    }

    function signatureText(row) {
        switch (row.signature) {
        case "signed":
            return i18nd("kxbps", "Signed")
        case "maybe":
            return i18nd("kxbps", "Signature uncertain")
        case "unsigned":
            return i18nd("kxbps", "Unsigned")
        }
        return ""
    }

    function signatureColor(row) {
        switch (row.signature) {
        case "signed":
            return Kirigami.Theme.positiveTextColor
        case "maybe":
            return Kirigami.Theme.neutralTextColor
        case "unsigned":
            return Kirigami.Theme.negativeTextColor
        }
        return Kirigami.Theme.disabledTextColor
    }

    function pendingText(row) {
        return row.inUse
               ? i18nd("kxbps", "Removing…")
               : i18nd("kxbps", "Installing…")
    }

    // Why this row has no switch. A blocked row is not a broken row: it is a
    // repository some other file keeps alive, and the sentence names that file.
    function blockedText(row) {
        switch (row.blockedKey) {
        case "extraBlockedUnpackaged":
            return row.blockedArgs.length > 0 && row.blockedArgs[0].length > 0
                   ? i18nd("kxbps", "Configured by %1, a file no package owns.", row.blockedArgs[0])
                   : i18nd("kxbps", "xbps reads it, but no void-repo package installs it.")
        case "extraBlockedShadow":
            return i18nd("kxbps", "Kept configured by %1; remove that file first.", row.blockedArgs[0])
        }
        return ""
    }

    // Installing needs no helper; removing runs it only when a file has to go
    // with the package, which the backend reports as `needsHelper`.
    function switchEnabled(row) {
        return !view.busy && !view.repoProbeBusy && row.blockedKey.length === 0
               && (view.ready || !row.inUse || !row.needsHelper)
    }

    function toggle(row) {
        if (view.mirrorBackend === null) {
            return
        }
        view.pendingRow = view.rowKey(row)
        const job = view.mirrorBackend.toggleRepoExtra(row.extraId, !row.inUse)
        if (job === null) {
            view.pendingRow = ""
            return
        }
        view.jobStarted(job)
    }

    function askRemove(row) {
        if (view.mirrorBackend === null || row.kind !== "file" || row.main) {
            return
        }
        view.confirmRow = row
        removeConfirm.open()
    }

    function remove(row) {
        if (view.mirrorBackend === null || row.kind !== "file" || row.main) {
            return
        }
        view.pendingRow = view.rowKey(row)
        const job = view.mirrorBackend.removeRepository(row.file)
        if (job === null) {
            view.pendingRow = ""
            return
        }
        view.jobStarted(job)
    }

    function add() {
        if (view.mirrorBackend === null || view.repoProbeBusy || view.busy
                || view.newUrl.trim().length === 0) {
            return
        }
        view.mirrorBackend.probeRepository(view.newUrl.trim())
    }

    // The one sentence for a repository the probe refused; the URL names what
    // was not written.
    function probeText(key, url) {
        switch (key) {
        case "errorRepoProbeStatus":
            return i18nd("kxbps", "The repository %1 did not answer with a status the package manager accepts.", url)
        case "errorRepoProbeNotRepo":
            return i18nd("kxbps", "The repository %1 did not answer with a repository.", url)
        case "plainHttp":
            return i18nd("kxbps", "The repository %1 is not served over HTTPS.", url)
        case "timeout":
            return i18nd("kxbps", "The repository %1 did not answer in time.", url)
        case "noResponse":
            return i18nd("kxbps", "The repository %1 did not answer.", url)
        case "errorRepoProbeInternal":
            return i18nd("kxbps", "The repository %1 could not be checked.", url)
        }
        return ""
    }

    // The probe runs before the privileged write; only an approved probe lets
    // the backend start it, and the backend spends the approval on that URL.
    Connections {
        target: mirrorBackend
        function onRepoProbeBusyChanged() {
            if (view.mirrorBackend.repoProbeBusy || view.busy
                    || !view.mirrorBackend.repoProbeOk) {
                return
            }
            const job = view.mirrorBackend.addRepository(view.mirrorBackend.repoProbeUrl)
            if (job !== null) {
                view.newUrl = ""
                view.jobStarted(job)
            }
        }
    }

    // The one sentence for a missing privileged half, chosen by the key the
    // backend sent. A disabled button with no reason is the bug this names.
    function helperText(key) {
        switch (key) {
        case "errorMirrorHelperMissing":
            return i18nd("kxbps", "Adding and removing repository files needs %1, which packaging/install.sh installs.",
                         view.mirrorBackend ? view.mirrorBackend.repoHelperPath : "")
        case "errorMirrorHelperNotExecutable":
            return i18nd("kxbps", "The repository helper at %1 is not executable.",
                         view.mirrorBackend ? view.mirrorBackend.repoHelperPath : "")
        case "errorMirrorPolicyMissing":
            return i18nd("kxbps", "The polkit policy is missing, so the system cannot ask for a password: run packaging/install.sh.")
        }
        return ""
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // The add form: one URL, one button. The helper decides what is valid,
        // so the field does not pretend to parse what xbps accepts.
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.smallSpacing

            QQC2.TextField {
                id: urlField
                Layout.fillWidth: true
                // An example URL, not copy: a translated host would point the
                // user at a repository that does not exist.
                placeholderText: "https://repo.example.org/current"
                text: view.newUrl
                enabled: view.ready && !view.busy && !view.repoProbeBusy
                onTextChanged: view.newUrl = text
                onAccepted: view.add()
            }

            ActionButton {
                caption: view.repoProbeBusy ? i18nd("kxbps", "Testing…") : i18nd("kxbps", "Add repository")
                icon.name: "list-add"
                enabled: view.ready && !view.busy && !view.repoProbeBusy && view.newUrl.trim().length > 0
                onClicked: view.add()
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            visible: view.mirrorBackend !== null && !view.repoProbeBusy && view.repoProbeKey.length > 0
            text: view.probeText(view.repoProbeKey, view.repoProbeUrl)
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.negativeTextColor
            wrapMode: Text.WordWrap
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            text: i18nd("kxbps", "A repository added here is written to %1 and read by xbps for every user.",
                        "/etc/xbps.d/20-kxbps-…conf")
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.disabledTextColor
            wrapMode: Text.WordWrap
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            visible: !view.ready && mirrorBackend !== null
                     && mirrorBackend.repoHelperErrorKey.length > 0
            text: view.helperText(mirrorBackend ? mirrorBackend.repoHelperErrorKey : "")
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.negativeTextColor
            wrapMode: Text.WordWrap
        }

        Kirigami.Separator {
            Layout.fillWidth: true
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: mirrorBackend !== null && mirrorBackend.systemLoading
            text: i18nd("kxbps", "Reading repositories…")
            color: Kirigami.Theme.disabledTextColor
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: !(mirrorBackend !== null && mirrorBackend.systemLoading) && view.rows.length === 0
            text: i18nd("kxbps", "No repository is configured.")
            color: Kirigami.Theme.disabledTextColor
        }

        ListView {
            id: repoList
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: view.rows

            QQC2.ScrollBar.vertical: QQC2.ScrollBar {
                id: repoBar
                policy: QQC2.ScrollBar.AsNeeded
            }

            delegate: QQC2.ItemDelegate {
                id: repoRow

                required property var modelData

                readonly property bool isExtra: modelData.kind === "extra"
                readonly property bool isFile: modelData.kind === "file"
                readonly property bool isPending: view.pendingRow === view.rowKey(modelData)
                readonly property bool blocked: modelData.blockedKey.length > 0

                width: repoList.width - (repoBar.visible ? repoBar.width : 0)
                height: Kirigami.Units.gridUnit * 2.6
                highlighted: false

                Accessible.name: view.title(modelData)
                Accessible.description: modelData.duplicates.length > 0
                                        ? i18nd("kxbps", "Also in %1", modelData.duplicates.join(", "))
                                        : modelData.file

                contentItem: RowLayout {
                    spacing: Kirigami.Units.largeSpacing

                    ColumnLayout {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        spacing: 0

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: view.title(modelData)
                            // A URL reads in monospace, a repository name does not.
                            font.family: repoRow.isExtra || modelData.url.length === 0
                                         ? Kirigami.Theme.defaultFont.family
                                         : "monospace"
                            elide: Text.ElideMiddle
                        }

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: repoRow.blocked
                                  ? view.blockedText(modelData)
                                  : (repoRow.isPending
                                     ? view.pendingText(modelData)
                                     : view.subtitle(modelData))
                            font: Kirigami.Theme.smallFont
                            color: repoRow.blocked || repoRow.isPending
                                   ? Kirigami.Theme.neutralTextColor
                                   : Kirigami.Theme.disabledTextColor
                            elide: Text.ElideRight
                        }
                    }

                    // Two files naming one URL: the row says which other file
                    // keeps the repository alive after this one goes.
                    QQC2.Label {
                        visible: modelData.duplicates.length > 0
                        text: i18nd("kxbps", "Also in %1", modelData.duplicates.join(", "))
                        font: Kirigami.Theme.smallFont
                        color: Kirigami.Theme.neutralTextColor
                    }

                    QQC2.Label {
                        visible: modelData.signature.length > 0
                        text: view.signatureText(modelData)
                        font: Kirigami.Theme.smallFont
                        color: view.signatureColor(modelData)
                    }

                    // The package is the switch.
                    QQC2.Switch {
                        id: extraSwitch
                        visible: repoRow.isExtra
                        enabled: view.switchEnabled(modelData)
                        Accessible.name: view.title(modelData)
                Accessible.description: modelData.duplicates.length > 0
                                        ? i18nd("kxbps", "Also in %1", modelData.duplicates.join(", "))
                                        : modelData.file
                        Accessible.checked: modelData.inUse
                        onClicked: {
                            extraSwitch.checked = modelData.inUse
                            view.toggle(modelData)
                        }
                        Binding {
                            target: extraSwitch
                            property: "checked"
                            value: modelData.inUse
                            restoreMode: Binding.RestoreNone
                        }
                    }

                    // A file under /etc/xbps.d can be removed; the main
                    // repository cannot, and says why.
                    ActionButton {
                        iconOnly: true
                        visible: repoRow.isFile
                        icon.name: modelData.main ? "object-locked" : "edit-delete"
                        caption: i18nd("kxbps", "Remove repository")
                        enabled: view.ready && !view.busy && !view.repoProbeBusy && !modelData.main
                                 && view.repoCount > 1
                        Accessible.name: modelData.main
                                        ? i18nd("kxbps", "The main repository cannot be removed")
                                        : i18nd("kxbps", "Remove the repository %1", modelData.url)
                        QQC2.ToolTip.text: modelData.main
                                           ? i18nd("kxbps", "The main repository: change it on the Mirror servers page.")
                                           : i18nd("kxbps", "Remove the repository %1", modelData.url)
                        QQC2.ToolTip.visible: hovered
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                        onClicked: view.askRemove(modelData)
                    }
                }
            }
        }

        Kirigami.Separator {
            Layout.fillWidth: true
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            text: i18ndp("kxbps", "%1 repository", "%1 repositories", view.repoCount)
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight
        }
    }

    // A removal names the file and the URL before polkit asks for a password:
    // the file may be one the user wrote by hand.
    QQC2.Dialog {
        id: removeConfirm
        title: i18nd("kxbps", "Remove repository")
        modal: true
        anchors.centerIn: parent
        footer: DialogFooter {
            Item {
                Layout.fillWidth: true
            }

            ActionButton {
                caption: i18nd("kxbps", "Cancel")
                onClicked: removeConfirm.reject()
            }

            ActionButton {
                caption: i18nd("kxbps", "Remove repository")
                onClicked: removeConfirm.accept()
            }
        }
        onAccepted: {
            if (view.confirmRow !== null) {
                view.remove(view.confirmRow)
            }
            view.confirmRow = null
        }
        onRejected: view.confirmRow = null

        // Three lines, not one paragraph: the file, what happens to the repository, and the
        // URL on its own so a long one wraps instead of pushing the dialog apart.
        ColumnLayout {
            spacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.WordWrap
                color: Kirigami.Theme.textColor
                text: i18nd("kxbps", "Remove this repository?")
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.WrapAnywhere
                font.family: "monospace"
                color: Kirigami.Theme.textColor
                text: view.confirmRow === null ? "" : view.confirmRow.url
            }

            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                color: Kirigami.Theme.textColor
                text: view.confirmRow === null
                      ? ""
                      : i18nd("kxbps", "File: %1", view.confirmRow.file)
            }
        }
    }
}
