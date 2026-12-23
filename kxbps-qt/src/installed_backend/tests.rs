use super::*;
use crate::package_model::VisibleRow;
use crate::xbps_plan::PlanError;
use kxbps_core::{Inst, PlanAction, PlanReason, XbpsAction};
use std::sync::{Arc, Mutex};

/// Store error key plus sentence arguments.
#[test]
fn a_save_error_reaches_qml_as_a_key_and_its_arguments() {
    let error = StoreError::Io {
        path: std::path::PathBuf::from("/home/u/.local/share/kxbps/queue.json"),
        source: std::io::Error::other("Read-only file system"),
    };
    let (key, args) = store_error_parts(&error);
    assert_eq!(key, "errorStoreWrite");
    assert_eq!(
        args,
        vec![
            String::from("/home/u/.local/share/kxbps/queue.json"),
            String::from("Read-only file system"),
        ]
    );
}

#[test]
fn a_missing_data_directory_reaches_qml_without_arguments() {
    let (key, args) = store_error_parts(&StoreError::NoDataDir);
    assert_eq!(key, "errorStoreNoDataDir");
    assert!(args.is_empty());
}

#[test]
fn the_restart_offer_needs_the_running_version_and_a_newer_install() {
    assert_eq!(
        restart_offer(Some("0.13.0_1"), Some("0.13.1_1"), ""),
        Some(String::from("0.13.1_1"))
    );
    assert_eq!(
        restart_offer(None, Some("0.13.1_1"), ""),
        None,
        "a build tree has no baseline to compare with"
    );
    assert_eq!(restart_offer(Some("0.13.0_1"), None, ""), None);
    assert_eq!(
        restart_offer(Some("0.13.0_1"), Some("0.13.1_1"), "0.13.1_1"),
        None,
        "an answered prompt is not repeated"
    );
}

/// Smal installed set for plan tests.
fn installed_set() -> InstalledMap {
    [
        ("acpid", "2.0.34_4"),
        ("ark", "25.07.0_1"),
        ("bash", "5.2_1"),
        ("glibc", "2.41_1"),
        ("mesa", "25.1_1"),
        ("vim", "9.2.1031_1"),
    ]
    .into_iter()
    .map(|(name, version)| {
        (
            name.to_owned(),
            Inst {
                version: version.to_owned(),
                state: kxbps_core::InstallState::Installed,
                explicit: true,
                held: false,
                at: 7,
            },
        )
    })
    .collect()
}

fn queue(name: &str, action: QueueAction) -> Vec<QueueItem> {
    vec![QueueItem {
        name: name.into(),
        action,
        source: None,
    }]
}

/// A second plan is refused.
#[test]
fn one_plan_is_admitted_at_a_time() {
    let mut data = InstalledBackendRust::default();
    assert_eq!(begin_plan(&mut data), Some(1));
    assert!(data.plan_loading);
    assert_eq!(begin_plan(&mut data), None);
    assert_eq!(
        data.plan_generation.load(Ordering::SeqCst),
        1,
        "a refused request must not replace the active id"
    );
    assert!(data.plan_loading, "the active plan keeps the slot");
    data.plan_loading = false;
    assert_eq!(begin_plan(&mut data), Some(2), "the slot is reusable");
}

fn update_entry(name: &str, version: &str) -> UpdateEntry {
    UpdateEntry {
        name: name.to_owned(),
        version: version.to_owned(),
        pkgver: kxbps_core::xbps::pkgver(name, version),
        action: XbpsAction::Update,
        arch: "x86_64".to_owned(),
        repository: "https://repo.example/current".to_owned(),
        installed_size: 1,
        download_size: 1,
    }
}

/// Argv lists the fake transsport ran.
type Seen = Arc<Mutex<Vec<Vec<String>>>>;

/// Fake transport with canned reply.
fn one_answer(reply: &str) -> (SharedInvoke, Seen) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&seen);
    let reply = reply.to_owned();
    let invoke: SharedInvoke = Arc::new(move |request: &str, _: u32| {
        let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
        recorder.lock().map(|mut seen| seen.push(argv)).ok();
        reply.clone()
    });
    (invoke, seen)
}

fn ok_reply(stdout: &str) -> String {
    serde_json::json!({
        "exitCode": 0,
        "stdout": stdout,
        "stderr": "",
        "timedOut": false,
    })
    .to_string()
}

fn exit_reply(exit_code: i32, stdout: &str, stderr: &str) -> String {
    serde_json::json!({
        "exitCode": exit_code,
        "stdout": stdout,
        "stderr": stderr,
        "timedOut": false,
    })
    .to_string()
}

#[test]
fn local_stage_failures_become_i18n_keys() {
    let path = PathBuf::from("/state/ark.xbps");
    assert_eq!(
        local_error_parts(&LocalError::Missing(path.clone())),
        ("errorLocalNotFile".to_owned(), vec![])
    );
    assert_eq!(
        local_error_parts(&LocalError::NotFile(path.clone())),
        ("errorLocalNotFile".to_owned(), vec![])
    );
    assert_eq!(
        local_error_parts(&LocalError::BadName("ark.deb".to_owned())),
        ("errorLocalName".to_owned(), vec![])
    );
    let (key, args) = local_error_parts(&LocalError::Io(path, std::io::Error::other("denied")));
    assert_eq!(key, "errorLocalIndex");
    assert_eq!(args, ["denied"]);
}

#[test]
fn an_index_failure_keeps_the_helper_stderr_as_its_argument() {
    assert_eq!(
        index_failure("  bad index\n"),
        ("errorLocalIndex".to_owned(), vec!["bad index".to_owned()])
    );
}

#[test]
fn rindex_runs_the_documented_argv() {
    let (invoke, seen) = one_answer(&ok_reply(""));
    let mut lines = Vec::new();
    run_rindex(
        &clean_argv(Path::new("/state/local-repo")),
        &*invoke,
        &mut lines,
    )
    .expect("clean");
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        ["xbps-rindex", "-c", "/state/local-repo"]
    );
    assert_eq!(lines, ["$ xbps-rindex -c /state/local-repo"]);
}

#[test]
fn a_failed_index_reports_its_stderr() {
    let (invoke, _) = one_answer(&exit_reply(2, "", "permission denied"));
    let mut lines = Vec::new();
    assert_eq!(
        run_rindex(
            &clean_argv(Path::new("/state/local-repo")),
            &*invoke,
            &mut lines
        )
        .unwrap_err(),
        (
            "errorLocalIndex".to_owned(),
            vec!["permission denied".to_owned()]
        )
    );
}

#[test]
fn staging_a_package_indexes_the_copied_file() {
    let store = kxbps_core::test_support::TempDir::new("qt-local-stage");
    let source = store.path().join("ark-1_1.x86_64.xbps");
    std::fs::write(&source, b"xbps").expect("write package");
    let (invoke, seen) = one_answer(&ok_reply(""));

    let mut lines = Vec::new();
    let staged = stage_package(store.path(), &source, &*invoke, &mut lines).expect("stage");
    assert_eq!(staged.name, "ark");
    assert_eq!(staged.pkgver, "ark-1_1");
    assert!(staged.file.exists());
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        index_argv(&staged.file)
    );
    assert_eq!(
        lines[0],
        format!("copy {} -> {}", source.display(), staged.file.display())
    );
    assert_eq!(
        lines[1],
        format!("$ xbps-rindex -a {}", staged.file.display())
    );
}

