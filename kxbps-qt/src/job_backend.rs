// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Privileged `pkexec` transaction for xbps install/remove.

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
    /// Another job holds it; `jobBusy` returned.
    Busy,
    /// The GUI never answered inside `END_SLICE`.
    /// The queued `begin` may still run.
    /// Caller must queue the rollback.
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
    /// Sync failed, file stays.
    pub const REPO_ROLLBACK_FAILED: &str = "repoRollbackFailed";
    /// `xbps-pkgdb` pinned it (`%1` = name).
    pub const HOLD_DONE: &str = "holdDone";
    /// `xbps-pkgdb` released it (`%1` = name).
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
    /// Hold change; `None` for other jobs.
    #[serde(default)]
    pub hold: Option<HoldRequest>,
    /// `true` for `xbps-install -S`: fetch and write
    /// the indexes. No subject, no arguments.
    #[serde(default)]
    pub sync: bool,
    /// `Some(deep)` for `xbps-remove -O`: `true` drops
    /// cached packages no installed package needs.
    #[serde(default)]
    pub cache: Option<bool>,
    /// File install source repo; `None` otherwise.
    #[serde(default)]
    pub repository: Option<String>,
}

/// One hold: package and target state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRequest {
    pub name: String,
    pub held: bool,
}

/// One repo edit: verb and value.
/// URL for `add`, name for `remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRequest {
    pub verb: String,
    pub value: String,
}

impl JobPayload {
    /// Commands the worker runs, in order.
    pub fn commands(&self) -> Vec<Vec<String>> {
        self.commands_with(&kxbps_core::transaction::HelperPaths::installed())
    }

    /// Same commands, via this binary's helpers.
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

    /// Whether this payload pins or releases.
    pub fn is_hold(&self) -> bool {
        self.hold.as_ref().is_some_and(|hold| !hold.name.is_empty())
    }

    /// Whether this payload only syncs indexes.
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

    /// Whether this is a mirror apply.
    pub fn is_mirror(&self) -> bool {
        TransactionPlan::for_items(&self.items, self.recursive, self.repository.as_deref())
            .is_none()
            && self.mirror.as_deref().is_some_and(|base| !base.is_empty())
    }
}

/// Mirror apply payload JSON for `kxbps_start_job`.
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

/// Repository edit payload JSON for `kxbps_start_job`.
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

/// Hold change payload JSON for `kxbps_start_job`.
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

/// Installs one official repository package.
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

/// Payload that disables one official extra.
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

/// Cache cleanup payload JSON for `kxbps_start_job`.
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

/// Index sync payload JSON for `kxbps_start_job`.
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

/// Exit code meaning, per job kind.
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

/// [`kxbps_core::transaction::Outcome`] owns each code.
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
    /// `pkexec /usr/bin/xbps-install -S`: fetch indexes.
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
            Self::Sync => sync_verdict(code),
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

/// Failed sync names no exit code.
fn sync_verdict(code: i32) -> Verdict {
    match Outcome::from_exit_code(code) {
        Outcome::XbpsFailed(_) => Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: keys::SYNC_FAILED,
            args: Vec::new(),
        },
        _ => Verdict::of(End::of(code)),
    }
}

/// Mirror verdict; `0` means it applied.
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
    /// Exit code; `0` after a cancel.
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

    /// Plan landed; the store may be updated.
    pub fn applied(&self) -> bool {
        self.done && !self.failed && !self.cancelled
    }
}

/// Close report for a busy slot.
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
        // Nothing ran; nothing to remember.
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
    // A pre-spawn cancel stops before polkit asks.
    if job.cancelled() {
        job.finish(End::Cancelled);
        return;
    }

    let end = run_sequence(commands, |argv| {
        // `cancellable` is true only before spawn.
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
    // A slow GUI must not drop the finish.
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

impl qobject::JobBackend {
    /// Asks to stop; only before spawn.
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

    /// Closes a job whose `begin` went unanswered.
    /// Runs after it; releases the slot.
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

    /// Process exists: cancels are a no-op now.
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

    /// Copies every untaken line into `pendingLines`.
    /// Registry drops each entry as copied.
    fn publish_lines(mut self: Pin<&mut Self>, lines: &LineRegistry) {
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
    fn flush_pending(mut self: Pin<&mut Self>) {
        let shown = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            std::mem::take(&mut data.pending_lines)
        };
        for line in shown.iter() {
            append_line(self.as_ref(), &line.to_string());
        }
    }

    /// 250 ms pass: shows new lines only.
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

    /// Process gone; record result and apply.
    fn finish(mut self: Pin<&mut Self>, outcome_json: &QString) {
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
    job.as_mut().exit_code_changed();
    job.as_mut().failed_changed();
    job.as_mut().cancelled_changed();
    job.as_mut().done_changed();
}

#[cfg(test)]
#[path = "job_backend/tests.rs"]
mod tests;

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
