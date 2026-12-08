import QtQuick
import QtTest
import org.kde.ki18n 1.0
import "../../qml/views"

Item {
    id: window
    width: 900
    height: 700

    QtObject {
        id: prefs
        property bool notifyOnStart: false
        property bool desktopNotifications: true
        property bool startWithSession: false
        property bool logTimestamps: false
        property string autostartErrorKey: ""
        property string autostartErrorArg: ""
        property string appearanceErrorKey: ""
        property string appearanceErrorArg: ""
        property string checkSchedule: "daily"
        property int updateCheckMinutes: 30
        property int dailyAt: 195
        property int intervalWrites: 0

        onUpdateCheckMinutesChanged: intervalWrites += 1
    }

    QtObject {
        id: installed
        property string cachePath: "/var/cache/xbps"
        property string cacheTotal: ""
        property string cacheOutdated: ""
        property string cacheUninstalled: ""
        property string cacheState: "idle"
        property string cacheErrorKey: ""
        property var cacheErrorArgs: []
        function scanCache() {}
        function cleanCache(deep) { return null }
    }

    SettingsView {
        id: settings
        anchors.fill: parent
        prefsBackend: prefs
        installedBackend: installed
    }

    Component {
        id: settingsComponent
        SettingsView {
            prefsBackend: prefs
            installedBackend: installed
        }
    }

    function findControl(item, predicate) {
        const children = item.children
        for (let i = 0; i < children.length; i++) {
            const child = children[i]
            if (predicate(child)) {
                return child
            }
            const found = window.findControl(child, predicate)
            if (found) {
                return found
            }
        }
        return null
    }

    property var combo: null
    property var hourBox: null
    property var minuteBox: null

    TestCase {
        name: "SettingsSchedule"
        when: windowShown

        function initTestCase() {
            window.combo = window.findControl(settings,
                (c) => c.dailyIndex !== undefined && c.dailyIndex === 6)
            window.hourBox = window.findControl(settings,
                (c) => c.from === 0 && c.to === 23)
            window.minuteBox = window.findControl(settings,
                (c) => c.from === 0 && c.to === 59)
            verify(window.combo !== null)
            verify(window.hourBox !== null)
            verify(window.minuteBox !== null)
        }

        function init() {
            window.combo.model = [window.combo.entryLabel(0), window.combo.entryLabel(1),
                                  window.combo.entryLabel(2), window.combo.entryLabel(3),
                                  window.combo.entryLabel(4), window.combo.entryLabel(5),
                                  window.combo.entryLabel(6), window.combo.entryLabel(7)]
            prefs.checkSchedule = "interval"
            prefs.updateCheckMinutes = 30
            prefs.dailyAt = 195
            prefs.checkSchedule = "daily"
            wait(0)
        }

        function test_hour_edit_keeps_the_daily_entry() {
            compare(window.combo.currentIndex, 6)
            compare(window.combo.displayText, i18nd("kxbps", "Once a day at %1", "03:15"))
            const intervalWrites = prefs.intervalWrites
            window.hourBox.value = 4
            window.hourBox.valueModified()
            compare(prefs.dailyAt, 4 * 60 + 15)
            compare(prefs.checkSchedule, "daily")
            compare(prefs.intervalWrites, intervalWrites)
            compare(window.combo.currentIndex, 6)
            compare(window.combo.displayText, i18nd("kxbps", "Once a day at %1", "04:15"))
        }

        function test_minute_edit_keeps_the_daily_entry() {
            compare(window.combo.currentIndex, 6)
            const intervalWrites = prefs.intervalWrites
            window.minuteBox.value = 42
            window.minuteBox.valueModified()
            compare(prefs.dailyAt, 3 * 60 + 42)
            compare(prefs.checkSchedule, "daily")
            compare(prefs.intervalWrites, intervalWrites)
            compare(window.combo.currentIndex, 6)
            compare(window.combo.displayText, i18nd("kxbps", "Once a day at %1", "03:42"))
        }

        function test_interval_switch_keeps_the_daily_time() {
            window.combo.currentIndex = 1
            window.combo.activated(1)
            compare(prefs.checkSchedule, "interval")
            compare(prefs.updateCheckMinutes, 60)
            compare(prefs.dailyAt, 195)
            compare(window.combo.currentIndex, 1)

            window.combo.currentIndex = 6
            window.combo.activated(6)
            compare(prefs.checkSchedule, "daily")
            compare(prefs.dailyAt, 195)
            compare(window.combo.currentIndex, 6)
            compare(window.combo.displayText, i18nd("kxbps", "Once a day at %1", "03:15"))
        }

        function test_manual_keeps_the_daily_time() {
            window.combo.currentIndex = 7
            window.combo.activated(7)
            compare(prefs.checkSchedule, "manual")
            compare(prefs.dailyAt, 195)

            window.combo.currentIndex = 6
            window.combo.activated(6)
            compare(prefs.checkSchedule, "daily")
            compare(prefs.dailyAt, 195)
            compare(window.combo.displayText, i18nd("kxbps", "Once a day at %1", "03:15"))
        }

        function test_model_replacement_reasserts_the_index() {
            compare(window.combo.currentIndex, 6)
            window.combo.model = ["a", "b", "c", "d", "e", "f", "g", "h"]
            compare(window.combo.currentIndex, 6)
        }

        function test_a_fresh_view_reads_the_stored_schedule() {
            const fresh = settingsComponent.createObject(window, { width: 900, height: 700 })
            verify(fresh !== null)
            const freshCombo = window.findControl(fresh,
                (c) => c.dailyIndex !== undefined && c.dailyIndex === 6)
            verify(freshCombo !== null)
            compare(freshCombo.currentIndex, 6)
            compare(freshCombo.displayText, i18nd("kxbps", "Once a day at %1", "03:15"))
            fresh.destroy()
        }
    }
}
