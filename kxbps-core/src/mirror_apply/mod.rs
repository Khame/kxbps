// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mirror helper: validate, write, verify, sync.
//!
//! ```
//! use kxbps_core::mirror_apply::{Exit, check_url};
//!
//! assert_eq!(Exit::from_code(4), Some(Exit::VerifyFailed));
//! assert!(check_url("http://repo-default.voidlinux.org/").is_err());
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use crate::mirror_config::{
    Backup, ConfigError, Previous, SYSTEM_DEFAULT_DIR, check_base_url, current_url, read_config,
    render_config, revert, rewrite_adapted_repositories, snapshot_previous, write_config_atomic,
};
use crate::mirrors::{PACKAGED_CATALOG_PATH, load_catalog_at};
use crate::probe::{ProbeError, check_probe_url};
use crate::xbps::parse_repos;

/// Helper exit code: documented contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// Written and verified.
    Ok = 0,
    /// URL refused before any write.
    UrlRefused = 2,
    /// Configuratiion could not be written.
    WriteFailed = 3,
    /// New URL missing from xbps-query -L.
    VerifyFailed = 4,
    /// Verification and reert both failed.
    VerifyAndRevertFailed = 5,
    /// Sync failed; previous file restored.
    SyncFailed = 6,
}

impl Exit {
    /// Documented code as exit status.
    pub const fn code(self) -> i32 {
        self as i32
    }

    /// Reverse mapping; None when unknown.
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

    /// Translation key; empty on success.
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

    /// Key arguments; URL for refusal.
    pub fn args(self, url: &str) -> Vec<String> {
        match self {
            Self::UrlRefused => vec![url.to_owned()],
            _ => Vec::new(),
        }
    }
}

/// Accepted base URL, trailing slash.
pub fn check_url(url: &str) -> Result<String, String> {
    if let Err(ProbeError::PlainHttp) = check_probe_url(url) {
        return Err(String::from("plain HTTP is not allowed"));
    }
    check_base_url(url).map_err(|error| error.reason_text().to_owned())
}

/// Verifies URL against xbps-query -L.
pub type VerifyFn<'a> = dyn FnMut(&str) -> Result<(), String> + 'a;

/// Fetches the indexes of the configured repositories.
pub type SyncFn<'a> = dyn FnMut() -> Result<(), String> + 'a;

/// Post-sync check of one repository.
pub type CheckFn<'a> = dyn FnMut(&str) -> Result<(), String> + 'a;

/// Bounds one index check.
pub const INDEX_CHECK_TIMEOUT_MS: u64 = 60_000;

/// Everything one Apply touches; injected for tests.
pub struct ApplyRequest<'a> {
    pub config_path: PathBuf,
    /// Packaged default; names repoittory tail.
    pub system_default_path: PathBuf,
    /// Packaged files, shadowed by admin.
    pub packaged_dir: PathBuf,
    /// Trusted official catalogue.
    pub catalog_path: PathBuf,
    pub verify: Box<VerifyFn<'a>>,
    pub sync: Box<SyncFn<'a>>,
    pub check: Box<CheckFn<'a>>,
}

/// What one Appply did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyResult {
    pub exit: Exit,
    /// The URL xbps now resolves, `<base>current`.
    pub url: String,
    /// Normalised base written; empty when refused.
    pub base: String,
    /// Backup path, needed or not.
    pub backup: PathBuf,
    /// Last failure reason, for stderr.
    pub detail: String,
}

impl ApplyResult {
    /// True only for [`Exit::Ok`].
    pub fn ok(&self) -> bool {
        self.exit == Exit::Ok
    }
}

/// Whether xbps-query -L lists URL.
pub fn verify_repos(listing: &str, url: &str) -> Result<(), String> {
    let repos = parse_repos(listing).map_err(|error| error.to_string())?;
    match repos.iter().find(|repo| repo.url == url) {
        Some(_) => Ok(()),
        None => Err(format!("{url} is not listed by xbps-query -L")),
    }
}

/// One file to write.
struct Target {
    path: PathBuf,
    content: String,
}

/// One config file, admin or packaged.
pub(crate) struct ConfigFile {
    pub(crate) path: PathBuf,
    pub(crate) admin: bool,
    pub(crate) reason: &'static str,
}

/// Reads `.conf` entries; missing dir is empty.
fn read_config_dir(
    dir: &Path,
    skip: Option<&std::ffi::OsStr>,
) -> Result<BTreeMap<OsString, ConfigFile>, ConfigError> {
    let mut files = BTreeMap::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(error) => {
            return Err(ConfigError::Read {
                path: dir.to_path_buf(),
                reason: error.to_string(),
            });
        }
    };
    for entry in entries {
        let entry = entry.map_err(|error| ConfigError::Read {
            path: dir.to_path_buf(),
            reason: error.to_string(),
        })?;
        let name = entry.file_name();
        if skip.is_some_and(|skip| skip == name.as_os_str()) {
            continue;
        }
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "conf") {
            continue;
        }
        let reason = match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => "is a symlink",
            Ok(meta) if !meta.is_file() => "is not a regular file",
            Ok(_) => "",
            Err(error) => {
                return Err(ConfigError::Read {
                    path: path.clone(),
                    reason: error.to_string(),
                });
            }
        };
        files.insert(
            name,
            ConfigFile {
                path,
                admin: false,
                reason,
            },
        );
    }
    Ok(files)
}

