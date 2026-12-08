// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Domain types shared by every KXbps layer.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;

use crate::xbps::InstallState;

/// One entry of the installed-package database (`xbps-query -l`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Inst {
    pub version: String,
    /// The state xbps printed.
    pub state: InstallState,
    /// Installed on purpose rather than pulled in as a dependency.
    pub explicit: bool,
    /// Pinned by the user, so updates must not touch it.
    pub held: bool,
    /// Install timestamp, Unix epoch milliseconds.
    pub at: i64,
}

/// Installed packages keyed by package name.
pub type InstalledMap = HashMap<String, Inst>;

/// Which optional repositories are enabled (`/etc/xbps.d` config files).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Repos {
    pub nonfree: bool,
    pub multilib: bool,
    pub debug: bool,
}

/// Operation the user queued for a package.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum QueueAction {
    Install,
    Remove,
    Update,
    Reinstall,
}

/// A queued operation, before it is resolved into a [`PlanItem`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct QueueItem {
    pub name: String,
    pub action: QueueAction,
    /// The `.xbps` file this item installs from, when it is not a repository
    /// package. Absent in every file written before local installs existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<std::path::PathBuf>,
}

/// Operation a planned transaction will perform on one package.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum PlanAction {
    Install,
    Remove,
    Update,
    Reinstall,
}

/// Why a package ended up in the transaction plan.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum PlanReason {
    /// The user asked for it.
    Requested,
    /// Pulled in to satisfy a dependency.
    Dependency,
    /// Removed because nothing depends on it any more.
    Reverse,
    /// Removed because it is orphaned.
    Orphan,
}

/// One resolved step of a transaction plan.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlanItem {
    pub name: String,
    pub action: PlanAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub reason: PlanReason,
    pub download: u64,
    pub size: u64,
}

/// A package that cannot be removed because other packages need it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Blocked {
    pub name: String,
    pub needed_by: Vec<String>,
}

/// Top-level view of the main window.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum ViewId {
    Packages,
    Query,
    Mirrors,
}

/// Package-list filter chips.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum ListFilter {
    All,
    Installed,
    Updates,
    Explicit,
    Orphans,
    Held,
    Queued,
}

/// Currently open modal dialog. Tagged by `kind` because QML switches on
/// `dialog.kind`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DialogState {
    /// Confirm a transaction plan before running it.
    Plan {
        title: String,
        items: Vec<PlanItem>,
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Removal refused because other packages depend on the selection.
    Blocked {
        blocked: Vec<Blocked>,
        names: Vec<String>,
    },
    About,
    Reset,
    Job,
}

/// How the update check is scheduled.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CheckSchedule {
    /// Every `update_check_minutes`.
    #[default]
    Interval,
    /// Once a day at `daily_at`.
    Daily,
    /// Only when the user asks.
    Manual,
}

/// How the application picks its colour scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    /// Follow the desktop and its changes.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// The key `prefs.json` stores.
    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Reads a key; unknown means System.
    pub fn of(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
}

impl Serialize for Appearance {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.key())
    }
}

impl<'de> Deserialize<'de> for Appearance {
    /// Unknown values mean System.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::of(&String::deserialize(deserializer)?))
    }
}

/// User preferences persisted across sessions.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Prefs {
    /// Applies to the start-up check only; in-session checks announce anyway.
    pub notify_on_start: bool,
    pub desktop: bool,
    /// System, Light or Dark.
    #[serde(default)]
    pub appearance: Appearance,
    /// Show log timestamps.
    #[serde(default)]
    pub log_timestamps: bool,
    /// Dismissed notification key, empty when nothing was dismissed.
    #[serde(default)]
    pub dismissed: String,
    /// Autostart in `~/.config/autostart`, managed by the Qt layer. Defaults to
    /// `true` so older `prefs.json` files start with the notifier on.
    #[serde(default = "default_start_with_session")]
    pub start_with_session: bool,
    /// Update check interval in minutes, always one of [`UPDATE_INTERVALS`]
    /// because [`normalize_interval`] runs on load.
    #[serde(default = "default_update_check_minutes")]
    pub update_check_minutes: u32,
    /// How the check is scheduled; an older file reads as an interval.
    #[serde(default)]
    pub schedule: CheckSchedule,
    /// The local time a daily check runs, in minutes since midnight.
    #[serde(default = "default_daily_at")]
    pub daily_at: u32,
    /// Last successful update check, epoch milliseconds; `0` means never.
    #[serde(default)]
    pub last_check_at: i64,
    /// Last check that started, successful or not; `0` means never.
    #[serde(default)]
    pub last_attempt_at: i64,
    /// First announcement of the current set, epoch milliseconds; `0` means
    /// never. The reminder and the 24 h cap between announcements count from it.
    #[serde(default)]
    pub notified_at: i64,
    /// Update signature the reminder was delivered for, empty when none.
    #[serde(default)]
    pub reminded: String,
    /// The installed version the restart prompt was answered for, empty when none.
    #[serde(default)]
    pub offered_restart_version: String,
    /// `5` means `desktop` is the single notification switch and the reminder
    /// bookkeeping exists.
    #[serde(default)]
    pub schema: u32,
}

