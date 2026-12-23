// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! One consistent take of system state.

use kxbps_core::{InstalledPackage, SizeEntry, UpdateEntry};

use crate::xbps_runner::READ_TIMEOUT_MS;

#[path = "xbps_snapshot/read.rs"]
mod read;
pub use read::{
    RawOutput, RemoteUpdates, SearchSource, command_lines, read_raw, read_remote_updates,
    read_remote_updates_logged, read_search, read_snapshot,
};

#[path = "xbps_snapshot/facts.rs"]
mod facts;
pub use facts::{PackageFacts, read_package};

/// Injectable transport: argv in, reply out.
/// JSON reply comes out.
pub type Invoke = dyn Fn(&str, u32) -> String + Send + Sync;

/// One take of all read commands.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// `xbps-query -l`, sorted by package name.
    pub installed: Vec<InstalledPackage>,
    /// `xbps-install -un`, sorted by package name.
    pub updates: Vec<UpdateEntry>,
    /// Explicit names, sorted and deduplicated.
    pub explicit: Vec<String>,
    /// Held names, sorted and deduplicated.
    pub held: Vec<String>,
    /// Orphan names, sorted and deduplicated.
    pub orphans: Vec<String>,
    /// Installed sizes, sorted by name.
    pub installed_sizes: Vec<SizeEntry>,
    /// Unpacked repository sizes, sorted by name.
    pub repo_installed_sizes: Vec<SizeEntry>,
    /// Archive repository sizes, sorted by name.
    pub repo_download_sizes: Vec<SizeEntry>,
}

impl Snapshot {
    /// The version `name` would update to.
    pub fn update_of(&self, name: &str) -> Option<&str> {
        self.updates
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.version.as_str())
    }

    /// Installed size of `name`, in bytes.
    pub fn installed_size_of(&self, name: &str) -> Option<u64> {
        size_of(&self.installed_sizes, name)
    }

    /// Repository unpacked size of `name`.
    pub fn repo_installed_size_of(&self, name: &str) -> Option<u64> {
        size_of(&self.repo_installed_sizes, name)
    }

    /// Repository archive size of `name`.
    pub fn repo_download_size_of(&self, name: &str) -> Option<u64> {
        size_of(&self.repo_download_sizes, name)
    }
}

/// Bytes one size list reports.
fn size_of(entries: &[SizeEntry], name: &str) -> Option<u64> {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.bytes)
}

/// Why a snapshot failed; i18n key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapshotError {
    /// xbps is missing or not executable.
    Start { program: String, reason: String },
    /// The read timeout was exceeded.
    Timeout { program: String },
    /// The process exited non-zero.
    Exit {
        program: String,
        code: i32,
        stderr: String,
    },
    /// Output line did not match the format.
    Output {
        program: String,
        line: usize,
        text: String,
    },
    /// All repositories failed to open.
    Unreachable {
        program: String,
        failed: usize,
        total: usize,
        detail: String,
    },
    /// Fresh check: a repository failed.
    Repositories {
        program: String,
        failed: usize,
        total: usize,
        detail: String,
    },
    /// The command printed nothing at all.
    Empty { program: String },
    /// The shim reply did not decode.
    Reply { reason: String },
}

impl SnapshotError {
    /// The i18n key QML maps.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Start { .. } => "errorXbpsStart",
            Self::Timeout { .. } => "errorXbpsTimeout",
            Self::Exit { .. } => "errorXbpsExit",
            Self::Output { .. } => "errorXbpsOutput",
            Self::Unreachable { .. } => kxbps_core::offline_key(),
            Self::Repositories { .. } => "checkRepositoriesFailed",
            Self::Empty { .. } => "errorXbpsEmpty",
            Self::Reply { .. } => "errorXbpsReply",
        }
    }

    /// Arguments of the sentence, in order.
    pub fn args(&self) -> Vec<String> {
        match self {
            // Failed start keeps stderr as reason.
            Self::Start { program, reason } => vec![program.clone(), reason.clone()],
            Self::Timeout { program } => {
                vec![program.clone(), (READ_TIMEOUT_MS / 1000).to_string()]
            }
            Self::Exit {
                program,
                code,
                stderr,
            } => vec![program.clone(), code.to_string(), stderr.clone()],
            Self::Output {
                program,
                line,
                text,
            } => vec![program.clone(), line.to_string(), text.clone()],
            Self::Unreachable { .. } => Vec::new(),
            Self::Repositories {
                failed,
                total,
                detail,
                ..
            } => vec![failed.to_string(), total.to_string(), detail.clone()],
            Self::Empty { program } => vec![program.clone()],
            Self::Reply { reason } => vec![reason.clone()],
        }
    }
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Start { program, reason } => write!(f, "could not start {program}: {reason}"),
            Self::Timeout { program } => write!(f, "{program} timed out"),
            Self::Exit {
                program,
                code,
                stderr,
            } => write!(f, "{program} exited with {code}: {stderr}"),
            Self::Output {
                program,
                line,
                text,
            } => write!(f, "{program} printed an unparsable line {line}: {text:?}"),
            Self::Unreachable {
                program,
                failed,
                total,
                detail,
            } => write!(
                f,
                "{program} could not open {failed} of {total} repositories: {detail}"
            ),
            Self::Repositories {
                program,
                failed,
                total,
                detail,
            } => write!(
                f,
                "{program} could not read {failed} of {total} repositories: {detail}"
            ),
            Self::Empty { program } => write!(f, "{program} printed no output"),
            Self::Reply { reason } => write!(f, "invalid runner reply: {reason}"),
        }
    }
}

impl std::error::Error for SnapshotError {}

/// The transport every started worker thread shares.
pub type SharedInvoke = std::sync::Arc<Invoke>;

#[cfg(test)]
use crate::xbps_runner::{REMOTE_TIMEOUT_MS, depends_argv, property_argv};

#[cfg(test)]
#[path = "xbps_snapshot/tests.rs"]
mod tests;
