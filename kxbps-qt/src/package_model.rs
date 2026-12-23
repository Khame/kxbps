// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only model over xbps installed records.

use std::collections::{HashMap, HashSet};
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt::casting::Upcast;
use cxx_qt_lib::{QByteArray, QObjectMutPtr, QString, QStringList, QVariant};
use kxbps_core::{
    Inst, InstalledMap, InstalledPackage, QueueAction, QueueItem, UpdateEntry, byte_decimals,
    format_bytes,
};
use qobject::QHash_i32_QByteArray;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;

        include!("cxx-qt-lib/core/qhash/qhash_i32_QByteArray.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;

        include!("cxx-qt-lib/qobjectmutptr.h");
        type QObjectMutPtr = cxx_qt_lib::QObjectMutPtr;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;

        // Model base class from `model_shim.h`.
        include!("model_shim.h");
        type QAbstractItemModel;

        // Protected `QAbstractItemModel` members, forwarded by the shim.
        #[cxx_name = "kxbps_model_begin_reset"]
        fn model_begin_reset(model: Pin<&mut QAbstractItemModel>);

        #[cxx_name = "kxbps_model_end_reset"]
        fn model_end_reset(model: Pin<&mut QAbstractItemModel>);

        #[cxx_name = "kxbps_model_create_index"]
        fn model_create_index(model: &QAbstractItemModel, row: i32, column: i32) -> QModelIndex;

        // `dataChanged` is a signal; C++ emits it.
        #[cxx_name = "kxbps_model_data_changed"]
        fn model_data_changed(model: Pin<&mut QAbstractItemModel>, first: i32, last: i32);
    }

    // `auto_cxx_name` gives camelCase Qt names
    // to properties and overridden methods in QML.
    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractItemModel]
        #[qml_element]
        #[qml_uncreatable]
        #[qproperty(QString, filter, READ, WRITE = set_filter, NOTIFY)]
        #[qproperty(QString, search, READ, WRITE = set_search, NOTIFY)]
        // `name` (default) or `size`; `compute_rows` sorts
        // every candidate first. `sortDescending` sets direction.
        #[qproperty(QString, sort, READ, WRITE = set_sort, NOTIFY)]
        #[qproperty(bool, sort_descending, READ, WRITE = set_sort_descending, NOTIFY)]
        #[qproperty(i32, count, READ, NOTIFY)]
        // Shows the ranked repository answer while
        // the search field is non-empty.
        #[qproperty(bool, searching, READ, NOTIFY)]
        // Whether a repository read is in flight;
        // Available shows this, not a row count.
        #[qproperty(bool, search_loading, READ, NOTIFY)]
        // The newest search failure: an i18n key
        // and its arguments. Emty means success.
        // An unknown key renders nothing.
        #[qproperty(QString, search_error, READ, NOTIFY)]
        #[qproperty(QStringList, search_error_args, READ, NOTIFY)]
        type PackageModel = super::PackageModelRust;

        #[qinvokable]
        #[cxx_override]
        fn row_count(self: &PackageModel, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn column_count(self: &PackageModel, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &PackageModel, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        fn role_names(self: &PackageModel) -> QHash_i32_QByteArray;

        #[qinvokable]
        #[cxx_override]
        fn index(self: &PackageModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[qinvokable]
        #[cxx_override]
        fn parent(self: &PackageModel, index: &QModelIndex) -> QModelIndex;

        fn set_filter(self: Pin<&mut PackageModel>, value: QString);
        fn set_search(self: Pin<&mut PackageModel>, value: QString);
        fn set_sort(self: Pin<&mut PackageModel>, value: QString);
        fn set_sort_descending(self: Pin<&mut PackageModel>, value: bool);

        /// A search asked repository hits of `pattern`;
        /// an empty pattern means the whole listing.
        #[qsignal]
        fn search_requested(self: Pin<&mut PackageModel>, pattern: QString);

        /// Applies the repository answer: hits as JSON,
        /// plus the failure key and arguments.
        /// QML cannot invoke this.
        fn set_search_results(
            self: Pin<&mut PackageModel>,
            hits_json: &QString,
            error_key: &QString,
            error_args: &QStringList,
        );

        // Pushes a whole `Snapshot` plus the queue;
        // the backend calls it through the shim.
        fn set_snapshot(
            self: Pin<&mut PackageModel>,
            snapshot_json: &QString,
            queue_json: &QString,
        );

        // Pushes the installed map and queue after
        // a store change; updates and orphans stay.
        fn set_state(self: Pin<&mut PackageModel>, installed_json: &QString, queue_json: &QString);
    }

    // `InstalledBackend` owns the model, hands it out
    // as a `QObject*`; QML cannot create it.
    impl cxx_qt::Constructor<(QObjectMutPtr,), BaseArguments = (QObjectMutPtr,), NewArguments = ()>
        for PackageModel
    {
    }
}

#[path = "package_model/view.rs"]
mod view;
pub(crate) use view::{InstalledState, accepts_search_answer, listing_read_on_filter};
pub use view::{ROLES, RowView, field_value, role, role_value};
use view::{is_plain_pattern, local_search, search_hit_visible};

#[path = "package_model/rows.rs"]
mod rows;

/// A visible row for comparing two pushes:
/// name plus two columns a mutation moves.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleRow {
    pub name: String,
    pub queued: Option<QueueAction>,
    pub update_to: Option<String>,
}

