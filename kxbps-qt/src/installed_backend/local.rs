// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Model refreshes, store writes and local-package staging.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

use cxx_qt::CxxQtType;
use cxx_qt_lib::{QString, QStringList};
use kxbps_core::{
    LocalError, LocalPackage, QueueAction, QueueItem, Store, StoreError, clean_argv, discard,
    effective_updates, index_argv, link, local_repo_dir, stage,
};

use crate::xbps_runner::{READ_TIMEOUT_MS, run};
use crate::xbps_snapshot::Invoke;

use super::read::{push_query_state, state_json};
use super::{pending_signature_of, qobject};

/// Pushes read results into models.
pub(super) fn refresh(mut self_: Pin<&mut qobject::InstalledBackend>) {
    refresh_models(self_.as_mut(), true)
}

/// Pushes store-only change into models.
pub(super) fn refresh_store(mut self_: Pin<&mut qobject::InstalledBackend>) {
    refresh_models(self_.as_mut(), false)
}

/// The shared body of [`refresh`] and [`refresh_store`].
fn refresh_models(mut self_: Pin<&mut qobject::InstalledBackend>, with_snapshot: bool) {
    let (
        installed_json,
        queue_json,
        updates_json,
        orphans_json,
        queue_count,
        updates_count,
        pending_signature,
        packages,
        queue_model,
        query,
        snapshot_json,
    ) = {
        let data = &*self_;
        let (installed_json, queue_json, updates_json, orphans_json) =
            state_json(&data.store, data.snapshot.as_ref());
        (
            installed_json,
            queue_json,
            updates_json,
            orphans_json,
            i32::try_from(data.store.queue.len()).unwrap_or(i32::MAX),
            i32::try_from(data.store.pending_updates().len()).unwrap_or(i32::MAX),
            pending_signature_of(&data.store),
            data.packages,
            data.queue_model,
            data.query_backend,
            if with_snapshot {
                data.snapshot.as_ref().map(json_of)
            } else {
                None
            },
        )
    };

    if !packages.as_ptr().is_null() {
        match &snapshot_json {
            // Model derives explicit/held from snapshot.
            Some(snapshot_json) => {
                qobject::package_model_set_snapshot(packages, snapshot_json, &queue_json)
            }
            // No read yet; store moved only.
            None => qobject::package_model_set_state(packages, &installed_json, &queue_json),
        }
    }
    if !queue_model.as_ptr().is_null() {
        qobject::queue_model_set_state(queue_model, &queue_json);
    }
    push_query_state(
        query,
        &installed_json,
        &queue_json,
        &updates_json,
        &orphans_json,
    );

    let (queue_changed, updates_changed, signature_changed) = {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        let changed = (
            data.queue_count != queue_count,
            data.updates_count != updates_count,
            data.pending_signature.to_string() != pending_signature,
        );
        data.queue_count = queue_count;
        data.updates_count = updates_count;
        data.pending_signature = QString::from(pending_signature.as_str());
        changed
    };
    if queue_changed {
        self_.as_mut().queue_count_changed();
    }
    if updates_changed {
        self_.as_mut().updates_count_changed();
    }
    // Emit before revision; start hook listens.
    if signature_changed {
        self_.as_mut().pending_signature_changed();
    }

    // Hold toggle changes get() and -H.
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.state_revision = next_revision(data.state_revision);
    }
    self_.as_mut().state_revision_changed();
}

/// Next state revision; wraps on overrflow.
fn next_revision(current: i32) -> i32 {
    current.wrapping_add(1)
}