#[test]
fn discarding_by_name_removes_files_and_cleans_the_index() {
    let store = kxbps_core::test_support::TempDir::new("qt-local-discard");
    let repo = local_repo_dir(store.path());
    std::fs::create_dir_all(&repo).expect("repo dir");
    for name in [
        "ark-1_1.x86_64.xbps",
        "ark-1_1.noarch.xbps",
        "vim-1_1.noarch.xbps",
    ] {
        std::fs::write(repo.join(name), b"xbps").expect("write package");
    }
    let (invoke, seen) = one_answer(&ok_reply(""));
    let mut lines = Vec::new();

    discard_and_clean(store.path(), "ark", &*invoke, &mut lines).expect("discard");
    assert!(!repo.join("ark-1_1.x86_64.xbps").exists());
    assert!(!repo.join("ark-1_1.noarch.xbps").exists());
    assert!(repo.join("vim-1_1.noarch.xbps").exists());
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        clean_argv(&repo)
    );
    assert!(lines.iter().any(|line| line.starts_with("remove ")));
}

#[test]
fn discarding_an_unknown_name_does_not_touch_the_index() {
    let store = kxbps_core::test_support::TempDir::new("qt-local-absent");
    let (invoke, seen) = one_answer(&ok_reply(""));
    let mut lines = Vec::new();
    discard_and_clean(store.path(), "absent", &*invoke, &mut lines).expect("discard");
    assert!(seen.lock().map(|seen| seen.is_empty()).unwrap());
}

#[test]
fn only_local_names_the_plan_satisfied_are_selected() {
    let queue = vec![
        QueueItem {
            name: "ark".to_owned(),
            action: QueueAction::Install,
            source: Some(PathBuf::from("/state/ark.xbps")),
        },
        QueueItem {
            name: "vim".to_owned(),
            action: QueueAction::Install,
            source: None,
        },
        QueueItem {
            name: "htop".to_owned(),
            action: QueueAction::Install,
            source: Some(PathBuf::from("/state/htop.xbps")),
        },
    ];
    assert_eq!(
        local_names_among(&queue, &["ark".to_owned(), "vim".to_owned()]),
        ["ark"]
    );
    assert!(local_names_among(&queue, &[]).is_empty());
}

#[test]
fn the_queue_plan_is_the_dependency_install_xbps_reported() {
    // Dry run shows outdated dependency first.
    let installed = installed_set();
    let (invoke, seen) = one_answer(&ok_reply(
        "mesa-25.2_1 update x86_64 https://r/current 4194304 1468006\n\
             ark-25.08.0_1 install x86_64 https://r/current 2097152 524288\n",
    ));
    let payload = queue_payload(
        &installed,
        &queue("ark", QueueAction::Install),
        true,
        None,
        &*invoke,
    );
    assert_eq!(payload.title_key, "planQueue");
    assert!(payload.error_key.is_empty());
    assert!(payload.notice_key.is_empty());
    assert_eq!(payload.items.len(), 2, "xbps reported two steps");
    assert_eq!(payload.items[0].action, PlanAction::Update);
    assert_eq!(payload.items[0].reason, PlanReason::Dependency);
    assert_eq!(payload.items[1].name, "ark");
    assert_eq!(payload.items[1].reason, PlanReason::Requested);
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        ["xbps-install", "-M", "-n", "ark"]
    );
}

#[test]
fn a_local_queue_plan_links_the_file_and_copies_nothing() {
    let store = kxbps_core::test_support::TempDir::new("qt-local-plan");
    let source = store.path().join("ark-25.08.0_1.x86_64.xbps");
    std::fs::write(&source, b"xbps").expect("write package");
    let queue = vec![QueueItem {
        name: "ark".to_owned(),
        action: QueueAction::Install,
        source: Some(source.clone()),
    }];
    let (invoke, seen) = one_answer(&ok_reply(
        "ark-25.08.0_1 install x86_64 https://r/current 2097152 524288\n",
    ));

    let payload = queue_payload(&installed_set(), &queue, true, Some(store.path()), &*invoke);

    assert!(payload.error_key.is_empty(), "{}", payload.error_key);
    assert_eq!(payload.items.len(), 1);
    assert_eq!(
        payload.repository,
        Some(local_repo_dir(store.path()).display().to_string())
    );
    let seen = seen.lock().expect("seen").clone();
    assert_eq!(seen[0][0], "xbps-rindex");
    let linked = PathBuf::from(&seen[0][2]);
    assert!(
        seen[1].iter().any(|arg| arg.contains("kxbps-plan-")),
        "the dry run reads the throwaway repository: {:?}",
        seen[1]
    );
    assert!(
        !linked.parent().expect("plan dir").exists(),
        "the throwaway repository is gone once the plan is built"
    );
    assert!(
        !local_repo_dir(store.path())
            .join("ark-25.08.0_1.x86_64.xbps")
            .exists(),
        "nothing was copied before the plan is applied"
    );
}

#[test]
fn a_missing_local_source_is_a_local_failure() {
    let store = kxbps_core::test_support::TempDir::new("qt-missing-local");
    let source = store.path().join("missing.xbps");
    let (invoke, seen) = one_answer(&ok_reply(""));
    let mut lines = Vec::new();
    let (key, args) = stage_package(store.path(), &source, &*invoke, &mut lines)
        .expect_err("a missing source cannot be staged");
    assert_eq!(key, "errorLocalNotFile");
    assert!(args.is_empty());
    assert!(lines.is_empty(), "nothing was copied or indexed");
    assert!(seen.lock().expect("seen").is_empty(), "xbps did not run");
}

#[test]
fn a_failed_local_index_is_a_local_failure() {
    let store = kxbps_core::test_support::TempDir::new("qt-index-failure");
    let source = store.path().join("ark-25.08.0_1.x86_64.xbps");
    std::fs::write(&source, b"xbps").expect("write package");
    let (invoke, _) = one_answer(&exit_reply(1, "", "index broken\n"));
    let mut lines = Vec::new();
    let (key, args) = stage_package(store.path(), &source, &*invoke, &mut lines)
        .expect_err("a failed index cannot be staged");
    assert_eq!(key, "errorLocalIndex");
    assert_eq!(args, ["index broken".to_owned()]);
    assert!(lines.iter().any(|line| line.contains("xbps-rindex")));
}

#[test]
fn a_queue_with_nothing_to_do_is_a_notice() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(""));
    let payload = queue_payload(
        &installed,
        &queue("ark", QueueAction::Install),
        true,
        None,
        &*invoke,
    );
    assert_eq!(payload.notice_key, "emptyQueue");
    assert!(payload.items.is_empty());
}

/// Packaages xbps calls already installed.
#[test]
fn a_queue_of_installed_packages_names_what_xbps_left_alone() {
    let installed = installed_set();
    let (invoke, _) = one_answer(
        &serde_json::json!({
            "exitCode": 0,
            "stdout": "",
            "stderr": "ERROR: Package `ark' already installed.\n\
                       ERROR: Package `vim' already installed.",
            "timedOut": false,
        })
        .to_string(),
    );
    let payload = queue_payload(
        &installed,
        &queue("ark", QueueAction::Update),
        true,
        None,
        &*invoke,
    );
    assert_eq!(payload.notice_key, "emptyQueue");
    assert_eq!(payload.satisfied, ["ark", "vim"]);
}

