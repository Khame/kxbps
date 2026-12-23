// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mirror backend repository, apply, and probe-result methods.

use std::pin::Pin;
use std::sync::atomic::Ordering;

use cxx_qt::casting::Upcast;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QObjectMutPtr, QString};
use kxbps_core::repository_edit::KeyImport;
use kxbps_core::{RepoProbe, check_probe_url};

use crate::mirror_model::STATE_OK;

use super::probe::{batch_complete, repo_probe};
use super::qobject;

impl qobject::MirrorBackend {
    /// Probe; verdict names URL.
    pub(super) fn probe_repository(mut self: Pin<&mut Self>, url: &cxx_qt_lib::QString) {
        let url = url.to_string();
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            if data.repo_probe_busy || data.apply_busy {
                return;
            }
            data.repo_probe_busy = true;
            data.repo_probe_key = QString::from("");
            data.repo_probe_url = QString::from(url.as_str());
            data.repo_key_signed_by = QString::from("");
            data.repo_key_fingerprint = QString::from("");
            data.repo_approval.revoke();
            data.repo_probe_ok = false;
        }
        self.as_mut().repo_probe_busy_changed();
        self.as_mut().repo_probe_key_changed();
        self.as_mut().repo_probe_url_changed();
        self.as_mut().repo_key_signed_by_changed();
        self.as_mut().repo_key_fingerprint_changed();
        self.as_mut().repo_probe_ok_changed();

