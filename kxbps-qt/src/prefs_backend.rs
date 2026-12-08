// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Settings preferences: three values that survive a restart.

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

        // The store lives in the installed backend, so the preferences are read
        // and written through it instead of a second `Store`.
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
        // Missing scheme file; empty when applied.
        #[qproperty(QString, appearance_error_key, READ, NOTIFY)]
        #[qproperty(QString, appearance_error_arg, READ, NOTIFY)]
        #[qproperty(
            QString,
            dismissed_version,
            READ,
            WRITE = set_dismissed_version,
            NOTIFY
        )]
        // Whether the Qt layer keeps an autostart entry for this app; the file is
        // written by `crate::autostart`, not the store, and `Main.qml` syncs it.
        #[qproperty(
            bool,
            start_with_session,
            READ,
            WRITE = set_start_with_session,
            NOTIFY
        )]
        // How often the app checks for updates, in minutes; the store normalizes
        // it to one of `UPDATE_INTERVALS`.
        #[qproperty(
            i32,
            update_check_minutes,
            READ,
            WRITE = set_update_check_minutes,
            NOTIFY
        )]
        // How the update check is scheduled: `interval`, `daily` or `manual`.
        #[qproperty(
            QString,
            check_schedule,
            READ,
            WRITE = set_check_schedule,
            NOTIFY
        )]
        // The local time a daily check runs, in minutes since midnight.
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

        // Writes or removes the autostart entry so the file matches the preference.
        #[qinvokable]
        fn sync_autostart(self: Pin<&mut PrefsBackend>);
    }

    impl cxx_qt::Constructor<()> for PrefsBackend {}
}

impl cxx_qt::Initialize for qobject::PrefsBackend {
    /// Nothing to initialise; the owner is attached by QML afterwards.
    fn initialize(self: Pin<&mut Self>) {}
}

/// The keys the preferences cross the store boundary with; they are the camelCase
/// field names of `Prefs`, i.e. what `prefs.json` holds.
pub mod keys {
    /// Announce updates when the window opens.
    pub const NOTIFY_ON_START: &str = "notifyOnStart";
    /// Also announce through the desktop notification service.
    pub const DESKTOP: &str = "desktop";
    /// Show log timestamps.
    pub const LOG_TIMESTAMPS: &str = "logTimestamps";
    /// System, light or dark.
    pub const APPEARANCE: &str = "appearance";
    /// The update signature the user dismissed.
    pub const DISMISSED: &str = "dismissed";
    /// Start with the session (the autostart entry).
    pub const START_WITH_SESSION: &str = "startWithSession";
    /// How often to check for updates, in minutes.
    pub const UPDATE_CHECK_MINUTES: &str = "updateCheckMinutes";
    /// How the check is scheduled.
    pub const CHECK_SCHEDULE: &str = "schedule";
    /// The daily check time, in minutes since midnight.
    pub const DAILY_AT: &str = "dailyAt";
}

/// The string a schedule crosses the bridge with.
pub fn schedule_key(schedule: CheckSchedule) -> &'static str {
    match schedule {
        CheckSchedule::Interval => "interval",
        CheckSchedule::Daily => "daily",
        CheckSchedule::Manual => "manual",
    }
}

/// The schedule a string names; an unknown value is the interval.
pub fn schedule_of(value: &str) -> CheckSchedule {
    match value {
        "daily" => CheckSchedule::Daily,
        "manual" => CheckSchedule::Manual,
        _ => CheckSchedule::Interval,
    }
}

/// One of the persisted preferences, i.e. one `prefs.json` key.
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

    /// The write that would reproduce the value `prefs` holds for this field.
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

