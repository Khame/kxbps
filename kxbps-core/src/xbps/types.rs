// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use serde::{Deserialize, Serialize};

/// xbps output line that could not parse.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum XbpsError {
    /// Line did not match the format.
    #[error("xbps output line {line} is not understood ({reason}): {text:?}")]
    MalformedLine {
        /// One-based line number in the command's output.
        line: usize,
        /// The line as printed, untrimmed.
        text: String,
        /// What the parser expected, log-sized.
        reason: &'static str,
    },
    /// Expected a line, got nothing.
    #[error("xbps printed no output where at least one line was expected")]
    Empty,
}

/// State column of `xbps-query -l`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InstallState {
    /// `ii`: installed and configured.
    #[serde(rename = "ii")]
    Installed,
    /// `uu`: unpacked but not configured.
    #[serde(rename = "uu")]
    Unpacked,
    /// `hr`: half-removed.
    #[serde(rename = "hr")]
    HalfRemoved,
    /// `??`: state unknown.
    #[serde(rename = "??")]
    Unknown,
}

impl InstallState {
    /// The state as xbps prints it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Installed => "ii",
            Self::Unpacked => "uu",
            Self::HalfRemoved => "hr",
            Self::Unknown => "??",
        }
    }

    /// Counts ii and uu only.
    pub const fn is_installed(self) -> bool {
        matches!(self, Self::Installed | Self::Unpacked)
    }

    /// Parse the state; `None` if unknown.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ii" => Some(Self::Installed),
            "uu" => Some(Self::Unpacked),
            "hr" => Some(Self::HalfRemoved),
            "??" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// One installed package (`xbps-query -l`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPackage {
    /// Package name without the version (`lib32-glibc`).
    pub name: String,
    /// Version and revision (`2.41_1`).
    pub version: String,
    /// The raw `name-version_revision` field (`lib32-glibc-2.41_1`).
    pub pkgver: String,
    pub state: InstallState,
    /// Short description; empty if none.
    pub description: String,
}

/// Action column of `-un` and `-n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum XbpsAction {
    Install,
    Update,
    Remove,
    Configure,
    Reinstall,
}

impl XbpsAction {
    /// The action as xbps prints it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::Remove => "remove",
            Self::Configure => "configure",
            Self::Reinstall => "reinstall",
        }
    }

    /// Parse the action; `None` if unknown.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "install" => Some(Self::Install),
            "update" => Some(Self::Update),
            "remove" => Some(Self::Remove),
            "configure" => Some(Self::Configure),
            "reinstall" => Some(Self::Reinstall),
            _ => None,
        }
    }
}

/// One `-un` line; `-n` prints the same.
/// Updates and Plan share this type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateEntry {
    /// Package name without the version.
    pub name: String,
    /// Version and revision the action applies.
    pub version: String,
    /// The raw `name-version_revision` field.
    pub pkgver: String,
    pub action: XbpsAction,
    /// Target architecture (`x86_64`, `noarch`, …).
    pub arch: String,
    /// Repository URL the package coomes from.
    pub repository: String,
    /// Installed size in bytes.
    pub installed_size: u64,
    /// Download size in bytes.
    pub download_size: u64,
}

/// One hit of `xbps-query -Rs <pattern>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    /// `[*]` means installed; `[-]` means not.
    pub installed: bool,
    /// Package name without the version.
    pub name: String,
    /// Version and revision in the repository index.
    pub version: String,
    /// The raw `name-version_revision` field.
    pub pkgver: String,
    pub description: String,
}

/// One reposiitory of `xbps-query -L`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoEntry {
    /// Index package count; `-1` if unavailable.
    pub count: i64,
    pub url: String,
    /// Index is signed (`(RSA signed)` present).
    pub signed: bool,
}

impl RepoEntry {
    /// Whether xbps could read the repository index.
    pub const fn available(&self) -> bool {
        self.count >= 0
    }
}

/// One bulk size line.
/// xbps prints humanised; bytes are rebuilt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeEntry {
    /// Package name without the version.
    pub name: String,
    /// Verson and revision the size belongs to.
    pub version: String,
    /// Bytes, rebuilt from the humanised field.
    pub bytes: u64,
    /// Repo URL for a `-R` line.
    pub repository: Option<String>,
}
