// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rules for probing a mirror and for checking a repository index before the
//! privileged write: the plain-HTTP guard, the timeouts, the verdict a
//! transport answer earns and the one-use approval the write requires.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::mirror_apply::XBPS_QUERY;

/// Time a single probe may take before it counts as [`ProbeError::Timeout`];
/// the Qt side passes it to its timer.
pub const PROBE_TIMEOUT_MS: u64 = 6500;

/// [`PROBE_TIMEOUT_MS`] as a [`Duration`], for timers that want one.
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(PROBE_TIMEOUT_MS);

/// Time one repository index may take to download. The index is a few
/// megabytes, so this is far longer than a mirror latency probe.
pub const REPO_PROBE_TIMEOUT_MS: u64 = 20_000;

/// Time `xbps-query` may spend reading the downloaded index.
pub const REPO_VALIDATE_TIMEOUT_MS: u64 = 60_000;

/// The largest index a probe accepts. A real index is a few megabytes; this
/// only stops a server that streams without end.
pub const REPO_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// The flag bits `kxbps_probe_repodata` sets on its `flags` out-parameter.
pub const FETCH_FINISHED: i32 = 1;
pub const FETCH_TIMEOUT: i32 = 2;
pub const FETCH_TOO_LARGE: i32 = 4;
pub const FETCH_WRITE_FAILED: i32 = 8;
pub const FETCH_SHUTDOWN: i32 = 16;

/// Why a probe could not produce a latency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProbeError {
    /// Served over plain HTTP, refused without sending a request (a browser
    /// blocks it on an HTTPS page).
    PlainHttp,
    /// No answer within [`PROBE_TIMEOUT_MS`].
    Timeout,
    /// The request failed for any other reason (DNS, TLS, connection refused).
    NoResponse,
}

impl ProbeError {
    /// Stable translation key for QML; never shown to the user as is.
    pub const fn key(self) -> &'static str {
        match self {
            Self::PlainHttp => "plainHttp",
            Self::Timeout => "timeout",
            Self::NoResponse => "noResponse",
        }
    }
}

/// Checks a mirror URL against the probe rules before any request is made.
///
/// An `http://` URL is rejected with [`ProbeError::PlainHttp`]; anything else
/// is left for the transport to try.
///
/// # Examples
///
/// ```
/// use kxbps_core::probe::{ProbeError, check_probe_url};
///
/// assert_eq!(check_probe_url("https://repo-default.voidlinux.org/"), Ok(()));
/// assert_eq!(check_probe_url("http://example.org/"), Err(ProbeError::PlainHttp));
/// ```
pub fn check_probe_url(url: &str) -> Result<(), ProbeError> {
    if url.starts_with("http://") {
        Err(ProbeError::PlainHttp)
    } else {
        Ok(())
    }
}

/// Milliseconds elapsed since `start`, rounded down and floored at 1.
pub fn measure(start: Instant) -> u32 {
    let ms = u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX);
    ms.max(1)
}

/// The verdict a repository probe reached, from one
/// `<base>/<arch>-repodata` request and the check of its body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RepoProbe {
    /// xbps reads the downloaded index as a repository.
    Ok,
    /// No answer within [`REPO_PROBE_TIMEOUT_MS`].
    Timeout,
    /// The request failed for any other reason (DNS, TLS, connection refused).
    NoResponse,
    /// The application is shutting down; nothing to report and nothing to write.
    Shutdown,
    /// The endpoint answered, but not with HTTP 200.
    HttpStatus,
    /// The body is not an index xbps can read, whatever its compression.
    NotRepo,
    /// The probe could not run: no temporary file, or no `xbps-query`.
    Internal,
}

impl RepoProbe {
    /// The translation key for QML; empty when there is nothing to say.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Ok | Self::Shutdown => "",
            Self::Timeout => "timeout",
            Self::NoResponse => "noResponse",
            Self::HttpStatus => "errorRepoProbeStatus",
            Self::NotRepo => "errorRepoProbeNotRepo",
            Self::Internal => "errorRepoProbeInternal",
        }
    }
}