/// Admin files shadow packaged ones by name.
pub(crate) fn effective_config_files(
    admin_dir: &Path,
    packaged_dir: &Path,
    skip: Option<&std::ffi::OsStr>,
) -> Result<Vec<ConfigFile>, ConfigError> {
    let admin = read_config_dir(admin_dir, skip)?;
    let packaged = read_config_dir(packaged_dir, skip)?;
    let names: BTreeSet<_> = admin.keys().chain(packaged.keys()).cloned().collect();
    let mut files = Vec::with_capacity(names.len());
    for name in names {
        let entry = admin
            .get(&name)
            .or_else(|| packaged.get(&name))
            .expect("a name from one map");
        if !entry.reason.is_empty() {
            return Err(ConfigError::Unsupported {
                path: entry.path.clone(),
                reason: entry.reason,
            });
        }
        files.push(ConfigFile {
            path: entry.path.clone(),
            admin: admin.contains_key(&name),
            reason: "",
        });
    }
    Ok(files)
}

/// Official bases from the packaged catalogue.
fn official_bases(path: &Path) -> Result<BTreeSet<String>, ConfigError> {
    let catalog = load_catalog_at(path).map_err(|error| ConfigError::Read {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    Ok(catalog
        .iter()
        .filter_map(|mirror| check_base_url(&mirror.url).ok())
        .collect())
}

/// Official bases from the packaged catalogue path.
pub fn packaged_official_bases() -> Result<BTreeSet<String>, ConfigError> {
    official_bases(Path::new(PACKAGED_CATALOG_PATH))
}

/// Applies: validate, write, verify, revert on failure.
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
    let official = match official_bases(&request.catalog_path) {
        Ok(official) => official,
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
    let admin_dir = request
        .config_path
        .parent()
        .unwrap_or_else(|| Path::new("/etc/xbps.d"));
    let mut targets = vec![Target {
        path: request.config_path.clone(),
        content: render_config(&base, &tail),
    }];
    let mut urls = vec![current.clone()];
    let files = match effective_config_files(
        admin_dir,
        &request.packaged_dir,
        request.config_path.file_name(),
    ) {
        Ok(files) => files,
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
    for file in files {
        let text = match std::fs::read_to_string(&file.path) {
            Ok(text) => text,
            Err(error) => {
                return ApplyResult {
                    exit: Exit::WriteFailed,
                    url: current,
                    base,
                    backup,
                    detail: describe(&ConfigError::Read {
                        path: file.path.clone(),
                        reason: error.to_string(),
                    }),
                };
            }
        };
        let Some(rewrite) = rewrite_adapted_repositories(&text, &base, &official) else {
            continue;
        };
        let target = if file.admin {
            file.path
        } else {
            let Some(name) = file.path.file_name() else {
                continue;
            };
            admin_dir.join(name)
        };
        for url in rewrite.urls {
            if !urls.contains(&url) {
                urls.push(url);
            }
        }
        targets.push(Target {
            path: target,
            content: rewrite.text,
        });
    }

    let mut previous = Vec::with_capacity(targets.len());
    for target in &targets {
        match snapshot_previous(&target.path) {
            Ok(snapshot) => previous.push(snapshot),
            Err(error) => {
                return ApplyResult {
                    exit: Exit::WriteFailed,
                    url: current,
                    base,
                    backup,
                    detail: describe(&error),
                };
            }
        }
    }

    let mut written = 0;
    for target in &targets {
        if let Err(error) =
            write_config_atomic(&target.path, target.content.as_bytes(), Backup::Keep)
        {
            let detail = describe(&error);
            return revert_after(
                Exit::WriteFailed,
                &previous[..written],
                current,
                base,
                backup,
                detail,
            );
        }
        written += 1;
    }

    for url in &urls {
        if let Err(detail) = (request.verify)(url) {
            return revert_after(
                Exit::VerifyFailed,
                &previous[..written],
                current,
                base,
                backup,
                detail,
            );
        }
    }

    // Rsetore every file on failed sync.
    if let Err(detail) = (request.sync)() {
        return revert_after(
            Exit::SyncFailed,
            &previous[..written],
            current,
            base,
            backup,
            detail,
        );
    }
    // Global exit hides per-URL failure.
    for url in &urls {
        if let Err(detail) = (request.check)(url) {
            return revert_after(
                Exit::SyncFailed,
                &previous[..written],
                current,
                base,
                backup,
                detail,
            );
        }
    }
    ApplyResult {
        exit: Exit::Ok,
        url: current,
        base,
        backup,
        detail: String::new(),
    }
}

/// Cofa pliki od najnowszego; błąd to 5.
fn revert_after(
    exit: Exit,
    previous: &[Previous],
    url: String,
    base: String,
    backup: PathBuf,
    detail: String,
) -> ApplyResult {
    let mut exit = exit;
    let mut detail = detail;
    for snapshot in previous.iter().rev() {
        if let Err(error) = revert(snapshot) {
            exit = Exit::VerifyAndRevertFailed;
            detail = format!("{detail}; revert failed: {}", describe(&error));
        }
    }
    ApplyResult {
        exit,
        url,
        base,
        backup,
        detail,
    }
}

/// English sentence for a configurattion error.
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
        ConfigError::Unsupported { path, reason } => {
            format!("{}: {reason}", path.display())
        }
    }
}

/// Verification argv: xbps-query -L.
pub fn verify_argv() -> Vec<String> {
    vec![String::from(XBPS_QUERY), String::from("-L")]
}

/// Sync argv: xbps-install -S.
pub fn sync_argv() -> Vec<String> {
    vec![String::from(XBPS_INSTALL), String::from("-S")]
}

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

/// The repository tail this system uses.
pub fn repository_tail(config_path: &Path, default_path: &Path) -> String {
    read_config(config_path)
        .or_else(|_| read_config(default_path))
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

#[cfg(test)]
mod tests;
