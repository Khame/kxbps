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
        property string appearance: "system"
        property bool notifyOnStart: false
        property bool desktopNotifications: true
        property bool startWithSession: false
        property bool logTimestamps: false
        property string autostartErrorKey: ""
        property string autostartErrorArg: ""
        property string appearanceErrorKey: ""
        property string appearanceErrorArg: ""
        property string checkSchedule: "interval"
        property int updateCheckMinutes: 360
        property int dailyAt: 480
    }

    QtObject {
        id: refusingPrefs
        property string appearance: "system"
        property bool notifyOnStart: false
        property bool desktopNotifications: true
        property bool startWithSession: false
        property bool logTimestamps: false
        property string autostartErrorKey: ""
        property string autostartErrorArg: ""
        property string appearanceErrorKey: ""
        property string appearanceErrorArg: ""
        property string checkSchedule: "interval"
        property int updateCheckMinutes: 360
        property int dailyAt: 480
        onAppearanceChanged: appearance = "system"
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

    TestCase {
        name: "SettingsAppearance"
        when: windowShown

        function initTestCase() {
            window.combo = window.findControl(settings,
                (c) => c.keys !== undefined && c.keys.length === 3
                       && c.keys[0] === "system")
            verify(window.combo !== null)
        }

        function init() {
            prefs.appearance = "system"
            wait(0)
        }

        function test_the_selector_defaults_to_system() {
            compare(window.combo.currentIndex, 0)
            compare(window.combo.displayText, i18nd("kxbps", "System"))
            compare(window.combo.Accessible.name, i18nd("kxbps", "Appearance"))
        }

        function test_each_entry_writes_its_key() {
            window.combo.activated(1)
            compare(prefs.appearance, "light")
            compare(window.combo.currentIndex, 1)
            compare(window.combo.displayText, i18nd("kxbps", "Light"))

            window.combo.activated(2)
            compare(prefs.appearance, "dark")
            compare(window.combo.currentIndex, 2)
            compare(window.combo.displayText, i18nd("kxbps", "Dark"))

            window.combo.activated(0)
            compare(prefs.appearance, "system")
            compare(window.combo.currentIndex, 0)
        }

        function test_an_unknown_stored_value_shows_system() {
            prefs.appearance = "sepia"
            wait(0)
            compare(window.combo.currentIndex, 0)
            compare(window.combo.displayText, i18nd("kxbps", "System"))
        }

        function test_a_fresh_view_reads_the_stored_mode() {
            prefs.appearance = "dark"
            wait(0)
            const fresh = settingsComponent.createObject(window, { width: 900, height: 700 })
            verify(fresh !== null)
            const freshCombo = window.findControl(fresh,
                (c) => c.keys !== undefined && c.keys.length === 3
                       && c.keys[0] === "system")
            verify(freshCombo !== null)
            compare(freshCombo.currentIndex, 2)
            compare(freshCombo.displayText, i18nd("kxbps", "Dark"))
            fresh.destroy()
        }

        function test_a_missing_scheme_shows_an_error() {
            prefs.appearanceErrorKey = "errorAppearanceSchemeMissing"
            prefs.appearanceErrorArg = "light"
            wait(0)
            const text = i18nd("kxbps", "The %1 color scheme is not installed.",
                               i18nd("kxbps", "Light"))
            const label = window.findControl(settings, (c) => c.text === text)
            verify(label !== null)
            verify(label.visible)
            prefs.appearanceErrorKey = ""
            prefs.appearanceErrorArg = ""
            wait(0)
            verify(!label.visible)
        }

        function test_a_refused_write_snaps_back() {
            const fresh = settingsComponent.createObject(window, {
                width: 900, height: 700, prefsBackend: refusingPrefs
            })
            verify(fresh !== null)
            const freshCombo = window.findControl(fresh,
                (c) => c.keys !== undefined && c.keys.length === 3)
            verify(freshCombo !== null)
            freshCombo.activated(1)
            compare(refusingPrefs.appearance, "system")
            compare(freshCombo.currentIndex, 0)
            fresh.destroy()
        }

        function test_the_keyboard_changes_the_mode() {
            window.combo.forceActiveFocus()
            verify(window.combo.activeFocus)
            keyClick(Qt.Key_Down)
            wait(0)
            // Down opens; the next Down selects.
            if (window.combo.popup.opened) {
                keyClick(Qt.Key_Down)
                keyClick(Qt.Key_Return)
            }
            wait(0)
            compare(prefs.appearance, "light")
        }
    }
}
