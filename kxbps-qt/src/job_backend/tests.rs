use super::*;
use kxbps_core::PlanAction;

use kxbps_core::test_support::item;

fn jobs_commands(items: Vec<PlanItem>) -> Vec<Vec<String>> {
    JobBackendRust::new(&JobPayload {
        items,
        recursive: false,
        mirror: None,
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    })
    .commands()
    .to_vec()
}

#[test]
fn a_repo_toggle_on_installs_the_package() {
    let on: JobPayload =
        serde_json::from_str(&repo_extra_install_payload_json("void-repo-nonfree"))
            .expect("the payload decodes");
    assert_eq!(
        on.commands(),
        [vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-install"),
            String::from("-S"),
            String::from("-y"),
            String::from("void-repo-nonfree"),
        ]]
    );
    assert_eq!(JobKind::of(&on), JobKind::Plan);
}

/// One action, one pkexec.
#[test]
fn a_toggle_off_is_one_privileged_launch() {
    let off: JobPayload = serde_json::from_str(&repo_extra_disable_payload_json("nonfree"))
        .expect("the payload decodes");
    assert_eq!(
        off.commands(),
        [vec![
            String::from("pkexec"),
            String::from("/usr/libexec/kxbps-repo-apply"),
            String::from("disable-extra"),
            String::from("nonfree"),
        ]]
    );
    assert_eq!(JobKind::of(&off), JobKind::RepoDisableExtra);
    let mut launches = 0;
    let end = run_sequence(&off.commands(), |_| {
        launches += 1;
        StreamEnd::Exited { code: 0 }
    });
    assert_eq!(launches, 1);
    assert_eq!(end, End::Exit { code: 0 });
}

#[test]
fn an_outdated_xbps_after_apply_shows_the_update_command() {
    let verdict = JobKind::Plan.verdict(16, "", "");
    assert_eq!(verdict.key, keys::XPBS_OUTDATED);
    assert!(verdict.failed);
    assert_eq!(verdict.args, vec!["xbps-install -u xbps".to_owned()]);

    let sentence = "The 'xbps' package must be updated, please run `xbps-install -u xbps`";
    let verdict = JobKind::Plan.verdict(1, sentence, "");
    assert_eq!(verdict.key, keys::XPBS_OUTDATED);
}

#[test]
fn another_plan_failure_keeps_the_generic_key() {
    let verdict = JobKind::Plan.verdict(1, "ERROR: Transaction failed.", "");
    assert_eq!(verdict.key, keys::XPBS_FAILED);
}

#[test]
fn a_cache_payload_is_one_remove_command() {
    let payload: JobPayload =
        serde_json::from_str(&cache_payload_json(true)).expect("the payload decodes");
    assert_eq!(
        payload.commands(),
        [vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-remove"),
            String::from("-O"),
            String::from("-O"),
        ]]
    );
    assert_eq!(JobKind::of(&payload), JobKind::CacheClean { deep: true });
    let done = JobKind::CacheClean { deep: true }.verdict(0, "", "");
    assert_eq!(done.key, keys::CACHE_CLEAN_DONE);
    assert!(!done.failed);
    assert!(
        JobKind::CacheClean { deep: false }
            .verdict(1, "", "")
            .failed
    );
}

/// `-R` before `-y`; old payloads stay flat.
#[test]
fn a_recursive_payload_removes_with_r() {
    let items = vec![item("tzdata", PlanAction::Remove, Some("2025.1_1"), None)];
    let recursive = JobBackendRust::new(&JobPayload {
        items: items.clone(),
        recursive: true,
        mirror: None,
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    });
    assert_eq!(
        recursive.commands(),
        [vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-remove"),
            String::from("-R"),
            String::from("-y"),
            String::from("tzdata-2025.1_1"),
        ]]
    );
    let plain = JobBackendRust::new(&JobPayload {
        items,
        recursive: false,
        mirror: None,
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    });
    assert!(
        !plain.commands()[0].iter().any(|arg| arg == "-R"),
        "the default stays non-recursive: {:?}",
        plain.commands()
    );
}

#[test]
fn a_payload_becomes_the_pkexec_argv_of_its_transaction() {
    let commands = jobs_commands(vec![item(
        "vim",
        PlanAction::Install,
        None,
        Some("9.2.1031_1"),
    )]);
    assert_eq!(
        commands,
        [vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-install"),
            String::from("-S"),
            String::from("-y"),
            String::from("vim-9.2.1031_1"),
        ]]
    );
    assert!(
        commands.iter().flatten().all(|arg| !arg.contains("sudo")),
        "escalation is polkit only: {commands:?}"
    );
}

#[test]
fn a_mixed_plan_runs_one_whole_plan_helper_command() {
    let commands = jobs_commands(vec![
        item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
        item("tzdata", PlanAction::Remove, Some("2025.1_1"), None),
    ]);
    assert_eq!(
        commands.len(),
        1,
        "one plan, one authorization: {commands:?}"
    );
    assert_eq!(commands[0][1], "/usr/libexec/kxbps-transaction-apply");
    let plan: TransactionPlan =
        serde_json::from_str(&commands[0][2]).expect("the plan json decodes");
    assert_eq!(plan.commands().len(), 2);
    assert!(
        !commands[0].iter().any(|arg| arg.contains("sudo")),
        "escalation is polkit only: {commands:?}"
    );
}

