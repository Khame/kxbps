// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Job payloads and their JSON builders.

use kxbps_core::official_repo::DISABLE_EXTRA_VERB;
use kxbps_core::repository_edit::ADD_KEY_VERB;
use kxbps_core::types::{PlanAction, PlanReason};
use kxbps_core::{PlanItem, TransactionPlan};
use serde::{Deserialize, Serialize};

/// What the job thread needs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JobPayload {
    #[serde(default)]
    pub items: Vec<PlanItem>,
    /// `true` when a removal runs with `-R`.
    #[serde(default)]
    pub recursive: bool,
    /// Mirror helper base URL.
    #[serde(default)]
    pub mirror: Option<String>,
    /// One repository edit.
    #[serde(default)]
    pub repo: Option<RepoRequest>,
    /// Hold change; `None` for other jobs.
    #[serde(default)]
    pub hold: Option<HoldRequest>,
    /// `true` for `xbps-install -S`: fetch and write
    /// the indexes. No subject, no arguments.
    #[serde(default)]
    pub sync: bool,
    /// `Some(deep)` for `xbps-remove -O`: `true` drops
    /// cached packages no installed package needs.
    #[serde(default)]
    pub cache: Option<bool>,
    /// File install source repo; `None` otherwise.
    #[serde(default)]
    pub repository: Option<String>,
}

/// One hold: package and target state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRequest {
    pub name: String,
    pub held: bool,
}

/// One repo edit: verb and value.
/// URL for `add`, name for `remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRequest {
    pub verb: String,
    pub value: String,
    /// Confirmed key fingerprint for `add-key`.
    #[serde(default)]
    pub fingerprint: Option<String>,
}

/// Whether the request has its arguments.
fn repo_ready(repo: &RepoRequest) -> bool {
    !repo.value.is_empty()
        && match repo.verb.as_str() {
            "add" | "remove" | DISABLE_EXTRA_VERB => true,
            ADD_KEY_VERB => repo
                .fingerprint
                .as_deref()
                .is_some_and(|fingerprint| !fingerprint.is_empty()),
            _ => false,
        }
}

impl JobPayload {
    /// Commands the worker runs, in order.
    pub fn commands(&self) -> Vec<Vec<String>> {
        self.commands_with(&kxbps_core::transaction::HelperPaths::installed())
    }

    /// Same commands, via this binary's helpers.
    pub fn commands_with(
        &self,
        helpers: &kxbps_core::transaction::HelperPaths,
    ) -> Vec<Vec<String>> {
        let mut commands = Vec::new();
        // One helper owns the toggle off.
        if let Some(repo) = self.repo.as_ref().filter(|repo| repo_ready(repo)) {
            let mut argv =
                kxbps_core::transaction::repo_argv_with(&helpers.repo, &repo.verb, &repo.value);
            if let Some(fingerprint) = repo.fingerprint.as_deref().filter(|fp| !fp.is_empty()) {
                argv.push(fingerprint.to_owned());
            }
            commands.push(argv);
        }
        if let Some(plan) =
            TransactionPlan::for_items(&self.items, self.recursive, self.repository.as_deref())
        {
            let plan_commands = plan.commands();
            // One plan, one authorization.
            if plan_commands.len() > 1 {
                return vec![kxbps_core::transaction::transaction_argv(&plan)];
            }
            commands.extend(plan_commands);
            return commands;
        }
        if let Some(hold) = self.hold.as_ref().filter(|hold| !hold.name.is_empty()) {
            commands.push(kxbps_core::transaction::hold_argv(&hold.name, hold.held));
            return commands;
        }
        if self.sync {
            commands.push(kxbps_core::transaction::sync_argv());
            return commands;
        }
        if let Some(deep) = self.cache {
            commands.push(kxbps_core::transaction::cache_clean_argv(deep));
            return commands;
        }
        if let Some(base) = self.mirror.as_ref().filter(|base| !base.is_empty()) {
            commands.push(kxbps_core::transaction::mirror_argv_with(
                &helpers.mirror,
                base,
            ));
        }
        commands
    }

    /// Whether this payload pins or releases.
    pub fn is_hold(&self) -> bool {
        self.hold.as_ref().is_some_and(|hold| !hold.name.is_empty())
    }

    /// Whether this payload only syncs indexes.
    pub fn is_sync(&self) -> bool {
        self.sync
    }

    /// Whether this payload only drops cached packages.
    pub fn is_cache(&self) -> bool {
        self.cache.is_some()
    }

    /// Whether this payload is one repository edit.
    pub fn is_repo(&self) -> bool {
        self.repo.as_ref().is_some_and(repo_ready)
    }

    /// Whether this payload disables one official extra.
    pub fn is_repo_disable(&self) -> bool {
        self.repo
            .as_ref()
            .is_some_and(|repo| repo.verb == DISABLE_EXTRA_VERB && !repo.value.is_empty())
    }

    /// Whether this is a mirror apply.
    pub fn is_mirror(&self) -> bool {
        TransactionPlan::for_items(&self.items, self.recursive, self.repository.as_deref())
            .is_none()
            && self.mirror.as_deref().is_some_and(|base| !base.is_empty())
    }
}

/// Mirror apply payload JSON for `kxbps_start_job`.
pub fn mirror_payload_json(base: &str) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: Some(base.to_owned()),
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// Repository edit payload JSON for `kxbps_start_job`.
pub fn repo_payload_json(verb: &str, value: &str) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: Some(RepoRequest {
            verb: verb.to_owned(),
            value: value.to_owned(),
            fingerprint: None,
        }),
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// Confirmed repository add payload JSON.
pub fn repo_key_payload_json(url: &str, fingerprint: &str) -> String {
    serde_json::to_string(&JobPayload {
        repo: Some(RepoRequest {
            verb: String::from(ADD_KEY_VERB),
            value: url.to_owned(),
            fingerprint: Some(fingerprint.to_owned()),
        }),
        ..JobPayload::default()
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// Hold change payload JSON for `kxbps_start_job`.
pub fn hold_payload_json(name: &str, held: bool) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: None,
        hold: Some(HoldRequest {
            name: name.to_owned(),
            held,
        }),
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// Installs one official repository package.
pub fn repo_extra_install_payload_json(package: &str) -> String {
    let items = vec![PlanItem {
        name: package.to_owned(),
        action: PlanAction::Install,
        from: None,
        to: None,
        reason: PlanReason::Requested,
        download: 0,
        size: 0,
    }];
    serde_json::to_string(&JobPayload {
        items,
        recursive: false,
        mirror: None,
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// Payload that disables one official extra.
pub fn repo_extra_disable_payload_json(id: &str) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: Some(RepoRequest {
            verb: String::from(DISABLE_EXTRA_VERB),
            value: id.to_owned(),
            fingerprint: None,
        }),
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// Cache cleanup payload JSON for `kxbps_start_job`.
pub fn cache_payload_json(deep: bool) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: None,
        hold: None,
        sync: false,
        cache: Some(deep),
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// Index sync payload JSON for `kxbps_start_job`.
pub fn sync_payload_json() -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: None,
        hold: None,
        sync: true,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}
