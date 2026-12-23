use super::*;

use std::sync::Arc;

use kxbps_core::test_support::TempDir;

use crate::package_model::format_size;
use crate::xbps_snapshot::SharedInvoke;

fn reply(stdout: &str, stderr: &str, code: i32) -> String {
    serde_json::json!({
        "exitCode": code,
        "stdout": stdout,
        "stderr": stderr,
        "timedOut": false,
    })
    .to_string()
}

fn removed(name: &str) -> String {
    format!("Removed {name} from cachedir (obsolete)\n")
}

/// Answer two dry runs from the lists.
fn stub(outdated: &str, uninstalled: &str) -> SharedInvoke {
    let outdated = outdated.to_owned();
    let uninstalled = uninstalled.to_owned();
    Arc::new(move |request: &str, _: u32| {
        let argv: Vec<String> = serde_json::from_str(request).expect("argv decodes");
        let deep = argv.iter().filter(|arg| *arg == "-O").count() == 2;
        reply(if deep { &uninstalled } else { &outdated }, "", 0)
    })
}

fn file(dir: &Path, name: &str, len: usize) {
    std::fs::write(dir.join(name), vec![0u8; len]).expect("fixture");
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(path, text).expect("fixture");
}

#[test]
fn an_empty_cache_measures_zero() {
    let dir = TempDir::new("cache-empty");
    let sizes = scan(dir.path(), &*stub("", "")).expect("measures");
    assert_eq!(sizes.total, 0);
    assert_eq!(sizes.outdated, 0);
    assert_eq!(sizes.uninstalled, 0);
}

#[test]
fn a_missing_directory_is_an_error() {
    let dir = TempDir::new("cache-missing");
    let missing = dir.path().join("gone");
    assert_eq!(
        scan(&missing, &*stub("", "")),
        Err(CacheError::Missing(missing))
    );
}

#[test]
fn current_archives_are_not_reclaimable() {
    let dir = TempDir::new("cache-current");
    file(dir.path(), "vim-9.2.1031_1.x86_64.xbps", 100);
    let sizes = scan(dir.path(), &*stub("", "")).expect("measures");
    assert_eq!(sizes.total, 100);
    assert_eq!(sizes.outdated, 0);
    assert_eq!(sizes.uninstalled, 0);
}

#[test]
fn outdated_archives_include_their_signatures() {
    let dir = TempDir::new("cache-outdated");
    file(dir.path(), "old-1.0_1.x86_64.xbps", 100);
    file(dir.path(), "old-1.0_1.x86_64.xbps.sig2", 10);
    let sizes = scan(dir.path(), &*stub(&removed("old-1.0_1.x86_64.xbps"), "")).expect("measures");
    assert_eq!(sizes.total, 110);
    assert_eq!(sizes.outdated, 110);
    assert_eq!(sizes.uninstalled, 0);
}

#[test]
fn uninstalled_archives_are_measured_separately() {
    let dir = TempDir::new("cache-uninstalled");
    file(dir.path(), "new-2.0_1.noarch.xbps", 200);
    let sizes = scan(dir.path(), &*stub("", &removed("new-2.0_1.noarch.xbps"))).expect("measures");
    assert_eq!(sizes.uninstalled, 200);
    assert_eq!(sizes.outdated, 0);
}

#[test]
fn unrelated_files_count_only_in_the_total() {
    let dir = TempDir::new("cache-unrelated");
    file(dir.path(), "notes.txt", 50);
    file(dir.path(), "vim-9.2.1031_1.x86_64.xbps", 100);
    let sizes = scan(dir.path(), &*stub("", "")).expect("measures");
    assert_eq!(sizes.total, 150);
    assert_eq!(sizes.outdated, 0);
    assert_eq!(sizes.uninstalled, 0);
}

#[test]
fn a_candidate_missing_from_the_listing_is_an_error() {
    let dir = TempDir::new("cache-race");
    let error = scan(dir.path(), &*stub(&removed("gone-1_1.x86_64.xbps"), ""))
        .expect_err("the file is gone");
    assert_eq!(
        error,
        CacheError::Changed(String::from("gone-1_1.x86_64.xbps"))
    );
}

#[test]
fn an_unexpected_line_is_an_error() {
    let dir = TempDir::new("cache-line");
    let error = scan(dir.path(), &*stub("something else\n", "")).expect_err("unknown line");
    assert_eq!(error, CacheError::Output(String::from("something else")));
}

