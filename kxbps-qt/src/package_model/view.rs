// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! View rows, role ids, and filter/search helpers.

use std::collections::{HashMap, HashSet};

use cxx_qt_lib::QVariant;
use kxbps_core::{Inst, QueueAction, UpdateEntry};

use super::{SearchRow, boolean, queue_key, size_bytes, size_text, text};

/// Role ids for `data()`; names in [`ROLES`].
pub mod role {
    /// `Qt::UserRole`.
    const USER_ROLE: i32 = 256;

    pub const NAME: i32 = USER_ROLE;
    pub const VERSION: i32 = USER_ROLE + 1;
    pub const SHORT: i32 = USER_ROLE + 2;
    pub const INSTALLED_VERSION: i32 = USER_ROLE + 3;
    pub const EXPLICIT: i32 = USER_ROLE + 4;
    pub const HELD: i32 = USER_ROLE + 5;
    pub const QUEUED_ACTION: i32 = USER_ROLE + 6;
    pub const IS_UPDATE: i32 = USER_ROLE + 7;
    pub const UPDATE_VERSION: i32 = USER_ROLE + 8;
    pub const SIZE: i32 = USER_ROLE + 9;
    pub const SIZE_BYTES: i32 = USER_ROLE + 10;
    pub const UPDATE_SIZE: i32 = USER_ROLE + 11;
    pub const UPDATE_SIZE_BYTES: i32 = USER_ROLE + 12;
    pub const DOWNLOAD: i32 = USER_ROLE + 13;
    pub const DOWNLOAD_BYTES: i32 = USER_ROLE + 14;
    /// `name-version_revision` as xbps printed it,
    /// for details and selection. Search rows only.
    pub const PKGVER: i32 = USER_ROLE + 15;
}

/// Role ids and QML names, in order.
pub const ROLES: [(i32, &str); 15] = [
    (role::NAME, "name"),
    (role::VERSION, "version"),
    (role::SHORT, "short"),
    (role::INSTALLED_VERSION, "installedVersion"),
    (role::EXPLICIT, "explicit"),
    (role::HELD, "held"),
    (role::QUEUED_ACTION, "queuedAction"),
    (role::IS_UPDATE, "isUpdate"),
    (role::UPDATE_VERSION, "updateVersion"),
    (role::SIZE, "size"),
    (role::SIZE_BYTES, "sizeBytes"),
    (role::UPDATE_SIZE, "updateSize"),
    (role::UPDATE_SIZE_BYTES, "updateSizeBytes"),
    (role::DOWNLOAD, "download"),
    (role::DOWNLOAD_BYTES, "downloadBytes"),
];

/// Everything a row needs beyond its record.
pub struct RowView<'a> {
    /// Displayed name and version; installed version.
    pub name: &'a str,
    pub version: &'a str,
    pub installed: Option<&'a Inst>,
    pub queued: Option<QueueAction>,
    pub update_to: Option<&'a str>,
    /// The record's own description.
    pub description: Option<&'a str>,
    /// Installed size, when the read reported one.
    pub size: Option<u64>,
    /// Unpacked size an update would install: the
    /// exact `xbps-install -un` value, else rounded.
    pub update_size: Option<u64>,
    /// Archive a queued install or update downloads:
    /// exact `-un` value, else repository `filename-size`.
    pub download: Option<u64>,
}

impl RowView<'_> {
    /// Displayed size: the new version on updates,
    /// the installed size otherwisse.
    pub fn displayed_size(&self) -> Option<u64> {
        self.update_size.or(self.size)
    }
}

/// Updates and orphans derived from a snasphot.
pub(crate) struct InstalledState {
    /// name -> version for packages with updates.
    pub(crate) update_to: HashMap<String, String>,
    /// Packages nothing depends on, per `-O` output.
    pub(crate) orphans: HashSet<String>,
}

impl InstalledState {
    pub(crate) fn new(updates: &[UpdateEntry], orphans: &[String]) -> Self {
        let update_to = updates
            .iter()
            .map(|update| (update.name.clone(), update.version.clone()))
            .collect();
        let orphans = orphans.iter().cloned().collect();
        Self { update_to, orphans }
    }

