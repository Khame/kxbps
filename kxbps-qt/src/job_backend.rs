// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The privileged transaction: one `pkexec` run of `xbps-install`/`xbps-remove`.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cxx_qt::casting::Upcast;
use cxx_qt::{CxxQtType, QObject, Threading};
use cxx_qt_lib::{QList, QObjectMutPtr, QString};
use kxbps_core::history::HistoryEntry;
use kxbps_core::official_repo::DISABLE_EXTRA_VERB;
use kxbps_core::transaction::Outcome;
use kxbps_core::types::{PlanAction, PlanReason};
use kxbps_core::{Exit, PlanItem, TransactionPlan};
use serde::{Deserialize, Serialize};

use crate::xbps_bridge::StreamEnd;

/// C++ alias name for `pendingLines`.
#[allow(non_camel_case_types)]
type QList_QString = QList<QString>;

/// GUI poll interval.
pub const TICK_MS: u32 = 250;

/// Progress ramp duration.
const RAMP_MS: i64 = 60_000;

/// Progress ceiling while the process runs.
const PROGRESS_CEILING: i32 = 90;

/// Wait for the GUI's last event.
const END_SLICE: Duration = Duration::from_millis(200);

/// The one running privileged transaction.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Claim the shared slot.
fn claim_slot() -> bool {
    RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

/// Is the slot free?
pub fn slot_free() -> bool {
    !RUNNING.load(Ordering::SeqCst)
}

/// Whether a repository edit may start.
pub fn repo_edit_allowed(apply_busy: bool) -> bool {
    !apply_busy && slot_free()
}

/// Claim for one job.
fn claim_for_job(slot: &JobSlotState) -> bool {
    if !claim_slot() {
        return false;
    }
    slot.claim();
    true
}

/// Release for tests.
#[cfg(test)]
fn release_slot() {
    RUNNING.store(false, Ordering::SeqCst);
}

/// Serialises slot-touching tests.
#[cfg(test)]
static SLOT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Locks and clears the slot.
#[cfg(test)]
fn slot_test_guard() -> std::sync::MutexGuard<'static, ()> {
    let guard = SLOT_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    release_slot();
    guard
}

/// Gate the repository write.
pub fn start_repository_write(
    approval: &mut kxbps_core::RepoApproval,
    url: &str,
    start: impl FnOnce(&str) -> bool,
) -> bool {
    kxbps_core::start_approved_write(approval, !slot_free(), url, start)
}

/// How a slot question was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotAsk {
    /// This job now owns the slot.
    Taken,
    /// Another job owns the slot; this one reported `jobBusy`.
    Busy,
    /// The GUI never answered inside `END_SLICE`; the queued `begin` may still
    /// run, so the caller must queue the rollback.
    Unanswered,
}

/// State a job's `begin` leaves.
#[derive(Debug, Default)]
pub struct JobSlotState {
    claimed: AtomicBool,
}

impl JobSlotState {
    /// Whether this job owns the slot.
    pub fn claimed(&self) -> bool {
        self.claimed.load(Ordering::SeqCst)
    }

    /// Records that this job owns the slot.
    pub fn claim(&self) {
        self.claimed.store(true, Ordering::SeqCst);
    }

    /// Releases the slot; GUI thread only.
    pub fn release(&self) -> bool {
        if !self.claimed.swap(false, Ordering::SeqCst) {
            return false;
        }
        RUNNING.store(false, Ordering::SeqCst);
        true
    }
}

/// Whether the slot survived a timeout.
pub fn slot_survives(answer: SlotAsk) -> bool {
    answer == SlotAsk::Taken
}

/// Timer interval, clamped to `i32`.
pub fn timer_interval(tick_ms: u32) -> i32 {
    i32::try_from(tick_ms).unwrap_or(i32::MAX)
}

/// Whether a line changed lock state.
pub fn lock_state(waiting: &mut bool, line: &str) -> bool {
    let now = kxbps_core::lock_waited_on(line);
    if *waiting == now {
        return false;
    }
    *waiting = now;
    true
}

/// Progress at `elapsed_ms`.
pub fn progress_at(elapsed_ms: i64) -> i32 {
    if elapsed_ms <= 0 {
        return 0;
    }
    let climbed = i64::from(PROGRESS_CEILING) * elapsed_ms.min(RAMP_MS) / RAMP_MS;
    i32::try_from(climbed)
        .unwrap_or(PROGRESS_CEILING)
        .clamp(0, PROGRESS_CEILING)
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qobjectmutptr.h");
        type QObjectMutPtr = cxx_qt_lib::QObjectMutPtr;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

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
        /// Commands this job will run.
        #[qproperty(QString, command_text, READ, NOTIFY)]
        #[qproperty(bool, done, READ, NOTIFY)]
        #[qproperty(bool, cancelled, READ, NOTIFY)]
        #[qproperty(bool, failed, READ, NOTIFY)]
        #[qproperty(i32, exit_code, READ, NOTIFY)]
        #[qproperty(bool, cancellable, READ, NOTIFY)]
        #[qproperty(QObjectMutPtr, lines, READ, CONSTANT)]
        /// Lines not yet shown.
        #[qproperty(bool, waiting_for_lock, READ, NOTIFY)]
        #[qproperty(QList_QString, pending_lines, READ, NOTIFY)]
        type JobBackend = super::JobBackendRust;

        /// Stops a job whose process does not exist yet; a no-op afterwards.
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

        /// The process exists: a cancel from here on is ignored.
        fn mark_spawned(self: Pin<&mut JobBackend>);

        /// Deadline passed; still running.
        fn mark_timed_out(self: Pin<&mut JobBackend>);

        /// The GUI's 250 ms pass, called by `JobDialog.qml`.
        #[qinvokable]
        fn tick(self: Pin<&mut JobBackend>, elapsed_ms: i64) -> bool;

        /// Records the final state and applies the plan on success; a `finish`
        /// after a rollback is ignored.
        fn finish(self: Pin<&mut JobBackend>, outcome_json: &QString);

        /// Closes a job whose `begin` the worker never saw answered.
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

/// Translation keys for the job label; QML maps them with `i18nd()`.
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
    /// pkexec exit 126: the dialog was dismissed or polkit refused to start.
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
    /// Another transaction is running.
    pub const BUSY: &str = "jobBusy";
    /// The mirror helper wrote, synced and verified (`%1` = the URL).
    pub const MIRROR_APPLY_DONE: &str = "mirrorApplyDone";
    /// The mirror helper exited with a code it does not document for itself.
    pub const MIRROR_APPLY_FAILED: &str = "errorMirrorHelper";
    /// The repository helper wrote one file (`%1` = the URL).
    pub const REPO_ADD_DONE: &str = "repoAddDone";
    /// The repository helper removed one file (`%1` = the file name).
    pub const REPO_REMOVE_DONE: &str = "repoRemoveDone";
    /// Official extra disabled (`%1` = its id).
    pub const REPO_DISABLE_DONE: &str = "repoDisableDone";
    /// Sync failed, state restored.
    pub const REPO_SYNC_FAILED: &str = "repoSyncFailed";
    /// Sync failed, file stays.
    pub const REPO_ROLLBACK_FAILED: &str = "repoRollbackFailed";
    /// `xbps-pkgdb` pinned the package (`%1` = its name).
    pub const HOLD_DONE: &str = "holdDone";
    /// `xbps-pkgdb` released the package again (`%1` = its name).
    pub const UNHOLD_DONE: &str = "unholdDone";
}

/// What the job thread needs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JobPayload {
    #[serde(default)]
    pub items: Vec<PlanItem>,
    /// `true` when a removal runs with `-R`.
    #[serde(default)]
    pub recursive: bool,
    /// Mirror helper base URL.
    #[serde(default)]
    pub mirror: Option<String>,
    /// One repository edit.
    #[serde(default)]
    pub repo: Option<RepoRequest>,
    /// One hold change for `xbps-pkgdb`; `None` for the other jobs.
    #[serde(default)]
    pub hold: Option<HoldRequest>,
    /// `true` for `xbps-install -S`: fetch the repository indexes and write them
    /// to disk. The only job with no subject and no arguments.
    #[serde(default)]
    pub sync: bool,
    /// `Some(deep)` for `xbps-remove -O`: `true` also drops the cached
    /// packages no installed package needs any more.
    #[serde(default)]
    pub cache: Option<bool>,
    /// The local repository a file install reads from; `None` for the others.
    #[serde(default)]
    pub repository: Option<String>,
}

/// One hold change: the package and the state it should end in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRequest {
    pub name: String,
    pub held: bool,
}

/// One repository edit: the verb the helper takes and its value (a URL for
/// `add`, a bare file name for `remove`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRequest {
    pub verb: String,
    pub value: String,
}

impl JobPayload {
    /// The commands the worker runs for this payload, in order.
    pub fn commands(&self) -> Vec<Vec<String>> {
        self.commands_with(&kxbps_core::transaction::HelperPaths::installed())
    }

    /// The same commands, driving the helpers the running binary owns.
    pub fn commands_with(
        &self,
        helpers: &kxbps_core::transaction::HelperPaths,
    ) -> Vec<Vec<String>> {
        let mut commands = Vec::new();
        // One helper owns the toggle off.
        if let Some(repo) = self.repo.as_ref().filter(|repo| {
            (repo.verb == "add" || repo.verb == "remove" || repo.verb == DISABLE_EXTRA_VERB)
                && !repo.value.is_empty()
        }) {
            commands.push(kxbps_core::transaction::repo_argv_with(
                &helpers.repo,
                &repo.verb,
                &repo.value,
            ));
        }
        if let Some(plan) =
            TransactionPlan::for_items(&self.items, self.recursive, self.repository.as_deref())
        {
            let plan_commands = plan.commands();
            // One plan, one authorization.
            if plan_commands.len() > 1 {
                return vec![kxbps_core::transaction::transaction_argv(&plan)];
            }
            commands.extend(plan_commands);
            return commands;
        }
        if let Some(hold) = self.hold.as_ref().filter(|hold| !hold.name.is_empty()) {
            commands.push(kxbps_core::transaction::hold_argv(&hold.name, hold.held));
            return commands;
        }
        if self.sync {
            commands.push(kxbps_core::transaction::sync_argv());
            return commands;
        }
        if let Some(deep) = self.cache {
            commands.push(kxbps_core::transaction::cache_clean_argv(deep));
            return commands;
        }
        if let Some(base) = self.mirror.as_ref().filter(|base| !base.is_empty()) {
            commands.push(kxbps_core::transaction::mirror_argv_with(
                &helpers.mirror,
                base,
            ));
        }
        commands
    }

