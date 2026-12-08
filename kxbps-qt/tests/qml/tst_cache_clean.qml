import QtQuick
import QtTest
import QtQuick.Controls as QQC2
import org.kde.ki18n 1.0
import "../../qml/components"

Item {
    id: window
    width: 1000
    height: 900

    QtObject {
        id: jobObject
        property bool done: false
        property bool cancelled: false
        property bool failed: false

        function finish() {
            done = true
        }
    }

    QtObject {
        id: backend
        property string cachePath: "/var/cache/xbps"
        property string cacheTotal: "8.5 GiB"
        property string cacheOutdated: "1.2 GiB"
        property string cacheUninstalled: "2.3 GiB"
        property real cacheTotalBytes: 9126805504
        property real cacheOutdatedBytes: 1288490189
        property real cacheUninstalledBytes: 2469606195
        property real cacheCheckedAt: new Date(2026, 11, 6, 13, 5).getTime()
        property string cacheState: "ready"
        property string cacheErrorKey: ""
        property var cacheErrorArgs: []
        property bool cacheStale: false
        property int scans: 0
        property var lastDeep: null

        function scanCache() {
            scans += 1
        }

        function cleanCache(deep) {
            lastDeep = deep
            return jobObject
        }
    }

    CacheSection {
        id: section
        width: 800
        installedBackend: backend
    }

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

    function countControls(item, predicate, seen) {
        if (!item) {
            return 0
        }
        if (!seen) {
            seen = []
        }
        const key = item.toString()
        if (seen.indexOf(key) >= 0) {
            return 0
        }
        seen.push(key)
        let count = predicate(item) ? 1 : 0
        const children = window.childItems(item)
        for (let i = 0; i < children.length; i++) {
            count += window.countControls(children[i], predicate, seen)
        }
        return count
    }

    function button(text) {
        return window.findControl(section,
            (c) => c.text === text && c.enabled !== undefined)
    }

    function namedButton(name) {
        return window.findControl(section,
            (c) => c.Accessible.name === name && c.enabled !== undefined)
    }

    function label(text) {
        return window.findControl(section, (c) => c.text === text)
    }

    function heading(text) {
        return window.findControl(section,
            (c) => c.text === text && c.level !== undefined)
    }

    function inline(text) {
        return window.findControl(section,
            (c) => c.text === text && c.type !== undefined)
    }

    function confirmLabel(text) {
        return window.findControl(section.confirmDialog.contentItem,
            (c) => c.text === text)
    }

    function spinner() {
        return window.findControl(section, (c) => c.running !== undefined)
    }

    TestCase {
        name: "CacheLifecycle"
        when: windowShown

        function init() {
            backend.cachePath = "/var/cache/xbps"
            backend.cacheTotal = "8.5 GiB"
            backend.cacheOutdated = "1.2 GiB"
            backend.cacheUninstalled = "2.3 GiB"
            backend.cacheTotalBytes = 9126805504
            backend.cacheOutdatedBytes = 1288490189
            backend.cacheUninstalledBytes = 2469606195
            backend.cacheCheckedAt = new Date(2026, 11, 6, 13, 5).getTime()
            backend.cacheState = "ready"
            backend.cacheErrorKey = ""
            backend.cacheErrorArgs = []
            backend.cacheStale = false
            backend.scans = 0
            backend.lastDeep = null
            jobObject.done = false
            jobObject.cancelled = false
            jobObject.failed = false
            section.cleaning = false
            section.cleanGeneration += 1
            wait(0)
        }

        function test_initial_state_is_unknown() {
            backend.cacheTotal = ""
            backend.cacheOutdated = ""
            backend.cacheUninstalled = ""
            backend.cacheTotalBytes = 0
            backend.cacheOutdatedBytes = 0
            backend.cacheUninstalledBytes = 0
            backend.cacheCheckedAt = 0
            backend.cacheState = "idle"
            wait(0)

            verify(heading(i18nd("kxbps", "Cache")) !== null)
            compare(window.countControls(section, (c) => c.text === "—"), 3)
            verify(button(i18nd("kxbps", "Check")).enabled)
            verify(!namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)
            verify(!namedButton(i18nd("kxbps", "Clean packages not installed")).enabled)
            compare(backend.scans, 0)
        }

        function test_opening_and_reentry_do_not_scan() {
            section.visible = false
            section.visible = true
            section.visible = false
            section.visible = true
            compare(backend.scans, 0)
        }

        function test_check_starts_one_calculation() {
            button(i18nd("kxbps", "Check")).clicked()
            compare(backend.scans, 1)

            backend.cacheState = "scanning"
            wait(0)
            verify(!button(i18nd("kxbps", "Check")).enabled)
            verify(spinner() !== null && spinner().running)

            button(i18nd("kxbps", "Check")).clicked()
            compare(backend.scans, 1)
        }

        function test_navigation_during_a_scan_keeps_the_spinner() {
            backend.cacheState = "scanning"
            wait(0)
            section.visible = false
            section.visible = true
            compare(backend.scans, 0)
            verify(spinner() !== null && spinner().running)
            verify(!button(i18nd("kxbps", "Check")).enabled)
        }

        function test_result_survives_reopening() {
            section.visible = false
            section.visible = true
            wait(0)
            compare(backend.scans, 0)
            verify(label("8.5 GiB") !== null)
            verify(label("1.2 GiB") !== null)
            verify(label("2.3 GiB") !== null)
        }

        function test_successful_result_and_timestamp() {
            const checked = i18nd("kxbps", "checked %1", "13:05")
            verify(label(checked) !== null)
            verify(label("8.5 GiB") !== null)
            verify(label("1.2 GiB") !== null)
            verify(label("2.3 GiB") !== null)
            verify(namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)
            verify(namedButton(i18nd("kxbps", "Clean packages not installed")).enabled)
        }

        function test_category_clean_availability() {
            backend.cacheOutdatedBytes = 0
            wait(0)
            verify(!namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)
            verify(namedButton(i18nd("kxbps", "Clean packages not installed")).enabled)

            backend.cacheOutdatedBytes = 1288490189
            backend.cacheUninstalledBytes = 0
            wait(0)
            verify(namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)
            verify(!namedButton(i18nd("kxbps", "Clean packages not installed")).enabled)
        }

        function test_stale_notice_does_not_recalculate() {
            backend.cacheStale = true
            wait(0)
            const notice = i18nd("kxbps", "These figures may be out of date. Check again.")
            verify(inline(notice) !== null && inline(notice).visible)
            compare(backend.scans, 0)

            button(i18nd("kxbps", "Check")).clicked()
            compare(backend.scans, 1)
            backend.cacheStale = false
            wait(0)
            verify(!inline(notice).visible)
        }

        function test_failed_first_scan_disables_clean() {
            backend.cacheTotal = ""
            backend.cacheOutdated = ""
            backend.cacheUninstalled = ""
            backend.cacheTotalBytes = 0
            backend.cacheOutdatedBytes = 0
            backend.cacheUninstalledBytes = 0
            backend.cacheCheckedAt = 0
            backend.cacheState = "error"
            backend.cacheErrorKey = "errorCacheRead"
            backend.cacheErrorArgs = ["/var/cache/xbps", "Permission denied"]
            wait(0)

            const error = i18nd("kxbps", "Could not read %1: %2",
                                "/var/cache/xbps", "Permission denied")
            verify(inline(error) !== null && inline(error).visible)
            compare(window.countControls(section, (c) => c.text === "—"), 3)
            verify(!namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)
            verify(!namedButton(i18nd("kxbps", "Clean packages not installed")).enabled)
        }

        function test_failed_refresh_preserves_values() {
            backend.cacheState = "error"
            backend.cacheErrorKey = "errorCacheRead"
            backend.cacheErrorArgs = ["/var/cache/xbps", "Permission denied"]
            backend.cacheStale = true
            wait(0)

            const error = i18nd("kxbps", "Could not read %1: %2",
                                "/var/cache/xbps", "Permission denied")
            const notice = i18nd("kxbps", "These figures may be out of date. Check again.")
            verify(inline(error) !== null && inline(error).visible)
            verify(inline(notice) !== null && inline(notice).visible)
            verify(label("8.5 GiB") !== null)
            verify(label("1.2 GiB") !== null)
            verify(label("2.3 GiB") !== null)
            verify(label(i18nd("kxbps", "checked %1", "13:05")) !== null)
            verify(namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)
            verify(namedButton(i18nd("kxbps", "Clean packages not installed")).enabled)
        }

        function test_error_cache_changed_keeps_numbers_and_marks_stale() {
            backend.cacheState = "error"
            backend.cacheErrorKey = "errorCacheChanged"
            backend.cacheErrorArgs = ["a.xbps"]
            backend.cacheStale = true
            wait(0)

            const error = i18nd("kxbps", "The cache changed while measuring %1; try again.",
                                "a.xbps")
            const notice = i18nd("kxbps", "These figures may be out of date. Check again.")
            verify(inline(error) !== null && inline(error).visible)
            verify(inline(notice) !== null && inline(notice).visible)
            verify(label("8.5 GiB") !== null)
            verify(label("1.2 GiB") !== null)
            verify(label("2.3 GiB") !== null)
            verify(label(i18nd("kxbps", "checked %1", "13:05")) !== null)
            verify(namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)
        }

        function test_failed_first_scan_has_no_stale_notice() {
            backend.cacheTotal = ""
            backend.cacheOutdated = ""
            backend.cacheUninstalled = ""
            backend.cacheTotalBytes = 0
            backend.cacheOutdatedBytes = 0
            backend.cacheUninstalledBytes = 0
            backend.cacheCheckedAt = 0
            backend.cacheState = "error"
            backend.cacheErrorKey = "errorCacheChanged"
            backend.cacheErrorArgs = ["a.xbps"]
            backend.cacheStale = false
            wait(0)

            const error = i18nd("kxbps", "The cache changed while measuring %1; try again.",
                                "a.xbps")
            const notice = i18nd("kxbps", "These figures may be out of date. Check again.")
            verify(inline(error) !== null && inline(error).visible)
            verify(inline(notice) === null || !inline(notice).visible)
            compare(window.countControls(section, (c) => c.text === "—"), 3)
            verify(!namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)
            verify(!namedButton(i18nd("kxbps", "Clean packages not installed")).enabled)
        }

        function test_successful_recovery_clears_messages() {
            backend.cacheState = "error"
            backend.cacheErrorKey = "errorCacheChanged"
            backend.cacheErrorArgs = ["a.xbps"]
            backend.cacheStale = true
            wait(0)

            backend.cacheTotal = "9.0 GiB"
            backend.cacheOutdated = "0 B"
            backend.cacheUninstalled = "1.0 GiB"
            backend.cacheTotalBytes = 9663676416
            backend.cacheOutdatedBytes = 0
            backend.cacheUninstalledBytes = 1073741824
            backend.cacheCheckedAt = new Date(2026, 11, 6, 14, 30).getTime()
            backend.cacheState = "ready"
            backend.cacheErrorKey = ""
            backend.cacheErrorArgs = []
            backend.cacheStale = false
            wait(0)

            const error = i18nd("kxbps", "The cache changed while measuring %1; try again.",
                                "a.xbps")
            const notice = i18nd("kxbps", "These figures may be out of date. Check again.")
            verify(inline(error) === null || !inline(error).visible)
            verify(inline(notice) === null || !inline(notice).visible)
            verify(label("9.0 GiB") !== null)
            verify(label("0 B") !== null)
            verify(label("1.0 GiB") !== null)
            verify(label(i18nd("kxbps", "checked %1", "14:30")) !== null)
            verify(namedButton(i18nd("kxbps", "Clean outdated packages")).enabled === false)
            verify(namedButton(i18nd("kxbps", "Clean packages not installed")).enabled)
        }

        function test_cleanup_confirmation_and_refresh() {
            namedButton(i18nd("kxbps", "Clean outdated packages")).clicked()
            const text = i18nd("kxbps", "Remove the outdated archives no repository offers any more, and any damaged ones? About %1 will be freed. Installed packages stay installed.",
                               "1.2 GiB")
            verify(confirmLabel(text) !== null)
            section.confirmDialog.accept()

            compare(backend.lastDeep, false)
            verify(section.cleaning)
            verify(!button(i18nd("kxbps", "Check")).enabled)
            verify(!namedButton(i18nd("kxbps", "Clean outdated packages")).enabled)

            jobObject.finish()
            compare(backend.scans, 1)
            verify(!section.cleaning)
            verify(button(i18nd("kxbps", "Check")).enabled)
        }

        function test_cancelled_cleanup_does_not_refresh() {
            namedButton(i18nd("kxbps", "Clean packages not installed")).clicked()
            section.confirmDialog.accept()
            compare(backend.lastDeep, true)
            jobObject.cancelled = true
            jobObject.finish()
            compare(backend.scans, 0)
            verify(!section.cleaning)
        }

        function test_visibility_after_cleanup_does_not_refresh() {
            namedButton(i18nd("kxbps", "Clean outdated packages")).clicked()
            section.confirmDialog.accept()
            jobObject.finish()
            compare(backend.scans, 1)
            section.visible = false
            section.visible = true
            compare(backend.scans, 1)
        }

        function test_tooltips_describe_categories() {
            const outdated = label(i18nd("kxbps", "Outdated packages"))
            const uninstalled = label(i18nd("kxbps", "Packages not installed"))
            verify(outdated !== null)
            verify(uninstalled !== null)
            compare(outdated.QQC2.ToolTip.text,
                    i18nd("kxbps", "No repository offers them any more, or the cached file is damaged."))
            compare(uninstalled.QQC2.ToolTip.text,
                    i18nd("kxbps", "Their exact version is not installed, or the cached file is damaged."))
        }
    }
}