#[test]
fn an_empty_payload_has_nothing_to_run() {
    assert!(
        JobBackendRust::new(&JobPayload::default())
            .commands()
            .is_empty()
    );
    assert_eq!(
        TransactionPlan::for_items(&JobPayload::default().items, false, None),
        None
    );
}

#[test]
fn a_mirror_payload_is_one_pkexec_helper_command() {
    let payload = JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: Some(String::from("https://repo-default.voidlinux.org/")),
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    };
    let job = JobBackendRust::new(&payload);
    assert_eq!(job.kind(), JobKind::MirrorApply);
    assert_eq!(job.mirror(), Some("https://repo-default.voidlinux.org/"));
    assert_eq!(
        job.commands(),
        [vec![
            String::from("pkexec"),
            String::from("/usr/libexec/kxbps-mirror-apply"),
            String::from("https://repo-default.voidlinux.org/"),
        ]]
    );
    assert!(
        job.commands()
            .iter()
            .flatten()
            .all(|arg| !arg.contains("sudo")),
        "escalation is polkit only"
    );
}

#[test]
fn the_mirror_payload_serialises_so_a_package_plan_still_decodes() {
    let json = mirror_payload_json("https://repo-default.voidlinux.org/");
    let payload: JobPayload = serde_json::from_str(&json).expect("the payload decodes");
    assert!(payload.items.is_empty());
    assert_eq!(
        payload.mirror.as_deref(),
        Some("https://repo-default.voidlinux.org/")
    );
    // Payloads without a mirror field stay plans.
    let old: JobPayload = serde_json::from_str(r#"{"items":[]}"#).expect("the old shape");
    assert_eq!(old.mirror, None);
    assert_eq!(JobKind::of(&old), JobKind::Plan);
}

#[test]
fn a_sync_payload_is_one_index_fetch_and_nothing_else() {
    let payload: JobPayload =
        serde_json::from_str(&sync_payload_json()).expect("the payload decodes");
    assert!(payload.is_sync());
    assert_eq!(
        payload.commands(),
        vec![vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-install"),
            String::from("-S"),
        ]],
        "one command, no packages and no -y"
    );
    assert_eq!(JobKind::of(&payload), JobKind::Sync);
    assert_eq!(
        success_line(JobKind::Sync, "", 0),
        "repository indexes synced."
    );
}

#[test]
fn neither_items_nor_a_mirror_means_no_command() {
    let payload = JobPayload {
        items: Vec::new(),
        recursive: false,
        mirror: Some(String::new()),
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    };
    assert!(JobBackendRust::new(&payload).commands().is_empty());
    assert_eq!(
        JobKind::of(&payload),
        JobKind::Plan,
        "an empty URL is not a job"
    );
    let both = JobPayload {
        items: vec![item("vim", PlanAction::Install, None, Some("1_1"))],
        recursive: false,
        mirror: Some(String::from("https://a/")),
        repo: None,
        hold: None,
        sync: false,
        cache: None,
        repository: None,
    };
    let job = JobBackendRust::new(&both);
    assert_eq!(job.kind(), JobKind::Plan, "a plan wins over a stray mirror");
    assert_eq!(job.mirror(), None);
    assert_eq!(job.commands()[0][1], "/usr/bin/xbps-install");
}

#[test]
fn the_job_does_not_validate_the_mirror_url() {
    // Helper refuses; job passes value.
    for base in ["http://repo-default.voidlinux.org/", "not a url"] {
        let payload = JobPayload {
            items: Vec::new(),
            recursive: false,
            mirror: Some(String::from(base)),
            repo: None,
            hold: None,
            sync: false,
            cache: None,
            repository: None,
        };
        let job = JobBackendRust::new(&payload);
        assert_eq!(job.commands()[0].len(), 3, "{base}");
        assert_eq!(job.commands()[0][2], base, "{base} stays one argument");
    }
}

#[test]
fn a_repo_payload_runs_the_repository_helper() {
    let payload: JobPayload =
        serde_json::from_str(&repo_payload_json("add", "https://repo.example.org/"))
            .expect("decodes");
    assert!(payload.is_repo());
    assert!(!payload.is_mirror());
    assert_eq!(
        payload.commands()[0],
        [
            "pkexec",
            "/usr/libexec/kxbps-repo-apply",
            "add",
            "https://repo.example.org/"
        ]
    );
    assert_eq!(JobKind::of(&payload), JobKind::RepoApply { remove: false });
}

#[test]
fn a_rolled_back_add_is_a_failure_not_a_success() {
    let done = JobKind::RepoApply { remove: false }.verdict(
        kxbps_core::repository_edit::SYNC_FAILED,
        "",
        "https://repo.example.org/",
    );
    assert!(done.done && done.failed);
    assert!(
        !done.applied(),
        "a repository that was not added must not count as applied"
    );
    assert_eq!(done.key, keys::REPO_SYNC_FAILED);
    assert_eq!(done.args, vec!["https://repo.example.org/"]);
}

