// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Probe rules and vericts.

use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::mirror_apply::XBPS_QUERY;

/// Mirror probe timeout, ms.
pub const PROBE_TIMEOUT_MS: u64 = 6500;

/// Same, as Duration.
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(PROBE_TIMEOUT_MS);

/// Index download timeout, ms.
pub const REPO_PROBE_TIMEOUT_MS: u64 = 20_000;

/// Validation timeout, ms.
pub const REPO_VALIDATE_TIMEOUT_MS: u64 = 60_000;

/// Largest accepted index.
pub const REPO_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// Shim flag bits.
pub const FETCH_FINISHED: i32 = 1;
pub const FETCH_TIMEOUT: i32 = 2;
pub const FETCH_TOO_LARGE: i32 = 4;
pub const FETCH_WRITE_FAILED: i32 = 8;
pub const FETCH_SHUTDOWN: i32 = 16;

/// Probe failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProbeError {
    /// Plain HTTP.
    PlainHttp,
    /// No answer.
    Timeout,
    /// Transport failure.
    NoResponse,
}

impl ProbeError {
    /// QML key.
    pub const fn key(self) -> &'static str {
        match self {
            Self::PlainHttp => "plainHttp",
            Self::Timeout => "timeout",
            Self::NoResponse => "noResponse",
        }
    }
}

/// Rejects plain HTTP.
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

/// Elapsed ms, min 1.
pub fn measure(start: Instant) -> u32 {
    let ms = u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX);
    ms.max(1)
}

/// Repository verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RepoProbe {
    /// xbps reads it.
    Ok,
    /// No answer.
    Timeout,
    /// Transport failure.
    NoResponse,
    /// App shutting down.
    Shutdown,
    /// Not HTTP 200.
    HttpStatus,
    /// Not an index.
    NotRepo,
    /// Probe could not run.
    Internal,
}

impl RepoProbe {
    /// QML key.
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

/// Transport outcoome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FetchOutcome {
    /// 200, body written.
    Downloaded,
    /// No complete answer.
    Timeout,
    /// No reply.
    NoResponse,
    /// App shutting down.
    Shutdown,
    /// Status not 200.
    HttpStatus,
    /// Body too large.
    TooLarge,
    /// Write failed.
    Io,
}

/// Raw reply facts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FetchSignals {
    /// Reply ended.
    pub finished: bool,
    /// Timeout or cancel.
    pub timeout: bool,
    /// Body too lrge.
    pub too_large: bool,
    /// Write failed.
    pub write_failed: bool,
    /// App shutting down.
    pub shutdown: bool,
    /// HTTP status, 0 none.
    pub status: i32,
}

impl FetchSignals {
    /// Reads status and fags.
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

    /// Signals to outcome.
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

/// Outcome to verdict.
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

/// Real xbps parse.
pub fn validate_repodata(dir: &Path, arch: &str) -> bool {
    if !dir.join(format!("{arch}-repodata")).is_file() {
        return false;
    }
    // Empty root: no database.
    let root = dir.join("root");
    if fs::create_dir_all(&root).is_err() {
        return false;
    }
    // Not command_path: test hook.
    let Ok(mut child) = Command::new(XBPS_QUERY)
        // xbps-query reads the repodata name from XBPS_ARCH.
        .env("XBPS_ARCH", arch)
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

/// Frsh temp directory.
pub fn probe_dir() -> io::Result<PathBuf> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    probe_dir_in(&std::env::temp_dir(), || {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        format!("{nanos}-{seq}")
    })
}

fn probe_dir_in(parent: &Path, mut next: impl FnMut() -> String) -> io::Result<PathBuf> {
    let mut last = None;
    for _ in 0..16 {
        let path = parent.join(format!("kxbps-probe-{}-{}", std::process::id(), next()));
        match create_probe_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(last.expect("at least one attempt"))
}

fn create_probe_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(false)
        .mode(0o700)
        .create(path)
}

fn create_probe_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(false)
        .mode(0o700)
        .create(path)
}

/// One-use write approval.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoApproval {
    url: Option<String>,
}

impl RepoApproval {
    /// Records the URL.
    pub fn grant(&mut self, url: &str) {
        self.url = Some(url.to_owned());
    }

    /// Drops it.
    pub fn revoke(&mut self) {
        self.url = None;
    }

    /// Any left?
    pub fn granted(&self) -> bool {
        self.url.is_some()
    }

