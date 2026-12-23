// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Privileged `pkexec` transaction for xbps install/remove.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

#[cfg(test)]
use crate::xbps_bridge::StreamEnd;
use cxx_qt::CxxQtType;
use cxx_qt_lib::{QList, QObjectMutPtr, QString, QStringList};
use kxbps_core::transaction::Outcome;
#[cfg(test)]
use kxbps_core::{PlanItem, TransactionPlan};
use serde::{Deserialize, Serialize};

/// C++ alias name for `pendingLines`.
#[allow(non_camel_case_types)]
type QList_QString = QList<QString>;

#[path = "job_backend/slot.rs"]
mod slot;
use slot::{END_SLICE, claim_for_job};
pub use slot::{
    JobSlotState, SlotAsk, TICK_MS, lock_state, progress_at, repo_edit_allowed, slot_free,
    slot_survives, start_repository_write, timer_interval,
};
#[cfg(test)]
use slot::{PROGRESS_CEILING, RAMP_MS, SLOT_LOCK, claim_slot, release_slot, slot_test_guard};

#[path = "job_backend/payload.rs"]
mod payload;
pub use payload::{
    HoldRequest, JobPayload, RepoRequest, cache_payload_json, hold_payload_json,
    mirror_payload_json, repo_extra_disable_payload_json, repo_extra_install_payload_json,
    repo_key_payload_json, repo_payload_json, sync_payload_json,
};

#[path = "job_backend/verdict.rs"]
mod verdict;
#[cfg(test)]
use verdict::success_line;
pub use verdict::{JobKind, Verdict};
use verdict::{
    Reload, busy_verdict, logged_commands, marks_cache_stale, plan_repo_verdict, reload_for,
    reloads_after_failure, success_log_lines, tells_the_page,
};

#[path = "job_backend/history.rs"]
mod history;
use history::record_history;
pub use history::{history_entry, pump, run_sequence};

#[path = "job_backend/invokables.rs"]
mod invokables;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qobjectmutptr.h");
        type QObjectMutPtr = cxx_qt_lib::QObjectMutPtr;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        include!("cxx-qt-lib/core/qlist/qlist_QString.h");
        type QList_QString = cxx_qt_lib::QList<QString>;

        include!("backend_shim.h");

        #[cxx_name = "kxbps_create_log_model"]
        fn create_log_model(parent: QObjectMutPtr) -> QObjectMutPtr;

        #[cxx_name = "kxbps_log_model_append"]
        fn log_model_append(model: QObjectMutPtr, line: &QString);

        #[cxx_name = "kxbps_installed_apply_plan"]
        fn installed_apply_plan(owner: QObjectMutPtr, items_json: &QString);

        /// Tells owner a mirror job ended.
        #[cxx_name = "kxbps_installed_mirror_job_landed"]
        fn installed_mirror_job_landed(owner: QObjectMutPtr);

        /// Tells owner a hold job ended.
        #[cxx_name = "kxbps_installed_hold_landed"]
        fn installed_hold_landed(owner: QObjectMutPtr);

        /// Tells owner an extra removal ended.
        #[cxx_name = "kxbps_installed_repo_extra_landed"]
        fn installed_repo_extra_landed(owner: QObjectMutPtr);

        /// Tells owner a sync ended.
        #[cxx_name = "kxbps_installed_sync_landed"]
        fn installed_sync_landed(owner: QObjectMutPtr);

        #[cxx_name = "kxbps_installed_history_landed"]
        fn installed_history_landed(owner: QObjectMutPtr);

        #[cxx_name = "kxbps_installed_cache_stale"]
        fn installed_cache_stale(owner: QObjectMutPtr);
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_uncreatable]
        #[qproperty(i32, progress, READ, NOTIFY)]
        #[qproperty(QString, label_key, READ, NOTIFY)]
        #[qproperty(QString, label_arg, READ, NOTIFY)]
        /// All verdict arguments.
        #[qproperty(QStringList, label_args, READ, NOTIFY)]
        #[qproperty(bool, done, READ, NOTIFY)]
        #[qproperty(bool, cancelled, READ, NOTIFY)]
        #[qproperty(bool, failed, READ, NOTIFY)]
        #[qproperty(i32, exit_code, READ, NOTIFY)]
        #[qproperty(bool, cancellable, READ, NOTIFY)]
        #[qproperty(QObjectMutPtr, lines, READ, CONSTANT)]
        type JobBackend = super::JobBackendRust;

        /// Stops before spawn; a no-op later.
        #[qinvokable]
        fn cancel(self: Pin<&mut JobBackend>);

        /// Claim and start.
        fn start(
            self: Pin<&mut JobBackend>,
            payload_json: &QString,
            owner: QObjectMutPtr,
            log_model: QObjectMutPtr,
        ) -> bool;

        /// Claim if needed.
        fn begin_transaction(self: Pin<&mut JobBackend>) -> bool;

        /// Process exists: later cancels are ignored.
        fn mark_spawned(self: Pin<&mut JobBackend>);

        /// Deadline passed; still running.
        fn mark_timed_out(self: Pin<&mut JobBackend>);

        /// 250 ms poll pass from `JobDialog.qml`.
        #[qinvokable]
        fn tick(self: Pin<&mut JobBackend>, elapsed_ms: i64) -> bool;

        /// Records outcome; applies plan on success.
        /// Late `finish` after rollback is ignored.
        fn finish(self: Pin<&mut JobBackend>, outcome_json: &QString);

        /// Closes a job `begin` never answered.
        fn rollback_transaction(self: Pin<&mut JobBackend>);
    }

    impl cxx_qt::Threading for JobBackend {}

    impl
        cxx_qt::Constructor<
            (QString, QObjectMutPtr),
            BaseArguments = (QObjectMutPtr,),
            NewArguments = (QString,),
        > for JobBackend
    {
    }
}