        if let Err(error) = check_probe_url(&url) {
            self.as_mut()
                .apply_repo_probe_result(error.key(), &url, false, None);
            return;
        }
        if !url.starts_with("https://") {
            self.as_mut()
                .apply_repo_probe_result("plainHttp", &url, false, None);
            return;
        }

        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let handle = qobject::probe_batch_begin();
            let verdict = repo_probe(&url, handle);
            qobject::probe_batch_end(handle);
            if let Some((verdict, key)) = verdict {
                thread
                    .queue(move |backend| {
                        backend.apply_repo_probe_result(
                            verdict.key(),
                            &url,
                            verdict == RepoProbe::Ok,
                            key.as_ref(),
                        )
                    })
                    .ok();
            }
        });
    }

    pub(super) fn apply_repo_probe_result(
        mut self: Pin<&mut Self>,
        error_key: &str,
        url: &str,
        ok: bool,
        key: Option<&KeyImport>,
    ) {
        let (signed_by, fingerprint) = match key {
            Some(key) if ok => (key.signed_by.as_str(), key.fingerprint.as_str()),
            _ => ("", ""),
        };
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.repo_probe_busy = false;
        data.repo_probe_key = QString::from(error_key);
        data.repo_probe_url = QString::from(url);
        data.repo_key_signed_by = QString::from(signed_by);
        data.repo_key_fingerprint = QString::from(fingerprint);
        if ok {
            data.repo_approval.grant(url);
        } else {
            data.repo_approval.revoke();
        }
        data.repo_probe_ok = data.repo_approval.granted();
        self.as_mut().repo_probe_busy_changed();
        self.as_mut().repo_probe_key_changed();
        self.as_mut().repo_probe_url_changed();
        self.as_mut().repo_key_signed_by_changed();
        self.as_mut().repo_key_fingerprint_changed();
        self.as_mut().repo_probe_ok_changed();
    }

    pub(super) fn remove_repository(
        mut self: Pin<&mut Self>,
        file: &cxx_qt_lib::QString,
    ) -> QObjectMutPtr {
        let value = file.to_string();
        // Main repository canot be removed.
        if crate::repo_extras::is_main_repository(&self.config_path, &value) {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        self.as_mut().start_repo_job("remove", &value)
    }

    /// Installs or removes one offficial repository package.
    pub(super) fn toggle_repo_extra(
        mut self: Pin<&mut Self>,
        id: &cxx_qt_lib::QString,
        on: bool,
    ) -> QObjectMutPtr {
        let wanted = id.to_string();
        let Some(extra) = self.extras.iter().find(|extra| extra.id == wanted).cloned() else {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        };
        // Unusable repository yields no job.
        let Some(wanted_on) = crate::repo_extras::action(&extra) else {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        };
        if wanted_on != on {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let owner = self.owner;
        if owner.as_ptr().is_null() || !crate::job_backend::repo_edit_allowed(self.apply_busy) {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let payload = if on {
            crate::job_backend::repo_extra_install_payload_json(&extra.package)
        } else {
            crate::job_backend::repo_extra_disable_payload_json(&extra.id)
        };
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
            return job;
        }
        let backend = unsafe {
            QObjectMutPtr::from_raw(
                <qobject::MirrorBackend as Upcast<cxx_qt::QObject>>::upcast_ptr(&*self).cast_mut(),
            )
        };
        qobject::installed_watch_mirror_job(owner, backend);
        job
    }

    /// Confirmed add with the key fingerprint.
    pub(super) fn confirm_repository_key(
        mut self: Pin<&mut Self>,
        url: &cxx_qt_lib::QString,
        fingerprint: &cxx_qt_lib::QString,
    ) -> QObjectMutPtr {
        let url = url.to_string();
        let fingerprint = fingerprint.to_string();
        if url.is_empty() || !kxbps_core::repository_edit::valid_fingerprint(&fingerprint) {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let payload = crate::job_backend::repo_key_payload_json(&url, &fingerprint);
        self.as_mut().start_repo_payload(payload)
    }

    /// One privileged edit; shares the apply slot.
    pub(super) fn start_repo_job(
        mut self: Pin<&mut Self>,
        verb: &str,
        value: &str,
    ) -> QObjectMutPtr {
        if value.is_empty() {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let payload = crate::job_backend::repo_payload_json(verb, value);
        self.as_mut().start_repo_payload(payload)
    }

    /// Starts one helper job; shares the apply slot.
    fn start_repo_payload(mut self: Pin<&mut Self>, payload: String) -> QObjectMutPtr {
        let owner = self.owner;
        if owner.as_ptr().is_null() || !crate::job_backend::repo_edit_allowed(self.apply_busy) {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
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
            return job;
        }
        let backend = unsafe {
            QObjectMutPtr::from_raw(
                <qobject::MirrorBackend as Upcast<cxx_qt::QObject>>::upcast_ptr(&*self).cast_mut(),
            )
        };
        qobject::installed_watch_mirror_job(owner, backend);
        job
    }

    /// Clears apply state, re-reads system.
    pub(super) fn finish_apply(mut self: Pin<&mut Self>) {
        let moved = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let moved = data.apply_state.finish();
            data.apply_busy = data.apply_state.is_busy();
            moved
        };
        if moved {
            self.as_mut().apply_busy_changed();
        }
        self.as_mut().refresh_system();
    }

    /// Applies batch result, advances countter.
    pub(super) fn apply_probe_result(
        mut self: Pin<&mut Self>,
        row: i32,
        batch: u64,
        state_key: &cxx_qt_lib::QString,
        latency_ms: u32,
        error_key: &cxx_qt_lib::QString,
    ) {
        if self.batch.load(Ordering::SeqCst) != batch {
            return;
        }
        self.write_row(row, state_key, latency_ms, error_key);
        self.as_mut().record_probe_verdict(row, state_key);
        self.log_probe_result(
            row,
            &state_key.to_string(),
            latency_ms,
            &error_key.to_string(),
        );

        let done = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.finished_count = data.finished_count.saturating_add(1);
            // Batch size, not list size.
            let done = batch_complete(data.finished_count, data.batch_total);
            if done {
                data.probing = false;
            }
            done
        };
        self.as_mut().finished_count_changed();
        if done {
            self.as_mut().probing_changed();
            self.as_mut().probe_finished();
        }
    }

    /// Single-mirror result; counters untouched.
    pub(super) fn apply_single_result(
        mut self: Pin<&mut Self>,
        row: i32,
        state_key: &cxx_qt_lib::QString,
        latency_ms: u32,
        error_key: &cxx_qt_lib::QString,
    ) {
        self.write_row(row, state_key, latency_ms, error_key);
        self.as_mut().record_probe_verdict(row, state_key);
    }

    /// Records last verdict for row.
    pub(super) fn record_probe_verdict(
        mut self: Pin<&mut Self>,
        row: i32,
        state_key: &cxx_qt_lib::QString,
    ) {
        let url = usize::try_from(row)
            .ok()
            .and_then(|row| self.mirrors.get(row))
            .map(|mirror| mirror.url.clone());
        let Some(url) = url else {
            return;
        };
        let answered = state_key.to_string() == STATE_OK;
        Pin::get_mut(self.as_mut().rust_mut())
            .verdicts
            .record(&url, answered);
    }

    /// Ends batch stopped before last row.
    pub(super) fn finish_cancelled(mut self: Pin<&mut Self>, batch: u64) {
        if self.batch.load(Ordering::SeqCst) != batch {
            return;
        }
        let model = self.model;
        if !model.as_ptr().is_null() {
            qobject::mirror_model_finish_running(model);
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            if !data.probing {
                return;
            }
            data.probing = false;
        }
        self.as_mut().probing_changed();
        self.as_mut().probe_finished();
    }

    /// Appends a line to session log.
    pub(super) fn log_line(&self, line: &str) {
        let owner = self.owner;
        if owner.as_ptr().is_null() {
            return;
        }
        qobject::installed_check_log_append(owner, &QString::from(line));
    }

    /// One request and answer for drawer.
    pub(super) fn log_probe_result(
        &self,
        row: i32,
        state_key: &str,
        latency_ms: u32,
        error_key: &str,
    ) {
        let Some(mirror) = usize::try_from(row)
            .ok()
            .and_then(|row| self.mirrors.get(row))
        else {
            return;
        };
        // Commad line plus probe result.
        let request =
            kxbps_core::format::logged_command(&[String::from("HEAD"), String::from(&mirror.url)]);
        let line = if error_key.is_empty() {
            format!("{request} -> {}, {} ms", state_key, latency_ms)
        } else {
            format!("{request} -> {}, {}", state_key, error_key)
        };
        self.log_line(&line);
    }

    /// Writes row into model, if present.
    pub(super) fn write_row(
        &self,
        row: i32,
        state_key: &cxx_qt_lib::QString,
        latency_ms: u32,
        error_key: &cxx_qt_lib::QString,
    ) {
        let model = self.model;
        if model.as_ptr().is_null() {
            return;
        }
        qobject::mirror_model_set_result(model, row, state_key, latency_ms, error_key);
    }
}
