// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! One instance and one channel.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use kxbps_core::{QueueAction, Store};

const READY: Duration = Duration::from_secs(15);
const EXIT: Duration = Duration::from_secs(10);

struct Isolated {
    root: PathBuf,
}

impl Isolated {
    fn new(tag: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("kxbps-instance-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in ["data", "config", "cache", "runtime", "tmp"] {
            fs::create_dir_all(root.join(dir)).expect("state dir");
        }
        fs::set_permissions(root.join("runtime"), fs::Permissions::from_mode(0o700))
            .expect("runtime mode");
        Self { root }
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    fn runtime(&self) -> PathBuf {
        self.root.join("runtime")
    }

    fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    fn lock(&self) -> PathBuf {
        self.runtime().join("kxbps.lock")
    }

    fn socket(&self) -> PathBuf {
        self.runtime().join("kxbps.sock")
    }
}

impl Drop for Isolated {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn command(dir: &Isolated) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kxbps"));
    cmd.env("QT_QPA_PLATFORM", "offscreen")
        .env("XDG_DATA_HOME", dir.data())
        .env("XDG_CONFIG_HOME", dir.config())
        .env("XDG_CACHE_HOME", dir.root.join("cache"))
        .env("XDG_RUNTIME_DIR", dir.runtime())
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
        .env_remove("KXBPS_TEST_QUIT_AFTER_MS");
    cmd
}

fn spawn(dir: &Isolated) -> ChildGuard {
    let mut cmd = command(dir);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    ChildGuard(cmd.spawn().expect("start kxbps"))
}

fn spawn_with_state(runtime: &Isolated, state: &Isolated) -> ChildGuard {
    let mut cmd = command(runtime);
    cmd.env("XDG_DATA_HOME", state.data())
        .env("XDG_CONFIG_HOME", state.config())
        .env("XDG_CACHE_HOME", state.root.join("cache"))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    ChildGuard(cmd.spawn().expect("start kxbps"))
}

struct ChildGuard(Child);

impl ChildGuard {
    fn child(&mut self) -> &mut Child {
        &mut self.0
    }