#[test]
fn a_failed_command_is_an_error() {
    let dir = TempDir::new("cache-failed");
    let invoke: SharedInvoke = Arc::new(|_: &str, _: u32| reply("", "boom", 2));
    let error = scan(dir.path(), &*invoke).expect_err("failed dry run");
    assert!(matches!(error, CacheError::Xbps { .. }));
}

#[test]
fn a_warning_on_stderr_is_an_error() {
    let dir = TempDir::new("cache-warning");
    let invoke: SharedInvoke =
        Arc::new(|_: &str, _: u32| reply("", "Failed to checksum `x': Input/output error", 0));
    let error = scan(dir.path(), &*invoke).expect_err("partial scan");
    assert!(matches!(error, CacheError::Xbps { .. }));
}

#[test]
fn a_symlink_counts_its_own_size() {
    let dir = TempDir::new("cache-link");
    let target = dir.path().join("target.bin");
    std::fs::write(&target, vec![0u8; 1000]).expect("target");
    let link = dir.path().join("link-1_1.x86_64.xbps");
    std::os::unix::fs::symlink(&target, &link).expect("symlink");
    let link_len = std::fs::symlink_metadata(&link).expect("meta").len();
    let sizes = scan(dir.path(), &*stub(&removed("link-1_1.x86_64.xbps"), "")).expect("measures");
    assert_eq!(sizes.outdated, link_len);
    assert!(sizes.outdated < 1000, "the target is not followed");
}

#[test]
fn an_unreadable_directory_is_an_error() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new("cache-unreadable");
    let path = dir.path().to_path_buf();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let result = scan(&path, &*stub("", ""));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("restore");
    assert!(matches!(result, Err(CacheError::Read { .. })), "{result:?}");
}

#[test]
fn size_formatting_has_the_documented_units() {
    assert_eq!(format_size(0), "0 B");
    assert_eq!(format_size(999_999), "977 KiB");
    assert_eq!(format_size(1_073_741_824), "1.00 GiB");
}

#[test]
fn the_dry_run_argv_matches_the_privileged_one() {
    assert_eq!(cache_dry_argv(false), ["xbps-remove", "-O", "-n"]);
    assert_eq!(cache_dry_argv(true), ["xbps-remove", "-O", "-O", "-n"]);
    assert_eq!(
        kxbps_core::transaction::cache_clean_argv(false),
        ["pkexec", "/usr/bin/xbps-remove", "-O"]
    );
    assert_eq!(
        kxbps_core::transaction::cache_clean_argv(true),
        ["pkexec", "/usr/bin/xbps-remove", "-O", "-O"]
    );
}

/// Review sequence: refresh replaces.
#[test]
fn a_refresh_during_a_scan_replaces_its_answer() {
    let mut queue = ScanQueue::default();
    let first = queue.request().expect("the first scan starts");
    assert_eq!(
        queue.request(),
        None,
        "the refresh is recorded, not dropped"
    );
    assert_eq!(queue.finish(first), ScanStep::Restart(2));
    assert_eq!(queue.finish(2), ScanStep::Publish);
    assert_eq!(queue.finish(2), ScanStep::Stale, "one answer per request");
}

#[test]
fn a_plain_scan_publishes_and_an_old_one_is_stale() {
    let mut queue = ScanQueue::default();
    let first = queue.request().expect("starts");
    assert_eq!(queue.finish(first), ScanStep::Publish);
    assert_eq!(queue.finish(first), ScanStep::Stale);
    let second = queue.request().expect("starts again");
    assert_ne!(second, first);
    assert_eq!(queue.finish(first), ScanStep::Stale);
    assert_eq!(queue.finish(second), ScanStep::Publish);
}

#[test]
fn several_refresh_requests_coalesce_into_one_restart() {
    let mut queue = ScanQueue::default();
    let first = queue.request().expect("starts");
    queue.request();
    queue.request();
    assert_eq!(queue.finish(first), ScanStep::Restart(2));
    assert_eq!(queue.finish(2), ScanStep::Publish);
}

#[test]
fn an_invalidation_during_a_scan_marks_its_result_stale() {
    let mut queue = ScanQueue::default();
    let first = queue.request().expect("starts");
    queue.invalidate();
    assert_eq!(queue.finish(first), ScanStep::Publish);
    assert!(queue.result_is_stale());
}

