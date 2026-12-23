// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Preferences in three cards.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../components"
import "../Tint.js" as Tint

Item {
    id: view

    property var prefsBackend
    property var installedBackend

    signal cacheStarted(var startedJob)

    function autostartErrorText(key, arg) {
        switch (key) {
        case "errorAutostartNoPath":
            return i18nd("kxbps", "Could not update the autostart entry: no configuration directory is known.")
        case "errorAutostart":
            return i18nd("kxbps", "Could not update the autostart entry: %1", arg)
        }
        return ""
    }

    function appearanceName(key) {
        switch (key) {
        case "light":
            return i18nd("kxbps", "Light")
        case "dark":
            return i18nd("kxbps", "Dark")
        }
        return i18nd("kxbps", "System")
    }

    function appearanceErrorText(key, arg) {
        switch (key) {
        case "errorAppearanceSchemeMissing":
            return i18nd("kxbps", "The %1 color scheme is not installed.",
                         view.appearanceName(arg))
        }
        return ""
    }

    QQC2.ScrollView {
        id: scroll
        anchors.fill: parent
        clip: true
        contentWidth: availableWidth
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        ColumnLayout {
            x: Kirigami.Units.largeSpacing
            y: Kirigami.Units.largeSpacing
            width: Math.max(0, scroll.availableWidth - Kirigami.Units.largeSpacing * 2)
            spacing: Kirigami.Units.largeSpacing

            Kirigami.AbstractCard {
                Layout.fillWidth: true

                contentItem: ColumnLayout {
                    spacing: Kirigami.Units.largeSpacing

                    Kirigami.Heading {
                        Layout.fillWidth: true
                        level: 3
                        text: i18nd("kxbps", "General")
                    }

                    Kirigami.FormLayout {
                        Layout.fillWidth: true

                        QQC2.ComboBox {
                            id: appearanceCombo
                            Kirigami.FormData.label: i18nd("kxbps", "Appearance:")
                            Accessible.name: i18nd("kxbps", "Appearance")
                            enabled: view.prefsBackend !== null
                            // Acccepted keys, in display order.
                            readonly property var keys: ["system", "light", "dark"]
                            // Reasserts index after rebuild.
                            property int modelRevision: 0
                            function entryLabel(index) {
                                return index >= 0 && index < keys.length
                                       ? view.appearanceName(keys[index]) : ""
                            }
                            model: [entryLabel(0), entryLabel(1), entryLabel(2)]
                            textRole: "modelData"
                            onModelChanged: modelRevision += 1
                            onActivated: (index) => {
                                if (view.prefsBackend !== null) {
                                    view.prefsBackend.appearance = keys[index]
                                    // A refused write snaps back.
                                    const at = keys.indexOf(view.prefsBackend.appearance)
                                    appearanceCombo.currentIndex = at >= 0 ? at : 0
                                }
                            }
                            Binding {
                                target: appearanceCombo
                                property: "currentIndex"
                                value: {
                                    appearanceCombo.modelRevision
                                    if (view.prefsBackend === null) {
                                        return -1
                                    }
                                    const at = appearanceCombo.keys.indexOf(view.prefsBackend.appearance)
                                    return at >= 0 ? at : 0
                                }
                                restoreMode: Binding.RestoreNone
                            }
                        }

                        QQC2.Label {
                            visible: view.prefsBackend !== null
                                     && view.prefsBackend.appearanceErrorKey.length > 0
                            text: view.appearanceErrorText(view.prefsBackend.appearanceErrorKey,
                                                           view.prefsBackend.appearanceErrorArg)
                            color: Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
                            wrapMode: Text.WordWrap
                            Layout.fillWidth: true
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
                            color: Tint.errorText(Kirigami.Theme.negativeTextColor, Kirigami.Theme.textColor)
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
                    }
                }
            }

            Kirigami.AbstractCard {
                Layout.fillWidth: true

                contentItem: ColumnLayout {
                    spacing: Kirigami.Units.largeSpacing

                    Kirigami.Heading {
                        Layout.fillWidth: true
                        level: 3
                        text: i18nd("kxbps", "Updates")
                    }

                    Kirigami.FormLayout {
                        Layout.fillWidth: true

                        QQC2.ComboBox {
                            id: intervalCombo
                            Kirigami.FormData.label: i18nd("kxbps", "Check for updates:")
                            enabled: view.prefsBackend !== null
                            // Minute choices; keys compared with updateCheckMinutes.
                            readonly property var minutes: [30, 60, 180, 360, 720, 1440]
                            // The non-interval schedules.
                            readonly property int dailyIndex: 6
                            readonly property int manualIndex: 7
                            // Reasserts index after rebuild.
                            property int modelRevision: 0
                            // Each entry is its own `i18nd` call.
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
                            // Write on `activated`, not every step.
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
                    }
                }
            }

            CacheSection {
                Layout.fillWidth: true
                installedBackend: view.installedBackend
                onCacheStarted: (started) => view.cacheStarted(started)
            }

            Item {
                Layout.preferredHeight: Kirigami.Units.largeSpacing
            }
        }
    }
}
