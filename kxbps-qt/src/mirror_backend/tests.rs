use super::*;

use crate::mirror_model::{MirrorModelRust, parse_catalog_json};
use kxbps_core::builtin_mirrors;
use kxbps_core::load_catalog_from;
use kxbps_core::test_support::temp_dir;

const CATALOG_A: &str = "\
Zulu|https://zulu.example/voidlinux/|EU|Zululand|1
Alpha|https://alpha.example/voidlinux/|NA|Alphaland|2
Mike|https://mike.example/voidlinux/|EU|Mikeland|2
";

const CATALOG_B: &str = "\
Delta|https://delta.example/voidlinux/|AS|Deltaland|1
Epsilon|https://epsilon.example/voidlinux/|EU|Epsilonland|2
";

fn write(path: &Path, executable: bool) {
    std::fs::write(path, b"#!/bin/sh\nexit 0\n").expect("write");
    let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
    permissions.set_mode(if executable { 0o755 } else { 0o644 });
    std::fs::set_permissions(path, permissions).expect("chmod");
}

#[test]
fn a_ready_helper_needs_both_files_and_the_exec_bit() {
    let dir = temp_dir("ready");
    let helper = dir.join("kxbps-mirror-apply");
    let policy = dir.join("kxbps.policy");
    write(&helper, true);
    write(&policy, false);
    assert_eq!(helper_state(&helper, &policy), HelperState::Ready);
    assert!(helper_state(&helper, &policy).ready());
}

#[test]
fn a_missing_helper_is_named_as_such() {
    let dir = temp_dir("missing");
    let policy = dir.join("kxbps.policy");
    write(&policy, false);
    assert_eq!(
        helper_state(&dir.join("absent"), &policy),
        HelperState::MissingHelper
    );
}

#[test]
fn a_helper_without_the_exec_bit_is_not_ready() {
    let dir = temp_dir("noexec");
    let helper = dir.join("kxbps-mirror-apply");
    let policy = dir.join("kxbps.policy");
    write(&helper, false);
    write(&policy, false);
    assert_eq!(helper_state(&helper, &policy), HelperState::NotExecutable);
}

#[test]
fn a_missing_policy_is_named_as_such() {
    let dir = temp_dir("nopolicy");
    let helper = dir.join("kxbps-mirror-apply");
    write(&helper, true);
    assert_eq!(
        helper_state(&helper, &dir.join("absent.policy")),
        HelperState::MissingPolicy
    );
}

#[test]
fn only_ready_has_no_message() {
    assert_eq!(HelperState::Ready.key(), "");
    for state in [
        HelperState::MissingHelper,
        HelperState::NotExecutable,
        HelperState::MissingPolicy,
    ] {
        assert!(!state.key().is_empty());
        assert!(!state.ready());
    }
}

#[test]
fn an_answer_is_ok_with_its_latency() {
    let outcome = ProbeOutcome::classify(0, 178).expect("an answer is a result");
    assert_eq!(outcome.state_key, "ok");
    assert_eq!(outcome.latency_ms, 178);
    assert_eq!(outcome.error_key, "");
}

#[test]
fn the_timer_and_a_dead_host_get_distinct_keys() {
    let key = |code| ProbeOutcome::classify(code, 6500).unwrap().error_key;
    assert_eq!(key(1), "timeout");
    assert_eq!(key(2), "noResponse");
    assert_eq!(key(-1), "noResponse");
    for code in [1, 2] {
        let outcome = ProbeOutcome::classify(code, 999).unwrap();
        assert_eq!(outcome.state_key, "fail");
        assert_eq!(outcome.latency_ms, 0, "a failure has no latency");
    }
}

#[test]
fn a_cancelled_request_reports_no_result() {
    // Code 3: shutdown aborted request.
    assert_eq!(ProbeOutcome::classify(3, 1200), None);
}

