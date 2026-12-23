// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Repository file add and remove.

#[cfg(test)]
use std::collections::BTreeSet;
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::io;
#[cfg(test)]
use std::path::Path;

/// Extra repossitory definitions.
pub const CONFIG_DIR: &str = "/etc/xbps.d";

/// Packaged repoository definitions.
pub const SYSTEM_CONFIG_DIR: &str = "/usr/share/xbps.d";

/// Owned file prefix.
pub const FILE_PREFIX: &str = "20-kxbps-";

/// Index failed, state restored.
pub const SYNC_FAILED: i32 = 6;

/// Index failed, file stays.
pub const ROLLBACK_FAILED: i32 = 8;

/// Why an edit was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoError {
    /// Not an absolute `https://` URL.
    UrlRefused,
    /// File exists with other content.
    AlreadyPresent,
    /// Not one regular repository file.
    NotManaged,
    /// Would leave no repository.
    LastRepository,
    /// Write or removal failed.
    Io,
}

impl RepoError {
    /// The documented process exit status.
    pub const fn code(self) -> i32 {
        match self {
            Self::UrlRefused => 2,
            Self::AlreadyPresent => 3,
            Self::NotManaged => 4,
            Self::Io => 5,
            Self::LastRepository => 7,
        }
    }

    /// Reverse mapping; none if unknown.
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            2 => Some(Self::UrlRefused),
            3 => Some(Self::AlreadyPresent),
            4 => Some(Self::NotManaged),
            5 => Some(Self::Io),
            7 => Some(Self::LastRepository),
            _ => None,
        }
    }

    /// Key QML maps to a sentence.
    pub const fn key(self) -> &'static str {
        match self {
            Self::UrlRefused => "errorRepoUrl",
            Self::AlreadyPresent => "errorRepoPresent",
            Self::NotManaged => "errorRepoNotManaged",
            Self::LastRepository => "errorRepoLast",
            Self::Io => "errorRepoIo",
        }
    }
}

mod disable;
mod key;
mod repos;

#[cfg(test)]
use disable::repositories_after;
pub use disable::{
    DISABLE_CATALOGUE_FAILED, DISABLE_CONFIG_FAILED, DISABLE_FILE_FAILED, DISABLE_PACKAGE_FAILED,
    DISABLE_PACKAGE_QUERY, DISABLE_UNKNOWN_EXTRA, DISABLE_WRONG_TARGET, DisableError,
    DisableOutcome, PackageFailure, disable_official,
};
pub use key::{
    ADD_KEY_VERB, KEY_IMPORT, KeyImport, SyncFailure, key_import_line, parse_key_import_line,
    valid_fingerprint,
};
#[cfg(test)]
use repos::MAX_SLUG;
pub use repos::{
    AddOutcome, AddSyncError, add, add_tracked, add_with_sync, add_with_sync_using, check_url,
    content, file_name, remove, remove_keeping,
};

#[cfg(test)]
mod tests;
