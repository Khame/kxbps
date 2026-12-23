// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! `PackageModelRust` state and row computation.

use std::collections::{HashMap, HashSet};

use cxx_qt_lib::{QString, QStringList};
use kxbps_core::{InstalledMap, InstalledPackage, QueueItem, UpdateEntry};

use super::{
    ActiveSearch, InstalledState, PackageModelRust, RowFingerprint, RowView, SearchRow,
    is_plain_pattern, local_search, search_hit_visible, update_sizes_of,
};
#[cfg(test)]
use super::{VisibleRow, accepts_search_answer, listing_read_on_filter, queue_key};

impl PackageModelRust {
    /// Replaces installed set, updates, orphans and queue.
    pub(crate) fn snapshot(
        &mut self,
        records: Vec<InstalledPackage>,
        installed: InstalledMap,
        queue: Vec<QueueItem>,
        updates: Vec<UpdateEntry>,
        orphans: Vec<String>,
    ) -> (bool, Vec<u32>, Vec<i32>) {
        // Caller records win when present; otherwise
        // the map becomes records, descriptions kept.
        self.snapshot = if records.is_empty() {
            self.records_from_map(&installed)
        } else {
            records
        };
        self.snapshot
            .sort_by(|left, right| left.name.cmp(&right.name));
        self.update_sizes = update_sizes_of(&updates);
        self.updates = updates;
        self.orphans = orphans;
        self.install(installed, queue)
    }

    /// Turns an installed map into list records.
    fn records_from_map(&self, installed: &InstalledMap) -> Vec<InstalledPackage> {
        installed
            .iter()
            .map(|(name, inst)| InstalledPackage {
                name: name.clone(),
                version: inst.version.clone(),
                pkgver: format!("{name}-{}", inst.version),
                state: kxbps_core::InstallState::Installed,
                description: self
                    .snapshot
                    .iter()
                    .find(|record| &record.name == name)
                    .map_or_else(String::new, |record| record.description.clone()),
            })
            .collect()
    }

    /// Applies a store change to current records.
    pub(crate) fn store_state(
        &mut self,
        installed: InstalledMap,
        queue: Vec<QueueItem>,
    ) -> (bool, Vec<u32>, Vec<i32>) {
        self.snapshot = self.records_from_map(&installed);
        self.snapshot
            .sort_by(|left, right| left.name.cmp(&right.name));
        self.install(installed, queue)
    }