/// Apply without dialog needs reason.
#[test]
fn a_payload_without_steps_always_names_why() {
    let installed = installed_set();
    let cases = [
        // xbps answered; transaction already done.
        (ok_reply(""), "emptyQueue"),
        // xbps reefused the name.
        (
            exit_reply(2, "", "ERROR: Package 'nope' not found in repository pool."),
            "errorUnknownPackage",
        ),
    ];
    for (reply, expected) in cases {
        let (invoke, _) = one_answer(&reply);
        let payload = queue_payload(
            &installed,
            &queue("nope", QueueAction::Install),
            true,
            None,
            &*invoke,
        );
        assert!(payload.items.is_empty(), "{expected} carries no steps");
        let key = if payload.notice_key.is_empty() {
            &payload.error_key
        } else {
            &payload.notice_key
        };
        assert_eq!(key, expected, "a payload with no steps names why");
    }
}

#[test]
fn an_install_of_an_installed_package_is_a_notice_when_nothing_is_newer() {
    let installed = installed_set();
    let (invoke, seen) = one_answer(&ok_reply(""));
    let payload = queue_payload(
        &installed,
        &queue("vim", QueueAction::Install),
        true,
        None,
        &*invoke,
    );
    assert_eq!(payload.notice_key, "emptyQueue");
    assert!(payload.items.is_empty());
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        ["xbps-install", "-M", "-n", "vim"],
        "the dry run is asked, so the plan says there is nothing to do"
    );
}

#[test]
fn an_installed_install_is_planned_as_an_update() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(
        "vim-9.2.1032_1 update x86_64 https://r/current 4194304 1468006\n",
    ));
    let payload = queue_payload(
        &installed,
        &queue("vim", QueueAction::Install),
        true,
        None,
        &*invoke,
    );
    assert_eq!(payload.items.len(), 1);
    assert_eq!(payload.items[0].name, "vim");
    assert_eq!(
        payload.items[0].action,
        PlanAction::Update,
        "an installed package is upgraded, never installed again"
    );
}

#[test]
fn an_update_of_a_package_that_is_not_installed_never_runs_xbps() {
    let installed = installed_set();
    let (invoke, seen) = one_answer(&ok_reply(""));
    let payload = queue_payload(
        &installed,
        &queue("ghost", QueueAction::Update),
        true,
        None,
        &*invoke,
    );
    assert_eq!(payload.error_key, "errorNotInstalled");
    assert!(seen.lock().map(|seen| seen.is_empty()).unwrap());
}

/// Read snapshot over installed_set().
fn store_snapshot(installed: &InstalledMap) -> Snapshot {
    use kxbps_core::InstallState;
    let records: Vec<kxbps_core::InstalledPackage> = installed
        .iter()
        .map(|(name, inst)| kxbps_core::InstalledPackage {
            name: name.clone(),
            version: inst.version.clone(),
            pkgver: format!("{name}-{}", inst.version),
            state: InstallState::Installed,
            description: format!("The {name} package"),
        })
        .collect();
    Snapshot {
        installed: records,
        updates: vec![update_entry("mesa", "25.2_1")],
        explicit: installed.keys().cloned().collect(),
        held: Vec::new(),
        orphans: vec![String::from("zramen")],
        installed_sizes: Vec::new(),
        repo_installed_sizes: Vec::new(),
        repo_download_sizes: Vec::new(),
    }
}

/// Store with one queued package.
fn store_with(installed: &InstalledMap, queue: Vec<QueueItem>) -> Store {
    let mut store = Store::fresh();
    store.installed = installed.clone();
    store.queue = queue;
    store
}

/// Model after refresh snapshot push.
fn snapshot_model(store: &Store, snapshot: &Snapshot) -> crate::package_model::PackageModelRust {
    let mut model = crate::package_model::PackageModelRust::default();
    let installed = kxbps_core::installed_map(
        &snapshot.installed,
        &snapshot.explicit,
        &snapshot.held,
        &|_| 0,
    );
    let (_, rows, _) = model.snapshot(
        snapshot.installed.clone(),
        installed,
        store.queue.clone(),
        snapshot.updates.clone(),
        snapshot.orphans.clone(),
    );
    model.assign_rows(rows);
    model
}

/// Store-only push after a read.
fn store_push(store: &Store, snapshot: &Snapshot) -> (Vec<u32>, Vec<VisibleRow>) {
    let mut model = snapshot_model(store, snapshot);
    let (installed_json, queue_json, _, _) = state_json(store, None);
    let installed: InstalledMap =
        serde_json::from_str(&installed_json.to_string()).expect("installed decodes");
    let queue: Vec<QueueItem> =
        serde_json::from_str(&queue_json.to_string()).expect("queue decodes");
    let (_, rows, _) = model.store_state(installed, queue);
    model.assign_rows(rows.clone());
    (rows, model.visible_rows())
}

/// Same click through full snapshot.
fn full_push(store: &Store, snapshot: &Snapshot) -> (Vec<u32>, Vec<VisibleRow>) {
    let model = snapshot_model(store, snapshot);
    (model.row_indices(), model.visible_rows())
}

#[test]
fn a_queue_toggle_reads_the_same_through_the_store_path() {
    // Queue click pushes store, not snapshot.
    let installed = installed_set();
    let snapshot = store_snapshot(&installed);
    let mut store = store_with(&installed, Vec::new());
    store.toggle_queue("ark", QueueAction::Install);

    assert_eq!(
        store_push(&store, &snapshot),
        full_push(&store, &snapshot),
        "a queue toggle looks the same either way"
    );
}

#[test]
fn a_hold_toggle_reads_the_same_through_the_store_path() {
    let installed = installed_set();
    let snapshot = store_snapshot(&installed);
    let mut store = store_with(&installed, Vec::new());
    store.toggle_hold("mesa");

    assert_eq!(
        store_push(&store, &snapshot),
        full_push(&store, &snapshot),
        "a hold toggle looks the same either way"
    );
}

#[test]
fn a_store_only_push_keeps_the_updates_and_the_orphans() {
    // Store push keeps last read updates.
    let installed = installed_set();
    let snapshot = store_snapshot(&installed);
    let store = store_with(&installed, Vec::new());
    let mut model = snapshot_model(&store, &snapshot);

    let (installed_json, queue_json, _, _) = state_json(&store, None);
    let map: InstalledMap = serde_json::from_str(&installed_json.to_string()).unwrap();
    let queue: Vec<QueueItem> = serde_json::from_str(&queue_json.to_string()).unwrap();
    model.store_state(map, queue);

    model.set_filter("updates");
    assert!(
        model.visible_names().contains(&"mesa"),
        "the pending update survives a store-only refresh"
    );
    assert!(
        model.is_orphan_for_test("zramen"),
        "the orphan list survives a store-only refresh"
    );
}

#[test]
fn applying_the_plan_adds_exactly_one_package() {
    // Plan installs ark; system starts clean.
    let mut installed = installed_set();
    installed.remove("ark");
    assert_eq!(installed.len(), 5, "the fixture set without ark");
    let (invoke, _) = one_answer(&ok_reply(
        "ark-25.08.0_1 install x86_64 https://r/current 2097152 524288\n",
    ));
    let payload = queue_payload(
        &installed,
        &queue("ark", QueueAction::Install),
        true,
        None,
        &*invoke,
    );
    let mut store = Store::fresh();
    store.installed = installed.clone();
    store.queue = queue("ark", QueueAction::Install);
    store.apply_plan(
        &Plan {
            items: payload.items.clone(),
            blocked: Vec::new(),
        },
        7,
    );
    assert_eq!(store.installed.len(), 6, "no package but ark changes");
    assert_eq!(
        store.installed["ark"].version, "25.08.0_1",
        "the installed record carries the planned version"
    );
    assert!(store.installed.contains_key("ark"));
    assert!(
        store.queue.is_empty(),
        "the applied package leaves the queue"
    );
}