/// What the transport did with the index request, before the body is checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FetchOutcome {
    /// A 200 answer, fully written; the body still has to parse as an index.
    Downloaded,
    /// No complete answer within the timeout.
    Timeout,
    /// No reply and no HTTP status.
    NoResponse,
    /// The application is shutting down.
    Shutdown,
    /// An HTTP status other than 200.
    HttpStatus,
    /// The body grew past [`REPO_MAX_BYTES`].
    TooLarge,
    /// The body could not be written to the temporary file.
    Io,
}

/// What the transport reported about one index request. The shim fills it from
/// Qt's reply; every decision lives here so it can be tested without a socket.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FetchSignals {
    /// The reply reached its end; an error still counts as an end.
    pub finished: bool,
    /// Qt reported a timeout or a cancellation.
    pub timeout: bool,
    /// The body grew past [`REPO_MAX_BYTES`].
    pub too_large: bool,
    /// The body could not be written to the temporary file.
    pub write_failed: bool,
    /// The application is shutting down.
    pub shutdown: bool,
    /// The HTTP status; `0` when the reply carried none.
    pub status: i32,
}

impl FetchSignals {
    /// Reads the two values the shim returns: the HTTP status and the flags.
    pub const fn from_flags(status: i32, flags: i32) -> Self {
        Self {
            finished: flags & FETCH_FINISHED != 0,
            timeout: flags & FETCH_TIMEOUT != 0,
            too_large: flags & FETCH_TOO_LARGE != 0,
            write_failed: flags & FETCH_WRITE_FAILED != 0,
            shutdown: flags & FETCH_SHUTDOWN != 0,
            status,
        }
    }

    /// The outcome the signals earn. A 200 status alone is not enough: the
    /// body must have arrived, so a server that sends headers and then stalls
    /// is a timeout, not a bad repository.
    pub const fn outcome(self) -> FetchOutcome {
        if self.shutdown {
            return FetchOutcome::Shutdown;
        }
        if self.too_large {
            return FetchOutcome::TooLarge;
        }
        if self.write_failed {
            return FetchOutcome::Io;
        }
        if !self.finished || self.timeout {
            return FetchOutcome::Timeout;
        }
        if self.status == 0 {
            return FetchOutcome::NoResponse;
        }
        if self.status != 200 {
            return FetchOutcome::HttpStatus;
        }
        FetchOutcome::Downloaded
    }
}

/// The verdict a transport outcome earns once the body is checked.
pub const fn verdict(outcome: FetchOutcome, index_valid: bool) -> RepoProbe {
    match outcome {
        FetchOutcome::Downloaded if index_valid => RepoProbe::Ok,
        FetchOutcome::Downloaded | FetchOutcome::TooLarge => RepoProbe::NotRepo,
        FetchOutcome::Timeout => RepoProbe::Timeout,
        FetchOutcome::NoResponse => RepoProbe::NoResponse,
        FetchOutcome::Shutdown => RepoProbe::Shutdown,
        FetchOutcome::HttpStatus => RepoProbe::HttpStatus,
        FetchOutcome::Io => RepoProbe::Internal,
    }
}

/// Whether `xbps-query` reads `<arch>-repodata` in `dir` as a repository.
///
/// This is the same parser the privileged write will rely on, so every
/// compression xbps accepts (none, gzip, bzip2, xz, lz4, zstd) passes, while a
/// truncated file, a foreign body or a compression signature without an index
/// does not. `-i` ignores the configured repositories, so only `dir` answers.
pub fn validate_repodata(dir: &Path, arch: &str) -> bool {
    if !dir.join(format!("{arch}-repodata")).is_file() {
        return false;
    }
    // An empty root keeps the check away from the installed database: a
    // concurrent `xbps-install` holds its lock, and that is not a verdict.
    let root = dir.join("root");
    if fs::create_dir_all(&root).is_err() {
        return false;
    }
    // The absolute path, not `command_path`: that helper reads
    // `KXBPS_XBPS_BIN_DIR`, which the mirror tests rewrite under their own
    // lock, and a probe running beside them must not pick up their fake binary.
    let Ok(mut child) = Command::new(XBPS_QUERY)
        .arg("-i")
        .arg("-r")
        .arg(&root)
        .arg("--repository")
        .arg(dir)
        .arg("-s")
        .arg(".")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_millis(REPO_VALIDATE_TIMEOUT_MS);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// A fresh directory for one downloaded index; the caller removes it.
pub fn probe_dir() -> io::Result<PathBuf> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "kxbps-probe-{}-{nanos}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path)?;
    Ok(path)
}

