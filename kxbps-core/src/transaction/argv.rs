// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use crate::types::{PlanAction, PlanItem};

use super::{
    HOLD_ACTION_ID, MIRROR_ACTION_ID, MIRROR_APPLY_PATH, PKEXEC, REPO_ACTION_ID, REPO_APPLY_PATH,
    TRANSACTION_ACTION_ID, TRANSACTION_APPLY_PATH, TransactionPlan, XPBS_INSTALL_PATH,
    XPBS_PKGDB_PATH, XPBS_REMOVE_PATH,
};

/// Which privileged tool a transaction runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transaction {
    /// `xbps-install -y`: install, update or reinstall.
    Install,
    /// xbps-remove; `-R` takes deps.
    Remove { recursive: bool },
}

impl Transaction {
    pub fn for_items(items: &[PlanItem], recursive: bool) -> Option<Self> {
        if items.iter().any(|item| item.action != PlanAction::Remove) {
            Some(Self::Install)
        } else if items.is_empty() {
            None
        } else {
            Some(Self::Remove { recursive })
        }
    }

    /// Polkit action id.
    pub fn action_id(self) -> &'static str {
        match self {
            Self::Install => "io.github.khame.kxbps.install",
            Self::Remove { .. } => "io.github.khame.kxbps.remove",
        }
    }

    /// argv without pkeec.
    pub fn xbps_argv(self, pkgvers: &[String]) -> Vec<String> {
        self.xbps_argv_with(pkgvers, None)
    }

    /// argv with one local repository.
    pub fn xbps_argv_with(self, pkgvers: &[String], repository: Option<&str>) -> Vec<String> {
        match self {
            Self::Install => install_xbps_argv(pkgvers, false, repository),
            Self::Remove { recursive } => {
                let mut list = vec![String::from(XPBS_REMOVE_PATH)];
                if recursive {
                    list.push(String::from("-R"));
                }
                list.push(String::from("-y"));
                list.extend(pkgvers.iter().cloned());
                list
            }
        }
    }

    /// argv with pkeexc first.
    pub fn argv(self, pkgvers: &[String]) -> Vec<String> {
        self.argv_with(pkgvers, None)
    }

    /// argv with pkexec and a repository.
    pub fn argv_with(self, pkgvers: &[String], repository: Option<&str>) -> Vec<String> {
        let mut list = Vec::with_capacity(pkgvers.len() + 5);
        list.push(String::from(PKEXEC));
        list.extend(self.xbps_argv_with(pkgvers, repository));
        list
    }

    /// One line for the log.
    pub fn command_line(self, pkgvers: &[String]) -> String {
        crate::format::command_line(&self.argv(pkgvers))
    }
}

/// One privileged process's allowed work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Privileged {
    /// Runs the plan under one action.
    Transaction(TransactionPlan),
    /// One base URL to switch to.
    Mirror(String),
    /// One repository file, added or removed.
    Repo {
        verb: String,
        value: String,
    },
    Hold {
        name: String,
        held: bool,
    },
    /// Fetch the indexes; no arguments.
    Sync,
    /// Drop cached packages; deep drops more.
    CacheClean {
        deep: bool,
    },
}

impl Privileged {
    /// The argv polkit runs.
    pub fn argv(&self) -> Vec<String> {
        match self {
            Self::Transaction(plan) => transaction_argv(plan),
            Self::Mirror(base) => vec![
                String::from(PKEXEC),
                String::from(MIRROR_APPLY_PATH),
                base.clone(),
            ],
            Self::Repo { verb, value } => vec![
                String::from(PKEXEC),
                String::from(REPO_APPLY_PATH),
                verb.clone(),
                value.clone(),
            ],
            Self::Hold { name, held } => vec![
                String::from(PKEXEC),
                String::from(XPBS_PKGDB_PATH),
                String::from("-m"),
                String::from(if *held { "hold" } else { "unhold" }),
                name.clone(),
            ],
            Self::Sync => vec![
                String::from(PKEXEC),
                String::from(XPBS_INSTALL_PATH),
                String::from("-S"),
            ],
            Self::CacheClean { deep } => {
                let mut list = vec![
                    String::from(PKEXEC),
                    String::from(XPBS_REMOVE_PATH),
                    String::from("-O"),
                ];
                if *deep {
                    list.push(String::from("-O"));
                }
                list
            }
        }
    }

