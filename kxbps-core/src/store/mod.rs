// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop state kept as JSON files.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::engine::{Plan, apply_installed};
use crate::types::{
    DEFAULT_UPDATE_CHECK_MINUTES, Inst, InstalledMap, Prefs, QueueAction, QueueItem,
};
use crate::xbps::{InstalledPackage, UpdateEntry};

/// Default mirror, shared with the list.
pub use crate::mirrors::DEFAULT_MIRROR;

/// Directory created below the XDG data home.
const DATA_DIR: &str = "kxbps";
/// Data directory of the old name.
const LEGACY_DATA_DIR: &str = "khaxbps";
const QUEUE_FILE: &str = "queue.json";
const PREFS_FILE: &str = "prefs.json";
const MIRROR_FILE: &str = "mirror.json";
/// Files this module writes.
const STATE_FILES: [&str; 3] = [QUEUE_FILE, PREFS_FILE, MIRROR_FILE];

/// Failurs of the state files.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// No data directory can be found.
    #[error("cannot locate the data directory: XDG_DATA_HOME and HOME are unset")]
    NoDataDir,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// File exists, cannot be read.
    #[error("{path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

impl StoreError {
    /// Key QML turns into a sentence.
    pub fn key(&self) -> &'static str {
        match self {
            Self::NoDataDir => "errorStoreNoDataDir",
            Self::Io { .. } => "errorStoreWrite",
            Self::Read { .. } => "errorStoreFormat",
            Self::Json { .. } => "errorStoreFormat",
        }
    }

    /// Arguments for the sentence, in order.
    pub fn args(&self) -> Vec<String> {
        match self {
            Self::NoDataDir => Vec::new(),
            Self::Io { path, source } => vec![path.display().to_string(), source.to_string()],
            Self::Read { path, source } => vec![path.display().to_string(), source.to_string()],
            Self::Json { path, source } => vec![path.display().to_string(), source.to_string()],
        }
    }
}

/// On-disk shape of `mirror.json`.
#[derive(Serialize, serde::Deserialize)]
struct MirrorFile {
    url: String,
}

/// The UI state that is saved.
#[derive(Debug)]
pub struct Store {
    pub installed: InstalledMap,
    pub queue: Vec<QueueItem>,
    pub mirror: String,
    pub prefs: Prefs,
    /// Last index refresh, epoch milliseconds.
    pub synced_at: Option<i64>,
    /// Pending updates; memory-only, like `synced_at`.
    updates: Vec<UpdateEntry>,
    dirty: bool,
    /// Fist unreadable state file.
    problem: Option<StoreError>,
    /// Files not to replace.
    unpreserved: Vec<(&'static str, String)>,
}

/// Compares only the persisted fields.
impl PartialEq for Store {
    fn eq(&self, other: &Self) -> bool {
        self.installed == other.installed
            && self.queue == other.queue
            && self.mirror == other.mirror
            && self.prefs == other.prefs
    }
}

impl Eq for Store {}

/// Default preferences for a fresh store.
fn default_prefs() -> Prefs {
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

/// `$XDG_DATA_HOME/kxbps`, or the home fallback.
pub fn data_dir() -> Result<PathBuf, StoreError> {
    Ok(xdg_data_home()?.join(DATA_DIR))
}

/// The XDG data home, resolved once.
fn xdg_data_home() -> Result<PathBuf, StoreError> {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME") {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return Ok(dir);
        }
    }
    let home = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .ok_or(StoreError::NoDataDir)?;
    Ok(PathBuf::from(home).join(".local").join("share"))
}

/// Old `khaxbps` directory, if any.
fn legacy_data_dir() -> Option<PathBuf> {
    xdg_data_home().ok().map(|dir| dir.join(LEGACY_DATA_DIR))
}

