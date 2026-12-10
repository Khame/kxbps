// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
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
        let base = match std::env::temp_dir().canonicalize() {
            Ok(path) => path,
            Err(_) => std::env::temp_dir(),
        };
        let root = base.join(format!("kxbps-instance-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in ["data", "config", "cache", "runtime", "tmp"] {
            fs::create_dir_all(root.join(dir)).expect("state dir");
        }
        for dir in ["runtime", "tmp"] {
            fs::set_permissions(root.join(dir), fs::Permissions::from_mode(0o700))
                .expect("private dir");
        }
        Self { root }
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }

    fn runtime(&self) -> PathBuf {
        self.root.join("runtime")
    }

    fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    fn state(&self) -> PathBuf {
        self.data().join("kxbps")
    }

    fn lock(&self) -> PathBuf {
        self.data().join("kxbps.lock")
    }

    fn socket(&self) -> PathBuf {
        self.data().join("kxbps.sock")
    }

    fn navigation_log(&self) -> PathBuf {
        self.data().join("kxbps.navigation-test.log")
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
        .env("XDG_CACHE_HOME", dir.cache())
        .env("XDG_RUNTIME_DIR", dir.runtime())
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
        .env("KXBPS_TEST_HOOKS", "1")
        .env_remove("KXBPS_TEST_QUIT_AFTER_MS")
        .env_remove("KXBPS_TEST_RESTART_AFTER_MS")
        .env_remove("KXBPS_TEST_NAVIGATION");
    cmd
}

fn command_without_runtime(dir: &Isolated, tmp: &Path) -> Command {
    let mut cmd = command(dir);
    cmd.env_remove("XDG_RUNTIME_DIR").env("TMPDIR", tmp);
    cmd
}

fn command_with_navigation(dir: &Isolated) -> Command {
    let mut cmd = command(dir);
    cmd.env("KXBPS_TEST_NAVIGATION", "1");
    cmd
}

fn spawn(dir: &Isolated) -> ChildGuard {
    spawn_quiet(command(dir))
}

fn spawn_quiet(mut cmd: Command) -> ChildGuard {
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    spawn_command(cmd)
}

fn spawn_command(mut cmd: Command) -> ChildGuard {
    ChildGuard(cmd.spawn().expect("start kxbps"))
}

fn spawn_shared_config(data: &Isolated, config_cache: &Isolated) -> ChildGuard {
    let mut cmd = command(data);
    cmd.env("XDG_CONFIG_HOME", config_cache.config())
        .env("XDG_CACHE_HOME", config_cache.cache());
    spawn_quiet(cmd)
}

fn second_launch(dir: &Isolated, args: &[&str]) -> ChildGuard {
    let mut cmd = command(dir);
    cmd.args(args);
    spawn_quiet(cmd)
}

