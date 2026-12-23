use super::*;
use kxbps_core::{InstallState, ListFilter};

/// One record as `xbps-query -l` printed it.
fn record(pkgver: &str, description: &str) -> InstalledPackage {
    let (name, version) = kxbps_core::split_pkgver(pkgver).expect("pkgver splits");
    InstalledPackage {
        name: name.to_owned(),
        version: version.to_owned(),
        pkgver: pkgver.to_owned(),
        state: InstallState::Installed,
        description: description.to_owned(),
    }
}

/// One repository hit in model form.
fn hit(name: &str, description: &str) -> SearchRow {
    SearchRow {
        name: name.to_owned(),
        version: String::from("1_1"),
        pkgver: format!("{name}-1_1"),
        description: description.to_owned(),
        tagged: None,
    }
}

#[test]
fn a_plain_word_is_answered_from_the_listing_and_regex_is_not() {
    assert!(is_plain_pattern("vim"));
    assert!(is_plain_pattern("kxbps-0.11"));
    assert!(is_plain_pattern("libreoffice calc"));
    assert!(
        !is_plain_pattern("lib.*dev"),
        "xbps reads the pattern as a regex, a substring match would differ"
    );
    assert!(!is_plain_pattern("^vim"));
    assert!(!is_plain_pattern(""));
}

#[test]
fn the_local_search_ranks_the_exact_name_first() {
    let listing = vec![
        hit("gvim", "graphical vim"),
        hit("vim", "Vi IMproved"),
        hit("vim-plug", "vim plugin manager"),
        hit("nano", "text editor"),
    ];
    let names: Vec<String> = local_search(&listing, "vim")
        .iter()
        .map(|row| row.name.clone())
        .collect();
    assert_eq!(names, ["vim", "vim-plug", "gvim"]);
    let by_description: Vec<String> = local_search(&listing, "editor")
        .iter()
        .map(|row| row.name.clone())
        .collect();
    assert_eq!(by_description, ["nano"], "a description match still counts");
    let by_description = local_search(&listing, "Vi IMproved");
    assert_eq!(by_description.len(), 1);
    assert_eq!(by_description[0].name, "vim");
}

/// One update as `xbps-install -un` printed it.
fn update(pkgver: &str) -> UpdateEntry {
    let (name, version) = kxbps_core::split_pkgver(pkgver).expect("pkgver splits");
    UpdateEntry {
        name: name.to_owned(),
        version: version.to_owned(),
        pkgver: pkgver.to_owned(),
        action: kxbps_core::XbpsAction::Update,
        arch: "x86_64".to_owned(),
        repository: "https://repo.example/current".to_owned(),
        installed_size: 1,
        download_size: 1,
    }
}

use kxbps_core::test_support::inst_held as inst;

/// Small installed set: vim and curl explicit,
/// bash and linux as dependencies.
fn installed() -> InstalledMap {
    [
        ("bash", inst("5.2.037_1", false, false)),
        ("curl", inst("8.16.0_1", true, false)),
        ("linux", inst("6.18.63_1", false, false)),
        ("vim", inst("9.2.1031_1", true, false)),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value))
    .collect()
}

fn records() -> Vec<InstalledPackage> {
    vec![
        record("bash-5.2.037_1", "The GNU Bourne Again Shell"),
        record("curl-8.16.0_1", "Command line tool for transferring data"),
        record("linux-6.18.63_1", "Linux kernel"),
        record("vim-9.2.1031_1", "Vi Improved"),
    ]
}

fn model() -> PackageModelRust {
    let mut model = PackageModelRust::default();
    install_records(&mut model, &installed(), records(), Vec::new(), Vec::new());
    model
}

fn install(
    model: &mut PackageModelRust,
    installed: &InstalledMap,
    updates: Vec<UpdateEntry>,
    orphans: Vec<String>,
) {
    install_records(model, installed, Vec::new(), updates, orphans);
}

fn install_records(
    model: &mut PackageModelRust,
    installed: &InstalledMap,
    records: Vec<InstalledPackage>,
    updates: Vec<UpdateEntry>,
    orphans: Vec<String>,
) {
    let (_, rows, _) = model.snapshot(records, installed.clone(), Vec::new(), updates, orphans);
    model.assign_rows(rows);
}

fn set_filter(model: &mut PackageModelRust, filter: &str) {
    model.filter = QString::from(filter);
    model.rebuild();
}

#[test]
fn an_empty_model_says_nothing_is_installed() {
    let model = PackageModelRust::default();
    assert_eq!(
        model.filter.to_string(),
        "installed",
        "the window opens on Installed"
    );
    assert_eq!(model.count, 0, "nothing is known to be installed yet");
    assert!(model.visible_names().is_empty());
}

#[test]
fn a_snapshot_replaces_the_rows_with_the_system_records() {
    let mut model = PackageModelRust::default();
    let (rows_changed, rows, _) =
        model.snapshot(records(), installed(), Vec::new(), Vec::new(), Vec::new());
    assert!(rows_changed, "the first read fills the list");
    model.assign_rows(rows);

    assert_eq!(model.count, 4);
    assert_eq!(model.visible_names(), vec!["bash", "curl", "linux", "vim"]);
    assert_eq!(model.name_of(&model.rows[1]), "curl");
}