#[test]
fn an_invalidation_before_a_scan_leaves_it_fresh() {
    let mut queue = ScanQueue::default();
    queue.invalidate();
    let first = queue.request().expect("starts");
    assert_eq!(queue.finish(first), ScanStep::Publish);
    assert!(!queue.result_is_stale());
}

#[test]
fn an_invalidation_before_a_pending_restart_leaves_it_fresh() {
    let mut queue = ScanQueue::default();
    let first = queue.request().expect("starts");
    assert_eq!(queue.request(), None);
    queue.invalidate();
    assert_eq!(queue.finish(first), ScanStep::Restart(2));
    assert_eq!(queue.finish(2), ScanStep::Publish);
    assert!(!queue.result_is_stale());
}

#[test]
fn an_invalidation_during_a_restart_marks_it_stale() {
    let mut queue = ScanQueue::default();
    let first = queue.request().expect("starts");
    assert_eq!(queue.request(), None);
    assert_eq!(queue.finish(first), ScanStep::Restart(2));
    queue.invalidate();
    assert_eq!(queue.finish(2), ScanStep::Publish);
    assert!(queue.result_is_stale());
}

fn cache_numbers() -> CacheNumbers {
    CacheNumbers {
        path: Some(PathBuf::from("/var/cache/xbps")),
        total: 10,
        outdated: 3,
        uninstalled: 4,
        checked_at: 100,
    }
}

fn cache_sizes() -> CacheSizes {
    CacheSizes {
        path: PathBuf::from("/var/cache/xbps"),
        total: 20,
        outdated: 5,
        uninstalled: 6,
    }
}

#[test]
fn a_successful_scan_publishes_numbers_and_time() {
    let out = apply_scan_result(&CacheNumbers::default(), Ok(cache_sizes()), 200, false);
    assert_eq!(out.numbers.total, 20);
    assert_eq!(out.numbers.outdated, 5);
    assert_eq!(out.numbers.uninstalled, 6);
    assert_eq!(out.numbers.checked_at, 200);
    assert_eq!(out.state, CachePhase::Ready);
    assert!(out.error.is_none());
    assert!(!out.stale);
}

#[test]
fn a_raced_success_is_stale() {
    let out = apply_scan_result(&CacheNumbers::default(), Ok(cache_sizes()), 200, true);
    assert!(out.stale);
}

#[test]
fn a_failed_first_scan_keeps_no_result() {
    let error = CacheError::Missing(PathBuf::from("/var/cache/xbps"));
    let out = apply_scan_result(&CacheNumbers::default(), Err(error.clone()), 200, false);
    assert_eq!(out.numbers.total, 0);
    assert_eq!(out.numbers.checked_at, 0);
    assert_eq!(out.state, CachePhase::Error);
    assert_eq!(out.error, Some(error));
    assert!(!out.stale);
}

#[test]
fn a_failed_refresh_marks_the_last_result_stale() {
    let previous = cache_numbers();
    let error = CacheError::Read {
        path: PathBuf::from("/var/cache/xbps/a.xbps"),
        reason: String::from("denied"),
    };
    let out = apply_scan_result(&previous, Err(error.clone()), 200, false);
    assert_eq!(out.numbers, previous);
    assert_eq!(out.state, CachePhase::Error);
    assert_eq!(out.error, Some(error));
    assert!(out.stale);
}

#[test]
fn an_error_cache_changed_marks_the_last_result_stale() {
    let previous = cache_numbers();
    let error = CacheError::Changed(String::from("a.xbps"));
    assert_eq!(error.key(), "errorCacheChanged");
    let out = apply_scan_result(&previous, Err(error), 200, false);
    assert_eq!(out.numbers, previous);
    assert!(out.stale);
    assert_eq!(
        out.error.expect("the error stays").key(),
        "errorCacheChanged"
    );
}

#[test]
fn a_raced_failure_stays_stale() {
    let out = apply_scan_result(
        &CacheNumbers::default(),
        Err(CacheError::Changed(String::from("a.xbps"))),
        200,
        true,
    );
    assert!(out.stale);
}

