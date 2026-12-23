// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Co usunęłyby `xbps-remove -O` i `-OO`.

use std::path::PathBuf;

#[cfg(test)]
use std::path::Path;

/// The administrator's configuration directory.
pub const USER_CONFIG_DIR: &str = "/etc/xbps.d";
/// The packaged configuration directory.
pub const SYSTEM_CONFIG_DIR: &str = "/usr/share/xbps.d";
pub const DEFAULT_ROOT: &str = "/";
pub const CACHE_PATH: &str = "/var/cache/xbps";
/// Full hash pass over a large cache.
pub const CACHE_SCAN_TIMEOUT_MS: u32 = 120_000;

const REMOVED_PREFIX: &str = "Removed ";
const REMOVED_SUFFIX: &str = " from cachedir (obsolete)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheSizes {
    pub path: PathBuf,
    pub total: u64,
    pub outdated: u64,
    pub uninstalled: u64,
}

/// Last published cache numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheNumbers {
    pub path: Option<PathBuf>,
    pub total: u64,
    pub outdated: u64,
    pub uninstalled: u64,
    pub checked_at: i64,
}

/// Ready result or failed scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachePhase {
    Ready,
    Error,
}

/// One scan's published state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOutcome {
    pub numbers: CacheNumbers,
    pub state: CachePhase,
    pub error: Option<CacheError>,
    pub stale: bool,
}

/// Keeps numbers on failed refreh.
pub fn apply_scan_result(
    previous: &CacheNumbers,
    result: Result<CacheSizes, CacheError>,
    now: i64,
    raced: bool,
) -> ScanOutcome {
    match result {
        Ok(sizes) => ScanOutcome {
            numbers: CacheNumbers {
                path: Some(sizes.path),
                total: sizes.total,
                outdated: sizes.outdated,
                uninstalled: sizes.uninstalled,
                checked_at: now,
            },
            state: CachePhase::Ready,
            error: None,
            stale: raced,
        },
        Err(error) => {
            let numbers = if previous.checked_at > 0 {
                previous.clone()
            } else {
                CacheNumbers {
                    path: previous.path.clone(),
                    ..CacheNumbers::default()
                }
            };
            ScanOutcome {
                numbers,
                state: CachePhase::Error,
                error: Some(error),
                stale: raced || previous.checked_at > 0,
            }
        }
    }
}

pub(crate) mod config;
mod scan;

pub use config::{CacheError, ConfigError, cache_dir, cache_dir_from};
pub use scan::{ScanQueue, ScanStep, cache_dry_argv, scan};

#[cfg(test)]
use config::glob_match;

#[cfg(test)]
#[path = "cache_scan/tests.rs"]
mod tests;