    /// The mirror acion's base URL.
    pub fn mirror_base(&self) -> Option<&str> {
        match self {
            Self::Repo { .. }
            | Self::Hold { .. }
            | Self::Sync
            | Self::CacheClean { .. }
            | Self::Transaction(_) => None,
            Self::Mirror(base) => Some(base),
        }
    }

    /// The action id the policy declares.
    pub fn action_id(&self) -> &'static str {
        match self {
            Self::Transaction(_) => TRANSACTION_ACTION_ID,
            Self::Mirror(_) => MIRROR_ACTION_ID,
            Self::Repo { .. } => REPO_ACTION_ID,
            Self::Hold { .. } => HOLD_ACTION_ID,
            // Sync writes /var/db/xbps as install does.
            Self::Sync => "io.github.khame.kxbps.install",
            // Same tool as remove.
            Self::CacheClean { .. } => "io.github.khame.kxbps.remove",
        }
    }

    /// The argv as one log line.
    pub fn command_line(&self) -> String {
        crate::format::command_line(&self.argv())
    }
}

/// Install argv; -f makes a reinstall.
pub fn install_argv(pkgvers: &[String], force: bool) -> Vec<String> {
    install_argv_with(pkgvers, force, None)
}

/// Install argv with a local repository.
pub fn install_argv_with(pkgvers: &[String], force: bool, repository: Option<&str>) -> Vec<String> {
    let mut list = vec![String::from(PKEXEC)];
    list.extend(install_xbps_argv(pkgvers, force, repository));
    list
}

fn install_xbps_argv(pkgvers: &[String], force: bool, repository: Option<&str>) -> Vec<String> {
    let mut list = Vec::with_capacity(pkgvers.len() + 6);
    list.push(String::from(XPBS_INSTALL_PATH));
    // Local install skips -S; works offline.
    if repository.is_none() {
        list.push(String::from("-S"));
    }
    if force {
        list.push(String::from("-f"));
    }
    // Local repo; configured ones stay readable.
    if let Some(dir) = repository {
        list.push(String::from("--repository"));
        list.push(dir.to_owned());
    }
    list.push(String::from("-y"));
    list.extend(pkgvers.iter().cloned());
    list
}

/// The helper runs the plan as root.
pub fn transaction_argv(plan: &TransactionPlan) -> Vec<String> {
    let json = plan.plan_json();
    let mut argv = vec![String::from(PKEXEC), String::from(TRANSACTION_APPLY_PATH)];
    // 128 KiB per argument; 60 KiB chunks.
    argv.extend(plan_chunks(&json));
    argv
}

/// Splits the plan at character boundaries.
fn plan_chunks(text: &str) -> Vec<String> {
    const CHUNK: usize = 60 * 1024;
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + CHUNK).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        chunks.push(text[start..end].to_owned());
        start = end;
    }
    chunks
}

/// Mirror helper argv; one base URL.
pub fn mirror_argv(base: &str) -> Vec<String> {
    mirror_argv_with(Path::new(MIRROR_APPLY_PATH), base)
}

/// Mirror argv with the built helper.
pub fn mirror_argv_with(helper: &Path, base: &str) -> Vec<String> {
    vec![
        String::from(PKEXEC),
        helper.display().to_string(),
        base.to_owned(),
    ]
}

/// The argv of one repository edit.
pub fn repo_argv(verb: &str, value: &str) -> Vec<String> {
    repo_argv_with(Path::new(REPO_APPLY_PATH), verb, value)
}

/// Repo argv with the built helper.
pub fn repo_argv_with(helper: &Path, verb: &str, value: &str) -> Vec<String> {
    vec![
        String::from(PKEXEC),
        helper.display().to_string(),
        verb.to_owned(),
        value.to_owned(),
    ]
}

/// Hold argv; held is the target state.
pub fn hold_argv(name: &str, held: bool) -> Vec<String> {
    Privileged::Hold {
        name: name.to_owned(),
        held,
    }
    .argv()
}

/// Disk index sync; read paths use -M.
pub fn sync_argv() -> Vec<String> {
    Privileged::Sync.argv()
}

/// Cache cleanup argv; deep runs twice.
pub fn cache_clean_argv(deep: bool) -> Vec<String> {
    Privileged::CacheClean { deep }.argv()
}