/// One preference write, decoded from the key QML sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefWrite {
    NotifyOnStart(bool),
    Desktop(bool),
    LogTimestamps(bool),
    /// System, light or dark.
    Appearance(Appearance),
    Dismissed(String),
    StartWithSession(bool),
    /// The update-check interval; already normalized by the store.
    UpdateCheckMinutes(u32),
    /// The schedule, as `interval`, `daily` or `manual`.
    CheckSchedule(String),
    /// The daily check time, in minutes since midnight.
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

    /// Applies the write to a plain block; used by the backend and the tests.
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

    /// Applies the write through the store, which marks itself dirty.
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

    /// Sends the write to the store owner; a missing owner is a no-op.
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

/// What one preference write should do, after comparing cache and store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The store does not hold the value: apply it and save.
    Apply,
    /// The store already holds the value but the cache does not match the
    /// store: adopt the store block and notify, without saving.
    Adopt,
    /// The cache and the store agree: nothing to do.
    Skip,
}

/// Decides how a write relates to the cache and the store.
pub fn decide(write: &PrefWrite, cache: &Prefs, store: &Prefs) -> Decision {
    if !write.is_noop(store) {
        Decision::Apply
    } else if cache != store {
        Decision::Adopt
    } else {
        Decision::Skip
    }
}

/// Decodes a bool write, `None` for a key that is not a bool preference.
pub fn bool_write(key: &str, value: bool) -> Option<PrefWrite> {
    match key {
        keys::NOTIFY_ON_START => Some(PrefWrite::NotifyOnStart(value)),
        keys::DESKTOP => Some(PrefWrite::Desktop(value)),
        keys::LOG_TIMESTAMPS => Some(PrefWrite::LogTimestamps(value)),
        keys::START_WITH_SESSION => Some(PrefWrite::StartWithSession(value)),
        _ => None,
    }
}

/// Decodes a string write, `None` for a key that is not a string preference.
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

/// Decodes an integer write, `None` for an unknown key or a value no integer preference can
/// hold.
pub fn int_write(key: &str, value: i32) -> Option<PrefWrite> {
    let value = u32::try_from(value).ok()?;
    match key {
        keys::UPDATE_CHECK_MINUTES => Some(PrefWrite::UpdateCheckMinutes(value)),
        keys::DAILY_AT => Some(PrefWrite::DailyAt(value)),
        _ => None,
    }
}

/// Decodes the `Prefs` JSON the store owner hands over.
pub fn decode_prefs(json: &str) -> Option<Prefs> {
    serde_json::from_str(json).ok()
}

/// Applies a write to the store when it changes something.
pub fn apply_to_store_if_changed(write: &PrefWrite, store: &mut Store) -> bool {
    if write.is_noop(&store.prefs) {
        return false;
    }
    write.apply_to_store(store);
    true
}

/// Rust side of [`qobject::PrefsBackend`].
pub struct PrefsBackendRust {
    /// The installed backend, i.e. the owner of the store.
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
    /// The last check time is carried through; the notifier writes it, this
    /// backend keeps a copy so its block equals the store's.
    last_check_at: i64,
    /// The last attempt, successful or not, carried through like the above.
    last_attempt_at: i64,
    /// The announcement bookkeeping, carried through for the same reason.
    notified_at: i64,
    reminded: QString,
    /// The restart answer, carried through like the above.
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
    /// The store's defaults, so a backend before an owner is attached shows the
    /// first save's values.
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
    /// The persisted fields as the block the store persists.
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

    /// Adopts a block read from the store, returning which fields moved.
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

/// Which preference properties moved in one call, so each signal fires at most
/// once and only for a value that changed.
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
    /// Points the backend at the store owner and adopts its saved block.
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

    /// Whether updates are announced when the window opens.
    fn set_notify_on_start(self: Pin<&mut Self>, value: bool) {
        self.write(PrefWrite::NotifyOnStart(value));
    }

    /// Whether the announcement also goes through the desktop service.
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

    /// Whether the Qt layer keeps an autostart entry for this app.
    fn set_start_with_session(self: Pin<&mut Self>, value: bool) {
        self.write(PrefWrite::StartWithSession(value));
    }

