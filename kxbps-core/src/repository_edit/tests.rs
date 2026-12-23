use super::*;

use crate::test_support::temp_dir;

#[test]
fn a_stale_temp_file_is_replaced() {
    let dir = temp_dir("repos-stale");
    let url = "https://repo.example.org/current";
    let path = dir.join(file_name(url));
    let temporary = path.with_extension("conf.kxbps-tmp");
    fs::write(&temporary, b"stale").expect("stale temp");

    let (written, outcome) = add_tracked(&dir, url).expect("written");
    assert_eq!(written, path);
    assert_eq!(outcome, AddOutcome::Created);
    assert_eq!(fs::read_to_string(&path).expect("read"), content(url));
    assert!(!temporary.exists());
    assert_eq!(fs::read_dir(&dir).expect("list").count(), 1);
    fs::remove_dir_all(&dir).expect("remove");
}

#[test]
fn a_symlink_at_the_temp_path_is_not_followed() {
    let dir = temp_dir("repos-temp-symlink");
    let target = dir.join("target.txt");
    fs::write(&target, b"untouched").expect("target");
    let url = "https://repo.example.org/current";
    let path = dir.join(file_name(url));
    let temporary = path.with_extension("conf.kxbps-tmp");
    std::os::unix::fs::symlink(&target, &temporary).expect("symlink");

    let (written, outcome) = add_tracked(&dir, url).expect("written");
    assert_eq!(written, path);
    assert_eq!(outcome, AddOutcome::Created);
    assert_eq!(fs::read(&target).expect("target read"), b"untouched");
    assert!(!temporary.exists());
    assert_eq!(fs::read_to_string(&path).expect("read"), content(url));
    fs::remove_dir_all(&dir).expect("remove");
}

#[test]
fn control_characters_are_refused_in_urls() {
    for ch in ['\0', '\n', '\r', '\t', '\x1b', '\x7f'] {
        let url = format!("https://repo.example.org/a{ch}b");
        assert_eq!(check_url(&url), Err(RepoError::UrlRefused), "{ch:?}");
    }
    for url in [
        "https://repo.example.org/current",
        "https://repo.example.org:8443/current",
        "https://khame.github.io/void-packages/",
    ] {
        assert!(check_url(url).is_ok(), "{url}");
    }
}

#[test]
fn invalid_hosts_and_c1_controls_are_refused() {
    for url in [
        "https://user@repo.example.org/current",
        "https://[::1]/current",
    ] {
        assert_eq!(check_url(url), Err(RepoError::UrlRefused), "{url}");
    }
    for ch in ['\u{0090}', '\u{009b}'] {
        let url = format!("https://repo.example.org/a{ch}b");
        assert_eq!(check_url(&url), Err(RepoError::UrlRefused), "{ch:?}");
    }
}

#[test]
fn a_temp_file_is_removed_on_error() {
    let dir = temp_dir("repos-temp-error");
    let url = "https://repo.example.org/current";
    let path = dir.join(file_name(url));
    let temporary = path.with_extension("conf.kxbps-tmp");

    let error = write_temp_and_rename(&temporary, &path, content(url).as_bytes(), |_, _| {
        Err(io::Error::other("rename failed"))
    })
    .expect_err("rename must fail");
    assert_eq!(error, RepoError::Io);
    assert!(!temporary.exists(), "temp must be removed");
    assert!(!path.exists());
    fs::remove_dir_all(&dir).expect("remove");
}

#[test]
fn only_absolute_https_urls_are_accepted() {
    assert!(check_url("https://repo.example.org/current").is_ok());
    assert!(check_url("https://khame.github.io/void-packages/").is_ok());
    assert_eq!(
        check_url("http://repo.example.org/"),
        Err(RepoError::UrlRefused)
    );
    assert_eq!(
        check_url("https://repo.example.org/?x=1"),
        Err(RepoError::UrlRefused)
    );
    assert_eq!(
        check_url("https://repo.example.org/#top"),
        Err(RepoError::UrlRefused)
    );
    assert_eq!(
        check_url(" https://repo.example.org/"),
        Err(RepoError::UrlRefused)
    );
    assert_eq!(check_url("https://"), Err(RepoError::UrlRefused));
}