/// The one approval a successful probe grants: exactly one URL, spent by one
/// write. The backend keeps it; QML only reads whether one exists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoApproval {
    url: Option<String>,
}

impl RepoApproval {
    /// Records the URL a probe approved.
    pub fn grant(&mut self, url: &str) {
        self.url = Some(url.to_owned());
    }

    /// Drops the approval, after a refusal or a spent write.
    pub fn revoke(&mut self) {
        self.url = None;
    }

    /// Whether a write may run at all.
    pub fn granted(&self) -> bool {
        self.url.is_some()
    }

    /// Spends the approval: true only for the URL the probe approved, and only
    /// once. A different URL spends it too, so a stale grant cannot be reused.
    pub fn take(&mut self, url: &str) -> bool {
        let approved = self.url.take();
        approved.as_deref() == Some(url)
    }
}

/// Runs `start` for `url` only when a probe approved exactly this URL and no
/// other job holds the slot. A busy slot leaves the approval for a later try; a
/// refused or already spent approval starts nothing.
pub fn start_approved_write(
    approval: &mut RepoApproval,
    busy: bool,
    url: &str,
    start: impl FnOnce(&str) -> bool,
) -> bool {
    if busy {
        return false;
    }
    if !approval.take(url) {
        return false;
    }
    start(url)
}

