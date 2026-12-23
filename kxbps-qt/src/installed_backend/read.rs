// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read results and their model state.

use cxx_qt_lib::{QObjectMutPtr, QString};
use kxbps_core::{QueueAction, Store};

use crate::xbps_snapshot::{Snapshot, SnapshotError};

use super::{json_of, qobject};

/// Pushes snapshot into query façade.
pub(super) fn push_query_state(
    query: QObjectMutPtr,
    installed_json: &QString,
    queue_json: &QString,
    updates_json: &QString,
    orphans_json: &QString,
) {
    if !query.as_ptr().is_null() {
        qobject::query_backend_set_state(
            query,
            installed_json,
            queue_json,
            updates_json,
            orphans_json,
        );
    }
}

/// Queue rows: action, version, bytes.
pub(super) fn queue_rows(
    store: &Store,
    snapshot: Option<&Snapshot>,
) -> Vec<crate::queue_model::QueueRow> {
    store
        .queue
        .iter()
        .map(|item| {
            let installed = store.installed.get(&item.name);
            let version = match item.action {
                QueueAction::Update => snapshot
                    .and_then(|snapshot| snapshot.update_of(&item.name))
                    .map(str::to_owned)
                    .or_else(|| installed.map(|inst| inst.version.clone())),
                _ => installed.map(|inst| inst.version.clone()),
            }
            .unwrap_or_default();
            let bytes = match item.action {
                QueueAction::Remove => {
                    snapshot.and_then(|snapshot| size_in(&snapshot.installed_sizes, &item.name))
                }
                _ => {
                    snapshot.and_then(|snapshot| size_in(&snapshot.repo_download_sizes, &item.name))
                }
            };
            crate::queue_model::QueueRow {
                name: item.name.clone(),
                action: item.action,
                version,
                size: bytes
                    .map(crate::package_model::format_size)
                    .unwrap_or_default(),
            }
        })
        .collect()
}

fn size_in(entries: &[kxbps_core::SizeEntry], name: &str) -> Option<u64> {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.bytes)
}

/// Installed set, queue, updates, orphans.
pub(super) fn state_json(
    store: &Store,
    snapshot: Option<&Snapshot>,
) -> (QString, QString, QString, QString) {
    let updates = snapshot.map_or_else(Vec::new, |snapshot| snapshot.updates.clone());
    let orphans = snapshot.map_or_else(Vec::new, |snapshot| snapshot.orphans.clone());
    (
        json_of(&store.installed),
        json_of(&queue_rows(store, snapshot)),
        json_of(&updates),
        json_of(&orphans),
    )
}

/// Applies finished read, remembers snapshot.
pub fn apply_read(
    store: &mut Store,
    snapshot: &mut Option<Snapshot>,
    result: Result<Snapshot, SnapshotError>,
) -> bool {
    match result {
        Ok(read) => {
            store.apply_snapshot(
                &read.installed,
                &read.explicit,
                &read.held,
                read.updates.clone(),
            );
            *snapshot = Some(read);
            true
        }
        Err(_) => {
            if store.installed.is_empty() && snapshot.is_none() {
                return false;
            }
            store.apply_snapshot(&[], &[], &[], Vec::new());
            *snapshot = None;
            true
        }
    }
}

pub(super) fn restart_offer(
    running: Option<&str>,
    installed: Option<&str>,
    offered: &str,
) -> Option<String> {
    let (Some(running), Some(installed)) = (running, installed) else {
        return None;
    };
    kxbps_core::restart::offer(running, installed, offered).map(str::to_owned)
}