#[test]
fn an_installed_row_shows_only_what_xbps_printed() {
    let model = model();
    let row = model
        .rows
        .iter()
        .position(|row| model.name_of(row) == "vim")
        .expect("vim is installed");
    let view = model.row_view(&model.rows[row]);
    assert_eq!(
        role_value(role::NAME, &view)
            .value::<QString>()
            .unwrap()
            .to_string(),
        "vim"
    );
    assert_eq!(
        role_value(role::VERSION, &view)
            .value::<QString>()
            .unwrap()
            .to_string(),
        "9.2.1031_1",
        "the installed version is the only one there is"
    );
    assert_eq!(
        role_value(role::SHORT, &view)
            .value::<QString>()
            .unwrap()
            .to_string(),
        "Vi Improved",
        "the record's description fills the short text"
    );
    assert!(role_value(role::EXPLICIT, &view).value::<bool>().unwrap());
    assert!(
        role_value(999, &view).type_name().is_empty(),
        "a role the model does not have is invalid, not invented"
    );
}

#[test]
fn installed_filter_lists_the_records() {
    let model = model();
    assert_eq!(model.rows.len(), 4);
    assert_eq!(model.count, 4);
    assert!(model.visible_names().contains(&"vim"));
}

#[test]
fn updates_filter_follows_the_reported_list() {
    let mut model = model();
    install(
        &mut model,
        &installed(),
        vec![update("linux-6.18.63_1"), update("curl-8.16.0_1")],
        Vec::new(),
    );
    set_filter(&mut model, "updates");
    assert_eq!(model.visible_names(), vec!["curl", "linux"]);
}

#[test]
fn a_hold_hides_its_update_immediately() {
    let mut model = model();
    install(
        &mut model,
        &installed(),
        vec![update("linux-6.18.63_1")],
        Vec::new(),
    );
    set_filter(&mut model, "updates");
    assert_eq!(model.visible_names(), vec!["linux"]);

    // Holdds are store state, not report state;
    // hide the row anyway.
    let mut held = installed();
    held.get_mut("linux").unwrap().held = true;
    let (_, rows, _) = model.store_state(held, Vec::new());
    model.assign_rows(rows);
    set_filter(&mut model, "updates");
    assert!(
        model.visible_names().is_empty(),
        "held packages are not updates"
    );
}

#[test]
fn orphans_filter_follows_the_reported_list() {
    let mut model = model();
    install(
        &mut model,
        &installed(),
        Vec::new(),
        vec!["curl".to_owned()],
    );
    set_filter(&mut model, "orphans");
    assert_eq!(model.visible_names(), vec!["curl"]);
}

#[test]
fn the_explicit_filter_shows_only_the_packages_installed_on_purpose() {
    let mut explicit = model();
    set_filter(&mut explicit, "explicit");
    let explicit_names: HashSet<String> = explicit
        .visible_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(explicit_names.len(), 2, "vim and curl are explicit");
    assert!(explicit_names.contains("vim"));
}

#[test]
fn an_orphan_that_is_still_installed_and_explicit_is_in_both_filters() {
    // Two filters ask different questions ("installed on
    // purpose", "nothing needs it"); both can match.
    let mut orphans = model();
    install(
        &mut orphans,
        &installed(),
        Vec::new(),
        vec!["curl".to_owned()],
    );
    set_filter(&mut orphans, "orphans");
    assert_eq!(orphans.visible_names(), vec!["curl"]);
    set_filter(&mut orphans, "explicit");
    assert!(orphans.visible_names().contains(&"curl"));
}

#[test]
fn an_orphan_xbps_no_longer_lists_is_not_a_row() {
    let mut orphans = model();
    let mut without_curl = installed();
    without_curl.remove("curl");
    install(
        &mut orphans,
        &without_curl,
        Vec::new(),
        vec!["curl".to_owned()],
    );
    set_filter(&mut orphans, "orphans");
    assert!(
        orphans.visible_names().is_empty(),
        "the rows are the installed set, not the orphan list"
    );
}

#[test]
fn queued_filter_follows_the_queue_map() {
    let mut model = model();
    set_filter(&mut model, "queued");
    assert_eq!(model.rows.len(), 0, "nothing is queued");

    model.queue.insert("vim".to_string(), QueueAction::Install);
    model.rebuild();
    assert_eq!(model.visible_names(), vec!["vim"]);
}

#[test]
fn rebuild_reports_no_change_when_the_visible_set_is_identical() {
    let mut model = model();
    set_filter(&mut model, "all");
    model.search = QString::from("vim");
    assert!(model.rebuild(), "first narrowing changes the rows");
    let before = model.rows.clone();

    // Same matches, diferent spelling: no model reset.
    model.search = QString::from("VIM");
    assert!(!model.rebuild(), "same visible set, no reset");
    assert_eq!(model.rows, before);
    assert_eq!(model.count, i32::try_from(before.len()).unwrap());

    model.search = QString::from("vim-spell");
    assert!(model.rebuild(), "a narrower query changes the rows");
    assert!(model.rows.len() < before.len());
}

#[test]
fn search_needle_is_case_insensitive() {
    let mut model = model();
    model.search = QString::from("Bourne");
    model.rebuild();
    assert_eq!(
        model.visible_names(),
        vec!["bash"],
        "matches the description"
    );

    model.search = QString::from("VIM");
    model.rebuild();
    assert_eq!(model.visible_names(), vec!["vim"], "matches the name");
}

