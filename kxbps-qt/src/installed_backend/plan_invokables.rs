// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plan invokables and their admission checks.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cxx_qt::CxxQtType;
use cxx_qt::Threading;
use cxx_qt_lib::{QObjectMutPtr, QString};
use kxbps_core::{PlanItem, QueueAction, data_dir, inspect, local_repo_dir};

use crate::job_backend::JobPayload;
use crate::plan_backend::PlanPayload;

use super::{
    InstalledBackendRust, PlanMeta, PlanTask, begin_plan, discard_and_clean,
    discard_and_clean_names, local_error_parts, local_names_among, now_ms, parse_action, qobject,
    queued_action_in, refresh, refresh_store, save_store, set_apply_refusal, set_local_error,
    stage_package, strings_of, take_announcement_with,
};

impl qobject::InstalledBackend {
    /// One save per real announcement.
    pub(super) fn take_announcement(
        mut self: Pin<&mut Self>,
        visible: bool,
        startup: bool,
    ) -> cxx_qt_lib::QString {
        let now = now_ms();
        let (json, changed) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let before = data.store.prefs.clone();
            let json = take_announcement_with(&mut data.store, now, visible, startup);
            (json, data.store.prefs != before)
        };
        if changed {
            save_store(self.as_mut());
        }
        cxx_qt_lib::QString::from(json.as_str())
    }

    pub(super) fn toggle_queue(
        mut self: Pin<&mut Self>,
        name: &cxx_qt_lib::QString,
        action: &cxx_qt_lib::QString,
    ) {
        let action = parse_action(&action.to_string());
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.toggle_queue(&name.to_string(), action);
        }
        save_store(self.as_mut());
        refresh_store(self.as_mut());
    }

    pub(super) fn remove_queued(mut self: Pin<&mut Self>, name: &cxx_qt_lib::QString) {
        let name = name.to_string();
        let local = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store
                .queue
                .iter()
                .any(|item| item.name == name && item.source.is_some())
        };
        if local {
            let dir = match data_dir() {
                Ok(dir) => dir,
                Err(error) => {
                    set_local_error(self.as_mut(), "errorLocalIndex", &[error.to_string()]);
                    return;
                }
            };
            let invoke = Pin::get_mut(self.as_mut().rust_mut()).invoke.clone();
            let mut lines = Vec::new();
            let outcome = discard_and_clean(&dir, &name, &*invoke, &mut lines);
            self.as_mut().append_check_lines(&lines);
            if let Err((key, args)) = outcome {
                set_local_error(self.as_mut(), &key, &args);
                return;
            }
            set_local_error(self.as_mut(), "", &[]);
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.remove_queued(&name);
        }
        save_store(self.as_mut());
        refresh_store(self.as_mut());
    }

    /// Valdiates .xbps and queues it.
    pub(super) fn add_local_package(mut self: Pin<&mut Self>, path: &cxx_qt_lib::QString) {
        let source = PathBuf::from(path.to_string());
        match inspect(&source) {
            Ok(package) => {
                {
                    let data = Pin::get_mut(self.as_mut().rust_mut());
                    data.store.queue_local_install(&package.name, package.file);
                }
                set_local_error(self.as_mut(), "", &[]);
                save_store(self.as_mut());
                refresh_store(self.as_mut());
            }
            Err(error) => {
                let (key, args) = local_error_parts(&error);
                set_local_error(self.as_mut(), &key, &args);
            }
        }
    }

    pub(super) fn clear_queue(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.clear_queue();
        }
        // Failed transaction leaves no useful copy.
        if let Ok(dir) = data_dir() {
            let names = kxbps_core::staged_packages(&local_repo_dir(&dir))
                .into_iter()
                .map(|package| package.name)
                .collect::<Vec<_>>();
            if !names.is_empty() {
                let invoke = Pin::get_mut(self.as_mut().rust_mut()).invoke.clone();
                let mut lines = Vec::new();
                if let Err((key, args)) =
                    discard_and_clean_names(&dir, &names, &*invoke, &mut lines)
                {
                    set_local_error(self.as_mut(), &key, &args);
                }
                self.as_mut().append_check_lines(&lines);
            }
        }
        save_store(self.as_mut());
        refresh_store(self.as_mut());
    }

    /// Marks every pending update as queued, idempotently.
    pub(super) fn queue_all_updates(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.mark_pending_updates();
        }
        save_store(self.as_mut());
        refresh_store(self.as_mut());
    }

    /// Marks every orphan for removal.
    pub(super) fn queue_all_orphans(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.mark_orphans();
        }
        save_store(self.as_mut());
        refresh_store(self.as_mut());
    }

    pub(super) fn toggle_hold(&self, name: &cxx_qt_lib::QString) -> QObjectMutPtr {
        let name = name.to_string();
        // Snapshot from xbps-query -H.
        let Some(installed) = self.store.installed.get(&name) else {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        };
        let json = crate::job_backend::hold_payload_json(&name, !installed.held);
        qobject::start_job(
            self.parent_ptr(),
            &QString::from(json.as_str()),
            self.check_log,
        )
    }

    /// Hold landed; re-read xbps state.
    pub(super) fn hold_landed(mut self: Pin<&mut Self>) {
        self.as_mut().reload();
    }

    /// Extra removed; re-read xbps state.
    pub(super) fn repo_extra_landed(mut self: Pin<&mut Self>) {
        self.as_mut().reload();
    }

    /// Writes disk index through polkit.
    pub(super) fn sync_indexes(&self) -> QObjectMutPtr {
        let json = crate::job_backend::sync_payload_json();
        qobject::start_job(
            self.parent_ptr(),
            &QString::from(json.as_str()),
            self.check_log,
        )
    }

    pub(super) fn clean_cache(&self, deep: bool) -> QObjectMutPtr {
        let json = crate::job_backend::cache_payload_json(deep);
        qobject::start_job(
            self.parent_ptr(),
            &QString::from(json.as_str()),
            self.check_log,
        )
    }

    /// Starts a scan or records a refresh.
    pub(super) fn scan_cache(mut self: Pin<&mut Self>) {
        let start = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_scan.request()
        };
        if let Some(generation) = start {
            self.as_mut().start_cache_scan(generation);
        }
    }

    /// Plans the transaction queue.
    pub(super) fn open_queue_plan(mut self: Pin<&mut Self>, recursive: bool) -> u64 {
        let task = {
            let data = &*self;
            PlanTask::queue(&data.store, recursive, data_dir().ok())
        };
        self.as_mut().start_plan(task)
    }

    pub(super) fn queue_remove_count(&self) -> i32 {
        let count = self
            .store
            .queue
            .iter()
            .filter(|item| item.action == QueueAction::Remove)
            .count();
        i32::try_from(count).unwrap_or(i32::MAX)
    }

    pub(super) fn orphans_count(&self) -> i32 {
        let count = self
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.orphans.len());
        i32::try_from(count).unwrap_or(i32::MAX)
    }

    pub(super) fn orphans_to_queue(&self) -> i32 {
        InstalledBackendRust::orphans_to_queue(self)
    }

    /// Plans removing `names` on a worker thread.
    pub(super) fn open_remove_names(
        mut self: Pin<&mut Self>,
        names: &cxx_qt_lib::QStringList,
        cascade: bool,
        recursive: bool,
    ) -> u64 {
        self.as_mut()
            .start_plan(PlanTask::remove(strings_of(names), cascade, recursive))
    }

    /// Search answer for the package list.
    pub(super) fn apply_search_results(
        &self,
        hits_json: &cxx_qt_lib::QString,
        error_key: &cxx_qt_lib::QString,
        error_args: &cxx_qt_lib::QStringList,
    ) {
        let packages = self.packages;
        if packages.as_ptr().is_null() {
            return;
        }
        qobject::package_model_set_search_results(packages, hits_json, error_key, error_args);
    }

    /// Worker copies; answer returns via queue.
    fn start_plan(mut self: Pin<&mut Self>, task: PlanTask) -> u64 {
        let Some(request) = begin_plan(Pin::get_mut(self.as_mut().rust_mut())) else {
            return 0;
        };
        let current = Arc::clone(&self.plan_generation);
        let invoke = Arc::clone(&self.invoke);
        let installed = self.store.installed.clone();
        self.as_mut().plan_loading_changed();

        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let payload = task.run(&installed, &*invoke);
            let meta = PlanMeta { request };
            thread
                .queue(move |backend| backend.finish_plan(request, &current, meta, payload))
                .ok();
        });
        request
    }

    /// Emits plan unless newer request wins.
    fn finish_plan(
        mut self: Pin<&mut Self>,
        request: u64,
        current: &Arc<AtomicU64>,
        meta: PlanMeta,
        payload: PlanPayload,
    ) {
        if current.load(Ordering::SeqCst) != request {
            // A newer plan owns the dialog.
            return;
        }
        let was_loading = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let was_loading = data.plan_loading;
            data.plan_loading = false;
            was_loading
        };
        if was_loading {
            self.as_mut().plan_loading_changed();
        }
        // Already-installed names leave queue only.
        if !payload.satisfied.is_empty() {
            let (dropped, local) = {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                let before = data.store.queue.len();
                let local = local_names_among(&data.store.queue, &payload.satisfied);
                data.store
                    .queue
                    .retain(|item| !payload.satisfied.contains(&item.name));
                let dropped = before != data.store.queue.len();
                // Plan prruning keeps dialog answer alive.
                data.plan_pruning = dropped;
                (dropped, local)
            };
            if !local.is_empty() {
                // Failed copies have no future use.
                if let Ok(dir) = data_dir() {
                    let invoke = Pin::get_mut(self.as_mut().rust_mut()).invoke.clone();
                    let mut lines = Vec::new();
                    if let Err((key, args)) =
                        discard_and_clean_names(&dir, &local, &*invoke, &mut lines)
                    {
                        set_local_error(self.as_mut(), &key, &args);
                    }
                    self.as_mut().append_check_lines(&lines);
                }
            }
            if dropped {
                self.as_mut().plan_pruning_changed();
                save_store(self.as_mut());
                refresh_store(self.as_mut());
                {
                    let data = Pin::get_mut(self.as_mut().rust_mut());
                    data.plan_pruning = false;
                }
                self.as_mut().plan_pruning_changed();
            }
        }
        let json = serde_json::to_string(&payload).unwrap_or_else(|_| String::from("{}"));
        self.as_mut()
            .plan_ready(QString::from(json.as_str()), meta.request);
    }

    /// Builds the plan objject for QML.
    pub(super) fn make_plan(&self, payload_json: &cxx_qt_lib::QString) -> QObjectMutPtr {
        qobject::create_plan_backend(self.parent_ptr(), payload_json)
    }

    pub(super) fn apply_plan(mut self: Pin<&mut Self>, plan: QObjectMutPtr) -> QObjectMutPtr {
        set_apply_refusal(self.as_mut(), "");
        set_local_error(self.as_mut(), "", &[]);
        if !crate::job_backend::slot_free() {
            set_apply_refusal(self.as_mut(), "busy");
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let items_json = qobject::object_string_property(plan, &QString::from("itemsJson"));
        let items: Vec<PlanItem> =
            serde_json::from_str(&items_json.to_string()).unwrap_or_default();
        if items.is_empty() {
            set_apply_refusal(self.as_mut(), "empty");
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        // Job must match the dry run.
        let recursive = qobject::object_bool_property(plan, &QString::from("recursive"));
        let repository = qobject::object_string_property(plan, &QString::from("repository"));
        let repository = repository.to_string();
        // Approval stages all local copies now.
        let sources = {
            let data = &*self;
            items
                .iter()
                .filter_map(|item| {
                    data.store
                        .queue
                        .iter()
                        .find(|queued| queued.name == item.name)
                })
                .filter_map(|queued| queued.source.clone())
                .collect::<Vec<_>>()
        };
        let mut repository = (!repository.is_empty()).then_some(repository);
        if !sources.is_empty() {
            let dir = match data_dir() {
                Ok(dir) => dir,
                Err(error) => {
                    set_local_error(self.as_mut(), "errorLocalIndex", &[error.to_string()]);
                    set_apply_refusal(self.as_mut(), "local");
                    return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
                }
            };
            let invoke = Pin::get_mut(self.as_mut().rust_mut()).invoke.clone();
            let mut lines = Vec::new();
            let mut failure = None;
            for source in &sources {
                if let Err((key, args)) = stage_package(&dir, source, &*invoke, &mut lines) {
                    failure = Some((key, args));
                    break;
                }
            }
            self.as_mut().append_check_lines(&lines);
            if let Some((key, args)) = failure {
                set_local_error(self.as_mut(), &key, &args);
                set_apply_refusal(self.as_mut(), "local");
                return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
            }
            repository = Some(local_repo_dir(&dir).display().to_string());
        }
        let payload = JobPayload {
            items,
            recursive,
            repository,
            ..JobPayload::default()
        };
        let json = serde_json::to_string(&payload).unwrap_or_else(|_| String::from("{}"));
        let job = qobject::start_job(
            self.parent_ptr(),
            &QString::from(json.as_str()),
            self.check_log,
        );
        if job.as_ptr().is_null() {
            set_apply_refusal(self.as_mut(), "busy");
        }
        job
    }

    /// Queue token for one package.
    pub(super) fn queued_action(&self, name: &cxx_qt_lib::QString) -> cxx_qt_lib::QString {
        queued_action_in(&self.store.queue, &name.to_string())
            .map(cxx_qt_lib::QString::from)
            .unwrap_or_default()
    }

    pub(super) fn reset(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.reset();
        }
        save_store(self.as_mut());
        refresh(self.as_mut());
        // Drop cached state; read xbps again.
        self.as_mut().reload();
    }
}
