use super::*;
use crate::repository_edit::SyncFailure;
use std::cell::Cell;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::rc::Rc;

const MAIN: &str = "repository=https://repo-de.voidlinux.org/current\n";
const GOOD: &str = "https://repo-default.voidlinux.org/";
const CATALOG: &str = "\
Default|https://repo-default.voidlinux.org/|World||1
Frankfurt|https://repo-de.voidlinux.org/|EU|Germany|1
";

use crate::test_support::temp_dir as tempdir;

fn listing(url: &str, count: i64) -> String {
    format!("{count} {url} (RSA signed)\n")
}

/// Happy path: -L lists the URL.
fn request<'a>(config_path: &Path) -> ApplyRequest<'a> {
    let catalog = catalog_beside(config_path);
    fs::write(&catalog, CATALOG).expect("catalog");
    ApplyRequest {
        config_path: config_path.to_path_buf(),
        system_default_path: default_beside(config_path),
        packaged_dir: packaged_dir(config_path),
        catalog_path: catalog,
        verify: Box::new(|url| {
            if url == "https://repo-default.voidlinux.org/current" {
                Ok(())
            } else {
                Err(format!("{url} is not listed by xbps-query -L"))
            }
        }),
        sync: Box::new(|| Ok(())),
        check: Box::new(|_| Ok(())),
    }
}

/// Trusted catalogue beside the config.
fn catalog_beside(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("mirrors.txt")
}

/// Packaged dir; tests create it.
fn packaged_dir(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("packaged")
}

/// Pckaged defult; fixture decides.
fn default_beside(config_path: &Path) -> PathBuf {
    packaged_dir(config_path).join("00-repository-main.conf")
}

/// Target becomes a symlink once.
fn break_revert(path: &Path) {
    fs::remove_file(path).expect("remove the written file");
    symlink("/nonexistent", path).expect("symlink in the way");
}

#[test]
fn the_exit_codes_are_2_3_4_5() {
    assert_eq!(Exit::Ok.code(), 0);
    assert_eq!(Exit::UrlRefused.code(), 2);
    assert_eq!(Exit::WriteFailed.code(), 3);
    assert_eq!(Exit::VerifyFailed.code(), 4);
    assert_eq!(Exit::VerifyAndRevertFailed.code(), 5);
    for exit in [
        Exit::Ok,
        Exit::UrlRefused,
        Exit::WriteFailed,
        Exit::VerifyFailed,
        Exit::VerifyAndRevertFailed,
    ] {
        assert_eq!(Exit::from_code(exit.code()), Some(exit));
    }
    assert_eq!(Exit::from_code(1), None);
    assert_eq!(Exit::from_code(126), None);
    assert_eq!(Exit::SyncFailed.code(), 6);
    assert_eq!(Exit::from_code(6), Some(Exit::SyncFailed));
    assert_eq!(Exit::SyncFailed.key(), "mirrorSyncFailed");
    assert_eq!(Exit::UrlRefused.key(), "errorMirrorUrlRefused");
    assert_eq!(Exit::VerifyFailed.key(), "errorMirrorVerify");
    assert_eq!(
        Exit::UrlRefused.args("https://x/"),
        [String::from("https://x/")]
    );
    assert!(Exit::WriteFailed.args("https://x/").is_empty());
}