#[test]
fn two_repositories_on_one_host_get_different_names() {
    // multilib and nonfree share a host.
    // They differ in the last segment.
    let multilib = file_name("https://repo-de.voidlinux.org/current/multilib");
    let nonfree = file_name("https://repo-de.voidlinux.org/current/nonfree");
    assert_ne!(multilib, nonfree, "{multilib} names both repositories");
    assert!(multilib.starts_with(FILE_PREFIX) && nonfree.starts_with(FILE_PREFIX));
}

#[test]
fn the_file_name_is_stable_and_inside_the_prefix() {
    assert_eq!(
        file_name("https://repo.example.org/current"),
        "20-kxbps-repo-example-org-current.conf"
    );
    assert_eq!(
        file_name("https://khame.github.io/void-packages/"),
        "20-kxbps-khame-github-io-void-packages.conf"
    );
    assert_eq!(
        file_name("https://repo.example.org/"),
        "20-kxbps-repo-example-org.conf"
    );
    // Long path is cut, not rejected.
    // Prefix, host and start stay readable.
    let long = format!("https://repo.example.org/{}", "segment/".repeat(40));
    let name = file_name(&long);
    assert!(
        name.starts_with("20-kxbps-repo-example-org-segment"),
        "{name}"
    );
    assert!(name.len() <= FILE_PREFIX.len() + MAX_SLUG + ".conf".len());
}

#[test]
fn adding_writes_one_repository_line() {
    let dir = temp_dir("add");
    let url = "https://repo.example.org/current";
    let path = add(&dir, url).expect("written");
    assert_eq!(path, dir.join(file_name(url)));
    let text = fs::read_to_string(&path).expect("read");
    assert!(text.contains("repository=https://repo.example.org/current"));
    assert_eq!(fs::read_dir(&dir).expect("list").count(), 1, "no temp left");
}

#[test]
fn adding_the_same_url_twice_is_not_an_error() {
    let dir = temp_dir("twice");
    let url = "https://repo.example.org/current";
    add(&dir, url).expect("first");
    add(&dir, url).expect("second");
}

#[test]
fn a_failed_sync_removes_the_new_file() {
    let dir = temp_dir("sync-new");
    let url = "https://repo.example.org/current";
    let result = add_with_sync(&dir, url, &|_| {
        Err(SyncFailure::Detail(String::from("network is down")))
    });
    assert_eq!(
        result,
        Err(AddSyncError::SyncFailed(String::from("network is down")))
    );
    assert_eq!(
        fs::read_dir(&dir).expect("list").count(),
        0,
        "a repository xbps cannot read must not stay configured"
    );
}

#[test]
fn the_sync_check_receives_the_added_url() {
    let dir = temp_dir("sync-url");
    let url = "https://repo.example.org/current/musl";
    let result = add_with_sync(&dir, url, &|checked| {
        assert_eq!(checked, url);
        Err(SyncFailure::Detail(String::from("no index")))
    });
    assert!(matches!(result, Err(AddSyncError::SyncFailed(_))));
    assert_eq!(fs::read_dir(&dir).expect("list").count(), 0);
}

#[test]
fn a_failed_sync_keeps_a_file_that_was_already_there() {
    let dir = temp_dir("sync-existing");
    let url = "https://repo.example.org/current";
    let path = add(&dir, url).expect("written");
    let result = add_with_sync(&dir, url, &|_| {
        Err(SyncFailure::Detail(String::from("network is down")))
    });
    assert!(matches!(result, Err(AddSyncError::SyncFailed(_))));
    assert!(path.exists(), "the earlier configuration must stay");
}

#[test]
fn a_failed_rollback_is_reported() {
    let dir = temp_dir("sync-rollback");
    let url = "https://repo.example.org/current";
    let result = add_with_sync_using(
        &dir,
        url,
        &|_| Err(SyncFailure::Detail(String::from("network is down"))),
        &|_| Err(io::Error::other("read-only")),
    );
    match result {
        Err(AddSyncError::RollbackFailed(detail)) => {
            assert!(detail.contains("network is down"), "{detail}");
            assert!(detail.contains("read-only"), "{detail}");
        }
        other => panic!("expected a rollback failure, got {other:?}"),
    }
    assert_eq!(
        fs::read_dir(&dir).expect("list").count(),
        1,
        "the file the rollback could not remove stays"
    );
}

