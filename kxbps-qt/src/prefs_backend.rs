// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings preferences that survive a restart.

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::{QObjectMutPtr, QString};
use kxbps_core::types::{Appearance, CheckSchedule, normalize_daily_at};
use kxbps_core::{DEFAULT_UPDATE_CHECK_MINUTES, Prefs, Store};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qobjectmutptr.h");
        type QObjectMutPtr = cxx_qt_lib::QObjectMutPtr;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        // Preferences go through the installed backend.
        include!("backend_shim.h");

        #[cxx_name = "kxbps_installed_prefs"]
        fn installed_prefs(owner: QObjectMutPtr) -> QString;

        #[cxx_name = "kxbps_installed_set_pref_bool"]
        fn installed_set_pref_bool(owner: QObjectMutPtr, key: &QString, value: bool);

        #[cxx_name = "kxbps_installed_set_pref_string"]
        fn installed_set_pref_string(owner: QObjectMutPtr, key: &QString, value: &QString);

        #[cxx_name = "kxbps_installed_set_pref_int"]
        fn installed_set_pref_int(owner: QObjectMutPtr, key: &QString, value: i32);

        include!("appearance_shim.h");

        #[cxx_name = "kxbps_appearance_available"]
        fn appearance_available(mode: &QString) -> bool;

        #[cxx_name = "kxbps_apply_appearance"]
        fn apply_appearance(mode: &QString);
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QObjectMutPtr, owner, READ, WRITE = set_owner, NOTIFY)]
        #[qproperty(bool, notify_on_start, READ, WRITE = set_notify_on_start, NOTIFY)]
        #[qproperty(
            bool,
            desktop_notifications,
            READ,
            WRITE = set_desktop_notifications,
            NOTIFY
        )]
        // Whether the log shows timestamps.
        #[qproperty(bool, log_timestamps, READ, WRITE = set_log_timestamps, NOTIFY)]
        // System, light or dark.
        #[qproperty(
            QString,
            appearance,
            READ,
            WRITE = set_appearance,
            NOTIFY
        )]
        // Missing schmee file; empty when applied.
        #[qproperty(QString, appearance_error_key, READ, NOTIFY)]
        #[qproperty(QString, appearance_error_arg, READ, NOTIFY)]
        #[qproperty(
            QString,
            dismissed_version,
            READ,
            WRITE = set_dismissed_version,
            NOTIFY
        )]
        // Start with the session (Qt autostart).
        #[qproperty(
            bool,
            start_with_session,
            READ,
            WRITE = set_start_with_session,
            NOTIFY
        )]
        // Check interval; the store normalizes it.
        #[qproperty(
            i32,
            update_check_minutes,
            READ,
            WRITE = set_update_check_minutes,
            NOTIFY
        )]
        // The check schedule.
        #[qproperty(
            QString,
            check_schedule,
            READ,
            WRITE = set_check_schedule,
            NOTIFY
        )]
        // Daily check time, minutes after midnight.
        #[qproperty(i32, daily_at, READ, WRITE = set_daily_at, NOTIFY)]
        // Last autostart failure.
        #[qproperty(QString, autostart_error_key, READ, NOTIFY)]
        #[qproperty(QString, autostart_error_arg, READ, NOTIFY)]
        type PrefsBackend = super::PrefsBackendRust;

        fn set_owner(self: Pin<&mut PrefsBackend>, value: QObjectMutPtr);

        fn set_notify_on_start(self: Pin<&mut PrefsBackend>, value: bool);

        fn set_desktop_notifications(self: Pin<&mut PrefsBackend>, value: bool);

        fn set_log_timestamps(self: Pin<&mut PrefsBackend>, value: bool);

        fn set_appearance(self: Pin<&mut PrefsBackend>, value: QString);

        fn set_dismissed_version(self: Pin<&mut PrefsBackend>, value: QString);

        fn set_start_with_session(self: Pin<&mut PrefsBackend>, value: bool);

        fn set_update_check_minutes(self: Pin<&mut PrefsBackend>, value: i32);

        fn set_check_schedule(self: Pin<&mut PrefsBackend>, value: QString);

        fn set_daily_at(self: Pin<&mut PrefsBackend>, value: i32);

        // Syncs the auotstart file.
        #[qinvokable]
        fn sync_autostart(self: Pin<&mut PrefsBackend>);
    }

    impl cxx_qt::Constructor<()> for PrefsBackend {}
}

impl cxx_qt::Initialize for qobject::PrefsBackend {
    /// The owner arrives later from QML.
    fn initialize(self: Pin<&mut Self>) {}
}

