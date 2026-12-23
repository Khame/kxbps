// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use cxx_qt_lib::{QObjectMutPtr, QString};
use kxbps_core::types::{Appearance, normalize_daily_at};
use kxbps_core::{Prefs, Store};

use super::{keys, qobject, schedule_key, schedule_of};

/// One persisted preferene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    NotifyOnStart,
    Desktop,
    LogTimestamps,
    Appearance,
    Dismissed,
    StartWithSession,
    UpdateCheckMinutes,
    CheckSchedule,
    DailyAt,
}

impl Field {
    /// The key the field is persisted under.
    pub fn key(self) -> &'static str {
        match self {
            Self::NotifyOnStart => keys::NOTIFY_ON_START,
            Self::Desktop => keys::DESKTOP,
            Self::LogTimestamps => keys::LOG_TIMESTAMPS,
            Self::Appearance => keys::APPEARANCE,
            Self::Dismissed => keys::DISMISSED,
            Self::StartWithSession => keys::START_WITH_SESSION,
            Self::UpdateCheckMinutes => keys::UPDATE_CHECK_MINUTES,
            Self::CheckSchedule => keys::CHECK_SCHEDULE,
            Self::DailyAt => keys::DAILY_AT,
        }
    }

    /// The write matching the storred value.
    fn current(self, prefs: &Prefs) -> PrefWrite {
        match self {
            Self::NotifyOnStart => PrefWrite::NotifyOnStart(prefs.notify_on_start),
            Self::Desktop => PrefWrite::Desktop(prefs.desktop),
            Self::LogTimestamps => PrefWrite::LogTimestamps(prefs.log_timestamps),
            Self::Appearance => PrefWrite::Appearance(prefs.appearance),
            Self::Dismissed => PrefWrite::Dismissed(prefs.dismissed.clone()),
            Self::StartWithSession => PrefWrite::StartWithSession(prefs.start_with_session),
            Self::UpdateCheckMinutes => PrefWrite::UpdateCheckMinutes(prefs.update_check_minutes),
            Self::CheckSchedule => {
                PrefWrite::CheckSchedule(schedule_key(prefs.schedule).to_owned())
            }
            Self::DailyAt => PrefWrite::DailyAt(prefs.daily_at),
        }
    }
}

/// One write decoded from QML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefWrite {
    NotifyOnStart(bool),
    Desktop(bool),
    LogTimestamps(bool),
    /// System, light or dark.
    Appearance(Appearance),
    Dismissed(String),
    StartWithSession(bool),
    /// Check interval, already normalized.
    UpdateCheckMinutes(u32),
    /// The schedule, as `interval`, `daily` or `manual`.
    CheckSchedule(String),
    /// Daily check time, minutes after midnight.
    DailyAt(u32),
}

impl PrefWrite {
    /// The field this write targets.
    pub fn field(&self) -> Field {
        match self {
            Self::NotifyOnStart(_) => Field::NotifyOnStart,
            Self::Desktop(_) => Field::Desktop,
            Self::LogTimestamps(_) => Field::LogTimestamps,
            Self::Appearance(_) => Field::Appearance,
            Self::Dismissed(_) => Field::Dismissed,
            Self::StartWithSession(_) => Field::StartWithSession,
            Self::UpdateCheckMinutes(_) => Field::UpdateCheckMinutes,
            Self::CheckSchedule(_) => Field::CheckSchedule,
            Self::DailyAt(_) => Field::DailyAt,
        }
    }