/// The default of [`Prefs::start_with_session`]: on.
fn default_start_with_session() -> bool {
    true
}

/// The intervals the settings page offers, in minutes.
pub const UPDATE_INTERVALS: [u32; 6] = [30, 60, 180, 360, 720, 1440];

/// The default of [`Prefs::daily_at`]: 08:00.
fn default_daily_at() -> u32 {
    8 * 60
}

/// `minutes` when it is a time of day, otherwise 08:00.
pub fn normalize_daily_at(minutes: u32) -> u32 {
    if minutes < 24 * 60 {
        minutes
    } else {
        default_daily_at()
    }
}

/// The default of [`Prefs::update_check_minutes`]: six hours.
fn default_update_check_minutes() -> u32 {
    DEFAULT_UPDATE_CHECK_MINUTES
}

/// Six hours.
pub const DEFAULT_UPDATE_CHECK_MINUTES: u32 = 360;

/// `minutes` when it is one of [`UPDATE_INTERVALS`], otherwise the default.
/// Applied on load and on write so the timer never holds an unlisted value.
pub fn normalize_interval(minutes: u32) -> u32 {
    if UPDATE_INTERVALS.contains(&minutes) {
        minutes
    } else {
        DEFAULT_UPDATE_CHECK_MINUTES
    }
}

