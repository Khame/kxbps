// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! CLI entry, index checks and sync helpers for the mirror helper.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use super::apply::apply;
use super::key_import::{KEYS_DIR, parse_key_imports, remove_key_in};
use super::{ApplyRequest, ApplyResult, Exit, INDEX_CHECK_TIMEOUT_MS, verify_repos};
use crate::mirror_config::{Backup, SYSTEM_DEFAULT_DIR, SystemConfig, read_config};
use crate::mirrors::PACKAGED_CATALOG_PATH;
use crate::repository_edit::SyncFailure;
use crate::xbps::parse_repos;

/// The absolute path of `xbps-query`.
pub const XBPS_QUERY: &str = "/usr/bin/xbps-query";

/// The absolute path of `xbps-install`.
pub const XBPS_INSTALL: &str = "/usr/bin/xbps-install";

/// Production entry: one URL, real commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cli {
    pub config_path: PathBuf,
    pub system_default_path: PathBuf,
    pub packaged_dir: PathBuf,
    pub catalog_path: PathBuf,
    pub url: Option<String>,
}

impl Cli {
    /// Parses exactly one base URL.
    pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Self {
        let mut values = args.into_iter();
        let url = values
            .next()
            .and_then(|value| value.into_string().ok())
            .filter(|value| !value.starts_with('-'))
            .filter(|_| values.next().is_none());
        Self {
            config_path: PathBuf::from(crate::mirror_config::SYSTEM_CONFIG_PATH),
            system_default_path: PathBuf::from(SYSTEM_DEFAULT_CONFIG_PATH),
            packaged_dir: PathBuf::from(SYSTEM_DEFAULT_DIR),
            catalog_path: PathBuf::from(PACKAGED_CATALOG_PATH),
            url,
        }
    }

    /// English usage line for bad arguments.
    pub fn usage(program: &str) -> String {
        format!("usage: {program} <https://mirror.example/>")
    }

    /// Runs the real pipeline; polkit grants root.
    pub fn run(self) -> ApplyResult {
        let Some(url) = self.url else {
            return ApplyResult {
                exit: Exit::UrlRefused,
                url: String::new(),
                base: String::new(),
                backup: Backup::path_for(&self.config_path),
                detail: String::from("expected exactly one base URL"),
            };
        };
        apply(
            ApplyRequest {
                config_path: self.config_path,
                system_default_path: self.system_default_path,
                packaged_dir: self.packaged_dir,
                catalog_path: self.catalog_path,
                verify: Box::new(run_verify),
                sync: Box::new(sync_indexes),
                check: Box::new(check_repository),
            },
            &url,
        )
    }
}

/// Runs xbps-query -L and checks URL.
fn run_verify(url: &str) -> Result<(), String> {
    let output = Command::new(command_path(XBPS_QUERY))
        .arg("-L")
        .stdin(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() => {
            verify_repos(&String::from_utf8_lossy(&output.stdout), url)
        }
        Ok(output) => Err(format!(
            "xbps-query -L exited {}: {}",
            output.status.code().unwrap_or(-1),
            last_line(&String::from_utf8_lossy(&output.stderr))
        )),
        Err(error) => Err(error.to_string()),
    }
}

/// Syncs all indexes, checks one.
pub fn sync_and_check(url: &str) -> Result<(), SyncFailure> {
    let output = Command::new(command_path(XBPS_INSTALL))
        .arg("-S")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| SyncFailure::Detail(error.to_string()))?;
    finish_add_sync(url, output, None)
}

/// Syncs, answers only the confirmed key.
pub fn sync_and_check_confirmed(url: &str, fingerprint: &str) -> Result<(), SyncFailure> {
    let mut child = Command::new(command_path(XBPS_INSTALL))
        .arg("-S")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| SyncFailure::Detail(error.to_string()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all("y\n".repeat(64).as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|error| SyncFailure::Detail(error.to_string()))?;
    finish_add_sync(url, output, Some(fingerprint))
}

/// Turns a sync run into the add result.
fn finish_add_sync(url: &str, output: Output, confirmed: Option<&str>) -> Result<(), SyncFailure> {
    let keys = parse_key_imports(&String::from_utf8_lossy(&output.stdout));
    if let Some(confirmed) = confirmed
        && let Some(other) = keys.iter().find(|key| key.fingerprint != confirmed)
    {
        remove_key_in(Path::new(KEYS_DIR), &other.fingerprint).map_err(|error| {
            SyncFailure::Detail(format!(
                "unconfirmed key {} could not be removed: {error}",
                other.fingerprint
            ))
        })?;
        return Err(SyncFailure::KeyImport(other.clone()));
    }
    if !output.status.success() {
        if confirmed.is_none()
            && let Some(key) = keys.into_iter().find(|key| key.url == url)
        {
            return Err(SyncFailure::KeyImport(key));
        }
        return Err(SyncFailure::Detail(format!(
            "xbps-install -S exited {}: {}",
            output.status.code().unwrap_or(-1),
            last_line(&String::from_utf8_lossy(&output.stderr))
        )));
    }
    check_repository(url).map_err(SyncFailure::Detail)
}

/// Confirms the URL's fresh index.
fn check_repository(url: &str) -> Result<(), String> {
    let fresh = run_query(&index_check_argv(url), INDEX_CHECK_TIMEOUT_MS)?;
    require_index(&fresh, url, "xbps-query -M -i -L")?;
    let disk = run_query(&index_disk_argv(url), INDEX_CHECK_TIMEOUT_MS)?;
    require_index(&disk, url, "xbps-query -i -L")
}

/// Fresh index check argv.
pub fn index_check_argv(url: &str) -> Vec<String> {
    vec![
        String::from(XBPS_QUERY),
        String::from("-M"),
        String::from("-i"),
        String::from("-L"),
        String::from("--repository"),
        url.to_owned(),
    ]
}

/// On-disk index check argv.
pub fn index_disk_argv(url: &str) -> Vec<String> {
    vec![
        String::from(XBPS_QUERY),
        String::from("-i"),
        String::from("-L"),
        String::from("--repository"),
        url.to_owned(),
    ]
}

/// One URL's count, if listed.
pub fn index_count(listing: &str, url: &str) -> Option<i64> {
    parse_repos(listing)
        .ok()?
        .into_iter()
        .find(|repo| repo.url == url)
        .map(|repo| repo.count)
}

/// Exit code or signal.
fn status_text(status: &ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exit {code}"),
        (None, Some(signal)) => format!("signal {signal}"),
        (None, None) => String::from("unknown status"),
    }
}

