// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Confirmed key import: answer only the approved xbps prompt.

use std::ffi::{CStr, OsStr};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::{AsRawFd, FromRawFd};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::repository_edit::{KeyImport, SyncFailure, valid_fingerprint};

use super::cli::{XBPS_INSTALL, check_repository, command_path, last_line};
use super::key_import::parse_signed_line;

/// Bounds one confirmed sync, prompt included.
pub(super) const SYNC_TIMEOUT_MS: u64 = 120_000;

/// Key question xbps asks before importing.
const KEY_QUESTION: &str = "Do you want to import this public key?";

/// What the guard wants written to xbps stdin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// Not a prompt line.
    Ignore,
    /// Approved key: answer yes once.
    Approve,
    /// Refused or unexpected prompt: answer no.
    Deny,
}

/// Which question the prompt suffix follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    /// The expected key import question.
    Key,
    /// Any other confirmation.
    Other,
}

/// Parses xbps prompts and decides one single-use answer.
pub(super) struct PromptGuard {
    url: String,
    fingerprint: String,
    pending: Option<(String, String)>,
    approved: bool,
    failure: Option<SyncFailure>,
}

impl PromptGuard {
    /// Guards one URL and one fingerprint.
    pub(super) fn new(url: &str, fingerprint: &str) -> Self {
        Self {
            url: url.to_owned(),
            fingerprint: fingerprint.to_owned(),
            pending: None,
            approved: false,
            failure: None,
        }
    }

    /// Feeds one stdout line, without line ending.
    pub(super) fn line(&mut self, line: &str) -> Answer {
        let line = line.trim_end_matches('\r');
        if let Some(pair) = parse_signed_line(line) {
            if self.pending.is_some() {
                self.fail("malformed key prompt: repeated description");
                return Answer::Deny;
            }
            self.pending = Some(pair);
            return Answer::Ignore;
        }
        if let Some(rest) = line.strip_prefix("Fingerprint: ") {
            let Some((url, signed_by)) = self.pending.take() else {
                self.fail("malformed key prompt: fingerprint without description");
                return Answer::Deny;
            };
            let fingerprint = rest.trim();
            if !valid_fingerprint(fingerprint) {
                self.fail("malformed key prompt: invalid fingerprint");
                return Answer::Deny;
            }
            let key = KeyImport {
                url,
                signed_by,
                fingerprint: fingerprint.to_owned(),
            };
            return self.prompt(key);
        }
        if line.trim_start().starts_with("Fingerprint:") {
            self.fail("malformed key prompt: fingerprint line");
            return Answer::Deny;
        }
        if self.pending.is_some() {
            self.fail("malformed key prompt: missing fingerprint");
            return Answer::Deny;
        }
        Answer::Ignore
    }

    /// End of output: an unfinished prompt is malformed.
    pub(super) fn finish(&mut self) {
        if self.pending.take().is_some() {
            self.fail("malformed key prompt: missing fingerprint");
        }
    }

    /// Failure recorded, if any.
    pub(super) fn failure(&mut self) -> Option<SyncFailure> {
        self.failure.take()
    }

    /// True after the one approved answer was given.
    #[cfg(test)]
    pub(super) fn approved(&self) -> bool {
        self.approved
    }

    fn prompt(&mut self, key: KeyImport) -> Answer {
        if self.failure.is_some() {
            return Answer::Deny;
        }
        if self.approved {
            self.fail("unexpected additional key prompt");
            return Answer::Deny;
        }
        if key.url != self.url {
            self.fail("unexpected key prompt for another repository");
            return Answer::Deny;
        }
        if key.fingerprint != self.fingerprint {
            self.failure = Some(SyncFailure::KeyImport(key));
            return Answer::Deny;
        }
        self.approved = true;
        Answer::Approve
    }

    fn fail(&mut self, reason: &str) {
        if self.failure.is_none() {
            self.failure = Some(SyncFailure::Detail(reason.to_owned()));
        }
    }
}

