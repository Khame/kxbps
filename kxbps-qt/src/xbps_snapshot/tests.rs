use super::*;
use crate::xbps_runner::repos_argv;

/// Shim reply: given stdout, clean exit.
fn ok_reply(stdout: &str) -> String {
    format!(
        r#"{{"exitCode":0,"stdout":{},"stderr":"","timedOut":false}}"#,
        serde_json::json!(stdout)
    )
}

/// Shim reply: the process did not start.
const START_FAILURE: &str =
    r#"{"exitCode":-1,"stdout":"","stderr":"No such file or directory","timedOut":false}"#;

/// A reply with chosen code, stdout, stderr,
/// the shape a failed repository makes.
fn reply_of(exit_code: i32, stdout: &str, stderr: &str, timed_out: bool) -> String {
    format!(
        r#"{{"exitCode":{exit_code},"stdout":{},"stderr":{},"timedOut":{timed_out}}}"#,
        serde_json::json!(stdout),
        serde_json::json!(stderr)
    )
}

/// Fresh check answer: one line per update.
const REMOTE_ONE_UPDATE: &str = "vim-9.2.2000_1 update x86_64 https://r/current 10 20\n";

/// Every request gets the same reply.
fn fixed(reply: String) -> impl Fn(&str, u32) -> String {
    move |_, _| reply.clone()
}

#[test]
fn a_fresh_check_reads_the_update_lines() {
    let remote =
        read_remote_updates(&fixed(ok_reply(REMOTE_ONE_UPDATE)), 2).expect("a clean answer lands");
    assert_eq!(remote.len(), 1);
    assert_eq!(remote[0].name, "vim");
    assert_eq!(remote[0].version, "9.2.2000_1");
}

/// The command lists dependencies it will install;
/// a row for one would update nothing.
#[test]
fn a_fresh_check_drops_the_new_dependencies_of_the_update() {
    let reply = ok_reply(
        "vim-9.2.2000_1 update x86_64 https://r/current 10 20\n\
         libquickjs-ng-0.18.0_1 install x86_64 https://r/current 1101084 502056\n",
    );
    let remote = read_remote_updates(&fixed(reply), 2).expect("a clean answer lands");
    assert_eq!(
        remote
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["vim"]
    );
}

#[test]
fn a_fresh_check_with_nothing_pending_is_an_empty_list() {
    let remote = read_remote_updates(&fixed(ok_reply("")), 2).expect("lands");
    assert!(remote.is_empty());
}

#[test]
fn a_fresh_check_logs_the_command_and_what_xbps_printed() {
    let logged = read_remote_updates_logged(&fixed(ok_reply(REMOTE_ONE_UPDATE)), 2);
    assert!(logged.result.is_ok());
    assert_eq!(
        logged.lines,
        [
            "$ xbps-install -M -un".to_string(),
            "vim-9.2.2000_1 update x86_64 https://r/current 10 20".to_string(),
        ]
    );
}

#[test]
fn a_failing_repository_keeps_its_error_line_in_the_log() {
    let reply = reply_of(
        0,
        "",
        "ERROR: failed to open repository: https://r/current: Input/output error\n",
        false,
    );
    let logged = read_remote_updates_logged(&fixed(reply), 1);
    assert!(logged.result.is_err());
    assert!(
        logged
            .lines
            .iter()
            .any(|line| line.contains("ERROR: failed to open repository")),
        "the error line xbps printed is what a bug report needs: {:?}",
        logged.lines
    );
}

#[test]
fn a_failing_repository_fails_the_check_even_with_exit_zero() {
    // Measured here: error printed, exit 0.
    let reply = reply_of(
        0,
        REMOTE_ONE_UPDATE,
        "ERROR: failed to open repository: https://r/current: Input/output error\n",
        false,
    );
    let error = read_remote_updates(&fixed(reply), 2).expect_err("a failed repo fails the read");
    match &error {
        SnapshotError::Repositories {
            failed,
            total,
            detail,
            ..
        } => {
            assert_eq!(
                (*failed, *total),
                (1, 2),
                "one of the two repositories failed"
            );
            assert_eq!(
                detail,
                "ERROR: failed to open repository: https://r/current: Input/output error"
            );
        }
        other => panic!("expected the repository error, got {other:?}"),
    }
    assert_eq!(error.key(), "checkRepositoriesFailed");
}