/// The camelCase keys of `prefs.json`.
pub mod keys {
    /// Announce updates when the window opens.
    pub const NOTIFY_ON_START: &str = "notifyOnStart";
    /// Also announce through the desktop notification serviice.
    pub const DESKTOP: &str = "desktop";
    /// Show log timestamps.
    pub const LOG_TIMESTAMPS: &str = "logTimestamps";
    /// System, light or dark.
    pub const APPEARANCE: &str = "appearance";
    /// The update signature the user dismissed.
    pub const DISMISSED: &str = "dismissed";
    /// Start with the session (the autostart entry).
    pub const START_WITH_SESSION: &str = "startWithSession";
    /// Check interval, in minutes.
    pub const UPDATE_CHECK_MINUTES: &str = "updateCheckMinutes";
    /// How the check is scheduled.
    pub const CHECK_SCHEDULE: &str = "schedule";
    /// Daily check time, minutes after midnight.
    pub const DAILY_AT: &str = "dailyAt";
}

/// A schedule as a string.
pub fn schedule_key(schedule: CheckSchedule) -> &'static str {
    match schedule {
        CheckSchedule::Interval => "interval",
        CheckSchedule::Daily => "daily",
        CheckSchedule::Manual => "manual",
    }
}

/// Reads a schedule; unknown means interval.
pub fn schedule_of(value: &str) -> CheckSchedule {
    match value {
        "daily" => CheckSchedule::Daily,
        "manual" => CheckSchedule::Manual,
        _ => CheckSchedule::Interval,
    }
}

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
    fn forward(&self, owner: QObjectMutPtr) {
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

/// Rust side of [`qobject::PrefsBackend`].
pub struct PrefsBackendRust {
    /// The backend that owns the store.
    owner: QObjectMutPtr,
    notify_on_start: bool,
    desktop_notifications: bool,
    log_timestamps: bool,
    appearance: QString,
    dismissed_version: QString,
    start_with_session: bool,
    update_check_minutes: i32,
    check_schedule: QString,
    daily_at: i32,
    /// Carried through so blocks stay equal.
    last_check_at: i64,
    /// Carried through like the last check.
    last_attempt_at: i64,
    /// Announcement bookkeeping, carried thrugh.
    notified_at: i64,
    reminded: QString,
    /// The restart answer, carried through.
    offered_restart_version: String,
    /// The schema version of the mirrored block.
    schema: u32,
    /// Autostart error key.
    autostart_error_key: QString,
    /// Error sentence argument.
    autostart_error_arg: QString,
    /// Missing scheme key.
    appearance_error_key: QString,
    /// Missing scheme argument.
    appearance_error_arg: QString,
}

impl Default for PrefsBackendRust {
    /// Store defaults before an owner arrives.
    fn default() -> Self {
        Self {
            owner: unsafe { QObjectMutPtr::from_raw(std::ptr::null_mut()) },
            notify_on_start: true,
            desktop_notifications: true,
            log_timestamps: false,
            appearance: QString::from("system"),
            dismissed_version: QString::from(""),
            start_with_session: true,
            update_check_minutes: DEFAULT_UPDATE_CHECK_MINUTES as i32,
            check_schedule: QString::from("interval"),
            daily_at: 8 * 60,
            last_check_at: 0,
            last_attempt_at: 0,
            notified_at: 0,
            reminded: QString::from(""),
            autostart_error_key: QString::from(""),
            autostart_error_arg: QString::from(""),
            appearance_error_key: QString::from(""),
            appearance_error_arg: QString::from(""),
            offered_restart_version: String::new(),
            schema: 5,
        }
    }
}

impl PrefsBackendRust {
    /// The persisted fields as a block.
    fn to_prefs(&self) -> Prefs {
        Prefs {
            notify_on_start: self.notify_on_start,
            desktop: self.desktop_notifications,
            log_timestamps: self.log_timestamps,
            appearance: Appearance::of(&self.appearance.to_string()),
            dismissed: self.dismissed_version.to_string(),
            start_with_session: self.start_with_session,
            update_check_minutes: u32::try_from(self.update_check_minutes)
                .unwrap_or(DEFAULT_UPDATE_CHECK_MINUTES),
            schedule: schedule_of(&self.check_schedule.to_string()),
            daily_at: normalize_daily_at(u32::try_from(self.daily_at).unwrap_or(8 * 60)),
            last_check_at: self.last_check_at,
            last_attempt_at: self.last_attempt_at,
            notified_at: self.notified_at,
            reminded: self.reminded.to_string(),
            offered_restart_version: self.offered_restart_version.clone(),
            schema: self.schema,
        }
    }

    /// Adopts a store block; reports moves.
    fn adopt(&mut self, prefs: Prefs) -> Moved {
        let changed = Moved {
            notify_on_start: self.notify_on_start != prefs.notify_on_start,
            desktop: self.desktop_notifications != prefs.desktop,
            log_timestamps: self.log_timestamps != prefs.log_timestamps,
            appearance: self.appearance.to_string() != prefs.appearance.key(),
            dismissed: self.dismissed_version.to_string() != prefs.dismissed,
            start_with_session: self.start_with_session != prefs.start_with_session,
            update_check_minutes: self.update_check_minutes != prefs.update_check_minutes as i32,
            check_schedule: self.check_schedule.to_string() != schedule_key(prefs.schedule),
            daily_at: self.daily_at != prefs.daily_at as i32,
        };
        self.set_from_prefs(prefs);
        changed
    }

    /// Adopts a block read from the store.
    fn set_from_prefs(&mut self, prefs: Prefs) {
        self.notify_on_start = prefs.notify_on_start;
        self.desktop_notifications = prefs.desktop;
        self.log_timestamps = prefs.log_timestamps;
        self.appearance = QString::from(prefs.appearance.key());
        self.dismissed_version = QString::from(prefs.dismissed.as_str());
        self.start_with_session = prefs.start_with_session;
        self.update_check_minutes = prefs.update_check_minutes as i32;
        self.check_schedule = QString::from(schedule_key(prefs.schedule));
        self.daily_at = prefs.daily_at as i32;
        self.last_check_at = prefs.last_check_at;
        self.last_attempt_at = prefs.last_attempt_at;
        self.notified_at = prefs.notified_at;
        self.reminded = QString::from(prefs.reminded.as_str());
        self.offered_restart_version = prefs.offered_restart_version;
        self.schema = prefs.schema;
    }
}

/// Which properties moved, for sginalling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    notify_on_start: bool,
    desktop: bool,
    log_timestamps: bool,
    appearance: bool,
    dismissed: bool,
    start_with_session: bool,
    update_check_minutes: bool,
    check_schedule: bool,
    daily_at: bool,
}