/// Offers one announcement and records it.
pub(super) fn take_announcement_with(
    store: &mut Store,
    now: i64,
    visible: bool,
    startup: bool,
) -> String {
    let signature = pending_signature_of(store);
    let count = effective_updates(store.pending_updates(), &store.installed).len();
    let state = crate::notification::AnnounceState {
        signature: signature.clone(),
        dismissed: store.prefs.dismissed.clone(),
        reminded: store.prefs.reminded.clone(),
        notified_at: store.prefs.notified_at,
        now,
        count,
        desktop_notifications: store.prefs.desktop,
        window_visible: visible,
        announce_on_start: store.prefs.notify_on_start,
        startup,
    };
    let Some(kind) = crate::notification::announcement(&state) else {
        return String::new();
    };
    match kind {
        crate::notification::Announcement::First => {
            store.set_pref_dismissed_version(&signature);
            store.set_pref_reminded_version("");
            store.set_pref_notified_at(now);
        }
        crate::notification::Announcement::Reminder => {
            store.set_pref_reminded_version(&signature);
        }
    }
    let payload = crate::notification::payload_for(kind, count);
    // Only kind and count; QML owns senttences.
    serde_json::json!({
        "kind": match payload.kind {
            crate::notification::Announcement::First => "first",
            crate::notification::Announcement::Reminder => "reminder",
        },
        "count": payload.count,
        "signature": signature,
    })
    .to_string()
}

/// Writes store, retrying once.
pub(super) fn save_store(mut self_: Pin<&mut qobject::InstalledBackend>) {
    let result = {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        match data.store.save() {
            Ok(()) => Ok(()),
            Err(_) => data.store.save(),
        }
    };
    if let Err(err) = result {
        let (key, args) = store_error_parts(&err);
        set_store_error(self_.as_mut(), &key, &args);
    }
}

/// Splits StoreError into key and arguments.
pub(super) fn store_error_parts(error: &StoreError) -> (String, Vec<String>) {
    (error.key().to_owned(), error.args())
}

/// Writes save error and notifies QML.
fn set_store_error(mut self_: Pin<&mut qobject::InstalledBackend>, key: &str, args: &[String]) {
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.error = QString::from(key);
        data.error_args = args
            .iter()
            .map(|arg| QString::from(arg.as_str()))
            .collect::<QStringList>();
    }
    self_.as_mut().error_changed();
    self_.as_mut().error_args_changed();
}

/// QStringList form of sentence arguments.
pub(super) fn strings_list(args: &[String]) -> QStringList {
    args.iter()
        .map(|arg| QString::from(arg.as_str()))
        .collect::<QStringList>()
}

pub(super) fn strings_of(list: &cxx_qt_lib::QStringList) -> Vec<String> {
    list.iter().map(QString::to_string).collect()
}

/// Key and arguments for local-package failure.
pub(super) type LocalFailure = (String, Vec<String>);

/// Maps staging failure to key and arguments.
pub(super) fn local_error_parts(error: &LocalError) -> LocalFailure {
    match error {
        LocalError::Missing(_) | LocalError::NotFile(_) => {
            ("errorLocalNotFile".to_owned(), Vec::new())
        }
        LocalError::BadName(_) => ("errorLocalName".to_owned(), Vec::new()),
        LocalError::Io(_, source) => ("errorLocalIndex".to_owned(), vec![source.to_string()]),
    }
}

/// Inndex failure carries helper stderr verbatim.
pub(super) fn index_failure(stderr: &str) -> LocalFailure {
    ("errorLocalIndex".to_owned(), vec![stderr.trim().to_owned()])
}

/// Runs xbps-rindex through shared transport.
pub(super) fn run_rindex(
    argv: &[String],
    invoke: &Invoke,
    lines: &mut Vec<String>,
) -> Result<(), LocalFailure> {
    lines.push(kxbps_core::format::logged_command(argv));
    let output =
        run(argv, READ_TIMEOUT_MS, invoke).map_err(|error| index_failure(&error.to_string()))?;
    if output.success() {
        Ok(())
    } else {
        Err(index_failure(&output.stderr))
    }
}