/// Runs xbps-install -S for one URL and answers only its approved key.
pub(super) fn sync_confirmed(
    url: &str,
    fingerprint: &str,
    root: Option<&Path>,
    timeout_ms: u64,
) -> Result<(), SyncFailure> {
    if !valid_fingerprint(fingerprint) {
        return Err(SyncFailure::Detail(String::from("invalid key fingerprint")));
    }
    let (mut master, slave) = open_pty().map_err(|error| SyncFailure::Detail(error.to_string()))?;
    let mut command = Command::new(command_path(XBPS_INSTALL));
    command.args(["-S", "-i", "-R", url]);
    if let Some(root) = root {
        command.arg("-r").arg(root);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::from(slave))
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| SyncFailure::Detail(error.to_string()))?;
    drop(command);
    let mut stderr = child.stderr.take().expect("stderr pipe");
    set_nonblocking(master.as_raw_fd()).map_err(|error| SyncFailure::Detail(error.to_string()))?;
    set_nonblocking(stderr.as_raw_fd()).map_err(|error| SyncFailure::Detail(error.to_string()))?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut guard = PromptGuard::new(url, fingerprint);
    let mut stdin = child.stdin.take();
    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    let mut output = Vec::new();
    let mut responded = false;
    let mut stdout_open = true;
    let mut stderr_open = true;
    let mut timed_out = false;
    while stdout_open || stderr_open {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            timed_out = true;
            break;
        }
        let mut fds = [
            libc::pollfd {
                fd: if stdout_open { master.as_raw_fd() } else { -1 },
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: if stderr_open { stderr.as_raw_fd() } else { -1 },
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let timeout = i32::try_from(remaining.as_millis()).unwrap_or(i32::MAX);
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
        if ready < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(SyncFailure::Detail(format!("poll: {error}")));
        }
        if ready == 0 {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            timed_out = true;
            break;
        }
        if stdout_open && fds[0].revents != 0 {
            stdout_open = drain_stdout(&mut master, &mut stdout_buf, &mut output, &mut guard);
        }
        if stderr_open && fds[1].revents != 0 {
            let mut chunk = [0u8; 4096];
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) => {
                        stderr_open = false;
                        break;
                    }
                    Ok(count) => {
                        output.extend_from_slice(&chunk[..count]);
                        stderr_buf.extend_from_slice(&chunk[..count]);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => {
                        stderr_open = false;
                        break;
                    }
                }
            }
            while let Some((position, length, question)) = question(&stderr_buf) {
                if stdout_open {
                    stdout_open =
                        drain_stdout(&mut master, &mut stdout_buf, &mut output, &mut guard);
                }
                if responded {
                    guard.fail("unexpected additional key prompt");
                } else {
                    let answer = decide(&mut guard, question);
                    if let Some(mut pipe) = stdin.take() {
                        let response = if answer == Answer::Approve {
                            b"y\n".as_slice()
                        } else {
                            b"n\n".as_slice()
                        };
                        let _ = pipe.write_all(response);
                    }
                    responded = true;
                }
                stderr_buf.drain(..position + length);
            }
        }
    }
    if !stdout_buf.is_empty() && !responded {
        guard.line(&String::from_utf8_lossy(&stdout_buf));
    }
    drop(stdin);
    let status = if timed_out {
        None
    } else {
        wait_until(&mut child, deadline)
    };
    if timed_out || status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(SyncFailure::Detail(format!(
            "xbps-install -S timed out after {timeout_ms} ms"
        )));
    }
    guard.finish();
    if guard.approved && !responded {
        guard.fail("key prompt ended without confirmation");
    }
    if let Some(failure) = guard.failure() {
        return Err(failure);
    }
    let status = status.expect("status checked above");
    if !status.success() {
        let detail = last_line(&String::from_utf8_lossy(&output));
        return Err(SyncFailure::Detail(format!(
            "xbps-install -S exited {}: {detail}",
            status.code().unwrap_or(-1)
        )));
    }
    check_repository(url).map_err(SyncFailure::Detail)
}

/// Drains available stdout bytes into lines; false when closed.
fn drain_stdout(
    master: &mut File,
    buffer: &mut Vec<u8>,
    output: &mut Vec<u8>,
    guard: &mut PromptGuard,
) -> bool {
    let mut chunk = [0u8; 4096];
    loop {
        match master.read(&mut chunk) {
            Ok(0) => return false,
            Ok(count) => {
                output.extend_from_slice(&chunk[..count]);
                buffer.extend_from_slice(&chunk[..count]);
                drain_lines(buffer, guard);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return true,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
}

/// Feeds complete lines from the buffer to the guard.
fn drain_lines(buffer: &mut Vec<u8>, guard: &mut PromptGuard) {
    while let Some(pos) = buffer.iter().position(|byte| *byte == b'\n') {
        let line: Vec<u8> = buffer.drain(..=pos).collect();
        let text = String::from_utf8_lossy(&line[..line.len() - 1]);
        guard.line(&text);
    }
}

/// Finds a confirmation question in stderr only.
fn question(buffer: &[u8]) -> Option<(usize, usize, Question)> {
    let text = String::from_utf8_lossy(buffer);
    let mut found: Option<(usize, usize)> = None;
    for marker in ["[Y/n]", "[y/N]"] {
        if let Some(pos) = text.rfind(marker)
            && found.is_none_or(|(old, _)| pos > old)
        {
            found = Some((pos, marker.len()));
        }
    }
    let (pos, length) = found?;
    let start = text[..pos].rfind('\n').map(|index| index + 1).unwrap_or(0);
    let prefix = text[start..pos].trim_end();
    let kind = if prefix.ends_with(KEY_QUESTION) {
        Question::Key
    } else {
        Question::Other
    };
    Some((pos, length, kind))
}

/// Decides the answer for a completed question.
fn decide(guard: &mut PromptGuard, question: Question) -> Answer {
    if guard.failure.is_some() {
        return Answer::Deny;
    }
    if question != Question::Key {
        guard.fail("unexpected confirmation prompt");
        return Answer::Deny;
    }
    if guard.pending.is_some() {
        guard.fail("malformed key prompt: missing fingerprint");
        return Answer::Deny;
    }
    if guard.approved {
        Answer::Approve
    } else {
        guard.fail("unexpected confirmation prompt");
        Answer::Deny
    }
}

/// Waits for exit within the deadline.
fn wait_until(
    child: &mut std::process::Child,
    deadline: Instant,
) -> Option<std::process::ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => return None,
        }
    }
}

/// Opens a pty pair; master is read, slave is the child's stdout.
fn open_pty() -> std::io::Result<(File, File)> {
    unsafe {
        let fd = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let master = File::from_raw_fd(fd);
        if libc::grantpt(fd) != 0 || libc::unlockpt(fd) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut name = [0 as libc::c_char; 256];
        if libc::ptsname_r(fd, name.as_mut_ptr(), name.len()) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let path = OsStr::from_bytes(CStr::from_ptr(name.as_ptr()).to_bytes());
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY)
            .open(path)?;
        Ok((master, slave))
    }
}

/// Makes one descriptor non-blocking.
fn set_nonblocking(fd: i32) -> std::io::Result<()> {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}
