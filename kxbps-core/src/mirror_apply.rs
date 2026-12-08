// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The engine behind `kxbps-mirror-apply`: validate, write with a backup,
//! verify, then sync; paths and commands are injected for tests.
//!
//! ```
//! use kxbps_core::mirror_apply::{Exit, check_url};
//!
//! assert_eq!(Exit::from_code(4), Some(Exit::VerifyFailed));
//! assert!(check_url("http://repo-default.voidlinux.org/").is_err());
//! ```

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use crate::mirror_config::{
    Backup, ConfigError, Previous, check_base_url, current_url, read_config, render_config, revert,
    snapshot_previous, write_config_atomic,
};
use crate::probe::{ProbeError, check_probe_url};
use crate::xbps::parse_repos;

/// The helper's exit code: what the job shows and what the caller maps to a
/// message. Numbers are the documented contract, not an internal detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// Written and verified.
    Ok = 0,
    /// The URL was refused before any write: plain HTTP, malformed, or not a
    /// base URL.
    UrlRefused = 2,
    /// The configuration could not be written (including a symlinked target).
    WriteFailed = 3,
    /// `xbps-query -L` does not list the new URL, and the previous file was
    /// restored.
    VerifyFailed = 4,
    /// The verification failed and the revert failed too.
    VerifyAndRevertFailed = 5,
    /// The configuration is written and verified, but `xbps-install -S` failed
    /// or the new repository did not deliver its index: the previous file is
    /// restored, because a mirror that cannot deliver an index is not a working
    /// repository.
    SyncFailed = 6,
}

impl Exit {
    /// The documented code as a process exit status.
    pub const fn code(self) -> i32 {
        self as i32
    }

    /// The reverse mapping; `None` for a code this helper never returns.
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Ok),
            2 => Some(Self::UrlRefused),
            3 => Some(Self::WriteFailed),
            4 => Some(Self::VerifyFailed),
            5 => Some(Self::VerifyAndRevertFailed),
            6 => Some(Self::SyncFailed),
            _ => None,
        }
    }

    /// Stable translation key for the UI; empty on success.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Ok => "",
            Self::UrlRefused => "errorMirrorUrlRefused",
            Self::WriteFailed => "errorMirrorWrite",
            Self::VerifyFailed => "errorMirrorVerify",
            Self::VerifyAndRevertFailed => "errorMirrorRevert",
            Self::SyncFailed => "mirrorSyncFailed",
        }
    }

    /// The arguments for [`Self::key`]; the URL for a refusal, nothing for
    /// the rest, whose detail the job attaches from the helper's stderr.
    pub fn args(self, url: &str) -> Vec<String> {
        match self {
            Self::UrlRefused => vec![url.to_owned()],
            _ => Vec::new(),
        }
    }
}

/// A base URL accepted by the helper, normalised to one trailing `/`.
pub fn check_url(url: &str) -> Result<String, String> {
    if let Err(ProbeError::PlainHttp) = check_probe_url(url) {
        return Err(String::from("plain HTTP is not allowed"));
    }
    check_base_url(url).map_err(|error| error.reason_text().to_owned())
}

/// Verifies one URL against the `xbps-query -L` listing. `Err` carries the
/// reason the job shows.
pub type VerifyFn<'a> = dyn FnMut(&str) -> Result<(), String> + 'a;

/// Fetches the indexes of the configured repositories.
pub type SyncFn<'a> = dyn FnMut() -> Result<(), String> + 'a;

/// Post-sync check of one repository.
pub type CheckFn<'a> = dyn FnMut(&str) -> Result<(), String> + 'a;

/// Bounds one index check.
pub const INDEX_CHECK_TIMEOUT_MS: u64 = 60_000;

/// Everything one Apply touches, all of it outer-world state, so tests hand in a
/// temporary directory and closures instead of root and xbps.
pub struct ApplyRequest<'a> {
    pub config_path: PathBuf,
    /// The packaged default, read only when `config_path` is missing or
    /// unreadable: it names the repository tail of this system (`musl`).
    pub system_default_path: PathBuf,
    pub verify: Box<VerifyFn<'a>>,
    pub sync: Box<SyncFn<'a>>,
    pub check: Box<CheckFn<'a>>,
}

/// What one Apply did, for the report and the job label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyResult {
    pub exit: Exit,
    /// The URL xbps now resolves, `<base>current`.
    pub url: String,
    /// The normalised base that was written; empty when the URL was refused.
    pub base: String,
    /// The backup path, whether or not a backup was needed.
    pub backup: PathBuf,
    /// The last failure reason, in English, for the job's stderr tail.
    pub detail: String,
}

impl ApplyResult {
    /// True only for [`Exit::Ok`].
    pub fn ok(&self) -> bool {
        self.exit == Exit::Ok
    }
}

/// True when `xbps-query -L` lists `url`, whatever index count it carries.
pub fn verify_repos(listing: &str, url: &str) -> Result<(), String> {
    let repos = parse_repos(listing).map_err(|error| error.to_string())?;
    match repos.iter().find(|repo| repo.url == url) {
        Some(_) => Ok(()),
        None => Err(format!("{url} is not listed by xbps-query -L")),
    }
}