#[test]
fn a_plain_http_mirror_is_refused_before_any_request() {
    let outcome = ProbeOutcome::refused(ProbeError::PlainHttp);
    assert_eq!(outcome.state_key, "fail");
    assert_eq!(outcome.error_key, "plainHttp");
    assert_eq!(outcome.latency_ms, 0);
    // Rule produces it, not transport.
    assert_eq!(
        check_probe_url("http://ftp.dk.xemacs.org/voidlinux/"),
        Err(ProbeError::PlainHttp)
    );
}

#[test]
fn a_plain_http_mirror_cannot_be_selected() {
    assert!(
        !is_selectable_mirror(builtin_mirrors(), "http://ftp.dk.xemacs.org/voidlinux/"),
        "the picker must not offer a URL the helper answers with code 2"
    );
    assert!(!is_selectable_mirror(
        builtin_mirrors(),
        "http://ftp.debian.ru/mirrors/voidlinux/"
    ));
    assert!(is_selectable_mirror(
        builtin_mirrors(),
        "https://repo-default.voidlinux.org/"
    ));
    assert!(
        is_selectable_mirror(builtin_mirrors(), "https://mirror.example.org/voidlinux/"),
        "a well-formed HTTPS base outside the list stays selectable"
    );
}

#[test]
fn only_a_mirror_that_answered_may_be_applied() {
    let mut verdicts = ProbeVerdicts::default();
    assert!(
        !verdicts.allows("https://repo-default.voidlinux.org/"),
        "an unprobed mirror must not reach the helper"
    );
    verdicts.record("https://repo-default.voidlinux.org/", true);
    assert!(verdicts.allows("https://repo-default.voidlinux.org/"));
    verdicts.record("https://repo-default.voidlinux.org/", false);
    assert!(
        !verdicts.allows("https://repo-default.voidlinux.org/"),
        "a failed probe takes the permission back"
    );
}

