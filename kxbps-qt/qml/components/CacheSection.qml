// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// Cache cleanup with measured sizes.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "."

ColumnLayout {
    id: section

    property var installedBackend

    signal cacheStarted(var startedJob)

    // The question depends on the depth.
    property bool deepClean: false

    readonly property alias confirmDialog: cacheConfirm

    readonly property var backend: installedBackend
    readonly property string state: backend && backend.cacheState !== undefined
                                    ? backend.cacheState : "idle"
    readonly property bool scanning: state === "scanning"
    readonly property bool ready: state === "ready"
    readonly property bool failed: state === "error"
    readonly property bool hasPath: backend && backend.cachePath
                                    && backend.cachePath.length > 0

    function outdatedSize() {
        return ready && backend && backend.cacheOutdated ? backend.cacheOutdated : ""
    }

    function uninstalledSize() {
        return ready && backend && backend.cacheUninstalled ? backend.cacheUninstalled : ""
    }

    function totalSize() {
        return ready && backend && backend.cacheTotal ? backend.cacheTotal : ""
    }

    function outdatedText() {
        if (scanning) {
            return i18nd("kxbps", "Measuring the cache…")
        }
        if (!ready || outdatedSize().length === 0) {
            return "—"
        }
        return i18nd("kxbps", "No repository offers them any more, or the cached file is damaged. About %1 will be freed.",
                     outdatedSize())
    }

    function uninstalledText() {
        if (scanning) {
            return i18nd("kxbps", "Measuring the cache…")
        }
        if (!ready || uninstalledSize().length === 0) {
            return "—"
        }
        return i18nd("kxbps", "Their exact version is not installed, or the cached file is damaged. About %1 will be freed.",
                     uninstalledSize())
    }

    function totalText() {
        if (scanning) {
            return i18nd("kxbps", "Measuring the cache…")
        }
        if (!ready || totalSize().length === 0) {
            return i18nd("kxbps", "Cache size: —")
        }
        return i18nd("kxbps", "Cache size: %1", totalSize())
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
        const size = deepClean ? uninstalledSize() : outdatedSize()
        if (size.length === 0) {
            return deepClean
                ? i18nd("kxbps", "Remove the archives of packages that are not installed, and any damaged ones? The size could not be measured. Installed packages stay installed.")
                : i18nd("kxbps", "Remove the outdated archives no repository offers any more, and any damaged ones? The size could not be measured. Installed packages stay installed.")
        }
        return deepClean
            ? i18nd("kxbps", "Remove the archives of packages that are not installed, and any damaged ones? About %1 will be freed. Installed packages stay installed.", size)
            : i18nd("kxbps", "Remove the outdated archives no repository offers any more, and any damaged ones? About %1 will be freed. Installed packages stay installed.", size)
    }

    function cleanCache(deep) {
        section.deepClean = deep
        cacheConfirm.open()
    }

    function refresh() {
        if (backend && typeof backend.scanCache === "function") {
            backend.scanCache()
        }
    }

    onVisibleChanged: if (visible) refresh()

    QQC2.Label {
        text: i18nd("kxbps", "Cache")
        font.bold: true
    }

    QQC2.Label {
        Layout.fillWidth: true
        text: section.hasPath
              ? i18nd("kxbps", "Downloaded package archives in %1. Removing them does not uninstall any package.",
                      section.backend.cachePath)
              : i18nd("kxbps", "Downloaded package archives in the xbps cache. Removing them does not uninstall any package.")
        wrapMode: Text.WordWrap
        color: Kirigami.Theme.disabledTextColor
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: Kirigami.Units.largeSpacing

        ColumnLayout {
            spacing: 0

            ActionButton {
                caption: i18nd("kxbps", "Outdated packages")
                enabled: !section.scanning
                onClicked: section.cleanCache(false)
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 16
                text: section.outdatedText()
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
                wrapMode: Text.WordWrap
            }
        }

        ColumnLayout {
            spacing: 0

            ActionButton {
                caption: i18nd("kxbps", "Packages not installed")
                enabled: !section.scanning
                onClicked: section.cleanCache(true)
            }

            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 16
                text: section.uninstalledText()
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
                wrapMode: Text.WordWrap
            }
        }

        Item {
            Layout.fillWidth: true
        }
    }

    QQC2.Label {
        Layout.fillWidth: true
        text: section.totalText()
        font: Kirigami.Theme.smallFont
        color: Kirigami.Theme.disabledTextColor
        wrapMode: Text.WordWrap
    }

    QQC2.Label {
        Layout.fillWidth: true
        visible: section.failed
        text: section.errorText()
        color: Kirigami.Theme.negativeTextColor
        font: Kirigami.Theme.smallFont
        wrapMode: Text.WordWrap
    }

    QQC2.Label {
        Layout.fillWidth: true
        visible: section.ready
        text: i18nd("kxbps", "Estimates may change before the cleanup runs.")
        color: Kirigami.Theme.disabledTextColor
        font: Kirigami.Theme.smallFont
        wrapMode: Text.WordWrap
    }

    QQC2.Dialog {
        id: cacheConfirm
        title: i18nd("kxbps", "Clean the cache")
        modal: true
        anchors.centerIn: parent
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

        onAccepted: {
            const job = section.backend.cleanCache(section.deepClean)
            if (job !== null) {
                job.doneChanged.connect(function() {
                    if (job.done) {
                        section.refresh()
                    }
                })
                section.cacheStarted(job)
            }
        }

        QQC2.Label {
            width: Kirigami.Units.gridUnit * 24
            wrapMode: Text.WordWrap
            text: section.confirmText()
        }
    }
}