    /// How often to check for updates, in minutes.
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

    /// The local time a daily check runs, in minutes since midnight.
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

    /// Persists one write, then notifies the property that owns it.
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

    /// The block the store currently holds; `None` when no owner is attached or
    /// the owner cannot answer with a complete block.
    fn store_prefs(&self) -> Option<Prefs> {
        if self.owner.as_ptr().is_null() {
            return None;
        }
        decode_prefs(&qobject::installed_prefs(self.owner).to_string())
    }

    /// Writes the value into the cache, forwards it to the store and notifies.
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

    /// Takes the store block over the cache without writing anything.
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

    /// Emits the property signals for the fields that moved.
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

/// Sets the autostart error.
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

/// Checks the scheme file.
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
mod tests {

    use super::*;

    use kxbps_core::test_support::TempDir;

    #[test]
    fn the_default_block_matches_the_store() {
        // The backend is created before an owner exists, so its initial values must be the
        // ones the store would write.
        let store = Store::fresh();
        let backend = PrefsBackendRust::default();
        assert_eq!(backend.to_prefs(), store.prefs);
    }

    #[test]
    fn the_store_json_maps_onto_the_four_properties() {
        let prefs = Prefs {
            notify_on_start: false,
            desktop: true,
            appearance: Appearance::System,
            dismissed: "sig-42".to_string(),
            start_with_session: false,
            update_check_minutes: 360,
            schedule: CheckSchedule::Interval,
            daily_at: 8 * 60,
            last_check_at: 0,
            last_attempt_at: 0,
            notified_at: 0,
            reminded: String::new(),
            offered_restart_version: String::new(),
            log_timestamps: false,
            schema: 5,
        };
        let json = serde_json::to_string(&prefs).expect("serialise");
        assert!(json.contains("\"notifyOnStart\""));
        assert!(json.contains("\"desktop\""));
        assert!(json.contains("\"dismissed\""));
        assert!(json.contains("\"startWithSession\""));
        assert!(json.contains("\"logTimestamps\":false"));

        let mut backend = PrefsBackendRust::default();
        backend.set_from_prefs(decode_prefs(&json).expect("decode"));
        assert!(!backend.notify_on_start);
        assert!(backend.desktop_notifications);
        assert_eq!(backend.dismissed_version.to_string(), "sig-42");
        assert!(!backend.start_with_session);
        assert_eq!(backend.to_prefs(), prefs);
    }

    #[test]
    fn log_timestamps_round_trip_through_the_backend_block() {
        let mut prefs = Store::fresh().prefs;
        prefs.log_timestamps = true;
        let mut backend = PrefsBackendRust::default();
        backend.set_from_prefs(prefs);
        assert!(backend.log_timestamps);
        assert!(backend.to_prefs().log_timestamps);
    }

    #[test]
    fn appearance_defaults_to_system_and_round_trips() {
        let backend = PrefsBackendRust::default();
        assert_eq!(backend.appearance.to_string(), "system");
        assert_eq!(backend.to_prefs().appearance, Appearance::System);

        let mut prefs = Store::fresh().prefs;
        prefs.appearance = Appearance::Dark;
        let mut backend = PrefsBackendRust::default();
        backend.set_from_prefs(prefs);
        assert_eq!(backend.appearance.to_string(), "dark");
        assert_eq!(backend.to_prefs().appearance, Appearance::Dark);
    }

    #[test]
    fn an_unknown_stored_appearance_decodes_as_system() {
        let prefs = decode_prefs(
            r#"{"notifyOnStart":true,"desktop":true,"appearance":"sepia",
                "dismissed":"","startWithSession":true}"#,
        )
        .expect("decode");
        assert_eq!(prefs.appearance, Appearance::System);
        assert!(prefs.notify_on_start);
    }

