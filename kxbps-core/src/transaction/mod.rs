// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Privileged transaction argv and exit codes.

use std::path::{Path, PathBuf};

#[cfg(test)]
use crate::types::{PlanAction, PlanItem};

/// pkexec path.
pub const PKEXEC: &str = "pkexec";

/// xbps-install path.
pub const XPBS_INSTALL_PATH: &str = "/usr/bin/xbps-install";

/// xbps-remove path.
pub const XPBS_REMOVE_PATH: &str = "/usr/bin/xbps-remove";

/// Absolute xbps-query path.
pub const XPBS_QUERY_PATH: &str = "/usr/bin/xbps-query";

/// Mirror helper path.
pub const MIRROR_APPLY_PATH: &str = "/usr/libexec/kxbps-mirror-apply";

/// Repsitory helper path.
pub const REPO_APPLY_PATH: &str = "/usr/libexec/kxbps-repo-apply";

/// Transaction heper path.
pub const TRANSACTION_APPLY_PATH: &str = "/usr/libexec/kxbps-transaction-apply";

/// Polkit action for one plan.
pub const TRANSACTION_ACTION_ID: &str = "io.github.khame.kxbps.transaction";

/// Helper paths for this binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperPaths {
    pub mirror: PathBuf,
    pub repo: PathBuf,
    pub transaction: PathBuf,
}

impl HelperPaths {
    /// Packaged helper paths.
    pub fn installed() -> Self {
        Self {
            mirror: PathBuf::from(MIRROR_APPLY_PATH),
            repo: PathBuf::from(REPO_APPLY_PATH),
            transaction: PathBuf::from(TRANSACTION_APPLY_PATH),
        }
    }

    /// Helpers next to `exe`, else packaged.
    pub fn resolve(exe: &Path) -> Self {
        Self {
            mirror: helper_path(MIRROR_APPLY_PATH, exe),
            repo: helper_path(REPO_APPLY_PATH, exe),
            transaction: helper_path(TRANSACTION_APPLY_PATH, exe),
        }
    }
}

/// One helper path for a running binary.
pub fn helper_path(installed: &str, exe: &Path) -> PathBuf {
    let packaged = Path::new("/usr/bin/kxbps");
    if exe == packaged {
        return PathBuf::from(installed);
    }
    let Some(dir) = exe.parent() else {
        return PathBuf::from(installed);
    };
    let Some(name) = Path::new(installed).file_name() else {
        return PathBuf::from(installed);
    };
    let sibling = dir.join(name);
    if sibling.is_file() {
        sibling
    } else {
        PathBuf::from(installed)
    }
}

/// Polkit action for the repository helper.
pub const REPO_ACTION_ID: &str = "io.github.khame.kxbps.repo";

/// Polkit action for the mirror helper.
pub const MIRROR_ACTION_ID: &str = "io.github.khame.kxbps.mirror";

/// xbps-pkgdb path.
pub const XPBS_PKGDB_PATH: &str = "/usr/bin/xbps-pkgdb";

/// Polkit action for hold changes.
pub const HOLD_ACTION_ID: &str = "io.github.khame.kxbps.hold";

/// The UI's reading of an exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Exit code 0.
    Success,
    /// 126: dialog dismisseed or polkit failed.
    DialogDismissed,
    /// 127: not authorized.
    Denied,
    /// -1: pkexec missing or not executable.
    PkexecMissing,
    /// xbps' own code, passed through.
    XbpsFailed(i32),
}

impl Outcome {
    /// Maps the code; never changes it.
    pub fn from_exit_code(code: i32) -> Self {
        match code {
            0 => Self::Success,
            126 => Self::DialogDismissed,
            127 => Self::Denied,
            -1 => Self::PkexecMissing,
            other => Self::XbpsFailed(other),
        }
    }

    pub fn success(self) -> bool {
        self == Self::Success
    }

    /// Job label key; empty on success.
    pub fn key(self) -> &'static str {
        match self {
            Self::Success => "",
            Self::DialogDismissed => "jobAuthDismissed",
            Self::Denied => "jobAuthDenied",
            Self::PkexecMissing => "jobPkexecMissing",
            Self::XbpsFailed(_) => "jobXbpsFailed",
        }
    }

    /// key() args: none or the exit code.
    pub fn args(self) -> Vec<String> {
        match self {
            Self::XbpsFailed(code) => vec![code.to_string()],
            _ => Vec::new(),
        }
    }
}

mod argv;
mod plan;

pub use argv::{
    Privileged, Transaction, cache_clean_argv, hold_argv, install_argv, install_argv_with,
    mirror_argv, mirror_argv_with, repo_argv, repo_argv_with, sync_argv, transaction_argv,
};
pub use plan::{TransactionPlan, pkgvers};

#[cfg(test)]
mod tests;