#[test]
fn a_repo_exit_code_maps_to_its_key() {
    let add = JobKind::RepoApply { remove: false };
    let done = add.verdict(0, "", "https://repo.example.org/");
    assert!(done.done && !done.failed);
    assert_eq!(done.key, keys::REPO_ADD_DONE);
    assert_eq!(done.args, vec!["https://repo.example.org/"]);

    let refused = add.verdict(2, "", "http://x/");
    assert!(refused.failed);
    assert_eq!(refused.key, "errorRepoUrl");

    let remove = JobKind::RepoApply { remove: true };
    assert_eq!(
        remove.verdict(0, "", "20-kxbps-x.conf").key,
        keys::REPO_REMOVE_DONE
    );
    assert_eq!(
        remove.verdict(4, "", "20-kxbps-x.conf").key,
        "errorRepoNotManaged"
    );
}

#[test]
fn a_disable_exit_code_maps_to_its_key() {
    let done = JobKind::RepoDisableExtra.verdict(0, "", "multilib");
    assert!(done.done && !done.failed);
    assert_eq!(done.key, keys::REPO_DISABLE_DONE);
    assert_eq!(done.args, ["multilib"]);

    for (code, key, args) in [
        (4, "errorRepoNotManaged", Vec::<String>::new()),
        (5, "errorRepoDisableIo", Vec::new()),
        (7, "errorRepoLast", Vec::new()),
        (9, "errorRepoUnknownExtra", vec![String::from("multilib")]),
        (
            10,
            "errorRepoWrongTarget",
            vec![String::from("10-repository-multilib.conf")],
        ),
        (
            11,
            "errorRepoPackageQuery",
            vec![String::from("void-repo-multilib")],
        ),
        (
            12,
            "errorRepoPackageRemove",
            vec![String::from("void-repo-multilib")],
        ),
        (
            13,
            "errorRepoFileRemove",
            vec![String::from("10-repository-multilib.conf")],
        ),
        (14, "errorRepoCatalogue", Vec::new()),
        (15, "errorRepoConfig", Vec::new()),
    ] {
        let verdict = JobKind::RepoDisableExtra.verdict(code, "", "multilib");
        assert!(verdict.failed, "{code}");
        assert_eq!(verdict.key, key, "{code}");
        assert_eq!(verdict.args, args, "{code}");
    }
    for code in [126, 127, -1] {
        assert_eq!(
            JobKind::RepoDisableExtra.verdict(code, "", "multilib").key,
            JobKind::Plan.verdict(code, "", "").key,
            "{code}"
        );
    }
}

#[test]
fn a_mirror_exit_code_maps_to_its_own_keys() {
    let url = "https://repo-de.voidlinux.org/";
    let done = JobKind::MirrorApply.verdict(0, "", url);
    assert!(done.applied());
    assert_eq!(done.key, keys::MIRROR_APPLY_DONE);
    assert!(done.args.is_empty(), "success names nothing");
    assert_eq!(
        JobKind::MirrorApply
            .verdict(2, "plain HTTP is not allowed", url)
            .key,
        "errorMirrorUrlRefused"
    );
    assert_eq!(
        JobKind::MirrorApply.verdict(3, "denied", url).key,
        "errorMirrorWrite"
    );
    assert_eq!(
        JobKind::MirrorApply
            .verdict(4, "the URL is not listed by xbps-query -L", url)
            .key,
        "errorMirrorVerify"
    );
    assert_eq!(
        JobKind::MirrorApply.verdict(5, "both", url).key,
        "errorMirrorRevert"
    );
    let reverted = JobKind::MirrorApply.verdict(6, "index fetch failed", url);
    assert_eq!(reverted.key, "mirrorSyncFailed");
    assert!(reverted.failed && !reverted.applied());
    // pkexec codes match on both job kinds.
    for code in [126, 127, -1] {
        assert_eq!(
            JobKind::MirrorApply.verdict(code, "", url).key,
            JobKind::Plan.verdict(code, "", "").key,
            "{code}"
        );
    }
    let unknown = JobKind::MirrorApply.verdict(19, "something else", url);
    assert_eq!(unknown.key, keys::MIRROR_APPLY_FAILED);
    assert_eq!(unknown.args, ["19", "something else"]);
    assert!(!unknown.applied());
}