#[test]
fn a_failed_sync_restores_the_previous_file_and_reports_six() {
    let dir = tempdir("sync-fails");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("the previous configuration");
    let mut request = request(&path);
    request.sync = Box::new(|| Err(String::from("network is down")));

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::SyncFailed);
    assert_eq!(result.detail, "network is down");
    assert_eq!(
        fs::read_to_string(&path).expect("the previous file is back"),
        MAIN,
        "a failed sync must leave a mirror xbps can still read"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_sync_does_not_run_when_the_verification_failed() {
    let dir = tempdir("no-sync");
    let path = dir.join("00-repository-main.conf");
    let mut request = request(&path);
    request.verify = Box::new(|_| Err(String::from("not listed")));
    request.sync = Box::new(|| panic!("a rejected configuration must not be synced"));
    request.check = Box::new(|_| panic!("a rejected configuration must not be checked"));

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::VerifyFailed);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_post_sync_check_restores_the_previous_file_and_reports_six() {
    let dir = tempdir("check-fails");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("the previous configuration");
    let mut request = request(&path);
    request.check = Box::new(|url| Err(format!("no index for {url}")));

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::SyncFailed);
    assert_eq!(
        result.detail,
        "no index for https://repo-default.voidlinux.org/current"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("the previous file is back"),
        MAIN,
        "an unverified index must leave a mirror xbps can still read"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_post_sync_check_and_revert_reports_five() {
    let dir = tempdir("check-revert");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("fixture");
    let mut request = request(&path);
    let target = path.clone();
    request.check = Box::new(move |_| {
        break_revert(&target);
        Err(String::from("index missing"))
    });

    let result = apply(request, GOOD);
    assert_eq!(
        result.exit,
        Exit::VerifyAndRevertFailed,
        "{}",
        result.detail
    );
    assert!(result.detail.contains("index missing"), "{}", result.detail);
    assert!(result.detail.contains("revert failed"), "{}", result.detail);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_check_runs_only_after_a_successful_sync() {
    let dir = tempdir("check-order");
    let path = dir.join("00-repository-main.conf");
    let mut request = request(&path);
    request.sync = Box::new(|| Err(String::from("network is down")));
    request.check = Box::new(|_| panic!("a failed sync must not be checked"));

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::SyncFailed);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_check_sees_the_url_with_the_musl_tail() {
    let dir = tempdir("check-musl");
    let path = dir.join("00-repository-main.conf");
    fs::write(
        &path,
        "repository=https://repo-de.voidlinux.org/current/musl\n",
    )
    .expect("fixture");
    let mut request = request(&path);
    request.verify = Box::new(|_| Ok(()));
    request.check = Box::new(|url| {
        assert_eq!(url, "https://repo-default.voidlinux.org/current/musl");
        Ok(())
    });

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn index_count_reads_zero_negative_and_missing() {
    let url = "https://repo-default.voidlinux.org/current";
    assert_eq!(
        index_count(&format!("    0 {url} (RSA unsigned)\n"), url),
        Some(0),
        "an empty repository is valid"
    );
    assert_eq!(
        index_count(&format!("   -1 {url} (RSA maybe-signed)\n"), url),
        Some(-1)
    );
    assert_eq!(
        index_count(&format!("  14809 {url} (RSA signed)\n"), url),
        Some(14809)
    );
    assert_eq!(
        index_count("    7 https://other.example/current (RSA signed)\n", url),
        None,
        "another repository's line is not this URL's"
    );
    assert_eq!(index_count("", url), None);
    assert_eq!(index_count("not a listing\n", url), None);
}

#[test]
fn the_index_checks_target_the_url_and_its_tail() {
    let url = "https://repo-default.voidlinux.org/current/musl";
    assert_eq!(
        index_check_argv(url),
        ["/usr/bin/xbps-query", "-M", "-i", "-L", "--repository", url]
    );
    assert_eq!(
        index_disk_argv(url),
        ["/usr/bin/xbps-query", "-i", "-L", "--repository", url]
    );
}

#[test]
fn a_slow_query_is_killed_at_the_deadline() {
    let dir = tempdir("query-timeout");
    let bin = write_fake_xbps(&dir, "#!/bin/sh\nexec sleep 5\n");
    let argv = vec![String::from(XBPS_QUERY), String::from("-L")];
    let started = Instant::now();
    let detail =
        with_fake_xbps(&bin, || run_query(&argv, 100)).expect_err("a slow query must time out");
    assert!(detail.contains("timed out"), "{detail}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the deadline is bounded"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_query_larger_than_the_pipe_buffer_completes() {
    for (name, script) in [
        (
            "stdout",
            "#!/bin/sh\nhead -c 1048576 /dev/zero | tr '\\0' x\nexit 0\n",
        ),
        (
            "stderr",
            "#!/bin/sh\nhead -c 1048576 /dev/zero | tr '\\0' x >&2\nexit 0\n",
        ),
        (
            "both",
            "#!/bin/sh\nhead -c 524288 /dev/zero | tr '\\0' x\nhead -c 524288 /dev/zero | tr '\\0' x >&2\nexit 0\n",
        ),
    ] {
        let dir = tempdir(&format!("query-big-{name}"));
        let bin = write_fake_xbps(&dir, script);
        let argv = vec![String::from(XBPS_QUERY), String::from("-L")];
        let started = Instant::now();
        let output = with_fake_xbps(&bin, || run_query(&argv, 5000))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(
            output.stdout.len() + output.stderr.len(),
            1_048_576,
            "{name}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{name}: the output is drained while it runs"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_failed_fresh_query_is_not_success() {
    let dir = tempdir("query-fresh-status");
    let url = "https://review.example/current";
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) exit 0 ;;\n  -M) echo '7 {url} (RSA signed)'; echo 'fatal error after listing' >&2; exit 1 ;;\n  -i) echo '7 {url} (RSA signed)' ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure =
        with_fake_xbps(&bin, || sync_and_check(url)).expect_err("a failed query is not success");
    let SyncFailure::Detail(detail) = failure else {
        panic!("expected a detail failure, got {failure:?}");
    };
    assert!(detail.contains("exit 1"), "{detail}");
    assert!(detail.contains("fatal error after listing"), "{detail}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_disk_query_is_not_success() {
    let dir = tempdir("query-disk-status");
    let url = "https://review.example/current";
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) exit 0 ;;\n  -M) echo '7 {url} (RSA signed)' ;;\n  -i) echo '7 {url} (RSA signed)'; echo 'disk query failed' >&2; exit 1 ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure =
        with_fake_xbps(&bin, || sync_and_check(url)).expect_err("a failed query is not success");
    let SyncFailure::Detail(detail) = failure else {
        panic!("expected a detail failure, got {failure:?}");
    };
    assert!(detail.contains("exit 1"), "{detail}");
    assert!(detail.contains("disk query failed"), "{detail}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_signalled_query_is_not_success() {
    let dir = tempdir("query-signal");
    let url = "https://review.example/current";
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) exit 0 ;;\n  -M) echo '7 {url} (RSA signed)'; kill -TERM $$ ;;\n  -i) echo '7 {url} (RSA signed)' ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure =
        with_fake_xbps(&bin, || sync_and_check(url)).expect_err("a signalled query is not success");
    let SyncFailure::Detail(detail) = failure else {
        panic!("expected a detail failure, got {failure:?}");
    };
    assert!(detail.contains("signal 15"), "{detail}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_sync_argv_is_xbps_install_dash_s() {
    assert_eq!(sync_argv(), ["/usr/bin/xbps-install", "-S"]);
}

#[test]
fn a_plain_http_url_is_refused_before_any_write() {
    let dir = tempdir("refuse-http");
    let path = dir.join("00-repository-main.conf");
    let mut request = request(&path);
    request.verify = Box::new(|_| panic!("the verification must not run"));

    let result = apply(request, "http://repo-default.voidlinux.org/");
    assert_eq!(result.exit, Exit::UrlRefused);
    assert_eq!(result.detail, String::from("plain HTTP is not allowed"));
    assert!(!path.exists(), "a refused URL writes nothing");
    assert!(!result.backup.exists(), "a refused URL backs nothing up");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_current_url_and_junk_are_refused() {
    let dir = tempdir("refuse-more");
    let path = dir.join("00-repository-main.conf");
    for url in [
        "https://repo-de.voidlinux.org/current",
        "https://repo-de.voidlinux.org/current/",
        "https://repo-de.voidlinux.org/current/multilib",
        "https://repo-de.voidlinux.org/current/multilib/nonfree",
        "mirror.example",
        "ftp://mirror.example/",
        "https://",
        "https://user@mirror.example/",
    ] {
        let result = apply(request(&path), url);
        assert_eq!(result.exit, Exit::UrlRefused, "{url}");
        assert!(!path.exists(), "{url} wrote something");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_good_url_is_written_synced_and_verified() {
    let dir = tempdir("ok");
    let path = dir.join("00-repository-main.conf");
    let result = apply(request(&path), GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(result.base, GOOD);
    assert_eq!(
        result.url, "https://repo-default.voidlinux.org/current",
        "the reported URL is what xbps resolves"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        render_config(GOOD, "", &[])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_mirror_apply_rewrites_every_void_repository_in_the_config_dir() {
    let dir = tempdir("multi-repo");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin dir");
    let main = admin.join("00-repository-main.conf");
    fs::write(&main, "repository=https://repo-de.voidlinux.org/current\n").expect("main");
    let multilib = admin.join("10-repository-multilib.conf");
    fs::write(
        &multilib,
        "repository=https://repo-de.voidlinux.org/current/multilib\n",
    )
    .expect("multilib");
    let nonfree = admin.join("10-repository-nonfree.conf");
    fs::write(
        &nonfree,
        "repository=https://repo-default.voidlinux.org/current/nonfree\n",
    )
    .expect("nonfree");
    let multilib_nonfree = admin.join("10-repository-multilib-nonfree.conf");
    fs::write(
        &multilib_nonfree,
        "repository=https://repo-default.voidlinux.org/current/multilib/nonfree\n",
    )
    .expect("multilib nonfree");
    let vendor = admin.join("10-vendor.conf");
    let vendor_bytes = b"repository=https://vendor.example/current\n\
                             repository=https://vendor.example/current/nonfree\n";
    fs::write(&vendor, vendor_bytes).expect("vendor");
    let mixed = admin.join("10-mixed.conf");
    let mixed_bytes = b"repository=https://repo-de.voidlinux.org/current/nonfree\n\
                            repository=https://vendor.example/current/nonfree\n";
    fs::write(&mixed, mixed_bytes).expect("mixed");
    let lookalike = admin.join("10-lookalike.conf");
    let lookalike_bytes = b"repository=https://repo-default.voidlinux.org.evil/current\n\
                               repository=https://repo-default.voidlinux.org/voidlinux/current\n\
                               repository=https://repo-default.voidlinux.org:8443/current\n";
    fs::write(&lookalike, lookalike_bytes).expect("lookalike");
    let custom = admin.join("10-khame.conf");
    let custom_bytes = b"repository=https://khame.github.io/void-packages/\n";
    fs::write(&custom, custom_bytes).expect("custom");
    let commented = admin.join("10-commented.conf");
    let commented_bytes = b"#repository=https://repo-de.voidlinux.org/current/debug\n";
    fs::write(&commented, commented_bytes).expect("commented");

    let mut request = request(&main);
    request.verify = Box::new(|_| Ok(()));
    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(
        fs::read_to_string(&main).expect("main"),
        render_config("https://void.sakamoto.pl/", "", &[])
    );
    assert_eq!(
        fs::read_to_string(&multilib).expect("multilib"),
        "repository=https://void.sakamoto.pl/current/multilib\n"
    );
    assert_eq!(
        fs::read_to_string(&nonfree).expect("nonfree"),
        "repository=https://void.sakamoto.pl/current/nonfree\n"
    );
    assert_eq!(
        fs::read_to_string(&multilib_nonfree).expect("multilib nonfree"),
        "repository=https://void.sakamoto.pl/current/multilib/nonfree\n"
    );
    assert_eq!(
        fs::read_to_string(&mixed).expect("mixed"),
        "repository=https://void.sakamoto.pl/current/nonfree\n\
             repository=https://vendor.example/current/nonfree\n"
    );
    assert_eq!(fs::read(&vendor).expect("vendor"), vendor_bytes);
    assert_eq!(fs::read(&lookalike).expect("lookalike"), lookalike_bytes);
    assert_eq!(fs::read(&custom).expect("custom"), custom_bytes);
    assert_eq!(fs::read(&commented).expect("commented"), commented_bytes);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_packaged_repository_is_overridden_in_the_admin_directory() {
    let dir = tempdir("multi-repo-packaged");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin");
    let main = admin.join("00-repository-main.conf");
    fs::write(&main, "repository=https://repo-de.voidlinux.org/current\n").expect("main");
    let packaged = dir.join("usr-share");
    fs::create_dir_all(&packaged).expect("packaged");
    let debug = packaged.join("20-repository-debug.conf");
    let debug_bytes = b"repository=https://repo-default.voidlinux.org/current/debug\n";
    fs::write(&debug, debug_bytes).expect("debug");

    let mut request = request(&main);
    request.packaged_dir = packaged;
    request.verify = Box::new(|_| Ok(()));
    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(
        fs::read_to_string(admin.join("20-repository-debug.conf")).expect("override"),
        "repository=https://void.sakamoto.pl/current/debug\n"
    );
    assert_eq!(
        fs::read(&debug).expect("packaged"),
        debug_bytes,
        "the packaged file is not touched"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_sync_restores_every_file_and_removes_the_override() {
    let dir = tempdir("multi-repo-revert");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin");
    let main = admin.join("00-repository-main.conf");
    let main_bytes = b"repository=https://repo-de.voidlinux.org/current\n";
    fs::write(&main, main_bytes).expect("main");
    let multilib = admin.join("10-repository-multilib.conf");
    let multilib_bytes = b"repository=https://repo-de.voidlinux.org/current/multilib\n";
    fs::write(&multilib, multilib_bytes).expect("multilib");
    let vendor = admin.join("10-vendor.conf");
    let vendor_bytes = b"repository=https://vendor.example/current/nonfree\n";
    fs::write(&vendor, vendor_bytes).expect("vendor");
    let packaged = dir.join("usr-share");
    fs::create_dir_all(&packaged).expect("packaged");
    let debug = packaged.join("20-repository-debug.conf");
    let debug_bytes = b"repository=https://repo-default.voidlinux.org/current/debug\n";
    fs::write(&debug, debug_bytes).expect("debug");

    let override_path = admin.join("20-repository-debug.conf");
    let saw_override = Rc::new(Cell::new(false));
    let flag = Rc::clone(&saw_override);
    let over = override_path.clone();
    let mut request = request(&main);
    request.packaged_dir = packaged;
    request.verify = Box::new(|_| Ok(()));
    request.sync = Box::new(move || {
        flag.set(
            fs::read_to_string(&over).is_ok_and(|text| text.contains("https://void.sakamoto.pl/")),
        );
        Err(String::from("sync failed"))
    });

    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::SyncFailed, "{}", result.detail);
    assert!(
        saw_override.get(),
        "the override is written before the sync"
    );
    assert_eq!(fs::read(&main).expect("main"), main_bytes);
    assert_eq!(fs::read(&multilib).expect("multilib"), multilib_bytes);
    assert_eq!(fs::read(&vendor).expect("vendor"), vendor_bytes);
    assert_eq!(fs::read(&debug).expect("debug"), debug_bytes);
    assert!(
        !override_path.exists(),
        "the override did not exist before and is gone"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_sub_repository_check_reverts_every_file() {
    let dir = tempdir("multi-repo-check");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin");
    let main = admin.join("00-repository-main.conf");
    let main_bytes = b"repository=https://repo-de.voidlinux.org/current\n";
    fs::write(&main, main_bytes).expect("main");
    let multilib = admin.join("10-repository-multilib.conf");
    let multilib_bytes = b"repository=https://repo-de.voidlinux.org/current/multilib\n";
    fs::write(&multilib, multilib_bytes).expect("multilib");

    let mut request = request(&main);
    request.verify = Box::new(|_| Ok(()));
    request.check = Box::new(|url| {
        if url.ends_with("/multilib") {
            Err(String::from("the multilib index is missing"))
        } else {
            Ok(())
        }
    });

    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::SyncFailed, "{}", result.detail);
    assert!(result.detail.contains("multilib"), "{}", result.detail);
    assert_eq!(fs::read(&main).expect("main"), main_bytes);
    assert_eq!(fs::read(&multilib).expect("multilib"), multilib_bytes);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_multi_file_revert_failure_is_reported() {
    let dir = tempdir("multi-repo-revert-fail");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin");
    let main = admin.join("00-repository-main.conf");
    let main_bytes = b"repository=https://repo-de.voidlinux.org/current\n";
    fs::write(&main, main_bytes).expect("main");
    let multilib = admin.join("10-repository-multilib.conf");
    fs::write(
        &multilib,
        "repository=https://repo-de.voidlinux.org/current/multilib\n",
    )
    .expect("multilib");

    let broken = multilib.clone();
    let mut request = request(&main);
    request.verify = Box::new(|_| Ok(()));
    request.sync = Box::new(move || {
        break_revert(&broken);
        Err(String::from("sync failed"))
    });

    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(
        result.exit,
        Exit::VerifyAndRevertFailed,
        "{}",
        result.detail
    );
    assert!(result.detail.contains("revert failed"), "{}", result.detail);
    assert_eq!(fs::read(&main).expect("main"), main_bytes);
    assert!(
        fs::symlink_metadata(&multilib)
            .expect("the broken file is still there")
            .file_type()
            .is_symlink()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unreadable_admin_directory_refuses_before_writes() {
    let dir = tempdir("discovery-admin");
    let admin = dir.join("etc");
    fs::write(&admin, b"not a directory").expect("admin file");
    let main = admin.join("00-repository-main.conf");
    let catalog = dir.join("mirrors.txt");
    fs::write(&catalog, CATALOG).expect("catalog");
    let request = ApplyRequest {
        config_path: main.clone(),
        system_default_path: dir.join("packaged/00-repository-main.conf"),
        packaged_dir: dir.join("packaged"),
        catalog_path: catalog,
        verify: Box::new(|_| Ok(())),
        sync: Box::new(|| Ok(())),
        check: Box::new(|_| Ok(())),
    };

    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::WriteFailed, "{}", result.detail);
    assert!(result.detail.contains("etc"), "{}", result.detail);
    assert!(
        !result.detail.contains("00-repository-main.conf"),
        "the directory is named, not the file: {}",
        result.detail
    );
    assert!(!main.exists(), "nothing was written");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_masked_packaged_file_is_not_processed() {
    let dir = tempdir("discovery-mask");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin");
    let main = admin.join("00-repository-main.conf");
    let masked = admin.join("10-repository-multilib.conf");
    fs::create_dir(&masked).expect("masking directory");
    let packaged = dir.join("usr-share");
    fs::create_dir_all(&packaged).expect("packaged");
    let packaged_file = packaged.join("10-repository-multilib.conf");
    let packaged_bytes = b"repository=https://repo-de.voidlinux.org/current/multilib\n";
    fs::write(&packaged_file, packaged_bytes).expect("packaged");

    let mut request = request(&main);
    request.packaged_dir = packaged;
    request.verify = Box::new(|_| Ok(()));

    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::WriteFailed, "{}", result.detail);
    assert!(
        result.detail.contains("not a regular file"),
        "{}",
        result.detail
    );
    assert!(!main.exists(), "nothing was written");
    assert_eq!(fs::read(&packaged_file).expect("packaged"), packaged_bytes);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_packaged_non_regular_file_is_refused() {
    let dir = tempdir("discovery-nonregular");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin");
    let main = admin.join("00-repository-main.conf");
    let packaged = dir.join("usr-share");
    fs::create_dir_all(&packaged).expect("packaged");
    fs::create_dir(packaged.join("20-repository-debug.conf")).expect("dir entry");

    let mut request = request(&main);
    request.packaged_dir = packaged;
    request.verify = Box::new(|_| Ok(()));

    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::WriteFailed, "{}", result.detail);
    assert!(
        result.detail.contains("not a regular file"),
        "{}",
        result.detail
    );
    assert!(!main.exists(), "nothing was written");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_packaged_directory_is_not_a_discovery_failure() {
    let dir = tempdir("discovery-missing");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin");
    let main = admin.join("00-repository-main.conf");
    fs::write(&main, b"repository=https://repo-de.voidlinux.org/current\n").expect("main");
    let mut request = request(&main);
    request.packaged_dir = dir.join("absent");
    request.verify = Box::new(|_| Ok(()));

    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(
        fs::read_to_string(&main).expect("main"),
        render_config("https://void.sakamoto.pl/", "", &[])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_catalogue_refuses_before_writes() {
    let dir = tempdir("catalog-missing");
    let admin = dir.join("etc");
    fs::create_dir_all(&admin).expect("admin");
    let main = admin.join("00-repository-main.conf");
    let main_bytes = b"repository=https://repo-de.voidlinux.org/current\n";
    fs::write(&main, main_bytes).expect("main");
    let mut request = request(&main);
    fs::remove_file(&request.catalog_path).expect("remove catalog");
    request.verify = Box::new(|_| Ok(()));

    let result = apply(request, "https://void.sakamoto.pl/");
    assert_eq!(result.exit, Exit::WriteFailed, "{}", result.detail);
    assert!(result.detail.contains("catalogue"), "{}", result.detail);
    assert_eq!(fs::read(&main).expect("main"), main_bytes);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn applying_to_a_musl_config_keeps_the_musl_tail() {
    let dir = tempdir("musl");
    let path = dir.join("00-repository-main.conf");
    fs::write(
        &path,
        "repository=https://repo-de.voidlinux.org/current/musl\n",
    )
    .expect("fixture");
    let mut request = request(&path);
    request.verify = Box::new(|url| {
        assert_eq!(url, "https://repo-default.voidlinux.org/current/musl");
        Ok(())
    });

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(
        result.url, "https://repo-default.voidlinux.org/current/musl",
        "the reported URL carries the tail xbps resolves"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        render_config(GOOD, "musl", &[])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_config_takes_the_tail_from_the_packaged_default() {
    let dir = tempdir("musl-default");
    let path = dir.join("00-repository-main.conf");
    let default = default_beside(&path);
    fs::create_dir_all(default.parent().expect("packaged dir")).expect("packaged dir");
    fs::write(
        &default,
        "repository=https://repo-default.voidlinux.org/current/musl\n",
    )
    .expect("packaged default");
    let mut request = request(&path);
    request.system_default_path = default;
    request.verify = Box::new(|url| {
        assert_eq!(url, "https://repo-default.voidlinux.org/current/musl");
        Ok(())
    });

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        render_config(GOOD, "musl", &[])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unreadable_config_falls_back_to_the_packaged_tail() {
    let dir = tempdir("musl-broken");
    let path = dir.join("00-repository-main.conf");
    let default = default_beside(&path);
    fs::create_dir_all(default.parent().expect("packaged dir")).expect("packaged dir");
    fs::write(&path, "repository=http://broken.example/\n").expect("fixture");
    fs::write(
        &default,
        "repository=https://repo-default.voidlinux.org/current/musl\n",
    )
    .expect("packaged default");
    let mut request = request(&path);
    request.system_default_path = default;
    request.verify = Box::new(|url| {
        assert_eq!(url, "https://repo-default.voidlinux.org/current/musl");
        Ok(())
    });

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        render_config(GOOD, "musl", &[])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn without_any_tail_source_the_written_url_is_glibc() {
    let dir = tempdir("no-tail-source");
    let path = dir.join("00-repository-main.conf");
    let request = request(&path);
    assert!(!default_beside(&path).exists());

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(result.url, "https://repo-default.voidlinux.org/current");
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        render_config(GOOD, "", &[])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_mirror_apply_keeps_extra_repository_lines() {
    let dir = tempdir("extra-lines");
    let path = dir.join("00-repository-main.conf");
    let original = "repository=https://repo-de.voidlinux.org/current\n\
                    repository=https://khame.github.io/void-packages/\n";
    fs::write(&path, original).expect("fixture");
    let result = apply(request(&path), GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        render_config(
            GOOD,
            "",
            &[String::from("https://khame.github.io/void-packages/")]
        )
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_mirror_apply_rewrites_an_official_extra_line() {
    let dir = tempdir("extra-official");
    let path = dir.join("00-repository-main.conf");
    let original = "repository=https://repo-de.voidlinux.org/current\n\
                    repository=https://repo-de.voidlinux.org/current/nonfree\n";
    fs::write(&path, original).expect("fixture");
    let mut request = request(&path);
    request.verify = Box::new(|url| {
        if url.starts_with("https://repo-default.voidlinux.org/current") {
            Ok(())
        } else {
            Err(format!("{url} is not listed by xbps-query -L"))
        }
    });
    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        render_config(
            GOOD,
            "",
            &[String::from(
                "https://repo-default.voidlinux.org/current/nonfree"
            )]
        )
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_apply_with_extra_lines_restores_the_whole_file() {
    let dir = tempdir("extra-lines-revert");
    let path = dir.join("00-repository-main.conf");
    let original = "repository=https://repo-de.voidlinux.org/current\n\
                    repository=https://khame.github.io/void-packages/\n";
    fs::write(&path, original).expect("fixture");
    let mut request = request(&path);
    request.verify = Box::new(|_| Err(String::from("repo-default unreachable")));

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::VerifyFailed, "{}", result.detail);
    assert_eq!(fs::read_to_string(&path).expect("read"), original);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn apply_backs_up_an_existing_file_and_writes_a_0644_one() {
    let dir = tempdir("backup");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("fixture");
    let result = apply(request(&path), GOOD);
    assert_eq!(result.exit, Exit::Ok, "{}", result.detail);
    assert_eq!(fs::read_to_string(&result.backup).expect("backup"), MAIN);
    assert_eq!(
        fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
        0o644
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn apply_without_an_existing_file_writes_one_and_removes_it_on_revert() {
    let dir = tempdir("no-existing");
    let path = dir.join("00-repository-main.conf");
    let mut request = request(&path);
    request.verify = Box::new(|_| Err(String::from("broken mirror")));

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::VerifyFailed);
    assert!(
        !path.exists(),
        "the file did not exist before the apply, so the revert removes it"
    );
    assert!(result.detail.contains("broken mirror"), "{}", result.detail);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failing_verify_restores_the_previous_bytes() {
    let dir = tempdir("verify-fail");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("fixture");
    let before = fs::read(&path).expect("read");
    let mut request = request(&path);
    request.verify = Box::new(|_| Err(String::from("repo-default unreachable")));

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::VerifyFailed, "{}", result.detail);
    assert_eq!(fs::read(&path).expect("read"), before);
    assert_eq!(
        fs::read_to_string(&result.backup).expect("backup"),
        MAIN,
        "the backup keeps the previous bytes even after a revert"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_listing_without_the_new_url_fails_and_reverts() {
    let dir = tempdir("verify-stale");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("fixture");
    let mut request = request(&path);
    request.verify = Box::new(|url| Err(format!("{url} is not listed by xbps-query -L")));

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::VerifyFailed);
    assert!(result.detail.contains("not listed"), "{}", result.detail);
    assert_eq!(fs::read_to_string(&path).expect("read"), MAIN);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failing_verify_with_a_failing_revert_reports_both() {
    let dir = tempdir("revert-fail");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("fixture");
    let mut request = request(&path);
    // Verification fails and leaves a symlink.
    let target = path.clone();
    request.verify = Box::new(move |_| {
        break_revert(&target);
        Err(String::from("verify broke"))
    });

    let result = apply(request, GOOD);
    assert_eq!(
        result.exit,
        Exit::VerifyAndRevertFailed,
        "{}",
        result.detail
    );
    assert_eq!(result.exit.code(), 5);
    assert!(result.detail.contains("verify broke"), "{}", result.detail);
    assert!(result.detail.contains("revert failed"), "{}", result.detail);
    assert_eq!(
        fs::read_to_string(&result.backup).expect("backup"),
        MAIN,
        "the backup still holds the original bytes"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_symlinked_config_is_refused_with_a_write_error() {
    let dir = tempdir("symlink");
    let real = dir.join("real.conf");
    fs::write(&real, MAIN).expect("fixture");
    let link = dir.join("00-repository-main.conf");
    symlink(&real, &link).expect("symlink");
    let request = request(&link);

    let result = apply(request, GOOD);
    assert_eq!(result.exit, Exit::WriteFailed);
    assert_eq!(result.exit.code(), 3);
    assert_eq!(fs::read_to_string(&real).expect("read"), MAIN);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn verify_repos_accepts_the_new_url_and_rejects_a_stale_one() {
    let text = listing("https://repo-default.voidlinux.org/current", 42);
    assert_eq!(
        verify_repos(&text, "https://repo-default.voidlinux.org/current"),
        Ok(())
    );
    assert!(verify_repos(&text, "https://repo-de.voidlinux.org/current").is_err());
}

#[test]
fn a_repo_listed_without_an_index_still_verifies() {
    let text = listing("https://repo-default.voidlinux.org/current", -1);
    assert_eq!(
        verify_repos(&text, "https://repo-default.voidlinux.org/current"),
        Ok(())
    );
}

#[test]
fn verify_repos_fails_on_output_it_cannot_read() {
    assert!(verify_repos("not a listing\n", "https://a/current").is_err());
}

#[test]
fn verify_repos_accepts_a_maybe_signed_repository() {
    let text = String::from("5 https://repo-default.voidlinux.org/current (RSA maybe-signed)\n");
    assert_eq!(
        verify_repos(&text, "https://repo-default.voidlinux.org/current"),
        Ok(())
    );
}

#[test]
fn the_verify_argv_is_xbps_query_l() {
    let argv = verify_argv();
    assert_eq!(argv, ["/usr/bin/xbps-query", "-L"]);
}

#[test]
fn check_url_normalises_the_base_and_refuses_the_rest() {
    assert_eq!(
        check_url("https://repo-default.voidlinux.org").as_deref(),
        Ok(GOOD)
    );
    assert!(check_url("https://repo-default.voidlinux.org/current").is_err());
    assert!(check_url("http://repo-default.voidlinux.org/").is_err());
    assert!(check_url("").is_err());
    assert!(check_url("https://repo.example/\ninclude=/etc/passwd").is_err());
}

#[test]
fn a_newline_in_the_url_is_refused_before_any_write() {
    let dir = tempdir("newline-injection");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("fixture");
    let result = apply(request(&path), "https://repo.example/\ninclude=/etc/passwd");
    assert_eq!(result.exit, Exit::UrlRefused, "{}", result.detail);
    assert_eq!(fs::read_to_string(&path).expect("read"), MAIN);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_cli_takes_exactly_one_url() {
    let cli = Cli::parse([OsString::from("https://repo-default.voidlinux.org/")]);
    assert_eq!(cli.url.as_deref(), Some(GOOD));
    assert_eq!(
        cli.config_path,
        PathBuf::from("/etc/xbps.d/00-repository-main.conf")
    );
    assert_eq!(
        cli.catalog_path,
        PathBuf::from(crate::mirrors::PACKAGED_CATALOG_PATH)
    );
    assert!(Cli::parse(std::iter::empty::<OsString>()).url.is_none());
    assert!(
        Cli::parse([OsString::from("https://a/"), OsString::from("https://b/")])
            .url
            .is_none(),
        "two URLs are not guessed between"
    );
    assert!(Cli::parse([OsString::from("--help")]).url.is_none());
    assert_eq!(
        Cli::usage("kxbps-mirror-apply"),
        "usage: kxbps-mirror-apply <https://mirror.example/>"
    );
}

#[test]
fn a_refused_argument_list_ends_on_exit_code_2() {
    let normal = Cli::parse([
        OsString::from("https://a.example/"),
        OsString::from("https://b.example/"),
    ]);
    assert!(normal.url.is_none(), "two arguments are never guessed");
    let refused = normal.run();
    assert_eq!(refused.exit, Exit::UrlRefused);
    assert_eq!(refused.exit.code(), 2, "the binary exits with this code");
    assert!(
        refused.detail.contains("expected exactly one base URL"),
        "{}",
        refused.detail
    );
    assert_eq!(refused.url, "", "nothing was attempted");
}

/// CLI over a private path; never /etc.
fn cli_over(config_path: &Path, url: Option<&str>) -> Cli {
    let catalog = catalog_beside(config_path);
    fs::write(&catalog, CATALOG).expect("catalog");
    Cli {
        config_path: config_path.to_path_buf(),
        system_default_path: default_beside(config_path),
        packaged_dir: packaged_dir(config_path),
        catalog_path: catalog,
        url: url.map(str::to_owned),
    }
}

#[test]
fn the_cli_writes_and_verifies_with_the_fake_commands() {
    let dir = tempdir("cli-ok");
    let path = dir.join("00-repository-main.conf");
    let listing = format!("7 {GOOD}current (RSA signed)");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -L|-M|-i) echo '{listing}' ;;\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);

    let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
    assert_eq!(
        result.exit,
        Exit::Ok,
        "{} | bin dir {}",
        result.detail,
        bin.display()
    );
    assert_eq!(result.base, GOOD);
    assert_eq!(
        fs::read_to_string(&path).expect("written"),
        render_config(GOOD, "", &[])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_dead_index_after_the_sync_ends_on_six_and_restores_the_config() {
    let dir = tempdir("cli-check-negative");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("the previous configuration");
    let url = format!("{GOOD}current");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -L|-i) echo '7 {url} (RSA signed)' ;;\n  -M) echo '   -1 {url} (RSA maybe-signed)' ;;\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);

    let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
    assert_eq!(result.exit, Exit::SyncFailed, "{}", result.detail);
    assert!(
        result.detail.contains("reports no index"),
        "the negative count is the reason: {}",
        result.detail
    );
    assert_eq!(
        fs::read_to_string(&path).expect("the previous file is back"),
        MAIN,
        "a mirror without an index must not stay configured"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_query_after_the_sync_reverts_and_reports_six() {
    let dir = tempdir("cli-check-status");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("the previous configuration");
    let url = format!("{GOOD}current");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -L|-i) echo '7 {url} (RSA signed)' ;;\n  -M) echo '7 {url} (RSA signed)'; echo 'query failed' >&2; exit 1 ;;\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);

    let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
    assert_eq!(result.exit, Exit::SyncFailed, "{}", result.detail);
    assert!(result.detail.contains("exit 1"), "{}", result.detail);
    assert!(result.detail.contains("query failed"), "{}", result.detail);
    assert_eq!(
        fs::read_to_string(&path).expect("the previous file is back"),
        MAIN,
        "a failed query must not leave the mirror configured"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unreadable_index_listing_after_the_sync_ends_on_six() {
    for (answer, why) in [("echo 'garbage'", "malformed"), ("exit 0", "missing")] {
        let dir = tempdir(&format!("cli-check-{why}"));
        let path = dir.join("00-repository-main.conf");
        fs::write(&path, MAIN).expect("the previous configuration");
        let url = format!("{GOOD}current");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  -L|-i) echo '7 {url} (RSA signed)' ;;\n  -M) {answer} ;;\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n"
        );
        let bin = write_fake_xbps(&dir, &script);

        let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
        assert_eq!(result.exit, Exit::SyncFailed, "{why}: {}", result.detail);
        assert!(
            result.detail.contains("did not list"),
            "{why}: {}",
            result.detail
        );
        assert_eq!(
            fs::read_to_string(&path).expect("the previous file is back"),
            MAIN
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_failing_sync_through_the_cli_ends_on_six_and_restores_the_config() {
    let dir = tempdir("cli-sync");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("the previous configuration");
    let listing = format!("7 {GOOD}current (RSA signed)");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -L) echo '{listing}' ;;\n  -S) echo 'index fetch failed' >&2; exit 1 ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);

    let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
    assert_eq!(result.exit, Exit::SyncFailed);
    assert!(
        result.detail.contains("index fetch failed"),
        "{}",
        result.detail
    );
    assert_eq!(
        fs::read_to_string(&path).expect("the previous file is back"),
        MAIN,
        "a failed sync leaves the mirror that was there before"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_verify_ends_on_a_documented_code_and_leaves_no_config() {
    // Fake fails like an unreadable database.
    let dir = tempdir("cli-verify-fail");
    let path = dir.join("00-repository-main.conf");
    let script = "#!/bin/sh\ncase \"$1\" in\n  -L) echo 'xbps-query: database locked' >&2; exit 1 ;;\n  *) exit 9 ;;\nesac\n";
    let bin = write_fake_xbps(&dir, script);

    let result = with_fake_xbps(&bin, || cli_over(&path, Some(GOOD)).run());
    assert_eq!(
        result.exit,
        Exit::VerifyFailed,
        "a verification failure is code 4, not a panic: {}",
        result.detail
    );
    assert!(
        result.detail.contains("database locked"),
        "the helper keeps xbps' own sentence: {}",
        result.detail
    );
    assert!(!path.exists(), "the failed config was reverted");
    let _ = fs::remove_dir_all(&dir);
}

/// Writes one scrript under both xbps names.
fn write_fake_xbps(dir: &Path, body: &str) -> PathBuf {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    for name in ["xbps-install", "xbps-query"] {
        let path = bin.join(name);
        fs::write(&path, body).expect("script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
    }
    bin
}

/// Lock for KXBPS_XBPS_BIN_DIR tests.
static BIN_DIR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs body with fake xbps commands.
fn with_fake_xbps<T>(bin: &Path, body: impl FnOnce() -> T) -> T {
    let guard = BIN_DIR_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let saved = std::env::var_os("KXBPS_XBPS_BIN_DIR");
    // SAFETY: lock guards this variable.
    let bin = bin.to_path_buf();
    unsafe { std::env::set_var("KXBPS_XBPS_BIN_DIR", &bin) };
    let answer = body();
    unsafe {
        match saved {
            Some(value) => std::env::set_var("KXBPS_XBPS_BIN_DIR", value),
            None => std::env::remove_var("KXBPS_XBPS_BIN_DIR"),
        }
    }
    drop(guard);
    answer
}

#[test]
fn the_last_line_is_what_the_label_shows() {
    assert_eq!(last_line("a\nb\n\n"), "b");
    assert_eq!(last_line("only"), "only");
    assert_eq!(last_line(""), "");
}

#[test]
fn a_base_from_the_mirror_catalog_is_accepted_and_renders_the_same_current() {
    for info in crate::mirrors::builtin_mirrors() {
        if info.url.starts_with("http://") {
            assert_eq!(
                apply_http_refusal(&info.url),
                Exit::UrlRefused,
                "{}",
                info.url
            );
            continue;
        }
        let base = check_url(&info.url).unwrap_or_else(|error| panic!("{}: {error}", info.url));
        assert_eq!(base, info.url, "{} keeps its exact spelling", info.url);
        let text = render_config(&base, "", &[]);
        assert!(
            text.ends_with(&format!("repository={}current\n", info.url)),
            "{text}"
        );
    }
}

fn apply_http_refusal(url: &str) -> Exit {
    let dir = tempdir("catalog-http");
    let result = apply(request(&dir.join("00-repository-main.conf")), url);
    let _ = fs::remove_dir_all(&dir);
    result.exit
}

#[test]
fn the_helper_path_is_the_one_the_policy_authorizes() {
    assert_eq!(HELPER_PATH, "/usr/libexec/kxbps-mirror-apply");
    assert_eq!(
        config_path(),
        Path::new("/etc/xbps.d/00-repository-main.conf")
    );
}

#[test]
fn describe_names_the_line_of_a_parse_error_and_the_path_of_an_io_error() {
    let parse = ConfigError::Parse {
        line: String::from("repository=http://x/"),
        reason: crate::mirror_config::ParseReason::PlainHttp,
    };
    assert!(
        describe(&parse).contains("plain http"),
        "{}",
        describe(&parse)
    );
    let missing = ConfigError::Missing {
        path: PathBuf::from("/etc/xbps.d/00-repository-main.conf"),
    };
    assert!(describe(&missing).contains("/etc/xbps.d/00-repository-main.conf"));
}

/// Serves repodata over HTTP.
struct IndexServer {
    port: u16,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl IndexServer {
    fn start(body: Vec<u8>) -> Self {
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let body = Arc::new(body);
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else {
                    continue;
                };
                let body = Arc::clone(&body);
                std::thread::spawn(move || serve(stream, &body));
            }
        });
        Self {
            port,
            stop,
            handle: Some(handle),
        }
    }
}

/// Answers one request; the client may close early.
fn serve(mut stream: std::net::TcpStream, body: &[u8]) {
    use std::io::{Read, Write};

    // Read the whole request head; unread bytes turn close() into a reset.
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    while request.len() < 8192 {
        let read = stream.read(&mut buffer).unwrap_or(0);
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let request = String::from_utf8_lossy(&request);
    let path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("");
    let (status, payload) = if path.ends_with("-repodata") {
        ("200 OK", body)
    } else {
        ("404 Not Found", &[][..])
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(payload);
}

impl Drop for IndexServer {
    fn drop(&mut self) {
        use std::net::TcpStream;
        use std::sync::atomic::Ordering;

        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Real query, temp root.
fn real_query(url: &str, root: &Path, conf: &Path, fresh: bool) -> String {
    let mut command = Command::new("xbps-query");
    if fresh {
        command.arg("-M");
    }
    command
        .args(["-i", "-L", "--repository", url])
        .arg("-r")
        .arg(root)
        .arg("-C")
        .arg(conf)
        .stdin(Stdio::null());
    let output = command.output().expect("xbps-query runs");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Real fresh, stale, empty.
#[test]
fn real_xbps_separates_fresh_from_stale_and_accepts_zero() {
    use std::io::Write;

    if Command::new("xbps-query")
        .arg("-V")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        eprintln!("xbps-query is not installed; integration check skipped");
        return;
    }
    let dir = tempdir("real-index-check");
    let repodata = {
        let mut tar = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar);
            for name in ["index.plist", "index-meta.plist"] {
                let mut header = tar::Header::new_gnu();
                header.set_size(0);
                header.set_mode(0o644);
                header.set_cksum();
                builder
                    .append_data(&mut header, name, &b""[..])
                    .expect("tar entry");
            }
            builder.finish().expect("tar finish");
        }
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(&tar).expect("gzip");
        encoder.finish().expect("gzip finish")
    };

    let server = IndexServer::start(repodata);
    let url = format!("http://127.0.0.1:{}/current/musl", server.port);
    let root = dir.join("root");
    let conf = dir.join("conf");
    fs::create_dir_all(root.join("var/db/xbps")).expect("db");
    fs::create_dir_all(&conf).expect("conf");
    fs::write(conf.join("10-repo.conf"), format!("repository={url}\n")).expect("conf");

    let sync = Command::new("xbps-install")
        .args(["-S", "-r"])
        .arg(&root)
        .arg("-C")
        .arg(&conf)
        .stdin(Stdio::null())
        .output()
        .expect("xbps-install runs");
    assert!(
        sync.status.success(),
        "{}",
        String::from_utf8_lossy(&sync.stderr)
    );

    let fresh = real_query(&url, &root, &conf, true);
    assert_eq!(
        index_count(&fresh, &url),
        Some(0),
        "a valid empty repository is fresh: {fresh}"
    );
    let disk = real_query(&url, &root, &conf, false);
    assert_eq!(index_count(&disk, &url), Some(0), "{disk}");

    // Healthy extra conceals dead URL.
    let dead_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("addr").port()
    };
    let dead = format!("http://127.0.0.1:{dead_port}/current");
    let mixed_root = dir.join("mixed-root");
    let mixed_conf = dir.join("mixed-conf");
    fs::create_dir_all(mixed_root.join("var/db/xbps")).expect("db");
    fs::create_dir_all(&mixed_conf).expect("conf");
    fs::write(
        mixed_conf.join("10-repo.conf"),
        format!("repository={dead}\nrepository={url}\n"),
    )
    .expect("conf");
    let sync = Command::new("xbps-install")
        .args(["-S", "-r"])
        .arg(&mixed_root)
        .arg("-C")
        .arg(&mixed_conf)
        .stdin(Stdio::null())
        .output()
        .expect("xbps-install runs");
    assert!(
        sync.status.success(),
        "the healthy extra keeps the global sync at 0: {}",
        String::from_utf8_lossy(&sync.stderr)
    );
    let concealed = real_query(&dead, &mixed_root, &mixed_conf, true);
    assert_eq!(
        index_count(&concealed, &dead),
        Some(-1),
        "the dead URL is not fresh: {concealed}"
    );
    let no_disk = real_query(&dead, &mixed_root, &mixed_conf, false);
    assert_eq!(index_count(&no_disk, &dead), Some(-1), "{no_disk}");
    let healthy = real_query(&url, &mixed_root, &mixed_conf, true);
    assert_eq!(index_count(&healthy, &url), Some(0), "{healthy}");

    drop(server);
    let dead = real_query(&url, &root, &conf, true);
    assert_eq!(
        index_count(&dead, &url),
        Some(-1),
        "a dead server is not fresh: {dead}"
    );
    let stale = real_query(&url, &root, &conf, false);
    assert_eq!(
        index_count(&stale, &url),
        Some(0),
        "the stale disk index still opens: {stale}"
    );

    let empty_root = dir.join("empty-root");
    let empty_conf = dir.join("empty-conf");
    fs::create_dir_all(empty_root.join("var/db/xbps")).expect("db");
    fs::create_dir_all(&empty_conf).expect("conf");
    fs::write(
        empty_conf.join("10-repo.conf"),
        format!("repository={url}\n"),
    )
    .expect("conf");
    let never = real_query(&url, &empty_root, &empty_conf, true);
    assert_eq!(index_count(&never, &url), Some(-1), "{never}");
    let no_disk = real_query(&url, &empty_root, &empty_conf, false);
    assert_eq!(index_count(&no_disk, &url), Some(-1), "{no_disk}");

    let _ = fs::remove_dir_all(&dir);
}

const KEY_URL: &str = "https://repo.example.org/x86_64";
const KEY_FP: &str = "df:ec:10:ef:5c:03:e9:e0:9e:86:77:08:c2:b5:a8:cb";

#[test]
fn xbps_key_prompt_output_parses() {
    let stdout = format!(
        "[*] Updating repository `{KEY_URL}' ...\n\
         `{KEY_URL}' repository has been RSA signed by \"oSoWoSo <mail@osowoso.org>\"\n\
         Fingerprint: {KEY_FP}\n"
    );
    let keys = parse_key_imports(&stdout);
    assert_eq!(
        keys,
        vec![crate::repository_edit::KeyImport {
            url: String::from(KEY_URL),
            signed_by: String::from("oSoWoSo <mail@osowoso.org>"),
            fingerprint: String::from(KEY_FP),
        }]
    );
}

#[test]
fn every_prompted_key_is_collected_in_order() {
    let stdout = format!(
        "`https://a.example/current' repository has been RSA signed by \"A <a@example>\"\n\
         Fingerprint: aa:bb:cc:dd\n\
         `https://b.example/current' repository has been RSA signed by \"B <b@example>\"\n\
         Fingerprint: {KEY_FP}\n"
    );
    let keys = parse_key_imports(&stdout);
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0].url, "https://a.example/current");
    assert_eq!(keys[0].fingerprint, "aa:bb:cc:dd");
    assert_eq!(keys[1].signed_by, "B <b@example>");
}

#[test]
fn a_fingerprint_without_a_description_is_ignored() {
    assert!(parse_key_imports(&format!("Fingerprint: {KEY_FP}\n")).is_empty());
}

#[test]
fn a_description_without_a_fingerprint_is_ignored() {
    let stdout = format!("`{KEY_URL}' repository has been RSA signed by \"Name <mail@example>\"\n");
    assert!(parse_key_imports(&stdout).is_empty());
}

#[test]
fn an_invalid_fingerprint_is_ignored() {
    let stdout = format!(
        "`{KEY_URL}' repository has been RSA signed by \"Name <mail@example>\"\n\
         Fingerprint: not-a-fingerprint\n"
    );
    assert!(parse_key_imports(&stdout).is_empty());
}

#[test]
fn an_empty_name_is_ignored() {
    let stdout = format!(
        "`{KEY_URL}' repository has been RSA signed by \"\"\n\
         Fingerprint: {KEY_FP}\n"
    );
    assert!(parse_key_imports(&stdout).is_empty());
}

#[test]
fn crlf_line_endings_parse() {
    let stdout = format!(
        "`{KEY_URL}' repository has been RSA signed by \"Name <mail@example>\"\r\n\
         Fingerprint: {KEY_FP}\r\n"
    );
    assert_eq!(parse_key_imports(&stdout).len(), 1);
}

/// Fake xbps-install -S that asks for an unknown key.
fn key_script(url: &str, name: &str, fingerprint: &str) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' '{url}' '{name}' '{fingerprint}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      read answer\n      if [ \"$answer\" = y ]; then exit 0; fi\n      echo 'ERROR: Failed to import pubkey from {url}: Resource temporarily unavailable' >&2\n      exit 1 ;;\n  -M) echo '7 {url} (RSA signed)' ;;\n  -i) echo '7 {url} (RSA signed)' ;;\n  *) exit 9 ;;\nesac\n"
    )
}

#[test]
fn an_unknown_key_comes_back_as_a_key_import_not_a_failure_line() {
    let dir = tempdir("key-import-add");
    let url = "https://review.example/current";
    let name = "Review <key@review.example>";
    let bin = write_fake_xbps(&dir, &key_script(url, name, KEY_FP));
    let failure = with_fake_xbps(&bin, || sync_and_check(url)).expect_err("the prompt fails");
    assert_eq!(
        failure,
        SyncFailure::KeyImport(crate::repository_edit::KeyImport {
            url: String::from(url),
            signed_by: String::from(name),
            fingerprint: String::from(KEY_FP),
        })
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_confirmed_key_is_answered_yes_and_the_sync_succeeds() {
    let dir = tempdir("key-import-confirm");
    let url = "https://review.example/current";
    let name = "Review <key@review.example>";
    let bin = write_fake_xbps(&dir, &key_script(url, name, KEY_FP));
    let result = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP));
    assert_eq!(result, Ok(()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_different_fingerprint_is_reported_and_not_trusted() {
    let dir = tempdir("key-import-mismatch");
    let url = "https://review.example/current";
    let name = "Review <key@review.example>";
    let other = "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99";
    let bin = write_fake_xbps(&dir, &key_script(url, name, other));
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("a changed key is not trusted");
    assert_eq!(
        failure,
        SyncFailure::KeyImport(crate::repository_edit::KeyImport {
            url: String::from(url),
            signed_by: String::from(name),
            fingerprint: String::from(other),
        })
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_confirmed_key_that_still_fails_is_a_detail_not_another_prompt() {
    let dir = tempdir("key-import-confirmed-fail");
    let url = "https://review.example/current";
    let name = "Review <key@review.example>";
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' '{url}' '{name}' '{KEY_FP}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      read answer\n      echo 'ERROR: something else failed' >&2\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("the sync still failed");
    let SyncFailure::Detail(detail) = failure else {
        panic!("expected a detail failure, got {failure:?}");
    };
    assert!(detail.contains("something else failed"), "{detail}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_downloaded_repodata_reveals_the_signing_key_without_root() {
    let dir = tempdir("key-from-repodata");
    let url = "https://review.example/current";
    let name = "Review <key@review.example>";
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' \"$6\" '{name}' '{KEY_FP}'\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n"
    );
    let bin = write_fake_xbps(&dir, &script);
    let key = with_fake_xbps(&bin, || key_from_repodata(&dir, url, "x86_64")).expect("the key");
    assert_eq!(key.url, url);
    assert_eq!(key.signed_by, name);
    assert_eq!(key.fingerprint, KEY_FP);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unsigned_repodata_has_no_key() {
    let dir = tempdir("key-from-unsigned");
    let script = "#!/bin/sh\ncase \"$1\" in\n  -S) exit 0 ;;\n  *) exit 9 ;;\nesac\n";
    let bin = write_fake_xbps(&dir, script);
    assert_eq!(
        with_fake_xbps(&bin, || key_from_repodata(
            &dir,
            "https://review.example/current",
            "x86_64"
        )),
        None
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_stored_key_is_known_and_a_missing_one_is_not() {
    let dir = tempdir("key-known");
    assert!(!key_known_in(&dir, KEY_FP));
    fs::write(dir.join(format!("{KEY_FP}.plist")), "key").expect("key");
    assert!(key_known_in(&dir, KEY_FP));
    assert!(!key_known_in(&dir, "aa:bb:cc:dd"));
    let _ = fs::remove_dir_all(&dir);
}

use super::confirm::{Answer, PromptGuard, sync_confirmed};

fn prompt_desc(url: &str, signer: &str) -> String {
    format!("`{url}' repository has been RSA signed by \"{signer}\"")
}

#[test]
fn the_guard_approves_only_the_confirmed_prompt_once() {
    let mut guard = PromptGuard::new(KEY_URL, KEY_FP);
    let desc = prompt_desc(KEY_URL, "Name <mail@example>");
    assert_eq!(guard.line(&desc), Answer::Ignore);
    assert_eq!(
        guard.line(&format!("Fingerprint: {KEY_FP}")),
        Answer::Approve
    );
    assert!(guard.approved());
    assert_eq!(guard.line(&desc), Answer::Ignore);
    assert_eq!(guard.line(&format!("Fingerprint: {KEY_FP}")), Answer::Deny);
    let failure = guard.failure().expect("a second prompt fails");
    let SyncFailure::Detail(detail) = failure else {
        panic!("expected a detail failure, got {failure:?}");
    };
    assert!(detail.contains("additional"), "{detail}");
}

#[test]
fn the_guard_reports_a_changed_fingerprint_and_denies_it() {
    let mut guard = PromptGuard::new(KEY_URL, KEY_FP);
    let other = "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99";
    assert_eq!(
        guard.line(&prompt_desc(KEY_URL, "Name <mail@example>")),
        Answer::Ignore
    );
    assert_eq!(guard.line(&format!("Fingerprint: {other}")), Answer::Deny);
    assert!(!guard.approved());
    match guard.failure().expect("a changed key fails") {
        SyncFailure::KeyImport(key) => {
            assert_eq!(key.url, KEY_URL);
            assert_eq!(key.fingerprint, other);
        }
        other => panic!("expected a key import, got {other:?}"),
    }
}

#[test]
fn the_guard_denies_another_repository_prompt_without_offering_it() {
    let mut guard = PromptGuard::new(KEY_URL, KEY_FP);
    let other = "https://other.example/current";
    assert_eq!(
        guard.line(&prompt_desc(other, "Other <other@example>")),
        Answer::Ignore
    );
    assert_eq!(guard.line(&format!("Fingerprint: {KEY_FP}")), Answer::Deny);
    assert!(!guard.approved());
    let failure = guard.failure().expect("another repository fails");
    assert!(
        matches!(failure, SyncFailure::Detail(ref detail) if detail.contains("another repository")),
        "{failure:?}"
    );
}

#[test]
fn the_guard_fails_closed_on_malformed_prompts() {
    let malformed: Vec<Vec<String>> = vec![
        vec![format!("Fingerprint: {KEY_FP}")],
        vec![
            prompt_desc(KEY_URL, "Name <mail@example>"),
            String::from("some interleaved line"),
        ],
        vec![
            prompt_desc(KEY_URL, "Name <mail@example>"),
            String::from("Fingerprint: not-a-fingerprint"),
        ],
        vec![
            prompt_desc(KEY_URL, "Name <mail@example>"),
            prompt_desc(KEY_URL, "Name <mail@example>"),
        ],
        vec![format!("Fingerprint:{KEY_FP}")],
    ];
    for lines in malformed {
        let mut guard = PromptGuard::new(KEY_URL, KEY_FP);
        let mut answers = Vec::new();
        for line in &lines {
            answers.push(guard.line(line));
        }
        assert!(answers.contains(&Answer::Deny), "{lines:?}");
        assert!(!guard.approved(), "{lines:?}");
        let failure = guard.failure().expect("malformed prompt fails");
        assert!(
            matches!(failure, SyncFailure::Detail(ref detail) if detail.contains("malformed")),
            "{lines:?}: {failure:?}"
        );
    }
    let mut guard = PromptGuard::new(KEY_URL, KEY_FP);
    assert_eq!(
        guard.line(&prompt_desc(KEY_URL, "Name <mail@example>")),
        Answer::Ignore
    );
    guard.finish();
    assert!(!guard.approved());
    assert!(matches!(guard.failure(), Some(SyncFailure::Detail(_))));
}

#[test]
fn the_guard_keeps_the_first_failure() {
    let mut guard = PromptGuard::new(KEY_URL, KEY_FP);
    let other = "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99";
    assert_eq!(
        guard.line(&prompt_desc(KEY_URL, "Name <mail@example>")),
        Answer::Ignore
    );
    assert_eq!(guard.line(&format!("Fingerprint: {other}")), Answer::Deny);
    assert_eq!(
        guard.line(&prompt_desc("https://other.example/current", "Other")),
        Answer::Ignore
    );
    assert_eq!(guard.line(&format!("Fingerprint: {KEY_FP}")), Answer::Deny);
    assert!(matches!(guard.failure(), Some(SyncFailure::KeyImport(_))));
}

fn recording_key_script(
    url: &str,
    name: &str,
    fingerprint: &str,
    answers: &Path,
    argv: &Path,
) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '%s\\n' \"$@\" > '{argv}'\n      printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' '{url}' '{name}' '{fingerprint}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer\n      printf '%s\\n' \"$answer\" > '{answers}'\n      if [ \"$answer\" = y ]; then exit 0; fi\n      echo 'ERROR: Failed to import pubkey from {url}: Resource temporarily unavailable' >&2\n      exit 1 ;;\n  -M) echo '7 {url} (RSA signed)' ;;\n  -i) echo '7 {url} (RSA signed)' ;;\n  *) exit 9 ;;\nesac\n",
        argv = argv.display(),
        answers = answers.display(),
    )
}

#[test]
fn a_confirmed_sync_answers_yes_once_and_syncs_only_the_url() {
    let dir = tempdir("confirm-yes");
    let url = "https://review.example/current";
    let answers = dir.join("answers");
    let argv = dir.join("argv");
    let script = recording_key_script(url, "Review <key@review.example>", KEY_FP, &answers, &argv);
    let bin = write_fake_xbps(&dir, &script);
    let result = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP));
    assert_eq!(result, Ok(()));
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "y\n");
    let args: Vec<String> = fs::read_to_string(&argv)
        .expect("argv")
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(args, ["-S", "-i", "-R", url]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_changed_key_is_answered_no_and_reported() {
    let dir = tempdir("confirm-changed");
    let url = "https://review.example/current";
    let other = "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99";
    let answers = dir.join("answers");
    let argv = dir.join("argv");
    let script = recording_key_script(url, "Review <key@review.example>", other, &answers, &argv);
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("a changed key is not trusted");
    assert_eq!(
        failure,
        SyncFailure::KeyImport(crate::repository_edit::KeyImport {
            url: String::from(url),
            signed_by: String::from("Review <key@review.example>"),
            fingerprint: String::from(other),
        })
    );
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "n\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_prompt_for_another_repository_is_answered_no() {
    let dir = tempdir("confirm-other");
    let url = "https://review.example/current";
    let other = "https://other.example/current";
    let answers = dir.join("answers");
    let argv = dir.join("argv");
    let script = recording_key_script(other, "Other <other@example>", KEY_FP, &answers, &argv);
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("another repository prompt is refused");
    let SyncFailure::Detail(detail) = failure else {
        panic!("expected a detail failure, got {failure:?}");
    };
    assert!(detail.contains("another repository"), "{detail}");
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "n\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_second_prompt_after_approval_gets_eof_not_yes() {
    let dir = tempdir("confirm-second");
    let url = "https://review.example/current";
    let name = "Review <key@review.example>";
    let other = "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99";
    let answers = dir.join("answers");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' '{url}' '{name}' '{KEY_FP}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer\n      printf '%s\\n' \"$answer\" > '{answers}'\n      printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' '{url}' '{name}' '{other}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer2\n      printf '%s\\n' \"${{answer2:-EOF}}\" >> '{answers}'\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n",
        answers = answers.display(),
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("a second prompt is refused");
    let SyncFailure::Detail(detail) = failure else {
        panic!("expected a detail failure, got {failure:?}");
    };
    assert!(detail.contains("additional"), "{detail}");
    assert_eq!(
        fs::read_to_string(&answers).expect("answers"),
        "y\nEOF\n",
        "the approval is single use"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_malformed_prompt_is_answered_no() {
    let dir = tempdir("confirm-malformed");
    let url = "https://review.example/current";
    let answers = dir.join("answers");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf 'Fingerprint: not-a-fingerprint\\n'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer\n      printf '%s\\n' \"${{answer:-EOF}}\" > '{answers}'\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n",
        answers = answers.display(),
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("a malformed prompt is refused");
    let SyncFailure::Detail(detail) = failure else {
        panic!("expected a detail failure, got {failure:?}");
    };
    assert!(detail.contains("malformed"), "{detail}");
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "n\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unexpected_confirmation_prompt_is_denied() {
    let dir = tempdir("confirm-unexpected");
    let url = "https://review.example/current";
    let answers = dir.join("answers");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf 'Do you want to continue? [Y/n] ' >&2\n      IFS= read -r answer\n      printf '%s\\n' \"${{answer:-EOF}}\" > '{answers}'\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n",
        answers = answers.display(),
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("an unexpected prompt is refused");
    assert!(
        matches!(failure, SyncFailure::Detail(ref detail) if detail.contains("unexpected")),
        "{failure:?}"
    );
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "n\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_silent_sync_times_out_without_an_answer() {
    let dir = tempdir("confirm-timeout");
    let url = "https://review.example/current";
    let script = "#!/bin/sh\ncase \"$1\" in\n  -S) sleep 5 ;;\n  *) exit 9 ;;\nesac\n";
    let bin = write_fake_xbps(&dir, script);
    let started = Instant::now();
    let failure = with_fake_xbps(&bin, || sync_confirmed(url, KEY_FP, None, 150))
        .expect_err("a silent sync times out");
    assert!(
        matches!(failure, SyncFailure::Detail(ref detail) if detail.contains("timed out")),
        "{failure:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "bounded timeout"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_confirmed_sync_that_terminates_is_a_detail() {
    let dir = tempdir("confirm-signal");
    let url = "https://review.example/current";
    let script = "#!/bin/sh\ncase \"$1\" in\n  -S) kill -TERM $$ ;;\n  *) exit 9 ;;\nesac\n";
    let bin = write_fake_xbps(&dir, script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("a signalled sync fails");
    assert!(matches!(failure, SyncFailure::Detail(_)), "{failure:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_helper_refuses_an_invalid_fingerprint_before_spawning() {
    let url = "https://review.example/current";
    for fingerprint in ["", "not-a-fingerprint", "AA:BB:CC:DD"] {
        let failure = sync_and_check_confirmed(url, fingerprint)
            .expect_err("an invalid fingerprint is refused");
        assert!(
            matches!(failure, SyncFailure::Detail(ref detail) if detail.contains("fingerprint")),
            "{fingerprint:?}: {failure:?}"
        );
    }
}

#[test]
fn the_helper_refuses_a_non_https_url_before_spawning() {
    let failure = sync_and_check_confirmed("http://review.example/current", KEY_FP)
        .expect_err("plain HTTP is refused");
    assert!(
        matches!(failure, SyncFailure::Detail(ref detail) if detail.contains("refused")),
        "{failure:?}"
    );
}

fn real_signing_ready() -> bool {
    let check = |tool: &str, arg: &str| {
        Command::new(tool)
            .arg(arg)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    };
    check("xbps-install", "-V")
        && check("xbps-query", "-V")
        && check("xbps-rindex", "-V")
        && check("openssl", "version")
}

fn host_arch() -> String {
    Command::new("xbps-uhelper")
        .arg("arch")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|arch| arch.trim().to_owned())
        .filter(|arch| !arch.is_empty())
        .unwrap_or_else(|| std::env::consts::ARCH.to_owned())
}

fn make_key(dir: &Path, name: &str) -> PathBuf {
    let key = dir.join(name);
    let output = Command::new("openssl")
        .args(["genrsa", "-traditional", "-out"])
        .arg(&key)
        .arg("2048")
        .output()
        .expect("openssl runs");
    assert!(
        output.status.success(),
        "openssl genrsa failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    key
}

fn signed_repo(dir: &Path, key: &Path, arch: &str, signer: &str) -> PathBuf {
    use std::io::Write as _;

    let repo = dir.join("repo");
    fs::create_dir_all(&repo).expect("repo dir");
    let index = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>foo</key><dict><key>pkgname</key><string>foo</string><key>pkgver</key><string>foo-1.0_1</string><key>architecture</key><string>x86_64</string></dict></dict></plist>
"#;
    let mut tar = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar);
        for (name, bytes) in [
            ("index.plist", index.as_bytes()),
            ("index-meta.plist", b"".as_slice()),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, name, bytes)
                .expect("tar entry");
        }
        builder.finish().expect("tar finish");
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&tar).expect("gzip");
    let repodata = encoder.finish().expect("gzip finish");
    fs::write(repo.join(format!("{arch}-repodata")), repodata).expect("repodata");
    let output = Command::new("xbps-rindex")
        .args(["-s", "--privkey"])
        .arg(key)
        .args(["--signedby", signer])
        .arg(&repo)
        .output()
        .expect("xbps-rindex runs");
    assert!(
        output.status.success(),
        "xbps-rindex sign failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    repo
}

fn root_with_dirs(dir: &Path, arch: &str) -> PathBuf {
    let root = dir.join("root");
    fs::create_dir_all(root.join("var/db/xbps")).expect("metadir");
    fs::create_dir_all(root.join("etc/xbps.d")).expect("confdir");
    fs::create_dir_all(root.join("usr/share/xbps.d")).expect("sysconfdir");
    fs::write(
        root.join("usr/share/xbps.d/xbps-arch.conf"),
        format!("architecture={arch}\n"),
    )
    .expect("arch conf");
    root
}

fn key_files(root: &Path) -> Vec<String> {
    let keys = root.join("var/db/xbps/keys");
    let Ok(entries) = fs::read_dir(&keys) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn real_xbps_imports_only_the_confirmed_key_and_keeps_trusted_ones() {
    if !real_signing_ready() {
        eprintln!("xbps-rindex or openssl missing; real key import check skipped");
        return;
    }
    let _lock = BIN_DIR_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let dir = tempdir("real-confirm-ok");
    let arch = host_arch();
    let key = make_key(&dir, "key.pem");
    let repo = signed_repo(&dir, &key, &arch, "Test <test@example.org>");
    let repo_url = repo.to_string_lossy().into_owned();
    let probe =
        key_from_repodata(&repo, "https://example.invalid/current", &arch).expect("probe key");
    assert_eq!(probe.signed_by, "Test <test@example.org>");
    let fingerprint = probe.fingerprint;
    let root = root_with_dirs(&dir, &arch);
    assert_eq!(
        sync_confirmed(&repo_url, &fingerprint, Some(&root), 30_000),
        Ok(())
    );
    let key_path = root
        .join("var/db/xbps/keys")
        .join(format!("{fingerprint}.plist"));
    let bytes = fs::read(&key_path).expect("the confirmed key is stored");
    assert_eq!(key_files(&root), [format!("{fingerprint}.plist")]);
    assert_eq!(
        sync_confirmed(&repo_url, &fingerprint, Some(&root), 30_000),
        Ok(()),
        "an already trusted key needs no prompt"
    );
    assert_eq!(fs::read(&key_path).expect("key still there"), bytes);
    assert_eq!(key_files(&root), [format!("{fingerprint}.plist")]);

    let other_dir = dir.join("other");
    fs::create_dir_all(&other_dir).expect("other dir");
    let key2 = make_key(&dir, "key2.pem");
    let repo2 = signed_repo(&other_dir, &key2, &arch, "Other <other@example.org>");
    let repo2_url = repo2.to_string_lossy().into_owned();
    let failure = sync_confirmed(&repo2_url, &fingerprint, Some(&root), 30_000)
        .expect_err("a different repository key is refused");
    match failure {
        SyncFailure::KeyImport(key) => {
            assert_ne!(key.fingerprint, fingerprint);
            assert_eq!(key.url, repo2_url);
        }
        other => panic!("expected a key import, got {other:?}"),
    }
    assert_eq!(fs::read(&key_path).expect("trusted key untouched"), bytes);
    assert_eq!(
        key_files(&root),
        [format!("{fingerprint}.plist")],
        "no unapproved key was stored and the trusted key stayed"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn real_xbps_rejects_a_key_that_changed_after_the_probe() {
    if !real_signing_ready() {
        eprintln!("xbps-rindex or openssl missing; real key change check skipped");
        return;
    }
    let _lock = BIN_DIR_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let dir = tempdir("real-confirm-change");
    let arch = host_arch();
    let key1 = make_key(&dir, "key1.pem");
    let repo = signed_repo(&dir, &key1, &arch, "Test <test@example.org>");
    let repo_url = repo.to_string_lossy().into_owned();
    let probed =
        key_from_repodata(&repo, "https://example.invalid/current", &arch).expect("probe key");
    let key2 = make_key(&dir, "key2.pem");
    let output = Command::new("xbps-rindex")
        .args(["-s", "--privkey"])
        .arg(&key2)
        .args(["--signedby", "Other <other@example.org>"])
        .arg(&repo)
        .output()
        .expect("xbps-rindex runs");
    assert!(output.status.success());
    let root = root_with_dirs(&dir, &arch);
    let failure = sync_confirmed(&repo_url, &probed.fingerprint, Some(&root), 30_000)
        .expect_err("a changed key is refused");
    let SyncFailure::KeyImport(key) = failure else {
        panic!("expected a key import, got {failure:?}");
    };
    assert_ne!(key.fingerprint, probed.fingerprint);
    assert_eq!(key.url, repo_url);
    assert!(
        key_files(&root).is_empty(),
        "the changed key is not trusted"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn real_xbps_signature_by_cannot_forge_a_confirmed_prompt() {
    if !real_signing_ready() {
        eprintln!("xbps-rindex or openssl missing; real injection check skipped");
        return;
    }
    let _lock = BIN_DIR_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let dir = tempdir("real-confirm-forge");
    let arch = host_arch();
    let key = make_key(&dir, "key.pem");
    let fake = "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99";
    let padding = "A".repeat(6000);
    let signer = format!(
        "Name\"\nFingerprint: {fake}\nDo you want to import this public key? [Y/n] {padding}"
    );
    let repo = signed_repo(&dir, &key, &arch, &signer);
    let repo_url = repo.to_string_lossy().into_owned();
    let root = root_with_dirs(&dir, &arch);
    let failure = sync_confirmed(&repo_url, fake, Some(&root), 30_000)
        .expect_err("a forged prompt is refused");
    assert!(matches!(failure, SyncFailure::Detail(_)), "{failure:?}");
    assert!(
        key_files(&root).is_empty(),
        "no key may be trusted from a forged prompt"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn real_xbps_confirmed_sync_ignores_another_configured_repository() {
    if !real_signing_ready() {
        eprintln!("xbps-rindex or openssl missing; real isolation check skipped");
        return;
    }
    let _lock = BIN_DIR_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let dir = tempdir("real-confirm-isolation");
    let arch = host_arch();
    let key1 = make_key(&dir, "key1.pem");
    let repo1 = signed_repo(&dir, &key1, &arch, "One <one@example.org>");
    let probe =
        key_from_repodata(&repo1, "https://example.invalid/current", &arch).expect("probe key");
    let fingerprint = probe.fingerprint;
    let other_dir = dir.join("other");
    fs::create_dir_all(&other_dir).expect("other dir");
    let key2 = make_key(&dir, "key2.pem");
    let repo2 = signed_repo(&other_dir, &key2, &arch, "Two <two@example.org>");
    let root = root_with_dirs(&dir, &arch);
    fs::write(
        root.join("etc/xbps.d/10-other.conf"),
        format!("repository={}\n", repo2.display()),
    )
    .expect("other conf");
    let repo_url = repo1.to_string_lossy().into_owned();
    assert_eq!(
        sync_confirmed(&repo_url, &fingerprint, Some(&root), 30_000),
        Ok(())
    );
    assert_eq!(key_files(&root), [format!("{fingerprint}.plist")]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn multiple_unexpected_keys_are_all_denied() {
    let dir = tempdir("confirm-multiple");
    let url = "https://review.example/current";
    let first = "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99";
    let second = "11:22:33:44:55:66:77:88:99:aa:bb:cc:dd:ee:ff:00";
    let answers = dir.join("answers");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' '{url}' 'One <one@example>' '{first}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer\n      printf '%s\\n' \"$answer\" > '{answers}'\n      printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' '{url}' 'Two <two@example>' '{second}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer2\n      printf '%s\\n' \"${{answer2:-EOF}}\" >> '{answers}'\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n",
        answers = answers.display(),
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("unexpected keys are refused");
    match failure {
        SyncFailure::KeyImport(key) => assert_eq!(key.fingerprint, first),
        other => panic!("expected the first key import, got {other:?}"),
    }
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "n\nEOF\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_incomplete_prompt_is_refused_without_an_answer() {
    let dir = tempdir("confirm-incomplete");
    let url = "https://review.example/current";
    let answers = dir.join("answers");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\n' '{url}' 'Name <mail@example>'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer\n      printf '%s\\n' \"${{answer:-EOF}}\" > '{answers}'\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n",
        answers = answers.display(),
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("an incomplete prompt is refused");
    assert!(
        matches!(failure, SyncFailure::Detail(ref detail) if detail.contains("malformed")),
        "{failure:?}"
    );
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "n\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_injected_fingerprint_line_is_not_approved() {
    let dir = tempdir("confirm-injected");
    let url = "https://review.example/current";
    let actual = "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99";
    let answers = dir.join("answers");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '\\140%s\\047 repository has been RSA signed by \"Evil\"\\nFingerprint: %s\\n' '{url}' '{KEY_FP}'\n      printf 'Fingerprint: %s\\n' '{actual}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer\n      printf '%s\\n' \"${{answer:-EOF}}\" > '{answers}'\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n",
        answers = answers.display(),
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check_confirmed(url, KEY_FP))
        .expect_err("an injected fingerprint is refused");
    assert!(
        matches!(failure, SyncFailure::Detail(ref detail) if detail.contains("malformed")),
        "{failure:?}"
    );
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "n\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unconfirmed_sync_targets_only_the_url_and_never_answers_yes() {
    let dir = tempdir("sync-only-url");
    let url = "https://review.example/current";
    let answers = dir.join("answers");
    let argv = dir.join("argv");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -S) printf '%s\\n' \"$@\" > '{argv}'\n      printf '\\140%s\\047 repository has been RSA signed by \"%s\"\\nFingerprint: %s\\n' '{url}' 'Name <mail@example>' '{KEY_FP}'\n      printf 'Do you want to import this public key? [Y/n] ' >&2\n      IFS= read -r answer\n      printf '%s\\n' \"${{answer:-EOF}}\" > '{answers}'\n      exit 1 ;;\n  *) exit 9 ;;\nesac\n",
        answers = answers.display(),
        argv = argv.display(),
    );
    let bin = write_fake_xbps(&dir, &script);
    let failure = with_fake_xbps(&bin, || sync_and_check(url))
        .expect_err("an unknown key comes back as key import");
    assert!(matches!(failure, SyncFailure::KeyImport(_)), "{failure:?}");
    assert_eq!(fs::read_to_string(&answers).expect("answers"), "EOF\n");
    let args: Vec<String> = fs::read_to_string(&argv)
        .expect("argv")
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(args, ["-S", "-i", "-R", url]);
    let _ = fs::remove_dir_all(&dir);
}