#[test]
fn filter_names_match_the_core_enum() {
    // Guards against QML typos drifting from `ListFilter`.
    for (id, filter) in [
        (0, ListFilter::All),
        (1, ListFilter::Installed),
        (2, ListFilter::Updates),
        (3, ListFilter::Explicit),
        (4, ListFilter::Orphans),
        (5, ListFilter::Held),
        (6, ListFilter::Queued),
    ] {
        let json = serde_json::to_string(&filter).unwrap();
        let json = json.trim_matches('"');
        let mut model = model();
        set_filter(&mut model, json);
        assert_eq!(model.filter.to_string(), json, "filter {id} round-trips");
    }
}

#[test]
fn roles_cover_every_documented_name() {
    assert_eq!(ROLES.len(), 15);
    let names: Vec<&str> = ROLES.iter().map(|(_, name)| *name).collect();
    assert_eq!(
        names,
        vec![
            "name",
            "version",
            "short",
            "installedVersion",
            "explicit",
            "held",
            "queuedAction",
            "isUpdate",
            "updateVersion",
            "size",
            "sizeBytes",
            "updateSize",
            "updateSizeBytes",
            "download",
            "downloadBytes",
        ]
    );
}

#[test]
fn role_ids_start_at_user_role_and_are_unique() {
    // Qt owns 0-255 (`DisplayRole`, `EditRole`, `CheckStateRole`, …).
    let mut ids: Vec<i32> = ROLES.iter().map(|(id, _)| *id).collect();
    assert!(
        ids.iter().all(|id| *id >= 256),
        "ids must be >= Qt::UserRole"
    );
    ids.sort_unstable();
    let unique = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), unique, "role ids are unique");
    assert_eq!(role::NAME, 256);
}

#[test]
fn role_values_describe_a_row() {
    let model = model();
    let row = model
        .rows
        .iter()
        .position(|row| model.name_of(row) == "vim")
        .expect("vim is installed");
    let view = model.row_view(&model.rows[row]);
    assert!(role_value(role::EXPLICIT, &view).value::<bool>().unwrap());
    assert!(
        role_value(role::QUEUED_ACTION, &view)
            .value::<QString>()
            .unwrap()
            .is_empty()
    );
    assert!(!role_value(role::IS_UPDATE, &view).value::<bool>().unwrap());
    assert!(
        role_value(role::UPDATE_VERSION + 1, &view)
            .type_name()
            .is_empty(),
        "unknown role"
    );
}

/// Installed set plus `ark`, for store changes;
/// tests using it go through `store_state`.
fn installed_with_ark() -> InstalledMap {
    let mut installed = installed();
    installed.insert("ark".to_string(), inst("25.08.0_1", true, false));
    installed
}

#[test]
fn a_store_change_reports_only_the_rows_that_moved() {
    // Finished job, queue togggle: the store gains
    // one row; nothing else rebuilds.
    let mut model = model();
    set_filter(&mut model, "installed");
    assert_eq!(model.count, 4);

    let (rows_changed, rows, affected) = model.store_state(installed_with_ark(), Vec::new());
    assert!(rows_changed, "the installed filter gained a row");
    assert_eq!(rows.len(), 5);
    assert!(affected.is_empty(), "a reset does not need dataChanged");
}

#[test]
fn a_queue_change_only_reports_the_queued_row() {
    let mut model = model();
    set_filter(&mut model, "installed");
    let before = model.rows.clone();

    let queue = vec![QueueItem {
        name: "vim".into(),
        action: QueueAction::Install,
        source: None,
    }];
    let (rows_changed, rows, affected) = model.store_state(installed(), queue);
    assert!(!rows_changed, "the same records, so no reset");
    assert!(
        affected
            .iter()
            .all(|row| model.name_of(&before[*row as usize]) == "vim"),
        "only the queued row is reported"
    );
    assert_eq!(rows, before, "the visible set is unchanged");
}

#[test]
fn queue_snapshot_drives_the_queued_filter_and_role() {
    let mut model = model();
    set_filter(&mut model, "queued");
    assert_eq!(model.rows.len(), 0);

    // Wire format: `[{name, action}]`, not a map.
    let queue = vec![QueueItem {
        name: "vim".into(),
        action: QueueAction::Install,
        source: None,
    }];
    let (rows_changed, rows, _) = model.store_state(installed(), queue);
    assert!(rows_changed, "the queued filter gains a row");
    assert_eq!(rows.len(), 1);
    model.assign_rows(rows);
    assert_eq!(model.visible_names(), vec!["vim"]);

    let view = model.row_view(&model.rows[0]);
    assert_eq!(
        role_value(role::QUEUED_ACTION, &view)
            .value::<QString>()
            .unwrap()
            .to_string(),
        "install"
    );
}

#[test]
fn ranges_group_consecutive_rows() {
    assert_eq!(ranges(&[]), Vec::new());
    assert_eq!(ranges(&[3]), vec![(3, 3)]);
    assert_eq!(ranges(&[1, 2, 3, 7, 9, 10]), vec![(1, 3), (7, 7), (9, 10)]);
}

