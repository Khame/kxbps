// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// Settings: the preferences the store keeps, plus the About entry.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../components"

Item {
    id: view

    property var prefsBackend
    property var installedBackend

    signal aboutRequested()
    signal cacheStarted(var startedJob)

    // The question depends on the depth, so one dialog serves both buttons.
    property bool deepClean: false

    function cleanCache(deep) {
        view.deepClean = deep
        cacheConfirm.open()
    }

    function autostartErrorText(key, arg) {
        switch (key) {
        case "errorAutostartNoPath":
            return i18nd("kxbps", "Could not update the autostart entry: no configuration directory is known.")
        case "errorAutostart":
            return i18nd("kxbps", "Could not update the autostart entry: %1", arg)
        }
        return ""
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.largeSpacing

        Kirigami.FormLayout {
            Layout.fillWidth: true

            QQC2.Switch {
                id: notifySwitch
                Kirigami.FormData.label: i18nd("kxbps", "Notifications:")
                text: i18nd("kxbps", "Announce available updates on startup")
                enabled: view.prefsBackend !== null
                onToggled: {
                    if (view.prefsBackend !== null) {
                        view.prefsBackend.notifyOnStart = checked
                    }
                }
                Binding {
                    target: notifySwitch
                    property: "checked"
                    value: view.prefsBackend !== null && view.prefsBackend.notifyOnStart
                    restoreMode: Binding.RestoreNone
                }
            }

            QQC2.Switch {
                id: desktopSwitch
                text: i18nd("kxbps", "Use desktop notifications")
                QQC2.ToolTip.text: i18nd("kxbps", "When off, only the tray icon shows available updates.")
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                enabled: view.prefsBackend !== null
                onToggled: {
                    if (view.prefsBackend !== null) {
                        view.prefsBackend.desktopNotifications = checked
                    }
                }
                Binding {
                    target: desktopSwitch
                    property: "checked"
                    value: view.prefsBackend !== null && view.prefsBackend.desktopNotifications
                    restoreMode: Binding.RestoreNone
                }
            }

            QQC2.Switch {
                id: sessionSwitch
                Kirigami.FormData.label: i18nd("kxbps", "Startup:")
                text: i18nd("kxbps", "Start with the session")
                enabled: view.prefsBackend !== null
                onToggled: {
                    if (view.prefsBackend !== null) {
                        view.prefsBackend.startWithSession = checked
                    }
                }
                Binding {
                    target: sessionSwitch
                    property: "checked"
                    value: view.prefsBackend !== null && view.prefsBackend.startWithSession
                    restoreMode: Binding.RestoreNone
                }
            }

            QQC2.Label {
                visible: view.prefsBackend !== null
                         && view.prefsBackend.autostartErrorKey.length > 0
                text: view.autostartErrorText(view.prefsBackend.autostartErrorKey,
                                              view.prefsBackend.autostartErrorArg)
                color: Kirigami.Theme.negativeTextColor
                wrapMode: Text.WordWrap
                Layout.fillWidth: true
            }

            QQC2.Switch {
                id: logTimestampsSwitch
                Kirigami.FormData.label: i18nd("kxbps", "Log:")
                text: i18nd("kxbps", "Show timestamps in the log")
                enabled: view.prefsBackend !== null
                onToggled: {
                    if (view.prefsBackend !== null) {
                        view.prefsBackend.logTimestamps = checked
                    }
                }
                Binding {
                    target: logTimestampsSwitch
                    property: "checked"
                    value: view.prefsBackend !== null && view.prefsBackend.logTimestamps
                    restoreMode: Binding.RestoreNone
                }
            }

            QQC2.ComboBox {
                id: intervalCombo
                Kirigami.FormData.label: i18nd("kxbps", "Check for updates:")
                enabled: view.prefsBackend !== null
                // The minutes the store accepts, in the order the list shows them; the keys
                // are compared with `updateCheckMinutes`.
                readonly property var minutes: [30, 60, 180, 360, 720, 1440]
                // The two schedules that are not an interval.
                readonly property int dailyIndex: 6
                readonly property int manualIndex: 7
                // Reasserts index after rebuild.
                property int modelRevision: 0
                // A sentence per entry, each its own `i18nd` call: gettext cannot follow a
                // string built from a fragment, and the plural forms differ per language.
                function clockText() {
                    if (view.prefsBackend === null) {
                        return "08:00"
                    }
                    const hour = Math.floor(view.prefsBackend.dailyAt / 60)
                    const minute = view.prefsBackend.dailyAt % 60
                    return (hour < 10 ? "0" : "") + hour + ":"
                           + (minute < 10 ? "0" : "") + minute
                }
                // Entries ignore the clock.
                function entryLabel(index) {
                    switch (index) {
                    case 0:
                        return i18nd("kxbps", "Every 30 minutes")
                    case 1:
                        return i18nd("kxbps", "Every hour")
                    case 2:
                        return i18nd("kxbps", "Every 3 hours")
                    case 3:
                        return i18nd("kxbps", "Every 6 hours")
                    case 4:
                        return i18nd("kxbps", "Every 12 hours")
                    case 5:
                        return i18nd("kxbps", "Every 24 hours")
                    case 6:
                        return i18nd("kxbps", "Once a day")
                    case 7:
                        return i18nd("kxbps", "Never (check manually)")
                    default:
                        return ""
                    }
                }
                function displayLabel(index) {
                    if (index === dailyIndex) {
                        return i18nd("kxbps", "Once a day at %1", clockText())
                    }
                    return entryLabel(index)
                }
                model: [entryLabel(0), entryLabel(1), entryLabel(2), entryLabel(3),
                        entryLabel(4), entryLabel(5), entryLabel(6), entryLabel(7)]
                textRole: "modelData"
                displayText: displayLabel(currentIndex)
                onModelChanged: modelRevision += 1
                // Written on `activated` only: a binding that wrote back would save on
                // every keyboard step through the list.
                onActivated: (index) => {
                    if (view.prefsBackend === null) {
                        return
                    }
                    if (index === dailyIndex) {
                        view.prefsBackend.checkSchedule = "daily"
                    } else if (index === manualIndex) {
                        view.prefsBackend.checkSchedule = "manual"
                    } else {
                        view.prefsBackend.checkSchedule = "interval"
                        view.prefsBackend.updateCheckMinutes = minutes[index]
                    }
                }
                Binding {
                    target: intervalCombo
                    property: "currentIndex"
                    value: {
                        intervalCombo.modelRevision
                        if (view.prefsBackend === null) {
                            return -1
                        }
                        if (view.prefsBackend.checkSchedule === "daily") {
                            return intervalCombo.dailyIndex
                        }
                        if (view.prefsBackend.checkSchedule === "manual") {
                            return intervalCombo.manualIndex
                        }
                        const at = intervalCombo.minutes.indexOf(view.prefsBackend.updateCheckMinutes)
                        return at >= 0 ? at : -1
                    }
                    restoreMode: Binding.RestoreNone
                }
            }

            RowLayout {
                visible: view.prefsBackend !== null
                         && view.prefsBackend.checkSchedule === "daily"
                Kirigami.FormData.label: i18nd("kxbps", "Daily check:")

                QQC2.SpinBox {
                    id: hourBox
                    from: 0
                    to: 23
                    editable: true
                    Accessible.name: i18nd("kxbps", "Hour")
                    onValueModified: {
                        if (view.prefsBackend !== null) {
                            view.prefsBackend.dailyAt = value * 60 + minuteBox.value
                        }
                    }
                    Binding {
                        target: hourBox
                        property: "value"
                        value: view.prefsBackend !== null
                               ? Math.floor(view.prefsBackend.dailyAt / 60) : 8
                        restoreMode: Binding.RestoreNone
                    }
                }

                QQC2.Label {
                    text: ":"
                }

                QQC2.SpinBox {
                    id: minuteBox
                    from: 0
                    to: 59
                    editable: true
                    Accessible.name: i18nd("kxbps", "Minute")
                    onValueModified: {
                        if (view.prefsBackend !== null) {
                            view.prefsBackend.dailyAt = hourBox.value * 60 + value
                        }
                    }
                    Binding {
                        target: minuteBox
                        property: "value"
                        value: view.prefsBackend !== null
                               ? view.prefsBackend.dailyAt % 60 : 0
                        restoreMode: Binding.RestoreNone
                    }
                }
            }
        }

        Kirigami.Separator {
            Layout.fillWidth: true
        }

        QQC2.Label {
            text: i18nd("kxbps", "Cache")
            font.bold: true
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing

            ActionButton {
                caption: i18nd("kxbps", "Outdated packages")
                enabled: view.installedBackend !== null
                onClicked: view.cleanCache(false)
            }

            ActionButton {
                caption: i18nd("kxbps", "Everything")
                enabled: view.installedBackend !== null
                onClicked: view.cleanCache(true)
            }

            Item { Layout.fillWidth: true }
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
                const job = view.installedBackend.cleanCache(view.deepClean)
                if (job !== null) {
                    view.cacheStarted(job)
                }
            }

            QQC2.Label {
                width: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                text: view.deepClean
                      ? i18nd("kxbps", "Remove every cached package, installed or not?")
                      : i18nd("kxbps", "Remove the cached packages no repository carries any more?")
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            text: i18nd("kxbps", "These settings are saved in the application's data directory and survive a restart.")
            color: Kirigami.Theme.disabledTextColor
            font: Kirigami.Theme.smallFont
            wrapMode: Text.WordWrap
        }

        Kirigami.Separator {
            Layout.fillWidth: true
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                text: i18nd("kxbps", "KXbps is a native KDE package manager for Void Linux. It reads and changes the system through xbps.")
                color: Kirigami.Theme.disabledTextColor
                wrapMode: Text.WordWrap
            }

            ActionButton {
                caption: i18nd("kxbps", "About KXbps")
                icon.name: "help-about"
                onClicked: view.aboutRequested()
            }
        }

        Item {
            Layout.fillHeight: true
        }
    }
}