#[test]
fn every_repository_failing_to_open_is_unreachable() {
    let reply = reply_of(
        0,
        "",
        "ERROR: failed to open repository: https://a/current: Input/output error\n\
         ERROR: failed to open repository: https://b/current: Input/output error\n",
        false,
    );
    let error = read_remote_updates(&fixed(reply), 2).expect_err("both repos failed");
    match &error {
        SnapshotError::Unreachable {
            failed,
            total,
            detail,
            ..
        } => {
            assert_eq!((*failed, *total), (2, 2));
            assert_eq!(
                detail,
                "ERROR: failed to open repository: https://a/current: Input/output error"
            );
        }
        other => panic!("expected unreachable, got {other:?}"),
    }
    assert_eq!(error.key(), "checkOffline");
}

#[test]
fn one_open_failure_among_six_stays_a_repository_error() {
    let reply = reply_of(
        0,
        "",
        "ERROR: failed to open repository: https://a/current: Input/output error\n",
        false,
    );
    let error = read_remote_updates(&fixed(reply), 6).expect_err("one of six failed");
    match error {
        SnapshotError::Repositories { failed, total, .. } => {
            assert_eq!((failed, total), (1, 6));
        }
        other => panic!("expected the repository error, got {other:?}"),
    }
}

#[test]
fn duplicate_open_failure_lines_count_once() {
    let reply = reply_of(
        0,
        "",
        "ERROR: failed to open repository: https://a/current: Input/output error\n\
         ERROR: failed to open repository: https://a/current: Input/output error\n",
        false,
    );
    let error = read_remote_updates(&fixed(reply), 2).expect_err("one of two failed");
    match error {
        SnapshotError::Repositories { failed, total, .. } => {
            assert_eq!((failed, total), (1, 2));
        }
        other => panic!("expected the repository error, got {other:?}"),
    }
}

#[test]
fn an_open_failure_next_to_another_error_stays_a_repository_error() {
    let reply = reply_of(
        0,
        "",
        "ERROR: failed to open repository: https://a/current: Input/output error\n\
         ERROR: signature verification failed: https://b/current\n",
        false,
    );
    let error = read_remote_updates(&fixed(reply), 2).expect_err("both failed");
    match error {
        SnapshotError::Repositories { failed, total, .. } => {
            assert_eq!((failed, total), (2, 2));
        }
        other => panic!("expected the repository error, got {other:?}"),
    }
}

#[test]
fn signature_errors_on_every_repository_stay_a_repository_error() {
    let reply = reply_of(
        0,
        "",
        "ERROR: signature verification failed: https://a/current\n\
         ERROR: signature verification failed: https://b/current\n",
        false,
    );
    let error = read_remote_updates(&fixed(reply), 2).expect_err("both failed");
    assert!(matches!(error, SnapshotError::Repositories { .. }));
}

#[test]
fn a_localized_open_failure_is_still_unreachable() {
    let reply = reply_of(
        0,
        "",
        "ERROR: failed to open repository: https://a/current: Błąd wejścia/wyjścia\n",
        false,
    );
    let error = read_remote_updates(&fixed(reply), 1).expect_err("the only repo failed");
    assert!(matches!(error, SnapshotError::Unreachable { .. }));
}

#[test]
fn an_unknown_repository_count_still_reaches_unreachable() {
    let reply = reply_of(
        0,
        "",
        "ERROR: failed to open repository: https://a/current: Input/output error\n",
        false,
    );
    let error = read_remote_updates(&fixed(reply), 0).expect_err("the repo failed");
    match error {
        SnapshotError::Unreachable { failed, total, .. } => {
            assert_eq!((failed, total), (1, 1));
        }
        other => panic!("expected unreachable, got {other:?}"),
    }
}

#[test]
fn a_timed_out_check_is_reported_as_a_timeout() {
    let error = read_remote_updates(&fixed(reply_of(-1, "", "", true)), 2)
        .expect_err("a timeout fails the read");
    assert!(matches!(error, SnapshotError::Timeout { .. }));
}

#[test]
fn an_unparsable_line_fails_the_check_and_is_logged() {
    let error = read_remote_updates(&fixed(ok_reply("this is not a plan line\n")), 2)
        .expect_err("garbage fails the read");
    assert!(matches!(error, SnapshotError::Output { line: 1, .. }));
}

#[test]
fn silent_empty_output_is_reported_as_empty() {
    let error = read_remote_updates(&fixed(ok_reply("")), 0)
        .map(|updates| updates.len())
        .err();
    assert!(error.is_none(), "an empty list is a valid answer");
}

#[test]
fn a_fresh_check_uses_the_remote_argv_and_its_own_timeout() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new((String::new(), 0)));
    let recorder = seen.clone();
    let invoke = move |request: &str, timeout: u32| {
        *recorder.lock().expect("lock") = (request.to_owned(), timeout);
        ok_reply("").to_owned()
    };
    read_remote_updates(&invoke, 5).expect("lands");
    let (request, timeout) = &*seen.lock().expect("lock");
    assert_eq!(request, r#"["xbps-install","-M","-un"]"#);
    assert_eq!(*timeout, REMOTE_TIMEOUT_MS);
}

