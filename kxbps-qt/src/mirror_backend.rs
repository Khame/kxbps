// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mirror view backend: model, selection, probes.

#[cfg(test)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};

use cxx_qt::casting::Upcast;

use cxx_qt::CxxQtType;
use cxx_qt_lib::{QObjectMutPtr, QString, QStringList};
use kxbps_core::mirror_config::SYSTEM_CONFIG_PATH;
use kxbps_core::{MirrorInfo, ProbeError, RepoApproval, load_catalog};

#[cfg(test)]
use kxbps_core::DEFAULT_MIRROR;

use crate::mirror_model::{STATE_FAIL, STATE_OK};
use crate::mirror_system::{SystemState, production_invoke};

#[path = "mirror_backend/probe.rs"]
mod probe;
pub use probe::{
    HELPER_PATH, HelperState, POLICY_PATH, ProbeVerdicts, REPO_HELPER_PATH, helper_state,
    is_selectable_mirror,
};

#[cfg(test)]
use kxbps_core::check_probe_url;
#[cfg(test)]
use probe::{batch_complete, batch_total, row_of, row_targets};

#[path = "mirror_backend/system.rs"]
mod system;

#[path = "mirror_backend/repo.rs"]
mod repo;

/// xbps current-repository config file.
pub const SYSTEM_CONFIG: &str = SYSTEM_CONFIG_PATH;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qobjectmutptr.h");
        type QObjectMutPtr = cxx_qt_lib::QObjectMutPtr;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        // Model factory and probe transport.
        include!("mirror_shim.h");

        #[cxx_name = "kxbps_create_mirror_model"]
        fn create_mirror_model(parent: QObjectMutPtr) -> QObjectMutPtr;

        #[cxx_name = "kxbps_mirror_model_set_catalog"]
        fn mirror_model_set_catalog(model: QObjectMutPtr, rows_json: &QString);

        #[cxx_name = "kxbps_mirror_model_set_all_running"]
        fn mirror_model_set_all_running(model: QObjectMutPtr);

        /// Marks visible rows running.
        #[cxx_name = "kxbps_mirror_model_set_visible_running"]
        fn mirror_model_set_visible_running(model: QObjectMutPtr);

        /// Visible source rows, JSON array.
        #[cxx_name = "kxbps_mirror_model_visible_rows"]
        fn mirror_model_visible_rows(model: QObjectMutPtr) -> QString;

        #[cxx_name = "kxbps_mirror_model_finish_running"]
        fn mirror_model_finish_running(model: QObjectMutPtr);

        #[cxx_name = "kxbps_mirror_model_set_result"]
        fn mirror_model_set_result(
            model: QObjectMutPtr,
            row: i32,
            state_key: &QString,
            latency_ms: u32,
            error_key: &QString,
        );

        #[cxx_name = "kxbps_probe_batch_begin"]
        fn probe_batch_begin() -> usize;

        #[cxx_name = "kxbps_probe_batch_end"]
        fn probe_batch_end(handle: usize);

        #[cxx_name = "kxbps_probe_head"]
        fn probe_head(handle: usize, url: &QString, timeout_ms: u32) -> i32;

        #[cxx_name = "kxbps_probe_repodata"]
        fn probe_repodata(
            handle: usize,
            url: &QString,
            timeout_ms: u32,
            sink: &QString,
            max_bytes: u64,
            status: &mut i32,
            flags: &mut i32,
        ) -> i32;

        // True while shutting down.
        #[cxx_name = "kxbps_probe_shutdown_requested"]
        fn probe_shutdown_requested() -> bool;

        // Store owner liives in installed backend.
        include!("backend_shim.h");

        #[cxx_name = "kxbps_installed_mirror"]
        fn installed_mirror(owner: QObjectMutPtr) -> QString;

        #[cxx_name = "kxbps_installed_set_mirror"]
        fn installed_set_mirror(owner: QObjectMutPtr, url: &QString);

        // Probe lines go to the session log.
        #[cxx_name = "kxbps_installed_check_log_append"]
        fn installed_check_log_append(owner: QObjectMutPtr, line: &QString);

        /// Shared session log for all jobs.
        #[cxx_name = "kxbps_installed_check_log"]
        fn installed_check_log(owner: QObjectMutPtr) -> QObjectMutPtr;

        // The one mirror-job entry point.
        #[cxx_name = "kxbps_start_mirror_job"]
        fn start_mirror_job(
            owner: QObjectMutPtr,
            payload_json: &QString,
            log_model: QObjectMutPtr,
        ) -> QObjectMutPtr;

        // Registers the waiting mirror backend.
        #[cxx_name = "kxbps_installed_watch_mirror_job"]
        fn installed_watch_mirror_job(owner: QObjectMutPtr, backend: QObjectMutPtr);

        // Forget waiter before backend teardown.
        #[cxx_name = "kxbps_installed_unwatch_mirror_job"]
        fn installed_unwatch_mirror_job(owner: QObjectMutPtr);
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QObjectMutPtr, model, READ, CONSTANT)]
        #[qproperty(QObjectMutPtr, owner, READ, WRITE = set_owner, NOTIFY)]
        #[qproperty(QString, current_mirror, READ, WRITE = set_current_mirror, NOTIFY)]
        #[qproperty(bool, probing, READ, NOTIFY)]
        #[qproperty(i32, finished_count, READ, NOTIFY)]
        /// Refused selecion key; empty on success.
        #[qproperty(QString, current_mirror_error, READ, NOTIFY)]
        /// Mirror apply refusal reason.
        #[qproperty(QString, apply_refusal, READ, NOTIFY)]
        /// Base URL from the system config.
        #[qproperty(QString, system_mirror, READ, NOTIFY)]
        /// Resolved URL including repository tail.
        #[qproperty(QString, system_repository, READ, NOTIFY)]
        /// Unreadable-config error key.
        #[qproperty(QString, system_mirror_error, READ, NOTIFY)]
        /// The arguments of `systemMirrorError`, in `%1…` order.
        #[qproperty(QStringList, system_mirror_error_args, READ, NOTIFY)]
        /// Repository rows as JSON.
        #[qproperty(QString, system_repos, READ, NOTIFY)]
        /// Repositories page rows, JSON.
        #[qproperty(QString, repo_rows, READ, NOTIFY)]
        /// Number of repositories xbps reads.
        #[qproperty(i32, repo_count, READ, NOTIFY)]
        /// Selection differs from system mirror.
        #[qproperty(bool, pending, READ, NOTIFY)]
        /// A system read is in flight.
        #[qproperty(bool, system_loading, READ, NOTIFY)]
        /// Apply job running; slot refuses another.
        #[qproperty(bool, apply_busy, READ, NOTIFY)]
        /// Helper and polkit action installed.
        #[qproperty(bool, helper_ready, READ, CONSTANT)]
        /// Helper error key, empty when ready.
        #[qproperty(QString, helper_error_key, READ, CONSTANT)]
        /// Repository helper and policy installed.
        #[qproperty(bool, repo_helper_ready, READ, CONSTANT)]
        /// Mirror helper path, for messages.
        #[qproperty(QString, helper_path, READ, CONSTANT)]
        /// The repository helper this binary drives.
        #[qproperty(QString, repo_helper_path, READ, CONSTANT)]
        #[qproperty(QString, repo_helper_error_key, READ, CONSTANT)]
        #[qproperty(bool, repo_probe_busy, READ, NOTIFY)]
        /// Last verdict key.
        #[qproperty(QString, repo_probe_key, READ, NOTIFY)]
        /// Verdict URL.
        #[qproperty(QString, repo_probe_url, READ, NOTIFY)]
        /// One-use approval.
        #[qproperty(bool, repo_probe_ok, READ, NOTIFY)]
        /// Unknown key signer from the probe.
        #[qproperty(QString, repo_key_signed_by, READ, NOTIFY)]
        /// Unknown key fingerprint from the probe.
        #[qproperty(QString, repo_key_fingerprint, READ, NOTIFY)]
        type MirrorBackend = super::MirrorBackendRust;

        #[qinvokable]
        fn probe_all(self: Pin<&mut MirrorBackend>);

        /// Re-reads `00-repository-main.conf` and `xbps-query -L` without root.
        #[qinvokable]
        fn refresh_system(self: Pin<&mut MirrorBackend>);

        /// Starts privileged apply; null when refused.
        #[qinvokable]
        fn apply_system_mirror(self: Pin<&mut MirrorBackend>) -> QObjectMutPtr;

        /// Adds repository; null when refused.
        #[qinvokable]
        fn add_repository(self: Pin<&mut MirrorBackend>, url: &QString) -> QObjectMutPtr;

        /// Adds repository with the confirmed key.
        #[qinvokable]
        fn confirm_repository_key(
            self: Pin<&mut MirrorBackend>,
            url: &QString,
            fingerprint: &QString,
        ) -> QObjectMutPtr;

        /// Probe; `Ok` sets it.
        #[qinvokable]
        fn probe_repository(self: Pin<&mut MirrorBackend>, url: &QString);

        /// Removes repository file via helper.
        #[qinvokable]
        fn remove_repository(self: Pin<&mut MirrorBackend>, file: &QString) -> QObjectMutPtr;

        /// Toggles official repository package.
        #[qinvokable]
        fn toggle_repo_extra(
            self: Pin<&mut MirrorBackend>,
            id: &QString,
            on: bool,
        ) -> QObjectMutPtr;

        /// Apply job ended.
        fn finish_apply(self: Pin<&mut MirrorBackend>);

        /// Emitted after each probe batch.
        #[qsignal]
        fn probe_finished(self: Pin<&mut MirrorBackend>);

        fn set_owner(self: Pin<&mut MirrorBackend>, value: QObjectMutPtr);

        fn set_current_mirror(self: Pin<&mut MirrorBackend>, value: QString);

        // Transport-only: QML must not write results.
        fn apply_probe_result(
            self: Pin<&mut MirrorBackend>,
            row: i32,
            batch: u64,
            state_key: &QString,
            latency_ms: u32,
            error_key: &QString,
        );

        fn apply_single_result(
            self: Pin<&mut MirrorBackend>,
            row: i32,
            state_key: &QString,
            latency_ms: u32,
            error_key: &QString,
        );

        // Ends batch early, resets unanswered rows.
        fn finish_cancelled(self: Pin<&mut MirrorBackend>, batch: u64);
    }

    impl cxx_qt::Constructor<()> for MirrorBackend {}
    impl cxx_qt::Threading for MirrorBackend {}
}

