// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Slot ownership and progress helpers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// GUI poll interval.
pub const TICK_MS: u32 = 250;

/// Progress ramp duration.
pub(super) const RAMP_MS: i64 = 60_000;

/// Progress ceiling while the process runs.
pub(super) const PROGRESS_CEILING: i32 = 90;

/// Wait for the GUI's last event.
pub(super) const END_SLICE: Duration = Duration::from_millis(200);

/// The one running privileged transaction.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Claim the shared slot.
pub(super) fn claim_slot() -> bool {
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
pub(super) fn claim_for_job(slot: &JobSlotState) -> bool {
    if !claim_slot() {
        return false;
    }
    slot.claim();
    true
}

/// Release for tests.
#[cfg(test)]
pub(super) fn release_slot() {
    RUNNING.store(false, Ordering::SeqCst);
}

/// Serialises slot-touching tests.
#[cfg(test)]
pub(super) static SLOT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Locks and clears the slot.
#[cfg(test)]
pub(super) fn slot_test_guard() -> std::sync::MutexGuard<'static, ()> {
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