/// Result of the last mirror latency probe.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum ProbeState {
    Idle,
    Running,
    Ok { ms: u64 },
    Fail { error: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefs_block_without_the_new_key_starts_with_autostart_on() {
        // A file without `startWithSession` reads as on; the older optional
        // fields must not fail the block.
        let prefs: Prefs =
            serde_json::from_str(r#"{"notifyOnStart":false,"desktop":true,"dismissed":"7"}"#)
                .expect("the old block still reads");
        assert!(prefs.start_with_session);
        assert!(!prefs.notify_on_start);
        assert!(prefs.desktop);

        let stored: Prefs = serde_json::from_str(r#"{"notifyOnStart":true,"desktop":false}"#)
            .expect("the minimal block reads");
        assert!(stored.start_with_session);
        assert_eq!(stored.dismissed, "");
    }

    #[test]
    fn a_prefs_block_without_the_interval_keys_checks_every_six_hours() {
        // A file without either key reads as six hours, never checked.
        let prefs: Prefs = serde_json::from_str(
            r#"{"notifyOnStart":true,"desktop":true,"dismissed":"","startWithSession":true}"#,
        )
        .expect("the old block still reads");
        assert_eq!(prefs.update_check_minutes, 360);
        assert_eq!(prefs.last_check_at, 0);
    }

    #[test]
    fn an_old_prefs_block_checks_on_an_interval_at_eight() {
        let prefs: Prefs = serde_json::from_str(
            r#"{"notifyOnStart":true,"desktop":true,"dismissed":"","startWithSession":true}"#,
        )
        .expect("the old block still reads");
        assert_eq!(prefs.schedule, CheckSchedule::Interval);
        assert_eq!(prefs.daily_at, 8 * 60);
        assert_eq!(prefs.last_attempt_at, 0);
    }

    #[test]
    fn the_daily_time_is_a_time_of_day() {
        assert_eq!(normalize_daily_at(0), 0);
        assert_eq!(normalize_daily_at(1439), 1439);
        assert_eq!(normalize_daily_at(1440), 8 * 60);
        assert_eq!(normalize_daily_at(u32::MAX), 8 * 60);
    }

    #[test]
    fn the_schedule_and_the_daily_time_survive_the_round_trip() {
        let mut prefs: Prefs = serde_json::from_str(
            r#"{"notifyOnStart":true,"desktop":true,"dismissed":"","startWithSession":true}"#,
        )
        .expect("block");
        prefs.schedule = CheckSchedule::Daily;
        prefs.daily_at = 7 * 60 + 30;
        prefs.last_attempt_at = 123;

        let json = serde_json::to_string(&prefs).expect("serialise");

        assert!(json.contains("\"schedule\":\"daily\""));
        assert!(json.contains("\"dailyAt\":450"));
        assert!(json.contains("\"lastAttemptAt\":123"));
        assert_eq!(serde_json::from_str::<Prefs>(&json).expect("decode"), prefs);
    }

    #[test]
    fn the_interval_is_one_of_the_offered_values() {
        assert_eq!(UPDATE_INTERVALS, [30, 60, 180, 360, 720, 1440]);
        for minutes in UPDATE_INTERVALS {
            assert_eq!(normalize_interval(minutes), minutes, "{minutes} is offered");
        }
        // Values outside the list fall back to the default.
        for minutes in [0, 45, 361, 1441, u32::MAX] {
            assert_eq!(normalize_interval(minutes), 360, "{minutes} is not offered");
        }
    }

    #[test]
    fn the_interval_and_the_last_check_survive_the_round_trip() {
        let prefs = Prefs {
            notify_on_start: true,
            desktop: false,
            appearance: Appearance::System,
            dismissed: String::new(),
            start_with_session: false,
            update_check_minutes: 180,
            schedule: CheckSchedule::Interval,
            daily_at: 8 * 60,
            last_check_at: 1_700_000_000_000,
            last_attempt_at: 0,
            notified_at: 1_700_000_100_000,
            reminded: "sig-a".to_string(),
            offered_restart_version: String::new(),
            log_timestamps: false,
            schema: 5,
        };
        let json = serde_json::to_string(&prefs).expect("serialise");
        assert!(json.contains("\"updateCheckMinutes\":180"));
        assert!(json.contains("\"lastCheckAt\":1700000000000"));
        assert!(json.contains("\"notifiedAt\":1700000100000"));
        assert!(json.contains("\"reminded\":\"sig-a\""));
        assert_eq!(serde_json::from_str::<Prefs>(&json).expect("decode"), prefs);
    }

    #[test]
    fn the_announcement_bookkeeping_defaults_to_empty_for_older_files() {
        // A prefs file written before the reminder existed has neither key.
        let prefs: Prefs = serde_json::from_str(
            r#"{"notifyOnStart":true,"desktop":true,"dismissed":"s","startWithSession":true}"#,
        )
        .expect("decode an older file");
        assert_eq!(prefs.notified_at, 0);
        assert!(prefs.reminded.is_empty());
    }

    #[test]
    fn log_timestamps_default_off_for_older_files() {
        let prefs: Prefs = serde_json::from_str(
            r#"{"notifyOnStart":true,"desktop":true,"dismissed":"","startWithSession":true}"#,
        )
        .expect("decode an older file");
        assert!(!prefs.log_timestamps);
    }

    #[test]
    fn appearance_defaults_to_system_for_older_files() {
        let prefs: Prefs = serde_json::from_str(
            r#"{"notifyOnStart":true,"desktop":true,"dismissed":"","startWithSession":true}"#,
        )
        .expect("decode an older file");
        assert_eq!(prefs.appearance, Appearance::System);
    }

    #[test]
    fn an_unknown_appearance_falls_back_to_system_and_keeps_the_rest() {
        let prefs: Prefs = serde_json::from_str(
            r#"{"notifyOnStart":false,"desktop":true,"appearance":"sepia",
                "startWithSession":false,"updateCheckMinutes":180}"#,
        )
        .expect("decode a file with an unknown value");
        assert_eq!(prefs.appearance, Appearance::System);
        assert!(!prefs.notify_on_start);
        assert_eq!(prefs.update_check_minutes, 180);
    }

    #[test]
    fn appearance_keys_round_trip() {
        for (appearance, key) in [
            (Appearance::System, "system"),
            (Appearance::Light, "light"),
            (Appearance::Dark, "dark"),
        ] {
            let json = serde_json::to_string(&appearance).expect("serialise");
            assert_eq!(json, format!("\"{key}\""));
            assert_eq!(Appearance::of(key), appearance);
        }
    }

    #[test]
    fn an_autostart_turned_off_survives_the_round_trip() {
        let prefs = Prefs {
            notify_on_start: true,
            desktop: false,
            appearance: Appearance::System,
            dismissed: String::new(),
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
        assert!(json.contains("\"startWithSession\":false"));
        assert_eq!(serde_json::from_str::<Prefs>(&json).expect("decode"), prefs);
    }
}