/// Size maps a snapshot carries: installed sizes,
/// repository unpacked sizes, repository arcive sizes.
fn sizes() -> (
    HashMap<String, u64>,
    HashMap<String, u64>,
    HashMap<String, u64>,
) {
    let map = |pairs: [(&str, u64); 4]| -> HashMap<String, u64> {
        pairs
            .into_iter()
            .map(|(name, bytes)| (name.to_owned(), bytes))
            .collect()
    };
    (
        map([
            ("bash", 9_000_000),
            ("curl", 1_200_000),
            ("linux", 500_000_000),
            ("vim", 2_200_000),
        ]),
        map([
            ("bash", 9_100_000),
            ("curl", 1_300_000),
            ("linux", 510_000_000),
            ("vim", 1_800_000),
        ]),
        map([
            ("bash", 2_000_000),
            ("curl", 300_000),
            ("linux", 150_000_000),
            ("vim", 1_700_000),
        ]),
    )
}

fn model_with_sizes(updates: Vec<UpdateEntry>) -> PackageModelRust {
    let (installed_sizes, repo_installed, repo_download) = sizes();
    let mut model = PackageModelRust::default();
    model.set_sizes(installed_sizes, repo_installed, repo_download);
    install_records(&mut model, &installed(), records(), updates, Vec::new());
    model
}

fn string_of(variant: QVariant) -> Option<String> {
    variant.value::<QString>().map(|text| text.to_string())
}

fn bytes_of(variant: QVariant) -> Option<u64> {
    variant.value::<u64>()
}

fn size_roles(model: &PackageModelRust, name: &str) -> [QVariant; 6] {
    let row = model
        .rows
        .iter()
        .find(|row| model.name_of(row) == name)
        .unwrap_or_else(|| panic!("{name} is not visible"));
    let view = model.row_view(row);
    [
        role_value(role::SIZE, &view),
        role_value(role::SIZE_BYTES, &view),
        role_value(role::UPDATE_SIZE, &view),
        role_value(role::UPDATE_SIZE_BYTES, &view),
        role_value(role::DOWNLOAD, &view),
        role_value(role::DOWNLOAD_BYTES, &view),
    ]
}

#[test]
fn an_installed_row_shows_the_installed_size() {
    let model = model_with_sizes(Vec::new());
    let [
        size,
        size_bytes,
        update,
        update_bytes,
        download,
        download_bytes,
    ] = size_roles(&model, "vim");
    assert_eq!(string_of(size).as_deref(), Some("2.1 MiB"));
    assert_eq!(bytes_of(size_bytes), Some(2_200_000));
    assert_eq!(string_of(update), None, "no update, no new size");
    assert_eq!(bytes_of(update_bytes), None);
    assert_eq!(
        string_of(download).as_deref(),
        Some("1.6 MiB"),
        "the repository archive size is what a queued install would fetch"
    );
    assert_eq!(bytes_of(download_bytes), Some(1_700_000));
}

#[test]
fn an_update_row_shows_the_new_size_and_the_exact_download() {
    // Exact dry-run sizes win over rounded repository
    // metadata; the index printed a humanised value.
    let mut update = update("linux-6.19.0_1");
    update.installed_size = 600_000_000;
    update.download_size = 160_000_000;
    let model = model_with_sizes(vec![update]);
    let [
        size,
        size_bytes,
        update_size,
        update_bytes,
        download,
        download_bytes,
    ] = size_roles(&model, "linux");
    assert_eq!(
        string_of(size).as_deref(),
        Some("476.8 MiB"),
        "the version the user has keeps its installed size"
    );
    assert_eq!(bytes_of(size_bytes), Some(500_000_000));
    assert_eq!(
        string_of(update_size).as_deref(),
        Some("572.2 MiB"),
        "the new version's unpacked size"
    );
    assert_eq!(bytes_of(update_bytes), Some(600_000_000));
    assert_eq!(string_of(download).as_deref(), Some("152.6 MiB"));
    assert_eq!(bytes_of(download_bytes), Some(160_000_000));
}

#[test]
fn sorting_uses_the_size_the_column_shows() {
    // Update rows sort by the new size:
    // curl: 1.2 MB installed, 700 MB updated.
    let mut update = update("curl-8.17.0_1");
    update.installed_size = 700_000_000;
    update.download_size = 200_000_000;
    let mut model = model_with_sizes(vec![update]);
    set_filter(&mut model, "all");
    model.set_sort("size", true);
    assert_eq!(
        model.visible_names(),
        vec!["curl", "linux", "bash", "vim"],
        "the update's new size is the sort key, not the installed one"
    );
}

#[test]
fn a_row_without_a_size_reports_nothing_rather_than_zero() {
    let (installed_sizes, repo_installed, repo_download) = sizes();
    let mut model = PackageModelRust::default();
    // `curl` mssing from all three size maps;
    // the row stays, its sizes unknown.
    let without = |map: HashMap<String, u64>| {
        map.into_iter()
            .filter(|(name, _)| name != "curl")
            .collect::<HashMap<_, _>>()
    };
    model.set_sizes(
        without(installed_sizes),
        without(repo_installed),
        without(repo_download),
    );
    install_records(&mut model, &installed(), records(), Vec::new(), Vec::new());

    let [
        size,
        size_bytes,
        _update,
        _update_bytes,
        download,
        download_bytes,
    ] = size_roles(&model, "curl");
    assert_eq!(string_of(size), None, "no size is not zero bytes");
    assert_eq!(bytes_of(size_bytes), None);
    assert_eq!(string_of(download), None);
    assert_eq!(bytes_of(download_bytes), None);
}

