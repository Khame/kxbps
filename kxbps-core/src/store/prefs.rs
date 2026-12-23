// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::types::{DEFAULT_UPDATE_CHECK_MINUTES, Prefs};

use super::Store;

/// Default preferences for a fresh store.
pub(super) fn default_prefs() -> Prefs {
    Prefs {
        notify_on_start: true,
        desktop: true,
        appearance: crate::types::Appearance::System,
        dismissed: String::new(),
        start_with_session: true,
        update_check_minutes: DEFAULT_UPDATE_CHECK_MINUTES,
        schedule: crate::types::CheckSchedule::Interval,
        daily_at: 8 * 60,
        last_check_at: 0,
        last_attempt_at: 0,
        notified_at: 0,
        reminded: String::new(),
        offered_restart_version: String::new(),
        log_timestamps: false,
        schema: 5,
    }
}

impl Store {
    /// Replaces the whole preference block.
    pub fn set_prefs(&mut self, prefs: Prefs) {
        self.prefs = prefs;
        self.dirty = true;
    }

    /// Announce updates when the window opens.
    pub fn set_pref_notify_on_start(&mut self, on: bool) {
        self.prefs.notify_on_start = on;
        self.dirty = true;
    }

    /// Also announce through desktop notifications.
    pub fn set_pref_desktop_notifications(&mut self, on: bool) {
        self.prefs.desktop = on;
        self.dirty = true;
    }

    /// Whether the log shows timestamps.
    pub fn set_pref_log_timestamps(&mut self, on: bool) {
        self.prefs.log_timestamps = on;
        self.dirty = true;
    }

    /// Stores the scheme; true when changed.
    pub fn set_pref_appearance(&mut self, appearance: crate::types::Appearance) -> bool {
        if self.prefs.appearance == appearance {
            return false;
        }
        self.prefs.appearance = appearance;
        self.dirty = true;
        true
    }

    /// The dismissd update signature.
    pub fn set_pref_dismissed_version(&mut self, signature: &str) {
        self.prefs.dismissed = signature.to_string();
        self.dirty = true;
    }

    /// Whether the app starts with the session.
    pub fn set_pref_start_with_session(&mut self, on: bool) {
        self.prefs.start_with_session = on;
        self.dirty = true;
    }

    /// Stores a normalized check inerval.
    pub fn set_pref_update_check_minutes(&mut self, minutes: u32) -> bool {
        let minutes = crate::types::normalize_interval(minutes);
        if self.prefs.update_check_minutes == minutes {
            return false;
        }
        self.prefs.update_check_minutes = minutes;
        self.dirty = true;
        true
    }

    /// How the update check is scheduled.
    pub fn set_pref_schedule(&mut self, schedule: crate::types::CheckSchedule) -> bool {
        if self.prefs.schedule == schedule {
            return false;
        }
        self.prefs.schedule = schedule;
        self.dirty = true;
        true
    }

    /// Daily check time, minutes after middnight.
    pub fn set_pref_daily_at(&mut self, minutes: u32) -> bool {
        let minutes = crate::types::normalize_daily_at(minutes);
        if self.prefs.daily_at == minutes {
            return false;
        }
        self.prefs.daily_at = minutes;
        self.dirty = true;
        true
    }

    /// Last check attempt; 0 means never.
    pub fn set_pref_last_attempt_at(&mut self, at: i64) -> bool {
        if self.prefs.last_attempt_at == at {
            return false;
        }
        self.prefs.last_attempt_at = at;
        self.dirty = true;
        true
    }

    /// Version the restart prompt answered for.
    pub fn set_pref_offered_restart_version(&mut self, version: &str) -> bool {
        if self.prefs.offered_restart_version == version {
            return false;
        }
        self.prefs.offered_restart_version = version.to_owned();
        self.dirty = true;
        true
    }

    /// Last successful check; 0 means never.
    pub fn set_pref_last_check_at(&mut self, at: i64) -> bool {
        if self.prefs.last_check_at == at {
            return false;
        }
        self.prefs.last_check_at = at;
        self.dirty = true;
        true
    }

    /// First announcement of this update set.
    pub fn set_pref_notified_at(&mut self, at: i64) -> bool {
        if self.prefs.notified_at == at {
            return false;
        }
        self.prefs.notified_at = at;
        self.dirty = true;
        true
    }

    /// The reminded update signature.
    pub fn set_pref_reminded_version(&mut self, signature: &str) -> bool {
        if self.prefs.reminded == signature {
            return false;
        }
        signature.clone_into(&mut self.prefs.reminded);
        self.dirty = true;
        true
    }
}
