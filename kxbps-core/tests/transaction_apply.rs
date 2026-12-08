// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::{Command, Output};

fn helper(input: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kxbps-transaction-apply"))
        .arg(input)
        .output()
        .expect("helper runs")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_rejected(output: &Output) {
    assert!(
        !output.status.success(),
        "exit={:?} stdout={} stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        stderr(output)
    );
    assert!(
        !stderr(output).contains("panicked"),
        "panic: {}",
        stderr(output)
    );
}

#[test]
fn an_empty_array_is_rejected() {
    assert_rejected(&helper("[]"));
}

#[test]
fn an_empty_command_list_is_rejected() {
    assert_rejected(&helper(r#"{"commands":[]}"#));
}

#[test]
fn an_empty_command_is_rejected_without_panic() {
    assert_rejected(&helper(r#"{"commands":[[]]}"#));
}

#[test]
fn invalid_json_is_rejected() {
    assert_rejected(&helper("not-json"));
}

#[test]
fn a_foreign_executable_is_rejected_before_it_runs() {
    let output = helper(r#"{"commands":[["pkexec","/bin/echo","helper-ran"]]}"#);
    assert_rejected(&output);
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("helper-ran"),
        "foreign program ran: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn a_json_nul_package_operand_is_rejected() {
    let output =
        helper(r#"{"commands":[["pkexec","/usr/bin/xbps-install","-S","-y","vim\u0000evil"]]}"#);
    assert_rejected(&output);
    assert!(
        stderr(&output).contains("NUL"),
        "stderr: {}",
        stderr(&output)
    );
}

#[test]
fn a_json_nul_repository_path_is_rejected() {
    let output = helper(
        r#"{"commands":[["pkexec","/usr/bin/xbps-install","--repository","/tmp/repo\u0000evil","-y","vim"]]}"#,
    );
    assert_rejected(&output);
    assert!(
        stderr(&output).contains("NUL"),
        "stderr: {}",
        stderr(&output)
    );
}