/// Rust side of [`qobject::PackageModel`].
pub struct PackageModelRust {
    /// Recods `xbps-query -l` answered, sorted by name;
    /// empty until the worker reads the system.
    snapshot: Vec<InstalledPackage>,
    /// Installed set derived from `snapshot`, as stored.
    installed: InstalledMap,
    /// Pending updates xbps reported, held ones too.
    updates: Vec<UpdateEntry>,
    /// The names `xbps-query -O` reporteed.
    orphans: Vec<String>,
    /// Indices into `snapshot`, in display order.
    rows: Vec<u32>,
    /// Lowercase name per record, indexed like `snapshot`;
    /// search reads these on every keystroke.
    name_lower: Vec<String>,
    /// Lowercase description per record, same indexing.
    description_lower: Vec<String>,
    queue: HashMap<String, QueueAction>,
    /// Updates, held names, orphans from the snapshot.
    state: InstalledState,
    held_names: HashSet<String>,
    /// name -> bytes from the installed-size take.
    installed_sizes: HashMap<String, u64>,
    /// name -> bytes from the unpacked-size take.
    repo_installed_sizes: HashMap<String, u64>,
    /// name -> bytes from the archive-size take.
    repo_download_sizes: HashMap<String, u64>,
    /// name -> exact update sizes from `-un`.
    update_sizes: HashMap<String, (u64, u64)>,
    filter: QString,
    search: QString,
    sort: QString,
    sort_descending: bool,
    count: i32,
    /// Whether the list shows a repsoitory answer;
    /// a field because `#[qproperty]` reads it directly.
    searching: bool,
    /// Whether a repository read is in flight;
    /// the headr shows this instead of counting.
    search_loading: bool,
    /// Newest search failure: a key and arguments;
    /// both empty on success.
    search_error: QString,
    search_error_args: QStringList,
    /// Repository answer on screen while the search
    /// has a pattern; `None` means filter rows.
    active_search: Option<ActiveSearch>,
    /// Last empty-pattern listng, kept for typed patterns.
    /// Only an empty answer replaces it.
    listing: Option<Vec<SearchRow>>,
}

/// Ranked repository answer on screen.
struct ActiveSearch {
    /// Trimmed pattern the rows were read for.
    pattern: String,
    /// Hits in `read_list_search` order: ranked, exact
    /// name first.
    hits: Vec<SearchRow>,
    /// Failure the read reported; a failed search
    /// keeps its pattern. Args live in `searchErrorArgs`.
    error_key: String,
}

/// One repository hit as a row.
#[derive(Clone)]
struct SearchRow {
    name: String,
    version: String,
    pkgver: String,
    description: String,
    /// Installed record the hit's tag implies: `Some`
    /// when xbps printed `[*]`; the store lags.
    tagged: Option<Inst>,
}

impl SearchRow {
    fn of(hit: &kxbps_core::SearchHit) -> Self {
        Self {
            name: hit.name.clone(),
            version: hit.version.clone(),
            pkgver: hit.pkgver.clone(),
            description: hit.description.clone(),
            tagged: hit.installed.then(|| Inst {
                version: hit.version.clone(),
                state: kxbps_core::InstallState::Installed,
                explicit: false,
                held: false,
                at: 0,
            }),
        }
    }

