// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mirror backend selection, system refresh, and apply.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cxx_qt::casting::Upcast;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QObjectMutPtr, QString};
use kxbps_core::DEFAULT_MIRROR;

use crate::mirror_system::{SystemState, read_system_state};

use super::probe::{batch_total, probe_url, row_targets};
use super::{adopt_system, is_selectable_mirror, qobject, set_apply_refusal};

impl qobject::MirrorBackend {
    /// Probes every mirror on a worker thread.
    pub(super) fn probe_all(mut self: Pin<&mut Self>) {
        let model = self.model;
        if model.as_ptr().is_null() {
            return;
        }
        // Batch covers visible rows only.
        let visible: Vec<usize> =
            serde_json::from_str(&qobject::mirror_model_visible_rows(model).to_string())
                .unwrap_or_default();
        let mirrors = self.mirrors.clone();
        let targets = row_targets(&mirrors, &visible);
        if targets.is_empty() {
            self.log_line("no visible mirrors to check");
            return;
        }

        let batch = self.batch.fetch_add(1, Ordering::SeqCst) + 1;
        // Re-attach allows new batcehs.
        self.cancel.store(false, Ordering::Relaxed);

        qobject::mirror_model_set_visible_running(model);
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.probing = true;
            data.finished_count = 0;
            data.batch_total = batch_total(&targets);
        }
        self.as_mut().probing_changed();
        self.as_mut().finished_count_changed();

        let thread = self.qt_thread();
        let generation = self.batch.clone();
        let cancel = self.cancel.clone();