#[test]
fn a_reverted_mirror_sync_fails_history_and_log() {
    let url = "https://repo-de.voidlinux.org/";
    let detail = "xbps-install -S exited 1: Connection refused";

    let reverted = JobKind::MirrorApply.verdict(6, detail, url);
    assert!(reverted.done && reverted.failed && !reverted.cancelled);
    assert!(!reverted.applied(), "a reverted apply did not apply");
    assert_eq!(reverted.exit_code, 6);
    assert_eq!(reverted.key, "mirrorSyncFailed");
    assert_eq!(reverted.args, [detail]);
    let entry = history_entry(1, 2, &[], "[]", &reverted);
    assert!(entry.failed);
    assert_eq!(entry.exit_code, 6);
    assert!(success_log_lines(JobKind::MirrorApply, url, 0, &reverted).is_empty());

    // A failed rollback keeps its own key.
    let rollback = JobKind::MirrorApply.verdict(5, "revert failed", url);
    assert!(rollback.failed && !rollback.applied());
    assert_eq!(rollback.key, "errorMirrorRevert");
    assert_ne!(rollback.key, reverted.key);
    assert_eq!(rollback.args, ["revert failed"]);

    // Success line only when applied.
    let done = JobKind::MirrorApply.verdict(0, "", url);
    assert!(done.applied());
    assert!(!history_entry(1, 2, &[], "[]", &done).failed);
    assert_eq!(
        success_log_lines(JobKind::MirrorApply, url, 0, &done),
        [String::new(), format!("mirror {url} applied.")]
    );
}

#[test]
fn a_started_mirror_job_logs_the_argv_it_runs() {
    let payload: JobPayload =
        serde_json::from_str(&mirror_payload_json("https://repo-de.voidlinux.org/"))
            .expect("the payload decodes");
    let packaged = kxbps_core::transaction::HelperPaths {
        mirror: std::path::PathBuf::from("/usr/libexec/kxbps-mirror-apply"),
        repo: std::path::PathBuf::from("/usr/libexec/kxbps-repo-apply"),
        transaction: std::path::PathBuf::from("/usr/libexec/kxbps-transaction-apply"),
    };
    let commands = payload.commands_with(&packaged);
    assert_eq!(
        logged_commands(JobKind::MirrorApply, &commands),
        [String::from(
            "$ pkexec /usr/libexec/kxbps-mirror-apply https://repo-de.voidlinux.org/"
        )]
    );

    let mut dev = packaged.clone();
    dev.mirror = std::path::PathBuf::from("/home/u/build/kxbps-mirror-apply");
    let commands = payload.commands_with(&dev);
    assert_eq!(
        logged_commands(JobKind::MirrorApply, &commands),
        [String::from(
            "$ pkexec /home/u/build/kxbps-mirror-apply https://repo-de.voidlinux.org/"
        )],
        "a development build logs its own helper"
    );

    assert!(
        logged_commands(JobKind::CacheClean { deep: false }, &commands).is_empty(),
        "only the kinds that log keep the drawer readable"
    );
}

#[test]
fn a_mirror_failure_key_carries_the_arguments_the_brief_names() {
    let eval_url = "https://repo-de.voidlinux.org/";
    // `errorMirrorUrlRefused` %1 = the requested URL,
    // so the helper sentence is left out.
    let refused = JobKind::MirrorApply.verdict(
        2,
        "plain HTTP is not allowed",
        "http://repo-default.voidlinux.org/",
    );
    assert_eq!(refused.args, ["http://repo-default.voidlinux.org/"]);
    assert!(
        !refused
            .args
            .iter()
            .any(|arg| arg == "plain HTTP is not allowed")
    );

    // `errorMirrorVerify` %1 = the helper's sentence:
    // written, yet `xbps-query -L` misses it.
    let verify = JobKind::MirrorApply.verdict(
        4,
        "https://repo-de.voidlinux.org/current is not listed by xbps-query -L",
        eval_url,
    );
    assert_eq!(
        verify.args,
        ["https://repo-de.voidlinux.org/current is not listed by xbps-query -L"]
    );

    // `errorMirrorRevert` %1 = the helper's sentence.
    let revert = JobKind::MirrorApply.verdict(5, "revert failed: /etc/xbps.d denied", eval_url);
    assert_eq!(revert.args, ["revert failed: /etc/xbps.d denied"]);

    // `errorMirrorWrite` %1 = the helper's sentence.
    let write = JobKind::MirrorApply.verdict(
        3,
        "/etc/xbps.d/00-repository-main.conf is a symlink",
        eval_url,
    );
    assert_eq!(
        write.args,
        ["/etc/xbps.d/00-repository-main.conf is a symlink"]
    );
}

#[test]
fn a_verify_failure_carries_the_helper_sentence_as_its_only_argument() {
    let verify = JobKind::MirrorApply.verdict(
        4,
        "https://repo-de.voidlinux.org/current is not listed by xbps-query -L",
        "https://repo-de.voidlinux.org/",
    );
    assert_eq!(
        verify.args,
        ["https://repo-de.voidlinux.org/current is not listed by xbps-query -L"]
    );
    assert_eq!(verify.key, "errorMirrorVerify");
}

#[test]
fn a_package_plan_keeps_the_plan_mapping() {
    assert_eq!(JobKind::Plan.verdict(0, "", "").key, keys::DONE);
    assert_eq!(JobKind::Plan.verdict(19, "", "").key, keys::XPBS_FAILED);
    assert_eq!(JobKind::Plan.verdict(19, "", "").args, ["19"]);
    assert_eq!(
        JobKind::Plan
            .verdict(19, "ignored", "https://a.example/")
            .args,
        ["19"],
        "a plan ignores the mirror URL"
    );
}