/// Label keys QML maps with `i18nd()`.
pub mod keys {
    /// Waiting for polkit to authenticate.
    pub const START: &str = "jobStart";
    /// xbps is working.
    pub const WORKING: &str = "jobWorking";
    /// Deadline passed; still running.
    pub const STILL_RUNNING: &str = "jobStillRunning";
    /// The user cancelled before the process existed.
    pub const CANCELLED: &str = "jobCancelled";
    /// xbps exited 0.
    pub const DONE: &str = "jobDone";
    /// pkexec 126: dialog dismissed, polkit refused.
    pub const AUTH_DISMISSED: &str = "jobAuthDismissed";
    /// pkexec exit 127: not authorized.
    pub const AUTH_DENIED: &str = "jobAuthDenied";
    /// Deadline passed before exit.
    pub const TIMED_OUT: &str = "jobTimedOut";
    /// Died from a signal.
    pub const SIGNALLED: &str = "jobSignalled";
    /// The process could not start.
    pub const START_FAILED: &str = "jobStartFailed";
    /// The cache cleanup ran.
    pub const CACHE_CLEAN_DONE: &str = "cacheCleanDone";
    /// pkexec could not start.
    pub const PKEXEC_MISSING: &str = "jobPkexecMissing";
    /// xbps failed (`%1` = its exit code).
    pub const XPBS_FAILED: &str = "jobXbpsFailed";
    /// xbps refused; the `xbps` package must update first (`%1` = the command).
    pub const XPBS_OUTDATED: &str = "jobXbpsOutdated";

    /// Index sync failed before any package.
    pub const SYNC_FAILED: &str = "syncFailed";
    /// Another transaction is running.
    pub const BUSY: &str = "jobBusy";
    /// Mirror applied (`%1` = the URL).
    pub const MIRROR_APPLY_DONE: &str = "mirrorApplyDone";
    /// Mirror helper returned an undocumented code.
    pub const MIRROR_APPLY_FAILED: &str = "errorMirrorHelper";
    /// Repo written (`%1` = the URL).
    pub const REPO_ADD_DONE: &str = "repoAddDone";
    /// Repo removed (`%1` = the name).
    pub const REPO_REMOVE_DONE: &str = "repoRemoveDone";
    /// Official extra disabled (`%1` = its id).
    pub const REPO_DISABLE_DONE: &str = "repoDisableDone";
    /// Sync failed, state restored.
    pub const REPO_SYNC_FAILED: &str = "repoSyncFailed";
    /// Unknown key; confirm the import.
    pub const REPO_KEY_IMPORT: &str = "repoKeyImport";
    /// Sync failed, file stays.
    pub const REPO_ROLLBACK_FAILED: &str = "repoRollbackFailed";
    /// `xbps-pkgdb` pinned it (`%1` = name).
    pub const HOLD_DONE: &str = "holdDone";
    /// `xbps-pkgdb` released it (`%1` = name).
    pub const UNHOLD_DONE: &str = "unholdDone";
}

