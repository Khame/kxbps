// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Installed database, queue and transaction planning.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use cxx_qt::CxxQtType;
use cxx_qt::Threading;
use cxx_qt::casting::Upcast;
use cxx_qt_lib::{QObjectMutPtr, QString, QStringList};
use kxbps_core::history::History;
use kxbps_core::types::CheckSchedule;
use kxbps_core::{
    AUTO_GAP_MS, CheckOutcome, CheckStatus, InstalledMap, LocalError, LocalPackage, Plan, PlanItem,
    QueueAction, QueueItem, Store, StoreError, UpdatesOrigin, check_status, clean_argv, daily_due,
    data_dir, discard, drop_applied_updates, effective_updates, held_updates_in, index_argv,
    inspect, installs_as_updates, is_due, is_offline, link, local_replaces, local_repo_dir,
    not_installed, plan_repo_dir, stage, update_signature_of,
};

use crate::job_backend::JobPayload;
use crate::network::ReachabilityFn;
use crate::plan_backend::{PlanPayload, keys as plan_keys};
use crate::xbps_plan;
use crate::xbps_runner::{READ_TIMEOUT_MS, repos_argv, run};
use crate::xbps_snapshot::{
    Invoke, SharedInvoke, Snapshot, SnapshotError, command_lines, read_remote_updates_logged,
    read_snapshot,
};
use kxbps_core::UpdateEntry;
use kxbps_core::xbps::parse_repos;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/core/qlist/qlist_QVariant.h");
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;

        include!("cxx-qt-lib/qobjectmutptr.h");
        type QObjectMutPtr = cxx_qt_lib::QObjectMutPtr;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        // Lives in model shim.
        include!("model_shim.h");

        include!("backend_shim.h");

        // Mirror job reports through this owner.
        #[cxx_name = "kxbps_mirror_apply_landed"]
        fn mirror_apply_landed(backend: QObjectMutPtr);

        #[cxx_name = "kxbps_create_package_model"]
        fn create_package_model(parent: QObjectMutPtr) -> QObjectMutPtr;

        #[cxx_name = "kxbps_create_queue_model"]
        fn create_queue_model(parent: QObjectMutPtr, queue_json: &QString) -> QObjectMutPtr;

        #[cxx_name = "kxbps_package_model_set_state"]
        fn package_model_set_state(
            model: QObjectMutPtr,
            installed_json: &QString,
            queue_json: &QString,
        );

        #[cxx_name = "kxbps_package_model_set_snapshot"]
        fn package_model_set_snapshot(
            model: QObjectMutPtr,
            snapshot_json: &QString,
            queue_json: &QString,
        );

        #[cxx_name = "kxbps_queue_model_set_state"]
        fn queue_model_set_state(model: QObjectMutPtr, queue_json: &QString);

        /// Search read answer for the list.
        #[cxx_name = "kxbps_package_model_set_search_results"]
        fn package_model_set_search_results(
            model: QObjectMutPtr,
            hits_json: &QString,
            error_key: &QString,
            error_args: &QStringList,
        );

        #[cxx_name = "kxbps_create_plan_backend"]
        fn create_plan_backend(parent: QObjectMutPtr, payload_json: &QString) -> QObjectMutPtr;

        #[cxx_name = "kxbps_start_job"]
        fn start_job(
            owner: QObjectMutPtr,
            payload_json: &QString,
            log_model: QObjectMutPtr,
        ) -> QObjectMutPtr;

        #[cxx_name = "kxbps_object_string_property"]
        fn object_string_property(object: QObjectMutPtr, name: &QString) -> QString;

        #[cxx_name = "kxbps_object_bool_property"]
        fn object_bool_property(object: QObjectMutPtr, name: &QString) -> bool;

        #[cxx_name = "kxbps_query_backend_set_state"]
        fn query_backend_set_state(
            backend: QObjectMutPtr,
            installed_json: &QString,
            queue_json: &QString,
            updates_json: &QString,
            orphans_json: &QString,
        );

        #[cxx_name = "kxbps_release_object"]
        fn release_object(object: QObjectMutPtr);
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QObjectMutPtr, packages, READ, CONSTANT)]
        #[qproperty(QObjectMutPtr, queue_model, READ, CONSTANT)]
        #[qproperty(QObjectMutPtr, check_log, READ, CONSTANT)]
        #[qproperty(QObjectMutPtr, query_backend, READ, WRITE = set_query_backend, NOTIFY)]
        #[qproperty(i32, queue_count, READ, NOTIFY)]
        #[qproperty(i32, updates_count, READ, NOTIFY)]
        // Bumped on every refresh; QML re-reads.
        #[qproperty(i32, state_revision, READ, NOTIFY)]
        #[qproperty(QString, error, READ, NOTIFY)]
        // i18n key's %1…%2 arguments.
        #[qproperty(QStringList, error_args, READ, NOTIFY)]
        // Failed read key and arguments.
        #[qproperty(QString, read_error, READ, NOTIFY)]
        #[qproperty(QStringList, read_error_args, READ, NOTIFY)]
        // Local-file staging key and arguments.
        #[qproperty(QString, local_error, READ, NOTIFY)]
        #[qproperty(QStringList, local_error_args, READ, NOTIFY)]
        // Why apply_plan returned null.
        #[qproperty(QString, apply_refusal, READ, NOTIFY)]
        // Rows stay during a read.
        #[qproperty(bool, loading, READ, NOTIFY)]
        // A plan is being read.
        #[qproperty(bool, plan_loading, READ, NOTIFY)]
        // Plan pruning keeps dialog answer alive.
        #[qproperty(bool, plan_pruning, READ, NOTIFY)]
        // Update-set fingerprint for dismissal.
        #[qproperty(QString, pending_signature, READ, NOTIFY)]
        // Check running; disables Check button.
        #[qproperty(bool, checking, READ, NOTIFY)]
        // Last check sentence key and arguments.
        #[qproperty(QString, check_key, READ, NOTIFY)]
        #[qproperty(QStringList, check_args, READ, NOTIFY)]
        // Check refresh failure key.
        #[qproperty(QString, check_error_key, READ, NOTIFY)]
        // Version wanting a restart.
        #[qproperty(QString, restart_version, READ, NOTIFY)]
        /// Finished transactions, oldest first.
        #[qproperty(QList_QVariant, history_entries, READ, NOTIFY)]
        /// Hitsory file unreadable.
        #[qproperty(bool, history_broken, READ, CONSTANT)]
        // Resolved path and formatted sizes.
        #[qproperty(QString, cache_path, READ, NOTIFY)]
        #[qproperty(QString, cache_total, READ, NOTIFY)]
        #[qproperty(QString, cache_outdated, READ, NOTIFY)]
        #[qproperty(QString, cache_uninstalled, READ, NOTIFY)]
        // Numeric sizes; zero means unknown.
        #[qproperty(i64, cache_outdated_bytes, READ, NOTIFY)]
        #[qproperty(i64, cache_uninstalled_bytes, READ, NOTIFY)]
        // Last successful scan, epoch ms.
        #[qproperty(i64, cache_checked_at, READ, NOTIFY)]
        // Numbers predate a package change.
        #[qproperty(bool, cache_stale, READ, NOTIFY)]
        // `idle`, `scanning`, `ready` or `error`.
        #[qproperty(QString, cache_state, READ, NOTIFY)]
        // Failed scan key and args.
        #[qproperty(QString, cache_error_key, READ, NOTIFY)]
        #[qproperty(QStringList, cache_error_args, READ, NOTIFY)]
        type InstalledBackend = super::InstalledBackendRust;

        #[qinvokable]
        fn toggle_queue(self: Pin<&mut InstalledBackend>, name: &QString, action: &QString);

        #[qinvokable]
        fn remove_queued(self: Pin<&mut InstalledBackend>, name: &QString);

        /// Queues a pickd .xbps file.
        #[qinvokable]
        fn add_local_package(self: Pin<&mut InstalledBackend>, path: &QString);

        #[qinvokable]
        fn clear_queue(self: Pin<&mut InstalledBackend>);

        /// Marks every pending update as queued, idempotently.
        #[qinvokable]
        fn queue_all_updates(self: Pin<&mut InstalledBackend>);

        /// Marks every orphan for removal.
        #[qinvokable]
        fn queue_all_orphans(self: Pin<&mut InstalledBackend>);

        #[qinvokable]
        /// Pins or releases one package.
        #[qinvokable]
        fn toggle_hold(self: &InstalledBackend, name: &QString) -> QObjectMutPtr;

        /// Fetches repository indexes through polkit.
        #[qinvokable]
        fn sync_indexes(self: &InstalledBackend) -> QObjectMutPtr;

        /// Drrops cached packages; deep drops unused.
        #[qinvokable]
        fn clean_cache(self: &InstalledBackend, deep: bool) -> QObjectMutPtr;

        /// Measures without root.
        #[qinvokable]
        fn scan_cache(self: Pin<&mut InstalledBackend>);

        /// Records the restart prompt answer.
        #[qinvokable]
        fn dismiss_restart(self: Pin<&mut InstalledBackend>);

        /// Records answer and starts installed binary.
        #[qinvokable]
        fn restart_now(self: Pin<&mut InstalledBackend>) -> bool;

        // Dry runs on worker; newest shown.
        #[qinvokable]
        fn open_queue_plan(self: Pin<&mut InstalledBackend>, recursive: bool) -> u64;

        /// How many queued entries remove packages.
        #[qinvokable]
        fn queue_remove_count(&self) -> i32;

        /// Orphans in the last snapshot.
        #[qinvokable]
        fn orphans_count(&self) -> i32;

        /// Orphans not queued yet.
        #[qinvokable]
        fn orphans_to_queue(&self) -> i32;

        /// Plans removing an approved name list.
        #[qinvokable]
        fn open_remove_names(
            self: Pin<&mut InstalledBackend>,
            names: &QStringList,
            cascade: bool,
            recursive: bool,
        ) -> u64;

        /// Search answer for the pacckage list.
        #[qinvokable]
        fn apply_search_results(
            self: &InstalledBackend,
            hits_json: &QString,
            error_key: &QString,
            error_args: &QStringList,
        );

        /// Finished plan payload and request id.
        #[qsignal]
        fn plan_ready(self: Pin<&mut InstalledBackend>, payload_json: QString, request: u64);

        /// Builds PlanBackend child; caller releases.
        #[qinvokable]
        fn make_plan(self: &InstalledBackend, payload_json: &QString) -> QObjectMutPtr;

        #[qinvokable]
        fn apply_plan(self: Pin<&mut InstalledBackend>, plan: QObjectMutPtr) -> QObjectMutPtr;

        // Re-reads xbps state in background.
        #[qinvokable]
        fn reload(self: Pin<&mut InstalledBackend>);

        /// Asks for updates; force ignores schedule.
        #[qinvokable]
        fn check_updates(self: Pin<&mut InstalledBackend>, force: bool, now_minute: u32) -> bool;

        /// Marks cache numbers stale.
        #[qinvokable]
        fn mark_cache_stale(self: Pin<&mut InstalledBackend>);

        #[qinvokable]
        fn reset(self: Pin<&mut InstalledBackend>);

        /// Queued action for name, or empty.
        #[qinvokable]
        fn queued_action(self: &InstalledBackend, name: &QString) -> QString;

        #[qinvokable]
        fn release(self: &InstalledBackend, object: QObjectMutPtr);

        // Offers one announcement and records it.
        #[qinvokable]
        fn take_announcement(
            self: Pin<&mut InstalledBackend>,
            visible: bool,
            startup: bool,
        ) -> QString;

        fn set_query_backend(self: Pin<&mut InstalledBackend>, value: QObjectMutPtr);

        // Selected mirror forwarders; no second copy.
        fn mirror_value(self: &InstalledBackend) -> QString;

        fn set_mirror_value(self: Pin<&mut InstalledBackend>, url: &QString);

        // Preference forwarders; QML writes via PrefsBackend.
        fn prefs_value(self: &InstalledBackend) -> QString;

        fn set_pref_bool(self: Pin<&mut InstalledBackend>, key: &QString, value: bool);

        fn set_pref_string(self: Pin<&mut InstalledBackend>, key: &QString, value: &QString);

        fn set_pref_int(self: Pin<&mut InstalledBackend>, key: &QString, value: i32);

        // GUI-therad plan landing, not invokable.
        fn apply_plan_items(self: Pin<&mut InstalledBackend>, items_json: &QString);

        // Hold landing, not invokable.
        fn hold_landed(self: Pin<&mut InstalledBackend>);

        // Official extra removed; re-read state.
        fn repo_extra_landed(self: Pin<&mut InstalledBackend>);

        // Sync laanding, not invokable.
        fn sync_landed(self: Pin<&mut InstalledBackend>);

        // History landing afer any job.
        fn history_landed(self: Pin<&mut InstalledBackend>);

        // Read landing on GUI thread.
        fn finish_restart_check(self: Pin<&mut InstalledBackend>, version: &QString);

        // Reads the installed pkgver after a transaction.
        fn check_restart(self: Pin<&mut InstalledBackend>);

        // Mirror apply reports through this owner.
        fn watch_mirror_job(self: Pin<&mut InstalledBackend>, backend: QObjectMutPtr);

        fn mirror_job_landed(self: Pin<&mut InstalledBackend>);

        fn unwatch_mirror_job(self: Pin<&mut InstalledBackend>);
    }

    impl cxx_qt::Constructor<()> for InstalledBackend {}
    // Worker threads report back through `qt_thread().queue(...)`.
    impl cxx_qt::Threading for InstalledBackend {}
}

