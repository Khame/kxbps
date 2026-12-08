// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The package table and its controls.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../icons/IconNames.js" as Icons
// `Window` is where the drawer attaches.
import QtQuick.Window
import "../components"

Item {
    id: view

    property var packages
    property var installedBackend
    property var catalogBackend
    // Current or last job.
    property var job
    // The check yields to it.
    property bool busy: false

    // Selected row, as xbps prints it.
    property string selectedName: ""
    property string selectedPkgver: ""

    // The pattern the window's toolbar holds.
    property string searchText: ""
    onSearchTextChanged: {
        if (view.packages !== null && view.packages.search !== view.searchText) {
            searchDebounce.restart()
        }
    }

    // Form follows the real width.
    readonly property real tableWidth: Math.max(0, list.width - view.listScrollBarSpace)
    // The queue is changes, not packages.
    readonly property bool queueMode: view.packages !== null
                                      && view.packages.filter === "queued"
                                      && view.packages.search.length === 0
    // A pending read is not empty.
    readonly property bool listLoading: view.packages !== null
                                        && view.packages.count === 0
                                        && (installedBackend.loading
                                            || view.packages.searchLoading
                                            || view.catalogBackend.listSearchChecking)
    // One height for header and bars.
    readonly property real headerHeight: Kirigami.Units.gridUnit * 2
    // Breakpoints from the acceptance sizes.
    readonly property bool wide: view.tableWidth >= Kirigami.Units.gridUnit * 44
    readonly property bool medium: view.tableWidth >= Kirigami.Units.gridUnit * 28
    readonly property int rowLayout: view.wide ? PackageDelegate.Wide
                                    : (view.medium ? PackageDelegate.Medium
                                                   : PackageDelegate.Narrow)

    // Column widths in grid units.
    readonly property real checkWidth: Kirigami.Units.gridUnit * 1.75
    // The gutter holds the resize bar.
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

    // Repository version only when it moves.
    readonly property bool showAvailable: view.packages !== null
                                          && (view.packages.filter === "updates"
                                              || view.packages.filter === "all")

    // Fixed columns, in drawing order.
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

    // What one row takes.
    function rowWidth(columns) {
        let width = Kirigami.Units.mediumSpacing * 2 + view.checkWidth
        for (let i = 0; i < columns.length; ++i) {
            width += columns[i].width
        }
        return width + view.gutter * columns.length
    }

    // The description takes the slack.
    readonly property real descriptionWidth: {
        if (!view.wideRow) {
            return 0
        }
        // Two spacings of slack for rounding.
        const room = view.tableWidth - view.rowWidth(view.sizedColumns("description"))
                     - view.gutter - Kirigami.Units.smallSpacing * 2
        return Math.max(Kirigami.Units.gridUnit * 6, room)
    }

    // No description: the name takes it.
    readonly property real effectiveNameWidth: view.wideRow
        ? view.nameWidth
        : Math.max(Kirigami.Units.gridUnit * 8,
                   view.tableWidth - view.rowWidth(view.sizedColumns("name")) - view.gutter)

    // Room for the visible scrollbar.
    readonly property real listScrollBarSpace: listBar.visible ? listBar.width : 0

    // Pane beside the table.
    readonly property real detailsWidth: Math.max(Kirigami.Units.gridUnit * 24,
                                                  Math.min(Kirigami.Units.gridUnit * 32,
                                                           view.width * 0.36))
    readonly property bool detailsBeside: view.width - view.detailsWidth
                                          >= Kirigami.Units.gridUnit * 28
    readonly property bool detailsVisible: view.detailsBeside && view.selectedName.length > 0

    // Narrow: the strip opens the drawer.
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

    // One selection for click and keys.
    function select(item) {
        // A dying delegate drops the selection.
        if (item === null || item === undefined || item.packageName === undefined
                || item.packageName.length === 0) {
            view.clearSelection()
            return
        }
        view.selectedName = item.packageName
        view.selectedPkgver = item.packagePkgver
    }

    // Drops the selection with the row.
    function clearSelection() {
        view.selectedName = ""
        view.selectedPkgver = ""
    }

    // A new list drops the selection.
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

    // One place clamps a dragged column.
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
            // The description is derived, not assigned.
            const room = startLeft + (startRight - minRight)
            setColumnWidth(left, Math.min(startLeft + dx, room), minLeft, maxLeft)
            return
        }
        let leftWidth = Math.min(Math.max(startLeft + dx, minLeft), maxLeft)
        if (right.length === 0) {
            // The last column can only widen.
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

    // Columns, left to right.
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

    // The column a key names.
    function columnInfo(key) {
        const columns = view.visibleColumns()
        for (let i = 0; i < columns.length; ++i) {
            if (columns[i].key === key) {
                return columns[i]
            }
        }
        return null
    }

    // The neighbour column, or null.
    function nextColumnInfo(key) {
        const columns = view.visibleColumns()
        for (let i = 0; i < columns.length; ++i) {
            if (columns[i].key === key) {
                return i + 1 < columns.length ? columns[i + 1] : null
            }
        }
        return null
    }

    // A column's right edge.
    function columnEdge(key) {
        const gap = view.gutter
        const columns = view.visibleColumns()
        let start = Kirigami.Units.mediumSpacing + view.checkWidth + gap
        for (let i = 0; i < columns.length; ++i) {
            if (columns[i].key === key) {
                // The bar sits right.
                return start + columns[i].width + gap / 2
            }
            start += columns[i].width + gap
        }
        return 0
    }

    // The resize bar.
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
        // Or the Flickable takes the drag.
        preventStealing: true
        cursorShape: Qt.SplitHCursor

        // A separator, not an accent.
        Kirigami.Separator {
            anchors.centerIn: parent
            width: Kirigami.Units.smallSpacing / 2
            height: parent.height * 0.8
            visible: !grip.containsMouse && !grip.pressed
        }

        // The accent appears under the pointer.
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

    // `Available` focuses the search field.
    function focusSearch() {
        view.searchFieldRequested()
    }

    // The window owns the field.
    signal searchFieldRequested()
    // A hold is a privileged job.
    signal holdStarted(var started)
    // The sync is a privileged job.
    signal syncStarted(var started)

    // Enter applies the pattern at once.
    function submitSearch() {
        searchDebounce.stop()
        if (view.packages !== null) {
            view.packages.search = view.searchText
        }
    }

    // A filter change drops the search.
    function removeSelectedFromQueue() {
        // A job owns the queue meanwhile.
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

    // `installedVersion` is what the system has.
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

    // Sentence for a failed save.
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

    // Footer counts what the list shows.
    function footerText() {
        if (view.packages === null) {
            return ""
        }
        // The queue reads the store's list.
        if (view.queueMode) {
            return i18ndp("kxbps", "%1 queued package", "%1 queued packages",
                          view.installedBackend.queueModel.count)
        }
        const count = view.packages.count
        // A fresh listing is not counted.
        if (view.catalogBackend.listSearchChecking && view.packages.search.length === 0) {
            return i18nd("kxbps", "Synchronising repository indexes…")
        }
        // A pending read shows old rows.
        if (view.packages.searchLoading) {
            return view.packages.search.length > 0
                    ? i18nd("kxbps", "Searching the repositories…")
                    : i18nd("kxbps", "Reading the package list…")
        }
        // A pattern counts the repository answer.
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

        // The list holds no transport.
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
                // Hits arrive without the envelope.
                view.installedBackend.applySearchResults(JSON.stringify(answer.hits),
                                                         answer.errorKey,
                                                         answer.errorArgs)
            }
        }

        // A broken store keeps the session.
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: installedBackend.error.length > 0
            color: Kirigami.Theme.neutralTextColor
            text: view.storeErrorText(installedBackend.error, installedBackend.errorArgs)
            wrapMode: Text.WordWrap
        }

        // Search failure here; verdict in log.
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: view.packages.searchError.length > 0
            text: view.searchText.length > 0
                  ? i18nd("kxbps", "The search failed. See the log.")
                  : i18nd("kxbps", "The package list could not be read. See the log.")
            color: Kirigami.Theme.negativeTextColor
            wrapMode: Text.WordWrap
        }

        // The queue: one change per row.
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
                    // A queued install can be absent.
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

        // One box, full-height bars.
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            visible: !view.queueMode

            ColumnLayout {
                anchors.fill: parent
                spacing: 0

                // The header is a fixed sibling.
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
                        // Must match the delegate's insets.
                        anchors.leftMargin: Kirigami.Units.mediumSpacing
                        anchors.rightMargin: Kirigami.Units.mediumSpacing
                        spacing: view.gutter

                        // The header needs the checkbox width.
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
                            // A word needs a small inset.
                            rightPadding: Kirigami.Units.smallSpacing

                            // The model sorts every candidate.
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

                // One grid for header and list.
                ListView {
                    id: list
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumHeight: 0
                    clip: true
                    model: view.packages
                    currentIndex: -1
                    // Arrow keys move the selection.
                    onCurrentItemChanged: view.select(currentItem)
                    Keys.onDeletePressed: view.removeSelectedFromQueue()
                    // A reset drops the current row.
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

                    // The empty state stays centred.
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

            // One bar per column edge.
            Item {
                id: gripLayer
                anchors.top: parent.top
                anchors.left: parent.left
                width: view.tableWidth
                height: view.headerHeight
                z: 10

                Repeater {
                    // A fixed list, so bars persist.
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

        // Footer: what the list shows.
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
            color: Kirigami.Theme.disabledTextColor
            elide: Text.ElideRight
        }

        // The check runs on this page.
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
                    // The sync writes the index.
                    view.syncStarted(view.installedBackend.syncIndexes())
                }
            }
        }

        // Narrow: facts open from a strip.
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
                }

                QQC2.Label {
                    text: i18nd("kxbps", "Show")
                    color: Kirigami.Theme.disabledTextColor
                }
            }
        }
        }

        // The pane's hairline is a Separator.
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

    // Narrow: same facts, as a drawer.
    Kirigami.OverlayDrawer {
        id: detailsDrawer
        // The drawer belongs to the window.
        parent: view.Window.window ? view.Window.window.overlay : null
        edge: Qt.RightEdge
        modal: true
        // No edge handle for the drawer.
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

    // Typing narrows; Enter applies at once.
    Timer {
        id: searchDebounce
        interval: 200
        onTriggered: view.packages.search = view.searchText
    }
}