fn navigation_owner(dir: &Isolated) -> ChildGuard {
    let mut cmd = command_with_navigation(dir);
    cmd.arg("--tray");
    spawn_quiet(cmd)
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

fn lock_pid(dir: &Isolated) -> u32 {
    fs::read_to_string(dir.lock())
        .ok()
        .and_then(|text| text.lines().next()?.trim().parse().ok())
        .unwrap_or(0)
}

fn socket_line(dir: &Isolated, line: &str) -> std::io::Result<u8> {
    let mut stream = UnixStream::connect(dir.socket())?;
    // Parallel owners render their first frame.
    stream.set_read_timeout(Some(EXIT))?;
    stream.write_all(format!("{line}\n").as_bytes())?;
    let mut reply = [0u8; 1];
    stream.read_exact(&mut reply)?;
    Ok(reply[0])
}

fn read_navigation(dir: &Isolated) -> Vec<String> {
    fs::read_to_string(dir.navigation_log())
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn wait_navigation(dir: &Isolated, count: usize) -> Vec<String> {
    let deadline = Instant::now() + EXIT;
    loop {
        let lines = read_navigation(dir);
        if lines.len() >= count || Instant::now() >= deadline {
            return lines;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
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
            let kind = fs::symlink_metadata(&path).expect("state kind").file_type();
            if kind.is_dir() {
                out.push((relative, None));
                walk(base, &path, out);
            } else if kind.is_file() {
                out.push((relative, Some(fs::read(&path).expect("state bytes"))));
            } else {
                out.push((relative, None));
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
    assert!(dir.lock().exists(), "the lock is not beside the state");

    let mut second = spawn(&dir);
    let status = wait_exit(second.child(), EXIT).expect("second did not exit");
    assert_eq!(status.code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn the_lock_is_owner_only() {
    let dir = Isolated::new("lock-mode");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");
    let mode = fs::metadata(dir.lock())
        .expect("lock metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "lock is owner-only");
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn a_duplicate_tray_launch_leaves_the_owner_alone() {
    let dir = Isolated::new("tray");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let mut cmd = command(&dir);
    cmd.arg("--tray");
    let mut second = spawn_quiet(cmd);
    let status = wait_exit(second.child(), EXIT).expect("--tray did not exit");
    assert_eq!(status.code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn a_second_launch_cannot_write_state() {
    let shared = Isolated::new("shared-state");
    let sentinel = Isolated::new("sentinel-state");
    fs::write(sentinel.config().join("keep"), b"keep").expect("sentinel config");
    fs::write(sentinel.cache().join("keep"), b"keep").expect("sentinel cache");
    let before = snapshot(&sentinel.root);

    let mut owner = spawn(&shared);
    assert!(wait_ready(&shared, READY), "owner never listened");
    std::thread::sleep(Duration::from_millis(1500));
    let shared_before = snapshot(&shared.data());

    let mut second = spawn_shared_config(&shared, &sentinel);
    let status = wait_exit(second.child(), EXIT);
    if status.is_none() {
        let _ = second.child().kill();
        let _ = second.child().wait();
    }
    assert_eq!(
        snapshot(&sentinel.root),
        before,
        "the second wrote config or cache"
    );
    assert_eq!(
        snapshot(&shared.data()),
        shared_before,
        "the second wrote data"
    );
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
    cmd.env("KXBPS_TEST_QUIT_AFTER_MS", "1500");
    let mut owner = spawn_quiet(cmd);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let status = wait_exit(owner.child(), EXIT).expect("owner did not quit");
    assert_eq!(status.code(), Some(0));
    assert!(!dir.lock().exists(), "the lock file stayed");

    let mut next = spawn(&dir);
    assert!(wait_ready(&dir, READY), "the next owner never listened");
    assert!(next.alive(), "the next owner exited");
}

#[test]
fn a_restart_from_an_older_parent_takes_over() {
    let dir = Isolated::new("restart-parent");
    let mut cmd = command(&dir);
    cmd.env("KXBPS_TEST_RESTART_AFTER_MS", "500");
    cmd.env("KXBPS_TEST_QUIT_AFTER_MS", "1500");
    let mut owner = spawn_quiet(cmd);
    assert!(wait_ready(&dir, READY), "owner never listened");
    let owner_pid = owner.child().id();

    let status = wait_exit(owner.child(), EXIT).expect("owner did not quit");
    assert_eq!(status.code(), Some(0));
    assert!(wait_ready(&dir, READY), "the restart never listened");
    let pid = lock_pid(&dir);
    assert_ne!(pid, owner_pid, "the lock stayed with the old process");
    let _ = Command::new("kill").arg(pid.to_string()).status();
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
fn different_state_dirs_do_not_block() {
    let first_dir = Isolated::new("state-a");
    let second_dir = Isolated::new("state-b");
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
    let mut child = spawn_command(cmd);
    let status = wait_exit(child.child(), EXIT).expect("kxbps ignored the bad lock");
    assert_eq!(status.code(), Some(1));
    let text = stderr_of(child.child());
    assert!(!text.is_empty(), "no message on stderr");
    assert!(!dir.socket().exists(), "the socket was created");
    assert!(!dir.state().exists(), "the state dir was created");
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
    let mut second = spawn_command(cmd);
    let status = wait_exit(second.child(), EXIT).expect("the second did not exit");
    let text = stderr_of(second.child());
    assert_eq!(status.code(), Some(0));
    assert!(text.contains("did not answer"), "stderr: {text}");
}

#[test]
fn the_client_navigation_reaches_the_handler() {
    let dir = Isolated::new("navigation");
    let mut owner = navigation_owner(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let cases: Vec<(&[&str], &str)> = vec![
        (&["--tray"], "packages\tinstalled\t0"),
        (&["--tray", "--filter", "updates"], "packages\tupdates\t0"),
        (&["--filter", "updates"], "packages\tupdates\t1"),
        (&["--section", "settings"], "settings\tupdates\t1"),
        (
            &["--filter", "updates", "--section", "settings"],
            "settings\tupdates\t1",
        ),
        (&[], "settings\tupdates\t1"),
        (&["--tray"], "settings\tupdates\t1"),
    ];

    for (index, (args, expected)) in cases.iter().enumerate() {
        let mut second = second_launch(&dir, args);
        let status = wait_exit(second.child(), EXIT).expect("second did not exit");
        assert_eq!(status.code(), Some(0));
        let lines = wait_navigation(&dir, index + 1);
        assert_eq!(
            lines.last().map(String::as_str),
            Some(*expected),
            "{args:?}"
        );
    }
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn the_protocol_accepts_only_supported_navigation() {
    let dir = Isolated::new("protocol");
    let mut owner = navigation_owner(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let steps = [
        ("show", "packages\tinstalled\t1"),
        ("tray", "packages\tinstalled\t1"),
        ("show filter=updates", "packages\tupdates\t1"),
        ("show section=settings", "settings\tupdates\t1"),
        (
            "tray filter=updates section=settings",
            "settings\tupdates\t1",
        ),
    ];

    for (index, (line, expected)) in steps.iter().enumerate() {
        assert_eq!(socket_line(&dir, line).expect(line), b'K', "{line}");
        let lines = wait_navigation(&dir, index + 1);
        assert_eq!(lines.last().map(String::as_str), Some(*expected), "{line}");
    }

    let count = read_navigation(&dir).len();
    for bad in [
        "",
        "SHOW",
        "show filter=bogus",
        "show section=../../etc",
        "show extra",
        "show filter=updates filter=installed",
    ] {
        assert_eq!(socket_line(&dir, bad).expect(bad), b'?', "{bad}");
    }
    let long = format!("show filter={}", "a".repeat(200));
    assert_eq!(socket_line(&dir, &long).expect("long"), b'?');
    assert_eq!(
        read_navigation(&dir).len(),
        count,
        "invalid requests navigated"
    );
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn invalid_client_values_are_refused() {
    let dir = Isolated::new("invalid-client");
    let mut owner = navigation_owner(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let mut second = second_launch(&dir, &["--filter", "bogus", "--section", "../../etc"]);
    let status = wait_exit(second.child(), EXIT).expect("second did not exit");
    assert_eq!(status.code(), Some(2));
    assert!(
        read_navigation(&dir).is_empty(),
        "an invalid request reached the owner"
    );
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn a_set_runtime_does_not_hide_the_owner() {
    let dir = Isolated::new("runtime-set");
    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let mut cmd = command_without_runtime(&dir, &dir.tmp());
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    let mut second = spawn_command(cmd);
    let status = wait_exit(second.child(), EXIT).expect("second did not exit");
    assert_eq!(status.code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn an_unset_runtime_does_not_hide_the_owner() {
    let dir = Isolated::new("runtime-unset");
    let mut cmd = command_without_runtime(&dir, &dir.tmp());
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    let mut owner = spawn_command(cmd);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let mut second = spawn(&dir);
    let status = wait_exit(second.child(), EXIT).expect("second did not exit");
    assert_eq!(status.code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn two_runtime_dirs_do_not_split_ownership() {
    let dir = Isolated::new("runtime-two");
    let other = dir.root.join("runtime2");
    fs::create_dir_all(&other).expect("second runtime");
    fs::set_permissions(&other, fs::Permissions::from_mode(0o700)).expect("runtime mode");

    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let mut cmd = command(&dir);
    cmd.env("XDG_RUNTIME_DIR", &other);
    let mut second = spawn_quiet(cmd);
    let status = wait_exit(second.child(), EXIT).expect("second did not exit");
    assert_eq!(status.code(), Some(0));
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn legacy_state_migrates_under_the_instance_lock() {
    let dir = Isolated::new("legacy");
    let legacy = dir.data().join("khaxbps");
    fs::create_dir_all(&legacy).expect("legacy dir");
    fs::write(
        legacy.join("queue.json"),
        b"[{\"name\":\"vim\",\"action\":\"install\"}]",
    )
    .expect("legacy queue");

    let mut owner = spawn(&dir);
    assert!(wait_ready(&dir, READY), "owner never listened");

    let migrated = dir.state().join("queue.json");
    let deadline = Instant::now() + READY;
    while !migrated.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(migrated.exists(), "the legacy queue did not migrate");
    assert!(
        !legacy.join("queue.json").exists(),
        "the legacy queue stayed"
    );
    assert!(owner.alive(), "the owner exited");
}

#[test]
fn two_stores_lose_the_first_update() {
    let dir = Isolated::new("lost-update");
    let mut first = Store::load_at(&dir.state()).expect("first store");
    let mut second = Store::load_at(&dir.state()).expect("second store");

    first.prefs.daily_at = 123;
    first.prefs.dismissed = "sig-a".to_owned();
    first.save_at(&dir.state()).expect("first save");

    second.toggle_queue("vim", QueueAction::Install);
    second.save_at(&dir.state()).expect("second save");

    let reloaded = Store::load_at(&dir.state()).expect("reload");
    assert_eq!(reloaded.prefs.daily_at, 480, "the lost update returned");
    assert_eq!(reloaded.prefs.dismissed, "");
    assert_eq!(reloaded.queue.len(), 1);
}