#[test]
fn reinstalling_an_installed_package_keeps_the_installed_count() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(
        "vim-9.2.1031_1 reinstall x86_64 https://r/current 4194304 1468006\n",
    ));
    let payload = queue_payload(
        &installed,
        &queue("vim", QueueAction::Install),
        true,
        None,
        &*invoke,
    );
    assert_eq!(payload.items.len(), 1);
    assert_eq!(payload.items[0].action, PlanAction::Reinstall);

    let mut store = Store::fresh();
    store.installed = installed.clone();
    store.apply_plan(
        &Plan {
            items: payload.items,
            blocked: Vec::new(),
        },
        7,
    );
    assert_eq!(store.installed.len(), 6, "a reinstall changes no package");
}

#[test]
fn the_system_plan_is_the_update_all_dry_run() {
    let installed = installed_set();
    let (invoke, seen) = one_answer(&ok_reply(
        "vim-9.2.2000_1 update x86_64 https://r/current 4194304 1468006\n",
    ));
    let payload = crate::xbps_plan::system_payload(&installed, &*invoke);
    assert_eq!(payload.title_key, "planSystem");
    assert_eq!(payload.items.len(), 1);
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        ["xbps-install", "-M", "-n", "-Su"]
    );
}

#[test]
fn an_up_to_date_system_is_a_notice() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(""));
    let payload = crate::xbps_plan::system_payload(&installed, &*invoke);
    assert_eq!(payload.notice_key, "emptySystem");
}

#[test]
fn removing_a_needed_package_reports_the_dry_run_refusal() {
    // xbps-remove exits 19; refusal gives blocked.
    let installed = installed_set();
    let (invoke, seen) = one_answer(&exit_reply(
        19,
        "",
        "acpid-2.0.34_4 in transaction breaks installed pkg 'base-system-0.114_2'\n\
             ERROR: Transaction aborted due to unresolved dependencies.\n",
    ));
    let names = vec!["acpid".to_string()];
    let payload = crate::xbps_plan::remove_payload(&installed, &names, false, false, &*invoke);
    assert!(payload.items.is_empty(), "a blocked plan has no steps");
    assert_eq!(payload.blocked.len(), 1);
    assert_eq!(payload.blocked[0].name, "acpid");
    assert_eq!(
        payload.blocked[0].needed_by,
        vec!["base-system".to_string()]
    );
    assert_eq!(payload.names, names);
    assert_eq!(payload.title_key, "planRemove");
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        ["xbps-remove", "-n", "acpid"]
    );
}

#[test]
fn a_cascade_removal_is_a_plain_removal_plan_with_its_own_title() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(
        "glibc-2.41_1 remove x86_64 https://r/current 0 848\n\
             bash-5.2_1 remove x86_64 https://r/current 8100000 0\n",
    ));
    let names = vec!["glibc".to_string(), "bash".to_string()];
    let payload = crate::xbps_plan::remove_payload(&installed, &names, true, true, &*invoke);
    assert!(payload.blocked.is_empty());
    assert!(
        payload
            .items
            .iter()
            .all(|item| item.action == PlanAction::Remove),
        "a cascade only removes"
    );
    assert_eq!(payload.title_key, "planCascade");
}

/// Recursive plan carries -R flag.
#[test]
fn a_recursive_removal_plan_carries_the_flag_and_asks_with_r() {
    let installed = installed_set();
    let (invoke, seen) = one_answer(&ok_reply(
        "glibc-2.41_1 remove x86_64 https://r/current 0 848\n\
             tzdata-2025.1_1 remove x86_64 https://r/current 0 4096\n",
    ));
    let names = vec!["glibc".to_string()];
    let payload = crate::xbps_plan::remove_payload(&installed, &names, false, true, &*invoke);
    assert!(payload.recursive);
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        ["xbps-remove", "-R", "-n", "glibc"]
    );
}

#[test]
fn removing_an_uninstalled_package_is_a_notice() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&exit_reply(
        2,
        "",
        "Package `nonexistent' is not currently installed.",
    ));
    let payload = crate::xbps_plan::remove_payload(
        &installed,
        &["nonexistent".to_string()],
        false,
        true,
        &*invoke,
    );
    assert_eq!(payload.notice_key, "emptyRemove");
    assert!(payload.items.is_empty());
}

#[test]
fn removing_an_uninstalled_package_hears_stdout() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&exit_reply(
        2,
        "Package `nonexistent' is not currently installed.\n",
        "",
    ));
    let payload = crate::xbps_plan::remove_payload(
        &installed,
        &["nonexistent".to_string()],
        false,
        true,
        &*invoke,
    );
    assert_eq!(payload.notice_key, "emptyRemove");
    assert!(payload.items.is_empty());
}

#[test]
fn named_plan_keeps_the_callers_title_key() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(
        "ark-25.08.0_1 install x86_64 https://r/current 2097152 524288\n",
    ));
    let payload = named_payload(&installed, &["ark".to_string()], "planInstall", &*invoke);
    assert_eq!(payload.title_key, "planInstall");
    assert!(payload.items.iter().any(|item| item.name == "ark"));
}

#[test]
fn unknown_packages_become_an_error_key() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&exit_reply(
        2,
        "",
        "ERROR: Package 'nope' not found in repository pool.",
    ));
    let payload = named_payload(&installed, &["nope".to_string()], "planInstall", &*invoke);
    assert_eq!(payload.error_key, "errorUnknownPackage");
    assert_eq!(payload.error_args, vec!["nope".to_string()]);
}

#[test]
fn empty_queue_is_a_notice_not_a_plan() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(""));
    let payload = queue_payload(&installed, &[], true, None, &*invoke);
    assert_eq!(payload.notice_key, "emptyQueue");
    assert!(payload.items.is_empty());
}

#[test]
fn held_note_only_mentions_packages_the_queue_updates() {
    let mut installed = installed_set();
    let held_name = "vim".to_string();
    installed.get_mut(&held_name).unwrap().held = true;

    let queued = queue(&held_name, QueueAction::Update);
    assert_eq!(
        held_in_queue(
            &[update_entry(&held_name, "9.2.2000_1")],
            &installed,
            &queued
        ),
        vec![held_name.clone()]
    );
    assert!(
        held_in_queue(&[update_entry(&held_name, "9.2.2000_1")], &installed, &[]).is_empty(),
        "nothing is queued, so nothing is skipped"
    );
}

#[test]
fn every_plan_task_chooses_its_dry_runs() {
    use crate::xbps_plan::{install_argv, remove_argv, system_argv};
    assert_eq!(
        crate::xbps_plan::queue_requests(&queue("vim", QueueAction::Install), None)
            .0
            .names,
        ["vim"]
    );
    assert_eq!(
        install_argv(&["vim".to_string()], false, None)[1..3],
        ["-M", "-n"]
    );
    assert_eq!(system_argv(), ["xbps-install", "-M", "-n", "-Su"]);
    assert_eq!(
        remove_argv(&["vim".to_string()], false),
        ["xbps-remove", "-n", "vim"]
    );
}

