// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// Cache cleanup with measured sizes.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "."

Kirigami.AbstractCard {
    id: section

    property var installedBackend

    signal cacheStarted(var startedJob)

    // The question depends on the depth.
    property bool deepClean: false

    // One cleanup at a time.
    property bool cleaning: false
    property int cleanGeneration: 0

    readonly property alias confirmDialog: cacheConfirm

    readonly property var backend: installedBackend
    readonly property string state: backend && backend.cacheState !== undefined
                                    ? backend.cacheState : "idle"
    readonly property bool scanning: state === "scanning"
    readonly property bool hasResult: backend && backend.cacheCheckedAt > 0
    readonly property bool failed: backend && backend.cacheErrorKey !== undefined
                                   && backend.cacheErrorKey.length > 0
    readonly property bool stale: hasResult && backend && backend.cacheStale === true
    readonly property bool busy: scanning || cleaning
    readonly property bool hasPath: backend && backend.cachePath
                                    && backend.cachePath.length > 0
    readonly property real outdatedBytes: backend ? bytes(backend.cacheOutdatedBytes) : 0
    readonly property real uninstalledBytes: backend ? bytes(backend.cacheUninstalledBytes) : 0

    function bytes(value) {
        return Number(value) || 0
    }

    function canClean(value) {
        return hasResult && bytes(value) > 0 && !busy
    }

    function totalText() {
        return hasResult && backend.cacheTotal ? backend.cacheTotal : "—"
    }

    function outdatedText() {
        return hasResult && backend.cacheOutdated ? backend.cacheOutdated : "—"
    }

    function uninstalledText() {
        return hasResult && backend.cacheUninstalled ? backend.cacheUninstalled : "—"
    }

    function checkedText() {
        if (!hasResult) {
            return ""
        }
        return Qt.formatTime(new Date(backend.cacheCheckedAt), "HH:mm")
    }

    function scanCache() {
        if (backend && typeof backend.scanCache === "function" && !busy) {
            backend.scanCache()
        }
    }

    function cleanCache(deep) {
        section.deepClean = deep
        cacheConfirm.open()
    }

    function startClean(deep) {
        const job = backend.cleanCache(deep)
        if (job === null) {
            return
        }
        section.cleaning = true
        section.cleanGeneration += 1
        const generation = section.cleanGeneration
        if (job.done) {
            section.finishClean(generation, job)
        } else {
            job.doneChanged.connect(function() {
                section.finishClean(generation, job)
            })
        }
        section.cacheStarted(job)
    }

    function finishClean(generation, job) {
        if (generation !== section.cleanGeneration || !job.done) {
            return
        }
        section.cleaning = false
        if (!job.cancelled) {
            section.scanCache()
        }
    }

    function errorText() {
        if (!backend) {
            return ""
        }
        const key = backend.cacheErrorKey || ""
        const args = backend.cacheErrorArgs || []
        switch (key) {
        case "errorCacheMissing":
            return i18nd("kxbps", "The cache directory %1 does not exist.", args[0] || "")
        case "errorCacheRead":
            return i18nd("kxbps", "Could not read %1: %2", args[0] || "", args[1] || "")
        case "errorCacheConfig":
            return i18nd("kxbps", "Could not read the xbps configuration %1: %2",
                         args[0] || "", args[1] || "")
        case "errorCacheXbps":
            return i18nd("kxbps", "xbps could not measure the cache (%1): %2",
                         args[0] || "", args[1] || "")
        case "errorCacheOutput":
            return i18nd("kxbps", "xbps printed an unexpected line: %1", args[0] || "")
        case "errorCacheChanged":
            return i18nd("kxbps", "The cache changed while measuring %1; try again.",
                         args[0] || "")
        }
        return ""
    }

    function confirmText() {
        const size = section.hasResult
                     ? (deepClean ? section.uninstalledText() : section.outdatedText())
                     : ""
        if (size.length === 0 || size === "—") {
            return deepClean
                ? i18nd("kxbps", "Remove the archives of packages that are not installed, and any damaged ones? The size could not be measured. Installed packages stay installed.")
                : i18nd("kxbps", "Remove the outdated archives no repository offers any more, and any damaged ones? The size could not be measured. Installed packages stay installed.")
        }
        return deepClean
            ? i18nd("kxbps", "Remove the archives of packages that are not installed, and any damaged ones? About %1 will be freed. Installed packages stay installed.", size)
            : i18nd("kxbps", "Remove the outdated archives no repository offers any more, and any damaged ones? About %1 will be freed. Installed packages stay installed.", size)
    }

    contentItem: ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.Heading {
            Layout.fillWidth: true
            level: 3
            text: i18nd("kxbps", "Cache")
        }

        QQC2.Label {
            Layout.fillWidth: true
            text: section.hasPath
                  ? i18nd("kxbps", "Downloaded package archives in %1.",
                          section.backend.cachePath)
                  : i18nd("kxbps", "Downloaded package archives in the xbps cache.")
            wrapMode: Text.WordWrap
            color: Kirigami.Theme.disabledTextColor
        }

        GridLayout {
            Layout.fillWidth: true
            columns: 3
            columnSpacing: Kirigami.Units.largeSpacing
            rowSpacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                text: i18nd("kxbps", "Size")
            }

            QQC2.Label {
                Layout.fillWidth: true
                text: section.totalText()
            }

            RowLayout {
                spacing: Kirigami.Units.smallSpacing

                QQC2.BusyIndicator {
                    running: section.scanning
                    visible: section.scanning
                    Layout.preferredWidth: Kirigami.Units.gridUnit
                    Layout.preferredHeight: Kirigami.Units.gridUnit
                }

                ActionButton {
                    caption: i18nd("kxbps", "Check")
                    Accessible.name: i18nd("kxbps", "Check the cache")
                    enabled: !section.busy
                    onClicked: section.scanCache()
                }
            }

            QQC2.Label {
                text: i18nd("kxbps", "Outdated packages")
                QQC2.ToolTip.text: i18nd("kxbps", "No repository offers them any more, or the cached file is damaged.")
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            }

            QQC2.Label {
                Layout.fillWidth: true
                text: section.outdatedText()
            }

            ActionButton {
                caption: i18nd("kxbps", "Clean")
                Accessible.name: i18nd("kxbps", "Clean outdated packages")
                enabled: section.canClean(section.outdatedBytes)
                onClicked: section.cleanCache(false)
            }

            QQC2.Label {
                text: i18nd("kxbps", "Packages not installed")
                QQC2.ToolTip.text: i18nd("kxbps", "Their exact version is not installed, or the cached file is damaged.")
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            }

            QQC2.Label {
                Layout.fillWidth: true
                text: section.uninstalledText()
            }

            ActionButton {
                caption: i18nd("kxbps", "Clean")
                Accessible.name: i18nd("kxbps", "Clean packages not installed")
                enabled: section.canClean(section.uninstalledBytes)
                onClicked: section.cleanCache(true)
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            visible: section.hasResult
            text: i18nd("kxbps", "checked %1", section.checkedText())
            color: Kirigami.Theme.disabledTextColor
        }

        QQC2.Label {
            Layout.fillWidth: true
            text: i18nd("kxbps", "Cleaning does not uninstall any packages.")
            color: Kirigami.Theme.disabledTextColor
            wrapMode: Text.WordWrap
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: section.failed
            type: Kirigami.MessageType.Error
            text: section.errorText()
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: section.stale
            type: Kirigami.MessageType.Warning
            text: i18nd("kxbps", "These figures may be out of date. Check again.")
        }
    }

    QQC2.Dialog {
        id: cacheConfirm
        title: i18nd("kxbps", "Clean the cache")
        modal: true
        anchors.centerIn: parent
        implicitWidth: Kirigami.Units.gridUnit * 26
        footer: DialogFooter {
            Item {
                Layout.fillWidth: true
            }

            ActionButton {
                caption: i18nd("kxbps", "Cancel")
                onClicked: cacheConfirm.reject()
            }

            ActionButton {
                caption: i18nd("kxbps", "Apply")
                onClicked: cacheConfirm.accept()
            }
        }

        onAccepted: section.startClean(section.deepClean)

        QQC2.Label {
            width: Kirigami.Units.gridUnit * 24
            wrapMode: Text.WordWrap
            text: section.confirmText()
        }
    }
}
