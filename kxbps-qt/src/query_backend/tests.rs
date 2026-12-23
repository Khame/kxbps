use super::*;
use kxbps_core::{Inst, InstalledMap};

use crate::test_support::text_of;

fn flag_of(map: &QMap<QMapPair_QString_QVariant>, key: &str) -> bool {
    map.get(&QString::from(key))
        .and_then(|value| value.value::<bool>())
        .unwrap_or(false)
}

fn reply(exit_code: i32, stdout: &str, stderr: &str) -> String {
    serde_json::json!({
        "exitCode": exit_code,
        "stdout": stdout,
        "stderr": stderr,
        "timedOut": false
    })
    .to_string()
}

/// A transport keyed by the argv flags.
fn fake(calls: Vec<(&'static str, String)>) -> SharedInvoke {
    Arc::new(move |request: &str, _| {
        let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
        let mut key: Vec<&str> = Vec::new();
        for arg in argv.iter().skip(1) {
            if !arg.starts_with('-') {
                break;
            }
            key.push(arg);
        }
        let key = key.join(" ");
        calls
            .iter()
            .find(|(flag, _)| *flag == key)
            .map(|(_, reply)| reply.clone())
            .unwrap_or_else(|| panic!("unexpected command: {argv:?}"))
    })
}

fn with_invoke(invoke: SharedInvoke) -> QueryBackendRust {
    QueryBackendRust {
        invoke,
        ..QueryBackendRust::default()
    }
}

/// A finished raw answer from a worker.
fn raw_answer(command: &str, text: &str) -> RawOutput {
    RawOutput {
        command: command.to_owned(),
        text: text.to_owned(),
    }
}

fn facts(pkgver: &str, installed: bool) -> PackageFacts {
    PackageFacts {
        installed,
        pkgver: pkgver.to_owned(),
        short_desc: format!("{pkgver} description"),
        homepage: "https://example.org".to_owned(),
        license: "MIT".to_owned(),
        installed_size: if installed {
            "2125KB".to_owned()
        } else {
            String::new()
        },
        repository: "https://repo.example/current".to_owned(),
        state: if installed {
            "installed"
        } else {
            "not installed"
        }
        .to_owned(),
        filename_size: "1735KB".to_owned(),
        depends: vec!["glibc>=2.41_1".to_owned()],
        required_by: vec!["base-system-0.114_2".to_owned()],
        maintainer: "Void Team <team@example.org>".to_owned(),
        architecture: "x86_64".to_owned(),
        install_date: if installed {
            "2026-01-02 03:04 UTC".to_owned()
        } else {
            String::new()
        },
    }
}

fn lines_of(list: &QStringList) -> Vec<String> {
    list.iter().map(QString::to_string).collect()
}

#[test]
fn an_installed_pkgver_reads_the_installed_database_and_any_other_the_index() {
    let mut backend = QueryBackendRust::default();
    backend.apply_snapshot(
        one_installed("neovim", "0.12.6_1", true, false),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    assert!(
        !backend.files_come_from_repository("neovim-0.12.6_1"),
        "the installed database has this exact version's file list"
    );
    assert!(
        backend.files_come_from_repository("neovim-0.12.7_1"),
        "a newer repository version is not installed, whatever the name says"
    );
    assert!(
        backend.files_come_from_repository("gimp-3.2.8_2"),
        "a package that is not installed at all has no list in the database"
    );
    assert!(
        backend.files_come_from_repository("not-a-pkgver"),
        "a name xbps cannot split is asked of the index, where a miss is reported"
    );
}

#[test]
fn a_files_answer_publishes_one_line_per_path() {
    let mut backend = QueryBackendRust::default();
    backend.begin_files("neovim-0.12.6_1");
    backend.finish_files(
        "neovim-0.12.6_1",
        Ok(raw_answer(
            "xbps-query -f neovim",
            "/usr/bin/nvim\n/usr/share/applications/nvim.desktop\n",
        )),
    );
    assert_eq!(
        lines_of(&backend.files),
        ["/usr/bin/nvim", "/usr/share/applications/nvim.desktop"]
    );
    assert!(!backend.files_loading);
    assert_eq!(backend.files_error.to_string(), "");
}

#[test]
fn a_stale_files_answer_never_overwrites_a_newer_package() {
    let mut backend = QueryBackendRust::default();
    // The dialog left neovim for vim mid-read.
    backend.begin_files("neovim-0.12.6_1");
    backend.begin_files("vim-9.2.1031_1");
    backend.finish_files(
        "neovim-0.12.6_1",
        Ok(raw_answer("xbps-query -f neovim", "/usr/bin/nvim\n")),
    );
    assert!(
        lines_of(&backend.files).is_empty(),
        "a list for a package nobody is asking about is dropped"
    );
    assert!(backend.files_loading, "the newer read is still in flight");
    assert_eq!(backend.files_pkgver.to_string(), "vim-9.2.1031_1");
}

#[test]
fn a_failed_files_read_names_the_key_and_keeps_the_list_empty() {
    let mut backend = QueryBackendRust::default();
    backend.begin_files("vim-9.2.1031_1");
    backend.finish_files(
        "vim-9.2.1031_1",
        Err(SnapshotError::Exit {
            program: "xbps-query".into(),
            code: 2,
            stderr: "package not installed".into(),
        }),
    );
    assert!(lines_of(&backend.files).is_empty());
    assert!(!backend.files_loading);
    assert_eq!(backend.files_error.to_string(), "errorXbpsExit");
    assert_eq!(
        lines_of(&backend.files_error_args),
        ["xbps-query", "2", "package not installed"]
    );
}

#[test]
fn an_empty_pkgver_clears_the_files_and_the_error() {
    let mut backend = QueryBackendRust::default();
    backend.begin_files("neovim-0.12.6_1");
    backend.finish_files(
        "neovim-0.12.6_1",
        Ok(raw_answer("xbps-query -f neovim", "/usr/bin/nvim\n")),
    );
    assert_eq!(lines_of(&backend.files), ["/usr/bin/nvim"]);

    backend.clear_files();
    assert!(lines_of(&backend.files).is_empty(), "no package, no list");
    assert_eq!(backend.files_pkgver.to_string(), "");
    assert!(!backend.files_loading);
    assert_eq!(backend.files_error.to_string(), "");
}

#[test]
fn a_new_installed_set_drops_the_facts_of_a_package_it_changed() {
    let mut backend = QueryBackendRust::default();
    // Read before installation: no size, not installed.
    backend.begin_facts("zramen-1.0.1_1");
    backend.finish_facts(
        "zramen-1.0.1_1".to_owned(),
        Ok(facts("zramen-1.0.1_1", false)),
    );
    assert_eq!(
        backend
            .facts_of("zramen-1.0.1_1")
            .map(|facts| facts.installed),
        Some(false)
    );

    let mut installed = InstalledMap::new();
    installed.insert(
        "zramen".to_owned(),
        Inst {
            version: "1.0.1_1".to_owned(),
            state: kxbps_core::InstallState::Installed,
            explicit: true,
            held: false,
            at: 0,
        },
    );
    backend.apply_snapshot(installed, Vec::new(), Vec::new(), Vec::new());

    assert!(
        backend.facts_of("zramen-1.0.1_1").is_none(),
        "a read from before the transaction must not answer for after it"
    );
    assert_eq!(
        backend.facts_pkgver.to_string(),
        "",
        "the pane re-reads, it does not echo a stale pkgver"
    );
}

/// One installed record, for the facts-cache tests.
fn one_installed(name: &str, version: &str, explicit: bool, held: bool) -> InstalledMap {
    let mut installed = InstalledMap::new();
    installed.insert(
        name.to_owned(),
        Inst {
            version: version.to_owned(),
            state: kxbps_core::InstallState::Installed,
            explicit,
            held,
            at: 0,
        },
    );
    installed
}

/// A backend holding one cached package.
fn backend_with_facts(pkgver: &str, installed: &InstalledMap) -> QueryBackendRust {
    let mut backend = QueryBackendRust::default();
    backend.apply_snapshot(installed.clone(), Vec::new(), Vec::new(), Vec::new());
    backend.begin_facts(pkgver);
    backend.finish_facts(pkgver.to_owned(), Ok(facts(pkgver, true)));
    backend
}

#[test]
fn a_state_push_that_keeps_the_installed_set_keeps_the_facts() {
    // A queue toggle pushes the same set;
    // dropping the cache would force needless re-reads.
    let installed = one_installed("zramen", "1.0.1_1", true, false);
    let mut backend = backend_with_facts("zramen-1.0.1_1", &installed);
    backend.apply_snapshot(installed.clone(), Vec::new(), Vec::new(), Vec::new());

    assert!(
        backend.facts_of("zramen-1.0.1_1").is_some(),
        "the installed record did not move, so the facts still describe it"
    );

    // Same push again, plus one queue item.
    let queue = vec![QueueItem {
        name: "vim".into(),
        action: QueueAction::Install,
        source: None,
    }];
    backend.apply_snapshot(installed, queue, Vec::new(), Vec::new());
    assert!(
        backend.facts_of("zramen-1.0.1_1").is_some(),
        "a queue change alone does not invalidate the facts"
    );
}

#[test]
fn a_changed_installed_record_drops_the_facts() {
    // Every fact-source field counts as a change:
    // version, held and explicit flags.
    for (version, explicit, held) in [
        ("1.0.2_1", true, false),
        ("1.0.1_1", false, false),
        ("1.0.1_1", true, true),
    ] {
        let mut backend = backend_with_facts(
            "zramen-1.0.1_1",
            &one_installed("zramen", "1.0.1_1", true, false),
        );
        backend.apply_snapshot(
            one_installed("zramen", version, explicit, held),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        assert!(
            backend.facts_of("zramen-1.0.1_1").is_none(),
            "version {version}, explicit {explicit}, held {held} changes the facts"
        );
    }
}

#[test]
fn a_reset_that_empties_the_installed_set_drops_the_facts() {
    let mut backend = backend_with_facts(
        "zramen-1.0.1_1",
        &one_installed("zramen", "1.0.1_1", true, false),
    );
    backend.apply_snapshot(InstalledMap::new(), Vec::new(), Vec::new(), Vec::new());
    assert!(
        backend.facts_of("zramen-1.0.1_1").is_none(),
        "nothing is installed any more"
    );
    assert_eq!(backend.facts_pkgver.to_string(), "");
}

#[test]
fn a_facts_read_for_an_older_pkgver_is_dropped() {
    let mut backend = QueryBackendRust::default();
    backend.begin_facts("vim-9.2.1031_1");
    backend.begin_facts("ark-25.08.0_1");
    backend.finish_facts(
        "vim-9.2.1031_1".to_owned(),
        Ok(facts("vim-9.2.1031_1", true)),
    );
    assert!(
        backend.facts_of("vim-9.2.1031_1").is_none(),
        "a newer selection owns the pane"
    );
    assert_eq!(backend.facts_pkgver.to_string(), "ark-25.08.0_1");
}

#[test]
fn a_failed_facts_read_reports_the_key_and_leaves_the_fields_empty() {
    let mut backend = QueryBackendRust::default();
    backend.begin_facts("zramen-1.0.1_1");
    backend.finish_facts(
        "zramen-1.0.1_1".to_owned(),
        Err(SnapshotError::Exit {
            program: "xbps-query".into(),
            code: 2,
            stderr: "not found".into(),
        }),
    );
    assert!(backend.facts_of("zramen-1.0.1_1").is_none());
    assert_eq!(backend.facts_error.to_string(), "errorXbpsExit");
    assert_eq!(backend.facts_pkgver.to_string(), "zramen-1.0.1_1");
    assert_eq!(
        backend
            .facts_error_args
            .iter()
            .map(QString::to_string)
            .collect::<Vec<_>>(),
        ["xbps-query", "2", "not found"]
    );
}

#[test]
fn the_facts_map_of_an_installed_package_holds_every_read_field() {
    let backend = QueryBackendRust::default();
    let map = backend.facts_map("vim", &facts("vim-9.2.1031_1", true));
    assert_eq!(text_of(&map, "name"), "vim");
    assert_eq!(text_of(&map, "version"), "9.2.1031_1");
    assert_eq!(text_of(&map, "installedVersion"), "9.2.1031_1");
    assert_eq!(text_of(&map, "short"), "vim-9.2.1031_1 description");
    assert_eq!(text_of(&map, "homepage"), "https://example.org");
    assert_eq!(text_of(&map, "license"), "MIT");
    assert_eq!(text_of(&map, "repo"), "https://repo.example/current");
    assert_eq!(text_of(&map, "size"), "2125KB");
    assert_eq!(text_of(&map, "download"), "1735KB");
    assert_eq!(text_of(&map, "depends"), "glibc>=2.41_1");
    assert_eq!(text_of(&map, "requiredBy"), "base-system-0.114_2");
    assert_eq!(text_of(&map, "maintainer"), "Void Team <team@example.org>");
    assert_eq!(text_of(&map, "architecture"), "x86_64");
    assert_eq!(text_of(&map, "installDate"), "2026-01-02 03:04 UTC");
    assert_eq!(text_of(&map, "queuedAction"), "");
    assert!(flag_of(&map, "installed"));
    assert!(!flag_of(&map, "isUpdate"));
}

#[test]
fn the_facts_map_of_a_package_that_is_not_installed_leaves_the_unknown_fields_empty() {
    let backend = QueryBackendRust::default();
    let map = backend.facts_map("zramen", &facts("zramen-1.0.1_1", false));
    assert!(!flag_of(&map, "installed"));
    assert_eq!(text_of(&map, "version"), "1.0.1_1");
    assert_eq!(text_of(&map, "installedVersion"), "");
    assert_eq!(text_of(&map, "size"), "");
    assert_eq!(text_of(&map, "download"), "1735KB");
    assert_eq!(
        text_of(&map, "installDate"),
        "",
        "a package the system does not hold has no install date"
    );
    assert!(!flag_of(&map, "held"));
    assert!(!flag_of(&map, "explicit"));
}

#[test]
fn a_facts_map_answers_held_update_and_queue_from_the_snapshot() {
    let mut installed = InstalledMap::new();
    installed.insert(
        "vim".to_owned(),
        Inst {
            version: "9.2.1031_1".to_owned(),
            state: kxbps_core::InstallState::Installed,
            explicit: true,
            held: true,
            at: 7,
        },
    );
    let updates: Vec<UpdateEntry> = serde_json::from_str(
        r#"[{"name":"vim","version":"9.9","pkgver":"vim-9.9_1","action":"update",
             "arch":"x86_64","repository":"https://r/current",
             "installedSize":1,"downloadSize":1}]"#,
    )
    .unwrap();
    let mut backend = QueryBackendRust::default();
    backend.apply_snapshot(
        installed,
        vec![QueueItem {
            name: "vim".into(),
            action: QueueAction::Remove,
            source: None,
        }],
        updates,
        Vec::new(),
    );
    let map = backend.facts_map("vim", &facts("vim-9.2.1031_1", true));
    assert!(flag_of(&map, "held"));
    assert!(flag_of(&map, "explicit"));
    assert!(flag_of(&map, "isUpdate"));
    assert_eq!(text_of(&map, "queuedAction"), "remove");
}

#[test]
fn a_second_selection_reuses_the_cached_facts() {
    let calls = Arc::new(AtomicU64::new(0));
    let counted = calls.clone();
    let invoke: SharedInvoke = Arc::new(move |_request: &str, _| {
        counted.fetch_add(1, Ordering::SeqCst);
        serde_json::json!({"exitCode": 0, "stdout": "", "stderr": "", "timedOut": false})
            .to_string()
    });
    let mut backend = QueryBackendRust {
        invoke,
        ..QueryBackendRust::default()
    };
    assert!(backend.begin_facts("vim-9.2.1031_1").is_some());
    backend.finish_facts("vim-9.2.1031_1".to_owned(), Ok(PackageFacts::default()));
    let before = calls.load(Ordering::SeqCst);
    assert!(
        backend.begin_facts("vim-9.2.1031_1").is_none(),
        "a cached pkgver never starts a second read"
    );
    assert_eq!(calls.load(Ordering::SeqCst), before);
}

/// Sorted names of a `read_search_now` reply,
/// decoded the way the QML list will.
fn reply_names(json: &QString) -> Vec<String> {
    let value: serde_json::Value = serde_json::from_str(&json.to_string()).expect("JSON");
    value["hits"]
        .as_array()
        .expect("hits array")
        .iter()
        .map(|hit| hit["name"].as_str().expect("name").to_owned())
        .collect()
}

fn reply_error(json: &QString) -> String {
    let value: serde_json::Value = serde_json::from_str(&json.to_string()).expect("JSON");
    value["errorKey"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn a_read_search_now_ranks_the_exact_name_first() {
    // Three lines xbps prints for "vim",
    // with the exact match last.
    let backend = with_invoke(fake(vec![(
        "-Rs",
        reply(
            0,
            "[-] apvlv-0.5.0_1 Vim-like viewer\n\
             [-] vimb-4.0.0_1 WebKit browser\n\
             [-] vim-9.2.1031_1 Vim editor\n",
            "",
        ),
    )]));
    let json = backend.search_answer_json("vim", SearchSource::Repository);
    assert_eq!(reply_names(&json), ["vim", "vimb", "apvlv"]);
    assert_eq!(reply_error(&json), "", "a good read names no error");
}

#[test]
fn a_read_search_now_keeps_one_hit_per_name() {
    let backend = with_invoke(fake(vec![(
        "-Rs",
        reply(
            0,
            "[-] kxbps-0.14.1_1 Native KDE Plasma front end\n\
             [*] kxbps-0.14.2_1 Native KDE Plasma front end\n",
            "",
        ),
    )]));
    let json = backend.search_answer_json("kxbps", SearchSource::Repository);
    assert_eq!(reply_names(&json), ["kxbps"]);
    let value: serde_json::Value = serde_json::from_str(&json.to_string()).expect("JSON");
    assert_eq!(value["hits"][0]["pkgver"], "kxbps-0.14.2_1");
}

#[test]
fn a_read_search_now_carries_the_error_key_instead_of_rows() {
    let backend = with_invoke(fake(vec![("-Rs", reply(2, "", "broken index"))]));
    let json = backend.search_answer_json("vim", SearchSource::Repository);
    assert_eq!(reply_error(&json), "errorXbpsExit");
    assert!(
        reply_names(&json).is_empty(),
        "a failed read never invents a row"
    );
}

#[test]
fn a_trimmed_pattern_that_already_answered_is_not_read_again() {
    let calls = Arc::new(AtomicU64::new(0));
    let counted = calls.clone();
    let invoke: SharedInvoke = Arc::new(move |_request: &str, _| {
        counted.fetch_add(1, Ordering::SeqCst);
        reply(0, "[-] vim-9.2.1031_1 Vim editor\n", "")
    });
    let mut backend = QueryBackendRust {
        invoke,
        ..QueryBackendRust::default()
    };
    assert!(backend.needs_search("vim"), "a new pattern is read");
    backend.remember_search_answer("vim", &QString::from(r#"{"hits":[]}"#));
    assert_eq!(calls.load(Ordering::SeqCst), 0, "remembering reads nothing");
    assert!(
        !backend.needs_search(" vim "),
        "the same pattern, padded, is the answer already on screen"
    );
    assert!(
        backend.needs_search("vim-"),
        "a longer pattern is a new read"
    );
    backend.remember_search_answer("", &QString::from(r#"{"hits":[]}"#));
    assert!(
        backend.needs_search("vim"),
        "a fresh listing forgets the typed answer it may have moved past"
    );
}

#[test]
fn an_older_search_read_is_dropped_when_a_newer_pattern_started() {
    let backend = QueryBackendRust::default();
    let older = backend.begin_search_read();
    assert!(
        backend.search_read_is_current(older),
        "a fresh read owns the window"
    );
    // A newer read bumps the generation.
    let newer = backend.begin_search_read();
    assert_ne!(older, newer, "each read is a new generation");
    assert!(
        backend.search_read_is_current(newer),
        "the newest read owns the window"
    );
    assert!(
        !backend.search_read_is_current(older),
        "the older answer lost its turn and is dropped"
    );
}

#[test]
fn a_list_search_answer_deserialises_as_the_model_reads_it() {
    use kxbps_core::SearchHit;

    let hits = vec![
        SearchHit {
            installed: false,
            name: "vim".to_owned(),
            version: "9.2.1031_1".to_owned(),
            pkgver: "vim-9.2.1031_1".to_owned(),
            description: "Vim editor (vi clone) without GUI".to_owned(),
        },
        SearchHit {
            installed: true,
            name: "vimb".to_owned(),
            version: "4.0.0_1".to_owned(),
            pkgver: "vimb-4.0.0_1".to_owned(),
            description: "Vim-like browser".to_owned(),
        },
    ];
    let answer = serde_json::json!({
        "hits": hits_json(&hits),
        "errorKey": "",
        "errorArgs": [],
    });
    // The package list parses this very string,
    // so shape and reader are one contract.
    let parsed: Vec<SearchHit> =
        serde_json::from_str(&answer["hits"].to_string()).expect("the model reads these hits");
    assert_eq!(
        parsed, hits,
        "every field survives the trip, description included"
    );
}

#[test]
fn a_cached_listing_answers_the_second_request_with_the_stored_json() {
    // The window sets `searchLoading` before asking;
    // skipping the read must still answer.
    let mut backend = QueryBackendRust::default();
    assert!(
        backend.needs_search(""),
        "the first Available visit reads the listing"
    );
    let json = QString::from(r#"{"hits":[],"errorKey":"","errorArgs":[]}"#);
    backend.remember_search_answer("", &json);
    assert!(
        !backend.needs_search(""),
        "the listing is cached after the answer lands"
    );
    assert_eq!(
        backend.answers.get("").map(QString::to_string),
        Some(json.to_string()),
        "the second request is answered with the stored JSON, not silence"
    );
}

#[test]
fn invalidate_list_search_forgets_the_listing() {
    let mut backend = QueryBackendRust::default();
    backend.remember_search_answer("", &QString::from(r#"{"hits":[]}"#));
    backend.forget_listing();
    assert!(
        backend.needs_search(""),
        "after an invalidation the next empty request reads again"
    );
    assert!(
        backend.answers.get("").is_none(),
        "the invalidated answer is not handed out"
    );
}

#[test]
fn a_typed_pattern_does_not_evict_the_listing() {
    // Clearing the field must be instant: typing
    // must not evict twenty thousand listing rows.
    let mut backend = QueryBackendRust::default();
    let listing = QString::from(r#"{"hits":[1]}"#);
    let typed = QString::from(r#"{"hits":[2]}"#);
    backend.remember_search_answer("", &listing);
    backend.remember_search_answer("vim", &typed);
    assert_eq!(
        backend.answers.get("").map(QString::to_string),
        Some(listing.to_string())
    );
    assert_eq!(
        backend.answers.get("vim").map(QString::to_string),
        Some(typed.to_string())
    );
    backend.remember_search_answer("emacs", &typed);
    assert_eq!(
        backend.answers.get("vim"),
        None,
        "the typed slot keeps only the newest pattern"
    );
    assert_eq!(
        backend.answers.get("").map(QString::to_string),
        Some(listing.to_string()),
        "the listing survives every typed search"
    );
}