    /// The store key of this write.
    pub fn key(&self) -> &'static str {
        self.field().key()
    }

    /// Whether `prefs` already holds this value.
    pub fn is_noop(&self, prefs: &Prefs) -> bool {
        self.field().current(prefs) == *self
    }

    /// Applies the write to `Prefs`.
    pub fn apply(&self, prefs: &mut Prefs) {
        match self {
            Self::NotifyOnStart(value) => prefs.notify_on_start = *value,
            Self::Desktop(value) => prefs.desktop = *value,
            Self::LogTimestamps(value) => prefs.log_timestamps = *value,
            Self::Appearance(value) => prefs.appearance = *value,
            Self::Dismissed(value) => prefs.dismissed.clone_from(value),
            Self::StartWithSession(value) => prefs.start_with_session = *value,
            Self::UpdateCheckMinutes(value) => prefs.update_check_minutes = *value,
            Self::CheckSchedule(value) => prefs.schedule = schedule_of(value),
            Self::DailyAt(value) => prefs.daily_at = normalize_daily_at(*value),
        }
    }

    /// Applies the write through the store.
    pub fn apply_to_store(&self, store: &mut Store) {
        match self {
            Self::NotifyOnStart(value) => store.set_pref_notify_on_start(*value),
            Self::Desktop(value) => store.set_pref_desktop_notifications(*value),
            Self::LogTimestamps(value) => store.set_pref_log_timestamps(*value),
            Self::Appearance(value) => {
                store.set_pref_appearance(*value);
            }
            Self::Dismissed(value) => store.set_pref_dismissed_version(value),
            Self::StartWithSession(value) => store.set_pref_start_with_session(*value),
            Self::UpdateCheckMinutes(value) => {
                store.set_pref_update_check_minutes(*value);
            }
            Self::CheckSchedule(value) => {
                store.set_pref_schedule(schedule_of(value));
            }
            Self::DailyAt(value) => {
                store.set_pref_daily_at(*value);
            }
        }
    }

    /// Sends the write to the owner.
    pub(super) fn forward(&self, owner: QObjectMutPtr) {
        if owner.as_ptr().is_null() {
            return;
        }
        let key = QString::from(self.key());
        match self {
            Self::NotifyOnStart(value)
            | Self::Desktop(value)
            | Self::LogTimestamps(value)
            | Self::StartWithSession(value) => {
                qobject::installed_set_pref_bool(owner, &key, *value);
            }
            Self::Dismissed(value) => {
                qobject::installed_set_pref_string(owner, &key, &QString::from(value.as_str()));
            }
            Self::Appearance(value) => {
                qobject::installed_set_pref_string(owner, &key, &QString::from(value.key()));
            }
            // Refused values are fixed on adopt.
            Self::UpdateCheckMinutes(value) => {
                let value = i32::try_from(*value).unwrap_or(i32::MAX);
                qobject::installed_set_pref_int(owner, &key, value);
            }
            Self::CheckSchedule(value) => {
                qobject::installed_set_pref_string(owner, &key, &QString::from(value.as_str()));
            }
            Self::DailyAt(value) => {
                let value = i32::try_from(*value).unwrap_or(i32::MAX);
                qobject::installed_set_pref_int(owner, &key, value);
            }
        }
    }
}

/// What a write should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Apply the write and save.
    Apply,
    /// Adopt the store bock without saving.
    Adopt,
    /// Cache and store agree.
    Skip,
}

/// Compares the write with both copies.
pub fn decide(write: &PrefWrite, cache: &Prefs, store: &Prefs) -> Decision {
    if !write.is_noop(store) {
        Decision::Apply
    } else if cache != store {
        Decision::Adopt
    } else {
        Decision::Skip
    }
}

/// Decodes a bool key, or `None`.
pub fn bool_write(key: &str, value: bool) -> Option<PrefWrite> {
    match key {
        keys::NOTIFY_ON_START => Some(PrefWrite::NotifyOnStart(value)),
        keys::DESKTOP => Some(PrefWrite::Desktop(value)),
        keys::LOG_TIMESTAMPS => Some(PrefWrite::LogTimestamps(value)),
        keys::START_WITH_SESSION => Some(PrefWrite::StartWithSession(value)),
        _ => None,
    }
}

/// Decodes a string key, or `None`.
pub fn string_write(key: &str, value: &str) -> Option<PrefWrite> {
    match key {
        keys::DISMISSED => Some(PrefWrite::Dismissed(value.to_string())),
        keys::APPEARANCE => match value {
            "system" | "light" | "dark" => Some(PrefWrite::Appearance(Appearance::of(value))),
            _ => None,
        },
        keys::CHECK_SCHEDULE => match value {
            "interval" | "daily" | "manual" => Some(PrefWrite::CheckSchedule(value.to_string())),
            _ => None,
        },
        _ => None,
    }
}

/// Decodes an integer key, or `None`.
pub fn int_write(key: &str, value: i32) -> Option<PrefWrite> {
    let value = u32::try_from(value).ok()?;
    match key {
        keys::UPDATE_CHECK_MINUTES => Some(PrefWrite::UpdateCheckMinutes(value)),
        keys::DAILY_AT => Some(PrefWrite::DailyAt(value)),
        _ => None,
    }
}

/// Decodes the JSON the owner sends.
pub fn decode_prefs(json: &str) -> Option<Prefs> {
    serde_json::from_str(json).ok()
}

/// Applies a write that changes something.
pub fn apply_to_store_if_changed(write: &PrefWrite, store: &mut Store) -> bool {
    if write.is_noop(&store.prefs) {
        return false;
    }
    write.apply_to_store(store);
    true
}