impl qobject::PrefsBackend {
    /// Attaches the owner, adopts the block.
    fn set_owner(mut self: Pin<&mut Self>, value: QObjectMutPtr) {
        let loaded = if value.as_ptr().is_null() {
            None
        } else {
            decode_prefs(&qobject::installed_prefs(value).to_string())
        };
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.owner = value;
            match loaded {
                Some(prefs) => data.adopt(prefs),
                None => Moved::default(),
            }
        };
        self.as_mut().owner_changed();
        self.as_mut().notify_changed(changed);
        let mode = self.appearance.to_string();
        if appearance_ready(self.as_mut(), &mode) {
            qobject::apply_appearance(&self.appearance);
        }
    }

    /// Announce updates at start-up.
    fn set_notify_on_start(self: Pin<&mut Self>, value: bool) {
        self.write(PrefWrite::NotifyOnStart(value));
    }

    /// Also announce through the desktop service.
    fn set_desktop_notifications(self: Pin<&mut Self>, value: bool) {
        self.write(PrefWrite::Desktop(value));
    }

    /// Whether the log shows timestamps.
    fn set_log_timestamps(self: Pin<&mut Self>, value: bool) {
        self.write(PrefWrite::LogTimestamps(value));
    }

    /// System, light or dark.
    fn set_appearance(mut self: Pin<&mut Self>, value: QString) {
        let Some(write) = string_write(keys::APPEARANCE, &value.to_string()) else {
            return;
        };
        if !appearance_ready(self.as_mut(), &value.to_string()) {
            return;
        }
        self.as_mut().write(write);
        qobject::apply_appearance(&self.appearance);
    }

    /// The update signature the user dismissed.
    fn set_dismissed_version(self: Pin<&mut Self>, value: QString) {
        self.write(PrefWrite::Dismissed(value.to_string()));
    }

    /// Start with the session (autostart).
    fn set_start_with_session(self: Pin<&mut Self>, value: bool) {
        self.write(PrefWrite::StartWithSession(value));
    }

    /// Check interval, in minutes.
    fn set_update_check_minutes(self: Pin<&mut Self>, value: i32) {
        let Some(write) = int_write(keys::UPDATE_CHECK_MINUTES, value) else {
            return;
        };
        self.write(write);
    }

    /// How the update check is scheduled.
    fn set_check_schedule(self: Pin<&mut Self>, value: QString) {
        let Some(write) = string_write(keys::CHECK_SCHEDULE, &value.to_string()) else {
            return;
        };
        self.write(write);
    }

    /// Daily check time, minutes after midnight.
    fn set_daily_at(self: Pin<&mut Self>, value: i32) {
        let Some(write) = int_write(keys::DAILY_AT, value) else {
            return;
        };
        self.write(write);
    }

    /// Syncs the autostart entry.
    fn sync_autostart(mut self: Pin<&mut Self>) {
        let path = crate::autostart::entry_path();
        let (key, arg) = crate::autostart::sync_error(self.start_with_session, path.as_deref());
        set_autostart_error(self.as_mut(), &key, &arg);
    }

    /// Saves one write, then notifies.
    fn write(self: Pin<&mut Self>, write: PrefWrite) {
        let cache = self.to_prefs();
        if !write.is_noop(&cache) {
            self.apply_and_save(write);
            return;
        }
        let Some(store) = self.store_prefs() else {
            return;
        };
        match decide(&write, &cache, &store) {
            Decision::Apply => self.apply_and_save(write),
            Decision::Adopt => self.adopt_only(store),
            Decision::Skip => {}
        }
    }

    /// The store block, or `None`.
    fn store_prefs(&self) -> Option<Prefs> {
        if self.owner.as_ptr().is_null() {
            return None;
        }
        decode_prefs(&qobject::installed_prefs(self.owner).to_string())
    }

    /// Updates cache, forwards to store, notifies.
    fn apply_and_save(mut self: Pin<&mut Self>, write: PrefWrite) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let mut prefs = data.to_prefs();
            write.apply(&mut prefs);
            data.set_from_prefs(prefs);
        }
        write.forward(self.owner);
        match write.field() {
            Field::NotifyOnStart => self.as_mut().notify_on_start_changed(),
            Field::Desktop => self.as_mut().desktop_notifications_changed(),
            Field::LogTimestamps => self.as_mut().log_timestamps_changed(),
            Field::Appearance => self.as_mut().appearance_changed(),
            Field::Dismissed => self.as_mut().dismissed_version_changed(),
            Field::StartWithSession => self.as_mut().start_with_session_changed(),
            Field::UpdateCheckMinutes => self.as_mut().update_check_minutes_changed(),
            Field::CheckSchedule => self.as_mut().check_schedule_changed(),
            Field::DailyAt => self.as_mut().daily_at_changed(),
        }
    }

    /// Adopts the store block without saving.
    fn adopt_only(mut self: Pin<&mut Self>, store: Prefs) {
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.adopt(store)
        };
        self.as_mut().notify_changed(changed);
        let mode = self.appearance.to_string();
        if appearance_ready(self.as_mut(), &mode) {
            qobject::apply_appearance(&self.appearance);
        }
    }

    /// Emits signals for the moved fields.
    fn notify_changed(mut self: Pin<&mut Self>, changed: Moved) {
        if changed.notify_on_start {
            self.as_mut().notify_on_start_changed();
        }
        if changed.desktop {
            self.as_mut().desktop_notifications_changed();
        }
        if changed.log_timestamps {
            self.as_mut().log_timestamps_changed();
        }
        if changed.appearance {
            self.as_mut().appearance_changed();
        }
        if changed.dismissed {
            self.as_mut().dismissed_version_changed();
        }
        if changed.start_with_session {
            self.as_mut().start_with_session_changed();
        }
        if changed.update_check_minutes {
            self.as_mut().update_check_minutes_changed();
        }
        if changed.check_schedule {
            self.as_mut().check_schedule_changed();
        }
        if changed.daily_at {
            self.as_mut().daily_at_changed();
        }
    }
}