/// The key a fake's table matches on:
/// program dropped, leading flags kept.
fn command_key(argv: &[String]) -> String {
    let mut key: Vec<&str> = Vec::new();
    let mut property_next = false;
    for arg in argv.iter().skip(1) {
        if !arg.starts_with('-') {
            if property_next {
                key.push(arg);
            }
            break;
        }
        key.push(arg);
        property_next = arg == "-p";
    }
    key.join(" ")
}

/// A transport that answers by command key,
/// one fake covers a whole read.
fn transport_by_mode(modes: Vec<(&str, String)>) -> impl Fn(&str, u32) -> String {
    move |request, _| {
        let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
        let key = command_key(&argv);
        let flags = key
            .split(' ')
            .take_while(|part| part.starts_with('-'))
            .fold(String::new(), |mut flags, part| {
                if !flags.is_empty() {
                    flags.push(' ');
                }
                flags.push_str(part);
                flags
            });
        modes
            .iter()
            .find(|(flag, _)| *flag == key || *flag == flags)
            .map(|(_, reply)| reply.clone())
            .unwrap_or_else(|| panic!("unexpected command: {argv:?} (key {key:?})"))
    }
}

/// A healthy system's canned answers: two
/// packages, one update, nothing held.
fn healthy_modes() -> Vec<(&'static str, String)> {
    vec![
        (
            "-l",
            ok_reply("ii vim-9.2.1031_1 Editor\nii ark-25.08.0_1 Archives\n"),
        ),
        (
            "-un",
            ok_reply("vim-9.2.2000_1 update x86_64 https://r/current 10 20\n"),
        ),
        ("-m", ok_reply("vim-9.2.1031_1\n")),
        ("-H", ok_reply("")),
        ("-O", ok_reply("")),
        (
            "-p installed_size",
            ok_reply("vim-9.2.1031_1: 2125KB\nark-25.08.0_1: 5MB\n"),
        ),
        (
            "-R -p filename-size",
            ok_reply(
                "vim-9.2.2000_1: 1735KB (https://r/current)\n\
                 ark-25.08.0_1: 1600KB (https://r/current)\n",
            ),
        ),
        (
            "-R -p installed_size",
            ok_reply(
                "vim-9.2.2000_1: 1800KB (https://r/current)\n\
                 ark-25.08.0_1: 4500KB (https://r/current)\n",
            ),
        ),
    ]
}

#[test]
fn read_snapshot_assembles_and_sorts_the_five_answers() {
    let snapshot = read_snapshot(&|request, timeout| {
        let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
        // Every command shares transport and timeout.
        assert_eq!(timeout, READ_TIMEOUT_MS);
        assert!(
            argv.len() >= 2,
            "a program and at least one flag or property"
        );
        transport_by_mode(healthy_modes())(request, timeout)
    })
    .expect("a healthy system yields a snapshot");

    assert_eq!(
        snapshot
            .installed
            .iter()
            .map(|package| package.name.as_str())
            .collect::<Vec<_>>(),
        ["ark", "vim"],
        "records are sorted by name"
    );
    assert_eq!(snapshot.installed[1].description, "Editor");
    assert_eq!(snapshot.updates.len(), 1);
    assert_eq!(snapshot.updates[0].name, "vim");
    assert_eq!(snapshot.updates[0].version, "9.2.2000_1");
    assert_eq!(snapshot.explicit, vec!["vim".to_owned()]);
    assert!(snapshot.held.is_empty(), "nothing is held");
    assert!(snapshot.orphans.is_empty(), "nothing is orphaned");
    assert_eq!(snapshot.update_of("vim"), Some("9.2.2000_1"));
    assert_eq!(snapshot.update_of("ark"), None);
}

#[test]
fn read_snapshot_drops_the_new_dependencies_of_the_update() {
    let mut modes = healthy_modes();
    for (flag, reply) in &mut modes {
        if *flag == "-un" {
            *reply = ok_reply(
                "vim-9.2.2000_1 update x86_64 https://r/current 10 20\n\
                 libquickjs-ng-0.18.0_1 install x86_64 https://r/current 1101084 502056\n",
            );
        }
    }

    let snapshot = read_snapshot(&transport_by_mode(modes)).expect("a healthy system");

    assert_eq!(
        snapshot
            .updates
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["vim"],
        "the new dependency is the plan's business, not the update list's"
    );
}