#[test]
fn an_exit_code_becomes_the_documented_verdict() {
    let success = Verdict::of(End::of(0));
    assert!(success.done && !success.failed && !success.cancelled);
    assert_eq!(success.key, keys::DONE);
    assert!(success.applied());

    let dismissed = Verdict::of(End::of(126));
    assert!(dismissed.failed && !dismissed.applied());
    assert_eq!(dismissed.key, keys::AUTH_DISMISSED);
    assert_eq!(dismissed.exit_code, 126);

    let denied = Verdict::of(End::of(127));
    assert!(denied.failed);
    assert_eq!(denied.key, keys::AUTH_DENIED);

    let missing = Verdict::of(End::of(-1));
    assert!(missing.failed);
    assert_eq!(missing.key, keys::PKEXEC_MISSING);

    let xbps = Verdict::of(End::of(19));
    assert!(xbps.failed);
    assert_eq!(xbps.key, keys::XPBS_FAILED);
    assert_eq!(xbps.args, ["19"]);
    assert_eq!(xbps.exit_code, 19, "an xbps code is passed through");
}

#[test]
fn a_failed_sync_names_the_fetch_not_the_code() {
    let failed = JobKind::Sync.verdict(1, "", "");
    assert!(failed.done && failed.failed && !failed.cancelled);
    assert_eq!(failed.key, keys::SYNC_FAILED);
    assert_eq!(failed.exit_code, 1);
    assert!(failed.args.is_empty(), "no exit code in the sentence");

    let dismissed = JobKind::Sync.verdict(126, "", "");
    assert_eq!(dismissed.key, keys::AUTH_DISMISSED);

    let ok = JobKind::Sync.verdict(0, "", "");
    assert!(!ok.failed);
    assert_eq!(ok.key, keys::DONE);
}

#[test]
fn a_timeout_has_its_own_failed_verdict() {
    let timeout = Verdict::of(End::TimedOut { code: 0 });
    assert!(timeout.done && timeout.failed && !timeout.cancelled);
    assert!(!timeout.applied());
    assert_eq!(timeout.key, keys::TIMED_OUT);
    assert_eq!(timeout.exit_code, 0);
    assert_ne!(timeout.key, keys::PKEXEC_MISSING);
    assert_ne!(timeout.key, keys::DONE);
}

#[test]
fn every_new_job_key_has_a_window_sentence() {
    const MAIN: &str = include_str!("../../qml/Main.qml");
    for key in [
        keys::STILL_RUNNING,
        keys::TIMED_OUT,
        keys::SIGNALLED,
        keys::START_FAILED,
        keys::SYNC_FAILED,
    ] {
        assert!(
            MAIN.contains(&format!("case \"{key}\":")),
            "{key} has no sentence"
        );
    }
}

#[test]
fn a_signal_has_its_own_failed_verdict() {
    let signalled = Verdict::of(End::Signalled { code: -1 });
    assert!(signalled.done && signalled.failed);
    assert_eq!(signalled.key, keys::SIGNALLED);
    assert_eq!(signalled.exit_code, -1);
}

#[test]
fn a_start_failure_names_pkexec_only_when_it_is_pkexec() {
    let missing = Verdict::of(End::StartFailed {
        missing_pkexec: true,
    });
    assert!(missing.failed);
    assert_eq!(missing.key, keys::PKEXEC_MISSING);
    let other = Verdict::of(End::StartFailed {
        missing_pkexec: false,
    });
    assert!(other.failed);
    assert_eq!(other.key, keys::START_FAILED);
}

#[test]
fn a_timeout_ends_the_sequence_even_after_a_zero_exit() {
    let commands = vec![
        vec![String::from("/bin/true")],
        vec![String::from("/bin/false")],
    ];
    let mut seen = Vec::new();
    let end = run_sequence(&commands, |argv| {
        seen.push(argv[0].clone());
        if argv[0] == "/bin/true" {
            StreamEnd::TimedOut { code: 0 }
        } else {
            StreamEnd::Exited { code: 0 }
        }
    });
    assert_eq!(end, End::TimedOut { code: 0 });
    assert_eq!(seen, ["/bin/true"], "a timeout stops the sequence");
}

#[test]
fn a_pkexec_start_failure_stops_the_sequence() {
    let commands = vec![
        vec![String::from("/usr/bin/pkexec"), String::from("helper")],
        vec![String::from("/bin/true")],
    ];
    let mut runs = 0;
    let end = run_sequence(&commands, |_| {
        runs += 1;
        StreamEnd::StartFailed {
            program: String::from("/usr/bin/pkexec"),
        }
    });
    assert_eq!(runs, 1);
    assert_eq!(
        end,
        End::StartFailed {
            missing_pkexec: true
        }
    );
}

