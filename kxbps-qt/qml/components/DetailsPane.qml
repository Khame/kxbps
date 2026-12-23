// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Szczegóły wybranego pakietu.
// Header and actions stay; facts scroll.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons
import "../Tint.js" as Tint

Rectangle {
    id: pane

    property var catalogBackend
    property var installedBackend
    // Selected `name-version_revision`; empty closes the pane.
    property string packageName: ""
    // Name without version, for the title.
    // A pkgver cannot be split on '-'.
    // Names like `lib32-glibc` contain hyphens.
    property string packageLabel: ""

    // Job the hold toggle started.
    // The window shows prompt, log, result.
    signal holdStarted(var started)
    // `×` drops the selection and closes.
    signal closeRequested()

    // Bumped on store changes; `info` re-reads.
    // The backend hands out copies, no signal.
    property int refreshToken: 0

    // Panel is its own surface.
    // Page carries View colours.
    // Panel takes the window coluor.
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    Kirigami.Theme.inherit: false
    color: Kirigami.Theme.backgroundColor

    readonly property var info: {
        pane.refreshToken
        pane.catalogBackend.factsRevision
        if (!pane.catalogBackend || pane.packageName.length === 0) {
            return ({})
        }
        if (pane.catalogBackend.factsPkgver !== pane.packageName) {
            // Selection moved; old facts do not apply.
            return ({})
        }
        return pane.catalogBackend.get(pane.packageName)
    }
    readonly property bool installed: pane.info.installed === true
    readonly property var dependents: pane.info.requiredBy !== undefined && pane.info.requiredBy.length > 0
                                     ? pane.info.requiredBy.split(", ") : []
    // xbps sends dependencies as one comma string.
    readonly property var dependsList: pane.info.depends !== undefined && pane.info.depends.length > 0
                                       ? pane.info.depends.split(", ") : []
    readonly property bool orphan: pane.installed && !pane.info.explicit && pane.dependents.length === 0

    // Version from pkgver, before facts arrive.
    readonly property string version: pane.catalogBackend ? pane.catalogBackend.versionOf(pane.packageName) : ""
    readonly property string name: pane.info.name !== undefined ? pane.info.name : pane.packageLabel
    // One-line description from xbps.
    // Empty if xbps refused to describe it.
    readonly property string summary: pane.info.short !== undefined ? pane.info.short : ""
    // Facts failed; say so, no blaks.
    readonly property string errorKey: pane.catalogBackend ? pane.catalogBackend.factsError : ""
    readonly property var errorArgs: pane.catalogBackend ? pane.catalogBackend.factsErrorArgs : []
    // Mirrors `packageName`; checks wait for facts.
    readonly property string factsPkgver: pane.catalogBackend ? pane.catalogBackend.factsPkgver : ""
    readonly property bool factsReady: pane.factsPkgver === pane.packageName && pane.info.name !== undefined
    readonly property bool loading: pane.packageName.length > 0 && !pane.factsReady
                                    && pane.errorKey.length === 0
    readonly property bool failed: pane.packageName.length > 0 && !pane.factsReady
                                   && pane.errorKey.length > 0

    // Queued action for this package, or empty.
    readonly property string queuedAction: {
        pane.refreshToken
        return pane.installedBackend ? pane.installedBackend.queuedAction(pane.name) : ""
    }

    // What the button does.
    // Update outranks installed: the new versiion matters.
    readonly property string actionToken: pane.info.isUpdate ? "update"
                                        : (pane.installed ? "remove" : "install")
    readonly property string actionLabel: pane.queuedAction.length > 0
                                          ? i18nd("kxbps", "Remove from the queue")
                                          : (pane.info.isUpdate ? i18nd("kxbps", "Queue the update")
                                             : (pane.installed ? i18nd("kxbps", "Queue removal")
                                                               : i18nd("kxbps", "Queue installation")))
    readonly property string actionIcon: pane.queuedAction.length > 0 ? "edit-clear"
                                        : (pane.info.isUpdate ? "system-software-update"
                                           : (pane.installed ? "" : "document-save"))
    // Remove: our glyph, no red bin.
    readonly property string actionSymbol: pane.actionIcon.length === 0 ? Icons.remove : ""

    // Arrow only when both versions differ.
    readonly property string versionValue: {
        const available = pane.version
        const installedVersion = pane.info.installedVersion !== undefined ? pane.info.installedVersion : ""
        if (pane.installed && installedVersion.length > 0 && available.length > 0
                && installedVersion !== available) {
            return i18nd("kxbps", "%1 → %2", installedVersion, available)
        }
        return available
    }

    readonly property string stateText: !pane.installed ? i18nd("kxbps", "Not installed")
                                        : (pane.orphan ? i18nd("kxbps", "Orphan")
                                           : (pane.info.explicit ? i18nd("kxbps", "Installed manually")
                                                                 : i18nd("kxbps", "Dependency")))
    readonly property color stateColor: !pane.installed || pane.orphan
                                        ? Kirigami.Theme.disabledTextColor
                                        : Kirigami.Theme.positiveTextColor

    // Two columns need name and constraint.
    // Narrower rows take the full width.
    readonly property bool wideDeps: pane.width >= Kirigami.Units.gridUnit * 26

    XbpsErrors { id: xbpsErrors }

    function errorText(key, args) {
        const shared = xbpsErrors.text(key, args)
        if (shared.length > 0) {
            return shared
        }
        return i18nd("kxbps", "Could not read the package: %1",
                     args.length > 0 ? args[0] : "")
    }

    // `glibc>=2.41_1` is one xbps token.
    // Draw name and constraint apart.
    // Neither half is dropped.
    function splitConstraint(token) {
        const operators = [">=", "<=", ">", "<", "="]
        for (let i = 0; i < operators.length; ++i) {
            const at = token.indexOf(operators[i])
            if (at > 0) {
                return { name: token.substring(0, at), constraint: token.substring(at) }
            }
        }
        return { name: token, constraint: "" }
    }

    onPackageNameChanged: {
        if (pane.packageName.length > 0 && pane.catalogBackend) {
            pane.catalogBackend.requestFacts(pane.packageName)
        }
    }

    Component.onCompleted: {
        if (pane.packageName.length > 0 && pane.catalogBackend) {
            pane.catalogBackend.requestFacts(pane.packageName)
        }
    }

    Connections {
        target: pane.installedBackend
        // One revision per store change.
        // Even a hold toggle counts.
        function onStateRevisionChanged() {
            pane.refreshToken++
            // Installed records moved; cached facts are gone.
            // Ask again for the shown package.
            if (pane.packageName.length > 0 && pane.catalogBackend) {
                pane.catalogBackend.requestFacts(pane.packageName)
            }
        }
    }

    // Label muted; value is content.
    component Field: ColumnLayout {
        id: field

        // No inline initalisers; they replace the binding.
        property string label
        property string value

        Layout.fillWidth: true
        Layout.minimumWidth: 0
        spacing: Kirigami.Units.smallSpacing / 2

        QQC2.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: field.label
            font: Kirigami.Theme.defaultFont
            color: Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: field.value.length > 0 ? field.value : "—"
            textFormat: Text.PlainText
            color: Kirigami.Theme.textColor
            wrapMode: Text.WrapAnywhere
        }
    }

    // One info line: label and value.
    // The value wraps, never elides.
    component InfoRow: RowLayout {
        id: row

        property string label
        property string value
        property bool link: false

        Layout.fillWidth: true
        Layout.minimumWidth: 0
        spacing: Kirigami.Units.largeSpacing

        QQC2.Label {
            Layout.preferredWidth: Kirigami.Units.gridUnit * 8
            Layout.alignment: Qt.AlignTop
            text: row.label
            font: Kirigami.Theme.defaultFont
            color: Kirigami.Theme.disabledTextColor
            wrapMode: Text.Wrap
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.alignment: Qt.AlignTop
            text: row.value.length > 0 ? row.value : "—"
            textFormat: Text.PlainText
            color: row.link ? Kirigami.Theme.linkColor : Kirigami.Theme.textColor
            wrapMode: Text.WrapAnywhere

            MouseArea {
                anchors.fill: parent
                enabled: row.link
                cursorShape: Qt.PointingHandCursor
                onClicked: Qt.openUrlExternally(row.value)
            }
        }
    }

    // Name and constraint.
    component DepRow: RowLayout {
        id: dep

        property string depName
        property string depConstraint

        Layout.fillWidth: true
        Layout.minimumWidth: 0
        spacing: Kirigami.Units.smallSpacing

        QQC2.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: dep.depName
            textFormat: Text.PlainText
            color: Kirigami.Theme.textColor
            elide: Text.ElideRight
        }

        QQC2.Label {
            Layout.alignment: Qt.AlignRight
            text: dep.depConstraint
            visible: text.length > 0
            textFormat: Text.PlainText
            color: Kirigami.Theme.textColor
        }
    }

    component DepGrid: GridLayout {
        id: grid

        property var names
        property bool twoColumns: false

        Layout.fillWidth: true
        Layout.minimumWidth: 0
        columns: grid.twoColumns ? 2 : 1
        columnSpacing: Kirigami.Units.largeSpacing * 2
        rowSpacing: Kirigami.Units.smallSpacing

        Repeater {
            model: grid.names

            DepRow {
                property var parts: pane.splitConstraint(modelData)
                depName: parts.name
                depConstraint: parts.constraint
            }
        }
    }

    // Section title: bold, text colour.
    // Weight separates heading from value.
    component Heading: QQC2.Label {
        font.bold: true
        font.pointSize: Kirigami.Theme.defaultFont.pointSize
        color: Kirigami.Theme.textColor
    }

    // Header: what the package is.
    RowLayout {
        id: header
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.largeSpacing

        // One generic icon, never a package picture.
        // The catalogue has none.
        Rectangle {
            implicitWidth: Kirigami.Units.iconSizes.large + Kirigami.Units.smallSpacing * 2
            implicitHeight: implicitWidth
            radius: Kirigami.Units.smallSpacing
            color: Kirigami.Theme.alternateBackgroundColor

            Kirigami.Icon {
                anchors.centerIn: parent
                source: "package-x-generic"
                implicitWidth: Kirigami.Units.iconSizes.large
                implicitHeight: Kirigami.Units.iconSizes.large
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            spacing: Kirigami.Units.smallSpacing / 2

            RowLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: Kirigami.Units.smallSpacing

                QQC2.Label {
                    Layout.maximumWidth: pane.width * 0.6
                    text: pane.name
                    textFormat: Text.PlainText
                    font.bold: true
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.15
                    color: Kirigami.Theme.textColor
                    elide: Text.ElideRight
                }

                // tutaj nic nie zgadujemy
                // State only when facts arrive.
                // In flight is not 'not installed'.
                Rectangle {
                    visible: pane.factsReady
                    implicitWidth: Kirigami.Units.smallSpacing * 0.6
                    implicitHeight: implicitWidth
                    radius: implicitWidth / 2
                    color: pane.stateColor
                }

                QQC2.Label {
                    visible: pane.factsReady
                    text: pane.stateText
                    font: Kirigami.Theme.smallFont
                    color: Kirigami.Theme.textColor
                }

                Item {
                    Layout.fillWidth: true
                }
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: text.length > 0
                text: pane.summary
                textFormat: Text.PlainText
                font: Kirigami.Theme.defaultFont
                color: Kirigami.Theme.textColor
                maximumLineCount: 2
                wrapMode: Text.WordWrap
                elide: Text.ElideRight
            }
        }

        ActionButton {
            id: closeButton

            iconOnly: true
            caption: i18nd("kxbps", "Close the details")
            icon.name: "window-close"
            onClicked: pane.closeRequested()
        }
    }

    Kirigami.Separator {
        id: headerSeparator
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: header.bottom
        anchors.topMargin: Kirigami.Units.smallSpacing
    }

    // Body scrolls between header and actions.
    // Scrollbar gets its own strip.
    Flickable {
        id: body
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: headerSeparator.bottom
        anchors.bottom: actionSeparator.top
        anchors.margins: Kirigami.Units.largeSpacing
        anchors.bottomMargin: Kirigami.Units.smallSpacing
        clip: true
        contentWidth: Math.max(0, width - bodyBar.width)
        contentHeight: content.implicitHeight
        flickableDirection: Flickable.VerticalFlick
        boundsBehavior: Flickable.StopAtBounds

        QQC2.ScrollBar.vertical: QQC2.ScrollBar {
            id: bodyBar
            policy: QQC2.ScrollBar.AsNeeded
        }

        ColumnLayout {
            id: content
            width: body.contentWidth
            spacing: Kirigami.Units.largeSpacing

            // Read in flight: a spinner only.
            QQC2.BusyIndicator {
                visible: pane.loading
                running: visible
                Layout.alignment: Qt.AlignHCenter
                implicitWidth: Kirigami.Units.gridUnit * 2
                implicitHeight: Kirigami.Units.gridUnit * 2
            }

            // xbps refused: show the sentence.
            QQC2.Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: pane.failed
                text: pane.failed ? pane.errorText(pane.errorKey, pane.errorArgs) : ""
                color: Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                wrapMode: Text.WordWrap
            }

            // Nothing selected: say so, no blanks.
            QQC2.Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: pane.packageName.length === 0
                text: i18nd("kxbps", "Select a package to see its details.")
                color: Kirigami.Theme.disabledTextColor
                wrapMode: Text.WordWrap
            }

            // Four numbers for a decision.
            GridLayout {
                visible: pane.factsReady
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                columns: 2
                columnSpacing: Kirigami.Units.largeSpacing * 2
                rowSpacing: Kirigami.Units.largeSpacing

                Field {
                    label: i18nd("kxbps", "Version")
                    value: pane.versionValue
                }

                Field {
                    label: i18nd("kxbps", "Download")
                    value: pane.info.download !== undefined ? pane.info.download : ""
                }

                Field {
                    label: i18nd("kxbps", "On disk")
                    value: pane.info.size !== undefined ? pane.info.size : ""
                }

                Field {
                    label: i18nd("kxbps", "Update hold")
                    value: pane.info.held ? i18nd("kxbps", "On hold") : i18nd("kxbps", "Not on hold")
                }
            }

            Kirigami.Separator {
                visible: pane.factsReady
                Layout.fillWidth: true
            }

            // Source and builder, all on screen.
            // No section to unfold.
            ColumnLayout {
                visible: pane.factsReady
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: Kirigami.Units.smallSpacing * 2

                Heading {
                    text: i18nd("kxbps", "Package information")
                }

                InfoRow {
                    label: i18nd("kxbps", "Repository")
                    value: pane.info.repo !== undefined ? pane.info.repo : ""
                }

                InfoRow {
                    label: i18nd("kxbps", "Project page")
                    value: pane.info.homepage !== undefined ? pane.info.homepage : ""
                    link: value.length > 0
                }

                InfoRow {
                    label: i18nd("kxbps", "Maintainer")
                    value: pane.info.maintainer !== undefined ? pane.info.maintainer : ""
                }

                InfoRow {
                    label: i18nd("kxbps", "License")
                    value: pane.info.license !== undefined ? pane.info.license : ""
                }

                InfoRow {
                    label: i18nd("kxbps", "Architecture")
                    value: pane.info.architecture !== undefined ? pane.info.architecture : ""
                }

                InfoRow {
                    visible: pane.installed
                    label: i18nd("kxbps", "Installed on")
                    value: pane.info.installDate !== undefined ? pane.info.installDate : ""
                }
            }

            Kirigami.Separator {
                visible: pane.factsReady
                Layout.fillWidth: true
            }

            // Two xbps lists, real counts.
            ColumnLayout {
                visible: pane.factsReady
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: Kirigami.Units.smallSpacing

                RowLayout {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    spacing: Kirigami.Units.smallSpacing

                    Heading {
                        text: i18nd("kxbps", "Dependencies")
                    }

                    QQC2.Label {
                        text: pane.dependsList.length
                        font: Kirigami.Theme.smallFont
                        color: Kirigami.Theme.disabledTextColor
                    }
                }

                DepGrid {
                    names: pane.dependsList
                    twoColumns: pane.wideDeps
                }

                // Empty means 'not read'; say it.
                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    visible: pane.dependsList.length === 0
                    text: i18nd("kxbps", "No dependencies")
                    color: Kirigami.Theme.disabledTextColor
                }

                RowLayout {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.topMargin: Kirigami.Units.largeSpacing
                    spacing: Kirigami.Units.smallSpacing

                    Heading {
                        text: i18nd("kxbps", "Required by")
                    }

                    QQC2.Label {
                        text: pane.dependents.length
                        font: Kirigami.Theme.smallFont
                        color: Kirigami.Theme.disabledTextColor
                    }
                }

                DepGrid {
                    names: pane.dependents
                    twoColumns: pane.wideDeps
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    visible: pane.dependents.length === 0
                    text: i18nd("kxbps", "Nothing depends on it")
                    color: Kirigami.Theme.disabledTextColor
                }
            }
        }
    }

    Kirigami.Separator {
        id: actionSeparator
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: actions.top
        // Same gap as the block bottom.
        // The row must not look glued.
        anchors.bottomMargin: Kirigami.Units.largeSpacing
    }

    // Actions stay pinned; the list scrolls under.
    // The queue action closes the panel.
    ColumnLayout {
        id: actions
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.smallSpacing

        GridLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            columns: 3
            columnSpacing: Kirigami.Units.smallSpacing
            rowSpacing: Kirigami.Units.smallSpacing

            ActionButton {
                Layout.fillWidth: true
                caption: i18nd("kxbps", "Files")
                icon.name: "document-open"
                enabled: pane.packageName.length > 0
                Accessible.name: i18nd("kxbps", "Files of the package")
                onClicked: filesDialog.open()
            }

            ActionButton {
                Layout.fillWidth: true
                caption: i18nd("kxbps", "Project page")
                symbolName: Icons.website
                visible: pane.factsReady
                         && pane.info.homepage !== undefined && pane.info.homepage.length > 0
                onClicked: Qt.openUrlExternally(pane.info.homepage)
            }

            ActionButton {
                Layout.fillWidth: true
                visible: pane.installed
                caption: pane.info.held ? i18nd("kxbps", "Unhold") : i18nd("kxbps", "Hold")
                icon.name: pane.info.held ? "object-unlocked" : "object-locked"
                enabled: pane.factsReady
                onClicked: pane.holdStarted(pane.installedBackend.toggleHold(pane.name))
            }
        }

        GridLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            columns: 2
            columnSpacing: Kirigami.Units.smallSpacing
            rowSpacing: Kirigami.Units.smallSpacing

            ActionButton {
                Layout.fillWidth: true
                visible: pane.installed && !pane.info.isUpdate
                caption: i18nd("kxbps", "Reinstall")
                icon.name: "view-refresh"
                enabled: pane.factsReady
                onClicked: pane.installedBackend.toggleQueue(pane.name, "reinstall")
            }

            ActionButton {
                Layout.fillWidth: true
                caption: pane.actionLabel
                icon.name: pane.actionIcon
                symbolName: pane.actionSymbol
                enabled: pane.factsReady
                onClicked: {
                    if (pane.queuedAction.length > 0) {
                        pane.installedBackend.removeQueued(pane.name)
                    } else {
                        pane.installedBackend.toggleQueue(pane.name, pane.actionToken)
                    }
                }
            }
        }
    }

    PackageFilesDialog {
        id: filesDialog
        catalogBackend: pane.catalogBackend
        packageName: pane.packageName
        packageLabel: pane.name
    }
}