/// One probe result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeOutcome {
    /// `ok` or `fail`.
    pub state_key: &'static str,
    /// Milliseconds for an `ok` outcome, `0` otherwise.
    pub latency_ms: u32,
    /// Core key for a failed probe.
    pub error_key: &'static str,
}

impl ProbeOutcome {
    /// Maps transport code; None on shutdown.
    pub fn classify(code: i32, latency_ms: u32) -> Option<Self> {
        match code {
            0 => Some(Self {
                state_key: STATE_OK,
                latency_ms,
                error_key: "",
            }),
            1 => Some(Self {
                state_key: STATE_FAIL,
                latency_ms: 0,
                error_key: ProbeError::Timeout.key(),
            }),
            3 => None,
            _ => Some(Self {
                state_key: STATE_FAIL,
                latency_ms: 0,
                error_key: ProbeError::NoResponse.key(),
            }),
        }
    }

    /// Outcome for a never-sent request.
    pub fn refused(error: ProbeError) -> Self {
        Self {
            state_key: STATE_FAIL,
            latency_ms: 0,
            error_key: error.key(),
        }
    }
}

/// Apply slot state, testable witohut QObject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApplyState {
    busy: bool,
}

impl ApplyState {
    /// Records a created or refused job.
    pub fn start(&mut self, created: bool) -> bool {
        if !created || self.busy {
            return false;
        }
        self.busy = true;
        true
    }