#[test]
fn read_snapshot_round_trips_through_the_model_wire_format() {
    let snapshot = read_snapshot(&transport_by_mode(healthy_modes())).unwrap();
    let json = serde_json::to_string(&snapshot).expect("snapshot serialises");
    let back: Snapshot = serde_json::from_str(&json).expect("snapshot deserialises");
    assert_eq!(back, snapshot);
    assert!(json.contains("\"installed\":"), "camelCase wire keys");
    assert!(
        json.contains("\"installedSizes\":"),
        "the size takes travel in the same wire format"
    );
}

#[test]
fn each_size_take_fills_its_own_list() {
    let snapshot = read_snapshot(&transport_by_mode(healthy_modes())).expect("sizes land");
    assert_eq!(
        snapshot
            .installed_sizes
            .iter()
            .map(|entry| (entry.name.as_str(), entry.bytes))
            .collect::<Vec<_>>(),
        [("ark", 5_242_880), ("vim", 2_176_000)],
        "the installed take is sorted by name and keeps xbps' version"
    );
    assert_eq!(snapshot.installed_sizes[1].version, "9.2.1031_1");
    // A swapped take would show here:
    // the two takes carry different values.
    assert_eq!(
        snapshot
            .repo_installed_sizes
            .iter()
            .map(|entry| (entry.name.as_str(), entry.bytes))
            .collect::<Vec<_>>(),
        [("ark", 4_608_000), ("vim", 1_843_200)],
        "the unpacked repository take is its own list"
    );
    assert_eq!(
        snapshot
            .repo_download_sizes
            .iter()
            .map(|entry| (entry.name.as_str(), entry.bytes))
            .collect::<Vec<_>>(),
        [("ark", 1_638_400), ("vim", 1_776_640)],
        "the archive take is its own list"
    );
    assert_eq!(
        snapshot.installed_size_of("vim").expect("vim is installed"),
        snapshot.installed_sizes[1].bytes
    );
    assert_eq!(snapshot.installed_size_of("nope"), None);
}

#[test]
fn a_failing_size_take_keeps_the_package_lists() {
    // Sizes are decoration; the list matters.
    // a failed take keeps the snapshot alive.
    let modes: Vec<(&str, String)> = healthy_modes()
        .into_iter()
        .map(|(flag, reply)| {
            let failed = match flag {
                "-p installed_size" => Some(ok_reply("not a size line\n")),
                "-R -p filename-size" => Some(
                    r#"{"exitCode":2,"stdout":"","stderr":"index not synced","timedOut":false}"#
                        .to_owned(),
                ),
                "-R -p installed_size" => Some(START_FAILURE.to_owned()),
                _ => None,
            };
            (flag, failed.unwrap_or(reply))
        })
        .collect();

    let snapshot = read_snapshot(&transport_by_mode(modes)).expect("the list survives");
    assert_eq!(
        snapshot.installed.len(),
        2,
        "the packages the user has are still listed"
    );
    assert_eq!(snapshot.updates.len(), 1);
    assert!(
        snapshot.installed_sizes.is_empty(),
        "a rejected size line leaves this take empty, not invented"
    );
    assert!(
        snapshot.repo_installed_sizes.is_empty(),
        "a repository take that cannot start leaves its list empty"
    );
    assert!(
        snapshot.repo_download_sizes.is_empty(),
        "a repository take that exits non-zero leaves its list empty"
    );
}

#[test]
fn a_size_take_with_an_empty_answer_is_not_a_repository_failure() {
    // An unsynced index prints nothing, exits 0:
    // an empty list still counts.
    let modes: Vec<(&str, String)> = healthy_modes()
        .into_iter()
        .map(|(flag, reply)| {
            if flag.contains("-p ") {
                (flag, ok_reply(""))
            } else {
                (flag, reply)
            }
        })
        .collect();
    let snapshot = read_snapshot(&transport_by_mode(modes)).expect("the list survives");
    assert_eq!(snapshot.installed.len(), 2);
    assert!(snapshot.installed_sizes.is_empty());
    assert!(snapshot.repo_installed_sizes.is_empty());
    assert!(snapshot.repo_download_sizes.is_empty());
    assert_eq!(snapshot.installed_size_of("vim"), None);
}

#[test]
fn read_snapshot_sorts_and_deduplicates_the_list_modes() {
    let modes = vec![
        ("-l", ok_reply("ii vim-9.2.1031_1 Editor\n")),
        ("-un", ok_reply("")),
        (
            "-m",
            ok_reply("vim-9.2.1031_1\nark-25.08.0_1\nvim-9.2.1031_1\n"),
        ),
        ("-H", ok_reply("linux-6.18.63_1\nlinux-6.18.63_1\n")),
        ("-O", ok_reply("x-1_1\na-2_1\n")),
        ("-p installed_size", ok_reply("vim-9.2.1031_1: 2125KB\n")),
        ("-R -p filename-size", ok_reply("")),
        ("-R -p installed_size", ok_reply("")),
    ];
    let snapshot = read_snapshot(&transport_by_mode(modes)).unwrap();
    assert_eq!(snapshot.explicit, vec!["ark", "vim"]);
    assert_eq!(snapshot.held, vec!["linux"]);
    assert_eq!(snapshot.orphans, vec!["a", "x"]);
}