    /// The `RowView` for this hit, read live.
    fn view<'a>(&'a self, model: &'a PackageModelRust) -> RowView<'a> {
        let installed = model.installed.get(&self.name).or(self.tagged.as_ref());
        RowView {
            name: &self.name,
            version: &self.version,
            installed,
            queued: model.queue.get(&self.name).copied(),
            update_to: model.state.update_to(&self.name),
            description: Some(&self.description),
            // `-Rs` names no size; the row borrows
            // the repository unpacked size, as installed rows.
            size: model.repo_installed_sizes.get(&self.name).copied(),
            update_size: None,
            download: model.repo_download_sizes.get(&self.name).copied(),
        }
    }
}

impl Default for PackageModelRust {
    fn default() -> Self {
        Self {
            snapshot: Vec::new(),
            installed: InstalledMap::new(),
            updates: Vec::new(),
            orphans: Vec::new(),
            rows: Vec::new(),
            name_lower: Vec::new(),
            description_lower: Vec::new(),
            queue: HashMap::new(),
            state: InstalledState::new(&[], &[]),
            held_names: HashSet::new(),
            installed_sizes: HashMap::new(),
            repo_installed_sizes: HashMap::new(),
            repo_download_sizes: HashMap::new(),
            update_sizes: HashMap::new(),
            // The window opens on the installed list.
            filter: QString::from("installed"),
            search: QString::from(""),
            sort: QString::from("name"),
            sort_descending: false,
            count: 0,
            searching: false,
            search_loading: false,
            search_error: QString::from(""),
            search_error_args: QStringList::default(),
            active_search: None,
            listing: None,
        }
    }
}

/// A visible row before a change: enough
/// to tell whether the row's data moved.
#[derive(PartialEq, Eq)]
struct RowFingerprint {
    name: String,
    installed: Option<Inst>,
    queued: Option<QueueAction>,
    update_to: Option<String>,
}

impl cxx_qt::Constructor<(QObjectMutPtr,)> for qobject::PackageModel {
    type BaseArguments = (QObjectMutPtr,);
    type NewArguments = ();
    type InitializeArguments = ();

    fn route_arguments(
        arguments: (QObjectMutPtr,),
    ) -> (
        Self::NewArguments,
        Self::BaseArguments,
        Self::InitializeArguments,
    ) {
        ((), arguments, ())
    }

    fn new(_: Self::NewArguments) -> PackageModelRust {
        PackageModelRust::default()
    }
}

impl qobject::PackageModel {
    fn row_count(&self, parent: &cxx_qt_lib::QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { self.count }
    }

    fn column_count(&self, parent: &cxx_qt_lib::QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { 1 }
    }

    fn data(&self, index: &cxx_qt_lib::QModelIndex, role: i32) -> cxx_qt_lib::QVariant {
        // During a search rows are ranked hits,
        // read live; a toggle moves the pill.
        if let Some(search) = &self.active_search {
            let Some(hit) = usize::try_from(index.row())
                .ok()
                .and_then(|row| search.hits.get(row))
            else {
                return cxx_qt_lib::QVariant::default();
            };
            // `pkgver` is no snapshot row role, but
            // details reads it from every row.
            if role == role::PKGVER {
                return QVariant::from(&QString::from(hit.pkgver.as_str()));
            }
            return role_value(role, &hit.view(self));
        }
        let Some(row) = self.row_at(index.row()) else {
            return cxx_qt_lib::QVariant::default();
        };
        role_value(role, &self.row_view(row))
    }

    fn role_names(&self) -> QHash_i32_QByteArray {
        // `pkgver` joins the roles; search rows read
        // `model.pkgver`; snapshhot rows get invalid.
        ROLES
            .iter()
            .copied()
            .chain(std::iter::once((role::PKGVER, "pkgver")))
            .map(|(id, name)| (id, QByteArray::from(name)))
            .collect()
    }

    fn index(
        &self,
        row: i32,
        column: i32,
        parent: &cxx_qt_lib::QModelIndex,
    ) -> cxx_qt_lib::QModelIndex {
        if parent.is_valid() || column != 0 || row < 0 || row >= self.count {
            return cxx_qt_lib::QModelIndex::default();
        }
        let base = <qobject::PackageModel as Upcast<qobject::QAbstractItemModel>>::upcast(self);
        qobject::model_create_index(base, row, column)
    }

