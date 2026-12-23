// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mirror helper: validate, write, verify, sync.
//!
//! ```
//! use kxbps_core::mirror_apply::{Exit, check_url};
//!
//! assert_eq!(Exit::from_code(4), Some(Exit::VerifyFailed));
//! assert!(check_url("http://repo-default.voidlinux.org/").is_err());
//! ```

use std::path::PathBuf;

#[cfg(test)]
use std::ffi::OsString;
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use std::process::{Command, Stdio};
#[cfg(test)]
use std::time::{Duration, Instant};

#[cfg(test)]
use crate::mirror_config::render_config;
use crate::mirror_config::{ConfigError, check_base_url};
use crate::probe::{ProbeError, check_probe_url};
use crate::xbps::parse_repos;

mod apply;
mod cli;
mod config;
mod key_import;

pub use apply::apply;
#[cfg(test)]
use cli::run_query;
pub use cli::{
    Cli, HELPER_PATH, SYSTEM_DEFAULT_CONFIG_PATH, XBPS_INSTALL, XBPS_QUERY, command_path,
    config_path, index_check_argv, index_count, index_disk_argv, last_line, repository_config,
    repository_tail, sync_and_check, sync_and_check_confirmed, sync_indexes,
};
pub(crate) use config::effective_config_files;
pub use config::packaged_official_bases;
pub use key_import::{
    KEYS_DIR, key_from_repodata, key_known, key_known_in, parse_key_imports, remove_key_in,
};

/// Helper exit code: documented contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// Written and verified.
    Ok = 0,
    /// URL refused before any write.
    UrlRefused = 2,
    /// Configuratiion could not be written.
    WriteFailed = 3,
    /// New URL missing from xbps-query -L.
    VerifyFailed = 4,
    /// Verification and reert both failed.
    VerifyAndRevertFailed = 5,
    /// Sync failed; previous file restored.
    SyncFailed = 6,
}

impl Exit {
    /// Documented code as exit status.
    pub const fn code(self) -> i32 {
        self as i32
    }

    /// Reverse mapping; None when unknown.
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Ok),
            2 => Some(Self::UrlRefused),
            3 => Some(Self::WriteFailed),
            4 => Some(Self::VerifyFailed),
            5 => Some(Self::VerifyAndRevertFailed),
            6 => Some(Self::SyncFailed),
            _ => None,
        }
    }

    /// Translation key; empty on success.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Ok => "",
            Self::UrlRefused => "errorMirrorUrlRefused",
            Self::WriteFailed => "errorMirrorWrite",
            Self::VerifyFailed => "errorMirrorVerify",
            Self::VerifyAndRevertFailed => "errorMirrorRevert",
            Self::SyncFailed => "mirrorSyncFailed",
        }
    }

    /// Key arguments; URL for refusal.
    pub fn args(self, url: &str) -> Vec<String> {
        match self {
            Self::UrlRefused => vec![url.to_owned()],
            _ => Vec::new(),
        }
    }
}

/// Accepted base URL, trailing slash.
pub fn check_url(url: &str) -> Result<String, String> {
    if let Err(ProbeError::PlainHttp) = check_probe_url(url) {
        return Err(String::from("plain HTTP is not allowed"));
    }
    check_base_url(url).map_err(|error| error.reason_text().to_owned())
}

/// Verifies URL against xbps-query -L.
pub type VerifyFn<'a> = dyn FnMut(&str) -> Result<(), String> + 'a;

/// Fetches the indexes of the configured repositories.
pub type SyncFn<'a> = dyn FnMut() -> Result<(), String> + 'a;

/// Post-sync check of one repository.
pub type CheckFn<'a> = dyn FnMut(&str) -> Result<(), String> + 'a;

/// Bounds one index check.
pub const INDEX_CHECK_TIMEOUT_MS: u64 = 60_000;

/// Everything one Apply touches; injected for tests.
pub struct ApplyRequest<'a> {
    pub config_path: PathBuf,
    /// Packaged default; names repoittory tail.
    pub system_default_path: PathBuf,
    /// Packaged files, shadowed by admin.
    pub packaged_dir: PathBuf,
    /// Trusted official catalogue.
    pub catalog_path: PathBuf,
    pub verify: Box<VerifyFn<'a>>,
    pub sync: Box<SyncFn<'a>>,
    pub check: Box<CheckFn<'a>>,
}

/// What one Appply did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyResult {
    pub exit: Exit,
    /// The URL xbps now resolves, `<base>current`.
    pub url: String,
    /// Normalised base written; empty when refused.
    pub base: String,
    /// Backup path, needed or not.
    pub backup: PathBuf,
    /// Last failure reason, for stderr.
    pub detail: String,
}

impl ApplyResult {
    /// True only for [`Exit::Ok`].
    pub fn ok(&self) -> bool {
        self.exit == Exit::Ok
    }
}

/// Whether xbps-query -L lists URL.
pub fn verify_repos(listing: &str, url: &str) -> Result<(), String> {
    let repos = parse_repos(listing).map_err(|error| error.to_string())?;
    match repos.iter().find(|repo| repo.url == url) {
        Some(_) => Ok(()),
        None => Err(format!("{url} is not listed by xbps-query -L")),
    }
}

/// English sentence for a configurattion error.
pub fn describe(error: &ConfigError) -> String {
    match error {
        ConfigError::Parse { line, .. } => {
            format!("line {line:?}: {}", error.reason_text())
        }
        ConfigError::Read { path, reason } | ConfigError::Write { path, reason } => {
            format!("{}: {reason}", path.display())
        }
        ConfigError::Missing { path } | ConfigError::Symlink { path } => {
            format!("{}: {error}", path.display())
        }
        ConfigError::Unsupported { path, reason } => {
            format!("{}: {reason}", path.display())
        }
    }
}

/// Verification argv: xbps-query -L.
pub fn verify_argv() -> Vec<String> {
    vec![String::from(XBPS_QUERY), String::from("-L")]
}

/// Sync argv: xbps-install -S.
pub fn sync_argv() -> Vec<String> {
    vec![String::from(XBPS_INSTALL), String::from("-S")]
}

#[cfg(test)]
mod tests;
