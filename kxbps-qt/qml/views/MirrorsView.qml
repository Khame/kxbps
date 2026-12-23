// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// The mirror list and the repository state.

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


    // Column widths shared by header and rows.
    readonly property real addressWidth: Kirigami.Units.gridUnit * 13
    readonly property real regionWidth: Kirigami.Units.gridUnit * 4
    readonly property real tierWidth: Kirigami.Units.gridUnit * 4
    // Five units cut Polish "Opóźnienie".
    readonly property real latencyWidth: Kirigami.Units.gridUnit * 7
    readonly property real stateWidth: Kirigami.Units.gridUnit * 13
    readonly property real countWidth: Kirigami.Units.gridUnit * 6
    readonly property real signatureWidth: Kirigami.Units.gridUnit * 8
    readonly property real fileWidth: Kirigami.Units.gridUnit * 18

    // Repository rows from xbps-qeury -L.
    property var repos: []
    // Scrollbar strip; keeps badge uncut.
    readonly property real mirrorScrollBarSpace: mirrorBar.visible ? mirrorBar.width : 0

    // Region codes published as JSON.
    readonly property var regionCodes: Wire.array(view.mirrorBackend.model.regionCodes)

    // Region codes are data, not copy.
    function regionLabel(code) {
        switch (code) {
        case "EU":
            return i18nd("kxbps", "Europe")
        case "NA":
            return i18nd("kxbps", "North America")
        case "AS":
            return i18nd("kxbps", "Asia")
        case "OC":
            return i18nd("kxbps", "Oceania")
        case "SA":
            return i18nd("kxbps", "South America")
        case "World":
            return i18nd("kxbps", "Worldwide")
        }
        return code
    }

    // Combo regions in model order.
    readonly property var filterRegions: view.regionCodes.filter(code => code !== "World")

    // Regions, Worldwide, then Failed filter.
    function filterEntries() {
        const entries = []
        const regions = view.filterRegions
        for (let i = 0; i < regions.length; ++i) {
            entries.push(view.regionLabel(regions[i]))
        }
        entries.push(i18nd("kxbps", "Worldwide"))
        entries.push(i18nd("kxbps", "Failed"))
        return entries
    }

    // Index of the current filter entry.
    readonly property int filterIndex: {
        const model = view.mirrorBackend.model
        const regions = view.filterRegions
        if (model.regionFilter.length > 0) {
            const at = regions.indexOf(model.regionFilter)
            return at >= 0 ? at : regions.length
        }
        if (model.filter === 2) {
            return regions.length + 1
        }
        return regions.length
    }

    function applyFilter(index) {
        const model = view.mirrorBackend.model
        const regions = view.filterRegions
        if (index < regions.length) {
            model.filter = 0
            model.regionFilter = regions[index]
        } else if (index === regions.length) {
            // Worldwide means every mirror.
            model.filter = 0
            model.regionFilter = ""
        } else {
            model.regionFilter = ""
            model.filter = 2
        }
    }

    // URL host for footer sentence.
    function hostOf(url) {
        let rest = url.indexOf("://") >= 0 ? url.slice(url.indexOf("://") + 3) : url
        const slash = rest.indexOf("/")
        return slash >= 0 ? rest.slice(0, slash) : rest
    }

    // Lower count wins in -L order.
    function sortedRepos(list) {
        return list.slice().sort((a, b) => {
            const left = a.count < 0 ? -1 : a.count
            const right = b.count < 0 ? -1 : b.count
            if (left !== right) {
                return right - left
            }
            return a.url < b.url ? -1 : (a.url > b.url ? 1 : 0)
        })
    }

    onMirrorBackendChanged: repos = Wire.array(mirrorBackend ? mirrorBackend.systemRepos : "[]")
    Component.onCompleted: {
        repos = Wire.array(mirrorBackend ? mirrorBackend.systemRepos : "[]")
        // Europe first: nearest mirrors are likkely.
        if (mirrorBackend && mirrorBackend.model.regionFilter.length === 0) {
            mirrorBackend.model.regionFilter = "EU"
        }
    }

    Connections {
        target: view.mirrorBackend
        function onSystemReposChanged() {
            view.repos = Wire.array(view.mirrorBackend.systemRepos)
        }
            // Refresh repos once backend answers.
        function onSystemLoadingChanged() {
            if (!view.mirrorBackend.systemLoading) {
                view.repos = Wire.array(view.mirrorBackend.systemRepos)
            }
        }
    }

    StackLayout {
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom

        ColumnLayout {
            spacing: 0

            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true

                // Header sibling, not list overlay.
                Item {
                    id: mirrorHeader
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    height: Kirigami.Units.gridUnit * 2

                    Rectangle {
                        anchors.fill: parent
                        color: Kirigami.Theme.alternateBackgroundColor
                    }

                    Kirigami.Separator {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                    }

                    RowLayout {
                        anchors.fill: parent
                        // Same gutter as the rows.
                        anchors.leftMargin: Kirigami.Units.gridUnit * 2
                        anchors.rightMargin: Kirigami.Units.largeSpacing
                                             + view.mirrorScrollBarSpace
                        spacing: Kirigami.Units.largeSpacing

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: i18nd("kxbps", "Server")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            elide: Text.ElideRight
                        }

                        QQC2.Label {
                            Layout.preferredWidth: view.addressWidth
                            Layout.minimumWidth: view.addressWidth
                            Layout.maximumWidth: view.addressWidth
                            text: i18nd("kxbps", "Address")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            elide: Text.ElideRight
                        }

                        QQC2.Label {
                            Layout.preferredWidth: view.regionWidth
                            Layout.minimumWidth: view.regionWidth
                            Layout.maximumWidth: view.regionWidth
                            text: i18nd("kxbps", "Region")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                        }

                        QQC2.Label {
                            Layout.preferredWidth: view.tierWidth
                            Layout.minimumWidth: view.tierWidth
                            Layout.maximumWidth: view.tierWidth
                            // "Tier" is an xmirror term.
                            text: i18nd("kxbps", "Tier")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                        }

                        QQC2.Label {
                            Layout.preferredWidth: view.stateWidth
                            Layout.minimumWidth: view.stateWidth
                            Layout.maximumWidth: view.stateWidth
                            text: i18nd("kxbps", "State")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                        }

                        // Sort belongs to the model.
                        QQC2.Label {
                            Layout.preferredWidth: view.latencyWidth
                            Layout.minimumWidth: view.latencyWidth
                            Layout.maximumWidth: view.latencyWidth
                            // Ping is the measured round trip.
                            text: i18nd("kxbps", "Ping") + " "
                                  + (view.mirrorBackend.model.sortDescending ? "\u25BC" : "\u25B2")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            elide: Text.ElideRight
                            Accessible.role: Accessible.Button
                            Accessible.name: view.mirrorBackend.model.sortDescending
                                             ? i18nd("kxbps", "Latency, sorted slowest first")
                                             : i18nd("kxbps", "Latency, sorted fastest first")

                            MouseArea {
                                anchors.fill: parent
                                onClicked: view.mirrorBackend.model.sortDescending =
                                               !view.mirrorBackend.model.sortDescending
                            }
                        }
                    }
                }

                ListView {
                    id: mirrorList
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: mirrorHeader.bottom
                    anchors.bottom: parent.bottom
                    clip: true
                    model: view.mirrorBackend.model
                    QQC2.ScrollBar.vertical: QQC2.ScrollBar {
                        id: mirrorBar
                    }

                    delegate: MirrorDelegate {
                        width: mirrorList.width - view.mirrorScrollBarSpace
                        mirrorBackend: view.mirrorBackend
                        columns: view
                    }
                }

                QQC2.Label {
                    anchors.centerIn: parent
                    // List count, not snapshot size.
                    visible: mirrorList.count === 0
                    text: view.mirrorBackend.model.filter === 0
                          && view.mirrorBackend.model.regionFilter.length === 0
                          ? i18nd("kxbps", "No mirrors.")
                          : i18nd("kxbps", "No mirror matches this filter.")
                    color: Kirigami.Theme.disabledTextColor
                }
            }

            // Footer: what the list shows.
            Kirigami.Separator {
                Layout.fillWidth: true
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                Layout.topMargin: Kirigami.Units.smallSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing
                text: view.footerText()
                color: Kirigami.Theme.disabledTextColor
                elide: Text.ElideRight
            }

            // URL xbps resolves, tail included.
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing
                visible: view.mirrorBackend.systemRepository.length > 0
                text: i18nd("kxbps", "xbps reads %1",
                            view.mirrorBackend.systemRepository)
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
                elide: Text.ElideRight
            }

            // Refused selection: URL not allowed.
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                visible: view.mirrorBackend.currentMirrorError.length > 0
                text: messageText(view.mirrorBackend.currentMirrorError, [])
                color: Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                wrapMode: Text.WordWrap
            }

            // Configuration unreadable, not local-only.
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing
                visible: view.mirrorBackend.systemMirrorError.length > 0
                text: messageText(view.mirrorBackend.systemMirrorError,
                                  view.mirrorBackend.systemMirrorErrorArgs)
                color: Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                wrapMode: Text.WordWrap
            }
        }

    }

    // Footer count or sweep progress.
    function footerText() {
        if (view.mirrorBackend.probing) {
            // Batch total covers visible rows.
            return i18nd("kxbps", "%1 of %2 mirrors probed",
                         view.mirrorBackend.finishedCount, mirrorList.count)
        }
        return i18ndp("kxbps", "%1 mirror", "%1 mirrors", mirrorList.count)
    }

    // Backend sends key plus arguments.
    function messageText(key, args) {
        const values = args === undefined || args === null ? [] : args
        switch (key) {
        case "errorMirrorConfigRead":
            return values.length > 0 ? i18nd("kxbps", "Could not read the xbps configuration: %1.", values[0])
                                     : i18nd("kxbps", "Could not read the xbps configuration.")
        case "errorMirrorConfigParse":
            return i18nd("kxbps", "The xbps configuration could not be parsed.")
        case "errorMirrorWrite":
            return values.length > 0 ? i18nd("kxbps", "Could not write %1.", values[0])
                                     : i18nd("kxbps", "Could not write the xbps configuration.")
        case "errorMirrorUrlRefused":
            return i18nd("kxbps", "The helper refused the URL.")
        case "errorMirrorNotProbed":
            return i18nd("kxbps", "Check the mirror before applying it.")
        case "errorMirrorExtraRepositories":
            return i18nd("kxbps", "The xbps configuration has more than one repository= line, so the mirror switch is disabled.")
        }
        return key
    }
}