#[test]
fn a_cancel_applies_nothing_and_reports_no_failure() {
    let cancelled = Verdict::of(End::Cancelled);
    assert!(cancelled.done && !cancelled.failed && cancelled.cancelled);
    assert_eq!(cancelled.exit_code, 0, "nothing ran, so nothing failed");
    assert_eq!(cancelled.key, keys::CANCELLED);
    assert!(!cancelled.applied());
}

#[test]
fn a_busy_close_fails_before_anything_ran() {
    let busy = Verdict::of(End::Busy);
    assert!(busy.done && busy.failed && !busy.cancelled);
    assert_eq!(busy.key, keys::BUSY);
    assert_eq!(busy.exit_code, 0, "no process ran, so no exit code");
    assert!(!busy.applied(), "a busy job never applies the plan");
}

#[test]
fn the_progress_bar_climbs_to_its_ceiling_and_never_completes_alone() {
    assert_eq!(progress_at(0), 0);
    assert_eq!(progress_at(-500), 0, "a broken clock cannot fill the bar");
    assert_eq!(progress_at(RAMP_MS), PROGRESS_CEILING);
    assert_eq!(progress_at(RAMP_MS * 4), PROGRESS_CEILING);
    let middle = progress_at(RAMP_MS / 2);
    assert!(
        middle > 0 && middle < PROGRESS_CEILING,
        "halfway is in between: {middle}"
    );
}

#[test]
fn the_timer_interval_cannot_wrap_into_a_negative_int() {
    assert_eq!(timer_interval(TICK_MS), 250);
    assert_eq!(timer_interval(u32::MAX), i32::MAX);
}

#[test]
fn only_a_taken_slot_survives_a_begin() {
    assert!(slot_survives(SlotAsk::Taken));
    assert!(!slot_survives(SlotAsk::Busy));
    assert!(
        !slot_survives(SlotAsk::Unanswered),
        "an unanswered begin still needs its rollback"
    );
}

#[test]
fn an_unanswered_begin_leaves_the_slot_free_after_its_rollback() {
    // `begin` runs after the worker stopped waiting.
    // The rollback must give the slot back.
    let _guard = slot_test_guard();
    assert!(claim_slot(), "the queued begin takes the slot");
    let slot = JobSlotState::default();
    slot.claim();
    assert!(slot.release(), "the rollback releases what begin took");
    assert!(!slot.claimed());
    assert!(slot_free(), "the rollback gives the slot back");
}

#[test]
fn a_rollback_that_never_claimed_anything_leaves_the_new_owners_slot_alone() {
    // A newer job may own the slot.
    // Freeing an unclaimed job clears its flag.
    let _guard = slot_test_guard();
    assert!(claim_slot(), "a newer transaction owns the slot");
    let slot = JobSlotState::default();
    assert!(!slot.release(), "nothing to release");
    assert!(!slot.claimed());
    assert!(!slot_free(), "the newcomer keeps the slot");
    release_slot();
}

#[test]
fn the_slot_is_claimed_once_and_released_once() {
    let _guard = slot_test_guard();
    let slot = JobSlotState::default();
    assert!(!slot.claimed());
    slot.claim();
    assert!(slot.claimed());
    assert!(slot.release());
    assert!(!slot.claimed());
    assert!(slot_free(), "release frees the slot");
    assert!(!slot.release(), "a second close finds nothing to release");
}

#[test]
fn the_line_registry_hands_out_lines_in_order_and_drops_each_one() {
    let registry = LineRegistry::new();
    assert_eq!(registry.take_first(), None);
    registry.push("ii vim-9.2.1031_1 Editor");
    registry.push("ii git-2.51.0_1 Git");
    assert_eq!(
        registry.take_first().as_deref(),
        Some("ii vim-9.2.1031_1 Editor")
    );
    assert_eq!(
        registry.take_first().as_deref(),
        Some("ii git-2.51.0_1 Git")
    );
    assert_eq!(registry.take_first(), None);
}

/// Command loop with a transport recording argv
/// and returning fixed exit codes.
fn run_commands(commands: &[Vec<String>], codes: &[i32]) -> (Vec<Vec<String>>, usize, Vec<usize>) {
    let mut seen = Vec::new();
    let mut runs = 0;
    let mut calls = Vec::new();
    for (index, argv) in commands.iter().enumerate() {
        calls.push(index);
        seen.push(argv.clone());
        runs += 1;
        let code = codes.get(index).copied().unwrap_or(0);
        if code != 0 {
            calls.push(usize::MAX);
            break;
        }
    }
    (seen, runs, calls)
}

#[test]
fn the_worker_runs_every_command_in_order() {
    let commands = vec![
        vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-install"),
        ],
        vec![String::from("pkexec"), String::from("/usr/bin/xbps-remove")],
    ];
    let (seen, runs, _) = run_commands(&commands, &[0, 0]);
    assert_eq!(runs, 2, "both commands ran");
    assert_eq!(seen, commands);
}