#[test]
fn a_start_failure_reports_the_program_and_reason() {
    let modes = vec![("-l", START_FAILURE.to_owned())];
    let error = read_snapshot(&transport_by_mode(modes)).expect_err("xbps is missing");
    assert_eq!(error.key(), "errorXbpsStart");
    assert_eq!(
        error.args(),
        vec!["xbps-query", "No such file or directory"]
    );
}

#[test]
fn a_timeout_and_a_non_zero_exit_report_distinct_keys() {
    let modes = vec![(
        "-l",
        r#"{"exitCode":-1,"stdout":"","stderr":"","timedOut":true}"#.to_owned(),
    )];
    let error = read_snapshot(&transport_by_mode(modes)).expect_err("slow xbps");
    assert_eq!(error.key(), "errorXbpsTimeout");
    assert_eq!(error.args(), vec!["xbps-query", "30"]);

    let modes = vec![(
        "-l",
        r#"{"exitCode":2,"stdout":"","stderr":"broken pkgdb","timedOut":false}"#.to_owned(),
    )];
    let error = read_snapshot(&transport_by_mode(modes)).expect_err("xbps failed");
    assert_eq!(error.key(), "errorXbpsExit");
    assert_eq!(error.args(), vec!["xbps-query", "2", "broken pkgdb"]);
}

#[test]
fn unparsable_output_reports_the_offending_line() {
    let modes = vec![("-l", ok_reply("ii vim-9.2.1031_1 Editor\nbroken line\n"))];
    let error = read_snapshot(&transport_by_mode(modes)).expect_err("bad output");
    assert_eq!(error.key(), "errorXbpsOutput");
    assert_eq!(error.args(), vec!["xbps-query", "2", "broken line"]);
}

#[test]
fn an_empty_installed_listing_is_its_own_error() {
    let modes = vec![("-l", ok_reply(""))];
    let error = read_snapshot(&transport_by_mode(modes)).expect_err("no packages at all");
    assert_eq!(error.key(), "errorXbpsEmpty");
    assert_eq!(error.args(), vec!["xbps-query"]);
}

#[test]
fn an_undecodable_reply_is_an_internal_error() {
    let modes = vec![("-l", "not json".to_owned())];
    let error = read_snapshot(&transport_by_mode(modes)).expect_err("broken shim");
    assert_eq!(error.key(), "errorXbpsReply");
    assert_eq!(
        error.args().len(),
        1,
        "the technical reason is the only arg"
    );
}

#[test]
fn a_failure_in_a_later_command_still_fails_the_whole_snapshot() {
    // `-l` works, `-un` cannot start.
    // The snapshot is all or nothing.
    let modes = vec![
        ("-l", ok_reply("ii vim-9.2.1031_1 Editor\n")),
        ("-un", START_FAILURE.to_owned()),
    ];
    let error = read_snapshot(&transport_by_mode(modes)).expect_err("updates failed");
    assert_eq!(error.key(), "errorXbpsStart");
    assert_eq!(error.args()[0], "xbps-install");
}

#[test]
fn every_key_is_a_translation_key() {
    // QML maps these names to sentences;
    // a rename here shows the raw key.
    let keys = [
        SnapshotError::Start {
            program: String::new(),
            reason: String::new(),
        }
        .key(),
        SnapshotError::Timeout {
            program: String::new(),
        }
        .key(),
        SnapshotError::Exit {
            program: String::new(),
            code: 0,
            stderr: String::new(),
        }
        .key(),
        SnapshotError::Output {
            program: String::new(),
            line: 0,
            text: String::new(),
        }
        .key(),
        SnapshotError::Empty {
            program: String::new(),
        }
        .key(),
        SnapshotError::Reply {
            reason: String::new(),
        }
        .key(),
    ];
    for key in keys {
        assert!(key.starts_with("errorXbps"), "{key} is not an error key");
    }
}

