// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sysem repository configuration read by xbps.
//!
//! ```
//! use kxbps_core::mirror_config::parse_repository_conf;
//!
//! let text = "repository=https://repo-de.voidlinux.org/current\n";
//! assert_eq!(parse_repository_conf(text).unwrap().base, "https://repo-de.voidlinux.org/");
//! ```

use std::fmt;
use std::path::{Path, PathBuf};

#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::os::unix::fs::PermissionsExt;

/// The helper's main file.
pub const SYSTEM_CONFIG_PATH: &str = "/etc/xbps.d/00-repository-main.conf";

/// Packaged repository directory.
pub const SYSTEM_DEFAULT_DIR: &str = "/usr/share/xbps.d";

/// Packaged default when administrator file absent.
pub const SYSTEM_DEFAULT_PATH: &str = "/usr/share/xbps.d/00-repository-main.conf";

/// Suffix of the backup [`write_config_atomic`] leaves behind.
pub const BACKUP_SUFFIX: &str = ".kxbps-bak";

/// `/current` suffix xbps appends; never stored.
const CURRENT: &str = "/current";

/// Headeer comment above the repository line.
const HEADER: &str = "# Written by kxbps; the backup of the previous file is next to this one.";

/// Configuration validation, read or write failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    Read { path: PathBuf, reason: String },
    /// Value is not a usable base URL.
    Parse { line: String, reason: ParseReason },
    /// Missing file is an error, not default.
    Missing { path: PathBuf },
    /// Symlink refused, never followed.
    Symlink { path: PathBuf },
    /// Link to nie plik.
    /// Effective entry: symlink or not regular.
    Unsupported { path: PathBuf, reason: &'static str },
    /// A write, rename, sync or backup failed.
    Write { path: PathBuf, reason: String },
}

impl ConfigError {
    /// Translation key; never shown as-is.
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Read { .. } | Self::Missing { .. } => "errorMirrorConfigRead",
            Self::Parse { .. } => "errorMirrorConfigParse",
            Self::Symlink { .. } | Self::Unsupported { .. } | Self::Write { .. } => {
                "errorMirrorWrite"
            }
        }
    }

    /// Arguments for key: path and line.
    pub fn args(&self) -> Vec<String> {
        match self {
            Self::Read { path, .. } | Self::Missing { path } => vec![display(path)],
            Self::Parse { line, .. } => vec![line.clone(), self.reason_text().to_owned()],
            Self::Symlink { path } | Self::Unsupported { path, .. } | Self::Write { path, .. } => {
                vec![display(path)]
            }
        }
    }

    /// Why parsing failed, for logs.
    pub const fn reason_text(&self) -> &'static str {
        match self {
            Self::Parse { reason, .. } => reason.text(),
            Self::Unsupported { reason, .. } => reason,
            _ => "",
        }
    }
}

/// Why a `repository=` value was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseReason {
    /// `repository=` with nothing after it.
    EmptyValue,
    /// No repository line; comments do not count.
    NotFound,
    /// Value ends in /cuurrent; file holds base.
    EndsWithCurrent,
    /// The value is served over plain HTTP.
    PlainHttp,
    /// Not an absolute https host URL.
    NotAUrl,
    /// Tail is not a plain repository name.
    BadTail,
    /// Two active repository lines.
    TooManyValues,
}

impl ParseReason {
    /// Short English text for logs.
    pub const fn text(self) -> &'static str {
        match self {
            Self::EmptyValue => "the value is empty",
            Self::NotFound => "there is no repository= line",
            Self::EndsWithCurrent => "the value ends in /current; write the base URL instead",
            Self::PlainHttp => "the value uses plain http",
            Self::NotAUrl => "the value is not a https://host/ URL",
            Self::BadTail => "the path after /current is not a repository name",
            Self::TooManyValues => "more than one repository= line",
        }
    }
}

/// Pared configuration: base, tail, adapted flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemConfig {
    pub base: String,
    pub tail: String,
    pub already_adapted: bool,
}

impl SystemConfig {
    /// The URL xbps resolves, `<base>current[/<tail>]`.
    pub fn current_url(&self) -> String {
        current_url(&self.base, &self.tail)
    }
}

/// Resolved URL for base and tail.
pub fn current_url(base: &str, tail: &str) -> String {
    repository_path(base, tail)
}

/// Joins base and tail without duplicate slashes.
pub(super) fn repository_path(base: &str, tail: &str) -> String {
    let base = base.trim_end_matches('/');
    let tail = tail.trim_matches('/');
    if tail.is_empty() {
        format!("{base}{CURRENT}")
    } else {
        format!("{base}{CURRENT}/{tail}")
    }
}

/// Whether write_config_atomic keeps a backup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backup {
    /// Copy the previous bytes to `<path>.kxbps-bak` first.
    Keep,
    /// No backup; used for reverts and tests.
    Skip,
}

impl Backup {
    /// The backup path for a target: `00-repository-main.conf.kxbps-bak`.
    pub fn path_for(config_path: &Path) -> PathBuf {
        let mut name = config_path.as_os_str().to_owned();
        name.push(BACKUP_SUFFIX);
        PathBuf::from(name)
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { line, reason } => write!(f, "line {line:?}: {}", reason.text()),
            Self::Read { path, reason } | Self::Write { path, reason } => {
                write!(f, "{}: {reason}", path.display())
            }
            Self::Missing { path } => write!(f, "{}: file not found", path.display()),
            Self::Symlink { path } => write!(f, "{}: is a symlink", path.display()),
            Self::Unsupported { path, reason } => write!(f, "{}: {reason}", path.display()),
        }
    }
}

impl fmt::Display for SystemConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base)
    }
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

mod parse;

pub use io::{
    Previous, RewrittenFile, official_repository, read_config, read_config_with_default,
    render_config, revert, rewrite_adapted_repositories, snapshot_previous, write_config_atomic,
};
pub(crate) use parse::valid_host;
pub use parse::{check_base_url, check_repository_value, parse_repository_conf};

#[cfg(test)]
mod tests;