/// Rust side of [`qobject::InstalledBackend`].
pub struct InstalledBackendRust {
    store: Store,
    /// Child model created in initialize; Qt owns.
    packages: QObjectMutPtr,
    queue_model: QObjectMutPtr,
    /// Query façade, pushed every refresh.
    query_backend: QObjectMutPtr,
    queue_count: i32,
    updates_count: i32,
    state_revision: i32,
    error: QString,
    error_args: QStringList,
    read_error: QString,
    read_error_args: QStringList,
    local_error: QString,
    local_error_args: QStringList,
    apply_refusal: QString,
    loading: bool,
    plan_loading: bool,
    plan_pruning: bool,
    pending_signature: QString,
    /// Last xbps snapshot; None beore first read.
    snapshot: Option<Snapshot>,
    /// Read counter; newest read wins.
    generation: Arc<AtomicU64>,
    /// Plan counter; stale plans never shown.
    plan_generation: Arc<AtomicU64>,
    /// Tests inject a fake transport.
    invoke: SharedInvoke,
    /// Injected transport; -1 means no backend.
    reachability: ReachabilityFn,
    /// Memory only; nevr overwrites young remote list.
    updates_origin: UpdatesOrigin,
    /// Check running; disables Checks buttton.
    checking: bool,
    /// Last check sentence key and arguments.
    check_key: QString,
    check_args: QStringList,
    /// Last check failure key; empty on success.
    check_error_key: QString,
    /// Check generation; newest may write.
    check_generation: Arc<AtomicU64>,
    /// Waiting mirror backend as raw address.
    mirror_waiter: usize,
    /// Check output has its own log.
    check_log: QObjectMutPtr,
    /// Installed pkgver at window start.
    running_pkgver: Option<String>,
    restart_version: QString,
    history: History,
    history_entries: cxx_qt_lib::QList<cxx_qt_lib::QVariant>,
    history_broken: bool,
    /// The resolved xbps cache directory.
    cache_path: QString,
    /// Empty until first scan.
    cache_total: QString,
    cache_outdated: QString,
    cache_uninstalled: QString,
    cache_total_bytes: i64,
    cache_outdated_bytes: i64,
    cache_uninstalled_bytes: i64,
    cache_checked_at: i64,
    cache_stale: bool,
    /// `idle`, `scanning`, `ready` or `error`.
    cache_state: QString,
    cache_error_key: QString,
    cache_error_args: QStringList,
    /// One scan at a time; refreshes coalesce.
    cache_scan: crate::cache_scan::ScanQueue,
}