#[test]
fn a_plan_error_reaches_the_dialog_as_its_key() {
    let payload = PlanPayload::from_error(&PlanError::UnknownPackage("nope".into()));
    assert_eq!(payload.error_key, "errorUnknownPackage");
    assert!(payload.items.is_empty());
}

/// Caller chooses dialog title.
#[test]
fn plan_task_run_keeps_the_cascade_title() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(
        "glibc-2.41_1 remove x86_64 https://r/current 0 848\n",
    ));
    let payload = PlanTask::remove(vec!["glibc".to_string()], true, true).run(&installed, &*invoke);
    assert_eq!(payload.title_key, "planCascade");
    assert_eq!(payload.title_args, vec!["glibc".to_string()]);
}

#[test]
fn plan_task_run_keeps_the_callers_install_title() {
    let installed = installed_set();
    let (invoke, _) = one_answer(&ok_reply(
        "ark-25.08.0_1 install x86_64 https://r/current 2097152 524288\n",
    ));
    let payload = PlanTask::named(vec!["ark".to_string()], "planInstallQuery".to_string())
        .run(&installed, &*invoke);
    assert_eq!(payload.title_key, "planInstallQuery");
}

/// Dry run asks once per unique name.
#[test]
fn plan_task_run_dedups_names_and_keeps_their_order() {
    let installed = installed_set();
    let (invoke, seen) = one_answer(&ok_reply(
        "ark-25.08.0_1 install x86_64 https://r/current 2097152 524288\n\
             vim-9.2.2000_1 install x86_64 https://r/current 4194304 1468006\n",
    ));
    PlanTask::named(
        vec!["ark".to_string(), "vim".to_string(), "ark".to_string()],
        "planInstall".to_string(),
    )
    .run(&installed, &*invoke);
    assert_eq!(
        seen.lock().map(|seen| seen[0].clone()).unwrap(),
        ["xbps-install", "-M", "-n", "ark", "vim"]
    );
}

#[test]
fn the_signature_of_a_store_with_nothing_read_yet_is_empty() {
    // No announcement bfeore xbps answers.
    assert_eq!(pending_signature_of(&Store::fresh()), "");
}

#[test]
fn the_signature_moves_with_the_update_set() {
    let (store, _) = read_store();
    let before = pending_signature_of(&store);
    assert!(!before.is_empty(), "one update was reported");

    let mut next = Store::fresh();
    next.apply_snapshot(
        &[kxbps_core::InstalledPackage {
            name: "vim".to_owned(),
            version: "9.2.1031_1".to_owned(),
            pkgver: "vim-9.2.1031_1".to_owned(),
            state: kxbps_core::InstallState::Installed,
            description: String::new(),
        }],
        &["vim".to_owned()],
        &[],
        vec![update_entry("vim", "9.2.3000_1")],
    );
    assert_ne!(
        pending_signature_of(&next),
        before,
        "a new version is a new set"
    );
}

#[test]
fn a_held_update_leaves_the_signature() {
    // Held only updatable package; nothing announced.
    let (mut store, _) = read_store();
    let before = pending_signature_of(&store);
    store.toggle_hold("vim");
    let after = pending_signature_of(&store);
    assert_ne!(after, before, "the effective set changed");
    assert!(
        effective_updates(store.pending_updates(), &store.installed).is_empty(),
        "nothing is offered for update"
    );
    assert_eq!(
        after,
        kxbps_core::update_signature_of(&[]).to_string(),
        "an empty effective set hashes to the marker `apply_plan` writes"
    );
}

#[test]
fn the_signature_matches_the_marker_apply_plan_writes() {
    // Announced set must match dismissed marker.
    let (store, _) = read_store();
    let effective = effective_updates(store.pending_updates(), &store.installed);
    assert_eq!(
        pending_signature_of(&store),
        kxbps_core::update_signature_of(&effective).to_string()
    );
}

/// Healthy answer to five read commands.
fn reading(installed: &str, updates: &str, manual: &str, held: &str, orphans: &str) -> Snapshot {
    let outputs: Vec<(String, String)> = [
        ("-l", installed),
        ("-un", updates),
        ("-m", manual),
        ("-H", held),
        ("-O", orphans),
        // Bulk sizes are decoration here.
        ("-p", ""),
        ("-R", ""),
    ]
    .into_iter()
    .map(|(mode, stdout)| {
        let reply = format!(
            r#"{{"exitCode":0,"stdout":{},"stderr":"","timedOut":false}}"#,
            serde_json::json!(stdout)
        );
        (mode.to_owned(), reply)
    })
    .collect();
    let invoke = move |request: &str, _: u32| {
        let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
        let mode = argv.get(1).map(String::as_str).unwrap_or_default();
        outputs
            .iter()
            .find(|(flag, _)| flag == mode)
            .map(|(_, reply)| reply.clone())
            .unwrap_or_else(|| panic!("unexpected command: {argv:?}"))
    };
    read_snapshot(&invoke).expect("a healthy system reads")
}

/// Store fed by a read.
fn read_store() -> (Store, Option<Snapshot>) {
    let mut store = Store::fresh();
    let mut snapshot = None;
    let read = reading(
        "ii vim-9.2.1031_1 Editor\nii ark-25.08.0_1 Archives\nii zramen-0.2.0_1 Zram\n",
        "vim-9.2.2000_1 update x86_64 https://r/current 10 20\n",
        "vim-9.2.1031_1\n",
        "",
        "zramen-0.2.0_1\n",
    );
    apply_read(&mut store, &mut snapshot, Ok(read));
    (store, snapshot)
}

/// Start announcement offer, window hidden.
fn offer(store: &mut Store, now: i64) -> String {
    take_announcement_with(store, now, false, true)
}

/// Same offer with window visible.
fn offer_visible(store: &mut Store, now: i64) -> String {
    take_announcement_with(store, now, true, true)
}

/// Check offer while app open.
fn offer_check(store: &mut Store, now: i64) -> String {
    take_announcement_with(store, now, false, false)
}

#[test]
fn a_set_is_announced_reminded_once_and_then_stays_silent() {
    // Full popup-reminder cycle.
    const HOUR: i64 = 60 * 60 * 1000;
    let now = 1_700_000_000_000;
    let (mut store, _) = read_store();
    let signature = pending_signature_of(&store);
    assert!(!signature.is_empty(), "the fixture has one update");

    let first = offer(&mut store, now);
    assert!(first.contains("\"kind\":\"first\""), "{first}");
    assert!(first.contains(&format!("\"signature\":\"{signature}\"")));
    assert_eq!(store.prefs.dismissed, signature);
    assert_eq!(store.prefs.notified_at, now);
    assert!(store.prefs.reminded.is_empty(), "nothing reminded yet");

    assert_eq!(offer(&mut store, now + HOUR), "", "too early to remind");

    let reminder = offer(&mut store, now + 3 * HOUR);
    assert!(reminder.contains("\"kind\":\"reminder\""), "{reminder}");
    assert_eq!(store.prefs.reminded, signature);

    assert_eq!(
        offer(&mut store, now + 9 * HOUR),
        "",
        "one reminder per set, then never again"
    );
}

#[test]
fn a_visible_window_defers_the_announcement_without_bookkeeping() {
    let now = 1_700_000_000_000;
    let (mut store, _) = read_store();
    assert_eq!(offer_visible(&mut store, now), "");
    assert!(
        store.prefs.dismissed.is_empty() && store.prefs.notified_at == 0,
        "a deferred announcement writes nothing"
    );
    assert!(offer(&mut store, now).contains("first"));
}