    fn parent(&self, _index: &cxx_qt_lib::QModelIndex) -> cxx_qt_lib::QModelIndex {
        cxx_qt_lib::QModelIndex::default()
    }

    fn set_filter(mut self: Pin<&mut Self>, value: cxx_qt_lib::QString) {
        if self.filter == value {
            return;
        }
        // A chip narrows the installed set; search
        // asks differently, so a chip drops it.
        let had_search = self.active_search.is_some();
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.clear_search_rows();
            data.searching = false;
            data.search_loading = false;
            data.search_error = QString::from("");
            data.search_error_args = QStringList::default();
        }
        self.as_mut().search_loading_changed();
        apply_change(self.as_mut(), |model| model.filter = value);
        // Filter rows differ from search hits, so
        // the view rebuilds: `apply_change` resets its rows.
        if had_search {
            qobject::model_begin_reset(base(self.as_mut()));
            qobject::model_end_reset(base(self.as_mut()));
        }
        self.as_mut().filter_changed();
        if had_search {
            self.as_mut().count_changed();
            self.as_mut().searching_changed();
            self.as_mut().search_error_changed();
            self.as_mut().search_error_args_changed();
        }
        // Available lists the repository; an empty search
        // box asks for every hit.
        if let Some(pattern) =
            listing_read_on_filter(&self.filter.to_string(), &self.search.to_string())
        {
            self.as_mut().mark_search_loading();
            self.as_mut().search_requested(QString::from(pattern));
        }
    }

    fn set_search(mut self: Pin<&mut Self>, value: cxx_qt_lib::QString) {
        if self.search == value {
            return;
        }
        let pattern = value.to_string().trim().to_owned();
        // Epty field restores filter rows, no read.
        if pattern.is_empty() {
            let had_search = self.active_search.is_some();
            {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                data.search = value;
                data.clear_search_rows();
                data.searching = false;
                data.search_error = QString::from("");
                data.search_error_args = QStringList::default();
            }
            if had_search {
                qobject::model_begin_reset(base(self.as_mut()));
                qobject::model_end_reset(base(self.as_mut()));
                self.as_mut().count_changed();
                self.as_mut().searching_changed();
                self.as_mut().search_error_changed();
                self.as_mut().search_error_args_changed();
            }
            self.as_mut().search_changed();
            if let Some(read) = listing_read_on_filter(&self.filter.to_string(), &pattern) {
                self.as_mut().mark_search_loading();
                self.as_mut().search_requested(QString::from(read));
            }
            return;
        }
        // An answer on screen is not re-read:
        // padding and case do not ask anew.
        let answered = self.active_search.as_ref().is_some_and(|search| {
            search.pattern.eq_ignore_ascii_case(&pattern) && search.error_key.is_empty()
        });
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.search = value;
        }
        self.as_mut().search_changed();
        if !answered {
            // Start-up listing is the whole repository: plain
            // words answer locally; regex triggers a read.
            if self.as_mut().show_local_search(&pattern) {
                return;
            }
            self.as_mut().mark_search_loading();
            self.as_mut()
                .search_requested(QString::from(pattern.as_str()));
        }
    }

    /// Answers `pattern` from the listing in memory.
    fn show_local_search(mut self: Pin<&mut Self>, pattern: &str) -> bool {
        let applied = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.apply_local_search(pattern)
        };
        if !applied {
            return false;
        }
        qobject::model_begin_reset(base(self.as_mut()));
        qobject::model_end_reset(base(self.as_mut()));
        self.as_mut().count_changed();
        self.as_mut().searching_changed();
        self.as_mut().search_loading_changed();
        self.as_mut().search_error_changed();
        self.as_mut().search_error_args_changed();
        true
    }

    fn set_search_results(
        mut self: Pin<&mut Self>,
        hits_json: &cxx_qt_lib::QString,
        error_key: &cxx_qt_lib::QString,
        error_args: &cxx_qt_lib::QStringList,
    ) {
        // An answer for a page already left:
        // clear loading, or the page waits forever.
        if !accepts_search_answer(&self.filter.to_string(), &self.search.to_string()) {
            self.as_mut().mark_search_settled();
            return;
        }
        let hits: Vec<kxbps_core::SearchHit> =
            serde_json::from_str(&hits_json.to_string()).unwrap_or_default();
        let key = error_key.to_string();
        let args: Vec<String> = error_args.iter().map(QString::to_string).collect();
        let hits: Vec<SearchRow> = hits.iter().map(SearchRow::of).collect();
        let hits: Vec<SearchRow> = if key.is_empty() {
            hits.into_iter()
                .filter(|hit| self.hit_visible(hit))
                .collect()
        } else {
            hits
        };
        let listing = self.search.to_string().trim().is_empty() && key.is_empty();
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            if listing {
                data.listing = Some(hits.clone());
            }
            data.active_search = Some(ActiveSearch {
                pattern: data.search.to_string().trim().to_owned(),
                hits,
                error_key: key.clone(),
            });
            data.count = data.visible_count();
            data.searching = true;
            data.search_loading = false;
            data.search_error = QString::from(key.as_str());
            data.search_error_args = args
                .iter()
                .map(|arg| QString::from(arg.as_str()))
                .collect::<QStringList>();
        }
        // New rows are a different set; reset
        // makes the view rebild its delegates.
        qobject::model_begin_reset(base(self.as_mut()));
        qobject::model_end_reset(base(self.as_mut()));
        self.as_mut().count_changed();
        self.as_mut().searching_changed();
        self.as_mut().search_loading_changed();
        self.as_mut().search_error_changed();
        self.as_mut().search_error_args_changed();
    }

    /// Marks a repository read as in flight;
    /// the header shows this, not row counts.
    fn mark_search_loading(mut self: Pin<&mut Self>) {
        if self.search_loading {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.search_loading = true;
        }
        self.as_mut().search_loading_changed();
    }

    fn mark_search_settled(mut self: Pin<&mut Self>) {
        if !self.search_loading {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.search_loading = false;
        }
        self.as_mut().search_loading_changed();
    }

    fn set_sort(mut self: Pin<&mut Self>, value: cxx_qt_lib::QString) {
        // Two known keys only; an unnown word
        // is name order, the header's fallback.
        let value = match value.to_string().as_str() {
            "size" => cxx_qt_lib::QString::from("size"),
            _ => cxx_qt_lib::QString::from("name"),
        };
        if self.sort == value {
            return;
        }
        apply_change(self.as_mut(), |model| model.sort = value.clone());
        self.as_mut().sort_changed();
    }

    fn set_sort_descending(mut self: Pin<&mut Self>, value: bool) {
        if self.sort_descending == value {
            return;
        }
        apply_change(self.as_mut(), |model| model.sort_descending = value);
        self.as_mut().sort_descending_changed();
    }

    /// Replaces all sttae from the backend snapshot.
    fn set_snapshot(
        mut self: Pin<&mut Self>,
        snapshot_json: &cxx_qt_lib::QString,
        queue_json: &cxx_qt_lib::QString,
    ) {
        let snapshot: crate::xbps_snapshot::Snapshot =
            serde_json::from_str(&snapshot_json.to_string()).unwrap_or_default();
        let installed = kxbps_core::installed_map(
            &snapshot.installed,
            &snapshot.explicit,
            &snapshot.held,
            &|_| 0,
        );
        let queue: Vec<QueueItem> =
            serde_json::from_str(&queue_json.to_string()).unwrap_or_default();
        let (rows_changed, rows, affected) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.set_sizes(
                sizes_of(&snapshot.installed_sizes),
                sizes_of(&snapshot.repo_installed_sizes),
                sizes_of(&snapshot.repo_download_sizes),
            );
            data.snapshot(
                snapshot.installed,
                installed,
                queue,
                snapshot.updates,
                snapshot.orphans,
            )
        };
        commit(self.as_mut(), rows_changed, rows, affected);
    }

    /// Replaces installed and queue state after mutations.
    fn set_state(
        mut self: Pin<&mut Self>,
        installed_json: &cxx_qt_lib::QString,
        queue_json: &cxx_qt_lib::QString,
    ) {
        let installed: InstalledMap =
            serde_json::from_str(&installed_json.to_string()).unwrap_or_default();
        let queue: Vec<QueueItem> =
            serde_json::from_str(&queue_json.to_string()).unwrap_or_default();
        let (rows_changed, rows, affected) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store_state(installed, queue)
        };
        commit(self.as_mut(), rows_changed, rows, affected);
    }
}

