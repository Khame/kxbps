// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Persistent desktop state: the installed set, the transaction queue, the selected mirror
//! and the user preferences, kept as JSON files under the XDG data home.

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

/// Mirror used until the user picks another one; defined once in
/// [`crate::mirrors`] so the store and the list cannot disagree.
pub use crate::mirrors::DEFAULT_MIRROR;

/// Directory created below the XDG data home.
const DATA_DIR: &str = "kxbps";
/// Directory used by versions before the `kxbps` rename; [`migrate_legacy`]
/// moves the state files out of it.
const LEGACY_DATA_DIR: &str = "khaxbps";
const QUEUE_FILE: &str = "queue.json";
const PREFS_FILE: &str = "prefs.json";
const MIRROR_FILE: &str = "mirror.json";
/// The state files this module owns; the installed set comes from xbps instead.
const STATE_FILES: [&str; 3] = [QUEUE_FILE, PREFS_FILE, MIRROR_FILE];

/// Failures of the state files.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Neither `XDG_DATA_HOME` nor `HOME` is set, so there is nowhere to persist
    /// to.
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
    /// The i18n key the window maps to a sentence; the `Display` text names
    /// paths and OS errors, which a catalog cannot carry.
    pub fn key(&self) -> &'static str {
        match self {
            Self::NoDataDir => "errorStoreNoDataDir",
            Self::Io { .. } => "errorStoreWrite",
            Self::Read { .. } => "errorStoreFormat",
            Self::Json { .. } => "errorStoreFormat",
        }
    }

    /// The arguments of the translated sentence, in `%1…` order; a write or
    /// format error names the file and the reason.
    pub fn args(&self) -> Vec<String> {
        match self {
            Self::NoDataDir => Vec::new(),
            Self::Io { path, source } => vec![path.display().to_string(), source.to_string()],
            Self::Read { path, source } => vec![path.display().to_string(), source.to_string()],
            Self::Json { path, source } => vec![path.display().to_string(), source.to_string()],
        }
    }
}

/// On-disk shape of `mirror.json`; an object so it can grow without a format break.
#[derive(Serialize, serde::Deserialize)]
struct MirrorFile {
    url: String,
}

/// The persisted slice of the UI state; the installed set is a cache of what
/// xbps last reported, never a source of truth.
#[derive(Debug)]
pub struct Store {
    pub installed: InstalledMap,
    pub queue: Vec<QueueItem>,
    pub mirror: String,
    pub prefs: Prefs,
    /// When the repository index was last refreshed, epoch milliseconds.
    /// Memory-only, like the web app's `syncedAt`.
    pub synced_at: Option<i64>,
    /// The pending updates xbps reported; memory-only, like `synced_at`.
    updates: Vec<UpdateEntry>,
    dirty: bool,
    /// First unreadable state file.
    problem: Option<StoreError>,
    /// Files not to replace.
    unpreserved: Vec<(&'static str, String)>,
}

/// Equality over the persisted concerns only; transient and bookkeeping fields
/// are excluded so a round-trip test can compare loaded and saved stores.
impl PartialEq for Store {
    fn eq(&self, other: &Self) -> bool {
        self.installed == other.installed
            && self.queue == other.queue
            && self.mirror == other.mirror
            && self.prefs == other.prefs
    }
}

impl Eq for Store {}

/// The web app's default preferences (`store.ts`, initial state).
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

/// `$XDG_DATA_HOME/kxbps`, or `$HOME/.local/share/kxbps` when the variable is
/// unset, empty or relative (the XDG spec says to ignore relative paths).
pub fn data_dir() -> Result<PathBuf, StoreError> {
    Ok(xdg_data_home()?.join(DATA_DIR))
}

/// The XDG data home, resolved once for both the current and the legacy
/// directory so they cannot disagree about where to look.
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

/// The pre-rename `khaxbps` data directory, resolved through the same XDG rules
/// as [`data_dir`]; `None` when there is no data home.
fn legacy_data_dir() -> Option<PathBuf> {
    xdg_data_home().ok().map(|dir| dir.join(LEGACY_DATA_DIR))
}

impl Store {
    /// An empty store: nothing is installed until xbps says so.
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

    /// Loads the store from the XDG data directory.
    pub fn load() -> Result<Self, StoreError> {
        let dir = data_dir()?;
        // `load_at` creates the directory, so its existence check never fires.
        migrate_legacy(&dir);
        Self::load_at(&dir)
    }