/// The job's final state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum End {
    /// Stopped before spawn; nothing was applied.
    Cancelled,
    /// Never started: another job owns the slot,
    /// or the GUI never confirmed this `begin`.
    Busy,
    /// The process never existed.
    StartFailed { missing_pkexec: bool },
    /// Deadline passed; later exit code.
    TimedOut { code: i32 },
    /// Signal death; code is -1.
    Signalled { code: i32 },
    /// Process ran; `code` is its exit code.
    Exit { code: i32 },
}

impl End {
    /// Exit code outcome, or a cancel.
    pub fn of(exit_code: i32) -> Self {
        Self::Exit { code: exit_code }
    }

    /// Only an ordinary exit maps.
    pub fn outcome(self) -> Option<Outcome> {
        match self {
            Self::Cancelled
            | Self::Busy
            | Self::StartFailed { .. }
            | Self::TimedOut { .. }
            | Self::Signalled { .. } => None,
            Self::Exit { code } => Some(Outcome::from_exit_code(code)),
        }
    }
}

/// Worker lines no pass has shown yet.
#[derive(Debug, Default)]
pub struct LineRegistry {
    lines: Mutex<std::collections::VecDeque<String>>,
}

impl LineRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues a line for the next pass.
    fn push(&self, line: &str) {
        let mut lines = match self.lines.lock() {
            Ok(lines) => lines,
            Err(poison) => poison.into_inner(),
        };
        lines.push_back(line.to_owned());
    }

    /// Oldest line, or `None` when empty.
    fn take_first(&self) -> Option<String> {
        let mut lines = match self.lines.lock() {
            Ok(lines) => lines,
            Err(poison) => poison.into_inner(),
        };
        lines.pop_front()
    }
}

/// Callback on the job thread, after lines.
type AfterShow = Box<dyn FnOnce(Pin<&mut qobject::JobBackend>) + Send>;

/// Job the worker drives.
pub struct Job {
    thread: cxx_qt::CxxQtThread<qobject::JobBackend>,
    /// Set by `cancel` on the GUI thread.
    cancel: Arc<AtomicBool>,
    /// Set by the worker after spawn.
    spawned: Arc<AtomicBool>,
    /// Line text, until the GUI takes it.
    lines: Arc<LineRegistry>,
    /// Publish already queued: the next line joins
    /// it, so a burst costs one closure.
    publishing: Arc<AtomicBool>,
}

impl Job {
    /// Job over the line registry.
    pub fn new(
        thread: cxx_qt::CxxQtThread<qobject::JobBackend>,
        cancel: Arc<AtomicBool>,
        spawned: Arc<AtomicBool>,
        lines: Arc<LineRegistry>,
    ) -> Self {
        Self {
            thread,
            cancel,
            spawned,
            lines,
            publishing: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Prawda, gdy użytkownik anulował start.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst) && !self.spawned.load(Ordering::SeqCst)
    }

    /// Takes the shared transaction slot.
    pub fn begin(&self) -> bool {
        let (tx, rx) = mpsc::channel();
        if self
            .thread
            .queue(move |job| {
                tx.send(job.begin_transaction()).ok();
            })
            .is_err()
        {
            return false;
        }
        let answer = match rx.recv_timeout(END_SLICE) {
            Ok(true) => SlotAsk::Taken,
            Ok(false) => SlotAsk::Busy,
            Err(_) => SlotAsk::Unanswered,
        };
        if !slot_survives(answer) {
            if answer == SlotAsk::Unanswered {
                let _ = self
                    .thread
                    .queue(|mut job| job.as_mut().rollback_transaction());
            }
            return false;
        }
        true
    }

    /// Process exists; cancel is ignored.
    pub fn note_spawned(&self) {
        self.spawned.store(true, Ordering::SeqCst);
        let _ = self.thread.queue(|job| job.mark_spawned());
    }