impl Default for InstalledBackendRust {
    /// Pre-initialize default; store empty.
    fn default() -> Self {
        Self {
            store: Store::fresh(),
            history: History::default(),
            history_entries: cxx_qt_lib::QList::default(),
            history_broken: false,
            packages: unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) },
            queue_model: unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) },
            query_backend: unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) },
            queue_count: 0,
            updates_count: 0,
            state_revision: 0,
            error: QString::from(""),
            error_args: QStringList::default(),
            read_error: QString::from(""),
            read_error_args: QStringList::default(),
            local_error: QString::from(""),
            local_error_args: QStringList::default(),
            apply_refusal: QString::from(""),
            loading: false,
            plan_loading: false,
            plan_pruning: false,
            pending_signature: QString::from(""),
            snapshot: None,
            generation: Arc::new(AtomicU64::new(0)),
            plan_generation: Arc::new(AtomicU64::new(0)),
            invoke: crate::xbps_bridge::production_invoke(),
            reachability: crate::network::production_reachability(),
            updates_origin: UpdatesOrigin::Local,
            checking: false,
            check_key: QString::from(""),
            check_args: QStringList::default(),
            check_error_key: QString::from(""),
            check_generation: Arc::new(AtomicU64::new(0)),
            mirror_waiter: 0,
            check_log: unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) },
            running_pkgver: None,
            restart_version: QString::from(""),
            cache_path: QString::from(""),
            cache_total: QString::from(""),
            cache_outdated: QString::from(""),
            cache_uninstalled: QString::from(""),
            cache_total_bytes: 0,
            cache_outdated_bytes: 0,
            cache_uninstalled_bytes: 0,
            cache_checked_at: 0,
            cache_stale: false,
            cache_state: QString::from("idle"),
            cache_error_key: QString::from(""),
            cache_error_args: QStringList::default(),
            cache_scan: crate::cache_scan::ScanQueue::default(),
        }
    }
}

impl cxx_qt::Initialize for qobject::InstalledBackend {
    /// Laods store, creates models; load errors reported.
    fn initialize(mut self: Pin<&mut Self>) {
        let (mut store, store_error) = match Store::load() {
            Ok(store) => (store, None),
            Err(err) => (Store::fresh(), Some(err)),
        };
        let store_error = store_error.or_else(|| store.take_problem());

        let parent = unsafe {
            QObjectMutPtr::from_raw(
                <qobject::InstalledBackend as Upcast<cxx_qt::QObject>>::upcast_ptr(&*self)
                    .cast_mut(),
            )
        };
        let queue_json = json_of(&store.queue);
        let packages = qobject::create_package_model(parent);
        let queue_model = qobject::create_queue_model(parent, &queue_json);
        // Plain log model for the job dialog.
        let check_log = crate::job_backend::qobject::create_log_model(parent);

        let queue_count = store.queue.len();
        let (error_key, error_args) = match &store_error {
            Some(err) => store_error_parts(err),
            None => (String::new(), Vec::new()),
        };

        // A build tree has no baselie.
        let running_pkgver = std::env::current_exe()
            .ok()
            .filter(|exe| kxbps_core::restart::asks_from(exe))
            .and_then(|_| read_installed_pkgver(&*self.invoke));
        let cache_path = crate::cache_scan::cache_dir()
            .ok()
            .map(|path| path.display().to_string())
            .unwrap_or_default();

        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.store = store;
        data.packages = packages;
        data.queue_model = queue_model;
        data.check_log = check_log;
        data.queue_count = i32::try_from(queue_count).unwrap_or(i32::MAX);
        data.updates_count = 0;
        data.error = QString::from(error_key.as_str());
        data.error_args = error_args
            .iter()
            .map(|arg| QString::from(arg.as_str()))
            .collect::<QStringList>();
        data.cache_path = QString::from(cache_path.as_str());
        data.running_pkgver = running_pkgver;
        let (history, history_broken) = match data_dir() {
            Ok(dir) => History::load_at(&dir),
            Err(_) => (History::default(), false),
        };
        data.history_entries = crate::history_view::rows(history.entries());
        data.history = history;
        data.history_broken = history_broken;
    }
}