#[test]
fn sorting_by_size_orders_the_whole_list_before_the_filter() {
    let mut model = model_with_sizes(Vec::new());
    set_filter(&mut model, "all");
    model.set_sort("size", false);
    assert_eq!(
        model.visible_names(),
        vec!["curl", "vim", "bash", "linux"],
        "ascending by installed bytes"
    );

    model.set_sort("size", true);
    assert_eq!(
        model.visible_names(),
        vec!["linux", "bash", "vim", "curl"],
        "descending by installed bytes"
    );

    // Order is the snapshot's; a search keeps
    // the relative order of its rows.
    model.search = QString::from("i");
    model.rebuild();
    assert_eq!(model.visible_names(), vec!["linux", "bash", "vim", "curl"]);

    model.set_sort("name", false);
    assert_eq!(model.visible_names(), vec!["bash", "curl", "linux", "vim"]);
    model.set_sort("name", true);
    assert_eq!(
        model.visible_names(),
        vec!["vim", "linux", "curl", "bash"],
        "the name order reverses too"
    );
}

#[test]
fn sorting_by_size_before_filtering_is_not_a_visible_rows_sort() {
    // `ark` sorts last by name; a visible-only
    // sort after filtering would leave it there.
    let (mut installed_sizes, repo_installed, repo_download) = sizes();
    installed_sizes.insert("ark".to_owned(), 5_000_000);
    let mut model = PackageModelRust::default();
    model.set_sizes(installed_sizes, repo_installed, repo_download);
    let with_ark: InstalledMap = installed()
        .into_iter()
        .chain([("ark".to_owned(), inst("25.08.0_1", true, false))])
        .collect();
    let mut records = records();
    records.push(record("ark-25.08.0_1", "Archives"));
    install_records(&mut model, &with_ark, records, Vec::new(), Vec::new());
    set_filter(&mut model, "all");

    model.set_sort("size", false);
    assert_eq!(
        model.visible_names(),
        vec!["curl", "vim", "ark", "bash", "linux"],
        "the whole snapshot is ordered by size"
    );

    model.search = QString::from("ar");
    model.rebuild();
    assert_eq!(
        model.visible_names(),
        vec!["ark"],
        "a filter keeps the full-list order of the rows it kept"
    );
}

#[test]
fn a_row_without_a_size_sorts_last_in_both_directions() {
    let (installed_sizes, repo_installed, repo_download) = sizes();
    let mut model = PackageModelRust::default();
    model.set_sizes(
        installed_sizes
            .into_iter()
            .filter(|(name, _)| name != "bash")
            .collect(),
        repo_installed,
        repo_download,
    );
    install_records(&mut model, &installed(), records(), Vec::new(), Vec::new());
    set_filter(&mut model, "all");

    model.set_sort("size", false);
    assert_eq!(
        model.visible_names(),
        vec!["curl", "vim", "linux", "bash"],
        "an unknown size is last when ascending"
    );
    model.set_sort("size", true);
    assert_eq!(
        model.visible_names(),
        vec!["linux", "vim", "curl", "bash"],
        "and still last when descending"
    );
}

/// 1340 records, names sorted, two-word descriptions,
/// this machine's set, for timing real paths.
fn scale_records(n: usize) -> Vec<InstalledPackage> {
    (0..n)
        .map(|i| {
            record(
                &format!("pkg{i:04}-1.{i}_1"),
                &format!("Package number {i}"),
            )
        })
        .collect()
}

fn scale_installed(n: usize) -> InstalledMap {
    (0..n)
        .map(|i| (format!("pkg{i:04}"), inst("1.0_1", true, false)))
        .collect()
}

/// A model over `n` synthetic packages, name-sorted.
fn scale_model(n: usize) -> PackageModelRust {
    let mut model = PackageModelRust::default();
    install_records(
        &mut model,
        &scale_installed(n),
        scale_records(n),
        Vec::new(),
        Vec::new(),
    );
    model
}

#[test]
fn name_order_is_the_snapshot_order_reversed_for_descending() {
    // Records arrive name-sorted; ascending sorts nothing again.
    // descending reverses.
    let mut model = scale_model(1340);
    let sorted = {
        let mut names: Vec<String> = model
            .snapshot
            .iter()
            .map(|record| record.name.clone())
            .collect();
        names.sort();
        names
    };

    model.set_sort("name", false);
    assert_eq!(
        model.visible_names(),
        sorted,
        "ascending is the record order"
    );

    model.set_sort("name", true);
    let mut reversed = sorted.clone();
    reversed.reverse();
    assert_eq!(model.visible_names(), reversed, "descending is its reverse");
}

#[test]
fn a_store_change_refreshes_the_cached_lowercase_text() {
    // A stale cache would match a description
    // the record dropped; old text must stop.
    let mut model = model();
    set_filter(&mut model, "all");
    model.search = QString::from("bourne");
    model.rebuild();
    assert_eq!(model.visible_names(), vec!["bash"], "matches the old text");

    let mut changed = records();
    changed[0].description = String::from("A different shell entirely");
    let (_, rows, _) = model.snapshot(changed, installed(), Vec::new(), Vec::new(), Vec::new());
    model.assign_rows(rows);

    assert!(
        model.visible_names().is_empty(),
        "the previous description no longer matches"
    );
    model.search = QString::from("DIFFERENT");
    model.rebuild();
    assert_eq!(
        model.visible_names(),
        vec!["bash"],
        "the new description matches case-insensitively"
    );
}