impl Store {
    /// An empty store; xbps fills it.
    pub fn fresh() -> Self {
        Store {
            installed: InstalledMap::new(),
            updates: Vec::new(),
            queue: Vec::new(),
            mirror: DEFAULT_MIRROR.to_string(),
            prefs: default_prefs(),
            synced_at: None,
            dirty: false,
            problem: None,
            unpreserved: Vec::new(),
        }
    }

    /// Loads the store from disk.
    pub fn load() -> Result<Self, StoreError> {
        let dir = data_dir()?;
        // `load_at` creates the directory first.
        migrate_legacy(&dir);
        Self::load_at(&dir)
    }

    /// Loads the store from dir.
    pub fn load_at(dir: &Path) -> Result<Self, StoreError> {
        ensure_dir(dir)?;
        let mut store = Store::fresh();

        match read_state(dir, QUEUE_FILE) {
            Read::Missing => {}
            Read::Value(queue) => store.queue = queue,
            Read::Broken {
                problem,
                unpreserved,
            } => store.record(QUEUE_FILE, problem, unpreserved),
        }
        match read_state(dir, PREFS_FILE) {
            Read::Missing => {}
            Read::Value(prefs) => {
                store.prefs = prefs;
                let mut migrated = false;
                if store.prefs.schema < 2 {
                    // Version 2 turns desktop notifications on.
                    store.prefs.desktop = true;
                    migrated = true;
                }
                if store.prefs.schema < 4 {
                    // Version 4 re-offers sets marked delivered.
                    store.prefs.dismissed = String::new();
                    migrated = true;
                }
                if store.prefs.schema < 5 {
                    // Version 5 splits the notification switch.
                    if !store.prefs.notify_on_start {
                        store.prefs.desktop = false;
                    }
                    migrated = true;
                }
                if migrated {
                    store.prefs.schema = 5;
                    if let Err(error) = write_json(dir, PREFS_FILE, &store.prefs) {
                        store.record(PREFS_FILE, error, None);
                    }
                }
            }
            Read::Broken {
                problem,
                unpreserved,
            } => store.record(PREFS_FILE, problem, unpreserved),
        }
        match read_state(dir, MIRROR_FILE) {
            Read::Missing => {}
            Read::Value(MirrorFile { url }) if url.is_empty() => {}
            Read::Value(MirrorFile { url }) => store.mirror = url,
            Read::Broken {
                problem,
                unpreserved,
            } => store.record(MIRROR_FILE, problem, unpreserved),
        }

        store.dirty = false;
        Ok(store)
    }

    /// First problem and blocked files.
    fn record(&mut self, file: &'static str, problem: StoreError, unpreserved: Option<String>) {
        if self.problem.is_none() {
            self.problem = Some(problem);
        }
        if let Some(reason) = unpreserved {
            self.unpreserved.push((file, reason));
        }
    }

    /// Load problem for the window.
    pub fn take_problem(&mut self) -> Option<StoreError> {
        self.problem.take()
    }

    /// Whether the file is blocked.
    fn blocked(&self, file: &str) -> bool {
        self.unpreserved.iter().any(|(name, _)| *name == file)
    }

    /// Saves every state file.
    pub fn save(&mut self) -> Result<(), StoreError> {
        self.save_at(&data_dir()?)
    }

    /// Saves every file into dir, atomically.
    pub fn save_at(&mut self, dir: &Path) -> Result<(), StoreError> {
        ensure_dir(dir)?;
        let refusal = self
            .unpreserved
            .first()
            .map(|(file, reason)| StoreError::Io {
                path: dir.join(file),
                source: std::io::Error::other(reason.clone()),
            });
        if !self.blocked(QUEUE_FILE) {
            write_json(dir, QUEUE_FILE, &self.queue)?;
        }
        if !self.blocked(PREFS_FILE) {
            write_json(dir, PREFS_FILE, &self.prefs)?;
        }
        if !self.blocked(MIRROR_FILE) {
            write_json(
                dir,
                MIRROR_FILE,
                &MirrorFile {
                    url: self.mirror.clone(),
                },
            )?;
        }
        if let Some(error) = refusal {
            return Err(error);
        }
        self.dirty = false;
        Ok(())
    }