    #[test]
    fn an_appearance_key_accepts_only_the_three_modes() {
        for (value, expected) in [
            ("system", Appearance::System),
            ("light", Appearance::Light),
            ("dark", Appearance::Dark),
        ] {
            let write = string_write(keys::APPEARANCE, value).expect("known key");
            assert_eq!(write.key(), keys::APPEARANCE);
            let mut prefs = Store::fresh().prefs;
            write.apply(&mut prefs);
            assert_eq!(prefs.appearance, expected);
        }
        assert!(string_write(keys::APPEARANCE, "sepia").is_none());
        assert!(string_write(keys::APPEARANCE, "").is_none());
    }

    #[test]
    fn changing_appearance_keeps_unrelated_preferences() {
        let mut prefs = Store::fresh().prefs;
        prefs.log_timestamps = true;
        let mut store = Store::fresh();
        store.prefs = prefs.clone();

        let write = string_write(keys::APPEARANCE, "light").expect("known key");
        assert!(apply_to_store_if_changed(&write, &mut store));
        assert_eq!(store.prefs.appearance, Appearance::Light);
        assert!(store.prefs.log_timestamps);
        assert_eq!(store.prefs.update_check_minutes, prefs.update_check_minutes);
        assert!(
            !apply_to_store_if_changed(&write, &mut store),
            "a second write changes nothing"
        );
    }

    #[test]
    fn a_missing_scheme_names_the_mode() {
        assert_eq!(appearance_error(true, "dark"), ("", ""));
        assert_eq!(
            appearance_error(false, "dark"),
            ("errorAppearanceSchemeMissing", "dark")
        );
    }

    #[test]
    fn a_bool_key_dispatches_to_its_own_field() {
        let mut prefs = Prefs {
            notify_on_start: true,
            desktop: false,
            appearance: Appearance::System,
            dismissed: String::new(),
            start_with_session: true,
            update_check_minutes: 360,
            schedule: CheckSchedule::Interval,
            daily_at: 8 * 60,
            last_check_at: 0,
            last_attempt_at: 0,
            notified_at: 0,
            reminded: String::new(),
            offered_restart_version: String::new(),
            log_timestamps: false,
            schema: 5,
        };
        let write = bool_write(keys::NOTIFY_ON_START, false).expect("known key");
        assert_eq!(write.key(), keys::NOTIFY_ON_START);
        write.apply(&mut prefs);
        assert!(!prefs.notify_on_start);
        assert!(!prefs.desktop, "the sibling bool is untouched");
        assert_eq!(prefs.dismissed, "", "the string is untouched");

        let write = bool_write(keys::DESKTOP, true).expect("known key");
        assert_eq!(write.key(), keys::DESKTOP);
        write.apply(&mut prefs);
        assert!(prefs.desktop);
        assert!(!prefs.notify_on_start);

        let write = bool_write(keys::LOG_TIMESTAMPS, true).expect("known key");
        assert_eq!(write.key(), keys::LOG_TIMESTAMPS);
        write.apply(&mut prefs);
        assert!(prefs.log_timestamps);
        assert!(!prefs.notify_on_start);
    }

    #[test]
    fn a_string_key_dispatches_to_its_own_field() {
        let mut prefs = Prefs {
            notify_on_start: true,
            desktop: false,
            appearance: Appearance::System,
            dismissed: String::new(),
            start_with_session: true,
            update_check_minutes: 360,
            schedule: CheckSchedule::Interval,
            daily_at: 8 * 60,
            last_check_at: 0,
            last_attempt_at: 0,
            notified_at: 0,
            reminded: String::new(),
            offered_restart_version: String::new(),
            log_timestamps: false,
            schema: 5,
        };
        let write = string_write(keys::DISMISSED, "sig-7").expect("known key");
        assert_eq!(write.key(), keys::DISMISSED);
        write.apply(&mut prefs);
        assert_eq!(prefs.dismissed, "sig-7");
        assert!(prefs.notify_on_start, "the bools are untouched");
        assert!(!prefs.desktop);
    }

