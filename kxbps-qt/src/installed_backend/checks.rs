// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Update checks and remote answers.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cxx_qt::CxxQtType;
use cxx_qt::Threading;
use cxx_qt_lib::{QString, QStringList};
use kxbps_core::UpdateEntry;
use kxbps_core::types::CheckSchedule;
use kxbps_core::xbps::parse_repos;
use kxbps_core::{
    AUTO_GAP_MS, CheckOutcome, CheckStatus, UpdatesOrigin, check_status, daily_due, is_due,
    is_offline,
};

use crate::xbps_runner::{READ_TIMEOUT_MS, repos_argv, run};
use crate::xbps_snapshot::{SnapshotError, command_lines, read_remote_updates_logged};

use super::{now_ms, qobject, refresh, save_store, strings_list};

impl qobject::InstalledBackend {
    /// GUI decides start; newer check wins.
    pub(super) fn check_updates(mut self: Pin<&mut Self>, force: bool, now_minute: u32) -> bool {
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
            let (result, lines) = check_remote(&*invoke, RETRY_DELAY);
            thread
                .queue(move |backend| {
                    backend.finish_check(generation, &current, now, result, lines)
                })
                .ok();
        });
        true
    }

    /// Applies finished check unless superseded.
    pub(super) fn finish_check(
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
                Err(SnapshotError::Unreachable { .. }) => {
                    data.check_error_key = QString::from("checkOffline");
                    check_status(&CheckOutcome::Offline, &age)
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
    pub(super) fn finish_check_offline(mut self: Pin<&mut Self>, status: &CheckStatus) {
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
    pub(super) fn check_age_at(&self, now: i64) -> String {
        let last = self.store.prefs.last_check_at;
        if last <= 0 || last > now {
            return String::from("0");
        }
        (now - last).to_string()
    }
}

/// Delay before one retry.
const RETRY_DELAY: Duration = Duration::from_secs(2);

/// Reads repository count then updates.
pub(super) fn check_remote(
    invoke: &crate::xbps_snapshot::Invoke,
    retry_delay: Duration,
) -> CheckAnswer {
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
    let result = match updates.result {
        Err(SnapshotError::Unreachable { .. }) => {
            std::thread::sleep(retry_delay);
            let retry = read_remote_updates_logged(invoke, total);
            lines.extend(retry.lines);
            retry.result
        }
        result => result,
    };
    (result, lines)
}

/// One check answer: list or failure.
pub(super) type CheckAnswer = (Result<Vec<UpdateEntry>, SnapshotError>, Vec<String>);
