// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The mirror view's backend: the model, the selection and the probe batch.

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

/// The one config file xbps' `current` repository comes from.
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

        // Model factory, per-row updates and the `HEAD` transport.
        include!("mirror_shim.h");

        #[cxx_name = "kxbps_create_mirror_model"]
        fn create_mirror_model(parent: QObjectMutPtr) -> QObjectMutPtr;

        #[cxx_name = "kxbps_mirror_model_set_catalog"]
        fn mirror_model_set_catalog(model: QObjectMutPtr, rows_json: &QString);

        #[cxx_name = "kxbps_mirror_model_set_all_running"]
        fn mirror_model_set_all_running(model: QObjectMutPtr);

        /// Marks only the visible rows as running; see the shim header.
        #[cxx_name = "kxbps_mirror_model_set_visible_running"]
        fn mirror_model_set_visible_running(model: QObjectMutPtr);

        /// The visible source rows as a JSON array.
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

        // True once the application is shutting down; the batch polls it between
        // mirrors and inside a request.
        #[cxx_name = "kxbps_probe_shutdown_requested"]
        fn probe_shutdown_requested() -> bool;

        // The store lives in the installed backend; the mirror is read and
        // written through it so there is only ever one `Store`.
        include!("backend_shim.h");

        #[cxx_name = "kxbps_installed_mirror"]
        fn installed_mirror(owner: QObjectMutPtr) -> QString;

        #[cxx_name = "kxbps_installed_set_mirror"]
        fn installed_set_mirror(owner: QObjectMutPtr, url: &QString);

        // The drawer's model lives in the store owner; a probe line goes there
        // rather than to stderr, so the log shows every request the batch made.
        #[cxx_name = "kxbps_installed_check_log_append"]
        fn installed_check_log_append(owner: QObjectMutPtr, line: &QString);

        /// The one session log, so a mirror or repository job lands in the same
        /// history as a package transaction.
        #[cxx_name = "kxbps_installed_check_log"]
        fn installed_check_log(owner: QObjectMutPtr) -> QObjectMutPtr;

        // The one entry point a mirror job is created through.
        #[cxx_name = "kxbps_start_mirror_job"]
        fn start_mirror_job(
            owner: QObjectMutPtr,
            payload_json: &QString,
            log_model: QObjectMutPtr,
        ) -> QObjectMutPtr;

        // Tells the store owner which mirror backend waits for the next apply job;
        // the owner forwards the end through `kxbps_mirror_apply_landed`.
        #[cxx_name = "kxbps_installed_watch_mirror_job"]
        fn installed_watch_mirror_job(owner: QObjectMutPtr, backend: QObjectMutPtr);

        // Detaching also forgets this backend as the owner's waiting mirror job,
        // so a job that lands after the page is gone has no address to call.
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
        /// The key of the last refused selection; empty when the last one was
        /// accepted. QML maps it with `i18nd()` and shows it next to the list.
        #[qproperty(QString, current_mirror_error, READ, NOTIFY)]
        /// Mirror apply refusal reason.
        #[qproperty(QString, apply_refusal, READ, NOTIFY)]
        /// The base URL `00-repository-main.conf` names; empty when unreadable.
        #[qproperty(QString, system_mirror, READ, NOTIFY)]
        /// The URL xbps resolves from that file, `<base>current[/<tail>]`, so the
        /// tail (`musl`, `multilib/nonfree`) shows next to a list of bare bases.
        #[qproperty(QString, system_repository, READ, NOTIFY)]
        /// `errorMirrorConfig*` key when the file is unreadable; empty otherwise.
        #[qproperty(QString, system_mirror_error, READ, NOTIFY)]
        /// The arguments of `systemMirrorError`, in `%1…` order.
        #[qproperty(QStringList, system_mirror_error_args, READ, NOTIFY)]
        /// `xbps-query -L` plus the `.conf` files, as a JSON array of
        /// `{url, count, signed, file}`.
        #[qproperty(QString, system_repos, READ, NOTIFY)]
        /// The repositories page as JSON: one row per repository, the four
        /// official extras first, each with its switch state or the reason it has none.
        #[qproperty(QString, repo_rows, READ, NOTIFY)]
        /// How many repositories xbps reads, so the footer and the
        /// last-repository guard count the same thing.
        #[qproperty(i32, repo_count, READ, NOTIFY)]
        /// The selected mirror is not the system one.
        #[qproperty(bool, pending, READ, NOTIFY)]
        /// A system read is in flight.
        #[qproperty(bool, system_loading, READ, NOTIFY)]
        /// An apply job is running: the slot refuses a second one, and the
        /// button must say so before the round trip.
        #[qproperty(bool, apply_busy, READ, NOTIFY)]
        /// Whether the privileged helper and its polkit action are installed. Read
        /// once: a reinstall needs a restart, and a file check per click would race.
        #[qproperty(bool, helper_ready, READ, CONSTANT)]
        /// The `errorMirrorHelper*` key when `helperReady` is false; empty
        /// otherwise. QML turns it into the sentence next to the button.
        #[qproperty(QString, helper_error_key, READ, CONSTANT)]
        /// The repository helper and its policy are both installed. The two
        /// helpers ship together, but the check names the one the page runs.
        #[qproperty(bool, repo_helper_ready, READ, CONSTANT)]
        /// The mirror helper this binary drives; the message names this file.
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

        /// Starts the privileged apply of the selected mirror; a null pointer
        /// means nothing to apply, a refused URL or a running apply.
        #[qinvokable]
        fn apply_system_mirror(self: Pin<&mut MirrorBackend>) -> QObjectMutPtr;

        /// Adds one repository through the privileged helper. Answers with the
        /// job, or null when the value is empty or another privileged job runs.
        #[qinvokable]
        fn add_repository(self: Pin<&mut MirrorBackend>, url: &QString) -> QObjectMutPtr;

        /// Probe; `Ok` sets it.
        #[qinvokable]
        fn probe_repository(self: Pin<&mut MirrorBackend>, url: &QString);

        /// Removes one repository file through the privileged helper.
        #[qinvokable]
        fn remove_repository(self: Pin<&mut MirrorBackend>, file: &QString) -> QObjectMutPtr;

        /// Installs or removes one official repository package, and with it the
        /// `/etc` file that shadows it.
        #[qinvokable]
        fn toggle_repo_extra(
            self: Pin<&mut MirrorBackend>,
            id: &QString,
            on: bool,
        ) -> QObjectMutPtr;

        /// The apply this backend started has ended, whatever its outcome.
        fn finish_apply(self: Pin<&mut MirrorBackend>);

        /// Emitted once per batch, after the last row has its result.
        #[qsignal]
        fn probe_finished(self: Pin<&mut MirrorBackend>);

        fn set_owner(self: Pin<&mut MirrorBackend>, value: QObjectMutPtr);

        fn set_current_mirror(self: Pin<&mut MirrorBackend>, value: QString);

        // Called from the queued closures below; not invokable, because QML must not write
        // a result the transport did not produce.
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

        // Ends a batch that stopped early (shutdown, teardown or a newer batch):
        // re-enables probing and returns the unanswered rows to `idle`.
        fn finish_cancelled(self: Pin<&mut MirrorBackend>, batch: u64);
    }

    impl cxx_qt::Constructor<()> for MirrorBackend {}
    impl cxx_qt::Threading for MirrorBackend {}
}

