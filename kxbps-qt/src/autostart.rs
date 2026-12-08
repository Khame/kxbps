// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The per-user autostart entry: `~/.config/autostart/io.github.khame.kxbps.desktop`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// File name of the entry; the desktop file id equals the application id.
pub const ENTRY_NAME: &str = "io.github.khame.kxbps.desktop";

/// The command a session start runs: hidden window, tray icon up.
pub const ENTRY_EXEC: &str = "kxbps --tray";

/// Key for a failed write.
pub const ERROR_WRITE: &str = "errorAutostart";
/// Missing config home key.
pub const ERROR_NO_PATH: &str = "errorAutostartNoPath";

/// Why a sync failed.
#[derive(Debug)]
enum SyncError {
    /// No config home.
    NoPath,
    /// The file operation failed.
    Io(io::Error),
}

impl SyncError {
    /// Key the view maps.
    fn key(&self) -> &'static str {
        match self {
            Self::NoPath => ERROR_NO_PATH,
            Self::Io(_) => ERROR_WRITE,
        }
    }

    /// Sentence argument.
    fn arg(&self) -> String {
        match self {
            Self::NoPath => String::new(),
            Self::Io(error) => error.to_string(),
        }
    }
}

/// Error after one sync.
pub fn sync_error(enabled: bool, path: Option<&Path>) -> (String, String) {
    let result = match path {
        Some(path) => sync(enabled, path).map_err(SyncError::Io),
        None => Err(SyncError::NoPath),
    };
    match result {
        Ok(()) => (String::new(), String::new()),
        Err(error) => (error.key().to_owned(), error.arg()),
    }
}

/// Writes the entry, or removes it, so the disk matches `enabled`.
pub fn sync(enabled: bool, path: &Path) -> io::Result<()> {
    if enabled {
        write_entry(path)
    } else {
        remove_entry(path)
    }
}

/// Whether the desktop entry exists, i.e.
pub fn is_enabled(path: &Path) -> bool {
    path.is_file()
}

/// The rendered desktop entry; `Exec` carries `--tray`, and GNOME reads
/// `X-GNOME-Autostart-enabled`.
pub fn entry_contents() -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=KXbps\n\
         GenericName=Package manager\n\
         Comment=Watches for system updates\n\
         Exec={ENTRY_EXEC}\n\
         Icon=io.github.khame.kxbps\n\
         Terminal=false\n\
         NoDisplay=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

/// Writes the entry under its own name, replacing an old copy atomically.
fn write_entry(path: &Path) -> io::Result<()> {
    let contents = entry_contents();
    if let Ok(existing) = fs::read_to_string(path)
        && existing == contents
    {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("desktop.tmp");
    fs::write(&tmp, contents.as_bytes())?;
    fs::rename(&tmp, path).inspect_err(|_| {
        // A failed rename leaves the temp file behind; the next sync overwrites
        // it, but removing it now keeps the directory clean either way.
        let _ = fs::remove_file(&tmp);
    })
}

/// Removes the entry; a missing file is already "off".
fn remove_entry(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// `$XDG_CONFIG_HOME/autostart`, or `$HOME/.config/autostart` when unset;
/// relative paths are ignored per the XDG spec. Mirrors the store home rule.
pub fn autostart_dir() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(dir) if Path::new(&dir).is_absolute() => PathBuf::from(dir),
        _ => {
            let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
            PathBuf::from(home).join(".config")
        }
    };
    Some(base.join("autostart"))
}

