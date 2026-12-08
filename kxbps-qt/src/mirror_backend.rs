// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mirror view backend: model, selection, probes.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use cxx_qt::casting::Upcast;
use std::collections::HashSet;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QObjectMutPtr, QString, QStringList};
use kxbps_core::mirror_config::{SYSTEM_CONFIG_PATH, check_base_url};
use kxbps_core::{
    DEFAULT_MIRROR, FetchOutcome, FetchSignals, MirrorInfo, PROBE_TIMEOUT_MS, ProbeError,
    REPO_MAX_BYTES, REPO_PROBE_TIMEOUT_MS, RepoApproval, RepoProbe, check_probe_url, load_catalog,
    measure, probe_dir, probe_target, validate_repodata, verdict,
};

use crate::mirror_model::{STATE_FAIL, STATE_OK, STATE_RUNNING};
use crate::mirror_system::{SystemState, production_invoke, read_system_state};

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

        // Store owner lives in installed backend.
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
        /// Refused selection key; empty on success.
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
        type MirrorBackend = super::MirrorBackendRust;

        #[qinvokable]
        fn probe_all(self: Pin<&mut MirrorBackend>);

        #[qinvokable]
        fn probe_one(self: Pin<&mut MirrorBackend>, url: &QString);

        /// Re-reads `00-repository-main.conf` and `xbps-query -L` without root.
        #[qinvokable]
        fn refresh_system(self: Pin<&mut MirrorBackend>);

        /// Starts privileged apply; null when refused.
        #[qinvokable]
        fn apply_system_mirror(self: Pin<&mut MirrorBackend>) -> QObjectMutPtr;

        /// Adds repository; null when refused.
        #[qinvokable]
        fn add_repository(self: Pin<&mut MirrorBackend>, url: &QString) -> QObjectMutPtr;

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