#[test]
fn a_key_import_failure_removes_the_new_file_and_reports_the_key() {
    let dir = temp_dir("sync-key");
    let url = "https://repo.example.org/current";
    let result = add_with_sync(&dir, url, &|_| Err(SyncFailure::KeyImport(key())));
    assert_eq!(result, Err(AddSyncError::KeyImport(key())));
    assert_eq!(fs::read_dir(&dir).expect("list").count(), 0);
}

#[test]
fn a_key_import_failure_keeps_a_file_that_was_already_there() {
    let dir = temp_dir("sync-key-existing");
    let url = "https://repo.example.org/current";
    let path = add(&dir, url).expect("written");
    let result = add_with_sync(&dir, url, &|_| Err(SyncFailure::KeyImport(key())));
    assert_eq!(result, Err(AddSyncError::KeyImport(key())));
    assert!(path.exists());
}

#[test]
fn a_failed_rollback_after_a_key_import_names_the_key() {
    let dir = temp_dir("sync-key-rollback");
    let url = "https://repo.example.org/current";
    let result = add_with_sync_using(&dir, url, &|_| Err(SyncFailure::KeyImport(key())), &|_| {
        Err(io::Error::other("read-only"))
    });
    match result {
        Err(AddSyncError::RollbackFailed(detail)) => {
            assert!(detail.contains("df:ec:10:ef"), "{detail}");
            assert!(detail.contains("read-only"), "{detail}");
        }
        other => panic!("expected a rollback failure, got {other:?}"),
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_successful_sync_keeps_the_file_and_reports_the_outcome() {
    let dir = temp_dir("sync-ok");
    let url = "https://repo.example.org/current";
    assert_eq!(
        add_with_sync(&dir, url, &|_| Ok(())),
        Ok(AddOutcome::Created)
    );
    assert_eq!(
        add_with_sync(&dir, url, &|_| Ok(())),
        Ok(AddOutcome::AlreadyThere)
    );
}

#[test]
fn a_refused_edit_never_syncs() {
    let dir = temp_dir("sync-refused");
    let result = add_with_sync(&dir, "http://plain.example/", &|_| {
        panic!("a refused URL must not reach the sync")
    });
    assert_eq!(result, Err(AddSyncError::Refused(RepoError::UrlRefused)));
    assert_eq!(fs::read_dir(&dir).expect("list").count(), 0);
}

#[test]
fn a_foreign_file_at_the_same_name_is_left_alone() {
    let dir = temp_dir("foreign");
    let url = "https://repo.example.org/current";
    let path = dir.join(file_name(url));
    fs::write(&path, "repository=https://other.example.org/current\n").expect("write");
    assert_eq!(add(&dir, url), Err(RepoError::AlreadyPresent));
    assert!(path.exists());
}

/// Prefix is not a permission.
/// Any repository file can be removed.
#[test]
fn removing_takes_any_single_repository_file() {
    let dir = temp_dir("remove");
    fs::write(dir.join("99-stays.conf"), "repository=https://stays/\n").expect("write");

    let path = add(&dir, "https://repo.example.org/current").expect("written");
    let name = path
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    remove(&dir, &name).expect("removed");
    assert!(!path.exists());

    fs::write(
        dir.join("00-repository-main.conf"),
        "repository=https://x/\n",
    )
    .expect("write");
    remove(&dir, "00-repository-main.conf").expect("removed");
    assert!(!dir.join("00-repository-main.conf").exists());

    assert_eq!(remove(&dir, "../etc/passwd"), Err(RepoError::NotManaged));
    assert_eq!(remove(&dir, "notes.txt"), Err(RepoError::NotManaged));
    assert_eq!(
        remove(&dir, "99-stays.conf"),
        Err(RepoError::LastRepository)
    );
    assert!(dir.join("99-stays.conf").exists());
}

#[test]
fn a_repository_in_the_system_directory_counts_as_left() {
    let dir = temp_dir("last-system");
    let system = temp_dir("last-system-usr");
    fs::write(dir.join("10-mine.conf"), "repository=https://mine/\n").expect("write");
    fs::write(system.join("00-main.conf"), "repository=https://main/\n").expect("write");
    remove_keeping(&dir, &[&system], "10-mine.conf").expect("removed");
    assert!(!dir.join("10-mine.conf").exists());
}

#[test]
fn a_symlink_is_not_removed() {
    let dir = temp_dir("symlink");
    fs::write(dir.join("99-stays.conf"), "repository=https://stays/\n").expect("write");
    fs::write(dir.join("real.conf"), "repository=https://a/\n").expect("write");
    std::os::unix::fs::symlink(dir.join("real.conf"), dir.join("link.conf")).expect("link");
    assert_eq!(remove(&dir, "link.conf"), Err(RepoError::NotManaged));
    assert!(dir.join("real.conf").exists());
}

#[test]
fn a_file_with_two_repositories_is_not_removed() {
    let dir = temp_dir("two");
    let name = format!("{FILE_PREFIX}two.conf");
    fs::write(
        dir.join(&name),
        "repository=https://a/\nrepository=https://b/\n",
    )
    .expect("write");
    assert_eq!(remove(&dir, &name), Err(RepoError::NotManaged));
    assert!(dir.join(&name).exists());
}

fn official_file(dir: &Path, name: &str, tail: &str) {
    fs::write(
        dir.join(name),
        format!("repository=https://repo-fi.voidlinux.org/current/{tail}\n"),
    )
    .expect("write");
}

fn another_repository(dir: &Path) {
    fs::write(
        dir.join("00-repository-main.conf"),
        "repository=https://repo-fi.voidlinux.org/current\n",
    )
    .expect("write");
}

fn official() -> BTreeSet<String> {
    BTreeSet::from([String::from("https://repo-fi.voidlinux.org/")])
}

fn never_installed(_: &str) -> Result<bool, String> {
    panic!("the package query must not run")
}

fn never_removed(_: &str) -> Result<(), PackageFailure> {
    panic!("the package removal must not run")
}

fn never_file(_: &Path) -> io::Result<()> {
    panic!("the file removal must not run")
}

#[test]
fn disabling_both_removes_the_package_then_the_file() {
    let etc = temp_dir("disable-both");
    let usr = temp_dir("disable-both-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    official_file(&usr, "10-repository-multilib.conf", "multilib");
    another_repository(&usr);
    let mut packages = Vec::new();
    let mut files = Vec::new();
    let outcome = disable_official(
        "multilib",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(true),
        &mut |package| {
            packages.push(package.to_owned());
            Ok(())
        },
        &mut |path| {
            files.push(path.to_path_buf());
            fs::remove_file(path)
        },
    )
    .expect("disabled");
    assert_eq!(
        outcome,
        DisableOutcome {
            package_removed: true,
            file_removed: true
        }
    );
    assert_eq!(packages, ["void-repo-multilib"]);
    assert_eq!(files, [etc.join("10-repository-multilib.conf")]);
    assert!(!etc.join("10-repository-multilib.conf").exists());
}

#[test]
fn disabling_an_override_only_removes_the_file() {
    let etc = temp_dir("disable-override");
    let usr = temp_dir("disable-override-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    another_repository(&usr);
    let outcome = disable_official(
        "multilib",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(false),
        &mut never_removed,
        &mut |path| fs::remove_file(path),
    )
    .expect("disabled");
    assert_eq!(
        outcome,
        DisableOutcome {
            package_removed: false,
            file_removed: true
        }
    );
    assert!(!etc.join("10-repository-multilib.conf").exists());
}

#[test]
fn disabling_a_package_only_removes_the_package() {
    let etc = temp_dir("disable-package");
    let usr = temp_dir("disable-package-usr");
    official_file(&usr, "10-repository-multilib.conf", "multilib");
    another_repository(&etc);
    let mut packages = Vec::new();
    let outcome = disable_official(
        "multilib",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(true),
        &mut |package| {
            packages.push(package.to_owned());
            Ok(())
        },
        &mut never_file,
    )
    .expect("disabled");
    assert_eq!(
        outcome,
        DisableOutcome {
            package_removed: true,
            file_removed: false
        }
    );
    assert_eq!(packages, ["void-repo-multilib"]);
}

#[test]
fn disabling_nothing_is_already_done() {
    let etc = temp_dir("disable-none");
    let usr = temp_dir("disable-none-usr");
    let outcome = disable_official(
        "debug",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(false),
        &mut never_removed,
        &mut never_file,
    )
    .expect("already disabled");
    assert_eq!(
        outcome,
        DisableOutcome {
            package_removed: false,
            file_removed: false
        }
    );
}

#[test]
fn a_wrong_repository_in_the_override_is_refused_before_anything_runs() {
    let etc = temp_dir("disable-wrong");
    let usr = temp_dir("disable-wrong-usr");
    official_file(&etc, "10-repository-multilib.conf", "nonfree");
    assert_eq!(
        disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut never_installed,
            &mut never_removed,
            &mut never_file,
        ),
        Err(DisableError::WrongRepository)
    );
    assert!(etc.join("10-repository-multilib.conf").exists());
}

#[test]
fn an_unknown_id_is_refused_before_anything_runs() {
    let etc = temp_dir("disable-unknown");
    let usr = temp_dir("disable-unknown-usr");
    for id in ["", "void-repo-multilib", "../multilib", "MULTILIB"] {
        assert_eq!(
            disable_official(
                id,
                &etc,
                &usr,
                &official(),
                &mut never_installed,
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::UnknownExtra),
            "{id}"
        );
    }
}

#[test]
fn a_symlink_override_is_refused_before_anything_runs() {
    let etc = temp_dir("disable-symlink");
    let usr = temp_dir("disable-symlink-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    std::os::unix::fs::symlink(
        etc.join("10-repository-multilib.conf"),
        etc.join("20-repository-debug.conf"),
    )
    .expect("link");
    assert_eq!(
        disable_official(
            "debug",
            &etc,
            &usr,
            &official(),
            &mut never_installed,
            &mut never_removed,
            &mut never_file,
        ),
        Err(DisableError::NotManaged)
    );
}

#[test]
fn a_package_removal_failure_keeps_the_override() {
    let etc = temp_dir("disable-package-fails");
    let usr = temp_dir("disable-package-fails-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    another_repository(&usr);
    let failure = PackageFailure {
        code: Some(2),
        detail: String::from("package database is locked"),
    };
    assert_eq!(
        disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(true),
            &mut |_| Err(failure.clone()),
            &mut never_file,
        ),
        Err(DisableError::PackageFailed(failure))
    );
    assert!(etc.join("10-repository-multilib.conf").exists());
}

#[test]
fn a_file_removal_failure_reports_the_package_was_removed() {
    let etc = temp_dir("disable-file-fails");
    let usr = temp_dir("disable-file-fails-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    another_repository(&usr);
    match disable_official(
        "multilib",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(true),
        &mut |_| Ok(()),
        &mut |_| Err(io::Error::other("read-only")),
    ) {
        Err(DisableError::FileFailed(detail)) => {
            assert!(detail.contains("read-only"), "{detail}");
        }
        other => panic!("expected a file failure, got {other:?}"),
    }
    assert!(etc.join("10-repository-multilib.conf").exists());
}

#[test]
fn a_missing_file_at_removal_time_is_success() {
    let etc = temp_dir("disable-file-gone");
    let usr = temp_dir("disable-file-gone-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    another_repository(&usr);
    let outcome = disable_official(
        "multilib",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(true),
        &mut |_| Ok(()),
        &mut |_| Err(io::Error::from(io::ErrorKind::NotFound)),
    )
    .expect("the target is gone");
    assert_eq!(
        outcome,
        DisableOutcome {
            package_removed: true,
            file_removed: false
        }
    );
}

#[test]
fn a_package_query_failure_stops_before_any_change() {
    let etc = temp_dir("disable-query-fails");
    let usr = temp_dir("disable-query-fails-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    assert_eq!(
        disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Err(String::from("pkgdb is unreadable")),
            &mut never_removed,
            &mut never_file,
        ),
        Err(DisableError::PackageStateUnknown(String::from(
            "pkgdb is unreadable"
        )))
    );
    assert!(etc.join("10-repository-multilib.conf").exists());
}

#[test]
fn the_last_repository_is_kept_when_both_targets_go() {
    let etc = temp_dir("disable-last-both");
    let usr = temp_dir("disable-last-both-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    official_file(&usr, "10-repository-multilib.conf", "multilib");
    assert_eq!(
        disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(true),
            &mut never_removed,
            &mut never_file,
        ),
        Err(DisableError::LastRepository)
    );
}

#[test]
fn the_last_repository_is_kept_for_an_override_only() {
    let etc = temp_dir("disable-last-override");
    let usr = temp_dir("disable-last-override-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    assert_eq!(
        disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut never_file,
        ),
        Err(DisableError::LastRepository)
    );
}

#[test]
fn a_third_party_override_is_refused_before_any_side_effect() {
    for (id, tail) in [("debug", "debug"), ("nonfree", "nonfree")] {
        let etc = temp_dir("disable-third-party");
        let usr = temp_dir("disable-third-party-usr");
        let file = crate::official_repo::official(id).expect("mapping").file;
        fs::write(
            etc.join(file),
            format!("repository=https://vendor.example/current/{tail}\n"),
        )
        .expect("write");
        assert_eq!(
            disable_official(
                id,
                &etc,
                &usr,
                &official(),
                &mut never_installed,
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::WrongRepository),
            "{id}"
        );
        assert!(etc.join(file).exists(), "{id}");
    }
}

#[test]
fn a_third_party_override_is_not_deleted() {
    for (id, tail) in [("debug", "debug"), ("nonfree", "nonfree")] {
        let etc = temp_dir("disable-third-party-delete");
        let usr = temp_dir("disable-third-party-delete-usr");
        let file = crate::official_repo::official(id).expect("mapping").file;
        another_repository(&usr);
        fs::write(
            etc.join(file),
            format!("repository=https://vendor.example/current/{tail}\n"),
        )
        .expect("write");
        let result = disable_official(
            id,
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut |path| fs::remove_file(path),
        );
        assert_eq!(result, Err(DisableError::WrongRepository), "{id}");
        assert!(etc.join(file).exists(), "{id}");
    }
}

#[test]
fn lookalike_official_hosts_and_paths_are_refused() {
    for url in [
        "https://repo-fi.voidlinux.org.evil/current/debug",
        "https://repo-fi.voidlinux.org/void/current/debug",
        "https://repo-fi.voidlinux.org/current/debug/",
    ] {
        let etc = temp_dir("disable-lookalike");
        let usr = temp_dir("disable-lookalike-usr");
        fs::write(
            etc.join("20-repository-debug.conf"),
            format!("repository={url}\n"),
        )
        .expect("write");
        assert_eq!(
            disable_official(
                "debug",
                &etc,
                &usr,
                &official(),
                &mut never_installed,
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::WrongRepository),
            "{url}"
        );
        assert!(etc.join("20-repository-debug.conf").exists(), "{url}");
    }
}

#[test]
fn an_official_base_with_the_wrong_tail_is_refused() {
    for (id, file, url) in [
        (
            "multilib",
            "10-repository-multilib.conf",
            "https://repo-fi.voidlinux.org/current/nonfree",
        ),
        (
            "debug",
            "20-repository-debug.conf",
            "https://repo-fi.voidlinux.org/current",
        ),
    ] {
        let etc = temp_dir("disable-wrong-tail");
        let usr = temp_dir("disable-wrong-tail-usr");
        fs::write(etc.join(file), format!("repository={url}\n")).expect("write");
        assert_eq!(
            disable_official(
                id,
                &etc,
                &usr,
                &official(),
                &mut never_installed,
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::WrongRepository),
            "{id}"
        );
        assert!(etc.join(file).exists(), "{id}");
    }
}

#[test]
fn the_exact_official_base_and_tail_is_accepted() {
    let etc = temp_dir("disable-official");
    let usr = temp_dir("disable-official-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    another_repository(&usr);
    let outcome = disable_official(
        "multilib",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(false),
        &mut never_removed,
        &mut |path| fs::remove_file(path),
    )
    .expect("official target");
    assert!(outcome.file_removed);
    assert!(!etc.join("10-repository-multilib.conf").exists());
}

#[test]
fn a_comment_only_admin_file_masks_the_packaged_repository() {
    let etc = temp_dir("disable-masked");
    let usr = temp_dir("disable-masked-usr");
    fs::write(
        usr.join("00-repository-main.conf"),
        "repository=https://repo-fi.voidlinux.org/current\n",
    )
    .expect("write");
    fs::write(
        etc.join("00-repository-main.conf"),
        "# masks packaged main\n",
    )
    .expect("write");
    official_file(&etc, "20-repository-debug.conf", "debug");
    assert_eq!(
        disable_official(
            "debug",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut |path| fs::remove_file(path),
        ),
        Err(DisableError::LastRepository)
    );
    assert!(etc.join("20-repository-debug.conf").exists());
}

#[test]
fn the_effective_count_uses_admin_precedence() {
    let etc = temp_dir("disable-precedence");
    let usr = temp_dir("disable-precedence-usr");
    fs::write(
        usr.join("00-repository-main.conf"),
        "repository=https://repo-fi.voidlinux.org/current\n",
    )
    .expect("write");
    fs::write(
        etc.join("00-repository-main.conf"),
        "repository=https://repo-de.voidlinux.org/current\n",
    )
    .expect("write");
    assert_eq!(
        repositories_after(&etc, &usr, "20-repository-debug.conf", false, false)
            .expect("count"),
        1
    );
}

#[test]
fn both_target_files_disappearing_is_refused() {
    let etc = temp_dir("disable-both-last");
    let usr = temp_dir("disable-both-last-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    official_file(&usr, "10-repository-multilib.conf", "multilib");
    assert_eq!(
        repositories_after(&etc, &usr, "10-repository-multilib.conf", true, true)
            .expect("count"),
        0
    );
    assert_eq!(
        disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(true),
            &mut never_removed,
            &mut never_file,
        ),
        Err(DisableError::LastRepository)
    );
}

#[test]
fn a_packaged_file_becoming_visible_counts() {
    let etc = temp_dir("disable-visible");
    let usr = temp_dir("disable-visible-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    official_file(&usr, "10-repository-multilib.conf", "multilib");
    assert_eq!(
        repositories_after(&etc, &usr, "10-repository-multilib.conf", false, true)
            .expect("count"),
        1
    );
}

#[test]
fn a_visible_packaged_file_allows_the_override_removal() {
    let etc = temp_dir("disable-visible-allow");
    let usr = temp_dir("disable-visible-allow-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    official_file(&usr, "10-repository-multilib.conf", "multilib");
    let outcome = disable_official(
        "multilib",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(false),
        &mut never_removed,
        &mut |path| fs::remove_file(path),
    )
    .expect("packaged file remains");
    assert!(outcome.file_removed);
    assert!(!etc.join("10-repository-multilib.conf").exists());
}

#[test]
fn a_symlink_effective_file_refuses_before_modification() {
    let etc = temp_dir("disable-symlink-config");
    let usr = temp_dir("disable-symlink-config-usr");
    official_file(&etc, "20-repository-debug.conf", "debug");
    fs::write(
        usr.join("real.conf"),
        "repository=https://repo-fi.voidlinux.org/current\n",
    )
    .expect("write");
    std::os::unix::fs::symlink(usr.join("real.conf"), etc.join("00-repository-main.conf"))
        .expect("link");
    assert!(matches!(
        disable_official(
            "debug",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut never_file,
        ),
        Err(DisableError::ConfigUnavailable(_))
    ));
    assert!(etc.join("20-repository-debug.conf").exists());
}

#[test]
fn a_non_utf8_effective_file_refuses_before_modification() {
    let etc = temp_dir("disable-non-utf8");
    let usr = temp_dir("disable-non-utf8-usr");
    official_file(&etc, "20-repository-debug.conf", "debug");
    fs::write(etc.join("00-repository-main.conf"), [0xff, 0xfe]).expect("write");
    assert!(matches!(
        disable_official(
            "debug",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut never_file,
        ),
        Err(DisableError::ConfigUnavailable(_))
    ));
    assert!(etc.join("20-repository-debug.conf").exists());
}

#[test]
fn every_disable_error_has_its_own_code_and_key() {
    let cases = [
        (DisableError::UnknownExtra, 9, "errorRepoUnknownExtra"),
        (DisableError::NotManaged, 4, "errorRepoNotManaged"),
        (DisableError::WrongRepository, 10, "errorRepoWrongTarget"),
        (DisableError::LastRepository, 7, "errorRepoLast"),
        (DisableError::Io, 5, "errorRepoDisableIo"),
        (
            DisableError::PackageStateUnknown(String::from("query failed")),
            11,
            "errorRepoPackageQuery",
        ),
        (
            DisableError::PackageFailed(PackageFailure {
                code: Some(2),
                detail: String::from("remove failed"),
            }),
            12,
            "errorRepoPackageRemove",
        ),
        (
            DisableError::FileFailed(String::from("file failed")),
            13,
            "errorRepoFileRemove",
        ),
        (
            DisableError::CatalogueUnavailable(String::from("catalogue failed")),
            14,
            "errorRepoCatalogue",
        ),
        (
            DisableError::ConfigUnavailable(String::from("config failed")),
            15,
            "errorRepoConfig",
        ),
    ];
    for (error, code, key) in cases {
        assert_eq!(error.code(), code, "{key}");
        assert_eq!(error.key(), key);
        assert!(!error.detail().is_empty(), "{key}");
    }
}

#[test]
fn another_repository_allows_the_removal() {
    let etc = temp_dir("disable-other");
    let usr = temp_dir("disable-other-usr");
    official_file(&etc, "10-repository-multilib.conf", "multilib");
    official_file(&etc, "00-repository-main.conf", "");
    let outcome = disable_official(
        "multilib",
        &etc,
        &usr,
        &official(),
        &mut |_| Ok(false),
        &mut never_removed,
        &mut |path| fs::remove_file(path),
    )
    .expect("disabled");
    assert!(outcome.file_removed);
}

fn key() -> KeyImport {
    KeyImport {
        url: String::from("https://repo.example.org/x86_64"),
        signed_by: String::from("Example Person <key@example.org>"),
        fingerprint: String::from("df:ec:10:ef:5c:03:e9:e0:9e:86:77:08:c2:b5:a8:cb"),
    }
}

#[test]
fn the_helper_line_round_trips_a_key_with_spaces() {
    let line = key_import_line(&key());
    assert_eq!(parse_key_import_line(&line), Some(key()));
}

#[test]
fn the_helper_line_keeps_the_fingerprint_and_name_readable() {
    let line = key_import_line(&key());
    assert!(
        line.starts_with("kxbps-repo-apply: key-import https://repo.example.org/x86_64 "),
        "{line}"
    );
    assert!(line.contains("df:ec:10:ef"), "{line}");
    assert!(line.ends_with("Example Person <key@example.org>"), "{line}");
}

#[test]
fn control_characters_do_not_split_the_helper_line() {
    let mut dirty = key();
    dirty.signed_by = String::from("Evil\nName\t<script>");
    let line = key_import_line(&dirty);
    assert!(!line.contains('\n') && !line.contains('\t'), "{line}");
    let parsed = parse_key_import_line(&line).expect("still parses");
    assert_eq!(parsed.fingerprint, dirty.fingerprint);
    assert_eq!(parsed.url, dirty.url);
    assert_eq!(parsed.signed_by, "Evil Name <script>");
}

#[test]
fn lines_from_other_output_do_not_parse() {
    for line in [
        "",
        "kxbps-repo-apply: index sync failed: boom",
        "kxbps-repo-apply: key-import",
        "kxbps-repo-apply: key-import https://repo.example.org/x86_64",
        "kxbps-repo-apply: key-import https://repo.example.org/x86_64 df:ec",
        "kxbps-repo-apply: key-import https://repo.example.org/x86_64 DF:EC:10 Name",
        "kxbps-repo-apply: key-import https://repo.example.org/x86_64 df:ec:10 ",
        "kxbps-repo-apply: key-import  df:ec:10 Name",
    ] {
        assert_eq!(parse_key_import_line(line), None, "{line:?}");
    }
}

#[test]
fn fingerprints_are_lowercase_hex_pairs() {
    assert!(valid_fingerprint(
        "df:ec:10:ef:5c:03:e9:e0:9e:86:77:08:c2:b5:a8:cb"
    ));
    assert!(valid_fingerprint("df:ec:10:ef"));
    for bad in [
        "",
        "df",
        "df:ec:10:e",
        "df:ec:10:ef:",
        ":df:ec",
        "df::ec",
        "DF:EC:10:EF",
        "df:ec:10:zz",
        "df:ec:10:ef ",
        "df:ec:10:ef\n",
        "df:ec:10:ef/x",
    ] {
        assert!(!valid_fingerprint(bad), "{bad:?}");
    }
}

#[test]
fn the_key_import_code_is_outside_the_disable_range() {
    assert_eq!(KEY_IMPORT, 16);
    assert_eq!(ADD_KEY_VERB, "add-key");
    for code in [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] {
        assert_ne!(KEY_IMPORT, code);
    }
}

#[test]
fn a_sync_failure_detail_names_the_key_or_the_line() {
    assert_eq!(
        SyncFailure::Detail(String::from("network is down")).detail(),
        "network is down"
    );
    let detail = SyncFailure::KeyImport(key()).detail();
    assert!(detail.contains("df:ec:10:ef"), "{detail}");
}