#[test]
fn a_disabled_switch_offers_nothing_and_writes_nothing() {
    let now = 1_700_000_000_000;
    let (mut store, _) = read_store();
    store.set_pref_desktop_notifications(false);
    assert_eq!(offer(&mut store, now), "");
    assert!(store.prefs.dismissed.is_empty());
    assert_eq!(store.prefs.notified_at, 0);
}

#[test]
fn a_start_with_the_start_switch_off_offers_nothing_then_a_check_announces() {
    let now = 1_700_000_000_000;
    let (mut store, _) = read_store();
    store.set_pref_notify_on_start(false);
    // Start offers nothing, writes nothing.
    assert_eq!(offer(&mut store, now), "");
    assert!(store.prefs.dismissed.is_empty());
    assert_eq!(store.prefs.notified_at, 0);
    assert!(offer_check(&mut store, now).contains("\"kind\":\"first\""));
}

#[test]
fn a_new_set_reminds_again_after_its_own_three_hours() {
    const HOUR: i64 = 60 * 60 * 1000;
    let now = 1_700_000_000_000;
    let (mut store, _) = read_store();
    let before = pending_signature_of(&store);
    offer(&mut store, now);
    offer(&mut store, now + 3 * HOUR);
    // New version is a new set.
    let read = reading(
        "ii vim-9.2.1031_1 Editor\nii ark-25.08.0_1 Archives\nii zramen-0.2.0_1 Zram\n",
        "vim-9.2.3000_1 update x86_64 https://r/current 10 20\n",
        "vim-9.2.1031_1\n",
        "",
        "zramen-0.2.0_1\n",
    );
    let mut snapshot = None;
    apply_read(&mut store, &mut snapshot, Ok(read));
    assert_ne!(pending_signature_of(&store), before, "the set moved");

    let next = now + 30 * HOUR;
    let first = offer(&mut store, next);
    assert!(first.contains("first"), "{first}");
    assert!(store.prefs.reminded.is_empty(), "the reminder is reset");
    assert!(offer(&mut store, next + 3 * HOUR).contains("reminder"));
}

#[test]
fn a_snapshot_replaces_the_store_and_keeps_the_reported_updates() {
    let (store, snapshot) = read_store();

    assert_eq!(
        {
            let mut names: Vec<&String> = store.installed.keys().collect();
            names.sort();
            names
        },
        ["ark", "vim", "zramen"],
        "the previous cache is replaced, not merged"
    );
    assert!(store.installed["vim"].explicit, "`-m` listed vim");
    assert!(!store.installed["zramen"].explicit);
    assert_eq!(store.installed["zramen"].at, 0);
    assert_eq!(
        store.pending_updates().len(),
        1,
        "the updates come from the dry run"
    );
    let snapshot = snapshot.expect("a successful read is remembered");
    assert_eq!(snapshot.orphans, vec!["zramen"]);
}

#[test]
fn a_failed_read_empties_the_list_and_names_the_error() {
    let mut store = Store::fresh();
    store.installed = installed_set();
    let mut snapshot = None;
    assert!(!store.installed.is_empty(), "the cache starts filled");

    let reply = |_: &str, _: u32| {
        String::from(
            r#"{"exitCode":-1,"stdout":"","stderr":"No such file or directory","timedOut":false}"#,
        )
    };
    let error = read_snapshot(&reply).expect_err("xbps is missing");
    let applied = apply_read(&mut store, &mut snapshot, Err(error.clone()));

    assert!(applied, "there was something to empty");
    assert!(store.installed.is_empty(), "no stale row survives");
    assert!(store.pending_updates().is_empty());
    assert!(snapshot.is_none());
    assert_eq!(error.key(), "errorXbpsStart", "QML shows this key");
    assert_eq!(
        error.args(),
        vec!["xbps-query", "No such file or directory"]
    );
}

#[test]
fn a_failed_first_read_does_not_ask_for_a_save() {
    let mut store = Store::fresh();
    store.apply_snapshot(&[], &[], &[], Vec::new());
    let mut snapshot = None;
    let error = read_snapshot(&|_, _| String::from("not json")).expect_err("broken shim");
    assert!(
        !apply_read(&mut store, &mut snapshot, Err(error)),
        "nothing changed, so nothing is written"
    );
}

#[test]
fn a_slow_read_leaves_the_previous_rows_in_place() {
    // Worker pending; store shows last read.
    let (store, snapshot) = read_store();
    assert_eq!(store.installed.len(), 3);
    assert_eq!(
        snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.installed.len()),
        3,
        "the rows are the previous answer until a new one arrives"
    );
}

#[test]
fn a_new_read_replaces_the_previous_snapshot_whole() {
    let (mut store, mut snapshot) = read_store();
    let next = reading("ii glibc-2.42_1 C library\n", "", "glibc-2.42_1\n", "", "");
    apply_read(&mut store, &mut snapshot, Ok(next));

    assert_eq!(store.installed.len(), 1, "vim and ark are gone");
    assert!(store.installed.contains_key("glibc"));
    assert!(
        store.pending_updates().is_empty(),
        "the system is up to date now"
    );
    let snapshot = snapshot.expect("the new read is remembered");
    assert!(snapshot.updates.is_empty());
    assert!(
        snapshot.orphans.is_empty(),
        "the old orphan list is replaced"
    );
}

#[test]
fn queue_all_updates_marks_every_pending_update() {
    let installed = installed_set();
    let mut snapshot = store_snapshot(&installed);
    snapshot.updates = vec![
        update_entry("mesa", "25.2_1"),
        update_entry("vim", "9.2.3000_1"),
    ];
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, Vec::new()),
        snapshot: Some(snapshot),
        ..Default::default()
    };

    backend.mark_pending_updates();
    let queued = &backend.store.queue;
    assert_eq!(queued.len(), 2, "both pending updates are queued");
    assert_eq!(queued[0].name, "mesa");
    assert_eq!(queued[0].action, QueueAction::Update);
    assert_eq!(queued[1].name, "vim");
    assert_eq!(queued[1].action, QueueAction::Update);

    backend.mark_pending_updates();
    assert_eq!(
        backend.store.queue.len(),
        2,
        "a second call over the same updates adds nothing"
    );
}

#[test]
fn queue_all_orphans_marks_every_orphan_for_removal() {
    let installed = installed_set();
    let mut snapshot = store_snapshot(&installed);
    snapshot.orphans = vec!["p8-platform".to_owned(), "qt-sudo".to_owned()];
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, Vec::new()),
        snapshot: Some(snapshot),
        ..Default::default()
    };

    backend.mark_orphans();
    let queued = &backend.store.queue;
    assert_eq!(queued.len(), 2, "both orphans are queued");
    assert_eq!(queued[0].name, "p8-platform");
    assert_eq!(queued[0].action, QueueAction::Remove);
    assert_eq!(queued[1].name, "qt-sudo");
    assert_eq!(queued[1].action, QueueAction::Remove);

    backend.mark_orphans();
    assert_eq!(
        backend.store.queue.len(),
        2,
        "a second call over the same orphans adds nothing"
    );
}