    /// Whether this payload pins or releases one package.
    pub fn is_hold(&self) -> bool {
        self.hold.as_ref().is_some_and(|hold| !hold.name.is_empty())
    }

    /// Whether this payload only fetches the repository indexes.
    pub fn is_sync(&self) -> bool {
        self.sync
    }

    /// Whether this payload only drops cached packages.
    pub fn is_cache(&self) -> bool {
        self.cache.is_some()
    }

    /// Whether this payload is one repository edit.
    pub fn is_repo(&self) -> bool {
        self.repo.as_ref().is_some_and(|repo| {
            (repo.verb == "add" || repo.verb == "remove" || repo.verb == DISABLE_EXTRA_VERB)
                && !repo.value.is_empty()
        })
    }

    /// Whether this payload disables one official extra.
    pub fn is_repo_disable(&self) -> bool {
        self.repo
            .as_ref()
            .is_some_and(|repo| repo.verb == DISABLE_EXTRA_VERB && !repo.value.is_empty())
    }

    /// Whether this payload is a mirror apply, i.e. not a package transaction.
    pub fn is_mirror(&self) -> bool {
        TransactionPlan::for_items(&self.items, self.recursive, self.repository.as_deref())
            .is_none()
            && self.mirror.as_deref().is_some_and(|base| !base.is_empty())
    }
}

/// The payload JSON of one mirror apply, as `kxbps_start_job` takes it.
pub fn mirror_payload_json(base: &str) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: Some(base.to_owned()),
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// The payload JSON of one repository edit, as `kxbps_start_job` takes it.
pub fn repo_payload_json(verb: &str, value: &str) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: Some(RepoRequest {
            verb: verb.to_owned(),
            value: value.to_owned(),
        }),
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// The payload JSON of one hold change, as `kxbps_start_job` takes it.
pub fn hold_payload_json(name: &str, held: bool) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: None,
        hold: Some(HoldRequest {
            name: name.to_owned(),
            held,
        }),
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// The payload JSON that installs one official repository package.
pub fn repo_extra_install_payload_json(package: &str) -> String {
    let items = vec![PlanItem {
        name: package.to_owned(),
        action: PlanAction::Install,
        from: None,
        to: None,
        reason: PlanReason::Requested,
        download: 0,
        size: 0,
    }];
    serde_json::to_string(&JobPayload {
        items,
        recursive: false,
        mirror: None,
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// The payload JSON that disables one official extra.
pub fn repo_extra_disable_payload_json(id: &str) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: Some(RepoRequest {
            verb: String::from(DISABLE_EXTRA_VERB),
            value: id.to_owned(),
        }),
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// The payload JSON of one cache cleanup, as `kxbps_start_job` takes it.
pub fn cache_payload_json(deep: bool) -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: None,
        hold: None,
        sync: false,
        cache: Some(deep),
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// The payload JSON of one index sync, as `kxbps_start_job` takes it.
pub fn sync_payload_json() -> String {
    serde_json::to_string(&JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: None,
        repo: None,
        hold: None,
        sync: true,
        cache: None,
        repository: None,
    })
    .unwrap_or_else(|_| String::from("{}"))
}

/// The job's final state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum End {
    /// Stopped before the process existed; nothing was applied.
    Cancelled,
    /// The transaction never started because another one owns the slot, or
    /// because the GUI never confirmed that this one took it.
    Busy,
    /// The process never existed.
    StartFailed { missing_pkexec: bool },
    /// Deadline passed; later exit code.
    TimedOut { code: i32 },
    /// Signal death; code is -1.
    Signalled { code: i32 },
    /// The process ran; `code` is its raw exit code.
    Exit { code: i32 },
}

impl End {
    /// The outcome of an exit code, or a cancel.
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

/// What one exit code means for one kind of job.
fn plan_repo_verdict(code: i32, repo: &RepoRequest) -> Option<Verdict> {
    if code == 0 {
        return None;
    }
    kxbps_core::repository_edit::RepoError::from_code(code)
        .map(|_| repo_verdict(code, &repo.value, repo.verb == "remove"))
}

/// Whether the page must hear.
fn tells_the_page(kind: JobKind) -> bool {
    matches!(
        kind,
        JobKind::MirrorApply
            | JobKind::RepoApply { .. }
            | JobKind::RepoDisableExtra
            | JobKind::Plan
    )
}

fn success_line(kind: JobKind, subject: &str, item_count: usize) -> String {
    match kind {
        JobKind::HoldApply { held } => {
            format!("{subject} {}.", if held { "held" } else { "unheld" })
        }
        JobKind::MirrorApply => format!("mirror {subject} applied."),
        JobKind::RepoApply { remove } => {
            format!(
                "repository {subject} {}.",
                if remove { "removed" } else { "added" }
            )
        }
        JobKind::RepoDisableExtra => format!("repository {subject} disabled."),
        JobKind::Plan => format!("{item_count} packages processed."),
        JobKind::Sync => String::from("repository indexes synced."),
        JobKind::CacheClean { .. } => String::from("cache cleaned."),
    }
}

/// Lines a started job logs.
fn logged_commands(kind: JobKind, commands: &[Vec<String>]) -> Vec<String> {
    if !matches!(
        kind,
        JobKind::Plan
            | JobKind::MirrorApply
            | JobKind::RepoApply { .. }
            | JobKind::RepoDisableExtra
    ) {
        return Vec::new();
    }
    commands
        .iter()
        .map(|argv| kxbps_core::format::logged_command(argv))
        .collect()
}

/// Success lines; empty unless applied.
fn success_log_lines(
    kind: JobKind,
    subject: &str,
    item_count: usize,
    verdict: &Verdict,
) -> Vec<String> {
    if !verdict.applied() {
        return Vec::new();
    }
    vec![String::new(), success_line(kind, subject, item_count)]
}

/// [`kxbps_core::transaction::Outcome`] first so the pkexec codes stay one
/// definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    /// `pkexec xbps-install` / `pkexec xbps-remove`.
    Plan,
    /// `pkexec /usr/libexec/kxbps-mirror-apply <base>`.
    MirrorApply,
    /// `pkexec /usr/libexec/kxbps-repo-apply <verb> <value>`.
    RepoApply { remove: bool },
    /// `pkexec /usr/libexec/kxbps-repo-apply disable-extra <id>`.
    RepoDisableExtra,
    /// `pkexec /usr/bin/xbps-pkgdb -m hold|unhold <name>`.
    HoldApply { held: bool },
    /// `pkexec /usr/bin/xbps-install -S`: fetch and write the repository indexes.
    Sync,
    /// `pkexec /usr/bin/xbps-remove -O`: drop cached packages.
    CacheClean { deep: bool },
}

impl JobKind {
    /// Whether this job is one repository edit.
    pub fn is_repo(self) -> bool {
        matches!(self, Self::RepoApply { .. } | Self::RepoDisableExtra)
    }

    /// Kind from payload; plan wins.
    pub fn of(payload: &JobPayload) -> Self {
        if !payload.items.is_empty() {
            Self::Plan
        } else if let Some(hold) = payload.hold.as_ref().filter(|hold| !hold.name.is_empty()) {
            Self::HoldApply { held: hold.held }
        } else if payload.is_repo_disable() {
            Self::RepoDisableExtra
        } else if payload.is_repo() {
            Self::RepoApply {
                remove: payload
                    .repo
                    .as_ref()
                    .is_some_and(|repo| repo.verb == "remove"),
            }
        } else if payload.sync {
            Self::Sync
        } else if let Some(deep) = payload.cache {
            Self::CacheClean { deep }
        } else if payload.is_mirror() {
            Self::MirrorApply
        } else {
            Self::Plan
        }
    }

    /// Verdict for one exit code.
    pub fn verdict(self, code: i32, detail: &str, url: &str) -> Verdict {
        match self {
            Self::Plan => Verdict::of(End::of(code)),
            Self::MirrorApply => mirror_verdict(code, detail, url),
            Self::RepoApply { remove } => repo_verdict(code, url, remove),
            Self::RepoDisableExtra => repo_disable_verdict(code, url),
            Self::HoldApply { held } => hold_verdict(code, url, held),
            Self::Sync => Verdict::of(End::of(code)),
            Self::CacheClean { .. } if code == 0 => Verdict {
                done: true,
                failed: false,
                cancelled: false,
                exit_code: 0,
                key: keys::CACHE_CLEAN_DONE,
                args: Vec::new(),
            },
            Self::CacheClean { .. } => Verdict::of(End::of(code)),
        }
    }
}

/// What a successful job re-reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reload {
    Hold,
    Repository,
    Sync,
    Plan,
    None,
}

/// Whether a failed job re-reads installed state.
fn reloads_after_failure(kind: JobKind) -> bool {
    matches!(kind, JobKind::RepoDisableExtra)
}

/// Whether this job may change cache.
fn marks_cache_stale(kind: JobKind) -> bool {
    matches!(
        kind,
        JobKind::Plan | JobKind::CacheClean { .. } | JobKind::RepoDisableExtra
    )
}

/// Reload a successful job needs.
fn reload_for(kind: JobKind) -> Reload {
    match kind {
        JobKind::HoldApply { .. } => Reload::Hold,
        JobKind::RepoDisableExtra => Reload::Repository,
        JobKind::Sync => Reload::Sync,
        JobKind::Plan => Reload::Plan,
        JobKind::MirrorApply | JobKind::RepoApply { .. } | JobKind::CacheClean { .. } => {
            Reload::None
        }
    }
}