    /// The job ended, whatever its outcome.
    pub fn finish(&mut self) -> bool {
        let was_busy = self.busy;
        self.busy = false;
        was_busy
    }

    pub const fn is_busy(&self) -> bool {
        self.busy
    }
}

/// Rust side of [`qobject::MirrorBackend`].
pub struct MirrorBackendRust {
    /// Child model, owned by Qt.
    model: QObjectMutPtr,
    /// Store owner.
    owner: QObjectMutPtr,
    /// Rows' catalogue: packaged file or fallback.
    mirrors: Vec<MirrorInfo>,
    current_mirror: QString,
    /// Last verdict per URL.
    verdicts: ProbeVerdicts,
    probing: bool,
    finished_count: i32,
    /// Expected results: visible rows only.
    batch_total: i32,
    /// Batch generation; stale results dropped.
    batch: Arc<AtomicU64>,
    /// Cancels batch on detach.
    cancel: Arc<AtomicBool>,
    /// System half: /etc/xbps.d and xbps-query.
    system: SystemState,
    /// QML copies of system state.
    system_mirror: QString,
    system_repository: QString,
    system_mirror_error: QString,
    system_mirror_error_args: QStringList,
    system_repos: QString,
    repo_rows: QString,
    repo_count: i32,
    /// Extras as values, for jobs.
    extras: Vec<crate::repo_extras::RepoExtra>,
    /// Selection differs from xbps stte.
    pending: bool,
    current_mirror_error: QString,
    apply_refusal: QString,
    system_loading: bool,
    /// One apply at a time.
    apply_state: ApplyState,
    /// Busy flag for QML proprety.
    apply_busy: bool,
    repo_probe_busy: bool,
    repo_probe_key: QString,
    repo_probe_url: QString,
    /// For the qproperty.
    repo_probe_ok: bool,
    repo_key_signed_by: QString,
    repo_key_fingerprint: QString,
    /// One-use approval.
    repo_approval: RepoApproval,
    /// Helper and polkit action present.
    helper_ready: bool,
    /// Helper error key.
    helper_error_key: QString,
    /// Repository helper and policy present.
    repo_helper_ready: bool,
    /// Repository helper error key.
    repo_helper_error_key: QString,
    /// Helper paths for messages.
    helper_path: QString,
    repo_helper_path: QString,
    /// System-read generation; newest wins.
    system_generation: Arc<AtomicU64>,
    /// System-read transport; tests inject fake.
    invoke: crate::xbps_snapshot::SharedInvoke,
    /// System config path; tests override.
    config_path: std::path::PathBuf,
}