/// Requires successful query and index.
fn require_index(output: &Output, url: &str, command: &str) -> Result<(), String> {
    if !output.status.success() {
        let stderr = last_line(&String::from_utf8_lossy(&output.stderr));
        let status = status_text(&output.status);
        return Err(if stderr.is_empty() {
            format!("{command} failed ({status})")
        } else {
            format!("{command} failed ({status}): {stderr}")
        });
    }
    let listing = String::from_utf8_lossy(&output.stdout);
    match index_count(&listing, url) {
        Some(count) if count >= 0 => Ok(()),
        Some(count) => Err(format!(
            "{command} reports no index for {url} (count {count})"
        )),
        None => Err(format!("{command} did not list {url}")),
    }
}

/// Runs one query with deadline.
pub(super) fn run_query(argv: &[String], timeout_ms: u64) -> Result<Output, String> {
    use std::io::Read;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError};

    /// Drains one pipe concurrently.
    fn reader(mut pipe: impl Read + Send + 'static) -> Receiver<std::io::Result<Vec<u8>>> {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let result = pipe.read_to_end(&mut buffer).map(|_| buffer);
            let _ = sender.send(result);
        });
        receiver
    }

    /// Collects one drained pipe.
    fn drain(
        receiver: Receiver<std::io::Result<Vec<u8>>>,
        program: &str,
        deadline: Instant,
    ) -> Result<Vec<u8>, String> {
        match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ok(bytes)) => Ok(bytes),
            Ok(Err(error)) => Err(format!("{program}: read failed: {error}")),
            Err(RecvTimeoutError::Timeout) => {
                Err(format!("{program}: output not drained before deadline"))
            }
            Err(RecvTimeoutError::Disconnected) => Err(format!("{program}: output reader stopped")),
        }
    }

    let program = command_path(&argv[0]);
    let mut child = Command::new(&program)
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    let stdout = reader(child.stdout.take().expect("stdout pipe"));
    let stderr = reader(child.stderr.take().expect("stderr pipe"));
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} timed out after {timeout_ms} ms"));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program}: wait failed: {error}"));
            }
        }
    };
    let stdout = drain(stdout, &program, deadline)?;
    let stderr = drain(stderr, &program, deadline)?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Runs xbps-install -S; Err is one line.
pub fn sync_indexes() -> Result<(), String> {
    let output = Command::new(command_path(XBPS_INSTALL))
        .arg("-S")
        .stdin(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(format!(
            "xbps-install -S exited {}: {}",
            output.status.code().unwrap_or(-1),
            last_line(&String::from_utf8_lossy(&output.stderr))
        )),
        Err(error) => Err(error.to_string()),
    }
}

/// Last non-empty stderr line.
pub fn last_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
}

/// Helper path authorized by polkit.
pub use crate::transaction::MIRROR_APPLY_PATH as HELPER_PATH;

/// Config path kept for a thin main.
pub fn config_path() -> &'static Path {
    Path::new(crate::mirror_config::SYSTEM_CONFIG_PATH)
}

/// Packaged default, read for the tail.
pub use crate::mirror_config::SYSTEM_DEFAULT_PATH as SYSTEM_DEFAULT_CONFIG_PATH;

/// The parsed main config, admin or packaged default.
pub fn repository_config(config_path: &Path, default_path: &Path) -> Option<SystemConfig> {
    read_config(config_path)
        .or_else(|_| read_config(default_path))
        .ok()
}

/// The repository tail this system uses.
pub fn repository_tail(config_path: &Path, default_path: &Path) -> String {
    repository_config(config_path, default_path)
        .map(|config| config.tail)
        .unwrap_or_default()
}

/// The absolute xbps path; tests may overrride.
pub fn command_path(name: &str) -> String {
    #[cfg(test)]
    if let Some(dir) = std::env::var_os("KXBPS_XBPS_BIN_DIR") {
        let file = Path::new(name)
            .file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new(name));
        return Path::new(&dir).join(file).to_string_lossy().into_owned();
    }
    name.to_owned()
}
