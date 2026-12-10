// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cicho i bez okna.
//! Winodw starts offscreen and stays silent.
//! Any QML warning is a bug.

use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const PROBE: Duration = Duration::from_secs(6);

#[test]
fn the_window_starts_without_a_qml_warning() {
    let root = std::env::temp_dir().join(format!("kxbps-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["data", "config", "cache", "runtime"] {
        std::fs::create_dir_all(root.join(dir)).expect("state dir");
    }
    std::fs::set_permissions(root.join("runtime"), std::fs::Permissions::from_mode(0o700))
        .expect("runtime mode");

    let mut child = start(&root);
    std::thread::sleep(PROBE);
    let alive = child.try_wait().expect("poll the window").is_none();
    if alive {
        child.kill().expect("stop the window");
    }
    let output = child.wait_with_output().expect("collect the log");
    let _ = std::fs::remove_dir_all(&root);

    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(alive, "the window exited on its own:\n{log}");
    let qml: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("QML") || line.contains("QQml") || line.contains("qrc:"))
        .collect();
    assert!(qml.is_empty(), "the window logged:\n{log}");
}

fn start(root: &std::path::Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_kxbps"))
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .env_remove("KXBPS_TEST_HOOKS")
        .env_remove("KXBPS_TEST_QUIT_AFTER_MS")
        .env_remove("KXBPS_TEST_NAVIGATION")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start kxbps")
}
