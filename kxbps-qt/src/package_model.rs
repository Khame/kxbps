// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only model over xbps installed records.

use std::collections::{HashMap, HashSet};

#[cfg(test)]
use cxx_qt_lib::QVariant;
use cxx_qt_lib::{QObjectMutPtr, QString, QStringList};
#[cfg(test)]
use kxbps_core::QueueItem;
use kxbps_core::{Inst, InstalledMap, InstalledPackage, QueueAction, UpdateEntry};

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

#[path = "package_model/qobject.rs"]
mod qobject_impl;

#[path = "package_model/commit.rs"]
mod commit;
#[cfg(test)]
use commit::ranges;
use commit::{
    apply_change, base, boolean, commit, size_bytes, size_text, sizes_of, text, update_sizes_of,
};
pub(crate) use commit::{format_size, queue_key};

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

#[cfg(test)]
#[path = "package_model/tests.rs"]
mod tests;