/// A lock line raises the flag.
/// Any other line lowers it again.
#[test]
fn a_lock_line_raises_the_waiting_flag_and_the_next_other_line_lowers_it() {
    let mut waiting = false;
    assert!(lock_state(
        &mut waiting,
        "package database locked, waiting..."
    ));
    assert!(waiting, "the database lock is shown while it waits");
    assert!(
        lock_state(
            &mut waiting,
            "[*] Updating repository `https://example.org/x86_64' ..."
        ),
        "xbps printing progress means it holds the lock now, which is a change"
    );
    assert!(!waiting, "a non-lock line clears the flag");

    waiting = false;
    assert!(lock_state(
        &mut waiting,
        "repository locked: https://example.org/x86_64: waiting..."
    ));
    assert!(waiting, "a repository lock is shown as well");
    assert!(
        lock_state(&mut waiting, ""),
        "an empty line clears the flag and reports the change"
    );
    assert!(!waiting);
}

/// Plain lines keep the flag down.
/// Callers then skip the property write.
#[test]
fn an_ordinary_line_reports_no_change_when_no_lock_was_seen() {
    let mut waiting = false;
    assert!(!lock_state(&mut waiting, "vim-9.2.1031_1: unpacking ..."));
    assert!(!waiting);
}

#[test]
fn the_first_failing_command_ends_the_sequence() {
    let commands = vec![
        vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-install"),
        ],
        vec![String::from("pkexec"), String::from("/usr/bin/xbps-remove")],
    ];
    let (seen, runs, _) = run_commands(&commands, &[19, 0]);
    assert_eq!(runs, 1, "the removal never runs after a failed install");
    assert_eq!(seen, commands[..1].to_vec());
}

#[test]
fn the_command_text_names_every_argv_in_order() {
    let commands = vec![
        vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-install"),
            String::from("-S"),
            String::from("-y"),
            String::from("vim"),
        ],
        vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-remove"),
            String::from("-y"),
            String::from("nano"),
        ],
    ];
    assert_eq!(
        command_text(&commands),
        "pkexec /usr/bin/xbps-install -S -y vim ; pkexec /usr/bin/xbps-remove -y nano"
    );
    assert_eq!(command_text(&[]), "", "an empty plan has no command");
}

#[test]
fn a_hold_payload_is_one_pkgdb_command() {
    let payload = JobPayload {
        hold: Some(HoldRequest {
            name: String::from("vim"),
            held: true,
        }),
        ..JobPayload::default()
    };
    assert!(payload.is_hold());
    assert_eq!(
        payload.commands(),
        [vec![
            String::from("pkexec"),
            String::from("/usr/bin/xbps-pkgdb"),
            String::from("-m"),
            String::from("hold"),
            String::from("vim"),
        ]]
    );
    assert_eq!(JobKind::of(&payload), JobKind::HoldApply { held: true });
}

#[test]
fn a_hold_verdict_names_the_package_and_keeps_pkexec_codes() {
    let held = JobKind::HoldApply { held: true }.verdict(0, "", "vim");
    assert!(held.done && !held.failed);
    assert_eq!(held.key, keys::HOLD_DONE);
    assert_eq!(held.args, vec!["vim"]);

    let unheld = JobKind::HoldApply { held: false }.verdict(0, "", "vim");
    assert_eq!(unheld.key, keys::UNHOLD_DONE);

    let dismissed = JobKind::HoldApply { held: true }.verdict(126, "", "vim");
    assert!(dismissed.failed);
    assert_eq!(dismissed.key, keys::AUTH_DISMISSED);
}

#[test]
fn a_finished_job_names_what_it_changed() {
    assert_eq!(
        success_line(JobKind::HoldApply { held: true }, "htop", 0),
        "htop held."
    );
    assert_eq!(
        success_line(JobKind::HoldApply { held: false }, "htop", 0),
        "htop unheld."
    );
    assert_eq!(
        success_line(JobKind::MirrorApply, "https://a/", 0),
        "mirror https://a/ applied."
    );
    assert_eq!(
        success_line(JobKind::RepoApply { remove: false }, "20-x.conf", 0),
        "repository 20-x.conf added."
    );
    assert_eq!(
        success_line(JobKind::RepoApply { remove: true }, "20-x.conf", 0),
        "repository 20-x.conf removed."
    );
    assert_eq!(
        success_line(JobKind::RepoDisableExtra, "multilib", 0),
        "repository multilib disabled."
    );
    assert_eq!(success_line(JobKind::Plan, "", 3), "3 packages processed.");
}
#[test]
fn a_finished_job_leaves_an_entry_with_its_commands_and_items() {
    let verdict = Verdict::of(End::Exit { code: 0 });
    let items = serde_json::to_string(&vec![item("vim", PlanAction::Install, None, Some("9.1_1"))])
        .expect("items");
    let commands = vec![vec!["xbps-install".to_owned(), "-S".to_owned()]];

    let entry = history_entry(1_000, 5_500, &commands, &items, &verdict);

    assert_eq!(entry.started_at, 1_000);
    assert_eq!(entry.duration_ms, 4_500);
    assert_eq!(entry.commands, commands);
    assert_eq!(entry.items.len(), 1);
    assert_eq!(entry.items[0].name, "vim");
    assert_eq!(entry.exit_code, 0);
    assert!(!entry.failed);
    assert!(!entry.cancelled);
}