    /// Whether unsavved changes are waiting.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Queues `action`, or removes the same one.
    pub fn toggle_queue(&mut self, name: &str, action: QueueAction) {
        let already = self
            .queue
            .iter()
            .any(|item| item.name == name && item.action == action);
        self.queue.retain(|item| item.name != name);
        if !already {
            self.queue.push(QueueItem {
                name: name.to_string(),
                action,
                source: None,
            });
        }
        self.dirty = true;
    }

    /// Queues a local file; copied on apply.
    pub fn queue_local_install(&mut self, name: &str, source: PathBuf) {
        self.queue.retain(|item| item.name != name);
        self.queue.push(QueueItem {
            name: name.to_owned(),
            action: QueueAction::Install,
            source: Some(source),
        });
        self.dirty = true;
    }

    /// Drops every queued operation.
    pub fn clear_queue(&mut self) {
        self.queue.clear();
        self.dirty = true;
    }

    /// Droops whatever is queued for `name`.
    pub fn remove_queued(&mut self, name: &str) {
        self.queue.retain(|item| item.name != name);
        self.dirty = true;
    }

    /// Selects the mirror for the next run.
    pub fn set_mirror(&mut self, url: &str) {
        self.mirror = url.to_string();
        self.dirty = true;
    }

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

    /// Toggles hold; faalse when not installed.
    pub fn toggle_hold(&mut self, name: &str) -> bool {
        let Some(inst) = self.installed.get_mut(name) else {
            return false;
        };
        inst.held = !inst.held;
        let held = inst.held;
        self.dirty = true;
        held
    }

    /// Applies a finished transaction.
    pub fn apply_plan(&mut self, plan: &Plan, now: i64) {
        if plan.items.is_empty() {
            return;
        }
        self.installed = apply_installed(&self.installed, &plan.items, now);
        let applied: HashSet<&str> = plan.items.iter().map(|item| item.name.as_str()).collect();
        self.queue
            .retain(|item| !applied.contains(item.name.as_str()));
        // Applied updates leave the pending list.
        crate::engine::drop_applied_updates(&mut self.updates, &plan.items);
        self.synced_at = Some(now);
        self.dirty = true;
    }

    /// Clears everything but appearance and desktop.
    pub fn reset(&mut self) {
        self.installed.clear();
        self.updates.clear();
        self.queue.clear();
        self.mirror = DEFAULT_MIRROR.to_string();
        // Appearance and desktop survive.
        self.prefs = Prefs {
            desktop: self.prefs.desktop,
            appearance: self.prefs.appearance,
            ..default_prefs()
        };
        self.synced_at = None;
        self.dirty = true;
    }

    /// Replaces the package list from xbps.
    pub fn apply_snapshot(
        &mut self,
        records: &[InstalledPackage],
        explicit: &[String],
        held: &[String],
        updates: Vec<UpdateEntry>,
    ) {
        let at = |name: &str| self.installed.get(name).map_or(0, |inst| inst.at);
        self.installed = installed_map(records, explicit, held, &at);
        self.updates = updates;
        self.dirty = true;
    }

    /// The updates xbps reported for the system.
    pub fn pending_updates(&self) -> &[UpdateEntry] {
        &self.updates
    }

    /// Replaces the pending updates from a check.
    pub fn replace_updates(&mut self, updates: Vec<UpdateEntry>) {
        self.updates = updates;
        self.dirty = true;
    }

    /// The pending update of `name`.
    pub fn update_of(&self, name: &str) -> Option<&UpdateEntry> {
        self.updates.iter().find(|entry| entry.name == name)
    }
}