#[test]
fn a_shared_transport_forwards_every_call() {
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = calls.clone();
    let shared: SharedInvoke = std::sync::Arc::new(move |request: &str, _: u32| {
        seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        format!("echo:{request}")
    });
    let worker = shared.clone();
    let handle = std::thread::spawn(move || worker("[1]", 2));
    assert_eq!(handle.join().expect("worker ran"), "echo:[1]");
    assert_eq!(shared("[]", 1), "echo:[]");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn read_search_returns_the_hits_of_the_pattern() {
    let hits = read_search(
        &transport_by_mode(vec![(
            "-Rs",
            ok_reply("[*] vim-9.2.1031_1 Editor\n[-] bash-5.3_2 Bourne Again Shell\n"),
        )]),
        SearchSource::Repository,
        "vim",
    )
    .expect("a search answer lands");
    assert_eq!(hits.len(), 2);
    assert!(hits[0].installed, "the installed tag wins");
    assert_eq!(hits[0].name, "vim");
    assert_eq!(hits[0].version, "9.2.1031_1");
    assert_eq!(hits[1].name, "bash");
    assert!(!hits[1].installed);
}

#[test]
fn read_search_asks_the_installed_database_when_the_source_says_so() {
    let hits = read_search(
        &transport_by_mode(vec![(
            "-s",
            ok_reply("[*] bash-5.3_2 Bourne Again Shell\n"),
        )]),
        SearchSource::Installed,
        "bash",
    )
    .expect("an installed search answer lands");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].installed);
}

#[test]
fn the_fresh_repository_source_asks_for_the_indexes_in_memory() {
    let hits = read_search(
        &transport_by_mode(vec![(
            "-M -Rs",
            ok_reply("[*] kxbps-0.11.0_2 Native KDE Plasma front end\n"),
        )]),
        SearchSource::RepositoryRemote,
        "kxbps",
    )
    .expect("a fresh listing lands");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "kxbps");
}

#[test]
fn read_search_accepts_an_empty_answer() {
    let hits = read_search(
        &transport_by_mode(vec![("-Rs", ok_reply(""))]),
        SearchSource::Repository,
        "vim",
    )
    .expect("no hits");
    assert!(hits.is_empty(), "an unknown pattern has no hits");
}

#[test]
fn read_raw_answers_verbatim_and_names_the_command() {
    let repos = "1 https://repo.voidlinux.org/current (RSA signed)\n\
                 0 https://repo.voidlinux.org/multilib (RSA signed)\n";
    let output = read_raw(
        &transport_by_mode(vec![("-L", ok_reply(repos))]),
        &repos_argv(),
    )
    .expect("a repository list lands");
    assert_eq!(
        output.text, repos,
        "the block shows exactly what xbps printed"
    );
    assert_eq!(output.command, "xbps-query -L");

    let depends = "glibc>=2.41_1\nzlib>=1.3\n";
    let output = read_raw(
        &transport_by_mode(vec![("-x", ok_reply(depends))]),
        &depends_argv("vim"),
    )
    .expect("a dependency list lands");
    assert_eq!(output.text, depends);
    assert_eq!(output.command, "xbps-query -x vim");
}

#[test]
fn a_failed_raw_take_is_a_key_not_text() {
    let modes = vec![(
        "-p",
        r#"{"exitCode":2,"stdout":"","stderr":"missing","timedOut":false}"#.to_owned(),
    )];
    let error =
        read_raw(&transport_by_mode(modes), &property_argv("state", "vim")).expect_err("no answer");
    assert_eq!(error.key(), "errorXbpsExit");
    assert_eq!(error.args(), ["xbps-query", "2", "missing"]);
}

#[test]
fn a_failed_search_names_the_program_and_the_key() {
    let modes = vec![(
        "-Rs",
        r#"{"exitCode":2,"stdout":"","stderr":"broken index","timedOut":false}"#.to_owned(),
    )];
    let error = read_search(&transport_by_mode(modes), SearchSource::Repository, "vim")
        .expect_err("a broken index fails the search");
    assert_eq!(error.key(), "errorXbpsExit");
    assert_eq!(error.args(), vec!["xbps-query", "2", "broken index"]);
}

