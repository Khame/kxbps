// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Job invokables and line publishing.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cxx_qt::casting::Upcast;
use cxx_qt::{CxxQtType, QObject, Threading};
use cxx_qt_lib::{QObjectMutPtr, QString};

use super::{
    End, Job, JobKind, JobPayload, LineRegistry, QList_QString, Reload, Verdict, append_line,
    busy_verdict, claim_for_job, keys, lock_state, logged_commands, mark_timeout_data,
    marks_cache_stale, plan_repo_verdict, progress_at, pump, qobject, record_history, reload_for,
    reloads_after_failure, set_label, settle, success_log_lines, tells_the_page,
};

impl qobject::JobBackend {
    /// Asks to stop; only before spawn.
    pub(super) fn cancel(self: Pin<&mut Self>) {
        if self.done || !self.cancellable {
            return;
        }
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Claim if needed.
    pub(super) fn begin_transaction(mut self: Pin<&mut Self>) -> bool {
        if !self.slot.claimed() && !claim_for_job(&self.slot) {
            settle(self.as_mut(), &busy_verdict());
            return false;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cancellable = true;
        }
        self.as_mut().cancellable_changed();
        true
    }

    /// Closes a job whose `begin` went unanswered.
    /// Runs after it; releases the slot.
    pub(super) fn rollback_transaction(mut self: Pin<&mut Self>) {
        if self.done {
            return;
        }
        let verdict = if self.cancelled {
            Verdict::of(End::Cancelled)
        } else {
            busy_verdict()
        };
        settle(self.as_mut(), &verdict);
    }

    /// Process exists: cancels are a no-op now.
    pub(super) fn mark_spawned(mut self: Pin<&mut Self>) {
        if !self.cancellable {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cancellable = false;
        }
        self.as_mut().cancellable_changed();
        set_label(self.as_mut(), keys::WORKING, "");
    }

    /// Deadline passed; still running.
    pub(super) fn mark_timed_out(mut self: Pin<&mut Self>) {
        if self.done {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            mark_timeout_data(data);
        }
        self.as_mut().label_key_changed();
        self.as_mut().label_arg_changed();
        append_line(self.as_ref(), "kxbps: timeout reached; still running");
    }

    /// Copies every untaken line into `pendingLines`.
    /// Registry drops each entry as copied.
    pub(super) fn publish_lines(mut self: Pin<&mut Self>, lines: &LineRegistry) {
        let mut shown = QList_QString::default();
        while let Some(line) = lines.take_first() {
            {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                data.last_line = line.clone();
                // A lock line raises the flag.
                lock_state(&mut data.waiting_for_lock, &line);
            }
            shown.append(QString::from(line.as_str()));
        }
        if shown.is_empty() {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.pending_lines = shown;
        }
    }

    /// Moves `pendingLines` into the log model.
    pub(super) fn flush_pending(mut self: Pin<&mut Self>) {
        let shown = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            std::mem::take(&mut data.pending_lines)
        };
        for line in shown.iter() {
            append_line(self.as_ref(), &line.to_string());
        }
    }

    /// 250 ms pass: shows new lines only.
    pub(super) fn tick(mut self: Pin<&mut Self>, elapsed_ms: i64) -> bool {
        self.as_mut().flush_pending();
        if self.done || self.cancellable {
            return true;
        }
        let progress = progress_at(elapsed_ms);
        if self.progress != progress {
            {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                data.progress = progress;
            }
            self.as_mut().progress_changed();
        }
        true
    }