impl InstalledBackendRust {
    /// Idempotent: a queued package keeps its entry.
    fn mark_orphans(&mut self) {
        let orphans: Vec<String> = self
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.orphans.clone())
            .unwrap_or_default();
        for name in orphans {
            let queued = self.store.queue.iter().any(|item| item.name == name);
            if !queued {
                self.store.queue.push(QueueItem {
                    name,
                    action: QueueAction::Remove,
                    source: None,
                });
            }
        }
    }

    fn orphans_to_queue(&self) -> i32 {
        let count = self.snapshot.as_ref().map_or(0, |snapshot| {
            snapshot
                .orphans
                .iter()
                .filter(|name| !self.store.queue.iter().any(|item| &item.name == *name))
                .count()
        });
        i32::try_from(count).unwrap_or(i32::MAX)
    }

    fn mark_pending_updates(&mut self) {
        let pending: Vec<String> = self
            .snapshot
            .as_ref()
            .map(|snapshot| {
                snapshot
                    .updates
                    .iter()
                    .map(|update| update.name.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for name in pending {
            let queued = self.store.queue.iter().any(|item| item.name == name);
            if !queued {
                self.store.queue.push(QueueItem {
                    name,
                    action: QueueAction::Update,
                    source: None,
                });
            }
        }
    }

    /// Runs one update check, returns status.
    #[cfg_attr(not(test), allow(dead_code))]
    fn run_check(&mut self, force: bool, now: i64) -> CheckStatus {
        let status = self.decide_and_check(force, now);
        self.check_key = QString::from(status.key);
        self.check_args = strings_list(&status.args);
        status
    }

    /// Decision and process, no property writes.
    #[cfg_attr(not(test), allow(dead_code))]
    fn decide_and_check(&mut self, force: bool, now: i64) -> CheckStatus {
        if self.checking {
            return CheckStatus::none();
        }
        if !force && !is_due(self.store.prefs.last_check_at, now, AUTO_GAP_MS) {
            return CheckStatus::none();
        }
        let offline = is_offline((self.reachability)());
        if !force && offline {
            // Manual check may override Qt backend.
            self.finish_check_error("checkOffline");
            return check_status(&CheckOutcome::Offline, &self.check_age(now));
        }
        self.checking = true;
        let invoke = self.invoke.clone();
        let (result, lines) = check_remote(&*invoke);
        self.checking = false;
        self.append_check_lines(&lines);
        let age = self.check_age(now);
        match result {
            Ok(updates) => {
                let count = updates.len();
                self.store.replace_updates(updates.clone());
                if let Some(snapshot) = self.snapshot.as_mut() {
                    snapshot.updates = updates;
                }
                self.updates_origin = UpdatesOrigin::Remote { at: now };
                self.store.set_pref_last_check_at(now);
                self.check_error_key = QString::from("");
                let outcome = if count == 0 {
                    CheckOutcome::UpToDate
                } else {
                    CheckOutcome::Updates { count }
                };
                check_status(&outcome, &age)
            }
            Err(SnapshotError::Repositories {
                failed,
                total,
                detail,
                ..
            }) => {
                self.finish_check_error("checkRepositoriesFailed");
                check_status(
                    &CheckOutcome::RepositoriesFailed {
                        failed,
                        total,
                        detail,
                    },
                    &age,
                )
            }
            Err(err) => {
                self.finish_check_error(err.key());
                check_status(&CheckOutcome::ReadFailed { key: err.key() }, &age)
            }
        }
    }

    /// Null model is a no-op.
    fn append_check_lines(&self, lines: &[String]) {
        let log = self.check_log;
        if log.as_mut_ptr().is_null() {
            return;
        }
        for line in lines {
            crate::job_backend::qobject::log_model_append(log, &QString::from(line.as_str()));
        }
    }

    /// Records a failed check; list stays.
    #[cfg_attr(not(test), allow(dead_code))]
    fn finish_check_error(&mut self, key: &str) {
        self.check_error_key = QString::from(key);
    }

    /// Check age for QML; 0 when nevr.
    fn check_age(&self, now: i64) -> String {
        let last = self.store.prefs.last_check_at;
        if last <= 0 || last > now {
            return String::from("0");
        }
        (now - last).to_string()
    }
}

/// Claims the one plan slot.
fn begin_plan(data: &mut InstalledBackendRust) -> Option<u64> {
    if data.plan_loading {
        return None;
    }
    let request = data.plan_generation.fetch_add(1, Ordering::SeqCst) + 1;
    data.plan_loading = true;
    Some(request)
}

impl qobject::InstalledBackend {
    /// One save per real announcement.
    fn take_announcement(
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

    fn toggle_queue(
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

    fn remove_queued(mut self: Pin<&mut Self>, name: &cxx_qt_lib::QString) {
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
    fn add_local_package(mut self: Pin<&mut Self>, path: &cxx_qt_lib::QString) {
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

    fn clear_queue(mut self: Pin<&mut Self>) {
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
    fn queue_all_updates(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.mark_pending_updates();
        }
        save_store(self.as_mut());
        refresh_store(self.as_mut());
    }

    /// Marks every orphan for removal.
    fn queue_all_orphans(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.mark_orphans();
        }
        save_store(self.as_mut());
        refresh_store(self.as_mut());
    }

    fn toggle_hold(&self, name: &cxx_qt_lib::QString) -> QObjectMutPtr {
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
    fn hold_landed(mut self: Pin<&mut Self>) {
        self.as_mut().reload();
    }

    /// Extra removed; re-read xbps state.
    fn repo_extra_landed(mut self: Pin<&mut Self>) {
        self.as_mut().reload();
    }

    /// Writes disk index through polkit.
    fn sync_indexes(&self) -> QObjectMutPtr {
        let json = crate::job_backend::sync_payload_json();
        qobject::start_job(
            self.parent_ptr(),
            &QString::from(json.as_str()),
            self.check_log,
        )
    }

    fn clean_cache(&self, deep: bool) -> QObjectMutPtr {
        let json = crate::job_backend::cache_payload_json(deep);
        qobject::start_job(
            self.parent_ptr(),
            &QString::from(json.as_str()),
            self.check_log,
        )
    }

    /// Starts a scan or records a refresh.
    fn scan_cache(mut self: Pin<&mut Self>) {
        let start = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_scan.request()
        };
        if let Some(generation) = start {
            self.as_mut().start_cache_scan(generation);
        }
    }

    /// Marks numbers stale; no rescan.
    fn mark_cache_stale(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_scan.invalidate();
            data.cache_stale = true;
        }
        self.as_mut().cache_stale_changed();
    }

    /// One worker per generation.
    fn start_cache_scan(mut self: Pin<&mut Self>, generation: u64) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_state = QString::from("scanning");
            data.cache_error_key = QString::from("");
            data.cache_error_args = QStringList::default();
        }
        self.as_mut().cache_state_changed();
        self.as_mut().cache_error_key_changed();
        self.as_mut().cache_error_args_changed();

        let thread = self.qt_thread();
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            let result = match crate::cache_scan::cache_dir() {
                Ok(dir) => crate::cache_scan::scan(&dir, &*invoke),
                Err(error) => Err(crate::cache_scan::CacheError::Config(error)),
            };
            thread
                .queue(move |backend| backend.finish_cache_scan(generation, result))
                .ok();
        });
    }

    /// Publishes only the newest answer.
    fn finish_cache_scan(
        mut self: Pin<&mut Self>,
        generation: u64,
        result: Result<crate::cache_scan::CacheSizes, crate::cache_scan::CacheError>,
    ) {
        let step = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_scan.finish(generation)
        };
        match step {
            crate::cache_scan::ScanStep::Stale => return,
            // The refresh replaces this answer.
            crate::cache_scan::ScanStep::Restart(next) => {
                self.as_mut().start_cache_scan(next);
                return;
            }
            crate::cache_scan::ScanStep::Publish => {}
        }
        let (previous, raced) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let previous = crate::cache_scan::CacheNumbers {
                path: if data.cache_path.is_empty() {
                    None
                } else {
                    Some(std::path::PathBuf::from(data.cache_path.to_string()))
                },
                total: u64::try_from(data.cache_total_bytes).unwrap_or(0),
                outdated: u64::try_from(data.cache_outdated_bytes).unwrap_or(0),
                uninstalled: u64::try_from(data.cache_uninstalled_bytes).unwrap_or(0),
                checked_at: data.cache_checked_at,
            };
            (previous, data.cache_scan.result_is_stale())
        };
        let outcome = crate::cache_scan::apply_scan_result(&previous, result, now_ms(), raced);
        let total = crate::package_model::format_size(outcome.numbers.total);
        let outdated = crate::package_model::format_size(outcome.numbers.outdated);
        let uninstalled = crate::package_model::format_size(outcome.numbers.uninstalled);
        let state = match outcome.state {
            crate::cache_scan::CachePhase::Ready => "ready",
            crate::cache_scan::CachePhase::Error => "error",
        };
        let (key, args) = match &outcome.error {
            Some(error) => (error.key().to_owned(), error.args()),
            None => (String::new(), Vec::new()),
        };
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_path = QString::from(
                outcome
                    .numbers
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
            );
            data.cache_total = QString::from(total);
            data.cache_outdated = QString::from(outdated);
            data.cache_uninstalled = QString::from(uninstalled);
            data.cache_total_bytes = i64::try_from(outcome.numbers.total).unwrap_or(i64::MAX);
            data.cache_outdated_bytes = i64::try_from(outcome.numbers.outdated).unwrap_or(i64::MAX);
            data.cache_uninstalled_bytes =
                i64::try_from(outcome.numbers.uninstalled).unwrap_or(i64::MAX);
            data.cache_checked_at = outcome.numbers.checked_at;
            data.cache_stale = outcome.stale;
            data.cache_state = QString::from(state);
            data.cache_error_key = QString::from(key);
            data.cache_error_args = args
                .iter()
                .map(|arg| QString::from(arg.as_str()))
                .collect::<QStringList>();
        }
        self.as_mut().cache_path_changed();
        self.as_mut().cache_total_changed();
        self.as_mut().cache_outdated_changed();
        self.as_mut().cache_uninstalled_changed();
        self.as_mut().cache_outdated_bytes_changed();
        self.as_mut().cache_uninstalled_bytes_changed();
        self.as_mut().cache_checked_at_changed();
        self.as_mut().cache_stale_changed();
        self.as_mut().cache_state_changed();
        self.as_mut().cache_error_key_changed();
        self.as_mut().cache_error_args_changed();
    }

    /// Sync landed; recompute uppdate list.
    fn sync_landed(mut self: Pin<&mut Self>) {
        self.as_mut().check_updates(true, 0);
    }

    /// Reloads history after a job write.
    fn history_landed(mut self: Pin<&mut Self>) {
        let (history, history_broken) = match data_dir() {
            Ok(dir) => History::load_at(&dir),
            Err(_) => (History::default(), false),
        };
        let entries = crate::history_view::rows(history.entries());
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.history = history;
            data.history_entries = entries;
            data.history_broken = history_broken;
        }
        self.as_mut().history_entries_changed();
    }

    fn dismiss_restart(mut self: Pin<&mut Self>) {
        let version = self.restart_version.to_string();
        if version.is_empty() {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.set_pref_offered_restart_version(&version);
            data.restart_version = QString::from("");
        }
        save_store(self.as_mut());
        self.as_mut().restart_version_changed();
    }

    fn restart_now(mut self: Pin<&mut Self>) -> bool {
        let version = self.restart_version.to_string();
        if version.is_empty() {
            return false;
        }
        if std::process::Command::new(kxbps_core::restart::INSTALLED_BINARY)
            .spawn()
            .is_err()
        {
            return false;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.set_pref_offered_restart_version(&version);
            data.restart_version = QString::from("");
        }
        save_store(self.as_mut());
        self.as_mut().restart_version_changed();
        true
    }

    fn check_restart(self: Pin<&mut Self>) {
        if self.running_pkgver.is_none() {
            return;
        }
        let thread = self.qt_thread();
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            let found = read_installed_pkgver(&*invoke).unwrap_or_default();
            thread
                .queue(move |backend| {
                    let version = QString::from(found.as_str());
                    backend.finish_restart_check(&version)
                })
                .ok();
        });
    }

    fn finish_restart_check(mut self: Pin<&mut Self>, version: &QString) {
        let installed = version.to_string();
        let installed = (!installed.is_empty()).then_some(installed);
        let running = self.running_pkgver.clone();
        let offered = self.store.prefs.offered_restart_version.clone();
        let Some(version) = restart_offer(running.as_deref(), installed.as_deref(), &offered)
        else {
            return;
        };
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.restart_version = QString::from(version.as_str());
        self.as_mut().restart_version_changed();
    }

    /// Plans the transaction queue.
    fn open_queue_plan(mut self: Pin<&mut Self>, recursive: bool) -> u64 {
        let task = {
            let data = &*self;
            PlanTask::queue(&data.store, recursive, data_dir().ok())
        };
        self.as_mut().start_plan(task)
    }

    fn queue_remove_count(&self) -> i32 {
        let count = self
            .store
            .queue
            .iter()
            .filter(|item| item.action == QueueAction::Remove)
            .count();
        i32::try_from(count).unwrap_or(i32::MAX)
    }

    fn orphans_count(&self) -> i32 {
        let count = self
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.orphans.len());
        i32::try_from(count).unwrap_or(i32::MAX)
    }

    fn orphans_to_queue(&self) -> i32 {
        InstalledBackendRust::orphans_to_queue(self)
    }

    /// Plans removing `names` on a worker thread.
    fn open_remove_names(
        mut self: Pin<&mut Self>,
        names: &cxx_qt_lib::QStringList,
        cascade: bool,
        recursive: bool,
    ) -> u64 {
        self.as_mut()
            .start_plan(PlanTask::remove(strings_of(names), cascade, recursive))
    }

    /// Search answer for the package list.
    fn apply_search_results(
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
    fn make_plan(&self, payload_json: &cxx_qt_lib::QString) -> QObjectMutPtr {
        qobject::create_plan_backend(self.parent_ptr(), payload_json)
    }

    fn apply_plan(mut self: Pin<&mut Self>, plan: QObjectMutPtr) -> QObjectMutPtr {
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
    fn queued_action(&self, name: &cxx_qt_lib::QString) -> cxx_qt_lib::QString {
        queued_action_in(&self.store.queue, &name.to_string())
            .map(cxx_qt_lib::QString::from)
            .unwrap_or_default()
    }

    fn reset(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.reset();
        }
        save_store(self.as_mut());
        refresh(self.as_mut());
        // Drop cached state; read xbps again.
        self.as_mut().reload();
    }

    /// Dialog releases child on close.
    fn release(&self, object: QObjectMutPtr) {
        // Long-lived models must survie.
        let target = object.as_ptr();
        if target.is_null()
            || target == self.packages.as_ptr()
            || target == self.queue_model.as_ptr()
            || target == self.query_backend.as_ptr()
        {
            return;
        }
        qobject::release_object(object);
    }

    /// The selected mirror, as `mirror.json` holds it.
    fn mirror_value(&self) -> cxx_qt_lib::QString {
        QString::from(self.store.mirror.as_str())
    }

    /// Records waiting mirror backend.
    fn watch_mirror_job(mut self: Pin<&mut Self>, backend: QObjectMutPtr) {
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.mirror_waiter = backend.as_ptr() as usize;
    }

    /// Clears raw address before teardown; no use-after-free.
    fn unwatch_mirror_job(mut self: Pin<&mut Self>) {
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.mirror_waiter = 0;
    }

    /// Clears slot before call; no re-entrant double.
    fn mirror_job_landed(mut self: Pin<&mut Self>) {
        let waiter = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            std::mem::replace(&mut data.mirror_waiter, 0)
        };
        if waiter == 0 {
            return;
        }
        let backend = unsafe { QObjectMutPtr::from_raw(waiter as *mut cxx_qt::QObject) };
        qobject::mirror_apply_landed(backend);
    }

    /// Store owns selection; empty URL ignored.
    fn set_mirror_value(mut self: Pin<&mut Self>, url: &cxx_qt_lib::QString) {
        let url = url.to_string();
        if url.is_empty() {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.set_mirror(&url);
        }
        save_store(self.as_mut());
    }

    /// Whole preference block from prefs.json.
    fn prefs_value(&self) -> cxx_qt_lib::QString {
        json_of(&self.store.prefs)
    }

    /// No-op writes nothing; bindings stay cheap.
    fn set_pref_bool(mut self: Pin<&mut Self>, key: &cxx_qt_lib::QString, value: bool) {
        let Some(write) = crate::prefs_backend::bool_write(&key.to_string(), value) else {
            return;
        };
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            crate::prefs_backend::apply_to_store_if_changed(&write, &mut data.store)
        };
        if changed {
            save_store(self.as_mut());
        }
    }

    fn set_pref_string(
        mut self: Pin<&mut Self>,
        key: &cxx_qt_lib::QString,
        value: &cxx_qt_lib::QString,
    ) {
        let Some(write) = crate::prefs_backend::string_write(&key.to_string(), &value.to_string())
        else {
            return;
        };
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            crate::prefs_backend::apply_to_store_if_changed(&write, &mut data.store)
        };
        if changed {
            save_store(self.as_mut());
        }
    }

    /// Invalid key or value changes nothing.
    fn set_pref_int(mut self: Pin<&mut Self>, key: &cxx_qt_lib::QString, value: i32) {
        let Some(write) = crate::prefs_backend::int_write(&key.to_string(), value) else {
            return;
        };
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            crate::prefs_backend::apply_to_store_if_changed(&write, &mut data.store)
        };
        if changed {
            save_store(self.as_mut());
        }
    }

    /// Wires query façade and pushes snapshot.
    fn set_query_backend(mut self: Pin<&mut Self>, value: QObjectMutPtr) {
        let (installed_json, queue_json, updates_json, orphans_json) = {
            let data = &*self;
            state_json(&data.store, data.snapshot.as_ref())
        };
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.query_backend = value;
        }
        push_query_state(
            value,
            &installed_json,
            &queue_json,
            &updates_json,
            &orphans_json,
        );
        self.as_mut().query_backend_changed();
    }

    /// Reads xbps state in background.
    fn reload(mut self: Pin<&mut Self>) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.loading = true;
        }
        self.as_mut().loading_changed();

        let thread = self.qt_thread();
        let current = self.generation.clone();
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            let result = read_snapshot(&*invoke);
            // Fails only when backend is gone.
            thread
                .queue(move |backend| backend.finish_read(generation, &current, result))
                .ok();
        });
    }

    /// GUI decides start; newer check wins.
    fn check_updates(mut self: Pin<&mut Self>, force: bool, now_minute: u32) -> bool {
        let now = now_ms();
        let already = self.checking;
        if already {
            return false;
        }
        if !force {
            // Timer, start and window show decide.
            let due = {
                let prefs = &self.store.prefs;
                match prefs.schedule {
                    CheckSchedule::Manual => false,
                    CheckSchedule::Daily => {
                        daily_due(now_minute, prefs.daily_at, prefs.last_attempt_at, now)
                    }
                    CheckSchedule::Interval => is_due(prefs.last_check_at, now, AUTO_GAP_MS),
                }
            };
            if !due {
                return false;
            }
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.store.set_pref_last_attempt_at(now);
        }
        save_store(self.as_mut());
        let offline = is_offline((self.reachability)());
        if !force && offline {
            // Nothing to run on GUI thread.
            let status = self.check_age(now);
            let status = check_status(&CheckOutcome::Offline, &status);
            self.finish_check_offline(&status);
            return false;
        }

        let generation = self.check_generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.checking = true;
            data.check_key = QString::from("");
            data.check_args = QStringList::default();
        }
        self.as_mut().checking_changed();
        self.as_mut().check_key_changed();
        self.as_mut().check_args_changed();

        let thread = self.qt_thread();
        let current = self.check_generation.clone();
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            let (result, lines) = check_remote(&*invoke);
            thread
                .queue(move |backend| {
                    backend.finish_check(generation, &current, now, result, lines)
                })
                .ok();
        });
        true
    }

    /// Applies finished check unless superseded.
    fn finish_check(
        mut self: Pin<&mut Self>,
        generation: u64,
        current: &Arc<AtomicU64>,
        now: i64,
        result: Result<Vec<UpdateEntry>, SnapshotError>,
        lines: Vec<String>,
    ) {
        if current.load(Ordering::SeqCst) != generation {
            return;
        }
        // Superseded check never reaches drawer.
        self.append_check_lines(&lines);
        let age = self.check_age_at(now);
        let status = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.checking = false;
            match result {
                Ok(updates) => {
                    let count = updates.len();
                    data.store.replace_updates(updates.clone());
                    if let Some(snapshot) = data.snapshot.as_mut() {
                        snapshot.updates = updates;
                    }
                    data.updates_origin = UpdatesOrigin::Remote { at: now };
                    data.store.set_pref_last_check_at(now);
                    data.check_error_key = QString::from("");
                    let outcome = if count == 0 {
                        CheckOutcome::UpToDate
                    } else {
                        CheckOutcome::Updates { count }
                    };
                    check_status(&outcome, &age)
                }
                Err(SnapshotError::Repositories {
                    failed,
                    total,
                    detail,
                    ..
                }) => {
                    data.check_error_key = QString::from("checkRepositoriesFailed");
                    check_status(
                        &CheckOutcome::RepositoriesFailed {
                            failed,
                            total,
                            detail,
                        },
                        &age,
                    )
                }
                Err(err) => {
                    data.check_error_key = QString::from(err.key());
                    check_status(&CheckOutcome::ReadFailed { key: err.key() }, &age)
                }
            }
        };
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.check_key = QString::from(status.key);
            data.check_args = strings_list(&status.args);
            data.checking = false;
        }
        // Saved and republished after failed check.
        save_store(self.as_mut());
        refresh(self.as_mut());
        self.as_mut().checking_changed();
        self.as_mut().check_key_changed();
        self.as_mut().check_args_changed();
        self.as_mut().check_error_key_changed();
    }

    /// Reports offline without starting process.
    fn finish_check_offline(mut self: Pin<&mut Self>, status: &CheckStatus) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.check_error_key = QString::from("checkOffline");
            data.check_key = QString::from(status.key);
            data.check_args = strings_list(&status.args);
        }
        self.as_mut().check_key_changed();
        self.as_mut().check_args_changed();
        self.as_mut().check_error_key_changed();
    }

    /// Check age for QML; 0 when never.
    fn check_age_at(&self, now: i64) -> String {
        let last = self.store.prefs.last_check_at;
        if last <= 0 || last > now {
            return String::from("0");
        }
        (now - last).to_string()
    }

    /// Applies finished read unless superseded.
    fn finish_read(
        mut self: Pin<&mut Self>,
        generation: u64,
        current: &Arc<AtomicU64>,
        result: Result<Snapshot, SnapshotError>,
    ) {
        if current.load(Ordering::SeqCst) != generation {
            // Neweer read owns the window.
            return;
        }
        let (was_loading, error_key, error_args) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let was_loading = data.loading;
            data.loading = false;
            match &result {
                Ok(_) => (was_loading, String::new(), Vec::new()),
                Err(err) => (was_loading, err.key().to_owned(), err.args()),
            }
        };
        if was_loading {
            self.as_mut().loading_changed();
        }

        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.read_error = QString::from(error_key.as_str());
            data.read_error_args = error_args
                .iter()
                .map(|arg| QString::from(arg.as_str()))
                .collect::<QStringList>();
        }
        self.as_mut().read_error_changed();
        self.as_mut().read_error_args_changed();

        let applied = {
            let now = now_ms();
            let data = Pin::get_mut(self.as_mut().rust_mut());
            // Fresh remote list outranks local read.
            let keep_remote = !local_replaces(data.updates_origin, now, AUTO_GAP_MS);
            let result = match result {
                Ok(mut snapshot) if keep_remote => {
                    snapshot.updates = data.store.pending_updates().to_vec();
                    Ok(snapshot)
                }
                other => other,
            };
            let applied = apply_read(&mut data.store, &mut data.snapshot, result);
            if applied && !keep_remote {
                data.updates_origin = UpdatesOrigin::Local;
            }
            applied
        };
        if applied {
            // Installed set changed; next start shows.
            save_store(self.as_mut());
        }
        refresh(self.as_mut());
    }

    fn apply_plan_items(mut self: Pin<&mut Self>, items_json: &cxx_qt_lib::QString) {
        let items: Vec<PlanItem> =
            serde_json::from_str(&items_json.to_string()).unwrap_or_default();
        if items.is_empty() {
            return;
        }
        let now = now_ms();
        let local = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let applied = items
                .iter()
                .map(|item| item.name.clone())
                .collect::<Vec<_>>();
            let local = local_names_among(&data.store.queue, &applied);
            data.store.apply_plan(
                &Plan {
                    items: items.clone(),
                    blocked: Vec::new(),
                },
                now,
            );
            // Check predates transaction; list is stale.
            data.updates_origin = UpdatesOrigin::Local;
            // Read async; snapshot until it lands.
            if let Some(snapshot) = data.snapshot.as_mut() {
                drop_applied_updates(&mut snapshot.updates, &items);
            }
            // Clears dismissed marker when empty.
            let pending = effective_updates(data.store.pending_updates(), &data.store.installed);
            if pending.is_empty() {
                let signature = update_signature_of(&pending).to_string();
                data.store.set_pref_dismissed_version(&signature);
            }
            local
        };
        save_store(self.as_mut());
        if !local.is_empty() {
            // Transaction installed these working copies.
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
        refresh(self.as_mut());
        // xbps decides what transaction did.
        self.as_mut().reload();
        self.as_mut().check_restart();
    }

    /// Backend as QObject for factories.
    fn parent_ptr(&self) -> QObjectMutPtr {
        unsafe {
            QObjectMutPtr::from_raw(
                <qobject::InstalledBackend as Upcast<cxx_qt::QObject>>::upcast_ptr(self).cast_mut(),
            )
        }
    }
}