/// Links sources into dir and indexes.
pub(super) fn link_sources(
    dir: &Path,
    sources: &[PathBuf],
    invoke: &Invoke,
) -> Result<(), LocalFailure> {
    for source in sources {
        let linked = link(source, dir).map_err(|error| local_error_parts(&error))?;
        let mut lines = Vec::new();
        run_rindex(&index_argv(&linked.file), invoke, &mut lines)?;
    }
    Ok(())
}

/// Coipes and indexes one file.
pub(super) fn stage_package(
    store_dir: &Path,
    source: &Path,
    invoke: &Invoke,
    lines: &mut Vec<String>,
) -> Result<LocalPackage, LocalFailure> {
    let staged = stage(store_dir, source).map_err(|error| local_error_parts(&error))?;
    lines.push(format!(
        "copy {} -> {}",
        source.display(),
        staged.file.display()
    ));
    run_rindex(&index_argv(&staged.file), invoke, lines)?;
    Ok(staged)
}

/// Removes staged files, cleans index.
pub(super) fn discard_and_clean(
    store_dir: &Path,
    name: &str,
    invoke: &Invoke,
    lines: &mut Vec<String>,
) -> Result<(), LocalFailure> {
    discard_and_clean_names(store_dir, &[name.to_owned()], invoke, lines)
}

/// Same for several names, one clean.
pub(super) fn discard_and_clean_names(
    store_dir: &Path,
    names: &[String],
    invoke: &Invoke,
    lines: &mut Vec<String>,
) -> Result<(), LocalFailure> {
    let repo = local_repo_dir(store_dir);
    let mut removed = 0;
    for package in kxbps_core::staged_packages(&repo) {
        if names.iter().any(|name| name == &package.name) {
            discard(&repo, &package.pkgver).map_err(|error| local_error_parts(&error))?;
            lines.push(format!("remove {}", package.file.display()));
            removed += 1;
        }
    }
    // Never-applied queue entry has no copy.
    if removed > 0 && repo.is_dir() {
        run_rindex(&clean_argv(&repo), invoke, lines)?;
    }
    Ok(())
}

/// Queue names plan called already installed.
pub(super) fn local_names_among(queue: &[QueueItem], satisfied: &[String]) -> Vec<String> {
    queue
        .iter()
        .filter(|item| item.source.is_some() && satisfied.contains(&item.name))
        .map(|item| item.name.clone())
        .collect()
}

/// Records why `apply_plan` returned null.
pub(super) fn set_apply_refusal(mut self_: Pin<&mut qobject::InstalledBackend>, reason: &str) {
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.apply_refusal = QString::from(reason);
    }
    self_.as_mut().apply_refusal_changed();
}

/// Writes staging error and notifies QML.
pub(super) fn set_local_error(
    mut self_: Pin<&mut qobject::InstalledBackend>,
    key: &str,
    args: &[String],
) {
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.local_error = QString::from(key);
        data.local_error_args = strings_list(args);
    }
    self_.as_mut().local_error_changed();
    self_.as_mut().local_error_args_changed();
}

pub(super) fn json_of<T: serde::Serialize>(value: &T) -> QString {
    let json = serde_json::to_string(value).unwrap_or_else(|_| String::from("null"));
    QString::from(json.as_str())
}

/// Queued action token for name.
pub(super) fn queued_action_in(queue: &[QueueItem], name: &str) -> Option<&'static str> {
    queue
        .iter()
        .find(|item| item.name == name)
        .map(|item| action_token(item.action))
}

/// QML token for queued action.
fn action_token(action: QueueAction) -> &'static str {
    match action {
        QueueAction::Remove => "remove",
        QueueAction::Update => "update",
        QueueAction::Install => "install",
        QueueAction::Reinstall => "reinstall",
    }
}

pub(super) fn parse_action(token: &str) -> QueueAction {
    match token {
        "remove" => QueueAction::Remove,
        "update" => QueueAction::Update,
        "reinstall" => QueueAction::Reinstall,
        _ => QueueAction::Install,
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