    fn alive(&mut self) -> bool {
        self.0.try_wait().expect("poll").is_none()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_ready(dir: &Isolated, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if UnixStream::connect(dir.socket()).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn wait_exit(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("poll") {
            return Some(status);
        }
        if start.elapsed() >= timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn socket_request(dir: &Isolated, token: &[u8]) -> std::io::Result<u8> {
    let mut stream = UnixStream::connect(dir.socket())?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(token)?;
    let mut reply = [0u8; 1];
    stream.read_exact(&mut reply)?;
    Ok(reply[0])
}

fn snapshot(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, Option<Vec<u8>>)>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .expect("read state")
            .map(|entry| entry.expect("state entry").path())
            .collect();
        entries.sort();
        for path in entries {
            let relative = path.strip_prefix(base).expect("inside root").to_path_buf();
            if path.is_dir() {
                out.push((relative, None));
                walk(base, &path, out);
            } else {
                out.push((relative, Some(fs::read(&path).expect("state bytes"))));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

fn stderr_of(child: &mut Child) -> String {
    let mut text = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        pipe.read_to_string(&mut text).expect("stderr");
    }
    text
}

#[test]
fn a_second_launch_exits_and_asks_the_owner() {
    let dir = Isolated::new("second");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let mut second = spawn(&dir);
    let status = wait_exit(second.child(), EXIT).expect("second did not exit");
    assert_eq!(status.code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn a_duplicate_tray_launch_leaves_the_owner_alone() {
    let dir = Isolated::new("tray");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let mut cmd = command(&dir);
    cmd.arg("--tray")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut second = ChildGuard(cmd.spawn().expect("start --tray"));
    let status = wait_exit(second.child(), EXIT).expect("--tray did not exit");
    assert_eq!(status.code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn a_second_launch_cannot_write_state() {
    let owner_dir = Isolated::new("owner-state");
    let sentinel = Isolated::new("second-state");
    fs::write(sentinel.data().join("queue.json"), b"[]").expect("sentinel queue");
    fs::write(sentinel.config().join("keep"), b"keep").expect("sentinel config");
    let before = snapshot(&sentinel.root);

    let mut owner = spawn(&owner_dir);
    assert!(wait_ready(&owner_dir, READY), "owner never listened");

    let mut second = spawn_with_state(&owner_dir, &sentinel);
    let status = wait_exit(second.child(), EXIT);
    if status.is_none() {
        let _ = second.child().kill();
        let _ = second.child().wait();
    }
    assert_eq!(snapshot(&sentinel.root), before, "the second wrote state");
    assert_eq!(status.expect("second did not exit").code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn simultaneous_launches_leave_one_owner() {
    let dir = Isolated::new("race");
    let mut children: Vec<ChildGuard> = (0..4).map(|_| spawn(&dir)).collect();
    let deadline = Instant::now() + READY + Duration::from_secs(5);

    loop {
        let mut alive = 0;
        for child in &mut children {
            if child.alive() {
                alive += 1;
            }
        }
        if alive == 1 {
            break;
        }
        assert!(Instant::now() < deadline, "{alive} owners stayed alive");
        std::thread::sleep(Duration::from_millis(50));
    }

    assert!(wait_ready(&dir, READY), "the owner never listened");
    for child in &mut children {
        if let Some(status) = child.child().try_wait().expect("poll") {
            assert_eq!(status.code(), Some(0));
        }
    }
}

#[test]
fn a_killed_owner_does_not_lock_out_the_next() {
    let dir = Isolated::new("stale");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");
    owner.child().kill().expect("kill owner");
    owner.child().wait().expect("reap owner");
    assert!(dir.lock().exists(), "the lock file vanished");

    let mut next = spawn(&dir);
    assert!(wait_ready(&dir, READY), "the next owner never listened");
    assert!(next.alive(), "the next owner exited");
}

#[test]
fn a_normal_exit_releases_the_lock() {
    let dir = Isolated::new("normal");
    let mut cmd = command(&dir);
    cmd.env("KXBPS_TEST_QUIT_AFTER_MS", "1500")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut owner = ChildGuard(cmd.spawn().expect("start kxbps"));
    assert!(wait_ready(&dir, READY), "owner never listened");

    let status = wait_exit(owner.child(), EXIT).expect("owner did not quit");
    assert_eq!(status.code(), Some(0));
    assert!(!dir.lock().exists(), "the lock file stayed");

    let mut next = spawn(&dir);
    assert!(wait_ready(&dir, READY), "the next owner never listened");
    assert!(next.alive(), "the next owner exited");
}

#[test]
fn help_and_version_work_with_a_running_owner() {
    let dir = Isolated::new("help");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let help = command(&dir).arg("--help").output().expect("help");
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage: kxbps"));

    let version = command(&dir).arg("--version").output().expect("version");
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).starts_with("kxbps "));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn different_runtime_dirs_do_not_block() {
    let first_dir = Isolated::new("user-a");
    let second_dir = Isolated::new("user-b");
    let mut first = spawn(&first_dir);
    let mut second = spawn(&second_dir);
    assert!(wait_ready(&first_dir, READY), "first never listened");
    assert!(wait_ready(&second_dir, READY), "second never listened");
    assert!(first.alive(), "the first owner exited");
    assert!(second.alive(), "the second owner exited");
}

#[test]
fn an_unusable_lock_path_is_fatal() {
    let dir = Isolated::new("bad-lock");
    fs::create_dir(dir.lock()).expect("block the lock");
    let mut cmd = command(&dir);
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = ChildGuard(cmd.spawn().expect("start kxbps"));
    let status = wait_exit(child.child(), EXIT).expect("kxbps ignored the bad lock");
    assert_eq!(status.code(), Some(1));
    let text = stderr_of(child.child());
    assert!(!text.is_empty(), "no message on stderr");
    assert!(!dir.socket().exists(), "the socket was created");
}

#[test]
fn an_unresponsive_owner_is_not_bypassed() {
    let dir = Isolated::new("unresponsive");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let pid = owner.child().id().to_string();
    let stopped = Command::new("kill")
        .args(["-STOP", &pid])
        .status()
        .expect("stop owner");
    assert!(stopped.success());

    let mut cmd = command(&dir);
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut second = ChildGuard(cmd.spawn().expect("start kxbps"));
    let status = wait_exit(second.child(), EXIT).expect("the second did not exit");
    let text = stderr_of(second.child());
    assert_eq!(status.code(), Some(0));
    assert!(text.contains("did not answer"), "stderr: {text}");
}

#[test]
fn the_activation_socket_answers_show_and_tray() {
    let dir = Isolated::new("protocol");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    assert_eq!(socket_request(&dir, b"S").expect("show"), b'K');
    assert_eq!(socket_request(&dir, b"T").expect("tray"), b'K');
    assert_eq!(socket_request(&dir, b"X").expect("unknown"), b'?');
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn the_fallback_directory_is_per_user() {
    let dir = Isolated::new("fallback");
    let mut cmd = command(&dir);
    cmd.env_remove("XDG_RUNTIME_DIR")
        .env("TMPDIR", dir.tmp())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut owner = ChildGuard(cmd.spawn().expect("start kxbps"));

    let deadline = Instant::now() + READY;
    let mut socket = None;
    while Instant::now() < deadline && socket.is_none() {
        if let Ok(entries) = fs::read_dir(dir.tmp()) {
            for entry in entries.flatten() {
                let candidate = entry.path().join("kxbps.sock");
                if UnixStream::connect(&candidate).is_ok() {
                    socket = Some(candidate);
                }
            }
        }
        if socket.is_none() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let socket = socket.expect("no fallback socket");
    assert!(socket.starts_with(dir.tmp()), "socket escaped the fallback");
    assert!(owner.alive(), "the owner exited");

    let mut second = command(&dir);
    second
        .env_remove("XDG_RUNTIME_DIR")
        .env("TMPDIR", dir.tmp())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut second = ChildGuard(second.spawn().expect("start second"));
    let status = wait_exit(second.child(), EXIT).expect("second did not exit");
    assert_eq!(status.code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn two_stores_lose_the_first_update() {
    let dir = Isolated::new("lost-update");
    let mut first = Store::load_at(&dir.data()).expect("first store");
    let mut second = Store::load_at(&dir.data()).expect("second store");

    first.prefs.daily_at = 123;
    first.prefs.dismissed = "sig-a".to_owned();
    first.save_at(&dir.data()).expect("first save");

    second.toggle_queue("vim", QueueAction::Install);
    second.save_at(&dir.data()).expect("second save");

    let reloaded = Store::load_at(&dir.data()).expect("reload");
    assert_eq!(reloaded.prefs.daily_at, 480, "the lost update returned");
    assert_eq!(reloaded.prefs.dismissed, "");
    assert_eq!(reloaded.queue.len(), 1);
}
