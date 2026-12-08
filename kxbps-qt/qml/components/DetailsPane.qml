// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The details of the selected package, to the right of the table. The header and the
// actions stay put while the facts and the dependency lists scroll.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons

Rectangle {
    id: pane

    property var catalogBackend
    property var installedBackend
    // The selected package as `name-version_revision`; empty closes the pane.
    property string packageName: ""
    // The name without the version, for the title before the facts arrive: a `pkgver`
    // cannot be split on "-", because names like `lib32-glibc` have hyphens of their own.
    property string packageLabel: ""

    // The job the hold toggle started, so the window can show its prompt, log
    // and result like any other privileged action.
    signal holdStarted(var started)
    // The header's `×`: the page drops the selection and closes the pane.
    signal closeRequested()

    // Bumped when the store changes, so `info` re-reads the snapshot: the
    // backend hands out a copy and has no notify signal for `get()`.
    property int refreshToken: 0

    // The panel is its own surface, not the page behind it: the page is the data
    // area and carries the View colour set, so the panel takes the window colour
    // and the palette's Base stays with the table.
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
            // The selection moved on: the previous facts are not this package.
            return ({})
        }
        return pane.catalogBackend.get(pane.packageName)
    }
    readonly property bool installed: pane.info.installed === true
    readonly property var dependents: pane.info.requiredBy !== undefined && pane.info.requiredBy.length > 0
                                     ? pane.info.requiredBy.split(", ") : []
    // xbps hands the dependencies over as one comma-separated string.
    readonly property var dependsList: pane.info.depends !== undefined && pane.info.depends.length > 0
                                       ? pane.info.depends.split(", ") : []
    readonly property bool orphan: pane.installed && !pane.info.explicit && pane.dependents.length === 0

    // The version, even before the facts arrive: the pkgver carries it.
    readonly property string version: pane.catalogBackend ? pane.catalogBackend.versionOf(pane.packageName) : ""
    readonly property string name: pane.info.name !== undefined ? pane.info.name : pane.packageLabel
    // The one-line description xbps keeps for the package. Empty for a package
    // xbps refused to describe, and the header then shows only the name.
    readonly property string summary: pane.info.short !== undefined ? pane.info.short : ""
    // The facts failed to load: say so rather than showing blanks.
    readonly property string errorKey: pane.catalogBackend ? pane.catalogBackend.factsError : ""
    readonly property var errorArgs: pane.catalogBackend ? pane.catalogBackend.factsErrorArgs : []
    // The half of the read that mirrors `packageName`, so a check that needs
    // `info` waits for the facts instead of reading a map for another package.
    readonly property string factsPkgver: pane.catalogBackend ? pane.catalogBackend.factsPkgver : ""
    readonly property bool factsReady: pane.factsPkgver === pane.packageName && pane.info.name !== undefined
    readonly property bool loading: pane.packageName.length > 0 && !pane.factsReady
                                    && pane.errorKey.length === 0
    readonly property bool failed: pane.packageName.length > 0 && !pane.factsReady
                                   && pane.errorKey.length > 0

    // The action the queue already holds for this package, empty when it is not queued.
    readonly property string queuedAction: {
        pane.refreshToken
        return pane.installedBackend ? pane.installedBackend.queuedAction(pane.name) : ""
    }

    // What the one button does. An update outranks "installed", because the
    // reason the user opened the page is usually the new version.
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
    // The remove state has a glyph of our own, so the theme's red bin stays out.
    readonly property string actionSymbol: pane.actionIcon.length === 0 ? Icons.remove : ""

    // The installed → available arrow belongs only to a package whose two
    // versions are both known and actually differ.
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

    // Two dependency columns need room for a name and its constraint in each;
    // below that every row takes the full width.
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

    // `glibc>=2.41_1` is one token from xbps; the name and the constraint are
    // drawn apart so the versions line up, and neither half is dropped.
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
        // One revision per store mutation, including hold toggles that change
        // neither the installed nor the queue counter.
        function onStateRevisionChanged() {
            pane.refreshToken++
            // The backend drops its cached facts when the installed records move — a hold
            // changes one — so ask again for the package on screen.
            if (pane.packageName.length > 0 && pane.catalogBackend) {
                pane.catalogBackend.requestFacts(pane.packageName)
            }
        }
    }

    // One value under its label: the label small and muted, the value in the
    // text colour, because the value is the content and not a hint.
    component Field: ColumnLayout {
        id: field

        // No inline initialisers: a `property string value: ""` would replace
        // the binding the instance passes in.
        property string label
        property string value
        property bool mono: false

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
            font.family: field.mono ? "monospace" : Kirigami.Theme.defaultFont.family
            font.pointSize: Kirigami.Theme.defaultFont.pointSize
            color: Kirigami.Theme.textColor
            wrapMode: Text.WrapAnywhere
        }
    }

    // One line of the package information: a label column and the value, which
    // takes the rest and wraps instead of eliding.
    component InfoRow: RowLayout {
        id: row

        property string label
        property string value
        property bool mono: false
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
            font.family: row.mono ? "monospace" : Kirigami.Theme.defaultFont.family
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

    // One name and its constraint: the name takes the room, the version stays
    // at the right edge of its column, both monospace so the columns line up.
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
            font.family: "monospace"
            font.pointSize: Kirigami.Theme.defaultFont.pointSize
            color: Kirigami.Theme.textColor
            elide: Text.ElideRight
        }

        QQC2.Label {
            Layout.alignment: Qt.AlignRight
            text: dep.depConstraint
            visible: text.length > 0
            textFormat: Text.PlainText
            font.family: "monospace"
            font.pointSize: Kirigami.Theme.defaultFont.pointSize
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

    // The section title: bold and in the text colour, so a heading is told from
    // a value by weight, not by being dimmed.
    component Heading: QQC2.Label {
        font.bold: true
        font.pointSize: Kirigami.Theme.defaultFont.pointSize
        color: Kirigami.Theme.textColor
    }

    // A native action: the style draws the fill and the border from the Button
    // palette, so the panel looks like every other KDE button and follows the
    // scheme without a colour of ours.
    component PaneButton: QQC2.Button {
        id: paneButton

        // A glyph from the KXbps set. A `QQuickIcon` from a file keeps the
        // SVG's `currentColor`, so that button draws its own row; `caption` is
        // then the only label, because the style would paint a second one
        // under `text`.
        property string symbolName: ""
        property string caption: ""

        Kirigami.Theme.colorSet: Kirigami.Theme.Button
        Kirigami.Theme.inherit: false

        Layout.fillWidth: true
        implicitHeight: Kirigami.Units.gridUnit * 2.2
        padding: Kirigami.Units.smallSpacing
        flat: false

        text: symbolName.length > 0 ? "" : caption
        Accessible.name: caption
        icon.width: Kirigami.Units.iconSizes.small
        icon.height: Kirigami.Units.iconSizes.small

        contentItem: Loader {
            active: paneButton.symbolName.length > 0
            sourceComponent: symbolRow
        }

        Component {
            id: symbolRow

            RowLayout {
                spacing: Kirigami.Units.smallSpacing

                // The style centres the icon and the caption as one pair; two
                // spacers do the same here, so the glyph stays next to the word
                // instead of drifting to the edge.
                Item {
                    Layout.fillWidth: true
                }

                KxbpsIcon {
                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                    Layout.preferredHeight: Kirigami.Units.iconSizes.small
                    symbolicName: paneButton.symbolName
                }

                QQC2.Label {
                    text: paneButton.caption
                    font: Kirigami.Theme.defaultFont
                    color: Kirigami.Theme.textColor
                    elide: Text.ElideRight
                }

                Item {
                    Layout.fillWidth: true
                }
            }
        }
    }

    // The header: what the package is, at a glance.
    RowLayout {
        id: header
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.largeSpacing

        // One generic package icon, never a per-package picture: the catalogue
        // has none, and an invented one would be decoration.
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

                // The state only once the facts say it: a read in flight is not
                // "not installed".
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

        QQC2.ToolButton {
            id: closeButton

            implicitWidth: Kirigami.Units.iconSizes.small * 2
            implicitHeight: implicitWidth
            icon.name: "window-close"
            icon.width: Kirigami.Units.iconSizes.small
            icon.height: Kirigami.Units.iconSizes.small
            Accessible.name: i18nd("kxbps", "Close the details")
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

    // The body scrolls under the header and above the actions; the scrollbar
    // takes its own strip, or it covers the values.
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

            // A read in flight: a spinner, and nothing that could be mistaken
            // for the package's data.
            QQC2.BusyIndicator {
                visible: pane.loading
                running: visible
                Layout.alignment: Qt.AlignHCenter
                implicitWidth: Kirigami.Units.gridUnit * 2
                implicitHeight: Kirigami.Units.gridUnit * 2
            }

            // A package xbps refused to describe: the sentence, not empty fields.
            QQC2.Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: pane.failed
                text: pane.failed ? pane.errorText(pane.errorKey, pane.errorArgs) : ""
                color: Kirigami.Theme.negativeTextColor
                wrapMode: Text.WordWrap
            }

            // Nothing selected: say so rather than showing a grid of blanks.
            QQC2.Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: pane.packageName.length === 0
                text: i18nd("kxbps", "Select a package to see its details.")
                color: Kirigami.Theme.disabledTextColor
                wrapMode: Text.WordWrap
            }

            // The four numbers a decision needs, in one block.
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
                    mono: true
                }

                Field {
                    label: i18nd("kxbps", "Download")
                    value: pane.info.download !== undefined ? pane.info.download : ""
                    mono: true
                }

                Field {
                    label: i18nd("kxbps", "On disk")
                    value: pane.info.size !== undefined ? pane.info.size : ""
                    mono: true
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

            // Where it comes from and who built it: every field on screen, no
            // section to unfold first.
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
                    mono: true
                }

                InfoRow {
                    label: i18nd("kxbps", "Project page")
                    value: pane.info.homepage !== undefined ? pane.info.homepage : ""
                    mono: true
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
                    mono: true
                }

                InfoRow {
                    visible: pane.installed
                    label: i18nd("kxbps", "Installed on")
                    value: pane.info.installDate !== undefined ? pane.info.installDate : ""
                    mono: true
                }
            }

            Kirigami.Separator {
                visible: pane.factsReady
                Layout.fillWidth: true
            }

            // The two xbps lists, each with its real count from the backend.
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

                // An empty field reads as "not read"; say it instead.
                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    visible: pane.dependsList.length === 0
                    text: i18nd("kxbps", "No dependencies")
                    font: Kirigami.Theme.smallFont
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
                    font: Kirigami.Theme.smallFont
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
        // The same distance the block keeps at the bottom, so the row does not
        // look glued to the line above it.
        anchors.bottomMargin: Kirigami.Units.largeSpacing
    }

    // The actions, pinned: a long list scrolls under them instead of carrying
    // them away. The queue action closes the panel, where the destructive
    // gesture belongs.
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

            PaneButton {
                caption: i18nd("kxbps", "Files")
                icon.name: "document-open"
                enabled: pane.packageName.length > 0
                Accessible.name: i18nd("kxbps", "Files of the package")
                onClicked: filesDialog.open()
            }

            PaneButton {
                caption: i18nd("kxbps", "Project page")
                symbolName: Icons.website
                visible: pane.factsReady
                         && pane.info.homepage !== undefined && pane.info.homepage.length > 0
                onClicked: Qt.openUrlExternally(pane.info.homepage)
            }

            PaneButton {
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

            PaneButton {
                visible: pane.installed && !pane.info.isUpdate
                caption: i18nd("kxbps", "Reinstall")
                icon.name: "view-refresh"
                enabled: pane.factsReady
                onClicked: pane.installedBackend.toggleQueue(pane.name, "reinstall")
            }

            PaneButton {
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