#[test]
fn read_package_reads_the_facts_of_one_installed_package() {
    let invoke = transport_by_mode(vec![
        (
            "-p",
            ok_reply(
                "vim-9.2.1031_1\nVim editor (vi clone)\nhttps://www.vim.org\nVim\n2125KB\nhttps://repo-de.voidlinux.org/current\ninstalled\n1700KB\nVoid Team <team@example.org>\nx86_64\n2026-01-02 03:04 UTC\n",
            ),
        ),
        (
            "-R -p",
            ok_reply(
                "vim-9.2.1031_1\nVim editor (vi clone)\nhttps://www.vim.org\nVim\n4851KB\n1735KB\nhttps://repo-de.voidlinux.org/current\nVoid Team <team@example.org>\nx86_64\n",
            ),
        ),
        ("-x", ok_reply("glibc>=2.41_1\n")),
        ("-X", ok_reply("base-system-0.114_2\n")),
    ]);
    // Podglądamy wysyłane polecenia.
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let spy: std::sync::Arc<Invoke> = std::sync::Arc::new(move |request: &str, timeout: u32| {
        let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
        log.lock().expect("spy lock").push(argv);
        invoke(request, timeout)
    });
    {
        let facts = read_package(&*spy, "vim", "vim-9.2.1031_1").expect("the facts land");
        assert!(facts.installed);
        assert_eq!(facts.short_desc, "Vim editor (vi clone)");
        assert_eq!(facts.pkgver, "vim-9.2.1031_1");
        assert_eq!(facts.homepage, "https://www.vim.org");
        assert_eq!(facts.license, "Vim");
        assert_eq!(facts.installed_size, "2125KB");
        assert_eq!(facts.repository, "https://repo-de.voidlinux.org/current");
        assert_eq!(facts.state, "installed");
        assert_eq!(facts.filename_size, "1700KB");
        assert_eq!(facts.maintainer, "Void Team <team@example.org>");
        assert_eq!(facts.architecture, "x86_64");
        assert_eq!(facts.install_date, "2026-01-02 03:04 UTC");
        assert_eq!(facts.depends, vec!["glibc>=2.41_1".to_owned()]);
        assert_eq!(facts.required_by, vec!["base-system".to_owned()]);
        assert_eq!(facts.version(), "9.2.1031_1");
    }
    assert_eq!(
        *seen.lock().expect("spy lock"),
        vec![
            vec![
                "xbps-query",
                "-p",
                "pkgver,short_desc,homepage,license,installed_size,repository,state,filename-size,maintainer,architecture,install-date",
                "vim-9.2.1031_1",
            ],
            vec![
                "xbps-query",
                "-R",
                "-p",
                "pkgver,short_desc,homepage,license,installed_size,filename-size,repository,maintainer,architecture",
                "vim-9.2.1031_1",
            ],
            vec!["xbps-query", "-x", "vim"],
            vec!["xbps-query", "-X", "vim"],
        ],
        "the four takes are sent as separate argv elements"
    );
}

#[test]
fn read_package_answers_a_package_that_is_not_installed_from_the_repository_take() {
    // For an uninstalled package xbps exits 2,
    // an answer the repository take completes.
    let invoke = transport_by_mode(vec![
        (
            "-p",
            r#"{"exitCode":2,"stdout":"","stderr":"Package 'zramen-1.0.1_1' not installed.","timedOut":false}"#
                .to_owned(),
        ),
        (
            "-R -p",
            ok_reply(
                "zramen-1.0.1_1\nManage zram swap space\nhttps://github.com/atweiden/zramen\nUnlicense\n2307B\n5505B\nhttps://repo-de.voidlinux.org/current\nVoid Team <team@example.org>\nx86_64\n",
            ),
        ),
        (
            "-x",
            r#"{"exitCode":2,"stdout":"","stderr":"Package 'zramen' not found.","timedOut":false}"#
                .to_owned(),
        ),
        (
            "-X",
            r#"{"exitCode":2,"stdout":"","stderr":"Package 'zramen' not found.","timedOut":false}"#
                .to_owned(),
        ),
    ]);
    let facts = read_package(&invoke, "zramen", "zramen-1.0.1_1").expect("the repository answers");
    assert!(!facts.installed);
    assert_eq!(facts.pkgver, "zramen-1.0.1_1");
    assert_eq!(facts.short_desc, "Manage zram swap space");
    assert_eq!(facts.license, "Unlicense");
    assert_eq!(facts.filename_size, "5505B");
    assert_eq!(facts.state, "not installed");
    assert_eq!(
        facts.installed_size, "2307B",
        "the repository says what the package will take on disk"
    );
    assert!(
        facts.depends.is_empty(),
        "xbps cannot list dependencies of a package that is not installed"
    );
    assert!(facts.required_by.is_empty());
    assert_eq!(
        facts.maintainer, "Void Team <team@example.org>",
        "the repository take carries the maintainer"
    );
    assert_eq!(facts.architecture, "x86_64");
    assert_eq!(
        facts.install_date, "",
        "xbps omits the install date of a package it does not hold"
    );
}