#[test]
fn one_catalogue_snapshot_keeps_rows_and_probe_targets_paired() {
    let dir = temp_dir("catalog-snapshot");
    let path = dir.join("mirrors.txt");
    std::fs::write(&path, CATALOG_A).expect("write A");
    let snapshot = load_catalog_from(std::slice::from_ref(&dir));
    assert_eq!(snapshot.len(), 3);

    let transferred =
        parse_catalog_json(&serde_json::to_string(&snapshot).expect("serialise snapshot"));
    assert_eq!(transferred, snapshot);

    let mut model = MirrorModelRust::empty();
    model.replace_catalog(&transferred);
    assert_eq!(model.visible_rows(), [1, 2, 0]);

    std::fs::write(&path, CATALOG_B).expect("replace B");
    let later = load_catalog_from(std::slice::from_ref(&dir));
    assert_eq!(later[0].url, "https://delta.example/voidlinux/");

    let visible = model.visible_rows();
    let targets = row_targets(&snapshot, &visible);
    assert_eq!(targets.len(), visible.len());
    for (row, url) in &targets {
        assert_eq!(
            model.row_at(*row).expect("model row").info.url.as_str(),
            url.as_str()
        );
    }
    assert!(
        targets
            .iter()
            .all(|(_, url)| !url.contains("delta") && !url.contains("epsilon")),
        "the model still shows catalogue A"
    );

    assert!(model.set_region_filter("EU"));
    let visible = model.visible_rows();
    assert_eq!(visible, [2, 0], "Mike then Zulu");
    let targets = row_targets(&snapshot, &visible);
    for (row, url) in &targets {
        assert_eq!(
            model.row_at(*row).expect("model row").info.url.as_str(),
            url.as_str()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_batch_covers_every_visible_row() {
    let all: Vec<usize> = (0..builtin_mirrors().len()).collect();
    let targets = row_targets(builtin_mirrors(), &all);
    assert_eq!(targets.len(), 28);
    for (row, url) in &targets {
        assert_eq!(builtin_mirrors()[usize::try_from(*row).unwrap()].url, *url);
    }
    let plain_http: Vec<String> = targets
        .iter()
        .filter(|(_, url)| check_probe_url(url).is_err())
        .map(|(_, url)| url.clone())
        .collect();
    assert_eq!(
        plain_http,
        [
            "http://ftp.dk.xemacs.org/voidlinux/",
            "http://ftp.debian.ru/mirrors/voidlinux/"
        ],
        "the two plain-HTTP entries stay in the list and are never requested"
    );
}

#[test]
fn a_filtered_batch_finishes_after_its_own_rows() {
    let all: Vec<usize> = (0..builtin_mirrors().len()).collect();
    assert_eq!(batch_total(&row_targets(builtin_mirrors(), &all)), 28);

    let europe = row_targets(builtin_mirrors(), &[2, 5, 7]);
    let total = batch_total(&europe);
    assert_eq!(total, 3);
    assert!(
        !batch_complete(2, total),
        "two of three answers is not done"
    );
    assert!(
        batch_complete(3, total),
        "the batch ends on its own count, not on the list's rows"
    );
}

#[test]
fn a_filtered_batch_probes_only_the_rows_it_was_given() {
    let targets = row_targets(builtin_mirrors(), &[2, 5]);
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].0, 2);
    assert_eq!(targets[1].0, 5);
    assert_eq!(targets[0].1, builtin_mirrors()[2].url);
    assert_eq!(targets[1].1, builtin_mirrors()[5].url);

    assert!(
        row_targets(builtin_mirrors(), &[]).is_empty(),
        "nothing visible, nothing probed"
    );
    assert!(
        row_targets(builtin_mirrors(), &[999]).is_empty(),
        "a row outside the list is dropped"
    );
}

#[test]
fn a_url_maps_back_to_its_row() {
    assert_eq!(row_of(builtin_mirrors(), DEFAULT_MIRROR), Some(0));
    let row = row_of(builtin_mirrors(), "http://ftp.debian.ru/mirrors/voidlinux/")
        .expect("the URL is still in the list");
    assert_eq!(
        builtin_mirrors()[usize::try_from(row).unwrap()].url,
        "http://ftp.debian.ru/mirrors/voidlinux/"
    );
    assert_eq!(
        row_of(builtin_mirrors(), "https://not-a-mirror.example/"),
        None
    );
}

#[test]
fn a_refused_apply_never_makes_the_backend_busy() {
    let mut apply = ApplyState::default();
    assert!(!apply.start(false), "no job, no busy");
    assert!(!apply.is_busy());
}

#[test]
fn a_handed_out_job_makes_the_backend_busy_once() {
    let mut apply = ApplyState::default();
    assert!(apply.start(true), "the first job moves the flag");
    assert!(apply.is_busy());
    assert!(
        !apply.start(true),
        "a second job while busy does not move the flag"
    );
    assert!(
        !apply.start(false),
        "a refused job while busy does not move the flag"
    );
    assert!(apply.is_busy());
}

#[test]
fn finishing_an_apply_clears_the_flag_exactly_once() {
    let mut apply = ApplyState::default();
    assert!(apply.start(true));
    assert!(apply.finish(), "the end of the job moves the flag");
    assert!(!apply.is_busy());
    assert!(!apply.finish(), "finishing while idle is a no-op");
    assert!(!apply.is_busy());
}

#[test]
fn a_finished_apply_can_start_again() {
    let mut apply = ApplyState::default();
    assert!(apply.start(true));
    assert!(apply.finish());
    assert!(apply.start(true), "the next apply is accepted");
    assert!(apply.is_busy());
}
}

#[cfg(test)]
mod arch_tests {
use super::parse_arch;

#[test]
fn repo_arch_accepts_safe_names() {
    for arch in ["x86_64", "x86_64-musl", "aarch64", "armv7l-musl"] {
        assert_eq!(parse_arch(arch).as_deref(), Some(arch));
        assert_eq!(parse_arch(&format!("{arch}\n")).as_deref(), Some(arch));
    }
}

#[test]
fn repo_arch_rejects_unsafe_names() {
    for raw in [
        "",
        "\n",
        "x86_64\n\n",
        "../evil",
        "../evil\n",
        "x86/../tmp",
        "a b",
        "a\tb",
        "a\nb",
        "a\x1bb",
        "a\x7fb",
    ] {
        assert_eq!(parse_arch(raw), None, "{raw:?}");
    }
}