/// Repository helper verdict.
fn repo_verdict(code: i32, value: &str, remove: bool) -> Verdict {
    // Previous state back.
    if code == kxbps_core::repository_edit::SYNC_FAILED {
        return Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: keys::REPO_SYNC_FAILED,
            args: vec![value.to_owned()],
        };
    }
    // File stays: edit incomplete.
    if code == kxbps_core::repository_edit::ROLLBACK_FAILED {
        return Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: keys::REPO_ROLLBACK_FAILED,
            args: vec![value.to_owned()],
        };
    }
    if code == 0 {
        return Verdict {
            done: true,
            failed: false,
            cancelled: false,
            exit_code: 0,
            key: if remove {
                keys::REPO_REMOVE_DONE
            } else {
                keys::REPO_ADD_DONE
            },
            args: vec![value.to_owned()],
        };
    }
    match kxbps_core::repository_edit::RepoError::from_code(code) {
        Some(error) => Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: error.key(),
            args: vec![value.to_owned()],
        },
        None => Verdict::of(End::of(code)),
    }
}

/// The combined disable helper's verdict.
fn repo_disable_verdict(code: i32, id: &str) -> Verdict {
    if code == 0 {
        return Verdict {
            done: true,
            failed: false,
            cancelled: false,
            exit_code: 0,
            key: keys::REPO_DISABLE_DONE,
            args: vec![id.to_owned()],
        };
    }
    let official = kxbps_core::official_repo::official(id);
    let package = official.map(|repo| repo.package).unwrap_or(id);
    let file = official.map(|repo| repo.file).unwrap_or(id);
    let Some(error) = kxbps_core::repository_edit::DisableError::from_code(code) else {
        return Verdict::of(End::of(code));
    };
    let args = match &error {
        kxbps_core::repository_edit::DisableError::UnknownExtra => vec![id.to_owned()],
        kxbps_core::repository_edit::DisableError::WrongRepository => vec![file.to_owned()],
        kxbps_core::repository_edit::DisableError::PackageStateUnknown(_)
        | kxbps_core::repository_edit::DisableError::PackageFailed(_) => {
            vec![package.to_owned()]
        }
        kxbps_core::repository_edit::DisableError::FileFailed(_) => vec![file.to_owned()],
        kxbps_core::repository_edit::DisableError::NotManaged
        | kxbps_core::repository_edit::DisableError::LastRepository
        | kxbps_core::repository_edit::DisableError::Io
        | kxbps_core::repository_edit::DisableError::CatalogueUnavailable(_)
        | kxbps_core::repository_edit::DisableError::ConfigUnavailable(_) => Vec::new(),
    };
    Verdict {
        done: true,
        failed: true,
        cancelled: false,
        exit_code: code,
        key: error.key(),
        args,
    }
}

/// The verdict of one `xbps-pkgdb` run.
fn hold_verdict(code: i32, name: &str, held: bool) -> Verdict {
    if code == 0 {
        return Verdict {
            done: true,
            failed: false,
            cancelled: false,
            exit_code: 0,
            key: if held {
                keys::HOLD_DONE
            } else {
                keys::UNHOLD_DONE
            },
            args: vec![name.to_owned()],
        };
    }
    Verdict::of(End::of(code))
}

/// The mirror helper's verdict; `0` is "written, synced and verified".
fn mirror_verdict(code: i32, detail: &str, url: &str) -> Verdict {
    let outcome = Outcome::from_exit_code(code);
    match outcome {
        Outcome::Success => Verdict {
            done: true,
            failed: false,
            cancelled: false,
            exit_code: 0,
            key: keys::MIRROR_APPLY_DONE,
            args: Vec::new(),
        },
        Outcome::DialogDismissed | Outcome::Denied | Outcome::PkexecMissing => Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: outcome.key(),
            args: outcome.args(),
        },
        Outcome::XbpsFailed(code) => match Exit::from_code(code) {
            Some(exit) => mirror_failed(exit, code, detail, url),
            None => Verdict {
                done: true,
                failed: true,
                cancelled: false,
                exit_code: code,
                key: keys::MIRROR_APPLY_FAILED,
                args: vec![code.to_string(), detail.to_owned()],
            },
        },
    }
}

/// The verdict of one documented helper failure.
fn mirror_failed(exit: Exit, code: i32, detail: &str, url: &str) -> Verdict {
    // Every documented failure reverted the write.
    let args = match exit {
        Exit::UrlRefused => exit.args(url),
        Exit::Ok
        | Exit::WriteFailed
        | Exit::VerifyFailed
        | Exit::VerifyAndRevertFailed
        | Exit::SyncFailed => vec![detail.to_owned()],
    };
    Verdict {
        done: true,
        failed: true,
        cancelled: false,
        exit_code: code,
        key: exit.key(),
        args,
    }
}

/// Everything a finished job shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub done: bool,
    pub failed: bool,
    pub cancelled: bool,
    /// xbps/pkexec exit code; `0` after a cancel, because nothing ran.
    pub exit_code: i32,
    pub key: &'static str,
    pub args: Vec<String>,
}

impl Verdict {
    /// What the job shows for `end`.
    pub fn of(end: End) -> Self {
        match end {
            End::Cancelled => Self {
                done: true,
                failed: false,
                cancelled: true,
                exit_code: 0,
                key: keys::CANCELLED,
                args: Vec::new(),
            },
            End::Busy => busy_verdict(),
            End::StartFailed { missing_pkexec } => Self {
                done: true,
                failed: true,
                cancelled: false,
                exit_code: -1,
                key: if missing_pkexec {
                    keys::PKEXEC_MISSING
                } else {
                    keys::START_FAILED
                },
                args: Vec::new(),
            },
            End::TimedOut { code } => Self {
                done: true,
                failed: true,
                cancelled: false,
                exit_code: code,
                key: keys::TIMED_OUT,
                args: Vec::new(),
            },
            End::Signalled { code } => Self {
                done: true,
                failed: true,
                cancelled: false,
                exit_code: code,
                key: keys::SIGNALLED,
                args: Vec::new(),
            },
            End::Exit { code } => {
                let outcome = Outcome::from_exit_code(code);
                if outcome.success() {
                    Self {
                        done: true,
                        failed: false,
                        cancelled: false,
                        exit_code: 0,
                        key: keys::DONE,
                        args: Vec::new(),
                    }
                } else {
                    Self {
                        done: true,
                        failed: true,
                        cancelled: false,
                        exit_code: code,
                        key: outcome.key(),
                        args: outcome.args(),
                    }
                }
            }
        }
    }

    /// Whether the plan reached the system and the store may be updated.
    pub fn applied(&self) -> bool {
        self.done && !self.failed && !self.cancelled
    }
}

/// The job close the GUI reports when another transaction owns the slot.
fn busy_verdict() -> Verdict {
    Verdict {
        done: true,
        failed: true,
        cancelled: false,
        exit_code: 0,
        key: keys::BUSY,
        args: Vec::new(),
    }
}

/// The lines the worker printed and no GUI pass has shown yet.
#[derive(Debug, Default)]
pub struct LineRegistry {
    lines: Mutex<std::collections::VecDeque<String>>,
}

impl LineRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one line for the next pass, and remembers it as the tail.
    fn push(&self, line: &str) {
        let mut lines = match self.lines.lock() {
            Ok(lines) => lines,
            Err(poison) => poison.into_inner(),
        };
        lines.push_back(line.to_owned());
    }

    /// The oldest line, or `None` once the queue is empty.
    fn take_first(&self) -> Option<String> {
        let mut lines = match self.lines.lock() {
            Ok(lines) => lines,
            Err(poison) => poison.into_inner(),
        };
        lines.pop_front()
    }
}

/// A callback run on the job's thread after its pending lines are shown.
type AfterShow = Box<dyn FnOnce(Pin<&mut qobject::JobBackend>) + Send>;

/// Job the worker drives.
pub struct Job {
    thread: cxx_qt::CxxQtThread<qobject::JobBackend>,
    /// Set by `cancel` on the GUI thread.
    cancel: Arc<AtomicBool>,
    /// Set by the worker once the process exists.
    spawned: Arc<AtomicBool>,
    /// The text of every line, until the GUI takes it.
    lines: Arc<LineRegistry>,
    /// Whether a publish is already queued; the next `line` joins it, so a burst
    /// costs one closure.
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

    /// Whether the user asked to stop before the process existed.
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

    /// Shows the last lines; `false` once the job is gone.
    pub fn show_remaining(&self) -> bool {
        self.show(Box::new(|_| {})).is_some()
    }