#[test]
fn read_package_keeps_the_installed_record_when_the_repository_is_newer() {
    // The installed record is the user's package;
    // the repository take adds the download size.
    let invoke = transport_by_mode(vec![
        (
            "-p",
            ok_reply(
                "vim-9.2.1031_1\nVim editor (vi clone)\nhttps://www.vim.org\nVim\n2125KB\nhttps://repo-de.voidlinux.org/current\ninstalled\n1900KB\nVoid Team <team@example.org>\nx86_64\n2026-01-02 03:04 UTC\n",
            ),
        ),
        (
            "-R -p",
            ok_reply(
                "vim-9.2.2000_1\nVim editor (vi clone)\nhttps://www.vim.org\nVim\n5000KB\n1800KB\nhttps://repo-de.voidlinux.org/current\nVoid Team <team@example.org>\nx86_64\n",
            ),
        ),
        ("-x", ok_reply("glibc>=2.41_1\n")),
        ("-X", ok_reply("")),
    ]);
    let facts = read_package(&invoke, "vim", "vim-9.2.1031_1").expect("both takes answer");
    assert!(facts.installed);
    assert_eq!(
        facts.pkgver, "vim-9.2.1031_1",
        "the installed record wins over a newer repository version"
    );
    assert_eq!(facts.version(), "9.2.1031_1");
    assert_eq!(
        facts.filename_size, "1900KB",
        "the installed record's download size wins, like every other field"
    );
    assert_eq!(
        facts.installed_size, "2125KB",
        "the installed record's size wins over the repository's"
    );
}

#[test]
fn the_download_size_survives_a_missing_repository_record() {
    // The installed record knows its download size;
    // an index that lacks it; show both.
    let invoke = transport_by_mode(vec![
        (
            "-p",
            ok_reply(
                "asusctl-1_1\nDaemon\nhttps://example.org\nMPL-2.0\n44MB\n/srv/xbps/binpkgs\ninstalled\n14MB\nVoid Team <team@example.org>\nx86_64\n2026-01-02 03:04 UTC\n",
            ),
        ),
        (
            "-R -p",
            r#"{"exitCode":2,"stdout":"","stderr":"Package 'asusctl-1_1' not found","timedOut":false}"#
                .to_owned(),
        ),
        ("-x", ok_reply("glibc>=2.41_1\n")),
        ("-X", ok_reply("")),
    ]);
    let facts =
        read_package(&invoke, "asusctl", "asusctl-1_1").expect("the installed record answers");
    assert!(facts.installed);
    assert_eq!(
        facts.filename_size, "14MB",
        "the download size comes from the installed record"
    );
    assert_eq!(facts.installed_size, "44MB");
}

#[test]
fn read_package_of_a_missing_package_asks_for_no_dependency_lists() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let invoke = transport_by_mode(vec![
        (
            "-p",
            r#"{"exitCode":2,"stdout":"","stderr":"Package 'nope-1_1' not installed.","timedOut":false}"#
                .to_owned(),
        ),
        (
            "-R -p",
            ok_reply(
                "nope-1_1\nNot here\nhttps://example.org\nMIT\n4321B\n1234B\nhttps://repo-de.voidlinux.org/current\nVoid Team <team@example.org>\nx86_64\n",
            ),
        ),
        // `-x`/`-X` are absent: a call panics.
    ]);
    let spy: std::sync::Arc<Invoke> = std::sync::Arc::new(move |request: &str, timeout: u32| {
        let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
        log.lock().expect("spy lock").push(argv);
        invoke(request, timeout)
    });
    let facts = read_package(&*spy, "nope", "nope-1_1").expect("the repository answers");
    assert!(!facts.installed);
    assert_eq!(facts.state, "not installed");
    assert_eq!(facts.installed_size, "4321B");
    assert!(facts.depends.is_empty());
    assert!(facts.required_by.is_empty());
    assert_eq!(
        seen.lock().expect("spy lock").len(),
        2,
        "only the two property takes ran; no -x/-X for a package that is not installed"
    );
}

#[test]
fn read_package_fails_when_neither_take_knows_the_package() {
    let not_found =
        r#"{"exitCode":2,"stdout":"","stderr":"Package 'nope-1_1' not found.","timedOut":false}"#;
    let invoke = transport_by_mode(vec![
        ("-p", not_found.to_owned()),
        ("-R -p", not_found.to_owned()),
        ("-x", not_found.to_owned()),
        ("-X", not_found.to_owned()),
    ]);
    let error = read_package(&invoke, "nope", "nope-1_1").expect_err("nobody knows it");
    assert_eq!(error.key(), "errorXbpsExit");
    assert_eq!(
        error.args(),
        vec!["xbps-query", "2", "Package 'nope-1_1' not found."]
    );
}

#[test]
fn read_package_fails_loudly_on_a_short_property_answer() {
    let invoke = transport_by_mode(vec![
        ("-p", ok_reply("vim-9.2.1031_1\nVim editor (vi clone)\n")),
        ("-R -p", ok_reply("")),
        ("-x", ok_reply("")),
        ("-X", ok_reply("")),
    ]);
    let error = read_package(&invoke, "vim", "vim-9.2.1031_1").expect_err("short answer");
    assert_eq!(error.key(), "errorXbpsOutput");
}
