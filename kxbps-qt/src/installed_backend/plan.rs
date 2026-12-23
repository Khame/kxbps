// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plan requests and their dialog payloads.

use std::path::{Path, PathBuf};

use kxbps_core::{
    InstalledMap, QueueAction, QueueItem, Store, UpdateEntry, held_updates_in, installs_as_updates,
    local_repo_dir, not_installed, plan_repo_dir,
};

use crate::plan_backend::{PlanPayload, keys as plan_keys};
use crate::xbps_plan;

use super::link_sources;

/// One plan request and payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanTask {
    /// Installs and updates first, then removals.
    Queue {
        items: Vec<QueueItem>,
        recursive: bool,
        /// Local staging directory.
        store_dir: Option<PathBuf>,
    },
    /// `xbps-install -n -Su`.
    System,
    /// Install dry run under dialog title.
    Named {
        names: Vec<String>,
        title_key: String,
    },
    /// `xbps-remove -n <names>`; `recursive` adds `-R`.
    Remove {
        names: Vec<String>,
        cascade: bool,
        recursive: bool,
    },
}

impl PlanTask {
    /// The task of `openQueuePlan`.
    pub fn queue(store: &Store, recursive: bool, store_dir: Option<PathBuf>) -> Self {
        Self::Queue {
            items: store.queue.clone(),
            recursive,
            store_dir,
        }
    }

    /// A whole-system upgrade.
    pub fn system() -> Self {
        Self::System
    }

    /// A named package list.
    pub fn named(names: Vec<String>, title_key: String) -> Self {
        Self::Named { names, title_key }
    }

    /// A removal list.
    pub fn remove(names: Vec<String>, cascade: bool, recursive: bool) -> Self {
        Self::Remove {
            names,
            cascade,
            recursive,
        }
    }

    /// Runs dry runs, returns dialog payload.
    pub fn run(
        &self,
        installed: &InstalledMap,
        invoke: &crate::xbps_snapshot::Invoke,
    ) -> PlanPayload {
        match self {
            Self::System => xbps_plan::system_payload(installed, invoke),
            Self::Named { names, title_key } => named_payload(installed, names, title_key, invoke),
            Self::Remove {
                names,
                cascade,
                recursive,
            } => xbps_plan::remove_payload(installed, names, *cascade, *recursive, invoke),
            Self::Queue {
                items,
                recursive,
                store_dir,
            } => queue_payload(installed, items, *recursive, store_dir.as_deref(), invoke),
        }
    }
}

/// Finished plan request id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanMeta {
    pub request: u64,
}

/// Plan payload for the transaction queue.
pub fn queue_payload(
    installed: &InstalledMap,
    queue: &[QueueItem],
    recursive: bool,
    store_dir: Option<&Path>,
    invoke: &crate::xbps_snapshot::Invoke,
) -> PlanPayload {
    if queue.is_empty() {
        return PlanPayload::notice(plan_keys::NOTICE_EMPTY_QUEUE);
    }
    let missing = not_installed(queue, installed);
    if !missing.is_empty() {
        return PlanPayload::from_error(&xbps_plan::PlanError::NotInstalled(missing));
    }
    // Install of installed package is update.
    let queue = installs_as_updates(queue, installed);
    if queue.is_empty() {
        return PlanPayload::notice(plan_keys::NOTICE_EMPTY_QUEUE);
    }
    // Local package read through link.
    let sources: Vec<PathBuf> = queue
        .iter()
        .filter_map(|item| item.source.clone())
        .collect();
    let mut plan_repo = None;
    let dry_run_repository = if sources.is_empty() {
        None
    } else {
        if store_dir.is_none() {
            return PlanPayload {
                error_key: "errorLocalIndex".to_owned(),
                error_args: vec![String::from("the state directory is not known")],
                ..PlanPayload::default()
            };
        }
        let repo = plan_repo_dir();
        if let Err((key, args)) = link_sources(&repo, &sources, invoke) {
            let _ = std::fs::remove_dir_all(&repo);
            return PlanPayload {
                error_key: key,
                error_args: args,
                ..PlanPayload::default()
            };
        }
        plan_repo = Some(repo.clone());
        Some(repo.display().to_string())
    };
    let mut payload =
        xbps_plan::queue_payload(installed, &queue, recursive, dry_run_repository, invoke);
    if let Some(repo) = plan_repo {
        let _ = std::fs::remove_dir_all(&repo);
        // Apply copies into privvate repository.
        payload.repository = store_dir.map(|dir| local_repo_dir(dir).display().to_string());
    }
    // Held note covrs queue updates.
    let updates = installed
        .keys()
        .filter(|name| queue.iter().any(|item| &item.name == *name))
        .count();
    if updates > 0 && payload.note_key.is_empty() {
        let held = held_in_queue(
            &installed
                .iter()
                .filter(|(_, inst)| inst.held)
                .map(|(name, inst)| UpdateEntry {
                    name: name.clone(),
                    version: inst.version.clone(),
                    pkgver: format!("{name}-{}", inst.version),
                    action: kxbps_core::XbpsAction::Update,
                    arch: String::new(),
                    repository: String::new(),
                    installed_size: 0,
                    download_size: 0,
                })
                .collect::<Vec<_>>(),
            installed,
            &queue,
        );
        if !held.is_empty() {
            payload.note_key = plan_keys::NOTE_HELD.to_string();
            payload.note_args = vec![held.join(", ")];
        }
    }
    payload
}

/// Plan payload for "install exactly these packages".
pub fn named_payload(
    installed: &InstalledMap,
    names: &[String],
    title_key: &str,
    invoke: &crate::xbps_snapshot::Invoke,
) -> PlanPayload {
    xbps_plan::named_payload(installed, names, title_key, invoke)
}

/// Held packages the queue updates.
pub fn held_in_queue(
    updates: &[UpdateEntry],
    installed: &InstalledMap,
    queue: &[QueueItem],
) -> Vec<String> {
    let updating: Vec<&str> = queue
        .iter()
        .filter(|item| item.action == QueueAction::Update)
        .map(|item| item.name.as_str())
        .collect();
    held_updates_in(updates, installed)
        .into_iter()
        .filter(|name| updating.contains(&name.as_str()))
        .collect()
}