    pub(crate) fn is_update(&self, name: &str) -> bool {
        self.update_to.contains_key(name)
    }

    pub(crate) fn update_to(&self, name: &str) -> Option<&str> {
        self.update_to.get(name).map(String::as_str)
    }

    pub(crate) fn is_orphan(&self, name: &str) -> bool {
        self.orphans.contains(name)
    }
}

/// Whether `filter` with empty search means everything.
fn wants_repository_listing(filter: &str) -> bool {
    filter == "all"
}

/// The page's read on entry, if any.
pub(crate) fn listing_read_on_filter(filter: &str, search: &str) -> Option<String> {
    (wants_repository_listing(filter) && search.trim().is_empty()).then(String::new)
}

/// Whether an answer fits the currennt page.
pub(crate) fn accepts_search_answer(filter: &str, search: &str) -> bool {
    !search.trim().is_empty() || wants_repository_listing(filter)
}

/// Whether one repository hit survives `filter`.
pub(super) fn search_hit_visible(
    filter: &str,
    installed: Option<&Inst>,
    update_to: Option<&str>,
    queued: Option<QueueAction>,
    orphan: bool,
) -> bool {
    let installed_here = installed.is_some();
    let held = installed.is_some_and(|inst| inst.held);
    match filter {
        // Available reads the repositories, so keep every
        // hit; there is no installed set.
        "all" => true,
        "installed" => installed_here,
        "updates" => installed_here && update_to.is_some() && !held,
        "explicit" => installed.is_some_and(|inst| inst.explicit),
        "held" => held,
        "orphans" => installed_here && orphan,
        "queued" => queued.is_some(),
        _ => true,
    }
}

/// Whether `pattern` is a plain word:
/// substring like `xbps-query -Rs`, regex reads.
pub(super) fn is_plain_pattern(pattern: &str) -> bool {
    // A dot is common in names (`python3.12`);
    // a literal match narrows; empty falls through.
    !pattern.is_empty()
        && !pattern.chars().any(|c| {
            matches!(
                c,
                '^' | '$' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '\\'
            )
        })
}

/// Listing rows matching `pattern`, exact name first,
/// the rest in listing order.
pub(super) fn local_search(listing: &[SearchRow], pattern: &str) -> Vec<SearchRow> {
    let needle = pattern.to_lowercase();
    let mut hits: Vec<SearchRow> = listing
        .iter()
        .filter(|row| {
            row.name.to_lowercase().contains(&needle)
                || row.description.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect();
    hits.sort_by_key(|row| {
        let name = row.name.to_lowercase();
        if name == needle {
            0
        } else if name.starts_with(&needle) {
            1
        } else if name.contains(&needle) {
            2
        } else {
            3
        }
    });
    hits
}

/// Value of `role`; invalid for unknown roles.
pub fn role_value(role: i32, row: &RowView<'_>) -> QVariant {
    match role {
        role::NAME => text(row.name),
        role::VERSION => text(row.version),
        role::SHORT => text(row.description.unwrap_or("")),
        role::INSTALLED_VERSION => text(row.installed.map_or("", |inst| inst.version.as_str())),
        role::EXPLICIT => boolean(row.installed.is_some_and(|inst| inst.explicit)),
        role::HELD => boolean(row.installed.is_some_and(|inst| inst.held)),
        role::QUEUED_ACTION => text(row.queued.map_or("", queue_key)),
        role::IS_UPDATE => boolean(row.update_to.is_some()),
        role::UPDATE_VERSION => text(row.update_to.unwrap_or("")),
        role::SIZE => size_text(row.size),
        role::SIZE_BYTES => size_bytes(row.size),
        role::UPDATE_SIZE => size_text(row.update_size),
        role::UPDATE_SIZE_BYTES => size_bytes(row.update_size),
        role::DOWNLOAD => size_text(row.download),
        role::DOWNLOAD_BYTES => size_bytes(row.download),
        _ => QVariant::default(),
    }
}

/// Map-key value from the shared role table.
pub fn field_value(name: &str, row: &RowView<'_>) -> Option<QVariant> {
    ROLES
        .iter()
        .find(|(_, key)| *key == name)
        .map(|(id, _)| role_value(*id, row))
}