/// Reads repository count then updates.
fn check_remote(invoke: &crate::xbps_snapshot::Invoke) -> CheckAnswer {
    // Two commands: count then update list.
    let mut lines = Vec::new();
    let repos = repos_argv();
    let total = match run(&repos, READ_TIMEOUT_MS, invoke) {
        Ok(output) => {
            lines.extend(command_lines(&repos, &output));
            if output.success() {
                parse_repos(&output.stdout)
                    .map(|entries| entries.len())
                    .unwrap_or(0)
            } else {
                0
            }
        }
        Err(_) => 0,
    };
    let updates = read_remote_updates_logged(invoke, total);
    lines.extend(updates.lines);
    (updates.result, lines)
}

/// One check answer: list or failure.
type CheckAnswer = (Result<Vec<UpdateEntry>, SnapshotError>, Vec<String>);

/// One plan request and payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanTask {
    /// Installs and updates first, then removals.
    Queue {
        items: Vec<QueueItem>,
        recursive: bool,
        /// Local staging directory.
        store_dir: Option<PathBuf>,
    },
    /// `xbps-install -n -Su`.
    System,
    /// Install dry run under dialog title.
    Named {
        names: Vec<String>,
        title_key: String,
    },
    /// `xbps-remove -n <names>`; `recursive` adds `-R`.
    Remove {
        names: Vec<String>,
        cascade: bool,
        recursive: bool,
    },
}