/// One probe's wire result: the three values the model and the counters need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeOutcome {
    /// `ok` or `fail`.
    pub state_key: &'static str,
    /// Milliseconds for an `ok` outcome, `0` otherwise.
    pub latency_ms: u32,
    /// Core probe key for a `fail` outcome, `""` otherwise.
    pub error_key: &'static str,
}

impl ProbeOutcome {
    /// Maps the transport's return code onto a state; `None` when the request was abandoned
    /// because the application is shutting down (code `3`).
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

    /// The outcome of a mirror that never gets a request: the core rule says a
    /// plain-HTTP URL is refused before the network is touched.
    pub fn refused(error: ProbeError) -> Self {
        Self {
            state_key: STATE_FAIL,
            latency_ms: 0,
            error_key: error.key(),
        }
    }
}

/// The apply slot's busy flag, as a value so both transitions are testable without a
/// QObject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApplyState {
    busy: bool,
}

impl ApplyState {
    /// A job was created (`created`) or refused (`!created`).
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
    /// Child model created in `initialize`; Qt owns it.
    model: QObjectMutPtr,
    /// The installed backend, i.e. the owner of the store.
    owner: QObjectMutPtr,
    /// Rows' catalogue: packaged file or fallback.
    mirrors: Vec<MirrorInfo>,
    current_mirror: QString,
    /// The last probe verdict per URL; only an answered mirror may be applied.
    verdicts: ProbeVerdicts,
    probing: bool,
    finished_count: i32,
    /// How many results the running batch expects: the visible rows, not the
    /// list's length, so a sweep of 12 European mirrors ends after 12 answers.
    batch_total: i32,
    /// Bumped by every `probe_all`. A result from an older batch is dropped, so
    /// a second click cannot interleave two batches into one row set.
    batch: Arc<AtomicU64>,
    /// Stops the running batch when this backend is detached from its store
    /// owner. Separate from the application-wide shutdown, which other probes share.
    cancel: Arc<AtomicBool>,
    /// The system half: what `/etc/xbps.d` and `xbps-query -L` say.
    system: SystemState,
    /// QML copies of [`SystemState`], because a `#[qproperty]` reads a plain
    /// field: `system` stays the single source, these are refreshed from it.
    system_mirror: QString,
    system_repository: QString,
    system_mirror_error: QString,
    system_mirror_error_args: QStringList,
    system_repos: QString,
    repo_rows: QString,
    repo_count: i32,
    /// The same extras as values, for the invokable that starts a job.
    extras: Vec<crate::repo_extras::RepoExtra>,
    /// The saved selection is not what xbps uses; see [`SystemState::pending`].
    pending: bool,
    current_mirror_error: QString,
    apply_refusal: QString,
    system_loading: bool,
    /// The apply slot: one job at a time.
    apply_state: ApplyState,
    /// `apply_state.is_busy()`, because a `#[qproperty]` reads a plain field.
    apply_busy: bool,
    repo_probe_busy: bool,
    repo_probe_key: QString,
    repo_probe_url: QString,
    /// For the qproperty.
    repo_probe_ok: bool,
    /// One-use approval.
    repo_approval: RepoApproval,
    /// The helper and its polkit action are both on disk; see [`helper_state`].
    /// Read once, because the answer cannot change without a reinstall.
    helper_ready: bool,
    /// The key for the reason `helper_ready` is false; empty when it is true.
    helper_error_key: QString,
    /// The repository helper and the same policy; see [`helper_state`].
    repo_helper_ready: bool,
    /// The key for the reason `repo_helper_ready` is false.
    repo_helper_error_key: QString,
    /// The helper paths this binary drives, for the messages.
    helper_path: QString,
    repo_helper_path: QString,
    /// How many system reads were started; only the newest may write.
    system_generation: Arc<AtomicU64>,
    /// The transport the system read uses; tests install a fake.
    invoke: crate::xbps_snapshot::SharedInvoke,
    /// The config file the system read parses; tests point it elsewhere.
    config_path: std::path::PathBuf,
}