    fn install(
        &mut self,
        installed: InstalledMap,
        queue: Vec<QueueItem>,
    ) -> (bool, Vec<u32>, Vec<i32>) {
        // Records may change, so old row indices
        // can be stale: fingerprint visible names.
        let before: Vec<RowFingerprint> = self
            .rows
            .iter()
            .filter(|row| self.snapshot.get(**row as usize).is_some())
            .map(|row| self.fingerprint(row))
            .collect();

        self.installed = installed;
        self.queue = queue
            .into_iter()
            .map(|item| (item.name, item.action))
            .collect();
        self.refresh_derived();
        self.cache_lowercases();

        let rows = self.compute_rows();
        if rows != self.rows {
            return (true, rows, Vec::new());
        }
        let affected = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                let after = self.fingerprint(candidate);
                !before.contains(&after)
            })
            .map(|(row, _)| i32::try_from(row).unwrap_or(i32::MAX))
            .collect();
        (false, rows, affected)
    }

    pub(super) fn row_at(&self, row: i32) -> Option<&u32> {
        let index = usize::try_from(row).ok()?;
        self.rows.get(index)
    }

    /// The name a row stands for.
    pub(super) fn name_of(&self, row: &u32) -> &str {
        &self.snapshot[*row as usize].name
    }

    pub(super) fn row_view<'a>(&'a self, row: &u32) -> RowView<'a> {
        let record = &self.snapshot[*row as usize];
        let name = record.name.as_str();
        let installed = self.installed.get(name);
        let version = installed
            .map(|inst| inst.version.as_str())
            .unwrap_or(record.version.as_str());
        // Size on disk: installed, or the repository
        // unpacked size. Unknown is empty, never zero.
        let size = self
            .installed_sizes
            .get(name)
            .or_else(|| self.repo_installed_sizes.get(name))
            .copied();
        // Only pending upddates have a new size,
        // exactly `-un`; archive size shows regardless.
        let (update_size, download) = match self.update_sizes.get(name) {
            Some((installed_size, download_size)) => (Some(*installed_size), Some(*download_size)),
            None => (None, self.repo_download_sizes.get(name).copied()),
        };
        RowView {
            name,
            version,
            installed,
            queued: self.queue.get(name).copied(),
            update_to: self.state.update_to(name),
            description: Some(record.description.as_str()),
            size,
            update_size,
            download,
        }
    }

    /// Recomputes state derived from the installed snapshot.
    fn refresh_derived(&mut self) {
        let held: HashSet<String> = self
            .installed
            .iter()
            .filter(|(_, inst)| inst.held)
            .map(|(name, _)| name.clone())
            .collect();
        self.state = InstalledState::new(&self.updates, &self.orphans);
        self.held_names = held;
    }

    /// Rebuilds the lowercase search cache in place.
    fn cache_lowercases(&mut self) {
        self.name_lower.clear();
        self.description_lower.clear();
        self.name_lower.reserve(self.snapshot.len());
        self.description_lower.reserve(self.snapshot.len());
        for record in &self.snapshot {
            self.name_lower.push(record.name.to_lowercase());
            self.description_lower
                .push(record.description.to_lowercase());
        }
    }

    pub(super) fn compute_rows(&self) -> Vec<u32> {
        // The name sort reliies on this: `snapshot`
        // and `store_state` sort records by name.
        debug_assert!(
            self.snapshot
                .windows(2)
                .all(|pair| pair[0].name <= pair[1].name),
            "the records must stay sorted by name"
        );
        let mut candidates: Vec<u32> = (0..self.snapshot.len() as u32).collect();
        // Kolejność należy do całego stanu; sortowanie
        // after filtering would move rows on keystrokes.
        match self.sort.to_string().as_str() {
            "size" => self.sort_by_size(&mut candidates),
            // Records arrive sorted by name, so ascending
            // needs no sort; descending just reverses.
            _ if self.sort_descending => candidates.reverse(),
            _ => {}
        }
        let filter = self.filter.to_string();
        let search = self.search.to_string().to_lowercase();
        candidates
            .into_iter()
            .filter(|row| self.matches(row, &filter, &search))
            .collect()
    }

    /// Orders candidates by displayed size, unknown last.
    fn sort_by_size(&self, candidates: &mut [u32]) {
        let descending = self.sort_descending;
        candidates.sort_by(|left, right| {
            let left_size = self.display_size_of(left);
            let right_size = self.display_size_of(right);
            // No size means unknown, not zero bytes;
            // it sorts last in both directions.
            // brak rozmiaru idzie na koniec
            match (left_size, right_size) {
                (Some(left_size), Some(right_size)) => {
                    let order = left_size.cmp(&right_size);
                    if descending { order.reverse() } else { order }
                }
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
            .then_with(|| self.name_of(left).cmp(self.name_of(right)))
        });
    }

    /// Displayed size: new version when updated,
    /// installed size otherwise.
    fn display_size_of(&self, row: &u32) -> Option<u64> {
        let name = self.name_of(row);
        match self.update_sizes.get(name) {
            Some((installed_size, _)) => Some(*installed_size),
            None => self.installed_sizes.get(name).copied(),
        }
    }

    /// Replaces the three size maps.
    pub(super) fn set_sizes(
        &mut self,
        installed_sizes: HashMap<String, u64>,
        repo_installed_sizes: HashMap<String, u64>,
        repo_download_sizes: HashMap<String, u64>,
    ) {
        self.installed_sizes = installed_sizes;
        self.repo_installed_sizes = repo_installed_sizes;
        self.repo_download_sizes = repo_download_sizes;
    }

    pub(crate) fn assign_rows(&mut self, rows: Vec<u32>) {
        self.rows = rows;
        self.count = self.visible_count();
    }

    /// Rows the view shows: ranked repository hits
    /// during a search, filter rows otherwise.
    pub(super) fn visible_count(&self) -> i32 {
        let rows = self
            .active_search
            .as_ref()
            .map_or(self.rows.len(), |search| search.hits.len());
        i32::try_from(rows).unwrap_or(i32::MAX)
    }

    /// Recomputes `rows` and `count` without a reset.
    #[cfg(test)]
    pub(super) fn rebuild(&mut self) -> bool {
        let rows = self.compute_rows();
        if rows == self.rows {
            return false;
        }
        self.assign_rows(rows);
        true
    }

    /// Sets sort key and direction, for tests
    /// that drive the model without a `Pin`.
    #[cfg(test)]
    pub(super) fn set_sort(&mut self, key: &str, descending: bool) {
        self.sort = QString::from(key);
        self.sort_descending = descending;
        self.rebuild();
    }

    /// Everything the installed/queue snapshot feeds one row.
    fn fingerprint(&self, row: &u32) -> RowFingerprint {
        let name = self.name_of(row);
        RowFingerprint {
            name: name.to_owned(),
            installed: self.installed.get(name).cloned(),
            queued: self.queue.get(name).copied(),
            update_to: self.state.update_to(name).map(str::to_string),
        }
    }

    #[cfg(test)]
    pub(crate) fn is_orphan_for_test(&self, name: &str) -> bool {
        self.state.is_orphan(name)
    }

    /// The visible row indices, for the tests.
    #[cfg(test)]
    pub(crate) fn row_indices(&self) -> Vec<u32> {
        self.rows.clone()
    }

    /// Test view of visible rows: name plus
    /// queue action, all a click can move.
    #[cfg(test)]
    pub(crate) fn visible_rows(&self) -> Vec<VisibleRow> {
        self.rows
            .iter()
            .map(|row| VisibleRow {
                name: self.name_of(row).to_owned(),
                queued: self.queue.get(self.name_of(row)).copied(),
                update_to: self.state.update_to(self.name_of(row)).map(str::to_owned),
            })
            .collect()
    }

    /// Sets the filter and recomputes visible rows.
    #[cfg(test)]
    pub(crate) fn set_filter(&mut self, filter: &str) {
        self.filter = QString::from(filter);
        self.rebuild();
    }

    /// Enters a filter page like Qt, returning
    /// the read that page asks for.
    #[cfg(test)]
    pub(super) fn set_filter_and_report(&mut self, filter: &str) -> Option<String> {
        self.filter = QString::from(filter);
        self.clear_search_rows();
        self.searching = false;
        self.search_error = QString::from("");
        self.rebuild();
        let read = listing_read_on_filter(filter, &self.search.to_string());
        self.search_loading = read.is_some();
        read
    }

    /// All visble names, for the tests.
    #[cfg(test)]
    pub(crate) fn visible_names(&self) -> Vec<&str> {
        // While searching, visible rows are repository hits
        // in backend order; filter rows stay put.
        if let Some(search) = &self.active_search {
            return search.hits.iter().map(|hit| hit.name.as_str()).collect();
        }
        self.rows.iter().map(|row| self.name_of(row)).collect()
    }

    /// Sets search text and returns the pattern
    /// the list must read, if any.
    #[cfg(test)]
    pub(super) fn set_search_and_report(&mut self, text: &str) -> Option<String> {
        self.search = QString::from(text);
        let pattern = text.trim().to_string();
        if pattern.is_empty() {
            self.clear_search_rows();
            return listing_read_on_filter(&self.filter.to_string(), &pattern);
        }
        if self
            .active_search
            .as_ref()
            .is_some_and(|search| search.pattern.eq_ignore_ascii_case(&pattern))
        {
            return None;
        }
        // Rows stay until the answer lands; empty
        // lists on every keystroke would flash.
        Some(pattern)
    }

    /// Drops the answer, shows filter rows again.
    pub(super) fn clear_search_rows(&mut self) {
        if self.active_search.take().is_some() {
            self.count = self.visible_count();
        }
    }

    /// Applies a repository answer like the setter;
    /// epmty hits with an error keep it.
    #[cfg(test)]
    pub(super) fn apply_search_results(
        &mut self,
        hits: &[kxbps_core::SearchHit],
        key: &str,
        _args: &[&str],
    ) {
        if !accepts_search_answer(&self.filter.to_string(), &self.search.to_string()) {
            self.search_loading = false;
            return;
        }
        let hits: Vec<SearchRow> = hits.iter().map(SearchRow::of).collect();
        let hits: Vec<SearchRow> = if key.is_empty() {
            hits.into_iter()
                .filter(|hit| self.hit_visible(hit))
                .collect()
        } else {
            hits
        };
        self.active_search = Some(ActiveSearch {
            pattern: self.search.to_string().trim().to_owned(),
            hits,
            error_key: key.to_owned(),
        });
        self.count = self.visible_count();
        self.searching = true;
        self.search_loading = false;
        self.search_error = QString::from(key);
    }

    #[cfg(test)]
    pub(super) fn search_results_active(&self) -> bool {
        self.active_search.is_some()
    }

    #[cfg(test)]
    pub(super) fn search_error_key(&self) -> String {
        self.active_search
            .as_ref()
            .map_or_else(String::new, |search| search.error_key.clone())
    }

    /// Visiible search rows: name, tag, version.
    #[cfg(test)]
    pub(super) fn search_row_fingerprints(&self) -> Vec<(String, bool, String)> {
        self.active_search.as_ref().map_or_else(Vec::new, |search| {
            search
                .hits
                .iter()
                .map(|row| (row.name.clone(), row.tagged.is_some(), row.version.clone()))
                .collect()
        })
    }

    #[cfg(test)]
    pub(super) fn search_row_actions(&self) -> Vec<String> {
        self.active_search.as_ref().map_or_else(Vec::new, |search| {
            search
                .hits
                .iter()
                .map(|row| {
                    self.queue
                        .get(&row.name)
                        .map_or_else(String::new, |action| queue_key(*action).to_owned())
                })
                .collect()
        })
    }

    /// Re-derivs search rows from the live store,
    /// so a queue toggle moves the pill.
    #[cfg(test)]
    pub(super) fn refresh_search_rows(&mut self) {}

    /// Asnwers `pattern` from the listing in memory.
    pub(super) fn apply_local_search(&mut self, pattern: &str) -> bool {
        if !is_plain_pattern(pattern) {
            return false;
        }
        let hits = match self.listing.as_ref() {
            Some(listing) => local_search(listing, pattern),
            None => return false,
        };
        let hits: Vec<SearchRow> = hits
            .into_iter()
            .filter(|hit| self.hit_visible(hit))
            .collect();
        if hits.is_empty() {
            // A wildcard or description match may still
            // exist in the repositories.
            return false;
        }
        self.active_search = Some(ActiveSearch {
            pattern: pattern.to_owned(),
            hits,
            error_key: String::new(),
        });
        self.count = self.visible_count();
        self.searching = true;
        self.search_loading = false;
        self.search_error = QString::from("");
        self.search_error_args = QStringList::default();
        true
    }

    /// Whether a repository hit takes a row,
    /// under the filter now shown.
    pub(super) fn hit_visible(&self, hit: &SearchRow) -> bool {
        let filter = self.filter.to_string();
        let view = hit.view(self);
        search_hit_visible(
            &filter,
            view.installed,
            view.update_to,
            view.queued,
            self.state.is_orphan(&hit.name),
        )
    }

    fn matches(&self, row: &u32, filter: &str, search: &str) -> bool {
        let name = self.name_of(row);
        if !search.is_empty() {
            // Cache is filled in `install`, after records
            // and derived state settle; indexed like `snapshot`.
            let index = *row as usize;
            let name_hit = self
                .name_lower
                .get(index)
                .is_some_and(|lower| lower.contains(search));
            let description_hit = self
                .description_lower
                .get(index)
                .is_some_and(|lower| lower.contains(search));
            if !name_hit && !description_hit {
                return false;
            }
        }
        let installed = self.installed.get(name);
        match filter {
            // Every row: xbps has no uninstalled listing;
            // this is the system's own set.
            "all" => true,
            "installed" => installed.is_some(),
            "updates" => self.state.is_update(name) && !self.held_names.contains(name),
            "explicit" => installed.is_some_and(|inst| inst.explicit),
            "orphans" => self.state.is_orphan(name),
            "held" => installed.is_some_and(|inst| inst.held),
            "queued" => self.queue.contains_key(name),
            _ => true,
        }
    }
}