#[test]
fn orphans_to_queue_drops_marks_already_in_the_queue() {
    let installed = installed_set();
    let mut snapshot = store_snapshot(&installed);
    snapshot.orphans = vec!["p8-platform".to_owned(), "qt-sudo".to_owned()];
    let backend = InstalledBackendRust {
        store: store_with(&installed, queue("p8-platform", QueueAction::Remove)),
        snapshot: Some(snapshot.clone()),
        ..Default::default()
    };
    assert_eq!(backend.orphans_to_queue(), 1, "one orphan is still free");

    let backend = InstalledBackendRust {
        store: store_with(
            &installed,
            vec![
                QueueItem {
                    name: "p8-platform".to_owned(),
                    action: QueueAction::Remove,
                    source: None,
                },
                QueueItem {
                    name: "qt-sudo".to_owned(),
                    action: QueueAction::Remove,
                    source: None,
                },
            ],
        ),
        snapshot: Some(snapshot),
        ..Default::default()
    };
    assert_eq!(backend.orphans_to_queue(), 0, "everything is marked");
}

#[test]
fn queue_all_orphans_keeps_a_queued_action() {
    let installed = installed_set();
    let mut snapshot = store_snapshot(&installed);
    snapshot.orphans = vec!["p8-platform".to_owned()];
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, queue("p8-platform", QueueAction::Install)),
        snapshot: Some(snapshot),
        ..Default::default()
    };

    backend.mark_orphans();
    assert_eq!(backend.store.queue.len(), 1, "the entry is not duplicated");
    assert_eq!(
        backend.store.queue[0].action,
        QueueAction::Install,
        "the action the user picked stays"
    );
}

#[test]
fn queue_all_updates_keeps_the_entries_already_queued() {
    let installed = installed_set();
    let snapshot = store_snapshot(&installed);
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, queue("acpid", QueueAction::Remove)),
        snapshot: Some(snapshot),
        ..Default::default()
    };

    backend.mark_pending_updates();
    let queued = &backend.store.queue;
    assert_eq!(queued.len(), 2, "the kept removal and the new update");
    assert_eq!(queued[0].name, "acpid");
    assert_eq!(queued[0].action, QueueAction::Remove);
    assert_eq!(queued[1].name, "mesa");
    assert_eq!(queued[1].action, QueueAction::Update);
}

// ---- the fesh check (task 27) ----

/// Transport answers check, refuses othrs.
fn check_transport(remote: String) -> (SharedInvoke, Arc<Mutex<usize>>, Arc<Mutex<String>>) {
    let calls = Arc::new(Mutex::new(0usize));
    let last = Arc::new(Mutex::new(String::new()));
    let seen_calls = calls.clone();
    let seen_last = last.clone();
    let invoke: SharedInvoke = Arc::new(move |request: &str, _timeout: u32| {
        if request.contains("\"-L\"") {
            // The repository count the failure sentence names.
            return ok_reply(
                "  10 https://a/current (RSA signed)\n   5 https://b/current (RSA signed)\n",
            );
        }
        assert!(
            request.contains("\"-M\""),
            "the check is the only other process this test allows, got {request}"
        );
        *seen_calls.lock().expect("lock") += 1;
        *seen_last.lock().expect("lock") = request.to_owned();
        remote.clone()
    });
    (invoke, calls, last)
}

#[test]
fn a_failed_check_keeps_the_list_and_reports_the_error() {
    // Maesured shape: one repository failed.
    let remote = Box::leak(
            concat!(
                r#"{"exitCode":0,"stdout":"vim-9.2.2000_1 update x86_64 https://r/current 10 20\n","stderr":"#,
                r#""ERROR: failed to open repository: https://a/current: Input/output error\n","timedOut":false}"#
            )
            .to_owned()
            .into_boxed_str(),
        );
    let (invoke, _, _) = check_transport(remote.to_owned());
    let installed = installed_set();
    let before = update_entry("vim", "9.2.1500_1");
    let mut store = store_with(&installed, Vec::new());
    store.replace_updates(vec![before.clone()]);
    let mut backend = InstalledBackendRust {
        store,
        snapshot: Some(Snapshot {
            updates: vec![before.clone()],
            ..store_snapshot(&installed)
        }),
        invoke,
        ..Default::default()
    };

    let status = backend.run_check(true, 1_700_000_000_000);

    assert_eq!(
        backend.store.pending_updates(),
        [before],
        "a failed check must not touch the list"
    );
    assert_eq!(status.key, "checkRepositoriesFailed");
    assert_ne!(status.key, "checkUpToDate");
    assert_eq!(
        backend.store.prefs.last_check_at, 0,
        "a failed check is not a successful one"
    );
    assert_eq!(
        backend.check_error_key.to_string(),
        "checkRepositoriesFailed",
        "the failure sentence is kept for the strip"
    );
    assert!(!backend.checking);
}

#[test]
fn an_unreachable_check_reports_offline_and_keeps_the_list() {
    let remote = concat!(
        r#"{"exitCode":0,"stdout":"","stderr":"#,
        r#""ERROR: failed to open repository: https://a/current: Input/output error\nERROR: failed to open repository: https://b/current: Input/output error\n","timedOut":false}"#
    );
    let (invoke, _, _) = check_transport(remote.to_owned());
    let installed = installed_set();
    let before = update_entry("vim", "9.2.1500_1");
    let mut store = store_with(&installed, Vec::new());
    store.replace_updates(vec![before.clone()]);
    store.set_pref_last_check_at(1_699_999_999_000);
    let mut backend = InstalledBackendRust {
        store,
        snapshot: Some(Snapshot {
            updates: vec![before.clone()],
            ..store_snapshot(&installed)
        }),
        invoke,
        ..Default::default()
    };

    let status = backend.run_check(true, 1_700_000_000_000);

    assert_eq!(
        backend.store.pending_updates(),
        [before],
        "an unreachable check must not touch the list"
    );
    assert_eq!(status.key, "checkOffline");
    assert_eq!(status.args, vec![String::from("1000")]);
    assert_eq!(
        backend.store.prefs.last_check_at, 1_699_999_999_000,
        "a failed check does not move the last successful check"
    );
    assert_eq!(
        backend.check_error_key.to_string(),
        "checkOffline",
        "the strip uses the offline sentence"
    );
    assert!(!backend.checking);
}

#[test]
fn an_unreachable_check_retries_once() {
    let calls = Arc::new(Mutex::new(0usize));
    let seen = calls.clone();
    let invoke: SharedInvoke = Arc::new(move |request: &str, _timeout: u32| {
        if request.contains("\"-L\"") {
            return ok_reply("  10 https://a/current (RSA signed)\n");
        }
        let mut count = seen.lock().expect("lock");
        *count += 1;
        if *count == 1 {
            exit_reply(
                0,
                "",
                "ERROR: failed to open repository: https://a/current: Input/output error\n",
            )
        } else {
            ok_reply("vim-9.2.2000_1 update x86_64 https://r/current 10 20\n")
        }
    });
    let installed = installed_set();
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, Vec::new()),
        snapshot: Some(store_snapshot(&installed)),
        invoke,
        ..Default::default()
    };

    let status = backend.run_check(true, 1_700_000_000_000);

    assert_eq!(*calls.lock().expect("lock"), 2, "one retry, no more");
    assert_eq!(status.key, "checkUpdatesFound");
    assert_eq!(backend.store.pending_updates().len(), 1);
}