    #[test]
    fn an_unknown_key_is_ignored() {
        // The caller returns before touching the store, so an unknown key
        // cannot cause a save.
        assert_eq!(bool_write("nope", true), None);
        assert_eq!(string_write("nope", "x"), None);
        // The two kinds are not interchangeable.
        assert_eq!(bool_write(keys::DISMISSED, true), None);
        assert_eq!(string_write(keys::NOTIFY_ON_START, "x"), None);
        assert_eq!(string_write(keys::DESKTOP, "x"), None);
    }

    #[test]
    fn writing_the_current_value_is_a_noop() {
        let prefs = Prefs {
            notify_on_start: true,
            desktop: false,
            appearance: Appearance::System,
            dismissed: String::new(),
            start_with_session: true,
            update_check_minutes: 360,
            schedule: CheckSchedule::Interval,
            daily_at: 8 * 60,
            last_check_at: 0,
            last_attempt_at: 0,
            notified_at: 0,
            reminded: String::new(),
            offered_restart_version: String::new(),
            log_timestamps: false,
            schema: 5,
        };
        assert!(
            bool_write(keys::NOTIFY_ON_START, true)
                .unwrap()
                .is_noop(&prefs)
        );
        assert!(bool_write(keys::DESKTOP, false).unwrap().is_noop(&prefs));
        assert!(string_write(keys::DISMISSED, "").unwrap().is_noop(&prefs));
        assert!(
            !bool_write(keys::NOTIFY_ON_START, false)
                .unwrap()
                .is_noop(&prefs)
        );
        assert!(!bool_write(keys::DESKTOP, true).unwrap().is_noop(&prefs));
        assert!(
            !string_write(keys::DISMISSED, "sig")
                .unwrap()
                .is_noop(&prefs)
        );
    }

