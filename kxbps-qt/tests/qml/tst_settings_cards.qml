import QtQuick
import QtTest
import org.kde.ki18n 1.0
import "../../qml/views"

Item {
    id: window
    width: 1000
    height: 900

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
        property string checkSchedule: "daily"
        property int updateCheckMinutes: 30
        property int dailyAt: 195
    }

    QtObject {
        id: installed
        property string cachePath: "/var/cache/xbps"
        property string cacheTotal: ""
        property string cacheOutdated: ""
        property string cacheUninstalled: ""
        property real cacheTotalBytes: 0
        property real cacheOutdatedBytes: 0
        property real cacheUninstalledBytes: 0
        property real cacheCheckedAt: 0
        property string cacheState: "idle"
        property string cacheErrorKey: ""
        property var cacheErrorArgs: []
        property bool cacheStale: false
        property int scans: 0

        function scanCache() {
            scans += 1
        }

        function cleanCache(deep) {
            return null
        }
    }

    SettingsView {
        id: settings
        width: 900
        height: 800
        prefsBackend: prefs
        installedBackend: installed
    }

    HelpView {
        id: help
        width: 900
        height: 800
        shortcutTable: []
        onAboutRequested: window.aboutRequests += 1
    }

    property int aboutRequests: 0

    function childItems(item) {
        const list = []
        const children = item.children
        let contentListed = false
        for (let i = 0; i < children.length; i++) {
            list.push(children[i])
            if (children[i] === item.contentItem) {
                contentListed = true
            }
        }
        if (item.contentItem && !contentListed) {
            list.push(item.contentItem)
        }
        return list
    }

    function findControl(item, predicate) {
        if (item && predicate(item)) {
            return item
        }
        const children = window.childItems(item)
        for (let i = 0; i < children.length; i++) {
            const found = window.findControl(children[i], predicate)
            if (found) {
                return found
            }
        }
        return null
    }

    TestCase {
        name: "SettingsCards"
        when: windowShown

        function heading(text) {
            return window.findControl(settings,
                (c) => c.text === text && c.level !== undefined)
        }

        function test_three_cards_are_present() {
            verify(heading(i18nd("kxbps", "General")) !== null)
            verify(heading(i18nd("kxbps", "Updates")) !== null)
            verify(heading(i18nd("kxbps", "Cache")) !== null)
        }

        function test_opening_settings_does_not_scan() {
            compare(installed.scans, 0)
            settings.visible = false
            settings.visible = true
            compare(installed.scans, 0)
        }

        function test_about_moved_to_help() {
            verify(window.findControl(settings,
                (c) => c.caption === i18nd("kxbps", "About KXbps")) === null)
            const about = window.findControl(help,
                (c) => c.caption === i18nd("kxbps", "About KXbps"))
            verify(about !== null)
            about.clicked()
            compare(window.aboutRequests, 1)
        }
    }
}