#[test]
fn a_successful_check_replaces_the_list_and_stamps_the_time() {
    let remote = r#"{"exitCode":0,"stdout":"vim-9.2.2000_1 update x86_64 https://r/current 10 20\n","stderr":"","timedOut":false}"#;
    let (invoke, calls, seen) = check_transport(remote.to_owned());
    let installed = installed_set();
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, Vec::new()),
        snapshot: Some(store_snapshot(&installed)),
        invoke,
        ..Default::default()
    };

    let status = backend.run_check(true, 1_700_000_000_000);

    assert_eq!(*calls.lock().expect("lock"), 1);
    let request = seen.lock().expect("lock").clone();
    assert_eq!(request, r#"["xbps-install","-M","-un"]"#);
    assert_eq!(backend.store.pending_updates().len(), 1);
    assert_eq!(backend.store.pending_updates()[0].version, "9.2.2000_1");
    assert_eq!(backend.store.prefs.last_check_at, 1_700_000_000_000);
    assert_eq!(status.key, "checkUpdatesFound");
    assert_eq!(
        backend.check_error_key.to_string(),
        "",
        "a good check clears the error"
    );
}

#[test]
fn a_check_that_found_nothing_is_the_only_way_to_say_up_to_date() {
    let remote = r#"{"exitCode":0,"stdout":"","stderr":"","timedOut":false}"#;
    let (invoke, _, _) = check_transport(remote.to_owned());
    let installed = installed_set();
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, Vec::new()),
        snapshot: Some(store_snapshot(&installed)),
        invoke,
        ..Default::default()
    };

    let status = backend.run_check(true, 1_700_000_000_000);

    assert_eq!(status.key, "checkUpToDate");
    assert!(backend.store.pending_updates().is_empty());
    assert_eq!(backend.check_error_key.to_string(), "");
}

#[test]
fn a_manual_check_ignores_the_clock() {
    let remote = r#"{"exitCode":0,"stdout":"","stderr":"","timedOut":false}"#;
    let (invoke, calls, _) = check_transport(remote.to_owned());
    let installed = installed_set();
    let mut store = store_with(&installed, Vec::new());
    store.set_pref_last_check_at(1_699_999_999_000);
    let mut backend = InstalledBackendRust {
        store,
        snapshot: Some(store_snapshot(&installed)),
        invoke,
        ..Default::default()
    };

    backend.run_check(true, 1_699_999_999_500);

    assert_eq!(
        *calls.lock().expect("lock"),
        1,
        "a manual check runs though the last one is a moment old"
    );
}

#[test]
fn an_automatic_check_inside_the_gap_does_nothing() {
    let remote = r#"{"exitCode":0,"stdout":"","stderr":"","timedOut":false}"#;
    let (invoke, calls, _) = check_transport(remote.to_owned());
    let installed = installed_set();
    let mut store = store_with(&installed, Vec::new());
    store.set_pref_last_check_at(1_699_999_999_000);
    let mut backend = InstalledBackendRust {
        store,
        snapshot: Some(store_snapshot(&installed)),
        invoke,
        ..Default::default()
    };

    let status = backend.run_check(false, 1_699_999_999_500);

    assert_eq!(*calls.lock().expect("lock"), 0, "not due, so no process");
    assert_eq!(status.key, "", "a skipped check says nothing");
}

#[test]
fn an_automatic_check_offline_does_not_start_a_process() {
    let remote = r#"{"exitCode":0,"stdout":"","stderr":"","timedOut":false}"#;
    let (invoke, calls, _) = check_transport(remote.to_owned());
    let installed = installed_set();
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, Vec::new()),
        snapshot: Some(store_snapshot(&installed)),
        invoke,
        reachability: Arc::new(|| 1),
        ..Default::default()
    };

    let status = backend.run_check(false, 1_700_000_000_000);

    assert_eq!(*calls.lock().expect("lock"), 0, "offline: no xbps run");
    assert_eq!(status.key, "checkOffline");
    assert_eq!(backend.check_error_key.to_string(), "checkOffline");
}

#[test]
fn a_manual_check_offline_still_tries_the_network() {
    let remote = r#"{"exitCode":0,"stdout":"","stderr":"","timedOut":false}"#;
    let (invoke, calls, _) = check_transport(remote.to_owned());
    let installed = installed_set();
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, Vec::new()),
        snapshot: Some(store_snapshot(&installed)),
        invoke,
        reachability: Arc::new(|| 1),
        ..Default::default()
    };

    let status = backend.run_check(true, 1_700_000_000_000);

    assert_eq!(
        *calls.lock().expect("lock"),
        1,
        "the user asked, so xbps runs and its own answer decides"
    );
    assert_eq!(status.key, "checkUpToDate");
}

#[test]
fn an_unknown_reachability_lets_the_check_run() {
    let remote = r#"{"exitCode":0,"stdout":"","stderr":"","timedOut":false}"#;
    let (invoke, calls, _) = check_transport(remote.to_owned());
    let installed = installed_set();
    let mut backend = InstalledBackendRust {
        store: store_with(&installed, Vec::new()),
        snapshot: Some(store_snapshot(&installed)),
        invoke,
        reachability: Arc::new(|| -1),
        ..Default::default()
    };

    backend.run_check(false, 1_700_000_000_000);

    assert_eq!(
        *calls.lock().expect("lock"),
        1,
        "no backend is not the same as offline"
    );
}

/// Merge finish_read performs witout QObject.
fn apply_local_read(
    backend: &mut InstalledBackendRust,
    updates: Vec<UpdateEntry>,
    now: i64,
) -> bool {
    if !local_replaces(backend.updates_origin, now, AUTO_GAP_MS) {
        return false;
    }
    backend.store.replace_updates(updates.clone());
    if let Some(snapshot) = backend.snapshot.as_mut() {
        snapshot.updates = updates;
    }
    backend.updates_origin = UpdatesOrigin::Local;
    true
}

#[test]
fn a_local_read_does_not_replace_a_young_remote_list() {
    let installed = installed_set();
    let remote = update_entry("vim", "9.2.2000_1");
    let local = update_entry("vim", "9.2.1500_1");
    let mut store = store_with(&installed, Vec::new());
    store.replace_updates(vec![remote.clone()]);
    let mut backend = InstalledBackendRust {
        store,
        snapshot: Some(Snapshot {
            updates: vec![remote.clone()],
            ..store_snapshot(&installed)
        }),
        updates_origin: UpdatesOrigin::Remote {
            at: 1_700_000_000_000,
        },
        ..Default::default()
    };

    assert!(!apply_local_read(
        &mut backend,
        vec![local],
        1_700_000_060_000
    ));

    assert_eq!(
        backend.store.pending_updates(),
        [remote],
        "the fresh remote list survives a local read"
    );
}

#[test]
fn a_local_read_replaces_a_stale_remote_list() {
    let installed = installed_set();
    let remote = update_entry("vim", "9.2.2000_1");
    let local = update_entry("vim", "9.2.1500_1");
    let mut store = store_with(&installed, Vec::new());
    store.replace_updates(vec![remote.clone()]);
    let mut backend = InstalledBackendRust {
        store,
        snapshot: Some(Snapshot {
            updates: vec![remote],
            ..store_snapshot(&installed)
        }),
        updates_origin: UpdatesOrigin::Remote {
            at: 1_700_000_000_000,
        },
        ..Default::default()
    };

    assert!(apply_local_read(
        &mut backend,
        vec![local.clone()],
        1_700_000_900_000
    ));

    assert_eq!(
        backend.store.pending_updates(),
        std::slice::from_ref(&local)
    );
    assert_eq!(
        backend.updates_origin,
        UpdatesOrigin::Local,
        "the list is local now, so the next local read may replace it"
    );
}
