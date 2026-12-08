// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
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

    // 16:10, clamped to the screen: at 2x the nominal width exceeds 1280 px, and
    // an oversized window clips its own toolbar.
    width: Math.min(Kirigami.Units.gridUnit * 72, Screen.width * 0.9)
    height: Math.min(Kirigami.Units.gridUnit * 42, Screen.height * 0.9)
    minimumWidth: Math.min(Kirigami.Units.gridUnit * 34, Screen.width * 0.9)
    minimumHeight: Math.min(Kirigami.Units.gridUnit * 28, Screen.height * 0.9)

    // Below 60 grid units the toolbar drops its words and the sidebar narrows;
    // the unit scales, so a 1280 px window at 2x is 35 units, not 70.
    readonly property bool narrow: width < Kirigami.Units.gridUnit * 60
    // QQmlApplicationEngine does not show the root window on its own.
    visible: true
    title: i18nd("kxbps", "KXbps")

    // The window draws its own header; the Kirigami toolbar would repeat the
    // page title above it.
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.None


    // Which sidebar entry is active. The package sections share one view and
    // differ only by the model's filter.
    property string section: Sections.packages

    // The pages that show records rather than a form: they take the View colour set,
    // which is how Kirigami's own pages pick between the Base and the window colour.
    readonly property bool dataPage: section === Sections.packages
                                     || section === Sections.mirrors
                                     || section === Sections.repositories
                                     || section === Sections.history

    // The current or last finished job, kept until the next transaction starts so
    // the status strip and the log drawer stay readable afterwards.
    property var job: null
    property bool showJobResult: false

    // A transaction owns the install set, so the keys that change state yield
    // while it runs; the navigation, search and log keys stay live.
    readonly property bool jobRunning: job !== null && !job.done
    // One operation at a time.
    readonly property bool operationRunning: installedBackend.planLoading || jobRunning

    // The one sentence the status strip carries when a transaction never started: the
    // direct queue path dry-runs without a dialog, so a refusal has nowhere else to appear.
    property string stripMessage: ""
    property bool stripMessageIsError: false

    // Milliseconds since the job was handed over. The 250 ms pass is what makes
    // the log live: queued lines land while xbps runs, not in one burst after.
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
        case "jobXbpsFailed":
            return job.labelArg.length > 0 ? i18nd("kxbps", "xbps failed with exit code %1", job.labelArg)
                                           : i18nd("kxbps", "xbps failed")
        case "jobBusy":
            return i18nd("kxbps", "Another transaction is running")
        case "jobFailed":
            return i18nd("kxbps", "Transaction failed")
        // The success verdict carries no argument: the URL was named a moment
        // ago in the dialog.
        case "mirrorApplyDone":
            return i18nd("kxbps", "Mirror applied.")
        // The mirror is written but `xbps-install -S` did not finish, so the
        // package lists are still short; the sentence has to say both.
        case "mirrorSyncFailed":
            return i18nd("kxbps", "Mirror set, but the package index could not be refreshed: %1", job.labelArg)
        case "repoAddDone":
            return i18nd("kxbps", "Repository %1 added.", job.labelArg)
        case "repoRemoveDone":
            return i18nd("kxbps", "Repository %1 removed.", job.labelArg)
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
        // The helper's failures. `labelArg` carries only the first verdict
        // argument, which for these keys is the helper's English sentence.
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

    // The xbps reads behind the details pane and the Available listing.
    QueryBackend {
        id: catalogBackend
    }

    // Owns the store: the package model, the queue, planning and applying.
    InstalledBackend {
        id: installedBackend
        // The query façade answers `search`/`get` from the same snapshot; without
        // this wiring its results would report every package as not installed.
        queryBackend: catalogBackend
    }

    // The version string the About dialog shows.
    AppBackend {
        id: appBackend
    }

    // The mirror list, its probe batch and the persisted selection.
    MirrorBackend {
        id: mirrorBackend
        owner: installedBackend
    }

    // The user's preferences. `owner` must come first: a write before the owner
    // attaches is overwritten by the block the store hands over on attach.
    PrefsBackend {
        id: prefsBackend
        owner: installedBackend
        // Once, after the owner's block is adopted: the file on disk is made to
        // match the saved switch.
        Component.onCompleted: syncAutostart()
    }

    Connections {
        target: prefsBackend
        function onStartWithSessionChanged() {
            prefsBackend.syncAutostart()
        }
    }

    // The tray icon is a StatusNotifierItem owned by C++: the menu goes over
    // D-Bus, so Wayland has no widget popup to grab.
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

    // `--tray` starts with the window hidden: that is what the autostart entry
    // runs, and the argv is read here so the Rust side needs no argument parser.
    Component.onCompleted: {
        if (Qt.application.arguments.indexOf("--tray") >= 0) {
            visible = false
        }
        // The catalog fills the first frame; the worker thread fills the real list
        // a moment later.
        installedBackend.packages.filter = "installed"
        installedBackend.reload()
        // Runs after the local read so the table appears immediately; the backend
        // decides whether the schedule is due.
        if (installedBackend.checkUpdates(false, root.nowMinuteOfDay())) {
            // The Available listing is read from the index on disk, which only
            // moves on sync; this asks the repositories for theirs in memory.
            catalogBackend.refreshListSearch("", false)
        }
        // `--filter <token>` opens on a given page, so a launcher entry or the
        // tray's "show updates" needs no second window.
        const at = Qt.application.arguments.indexOf("--filter")
        if (at >= 0 && at + 1 < Qt.application.arguments.length) {
            root.selectFilter(Qt.application.arguments[at + 1])
        }
        // `--section <name>` opens on a page, for screenshots and for launchers.
        const sectionAt = Qt.application.arguments.indexOf("--section")
        if (sectionAt >= 0 && sectionAt + 1 < Qt.application.arguments.length) {
            const name = Qt.application.arguments[sectionAt + 1]
            if ([Sections.packages, Sections.mirrors, Sections.settings, Sections.repositories, Sections.help, Sections.history].indexOf(name) >= 0) {
                root.section = name
            }
        }
    }

    // Whether the tray icon is registered right now: hiding the window without a
    // registered icon would leave the process unreachable.
    readonly property bool trayRegistered: trayBackend !== null && trayBackend.registered

    // A window that is hidden while the icon is not registered cannot be reached:
    // the same wait covers a start in the tray and a close the tray intercepted.
    // Once the window is back it stays back; nothing hides it but the user.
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

    // `visible` must describe the real state, or a close the tray intercepted still
    // counts as a close. `quitting` tells the closing handler which came from Quit.
    property bool quitting: false

    // Whether the window was maximized when it went to the tray, so it comes back
    // the way the user left it instead of plain windowed.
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

    // The backend writes the bookkeeping in the same call that offers the
    // announcement. The hook stays because two callers pass through it.

    onClosing: function(close) {
        if (root.quitting) {
            return
        }
        if (root.trayRegistered) {
            close.accepted = false
            root.visible = false
            return
        }
        // Without an icon the window is the only way back, so closing is quitting:
        // the same path the tray Quit action takes.
        close.accepted = false
        root.quitting = true
        Qt.quit()
    }

    // The close path is the only way the window leaves the screen, so the
    // visibility tracker only remembers whether it was maximized.
    onVisibilityChanged: function(visibility) {
        if (visibility === Window.Maximized) {
            root.maximizedBeforeTray = true
        } else if (visibility === Window.Windowed) {
            root.maximizedBeforeTray = false
        }
    }

    // The sidebar is the only navigation, so every page change goes through this
    // function. A filter change also clears the repository pattern.
    function selectFilter(token) {
        section = Sections.packages
        root.clearSearch()
        installedBackend.packages.filter = token
        if (token === "all") {
            packagesView.focusSearch()
        }
    }

    // The field takes the text over when the user types, which breaks its
    // binding to the view: a clear from code has to hand the binding back, or
    // the old text stays on screen while the list is already unfiltered.
    function clearSearch() {
        packagesView.clearSearch()
        toolbarSearch.text = Qt.binding(function() { return packagesView.searchText })
    }

    // Minutes since midnight, as the daily schedule reads the clock.
    function nowMinuteOfDay() {
        const now = new Date()
        return now.getHours() * 60 + now.getMinutes()
    }

    // A scheduled check; the backend decides whether the schedule is due, so a
    // failed attempt is not retried on every tick.
    function runScheduledCheck() {
        installedBackend.reload()
        if (installedBackend.checkUpdates(false, root.nowMinuteOfDay())) {
            catalogBackend.refreshListSearch("", false)
        }
    }

    // The interval schedule; it runs in the tray too, so the timer never stops.
    Timer {
        interval: prefsBackend.updateCheckMinutes * 60 * 1000
        running: prefsBackend.checkSchedule === "interval"
        repeat: true
        onTriggered: root.runScheduledCheck()
        onIntervalChanged: restart()
    }

    // One minute is enough: the backend holds the daily time and the gap.
    Timer {
        interval: 60 * 1000
        running: prefsBackend.checkSchedule === "daily"
        repeat: true
        onTriggered: root.runScheduledCheck()
    }

    // The same check after a local read: the index only knows the last sync, and
    // the backend skips it when the last check is younger than its gap.
    function checkOnShow() {
        if (root.visible) {
            root.runScheduledCheck()
        }
    }

    // The header follows the filter, not the sidebar entry: clicking "Orphans"
    // must not keep saying "Installed".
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
        // The mirror page has no subtitle: its count is already in the table footer.
        if (section === Sections.settings) {
            return i18nd("kxbps", "Notifications and startup")
        }
        return ""
    }

    // The muted band above the page. A page with no subtitle adds none rather than
    // trailing a separator into the band.
    function headerLine(count) {
        const subtitle = headerSubtitle(count)
        return subtitle.length > 0 ? headerTitle() + " · " + subtitle : headerTitle()
    }

    // The sentence for a missing privileged half, chosen by the backend's key; a
    // disabled button with no reason is the bug this names.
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

    // One failure: log once, open drawer.
    function logFailure(details) {
        if (details.length > 0) {
            installedBackend.checkLog.appendFailure(details)
        }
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
        // The backend releases the previous job when it hands over the next.
        job = started
        jobElapsed = 0
        showJobResult = false
        // The sentence described a queue that has now become a transaction.
        root.stripMessage = ""
        // The drawer scrolls itself: its list follows the last line.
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
            // The plan prunes entries xbps called already installed.
            if (installedBackend.planPruning) {
                return
            }
            // A queue change invalidates the plan a dialog shows. The pending
            // request goes too: its answer must not reopen the dialog.
            root.planPending = 0
            root.applyDirectly = false
            // The sentence described the queue the user just changed.
            root.stripMessage = ""
            if (planDialog.opened) {
                planDialog.close()
            }
            if (installedBackend.queueCount > 0) {
                root.showJobResult = false
            }
        }
        // One revision per store mutation, including the hold toggle the counters
        // cannot see; the query facade receives the same snapshot.
        function onStateRevisionChanged() {
        }
    }

    // Whether the next announcement may leave the start sequence: the start switch
    // gates it, and a popup that went out closes the sequence.
    property bool startupOffer: true

    // The notification tries once per start, when the first read answers.
    property bool startNotified: false

    // Why the last call was silent: the window was on screen, so the offer was
    // deferred rather than dropped, and a timer retries it.
    property bool announcementDeferred: false

    function updateStartNotified() {
        if (root.startNotified || installedBackend.loading || notifierLoader.item === null) {
            return
        }
        root.startNotified = true
        root.considerAnnouncement()
    }

    // Offers one announcement and keeps the reminder cycle in step: a delivered
    // popup arms the reminder, a deferred one arms the retry.
    function considerAnnouncement() {
        if (notifierLoader.item === null) {
            return
        }
        const kind = notifierLoader.item.consider(root.visible, root.startupOffer)
        if (kind !== "") {
            // A popup went out, so the start gate closes for the next cycle.
            root.startupOffer = false
        }
        if (kind === "first") {
            reminderTimer.restart()
            root.announcementDeferred = false
        } else if (kind === "reminder") {
            reminderTimer.stop()
            root.announcementDeferred = false
        } else {
            // Nothing sent. A window on screen deferred the offer, so it is due the
            // moment the window is hidden; otherwise only the timer can change it.
            root.announcementDeferred = root.visible
            reminderTimer.stop()
        }
    }

    // The one reminder, three hours after the first popup. A restart past the mark
    // is caught by the start call; this only covers a running instance.
    Timer {
        id: reminderTimer
        interval: 3 * 60 * 60 * 1000
        repeat: false
        onTriggered: root.considerAnnouncement()
    }

    Connections {
        target: installedBackend
        function onLoadingChanged() {
            // The answer arrives before `loading` turns false, so the counters and
            // the signature are already current here.
            if (!installedBackend.loading) {
                root.updateStartNotified()
            }
        }
        // A reload while the window sits in the tray. The first consideration
        // belongs to the start sequence; a later one is a check while open.
        function onPendingSignatureChanged() {
            const first = !root.startNotified
            root.updateStartNotified()
            if (first) {
                return
            }
            root.startupOffer = false
            root.considerAnnouncement()
        }

        // The dock badge: Plasma's task manager reads the count from Qt's Unity
        // `LauncherEntry.Update` signal, and zero clears it. `--tray` has no button.
        function onUpdatesCountChanged() {
            appBackend.setBadge(installedBackend.updatesCount)
        }
    }

    // A click on the popup. The bus refuses activation without a token on Wayland,
    // so visibility is what the user is guaranteed, not activation.
    Connections {
        target: appBackend
        function onNotificationActivated() {
            root.showUpdates()
        }
    }

    // The table's second consumer. `Qt.WindowShortcut` is the default and what
    // the window needs: a key fires whatever holds the focus, but not while a
    // dialog is open. A row without `run` documents a key another surface owns
    // and binds nothing here.
    Item {
        Repeater {
            model: root.shortcutTable

            // The row is an Item because a Repeater only accepts those; the
            // `Shortcut` inside it takes the window from the parent item.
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
            // The flag first, or `onClosing` hides the window and leaves the
            // process running with no tray to bring it back.
            root.quitting = true
            Qt.quit()
        }
    }

    // No notify signal on the orphan count; read it against `stateRevision`.
    readonly property int orphansCount: {
        installedBackend.stateRevision
        return installedBackend.orphansCount()
    }

    // Orphans not queued yet; the bulk button turns off at zero.
    readonly property int orphansToQueue: {
        installedBackend.stateRevision
        installedBackend.queueCount
        return installedBackend.orphansToQueue()
    }

    // The request id waiting for its plan; 0 means nothing is pending.
    property real planPending: 0
    // True while a plan is computed only to be applied at once: the dry run still
    // turns the queue into exact versions and sizes, but the queue is the confirmation.
    property bool applyDirectly: false

    Connections {
        target: root.job
        function onDoneChanged() {
            if (root.job !== null && root.job.done) {
                root.showJobResult = true
                // A transaction can move the index; the next Available visit reads
                // it instead of the cached listing.
                catalogBackend.invalidateListSearch()
                // It also moved the installed set, and a failed exit code does not
                // mean nothing happened: without this read the update list keeps
                // showing what was just applied.
                installedBackend.reload()
                root.logJobError()
            }
        }
    }

    // The confirm surface: queue plan, system plan, named install and the cascade
    // plan BlockedDialog produces all arrive here.
    PlanDialog {
        id: planDialog
        installedBackend: installedBackend
        busy: root.jobRunning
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

    // One `.xbps` file: only its path is queued here. The copy into the state
    // directory is made when the plan is applied, so cancelling writes nothing.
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
            // The queue is where the file lands; show it without a second click.
            // Nothing ran yet, so the log stays closed.
            if (installedBackend.localError.length === 0) {
                root.selectFilter("queued")
            }
        }
    }

    // A probe writes into the log, so the drawer opens as it would for a
    // transaction.
    Connections {
        target: mirrorBackend
        function onProbingChanged() {
            if (mirrorBackend.probing) {
                logDrawer.expand()
            }
        }
    }

    // Closing the dialog abandons its pending request, or an answer arriving after
    // Cancel would find its id live and reopen the dialog.
    Connections {
        target: planDialog
        function onClosed() {
            root.planPending = 0
            root.applyDirectly = false
        }
    }

    // The dry run answered: build the plan and hand it to the dialog, which owns and
    // releases it from then on.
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
                // A blocked transaction cannot run, and the dialog is the only
                // surface naming what still needs the packages.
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
            // The flag first, or `onClosing` hides the window instead of quitting.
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

    // Applying the selected mirror rewrites the file xbps reads, for every user: the
    // pkexec prompt is the confirmation and the drawer carries the helper's log.
    function applySystemMirror() {
        const started = mirrorBackend.applySystemMirror()
        // The backend names the reason.
        root.startJob(started, mirrorBackend.applyRefusal)
    }


    // The sidebar's filter entries, most used first: installed, updates, search,
    // then the queue and the diagnostic filters. Repositories are search-only.
    readonly property var filterEntries: [
        { token: "installed", label: i18nd("kxbps", "Installed"), icon: Icons.installed },
        { token: "updates", label: i18nd("kxbps", "Upgradable"), icon: Icons.updates, alert: true },
        { token: "all", label: i18nd("kxbps", "Available"), icon: Icons.available, focusSearch: true },
        { token: "queued", label: i18nd("kxbps", "Marked"), icon: Icons.selected },
        { token: "explicit", label: i18nd("kxbps", "Manually installed"), icon: Icons.manual },
        { token: "orphans", label: i18nd("kxbps", "Orphans"), icon: Icons.orphaned },
        { token: "held", label: i18nd("kxbps", "Held"), icon: Icons.locked }
    ]

    // Every window shortcut lives here and nowhere else: the Repeater below
    // turns a row into a `Shortcut`, and the help page renders the same rows, so
    // the keys and the cheat sheet cannot drift apart. Key labels are never
    // typed by hand; `StandardKey` and the platform produce them.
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

    // Refreshing xbps: the installed set and the repository list are two different
    // reads, and the cached listing drops with them so Available re-reads the index.
    function refreshAll() {
        installedBackend.reload()
        mirrorBackend.refreshSystem()
        catalogBackend.invalidateListSearch()
    }

    // The queue, applied from the toolbar's Apply and the drawer's Review. Marking
    // is the confirmation, so the dry run is silent: the password prompt comes first.
    function reviewQueue() {
        if (installedBackend.queueCount === 0 || root.operationRunning) {
            return
        }
        root.stripMessage = ""
        // A removal carries the `-R` choice, so it goes through the dialog;
        // everything else applies from the queue.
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
                return
            }
            root.logFailure(xbpsErrors.readText(installedBackend.readError,
                                               installedBackend.readErrorArgs))
            root.stripMessageIsError = true
            root.stripMessage = i18nd("kxbps", "The package list could not be read. See the log.")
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

    // Silent dry run: failure logged, notice shown.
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
        // The page carries no header of its own: the window draws one toolbar, and a
        // second title would repeat what the selected sidebar row says.

        // Kirigami's own rule: a page that lists records takes the View colour set and
        // its Base background, a form page keeps the window's. The chrome around the
        // page is always the window colour, so the two never merge.
        Kirigami.Theme.colorSet: root.dataPage ? Kirigami.Theme.View : Kirigami.Theme.Window
        Kirigami.Theme.inherit: false
        background: Rectangle {
            color: Kirigami.Theme.backgroundColor
        }

        RowLayout {
            anchors.fill: parent
            spacing: 0

            // The persistent sidebar. Navigation, not decoration: its rows
            // change what the table shows and nothing else.
            Rectangle {
                Layout.preferredWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
                Layout.minimumWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
                Layout.maximumWidth: Kirigami.Units.gridUnit * (root.narrow ? 10 : 12.5)
                Layout.fillHeight: true
                // Chrome, not data: the window colour, so the sidebar reads as the
                // frame around the recessed page.
                Kirigami.Theme.colorSet: Kirigami.Theme.Window
                Kirigami.Theme.inherit: false
                color: Kirigami.Theme.backgroundColor

                // The sidebar's edge: a Separator draws its line from the theme's
                // `frameContrast`, so the line follows any palette and stays quiet.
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

                    // Settings sits at the bottom, the place a desktop
                    // application keeps it.
                    NavItem {
                        Layout.fillWidth: true
                        label: i18nd("kxbps", "Settings")
                        iconName: Icons.settings
                        highlighted: root.section === Sections.settings
                        onClicked: root.section = Sections.settings
                    }

                    // The architecture is not exposed by any backend; the dot shows
                    // whether the last read failed.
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

            // The page column: one toolbar, the page, the xbps log strip, the
            // status bar. Nothing above the toolbar repeats what it says.
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // The window toolbar exists only where it carries an action: the
                // package list and the mirrors page.
                Rectangle {
                    Layout.fillWidth: true
                    visible: root.section === Sections.packages || root.section === Sections.mirrors
                    implicitHeight: toolbarLayout.implicitHeight
                                    + Kirigami.Units.smallSpacing * 2
                    // The toolbar is chrome: the window colour, not the page's Base.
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

                        // No menu button: navigation is the sidebar and every page action
                        // sits on this toolbar.
                        ActionButton {
                            icon.name: Icons.refresh
                            caption: i18nd("kxbps", "Refresh")
                            Accessible.name: i18nd("kxbps", "Refresh")
                            enabled: !installedBackend.loading
                            // The updates page has its own sync button, which asks for
                            // the password; a plain re-read would be the weaker one.
                            visible: !(installedBackend.packages
                                      && installedBackend.packages.filter === "updates")
                            onClicked: root.refreshAll()
                        }

                        Kirigami.SearchField {
                            id: toolbarSearch
                            Layout.fillWidth: true
                            Layout.minimumWidth: Kirigami.Units.gridUnit * 6
                            // The repository query belongs to the package page; a
                            // pattern typed here would change that page too.
                            visible: root.section === Sections.packages
                            placeholderText: i18nd("kxbps", "Search packages…")
                            text: packagesView.searchText
                            onTextChanged: packagesView.searchText = text
                            onAccepted: packagesView.submitSearch()
                        }

                        // The package page's actions, one group with one spacing, so
                        // a change never lands inside a set of buttons.
                        RowLayout {
                            visible: root.section === Sections.packages
                            Layout.alignment: Qt.AlignVCenter
                            spacing: Kirigami.Units.smallSpacing

                            // The two bulk gestures: below 60 gu they keep their icons
                            // and drop the words, so the row stays one line.
                            ActionButton {
                                // Marking orphans queues a removal, not an update.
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
                                // This gesture belongs to Updates; other filters have
                                // their own.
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

                            // The queue page owns the gesture: a file lands in the
                            // queue, so the picker lives where the row appears.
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

                            // The one accent action: it opens the dry run, the only step
                            // that can change the system.
                            ActionButton {
                                caption: installedBackend.queueCount > 0
                                         ? i18ndp("kxbps", "Apply (%1)", "Apply (%1)", installedBackend.queueCount)
                                         : i18nd("kxbps", "Apply")
                                icon.name: Icons.apply
                                // The frame separates the accent action from the flat
                                // controls around it.
                                flat: false
                                highlighted: installedBackend.queueCount > 0
                                enabled: installedBackend.queueCount > 0
                                         && !root.operationRunning
                                onClicked: root.reviewQueue()
                            }
                        }

                        // The mirrors page has no search field, so the row needs an
                        // explicit stretch to push its actions right.
                        Item {
                            Layout.fillWidth: true
                            visible: root.section === Sections.mirrors
                        }

                        RowLayout {
                            visible: root.section === Sections.mirrors
                            Layout.alignment: Qt.AlignVCenter
                            spacing: Kirigami.Units.smallSpacing

                            // A menu button, not a combo box: the native combo paints
                            // its value on the border, where no QML padding moves it.
                            ActionButton {
                                id: regionFilter
                                caption: {
                                    const entries = mirrorsView.filterEntries()
                                    const index = mirrorsView.filterIndex
                                    return index >= 0 && index < entries.length
                                           ? entries[index] + " \u25BE"
                                           : "\u25BE"
                                }
                                // A filter, not an action: the gap says so, and the
                                // buttons keep their own tighter spacing.
                                Layout.rightMargin: Kirigami.Units.largeSpacing
                                // Baselines, not boxes: a label with a descender sits a
                                // pixel lower when centred, which reads as out of line.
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

                            // "Check", not "Check all": the batch covers the rows the
                            // filter leaves visible.
                            ActionButton {
                                caption: i18nd("kxbps", "Check")
                                Layout.alignment: Qt.AlignBaseline
                                Accessible.name: i18nd("kxbps", "Check the listed mirrors")
                                icon.name: "network-connect"
                                enabled: !mirrorBackend.probing
                                         && mirrorBackend.model.count > 0
                                onClicked: mirrorBackend.probeAll()
                            }

                            // Writing `/etc/xbps.d` needs root, so the button only
                            // opens a confirmation; the job dialog carries progress.
                            ActionButton {
                                caption: i18nd("kxbps", "Apply to system")
                                Layout.alignment: Qt.AlignBaseline
                                icon.name: Icons.apply
                                // The other accent action: it writes /etc/xbps.d.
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

                // The page's own title, kept as a single muted line so the toolbar stays
                // one row and the table starts as high as it can.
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
                        onAboutRequested: aboutDialog.open()
                        onCacheStarted: (started) => root.startJob(started, "busy")
                    }

                    RepositoriesView {
                        mirrorBackend: mirrorBackend
                        onJobStarted: (started) => root.startJob(started, "busy")
                    }

                    HelpView {
                        shortcutTable: root.shortcutTable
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

    // The repository list is read once at start, and again whenever the
    // Mirrors page or a job changes what xbps reads.
    onVisibleChanged: {
        if (visible) {
            mirrorBackend.refreshSystem()
            // A window brought back from the tray shows a list as old as the
            // last check; the backend skips this when that check is fresh.
            root.checkOnShow()
        } else if (root.announcementDeferred) {
            // The window was hidden: the deferred announcement is due now.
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