/// The production entry path, under the resolved config home.
pub fn entry_path() -> Option<PathBuf> {
    autostart_dir().map(|dir| dir.join(ENTRY_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    use kxbps_core::test_support::TempDir;

    /// The path the production helper would use under `dir` as its config home.
    fn entry_in(dir: &Path) -> PathBuf {
        dir.join("autostart").join(ENTRY_NAME)
    }

    #[test]
    fn enabling_writes_the_entry_with_the_tray_flag() {
        let dir = TempDir::new("enable");
        let path = entry_in(dir.path());
        assert!(!is_enabled(&path), "nothing is there before the first sync");

        sync(true, &path).expect("write");

        assert!(is_enabled(&path));
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.starts_with("[Desktop Entry]\n"), "a desktop entry");
        assert!(text.contains(&format!("Exec={ENTRY_EXEC}\n")));
        assert_eq!(ENTRY_EXEC, "kxbps --tray");
        assert!(text.contains("X-GNOME-Autostart-enabled=true\n"));
        assert!(text.contains("Type=Application\n"));
        assert!(
            text.contains("Icon=io.github.khame.kxbps\n"),
            "the tray and the autostart entry show the same icon"
        );
    }

    #[test]
    fn the_entry_has_no_trailing_space_before_the_newline() {
        // A desktop-file value ending in a space is silently different from what a reader expects.
        let text = entry_contents();
        for line in text.lines() {
            assert_eq!(line.trim_end(), line, "line {line:?} ends in whitespace");
        }
    }

    #[test]
    fn disabling_removes_the_entry() {
        let dir = TempDir::new("disable");
        let path = entry_in(dir.path());
        sync(true, &path).expect("write");

        sync(false, &path).expect("remove");

        assert!(!is_enabled(&path));
        assert!(
            dir.path().join("autostart").is_dir(),
            "the directory is the session's, not ours to delete"
        );
    }

    #[test]
    fn disabling_what_is_already_off_is_not_an_error() {
        let dir = TempDir::new("absent");
        let path = entry_in(dir.path());
        sync(false, &path).expect("a missing entry already means off");
        assert!(!is_enabled(&path));
    }

    #[test]
    fn a_sync_that_changes_nothing_leaves_the_file_alone() {
        let dir = TempDir::new("noop");
        let path = entry_in(dir.path());
        sync(true, &path).expect("write");
        let first = fs::metadata(&path).and_then(|meta| meta.modified());
        let bytes = fs::read(&path).expect("read");

        sync(true, &path).expect("second sync");

        assert_eq!(fs::read(&path).expect("read"), bytes, "same contents");
        assert_eq!(
            fs::metadata(&path).and_then(|meta| meta.modified()).ok(),
            first.ok(),
            "no rewrite, so no new mtime"
        );
    }

    #[test]
    fn a_stale_temp_file_does_not_block_the_write() {
        // A previous run died between `write` and `rename`.
        let dir = TempDir::new("stale-tmp");
        let path = entry_in(dir.path());
        fs::create_dir_all(path.parent().expect("parent")).expect("autostart dir");
        let tmp = path.with_extension("desktop.tmp");
        fs::write(&tmp, b"half").expect("stale temp");

        sync(true, &path).expect("write");

        assert!(is_enabled(&path));
        assert!(!tmp.exists(), "the rename consumed the temp file");
    }

    #[test]
    fn the_switch_round_trips_on_disk() {
        let dir = TempDir::new("roundtrip");
        let path = entry_in(dir.path());
        for _ in 0..2 {
            sync(true, &path).expect("on");
            assert!(is_enabled(&path));
            sync(false, &path).expect("off");
            assert!(!is_enabled(&path));
        }
    }

    #[test]
    fn a_failed_write_reports_an_error_and_a_retry_clears_it() {
        let dir = TempDir::new("write-fail");
        let path = entry_in(dir.path());
        fs::create_dir_all(&path).expect("block the entry");

        let (key, arg) = sync_error(true, Some(&path));
        assert_eq!(key, ERROR_WRITE);
        assert!(!arg.is_empty(), "the reason travels");
        assert!(!is_enabled(&path));

        fs::remove_dir(&path).expect("clear the block");
        let (key, arg) = sync_error(true, Some(&path));
        assert_eq!(key, "", "a retry clears the error");
        assert_eq!(arg, "");
        assert!(is_enabled(&path));
    }

    #[test]
    fn a_failed_removal_reports_an_error_and_a_retry_clears_it() {
        let dir = TempDir::new("remove-fail");
        let path = entry_in(dir.path());
        fs::create_dir_all(&path).expect("block the removal");

        let (key, _) = sync_error(false, Some(&path));
        assert_eq!(key, ERROR_WRITE);

        fs::remove_dir(&path).expect("clear the block");
        let (key, _) = sync_error(false, Some(&path));
        assert_eq!(key, "", "a retry clears the error");
        assert!(!is_enabled(&path));
    }

    #[test]
    fn a_missing_config_home_is_an_error() {
        let (key, arg) = sync_error(true, None);
        assert_eq!(key, ERROR_NO_PATH);
        assert_eq!(arg, "");
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    /// Environment variables are process-wide, so the two tests that read them
    /// take this lock instead of relying on the test harness.
    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn with_config_home<T>(value: Option<&std::ffi::OsStr>, body: impl FnOnce() -> T) -> T {
        let _guard = ENV.lock().unwrap_or_else(|poison| poison.into_inner());
        let saved = std::env::var_os("XDG_CONFIG_HOME");
        let saved_home = std::env::var_os("HOME");
        // SAFETY: the lock above is the only access to these two variables.
        unsafe {
            match value {
                Some(value) => std::env::set_var("XDG_CONFIG_HOME", value),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
        }
        let result = body();
        unsafe {
            match &saved {
                Some(value) => std::env::set_var("XDG_CONFIG_HOME", value),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
            match &saved_home {
                Some(value) => std::env::set_var("HOME", value),
                None => std::env::remove_var("HOME"),
            }
        }
        result
    }

    #[test]
    fn an_absolute_config_home_is_used_as_is() {
        let home = Path::new("/home/someone");
        let resolved = with_config_home(Some(home.as_os_str()), autostart_dir);
        assert_eq!(resolved, Some(PathBuf::from("/home/someone/autostart")));
    }

    #[test]
    fn a_relative_config_home_is_ignored_in_favour_of_home() {
        // The XDG spec says a relative path is invalid; falling back keeps the
        // entry out of the process' working directory.
        let resolved = with_config_home(Some(std::ffi::OsStr::new("relative")), || {
            // SAFETY: inside the guard taken by `with_config_home`.
            unsafe { std::env::set_var("HOME", "/home/fallback") };
            autostart_dir()
        });
        assert_eq!(
            resolved,
            Some(PathBuf::from("/home/fallback/.config/autostart"))
        );
    }

    #[test]
    fn no_config_home_and_no_home_means_no_path() {
        let resolved = with_config_home(None, || {
            // SAFETY: inside the guard taken by `with_config_home`.
            unsafe { std::env::remove_var("HOME") };
            autostart_dir()
        });
        assert_eq!(resolved, None);
    }
}