/// Commits a snapshot change and notifies QML.
fn commit(
    mut model: Pin<&mut qobject::PackageModel>,
    rows_changed: bool,
    rows: Vec<u32>,
    affected: Vec<i32>,
) {
    if rows_changed {
        qobject::model_begin_reset(base(model.as_mut()));
        {
            let data = Pin::get_mut(model.as_mut().rust_mut());
            data.assign_rows(rows);
        }
        qobject::model_end_reset(base(model.as_mut()));
        model.as_mut().count_changed();
        return;
    }
    for (first, last) in ranges(&affected) {
        qobject::model_data_changed(base(model.as_mut()), first, last);
    }
}

fn ranges(rows: &[i32]) -> Vec<(i32, i32)> {
    let mut ranges: Vec<(i32, i32)> = Vec::new();
    for &row in rows {
        match ranges.last_mut() {
            Some((_, last)) if *last + 1 == row => *last = row,
            _ => ranges.push((row, row)),
        }
    }
    ranges
}

/// Applies a change; resets on row movement.
fn apply_change(
    mut model: Pin<&mut qobject::PackageModel>,
    mutate: impl FnOnce(&mut PackageModelRust),
) {
    let rows = {
        let data = Pin::get_mut(model.as_mut().rust_mut());
        mutate(data);
        data.compute_rows()
    };
    let unchanged = {
        let data = Pin::get_mut(model.as_mut().rust_mut());
        data.rows == rows
    };
    // zmiana bez ruchu wierszy
    if unchanged {
        return;
    }

    qobject::model_begin_reset(base(model.as_mut()));
    {
        let data = Pin::get_mut(model.as_mut().rust_mut());
        data.assign_rows(rows);
    }
    qobject::model_end_reset(base(model.as_mut()));
    model.count_changed();
}