/// Builds the map from a snapshot.
pub fn installed_map(
    records: &[InstalledPackage],
    explicit: &[String],
    held: &[String],
    at: &dyn Fn(&str) -> i64,
) -> InstalledMap {
    let explicit: HashSet<&str> = explicit.iter().map(String::as_str).collect();
    let held: HashSet<&str> = held.iter().map(String::as_str).collect();
    records
        .iter()
        .map(|package| {
            (
                package.name.clone(),
                Inst {
                    version: package.version.clone(),
                    state: package.state,
                    explicit: explicit.contains(package.name.as_str()),
                    held: held.contains(package.name.as_str()),
                    at: at(&package.name),
                },
            )
        })
        .collect()
}

/// Movees old state files into place.
fn migrate_legacy(new_dir: &Path) {
    let Some(old_dir) = legacy_data_dir() else {
        return;
    };
    migrate_legacy_at(new_dir, &old_dir);
}

/// [`migrate_legacy`] with explicit directories.
fn migrate_legacy_at(new_dir: &Path, old_dir: &Path) {
    // An exising new directory is kept.
    if !old_dir.is_dir() || new_dir.exists() {
        return;
    }
    if ensure_dir(new_dir).is_err() {
        return;
    }
    for file in STATE_FILES {
        let from = old_dir.join(file);
        let to = new_dir.join(file);
        if from.is_file() && fs::copy(&from, &to).is_ok() {
            let _ = fs::remove_file(&from);
        }
    }
}

/// Creates `dir` private, mode 0700.
pub(crate) fn ensure_dir(dir: &Path) -> Result<(), StoreError> {
    if !dir.is_dir() {
        fs::create_dir_all(dir).map_err(|source| StoreError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|source| StoreError::Io {
        path: dir.to_path_buf(),
        source,
    })
}

/// What one state file held.
enum Read<T> {
    /// No file; the default applies.
    Missing,
    /// The file parsed.
    Value(T),
    /// The file was not usabe.
    Broken {
        /// Prblem for the window.
        problem: StoreError,
        /// Copy failure reason.
        unpreserved: Option<String>,
    },
}

/// Reads a state file.
fn read_state<T: DeserializeOwned>(dir: &Path, file: &str) -> Read<T> {
    let path = dir.join(file);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Read::Missing,
        Err(source) => {
            let reason = source.to_string();
            return Read::Broken {
                problem: StoreError::Read { path, source },
                unpreserved: Some(reason),
            };
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Read::Value(value),
        Err(source) => Read::Broken {
            problem: StoreError::Json {
                path: path.clone(),
                source,
            },
            unpreserved: preserve(dir, file, &bytes).err(),
        },
    }
}

/// Copiees bytes aside.
fn preserve(dir: &Path, file: &str, bytes: &[u8]) -> Result<(), String> {
    #[cfg(test)]
    if preserve_fails() {
        return Err(String::from("injected recovery failure"));
    }
    let mut suffix = 0u32;
    loop {
        let name = match suffix {
            0 => format!("{file}.broken"),
            n => format!("{file}.broken.{n}"),
        };
        let path = dir.join(name);
        let opened = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);
        match opened {
            Ok(mut handle) => {
                return match handle.write_all(bytes).and_then(|()| handle.sync_all()) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        let _ = fs::remove_file(&path);
                        Err(error.to_string())
                    }
                };
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => suffix += 1,
            Err(error) => return Err(error.to_string()),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Forces the copy to fail.
    static PRESERVE_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn preserve_fails() -> bool {
    PRESERVE_FAILS.with(std::cell::Cell::get)
}

pub(crate) fn write_json<T: Serialize>(
    dir: &Path,
    file: &str,
    value: &T,
) -> Result<(), StoreError> {
    let path = dir.join(file);
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|source| StoreError::Json {
        path: path.clone(),
        source,
    })?;
    bytes.push(b'\n');
    write_atomic(&path, &bytes)
}

/// Atomic write through a temporary file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);

    let result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        sync_dir(path.parent().unwrap_or_else(|| Path::new(".")))
    })();

    result.map_err(|source| {
        let _ = fs::remove_file(&tmp);
        StoreError::Io {
            path: path.to_path_buf(),
            source,
        }
    })
}

/// Makes renames survive a crash.
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests;
