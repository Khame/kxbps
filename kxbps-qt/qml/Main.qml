// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import QtQuick.Window
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "icons/IconNames.js" as Icons
import "Sections.js" as Sections
import org.kde.kxbps
import "components"
import "views"

Kirigami.ApplicationWindow {
    id: root

    // 16:10, clamped to the scren.
    width: Math.min(Kirigami.Units.gridUnit * 72, Screen.width * 0.9)
    height: Math.min(Kirigami.Units.gridUnit * 42, Screen.height * 0.9)
    minimumWidth: Math.min(Kirigami.Units.gridUnit * 34, Screen.width * 0.9)
    minimumHeight: Math.min(Kirigami.Units.gridUnit * 28, Screen.height * 0.9)

    // Below 60 gu: compact layout.
    readonly property bool narrow: width < Kirigami.Units.gridUnit * 60
    // The engine does not show it.
    visible: true
    title: i18nd("kxbps", "KXbps")

    // The window draws its header.
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.None


    // Active sidebar entry.
    property string section: Sections.packages

    // Record pages take the View set.
    readonly property bool dataPage: section === Sections.packages
                                     || section === Sections.mirrors
                                     || section === Sections.repositories
                                     || section === Sections.history

    // Current or last finished job.
    property var job: null
    property bool showJobResult: false

    // State-changing keys yield to a job.
    readonly property bool jobRunning: job !== null && !job.done
    // One operation at a time.
    readonly property bool operationRunning: installedBackend.planLoading || jobRunning

    // Strip sentence for a silent refusal.
    property string stripMessage: ""
    property bool stripMessageIsError: false

    // Job age; the log ticks live.
    property real jobElapsed: 0

    Timer {
        interval: 250
        repeat: true
        running: root.job !== null && !root.job.done
        onTriggered: {
            if (root.job === null || root.job.done) {
                return
            }
            root.jobElapsed += interval
            root.job.tick(Math.round(root.jobElapsed))
        }
    }

    readonly property string jobLabel: {
        if (job === null) {
            return ""
        }
        switch (job.labelKey) {
        case "jobStart":
            return i18nd("kxbps", "Waiting for authentication…")
        case "jobWorking":
            return i18nd("kxbps", "Running xbps…")
        case "jobSync":
            return i18nd("kxbps", "Synchronising repository indexes…")
        case "jobDownload":
            return job.labelArg.length > 0 ? i18nd("kxbps", "Downloading %1…", job.labelArg)
                                           : i18nd("kxbps", "Downloading packages…")
        case "jobUnpack":
            return job.labelArg.length > 0 ? i18nd("kxbps", "Unpacking %1…", job.labelArg)
                                           : i18nd("kxbps", "Unpacking packages…")
        case "jobRemove":
            return i18nd("kxbps", "Removing %1…", job.labelArg)
        case "jobDone":
            return i18nd("kxbps", "Finished.")
        case "jobCancelled":
            return i18nd("kxbps", "Cancelled.")
        case "jobAuthDismissed":
            return i18nd("kxbps", "Authentication was dismissed")
        case "jobAuthDenied":
            return i18nd("kxbps", "Authentication was denied")
        case "jobPkexecMissing":
            return i18nd("kxbps", "pkexec is missing or not executable")
        case "jobStillRunning":
            return i18nd("kxbps", "Still running after the timeout")
        case "jobTimedOut":
            return i18nd("kxbps", "Transaction timed out")
        case "jobSignalled":
            return i18nd("kxbps", "The transaction was terminated by a signal")
        case "jobStartFailed":
            return i18nd("kxbps", "The transaction could not start")
        case "syncFailed":
            return i18nd("kxbps", "The repository indexes could not be fetched")
        case "jobXbpsFailed":
            return job.labelArg.length > 0 ? i18nd("kxbps", "xbps failed with exit code %1", job.labelArg)
                                           : i18nd("kxbps", "xbps failed")
        case "jobBusy":
            return i18nd("kxbps", "Another transaction is running")
        case "jobFailed":
            return i18nd("kxbps", "Transaction failed")
        // The URL was named already.
        case "mirrorApplyDone":
            return i18nd("kxbps", "Mirror applied.")
        // Reverted: index fetch failed.
        case "mirrorSyncFailed":
            return i18nd("kxbps", "Mirror not applied: the index could not be fetched, so the previous configuration was restored: %1", job.labelArg)
        case "repoAddDone":
            return i18nd("kxbps", "Repository %1 added.", job.labelArg)
        case "repoRemoveDone":
            return i18nd("kxbps", "Repository %1 removed.", job.labelArg)
        case "repoDisableDone":
            return i18nd("kxbps", "Repository %1 disabled.", job.labelArg)
        case "holdDone":
            return i18nd("kxbps", "%1 is now held at its current version.", job.labelArg)
        case "unholdDone":
            return i18nd("kxbps", "%1 can be updated again.", job.labelArg)
        case "cacheCleanDone":
            return i18nd("kxbps", "Cache cleaned.")
        case "repoSyncFailed":
            return i18nd("kxbps", "The index for repository %1 could not be fetched; nothing was changed.", job.labelArg)
        case "repoRollbackFailed":
            return i18nd("kxbps", "The index for repository %1 could not be fetched, and the new configuration could not be removed.", job.labelArg)
        case "errorRepoUrl":
            return i18nd("kxbps", "The helper refused the repository URL.")
        case "errorRepoPresent":
            return i18nd("kxbps", "A file for %1 already exists.", job.labelArg)
        case "errorRepoNotManaged":
            return i18nd("kxbps", "That file does not hold exactly one repository.")
        case "errorRepoLast":
            return i18nd("kxbps", "Removing it would leave xbps without a repository.")
        case "errorRepoIo":
            return i18nd("kxbps", "Could not write the repository configuration.")
        case "errorRepoDisableIo":
            return i18nd("kxbps", "Could not change the repository configuration.")
        case "errorRepoCatalogue":
            return i18nd("kxbps", "Could not read the trusted mirror catalogue.")
        case "errorRepoConfig":
            return i18nd("kxbps", "Could not read the repository configuration.")
        case "errorRepoUnknownExtra":
            return i18nd("kxbps", "The helper does not know the official repository %1.", job.labelArg)
        case "errorRepoWrongTarget":
            return i18nd("kxbps", "The file %1 configures a different repository.", job.labelArg)
        case "errorRepoPackageQuery":
            return i18nd("kxbps", "Could not read the installed state of %1.", job.labelArg)
        case "errorRepoPackageRemove":
            return i18nd("kxbps", "Removing %1 failed. See the log.", job.labelArg)
        case "errorRepoFileRemove":
            return i18nd("kxbps", "The package was removed, but %1 could not be removed.", job.labelArg)
        // Helper verdicts; arg is its sentence.
        case "errorMirrorUrlRefused":
            return i18nd("kxbps", "The helper refused the mirror URL.")
        case "errorMirrorWrite":
            return i18nd("kxbps", "Could not write the xbps configuration: %1", job.labelArg)
        case "errorMirrorVerify":
            return i18nd("kxbps", "xbps is not using the new repository URL: %1", job.labelArg)
        case "errorMirrorRevert":
            return i18nd("kxbps", "The previous configuration could not be restored: %1", job.labelArg)
        case "errorMirrorHelper":
            return job.labelArg.length > 0
                   ? i18nd("kxbps", "The mirror helper failed: %1", job.labelArg)
                   : i18nd("kxbps", "The mirror helper failed")
        }
        return ""
    }

    // Reads behind details and listing.
    QueryBackend {
        id: catalogBackend
    }

    // Owns the store and queue.
    InstalledBackend {
        id: installedBackend
        // Same snapshot for the query façade.
        queryBackend: catalogBackend
    }

    // Version shown in About.
    AppBackend {
        id: appBackend
    }

    // Mirror list, probe and selection.
    MirrorBackend {
        id: mirrorBackend
        owner: installedBackend
    }

    // Owner first; later writes lose.
    PrefsBackend {
        id: prefsBackend
        owner: installedBackend
        // Sync the file once adopted.
        Component.onCompleted: syncAutostart()
    }

    Connections {
        target: prefsBackend
        function onStartWithSessionChanged() {
            prefsBackend.syncAutostart()
        }
    }

    // Tray menu goes over D-Bus.
    Binding {
        target: trayBackend
        property: "updateCount"
        value: installedBackend !== null ? installedBackend.updatesCount : 0
    }

    // The desktop notification.
    Loader {
        id: notifierLoader
        source: "components/Notifier.qml"
        asynchronous: true
        onLoaded: {
            item.installedBackend = installedBackend
            item.appBackend = appBackend
            root.updateStartNotified()
        }
    }

    // `--tray` starts hidden.
    Component.onCompleted: {
        if (Qt.application.arguments.indexOf("--tray") >= 0) {
            visible = false
        }
        // Catalog fills the first frame.
        installedBackend.packages.filter = "installed"
        installedBackend.reload()
        // Local read first, then schedule.
        if (installedBackend.checkUpdates(false, root.nowMinuteOfDay())) {
            // Available reads the index on disk.
            catalogBackend.refreshListSearch("", false)
        }
        // `--filter` opes on a page.
        const at = Qt.application.arguments.indexOf("--filter")
        if (at >= 0 && at + 1 < Qt.application.arguments.length) {
            root.selectFilter(Qt.application.arguments[at + 1])
        }
        // `--section` opens on a page.
        const sectionAt = Qt.application.arguments.indexOf("--section")
        if (sectionAt >= 0 && sectionAt + 1 < Qt.application.arguments.length) {
            const name = Qt.application.arguments[sectionAt + 1]
            if ([Sections.packages, Sections.mirrors, Sections.settings, Sections.repositories, Sections.help, Sections.history].indexOf(name) >= 0) {
                root.section = name
            }
        }
    }

    // Tray registered right now?
    readonly property bool trayRegistered: trayBackend !== null && trayBackend.registered

    // Hidden needs a registered icon.
    Timer {
        id: trayFallback
        interval: 15000
        repeat: false
        running: !root.visible && !root.trayRegistered && !root.quitting
        onTriggered: {
            if (!root.trayRegistered) {
                root.visible = true
            }
        }
    }

    // `visible` mirrors the real state.
    property bool quitting: false

    // Restores the previous maximize state.
    property bool maximizedBeforeTray: false

    // Tray, notification, second launch.
    function showWindow() {
        // Restore the tray state.
        if (!root.visible) {
            if (root.maximizedBeforeTray) {
                root.showMaximized()
            } else {
                root.showNormal()
            }
        }
        visible = true
        raise()
        requestActivate()
    }

    // Filter first, then focus.
    function showUpdates() {
        selectFilter("updates")
        showWindow()
    }

    // Two callers pass through this hook.

    onClosing: function(close) {
        if (root.quitting) {
            return
        }
        if (root.trayRegistered) {
            close.accepted = false
            root.visible = false
            return
        }
        // No icon: closing quits.
        close.accepted = false
        root.quitting = true
        Qt.quit()
    }

    // Only the maximize state is kept.
    onVisibilityChanged: function(visibility) {
        if (visibility === Window.Maximized) {
            root.maximizedBeforeTray = true
        } else if (visibility === Window.Windowed) {
            root.maximizedBeforeTray = false
        }
    }

    // Every page change goes through here.
    function selectFilter(token) {
        section = Sections.packages
        root.clearSearch()
        installedBackend.packages.filter = token
        if (token === "all") {
            packagesView.focusSearch()
        }
    }

    // Typing breaks the field binding.
    function clearSearch() {
        packagesView.clearSearch()
        toolbarSearch.text = Qt.binding(function() { return packagesView.searchText })
    }

    // Minutes since midnight.
    function nowMinuteOfDay() {
        const now = new Date()
        return now.getHours() * 60 + now.getMinutes()
    }

    // The backend owns the schedule.
    function runScheduledCheck() {
        if (installedBackend.checkUpdates(false, root.nowMinuteOfDay())) {
            catalogBackend.refreshListSearch("", false)
        }
    }

    // The iterval timer never stops.
    Timer {
        interval: prefsBackend.updateCheckMinutes * 60 * 1000
        running: prefsBackend.checkSchedule === "interval"
        repeat: true
        onTriggered: root.runScheduledCheck()
        onIntervalChanged: restart()
    }

    // One minute is enough.
    Timer {
        interval: 60 * 1000
        running: prefsBackend.checkSchedule === "daily"
        repeat: true
        onTriggered: root.runScheduledCheck()
    }

    // Same check after a local read.
    function checkOnShow() {
        if (root.visible) {
            root.runScheduledCheck()
        }
    }

    // Header follows the filter, not sidebar.
    function headerTitle() {
        if (section === Sections.mirrors) {
            return i18nd("kxbps", "Mirrors")
        }
        if (section === Sections.settings) {
            return i18nd("kxbps", "Settings")
        }
        if (section === Sections.repositories) {
            return i18nd("kxbps", "Repositories")
        }
        if (section === Sections.help) {
            return i18nd("kxbps", "Help")
        }
        if (section === Sections.history) {
            return i18nd("kxbps", "History")
        }
        switch (installedBackend.packages.filter) {
        case "installed":
            return i18nd("kxbps", "Installed")
        case "updates":
            return i18nd("kxbps", "Updates")
        case "all":
            return i18nd("kxbps", "Available")
        case "queued":
            return i18nd("kxbps", "Queue")
        case "explicit":
            return i18nd("kxbps", "Manually installed")
        case "orphans":
            return i18nd("kxbps", "Orphans")
        case "held":
            return i18nd("kxbps", "Held")
        }
        return i18nd("kxbps", "Packages")
    }

    function headerSubtitle(count) {
        // Mirrors: the footer counts.
        if (section === Sections.settings) {
            return i18nd("kxbps", "Notifications and startup")
        }
        return ""
    }

    // No subtitle, no separator.
    function headerLine(count) {
        const subtitle = headerSubtitle(count)
        return subtitle.length > 0 ? headerTitle() + " · " + subtitle : headerTitle()
    }

    // Why Apply is disabled.
    function mirrorHelperText(key) {
        switch (key) {
        case "errorMirrorHelperMissing":
            return i18nd("kxbps", "Apply to system needs the installed helper: run packaging/install.sh.")
        case "errorMirrorHelperNotExecutable":
            return i18nd("kxbps", "The mirror helper at %1 is not executable.",
                         mirrorBackend ? mirrorBackend.helperPath : "")
        case "errorMirrorPolicyMissing":
            return i18nd("kxbps", "The polkit policy is missing, so the system cannot ask for a password: run packaging/install.sh.")
        }
        return ""
    }

    // C++-parented plan; refusal words.
    function refusalText(reason) {
        switch (reason) {
        case "busy":
            return i18nd("kxbps", "Another transaction is running")
        case "local":
            return root.localErrorText()
        case "empty":
            return i18nd("kxbps", "The dry run returned nothing that could be applied.")
        }
        return ""
    }

    // Read sentences, shared with the table.
    XbpsErrors { id: xbpsErrors }

    // Read faiure: cleared by success.
    readonly property string readFailureText: i18nd("kxbps", "The package list could not be read. See the log.")

    // One failure: log once, open drawer.
    function logFailure(details) {
        if (details.length > 0) {
            installedBackend.checkLog.appendFailure(details)
        }
    }

    // Verdicts whose detail is the log.
    readonly property bool jobLabelIsDiagnostic: {
        return job !== null && job.labelKey === "jobXbpsFailed"
    }

    // A refusal stays beside its control.
    function showRefusal(reason) {
        const text = root.refusalText(reason)
        if (text.length === 0) {
            return
        }
        root.stripMessageIsError = true
        root.stripMessage = text
    }

    function startJob(started, refusal) {
        if (started === null) {
            root.showRefusal(refusal)
            return
        }
        // The backend releases the old job.
        job = started
        jobElapsed = 0
        showJobResult = false
        // The sentence described the queue.
        root.stripMessage = ""
        // Szuflada idzie za ostatnią linią.
        logDrawer.expand()
    }

    // Failed job: outcome here, reason logged.
    function logJobError() {
        if (job === null || !job.done || !job.failed) {
            return
        }
        root.logFailure(root.jobLabel)
    }

    Connections {
        target: installedBackend
        function onQueueCountChanged() {
            // The plan prunes installed entres.
            if (installedBackend.planPruning) {
                return
            }
            // A queue change invalidates the plan.
            root.planPending = 0
            root.applyDirectly = false
            // The sentence described the old queue.
            root.stripMessage = ""
            if (planDialog.opened) {
                planDialog.close()
            }
            if (installedBackend.queueCount > 0) {
                root.showJobResult = false
            }
        }
        // One revision per store mutation.
        function onStateRevisionChanged() {
        }
    }

    // The start switch gates the offer.
    property bool startupOffer: true

    // One try per start.
    property bool startNotified: false

    // Why the last call was silent.
    property bool announcementDeferred: false

    function updateStartNotified() {
        if (root.startNotified || installedBackend.loading || notifierLoader.item === null) {
            return
        }
        root.startNotified = true
        root.considerAnnouncement()
    }

    // One offer; the reminder follows.
    function considerAnnouncement() {
        if (notifierLoader.item === null) {
            return
        }
        const kind = notifierLoader.item.consider(root.visible, root.startupOffer)
        if (kind !== "") {
            // A popup closes the start gate.
            root.startupOffer = false
        }
        if (kind === "first") {
            reminderTimer.restart()
            root.announcementDeferred = false
        } else if (kind === "reminder") {
            reminderTimer.stop()
            root.announcementDeferred = false
        } else {
            // Nothing sent; the window deferred it.
            root.announcementDeferred = root.visible
            reminderTimer.stop()
        }
    }

    // One reminder, three hours later.
    Timer {
        id: reminderTimer
        interval: 3 * 60 * 60 * 1000
        repeat: false
        onTriggered: root.considerAnnouncement()
    }

    Connections {
        target: installedBackend
        function onLoadingChanged() {
            // Counters are current when it arrives.
            if (!installedBackend.loading) {
                root.updateStartNotified()
            }
        }
        // A reload while in the tray.
        function onPendingSignatureChanged() {
            const first = !root.startNotified
            root.updateStartNotified()
            if (first) {
                return
            }
            root.startupOffer = false
            root.considerAnnouncement()
        }

        // Dock badge via Unity LauncherEntry.
        function onUpdatesCountChanged() {
            appBackend.setBadge(installedBackend.updatesCount)
        }
    }

    // Wayland refuses activation without a token.
    Connections {
        target: appBackend
        function onNotificationActivated() {
            root.showUpdates()
        }
    }

    // Window shortcuts; rows without run.
    Item {
        Repeater {
            model: root.shortcutTable

            // Item wrapper for the Reepeater.
            delegate: Item {
                required property var modelData

                Shortcut {
                    enabled: modelData.run !== undefined
                             && !(root.operationRunning && modelData.busy === true)
                             && (modelData.enabled === undefined || modelData.enabled)
                    sequences: [modelData.keys]
                    onActivated: modelData.run()
                }
            }
        }
    }

    // Second launch asks.
    Connections {
        target: instanceBackend
        function onNavigationRequested(show, filter, section) {
            if (show) {
                root.showWindow()
            }
            if (filter.length > 0) {
                root.selectFilter(filter)
            }
            if (section.length > 0) {
                root.section = section
            }
            instanceBackend.recordNavigation(root.section,
                                             installedBackend.packages.filter,
                                             root.visible)
        }
    }

    Connections {
        target: trayBackend
        function onShowRequested() {
            root.showUpdates()
        }
        function onQuitRequested() {
            // Flag first, or closing hides it.
            root.quitting = true
            Qt.quit()
        }
    }

    // No signal; read against stateRevision.
    readonly property int orphansCount: {
        installedBackend.stateRevision
        return installedBackend.orphansCount()
    }

    // Orphans still unqueeud.
    readonly property int orphansToQueue: {
        installedBackend.stateRevision
        installedBackend.queueCount
        return installedBackend.orphansToQueue()
    }

    // Pending request id; 0 means none.
    property real planPending: 0
    // Apply directly; the queue confirms.
    property bool applyDirectly: false

    Connections {
        target: root.job
        function onDoneChanged() {
            if (root.job !== null && root.job.done) {
                root.showJobResult = true
                // A transacion moves the idnex.
                catalogBackend.invalidateListSearch()
                // The installed set moved too.
                installedBackend.reload()
                root.logJobError()
            }
        }
    }

    // Every plan arrives here.
    PlanDialog {
        id: planDialog
        installedBackend: installedBackend
        busy: root.jobRunning
        timestamps: prefsBackend.logTimestamps
        onJobStarted: (started) => root.startJob(started, "")
        onApplyRefused: (reason) => {
            planDialog.refusalText = root.refusalText(reason)
            root.showRefusal(reason)
        }
        onBlockedRequested: (blockedPlan) => blockedDialog.showPlan(blockedPlan)
        onReplanRequested: (names, cascade, recursive, queue) => {
            const request = queue
                ? installedBackend.openQueuePlan(recursive)
                : installedBackend.openRemoveNames(names, cascade, recursive)
            if (request !== 0) {
                root.planPending = request
            } else {
                planDialog.clearLoading()
            }
        }
    }

    // Only the path is queued here.
    FileDialog {
        id: packageFileDialog
        title: i18nd("kxbps", "Open a package file")
        nameFilters: [
            i18nd("kxbps", "xbps packages (*.xbps)"),
            i18nd("kxbps", "All files (*)")
        ]
        onAccepted: {
            const path = decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, ""))
            installedBackend.addLocalPackage(path)
            // The queue shows the picked file.
            if (installedBackend.localError.length === 0) {
                root.selectFilter("queued")
            }
        }
    }

    // A probe writes into the log.
    Connections {
        target: mirrorBackend
        function onProbingChanged() {
            if (mirrorBackend.probing) {
                logDrawer.expand()
            }
        }
    }

    // Closing abandons the pending request.
    Connections {
        target: planDialog
        function onClosed() {
            root.planPending = 0
            root.applyDirectly = false
        }
    }

    // The dialog owns the plan now.
    Connections {
        target: installedBackend
        function onPlanReady(payloadJson, request) {
            if (request !== root.planPending) {
                return
            }
            planDialog.clearLoading()
            root.planPending = 0
            const plan = installedBackend.makePlan(payloadJson)
            if (plan === null) {
                root.applyDirectly = false
                root.showPlanMessage(null)
                return
            }
            if (root.applyDirectly) {
                root.applyDirectly = false
                // Blocked: the dialog names why.
                if (plan.isBlocked) {
                    planDialog.showPlan(plan)
                    return
                }
                // Nothing to apply means no job.
                if (plan.errorKey.length > 0 || plan.noticeKey.length > 0
                        || plan.count === 0) {
                    root.showPlanMessage(plan)
                    installedBackend.release(plan)
                    return
                }
                const started = installedBackend.applyPlan(plan)
                installedBackend.release(plan)
                root.startJob(started, installedBackend.applyRefusal)
                return
            }
            // Plan stays; verdict goes to log.
            if (planDialog.diagnosticError(plan)) {
                root.logFailure(planDialog.errorTextFor(plan))
            }
            planDialog.showPlan(plan)
        }
    }

    BlockedDialog {
        id: blockedDialog
        installedBackend: installedBackend
        onCascadeRequested: (names, recursive) => {
            const request = installedBackend.openRemoveNames(names, true, recursive)
            if (request !== 0) {
                root.planPending = request
            }
        }
    }

    AboutDialog {
        id: aboutDialog
        version: appBackend.version()
        qtVersion: appBackend.qtVersion()
        kfVersion: appBackend.kfVersion()
        platformName: appBackend.platformName()
        librariesText: appBackend.librariesText()
    }

    RestartDialog {
        id: restartDialog
        installedBackend: installedBackend
        onRestartRequested: {
            // Flag first, or closing hides it.
            root.quitting = true
            Qt.quit()
        }
    }

    Connections {
        target: installedBackend
        function onRestartVersionChanged() {
            if (installedBackend.restartVersion.length > 0) {
                restartDialog.open()
            }
        }
    }

    // pkexec confirms; the drawer logs.
    function applySystemMirror() {
        const started = mirrorBackend.applySystemMirror()
        // The backend names the reason.
        root.startJob(started, mirrorBackend.applyRefusal)
    }


    // Sidebar filters, most used first.
    readonly property var filterEntries: [
        { token: "installed", label: i18nd("kxbps", "Installed"), icon: Icons.installed },
        { token: "updates", label: i18nd("kxbps", "Upgradable"), icon: Icons.updates, alert: true },
        { token: "all", label: i18nd("kxbps", "Available"), icon: Icons.available, focusSearch: true },
        { token: "queued", label: i18nd("kxbps", "Marked"), icon: Icons.selected },
        { token: "explicit", label: i18nd("kxbps", "Manually installed"), icon: Icons.manual },
        { token: "orphans", label: i18nd("kxbps", "Orphans"), icon: Icons.orphaned },
        { token: "held", label: i18nd("kxbps", "Held"), icon: Icons.locked }
    ]

    // One shortcut table, help reads it.
    readonly property var shortcutTable: [
        { keys: StandardKey.Find,
          description: i18nd("kxbps", "Focus the package search"),
          run: function() { root.section = Sections.packages; packagesView.focusSearch() } },
        { keys: StandardKey.Refresh,
          busy: true,
          description: i18nd("kxbps", "Reload the package list"),
          run: function() { root.refreshAll() } },
        { keys: "Ctrl+Return",
          busy: true,
          description: i18nd("kxbps", "Apply the queue"),
          run: function() { root.reviewQueue() } },
        { keys: "Ctrl+L",
          description: i18nd("kxbps", "Show or hide the xbps log"),
          run: function() { logDrawer.expanded = !logDrawer.expanded } },
        { keys: "Ctrl+1",
          description: i18nd("kxbps", "Show the %1 list", root.filterEntries[0].label),
          run: function() { root.selectFilter("installed") } },
        { keys: "Ctrl+2",
          description: i18nd("kxbps", "Show the %1 list", root.filterEntries[1].label),
          run: function() { root.selectFilter("updates") } },
        { keys: "Ctrl+3",
          description: i18nd("kxbps", "Show the %1 list", root.filterEntries[2].label),
          run: function() { root.selectFilter("all") } },
        { keys: "Ctrl+4",
          description: i18nd("kxbps", "Show the %1 list", root.filterEntries[3].label),
          run: function() { root.selectFilter("queued") } },
        { keys: "Ctrl+5",
          description: i18nd("kxbps", "Show the %1 list", root.filterEntries[4].label),
          run: function() { root.selectFilter("explicit") } },
        { keys: "Ctrl+6",
          description: i18nd("kxbps", "Show the %1 list", root.filterEntries[5].label),
          run: function() { root.selectFilter("orphans") } },
        { keys: "Ctrl+7",
          description: i18nd("kxbps", "Show the %1 list", root.filterEntries[6].label),
          run: function() { root.selectFilter("held") } },
        { keys: "Escape",
          enabled: !(root.section === Sections.history && historyView.current !== null),
          description: i18nd("kxbps", "Clear the search, then the selection"),
          run: function() {
              if (packagesView.searchText.length > 0) {
                  root.clearSearch()
              } else if (packagesView.selectedName.length > 0) {
                  packagesView.selectedName = ""
              }
          } },
        { keys: "Delete",
          description: i18nd("kxbps", "Remove the selected package from the queue") },
        { keys: StandardKey.Preferences,
          description: i18nd("kxbps", "Open Settings"),
          run: function() { root.section = Sections.settings } },
        { keys: StandardKey.HelpContents,
          description: i18nd("kxbps", "Open the help page"),
          run: function() { root.section = Sections.help } },
        { keys: StandardKey.Quit,
          busy: true,
          description: i18nd("kxbps", "Quit KXbps"),
          run: function() { root.quitting = true; Qt.quit() } }
    ]

    // Refresh drops the cached listing.
    function refreshAll() {
        installedBackend.reload()
        mirrorBackend.refreshSystem()
        catalogBackend.invalidateListSearch()
    }

    // Marking is the confirmation.
    function reviewQueue() {
        if (installedBackend.queueCount === 0 || root.operationRunning) {
            return
        }
        root.stripMessage = ""
        // A removal goes through the dialog.
        const direct = installedBackend.queueRemoveCount() === 0
        const request = installedBackend.openQueuePlan(true)
        if (request === 0) {
            return
        }
        root.applyDirectly = direct
        root.planPending = request
    }

    // Check age in words.
    function ageText(milliseconds) {
        if (milliseconds <= 0) {
            return i18nd("kxbps", "Not checked yet")
        }
        const minutes = Math.floor(milliseconds / 60000)
        if (minutes < 60) {
            return i18ndp("kxbps", "%1 minute ago", "%1 minutes ago", Math.max(1, minutes))
        }
        const hours = Math.floor(minutes / 60)
        if (hours < 24) {
            return i18ndp("kxbps", "%1 hour ago", "%1 hours ago", hours)
        }
        const days = Math.floor(hours / 24)
        return i18ndp("kxbps", "%1 day ago", "%1 days ago", days)
    }

    // Last check sentence.
    function checkText() {
        const key = installedBackend.checkKey
        if (key.length === 0) {
            return ""
        }
        const args = installedBackend.checkArgs
        const age = args.length > 0 ? root.ageText(Number(args[args.length - 1])) : ""
        const head = args.length > 1 ? args.slice(0, args.length - 1) : []
        switch (key) {
        case "checkUpToDate":
            return i18nd("kxbps", "System is up to date")
        case "checkUpdatesFound":
            return i18ndp("kxbps", "%1 update available", "%1 updates available", Number(head[0]))
        case "checkOffline":
            return i18nd("kxbps", "No network connection. The update list could not be refreshed; it is from the last successful check (%1).", age)
        case "checkRepositoriesFailed":
            return i18nd("kxbps", "Could not read %1 of %2 repositories (%3). Last successful check: %4.", head[0], head[1], head[2], age)
        case "checkReadFailed":
            return i18nd("kxbps", "The repositories could not be read. The list below is unchanged. Last successful check: %1.", age)
        }
        return ""
    }

    // Local errors are keys.
    function localErrorText() {
        const args = installedBackend.localErrorArgs
        const a = args.length > 0 ? args[0] : ""
        switch (installedBackend.localError) {
        case "errorLocalNotFile":
            return i18nd("kxbps", "That path is not a package file.")
        case "errorLocalName":
            return i18nd("kxbps", "The file name does not look like a package: %1", a)
        case "errorLocalIndex":
            return i18nd("kxbps", "Could not index the package file: %1", a)
        }
        return ""
    }

    Connections {
        target: installedBackend
        // Picked file: strip answers, log silent.
        function onLocalErrorChanged() {
            if (installedBackend.localError.length === 0) {
                return
            }
            root.stripMessageIsError = true
            root.stripMessage = root.localErrorText()
        }

        // Check: sentence logged, strip says failed.
        function onCheckErrorKeyChanged() {
            if (installedBackend.checkErrorKey.length === 0) {
                return
            }
            root.logFailure(root.checkText())
        }

        // Empty table: strip names the read.
        function onReadErrorChanged() {
            if (installedBackend.readError.length === 0) {
                // The sentence descibed the old read.
                if (root.stripMessage === root.readFailureText) {
                    root.stripMessage = ""
                    root.stripMessageIsError = false
                }
                return
            }
            root.logFailure(xbpsErrors.readText(installedBackend.readError,
                                               installedBackend.readErrorArgs))
            root.stripMessageIsError = true
            root.stripMessage = root.readFailureText
        }
    }

    Connections {
        target: installedBackend.packages
        // Search: field explains, verdict logged.
        function onSearchErrorChanged() {
            if (installedBackend.packages.searchError.length === 0) {
                return
            }
            root.logFailure(xbpsErrors.readText(installedBackend.packages.searchError,
                                                installedBackend.packages.searchErrorArgs))
        }
    }

    // Strip sentence from backend.
    readonly property string checkSentence: {
        if (installedBackend.checking) {
            return i18nd("kxbps", "Checking for updates…")
        }
        return root.checkText()
    }

    // Silent dry run: log or notice.
    function showPlanMessage(plan) {
        let text = ""
        let failed = true
        if (plan !== null && plan.errorKey.length > 0) {
            text = planDialog.errorTextFor(plan)
        } else if (plan !== null && plan.noticeKey.length > 0) {
            text = planDialog.noticeTextFor(plan)
            failed = false
        }
        if (!failed) {
            root.stripMessageIsError = false
            root.stripMessage = text
            return
        }
        root.logFailure(text.length > 0
                        ? text
                        : i18nd("kxbps", "The dry run returned nothing that could be applied."))
        root.stripMessageIsError = true
        root.stripMessage = i18nd("kxbps", "The dry run failed. See the log.")
    }

    pageStack.initialPage: Kirigami.Page {
        padding: 0
        // The window draws the header.

        // Kirigami's colour rule: records or form.
        Kirigami.Theme.colorSet: root.dataPage ? Kirigami.Theme.View : Kirigami.Theme.Window
        Kirigami.Theme.inherit: false
        background: Rectangle {
            color: Kirigami.Theme.backgroundColor
        }

        RowLayout {
            anchors.fill: parent
            spacing: 0

            // Sidebar navigates, it does not decorate.
            Rectangle {
                Layout.preferredWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
                Layout.minimumWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
                Layout.maximumWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
                Layout.fillHeight: true
                // Chrome colour, not data.
                Kirigami.Theme.colorSet: Kirigami.Theme.Window
                Kirigami.Theme.inherit: false
                color: Kirigami.Theme.backgroundColor

                // Separator follows the theme palette.
                Kirigami.Separator {
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    width: Kirigami.Units.smallSpacing / 2
                }

                ColumnLayout {
                    anchors.fill: parent
                    anchors.leftMargin: Kirigami.Units.smallSpacing
                    anchors.rightMargin: Kirigami.Units.smallSpacing
                    anchors.topMargin: Kirigami.Units.smallSpacing
                    spacing: 0

                    QQC2.Label {
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.smallSpacing
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                        text: i18nd("kxbps", "Filter")
                        font.family: Kirigami.Theme.smallFont.family
                        font.pixelSize: Kirigami.Theme.smallFont.pixelSize
                        font.capitalization: Font.AllUppercase
                        color: Kirigami.Theme.disabledTextColor
                        elide: Text.ElideRight
                    }

                    Repeater {
                        model: root.filterEntries

                        NavItem {
                            required property var modelData
                            Layout.fillWidth: true
                            label: modelData.label
                            iconName: modelData.icon
                            badgeText: modelData.token === "updates" && installedBackend.updatesCount > 0
                                       ? String(installedBackend.updatesCount)
                                       : (modelData.token === "queued" && installedBackend.queueCount > 0
                                          ? String(installedBackend.queueCount)
                                          : (modelData.token === "orphans" && root.orphansCount > 0
                                             ? String(root.orphansCount) : ""))
                            badgeAlert: modelData.alert === true
                            highlighted: root.section === Sections.packages
                                         && installedBackend.packages.filter === modelData.token
                            onClicked: {
                                root.selectFilter(modelData.token)
                                if (modelData.focusSearch === true) {
                                    packagesView.focusSearch()
                                }
                            }
                        }
                    }

                    Kirigami.Separator {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                    }

                    Item {
                        Layout.fillHeight: true
                    }

                    Kirigami.Separator {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.smallSpacing
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                        text: i18nd("kxbps", "Tools")
                        font.family: Kirigami.Theme.smallFont.family
                        font.pixelSize: Kirigami.Theme.smallFont.pixelSize
                        font.capitalization: Font.AllUppercase
                        color: Kirigami.Theme.disabledTextColor
                        elide: Text.ElideRight
                    }

                    NavItem {
                        Layout.fillWidth: true
                        label: i18nd("kxbps", "Mirrors")
                        iconName: Icons.mirrors
                        highlighted: root.section === Sections.mirrors
                        onClicked: root.section = Sections.mirrors
                    }

                    NavItem {
                        Layout.fillWidth: true
                        label: i18nd("kxbps", "Repositories")
                        iconName: Icons.repositories
                        highlighted: root.section === Sections.repositories
                        onClicked: root.section = Sections.repositories
                    }

                    NavItem {
                        Layout.fillWidth: true
                        label: i18nd("kxbps", "History")
                        iconName: Icons.history
                        highlighted: root.section === Sections.history
                        onClicked: root.section = Sections.history
                    }

                    NavItem {
                        Layout.fillWidth: true
                        label: i18nd("kxbps", "Help")
                        iconName: Icons.help
                        highlighted: root.section === Sections.help
                        onClicked: root.section = Sections.help
                    }

                    Kirigami.Separator {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                    }

                    // Settings sits at the bottom.
                    NavItem {
                        Layout.fillWidth: true
                        label: i18nd("kxbps", "Settings")
                        iconName: Icons.settings
                        highlighted: root.section === Sections.settings
                        onClicked: root.section = Sections.settings
                    }

                    // Architecture is missing; show the read.
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.smallSpacing
                        Layout.margins: Kirigami.Units.smallSpacing
                        spacing: Kirigami.Units.smallSpacing

                        Rectangle {
                            Layout.preferredWidth: Kirigami.Units.smallSpacing * 1.5
                            Layout.preferredHeight: Kirigami.Units.smallSpacing * 1.5
                            radius: Layout.preferredWidth / 2
                            color: installedBackend.error.length > 0 ? Kirigami.Theme.negativeTextColor
                                                                     : Kirigami.Theme.positiveTextColor
                        }

                        QQC2.Label {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            text: i18nd("kxbps", "Void Linux")
                            font: Kirigami.Theme.smallFont
                            color: Kirigami.Theme.disabledTextColor
                            elide: Text.ElideRight
                        }
                    }
                }
            }

            // Toolbar, page, log strip, status.
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // A toolbar only where it acts.
                Rectangle {
                    Layout.fillWidth: true
                    visible: root.section === Sections.packages || root.section === Sections.mirrors
                    implicitHeight: toolbarLayout.implicitHeight
                                    + Kirigami.Units.smallSpacing * 2
                    // Toolbar is chrome.
                    Kirigami.Theme.colorSet: Kirigami.Theme.Window
                    Kirigami.Theme.inherit: false
                    color: Kirigami.Theme.backgroundColor

                    Kirigami.Separator {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                    }

                    RowLayout {
                        id: toolbarLayout
                        anchors.fill: parent
                        anchors.leftMargin: Kirigami.Units.largeSpacing
                        anchors.rightMargin: Kirigami.Units.largeSpacing
                        anchors.topMargin: Kirigami.Units.smallSpacing
                        anchors.bottomMargin: Kirigami.Units.smallSpacing
                        spacing: Kirigami.Units.smallSpacing

                        // No menu; the siddebar navigates.
                        ActionButton {
                            icon.name: Icons.refresh
                            caption: i18nd("kxbps", "Refresh")
                            Accessible.name: i18nd("kxbps", "Refresh")
                            enabled: !installedBackend.loading
                            // Sync asks for the password.
                            visible: !(installedBackend.packages
                                      && installedBackend.packages.filter === "updates")
                            onClicked: root.refreshAll()
                        }

                        Kirigami.SearchField {
                            id: toolbarSearch
                            Layout.fillWidth: true
                            Layout.minimumWidth: Kirigami.Units.gridUnit * 6
                            // The pattern belongs to packages.
                            visible: root.section === Sections.packages
                            placeholderText: i18nd("kxbps", "Search packages…")
                            text: packagesView.searchText
                            onTextChanged: packagesView.searchText = text
                            onAccepted: packagesView.submitSearch()
                        }

                        // One group, one spacing.
                        RowLayout {
                            visible: root.section === Sections.packages
                            Layout.alignment: Qt.AlignVCenter
                            spacing: Kirigami.Units.smallSpacing

                            // Below 60 gu, icons only.
                            ActionButton {
                                // Orphans queue removal, not update.
                                visible: installedBackend.packages !== null
                                         && installedBackend.packages.filter === "orphans"
                                caption: i18nd("kxbps", "Mark all for removal")
                                display: root.narrow ? QQC2.AbstractButton.IconOnly
                                                     : QQC2.AbstractButton.TextBesideIcon
                                Accessible.name: i18nd("kxbps", "Mark all for removal")
                                icon.name: "checkmark"
                                enabled: root.orphansToQueue > 0
                                onClicked: installedBackend.queueAllOrphans()
                            }

                            ActionButton {
                                // Updates owns this gesture.
                                visible: installedBackend.packages !== null
                                         && installedBackend.packages.filter === "updates"
                                caption: i18nd("kxbps", "Mark all upgrades")
                                display: root.narrow ? QQC2.AbstractButton.IconOnly
                                                     : QQC2.AbstractButton.TextBesideIcon
                                Accessible.name: i18nd("kxbps", "Mark all upgrades")
                                icon.name: "checkmark"
                                enabled: installedBackend.updatesCount > 0
                                onClicked: installedBackend.queueAllUpdates()
                            }

                            // The queue page owns the pikcer.
                            ActionButton {
                                visible: installedBackend.packages !== null
                                         && installedBackend.packages.filter === "queued"
                                enabled: installedBackend.packages !== null
                                         && !installedBackend.loading
                                         && !root.jobRunning
                                caption: i18nd("kxbps", "Install from file…")
                                display: root.narrow ? QQC2.AbstractButton.IconOnly
                                                     : QQC2.AbstractButton.TextBesideIcon
                                Accessible.name: i18nd("kxbps", "Install a package from a file")
                                icon.name: Icons.file
                                onClicked: packageFileDialog.open()
                            }

                            ActionButton {
                                caption: i18nd("kxbps", "Unmark all")
                                display: root.narrow ? QQC2.AbstractButton.IconOnly
                                                     : QQC2.AbstractButton.TextBesideIcon
                                Accessible.name: i18nd("kxbps", "Unmark all")
                                icon.name: Icons.clear
                                enabled: installedBackend.queueCount > 0
                                onClicked: installedBackend.clearQueue()
                            }

                            // Accent action: opens the dry run.
                            ActionButton {
                                caption: installedBackend.queueCount > 0
                                         ? i18ndp("kxbps", "Apply (%1)", "Apply (%1)", installedBackend.queueCount)
                                         : i18nd("kxbps", "Apply")
                                icon.name: Icons.apply
                                // Frame separates the accent action.
                                flat: false
                                highlighted: installedBackend.queueCount > 0
                                enabled: installedBackend.queueCount > 0
                                         && !root.operationRunning
                                onClicked: root.reviewQueue()
                            }
                        }

                        // No search here; stretch the row.
                        Item {
                            Layout.fillWidth: true
                            visible: root.section === Sections.mirrors
                        }

                        RowLayout {
                            visible: root.section === Sections.mirrors
                            Layout.alignment: Qt.AlignVCenter
                            spacing: Kirigami.Units.smallSpacing

                            // Menu button: the native combo clips.
                            ActionButton {
                                id: regionFilter
                                caption: {
                                    const entries = mirrorsView.filterEntries()
                                    const index = mirrorsView.filterIndex
                                    return index >= 0 && index < entries.length
                                           ? entries[index] + " \u25BE"
                                           : "\u25BE"
                                }
                                // A filter, not an actin.
                                Layout.rightMargin: Kirigami.Units.largeSpacing
                                // Allign baselines, not boxes.
                                Layout.alignment: Qt.AlignBaseline
                                Accessible.name: i18nd("kxbps", "Mirror filter")
                                onClicked: regionMenu.open()

                                QQC2.Menu {
                                    id: regionMenu
                                    y: regionFilter.height
                                    width: Math.max(regionFilter.width,
                                                    Kirigami.Units.gridUnit * 9)

                                    Repeater {
                                        model: mirrorsView.filterEntries()

                                        QQC2.MenuItem {
                                            required property string modelData
                                            required property int index
                                            text: modelData
                                            checkable: true
                                            checked: index === mirrorsView.filterIndex
                                            onTriggered: mirrorsView.applyFilter(index)
                                        }
                                    }
                                }
                            }

                            // The batch covers visible rows.
                            ActionButton {
                                caption: i18nd("kxbps", "Check")
                                Layout.alignment: Qt.AlignBaseline
                                Accessible.name: i18nd("kxbps", "Check the listed mirrors")
                                icon.name: "network-connect"
                                enabled: !mirrorBackend.probing
                                         && mirrorBackend.model.count > 0
                                onClicked: mirrorBackend.probeAll()
                            }

                            // Root needs a confirmation first.
                            ActionButton {
                                caption: i18nd("kxbps", "Apply to system")
                                Layout.alignment: Qt.AlignBaseline
                                icon.name: Icons.apply
                                // This one writes /etc/xbps.d.
                                flat: false
                                enabled: mirrorBackend.pending
                                         && !mirrorBackend.probing
                                         && !mirrorBackend.systemLoading
                                         && !mirrorBackend.applyBusy
                                         && mirrorBackend.helperReady
                                onClicked: root.applySystemMirror()
                            }
                        }
                    }
                }

                // One muted title line.
                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.leftMargin: Kirigami.Units.largeSpacing
                    Layout.rightMargin: Kirigami.Units.largeSpacing
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    text: root.headerLine(installedBackend.packages.count)
                    font: Kirigami.Theme.smallFont
                    color: Kirigami.Theme.disabledTextColor
                    elide: Text.ElideRight
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.leftMargin: Kirigami.Units.largeSpacing
                    Layout.rightMargin: Kirigami.Units.largeSpacing
                    visible: root.section === Sections.mirrors && mirrorBackend.helperErrorKey.length > 0
                    text: visible ? root.mirrorHelperText(mirrorBackend.helperErrorKey) : ""
                    color: Kirigami.Theme.negativeTextColor
                    wrapMode: Text.WordWrap
                }

                StackLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    currentIndex: {
                        switch (root.section) {
                        case Sections.mirrors:
                            return 1
                        case Sections.settings:
                            return 2
                        case Sections.repositories:
                            return 3
                        case Sections.help:
                            return 4
                        case Sections.history:
                            return 5
                        }
                        return 0
                    }

                    PackagesView {
                        id: packagesView
                        packages: installedBackend.packages
                        installedBackend: installedBackend
                        catalogBackend: catalogBackend
                        job: root.job
                        busy: root.operationRunning
                        onSearchFieldRequested: toolbarSearch.forceActiveFocus()
                        onHoldStarted: (started) => root.startJob(started, "busy")
                        onSyncStarted: (started) => root.startJob(started, "busy")
                    }

                    MirrorsView {
                        id: mirrorsView
                        mirrorBackend: mirrorBackend
                    }

                    SettingsView {
                        prefsBackend: prefsBackend
                        installedBackend: installedBackend
                        onCacheStarted: (started) => root.startJob(started, "busy")
                    }

                    RepositoriesView {
                        mirrorBackend: mirrorBackend
                        onJobStarted: (started) => root.startJob(started, "busy")
                    }

                    HelpView {
                        shortcutTable: root.shortcutTable
                        onAboutRequested: aboutDialog.open()
                    }

                    HistoryView {
                        id: historyView
                        active: root.section === Sections.history
                        installedBackend: installedBackend
                    }
                }

                StatusStrip {
                    Layout.fillWidth: true
                    job: root.job
                    jobLabel: root.jobLabel
                    jobLabelIsDiagnostic: root.jobLabelIsDiagnostic
                    preparing: installedBackend.planLoading
                    showResult: root.showJobResult
                    message: root.stripMessage
                    messageIsError: root.stripMessageIsError
                    checkMessage: root.checkSentence
                    checkIsError: !installedBackend.checking
                                  && installedBackend.checkErrorKey.length > 0
                    logOpen: logDrawer.expanded
                    onCancelRequested: {
                        if (root.job !== null) {
                            root.job.cancel()
                        }
                    }
                    onLogToggleRequested: logDrawer.toggleExpanded()
                }

                LogDrawer {
                    id: logDrawer
                    Layout.fillWidth: true
                    job: root.job
                    lines: installedBackend.checkLog
                    timestamps: prefsBackend.logTimestamps
                }
            }
        }
    }

    // Repositories read at start and after.
    onVisibleChanged: {
        if (visible) {
            mirrorBackend.refreshSystem()
            // A fresh check on return.
            root.checkOnShow()
        } else if (root.announcementDeferred) {
            // The deferred announcement is due.
            root.considerAnnouncement()
        }
    }

    onSectionChanged: {
        // Drawer is chrome; log survives pages.
        if (section === Sections.repositories) {
            mirrorBackend.refreshSystem()
        }
    }
}
