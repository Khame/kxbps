// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::plan_backend::{PlanPayload, keys as plan_keys};
use crate::xbps_snapshot::Invoke;
use kxbps_core::{InstalledMap, Plan, PlanRequest, QueueItem};

use super::{dry_run, queue_requests};

/// Plan payload for the transaction queue.
pub fn queue_payload(
    installed: &InstalledMap,
    queue: &[QueueItem],
    recursive: bool,
    repository: Option<String>,
    invoke: &Invoke,
) -> PlanPayload {
    if queue.is_empty() {
        return PlanPayload::notice(plan_keys::NOTICE_EMPTY_QUEUE);
    }
    let (install, reinstall, remove) = queue_requests(queue, repository.clone());
    let mut items = Vec::new();
    let mut satisfied = Vec::new();
    if !install.names.is_empty() {
        let install = precheck(&install);
        match dry_run(&install, installed, invoke) {
            Ok(outcome) => {
                satisfied = outcome.satisfied;
                if !outcome.empty {
                    items.extend(outcome.items);
                }
            }
            Err(err) => return PlanPayload::from_error(&err),
        }
    }
    if !reinstall.names.is_empty() {
        let reinstall = precheck(&reinstall);
        match dry_run(&reinstall, installed, invoke) {
            Ok(outcome) => items.extend(outcome.items),
            Err(err) => return PlanPayload::from_error(&err),
        }
    }
    if !remove.names.is_empty() {
        let remove = PlanRequest::remove_with(remove.names, recursive);
        match dry_run(&remove, installed, invoke) {
            Ok(outcome) if !outcome.blocked.is_empty() => {
                return PlanPayload::from_plan(
                    outcome.plan(),
                    plan_keys::PLAN_QUEUE,
                    Vec::new(),
                    remove.names,
                    recursive,
                );
            }
            Ok(outcome) => items.extend(outcome.items),
            Err(err) => return PlanPayload::from_error(&err),
        }
    }
    if items.is_empty() {
        let mut payload = PlanPayload::notice(plan_keys::NOTICE_EMPTY_QUEUE);
        payload.satisfied = satisfied;
        return payload;
    }
    let mut payload = PlanPayload::from_plan(
        Plan {
            items,
            blocked: Vec::new(),
        },
        plan_keys::PLAN_QUEUE,
        Vec::new(),
        Vec::new(),
        recursive,
    );
    payload.satisfied = satisfied;
    payload.repository = repository;
    payload
}

/// Plan payload for the system upgrade.
pub fn system_payload(installed: &InstalledMap, invoke: &Invoke) -> PlanPayload {
    match dry_run(&PlanRequest::system(), installed, invoke) {
        Ok(outcome) if outcome.empty => PlanPayload::notice(plan_keys::NOTICE_EMPTY_SYSTEM),
        Ok(outcome) => PlanPayload::from_plan(
            outcome.plan(),
            plan_keys::PLAN_SYSTEM,
            Vec::new(),
            Vec::new(),
            false,
        ),
        Err(err) => PlanPayload::from_error(&err),
    }
}

/// Plan payload for "install exactly these packages".
pub fn named_payload(
    installed: &InstalledMap,
    names: &[String],
    title_key: &str,
    invoke: &Invoke,
) -> PlanPayload {
    let request = precheck(&PlanRequest::install(names.to_vec()));
    match dry_run(&request, installed, invoke) {
        Ok(outcome) if outcome.empty => PlanPayload::notice(plan_keys::NOTICE_EMPTY_INSTALL),
        Ok(outcome) => {
            PlanPayload::from_plan(outcome.plan(), title_key, Vec::new(), names.to_vec(), false)
        }
        Err(err) => PlanPayload::from_error(&err),
    }
}

/// Plan payload for a removal, with blockers.
pub fn remove_payload(
    installed: &InstalledMap,
    names: &[String],
    cascade: bool,
    recursive: bool,
    invoke: &Invoke,
) -> PlanPayload {
    let title_key = if cascade {
        plan_keys::PLAN_CASCADE
    } else {
        plan_keys::PLAN_REMOVE
    };
    let title_args = vec![names.join(" ")];
    match dry_run(
        &PlanRequest::remove_with(names.to_vec(), recursive),
        installed,
        invoke,
    ) {
        Ok(outcome) if !outcome.blocked.is_empty() => PlanPayload::from_plan(
            outcome.plan(),
            title_key,
            title_args,
            names.to_vec(),
            recursive,
        ),
        Ok(outcome) if outcome.empty => PlanPayload::notice(plan_keys::NOTICE_EMPTY_REMOVE),
        Ok(outcome) => PlanPayload::from_plan(
            outcome.plan(),
            title_key,
            title_args,
            names.to_vec(),
            recursive,
        ),
        Err(err) => PlanPayload::from_error(&err),
    }
}

/// Keep first mention and position.
fn precheck(request: &PlanRequest) -> PlanRequest {
    let mut request = request.clone();
    let mut seen = std::collections::HashSet::new();
    request.names.retain(|name| seen.insert(name.clone()));
    request
}