#[test]
fn a_successful_recovery_clears_stale_and_error() {
    let previous = cache_numbers();
    let out = apply_scan_result(&previous, Ok(cache_sizes()), 300, false);
    assert_eq!(out.numbers.checked_at, 300);
    assert_eq!(out.numbers.total, 20);
    assert_eq!(out.state, CachePhase::Ready);
    assert!(out.error.is_none());
    assert!(!out.stale);
}

#[test]
fn an_empty_config_takes_the_default_under_the_root() {
    let dir = TempDir::new("cache-config-default");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/var/cache/xbps")
    );
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/tmp/root")).expect("resolves"),
        PathBuf::from("/tmp/root/var/cache/xbps")
    );
}

#[test]
fn a_relative_cachedir_is_rooted() {
    let dir = TempDir::new("cache-config-relative");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("10-cache.conf"), "cachedir=cache\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/cache")
    );
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/tmp/root")).expect("resolves"),
        PathBuf::from("/tmp/root/cache")
    );
    write(&etc.join("10-cache.conf"), "cachedir=./cache/../other/\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/tmp/root")).expect("resolves"),
        PathBuf::from("/tmp/root/other")
    );
}

#[test]
fn an_include_sets_the_directory_relative_to_the_including_file() {
    let dir = TempDir::new("cache-config-include");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("10-cache.conf"), "include=extra.cfg\n");
    write(&etc.join("extra.cfg"), "cachedir=/from-include\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/from-include")
    );
}

#[test]
fn an_absolute_include_is_rooted_and_globbed() {
    let dir = TempDir::new("cache-config-include-abs");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    let root = dir.path().join("root");
    write(&etc.join("10-cache.conf"), "include=/etc/xbps.d/*.inc\n");
    write(&root.join("etc/xbps.d/extra.inc"), "cachedir=/rooted\n");
    assert_eq!(
        cache_dir_from(&etc, &share, &root).expect("resolves"),
        PathBuf::from("/rooted")
    );
}

#[test]
fn a_nested_include_is_ignored_and_a_missing_one_is_silent() {
    let dir = TempDir::new("cache-config-nested");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("10-cache.conf"), "include=extra.cfg\n");
    write(
        &etc.join("extra.cfg"),
        "include=third.cfg\ncachedir=/included\n",
    );
    write(&etc.join("third.cfg"), "cachedir=/nested\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/included")
    );
    write(&etc.join("10-cache.conf"), "include=missing.cfg\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/var/cache/xbps")
    );
}

#[test]
fn the_administrator_file_masks_its_packaged_twin_and_later_files_win() {
    let dir = TempDir::new("cache-config-order");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("10-a.conf"), "cachedir=/from-etc\n");
    write(&share.join("10-a.conf"), "cachedir=/masked\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/from-etc")
    );
    write(&share.join("20-b.conf"), "cachedir=/from-share\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/from-share"),
        "the packaged tree is parsed after the administrator's"
    );
}

#[test]
fn a_rootdir_line_moves_the_default_and_the_relative_value() {
    let dir = TempDir::new("cache-config-rootdir");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("10-root.conf"), "rootdir=/tmp/other\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/tmp/other/var/cache/xbps")
    );
    write(
        &etc.join("10-root.conf"),
        "rootdir=/tmp/other\ncachedir=cache\n",
    );
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/tmp/other/cache")
    );
}

#[test]
fn invalid_lines_and_comments_are_ignored() {
    let dir = TempDir::new("cache-config-lines");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(
        &etc.join("10-a.conf"),
        "# cachedir=/comment\nnot an option\ncachedir = /with blanks\n",
    );
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/with blanks")
    );
}

#[test]
fn an_unreadable_config_file_is_an_error_but_an_unreadable_directory_is_not() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new("cache-config-errors");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("10-a.conf"), "cachedir=/x\n");
    std::fs::set_permissions(
        etc.join("10-a.conf"),
        std::fs::Permissions::from_mode(0o000),
    )
    .expect("chmod");
    let result = cache_dir_from(&etc, &share, Path::new("/"));
    std::fs::set_permissions(
        etc.join("10-a.conf"),
        std::fs::Permissions::from_mode(0o600),
    )
    .expect("restore");
    assert!(
        matches!(result, Err(ConfigError { ref path, .. }) if path.ends_with("10-a.conf")),
        "{result:?}"
    );

    std::fs::remove_file(etc.join("10-a.conf")).expect("remove");
    std::fs::set_permissions(&etc, std::fs::Permissions::from_mode(0o000)).expect("chmod dir");
    let result = cache_dir_from(&etc, &share, Path::new("/"));
    std::fs::set_permissions(&etc, std::fs::Permissions::from_mode(0o700)).expect("restore");
    assert_eq!(result, Ok(PathBuf::from("/var/cache/xbps")));
}