impl PlanTask {
    /// The task of `openQueuePlan`.
    pub fn queue(store: &Store, recursive: bool, store_dir: Option<PathBuf>) -> Self {
        Self::Queue {
            items: store.queue.clone(),
            recursive,
            store_dir,
        }
    }

    /// A whole-system upgrade.
    pub fn system() -> Self {
        Self::System
    }

    /// A named package list.
    pub fn named(names: Vec<String>, title_key: String) -> Self {
        Self::Named { names, title_key }
    }

    /// A removal list.
    pub fn remove(names: Vec<String>, cascade: bool, recursive: bool) -> Self {
        Self::Remove {
            names,
            cascade,
            recursive,
        }
    }

    /// Runs dry runs, returns dialog payload.
    pub fn run(
        &self,
        installed: &InstalledMap,
        invoke: &crate::xbps_snapshot::Invoke,
    ) -> PlanPayload {
        match self {
            Self::System => xbps_plan::system_payload(installed, invoke),
            Self::Named { names, title_key } => named_payload(installed, names, title_key, invoke),
            Self::Remove {
                names,
                cascade,
                recursive,
            } => xbps_plan::remove_payload(installed, names, *cascade, *recursive, invoke),
            Self::Queue {
                items,
                recursive,
                store_dir,
            } => queue_payload(installed, items, *recursive, store_dir.as_deref(), invoke),
        }
    }
}

/// Finished plan request id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanMeta {
    pub request: u64,
}