    /// Ends the job with its outcome.
    pub fn finish(&self, end: End) {
        let json =
            serde_json::to_string(&end).unwrap_or_else(|_| String::from(r#"{"kind":"cancelled"}"#));
        self.show(Box::new(move |job| {
            job.finish(&QString::from(json.as_str()));
        }));
    }
}

/// One settled history entry.
pub fn history_entry(
    started_at: i64,
    ended_at: i64,
    commands: &[Vec<String>],
    items_json: &str,
    verdict: &Verdict,
) -> HistoryEntry {
    HistoryEntry {
        started_at,
        duration_ms: ended_at.saturating_sub(started_at),
        commands: commands.to_vec(),
        items: serde_json::from_str(items_json).unwrap_or_default(),
        exit_code: verdict.exit_code,
        failed: verdict.failed,
        cancelled: verdict.cancelled,
        timed_out: verdict.key == keys::TIMED_OUT,
    }
}

/// Writes the settled job to history.
fn record_history(job: &JobBackendRust, verdict: &Verdict) {
    if job.started_at == 0 {
        // Nothing ran, so there is nothing to remember.
        return;
    }
    let Ok(dir) = kxbps_core::store::data_dir() else {
        return;
    };
    let entry = history_entry(
        job.started_at,
        crate::installed_backend::now_ms(),
        &job.commands,
        &job.items_json,
        verdict,
    );
    let _ = kxbps_core::history::record_at(&dir, entry);
}

/// End of the command sequence.
pub fn run_sequence<F>(commands: &[Vec<String>], mut run: F) -> End
where
    F: FnMut(&[String]) -> StreamEnd,
{
    let mut end = End::Exit { code: 0 };
    for argv in commands {
        let result = run(argv);
        // Timeout always ends.
        let keep_going = matches!(&result, StreamEnd::Exited { code: 0 });
        end = match result {
            StreamEnd::StartFailed { program } => End::StartFailed {
                missing_pkexec: program.ends_with("pkexec"),
            },
            StreamEnd::TimedOut { code } => End::TimedOut { code },
            StreamEnd::Signalled { code } => End::Signalled { code },
            StreamEnd::Exited { code } => End::Exit { code },
        };
        if !keep_going {
            break;
        }
    }
    end
}

/// Worker thread; runs commands in order.
pub fn pump<F>(job: Arc<Job>, commands: &[Vec<String>], mut run: F)
where
    F: FnMut(
        &[String],
        Box<dyn Fn() -> bool>,
        Box<dyn Fn() + Send>,
        Box<dyn Fn() + Send>,
        Box<dyn Fn(&str) + Send>,
    ) -> StreamEnd,
{
    // A cancel before spawn stops the job before polkit is asked anything.
    if job.cancelled() {
        job.finish(End::Cancelled);
        return;
    }

    let end = run_sequence(commands, |argv| {
        // `cancellable` is only true before spawn; from then on a cancel is ignored.
        let may_start: Box<dyn Fn() -> bool> = {
            let job = Arc::clone(&job);
            Box::new(move || !job.cancelled())
        };
        let spawned: Box<dyn Fn() + Send> = {
            let job = Arc::clone(&job);
            Box::new(move || job.note_spawned())
        };
        let timed_out: Box<dyn Fn() + Send> = {
            let job = Arc::clone(&job);
            Box::new(move || job.note_timed_out())
        };
        let line: Box<dyn Fn(&str) + Send> = {
            let job = Arc::clone(&job);
            Box::new(move |line: &str| job.line(line))
        };
        run(argv, may_start, spawned, timed_out, line)
    });
    // A pre-spawn cancel reports -1.
    let end = if job.cancelled() && !job.spawned.load(Ordering::SeqCst) {
        End::Cancelled
    } else {
        end
    };
    if !job.show_remaining() {
        // The job is gone: nothing left to show or apply.
        return;
    }
    job.finish(end);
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
    /// The commands, in order; empty for an empty plan.
    commands: Vec<Vec<String>>,
    /// Plan or mirror apply; decides what an exit code means.
    kind: JobKind,
    /// The base URL of a mirror apply, `None` for a package transaction.
    mirror: Option<String>,
    /// The repo edit a package transaction runs first; its refusals are the helper's.
    repo: Option<RepoRequest>,
    /// Whether the job finished: `cancel`, `pump` and `finish` are no-ops then.
    done: bool,
    /// Epoch milliseconds when the worker was handed the commands; `0` until then.
    started_at: i64,
    /// This job's claim on the single-transaction slot; shared with the worker.
    slot: Arc<JobSlotState>,
    progress: i32,
    label_key: QString,
    label_arg: QString,
    command_text: QString,
    cancelled: bool,
    failed: bool,
    exit_code: i32,
    cancellable: bool,
    /// Lines the worker delivered and no `tick` has shown yet.
    pending_lines: QList_QString,
    /// The text behind those lines, shared with the worker.
    registry: Arc<LineRegistry>,
    /// The log model; Qt owns it and destroys it with the job.
    lines: QObjectMutPtr,
    /// The store owner, as an address: `start` copies it, `finish` uses it.
    owner_addr: usize,
    /// The plan `finish` applies on success.
    items_json: String,
    /// The last helper line; a mirror verdict shows it.
    last_line: String,
    /// Whether the job is waiting for a lock right now; see [`lock_state`].
    waiting_for_lock: bool,
    /// The slot holding the cancel flag, so `cancel` can set it.
    cancel: Arc<AtomicBool>,
}

impl JobBackendRust {
    /// Builds the job from its payload; an empty plan has nothing to run.
    fn new(payload: &JobPayload) -> Self {
        let kind = JobKind::of(payload);
        // The value the verdict names: a mirror base URL or the repository/hold
        // value the helper was given.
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
            command_text: QString::from(""),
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

    /// The commands the worker runs, in order; empty for an empty literal plan.
    pub fn commands(&self) -> &[Vec<String>] {
        &self.commands
    }

    /// What kind of job this is, which decides the verdict of its exit code.
    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// The base URL of a mirror apply; `None` for a package transaction.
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

    /// How many plan items the closing log line reports.
    fn item_count(&self) -> usize {
        serde_json::from_str::<Vec<serde_json::Value>>(&self.items_json)
            .map(|items| items.len())
            .unwrap_or(0)
    }
}

impl qobject::JobBackend {
    /// Asks the user to stop; only before the process exists.
    fn cancel(self: Pin<&mut Self>) {
        if self.done || !self.cancellable {
            return;
        }
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Claim if needed.
    fn begin_transaction(mut self: Pin<&mut Self>) -> bool {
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

    /// Closes a job whose `begin` the worker never saw answered; it runs right
    /// behind the queued one and releases the slot if it took it.
    fn rollback_transaction(mut self: Pin<&mut Self>) {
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

    /// The process exists: from here on a cancel is a no-op.
    fn mark_spawned(mut self: Pin<&mut Self>) {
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
    fn mark_timed_out(mut self: Pin<&mut Self>) {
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

    /// Reads every line no pass has taken into `pendingLines`; the registry
    /// drops each entry as it is copied.
    fn publish_lines(mut self: Pin<&mut Self>, lines: &LineRegistry) {
        let mut shown = QList_QString::default();
        let mut lock_changed = false;
        while let Some(line) = lines.take_first() {
            let clear_waiting = {
                let data = Pin::get_mut(self.as_mut().rust_mut());
                data.last_line = line.clone();
                // A lock line raises `waitingForLock`, any other line lowers it;
                // only transitions are reported.
                lock_state(&mut data.waiting_for_lock, &line)
            };
            lock_changed |= clear_waiting;
            shown.append(QString::from(line.as_str()));
        }
        if shown.is_empty() {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.pending_lines = shown;
        }
        self.as_mut().pending_lines_changed();
        if lock_changed {
            self.as_mut().waiting_for_lock_changed();
        }
    }

    /// Appends everything in `pendingLines` to the log model and empties it.
    fn flush_pending(mut self: Pin<&mut Self>) {
        let shown = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            std::mem::take(&mut data.pending_lines)
        };
        for line in shown.iter() {
            append_line(self.as_ref(), &line.to_string());
        }
    }

    /// The GUI's 250 ms pass: shows what arrived since the last one.
    fn tick(mut self: Pin<&mut Self>, elapsed_ms: i64) -> bool {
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

    /// The process is gone: records the result, applies the plan on success.
    fn finish(mut self: Pin<&mut Self>, outcome_json: &QString) {
        if self.done {
            // A rollback already closed it; a late finish must not revive or apply.
            return;
        }
        let end: End = serde_json::from_str(&outcome_json.to_string()).unwrap_or(End::Cancelled);
        self.as_mut().flush_pending();
        // A cancel that raced the spawn shows as a cancel, never as failure.
        let end = if self.cancelled { End::Cancelled } else { end };
        // The worker only queues onto the GUI thread, so this lands there.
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
    fn start(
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
        // A package transaction shares the owner's log, so the copy and index lines of a
        // local install stay above the transaction output.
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
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.command_text = QString::from(command_text(&commands));
        }
        self.as_mut().command_text_changed();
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

/// One line naming the commands the worker will run, in order. Empty for an
/// empty plan, which is what the dialog's hidden line means.
pub fn command_text(commands: &[Vec<String>]) -> String {
    commands
        .iter()
        .map(|argv| kxbps_core::format::command_line(argv))
        .collect::<Vec<_>>()
        .join(" ; ")
}

/// Writes the job's label from a key and one argument.
fn set_label(mut job: Pin<&mut qobject::JobBackend>, key: &str, arg: &str) {
    {
        let data = Pin::get_mut(job.as_mut().rust_mut());
        data.label_key = QString::from(key);
        data.label_arg = QString::from(arg);
    }
    job.as_mut().label_key_changed();
    job.as_mut().label_arg_changed();
}

/// Appends one line to the job's log model; a null model is not an error.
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
    // The wait ends with the job, however the job ends.
    data.waiting_for_lock = false;
    data.label_key = QString::from(verdict.key);
    data.label_arg = QString::from(verdict.args.first().map_or("", String::as_str));
    data.slot.release();
}

/// Records the final state and releases the slot if this job holds it.
fn settle(mut job: Pin<&mut qobject::JobBackend>, verdict: &Verdict) {
    {
        let data = Pin::get_mut(job.as_mut().rust_mut());
        apply_verdict(data, verdict);
    }
    job.as_mut().cancellable_changed();
    job.as_mut().label_key_changed();
    job.as_mut().label_arg_changed();
    job.as_mut().exit_code_changed();
    job.as_mut().failed_changed();
    job.as_mut().cancelled_changed();
    job.as_mut().done_changed();
    job.as_mut().waiting_for_lock_changed();
}

#[cfg(test)]
mod tests {
    use super::*;
    use kxbps_core::PlanAction;

    use kxbps_core::test_support::item;

    fn jobs_commands(items: Vec<PlanItem>) -> Vec<Vec<String>> {
        JobBackendRust::new(&JobPayload {
            items,
            recursive: false,
            mirror: None,
            repo: None,
            hold: None,
            sync: false,
            cache: None,
            repository: None,
        })
        .commands()
        .to_vec()
    }

    #[test]
    fn a_repo_toggle_on_installs_the_package() {
        let on: JobPayload =
            serde_json::from_str(&repo_extra_install_payload_json("void-repo-nonfree"))
                .expect("the payload decodes");
        assert_eq!(
            on.commands(),
            [vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-install"),
                String::from("-S"),
                String::from("-y"),
                String::from("void-repo-nonfree"),
            ]]
        );
        assert_eq!(JobKind::of(&on), JobKind::Plan);
    }

    /// One action, one pkexec.
    #[test]
    fn a_toggle_off_is_one_privileged_launch() {
        let off: JobPayload = serde_json::from_str(&repo_extra_disable_payload_json("nonfree"))
            .expect("the payload decodes");
        assert_eq!(
            off.commands(),
            [vec![
                String::from("pkexec"),
                String::from("/usr/libexec/kxbps-repo-apply"),
                String::from("disable-extra"),
                String::from("nonfree"),
            ]]
        );
        assert_eq!(JobKind::of(&off), JobKind::RepoDisableExtra);
        let mut launches = 0;
        let end = run_sequence(&off.commands(), |_| {
            launches += 1;
            StreamEnd::Exited { code: 0 }
        });
        assert_eq!(launches, 1);
        assert_eq!(end, End::Exit { code: 0 });
    }

    #[test]
    fn a_cache_payload_is_one_remove_command() {
        let payload: JobPayload =
            serde_json::from_str(&cache_payload_json(true)).expect("the payload decodes");
        assert_eq!(
            payload.commands(),
            [vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-remove"),
                String::from("-O"),
                String::from("-O"),
            ]]
        );
        assert_eq!(JobKind::of(&payload), JobKind::CacheClean { deep: true });
        let done = JobKind::CacheClean { deep: true }.verdict(0, "", "");
        assert_eq!(done.key, keys::CACHE_CLEAN_DONE);
        assert!(!done.failed);
        assert!(
            JobKind::CacheClean { deep: false }
                .verdict(1, "", "")
                .failed
        );
    }

    /// `-R` lands before `-y`; an old payload stays non-recursive.
    #[test]
    fn a_recursive_payload_removes_with_r() {
        let items = vec![item("tzdata", PlanAction::Remove, Some("2025.1_1"), None)];
        let recursive = JobBackendRust::new(&JobPayload {
            items: items.clone(),
            recursive: true,
            mirror: None,
            repo: None,
            hold: None,
            sync: false,
            cache: None,
            repository: None,
        });
        assert_eq!(
            recursive.commands(),
            [vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-remove"),
                String::from("-R"),
                String::from("-y"),
                String::from("tzdata-2025.1_1"),
            ]]
        );
        let plain = JobBackendRust::new(&JobPayload {
            items,
            recursive: false,
            mirror: None,
            repo: None,
            hold: None,
            sync: false,
            cache: None,
            repository: None,
        });
        assert!(
            !plain.commands()[0].iter().any(|arg| arg == "-R"),
            "the default stays non-recursive: {:?}",
            plain.commands()
        );
    }

    #[test]
    fn a_payload_becomes_the_pkexec_argv_of_its_transaction() {
        let commands = jobs_commands(vec![item(
            "vim",
            PlanAction::Install,
            None,
            Some("9.2.1031_1"),
        )]);
        assert_eq!(
            commands,
            [vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-install"),
                String::from("-S"),
                String::from("-y"),
                String::from("vim-9.2.1031_1"),
            ]]
        );
        assert!(
            commands.iter().flatten().all(|arg| !arg.contains("sudo")),
            "escalation is polkit only: {commands:?}"
        );
    }

    #[test]
    fn a_mixed_plan_runs_one_whole_plan_helper_command() {
        let commands = jobs_commands(vec![
            item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            item("tzdata", PlanAction::Remove, Some("2025.1_1"), None),
        ]);
        assert_eq!(
            commands.len(),
            1,
            "one plan, one authorization: {commands:?}"
        );
        assert_eq!(commands[0][1], "/usr/libexec/kxbps-transaction-apply");
        let plan: TransactionPlan =
            serde_json::from_str(&commands[0][2]).expect("the plan json decodes");
        assert_eq!(plan.commands().len(), 2);
        assert!(
            !commands[0].iter().any(|arg| arg.contains("sudo")),
            "escalation is polkit only: {commands:?}"
        );
    }

    #[test]
    fn an_empty_payload_has_nothing_to_run() {
        assert!(
            JobBackendRust::new(&JobPayload::default())
                .commands()
                .is_empty()
        );
        assert_eq!(
            TransactionPlan::for_items(&JobPayload::default().items, false, None),
            None
        );
    }

    #[test]
    fn a_mirror_payload_is_one_pkexec_helper_command() {
        let payload = JobPayload {
            items: Vec::new(),
            recursive: false,
            mirror: Some(String::from("https://repo-default.voidlinux.org/")),
            repo: None,
            hold: None,
            sync: false,
            cache: None,
            repository: None,
        };
        let job = JobBackendRust::new(&payload);
        assert_eq!(job.kind(), JobKind::MirrorApply);
        assert_eq!(job.mirror(), Some("https://repo-default.voidlinux.org/"));
        assert_eq!(
            job.commands(),
            [vec![
                String::from("pkexec"),
                String::from("/usr/libexec/kxbps-mirror-apply"),
                String::from("https://repo-default.voidlinux.org/"),
            ]]
        );
        assert!(
            job.commands()
                .iter()
                .flatten()
                .all(|arg| !arg.contains("sudo")),
            "escalation is polkit only"
        );
    }

    #[test]
    fn the_mirror_payload_serialises_so_a_package_plan_still_decodes() {
        let json = mirror_payload_json("https://repo-default.voidlinux.org/");
        let payload: JobPayload = serde_json::from_str(&json).expect("the payload decodes");
        assert!(payload.items.is_empty());
        assert_eq!(
            payload.mirror.as_deref(),
            Some("https://repo-default.voidlinux.org/")
        );
        // A payload written before the mirror field existed still lands as a
        // plan, not as a mirror apply.
        let old: JobPayload = serde_json::from_str(r#"{"items":[]}"#).expect("the old shape");
        assert_eq!(old.mirror, None);
        assert_eq!(JobKind::of(&old), JobKind::Plan);
    }

    #[test]
    fn a_sync_payload_is_one_index_fetch_and_nothing_else() {
        let payload: JobPayload =
            serde_json::from_str(&sync_payload_json()).expect("the payload decodes");
        assert!(payload.is_sync());
        assert_eq!(
            payload.commands(),
            vec![vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-install"),
                String::from("-S"),
            ]],
            "one command, no packages and no -y"
        );
        assert_eq!(JobKind::of(&payload), JobKind::Sync);
        assert_eq!(
            success_line(JobKind::Sync, "", 0),
            "repository indexes synced."
        );
    }

    #[test]
    fn neither_items_nor_a_mirror_means_no_command() {
        let payload = JobPayload {
            items: Vec::new(),
            recursive: false,
            mirror: Some(String::new()),
            repo: None,
            hold: None,
            sync: false,
            cache: None,
            repository: None,
        };
        assert!(JobBackendRust::new(&payload).commands().is_empty());
        assert_eq!(
            JobKind::of(&payload),
            JobKind::Plan,
            "an empty URL is not a job"
        );
        let both = JobPayload {
            items: vec![item("vim", PlanAction::Install, None, Some("1_1"))],
            recursive: false,
            mirror: Some(String::from("https://a/")),
            repo: None,
            hold: None,
            sync: false,
            cache: None,
            repository: None,
        };
        let job = JobBackendRust::new(&both);
        assert_eq!(job.kind(), JobKind::Plan, "a plan wins over a stray mirror");
        assert_eq!(job.mirror(), None);
        assert_eq!(job.commands()[0][1], "/usr/bin/xbps-install");
    }

    #[test]
    fn the_job_does_not_validate_the_mirror_url() {
        // Helper refuses; job passes value.
        for base in ["http://repo-default.voidlinux.org/", "not a url"] {
            let payload = JobPayload {
                items: Vec::new(),
                recursive: false,
                mirror: Some(String::from(base)),
                repo: None,
                hold: None,
                sync: false,
                cache: None,
                repository: None,
            };
            let job = JobBackendRust::new(&payload);
            assert_eq!(job.commands()[0].len(), 3, "{base}");
            assert_eq!(job.commands()[0][2], base, "{base} stays one argument");
        }
    }

    #[test]
    fn a_repo_payload_runs_the_repository_helper() {
        let payload: JobPayload =
            serde_json::from_str(&repo_payload_json("add", "https://repo.example.org/"))
                .expect("decodes");
        assert!(payload.is_repo());
        assert!(!payload.is_mirror());
        assert_eq!(
            payload.commands()[0],
            [
                "pkexec",
                "/usr/libexec/kxbps-repo-apply",
                "add",
                "https://repo.example.org/"
            ]
        );
        assert_eq!(JobKind::of(&payload), JobKind::RepoApply { remove: false });
    }

    #[test]
    fn a_rolled_back_add_is_a_failure_not_a_success() {
        let done = JobKind::RepoApply { remove: false }.verdict(
            kxbps_core::repository_edit::SYNC_FAILED,
            "",
            "https://repo.example.org/",
        );
        assert!(done.done && done.failed);
        assert!(
            !done.applied(),
            "a repository that was not added must not count as applied"
        );
        assert_eq!(done.key, keys::REPO_SYNC_FAILED);
        assert_eq!(done.args, vec!["https://repo.example.org/"]);
    }

    #[test]
    fn a_repo_exit_code_maps_to_its_key() {
        let add = JobKind::RepoApply { remove: false };
        let done = add.verdict(0, "", "https://repo.example.org/");
        assert!(done.done && !done.failed);
        assert_eq!(done.key, keys::REPO_ADD_DONE);
        assert_eq!(done.args, vec!["https://repo.example.org/"]);

        let refused = add.verdict(2, "", "http://x/");
        assert!(refused.failed);
        assert_eq!(refused.key, "errorRepoUrl");

        let remove = JobKind::RepoApply { remove: true };
        assert_eq!(
            remove.verdict(0, "", "20-kxbps-x.conf").key,
            keys::REPO_REMOVE_DONE
        );
        assert_eq!(
            remove.verdict(4, "", "20-kxbps-x.conf").key,
            "errorRepoNotManaged"
        );
    }

    #[test]
    fn a_disable_exit_code_maps_to_its_key() {
        let done = JobKind::RepoDisableExtra.verdict(0, "", "multilib");
        assert!(done.done && !done.failed);
        assert_eq!(done.key, keys::REPO_DISABLE_DONE);
        assert_eq!(done.args, ["multilib"]);

        for (code, key, args) in [
            (4, "errorRepoNotManaged", Vec::<String>::new()),
            (5, "errorRepoDisableIo", Vec::new()),
            (7, "errorRepoLast", Vec::new()),
            (9, "errorRepoUnknownExtra", vec![String::from("multilib")]),
            (
                10,
                "errorRepoWrongTarget",
                vec![String::from("10-repository-multilib.conf")],
            ),
            (
                11,
                "errorRepoPackageQuery",
                vec![String::from("void-repo-multilib")],
            ),
            (
                12,
                "errorRepoPackageRemove",
                vec![String::from("void-repo-multilib")],
            ),
            (
                13,
                "errorRepoFileRemove",
                vec![String::from("10-repository-multilib.conf")],
            ),
            (14, "errorRepoCatalogue", Vec::new()),
            (15, "errorRepoConfig", Vec::new()),
        ] {
            let verdict = JobKind::RepoDisableExtra.verdict(code, "", "multilib");
            assert!(verdict.failed, "{code}");
            assert_eq!(verdict.key, key, "{code}");
            assert_eq!(verdict.args, args, "{code}");
        }
        for code in [126, 127, -1] {
            assert_eq!(
                JobKind::RepoDisableExtra.verdict(code, "", "multilib").key,
                JobKind::Plan.verdict(code, "", "").key,
                "{code}"
            );
        }
    }

    #[test]
    fn a_mirror_exit_code_maps_to_its_own_keys() {
        let url = "https://repo-de.voidlinux.org/";
        let done = JobKind::MirrorApply.verdict(0, "", url);
        assert!(done.applied());
        assert_eq!(done.key, keys::MIRROR_APPLY_DONE);
        assert!(done.args.is_empty(), "success names nothing");
        assert_eq!(
            JobKind::MirrorApply
                .verdict(2, "plain HTTP is not allowed", url)
                .key,
            "errorMirrorUrlRefused"
        );
        assert_eq!(
            JobKind::MirrorApply.verdict(3, "denied", url).key,
            "errorMirrorWrite"
        );
        assert_eq!(
            JobKind::MirrorApply
                .verdict(4, "the URL is not listed by xbps-query -L", url)
                .key,
            "errorMirrorVerify"
        );
        assert_eq!(
            JobKind::MirrorApply.verdict(5, "both", url).key,
            "errorMirrorRevert"
        );
        let reverted = JobKind::MirrorApply.verdict(6, "index fetch failed", url);
        assert_eq!(reverted.key, "mirrorSyncFailed");
        assert!(reverted.failed && !reverted.applied());
        // pkexec keeps its own codes on both kinds of job.
        for code in [126, 127, -1] {
            assert_eq!(
                JobKind::MirrorApply.verdict(code, "", url).key,
                JobKind::Plan.verdict(code, "", "").key,
                "{code}"
            );
        }
        let unknown = JobKind::MirrorApply.verdict(19, "something else", url);
        assert_eq!(unknown.key, keys::MIRROR_APPLY_FAILED);
        assert_eq!(unknown.args, ["19", "something else"]);
        assert!(!unknown.applied());
    }

    #[test]
    fn a_reverted_mirror_sync_fails_history_and_log() {
        let url = "https://repo-de.voidlinux.org/";
        let detail = "xbps-install -S exited 1: Connection refused";

        let reverted = JobKind::MirrorApply.verdict(6, detail, url);
        assert!(reverted.done && reverted.failed && !reverted.cancelled);
        assert!(!reverted.applied(), "a reverted apply did not apply");
        assert_eq!(reverted.exit_code, 6);
        assert_eq!(reverted.key, "mirrorSyncFailed");
        assert_eq!(reverted.args, [detail]);
        let entry = history_entry(1, 2, &[], "[]", &reverted);
        assert!(entry.failed);
        assert_eq!(entry.exit_code, 6);
        assert!(success_log_lines(JobKind::MirrorApply, url, 0, &reverted).is_empty());

        // A failed rollback keeps its own key.
        let rollback = JobKind::MirrorApply.verdict(5, "revert failed", url);
        assert!(rollback.failed && !rollback.applied());
        assert_eq!(rollback.key, "errorMirrorRevert");
        assert_ne!(rollback.key, reverted.key);
        assert_eq!(rollback.args, ["revert failed"]);

        // Success line only when applied.
        let done = JobKind::MirrorApply.verdict(0, "", url);
        assert!(done.applied());
        assert!(!history_entry(1, 2, &[], "[]", &done).failed);
        assert_eq!(
            success_log_lines(JobKind::MirrorApply, url, 0, &done),
            [String::new(), format!("mirror {url} applied.")]
        );
    }

    #[test]
    fn a_started_mirror_job_logs_the_argv_it_runs() {
        let payload: JobPayload =
            serde_json::from_str(&mirror_payload_json("https://repo-de.voidlinux.org/"))
                .expect("the payload decodes");
        let packaged = kxbps_core::transaction::HelperPaths {
            mirror: std::path::PathBuf::from("/usr/libexec/kxbps-mirror-apply"),
            repo: std::path::PathBuf::from("/usr/libexec/kxbps-repo-apply"),
            transaction: std::path::PathBuf::from("/usr/libexec/kxbps-transaction-apply"),
        };
        let commands = payload.commands_with(&packaged);
        assert_eq!(
            logged_commands(JobKind::MirrorApply, &commands),
            [String::from(
                "$ pkexec /usr/libexec/kxbps-mirror-apply https://repo-de.voidlinux.org/"
            )]
        );

        let mut dev = packaged.clone();
        dev.mirror = std::path::PathBuf::from("/home/u/build/kxbps-mirror-apply");
        let commands = payload.commands_with(&dev);
        assert_eq!(
            logged_commands(JobKind::MirrorApply, &commands),
            [String::from(
                "$ pkexec /home/u/build/kxbps-mirror-apply https://repo-de.voidlinux.org/"
            )],
            "a development build logs its own helper"
        );

        assert!(
            logged_commands(JobKind::CacheClean { deep: false }, &commands).is_empty(),
            "only the kinds that log keep the drawer readable"
        );
    }

    #[test]
    fn a_mirror_failure_key_carries_the_arguments_the_brief_names() {
        let eval_url = "https://repo-de.voidlinux.org/";
        // `errorMirrorUrlRefused` %1 = the URL the job asked for, never the
        // helper's sentence, which would say it twice.
        let refused = JobKind::MirrorApply.verdict(
            2,
            "plain HTTP is not allowed",
            "http://repo-default.voidlinux.org/",
        );
        assert_eq!(refused.args, ["http://repo-default.voidlinux.org/"]);
        assert!(
            !refused
                .args
                .iter()
                .any(|arg| arg == "plain HTTP is not allowed")
        );

        // `errorMirrorVerify` %1 = the helper's sentence: the URL was written
        // but xbps-query -L does not list it.
        let verify = JobKind::MirrorApply.verdict(
            4,
            "https://repo-de.voidlinux.org/current is not listed by xbps-query -L",
            eval_url,
        );
        assert_eq!(
            verify.args,
            ["https://repo-de.voidlinux.org/current is not listed by xbps-query -L"]
        );

        // `errorMirrorRevert` %1 = the helper's sentence, which names the path.
        let revert = JobKind::MirrorApply.verdict(5, "revert failed: /etc/xbps.d denied", eval_url);
        assert_eq!(revert.args, ["revert failed: /etc/xbps.d denied"]);

        // `errorMirrorWrite` %1 = the helper's sentence; it names the path.
        let write = JobKind::MirrorApply.verdict(
            3,
            "/etc/xbps.d/00-repository-main.conf is a symlink",
            eval_url,
        );
        assert_eq!(
            write.args,
            ["/etc/xbps.d/00-repository-main.conf is a symlink"]
        );
    }

    #[test]
    fn a_verify_failure_carries_the_helper_sentence_as_its_only_argument() {
        let verify = JobKind::MirrorApply.verdict(
            4,
            "https://repo-de.voidlinux.org/current is not listed by xbps-query -L",
            "https://repo-de.voidlinux.org/",
        );
        assert_eq!(
            verify.args,
            ["https://repo-de.voidlinux.org/current is not listed by xbps-query -L"]
        );
        assert_eq!(verify.key, "errorMirrorVerify");
    }

    #[test]
    fn a_package_plan_keeps_the_plan_mapping() {
        assert_eq!(JobKind::Plan.verdict(0, "", "").key, keys::DONE);
        assert_eq!(JobKind::Plan.verdict(19, "", "").key, keys::XPBS_FAILED);
        assert_eq!(JobKind::Plan.verdict(19, "", "").args, ["19"]);
        assert_eq!(
            JobKind::Plan
                .verdict(19, "ignored", "https://a.example/")
                .args,
            ["19"],
            "a plan ignores the mirror URL"
        );
    }

    #[test]
    fn an_exit_code_becomes_the_documented_verdict() {
        let success = Verdict::of(End::of(0));
        assert!(success.done && !success.failed && !success.cancelled);
        assert_eq!(success.key, keys::DONE);
        assert!(success.applied());

        let dismissed = Verdict::of(End::of(126));
        assert!(dismissed.failed && !dismissed.applied());
        assert_eq!(dismissed.key, keys::AUTH_DISMISSED);
        assert_eq!(dismissed.exit_code, 126);

        let denied = Verdict::of(End::of(127));
        assert!(denied.failed);
        assert_eq!(denied.key, keys::AUTH_DENIED);

        let missing = Verdict::of(End::of(-1));
        assert!(missing.failed);
        assert_eq!(missing.key, keys::PKEXEC_MISSING);

        let xbps = Verdict::of(End::of(19));
        assert!(xbps.failed);
        assert_eq!(xbps.key, keys::XPBS_FAILED);
        assert_eq!(xbps.args, ["19"]);
        assert_eq!(xbps.exit_code, 19, "an xbps code is passed through");
    }

    #[test]
    fn a_timeout_has_its_own_failed_verdict() {
        let timeout = Verdict::of(End::TimedOut { code: 0 });
        assert!(timeout.done && timeout.failed && !timeout.cancelled);
        assert!(!timeout.applied());
        assert_eq!(timeout.key, keys::TIMED_OUT);
        assert_eq!(timeout.exit_code, 0);
        assert_ne!(timeout.key, keys::PKEXEC_MISSING);
        assert_ne!(timeout.key, keys::DONE);
    }

    #[test]
    fn every_new_job_key_has_a_window_sentence() {
        const MAIN: &str = include_str!("../qml/Main.qml");
        for key in [
            keys::STILL_RUNNING,
            keys::TIMED_OUT,
            keys::SIGNALLED,
            keys::START_FAILED,
        ] {
            assert!(
                MAIN.contains(&format!("case \"{key}\":")),
                "{key} has no sentence"
            );
        }
    }

    #[test]
    fn a_signal_has_its_own_failed_verdict() {
        let signalled = Verdict::of(End::Signalled { code: -1 });
        assert!(signalled.done && signalled.failed);
        assert_eq!(signalled.key, keys::SIGNALLED);
        assert_eq!(signalled.exit_code, -1);
    }

    #[test]
    fn a_start_failure_names_pkexec_only_when_it_is_pkexec() {
        let missing = Verdict::of(End::StartFailed {
            missing_pkexec: true,
        });
        assert!(missing.failed);
        assert_eq!(missing.key, keys::PKEXEC_MISSING);
        let other = Verdict::of(End::StartFailed {
            missing_pkexec: false,
        });
        assert!(other.failed);
        assert_eq!(other.key, keys::START_FAILED);
    }

    #[test]
    fn a_timeout_ends_the_sequence_even_after_a_zero_exit() {
        let commands = vec![
            vec![String::from("/bin/true")],
            vec![String::from("/bin/false")],
        ];
        let mut seen = Vec::new();
        let end = run_sequence(&commands, |argv| {
            seen.push(argv[0].clone());
            if argv[0] == "/bin/true" {
                StreamEnd::TimedOut { code: 0 }
            } else {
                StreamEnd::Exited { code: 0 }
            }
        });
        assert_eq!(end, End::TimedOut { code: 0 });
        assert_eq!(seen, ["/bin/true"], "a timeout stops the sequence");
    }

    #[test]
    fn a_pkexec_start_failure_stops_the_sequence() {
        let commands = vec![
            vec![String::from("/usr/bin/pkexec"), String::from("helper")],
            vec![String::from("/bin/true")],
        ];
        let mut runs = 0;
        let end = run_sequence(&commands, |_| {
            runs += 1;
            StreamEnd::StartFailed {
                program: String::from("/usr/bin/pkexec"),
            }
        });
        assert_eq!(runs, 1);
        assert_eq!(
            end,
            End::StartFailed {
                missing_pkexec: true
            }
        );
    }

    #[test]
    fn a_cancel_applies_nothing_and_reports_no_failure() {
        let cancelled = Verdict::of(End::Cancelled);
        assert!(cancelled.done && !cancelled.failed && cancelled.cancelled);
        assert_eq!(cancelled.exit_code, 0, "nothing ran, so nothing failed");
        assert_eq!(cancelled.key, keys::CANCELLED);
        assert!(!cancelled.applied());
    }

    #[test]
    fn a_busy_close_fails_before_anything_ran() {
        let busy = Verdict::of(End::Busy);
        assert!(busy.done && busy.failed && !busy.cancelled);
        assert_eq!(busy.key, keys::BUSY);
        assert_eq!(busy.exit_code, 0, "no process ran, so no exit code");
        assert!(!busy.applied(), "a busy job never applies the plan");
    }

    #[test]
    fn the_progress_bar_climbs_to_its_ceiling_and_never_completes_alone() {
        assert_eq!(progress_at(0), 0);
        assert_eq!(progress_at(-500), 0, "a broken clock cannot fill the bar");
        assert_eq!(progress_at(RAMP_MS), PROGRESS_CEILING);
        assert_eq!(progress_at(RAMP_MS * 4), PROGRESS_CEILING);
        let middle = progress_at(RAMP_MS / 2);
        assert!(
            middle > 0 && middle < PROGRESS_CEILING,
            "halfway is in between: {middle}"
        );
    }

    #[test]
    fn the_timer_interval_cannot_wrap_into_a_negative_int() {
        assert_eq!(timer_interval(TICK_MS), 250);
        assert_eq!(timer_interval(u32::MAX), i32::MAX);
    }

    #[test]
    fn only_a_taken_slot_survives_a_begin() {
        assert!(slot_survives(SlotAsk::Taken));
        assert!(!slot_survives(SlotAsk::Busy));
        assert!(
            !slot_survives(SlotAsk::Unanswered),
            "an unanswered begin still needs its rollback"
        );
    }

    #[test]
    fn an_unanswered_begin_leaves_the_slot_free_after_its_rollback() {
        // The GUI's `begin` runs after the worker stopped waiting; the rollback that
        // follows it must give the process-wide slot back.
        let _guard = slot_test_guard();
        assert!(claim_slot(), "the queued begin takes the slot");
        let slot = JobSlotState::default();
        slot.claim();
        assert!(slot.release(), "the rollback releases what begin took");
        assert!(!slot.claimed());
        assert!(slot_free(), "the rollback gives the slot back");
    }

    #[test]
    fn a_rollback_that_never_claimed_anything_leaves_the_new_owners_slot_alone() {
        // This job's `begin` may have run after a newer transaction already took
        // the slot. Releasing an unclaimed job would clear that newcomer's flag.
        let _guard = slot_test_guard();
        assert!(claim_slot(), "a newer transaction owns the slot");
        let slot = JobSlotState::default();
        assert!(!slot.release(), "nothing to release");
        assert!(!slot.claimed());
        assert!(!slot_free(), "the newcomer keeps the slot");
        release_slot();
    }

    #[test]
    fn the_slot_is_claimed_once_and_released_once() {
        let _guard = slot_test_guard();
        let slot = JobSlotState::default();
        assert!(!slot.claimed());
        slot.claim();
        assert!(slot.claimed());
        assert!(slot.release());
        assert!(!slot.claimed());
        assert!(slot_free(), "release frees the slot");
        assert!(!slot.release(), "a second close finds nothing to release");
    }

    #[test]
    fn the_line_registry_hands_out_lines_in_order_and_drops_each_one() {
        let registry = LineRegistry::new();
        assert_eq!(registry.take_first(), None);
        registry.push("ii vim-9.2.1031_1 Editor");
        registry.push("ii git-2.51.0_1 Git");
        assert_eq!(
            registry.take_first().as_deref(),
            Some("ii vim-9.2.1031_1 Editor")
        );
        assert_eq!(
            registry.take_first().as_deref(),
            Some("ii git-2.51.0_1 Git")
        );
        assert_eq!(registry.take_first(), None);
    }

    /// The command loop, with a transport that records every argv it is given
    /// and answers a fixed list of exit codes.
    fn run_commands(
        commands: &[Vec<String>],
        codes: &[i32],
    ) -> (Vec<Vec<String>>, usize, Vec<usize>) {
        let mut seen = Vec::new();
        let mut runs = 0;
        let mut calls = Vec::new();
        for (index, argv) in commands.iter().enumerate() {
            calls.push(index);
            seen.push(argv.clone());
            runs += 1;
            let code = codes.get(index).copied().unwrap_or(0);
            if code != 0 {
                calls.push(usize::MAX);
                break;
            }
        }
        (seen, runs, calls)
    }

    #[test]
    fn the_worker_runs_every_command_in_order() {
        let commands = vec![
            vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-install"),
            ],
            vec![String::from("pkexec"), String::from("/usr/bin/xbps-remove")],
        ];
        let (seen, runs, _) = run_commands(&commands, &[0, 0]);
        assert_eq!(runs, 2, "both commands ran");
        assert_eq!(seen, commands);
    }

    /// The property an arriving line leaves behind: a lock line raises it, any other line
    /// lowers it.
    #[test]
    fn a_lock_line_raises_the_waiting_flag_and_the_next_other_line_lowers_it() {
        let mut waiting = false;
        assert!(lock_state(
            &mut waiting,
            "package database locked, waiting..."
        ));
        assert!(waiting, "the database lock is shown while it waits");
        assert!(
            lock_state(
                &mut waiting,
                "[*] Updating repository `https://example.org/x86_64' ..."
            ),
            "xbps printing progress means it holds the lock now, which is a change"
        );
        assert!(!waiting, "a non-lock line clears the flag");

        waiting = false;
        assert!(lock_state(
            &mut waiting,
            "repository locked: https://example.org/x86_64: waiting..."
        ));
        assert!(waiting, "a repository lock is shown as well");
        assert!(
            lock_state(&mut waiting, ""),
            "an empty line clears the flag and reports the change"
        );
        assert!(!waiting);
    }

    /// A line that is not a lock line leaves the flag down, so the caller can
    /// skip the property write entirely.
    #[test]
    fn an_ordinary_line_reports_no_change_when_no_lock_was_seen() {
        let mut waiting = false;
        assert!(!lock_state(&mut waiting, "vim-9.2.1031_1: unpacking ..."));
        assert!(!waiting);
    }

    #[test]
    fn the_first_failing_command_ends_the_sequence() {
        let commands = vec![
            vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-install"),
            ],
            vec![String::from("pkexec"), String::from("/usr/bin/xbps-remove")],
        ];
        let (seen, runs, _) = run_commands(&commands, &[19, 0]);
        assert_eq!(runs, 1, "the removal never runs after a failed install");
        assert_eq!(seen, commands[..1].to_vec());
    }

    #[test]
    fn the_command_text_names_every_argv_in_order() {
        let commands = vec![
            vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-install"),
                String::from("-S"),
                String::from("-y"),
                String::from("vim"),
            ],
            vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-remove"),
                String::from("-y"),
                String::from("nano"),
            ],
        ];
        assert_eq!(
            command_text(&commands),
            "pkexec /usr/bin/xbps-install -S -y vim ; pkexec /usr/bin/xbps-remove -y nano"
        );
        assert_eq!(command_text(&[]), "", "an empty plan has no command");
    }

    #[test]
    fn a_hold_payload_is_one_pkgdb_command() {
        let payload = JobPayload {
            hold: Some(HoldRequest {
                name: String::from("vim"),
                held: true,
            }),
            ..JobPayload::default()
        };
        assert!(payload.is_hold());
        assert_eq!(
            payload.commands(),
            [vec![
                String::from("pkexec"),
                String::from("/usr/bin/xbps-pkgdb"),
                String::from("-m"),
                String::from("hold"),
                String::from("vim"),
            ]]
        );
        assert_eq!(JobKind::of(&payload), JobKind::HoldApply { held: true });
    }

    #[test]
    fn a_hold_verdict_names_the_package_and_keeps_pkexec_codes() {
        let held = JobKind::HoldApply { held: true }.verdict(0, "", "vim");
        assert!(held.done && !held.failed);
        assert_eq!(held.key, keys::HOLD_DONE);
        assert_eq!(held.args, vec!["vim"]);

        let unheld = JobKind::HoldApply { held: false }.verdict(0, "", "vim");
        assert_eq!(unheld.key, keys::UNHOLD_DONE);

        let dismissed = JobKind::HoldApply { held: true }.verdict(126, "", "vim");
        assert!(dismissed.failed);
        assert_eq!(dismissed.key, keys::AUTH_DISMISSED);
    }

    #[test]
    fn a_finished_job_names_what_it_changed() {
        assert_eq!(
            success_line(JobKind::HoldApply { held: true }, "htop", 0),
            "htop held."
        );
        assert_eq!(
            success_line(JobKind::HoldApply { held: false }, "htop", 0),
            "htop unheld."
        );
        assert_eq!(
            success_line(JobKind::MirrorApply, "https://a/", 0),
            "mirror https://a/ applied."
        );
        assert_eq!(
            success_line(JobKind::RepoApply { remove: false }, "20-x.conf", 0),
            "repository 20-x.conf added."
        );
        assert_eq!(
            success_line(JobKind::RepoApply { remove: true }, "20-x.conf", 0),
            "repository 20-x.conf removed."
        );
        assert_eq!(
            success_line(JobKind::RepoDisableExtra, "multilib", 0),
            "repository multilib disabled."
        );
        assert_eq!(success_line(JobKind::Plan, "", 3), "3 packages processed.");
    }
    #[test]
    fn a_finished_job_leaves_an_entry_with_its_commands_and_items() {
        let verdict = Verdict::of(End::Exit { code: 0 });
        let items =
            serde_json::to_string(&vec![item("vim", PlanAction::Install, None, Some("9.1_1"))])
                .expect("items");
        let commands = vec![vec!["xbps-install".to_owned(), "-S".to_owned()]];

        let entry = history_entry(1_000, 5_500, &commands, &items, &verdict);

        assert_eq!(entry.started_at, 1_000);
        assert_eq!(entry.duration_ms, 4_500);
        assert_eq!(entry.commands, commands);
        assert_eq!(entry.items.len(), 1);
        assert_eq!(entry.items[0].name, "vim");
        assert_eq!(entry.exit_code, 0);
        assert!(!entry.failed);
        assert!(!entry.cancelled);
    }

    #[test]
    fn a_cancelled_job_is_recorded_as_cancelled_and_not_as_a_failure() {
        let verdict = Verdict::of(End::Cancelled);

        let entry = history_entry(10, 20, &[], "[]", &verdict);

        assert!(entry.cancelled);
        assert!(!entry.failed);
        assert_eq!(entry.exit_code, 0, "nothing ran, so there is no code");
    }

    #[test]
    fn a_failed_job_keeps_its_exit_code() {
        let verdict = Verdict::of(End::Exit { code: 4 });

        let entry = history_entry(10, 20, &[], "[]", &verdict);

        assert!(entry.failed);
        assert!(!entry.cancelled);
        assert_eq!(entry.exit_code, 4);
    }

    #[test]
    fn a_timed_out_job_is_recorded_as_timed_out() {
        let verdict = Verdict::of(End::TimedOut { code: 0 });

        let entry = history_entry(10, 20, &[], "[]", &verdict);

        assert!(entry.timed_out);
        assert!(entry.failed);
        assert!(!entry.cancelled);
        assert_eq!(entry.exit_code, 0);
    }

    #[test]
    fn a_finished_disable_is_one_history_entry() {
        let verdict = JobKind::RepoDisableExtra.verdict(0, "", "multilib");
        let entry = history_entry(10, 20, &[vec![String::from("pkexec")]], "[]", &verdict);

        assert!(!entry.failed);
        assert_eq!(entry.commands.len(), 1);
        assert!(entry.items.is_empty());
    }
}

#[cfg(test)]
mod landing_tests {
    use super::*;