/// Applies a mirror: validate, write, verify, revert on failure.
pub fn apply(mut request: ApplyRequest<'_>, url: &str) -> ApplyResult {
    let backup = Backup::path_for(&request.config_path);
    let base = match check_url(url) {
        Ok(base) => base,
        Err(detail) => {
            return ApplyResult {
                exit: Exit::UrlRefused,
                url: url.to_owned(),
                base: String::new(),
                backup,
                detail,
            };
        }
    };
    let tail = repository_tail(&request.config_path, &request.system_default_path);
    let current = current_url(&base, &tail);
    let previous: Previous = match snapshot_previous(&request.config_path) {
        Ok(previous) => previous,
        Err(error) => {
            return ApplyResult {
                exit: Exit::WriteFailed,
                url: current,
                base,
                backup,
                detail: describe(&error),
            };
        }
    };
    let content = render_config(&base, &tail);
    if let Err(error) = write_config_atomic(&request.config_path, content.as_bytes(), Backup::Keep)
    {
        // A write that failed halfway leaves nothing behind; a failed backup has
        // already been reported.
        return ApplyResult {
            exit: Exit::WriteFailed,
            url: current,
            base,
            backup,
            detail: describe(&error),
        };
    }

    if let Err(detail) = (request.verify)(&current) {
        return revert_after(Exit::VerifyFailed, previous, current, base, backup, detail);
    }

    // The file is correct, so a failed sync is the last step: the mirror
    // answered `xbps-query -L` but could not deliver an index, and the previous
    // configuration goes back so xbps keeps a repository it can read.
    if let Err(detail) = (request.sync)() {
        return revert_after(Exit::SyncFailed, previous, current, base, backup, detail);
    }
    // Global exit hides per-URL failure.
    if let Err(detail) = (request.check)(&current) {
        return revert_after(Exit::SyncFailed, previous, current, base, backup, detail);
    }
    ApplyResult {
        exit: Exit::Ok,
        url: current,
        base,
        backup,
        detail: String::new(),
    }
}

/// The failure path after the write: revert, then report `exit`, or 5 when the
/// revert failed too.
fn revert_after(
    exit: Exit,
    previous: Previous,
    url: String,
    base: String,
    backup: PathBuf,
    detail: String,
) -> ApplyResult {
    let (exit, detail) = match revert(&previous) {
        Ok(()) => (exit, detail),
        Err(error) => (
            Exit::VerifyAndRevertFailed,
            format!("{detail}; revert failed: {}", describe(&error)),
        ),
    };
    ApplyResult {
        exit,
        url,
        base,
        backup,
        detail,
    }
}

/// One English sentence describing a configuration error and its path.
pub fn describe(error: &ConfigError) -> String {
    match error {
        ConfigError::Parse { line, .. } => {
            format!("line {line:?}: {}", error.reason_text())
        }
        ConfigError::Read { path, reason } | ConfigError::Write { path, reason } => {
            format!("{}: {reason}", path.display())
        }
        ConfigError::Missing { path } | ConfigError::Symlink { path } => {
            format!("{}: {error}", path.display())
        }
    }
}

/// The argv of the verification command: `xbps-query -L`.
pub fn verify_argv() -> Vec<String> {
    vec![String::from(XBPS_QUERY), String::from("-L")]
}

/// The argv of the sync command: `xbps-install -S`.
pub fn sync_argv() -> Vec<String> {
    vec![String::from(XBPS_INSTALL), String::from("-S")]
}

/// The absolute path of `xbps-query`.
pub const XBPS_QUERY: &str = "/usr/bin/xbps-query";

/// The absolute path of `xbps-install`.
pub const XBPS_INSTALL: &str = "/usr/bin/xbps-install";

/// The production entry point: one base URL argument, the real commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cli {
    pub config_path: PathBuf,
    pub system_default_path: PathBuf,
    pub url: Option<String>,
}

impl Cli {
    /// Parses the helper's arguments: exactly one base URL, nothing else.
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
            url,
        }
    }

    /// A short English usage line, printed on a refused argument list.
    pub fn usage(program: &str) -> String {
        format!("usage: {program} <https://mirror.example/>")
    }

    /// Runs the real pipeline; polkit is what makes this process root.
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
                verify: Box::new(run_verify),
                sync: Box::new(sync_indexes),
                check: Box::new(check_repository),
            },
            &url,
        )
    }
}

/// Runs `xbps-query -L` and checks the new URL is listed.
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
pub fn sync_and_check(url: &str) -> Result<(), String> {
    sync_indexes()?;
    check_repository(url)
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

/// Requires a successful query and the URL's index.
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
fn run_query(argv: &[String], timeout_ms: u64) -> Result<Output, String> {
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

/// Runs `xbps-install -S`; `Err` is the one line the job shows.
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

/// The last non-empty line of a command's stderr, for a job label.
pub fn last_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
}

/// Where the helper's binary lives; polkit authorizes this exact path. The
/// string is owned by [`crate::transaction`], which builds the argv.
pub use crate::transaction::MIRROR_APPLY_PATH as HELPER_PATH;

/// The config path a test or the helper writes, kept here so the binary stays a
/// thin `main`.
pub fn config_path() -> &'static Path {
    Path::new(crate::mirror_config::SYSTEM_CONFIG_PATH)
}

/// The packaged default repository file, read for the tail only when the
/// administrator's file is missing or unreadable.
pub use crate::mirror_config::SYSTEM_DEFAULT_PATH as SYSTEM_DEFAULT_CONFIG_PATH;

/// The repository tail this system uses.
pub fn repository_tail(config_path: &Path, default_path: &Path) -> String {
    read_config(config_path)
        .or_else(|_| read_config(default_path))
        .map(|config| config.tail)
        .unwrap_or_default()
}