/// Apply slot state, testable without QObject.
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
    /// Selection differs from xbps state.
    pending: bool,
    current_mirror_error: QString,
    apply_refusal: QString,
    system_loading: bool,
    /// One apply at a time.
    apply_state: ApplyState,
    /// Busy flag for QML property.
    apply_busy: bool,
    repo_probe_busy: bool,
    repo_probe_key: QString,
    repo_probe_url: QString,
    /// For the qproperty.
    repo_probe_ok: bool,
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
    /// Probes every mirror on a worker thread.
    fn probe_all(mut self: Pin<&mut Self>) {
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
        // Re-attach allows new batches.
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

    /// Probes one row's mirror.
    fn probe_one(self: Pin<&mut Self>, url: &cxx_qt_lib::QString) {
        let url = url.to_string();
        let Some(row) = row_of(&self.mirrors, &url) else {
            // Unlisted URL has no row.
            return;
        };
        let model = self.model;
        if model.as_ptr().is_null() {
            return;
        }
        qobject::mirror_model_set_result(
            model,
            row,
            &QString::from(STATE_RUNNING),
            0,
            &QString::from(""),
        );

        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let handle = qobject::probe_batch_begin();
            let outcome = probe_url(handle, &url);
            qobject::probe_batch_end(handle);
            // Cancelled probe returns row to idle.
            let outcome = outcome.unwrap_or(ProbeOutcome {
                state_key: crate::mirror_model::STATE_IDLE,
                latency_ms: 0,
                error_key: "",
            });
            thread
                .queue(move |backend| {
                    backend.apply_single_result(
                        row,
                        &QString::from(outcome.state_key),
                        outcome.latency_ms,
                        &QString::from(outcome.error_key),
                    );
                })
                .ok();
        });
    }

    /// Adopts saved mirror from store owner.
    fn set_owner(mut self: Pin<&mut Self>, value: QObjectMutPtr) {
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
    fn set_current_mirror(mut self: Pin<&mut Self>, value: QString) {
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
    fn refresh_system(mut self: Pin<&mut Self>) {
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
    fn finish_system(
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
    fn apply_system_mirror(mut self: Pin<&mut Self>) -> QObjectMutPtr {
        set_apply_refusal(self.as_mut(), "");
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

    /// Probe; verdict names URL.
    fn probe_repository(mut self: Pin<&mut Self>, url: &cxx_qt_lib::QString) {
        let url = url.to_string();
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            if data.repo_probe_busy || data.apply_busy {
                return;
            }
            data.repo_probe_busy = true;
            data.repo_probe_key = QString::from("");
            data.repo_probe_url = QString::from(url.as_str());
            data.repo_approval.revoke();
            data.repo_probe_ok = false;
        }
        self.as_mut().repo_probe_busy_changed();
        self.as_mut().repo_probe_key_changed();
        self.as_mut().repo_probe_url_changed();
        self.as_mut().repo_probe_ok_changed();

        if let Err(error) = check_probe_url(&url) {
            self.as_mut()
                .apply_repo_probe_result(error.key(), &url, false);
            return;
        }
        if !url.starts_with("https://") {
            self.as_mut()
                .apply_repo_probe_result("plainHttp", &url, false);
            return;
        }

        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let handle = qobject::probe_batch_begin();
            let verdict = repo_probe(&url, handle);
            qobject::probe_batch_end(handle);
            if let Some(verdict) = verdict {
                thread
                    .queue(move |backend| {
                        backend.apply_repo_probe_result(
                            verdict.key(),
                            &url,
                            verdict == RepoProbe::Ok,
                        )
                    })
                    .ok();
            }
        });
    }

    fn apply_repo_probe_result(mut self: Pin<&mut Self>, error_key: &str, url: &str, ok: bool) {
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.repo_probe_busy = false;
        data.repo_probe_key = QString::from(error_key);
        data.repo_probe_url = QString::from(url);
        if ok {
            data.repo_approval.grant(url);
        } else {
            data.repo_approval.revoke();
        }
        data.repo_probe_ok = data.repo_approval.granted();
        self.as_mut().repo_probe_busy_changed();
        self.as_mut().repo_probe_key_changed();
        self.as_mut().repo_probe_url_changed();
        self.as_mut().repo_probe_ok_changed();
    }

    fn remove_repository(mut self: Pin<&mut Self>, file: &cxx_qt_lib::QString) -> QObjectMutPtr {
        let value = file.to_string();
        // Main repository cannot be removed.
        if crate::repo_extras::is_main_repository(&self.config_path, &value) {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        self.as_mut().start_repo_job("remove", &value)
    }

    /// Installs or removes one official repository package.
    fn toggle_repo_extra(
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

    /// One privileged edit; shares the apply slot.
    fn start_repo_job(mut self: Pin<&mut Self>, verb: &str, value: &str) -> QObjectMutPtr {
        let owner = self.owner;
        if value.is_empty()
            || owner.as_ptr().is_null()
            || !crate::job_backend::repo_edit_allowed(self.apply_busy)
        {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let payload = crate::job_backend::repo_payload_json(verb, value);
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
    fn finish_apply(mut self: Pin<&mut Self>) {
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

    /// Applies batch result, advances counter.
    fn apply_probe_result(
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
    fn apply_single_result(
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
    fn record_probe_verdict(mut self: Pin<&mut Self>, row: i32, state_key: &cxx_qt_lib::QString) {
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
    fn finish_cancelled(mut self: Pin<&mut Self>, batch: u64) {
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
    fn log_line(&self, line: &str) {
        let owner = self.owner;
        if owner.as_ptr().is_null() {
            return;
        }
        qobject::installed_check_log_append(owner, &QString::from(line));
    }

    /// One request and answer for drawer.
    fn log_probe_result(&self, row: i32, state_key: &str, latency_ms: u32, error_key: &str) {
        let Some(mirror) = usize::try_from(row)
            .ok()
            .and_then(|row| self.mirrors.get(row))
        else {
            return;
        };
        // Command line plus probe result.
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
    fn write_row(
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

/// Verdicts: only answered mirrors apply.
#[derive(Default)]
pub struct ProbeVerdicts {
    answered: HashSet<String>,
}

impl ProbeVerdicts {
    fn record(&mut self, url: &str, answered: bool) {
        if answered {
            self.answered.insert(url.to_owned());
        } else {
            self.answered.remove(url);
        }
    }

    fn allows(&self, url: &str) -> bool {
        self.answered.contains(url)
    }
}

/// Row index for URL.
fn row_of(mirrors: &[MirrorInfo], url: &str) -> Option<i32> {
    mirrors
        .iter()
        .position(|mirror| mirror.url == url)
        .and_then(|row| i32::try_from(row).ok())
}

/// Whether URL may be selected.
pub fn is_selectable_mirror(mirrors: &[MirrorInfo], url: &str) -> bool {
    // Helper refuses plain HTTP.
    check_probe_url(url).is_ok()
        && (mirrors.iter().any(|mirror| mirror.url == url) || check_base_url(url).is_ok())
}

/// Expected batch result count.
fn batch_total(targets: &[(i32, String)]) -> i32 {
    i32::try_from(targets.len()).unwrap_or(i32::MAX)
}

/// Whether batch is complete.
fn batch_complete(finished: i32, total: i32) -> bool {
    finished >= total
}

/// Visible rows with URLs; index is identity.
fn row_targets(mirrors: &[MirrorInfo], visible: &[usize]) -> Vec<(i32, String)> {
    visible
        .iter()
        .filter_map(|row| Some((i32::try_from(*row).ok()?, mirrors.get(*row)?.url.clone())))
        .collect()
}

/// Probe: rule, transport, measurement.
fn probe_url(handle: usize, url: &str) -> Option<ProbeOutcome> {
    if let Err(error) = check_probe_url(url) {
        // Never requested: the row says why instead.
        return Some(ProbeOutcome::refused(error));
    }
    let start = Instant::now();
    let code = qobject::probe_head(
        handle,
        &QString::from(url),
        u32::try_from(PROBE_TIMEOUT_MS).unwrap_or(u32::MAX),
    );
    ProbeOutcome::classify(code, measure(start))
}

/// `xbps-uhelper arch`.
fn repo_arch() -> String {
    let arch = std::process::Command::new("xbps-uhelper")
        .arg("arch")
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|arch| !arch.is_empty());
    arch.unwrap_or_else(|| std::env::consts::ARCH.to_owned())
}

/// One repo probe.
fn repo_probe(url: &str, handle: usize) -> Option<RepoProbe> {
    let arch = repo_arch();
    let dir = match probe_dir() {
        Ok(dir) => dir,
        Err(_) => return Some(RepoProbe::Internal),
    };
    let sink = dir.join(format!("{arch}-repodata"));
    let mut status = 0;
    let mut flags = 0;
    let code = qobject::probe_repodata(
        handle,
        &QString::from(probe_target(url, &arch)),
        u32::try_from(REPO_PROBE_TIMEOUT_MS).unwrap_or(u32::MAX),
        &QString::from(sink.to_string_lossy().as_ref()),
        REPO_MAX_BYTES,
        &mut status,
        &mut flags,
    );
    let outcome = match code {
        0 => FetchSignals::from_flags(status, flags).outcome(),
        1 => FetchOutcome::NoResponse,
        _ => FetchOutcome::Io,
    };
    let result = if outcome == FetchOutcome::Downloaded {
        verdict(outcome, validate_repodata(&dir, &arch))
    } else {
        verdict(outcome, false)
    };
    let _ = std::fs::remove_dir_all(&dir);
    (result != RepoProbe::Shutdown).then_some(result)
}

/// Installed helper and polkit action.
pub use kxbps_core::transaction::MIRROR_APPLY_PATH as HELPER_PATH;

/// Repository helper for Repositories page.
pub use kxbps_core::transaction::REPO_APPLY_PATH as REPO_HELPER_PATH;
pub const POLICY_PATH: &str = "/usr/share/polkit-1/actions/io.github.khame.kxbps.policy";

/// Missing pieces for Apply to system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperState {
    /// Helper and policy installed.
    Ready,
    /// No helper at [`HELPER_PATH`].
    MissingHelper,
    /// The helper exists but cannot be executed.
    NotExecutable,
    /// Helper present, polkit action missing.
    MissingPolicy,
}

impl HelperState {
    /// True when apply can run.
    pub fn ready(self) -> bool {
        self == Self::Ready
    }

    /// Reason key; empty when ready.
    pub fn key(self) -> &'static str {
        match self {
            Self::Ready => "",
            Self::MissingHelper => "errorMirrorHelperMissing",
            Self::NotExecutable => "errorMirrorHelperNotExecutable",
            Self::MissingPolicy => "errorMirrorPolicyMissing",
        }
    }
}

/// Checks helper and policy files.
pub fn helper_state(helper: &Path, policy: &Path) -> HelperState {
    let metadata = match std::fs::metadata(helper) {
        Ok(metadata) => metadata,
        Err(_) => return HelperState::MissingHelper,
    };
    if !metadata.is_file() {
        return HelperState::MissingHelper;
    }
    if metadata.permissions().mode() & 0o111 == 0 {
        return HelperState::NotExecutable;
    }
    if !policy.is_file() {
        return HelperState::MissingPolicy;
    }
    HelperState::Ready
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::mirror_model::{MirrorModelRust, parse_catalog_json};
    use kxbps_core::builtin_mirrors;
    use kxbps_core::load_catalog_from;
    use kxbps_core::test_support::temp_dir;

    const CATALOG_A: &str = "\
Zulu|https://zulu.example/voidlinux/|EU|Zululand|1
Alpha|https://alpha.example/voidlinux/|NA|Alphaland|2
Mike|https://mike.example/voidlinux/|EU|Mikeland|2
";

    const CATALOG_B: &str = "\
Delta|https://delta.example/voidlinux/|AS|Deltaland|1
Epsilon|https://epsilon.example/voidlinux/|EU|Epsilonland|2
";

    fn write(path: &Path, executable: bool) {
        std::fs::write(path, b"#!/bin/sh\nexit 0\n").expect("write");
        let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
        permissions.set_mode(if executable { 0o755 } else { 0o644 });
        std::fs::set_permissions(path, permissions).expect("chmod");
    }

    #[test]
    fn a_ready_helper_needs_both_files_and_the_exec_bit() {
        let dir = temp_dir("ready");
        let helper = dir.join("kxbps-mirror-apply");
        let policy = dir.join("kxbps.policy");
        write(&helper, true);
        write(&policy, false);
        assert_eq!(helper_state(&helper, &policy), HelperState::Ready);
        assert!(helper_state(&helper, &policy).ready());
    }

    #[test]
    fn a_missing_helper_is_named_as_such() {
        let dir = temp_dir("missing");
        let policy = dir.join("kxbps.policy");
        write(&policy, false);
        assert_eq!(
            helper_state(&dir.join("absent"), &policy),
            HelperState::MissingHelper
        );
    }

    #[test]
    fn a_helper_without_the_exec_bit_is_not_ready() {
        let dir = temp_dir("noexec");
        let helper = dir.join("kxbps-mirror-apply");
        let policy = dir.join("kxbps.policy");
        write(&helper, false);
        write(&policy, false);
        assert_eq!(helper_state(&helper, &policy), HelperState::NotExecutable);
    }

    #[test]
    fn a_missing_policy_is_named_as_such() {
        let dir = temp_dir("nopolicy");
        let helper = dir.join("kxbps-mirror-apply");
        write(&helper, true);
        assert_eq!(
            helper_state(&helper, &dir.join("absent.policy")),
            HelperState::MissingPolicy
        );
    }

    #[test]
    fn only_ready_has_no_message() {
        assert_eq!(HelperState::Ready.key(), "");
        for state in [
            HelperState::MissingHelper,
            HelperState::NotExecutable,
            HelperState::MissingPolicy,
        ] {
            assert!(!state.key().is_empty());
            assert!(!state.ready());
        }
    }

    #[test]
    fn an_answer_is_ok_with_its_latency() {
        let outcome = ProbeOutcome::classify(0, 178).expect("an answer is a result");
        assert_eq!(outcome.state_key, "ok");
        assert_eq!(outcome.latency_ms, 178);
        assert_eq!(outcome.error_key, "");
    }

    #[test]
    fn the_timer_and_a_dead_host_get_distinct_keys() {
        let key = |code| ProbeOutcome::classify(code, 6500).unwrap().error_key;
        assert_eq!(key(1), "timeout");
        assert_eq!(key(2), "noResponse");
        assert_eq!(key(-1), "noResponse");
        for code in [1, 2] {
            let outcome = ProbeOutcome::classify(code, 999).unwrap();
            assert_eq!(outcome.state_key, "fail");
            assert_eq!(outcome.latency_ms, 0, "a failure has no latency");
        }
    }

    #[test]
    fn a_cancelled_request_reports_no_result() {
        // Code 3: shutdown aborted request.
        assert_eq!(ProbeOutcome::classify(3, 1200), None);
    }

    #[test]
    fn a_plain_http_mirror_is_refused_before_any_request() {
        let outcome = ProbeOutcome::refused(ProbeError::PlainHttp);
        assert_eq!(outcome.state_key, "fail");
        assert_eq!(outcome.error_key, "plainHttp");
        assert_eq!(outcome.latency_ms, 0);
        // Rule produces it, not transport.
        assert_eq!(
            check_probe_url("http://ftp.dk.xemacs.org/voidlinux/"),
            Err(ProbeError::PlainHttp)
        );
    }

    #[test]
    fn a_plain_http_mirror_cannot_be_selected() {
        assert!(
            !is_selectable_mirror(builtin_mirrors(), "http://ftp.dk.xemacs.org/voidlinux/"),
            "the picker must not offer a URL the helper answers with code 2"
        );
        assert!(!is_selectable_mirror(
            builtin_mirrors(),
            "http://ftp.debian.ru/mirrors/voidlinux/"
        ));
        assert!(is_selectable_mirror(
            builtin_mirrors(),
            "https://repo-default.voidlinux.org/"
        ));
        assert!(
            is_selectable_mirror(builtin_mirrors(), "https://mirror.example.org/voidlinux/"),
            "a well-formed HTTPS base outside the list stays selectable"
        );
    }

    #[test]
    fn only_a_mirror_that_answered_may_be_applied() {
        let mut verdicts = ProbeVerdicts::default();
        assert!(
            !verdicts.allows("https://repo-default.voidlinux.org/"),
            "an unprobed mirror must not reach the helper"
        );
        verdicts.record("https://repo-default.voidlinux.org/", true);
        assert!(verdicts.allows("https://repo-default.voidlinux.org/"));
        verdicts.record("https://repo-default.voidlinux.org/", false);
        assert!(
            !verdicts.allows("https://repo-default.voidlinux.org/"),
            "a failed probe takes the permission back"
        );
    }

    #[test]
    fn one_catalogue_snapshot_keeps_rows_and_probe_targets_paired() {
        let dir = temp_dir("catalog-snapshot");
        let path = dir.join("mirrors.txt");
        std::fs::write(&path, CATALOG_A).expect("write A");
        let snapshot = load_catalog_from(std::slice::from_ref(&dir));
        assert_eq!(snapshot.len(), 3);

        let transferred =
            parse_catalog_json(&serde_json::to_string(&snapshot).expect("serialise snapshot"));
        assert_eq!(transferred, snapshot);

        let mut model = MirrorModelRust::empty();
        model.replace_catalog(&transferred);
        assert_eq!(model.visible_rows(), [1, 2, 0]);

        std::fs::write(&path, CATALOG_B).expect("replace B");
        let later = load_catalog_from(std::slice::from_ref(&dir));
        assert_eq!(later[0].url, "https://delta.example/voidlinux/");

        let visible = model.visible_rows();
        let targets = row_targets(&snapshot, &visible);
        assert_eq!(targets.len(), visible.len());
        for (row, url) in &targets {
            assert_eq!(
                model.row_at(*row).expect("model row").info.url.as_str(),
                url.as_str()
            );
        }
        assert!(
            targets
                .iter()
                .all(|(_, url)| !url.contains("delta") && !url.contains("epsilon")),
            "the model still shows catalogue A"
        );

        assert!(model.set_region_filter("EU"));
        let visible = model.visible_rows();
        assert_eq!(visible, [2, 0], "Mike then Zulu");
        let targets = row_targets(&snapshot, &visible);
        for (row, url) in &targets {
            assert_eq!(
                model.row_at(*row).expect("model row").info.url.as_str(),
                url.as_str()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_batch_covers_every_visible_row() {
        let all: Vec<usize> = (0..builtin_mirrors().len()).collect();
        let targets = row_targets(builtin_mirrors(), &all);
        assert_eq!(targets.len(), 28);
        for (row, url) in &targets {
            assert_eq!(builtin_mirrors()[usize::try_from(*row).unwrap()].url, *url);
        }
        let plain_http: Vec<String> = targets
            .iter()
            .filter(|(_, url)| check_probe_url(url).is_err())
            .map(|(_, url)| url.clone())
            .collect();
        assert_eq!(
            plain_http,
            [
                "http://ftp.dk.xemacs.org/voidlinux/",
                "http://ftp.debian.ru/mirrors/voidlinux/"
            ],
            "the two plain-HTTP entries stay in the list and are never requested"
        );
    }

    #[test]
    fn a_filtered_batch_finishes_after_its_own_rows() {
        let all: Vec<usize> = (0..builtin_mirrors().len()).collect();
        assert_eq!(batch_total(&row_targets(builtin_mirrors(), &all)), 28);

        let europe = row_targets(builtin_mirrors(), &[2, 5, 7]);
        let total = batch_total(&europe);
        assert_eq!(total, 3);
        assert!(
            !batch_complete(2, total),
            "two of three answers is not done"
        );
        assert!(
            batch_complete(3, total),
            "the batch ends on its own count, not on the list's rows"
        );
    }

    #[test]
    fn a_filtered_batch_probes_only_the_rows_it_was_given() {
        let targets = row_targets(builtin_mirrors(), &[2, 5]);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].0, 2);
        assert_eq!(targets[1].0, 5);
        assert_eq!(targets[0].1, builtin_mirrors()[2].url);
        assert_eq!(targets[1].1, builtin_mirrors()[5].url);

        assert!(
            row_targets(builtin_mirrors(), &[]).is_empty(),
            "nothing visible, nothing probed"
        );
        assert!(
            row_targets(builtin_mirrors(), &[999]).is_empty(),
            "a row outside the list is dropped"
        );
    }

    #[test]
    fn a_url_maps_back_to_its_row() {
        assert_eq!(row_of(builtin_mirrors(), DEFAULT_MIRROR), Some(0));
        let row = row_of(builtin_mirrors(), "http://ftp.debian.ru/mirrors/voidlinux/")
            .expect("the URL is still in the list");
        assert_eq!(
            builtin_mirrors()[usize::try_from(row).unwrap()].url,
            "http://ftp.debian.ru/mirrors/voidlinux/"
        );
        assert_eq!(
            row_of(builtin_mirrors(), "https://not-a-mirror.example/"),
            None
        );
    }

    #[test]
    fn a_refused_apply_never_makes_the_backend_busy() {
        let mut apply = ApplyState::default();
        assert!(!apply.start(false), "no job, no busy");
        assert!(!apply.is_busy());
    }

    #[test]
    fn a_handed_out_job_makes_the_backend_busy_once() {
        let mut apply = ApplyState::default();
        assert!(apply.start(true), "the first job moves the flag");
        assert!(apply.is_busy());
        assert!(
            !apply.start(true),
            "a second job while busy does not move the flag"
        );
        assert!(
            !apply.start(false),
            "a refused job while busy does not move the flag"
        );
        assert!(apply.is_busy());
    }

    #[test]
    fn finishing_an_apply_clears_the_flag_exactly_once() {
        let mut apply = ApplyState::default();
        assert!(apply.start(true));
        assert!(apply.finish(), "the end of the job moves the flag");
        assert!(!apply.is_busy());
        assert!(!apply.finish(), "finishing while idle is a no-op");
        assert!(!apply.is_busy());
    }

    #[test]
    fn a_finished_apply_can_start_again() {
        let mut apply = ApplyState::default();
        assert!(apply.start(true));
        assert!(apply.finish());
        assert!(apply.start(true), "the next apply is accepted");
        assert!(apply.is_busy());
    }
}