        std::thread::spawn(move || {
            // One manager per batch thread.
            let handle = qobject::probe_batch_begin();
            let mut stopped = false;
            for (row, url) in targets {
                if generation.load(Ordering::SeqCst) != batch
                    || thread.is_destroyed()
                    || cancel.load(Ordering::Relaxed)
                    || qobject::probe_shutdown_requested()
                {
                    // Stop asking: batch superseded or closing.
                    stopped = true;
                    break;
                }
                let Some(outcome) = probe_url(handle, &url) else {
                    // Shutdown cancelled the request in flight.
                    stopped = true;
                    break;
                };
                thread
                    .queue(move |backend| {
                        backend.apply_probe_result(
                            row,
                            batch,
                            &QString::from(outcome.state_key),
                            outcome.latency_ms,
                            &QString::from(outcome.error_key),
                        );
                    })
                    .ok();
            }
            qobject::probe_batch_end(handle);
            if stopped {
                // Clears probing and resets unanswered rows.
                thread
                    .queue(move |backend| backend.finish_cancelled(batch))
                    .ok();
            }
        });
    }

    /// Adopts savd mirror from store owner.
    pub(super) fn set_owner(mut self: Pin<&mut Self>, value: QObjectMutPtr) {
        if value.as_ptr().is_null() {
            let old_owner = {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                data.cancel.store(true, Ordering::Relaxed);
                std::mem::replace(&mut data.owner, value)
            };
            // Old owner must forget this backend.
            if !old_owner.as_ptr().is_null() {
                qobject::installed_unwatch_mirror_job(old_owner);
            }
            self.as_mut().owner_changed();
            return;
        }
        let saved = qobject::installed_mirror(value);
        let saved_text = saved.to_string();
        let current = if saved_text.is_empty() {
            // Missing selection means default mirror.
            qobject::installed_set_mirror(value, &QString::from(DEFAULT_MIRROR));
            QString::from(DEFAULT_MIRROR)
        } else {
            saved
        };
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.owner = value;
            data.current_mirror = current;
            data.cancel.store(false, Ordering::Relaxed);
            adopt_system(data);
        }
        self.as_mut().owner_changed();
        self.as_mut().current_mirror_changed();
        self.as_mut().pending_changed();
    }

    /// Selects and persists a mirror.
    pub(super) fn set_current_mirror(mut self: Pin<&mut Self>, value: QString) {
        let url = value.to_string();
        if url.is_empty() || self.current_mirror.to_string() == url {
            return;
        }
        if !is_selectable_mirror(&self.mirrors, &url) {
            // Refuse URL the helper would reject.
            {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                data.current_mirror_error = QString::from("errorMirrorUrlRefused");
            }
            self.as_mut().current_mirror_error_changed();
            return;
        }
        let owner = self.owner;
        if !owner.as_ptr().is_null() {
            qobject::installed_set_mirror(owner, &value);
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.current_mirror = value;
            data.current_mirror_error = QString::from("");
            adopt_system(data);
        }
        self.as_mut().current_mirror_changed();
        self.as_mut().current_mirror_error_changed();
        self.as_mut().pending_changed();
    }

    /// Re-reads system half in background.
    pub(super) fn refresh_system(mut self: Pin<&mut Self>) {
        let generation = self.system_generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.system_loading = true;
        }
        self.as_mut().system_loading_changed();

        let thread = self.qt_thread();
        let current = Arc::clone(&self.system_generation);
        let invoke = Arc::clone(&self.invoke);
        let config_path = self.config_path.clone();
        std::thread::spawn(move || {
            let state = read_system_state(&config_path, &*invoke);
            thread
                .queue(move |backend| backend.finish_system(generation, &current, state))
                .ok();
        });
    }

    /// Writes newest system read only.
    pub(super) fn finish_system(
        mut self: Pin<&mut Self>,
        generation: u64,
        current: &Arc<AtomicU64>,
        state: SystemState,
    ) {
        if current.load(Ordering::SeqCst) != generation {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.system = state;
            data.system_loading = false;
            adopt_system(data);
        }
        self.as_mut().system_mirror_changed();
        self.as_mut().system_repository_changed();
        self.as_mut().system_mirror_error_changed();
        self.as_mut().system_mirror_error_args_changed();
        self.as_mut().system_repos_changed();
        self.as_mut().repo_rows_changed();
        self.as_mut().repo_count_changed();
        self.as_mut().system_loading_changed();
        self.as_mut().pending_changed();
    }

    /// Starts privileged mirror apply.
    pub(super) fn apply_system_mirror(mut self: Pin<&mut Self>) -> QObjectMutPtr {
        set_apply_refusal(self.as_mut(), "");
        if self.system.switch_blocked {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.current_mirror_error = QString::from("errorMirrorExtraRepositories");
            self.as_mut().current_mirror_error_changed();
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let selected = self.current_mirror.to_string();
        if selected.is_empty()
            || !is_selectable_mirror(&self.mirrors, &selected)
            || !self.system.pending(&selected)
        {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        if !self.verdicts.allows(&selected) {
            // Apply needs a successful probe first.
            {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                data.current_mirror_error = QString::from("errorMirrorNotProbed");
            }
            self.as_mut().current_mirror_error_changed();
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let owner = self.owner;
        if owner.as_ptr().is_null() {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        if !crate::job_backend::slot_free() {
            set_apply_refusal(self.as_mut(), "busy");
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let payload = crate::job_backend::mirror_payload_json(&selected);
        let job = qobject::start_mirror_job(
            owner,
            &QString::from(payload.as_str()),
            qobject::installed_check_log(owner),
        );
        let moved = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let moved = data.apply_state.start(!job.as_ptr().is_null());
            data.apply_busy = data.apply_state.is_busy();
            moved
        };
        if moved {
            self.as_mut().apply_busy_changed();
        }
        if job.as_ptr().is_null() {
            set_apply_refusal(self.as_mut(), "busy");
            return job;
        }
        // Owner forwards job end to finishApply.
        let backend = unsafe {
            QObjectMutPtr::from_raw(
                <qobject::MirrorBackend as Upcast<cxx_qt::QObject>>::upcast_ptr(&*self).cast_mut(),
            )
        };
        qobject::installed_watch_mirror_job(owner, backend);
        job
    }
}