impl Default for MirrorBackendRust {
    /// Pre-initialize default; model still null.
    fn default() -> Self {
        let helpers = kxbps_core::transaction::HelperPaths::resolve(
            &std::env::current_exe().unwrap_or_default(),
        );
        let helper = helper_state(&helpers.mirror, Path::new(POLICY_PATH));
        let repo_helper = helper_state(&helpers.repo, Path::new(POLICY_PATH));
        Self {
            model: unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) },
            owner: unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) },
            mirrors: Vec::new(),
            current_mirror: QString::from(""),
            verdicts: ProbeVerdicts::default(),
            probing: false,
            finished_count: 0,
            batch_total: 0,
            batch: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            system: SystemState::default(),
            system_mirror: QString::from(""),
            system_repository: QString::from(""),
            system_mirror_error: QString::from(""),
            system_mirror_error_args: QStringList::default(),
            system_repos: QString::from("[]"),
            repo_rows: QString::from("[]"),
            repo_count: 0,
            extras: Vec::new(),
            pending: false,
            current_mirror_error: QString::from(""),
            apply_refusal: QString::from(""),
            system_loading: false,
            apply_state: ApplyState::default(),
            apply_busy: false,
            repo_probe_busy: false,
            repo_probe_key: QString::from(""),
            repo_probe_url: QString::from(""),
            repo_probe_ok: false,
            repo_key_signed_by: QString::from(""),
            repo_key_fingerprint: QString::from(""),
            repo_approval: RepoApproval::default(),
            helper_ready: helper.ready(),
            helper_error_key: QString::from(helper.key()),
            repo_helper_ready: repo_helper.ready(),
            repo_helper_error_key: QString::from(repo_helper.key()),
            helper_path: QString::from(helpers.mirror.display().to_string()),
            repo_helper_path: QString::from(helpers.repo.display().to_string()),
            system_generation: Arc::new(AtomicU64::new(0)),
            invoke: production_invoke(),
            config_path: std::path::PathBuf::from(SYSTEM_CONFIG),
        }
    }
}

/// Copies system state into QML fields.
fn adopt_system(data: &mut MirrorBackendRust) {
    data.system_mirror = QString::from(data.system.system_mirror.as_str());
    data.system_repository = QString::from(data.system.current_url.as_str());
    data.system_mirror_error = QString::from(data.system.error_key);
    data.system_mirror_error_args = data
        .system
        .error_args
        .iter()
        .map(|arg| QString::from(arg.as_str()))
        .collect::<QStringList>();
    data.system_repos = QString::from(data.system.repos_json.as_str());
    data.extras = data.system.extras.clone();
    data.repo_rows = QString::from(data.system.repo_rows_json.as_str());
    data.repo_count = i32::try_from(data.system.repo_count).unwrap_or(i32::MAX);
    data.pending = data.system.pending(&data.current_mirror.to_string());
}

impl cxx_qt::Initialize for qobject::MirrorBackend {
    /// Creates model before QML binds.
    fn initialize(mut self: Pin<&mut Self>) {
        let parent = unsafe {
            QObjectMutPtr::from_raw(
                <qobject::MirrorBackend as Upcast<cxx_qt::QObject>>::upcast_ptr(&*self).cast_mut(),
            )
        };
        let mirrors = load_catalog();
        let model = qobject::create_mirror_model(parent);
        let rows_json = serde_json::to_string(&mirrors).unwrap_or_else(|_| String::from("[]"));
        qobject::mirror_model_set_catalog(model, &QString::from(rows_json.as_str()));
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.mirrors = mirrors;
        data.model = model;
    }
}

/// Mirror apply refusal reason.
fn set_apply_refusal(mut self_: Pin<&mut qobject::MirrorBackend>, reason: &str) {
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.apply_refusal = QString::from(reason);
    }
    self_.as_mut().apply_refusal_changed();
}

impl qobject::MirrorBackend {
    fn add_repository(mut self: Pin<&mut Self>, url: &cxx_qt_lib::QString) -> QObjectMutPtr {
        let value = url.to_string();
        let mut approval = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            std::mem::take(&mut data.repo_approval)
        };
        let mut job = unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        // Approved URL, shared slot.
        let started = crate::job_backend::start_repository_write(&mut approval, &value, |url| {
            job = self.as_mut().start_repo_job("add", url);
            !job.as_ptr().is_null()
        });
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.repo_approval = approval;
            data.repo_probe_ok = data.repo_approval.granted();
        }
        self.as_mut().repo_probe_ok_changed();
        if started {
            job
        } else {
            unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) }
        }
    }
}

#[cfg(test)]
#[path = "mirror_backend/tests.rs"]
mod tests;