/// Plan payload for the transaction queue.
pub fn queue_payload(
    installed: &InstalledMap,
    queue: &[QueueItem],
    recursive: bool,
    store_dir: Option<&Path>,
    invoke: &crate::xbps_snapshot::Invoke,
) -> PlanPayload {
    if queue.is_empty() {
        return PlanPayload::notice(plan_keys::NOTICE_EMPTY_QUEUE);
    }
    let missing = not_installed(queue, installed);
    if !missing.is_empty() {
        return PlanPayload::from_error(&xbps_plan::PlanError::NotInstalled(missing));
    }
    // Install of installed package is update.
    let queue = installs_as_updates(queue, installed);
    if queue.is_empty() {
        return PlanPayload::notice(plan_keys::NOTICE_EMPTY_QUEUE);
    }
    // Local package read through link.
    let sources: Vec<PathBuf> = queue
        .iter()
        .filter_map(|item| item.source.clone())
        .collect();
    let mut plan_repo = None;
    let dry_run_repository = if sources.is_empty() {
        None
    } else {
        if store_dir.is_none() {
            return PlanPayload {
                error_key: "errorLocalIndex".to_owned(),
                error_args: vec![String::from("the state directory is not known")],
                ..PlanPayload::default()
            };
        }
        let repo = plan_repo_dir();
        if let Err((key, args)) = link_sources(&repo, &sources, invoke) {
            let _ = std::fs::remove_dir_all(&repo);
            return PlanPayload {
                error_key: key,
                error_args: args,
                ..PlanPayload::default()
            };
        }
        plan_repo = Some(repo.clone());
        Some(repo.display().to_string())
    };
    let mut payload =
        xbps_plan::queue_payload(installed, &queue, recursive, dry_run_repository, invoke);
    if let Some(repo) = plan_repo {
        let _ = std::fs::remove_dir_all(&repo);
        // Apply copies into privvate repository.
        payload.repository = store_dir.map(|dir| local_repo_dir(dir).display().to_string());
    }
    // Held note covrs queue updates.
    let updates = installed
        .keys()
        .filter(|name| queue.iter().any(|item| &item.name == *name))
        .count();
    if updates > 0 && payload.note_key.is_empty() {
        let held = held_in_queue(
            &installed
                .iter()
                .filter(|(_, inst)| inst.held)
                .map(|(name, inst)| UpdateEntry {
                    name: name.clone(),
                    version: inst.version.clone(),
                    pkgver: format!("{name}-{}", inst.version),
                    action: kxbps_core::XbpsAction::Update,
                    arch: String::new(),
                    repository: String::new(),
                    installed_size: 0,
                    download_size: 0,
                })
                .collect::<Vec<_>>(),
            installed,
            &queue,
        );
        if !held.is_empty() {
            payload.note_key = plan_keys::NOTE_HELD.to_string();
            payload.note_args = vec![held.join(", ")];
        }
    }
    payload
}

/// Plan payload for "install exactly these packages".
pub fn named_payload(
    installed: &InstalledMap,
    names: &[String],
    title_key: &str,
    invoke: &crate::xbps_snapshot::Invoke,
) -> PlanPayload {
    xbps_plan::named_payload(installed, names, title_key, invoke)
}

/// Held packages the queue updates.
pub fn held_in_queue(
    updates: &[UpdateEntry],
    installed: &InstalledMap,
    queue: &[QueueItem],
) -> Vec<String> {
    let updating: Vec<&str> = queue
        .iter()
        .filter(|item| item.action == QueueAction::Update)
        .map(|item| item.name.as_str())
        .collect();
    held_updates_in(updates, installed)
        .into_iter()
        .filter(|name| updating.contains(&name.as_str()))
        .collect()
}

/// Pushes snapshot into query façade.
fn push_query_state(
    query: QObjectMutPtr,
    installed_json: &QString,
    queue_json: &QString,
    updates_json: &QString,
    orphans_json: &QString,
) {
    if !query.as_ptr().is_null() {
        qobject::query_backend_set_state(
            query,
            installed_json,
            queue_json,
            updates_json,
            orphans_json,
        );
    }
}

/// Queue rows: action, version, bytes.
fn queue_rows(store: &Store, snapshot: Option<&Snapshot>) -> Vec<crate::queue_model::QueueRow> {
    store
        .queue
        .iter()
        .map(|item| {
            let installed = store.installed.get(&item.name);
            let version = match item.action {
                QueueAction::Update => snapshot
                    .and_then(|snapshot| snapshot.update_of(&item.name))
                    .map(str::to_owned)
                    .or_else(|| installed.map(|inst| inst.version.clone())),
                _ => installed.map(|inst| inst.version.clone()),
            }
            .unwrap_or_default();
            let bytes = match item.action {
                QueueAction::Remove => {
                    snapshot.and_then(|snapshot| size_in(&snapshot.installed_sizes, &item.name))
                }
                _ => {
                    snapshot.and_then(|snapshot| size_in(&snapshot.repo_download_sizes, &item.name))
                }
            };
            crate::queue_model::QueueRow {
                name: item.name.clone(),
                action: item.action,
                version,
                size: bytes
                    .map(crate::package_model::format_size)
                    .unwrap_or_default(),
            }
        })
        .collect()
}

fn size_in(entries: &[kxbps_core::SizeEntry], name: &str) -> Option<u64> {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.bytes)
}

/// Installed set, queue, updates, orphans.
fn state_json(store: &Store, snapshot: Option<&Snapshot>) -> (QString, QString, QString, QString) {
    let updates = snapshot.map_or_else(Vec::new, |snapshot| snapshot.updates.clone());
    let orphans = snapshot.map_or_else(Vec::new, |snapshot| snapshot.orphans.clone());
    (
        json_of(&store.installed),
        json_of(&queue_rows(store, snapshot)),
        json_of(&updates),
        json_of(&orphans),
    )
}

/// Applies finished read, remembers snapshot.
pub fn apply_read(
    store: &mut Store,
    snapshot: &mut Option<Snapshot>,
    result: Result<Snapshot, SnapshotError>,
) -> bool {
    match result {
        Ok(read) => {
            store.apply_snapshot(
                &read.installed,
                &read.explicit,
                &read.held,
                read.updates.clone(),
            );
            *snapshot = Some(read);
            true
        }
        Err(_) => {
            if store.installed.is_empty() && snapshot.is_none() {
                return false;
            }
            store.apply_snapshot(&[], &[], &[], Vec::new());
            *snapshot = None;
            true
        }
    }
}

/// Pending-update fingerprint for dismissal.
fn pending_signature_of(store: &Store) -> String {
    let pending = effective_updates(store.pending_updates(), &store.installed);
    if pending.is_empty() && store.installed.is_empty() {
        return String::new();
    }
    update_signature_of(&pending).to_string()
}

/// Installed pkgver, None without answer.
fn read_installed_pkgver(invoke: &Invoke) -> Option<String> {
    let argv: Vec<String> = kxbps_core::restart::query_argv()
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
    let output = run(&argv, READ_TIMEOUT_MS, invoke).ok()?;
    if !output.success() {
        return None;
    }
    kxbps_core::restart::installed_version(&output.stdout).map(str::to_owned)
}

fn restart_offer(running: Option<&str>, installed: Option<&str>, offered: &str) -> Option<String> {
    let (Some(running), Some(installed)) = (running, installed) else {
        return None;
    };
    kxbps_core::restart::offer(running, installed, offered).map(str::to_owned)
}

/// Pushes read results into models.
fn refresh(mut self_: Pin<&mut qobject::InstalledBackend>) {
    refresh_models(self_.as_mut(), true)
}

/// Pushes store-only change into models.
fn refresh_store(mut self_: Pin<&mut qobject::InstalledBackend>) {
    refresh_models(self_.as_mut(), false)
}

/// The shared body of [`refresh`] and [`refresh_store`].
fn refresh_models(mut self_: Pin<&mut qobject::InstalledBackend>, with_snapshot: bool) {
    let (
        installed_json,
        queue_json,
        updates_json,
        orphans_json,
        queue_count,
        updates_count,
        pending_signature,
        packages,
        queue_model,
        query,
        snapshot_json,
    ) = {
        let data = &*self_;
        let (installed_json, queue_json, updates_json, orphans_json) =
            state_json(&data.store, data.snapshot.as_ref());
        (
            installed_json,
            queue_json,
            updates_json,
            orphans_json,
            i32::try_from(data.store.queue.len()).unwrap_or(i32::MAX),
            i32::try_from(data.store.pending_updates().len()).unwrap_or(i32::MAX),
            pending_signature_of(&data.store),
            data.packages,
            data.queue_model,
            data.query_backend,
            if with_snapshot {
                data.snapshot.as_ref().map(json_of)
            } else {
                None
            },
        )
    };

    if !packages.as_ptr().is_null() {
        match &snapshot_json {
            // Model derives explicit/held from snapshot.
            Some(snapshot_json) => {
                qobject::package_model_set_snapshot(packages, snapshot_json, &queue_json)
            }
            // No read yet; store moved only.
            None => qobject::package_model_set_state(packages, &installed_json, &queue_json),
        }
    }
    if !queue_model.as_ptr().is_null() {
        qobject::queue_model_set_state(queue_model, &queue_json);
    }
    push_query_state(
        query,
        &installed_json,
        &queue_json,
        &updates_json,
        &orphans_json,
    );

    let (queue_changed, updates_changed, signature_changed) = {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        let changed = (
            data.queue_count != queue_count,
            data.updates_count != updates_count,
            data.pending_signature.to_string() != pending_signature,
        );
        data.queue_count = queue_count;
        data.updates_count = updates_count;
        data.pending_signature = QString::from(pending_signature.as_str());
        changed
    };
    if queue_changed {
        self_.as_mut().queue_count_changed();
    }
    if updates_changed {
        self_.as_mut().updates_count_changed();
    }
    // Emit before revision; start hook listens.
    if signature_changed {
        self_.as_mut().pending_signature_changed();
    }

    // Hold toggle changes get() and -H.
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.state_revision = next_revision(data.state_revision);
    }
    self_.as_mut().state_revision_changed();
}