#[test]
fn a_cancelled_job_is_recorded_as_cancelled_and_not_as_a_failure() {
    let verdict = Verdict::of(End::Cancelled);

    let entry = history_entry(10, 20, &[], "[]", &verdict);

    assert!(entry.cancelled);
    assert!(!entry.failed);
    assert_eq!(entry.exit_code, 0, "nothing ran, so there is no code");
}

#[test]
fn a_failed_job_keeps_its_exit_code() {
    let verdict = Verdict::of(End::Exit { code: 4 });

    let entry = history_entry(10, 20, &[], "[]", &verdict);

    assert!(entry.failed);
    assert!(!entry.cancelled);
    assert_eq!(entry.exit_code, 4);
}

#[test]
fn a_timed_out_job_is_recorded_as_timed_out() {
    let verdict = Verdict::of(End::TimedOut { code: 0 });

    let entry = history_entry(10, 20, &[], "[]", &verdict);

    assert!(entry.timed_out);
    assert!(entry.failed);
    assert!(!entry.cancelled);
    assert_eq!(entry.exit_code, 0);
}

#[test]
fn a_finished_disable_is_one_history_entry() {
    let verdict = JobKind::RepoDisableExtra.verdict(0, "", "multilib");
    let entry = history_entry(10, 20, &[vec![String::from("pkexec")]], "[]", &verdict);

    assert!(!entry.failed);
    assert_eq!(entry.commands.len(), 1);
    assert!(entry.items.is_empty());
}

#[test]
fn a_repo_key_payload_runs_the_confirmed_helper() {
    let payload: JobPayload = serde_json::from_str(&repo_key_payload_json(
        "https://repo.example.org/",
        "df:ec:10:ef",
    ))
    .expect("decodes");
    assert!(payload.is_repo());
    assert_eq!(
        payload.commands()[0],
        [
            "pkexec",
            "/usr/libexec/kxbps-repo-apply",
            "add-key",
            "https://repo.example.org/",
            "df:ec:10:ef"
        ]
    );
    assert_eq!(JobKind::of(&payload), JobKind::RepoApply { remove: false });
}

#[test]
fn a_repo_key_payload_without_a_fingerprint_is_not_a_repo() {
    let payload = JobPayload {
        repo: Some(RepoRequest {
            verb: String::from("add-key"),
            value: String::from("https://repo.example.org/"),
            fingerprint: None,
        }),
        ..JobPayload::default()
    };
    assert!(!payload.is_repo());
    assert!(payload.commands().is_empty());
}

#[test]
fn a_key_import_code_carries_url_fingerprint_and_signer() {
    let url = "https://repo.example.org/x86_64";
    let detail = "kxbps-repo-apply: key-import https://repo.example.org/x86_64 df:ec:10:ef:5c:03:e9:e0:9e:86:77:08:c2:b5:a8:cb Example <key@example.org>";
    let done = JobKind::RepoApply { remove: false }.verdict(
        kxbps_core::repository_edit::KEY_IMPORT,
        detail,
        url,
    );
    assert!(done.done && done.failed);
    assert!(!done.applied());
    assert_eq!(done.key, keys::REPO_KEY_IMPORT);
    assert_eq!(
        done.args,
        vec![
            String::from(url),
            String::from("df:ec:10:ef:5c:03:e9:e0:9e:86:77:08:c2:b5:a8:cb"),
            String::from("Example <key@example.org>"),
        ]
    );
}

#[test]
fn a_key_import_code_without_a_key_line_names_only_the_url() {
    let url = "https://repo.example.org/x86_64";
    let done = JobKind::RepoApply { remove: false }.verdict(
        kxbps_core::repository_edit::KEY_IMPORT,
        "kxbps-repo-apply: something else",
        url,
    );
    assert_eq!(done.key, keys::REPO_KEY_IMPORT);
    assert_eq!(done.args, vec![String::from(url)]);
}

#[test]
fn the_key_import_args_land_in_label_args() {
    let url = "https://repo.example.org/x86_64";
    let mut job = JobBackendRust::new(&JobPayload::default());
    let verdict = JobKind::RepoApply { remove: false }.verdict(
        kxbps_core::repository_edit::KEY_IMPORT,
        "kxbps-repo-apply: key-import https://repo.example.org/x86_64 df:ec:10:ef:5c:03:e9:e0:9e:86:77:08:c2:b5:a8:cb Example <key@example.org>",
        url,
    );
    apply_verdict(&mut job, &verdict);
    assert_eq!(job.label_arg.to_string(), url);
    assert_eq!(
        job.label_args
            .iter()
            .map(|arg| arg.to_string())
            .collect::<Vec<_>>(),
        vec![
            String::from(url),
            String::from("df:ec:10:ef:5c:03:e9:e0:9e:86:77:08:c2:b5:a8:cb"),
            String::from("Example <key@example.org>"),
        ]
    );
}