fn base(model: Pin<&mut qobject::PackageModel>) -> Pin<&mut qobject::QAbstractItemModel> {
    <qobject::PackageModel as Upcast<qobject::QAbstractItemModel>>::upcast_pin(model)
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

fn boolean(value: bool) -> QVariant {
    QVariant::from(&value)
}

/// Humanised size, empty when none was read;
/// a size-less row must not rendder zero.
fn size_text(bytes: Option<u64>) -> QVariant {
    match bytes {
        // Zero bytes is real for transitional packages;
        // it must not render as `0 B`.
        Some(0) => text(""),
        Some(bytes) => text(&format_size(bytes)),
        // Unknown means an invalid variant, not zero.
        None => QVariant::default(),
    }
}

/// Raw bytes for sorting; unknown is invalid.
fn size_bytes(bytes: Option<u64>) -> QVariant {
    match bytes {
        Some(bytes) => QVariant::from(&bytes),
        None => QVariant::default(),
    }
}

/// `4.0 MiB`, core thresholds and app decimals.
pub(crate) fn format_size(bytes: u64) -> String {
    let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
    let (value, unit) = format_bytes(bytes);
    format!(
        "{:.*} {}",
        usize::from(byte_decimals(bytes)),
        value,
        unit.symbol()
    )
}

/// Queue action wire key, the store's spelling.
pub(crate) fn queue_key(action: QueueAction) -> &'static str {
    match action {
        QueueAction::Install => "install",
        QueueAction::Remove => "remove",
        QueueAction::Update => "update",
        QueueAction::Reinstall => "reinstall",
    }
}

/// Sizes as a name -> bytes map;
/// names (broken answers) keep their first entry.
pub(crate) fn sizes_of(entries: &[kxbps_core::SizeEntry]) -> HashMap<String, u64> {
    let mut sizes: HashMap<String, u64> = HashMap::with_capacity(entries.len());
    for entry in entries {
        sizes.entry(entry.name.clone()).or_insert(entry.bytes);
    }
    sizes
}

fn update_sizes_of(updates: &[UpdateEntry]) -> HashMap<String, (u64, u64)> {
    updates
        .iter()
        .map(|update| {
            (
                update.name.clone(),
                (update.installed_size, update.download_size),
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "package_model/tests.rs"]
mod tests;