    /// Loads the store from `dir`, creating it if needed. The installed set
    /// starts empty and the Qt layer fills it from xbps right after this.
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
                    // Version 1 kept the desktop switch off; version 2 defaults it on.
                    store.prefs.desktop = true;
                    migrated = true;
                }
                if store.prefs.schema < 4 {
                    // Version 4 clears the delivered marker: sets marked without a
                    // popup ever appearing are offered once more.
                    store.prefs.dismissed = String::new();
                    migrated = true;
                }
                if store.prefs.schema < 5 {
                    // Version 5 mirrors `notifyOnStart` into `desktop`: while it was
                    // the only switch, an off value also turned the popups off.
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

    /// Writes every concern to the XDG data directory.
    pub fn save(&mut self) -> Result<(), StoreError> {
        self.save_at(&data_dir()?)
    }

    /// Writes every concern to `dir`, creating it if needed; each file is
    /// replaced atomically, so a halfway failure leaves no half-written file.
    /// Unpreserved files are left alone.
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

    /// Whether a change since the last save is still waiting to be written.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Queues `action` for `name`, or unqueues it when already queued with the
    /// same action.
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

    /// Queues a local install; `source` is the user's file, copied when the plan
    /// is applied.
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

    /// Drops the queued operation for `name`, whichever action it had.
    pub fn remove_queued(&mut self, name: &str) {
        self.queue.retain(|item| item.name != name);
        self.dirty = true;
    }

    /// Selects the mirror the next transaction and probe use.
    pub fn set_mirror(&mut self, url: &str) {
        self.mirror = url.to_string();
        self.dirty = true;
    }

    /// Replaces the whole preference block.
    pub fn set_prefs(&mut self, prefs: Prefs) {
        self.prefs = prefs;
        self.dirty = true;
    }

    /// Whether updates should be announced when the window opens; the
    /// start-time switch in Settings gates it, a running check announces anyway.
    pub fn set_pref_notify_on_start(&mut self, on: bool) {
        self.prefs.notify_on_start = on;
        self.dirty = true;
    }

    /// Whether the announcement should also go through the desktop
    /// notification service.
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

    /// The dismissed update signature.
    pub fn set_pref_dismissed_version(&mut self, signature: &str) {
        self.prefs.dismissed = signature.to_string();
        self.dirty = true;
    }

    /// Whether the app starts with the session.
    pub fn set_pref_start_with_session(&mut self, on: bool) {
        self.prefs.start_with_session = on;
        self.dirty = true;
    }

    /// How often to check for updates, in minutes, returning whether the stored
    /// value changed. The value is normalized first, so `45` stores the default.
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

    /// The local time a daily check runs, in minutes since midnight.
    pub fn set_pref_daily_at(&mut self, minutes: u32) -> bool {
        let minutes = crate::types::normalize_daily_at(minutes);
        if self.prefs.daily_at == minutes {
            return false;
        }
        self.prefs.daily_at = minutes;
        self.dirty = true;
        true
    }

    /// When the last check started, successful or not; `0` means never.
    pub fn set_pref_last_attempt_at(&mut self, at: i64) -> bool {
        if self.prefs.last_attempt_at == at {
            return false;
        }
        self.prefs.last_attempt_at = at;
        self.dirty = true;
        true
    }

    /// The installed version the restart prompt was answered for.
    pub fn set_pref_offered_restart_version(&mut self, version: &str) -> bool {
        if self.prefs.offered_restart_version == version {
            return false;
        }
        self.prefs.offered_restart_version = version.to_owned();
        self.dirty = true;
        true
    }

    /// When the last update check succeeded, in epoch milliseconds; `0` means
    /// never. Returns whether the stored value changed.
    pub fn set_pref_last_check_at(&mut self, at: i64) -> bool {
        if self.prefs.last_check_at == at {
            return false;
        }
        self.prefs.last_check_at = at;
        self.dirty = true;
        true
    }

    /// When the current set was first announced, in epoch milliseconds; the
    /// reminder and the 24 h cap are measured from it. Returns changed.
    pub fn set_pref_notified_at(&mut self, at: i64) -> bool {
        if self.prefs.notified_at == at {
            return false;
        }
        self.prefs.notified_at = at;
        self.dirty = true;
        true
    }

    /// The set the one reminder went out for; a set matching it is never
    /// reminded again. Returns whether the stored value changed.
    pub fn set_pref_reminded_version(&mut self, signature: &str) -> bool {
        if self.prefs.reminded == signature {
            return false;
        }
        signature.clone_into(&mut self.prefs.reminded);
        self.dirty = true;
        true
    }

    /// Pins or unpins an installed package, returning whether it is now held;
    /// returns `false` for a package that is not installed.
    pub fn toggle_hold(&mut self, name: &str) -> bool {
        let Some(inst) = self.installed.get_mut(name) else {
            return false;
        };
        inst.held = !inst.held;
        let held = inst.held;
        self.dirty = true;
        held
    }

    /// Applies a finished transaction: the installed database is rewritten, the
    /// touched queue entries leave it and `synced_at` moves to `now`.
    pub fn apply_plan(&mut self, plan: &Plan, now: i64) {
        if plan.items.is_empty() {
            return;
        }
        self.installed = apply_installed(&self.installed, &plan.items, now);
        let applied: HashSet<&str> = plan.items.iter().map(|item| item.name.as_str()).collect();
        self.queue
            .retain(|item| !applied.contains(item.name.as_str()));
        // The transaction installed what the list still called pending; keeping
        // the entry would queue the update again.
        crate::engine::drop_applied_updates(&mut self.updates, &plan.items);
        self.synced_at = Some(now);
        self.dirty = true;
    }

    /// Forgets the user's choices and the cached system state; the desktop
    /// switch is the one value the web app keeps across a reset.
    pub fn reset(&mut self) {
        self.installed.clear();
        self.updates.clear();
        self.queue.clear();
        self.mirror = DEFAULT_MIRROR.to_string();
        // Built from `default_prefs`; the desktop switch survives a reset.
        self.prefs = Prefs {
            desktop: self.prefs.desktop,
            appearance: self.prefs.appearance,
            ..default_prefs()
        };
        self.synced_at = None;
        self.dirty = true;
    }

    /// Replaces the installed set with what xbps reports for the system; the
    /// pending-update list is kept as well.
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

    /// Replaces the pending-update list with one a check just fetched; only
    /// the list moves.
    pub fn replace_updates(&mut self, updates: Vec<UpdateEntry>) {
        self.updates = updates;
        self.dirty = true;
    }

    /// The pending update of `name`, if there is one.
    pub fn update_of(&self, name: &str) -> Option<&UpdateEntry> {
        self.updates.iter().find(|entry| entry.name == name)
    }
}

/// Builds the installed map from the snapshot the read layer took; `at` keeps
/// the install date of a package the store already knew.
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

/// Moves the pre-rename state files into the current data directory; every
/// error is swallowed and the store starts empty.
fn migrate_legacy(new_dir: &Path) {
    let Some(old_dir) = legacy_data_dir() else {
        return;
    };
    migrate_legacy_at(new_dir, &old_dir);
}

/// [`migrate_legacy`] against an explicit pair of directories, so tests can
/// drive it with temp paths; copies each state file before removing it.
fn migrate_legacy_at(new_dir: &Path, old_dir: &Path) {
    // A new directory that already exists wins; it must not be overwritten.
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

/// Creates `dir` if it does not exist yet and keeps it private (0700); the mode
/// is enforced on every load and save, not only when created.
pub(crate) fn ensure_dir(dir: &Path) -> Result<(), StoreError> {
    if !dir.is_dir() {
        fs::create_dir_all(dir).map_err(|source| StoreError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
    }
    // Failing to tighten a directory we do not own is not worth an error: the
    // save below reports the real problem if the directory is unusable.
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    Ok(())
}

/// What one state file held.
enum Read<T> {
    /// No file; the default applies.
    Missing,
    /// The file parsed.
    Value(T),
    /// The file was not usable.
    Broken {
        /// Problem for the window.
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

/// Copies bytes aside.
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

/// Writes `bytes` to `path` through `<path>.tmp`, so the target is replaced in
/// one `rename` and never seen half-written; a failed write removes the temp.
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

/// Flushes the directory entry changes (`create`, `rename`) of `dir` to disk;
/// without it a crash shortly after a save can roll the rename back.
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{PlanAction, PlanItem, PlanReason};
    use std::os::unix::fs::PermissionsExt;

    use crate::test_support::TempDir;

    /// `EINVAL` as Linux numbers it; the crate has no `libc` dependency.
    const EINVAL: i32 = 22;

    /// Resets the injection on drop.
    struct PreserveFailure;

    impl PreserveFailure {
        fn new() -> Self {
            PRESERVE_FAILS.with(|flag| flag.set(true));
            Self
        }
    }

    impl Drop for PreserveFailure {
        fn drop(&mut self) {
            PRESERVE_FAILS.with(|flag| flag.set(false));
        }
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// One installed entry, as the Qt layer would have cached it after a read.
    fn put(store: &mut Store, name: &str, version: &str, explicit: bool, at: i64) {
        store.installed.insert(
            name.to_string(),
            Inst {
                version: version.to_string(),
                state: crate::xbps::InstallState::Installed,
                explicit,
                held: false,
                at,
            },
        );
    }

    #[test]
    fn missing_files_yield_the_fresh_state() {
        let dir = TempDir::new("missing");
        let mut store = Store::load_at(dir.path()).expect("load");
        assert_eq!(store, Store::fresh());
        assert_eq!(store.mirror, DEFAULT_MIRROR);
        assert_eq!(store.prefs, default_prefs());
        assert_eq!(store.synced_at, None);
        assert!(!store.is_dirty());
        assert!(
            store.take_problem().is_none(),
            "a first run is not an error"
        );
    }

    #[test]
    fn state_survives_a_save_and_load_round_trip() {
        let dir = TempDir::new("roundtrip");
        let mut store = Store::fresh();
        put(&mut store, "vim", "9.1.1700_1", true, 7);
        store.toggle_queue("vim", QueueAction::Install);
        store.toggle_queue("htop", QueueAction::Remove);
        assert!(store.toggle_hold("vim"));
        store.set_mirror("https://mirror.example/void/");
        store.set_pref_notify_on_start(false);
        store.set_pref_desktop_notifications(true);
        store.set_pref_dismissed_version("42");
        assert!(store.is_dirty());

        store.save_at(dir.path()).expect("save");
        assert!(!store.is_dirty());

        let loaded = Store::load_at(dir.path()).expect("load");
        assert_eq!(loaded.queue, store.queue);
        assert_eq!(loaded.mirror, "https://mirror.example/void/");
        assert_eq!(loaded.prefs.dismissed, "42");
        assert_eq!(
            loaded.prefs.schema, 5,
            "the schema version survives the round trip"
        );
        assert!(
            loaded.installed.is_empty(),
            "the installed set is read from xbps, never from disk"
        );
        assert!(!loaded.is_dirty());
    }

    #[test]
    fn save_writes_all_three_files_and_leaves_no_tmp_behind() {
        let dir = TempDir::new("atomic");
        let mut store = Store::fresh();
        store.save_at(dir.path()).expect("save");
        assert_eq!(
            file_names(dir.path()),
            vec!["mirror.json", "prefs.json", "queue.json"]
        );

        // A second save replaces the files in place, still without litter.
        store.set_mirror("https://mirror.example/void/");
        store.save_at(dir.path()).expect("second save");
        assert_eq!(file_names(dir.path()).len(), 3);
    }

    #[test]
    fn state_files_are_private_to_the_user() {
        let dir = TempDir::new("mode");
        let mut store = Store::fresh();
        store.save_at(dir.path()).expect("save");

        let mode = |path: &Path| fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
        for name in STATE_FILES {
            assert_eq!(
                mode(&dir.path().join(name)),
                0o600,
                "{name} must not be readable by other users"
            );
        }
        assert_eq!(file_names(dir.path()).len(), 3, "no .tmp litter");
    }

    /// The `at` from a crash cannot be simulated here, so a test can only check
    /// that a real directory syncs and that a refusal propagates.
    #[test]
    fn sync_dir_succeeds_on_a_real_directory_and_propagates_a_refusal() {
        let dir = TempDir::new("syncdir");
        sync_dir(dir.path()).expect("a real directory syncs");

        let err = sync_dir(Path::new("/proc"))
            .expect_err("a filesystem that refuses a directory fsync reports it");
        assert_eq!(
            err.raw_os_error(),
            Some(EINVAL),
            "EINVAL is kept, not ignored"
        );
    }

    #[test]
    fn a_failing_write_leaves_no_tmp_behind() {
        // The target's parent does not exist, so the write fails and the `.tmp`
        // must not survive it.
        let dir = TempDir::new("write-fail");
        let target = dir.path().join("missing-dir").join("queue.json");

        let err = write_atomic(&target, b"[]").expect_err("the write must fail");
        assert!(matches!(err, StoreError::Io { .. }), "got {err:?}");
        assert!(
            !dir.path().join("missing-dir").exists(),
            "nothing was created"
        );
    }

    #[test]
    fn a_malformed_queue_survives_the_next_save() {
        let dir = TempDir::new("queue-broken");
        let original = br#"{"items": [ this is not json"#;
        fs::write(dir.path().join(QUEUE_FILE), original).expect("corrupt queue");

        let mut store = Store::load_at(dir.path()).expect("load");
        let problem = store.take_problem().expect("the window hears about it");
        assert_eq!(problem.key(), "errorStoreFormat");
        assert_eq!(
            problem.args()[0],
            dir.path().join(QUEUE_FILE).display().to_string()
        );
        assert_eq!(
            fs::read(dir.path().join("queue.json.broken")).expect("recovery copy"),
            original,
            "the original bytes are kept before the file is replaced"
        );

        store.save_at(dir.path()).expect("save");
        assert_eq!(
            fs::read(dir.path().join("queue.json.broken")).expect("recovery copy"),
            original,
            "the save does not touch the copy"
        );
        assert_eq!(
            fs::read(dir.path().join(QUEUE_FILE)).expect("queue"),
            b"[]\n",
            "the replacement starts empty"
        );
    }

    #[test]
    fn corrupt_prefs_falls_back_to_defaults_and_keeps_the_queue() {
        let dir = TempDir::new("corrupt-prefs");
        let queue = vec![QueueItem {
            name: "vim".to_string(),
            action: QueueAction::Install,
            source: None,
        }];
        write_json(dir.path(), QUEUE_FILE, &queue).expect("seed queue");
        let original = br#"{"notifyOnStart": tru"#;
        fs::write(dir.path().join(PREFS_FILE), original).expect("corrupt prefs");

        let mut store = Store::load_at(dir.path()).expect("load");
        let problem = store.take_problem().expect("the window hears about it");
        assert_eq!(problem.key(), "errorStoreFormat");
        assert_eq!(store.prefs, default_prefs(), "broken prefs fall back");
        assert_eq!(store.queue, queue, "the queue survives");
        assert_eq!(
            fs::read(dir.path().join("prefs.json.broken")).expect("recovery copy"),
            original,
            "the exact bytes are kept"
        );

        // The copy makes the replacement safe.
        store.save_at(dir.path()).expect("save");
        assert_eq!(file_names(dir.path()).len(), 4);
        let reloaded = Store::load_at(dir.path()).expect("reload");
        assert_eq!(reloaded.queue, queue);
        assert_eq!(reloaded.prefs, default_prefs());
    }

    #[test]
    fn a_malformed_mirror_is_copied_aside_and_keeps_the_prefs() {
        let dir = TempDir::new("corrupt-mirror");
        let prefs = Prefs {
            update_check_minutes: 60,
            ..default_prefs()
        };
        write_json(dir.path(), PREFS_FILE, &prefs).expect("seed prefs");
        let prefs_bytes = fs::read(dir.path().join(PREFS_FILE)).expect("prefs");
        let original = br#"{"url": "http://exa"#;
        fs::write(dir.path().join(MIRROR_FILE), original).expect("corrupt mirror");

        let mut store = Store::load_at(dir.path()).expect("load");
        let problem = store.take_problem().expect("the window hears about it");
        assert_eq!(problem.key(), "errorStoreFormat");
        assert_eq!(store.mirror, DEFAULT_MIRROR, "the default mirror applies");
        assert_eq!(store.prefs.update_check_minutes, 60, "prefs survive");
        assert_eq!(
            fs::read(dir.path().join("mirror.json.broken")).expect("recovery copy"),
            original
        );

        store.save_at(dir.path()).expect("save");
        assert_eq!(
            fs::read(dir.path().join(PREFS_FILE)).expect("prefs"),
            prefs_bytes,
            "a valid prefs file is not reset"
        );
    }

    #[test]
    fn an_existing_recovery_copy_is_never_overwritten() {
        let dir = TempDir::new("recovery-chain");
        fs::write(dir.path().join("queue.json.broken"), b"earlier copy").expect("earlier");
        let first = br#"{"items": [ first"#;
        fs::write(dir.path().join(QUEUE_FILE), first).expect("corrupt queue");

        let _store = Store::load_at(dir.path()).expect("load");
        assert_eq!(
            fs::read(dir.path().join("queue.json.broken")).expect("earlier"),
            b"earlier copy",
            "the earlier copy stays"
        );
        assert_eq!(
            fs::read(dir.path().join("queue.json.broken.1")).expect("first copy"),
            first
        );

        let second = br#"{"items": [ second"#;
        fs::write(dir.path().join(QUEUE_FILE), second).expect("corrupt again");
        let _store = Store::load_at(dir.path()).expect("load");
        assert_eq!(
            fs::read(dir.path().join("queue.json.broken.1")).expect("first copy"),
            first,
            "the first recovery copy stays"
        );
        assert_eq!(
            fs::read(dir.path().join("queue.json.broken.2")).expect("second copy"),
            second
        );
    }

    #[test]
    fn a_file_that_cannot_be_copied_aside_is_not_replaced() {
        let _failure = PreserveFailure::new();
        let dir = TempDir::new("preserve-fails");
        let original = br#"{"items": [ this is not json"#;
        fs::write(dir.path().join(QUEUE_FILE), original).expect("corrupt queue");

        let mut store = Store::load_at(dir.path()).expect("load");
        assert!(store.take_problem().is_some(), "the window hears about it");
        let error = store.save_at(dir.path()).expect_err("the save is refused");
        assert!(matches!(error, StoreError::Io { .. }), "got {error:?}");
        assert_eq!(
            fs::read(dir.path().join(QUEUE_FILE)).expect("queue"),
            original,
            "the file is left as it was"
        );
        assert!(!dir.path().join("queue.json.broken").exists());
        assert!(
            dir.path().join(PREFS_FILE).exists(),
            "the other files are still written"
        );
    }

    #[test]
    fn an_unreadable_state_file_is_reported_and_not_replaced() {
        let dir = TempDir::new("queue-is-dir");
        fs::create_dir(dir.path().join(QUEUE_FILE)).expect("queue is a directory");

        let mut store = Store::load_at(dir.path()).expect("load");
        let problem = store.take_problem().expect("the window hears about it");
        assert_eq!(problem.key(), "errorStoreFormat");
        assert_eq!(
            problem.args()[0],
            dir.path().join(QUEUE_FILE).display().to_string()
        );
        let error = store.save_at(dir.path()).expect_err("the save is refused");
        assert!(matches!(error, StoreError::Io { .. }), "got {error:?}");
        assert!(
            dir.path().join(QUEUE_FILE).is_dir(),
            "the unreadable file is left alone"
        );
    }

    #[test]
    fn a_failed_prefs_migration_keeps_the_loaded_store() {
        let _failure = PreserveFailure::new();
        let dir = TempDir::new("migration-blocked");
        let original = br#"{"items": [ this is not json"#;
        fs::write(dir.path().join(QUEUE_FILE), original).expect("corrupt queue");
        write_json(
            dir.path(),
            PREFS_FILE,
            &Prefs {
                schema: 1,
                ..default_prefs()
            },
        )
        .expect("old prefs");
        let mirror = MirrorFile {
            url: String::from("https://mirror.example/void/"),
        };
        write_json(dir.path(), MIRROR_FILE, &mirror).expect("mirror");
        let mirror_bytes = fs::read(dir.path().join(MIRROR_FILE)).expect("mirror");
        fs::create_dir(dir.path().join("prefs.json.tmp")).expect("tmp is a directory");

        let mut store = Store::load_at(dir.path()).expect("load keeps the store");
        assert!(store.take_problem().is_some(), "the window hears about it");
        assert_eq!(store.prefs.schema, 5, "the migration is kept in memory");

        fs::remove_dir(dir.path().join("prefs.json.tmp")).expect("clear the fault");
        let error = store
            .save_at(dir.path())
            .expect_err("the queue stays blocked");
        assert!(matches!(error, StoreError::Io { .. }), "got {error:?}");
        assert_eq!(
            fs::read(dir.path().join(QUEUE_FILE)).expect("queue"),
            original,
            "the blocked original is unchanged"
        );
        assert_eq!(
            fs::read(dir.path().join(MIRROR_FILE)).expect("mirror"),
            mirror_bytes,
            "the valid mirror survives"
        );
        let saved: Prefs =
            serde_json::from_slice(&fs::read(dir.path().join(PREFS_FILE)).expect("prefs"))
                .expect("prefs parses");
        assert_eq!(saved.schema, 5, "the migration lands on the next save");
    }

    #[test]
    fn a_failed_prefs_migration_is_reported_and_keeps_the_queue() {
        let dir = TempDir::new("migration-report");
        let queue = vec![QueueItem {
            name: "vim".to_string(),
            action: QueueAction::Install,
            source: None,
        }];
        write_json(dir.path(), QUEUE_FILE, &queue).expect("queue");
        write_json(
            dir.path(),
            PREFS_FILE,
            &Prefs {
                schema: 1,
                ..default_prefs()
            },
        )
        .expect("old prefs");
        fs::create_dir(dir.path().join("prefs.json.tmp")).expect("tmp is a directory");

        let mut store = Store::load_at(dir.path()).expect("load keeps the store");
        let problem = store.take_problem().expect("the window hears about it");
        assert_eq!(problem.key(), "errorStoreWrite");
        assert_eq!(
            problem.args()[0],
            dir.path().join(PREFS_FILE).display().to_string()
        );
        assert_eq!(store.queue, queue, "the queue survives");
    }

    #[test]
    fn leftover_tmp_file_from_a_crash_is_ignored() {
        let dir = TempDir::new("stale-tmp");
        let prefs = Prefs {
            notify_on_start: false,
            desktop: true,
            appearance: crate::types::Appearance::System,
            dismissed: "7".to_string(),
            start_with_session: false,
            update_check_minutes: 60,
            schedule: crate::types::CheckSchedule::Interval,
            daily_at: 8 * 60,
            last_check_at: 0,
            last_attempt_at: 0,
            notified_at: 0,
            reminded: String::new(),
            offered_restart_version: String::new(),
            log_timestamps: false,
            schema: 5,
        };
        write_json(dir.path(), PREFS_FILE, &prefs).expect("seed prefs");
        // A writer that died before its rename leaves a truncated temp file.
        let stale = dir.path().join(format!("{PREFS_FILE}.tmp"));
        fs::write(&stale, b"{\"notifyOn").expect("stale tmp");

        let mut store = Store::load_at(dir.path()).expect("load");
        assert_eq!(store.prefs, prefs, "the good file wins over the leftover");

        store.save_at(dir.path()).expect("save");
        assert!(!stale.exists(), "the next save cleans the leftover up");
    }

    #[test]
    fn a_prefs_file_from_before_autostart_starts_with_it_on() {
        // A prefs file from before the key existed starts with autostart on; a
        // file that says `false` keeps it off.
        let dir = TempDir::new("prefs-default");
        fs::write(
            dir.path().join(PREFS_FILE),
            br#"{"notifyOnStart":false,"desktop":true,"dismissed":"7"}"#,
        )
        .expect("seed old prefs");

        let mut store = Store::load_at(dir.path()).expect("load");
        assert!(store.prefs.start_with_session, "the default is on");
        assert!(!store.prefs.notify_on_start, "the stored keys still win");
        assert!(
            !store.prefs.desktop,
            "schema 5 mirrored the off announcement into the popup switch"
        );

        store.set_pref_start_with_session(false);
        store.save_at(dir.path()).expect("save");
        let reloaded = Store::load_at(dir.path()).expect("reload");
        assert!(
            !reloaded.prefs.start_with_session,
            "the stored value is read back"
        );
    }

    #[test]
    fn a_fresh_store_defaults_to_desktop_notifications_on() {
        let store = Store::fresh();
        assert!(
            store.prefs.desktop,
            "the update announcement defaults to on"
        );
        assert_eq!(store.prefs.schema, 5);
    }

    #[test]
    fn log_timestamps_default_off_and_survive_the_file() {
        let dir = TempDir::new("log-timestamps");
        let mut store = Store::fresh();
        assert!(!store.prefs.log_timestamps, "the default is off");
        store.set_pref_log_timestamps(true);
        store.save_at(dir.path()).expect("save");
        let reloaded = Store::load_at(dir.path()).expect("reload");
        assert!(
            reloaded.prefs.log_timestamps,
            "the stored value is read back"
        );
    }

    #[test]
    fn a_prefs_file_with_the_removed_minimize_switch_still_loads() {
        // The retired `minimizeToTray` key is dropped; older files still load.
        let (dir, mut store, path) = load_seeded(
            "prefs-no-minimize",
            br#"{"schema":5,"notifyOnStart":false,"desktop":true,"dismissed":"kept","startWithSession":false,"minimizeToTray":true,"updateCheckMinutes":60}"#,
        );
        assert!(!store.prefs.notify_on_start);
        assert!(!store.prefs.start_with_session);
        assert_eq!(store.prefs.update_check_minutes, 60);
        assert_eq!(store.prefs.dismissed, "kept");

        store.save_at(dir.path()).expect("save");
        let saved = fs::read_to_string(&path).expect("read prefs");
        assert!(
            !saved.contains("minimizeToTray"),
            "the retired key is not written again: {saved}"
        );
    }

    #[test]
    fn the_offered_restart_version_survives_a_round_trip() {
        let (dir, mut store, _) = load_seeded(
            "prefs-restart",
            br#"{"schema":5,"notifyOnStart":true,"desktop":true,"dismissed":""}"#,
        );
        assert_eq!(
            store.prefs.offered_restart_version, "",
            "an older file never offered a restart"
        );

        assert!(store.set_pref_offered_restart_version("0.13.1_1"));
        assert!(
            !store.set_pref_offered_restart_version("0.13.1_1"),
            "the same version is not written twice"
        );
        store.save_at(dir.path()).expect("save");

        let reloaded = Store::load_at(dir.path()).expect("reload");
        assert_eq!(reloaded.prefs.offered_restart_version, "0.13.1_1");
    }

    /// Seeds `prefs.json` with `json` and returns the directory plus the loaded
    /// store; the migrations all start from a hand-written file.
    fn load_seeded(label: &str, json: &[u8]) -> (TempDir, Store, std::path::PathBuf) {
        let dir = TempDir::new(label);
        let path = dir.path().join(PREFS_FILE);
        fs::write(&path, json).expect("seed prefs");
        let store = Store::load_at(dir.path()).expect("load");
        (dir, store, path)
    }

    #[test]
    fn a_schema_four_file_with_the_announcement_off_keeps_notifications_off() {
        // Version 5 moved `notifyOnStart` into `desktop`; an off announcement
        // must not turn the popup on.
        let (_dir, store, path) = load_seeded(
            "prefs-v5-off",
            br#"{"schema":4,"notifyOnStart":false,"desktop":true,"dismissed":"kept","startWithSession":true}"#,
        );
        assert!(!store.prefs.desktop, "the user had announcements off");
        assert_eq!(store.prefs.schema, 5);
        assert_eq!(store.prefs.dismissed, "kept", "the marker is untouched");

        let stored: Prefs =
            serde_json::from_str(&fs::read_to_string(&path).expect("read migrated prefs"))
                .expect("the migrated file reads back");
        assert_eq!(stored.schema, 5);
        assert!(!stored.desktop);
    }

    #[test]
    fn a_schema_four_file_with_the_announcement_on_leaves_the_switch_alone() {
        let (dir, store, _path) = load_seeded(
            "prefs-v5-on",
            br#"{"schema":4,"notifyOnStart":true,"desktop":false,"dismissed":"","startWithSession":true}"#,
        );
        assert!(
            !store.prefs.desktop,
            "an on announcement says nothing about the desktop switch"
        );
        assert_eq!(store.prefs.schema, 5);
        assert!(
            store.prefs.notify_on_start,
            "the retired key is still read so older files load"
        );

        // The migrated version is written once and never again.
        let after = fs::read(dir.path().join(PREFS_FILE)).expect("read prefs");
        let _ = Store::load_at(dir.path()).expect("reload");
        assert_eq!(
            fs::read(dir.path().join(PREFS_FILE)).expect("read prefs"),
            after,
            "a current file is not rewritten"
        );
    }

    #[test]
    fn the_announcement_bookkeeping_round_trips_through_the_file() {
        let dir = TempDir::new("announce-roundtrip");
        let mut store = Store::fresh();
        assert!(store.set_pref_notified_at(1_700_000_000_000));
        assert!(store.set_pref_reminded_version("sig-a"));
        store.save_at(dir.path()).expect("save");

        let loaded = Store::load_at(dir.path()).expect("load");
        assert_eq!(loaded.prefs.notified_at, 1_700_000_000_000);
        assert_eq!(loaded.prefs.reminded, "sig-a");
        assert_eq!(loaded.prefs.schema, 5);
    }

    #[test]
    fn an_unchanged_announcement_stamp_is_not_a_change() {
        let dir = TempDir::new("stamp-noop");
        let mut store = Store::fresh();
        store.set_pref_notified_at(7);
        store.save_at(dir.path()).expect("save");
        assert!(
            !store.set_pref_notified_at(7),
            "a repeated stamp must not force a save"
        );
        assert!(!store.set_pref_reminded_version(""));
    }

    #[test]
    fn reset_keeps_the_desktop_switch_and_moves_the_schema_to_five() {
        let mut store = Store::fresh();
        store.set_pref_desktop_notifications(false);
        store.set_pref_notified_at(42);
        store.set_pref_reminded_version("sig-a");
        store.reset();
        assert!(!store.prefs.desktop, "the switch survives a reset");
        assert_eq!(store.prefs.schema, 5);
        assert_eq!(store.prefs.notified_at, 0);
        assert!(store.prefs.reminded.is_empty());
    }

    #[test]
    fn a_version_one_prefs_file_is_migrated_to_desktop_notifications_on() {
        // A file from before the schema version had no `schema` key and kept the
        // desktop switch off.
        let dir = TempDir::new("prefs-migrate");
        fs::write(
            dir.path().join(PREFS_FILE),
            br#"{"notifyOnStart":true,"desktop":false,"dismissed":"","startWithSession":true}"#,
        )
        .expect("seed version-1 prefs");

        let store = Store::load_at(dir.path()).expect("load");
        assert!(
            store.prefs.desktop,
            "the migration turns the announcement on"
        );
        assert_eq!(store.prefs.schema, 5);

        let stored: Prefs = serde_json::from_str(
            &fs::read_to_string(dir.path().join(PREFS_FILE)).expect("read migrated prefs"),
        )
        .expect("the migrated file reads back");
        assert_eq!(stored.schema, 5);
        assert!(stored.desktop);
    }

    #[test]
    fn a_version_two_prefs_file_keeps_the_switch_and_clears_the_delivered_marker() {
        let dir = TempDir::new("prefs-v2");
        let path = dir.path().join(PREFS_FILE);
        fs::write(
            &path,
            br#"{"schema":2,"notifyOnStart":true,"desktop":false,"dismissed":"2113602486461439023","startWithSession":true}"#,
        )
        .expect("seed version-2 prefs");

        let store = Store::load_at(dir.path()).expect("load");
        assert!(
            !store.prefs.desktop,
            "a version-2 file keeps the stored switch"
        );
        assert_eq!(store.prefs.schema, 5);
        assert!(
            store.prefs.dismissed.is_empty(),
            "the set is offered again after the notifier fix"
        );

        let stored: Prefs =
            serde_json::from_str(&fs::read_to_string(&path).expect("read migrated prefs"))
                .expect("the migrated file reads back");
        assert_eq!(stored.schema, 5);
        assert!(stored.dismissed.is_empty());
    }

    #[test]
    fn a_current_prefs_file_is_left_alone() {
        let dir = TempDir::new("prefs-v5");
        let path = dir.path().join(PREFS_FILE);
        fs::write(
            &path,
            br#"{"schema":5,"notifyOnStart":true,"desktop":true,"dismissed":"kept","startWithSession":true,"notifiedAt":7,"reminded":"sig"}"#,
        )
        .expect("seed version-5 prefs");

        let before = fs::read(&path).expect("read prefs");
        let store = Store::load_at(dir.path()).expect("load");
        assert_eq!(store.prefs.schema, 5);
        assert_eq!(store.prefs.dismissed, "kept");
        assert_eq!(store.prefs.notified_at, 7);
        assert_eq!(
            fs::read(&path).expect("read prefs"),
            before,
            "a current file is not rewritten"
        );
    }

    #[test]
    fn a_version_three_prefs_file_clears_the_delivered_marker_once() {
        // The v3 notifier marked a set delivered while KNotification dropped the
        // popup; the migration offers that set again.
        let dir = TempDir::new("prefs-v3-migrate");
        let path = dir.path().join(PREFS_FILE);
        fs::write(
            &path,
            br#"{"schema":3,"notifyOnStart":true,"desktop":true,"dismissed":"2113602486461439023","startWithSession":true}"#,
        )
        .expect("seed version-3 prefs");

        let store = Store::load_at(dir.path()).expect("load");
        assert_eq!(store.prefs.schema, 5);
        assert!(store.prefs.dismissed.is_empty());

        let stored: Prefs =
            serde_json::from_str(&fs::read_to_string(&path).expect("read migrated prefs"))
                .expect("the migrated file reads back");
        assert_eq!(stored.schema, 5);
        assert!(stored.dismissed.is_empty());
    }

    #[test]
    fn blank_mirror_falls_back_to_the_default() {
        let dir = TempDir::new("mirror");
        fs::write(dir.path().join(MIRROR_FILE), br#"{"url":""}"#).expect("seed mirror");
        let store = Store::load_at(dir.path()).expect("load");
        assert_eq!(store.mirror, DEFAULT_MIRROR);
    }

    #[test]
    fn save_creates_a_private_data_directory() {
        let dir = TempDir::new("mkdir");
        let target = dir.path().join("nested").join("kxbps");
        let mut store = Store::fresh();
        store.save_at(&target).expect("save");
        assert!(target.is_dir());
        let mode = fs::metadata(&target)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "state directory is private");
    }

    #[cfg(unix)]
    #[test]
    fn pre_existing_permissive_directory_is_tightened_to_0700() {
        let dir = TempDir::new("tighten");
        let target = dir.path().join("kxbps");
        fs::create_dir(&target).expect("pre-create dir");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).expect("loosen");
        let mode = |path: &Path| fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode(&target), 0o755, "precondition: world-readable");

        // Loading is enough: the directory is tightened before anything is read.
        let mut store = Store::load_at(&target).expect("load");
        assert_eq!(mode(&target), 0o700, "load_at tightens an existing dir");

        // Saving tightens it again if something loosened it in the meantime.
        fs::set_permissions(&target, fs::Permissions::from_mode(0o750)).expect("loosen again");
        store.save_at(&target).expect("save");
        assert_eq!(mode(&target), 0o700, "save_at tightens an existing dir");
    }

    #[test]
    fn migrate_legacy_moves_the_state_files_into_a_private_new_directory() {
        let root = TempDir::new("migrate");
        let old_dir = root.path().join("khaxbps");
        fs::create_dir_all(&old_dir).expect("legacy dir");
        let contents: Vec<(&str, String)> = STATE_FILES
            .iter()
            .map(|name| (*name, format!("legacy content of {name}")))
            .collect();
        for (name, bytes) in &contents {
            fs::write(old_dir.join(name), bytes).expect("write state file");
        }
        let new_dir = root.path().join("kxbps");
        assert!(!new_dir.exists(), "precondition: no new directory yet");

        migrate_legacy_at(&new_dir, &old_dir);

        for (name, bytes) in &contents {
            assert_eq!(
                fs::read_to_string(new_dir.join(name)).expect("migrated file"),
                *bytes,
                "{name} moved across"
            );
            assert!(!old_dir.join(name).exists(), "{name} was moved, not copied");
        }
        let mode = fs::metadata(&new_dir)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "the migrated directory is private");
        assert!(
            old_dir.is_dir(),
            "the legacy directory itself is left in place"
        );

        // Idempotent: with the new directory in place, a second run is a no-op.
        migrate_legacy_at(&new_dir, &old_dir);
        for (name, bytes) in &contents {
            assert_eq!(
                fs::read_to_string(new_dir.join(name)).expect("file survives the second run"),
                *bytes,
                "{name} untouched by the second run"
            );
        }
    }

    #[test]
    fn migrate_legacy_leaves_an_existing_new_directory_alone() {
        let root = TempDir::new("migrate-skip");
        let old_dir = root.path().join("khaxbps");
        fs::create_dir_all(&old_dir).expect("legacy dir");
        fs::write(old_dir.join(QUEUE_FILE), "legacy").expect("write legacy file");
        let new_dir = root.path().join("kxbps");
        fs::create_dir_all(&new_dir).expect("new dir");
        fs::write(new_dir.join(QUEUE_FILE), "current").expect("write current file");

        migrate_legacy_at(&new_dir, &old_dir);

        assert_eq!(
            fs::read_to_string(new_dir.join(QUEUE_FILE)).expect("current file"),
            "current",
            "an existing new directory is never overwritten"
        );
        assert!(
            old_dir.join(QUEUE_FILE).is_file(),
            "the legacy file is not consumed"
        );
    }

    /// The old installed database is not part of the migration: the installed set
    /// comes from xbps, and a stale file must not come back with it.
    #[test]
    fn migrate_legacy_leaves_the_old_installed_file_behind() {
        let root = TempDir::new("migrate-installed");
        let old_dir = root.path().join("khaxbps");
        fs::create_dir_all(&old_dir).expect("legacy dir");
        fs::write(old_dir.join("installed.json"), "{}").expect("legacy installed");
        let new_dir = root.path().join("kxbps");

        migrate_legacy_at(&new_dir, &old_dir);

        assert!(!new_dir.join("installed.json").exists());
        assert!(old_dir.join("installed.json").is_file());
    }

    #[test]
    fn migrate_legacy_without_a_legacy_directory_creates_nothing() {
        let root = TempDir::new("migrate-none");
        let old_dir = root.path().join("khaxbps");
        let new_dir = root.path().join("kxbps");

        migrate_legacy_at(&new_dir, &old_dir);

        assert!(!new_dir.exists(), "no legacy state, no new directory");
    }

    #[test]
    fn a_local_item_keeps_its_source_and_an_old_queue_still_loads() {
        let old: Vec<QueueItem> = serde_json::from_str(r#"[{"name":"vim","action":"install"}]"#)
            .expect("a queue written before local installs");
        assert_eq!(old[0].source, None);

        let local = QueueItem {
            name: String::from("kxbps"),
            action: QueueAction::Install,
            source: Some(std::path::PathBuf::from("/tmp/kxbps-0.13.1_1.x86_64.xbps")),
        };
        assert!(
            serde_json::to_string(&local)
                .expect("json")
                .contains("source")
        );

        let plain = QueueItem {
            source: None,
            ..local
        };
        assert!(
            !serde_json::to_string(&plain)
                .expect("json")
                .contains("source"),
            "an item from a repository stays the same two fields on disk"
        );
    }

    #[test]
    fn toggle_queue_matches_the_web_app() {
        let mut store = Store::fresh();
        store.toggle_queue("vim", QueueAction::Install);
        store.toggle_queue("htop", QueueAction::Remove);
        assert_eq!(
            store.queue,
            vec![
                QueueItem {
                    name: "vim".to_string(),
                    action: QueueAction::Install,
                    source: None,
                },
                QueueItem {
                    name: "htop".to_string(),
                    action: QueueAction::Remove,
                    source: None,
                },
            ]
        );

        // Same action again unqueues the package.
        store.toggle_queue("vim", QueueAction::Install);
        assert_eq!(
            store.queue,
            vec![QueueItem {
                name: "htop".to_string(),
                action: QueueAction::Remove,
                source: None,
            }]
        );

        // A different action replaces the entry and moves it to the end.
        store.toggle_queue("htop", QueueAction::Install);
        assert_eq!(
            store.queue,
            vec![QueueItem {
                name: "htop".to_string(),
                action: QueueAction::Install,
                source: None,
            }]
        );

        store.remove_queued("htop");
        assert!(store.queue.is_empty());
        store.toggle_queue("htop", QueueAction::Install);
        store.clear_queue();
        assert!(store.queue.is_empty());
    }

    #[test]
    fn a_local_install_replaces_an_existing_queue_entry() {
        let mut store = Store::fresh();
        store.toggle_queue("ark", QueueAction::Remove);
        store.queue_local_install(
            "ark",
            PathBuf::from("/state/local-repo/ark-1_1.x86_64.xbps"),
        );

        assert_eq!(
            store.queue,
            vec![QueueItem {
                name: "ark".to_string(),
                action: QueueAction::Install,
                source: Some(PathBuf::from("/state/local-repo/ark-1_1.x86_64.xbps")),
            }]
        );
        assert!(store.is_dirty());
    }

    #[test]
    fn apply_plan_rewrites_installed_queue_and_synced_at() {
        let mut store = Store::fresh();
        put(&mut store, "vim", "9.1.1700_1", true, 7);
        store.toggle_queue("vim", QueueAction::Install);
        store.toggle_queue("htop", QueueAction::Remove);
        let plan = Plan {
            items: vec![
                PlanItem {
                    name: "vim".to_string(),
                    action: PlanAction::Update,
                    from: Some("9.1.1700_1".to_string()),
                    to: Some("9.2.0_1".to_string()),
                    reason: PlanReason::Requested,
                    download: 10,
                    size: 20,
                },
                PlanItem {
                    name: "newpkg".to_string(),
                    action: PlanAction::Install,
                    from: None,
                    to: Some("1.0_1".to_string()),
                    reason: PlanReason::Dependency,
                    download: 1,
                    size: 2,
                },
            ],
            blocked: Vec::new(),
        };

        store.apply_plan(&plan, 5_000);

        assert_eq!(store.installed["vim"].version, "9.2.0_1");
        assert_eq!(
            store.installed["vim"].at, 7,
            "an update keeps the install timestamp"
        );
        assert_eq!(store.installed["newpkg"].at, 5_000);
        assert!(!store.installed["newpkg"].explicit);
        assert_eq!(
            store.queue,
            vec![QueueItem {
                name: "htop".to_string(),
                action: QueueAction::Remove,
                source: None,
            }],
            "planned packages leave the queue, untouched ones stay"
        );
        assert_eq!(store.synced_at, Some(5_000));
        assert!(store.is_dirty());
    }

    #[test]
    fn apply_plan_drops_the_updates_it_applied() {
        let mut store = Store::fresh();
        put(&mut store, "vim", "9.1.1700_1", true, 7);
        put(&mut store, "git", "2.50.0_1", true, 7);
        store.replace_updates(vec![update("vim-9.2.0_1"), update("git-2.51.0_1")]);
        let plan = Plan {
            items: vec![PlanItem {
                name: "vim".to_string(),
                action: PlanAction::Update,
                from: Some("9.1.1700_1".to_string()),
                to: Some("9.2.0_1".to_string()),
                reason: PlanReason::Requested,
                download: 10,
                size: 20,
            }],
            blocked: Vec::new(),
        };

        store.apply_plan(&plan, 5_000);

        assert_eq!(
            store.pending_updates(),
            [update("git-2.51.0_1")],
            "the applied update is no longer pending"
        );
    }

    #[test]
    fn apply_plan_ignores_a_blocked_plan() {
        let mut store = Store::fresh();
        let before = store.installed.clone();
        let plan = Plan {
            items: Vec::new(),
            blocked: vec![crate::types::Blocked {
                name: "glibc".to_string(),
                needed_by: vec!["vim".to_string()],
            }],
        };

        store.apply_plan(&plan, 5_000);

        assert_eq!(store.installed, before);
        assert_eq!(store.synced_at, None);
        assert!(!store.is_dirty());
    }

    #[test]
    fn an_old_prefs_file_loads_with_the_interval_default() {
        let dir = TempDir::new("old-prefs-interval");
        // Exactly the block written before the interval keys existed.
        let old = br#"{"schema":4,"notifyOnStart":true,"desktop":false,"dismissed":"kept","startWithSession":false}"#;
        fs::write(dir.path().join(PREFS_FILE), old).expect("seed prefs");

        let store = Store::load_at(dir.path()).expect("load");
        assert_eq!(store.prefs.update_check_minutes, 360);
        assert_eq!(store.prefs.last_check_at, 0);
        assert!(!store.prefs.start_with_session, "the old keys still read");
        assert_eq!(store.prefs.dismissed, "kept");
    }

    #[test]
    fn the_interval_setter_normalizes_and_reports_a_change_once() {
        let mut store = Store::fresh();
        assert!(!store.is_dirty());

        assert!(
            store.set_pref_update_check_minutes(180),
            "a new value writes"
        );
        assert_eq!(store.prefs.update_check_minutes, 180);
        assert!(store.is_dirty());

        assert!(
            !store.set_pref_update_check_minutes(180),
            "the same value reports no change, so nothing is saved again"
        );

        // An unoffered value lands on the default; the flag reports the stored
        // value, not the passed one.
        assert!(store.set_pref_update_check_minutes(45));
        assert_eq!(store.prefs.update_check_minutes, 360);
    }

    #[test]
    fn the_last_check_setter_reports_a_change_once() {
        let mut store = Store::fresh();
        assert_eq!(store.prefs.last_check_at, 0, "never checked");

        assert!(store.set_pref_last_check_at(1_700_000_000_000));
        assert_eq!(store.prefs.last_check_at, 1_700_000_000_000);
        assert!(!store.set_pref_last_check_at(1_700_000_000_000));
    }

    #[test]
    fn the_interval_and_the_last_check_survive_save_and_load() {
        let dir = TempDir::new("interval-roundtrip");
        let mut store = Store::fresh();
        store.set_pref_update_check_minutes(1440);
        store.set_pref_last_check_at(1_700_000_000_000);

        store.save_at(dir.path()).expect("save");
        let loaded = Store::load_at(dir.path()).expect("load");
        assert_eq!(loaded.prefs.update_check_minutes, 1440);
        assert_eq!(loaded.prefs.last_check_at, 1_700_000_000_000);
    }

    #[test]
    fn appearance_survives_a_save_and_an_unrelated_change() {
        let dir = TempDir::new("appearance-roundtrip");
        let mut store = Store::fresh();
        assert_eq!(store.prefs.appearance, crate::types::Appearance::System);
        assert!(store.set_pref_appearance(crate::types::Appearance::Dark));
        assert!(!store.set_pref_appearance(crate::types::Appearance::Dark));
        store.set_pref_log_timestamps(true);

        store.save_at(dir.path()).expect("save");
        let loaded = Store::load_at(dir.path()).expect("load");
        assert_eq!(loaded.prefs.appearance, crate::types::Appearance::Dark);
        assert!(loaded.prefs.log_timestamps);
    }

    #[test]
    fn an_unknown_appearance_loads_as_system_and_keeps_the_rest() {
        let dir = TempDir::new("appearance-unknown");
        fs::write(
            dir.path().join(PREFS_FILE),
            br#"{"notifyOnStart":false,"desktop":true,"appearance":"sepia",
                 "dismissed":"","startWithSession":false}"#,
        )
        .expect("seed prefs");

        let mut store = Store::load_at(dir.path()).expect("load");
        assert_eq!(store.prefs.appearance, crate::types::Appearance::System);
        assert!(!store.prefs.notify_on_start);
        assert!(store.take_problem().is_none(), "the file is not broken");
    }

    #[test]
    fn reset_restores_the_interval_defaults() {
        let mut store = Store::fresh();
        store.set_pref_desktop_notifications(true);
        store.set_pref_update_check_minutes(30);
        store.set_pref_last_check_at(1_700_000_000_000);

        store.reset();

        assert_eq!(store.prefs.update_check_minutes, 360);
        assert_eq!(store.prefs.last_check_at, 0);
        assert!(store.prefs.desktop, "the desktop switch survives a reset");
    }

    #[test]
    fn reset_clears_the_users_choices_and_keeps_the_window_preferences() {
        let mut store = Store::fresh();
        put(&mut store, "vim", "9.1.1700_1", true, 7);
        store.toggle_queue("vim", QueueAction::Install);
        store.set_mirror("https://mirror.example/void/");
        store.set_pref_notify_on_start(false);
        store.set_pref_desktop_notifications(true);
        store.set_pref_dismissed_version("42");
        store.set_pref_start_with_session(false);
        store.set_pref_appearance(crate::types::Appearance::Dark);
        store.synced_at = Some(9);

        store.reset();

        assert!(
            store.installed.is_empty(),
            "reset restores no packages; the next read fills the cache"
        );
        assert_eq!(store.mirror, DEFAULT_MIRROR);
        assert!(store.queue.is_empty());
        assert_eq!(
            store.prefs,
            Prefs {
                notify_on_start: true,
                desktop: true,
                appearance: crate::types::Appearance::Dark,
                dismissed: String::new(),
                start_with_session: true,
                update_check_minutes: 360,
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
        );
        assert_eq!(store.synced_at, None);
        assert!(store.is_dirty());
    }

    #[test]
    fn toggle_hold_only_touches_installed_packages() {
        let mut store = Store::fresh();
        put(&mut store, "vim", "9.2.1031_1", true, 7);
        assert!(store.toggle_hold("vim"));
        assert!(store.installed["vim"].held);
        assert!(!store.toggle_hold("vim"));
        assert!(!store.installed["vim"].held);
        assert!(!store.toggle_hold("definitely-not-installed"));
    }

    /// One installed record as `xbps-query -l` printed it.
    fn record(pkgver: &str) -> InstalledPackage {
        let (name, version) = crate::xbps::split_pkgver(pkgver).expect("pkgver splits");
        InstalledPackage {
            name: name.to_owned(),
            version: version.to_owned(),
            pkgver: pkgver.to_owned(),
            state: crate::xbps::InstallState::Installed,
            description: String::new(),
        }
    }

    /// One dry-run line of `xbps-install -un`.
    fn update(pkgver: &str) -> UpdateEntry {
        let (name, version) = crate::xbps::split_pkgver(pkgver).expect("pkgver splits");
        UpdateEntry {
            name: name.to_owned(),
            version: version.to_owned(),
            pkgver: pkgver.to_owned(),
            action: crate::xbps::XbpsAction::Update,
            arch: "x86_64".to_owned(),
            repository: "https://repo.example/current".to_owned(),
            installed_size: 10,
            download_size: 20,
        }
    }

    /// A check replaced the list: only the list moves.
    #[test]
    fn replace_updates_touches_only_the_pending_list() {
        let mut store = Store::fresh();
        put(&mut store, "vim", "9.1.1700_1", true, 7);
        store.queue.push(crate::types::QueueItem {
            name: String::from("htop"),
            action: crate::types::QueueAction::Install,
            source: None,
        });
        let installed = store.installed.clone();
        let queue = store.queue.clone();
        let prefs = store.prefs.clone();

        store.replace_updates(vec![update("vim-9.2.1031_2")]);

        assert_eq!(store.pending_updates(), [update("vim-9.2.1031_2")]);
        assert_eq!(
            store.installed, installed,
            "the installed set is not the list"
        );
        assert_eq!(store.queue, queue, "the queue is not the list");
        assert_eq!(
            store.prefs, prefs,
            "a check writes no preference of its own"
        );
        assert!(store.is_dirty());
    }

    #[test]
    fn apply_snapshot_replaces_the_cached_set_with_the_real_records() {
        let mut store = Store::fresh();
        put(&mut store, "vim", "9.1.1700_1", true, 7);

        store.apply_snapshot(
            &[record("Neovim-custom-0.11.0_1")],
            &["Neovim-custom".to_owned()],
            &[],
            Vec::new(),
        );

        assert_eq!(
            store.installed.keys().collect::<Vec<_>>(),
            ["Neovim-custom"],
            "the previous cache is replaced, not merged with"
        );
        let inst = &store.installed["Neovim-custom"];
        assert_eq!(inst.version, "0.11.0_1");
        assert!(inst.explicit, "`-m` listed it");
        assert!(!inst.held, "`-H` did not list it");
        assert_eq!(inst.at, 0, "xbps gives no install date in bulk");
        assert!(store.is_dirty(), "the new set has to be saved");
    }

    #[test]
    fn apply_snapshot_keeps_the_recorded_state() {
        let mut store = Store::fresh();
        let mut half = record("half-2.0_1");
        half.state = crate::xbps::InstallState::HalfRemoved;
        let mut odd = record("odd-3.0_1");
        odd.state = crate::xbps::InstallState::Unknown;
        store.apply_snapshot(&[record("vim-9.2.1031_1"), half, odd], &[], &[], Vec::new());
        assert_eq!(
            store.installed["vim"].state,
            crate::xbps::InstallState::Installed
        );
        assert_eq!(
            store.installed["half"].state,
            crate::xbps::InstallState::HalfRemoved,
            "the map keeps an incomplete record"
        );
        assert_eq!(
            store.installed["odd"].state,
            crate::xbps::InstallState::Unknown
        );
        assert_eq!(store.installed.len(), 3, "no record is dropped");
    }

    #[test]
    fn apply_snapshot_derives_explicit_and_held_from_the_list_modes() {
        let mut store = Store::fresh();
        store.apply_snapshot(
            &[record("vim-9.2.1031_1"), record("linux-6.18.63_1")],
            &["vim".to_owned()],
            &["linux".to_owned()],
            Vec::new(),
        );
        assert!(store.installed["vim"].explicit);
        assert!(!store.installed["linux"].explicit);
        assert!(store.installed["linux"].held);
        assert!(!store.installed["vim"].held);
    }

    #[test]
    fn apply_snapshot_keeps_the_install_date_the_store_already_knew() {
        let mut store = Store::fresh();
        put(&mut store, "vim", "9.1.1700_1", true, 7);
        store.apply_snapshot(
            &[record("vim-9.2.2000_1"), record("ark-25.08.0_1")],
            &["vim".to_owned()],
            &[],
            Vec::new(),
        );
        assert_eq!(
            store.installed["vim"].at, 7,
            "a re-read must not forget when vim was installed"
        );
        assert_eq!(store.installed["ark"].at, 0);
    }

    #[test]
    fn apply_snapshot_replaces_the_pending_updates() {
        let mut store = Store::fresh();
        assert!(store.pending_updates().is_empty());

        store.apply_snapshot(
            &[record("vim-9.2.1031_1")],
            &["vim".to_owned()],
            &[],
            vec![update("vim-9.2.2000_1")],
        );

        assert_eq!(store.pending_updates().len(), 1);
        assert_eq!(
            store.update_of("vim").map(|entry| entry.version.as_str()),
            Some("9.2.2000_1")
        );
        assert!(store.update_of("ark").is_none());

        store.apply_snapshot(&[record("vim-9.2.2000_1")], &[], &[], Vec::new());
        assert!(
            store.pending_updates().is_empty(),
            "after the transaction xbps reports no update"
        );
    }

    #[test]
    fn reset_drops_the_pending_updates_with_the_cached_set() {
        let mut store = Store::fresh();
        store.apply_snapshot(
            &[record("vim-9.2.1031_1")],
            &[],
            &[],
            vec![update("vim-9.2.2000_1")],
        );

        store.reset();

        assert!(store.pending_updates().is_empty());
        assert!(store.installed.is_empty());
    }
}