#[test]
fn an_include_pattern_this_parser_cannot_expand_is_refused() {
    let dir = TempDir::new("cache-config-pattern");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("10-a.conf"), "include=*/x.conf\n");
    assert!(
        matches!(
            cache_dir_from(&etc, &share, Path::new("/")),
            Err(ConfigError { .. })
        ),
        "a silent default would hide a real directory"
    );
}

#[test]
fn brackets_and_escapes_are_refused_not_guessed() {
    let dir = TempDir::new("cache-config-brackets");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("parts1/cache.inc"), "cachedir=/chosen\n");
    write(&etc.join("cache1.inc"), "cachedir=/chosen\n");
    write(&etc.join("extra*.inc"), "cachedir=/chosen\n");
    for pattern in [
        "parts[12]/cache.inc",
        "cache[12].inc",
        "extra\\*.inc",
        "*/x.conf",
    ] {
        write(&etc.join("10-a.conf"), &format!("include={pattern}\n"));
        let result = cache_dir_from(&etc, &share, Path::new("/"));
        assert!(
            matches!(
                result,
                Err(ConfigError { ref path, .. })
                    if path.to_string_lossy().contains(pattern)
            ),
            "{pattern}: {result:?}"
        );
    }
}

#[test]
fn an_explicit_dot_include_matches_a_hidden_file() {
    let dir = TempDir::new("cache-config-dot");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("10-a.conf"), "include=.cache*\n");
    write(&etc.join(".cache-extra"), "cachedir=/hidden\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/hidden")
    );
    write(&etc.join("10-a.conf"), "include=*cache*\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/var/cache/xbps"),
        "without the dot the hidden file is not a match"
    );
}

#[test]
fn a_directory_named_like_a_config_file_masks_its_twin() {
    let dir = TempDir::new("cache-config-mask-dir");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    std::fs::create_dir_all(etc.join("10-a.conf")).expect("directory");
    write(&share.join("10-a.conf"), "cachedir=/masked\n");
    assert_eq!(
        cache_dir_from(&etc, &share, Path::new("/")).expect("resolves"),
        PathBuf::from("/var/cache/xbps"),
        "xbps masks the twin before it reads anything"
    );
}

#[test]
fn a_dangling_symlink_is_an_error_not_a_silent_skip() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new("cache-config-dangling");
    let etc = dir.path().join("etc");
    let share = dir.path().join("share");
    write(&etc.join("keep"), "");
    symlink("/nonexistent", etc.join("10-a.conf")).expect("symlink");
    write(&share.join("10-a.conf"), "cachedir=/masked\n");
    let result = cache_dir_from(&etc, &share, Path::new("/"));
    assert!(
        matches!(result, Err(ConfigError { ref path, .. }) if path.ends_with("10-a.conf")),
        "{result:?}"
    );

    std::fs::remove_file(etc.join("10-a.conf")).expect("remove");
    write(&etc.join("10-a.conf"), "include=extra.cfg\n");
    symlink("/nonexistent", etc.join("extra.cfg")).expect("symlink");
    let result = cache_dir_from(&etc, &share, Path::new("/"));
    assert!(
        matches!(result, Err(ConfigError { ref path, .. }) if path.ends_with("extra.cfg")),
        "{result:?}"
    );
}

#[test]
fn the_glob_subset_matches_names() {
    assert!(glob_match("*.conf", "extra.conf"));
    assert!(!glob_match("*.conf", "extra.cfg"));
    assert!(glob_match("10-?.conf", "10-a.conf"));
    assert!(glob_match("a*b*c", "axxbyyc"));
    assert!(!glob_match("a*b*c", "axxbyy"));
}