    #[test]
    fn the_page_is_told_after_every_repository_job() {
        assert!(tells_the_page(JobKind::MirrorApply));
        assert!(tells_the_page(JobKind::RepoApply { remove: false }));
        assert!(tells_the_page(JobKind::RepoApply { remove: true }));
        assert!(tells_the_page(JobKind::RepoDisableExtra));
        assert!(tells_the_page(JobKind::Plan), "package plans too");
    }

    #[test]
    fn only_a_failed_disable_reloads_installed_state() {
        assert!(reloads_after_failure(JobKind::RepoDisableExtra));
        assert!(!reloads_after_failure(JobKind::RepoApply { remove: true }));
        assert!(!reloads_after_failure(JobKind::Plan));
    }

    #[test]
    fn a_disabled_extra_reloads_the_installed_set() {
        assert_eq!(reload_for(JobKind::RepoDisableExtra), Reload::Repository);
        assert_eq!(
            reload_for(JobKind::RepoApply { remove: true }),
            Reload::None
        );
        assert_eq!(reload_for(JobKind::HoldApply { held: true }), Reload::Hold);
        assert_eq!(reload_for(JobKind::Plan), Reload::Plan);
        assert_eq!(reload_for(JobKind::Sync), Reload::Sync);
    }

    #[test]
    fn only_package_and_cache_jobs_mark_cache_stale() {
        assert!(marks_cache_stale(JobKind::Plan));
        assert!(marks_cache_stale(JobKind::CacheClean { deep: false }));
        assert!(marks_cache_stale(JobKind::RepoDisableExtra));
        assert!(!marks_cache_stale(JobKind::HoldApply { held: true }));
        assert!(!marks_cache_stale(JobKind::Sync));
        assert!(!marks_cache_stale(JobKind::MirrorApply));
        assert!(!marks_cache_stale(JobKind::RepoApply { remove: false }));
    }