    /// Spends it once.
    pub fn take(&mut self, url: &str) -> bool {
        let approved = self.url.take();
        approved.as_deref() == Some(url)
    }
}

/// Approved URL, free slot.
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

/// Repoddata URL.
pub fn probe_target(url: &str, arch: &str) -> String {
    format!("{}/{}-repodata", url.trim_end_matches('/'), arch)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::temp_dir;

    /// Valid empty index.
    const EMPTY_INDEX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict></dict></plist>
"#;

    /// Writes a zstd frame of raw blocks. The fixture needs a frame the
    /// decoder accepts, not compression.
    fn zstd_raw_frame(data: &[u8]) -> Vec<u8> {
        let size = data.len() as u64;
        let (flag, len) = if size < 256 {
            (0u8, 1)
        } else if size < 65792 {
            (1, 2)
        } else if size <= u64::from(u32::MAX) {
            (2, 4)
        } else {
            (3, 8)
        };
        let mut out = vec![0x28, 0xB5, 0x2F, 0xFD, (flag << 6) | 0b0010_0000];
        match len {
            1 => out.push(size as u8),
            2 => out.extend_from_slice(&((size - 256) as u16).to_le_bytes()),
            4 => out.extend_from_slice(&(size as u32).to_le_bytes()),
            _ => out.extend_from_slice(&size.to_le_bytes()),
        }
        let mut chunks = data.chunks(128 * 1024).peekable();
        if chunks.peek().is_none() {
            out.extend_from_slice(&[1, 0, 0]);
        }
        while let Some(chunk) = chunks.next() {
            let last = u32::from(chunks.peek().is_none());
            let header = ((chunk.len() as u32) << 3) | last;
            out.extend_from_slice(&header.to_le_bytes()[..3]);
            out.extend_from_slice(chunk);
        }
        out
    }

    /// Writes repodata fixture.
    fn write_index(dir: &Path, arch: &str, compression: &str) -> PathBuf {
        use std::io::Write as _;

        let mut tar = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar);
            for name in ["index.plist", "index-meta.plist"] {
                let mut header = tar::Header::new_gnu();
                header.set_size(EMPTY_INDEX.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                builder
                    .append_data(&mut header, name, EMPTY_INDEX.as_bytes())
                    .expect("tar entry");
            }
            builder.finish().expect("tar finish");
        }
        let bytes = match compression {
            "none" => tar,
            "gzip" => {
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
                encoder.write_all(&tar).expect("gzip");
                encoder.finish().expect("gzip finish")
            }
            "zstd" => zstd_raw_frame(&tar),
            other => panic!("unknown compression {other}"),
        };
        let target = dir.join(format!("{arch}-repodata"));
        fs::write(&target, bytes).expect("repodata");
        target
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
        // Allow timing slack.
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
        // Transport decides the scheme.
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
        // 200, then stall: timeout.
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
    fn a_probe_dir_is_private() {
        use std::os::unix::fs::PermissionsExt;

        let dir = probe_dir().expect("dir");
        let mode = fs::metadata(&dir).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        fs::remove_dir_all(&dir).expect("remove");
    }

    #[test]
    fn a_second_probe_dir_creation_fails() {
        let dir = temp_dir("probe-reuse");
        fs::remove_dir_all(&dir).expect("clear");
        create_probe_dir(&dir).expect("first create");
        let error = create_probe_dir(&dir).expect_err("second create must fail");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        fs::remove_dir_all(&dir).expect("remove");
    }

    #[test]
    fn probe_dir_in_retries_only_after_a_collision() {
        let parent = temp_dir("probe-retry");
        let first = probe_dir_in(&parent, || "7".to_string()).expect("first dir");
        let values = ["7", "8"];
        let mut index = 0;
        let second = probe_dir_in(&parent, || {
            let value = values[index].to_string();
            index += 1;
            value
        })
        .expect("second dir");
        assert_ne!(first, second);
        assert_eq!(index, 2);
        fs::remove_dir_all(&parent).expect("remove");
    }

    #[test]
    fn probe_dir_in_gives_up_after_sixteen_collisions() {
        let parent = temp_dir("probe-collisions");
        probe_dir_in(&parent, || "7".to_string()).expect("existing dir");
        let mut calls = 0;
        let error = probe_dir_in(&parent, || {
            calls += 1;
            "7".to_string()
        })
        .expect_err("collision must fail");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(calls, 16);
        fs::remove_dir_all(&parent).expect("remove");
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