/// The repository path xbps reads for a base URL and the native architecture:
/// `<base>/<arch>-repodata`, the file a repository answers with.
pub fn probe_target(url: &str, arch: &str) -> String {
    format!("{}/{}-repodata", url.trim_end_matches('/'), arch)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::temp_dir;

    /// A valid index needs both plists; an empty dictionary is enough for
    /// xbps to open it, and `stage.plist` is optional.
    const EMPTY_INDEX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict></dict></plist>
"#;

    /// Writes `<arch>-repodata` in `dir`: a tar with an empty index, compressed
    /// as `compression` names.
    fn write_index(dir: &Path, arch: &str, compression: &str) -> PathBuf {
        fs::write(dir.join("index.plist"), EMPTY_INDEX).expect("index.plist");
        fs::write(dir.join("index-meta.plist"), EMPTY_INDEX).expect("index-meta.plist");
        let status = Command::new("tar")
            .current_dir(dir)
            .args(["cf", "index.tar", "index.plist", "index-meta.plist"])
            .status()
            .expect("tar");
        assert!(status.success());
        let tar = fs::read(dir.join("index.tar")).expect("index.tar");
        let target = dir.join(format!("{arch}-repodata"));
        let bytes = match compression {
            "none" => tar,
            "gzip" => pipe("gzip", &["-9", "-c"], &tar),
            "zstd" => pipe("zstd", &["-q", "-19", "-c"], &tar),
            other => panic!("unknown compression {other}"),
        };
        fs::write(&target, bytes).expect("repodata");
        target
    }

    fn pipe(program: &str, args: &[&str], input: &[u8]) -> Vec<u8> {
        use std::io::Write;

        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("{program}: {error}"));
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input)
            .expect("write");
        child.wait_with_output().expect("output").stdout
    }

    #[test]
    fn rejects_plain_http() {
        assert_eq!(
            check_probe_url("http://mirror.example/"),
            Err(ProbeError::PlainHttp)
        );
    }

    #[test]
    fn accepts_https() {
        assert_eq!(check_probe_url("https://mirror.example/"), Ok(()));
    }

    #[test]
    fn latency_is_at_least_one_ms() {
        assert_eq!(measure(Instant::now()), 1);
    }

    #[test]
    fn latency_rounds_down_to_whole_milliseconds() {
        let start = Instant::now() - Duration::from_millis(250);
        // The call itself costs microseconds, so allow slack instead of
        // pinning 250 exactly.
        let ms = measure(start);
        assert!((250..=260).contains(&ms), "expected ~250 ms, got {ms}");
    }

    #[test]
    fn timeout_is_6500_ms() {
        assert_eq!(PROBE_TIMEOUT_MS, 6500);
        assert_eq!(PROBE_TIMEOUT, Duration::from_millis(6500));
    }

    #[test]
    fn error_keys_are_stable_and_distinct() {
        let keys = [
            ProbeError::PlainHttp.key(),
            ProbeError::Timeout.key(),
            ProbeError::NoResponse.key(),
        ];
        assert_eq!(keys, ["plainHttp", "timeout", "noResponse"]);
        let mut sorted: Vec<&str> = keys.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len(), "keys must be unique");
    }

    #[test]
    fn non_http_schemes_pass_the_rule() {
        // Only the plain-HTTP guard is checked here; the transport decides
        // whether it can speak a scheme.
        assert_eq!(check_probe_url("ftp://mirror.example/"), Ok(()));
        assert_eq!(check_probe_url("mirror.example"), Ok(()));
    }

    #[test]
    fn probe_target_joins_base_and_arch() {
        assert_eq!(
            probe_target("https://repo-default.voidlinux.org/", "x86_64"),
            "https://repo-default.voidlinux.org/x86_64-repodata"
        );
    }

    #[test]
    fn probe_target_trims_a_base_without_a_trailing_slash() {
        assert_eq!(
            probe_target("https://repo-default.voidlinux.org", "x86_64"),
            "https://repo-default.voidlinux.org/x86_64-repodata"
        );
    }

    #[test]
    fn probe_target_keeps_a_repository_path() {
        assert_eq!(
            probe_target("https://mirror.example.org/voidlinux/", "x86_64"),
            "https://mirror.example.org/voidlinux/x86_64-repodata"
        );
    }

    #[test]
    fn the_transport_signals_earn_the_right_outcome() {
        let outcome = |status: i32, flags: i32| FetchSignals::from_flags(status, flags).outcome();
        assert_eq!(outcome(200, FETCH_FINISHED), FetchOutcome::Downloaded);
        assert_eq!(outcome(404, FETCH_FINISHED), FetchOutcome::HttpStatus);
        assert_eq!(outcome(0, FETCH_FINISHED), FetchOutcome::NoResponse);
        // 200 headers, then the body stops: the timer, not the status, decides.
        assert_eq!(outcome(200, 0), FetchOutcome::Timeout);
        assert_eq!(
            outcome(200, FETCH_FINISHED | FETCH_TIMEOUT),
            FetchOutcome::Timeout
        );
        assert_eq!(outcome(200, FETCH_TOO_LARGE), FetchOutcome::TooLarge);
        assert_eq!(outcome(200, FETCH_WRITE_FAILED), FetchOutcome::Io);
        assert_eq!(outcome(200, FETCH_SHUTDOWN), FetchOutcome::Shutdown);
    }

    #[test]
    fn the_verdict_keeps_the_reason_apart() {
        assert_eq!(verdict(FetchOutcome::Downloaded, true), RepoProbe::Ok);
        assert_eq!(verdict(FetchOutcome::Downloaded, false), RepoProbe::NotRepo);
        assert_eq!(verdict(FetchOutcome::TooLarge, false), RepoProbe::NotRepo);
        assert_eq!(verdict(FetchOutcome::Timeout, false), RepoProbe::Timeout);
        assert_eq!(
            verdict(FetchOutcome::NoResponse, false),
            RepoProbe::NoResponse
        );
        assert_eq!(
            verdict(FetchOutcome::HttpStatus, false),
            RepoProbe::HttpStatus
        );
        assert_eq!(verdict(FetchOutcome::Shutdown, false), RepoProbe::Shutdown);
        assert_eq!(verdict(FetchOutcome::Io, false), RepoProbe::Internal);
    }

    #[test]
    fn every_verdict_has_a_key_except_the_ones_with_nothing_to_say() {
        assert_eq!(RepoProbe::Ok.key(), "");
        assert_eq!(RepoProbe::Shutdown.key(), "");
        assert_eq!(RepoProbe::Timeout.key(), "timeout");
        assert_eq!(RepoProbe::NoResponse.key(), "noResponse");
        assert_eq!(RepoProbe::HttpStatus.key(), "errorRepoProbeStatus");
        assert_eq!(RepoProbe::NotRepo.key(), "errorRepoProbeNotRepo");
        assert_eq!(RepoProbe::Internal.key(), "errorRepoProbeInternal");
    }

    #[test]
    fn the_index_validator_accepts_every_compression_xbps_reads() {
        let dir = temp_dir("probe-compression");
        for compression in ["none", "gzip", "zstd"] {
            write_index(&dir, "x86_64", compression);
            assert!(validate_repodata(&dir, "x86_64"), "{compression} must pass");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_index_validator_rejects_a_body_that_is_not_an_index() {
        let dir = temp_dir("probe-garbage");
        let target = dir.join("x86_64-repodata");
        for body in [
            &b"\x28\xb5\x2f\xfd"[..],
            b"<html>not a repository</html>",
            b"",
        ] {
            fs::write(&target, body).expect("write");
            assert!(
                !validate_repodata(&dir, "x86_64"),
                "{body:?} must be refused"
            );
        }
        let full = write_index(&dir, "x86_64", "zstd");
        let bytes = fs::read(&full).expect("read");
        fs::write(&target, &bytes[..bytes.len() / 2]).expect("truncate");
        assert!(!validate_repodata(&dir, "x86_64"), "a truncated index");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_index_validator_needs_the_architecture_name() {
        let dir = temp_dir("probe-arch");
        write_index(&dir, "x86_64", "none");
        assert!(validate_repodata(&dir, "x86_64"));
        assert!(!validate_repodata(&dir, "i686"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_dirs_are_fresh_and_removable() {
        let first = probe_dir().expect("dir");
        let second = probe_dir().expect("dir");
        assert_ne!(first, second);
        assert!(first.is_dir() && second.is_dir());
        fs::remove_dir_all(&first).expect("remove");
        fs::remove_dir_all(&second).expect("remove");
    }

    #[test]
    fn a_granted_approval_is_used_once_for_its_own_url() {
        let mut approval = RepoApproval::default();
        assert!(!approval.granted());
        assert!(!approval.take("https://repo.example/current"));

        approval.grant("https://repo.example/current");
        assert!(approval.granted());
        assert!(
            !approval.take("https://other.example/current"),
            "another URL must not spend the approval"
        );
        assert!(
            !approval.take("https://repo.example/current"),
            "the mismatch already spent it"
        );

        approval.grant("https://repo.example/current");
        assert!(approval.take("https://repo.example/current"));
        assert!(
            !approval.take("https://repo.example/current"),
            "one write per probe"
        );
    }

    #[test]
    fn revoking_clears_a_grant() {
        let mut approval = RepoApproval::default();
        approval.grant("https://repo.example/current");
        approval.revoke();
        assert!(!approval.granted());
        assert!(!approval.take("https://repo.example/current"));
    }

    #[test]
    fn no_approval_starts_nothing_even_when_the_probe_has_finished() {
        let mut approval = RepoApproval::default();
        let mut starts = 0;
        let started =
            start_approved_write(&mut approval, false, "https://repo.example/current", |_| {
                starts += 1;
                true
            });
        assert!(!started);
        assert_eq!(
            starts, 0,
            "a finished probe without an approval starts nothing"
        );
    }

    #[test]
    fn a_busy_slot_refuses_and_keeps_the_approval() {
        let mut approval = RepoApproval::default();
        approval.grant("https://repo.example/current");
        let mut starts = 0;
        let started =
            start_approved_write(&mut approval, true, "https://repo.example/current", |_| {
                starts += 1;
                true
            });
        assert!(!started);
        assert_eq!(starts, 0);
        assert!(
            approval.granted(),
            "a busy slot must not spend the approval"
        );
    }

    #[test]
    fn an_approved_url_starts_exactly_once() {
        let mut approval = RepoApproval::default();
        approval.grant("https://repo.example/current");
        let mut starts = 0;
        assert!(start_approved_write(
            &mut approval,
            false,
            "https://repo.example/current",
            |url| {
                assert_eq!(url, "https://repo.example/current");
                starts += 1;
                true
            }
        ));
        assert_eq!(starts, 1);
        assert!(!start_approved_write(
            &mut approval,
            false,
            "https://repo.example/current",
            |_| {
                starts += 1;
                true
            }
        ));
        assert_eq!(starts, 1, "one write per probe");
    }

    #[test]
    fn a_different_url_starts_nothing() {
        let mut approval = RepoApproval::default();
        approval.grant("https://repo.example/current");
        let mut starts = 0;
        assert!(!start_approved_write(
            &mut approval,
            false,
            "https://other.example/current",
            |_| {
                starts += 1;
                true
            }
        ));
        assert_eq!(starts, 0);
    }
}
