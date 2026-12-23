// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Repositories xbps reads, plus extras.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../Wire.js" as Wire
import "../components"
import "../Tint.js" as Tint

Item {
    id: view

    property var mirrorBackend
    // Current or last finished job.
    property var job: null

    // Current privileged job; backend releases previous.
    signal jobStarted(var startedJob)

    readonly property var rows: Wire.array(mirrorBackend ? mirrorBackend.repoRows : "[]")
    readonly property int repoCount: mirrorBackend !== null ? mirrorBackend.repoCount : 0
    readonly property bool busy: mirrorBackend !== null && mirrorBackend.applyBusy
    readonly property bool repoProbeBusy: mirrorBackend !== null && mirrorBackend.repoProbeBusy
    readonly property string repoProbeKey: mirrorBackend !== null ? mirrorBackend.repoProbeKey : ""
    readonly property string repoProbeUrl: mirrorBackend !== null ? mirrorBackend.repoProbeUrl : ""
    readonly property bool ready: mirrorBackend !== null && mirrorBackend.repoHelperReady
    // Row whose privileged job runs.
    property string pendingRow: ""
    // File pending removal; null when closed.
    property var confirmRow: null
    // Key awaiting confirmation; null when closed.
    property var keyImport: null
    property string newUrl: ""

    onBusyChanged: {
        if (!view.busy) {
            view.pendingRow = ""
        }
    }

    // One row: extra id or file URL.
    function rowKey(row) {
        return row.extraId.length > 0 ? row.extraId : row.url
    }

    // Official repositories keep Void names.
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

    // Official named; othres show URL.
    function title(row) {
        return row.kind === "extra" ? view.extraName(row.extraId) : row.url
    }

    // URL, definig file, or package.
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
            return Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
        }
        return Kirigami.Theme.disabledTextColor
    }

    function pendingText(row) {
        return row.inUse
               ? i18nd("kxbps", "Removing…")
               : i18nd("kxbps", "Installing…")
    }

    // Why row has no switch.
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

    // Insatll needs no helper; removal may.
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

    function confirmKey() {
        if (view.mirrorBackend === null || view.keyImport === null) {
            return
        }
        const job = view.mirrorBackend.confirmRepositoryKey(view.keyImport.url,
                                                           view.keyImport.fingerprint)
        if (job === null) {
            return
        }
        view.newUrl = ""
        view.jobStarted(job)
    }

    // Refusal names the URL.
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

    // Only approved probes write.
    Connections {
        target: mirrorBackend
        function onRepoProbeBusyChanged() {
            if (view.mirrorBackend.repoProbeBusy || view.busy
                    || !view.mirrorBackend.repoProbeOk) {
                return
            }
            if (view.mirrorBackend.repoKeyFingerprint.length > 0) {
                view.keyImport = {
                    url: view.mirrorBackend.repoProbeUrl,
                    fingerprint: view.mirrorBackend.repoKeyFingerprint,
                    signedBy: view.mirrorBackend.repoKeySignedBy
                }
                keyDialog.open()
                return
            }
            const job = view.mirrorBackend.addRepository(view.mirrorBackend.repoProbeUrl)
            if (job !== null) {
                view.newUrl = ""
                view.jobStarted(job)
            }
        }
    }

    // An unknown key needs the user's confirmation.
    Connections {
        target: view.job
        function onDoneChanged() {
            if (view.job === null || !view.job.done
                    || view.job.labelKey !== "repoKeyImport") {
                return
            }
            const args = view.job.labelArgs
            if (args.length < 3) {
                return
            }
            view.newUrl = args[0]
            view.keyImport = {
                url: args[0],
                fingerprint: args[1],
                signedBy: args[2]
            }
            keyDialog.open()
        }
    }

    // Sentence for missing privileged half.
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

        // Add form: URL plus button.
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
                // Example URL, never translated.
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
            color: Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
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
            color: Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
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
                topPadding: 0
                bottomPadding: 0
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

                    // Two files naming one URL.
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

                    // The package is the swich.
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

                    // Main repository cannot be removed.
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

    // Unknown signing key: name the signer and fingerprint.
    QQC2.Dialog {
        id: keyDialog
        title: i18nd("kxbps", "Import repository key")
        modal: true
        anchors.centerIn: parent
        footer: DialogFooter {
            Item {
                Layout.fillWidth: true
            }

            ActionButton {
                caption: i18nd("kxbps", "Cancel")
                onClicked: keyDialog.reject()
            }

            ActionButton {
                caption: i18nd("kxbps", "Import key and add")
                onClicked: keyDialog.accept()
            }
        }
        onAccepted: {
            view.confirmKey()
            view.keyImport = null
        }
        onRejected: view.keyImport = null

        ColumnLayout {
            spacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.WrapAnywhere
                color: Kirigami.Theme.textColor
                text: view.keyImport === null
                      ? ""
                      : i18nd("kxbps", "The repository %1 is signed by an unknown key.",
                              view.keyImport.url)
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.WrapAnywhere
                color: Kirigami.Theme.textColor
                text: view.keyImport === null
                      ? ""
                      : i18nd("kxbps", "Signed by: %1", view.keyImport.signedBy)
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.WrapAnywhere
                color: Kirigami.Theme.textColor
                text: view.keyImport === null
                      ? ""
                      : i18nd("kxbps", "Fingerprint: %1", view.keyImport.fingerprint)
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.WordWrap
                color: Kirigami.Theme.disabledTextColor
                text: i18nd("kxbps", "xbps will import this key to verify the repository index. Import it only if you trust the repository and expect this fingerprint.")
            }
        }
    }

    // Removal names file and URL.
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

        // Three lines: file, effect, URL.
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