/// The production path of an xbps command.
pub fn command_path(name: &str) -> String {
    match std::env::var_os("KXBPS_XBPS_BIN_DIR") {
        Some(dir) => {
            let file = Path::new(name)
                .file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new(name));
            Path::new(&dir).join(file).to_string_lossy().into_owned()
        }
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const MAIN: &str = "repository=https://repo-de.voidlinux.org/current\n";
    const GOOD: &str = "https://repo-default.voidlinux.org/";

    use crate::test_support::temp_dir as tempdir;

    fn listing(url: &str, count: i64) -> String {
        format!("{count} {url} (RSA signed)\n")
    }

    /// A happy-path request: `-L` lists the new URL.
    fn request<'a>(config_path: &Path) -> ApplyRequest<'a> {
        ApplyRequest {
            config_path: config_path.to_path_buf(),
            system_default_path: default_beside(config_path),
            verify: Box::new(|url| {
                if url == "https://repo-default.voidlinux.org/current" {
                    Ok(())
                } else {
                    Err(format!("{url} is not listed by xbps-query -L"))
                }
            }),
            sync: Box::new(|| Ok(())),
            check: Box::new(|_| Ok(())),
        }
    }

    /// A packaged default that does not exist, so the fixture alone decides.
    fn default_beside(config_path: &Path) -> PathBuf {
        config_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("00-repository-main.packaged.conf")
    }

    /// Turns the target into a symlink once, so the revert cannot restore it.
    fn break_revert(path: &Path) {
        fs::remove_file(path).expect("remove the written file");
        symlink("/nonexistent", path).expect("symlink in the way");
    }

    #[test]
    fn the_exit_codes_are_2_3_4_5() {
        assert_eq!(Exit::Ok.code(), 0);
        assert_eq!(Exit::UrlRefused.code(), 2);
        assert_eq!(Exit::WriteFailed.code(), 3);
        assert_eq!(Exit::VerifyFailed.code(), 4);
        assert_eq!(Exit::VerifyAndRevertFailed.code(), 5);
        for exit in [
            Exit::Ok,
            Exit::UrlRefused,
            Exit::WriteFailed,
            Exit::VerifyFailed,
            Exit::VerifyAndRevertFailed,
        ] {
            assert_eq!(Exit::from_code(exit.code()), Some(exit));
        }
        assert_eq!(Exit::from_code(1), None);
        assert_eq!(Exit::from_code(126), None);
        assert_eq!(Exit::SyncFailed.code(), 6);
        assert_eq!(Exit::from_code(6), Some(Exit::SyncFailed));
        assert_eq!(Exit::SyncFailed.key(), "mirrorSyncFailed");
        assert_eq!(Exit::UrlRefused.key(), "errorMirrorUrlRefused");
        assert_eq!(Exit::VerifyFailed.key(), "errorMirrorVerify");
        assert_eq!(
            Exit::UrlRefused.args("https://x/"),
            [String::from("https://x/")]
        );
        assert!(Exit::WriteFailed.args("https://x/").is_empty());
    }

    #[test]
    fn a_failed_sync_restores_the_previous_file_and_reports_six() {
        let dir = tempdir("sync-fails");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("the previous configuration");
        let mut request = request(&path);
        request.sync = Box::new(|| Err(String::from("network is down")));

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::SyncFailed);
        assert_eq!(result.detail, "network is down");
        assert_eq!(
            fs::read_to_string(&path).expect("the previous file is back"),
            MAIN,
            "a failed sync must leave a mirror xbps can still read"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_sync_does_not_run_when_the_verification_failed() {
        let dir = tempdir("no-sync");
        let path = dir.join("00-repository-main.conf");
        let mut request = request(&path);
        request.verify = Box::new(|_| Err(String::from("not listed")));
        request.sync = Box::new(|| panic!("a rejected configuration must not be synced"));
        request.check = Box::new(|_| panic!("a rejected configuration must not be checked"));

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::VerifyFailed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_post_sync_check_restores_the_previous_file_and_reports_six() {
        let dir = tempdir("check-fails");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("the previous configuration");
        let mut request = request(&path);
        request.check = Box::new(|url| Err(format!("no index for {url}")));

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::SyncFailed);
        assert_eq!(
            result.detail,
            "no index for https://repo-default.voidlinux.org/current"
        );
        assert_eq!(
            fs::read_to_string(&path).expect("the previous file is back"),
            MAIN,
            "an unverified index must leave a mirror xbps can still read"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_post_sync_check_and_revert_reports_five() {
        let dir = tempdir("check-revert");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("fixture");
        let mut request = request(&path);
        let target = path.clone();
        request.check = Box::new(move |_| {
            break_revert(&target);
            Err(String::from("index missing"))
        });

        let result = apply(request, GOOD);
        assert_eq!(
            result.exit,
            Exit::VerifyAndRevertFailed,
            "{}",
            result.detail
        );
        assert!(result.detail.contains("index missing"), "{}", result.detail);
        assert!(result.detail.contains("revert failed"), "{}", result.detail);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_check_runs_only_after_a_successful_sync() {
        let dir = tempdir("check-order");
        let path = dir.join("00-repository-main.conf");
        let mut request = request(&path);
        request.sync = Box::new(|| Err(String::from("network is down")));
        request.check = Box::new(|_| panic!("a failed sync must not be checked"));

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::SyncFailed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_check_sees_the_url_with_the_musl_tail() {
        let dir = tempdir("check-musl");
        let path = dir.join("00-repository-main.conf");
        fs::write(
            &path,
            "repository=https://repo-de.voidlinux.org/current/musl\n",
        )
        .expect("fixture");
        let mut request = request(&path);
        request.verify = Box::new(|_| Ok(()));
        request.check = Box::new(|url| {
            assert_eq!(url, "https://repo-default.voidlinux.org/current/musl");
            Ok(())
        });

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn index_count_reads_zero_negative_and_missing() {
        let url = "https://repo-default.voidlinux.org/current";
        assert_eq!(
            index_count(&format!("    0 {url} (RSA unsigned)\n"), url),
            Some(0),
            "an empty repository is valid"
        );
        assert_eq!(
            index_count(&format!("   -1 {url} (RSA maybe-signed)\n"), url),
            Some(-1)
        );
        assert_eq!(
            index_count(&format!("  14809 {url} (RSA signed)\n"), url),
            Some(14809)
        );
        assert_eq!(
            index_count("    7 https://other.example/current (RSA signed)\n", url),
            None,
            "another repository's line is not this URL's"
        );
        assert_eq!(index_count("", url), None);
        assert_eq!(index_count("not a listing\n", url), None);
    }

    #[test]
    fn the_index_checks_target_the_url_and_its_tail() {
        let url = "https://repo-default.voidlinux.org/current/musl";
        assert_eq!(
            index_check_argv(url),
            ["/usr/bin/xbps-query", "-M", "-i", "-L", "--repository", url]
        );
        assert_eq!(
            index_disk_argv(url),
            ["/usr/bin/xbps-query", "-i", "-L", "--repository", url]
        );
    }

    #[test]
    fn a_slow_query_is_killed_at_the_deadline() {
        let dir = tempdir("query-timeout");
        let bin = write_fake_xbps(&dir, "#!/bin/sh\nexec sleep 5\n");
        let argv = vec![String::from(XBPS_QUERY), String::from("-L")];
        let started = Instant::now();
        let detail =
            with_fake_xbps(&bin, || run_query(&argv, 100)).expect_err("a slow query must time out");
        assert!(detail.contains("timed out"), "{detail}");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the deadline is bounded"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_query_larger_than_the_pipe_buffer_completes() {
        for (name, script) in [
            (
                "stdout",
                "#!/bin/sh\nhead -c 1048576 /dev/zero | tr '\\0' x\nexit 0\n",
            ),
            (
                "stderr",
                "#!/bin/sh\nhead -c 1048576 /dev/zero | tr '\\0' x >&2\nexit 0\n",
            ),
            (
                "both",
                "#!/bin/sh\nhead -c 524288 /dev/zero | tr '\\0' x\nhead -c 524288 /dev/zero | tr '\\0' x >&2\nexit 0\n",
            ),
        ] {
            let dir = tempdir(&format!("query-big-{name}"));
            let bin = write_fake_xbps(&dir, script);
            let argv = vec![String::from(XBPS_QUERY), String::from("-L")];
            let started = Instant::now();
            let output = with_fake_xbps(&bin, || run_query(&argv, 5000))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(
                output.stdout.len() + output.stderr.len(),
                1_048_576,
                "{name}"
            );
            assert!(
                started.elapsed() < Duration::from_secs(4),
                "{name}: the output is drained while it runs"
            );
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_failed_fresh_query_is_not_success() {
        let dir = tempdir("query-fresh-status");
        let url = "https://review.example/current";
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  -S) exit 0 ;;\n  -M) echo '7 {url} (RSA signed)'; echo 'fatal error after listing' >&2; exit 1 ;;\n  -i) echo '7 {url} (RSA signed)' ;;\n  *) exit 9 ;;\nesac\n"
        );
        let bin = write_fake_xbps(&dir, &script);
        let detail = with_fake_xbps(&bin, || sync_and_check(url))
            .expect_err("a failed query is not success");
        assert!(detail.contains("exit 1"), "{detail}");
        assert!(detail.contains("fatal error after listing"), "{detail}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_disk_query_is_not_success() {
        let dir = tempdir("query-disk-status");
        let url = "https://review.example/current";
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  -S) exit 0 ;;\n  -M) echo '7 {url} (RSA signed)' ;;\n  -i) echo '7 {url} (RSA signed)'; echo 'disk query failed' >&2; exit 1 ;;\n  *) exit 9 ;;\nesac\n"
        );
        let bin = write_fake_xbps(&dir, &script);
        let detail = with_fake_xbps(&bin, || sync_and_check(url))
            .expect_err("a failed query is not success");
        assert!(detail.contains("exit 1"), "{detail}");
        assert!(detail.contains("disk query failed"), "{detail}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_signalled_query_is_not_success() {
        let dir = tempdir("query-signal");
        let url = "https://review.example/current";
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  -S) exit 0 ;;\n  -M) echo '7 {url} (RSA signed)'; kill -TERM $$ ;;\n  -i) echo '7 {url} (RSA signed)' ;;\n  *) exit 9 ;;\nesac\n"
        );
        let bin = write_fake_xbps(&dir, &script);
        let detail = with_fake_xbps(&bin, || sync_and_check(url))
            .expect_err("a signalled query is not success");
        assert!(detail.contains("signal 15"), "{detail}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_sync_argv_is_xbps_install_dash_s() {
        assert_eq!(sync_argv(), ["/usr/bin/xbps-install", "-S"]);
    }

    #[test]
    fn a_plain_http_url_is_refused_before_any_write() {
        let dir = tempdir("refuse-http");
        let path = dir.join("00-repository-main.conf");
        let mut request = request(&path);
        request.verify = Box::new(|_| panic!("the verification must not run"));

        let result = apply(request, "http://repo-default.voidlinux.org/");
        assert_eq!(result.exit, Exit::UrlRefused);
        assert_eq!(result.detail, String::from("plain HTTP is not allowed"));
        assert!(!path.exists(), "a refused URL writes nothing");
        assert!(!result.backup.exists(), "a refused URL backs nothing up");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_current_url_and_junk_are_refused() {
        let dir = tempdir("refuse-more");
        let path = dir.join("00-repository-main.conf");
        for url in [
            "https://repo-de.voidlinux.org/current",
            "https://repo-de.voidlinux.org/current/",
            "https://repo-de.voidlinux.org/current/multilib",
            "https://repo-de.voidlinux.org/current/multilib/nonfree",
            "mirror.example",
            "ftp://mirror.example/",
            "https://",
            "https://user@mirror.example/",
        ] {
            let result = apply(request(&path), url);
            assert_eq!(result.exit, Exit::UrlRefused, "{url}");
            assert!(!path.exists(), "{url} wrote something");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_good_url_is_written_synced_and_verified() {
        let dir = tempdir("ok");
        let path = dir.join("00-repository-main.conf");
        let result = apply(request(&path), GOOD);
        assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
        assert_eq!(result.base, GOOD);
        assert_eq!(
            result.url, "https://repo-default.voidlinux.org/current",
            "the reported URL is what xbps resolves"
        );
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            render_config(GOOD, "")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn applying_to_a_musl_config_keeps_the_musl_tail() {
        let dir = tempdir("musl");
        let path = dir.join("00-repository-main.conf");
        fs::write(
            &path,
            "repository=https://repo-de.voidlinux.org/current/musl\n",
        )
        .expect("fixture");
        let mut request = request(&path);
        request.verify = Box::new(|url| {
            assert_eq!(url, "https://repo-default.voidlinux.org/current/musl");
            Ok(())
        });

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
        assert_eq!(
            result.url, "https://repo-default.voidlinux.org/current/musl",
            "the reported URL carries the tail xbps resolves"
        );
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            render_config(GOOD, "musl")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_config_takes_the_tail_from_the_packaged_default() {
        let dir = tempdir("musl-default");
        let path = dir.join("00-repository-main.conf");
        let default = default_beside(&path);
        fs::write(
            &default,
            "repository=https://repo-default.voidlinux.org/current/musl\n",
        )
        .expect("packaged default");
        let mut request = request(&path);
        request.system_default_path = default;
        request.verify = Box::new(|url| {
            assert_eq!(url, "https://repo-default.voidlinux.org/current/musl");
            Ok(())
        });

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            render_config(GOOD, "musl")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_config_falls_back_to_the_packaged_tail() {
        let dir = tempdir("musl-broken");
        let path = dir.join("00-repository-main.conf");
        let default = default_beside(&path);
        fs::write(&path, "repository=http://broken.example/\n").expect("fixture");
        fs::write(
            &default,
            "repository=https://repo-default.voidlinux.org/current/musl\n",
        )
        .expect("packaged default");
        let mut request = request(&path);
        request.system_default_path = default;
        request.verify = Box::new(|url| {
            assert_eq!(url, "https://repo-default.voidlinux.org/current/musl");
            Ok(())
        });

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            render_config(GOOD, "musl")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_any_tail_source_the_written_url_is_glibc() {
        let dir = tempdir("no-tail-source");
        let path = dir.join("00-repository-main.conf");
        let request = request(&path);
        assert!(!default_beside(&path).exists());

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
        assert_eq!(result.url, "https://repo-default.voidlinux.org/current");
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            render_config(GOOD, "")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_backs_up_an_existing_file_and_writes_a_0644_one() {
        let dir = tempdir("backup");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("fixture");
        let result = apply(request(&path), GOOD);
        assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
        assert_eq!(fs::read_to_string(&result.backup).expect("backup"), MAIN);
        assert_eq!(
            fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
            0o644
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_without_an_existing_file_writes_one_and_removes_it_on_revert() {
        let dir = tempdir("no-existing");
        let path = dir.join("00-repository-main.conf");
        let mut request = request(&path);
        request.verify = Box::new(|_| Err(String::from("broken mirror")));

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::VerifyFailed);
        assert!(
            !path.exists(),
            "the file did not exist before the apply, so the revert removes it"
        );
        assert!(result.detail.contains("broken mirror"), "{}", result.detail);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failing_verify_restores_the_previous_bytes() {
        let dir = tempdir("verify-fail");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("fixture");
        let before = fs::read(&path).expect("read");
        let mut request = request(&path);
        request.verify = Box::new(|_| Err(String::from("repo-default unreachable")));

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::VerifyFailed, "{}", result.detail);
        assert_eq!(fs::read(&path).expect("read"), before);
        assert_eq!(
            fs::read_to_string(&result.backup).expect("backup"),
            MAIN,
            "the backup keeps the previous bytes even after a revert"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_listing_without_the_new_url_fails_and_reverts() {
        let dir = tempdir("verify-stale");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("fixture");
        let mut request = request(&path);
        request.verify = Box::new(|url| Err(format!("{url} is not listed by xbps-query -L")));

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::VerifyFailed);
        assert!(result.detail.contains("not listed"), "{}", result.detail);
        assert_eq!(fs::read_to_string(&path).expect("read"), MAIN);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failing_verify_with_a_failing_revert_reports_both() {
        let dir = tempdir("revert-fail");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("fixture");
        let mut request = request(&path);
        // The verification fails, and it leaves a symlink in the target's place
        // so the revert cannot put the previous bytes back.
        let target = path.clone();
        request.verify = Box::new(move |_| {
            break_revert(&target);
            Err(String::from("verify broke"))
        });

        let result = apply(request, GOOD);
        assert_eq!(
            result.exit,
            Exit::VerifyAndRevertFailed,
            "{}",
            result.detail
        );
        assert_eq!(result.exit.code(), 5);
        assert!(result.detail.contains("verify broke"), "{}", result.detail);
        assert!(result.detail.contains("revert failed"), "{}", result.detail);
        assert_eq!(
            fs::read_to_string(&result.backup).expect("backup"),
            MAIN,
            "the backup still holds the original bytes"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_symlinked_config_is_refused_with_a_write_error() {
        let dir = tempdir("symlink");
        let real = dir.join("real.conf");
        fs::write(&real, MAIN).expect("fixture");
        let link = dir.join("00-repository-main.conf");
        symlink(&real, &link).expect("symlink");
        let request = request(&link);

        let result = apply(request, GOOD);
        assert_eq!(result.exit, Exit::WriteFailed);
        assert_eq!(result.exit.code(), 3);
        assert_eq!(fs::read_to_string(&real).expect("read"), MAIN);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_repos_accepts_the_new_url_and_rejects_a_stale_one() {
        let text = listing("https://repo-default.voidlinux.org/current", 42);
        assert_eq!(
            verify_repos(&text, "https://repo-default.voidlinux.org/current"),
            Ok(())
        );
        assert!(verify_repos(&text, "https://repo-de.voidlinux.org/current").is_err());
    }

    #[test]
    fn a_repo_listed_without_an_index_still_verifies() {
        let text = listing("https://repo-default.voidlinux.org/current", -1);
        assert_eq!(
            verify_repos(&text, "https://repo-default.voidlinux.org/current"),
            Ok(())
        );
    }

    #[test]
    fn verify_repos_fails_on_output_it_cannot_read() {
        assert!(verify_repos("not a listing\n", "https://a/current").is_err());
    }

    #[test]
    fn verify_repos_accepts_a_maybe_signed_repository() {
        let text =
            String::from("5 https://repo-default.voidlinux.org/current (RSA maybe-signed)\n");
        assert_eq!(
            verify_repos(&text, "https://repo-default.voidlinux.org/current"),
            Ok(())
        );
    }

    #[test]
    fn the_verify_argv_is_xbps_query_l() {
        let argv = verify_argv();
        assert_eq!(argv, ["/usr/bin/xbps-query", "-L"]);
    }

    #[test]
    fn check_url_normalises_the_base_and_refuses_the_rest() {
        assert_eq!(
            check_url("https://repo-default.voidlinux.org").as_deref(),
            Ok(GOOD)
        );
        assert!(check_url("https://repo-default.voidlinux.org/current").is_err());
        assert!(check_url("http://repo-default.voidlinux.org/").is_err());
        assert!(check_url("").is_err());
    }

    #[test]
    fn the_cli_takes_exactly_one_url() {
        let cli = Cli::parse([OsString::from("https://repo-default.voidlinux.org/")]);
        assert_eq!(cli.url.as_deref(), Some(GOOD));
        assert_eq!(
            cli.config_path,
            PathBuf::from("/etc/xbps.d/00-repository-main.conf")
        );
        assert!(Cli::parse(std::iter::empty::<OsString>()).url.is_none());
        assert!(
            Cli::parse([OsString::from("https://a/"), OsString::from("https://b/")])
                .url
                .is_none(),
            "two URLs are not guessed between"
        );
        assert!(Cli::parse([OsString::from("--help")]).url.is_none());
        assert_eq!(
            Cli::usage("kxbps-mirror-apply"),
            "usage: kxbps-mirror-apply <https://mirror.example/>"
        );
    }

    #[test]
    fn a_refused_argument_list_ends_on_exit_code_2() {
        let normal = Cli::parse([
            OsString::from("https://a.example/"),
            OsString::from("https://b.example/"),
        ]);
        assert!(normal.url.is_none(), "two arguments are never guessed");
        let refused = normal.run();
        assert_eq!(refused.exit, Exit::UrlRefused);
        assert_eq!(refused.exit.code(), 2, "the binary exits with this code");
        assert!(
            refused.detail.contains("expected exactly one base URL"),
            "{}",
            refused.detail
        );
        assert_eq!(refused.url, "", "nothing was attempted");
    }

    /// A CLI over a private config path, so `run` never touches `/etc`.
    fn cli_over(config_path: &Path, url: Option<&str>) -> Cli {
        Cli {
            config_path: config_path.to_path_buf(),
            system_default_path: default_beside(config_path),
            url: url.map(str::to_owned),
        }
    }

    #[test]
    fn the_cli_writes_and_verifies_with_the_fake_commands() {
        let dir = tempdir("cli-ok");
        let path = dir.join("00-repository-main.conf");
        let listing = format!("7 {GOOD}current (RSA signed)");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  -L|-M|-i) echo '{listing}' ;;\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n"
        );
        let bin = write_fake_xbps(&dir, &script);

        let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
        assert_eq!(
            result.exit,
            Exit::Ok,
            "{} | bin dir {}",
            result.detail,
            bin.display()
        );
        assert_eq!(result.base, GOOD);
        assert_eq!(
            fs::read_to_string(&path).expect("written"),
            render_config(GOOD, "")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dead_index_after_the_sync_ends_on_six_and_restores_the_config() {
        let dir = tempdir("cli-check-negative");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("the previous configuration");
        let url = format!("{GOOD}current");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  -L|-i) echo '7 {url} (RSA signed)' ;;\n  -M) echo '   -1 {url} (RSA maybe-signed)' ;;\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n"
        );
        let bin = write_fake_xbps(&dir, &script);

        let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
        assert_eq!(result.exit, Exit::SyncFailed, "{}", result.detail);
        assert!(
            result.detail.contains("reports no index"),
            "the negative count is the reason: {}",
            result.detail
        );
        assert_eq!(
            fs::read_to_string(&path).expect("the previous file is back"),
            MAIN,
            "a mirror without an index must not stay configured"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_query_after_the_sync_reverts_and_reports_six() {
        let dir = tempdir("cli-check-status");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("the previous configuration");
        let url = format!("{GOOD}current");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  -L|-i) echo '7 {url} (RSA signed)' ;;\n  -M) echo '7 {url} (RSA signed)'; echo 'query failed' >&2; exit 1 ;;\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n"
        );
        let bin = write_fake_xbps(&dir, &script);

        let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
        assert_eq!(result.exit, Exit::SyncFailed, "{}", result.detail);
        assert!(result.detail.contains("exit 1"), "{}", result.detail);
        assert!(result.detail.contains("query failed"), "{}", result.detail);
        assert_eq!(
            fs::read_to_string(&path).expect("the previous file is back"),
            MAIN,
            "a failed query must not leave the mirror configured"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_index_listing_after_the_sync_ends_on_six() {
        for (answer, why) in [("echo 'garbage'", "malformed"), ("exit 0", "missing")] {
            let dir = tempdir(&format!("cli-check-{why}"));
            let path = dir.join("00-repository-main.conf");
            fs::write(&path, MAIN).expect("the previous configuration");
            let url = format!("{GOOD}current");
            let script = format!(
                "#!/bin/sh\ncase \"$1\" in\n  -L|-i) echo '7 {url} (RSA signed)' ;;\n  -M) {answer} ;;\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n"
            );
            let bin = write_fake_xbps(&dir, &script);

            let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
            assert_eq!(result.exit, Exit::SyncFailed, "{why}: {}", result.detail);
            assert!(
                result.detail.contains("did not list"),
                "{why}: {}",
                result.detail
            );
            assert_eq!(
                fs::read_to_string(&path).expect("the previous file is back"),
                MAIN
            );
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_failing_sync_through_the_cli_ends_on_six_and_restores_the_config() {
        let dir = tempdir("cli-sync");
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("the previous configuration");
        let listing = format!("7 {GOOD}current (RSA signed)");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  -L) echo '{listing}' ;;\n  -S) echo 'index fetch failed' >&2; exit 1 ;;\n  *) exit 9 ;;\nesac\n"
        );
        let bin = write_fake_xbps(&dir, &script);

        let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
        assert_eq!(result.exit, Exit::SyncFailed);
        assert!(
            result.detail.contains("index fetch failed"),
            "{}",
            result.detail
        );
        assert_eq!(
            fs::read_to_string(&path).expect("the previous file is back"),
            MAIN,
            "a failed sync leaves the mirror that was there before"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_verify_ends_on_a_documented_code_and_leaves_no_config() {
        // The fake fails the way a real `xbps-query -L` does with an unreadable
        // database: a non-zero exit and one stderr line.
        let dir = tempdir("cli-verify-fail");
        let path = dir.join("00-repository-main.conf");
        let script = "#!/bin/sh\ncase \"$1\" in\n  -L) echo 'xbps-query: database locked' >&2; exit 1 ;;\n  *) exit 9 ;;\nesac\n";
        let bin = write_fake_xbps(&dir, script);

        let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
        assert_eq!(
            result.exit,
            Exit::VerifyFailed,
            "a verification failure is code 4, not a panic: {}",
            result.detail
        );
        assert!(
            result.detail.contains("database locked"),
            "the helper keeps xbps' own sentence: {}",
            result.detail
        );
        assert!(!path.exists(), "the failed config was reverted");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Writes one executable script under both xbps names, so either command
    /// reaches it; `body` is the whole script.
    fn write_fake_xbps(dir: &Path, body: &str) -> PathBuf {
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).expect("bin dir");
        for name in ["xbps-install", "xbps-query"] {
            let path = bin.join(name);
            fs::write(&path, body).expect("script");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
        }
        bin
    }

    /// The lock every test that sets `KXBPS_XBPS_BIN_DIR` holds.
    static BIN_DIR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Runs `body` with both xbps commands answered by `bin/fake-xbps`.
    fn with_fake_xbps<T>(bin: &Path, body: impl FnOnce() -> T) -> T {
        let guard = BIN_DIR_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let saved = std::env::var_os("KXBPS_XBPS_BIN_DIR");
        // SAFETY: the lock above is the only access to this variable in the whole
        // suite, so no other thread reads it while it points at a test directory.
        let bin = bin.to_path_buf();
        unsafe { std::env::set_var("KXBPS_XBPS_BIN_DIR", &bin) };
        let answer = body();
        unsafe {
            match saved {
                Some(value) => std::env::set_var("KXBPS_XBPS_BIN_DIR", value),
                None => std::env::remove_var("KXBPS_XBPS_BIN_DIR"),
            }
        }
        drop(guard);
        answer
    }

    #[test]
    fn the_last_line_is_what_the_label_shows() {
        assert_eq!(last_line("a\nb\n\n"), "b");
        assert_eq!(last_line("only"), "only");
        assert_eq!(last_line(""), "");
    }

    #[test]
    fn a_base_from_the_mirror_catalog_is_accepted_and_renders_the_same_current() {
        for info in crate::mirrors::builtin_mirrors() {
            if info.url.starts_with("http://") {
                assert_eq!(
                    apply_http_refusal(&info.url),
                    Exit::UrlRefused,
                    "{}",
                    info.url
                );
                continue;
            }
            let base = check_url(&info.url).unwrap_or_else(|error| panic!("{}: {error}", info.url));
            assert_eq!(base, info.url, "{} keeps its exact spelling", info.url);
            let text = render_config(&base, "");
            assert!(
                text.ends_with(&format!("repository={}current\n", info.url)),
                "{text}"
            );
        }
    }

    fn apply_http_refusal(url: &str) -> Exit {
        let dir = tempdir("catalog-http");
        let result = apply(request(&dir.join("00-repository-main.conf")), url);
        let _ = fs::remove_dir_all(&dir);
        result.exit
    }

    #[test]
    fn the_helper_path_is_the_one_the_policy_authorizes() {
        assert_eq!(HELPER_PATH, "/usr/libexec/kxbps-mirror-apply");
        assert_eq!(
            config_path(),
            Path::new("/etc/xbps.d/00-repository-main.conf")
        );
    }

    #[test]
    fn describe_names_the_line_of_a_parse_error_and_the_path_of_an_io_error() {
        let parse = ConfigError::Parse {
            line: String::from("repository=http://x/"),
            reason: crate::mirror_config::ParseReason::PlainHttp,
        };
        assert!(
            describe(&parse).contains("plain http"),
            "{}",
            describe(&parse)
        );
        let missing = ConfigError::Missing {
            path: PathBuf::from("/etc/xbps.d/00-repository-main.conf"),
        };
        assert!(describe(&missing).contains("/etc/xbps.d/00-repository-main.conf"));
    }

    /// Serves repodata over HTTP.
    struct IndexServer {
        port: u16,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl IndexServer {
        fn start(body: Vec<u8>) -> Self {
            use std::io::{Read, Write};
            use std::net::TcpListener;
            use std::sync::Arc;
            use std::sync::atomic::AtomicBool;

            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let port = listener.local_addr().expect("addr").port();
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let handle = std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if flag.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let Ok(mut stream) = stream else {
                        continue;
                    };
                    let mut request = [0u8; 2048];
                    let read = stream.read(&mut request).unwrap_or(0);
                    let request = String::from_utf8_lossy(&request[..read]);
                    let path = request.split_whitespace().nth(1).unwrap_or("");
                    let (status, payload) = if path.ends_with("-repodata") {
                        ("200 OK", body.as_slice())
                    } else {
                        ("404 Not Found", &[][..])
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(payload);
                }
            });
            Self {
                port,
                stop,
                handle: Some(handle),
            }
        }
    }

    impl Drop for IndexServer {
        fn drop(&mut self) {
            use std::net::TcpStream;
            use std::sync::atomic::Ordering;

            self.stop.store(true, Ordering::SeqCst);
            let _ = TcpStream::connect(("127.0.0.1", self.port));
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    /// Real query, temp root.
    fn real_query(url: &str, root: &Path, conf: &Path, fresh: bool) -> String {
        let mut command = Command::new("xbps-query");
        if fresh {
            command.arg("-M");
        }
        command
            .args(["-i", "-L", "--repository", url])
            .arg("-r")
            .arg(root)
            .arg("-C")
            .arg(conf)
            .stdin(Stdio::null());
        let output = command.output().expect("xbps-query runs");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// Real fresh, stale, empty.
    #[test]
    fn real_xbps_separates_fresh_from_stale_and_accepts_zero() {
        use std::io::Write;

        if Command::new("xbps-query")
            .arg("-V")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            eprintln!("xbps-query is not installed; integration check skipped");
            return;
        }
        let dir = tempdir("real-index-check");
        let build = dir.join("build");
        fs::create_dir_all(&build).expect("build");
        fs::write(build.join("index.plist"), "").expect("index");
        fs::write(build.join("index-meta.plist"), "").expect("meta");
        let tar = Command::new("tar")
            .current_dir(&build)
            .args(["cf", "index.tar", "index.plist", "index-meta.plist"])
            .output()
            .expect("tar");
        assert!(tar.status.success());
        let tar = fs::read(build.join("index.tar")).expect("tar bytes");
        let mut gzip = Command::new("gzip")
            .args(["-9", "-c"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("gzip");
        gzip.stdin
            .take()
            .expect("stdin")
            .write_all(&tar)
            .expect("write");
        let repodata = gzip.wait_with_output().expect("gzip output").stdout;

        let server = IndexServer::start(repodata);
        let url = format!("http://127.0.0.1:{}/current/musl", server.port);
        let root = dir.join("root");
        let conf = dir.join("conf");
        fs::create_dir_all(root.join("var/db/xbps")).expect("db");
        fs::create_dir_all(&conf).expect("conf");
        fs::write(conf.join("10-repo.conf"), format!("repository={url}\n")).expect("conf");

        let sync = Command::new("xbps-install")
            .args(["-S", "-r"])
            .arg(&root)
            .arg("-C")
            .arg(&conf)
            .stdin(Stdio::null())
            .output()
            .expect("xbps-install runs");
        assert!(
            sync.status.success(),
            "{}",
            String::from_utf8_lossy(&sync.stderr)
        );

        let fresh = real_query(&url, &root, &conf, true);
        assert_eq!(
            index_count(&fresh, &url),
            Some(0),
            "a valid empty repository is fresh: {fresh}"
        );
        let disk = real_query(&url, &root, &conf, false);
        assert_eq!(index_count(&disk, &url), Some(0), "{disk}");

        // Healthy extra conceals dead URL.
        let dead_port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("addr").port()
        };
        let dead = format!("http://127.0.0.1:{dead_port}/current");
        let mixed_root = dir.join("mixed-root");
        let mixed_conf = dir.join("mixed-conf");
        fs::create_dir_all(mixed_root.join("var/db/xbps")).expect("db");
        fs::create_dir_all(&mixed_conf).expect("conf");
        fs::write(
            mixed_conf.join("10-repo.conf"),
            format!("repository={dead}\nrepository={url}\n"),
        )
        .expect("conf");
        let sync = Command::new("xbps-install")
            .args(["-S", "-r"])
            .arg(&mixed_root)
            .arg("-C")
            .arg(&mixed_conf)
            .stdin(Stdio::null())
            .output()
            .expect("xbps-install runs");
        assert!(
            sync.status.success(),
            "the healthy extra keeps the global sync at 0: {}",
            String::from_utf8_lossy(&sync.stderr)
        );
        let concealed = real_query(&dead, &mixed_root, &mixed_conf, true);
        assert_eq!(
            index_count(&concealed, &dead),
            Some(-1),
            "the dead URL is not fresh: {concealed}"
        );
        let no_disk = real_query(&dead, &mixed_root, &mixed_conf, false);
        assert_eq!(index_count(&no_disk, &dead), Some(-1), "{no_disk}");
        let healthy = real_query(&url, &mixed_root, &mixed_conf, true);
        assert_eq!(index_count(&healthy, &url), Some(0), "{healthy}");

        drop(server);
        let dead = real_query(&url, &root, &conf, true);
        assert_eq!(
            index_count(&dead, &url),
            Some(-1),
            "a dead server is not fresh: {dead}"
        );
        let stale = real_query(&url, &root, &conf, false);
        assert_eq!(
            index_count(&stale, &url),
            Some(0),
            "the stale disk index still opens: {stale}"
        );

        let empty_root = dir.join("empty-root");
        let empty_conf = dir.join("empty-conf");
        fs::create_dir_all(empty_root.join("var/db/xbps")).expect("db");
        fs::create_dir_all(&empty_conf).expect("conf");
        fs::write(
            empty_conf.join("10-repo.conf"),
            format!("repository={url}\n"),
        )
        .expect("conf");
        let never = real_query(&url, &empty_root, &empty_conf, true);
        assert_eq!(index_count(&never, &url), Some(-1), "{never}");
        let no_disk = real_query(&url, &empty_root, &empty_conf, false);
        assert_eq!(index_count(&no_disk, &url), Some(-1), "{no_disk}");

        let _ = fs::remove_dir_all(&dir);
    }
}