/// Next state revision; wraps on overrflow.
fn next_revision(current: i32) -> i32 {
    current.wrapping_add(1)
}

/// Offers one announcement and records it.
fn take_announcement_with(store: &mut Store, now: i64, visible: bool, startup: bool) -> String {
    let signature = pending_signature_of(store);
    let count = effective_updates(store.pending_updates(), &store.installed).len();
    let state = crate::notification::AnnounceState {
        signature: signature.clone(),
        dismissed: store.prefs.dismissed.clone(),
        reminded: store.prefs.reminded.clone(),
        notified_at: store.prefs.notified_at,
        now,
        count,
        desktop_notifications: store.prefs.desktop,
        window_visible: visible,
        announce_on_start: store.prefs.notify_on_start,
        startup,
    };
    let Some(kind) = crate::notification::announcement(&state) else {
        return String::new();
    };
    match kind {
        crate::notification::Announcement::First => {
            store.set_pref_dismissed_version(&signature);
            store.set_pref_reminded_version("");
            store.set_pref_notified_at(now);
        }
        crate::notification::Announcement::Reminder => {
            store.set_pref_reminded_version(&signature);
        }
    }
    let payload = crate::notification::payload_for(kind, count);
    // Only kind and count; QML owns senttences.
    serde_json::json!({
        "kind": match payload.kind {
            crate::notification::Announcement::First => "first",
            crate::notification::Announcement::Reminder => "reminder",
        },
        "count": payload.count,
        "signature": signature,
    })
    .to_string()
}

/// Writes store, retrying once.
fn save_store(mut self_: Pin<&mut qobject::InstalledBackend>) {
    let result = {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        match data.store.save() {
            Ok(()) => Ok(()),
            Err(_) => data.store.save(),
        }
    };
    if let Err(err) = result {
        let (key, args) = store_error_parts(&err);
        set_store_error(self_.as_mut(), &key, &args);
    }
}

/// Splits StoreError into key and arguments.
fn store_error_parts(error: &StoreError) -> (String, Vec<String>) {
    (error.key().to_owned(), error.args())
}

/// Writes save error and notifies QML.
fn set_store_error(mut self_: Pin<&mut qobject::InstalledBackend>, key: &str, args: &[String]) {
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.error = QString::from(key);
        data.error_args = args
            .iter()
            .map(|arg| QString::from(arg.as_str()))
            .collect::<QStringList>();
    }
    self_.as_mut().error_changed();
    self_.as_mut().error_args_changed();
}

/// QStringList form of sentence arguments.
fn strings_list(args: &[String]) -> QStringList {
    args.iter()
        .map(|arg| QString::from(arg.as_str()))
        .collect::<QStringList>()
}

fn strings_of(list: &cxx_qt_lib::QStringList) -> Vec<String> {
    list.iter().map(QString::to_string).collect()
}

/// Key and arguments for local-package failure.
type LocalFailure = (String, Vec<String>);

/// Maps staging failure to key and arguments.
fn local_error_parts(error: &LocalError) -> LocalFailure {
    match error {
        LocalError::Missing(_) | LocalError::NotFile(_) => {
            ("errorLocalNotFile".to_owned(), Vec::new())
        }
        LocalError::BadName(_) => ("errorLocalName".to_owned(), Vec::new()),
        LocalError::Io(_, source) => ("errorLocalIndex".to_owned(), vec![source.to_string()]),
    }
}

/// Inndex failure carries helper stderr verbatim.
fn index_failure(stderr: &str) -> LocalFailure {
    ("errorLocalIndex".to_owned(), vec![stderr.trim().to_owned()])
}

/// Runs xbps-rindex through shared transport.
fn run_rindex(
    argv: &[String],
    invoke: &Invoke,
    lines: &mut Vec<String>,
) -> Result<(), LocalFailure> {
    lines.push(kxbps_core::format::logged_command(argv));
    let output =
        run(argv, READ_TIMEOUT_MS, invoke).map_err(|error| index_failure(&error.to_string()))?;
    if output.success() {
        Ok(())
    } else {
        Err(index_failure(&output.stderr))
    }
}

/// Links sources into dir and indexes.
fn link_sources(dir: &Path, sources: &[PathBuf], invoke: &Invoke) -> Result<(), LocalFailure> {
    for source in sources {
        let linked = link(source, dir).map_err(|error| local_error_parts(&error))?;
        let mut lines = Vec::new();
        run_rindex(&index_argv(&linked.file), invoke, &mut lines)?;
    }
    Ok(())
}

/// Coipes and indexes one file.
fn stage_package(
    store_dir: &Path,
    source: &Path,
    invoke: &Invoke,
    lines: &mut Vec<String>,
) -> Result<LocalPackage, LocalFailure> {
    let staged = stage(store_dir, source).map_err(|error| local_error_parts(&error))?;
    lines.push(format!(
        "copy {} -> {}",
        source.display(),
        staged.file.display()
    ));
    run_rindex(&index_argv(&staged.file), invoke, lines)?;
    Ok(staged)
}

/// Removes staged files, cleans index.
fn discard_and_clean(
    store_dir: &Path,
    name: &str,
    invoke: &Invoke,
    lines: &mut Vec<String>,
) -> Result<(), LocalFailure> {
    discard_and_clean_names(store_dir, &[name.to_owned()], invoke, lines)
}

/// Same for several names, one clean.
fn discard_and_clean_names(
    store_dir: &Path,
    names: &[String],
    invoke: &Invoke,
    lines: &mut Vec<String>,
) -> Result<(), LocalFailure> {
    let repo = local_repo_dir(store_dir);
    let mut removed = 0;
    for package in kxbps_core::staged_packages(&repo) {
        if names.iter().any(|name| name == &package.name) {
            discard(&repo, &package.pkgver).map_err(|error| local_error_parts(&error))?;
            lines.push(format!("remove {}", package.file.display()));
            removed += 1;
        }
    }
    // Never-applied queue entry has no copy.
    if removed > 0 && repo.is_dir() {
        run_rindex(&clean_argv(&repo), invoke, lines)?;
    }
    Ok(())
}

/// Queue names plan called already installed.
fn local_names_among(queue: &[QueueItem], satisfied: &[String]) -> Vec<String> {
    queue
        .iter()
        .filter(|item| item.source.is_some() && satisfied.contains(&item.name))
        .map(|item| item.name.clone())
        .collect()
}

/// Records why `apply_plan` returned null.
fn set_apply_refusal(mut self_: Pin<&mut qobject::InstalledBackend>, reason: &str) {
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.apply_refusal = QString::from(reason);
    }
    self_.as_mut().apply_refusal_changed();
}

/// Writes staging error and notifies QML.
fn set_local_error(mut self_: Pin<&mut qobject::InstalledBackend>, key: &str, args: &[String]) {
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.local_error = QString::from(key);
        data.local_error_args = strings_list(args);
    }
    self_.as_mut().local_error_changed();
    self_.as_mut().local_error_args_changed();
}

fn json_of<T: serde::Serialize>(value: &T) -> QString {
    let json = serde_json::to_string(value).unwrap_or_else(|_| String::from("null"));
    QString::from(json.as_str())
}

/// Queued action token for name.
fn queued_action_in(queue: &[QueueItem], name: &str) -> Option<&'static str> {
    queue
        .iter()
        .find(|item| item.name == name)
        .map(|item| action_token(item.action))
}

/// QML token for queued action.
fn action_token(action: QueueAction) -> &'static str {
    match action {
        QueueAction::Remove => "remove",
        QueueAction::Update => "update",
        QueueAction::Install => "install",
        QueueAction::Reinstall => "reinstall",
    }
}

fn parse_action(token: &str) -> QueueAction {
    match token {
        "remove" => QueueAction::Remove,
        "update" => QueueAction::Update,
        "reinstall" => QueueAction::Reinstall,
        _ => QueueAction::Install,
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "installed_backend/tests.rs"]
mod tests;