    /// A preference block, for the decision tests.
    fn block(notify_on_start: bool, desktop: bool, dismissed: &str) -> Prefs {
        Prefs {
            notify_on_start,
            desktop,
            appearance: Appearance::System,
            dismissed: dismissed.to_string(),
            start_with_session: true,
            update_check_minutes: 360,
            schedule: CheckSchedule::Interval,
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

    #[test]
    fn an_int_key_dispatches_to_its_own_field() {
        let write = int_write(keys::UPDATE_CHECK_MINUTES, 180).expect("known key");
        assert_eq!(write.key(), keys::UPDATE_CHECK_MINUTES);
        assert_eq!(write.field(), Field::UpdateCheckMinutes);

        let mut prefs = block(true, true, "");
        write.apply(&mut prefs);
        assert_eq!(prefs.update_check_minutes, 180);
        assert!(prefs.notify_on_start, "the sibling values are untouched");
        assert!(prefs.start_with_session);

        // A negative number is not a duration: QML hands over an `int`.
        assert_eq!(int_write(keys::UPDATE_CHECK_MINUTES, -1), None);
        assert_eq!(int_write(keys::UPDATE_CHECK_MINUTES, i32::MIN), None);

        // The int key is not a bool or a string key, and vice versa.
        assert_eq!(bool_write(keys::UPDATE_CHECK_MINUTES, true), None);
        assert_eq!(string_write(keys::UPDATE_CHECK_MINUTES, "1"), None);
        assert_eq!(int_write(keys::NOTIFY_ON_START, 1), None);
    }

    #[test]
    fn the_interval_write_follows_the_store() {
        let mut store = Store::fresh();
        let cache = store.prefs.clone();
        let write = int_write(keys::UPDATE_CHECK_MINUTES, 60).expect("known key");

        // The store holds 360, the write asks for 60.
        assert_eq!(decide(&write, &cache, &store.prefs), Decision::Apply);
        assert!(apply_to_store_if_changed(&write, &mut store));
        assert_eq!(store.prefs.update_check_minutes, 60);

        // The same write again is a no-op while the cache shows the value.
        assert_eq!(decide(&write, &cache, &store.prefs), Decision::Adopt);
        assert!(!apply_to_store_if_changed(&write, &mut store));

        // A cache that already shows the write, with a store that moved
        // underneath it (reset), has to write again.
        let stale = cache.clone();
        store.reset();
        assert_eq!(decide(&write, &stale, &store.prefs), Decision::Apply);
    }

    #[test]
    fn every_property_maps_to_its_own_store_key() {
        // The key a property writes must decode back to the same field, so a
        // copy-paste between setters cannot silently persist to a neighbour.
        let writes = [
            PrefWrite::NotifyOnStart(false),
            PrefWrite::Desktop(true),
            PrefWrite::LogTimestamps(true),
            PrefWrite::Appearance(Appearance::Dark),
            PrefWrite::Dismissed("sig".to_string()),
            PrefWrite::StartWithSession(false),
        ];
        assert_eq!(writes[0].key(), "notifyOnStart");
        assert_eq!(writes[1].key(), "desktop");
        assert_eq!(writes[2].key(), "logTimestamps");
        assert_eq!(writes[3].key(), "appearance");
        assert_eq!(writes[4].key(), "dismissed");
        assert_eq!(writes[5].key(), "startWithSession");

        assert_eq!(writes[0].field(), Field::NotifyOnStart);
        assert_eq!(writes[1].field(), Field::Desktop);
        assert_eq!(writes[2].field(), Field::LogTimestamps);
        assert_eq!(writes[3].field(), Field::Appearance);
        assert_eq!(writes[4].field(), Field::Dismissed);
        assert_eq!(writes[5].field(), Field::StartWithSession);

        assert_eq!(bool_write(writes[0].key(), false), Some(writes[0].clone()));
        assert_eq!(bool_write(writes[1].key(), true), Some(writes[1].clone()));
        assert_eq!(bool_write(writes[2].key(), true), Some(writes[2].clone()));
        assert_eq!(
            string_write(writes[3].key(), "dark"),
            Some(writes[3].clone())
        );
        assert_eq!(
            string_write(writes[4].key(), "sig"),
            Some(writes[4].clone())
        );
        assert_eq!(bool_write(writes[5].key(), false), Some(writes[5].clone()));
    }

    #[test]
    fn a_failed_autostart_sync_keeps_the_requested_switch() {
        use std::fs;

        let dir = TempDir::new("autostart-pref");
        let path = dir.path().join(crate::autostart::ENTRY_NAME);
        fs::create_dir_all(&path).expect("block the entry");
        let mut store = Store::fresh();
        PrefWrite::StartWithSession(false).apply_to_store(&mut store);
        PrefWrite::StartWithSession(true).apply_to_store(&mut store);

        let (key, _) = crate::autostart::sync_error(true, Some(&path));
        assert_eq!(key, crate::autostart::ERROR_WRITE);
        assert!(
            store.prefs.start_with_session,
            "the request is kept when the file fails"
        );
    }

    #[test]
    fn a_store_that_moved_forces_the_write_through() {
        // Reset emptied the store while the cache still shows the dismissed signature: the
        // cache calls the write a no-op.
        let cache = block(true, false, "sig-A");
        let store = block(true, false, "");
        let write = string_write(keys::DISMISSED, "sig-A").expect("known key");
        assert!(write.is_noop(&cache), "the cache calls it a no-op");
        assert_eq!(decide(&write, &cache, &store), Decision::Apply);
    }

    #[test]
    fn a_store_that_already_holds_the_value_is_adopted_without_a_save() {
        // Another writer moved the store to the value QML is about to write,
        // and the cache is stale on another field: adopt, do not save.
        let cache = block(true, false, "");
        let store = block(true, false, "sig-A");
        let write = string_write(keys::DISMISSED, "sig-A").expect("known key");
        assert_eq!(decide(&write, &cache, &store), Decision::Adopt);
    }

    #[test]
    fn a_write_both_sides_agree_on_is_skipped() {
        let prefs = block(true, false, "sig-A");
        let write = string_write(keys::DISMISSED, "sig-A").expect("known key");
        assert_eq!(decide(&write, &prefs, &prefs), Decision::Skip);
    }

    #[test]
    fn a_store_that_already_holds_the_value_is_not_changed() {
        // This is the rule `InstalledBackend::setPrefBool|String` applies: the
        // `false` answers mean "do not save".
        let mut store = Store::fresh();
        let same = bool_write(keys::NOTIFY_ON_START, true).expect("known key");
        assert!(!apply_to_store_if_changed(&same, &mut store), "no save");

        let change = bool_write(keys::NOTIFY_ON_START, false).expect("known key");
        assert!(apply_to_store_if_changed(&change, &mut store), "save");
        assert!(!store.prefs.notify_on_start);
        assert!(
            !apply_to_store_if_changed(&change, &mut store),
            "a repeat is a no-op"
        );
    }

    #[test]
    fn four_writes_survive_a_store_round_trip() {
        let dir = TempDir::new("roundtrip");
        let mut store = Store::fresh();

        for write in [
            bool_write(keys::NOTIFY_ON_START, false).expect("known key"),
            bool_write(keys::DESKTOP, false).expect("known key"),
            string_write(keys::DISMISSED, "sig-42").expect("known key"),
            bool_write(keys::START_WITH_SESSION, false).expect("known key"),
        ] {
            assert!(
                !write.is_noop(&store.prefs),
                "the defaults hold another value"
            );
            write.apply_to_store(&mut store);
            assert!(write.is_noop(&store.prefs), "a repeat is a no-op");
        }
        store.save_at(dir.path()).expect("save");

        let loaded = Store::load_at(dir.path()).expect("load");
        let json = serde_json::to_string(&loaded.prefs).expect("serialise");
        let prefs = decode_prefs(&json).expect("decode");
        assert!(!prefs.notify_on_start);
        assert!(!prefs.desktop);
        assert_eq!(prefs.dismissed, "sig-42");
        assert!(!prefs.start_with_session);
    }

    #[test]
    fn a_time_write_leaves_the_schedule_and_an_interval_keeps_the_time() {
        let dir = TempDir::new("schedule-daily");
        let mut store = Store::fresh();
        PrefWrite::CheckSchedule("daily".to_string()).apply_to_store(&mut store);
        PrefWrite::DailyAt(195).apply_to_store(&mut store);
        store.save_at(dir.path()).expect("save");

        let mut loaded = Store::load_at(dir.path()).expect("load");
        assert_eq!(loaded.prefs.schedule, CheckSchedule::Daily);
        assert_eq!(loaded.prefs.daily_at, 195);

        PrefWrite::DailyAt(255).apply_to_store(&mut loaded);
        assert_eq!(loaded.prefs.schedule, CheckSchedule::Daily);
        assert_eq!(loaded.prefs.daily_at, 255);

        PrefWrite::CheckSchedule("interval".to_string()).apply_to_store(&mut loaded);
        assert_eq!(loaded.prefs.schedule, CheckSchedule::Interval);
        assert_eq!(loaded.prefs.daily_at, 255);

        PrefWrite::CheckSchedule("daily".to_string()).apply_to_store(&mut loaded);
        assert_eq!(loaded.prefs.schedule, CheckSchedule::Daily);
        assert_eq!(loaded.prefs.daily_at, 255);
    }

    #[test]
    fn a_broken_payload_is_not_a_preference_block() {
        assert_eq!(decode_prefs("not json"), None);
        assert_eq!(decode_prefs("{}"), None, "the stored fields are required");
        assert_eq!(decode_prefs("[]"), None);
    }
}
