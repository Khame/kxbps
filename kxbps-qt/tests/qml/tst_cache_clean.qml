import QtQuick
import QtTest
import org.kde.ki18n 1.0
import "../../qml/components"

Item {
    id: window
    width: 900
    height: 700

    QtObject {
        id: jobObject
        property bool done: false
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
        property string cacheState: "ready"
        property string cacheErrorKey: ""
        property var cacheErrorArgs: []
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
        width: 640
        installedBackend: backend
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

    function button(caption) {
        return window.findControl(section, (c) => c.caption === i18nd("kxbps", caption))
    }

    function labelWith(text) {
        return window.findControl(section, (c) => c.text === text)
    }

    function confirmLabelWith(text) {
        return window.findControl(section.confirmDialog.contentItem,
            (c) => c.text === text)
    }

    TestCase {
        name: "CacheClean"
        when: windowShown

        function init() {
            backend.cacheState = "ready"
            backend.cachePath = "/var/cache/xbps"
            backend.cacheTotal = "8.5 GiB"
            backend.cacheOutdated = "1.2 GiB"
            backend.cacheUninstalled = "2.3 GiB"
            backend.cacheErrorKey = ""
            backend.cacheErrorArgs = []
            backend.scans = 0
            backend.lastDeep = null
            jobObject.done = false
            wait(0)
        }

        function test_the_section_explains_the_cache() {
            const text = i18nd("kxbps", "Downloaded package archives in %1. Removing them does not uninstall any package.",
                               "/var/cache/xbps")
            verify(labelWith(text) !== null)
        }

        function test_each_button_shows_its_size() {
            verify(labelWith(i18nd("kxbps", "No repository offers them any more, or the cached file is damaged. About %1 will be freed.",
                                   "1.2 GiB")) !== null)
            verify(labelWith(i18nd("kxbps", "Their exact version is not installed, or the cached file is damaged. About %1 will be freed.",
                                   "2.3 GiB")) !== null)
            verify(labelWith(i18nd("kxbps", "Cache size: %1", "8.5 GiB")) !== null)
        }

        function test_the_confirmation_repeats_set_and_size() {
            button("Outdated packages").clicked()
            const text = i18nd("kxbps", "Remove the outdated archives no repository offers any more, and any damaged ones? About %1 will be freed. Installed packages stay installed.",
                               "1.2 GiB")
            verify(confirmLabelWith(text) !== null)
            section.confirmDialog.reject()
        }

        function test_the_deep_confirmation_names_its_set() {
            button("Packages not installed").clicked()
            const text = i18nd("kxbps", "Remove the archives of packages that are not installed, and any damaged ones? About %1 will be freed. Installed packages stay installed.",
                               "2.3 GiB")
            verify(confirmLabelWith(text) !== null)
            section.confirmDialog.reject()
        }

        function test_unknown_size_is_not_zero() {
            backend.cacheState = "error"
            backend.cacheErrorKey = "errorCacheRead"
            backend.cacheErrorArgs = ["/var/cache/xbps", "Permission denied"]
            wait(0)
            verify(labelWith(i18nd("kxbps", "Cache size: —")) !== null)
            verify(labelWith(i18nd("kxbps", "Could not read %1: %2",
                                   "/var/cache/xbps", "Permission denied")) !== null)
            button("Outdated packages").clicked()
            const text = i18nd("kxbps", "Remove the outdated archives no repository offers any more, and any damaged ones? The size could not be measured. Installed packages stay installed.")
            verify(confirmLabelWith(text) !== null)
            section.confirmDialog.reject()
        }

        function test_a_config_error_names_the_file() {
            backend.cacheState = "error"
            backend.cachePath = ""
            backend.cacheErrorKey = "errorCacheConfig"
            backend.cacheErrorArgs = ["/etc/xbps.d/10-cache.conf", "Permission denied"]
            wait(0)
            verify(labelWith(i18nd("kxbps", "Could not read the xbps configuration %1: %2",
                                   "/etc/xbps.d/10-cache.conf", "Permission denied")) !== null)
            verify(labelWith(i18nd("kxbps", "Downloaded package archives in the xbps cache. Removing them does not uninstall any package.")) !== null)
            verify(labelWith(i18nd("kxbps", "Downloaded package archives in %1. Removing them does not uninstall any package.",
                                   "/var/cache/xbps")) === null)
        }

        function test_scanning_disables_the_buttons() {
            backend.cacheState = "scanning"
            wait(0)
            verify(!button("Outdated packages").enabled)
            verify(!button("Packages not installed").enabled)
            verify(labelWith(i18nd("kxbps", "Measuring the cache…")) !== null)
        }

        function test_showing_the_section_scans() {
            backend.scans = 0
            section.visible = false
            section.visible = true
            compare(backend.scans, 1)
        }

        function test_the_job_depth_matches_the_button() {
            button("Outdated packages").clicked()
            section.confirmDialog.accept()
            compare(backend.lastDeep, false)
        }

        function test_a_finished_job_rescans() {
            button("Packages not installed").clicked()
            section.confirmDialog.accept()
            compare(backend.lastDeep, true)
            const before = backend.scans
            jobObject.finish()
            compare(backend.scans, before + 1)
        }
    }
}
