// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! `PackageModel` bridge methods.

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt::casting::Upcast;
use cxx_qt_lib::{QByteArray, QString, QStringList, QVariant};
use kxbps_core::{InstalledMap, QueueItem};

use super::qobject::{self, QHash_i32_QByteArray};
use super::{
    ActiveSearch, ROLES, SearchRow, accepts_search_answer, apply_change, base, commit,
    listing_read_on_filter, role, role_value, sizes_of,
};

impl qobject::PackageModel {
    pub(super) fn row_count(&self, parent: &cxx_qt_lib::QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { self.count }
    }

    pub(super) fn column_count(&self, parent: &cxx_qt_lib::QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { 1 }
    }

    pub(super) fn data(&self, index: &cxx_qt_lib::QModelIndex, role: i32) -> cxx_qt_lib::QVariant {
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

    pub(super) fn role_names(&self) -> QHash_i32_QByteArray {
        // `pkgver` joins the roles; search rows read
        // `model.pkgver`; snapshhot rows get invalid.
        ROLES
            .iter()
            .copied()
            .chain(std::iter::once((role::PKGVER, "pkgver")))
            .map(|(id, name)| (id, QByteArray::from(name)))
            .collect()
    }

    pub(super) fn index(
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

    pub(super) fn parent(&self, _index: &cxx_qt_lib::QModelIndex) -> cxx_qt_lib::QModelIndex {
        cxx_qt_lib::QModelIndex::default()
    }

    pub(super) fn set_filter(mut self: Pin<&mut Self>, value: cxx_qt_lib::QString) {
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

    pub(super) fn set_search(mut self: Pin<&mut Self>, value: cxx_qt_lib::QString) {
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
    pub(super) fn show_local_search(mut self: Pin<&mut Self>, pattern: &str) -> bool {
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

    pub(super) fn set_search_results(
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
    pub(super) fn mark_search_loading(mut self: Pin<&mut Self>) {
        if self.search_loading {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.search_loading = true;
        }
        self.as_mut().search_loading_changed();
    }

    pub(super) fn mark_search_settled(mut self: Pin<&mut Self>) {
        if !self.search_loading {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.search_loading = false;
        }
        self.as_mut().search_loading_changed();
    }

    pub(super) fn set_sort(mut self: Pin<&mut Self>, value: cxx_qt_lib::QString) {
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

    pub(super) fn set_sort_descending(mut self: Pin<&mut Self>, value: bool) {
        if self.sort_descending == value {
            return;
        }
        apply_change(self.as_mut(), |model| model.sort_descending = value);
        self.as_mut().sort_descending_changed();
    }

    /// Replaces all sttae from the backend snapshot.
    pub(super) fn set_snapshot(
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
    pub(super) fn set_state(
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
