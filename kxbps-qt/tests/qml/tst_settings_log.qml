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
        property string checkSchedule: "interval"
        property int updateCheckMinutes: 360
        property int dailyAt: 480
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

    property var switchItem: null

    TestCase {
        name: "SettingsLog"
        when: windowShown

        function initTestCase() {
            window.switchItem = window.findControl(settings,
                (c) => c.text === i18nd("kxbps", "Show timestamps in the log"))
            verify(window.switchItem !== null)
        }

        function init() {
            prefs.logTimestamps = false
            wait(0)
        }

        function test_the_switch_is_off_by_default() {
            compare(prefs.logTimestamps, false)
            compare(window.switchItem.checked, false)
        }

        function test_toggling_writes_the_preference_immediately() {
            mouseClick(window.switchItem)
            compare(prefs.logTimestamps, true)
            compare(window.switchItem.checked, true)
            mouseClick(window.switchItem)
            compare(prefs.logTimestamps, false)
            compare(window.switchItem.checked, false)
        }

        function test_a_backend_change_updates_the_switch() {
            prefs.logTimestamps = true
            wait(0)
            compare(window.switchItem.checked, true)
        }
    }
}
