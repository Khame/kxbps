// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The package table and the controls that narrow it.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons
// `Window` is where the narrow drawer attaches its parent; the attached
// property is not exported by the plain QtQuick import set.
import QtQuick.Window
import "../components"

Item {
    id: view

    property var packages
    property var installedBackend
    property var catalogBackend
    // The current or last finished job: the log strip reports it.
    property var job
    // The check yields to it.
    property bool busy: false

    // The selected row, as the `name-version_revision` xbps prints.
    property string selectedName: ""
    property string selectedPkgver: ""

    // The pattern the window's toolbar holds.
    property string searchText: ""
    onSearchTextChanged: {
        if (view.packages !== null && view.packages.search !== view.searchText) {
            searchDebounce.restart()
        }
    }

    // The row form, from the space the table actually gets: the view's width only settles
    // after the sidebar and the page column have taken theirs.
    readonly property real tableWidth: Math.max(0, list.width - view.listScrollBarSpace)
    // The queue is a list of changes, not a table of packages: the action, the version and
    // the size are the whole row.
    readonly property bool queueMode: view.packages !== null
                                      && view.packages.filter === "queued"
                                      && view.packages.search.length === 0
    // A read is in flight with nothing to show yet; without this the list says
    // "nothing here" before the answer lands.
    readonly property bool listLoading: view.packages !== null
                                        && view.packages.count === 0
                                        && (installedBackend.loading
                                            || view.packages.searchLoading
                                            || view.catalogBackend.listSearchChecking)
    // The header row's height. The bars sit on it, so both read one number.
    readonly property real headerHeight: Kirigami.Units.gridUnit * 2
    // The thresholds are the window sizes the acceptance test names, carried over to the
    // table by the width the sidebar takes.
    readonly property bool wide: view.tableWidth >= Kirigami.Units.gridUnit * 44
    readonly property bool medium: view.tableWidth >= Kirigami.Units.gridUnit * 28
    readonly property int rowLayout: view.wide ? PackageDelegate.Wide
                                    : (view.medium ? PackageDelegate.Medium
                                                   : PackageDelegate.Narrow)

    // Column widths, shared by the header and the delegates. Grid units, not
    // pixels: the same numbers scale with the user's font.
    readonly property real checkWidth: Kirigami.Units.gridUnit * 1.75
    // The gutter between two columns. The resize bar lives in it, so a bar can
    // never sit on top of a value.
    readonly property real gutter: Kirigami.Units.gridUnit * 0.75
    readonly property bool wideRow: view.rowLayout === PackageDelegate.Wide
    readonly property bool narrowRow: view.rowLayout === PackageDelegate.Narrow

    // The widths the user sets.
    readonly property real defaultNameWidth: Math.max(Kirigami.Units.gridUnit * 9,
                                                      view.tableWidth * 0.30)
    property real nameWidth: view.defaultNameWidth
    property real installedWidth: Kirigami.Units.gridUnit * 7
    property real availableColumnWidth: Kirigami.Units.gridUnit * 7
    property real sizeWidth: Kirigami.Units.gridUnit * 5
    property real downloadWidth: Kirigami.Units.gridUnit * 6

    // The repository version is worth a column where the row is about moving between
    // versions: the updates and the whole repository.
    readonly property bool showAvailable: view.packages !== null
                                          && (view.packages.filter === "updates"
                                              || view.packages.filter === "all")

    // The columns with a width of their own, in the order the row draws them.
    function sizedColumns(skip) {
        const columns = []
        if (skip !== "name") {
            columns.push({ key: "name", width: view.nameWidth })
        }
        if (view.wideRow && skip !== "description") {
            columns.push({ key: "description", width: view.descriptionWidth })
        }
        if (!view.narrowRow && skip !== "installed") {
            columns.push({ key: "installed", width: view.installedWidth })
        }
        if (view.showAvailable && skip !== "available") {
            columns.push({ key: "available", width: view.availableColumnWidth })
        }
        if (!view.narrowRow && skip !== "size") {
            columns.push({ key: "size", width: view.sizeWidth })
        }
        if (view.wideRow && skip !== "download") {
            columns.push({ key: "download", width: view.downloadWidth })
        }
        return columns
    }

    // What a row of these columns takes: the row's own insets, the checkbox,
    // the widths, and one gutter between each pair.
    function rowWidth(columns) {
        let width = Kirigami.Units.mediumSpacing * 2 + view.checkWidth
        for (let i = 0; i < columns.length; ++i) {
            width += columns[i].width
        }
        return width + view.gutter * columns.length
    }

    // The description stretches: it is the column that can be long without losing meaning.
    readonly property real descriptionWidth: {
        if (!view.wideRow) {
            return 0
        }
        // Two spacings of slack: a row that asks for exactly the width it has gets squeezed
        // by the layout's own rounding.
        const room = view.tableWidth - view.rowWidth(view.sizedColumns("description"))
                     - view.gutter - Kirigami.Units.smallSpacing * 2
        return Math.max(Kirigami.Units.gridUnit * 6, room)
    }

    // In the two narrow forms there is no description column, so the name takes the
    // leftover instead: the row still ends at the window's edge.
    readonly property real effectiveNameWidth: view.wideRow
        ? view.nameWidth
        : Math.max(Kirigami.Units.gridUnit * 8,
                   view.tableWidth - view.rowWidth(view.sizedColumns("name")) - view.gutter)

    // The space the list's scrollbar takes when it is visible. Delegates and
    // the header end before it, so the bar never covers a control or a number.
    readonly property real listScrollBarSpace: listBar.visible ? listBar.width : 0

    // The pane sits to the right of the table while both fit: a 24–32 gu panel
    // and a table that still keeps its columns. Below that the drawer takes over.
    readonly property real detailsWidth: Math.max(Kirigami.Units.gridUnit * 24,
                                                  Math.min(Kirigami.Units.gridUnit * 32,
                                                           view.width * 0.36))
    readonly property bool detailsBeside: view.width - view.detailsWidth
                                          >= Kirigami.Units.gridUnit * 28
    readonly property bool detailsVisible: view.detailsBeside && view.selectedName.length > 0

    // The narrow form has no pane; the strip above the log opens the drawer.
    readonly property bool narrowDetails: !view.detailsBeside && view.selectedName.length > 0

    onDetailsVisibleChanged: view.syncDetailsPlacement()
    onDetailsBesideChanged: view.syncDetailsPlacement()

    function syncDetailsPlacement() {
        if (view.narrowDetails) {
            detailsDrawer.open()
        } else if (detailsDrawer.opened) {
            detailsDrawer.close()
        }
    }

    // One selection, whatever moved it: a click and the keyboard both land here, so the row
    // highlight and the details pane follow either.
    function select(item) {
        // A delegate that is being created or destroyed has no name yet, and the row it
        // described is gone: the selection goes with it.
        if (item === null || item === undefined || item.packageName === undefined
                || item.packageName.length === 0) {
            view.clearSelection()
            return
        }
        view.selectedName = item.packageName
        view.selectedPkgver = item.packagePkgver
    }

    // Drops the selection, so the details area closes with the row it described.
    function clearSelection() {
        view.selectedName = ""
        view.selectedPkgver = ""
    }

    // A filter or a search change is a new list: the row the selection named is not on it.
    Connections {
        target: view.packages

        function onFilterChanged() {
            list.currentIndex = -1
            view.clearSelection()
        }

        function onSearchChanged() {
            list.currentIndex = -1
            view.clearSelection()
        }
    }

    // The header's drag handles call this: one place clamps and assigns, so a handle cannot
    // make a column narrower than its header or wider than the table.
    function setColumnWidth(name, width, minimum, maximum) {
        const next = Math.min(Math.max(width, minimum), maximum)
        switch (name) {
        case "installed":
            view.installedWidth = next
            break
        case "available":
            view.availableColumnWidth = next
            break
        case "size":
            view.sizeWidth = next
            break
        case "download":
            view.downloadWidth = next
            break
        case "name":
            view.nameWidth = next
            break
        }
    }

    // Moves one boundary.
    function resizeColumns(left, right, startLeft, startRight, dx,
                           minLeft, maxLeft, minRight, maxRight) {
        if (left === "description") {
            setColumnWidth(right, startRight - dx, minRight, maxRight)
            return
        }
        if (right === "description") {
            // The description is derived, so it cannot be assigned; instead the
            // name stops where the description would fall under its minimum.
            const room = startLeft + (startRight - minRight)
            setColumnWidth(left, Math.min(startLeft + dx, room), minLeft, maxLeft)
            return
        }
        let leftWidth = Math.min(Math.max(startLeft + dx, minLeft), maxLeft)
        if (right.length === 0) {
            // The last column has no neighbour to trade with, so it is the only
            // one that can widen the row. Clamp it to the room the table has.
            const room = view.tableWidth - view.rowWidth(view.sizedColumns("download"))
                         - view.gutter
            leftWidth = Math.min(leftWidth, Math.max(room, minLeft))
            setColumnWidth(left, leftWidth, minLeft, maxLeft)
            return
        }
        const shift = leftWidth - startLeft
        let rightWidth = startRight - shift
        if (rightWidth < minRight) {
            rightWidth = minRight
            leftWidth = startLeft + (startRight - minRight)
        } else if (rightWidth > maxRight) {
            rightWidth = maxRight
            leftWidth = startLeft + (startRight - maxRight)
        }
        setColumnWidth(left, leftWidth, minLeft, maxLeft)
        setColumnWidth(right, rightWidth, minRight, maxRight)
    }

    // The columns the current form draws, left to right, each with the width it starts at
    // and the range a drag may take it to.
    function visibleColumns() {
        const gu = Kirigami.Units.gridUnit
        const wide = view.wideRow
        const narrow = view.narrowRow
        const columns = [
            { key: "name", width: view.effectiveNameWidth,
              minimum: gu * 8, maximum: gu * 40 }
        ]
        if (wide) {
            columns.push({ key: "description", width: view.descriptionWidth,
                           minimum: gu * 6, maximum: gu * 40 })
        }
        if (!narrow) {
            columns.push({ key: "installed", width: view.installedWidth,
                           minimum: gu * 7, maximum: gu * 14 })
        }
        if (view.showAvailable) {
            columns.push({ key: "available", width: view.availableColumnWidth,
                           minimum: gu * 7, maximum: gu * 14 })
        }
        if (!narrow) {
            columns.push({ key: "size", width: view.sizeWidth,
                           minimum: gu * 5, maximum: gu * 10 })
        }
        if (wide) {
            columns.push({ key: "download", width: view.downloadWidth,
                           minimum: gu * 5, maximum: gu * 10 })
        }
        return columns
    }

    // The column behind a key, as the current form draws it, or null when the
    // form leaves it out.
    function columnInfo(key) {
        const columns = view.visibleColumns()
        for (let i = 0; i < columns.length; ++i) {
            if (columns[i].key === key) {
                return columns[i]
            }
        }
        return null
    }

    // The column on the other side of a boundary, or null when the key is the
    // last column the form draws.
    function nextColumnInfo(key) {
        const columns = view.visibleColumns()
        for (let i = 0; i < columns.length; ++i) {
            if (columns[i].key === key) {
                return i + 1 < columns.length ? columns[i + 1] : null
            }
        }
        return null
    }

    // The x of a column's right edge, in the table's coordinates: the header's left inset
    // and the checkbox column.
    function columnEdge(key) {
        const gap = view.gutter
        const columns = view.visibleColumns()
        let start = Kirigami.Units.mediumSpacing + view.checkWidth + gap
        for (let i = 0; i < columns.length; ++i) {
            if (columns[i].key === key) {
                // The middle of the gutter that follows the column: the bar
                // stands on the column's right edge, not on its left one.
                return start + columns[i].width + gap / 2
            }
            start += columns[i].width + gap
        }
        return 0
    }

    // The resize bar on a column's right edge.
    component ColumnGrip: MouseArea {
        id: grip

        property string column
        property real value: 0
        property real minimum: Kirigami.Units.gridUnit * 5
        property real maximum: Kirigami.Units.gridUnit * 20
        property string nextColumn: ""
        property real nextValue: 0
        property real nextMinimum: Kirigami.Units.gridUnit * 5
        property real nextMaximum: Kirigami.Units.gridUnit * 20
        property real startWidth: 0
        property real startNextWidth: 0
        property real startX: 0

        width: view.gutter
        height: parent === null ? 0 : parent.height
        z: 5
        hoverEnabled: true
        // Without this the list's Flickable takes the drag and the boundary
        // never moves.
        preventStealing: true
        cursorShape: Qt.SplitHCursor

        // A separator, not an accent: the same line the rows are divided by, standing on
        // end and a little short of the row's height.
        Kirigami.Separator {
            anchors.centerIn: parent
            width: Kirigami.Units.smallSpacing / 2
            height: parent.height * 0.8
            visible: !grip.containsMouse && !grip.pressed
        }

        // Under the pointer the line becomes the accent colour: that is the
        // only moment it has to be loud.
        Rectangle {
            anchors.centerIn: parent
            width: Kirigami.Units.smallSpacing / 2
            height: parent.height * 0.8
            visible: grip.containsMouse || grip.pressed
            color: Kirigami.Theme.highlightColor
        }

        onPressed: (mouse) => {
            startWidth = value
            startNextWidth = nextValue
            startX = mapToItem(view, mouse.x, mouse.y).x
        }
        onPositionChanged: (mouse) => {
            if (!pressed) {
                return
            }
            const dx = mapToItem(view, mouse.x, mouse.y).x - startX
            view.resizeColumns(column, nextColumn,
                               startWidth, startNextWidth, dx,
                               minimum, maximum, nextMinimum, nextMaximum)
        }
    }

    // The sidebar's `Available` entry: no command lists what a repository holds,
    // so the entry puts the cursor where that list would come from.
    function focusSearch() {
        view.searchFieldRequested()
    }

    // The window owns the field, so asking it to take focus is a signal.
    signal searchFieldRequested()
    // A hold change runs through pkexec like any other privileged action,
    // so the window shows the prompt, the log and the result.
    signal holdStarted(var started)
    // The index sync is a privileged job like a hold: the view hands it up, and
    // the window keeps it for the bar and the drawer.
    signal syncStarted(var started)

    // Enter in the toolbar's field applies the pattern at once.
    function submitSearch() {
        searchDebounce.stop()
        if (view.packages !== null) {
            view.packages.search = view.searchText
        }
    }

    // A filter change narrows the installed set, so it drops the repository search; the
    // field has to drop the pattern with it.
    // Delete takes the selected row out of the queue. The key lives on the list
    // rather than in the window table, so a text field keeps its own Delete.
    function removeSelectedFromQueue() {
        // A transaction rewrites the installed set while a job runs; the queue
        // must not change underneath it.
        if (view.job !== null && !view.job.done) {
            return
        }
        if (view.selectedName.length === 0) {
            return
        }
        view.installedBackend.removeQueued(view.selectedName)
    }

    function clearSearch() {
        view.searchText = ""
    }

    // The row as xbps names it: `installedVersion` is the version the system
    // has, `version` the repository's.
    function pkgverOf(pkg, name) {
        const version = pkg.installedVersion !== "" ? pkg.installedVersion : pkg.version
        return name + "-" + version
    }

    function emptyText() {
        if (view.packages.search.length > 0) {
            return i18nd("kxbps", "No package matches “%1”.", view.packages.search)
        }
        switch (view.packages.filter) {
        case "installed":
            return i18nd("kxbps", "No packages installed.")
        case "updates":
            return i18nd("kxbps", "Everything is up to date.")
        case "queued":
            return i18nd("kxbps", "Nothing marked. Add packages from the list.")
        case "held":
            return i18nd("kxbps", "No package is on hold.")
        case "orphans":
            return i18nd("kxbps", "No orphans.")
        }
        return i18nd("kxbps", "No packages.")
    }

    XbpsErrors { id: xbpsErrors }

    function readErrorText(key, args) {
        if (key === "errorXbpsEmpty") {
            return i18nd("kxbps", "%1 printed no packages.",
                         args.length > 0 ? args[0] : "")
        }
        const shared = xbpsErrors.text(key, args)
        if (shared.length > 0) {
            return shared
        }
        return i18nd("kxbps", "Could not read the installed packages: %1",
                     args.length > 0 ? args[0] : "")
    }

    // The one sentence for a failed save, chosen by the key the backend sent.
    function storeErrorText(key, args) {
        const a = args.length > 0 ? args[0] : ""
        const b = args.length > 1 ? args[1] : ""
        switch (key) {
        case "errorStoreNoDataDir":
            return i18nd("kxbps", "The data directory could not be located: neither XDG_DATA_HOME nor HOME is set.")
        case "errorStoreWrite":
            return i18nd("kxbps", "Could not write %1: %2", a, b)
        case "errorStoreFormat":
            return i18nd("kxbps", "Could not read %1: %2", a, b)
        }
        return i18nd("kxbps", "Could not save the system state.")
    }

    // The table's own footer: the count of what the list shows.
    function footerText() {
        if (view.packages === null) {
            return ""
        }
        // The queue page reads the store's own list, which also holds queued
        // installs the package table cannot show.
        if (view.queueMode) {
            return i18ndp("kxbps", "%1 queued package", "%1 queued packages",
                          view.installedBackend.queueModel.count)
        }
        const count = view.packages.count
        // A fresh listing is in flight: the rows on screen are the disk answer,
        // and the count would describe a list that is about to change.
        if (view.catalogBackend.listSearchChecking && view.packages.search.length === 0) {
            return i18nd("kxbps", "Synchronising repository indexes…")
        }
        // A read in flight: the rows on screen are the previous answer, so a
        // number would describe a list that is about to change.
        if (view.packages.searchLoading) {
            return view.packages.search.length > 0
                    ? i18nd("kxbps", "Searching the repositories…")
                    : i18nd("kxbps", "Reading the package list…")
        }
        // A pattern asks the repositories, so the number is the size of the
        // answer, not of the installed set.
        if (view.packages.search.length > 0) {
            return i18ndp("kxbps", "%1 search result", "%1 search results", count)
        }
        switch (view.packages.filter) {
        case "installed":
            return i18ndp("kxbps", "%1 installed package", "%1 installed packages", count)
        case "updates":
            return i18ndp("kxbps", "%1 update", "%1 updates", count)
        case "queued":
            return i18ndp("kxbps", "%1 queued package", "%1 queued packages", count)
        }
        return i18ndp("kxbps", "%1 package", "%1 packages", count)
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

        // The list cannot read xbps itself: it holds no transport.
        Connections {
            target: view.packages
            function onSearchRequested(pattern) {
                view.catalogBackend.readListSearch(pattern)
            }
        }

        Connections {
            target: view.catalogBackend
            function onListSearchDone(request, json) {
                const answer = JSON.parse(json)
                // `applySearchResults` takes the hits on their own: the model
                // ranks rows, it does not parse the transport's envelope.
                view.installedBackend.applySearchResults(JSON.stringify(answer.hits),
                                                         answer.errorKey,
                                                         answer.errorArgs)
            }
        }

        // A store that could not be loaded or saved keeps the session going in
        // memory; the reason is technical and wrapped here.
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: installedBackend.error.length > 0
            color: Kirigami.Theme.neutralTextColor
            text: view.storeErrorText(installedBackend.error, installedBackend.errorArgs)
            font: Kirigami.Theme.smallFont
            wrapMode: Text.WordWrap
        }

            // A read of the system that failed; the backend sends the key and
            // its arguments, the sentence belongs here.
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: installedBackend.readError.length > 0
            color: Kirigami.Theme.negativeTextColor
            text: view.readErrorText(installedBackend.readError, installedBackend.readErrorArgs)
            font: Kirigami.Theme.smallFont
            wrapMode: Text.WordWrap
        }

        // A repository search that failed says so where the pattern was typed:
        // an empty list otherwise reads like "no such package".
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: view.packages.searchError.length > 0
            text: view.readErrorText(view.packages.searchError, view.packages.searchErrorArgs)
            color: Kirigami.Theme.negativeTextColor
            font: Kirigami.Theme.smallFont
            wrapMode: Text.WordWrap
        }

        // The queue in its own form: one change per row, with the gesture that takes it
        // back out.
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            visible: view.queueMode

            ColumnLayout {
                anchors.fill: parent
                spacing: 0

                Kirigami.Separator {
                    Layout.fillWidth: true
                }

                ListView {
                    id: queueList
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    // The queue is the store's own list, so a queued install of a package
                    // the machine does not hold is on it.
                    model: view.installedBackend.queueModel
                    currentIndex: -1

                    QQC2.ScrollBar.vertical: QQC2.ScrollBar {
                        policy: QQC2.ScrollBar.AsNeeded
                    }

                    delegate: QueueDelegate {
                        width: queueList.width - view.listScrollBarSpace
                        installedBackend: view.installedBackend
                    }
                }
            }
        }

        // The table is one box so a resize bar can run its whole height: the header is a
        // fixed row, the list scrolls under it, and the bars sit over both.
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            visible: !view.queueMode

            ColumnLayout {
                anchors.fill: parent
                spacing: 0

                // The header is a sibling of the list, not its `header`: a fixed row that
                // never scrolls away and never draws over the first package.
                Item {
                    id: headerRow
                    Layout.fillWidth: true
                    Layout.rightMargin: view.listScrollBarSpace
                    Layout.preferredHeight: view.headerHeight

                    Rectangle {
                        anchors.fill: parent
                        color: Kirigami.Theme.alternateBackgroundColor
                    }

                    Kirigami.Separator {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                    }

                    RowLayout {
                        anchors.fill: parent
                        // Must match the delegate's row padding and column spacing, or the
                        // header drifts off its columns.
                        anchors.leftMargin: Kirigami.Units.mediumSpacing
                        anchors.rightMargin: Kirigami.Units.mediumSpacing
                        spacing: view.gutter

                        // The checkbox cell has no label, but the header needs its width.
                        Item {
                            Layout.preferredWidth: view.checkWidth
                            Layout.minimumWidth: view.checkWidth
                            Layout.maximumWidth: view.checkWidth
                        }

                        QQC2.Label {
                            Layout.preferredWidth: view.effectiveNameWidth
                            Layout.minimumWidth: view.effectiveNameWidth
                            Layout.maximumWidth: view.effectiveNameWidth
                            rightPadding: Kirigami.Units.smallSpacing
                            text: i18nd("kxbps", "Package")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            elide: Text.ElideRight

                            MouseArea {
                                anchors.fill: parent
                                onClicked: {
                                    const already = view.packages.sort === "name"
                                    view.packages.sort = "name"
                                    view.packages.sortDescending = already
                                                                   ? !view.packages.sortDescending : false
                                }
                            }
                        }

                        QQC2.Label {
                            visible: view.rowLayout === PackageDelegate.Wide
                            Layout.preferredWidth: view.descriptionWidth
                            Layout.minimumWidth: view.descriptionWidth
                            Layout.maximumWidth: view.descriptionWidth
                            rightPadding: Kirigami.Units.smallSpacing
                            text: i18nd("kxbps", "Description")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            elide: Text.ElideRight
                        }

                        QQC2.Label {
                            visible: view.rowLayout !== PackageDelegate.Narrow
                            Layout.preferredWidth: view.installedWidth
                            Layout.minimumWidth: view.installedWidth
                            Layout.maximumWidth: view.installedWidth
                            horizontalAlignment: Text.AlignRight
                            text: i18nd("kxbps", "Installed")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            rightPadding: Kirigami.Units.smallSpacing
                        }

                        QQC2.Label {
                            visible: view.showAvailable
                            Layout.preferredWidth: view.availableColumnWidth
                            Layout.minimumWidth: view.availableColumnWidth
                            Layout.maximumWidth: view.availableColumnWidth
                            horizontalAlignment: Text.AlignRight
                            text: i18nd("kxbps", "Available")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            rightPadding: Kirigami.Units.smallSpacing
                        }

                        QQC2.Label {
                            visible: view.rowLayout !== PackageDelegate.Narrow
                            Layout.preferredWidth: view.sizeWidth
                            Layout.minimumWidth: view.sizeWidth
                            Layout.maximumWidth: view.sizeWidth
                            horizontalAlignment: Text.AlignRight
                            text: i18nd("kxbps", "Size")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            // A header is a word, not a value: a small right inset
                            // keeps it from touching the next column's label.
                            rightPadding: Kirigami.Units.smallSpacing

                            // The whole list is sorted, not the visible rows: the model
                            // orders every candidate before filtering.
                            MouseArea {
                                anchors.fill: parent
                                onClicked: {
                                    const already = view.packages.sort === "size"
                                    view.packages.sort = "size"
                                    view.packages.sortDescending = already
                                                                   ? !view.packages.sortDescending : true
                                }
                            }
                        }

                        QQC2.Label {
                            visible: view.rowLayout === PackageDelegate.Wide
                            Layout.preferredWidth: view.downloadWidth
                            Layout.minimumWidth: view.downloadWidth
                            Layout.maximumWidth: view.downloadWidth
                            horizontalAlignment: Text.AlignRight
                            text: i18nd("kxbps", "Download")
                            font.bold: true
                            color: Kirigami.Theme.disabledTextColor
                            rightPadding: Kirigami.Units.smallSpacing
                        }

                    }
                }

                // The header and the list share one column grid, so the header rows sit
                // exactly over the cells they name.
                ListView {
                    id: list
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumHeight: 0
                    clip: true
                    model: view.packages
                    currentIndex: -1
                    // Arrow keys move the current row; the selection follows it.
                    onCurrentItemChanged: view.select(currentItem)
                    Keys.onDeletePressed: view.removeSelectedFromQueue()
                    // A model reset (filter or search change) drops the current row: the
                    // window must not keep acting on a row that is no longer on screen.
                    onCountChanged: {
                        if (currentIndex >= count) {
                            currentIndex = -1
                        }
                    }
                    QQC2.ScrollBar.vertical: QQC2.ScrollBar {
                        id: listBar
                        policy: QQC2.ScrollBar.AsNeeded
                    }


                    delegate: PackageDelegate {
                        width: list.width - view.listScrollBarSpace
                        installedBackend: view.installedBackend
                        layout: view.rowLayout
                        checkWidth: view.checkWidth
                        gutter: view.gutter
                        nameWidth: view.effectiveNameWidth
                        descriptionWidth: view.descriptionWidth
                        installedWidth: view.installedWidth
                        availableColumnWidth: view.availableColumnWidth
                        showAvailable: view.showAvailable
                        sizeWidth: view.sizeWidth
                        downloadWidth: view.downloadWidth
                        selected: view.selectedName === packageName
                                  && view.selectedPkgver === packagePkgver
                        onClicked: {
                            view.select(this)
                            list.currentIndex = index
                        }
                    }

                    // The empty state stays centred in the list's own area, under the A
                    // sentence, not an illustration.
                    ColumnLayout {
                        anchors.centerIn: parent
                        width: parent.width - Kirigami.Units.largeSpacing * 2
                        visible: view.packages.count === 0
                        spacing: Kirigami.Units.smallSpacing

                        Kirigami.Icon {
                            source: "settings"
                            isMask: true
                            color: Kirigami.Theme.disabledTextColor
                            implicitWidth: Kirigami.Units.iconSizes.medium
                            implicitHeight: Kirigami.Units.iconSizes.medium
                            Layout.alignment: Qt.AlignHCenter
                            visible: view.listLoading
                            Accessible.ignored: true

                            RotationAnimator on rotation {
                                running: parent.visible
                                from: 0
                                to: 360
                                duration: 2500
                                loops: Animation.Infinite
                            }
                        }

                        QQC2.Label {
                            Layout.fillWidth: true
                            horizontalAlignment: Text.AlignHCenter
                            wrapMode: Text.WordWrap
                            color: Kirigami.Theme.disabledTextColor
                            text: view.listLoading
                                  ? (view.packages.search.length > 0
                                     ? i18nd("kxbps", "Searching the repositories…")
                                     : i18nd("kxbps", "Loading the package list…"))
                                  : view.emptyText()
                        }
                    }
                }

            }

            // One bar per column edge, on the header row: that is where the column names
            // are, so that is where the hand looks for the edge.
            Item {
                id: gripLayer
                anchors.top: parent.top
                anchors.left: parent.left
                width: view.tableWidth
                height: view.headerHeight
                z: 10

                Repeater {
                    // A fixed list, so the bars are created once: a model that is rebuilt
                    // on every width change would destroy the bar that is being dragged.
                    model: ["name", "description", "installed", "available", "size"]

                    ColumnGrip {
                        readonly property var self: view.columnInfo(modelData)
                        readonly property var neighbour: view.nextColumnInfo(modelData)

                        visible: self !== null
                        x: view.columnEdge(modelData) - width / 2
                        column: modelData
                        value: self === null ? 0 : self.width
                        minimum: self === null ? 0 : self.minimum
                        maximum: self === null ? 0 : self.maximum
                        nextColumn: neighbour === null ? "" : neighbour.key
                        nextValue: neighbour === null ? 0 : neighbour.width
                        nextMinimum: neighbour === null ? 0 : neighbour.minimum
                        nextMaximum: neighbour === null ? 0 : neighbour.maximum
                    }
                }
            }
        }

        // The table's footer: what the list shows, right under it. The window
        // bar carries the tool's state instead of numbers.
        Kirigami.Separator {
            Layout.fillWidth: true
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            text: view.footerText()
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight
        }

        // The fresh check, on the page whose rows it produces.
        RowLayout {
            visible: view.packages !== null && view.packages.filter === "updates"
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.smallSpacing

            QQC2.BusyIndicator {
                visible: view.installedBackend.checking
                running: view.installedBackend.checking
                implicitWidth: Kirigami.Units.gridUnit * 1.5
                implicitHeight: Kirigami.Units.gridUnit * 1.5
            }

            ActionButton {
                enabled: !view.installedBackend.checking && !view.busy
                icon.name: Icons.refresh
                caption: view.installedBackend.checking
                         ? i18nd("kxbps", "Checking for updates…")
                         : i18nd("kxbps", "Check for updates")
                Accessible.name: i18nd("kxbps", "Check for updates")
                onClicked: {
                    // The real sync: `xbps-install -S` under polkit writes the index to
                    // disk, so a package added to a repository becomes visible everywhere.
                    view.syncStarted(view.installedBackend.syncIndexes())
                }
            }
        }

        // The narrow form's way into the facts, next to the log strip. It only
        // exists while the pane cannot sit beside the table.
        QQC2.ItemDelegate {
            Layout.fillWidth: true
            visible: view.narrowDetails
            onClicked: detailsDrawer.open()

            contentItem: RowLayout {
                spacing: Kirigami.Units.smallSpacing

                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: i18nd("kxbps", "Details of %1", view.selectedName)
                    elide: Text.ElideRight
                    font: Kirigami.Theme.smallFont
                }

                QQC2.Label {
                    text: i18nd("kxbps", "Show")
                    color: Kirigami.Theme.disabledTextColor
                    font: Kirigami.Theme.smallFont
                }
            }
        }
        }

        // The pane's own hairline: a Separator, so the line is the theme's
        // `frameContrast` and not a colour of ours.
        Kirigami.Separator {
            Layout.fillHeight: true
            Layout.preferredWidth: 1
            visible: view.detailsVisible
        }

        DetailsPane {
            id: detailsPane
            visible: view.detailsVisible
            Layout.fillHeight: true
            Layout.preferredWidth: view.detailsWidth
            Layout.maximumWidth: view.detailsWidth
            catalogBackend: view.catalogBackend
            installedBackend: view.installedBackend
            packageName: view.selectedPkgver
            packageLabel: view.selectedName
            onHoldStarted: (started) => view.holdStarted(started)
            onCloseRequested: view.clearSelection()
        }
    }

    // The narrow placement: the same facts, opened from the `Details` strip above the log.
    Kirigami.OverlayDrawer {
        id: detailsDrawer
        // The drawer belongs to the window overlay, not to the page: created as
        // a page child, its handle binding reads a null parent at startup.
        parent: view.Window.window ? view.Window.window.overlay : null
        edge: Qt.RightEdge
        modal: true
        // No edge handle: the pane opens from the strip, and a handle on the
        // window edge would sit on top of the log drawer.
        handleVisible: false
        width: Math.min(Kirigami.Units.gridUnit * 26,
                        view.Window.window ? view.Window.window.width * 0.85
                                           : Kirigami.Units.gridUnit * 26)
        onClosed: {
            if (!view.medium) {
                view.selectedName = ""
                view.selectedPkgver = ""
            }
        }

        DetailsPane {
            width: detailsDrawer.width
            height: detailsDrawer.height
            catalogBackend: view.catalogBackend
            installedBackend: view.installedBackend
            packageName: view.selectedPkgver
            packageLabel: view.selectedName
            onHoldStarted: (started) => view.holdStarted(started)
        }
    }

    // Typing narrows the list once the pattern settles; `submitSearch` applies it at once
    // when the field is accepted.
    Timer {
        id: searchDebounce
        interval: 200
        onTriggered: view.packages.search = view.searchText
    }
}