/// Parser vs real xbps-remove.
#[test]
fn real_xbps_resolves_the_same_directories() {
    use std::process::{Command, Stdio};

    if Command::new("xbps-remove")
        .arg("-V")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        eprintln!("xbps-remove is not installed; integration check skipped");
        return;
    }

    let pkgdb = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n<dict/>\n</plist>\n";

    struct Case {
        name: &'static str,
        conf: &'static str,
        cache: &'static str,
        conf_is_dir: bool,
    }

    for case in [
        Case {
            name: "default",
            conf: "",
            cache: "var/cache/xbps",
            conf_is_dir: false,
        },
        Case {
            name: "relative",
            conf: "cachedir=cache\n",
            cache: "cache",
            conf_is_dir: false,
        },
        Case {
            name: "include",
            conf: "include=extra.cfg\n",
            cache: "included",
            conf_is_dir: false,
        },
        Case {
            name: "absolute-include",
            conf: "include=/etc/xbps.d/*.inc\n",
            cache: "rooted",
            conf_is_dir: false,
        },
        Case {
            name: "dot-include",
            conf: "include=.cache*\n",
            cache: "included",
            conf_is_dir: false,
        },
        Case {
            name: "directory-mask",
            conf: "",
            cache: "var/cache/xbps",
            conf_is_dir: true,
        },
    ] {
        let dir = TempDir::new(&format!("cache-xbps-{}", case.name));
        let root = dir.path().join("root");
        let conf = dir.path().join("conf");
        write(&root.join("var/db/xbps/pkgdb-0.38.plist"), pkgdb);
        if case.conf_is_dir {
            std::fs::create_dir_all(conf.join("10-cache.conf")).expect("directory");
            write(
                &root.join("usr/share/xbps.d/10-cache.conf"),
                "cachedir=masked\n",
            );
        } else {
            write(&conf.join("10-cache.conf"), case.conf);
        }
        write(&conf.join("extra.cfg"), "cachedir=included\n");
        write(&conf.join(".cache-extra"), "cachedir=included\n");
        write(&root.join("etc/xbps.d/extra.inc"), "cachedir=rooted\n");
        let archive = "old-1.0_1.x86_64.xbps";
        write(&root.join(case.cache).join(archive), "fake\n");

        let output = Command::new("xbps-remove")
            // A caller's XBPS_ARCH would hide the fixed archive name.
            .env_remove("XBPS_ARCH")
            .args(["-O", "-n", "-r"])
            .arg(&root)
            .arg("-C")
            .arg(&conf)
            .stdin(Stdio::null())
            .output()
            .expect("xbps-remove runs");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("Removed {archive} from cachedir")),
            "{}: xbps did not select the archive from {}: {stdout}",
            case.name,
            case.cache
        );

        let resolved = cache_dir_from(&conf, &root.join("usr/share/xbps.d"), &root)
            .expect("the parser resolves");
        let expected = if case.cache.starts_with("var") {
            root.join(case.cache)
        } else {
            match case.name {
                "relative" => root.join("cache"),
                _ => root.join(case.cache),
            }
        };
        assert_eq!(
            resolved, expected,
            "{}: the parser and xbps disagree",
            case.name
        );
    }
}

/// Unreadable file fails xbps.
#[test]
fn real_xbps_fails_on_an_unreadable_config_file() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};

    if Command::new("xbps-remove")
        .arg("-V")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        eprintln!("xbps-remove is not installed; integration check skipped");
        return;
    }

    let dir = TempDir::new("cache-xbps-unreadable");
    let root = dir.path().join("root");
    let conf = dir.path().join("conf");
    write(
        &root.join("var/db/xbps/pkgdb-0.38.plist"),
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict/></plist>\n",
    );
    write(&root.join("var/cache/xbps/x-1_1.x86_64.xbps"), "fake\n");
    write(&conf.join("10-cache.conf"), "cachedir=/x\n");
    std::fs::set_permissions(
        conf.join("10-cache.conf"),
        std::fs::Permissions::from_mode(0o000),
    )
    .expect("chmod");

    let output = Command::new("xbps-remove")
        .args(["-O", "-n", "-r"])
        .arg(&root)
        .arg("-C")
        .arg(&conf)
        .stdin(Stdio::null())
        .output()
        .expect("xbps-remove runs");
    std::fs::set_permissions(
        conf.join("10-cache.conf"),
        std::fs::Permissions::from_mode(0o600),
    )
    .expect("restore");

    assert!(
        !output.status.success(),
        "xbps must fail, not fall back: {output:?}"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("cannot read configuration file"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