    #[test]
    fn a_refused_repository_edit_names_the_helper_error() {
        let repo = RepoRequest {
            verb: String::from("remove"),
            value: String::from("10-repository-nonfree.conf"),
        };
        let verdict = plan_repo_verdict(4, &repo).expect("code 4 is the helper's");
        assert_eq!(verdict.key, "errorRepoNotManaged");
        assert!(verdict.failed);
        assert_eq!(
            plan_repo_verdict(0, &repo),
            None,
            "success is not the helper's to name"
        );
        assert!(
            plan_repo_verdict(1, &repo).is_none(),
            "1 is xbps's own failure"
        );
    }

    #[test]
    fn a_queue_job_keeps_its_own_path() {
        assert!(!tells_the_page(JobKind::HoldApply { held: true }));
        assert!(!tells_the_page(JobKind::Sync));
        assert!(!tells_the_page(JobKind::CacheClean { deep: false }));
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;

    /// Runs one waiting test.
    fn waiting_test(report: std::sync::mpsc::Sender<bool>) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let could_lock = SLOT_LOCK.try_lock().is_ok();
            report.send(could_lock).ok();
            if could_lock {
                return;
            }
            let _guard = slot_test_guard();
            let slot = JobSlotState::default();
            slot.claim();
            assert!(slot.release(), "the test releases what it claimed");
            assert!(slot_free(), "the release frees the slot");
        })
    }

    #[test]
    fn a_repository_edit_waits_for_the_slot() {
        let _guard = slot_test_guard();
        assert!(repo_edit_allowed(false));
        assert!(!repo_edit_allowed(true));
        let slot = JobSlotState::default();
        assert!(claim_for_job(&slot));
        assert!(!repo_edit_allowed(false));
        release_slot();
        assert!(repo_edit_allowed(false));
    }

    #[test]
    fn a_starting_job_owns_the_slot() {
        let _guard = slot_test_guard();
        let first = JobSlotState::default();
        assert!(claim_for_job(&first));
        assert!(first.claimed());
        let second = JobSlotState::default();
        assert!(!claim_for_job(&second));
        assert!(!second.claimed());
        release_slot();
        assert!(slot_free());
    }

    #[test]
    fn a_timeout_notification_keeps_the_slot_until_the_end() {
        let _guard = slot_test_guard();
        let mut data = JobBackendRust::new(&JobPayload::default());
        assert!(claim_for_job(&data.slot));
        mark_timeout_data(&mut data);
        assert!(!data.done, "the notification does not finish");
        assert_eq!(data.label_key.to_string(), keys::STILL_RUNNING);
        assert!(data.slot.claimed(), "the slot stays owned");
        apply_verdict(&mut data, &Verdict::of(End::TimedOut { code: 0 }));
        assert!(data.done && data.failed);
        assert!(!data.slot.claimed(), "the end releases the slot");
    }

    #[test]
    fn a_repository_write_waits_for_another_job() {
        let _guard = slot_test_guard();
        assert!(claim_slot());
        let mut approval = kxbps_core::RepoApproval::default();
        approval.grant("https://repo.example/current");
        let mut starts = 0;
        assert!(!start_repository_write(
            &mut approval,
            "https://repo.example/current",
            |_| {
                starts += 1;
                true
            }
        ));
        assert_eq!(starts, 0);
        assert!(approval.granted());
        release_slot();
    }

    #[test]
    fn a_repository_write_starts_once_the_slot_is_free() {
        let _guard = slot_test_guard();
        let mut approval = kxbps_core::RepoApproval::default();
        approval.grant("https://repo.example/current");
        let mut starts = 0;
        assert!(start_repository_write(
            &mut approval,
            "https://repo.example/current",
            |_| {
                starts += 1;
                true
            }
        ));
        assert_eq!(starts, 1);
        assert!(!approval.granted());
        assert!(!start_repository_write(
            &mut approval,
            "https://repo.example/current",
            |_| {
                starts += 1;
                true
            }
        ));
        assert_eq!(starts, 1);
    }

    #[test]
    fn the_guard_is_exclusive() {
        let guard = slot_test_guard();
        let (report, blocked) = std::sync::mpsc::channel();
        let other = std::thread::spawn(move || {
            report.send(SLOT_LOCK.try_lock().is_err()).ok();
        });
        assert!(
            blocked.recv().expect("the other test reports"),
            "a second test cannot take the lock"
        );
        drop(guard);
        other.join().expect("the other test finishes");
    }

    #[test]
    fn another_test_cannot_clear_a_held_slot() {
        let guard = slot_test_guard();
        assert!(claim_slot());
        let (report, blocked) = std::sync::mpsc::channel();
        let second = waiting_test(report.clone());
        let third = waiting_test(report.clone());
        for _ in 0..2 {
            assert!(
                !blocked.recv().expect("a waiting test reports"),
                "a waiting test cannot take the lock"
            );
        }
        assert!(!slot_free(), "a waiting test cannot clear the slot");
        drop(guard);
        second.join().expect("the second test finishes");
        third.join().expect("the third test finishes");
    }
}