/// Sets the auostart error.
fn set_autostart_error(mut self_: Pin<&mut qobject::PrefsBackend>, key: &str, arg: &str) {
    {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        data.autostart_error_key = QString::from(key);
        data.autostart_error_arg = QString::from(arg);
    }
    self_.as_mut().autostart_error_key_changed();
    self_.as_mut().autostart_error_arg_changed();
}

/// Maps an apply result to the error.
fn appearance_error(available: bool, mode: &str) -> (&'static str, &str) {
    if available {
        ("", "")
    } else {
        ("errorAppearanceSchemeMissing", mode)
    }
}

/// Checks the sceme file.
fn appearance_ready(mut self_: Pin<&mut qobject::PrefsBackend>, mode: &str) -> bool {
    let available = qobject::appearance_available(&QString::from(mode));
    let (key, arg) = appearance_error(available, mode);
    set_appearance_error(self_.as_mut(), key, arg);
    available
}

/// Sets the appearance error.
fn set_appearance_error(mut self_: Pin<&mut qobject::PrefsBackend>, key: &str, arg: &str) {
    let (key_changed, arg_changed) = {
        let data = Pin::get_mut(self_.as_mut().rust_mut());
        let key_changed = data.appearance_error_key.to_string() != key;
        let arg_changed = data.appearance_error_arg.to_string() != arg;
        data.appearance_error_key = QString::from(key);
        data.appearance_error_arg = QString::from(arg);
        (key_changed, arg_changed)
    };
    if key_changed {
        self_.as_mut().appearance_error_key_changed();
    }
    if arg_changed {
        self_.as_mut().appearance_error_arg_changed();
    }
}

#[cfg(test)]
#[path = "prefs_backend/tests.rs"]
mod tests;