impl Default for MirrorBackendRust {
    /// Only used before `initialize` runs; the model stays null until then.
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

/// Copies the system state and the selection into the QML-visible fields
/// before the change signals.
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
    /// Creates the model as a child of this backend, fully populated before QML
    /// can bind to it.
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
        // The batch covers what the filter leaves on screen: "check" on a list filtered to
        // Europe must not spend a timeout on Asia.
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
        // A batch started after a re-attach must be allowed to run.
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
            // One manager for the batch, created and destroyed on this thread.
            let handle = qobject::probe_batch_begin();
            let mut stopped = false;
            for (row, url) in targets {
                if generation.load(Ordering::SeqCst) != batch
                    || thread.is_destroyed()
                    || cancel.load(Ordering::Relaxed)
                    || qobject::probe_shutdown_requested()
                {
                    // A newer batch owns the rows, this backend was detached, or
                    // the app is going away: stop asking the network.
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
                // Clears `probing` and puts the unanswered rows back to `idle`; a
                // no-op when a newer batch already owns the rows.
                thread
                    .queue(move |backend| backend.finish_cancelled(batch))
                    .ok();
            }
        });
    }

    /// Probes one mirror, for a row's own "refresh" action.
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
            // A cancelled request reports no result: put the row back to `idle`
            // rather than leave it `running` forever.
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

    /// Points the backend at the store owner and adopts its saved mirror.
    fn set_owner(mut self: Pin<&mut Self>, value: QObjectMutPtr) {
        if value.as_ptr().is_null() {
            let old_owner = {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                data.cancel.store(true, Ordering::Relaxed);
                std::mem::replace(&mut data.owner, value)
            };
            // The *old* owner recorded this backend; tell it to forget first, so
            // nothing can queue a landing on it.
            if !old_owner.as_ptr().is_null() {
                qobject::installed_unwatch_mirror_job(old_owner);
            }
            self.as_mut().owner_changed();
            return;
        }
        let saved = qobject::installed_mirror(value);
        let saved_text = saved.to_string();
        let current = if saved_text.is_empty() {
            // A store without a mirror means the default; write it back so the next
            // start does not guess again.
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

    /// Selects a mirror and persists it through the store.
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

    /// Re-reads the system half on a worker thread.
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

    /// Writes one system read, unless a newer one owns the state.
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

    /// Starts the privileged apply of the selected mirror.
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
            // Only a probe says whether the mirror answers. Without one the
            // helper would write a repository nobody has read, and the sync
            // would be the first thing to find out.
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
        // A job is created with its owner and has no other way back here: the owner
        // forwards the end to `finishApply`. The pointer is the generated QObject.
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
        // The main repository is not removable here: xbps with none installs
        // nothing.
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
        // A repository kept alive by a file the package does not own, or read
        // without the package installed, comes back as no job at all.
        let Some(wanted_on) = crate::repo_extras::action(&extra) else {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        };
        if wanted_on != on {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let owner = self.owner;
        if owner.as_ptr().is_null() {
            return unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) };
        }
        let payload =
            crate::job_backend::repo_extra_payload_json(&extra.package, &extra.shadow, on);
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

    /// One privileged repository edit, through the same job slot as a mirror apply:
    /// the helper writes `/etc/xbps.d`, so two must not run at once.
    fn start_repo_job(mut self: Pin<&mut Self>, verb: &str, value: &str) -> QObjectMutPtr {
        let owner = self.owner;
        if value.is_empty()
            || owner.as_ptr().is_null()
            || self.apply_busy
            || !crate::job_backend::slot_free()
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

    /// Clears the apply state and re-reads the system half.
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

    /// Applies one result of the current batch, then advances the counter.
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
            // The batch's own size, not the list's: a filtered sweep would never
            // reach every answer and would leave `probing` set.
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

    /// Applies the result of a single-mirror probe; counters are untouched.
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

    /// Remembers whether the last probe of `row` answered, so an unreachable
    /// mirror is never handed to the helper.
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

    /// Ends a batch that stopped before its last row (shutdown, teardown, or a newer
    /// batch).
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

    /// Appends one raw line to the drawer's log, through the store owner.
    fn log_line(&self, line: &str) {
        let owner = self.owner;
        if owner.as_ptr().is_null() {
            return;
        }
        qobject::installed_check_log_append(owner, &QString::from(line));
    }

    /// One request and its answer, in the shape the drawer shows commands.
    fn log_probe_result(&self, row: i32, state_key: &str, latency_ms: u32, error_key: &str) {
        let Some(mirror) = usize::try_from(row)
            .ok()
            .and_then(|row| self.mirrors.get(row))
        else {
            return;
        };
        // The probe is one request: the command the log shows plus what came back.
        let request =
            kxbps_core::format::logged_command(&[String::from("HEAD"), String::from(&mirror.url)]);
        let line = if error_key.is_empty() {
            format!("{request} -> {}, {} ms", state_key, latency_ms)
        } else {
            format!("{request} -> {}, {}", state_key, error_key)
        };
        self.log_line(&line);
    }

    /// Writes one row into the model, if the model exists.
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

/// The last probe verdict per URL: only a mirror that answered may be applied,
/// so the helper is never asked to write a repository nobody can read.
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

/// Whether a batch that expects `total` results has seen them all.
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

/// Probes one URL: the core rule first, then the transport, then [`measure`].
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

/// The installed helper and the polkit action that authorizes it.
pub use kxbps_core::transaction::MIRROR_APPLY_PATH as HELPER_PATH;

/// The repository helper polkit runs for the Repositories page.
pub use kxbps_core::transaction::REPO_APPLY_PATH as REPO_HELPER_PATH;
pub const POLICY_PATH: &str = "/usr/share/polkit-1/actions/io.github.khame.kxbps.policy";

/// What the privileged half of "Apply to system" is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperState {
    /// Helper and policy are both installed; an apply may ask for a password.
    Ready,
    /// No helper at [`HELPER_PATH`].
    MissingHelper,
    /// The helper exists but cannot be executed.
    NotExecutable,
    /// The helper exists, but polkit has no action to authorize it.
    MissingPolicy,
}

impl HelperState {
    /// True only when an apply can be attempted.
    pub fn ready(self) -> bool {
        self == Self::Ready
    }

    /// The translation key for the reason; empty when ready.
    pub fn key(self) -> &'static str {
        match self {
            Self::Ready => "",
            Self::MissingHelper => "errorMirrorHelperMissing",
            Self::NotExecutable => "errorMirrorHelperNotExecutable",
            Self::MissingPolicy => "errorMirrorPolicyMissing",
        }
    }
}

/// Checks the two files an apply needs. An unreadable helper path counts as
/// missing: a permission error is the same dead end as an absent file.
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
        // Code 3 means the shutdown flag aborted the request: nothing to show, so
        // the row keeps what it had and the batch stops.
        assert_eq!(ProbeOutcome::classify(3, 1200), None);
    }

    #[test]
    fn a_plain_http_mirror_is_refused_before_any_request() {
        let outcome = ProbeOutcome::refused(ProbeError::PlainHttp);
        assert_eq!(outcome.state_key, "fail");
        assert_eq!(outcome.error_key, "plainHttp");
        assert_eq!(outcome.latency_ms, 0);
        // The rule, not the transport, is what produces it.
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