    /// Process gone; record result and apply.
    pub(super) fn finish(mut self: Pin<&mut Self>, outcome_json: &QString) {
        if self.done {
            // A rollback closed it; ignore late finishes.
            return;
        }
        let end: End = serde_json::from_str(&outcome_json.to_string()).unwrap_or(End::Cancelled);
        self.as_mut().flush_pending();
        // A spawn-time cancel shows as a cancel.
        let end = if self.cancelled { End::Cancelled } else { end };
        // The worker queues onto the GUI thread.
        let owner = unsafe { QObjectMutPtr::from_raw(self.owner_addr as *mut QObject) };
        let detail = self.last_line.to_string();
        let verdict = match end {
            End::Exit { code } => {
                let from_repo = match self.kind {
                    JobKind::Plan => self
                        .repo
                        .as_ref()
                        .and_then(|repo| plan_repo_verdict(code, repo)),
                    _ => None,
                };
                from_repo.unwrap_or_else(|| {
                    let url = self.mirror.as_deref().unwrap_or("");
                    self.kind.verdict(code, &detail, url)
                })
            }
            other => Verdict::of(other),
        };
        record_history(self.as_ref().rust(), &verdict);
        if !owner.as_ptr().is_null() {
            qobject::installed_history_landed(owner);
        }
        let progress = if verdict.applied() {
            100
        } else {
            self.progress
        };
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.progress = progress;
        }
        self.as_mut().progress_changed();
        let subject = self.mirror.as_deref().unwrap_or("");
        for line in success_log_lines(self.kind, subject, self.item_count(), &verdict) {
            append_line(self.as_ref(), &line);
        }
        if marks_cache_stale(self.kind) && !owner.as_ptr().is_null() {
            qobject::installed_cache_stale(owner);
        }
        settle(self.as_mut(), &verdict);
        if verdict.applied() {
            match reload_for(self.kind) {
                Reload::Hold => {
                    if !owner.as_ptr().is_null() {
                        qobject::installed_hold_landed(owner);
                    }
                }
                Reload::Repository => {
                    if !owner.as_ptr().is_null() {
                        qobject::installed_repo_extra_landed(owner);
                    }
                }
                Reload::Sync => {
                    if !owner.as_ptr().is_null() {
                        qobject::installed_sync_landed(owner);
                    }
                }
                Reload::Plan => {
                    let items = QString::from(self.items_json.as_str());
                    qobject::installed_apply_plan(owner, &items);
                }
                Reload::None => {}
            }
        }
        // Partial disable may still remove package.
        if !verdict.applied() && reloads_after_failure(self.kind) && !owner.as_ptr().is_null() {
            qobject::installed_repo_extra_landed(owner);
        }
        // Landing always clears busy.
        if tells_the_page(self.kind) && !owner.as_ptr().is_null() {
            qobject::installed_mirror_job_landed(owner);
        }
    }

    /// Claim and start.
    pub(super) fn start(
        mut self: Pin<&mut Self>,
        payload_json: &cxx_qt_lib::QString,
        owner: QObjectMutPtr,
        log_model: QObjectMutPtr,
    ) -> bool {
        let payload: JobPayload =
            serde_json::from_str(&payload_json.to_string()).unwrap_or_default();
        if self.commands().is_empty() {
            settle(self.as_mut(), &Verdict::of(End::Cancelled));
            return true;
        }
        // Claim before the worker exists.
        if !claim_for_job(&self.slot) {
            return false;
        }
        let commands = self.commands().to_vec();
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.started_at = crate::installed_backend::now_ms();
        }
        let items_json =
            serde_json::to_string(&payload.items).unwrap_or_else(|_| String::from("[]"));

        let self_ptr = unsafe {
            QObjectMutPtr::from_raw(
                <qobject::JobBackend as Upcast<cxx_qt::QObject>>::upcast_ptr(&*self).cast_mut(),
            )
        };
        // Transactions share the owner's log, so copy
        // lines stay above the transaction output.
        let lines = if log_model.as_ptr().is_null() {
            qobject::create_log_model(self_ptr)
        } else {
            log_model
        };
        let registry = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.lines = lines;
            data.owner_addr = owner.as_mut_ptr() as usize;
            data.items_json = items_json;
            Arc::clone(&data.registry)
        };

        // Claimed first: refusals log nothing.
        for line in logged_commands(self.kind, &commands) {
            append_line(self.as_ref(), &line);
        }
        set_label(self.as_mut(), keys::START, "");
        self.as_mut().progress_changed();

        let thread = self.qt_thread();
        let job = Arc::new(Job::new(
            thread,
            self.cancel_flag(),
            Arc::new(AtomicBool::new(false)),
            registry,
        ));

        std::thread::spawn(move || {
            if !job.begin() {
                return;
            }
            pump(job, &commands, crate::xbps_bridge::run_streaming);
        });
        true
    }
}