#[test]
fn the_lowercase_cache_tracks_the_records_it_was_built_from() {
    // Cache is indexed like `snapshot`; every change
    // must rebuild it, or rows read wrong.
    let mut model = scale_model(3);
    set_filter(&mut model, "all");
    model.search = QString::from("package number 1");
    model.rebuild();
    assert_eq!(
        model.visible_names(),
        vec!["pkg0001"],
        "the description cache belongs to the record at the same index"
    );

    let mut renamed = scale_records(3);
    renamed[0].name = String::from("bas");
    let (_, rows, _) = model.snapshot(
        renamed,
        scale_installed(3),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    model.assign_rows(rows);
    model.search = QString::from("bas");
    model.rebuild();
    assert_eq!(
        model.visible_names(),
        vec!["bas"],
        "the name cache follows the renamed record"
    );
    model.search = QString::from("pkg0000");
    model.rebuild();
    assert!(
        model.visible_names().is_empty(),
        "the record stopped matching its previous name"
    );
}

#[test]
fn scale_search_timing_is_a_smoke_bound_not_a_budget() {
    // Smoke bound only: loaded machines must pass.
    // Numbers are printed; nothing asserts their size.
    use std::time::Instant;

    let mut model = scale_model(1340);
    set_filter(&mut model, "all");
    let mut per_call: Vec<f64> = Vec::with_capacity(30);
    for _ in 0..30 {
        let start = Instant::now();
        model.search = QString::from("Number 12");
        model.rebuild();
        per_call.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    assert!(
        !model.visible_names().is_empty(),
        "the needle matches rows: 12, 120-129, 1200-1299 minus the filter"
    );
    per_call.sort_by(|left, right| left.total_cmp(right));
    let min = per_call[0];
    let median = per_call[per_call.len() / 2];
    let max = per_call[per_call.len() - 1];
    eprintln!("scale_search_timing: min {min:.3} ms, median {median:.3} ms, max {max:.3} ms");
    assert!(
        max < 200.0,
        "smoke bound (not a performance requirement): {max:.3} ms"
    );
}

fn search_hit(name: &str, version: &str, installed: bool) -> kxbps_core::SearchHit {
    kxbps_core::SearchHit {
        installed,
        name: name.to_owned(),
        version: version.to_owned(),
        pkgver: kxbps_core::xbps::pkgver(name, version),
        description: format!("{name} description"),
    }
}

#[test]
fn a_non_empty_search_asks_for_repository_hits_on_every_filter() {
    // Search is one box for all tabs:
    // typing asks xbps about the repositories.
    for filter in ["installed", "all", "updates", "queued", "held", "orphans"] {
        let mut model = model();
        set_filter(&mut model, filter);
        let asked = model.set_search_and_report("vim");
        assert_eq!(
            asked.as_deref(),
            Some("vim"),
            "filter {filter}: a non-empty search asks the repositories"
        );
    }
}

#[test]
fn a_pattern_already_asked_for_is_not_asked_again() {
    let mut model = model();
    assert_eq!(model.set_search_and_report("vim").as_deref(), Some("vim"));
    model.apply_search_results(&[search_hit("vim", "9.2.1031_1", false)], "", &[]);
    assert_eq!(
        model.set_search_and_report("vim"),
        None,
        "the same pattern is the answer already on screen"
    );
    assert_eq!(
        model.set_search_and_report(" VIM "),
        None,
        "padding and case are not a new question"
    );
    assert_eq!(
        model.set_search_and_report("vim-"),
        Some("vim-".to_owned()),
        "a longer pattern is a new question"
    );
}

#[test]
fn a_snapshot_after_the_listing_answer_keeps_the_hit_count() {
    let mut model = model();
    set_filter(&mut model, "all");
    model.apply_search_results(
        &[
            search_hit("ark", "25.08.0_1", false),
            search_hit("vim", "9.2.1031_1", true),
        ],
        "",
        &[],
    );
    assert_eq!(model.count, 2);

    // Starrtup read lands after the listing; count
    // what the view shows, not filter rows.
    install_records(&mut model, &installed(), records(), Vec::new(), Vec::new());
    assert_eq!(model.count, 2, "the answer is still on screen");
    assert_eq!(model.visible_names(), ["ark", "vim"]);
}

#[test]
fn a_listing_answer_clears_the_loading_mark_and_sets_the_count() {
    // `searchLoading` is set before the listing read;
    // the only thing that clears it.
    let mut model = model();
    set_filter(&mut model, "all");
    model.search_loading = true;
    model.apply_search_results(
        &[
            search_hit("ark", "25.08.0_1", false),
            search_hit("vim", "9.2.1031_1", true),
            search_hit("bash", "5.3_2", true),
        ],
        "",
        &[],
    );
    assert_eq!(model.count, 3, "the count is the size of the answer");
    assert!(
        !model.search_loading,
        "the page stops loading when the answer lands"
    );
    assert!(model.search_results_active(), "the hits are the rows");
    assert_eq!(model.search_error_key(), "", "a good read reports no error");
}

#[test]
fn an_answer_under_installed_with_an_empty_search_is_dropped_and_settles() {
    // Read for an outdated page: applying it
    // would show repository rows the filter hides.
    let mut model = model();
    set_filter(&mut model, "installed");
    let before: Vec<String> = model
        .visible_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    model.search_loading = true;
    model.apply_search_results(&[search_hit("vim", "9.2.1031_1", false)], "", &[]);
    assert!(
        !model.search_results_active(),
        "a stale answer does not become the rows"
    );
    assert!(!model.search_loading, "dropping an answer settles the page");
    let after: Vec<String> = model
        .visible_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(after, before, "the installed rows stay as they were");
}

#[test]
fn available_asks_for_the_listing_every_time_the_page_is_entered() {
    // Backend may answer from cache, but every
    // entry asks, and loading marks that request.
    let mut model = model();
    assert_eq!(
        model.set_filter_and_report("all"),
        Some(String::new()),
        "entering Available asks for the whole repository"
    );
    assert!(
        model.search_loading,
        "loading is set together with the request"
    );
    model.apply_search_results(&[search_hit("vim", "9.2.1031_1", false)], "", &[]);
    assert_eq!(model.count, 1);
    assert!(!model.search_loading, "the answer settles the page");

    assert_eq!(
        model.set_filter_and_report("installed"),
        None,
        "a filter that shows the installed set reads nothing"
    );
    assert!(!model.search_loading, "no request means no loading mark");

    assert_eq!(
        model.set_filter_and_report("all"),
        Some(String::new()),
        "a second entry still asks; the answer may come from the cache"
    );
    assert_eq!(
        listing_read_on_filter("all", "   "),
        Some(String::new()),
        "a field of blanks is still the whole repository"
    );
    assert_eq!(listing_read_on_filter("all", "vim"), None);
    assert_eq!(listing_read_on_filter("orphans", ""), None);
    assert!(accepts_search_answer("all", ""));
    assert!(accepts_search_answer("all", "vim"));
    assert!(accepts_search_answer("installed", "vim"));
    assert!(!accepts_search_answer("installed", ""));
    assert!(!accepts_search_answer("updates", ""));
}

#[test]
fn an_empty_search_restores_the_filters_rows_without_reading_xbps() {
    let mut model = model();
    set_filter(&mut model, "installed");
    let installed_rows: Vec<String> = model
        .visible_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    model.set_search_and_report("vim");
    model.apply_search_results(&[search_hit("vim", "9.2.1031_1", true)], "", &[]);
    assert_eq!(
        model.visible_names(),
        vec!["vim"],
        "the hit replaces the list"
    );
    let asked = model.set_search_and_report("");
    assert_eq!(asked, None, "an empty field asks xbps nothing");
    assert_eq!(
        model.visible_names(),
        installed_rows,
        "the filter's own rows come back from the snapshot"
    );
    assert!(
        !model.search_results_active(),
        "the search state is gone with the pattern"
    );
}

#[test]
fn an_empty_search_on_available_asks_for_the_whole_repository_listing() {
    // Available lists repositories; an empty box there
    // means everything, a read of its own.
    let mut model = model();
    set_filter(&mut model, "all");
    assert_eq!(
        model.set_search_and_report(""),
        Some(String::new()),
        "the empty pattern is the repository listing"
    );

    // Other filters keep rows and read nothing.
    set_filter(&mut model, "installed");
    assert_eq!(model.set_search_and_report(""), None);
}

#[test]
fn search_hit_rows_are_the_ranked_repository_answer_not_the_installed_set() {
    let mut model = model();
    set_filter(&mut model, "all");
    model.set_search_and_report("vim");
    // Available reads repositories, so all hits count.
    model.apply_search_results(
        &[
            search_hit("vim", "9.2.1031_1", false),
            search_hit("vimb", "4.0.0_1", false),
            search_hit("bash", "5.3_2", true),
        ],
        "",
        &[],
    );
    // Backend order: ranking happens before it arrives.
    assert_eq!(model.visible_names(), vec!["vim", "vimb", "bash"]);
    assert_eq!(model.count, 3);
}

#[test]
fn a_search_hit_row_reports_its_own_installed_state() {
    let mut model = model();
    model.set_search_and_report("vim");
    model.apply_search_results(
        &[
            search_hit("bash", "5.3_2", false),
            search_hit("curl", "8.16.0_1", true),
        ],
        "",
        &[],
    );
    let rows = model.search_row_fingerprints();
    assert_eq!(
        rows,
        vec![
            ("bash".to_owned(), false, "5.3_2".to_owned()),
            ("curl".to_owned(), true, "8.16.0_1".to_owned()),
        ],
        "the hit's own tag decides installed, not the snapshot"
    );
}

#[test]
fn a_search_failure_shows_no_rows_and_keeps_the_pattern() {
    let mut model = model();
    model.set_search_and_report("vim");
    model.apply_search_results(&[], "errorXbpsExit", &["xbps-query", "2", "broken"]);
    assert_eq!(model.count, 0, "a failed search invents no row");
    assert_eq!(model.search_error_key(), "errorXbpsExit");
    assert!(
        model.search_results_active(),
        "the field still holds the pattern"
    );
}

#[test]
fn a_queue_change_moves_a_search_hit_row_without_a_new_read() {
    let mut model = model();
    model.set_search_and_report("retext");
    model.apply_search_results(&[search_hit("retext", "8.0.2_1", true)], "", &[]);
    // Row shows a plan's state: same hits
    // read again against the live queue.
    model.store_state(
        InstalledMap::new(),
        vec![QueueItem {
            name: "retext".into(),
            action: QueueAction::Install,
            source: None,
        }],
    );
    model.refresh_search_rows();
    assert_eq!(model.search_row_actions(), vec!["install".to_owned()]);
}

#[test]
fn a_local_search_answer_respects_the_filter() {
    // The filter applies to local listing too;
    // without it, Installed showed repository-only packages.
    let mut model = model();
    set_filter(&mut model, "installed");
    model.listing = Some(vec![
        SearchRow::of(&search_hit("gimp", "3.2.8_2", false)),
        SearchRow::of(&search_hit("vim", "9.2.1031_1", true)),
    ]);
    assert!(
        !model.apply_local_search("gimp"),
        "a hit the filter hides must not answer"
    );
    assert!(model.active_search.is_none());
    assert!(model.apply_local_search("vim"));
    assert_eq!(model.visible_names(), vec!["vim"]);
}

#[test]
fn installed_filter_plus_a_search_returns_only_installed_hits() {
    // One search box; the filter still applies:
    // Installled hides an uninstalled repository hit.
    let mut model = model();
    set_filter(&mut model, "installed");
    model.set_search_and_report("vim");
    model.apply_search_results(
        &[
            search_hit("vim", "9.2.1031_1", true),
            search_hit("vimb", "4.0.0_1", false),
        ],
        "",
        &[],
    );
    assert_eq!(model.visible_names(), vec!["vim"]);
    assert_eq!(model.count, 1);
}

#[test]
fn updates_filter_plus_a_search_returns_only_updatable_hits() {
    let mut model = model();
    install(
        &mut model,
        &installed(),
        vec![update("vim-9.2.1031_1")],
        Vec::new(),
    );
    set_filter(&mut model, "updates");
    model.set_search_and_report("vim");
    model.apply_search_results(
        &[
            search_hit("vim", "9.2.1031_1", true),
            search_hit("vimb", "4.0.0_1", true),
        ],
        "",
        &[],
    );
    assert_eq!(model.visible_names(), vec!["vim"]);
}

#[test]
fn explicit_filter_plus_a_search_returns_only_explicit_hits() {
    let mut model = model();
    set_filter(&mut model, "explicit");
    model.set_search_and_report("vim");
    model.apply_search_results(
        &[
            search_hit("vim", "9.2.1031_1", true),
            search_hit("bash", "5.3_2", true),
        ],
        "",
        &[],
    );
    assert_eq!(model.visible_names(), vec!["vim"]);
}

#[test]
fn held_filter_plus_a_search_returns_only_held_hits() {
    let mut model = model();
    let mut held_installed = installed();
    held_installed.get_mut("vim").unwrap().held = true;
    install(&mut model, &held_installed, Vec::new(), Vec::new());
    set_filter(&mut model, "held");
    model.set_search_and_report("vim");
    model.apply_search_results(
        &[
            search_hit("vim", "9.2.1031_1", true),
            search_hit("bash", "5.3_2", true),
        ],
        "",
        &[],
    );
    assert_eq!(model.visible_names(), vec!["vim"]);
}

#[test]
fn orphans_filter_plus_a_search_returns_only_orphan_hits() {
    let mut model = model();
    install(&mut model, &installed(), Vec::new(), vec!["vim".to_owned()]);
    set_filter(&mut model, "orphans");
    model.set_search_and_report("vim");
    model.apply_search_results(
        &[
            search_hit("vim", "9.2.1031_1", true),
            search_hit("bash", "5.3_2", true),
        ],
        "",
        &[],
    );
    assert_eq!(model.visible_names(), vec!["vim"]);
}

#[test]
fn queued_filter_plus_a_search_returns_only_queued_hits() {
    let mut model = model();
    model.queue.insert("vim".to_string(), QueueAction::Install);
    set_filter(&mut model, "queued");
    model.set_search_and_report("vim");
    model.apply_search_results(
        &[
            search_hit("vim", "9.2.1031_1", true),
            search_hit("vimb", "4.0.0_1", true),
        ],
        "",
        &[],
    );
    assert_eq!(model.visible_names(), vec!["vim"]);
}

#[test]
fn the_all_filter_keeps_every_hit() {
    let mut model = model();
    set_filter(&mut model, "all");
    model.set_search_and_report("vim");
    model.apply_search_results(
        &[
            search_hit("vim", "9.2.1031_1", false),
            search_hit("vimb", "4.0.0_1", false),
            search_hit("bash", "5.3_2", true),
        ],
        "",
        &[],
    );
    assert_eq!(model.visible_names(), vec!["vim", "vimb", "bash"]);
}

#[test]
fn a_zero_byte_size_reports_an_empty_field() {
    let (mut installed_sizes, repo_installed, repo_download) = sizes();
    installed_sizes.insert("vim".to_owned(), 0);
    let mut model = PackageModelRust::default();
    model.set_sizes(installed_sizes, repo_installed, repo_download);
    install_records(&mut model, &installed(), records(), Vec::new(), Vec::new());

    let [
        size,
        size_bytes,
        update,
        update_bytes,
        download,
        download_bytes,
    ] = size_roles(&model, "vim");
    assert_eq!(
        string_of(size).as_deref(),
        Some(""),
        "a zero size is an empty field, never `0 B`"
    );
    assert_eq!(bytes_of(size_bytes), Some(0));
    assert_eq!(string_of(update), None, "no update, no new size");
    assert_eq!(bytes_of(update_bytes), None);
    assert_eq!(
        string_of(download).as_deref(),
        Some("1.6 MiB"),
        "the repository archive size is what a queued install would fetch"
    );
    assert_eq!(bytes_of(download_bytes), Some(1_700_000));
}