    /// Deadline passed; still running.
    pub fn note_timed_out(&self) {
        let _ = self.thread.queue(|job| job.mark_timed_out());
    }

    /// One line to the next pass.
    pub fn line(&self, line: &str) {
        self.lines.push(line);
        if self
            .publishing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let lines = Arc::clone(&self.lines);
        let publishing = Arc::clone(&self.publishing);
        let _ = self.thread.queue(move |mut job| {
            job.as_mut().publish_lines(&lines);
            publishing.store(false, Ordering::SeqCst);
        });
    }

    /// Shows lines, then runs after.
    fn show(&self, after: AfterShow) -> Option<()> {
        let (tx, rx) = mpsc::channel();
        let lines = Arc::clone(&self.lines);
        let queued = self.thread.queue(move |mut job| {
            job.as_mut().publish_lines(&lines);
            after(job.as_mut());
            tx.send(()).ok();
        });
        if queued.is_err() {
            return None;
        }
        rx.recv_timeout(END_SLICE).ok()
    }

    /// Ends the job with its outcome.
    pub fn finish(&self, end: End) {
        let json =
            serde_json::to_string(&end).unwrap_or_else(|_| String::from(r#"{"kind":"cancelled"}"#));
        let lines = Arc::clone(&self.lines);
        self.show(Box::new(move |mut job| {
            // The last lines land before the end.
            job.as_mut().publish_lines(&lines);
            job.finish(&QString::from(json.as_str()));
        }));
    }
}

impl cxx_qt::Constructor<(QString, QObjectMutPtr)> for qobject::JobBackend {
    type BaseArguments = (QObjectMutPtr,);
    type NewArguments = (QString,);
    type InitializeArguments = ();

    fn route_arguments(
        arguments: (QString, QObjectMutPtr),
    ) -> (
        Self::NewArguments,
        Self::BaseArguments,
        Self::InitializeArguments,
    ) {
        let (payload_json, parent) = arguments;
        ((payload_json,), (parent,), ())
    }

    fn new((payload_json,): Self::NewArguments) -> JobBackendRust {
        let payload: JobPayload =
            serde_json::from_str(&payload_json.to_string()).unwrap_or_default();
        JobBackendRust::new(&payload)
    }
}

/// Rust side of [`qobject::JobBackend`].
pub struct JobBackendRust {
    /// In order; empty for an empty plan.
    commands: Vec<Vec<String>>,
    /// Kind; decides what an exit code means.
    kind: JobKind,
    /// Mirror base URL; `None` for a transaction.
    mirror: Option<String>,
    /// Repo edit run first; it reports refusals.
    repo: Option<RepoRequest>,
    /// Job finished; `cancel`, `pump`, `finish` are no-ops.
    done: bool,
    /// Hand-off time in epoch ms; `0` before.
    started_at: i64,
    /// Slot claim; shared with the worker.
    slot: Arc<JobSlotState>,
    progress: i32,
    label_key: QString,
    label_arg: QString,
    label_args: QStringList,
    cancelled: bool,
    failed: bool,
    exit_code: i32,
    cancellable: bool,
    /// Worker lines no `tick` has shown yet.
    pending_lines: QList_QString,
    /// Text behind those lines, shared with worker.
    registry: Arc<LineRegistry>,
    /// Log model; Qt owns and frees it.
    lines: QObjectMutPtr,
    /// Store owner address; `start` copies it.
    owner_addr: usize,
    /// The plan `finish` applies on success.
    items_json: String,
    /// Last helper line; mirror verdicts show it.
    last_line: String,
    /// Waits for a lock; see [`lock_state`].
    waiting_for_lock: bool,
    /// Cancel flag `cancel` can set.
    cancel: Arc<AtomicBool>,
}

impl JobBackendRust {
    /// Builds the job from its payload.
    fn new(payload: &JobPayload) -> Self {
        let kind = JobKind::of(payload);
        // Verdict value: mirror URL or repo/hold value.
        let mirror = if kind.is_repo() {
            payload.repo.as_ref().map(|repo| repo.value.clone())
        } else if matches!(kind, JobKind::HoldApply { .. }) {
            payload.hold.as_ref().map(|hold| hold.name.clone())
        } else {
            payload
                .mirror
                .clone()
                .filter(|base| kind == JobKind::MirrorApply && !base.is_empty())
        };
        let helpers = kxbps_core::transaction::HelperPaths::resolve(
            &std::env::current_exe().unwrap_or_default(),
        );
        Self {
            commands: payload.commands_with(&helpers),
            kind,
            mirror,
            repo: payload.repo.clone(),
            done: false,
            started_at: 0,
            slot: Arc::new(JobSlotState::default()),
            progress: 0,
            label_key: QString::from(""),
            label_arg: QString::from(""),
            label_args: QStringList::default(),
            cancelled: false,
            failed: false,
            exit_code: 0,
            cancellable: false,
            pending_lines: QList_QString::default(),
            registry: Arc::new(LineRegistry::new()),
            lines: unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) },
            owner_addr: 0,
            items_json: String::new(),
            last_line: String::new(),
            waiting_for_lock: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Commands; empty for an empty plan.
    pub fn commands(&self) -> &[Vec<String>] {
        &self.commands
    }

    /// Job kind; decides the exit code verdict.
    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// Mirror base URL; `None` for a transaction.
    pub fn mirror(&self) -> Option<&str> {
        self.mirror.as_deref()
    }

    /// Whether this job holds the single-transaction slot.
    pub fn owns_slot(&self) -> bool {
        self.slot.claimed()
    }

    /// The cancel flag the worker reads.
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    /// Plan items countd in the closing line.
    fn item_count(&self) -> usize {
        serde_json::from_str::<Vec<serde_json::Value>>(&self.items_json)
            .map(|items| items.len())
            .unwrap_or(0)
    }
}

/// One line naming the commands in order.
/// Empty plan means an empty line.
pub fn command_text(commands: &[Vec<String>]) -> String {
    commands
        .iter()
        .map(|argv| kxbps_core::format::command_line(argv))
        .collect::<Vec<_>>()
        .join(" ; ")
}

/// Label from a key and one argument.
fn set_label(mut job: Pin<&mut qobject::JobBackend>, key: &str, arg: &str) {
    {
        let data = Pin::get_mut(job.as_mut().rust_mut());
        data.label_key = QString::from(key);
        data.label_arg = QString::from(arg);
    }
    job.as_mut().label_key_changed();
    job.as_mut().label_arg_changed();
}

/// Appends a line to the log model.
fn append_line(job: Pin<&qobject::JobBackend>, line: &str) {
    let lines = job.lines;
    if !lines.as_ptr().is_null() {
        qobject::log_model_append(lines, &QString::from(line));
    }
}

/// Timeout notification state.
fn mark_timeout_data(data: &mut JobBackendRust) {
    data.label_key = QString::from(keys::STILL_RUNNING);
    data.label_arg = QString::from("");
}

/// Final state and slot release.
fn apply_verdict(data: &mut JobBackendRust, verdict: &Verdict) {
    data.done = verdict.done;
    data.failed = verdict.failed;
    data.cancelled = verdict.cancelled;
    data.exit_code = verdict.exit_code;
    data.cancellable = false;
    // Czekanie kończy się z zadaniem.
    data.waiting_for_lock = false;
    data.label_key = QString::from(verdict.key);
    data.label_arg = QString::from(verdict.args.first().map_or("", String::as_str));
    data.label_args = verdict
        .args
        .iter()
        .map(|arg| QString::from(arg.as_str()))
        .collect::<QStringList>();
    data.slot.release();
}

/// Final state, then free the slot.
fn settle(mut job: Pin<&mut qobject::JobBackend>, verdict: &Verdict) {
    {
        let data = Pin::get_mut(job.as_mut().rust_mut());
        apply_verdict(data, verdict);
    }
    job.as_mut().cancellable_changed();
    job.as_mut().label_key_changed();
    job.as_mut().label_arg_changed();
    job.as_mut().label_args_changed();
    job.as_mut().exit_code_changed();
    job.as_mut().failed_changed();
    job.as_mut().cancelled_changed();
    job.as_mut().done_changed();
}

#[cfg(test)]
#[path = "job_backend/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "job_backend/landing_tests.rs"]
mod landing_tests;

#[cfg(test)]
#[path = "job_backend/slot_tests.rs"]
mod slot_tests;
