use super::*;
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::symlink;

use crate::test_support::temp_dir as tempdir;

/// Official bases for rewrite tests.
fn official() -> BTreeSet<String> {
    [
        "https://repo-de.voidlinux.org/",
        "https://repo-default.voidlinux.org/",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn parse(text: &str) -> SystemConfig {
    parse_repository_conf(text).expect("valid configuration")
}

fn reason(text: &str) -> ParseReason {
    match parse_repository_conf(text) {
        Err(ConfigError::Parse { reason, .. }) => reason,
        other => panic!("expected a parse error, got {other:?}"),
    }
}

const MAIN: &str = "repository=https://repo-de.voidlinux.org/current\n";

#[test]
fn main_file_with_current_parses_base() {
    let config = parse(MAIN);
    assert_eq!(config.base, "https://repo-de.voidlinux.org/");
    assert!(config.already_adapted);
    assert_eq!(
        config.current_url(),
        MAIN.trim().trim_start_matches("repository=")
    );
}

#[test]
fn a_base_without_current_parses_and_is_not_adapted() {
    let config = parse("repository=https://repo-default.voidlinux.org/\n");
    assert_eq!(config.base, "https://repo-default.voidlinux.org/");
    assert!(!config.already_adapted);
    assert_eq!(
        config.current_url(),
        "https://repo-default.voidlinux.org/current"
    );
}

#[test]
fn the_base_keeps_exactly_one_trailing_slash() {
    assert_eq!(
        parse("repository=https://repo-de.voidlinux.org").base,
        "https://repo-de.voidlinux.org/"
    );
    assert_eq!(
        parse("repository=https://khame.github.io/void-packages/").base,
        "https://khame.github.io/void-packages/"
    );
    assert_eq!(
        parse("repository=https://repo-de.voidlinux.org/current/").base,
        "https://repo-de.voidlinux.org/"
    );
}

#[test]
fn a_current_sub_repository_is_not_a_mirror() {
    let config = parse("repository=https://repo-de.voidlinux.org/current/multilib\n");
    assert_eq!(config.base, "https://repo-de.voidlinux.org/");
    assert_eq!(config.tail, "multilib");
    assert!(config.already_adapted);
    assert_eq!(
        check_base_url("https://repo-de.voidlinux.org/current/multilib"),
        Err(ConfigError::Parse {
            line: String::from("repository=https://repo-de.voidlinux.org/current/multilib"),
            reason: ParseReason::EndsWithCurrent,
        })
    );
}

#[test]
fn a_musl_value_keeps_the_repository_tail() {
    let config = parse("repository=https://repo-de.voidlinux.org/current/musl\n");
    assert_eq!(config.base, "https://repo-de.voidlinux.org/");
    assert_eq!(config.tail, "musl");
    assert!(config.already_adapted);
    assert_eq!(
        config.current_url(),
        "https://repo-de.voidlinux.org/current/musl"
    );
}

#[test]
fn a_glibc_value_has_an_empty_tail() {
    let config = parse(MAIN);
    assert_eq!(config.tail, "");
    assert_eq!(
        config.current_url(),
        "https://repo-de.voidlinux.org/current"
    );
}

#[test]
fn a_nested_tail_is_kept_and_rendered_back() {
    let config = parse("repository=https://repo-de.voidlinux.org/current/multilib/nonfree\n");
    assert_eq!(config.tail, "multilib/nonfree");
    assert_eq!(
        render_config(&config.base, &config.tail, &config.extra),
        format!("{HEADER}\nrepository=https://repo-de.voidlinux.org/current/multilib/nonfree\n")
    );
}

#[test]
fn a_tail_with_an_empty_or_dot_segment_is_refused() {
    for text in [
        "repository=https://repo-de.voidlinux.org/current//musl\n",
        "repository=https://repo-de.voidlinux.org/current/../musl\n",
        "repository=https://repo-de.voidlinux.org/current/musl/.\n",
    ] {
        assert_eq!(reason(text), ParseReason::BadTail, "{text:?}");
    }
}

#[test]
fn render_config_writes_the_tail_after_current() {
    assert_eq!(
        render_config("https://repo-default.voidlinux.org/", "musl", &[]),
        format!("{HEADER}\nrepository=https://repo-default.voidlinux.org/current/musl\n")
    );
    assert_eq!(
        render_config("https://repo-default.voidlinux.org/", "", &[]),
        format!("{HEADER}\nrepository=https://repo-default.voidlinux.org/current\n")
    );
}

#[test]
fn render_config_keeps_extra_repository_lines() {
    let extra = vec![String::from("https://khame.github.io/void-packages/")];
    assert_eq!(
        render_config("https://repo-default.voidlinux.org/", "musl", &extra),
        format!(
            "{HEADER}\nrepository=https://repo-default.voidlinux.org/current/musl\n\
             repository=https://khame.github.io/void-packages/\n"
        )
    );
}

#[test]
fn commented_repository_is_ignored() {
    let text = "# repository=https://old.example/current\n\n   \nrepository=https://repo-de.voidlinux.org/\n";
    assert_eq!(parse(text).base, "https://repo-de.voidlinux.org/");
}

#[test]
fn empty_value_is_an_error() {
    assert_eq!(reason("repository=\n"), ParseReason::EmptyValue);
    assert_eq!(reason("repository=   \n"), ParseReason::EmptyValue);
    assert_eq!(
        reason("# repository=https://repo-de.voidlinux.org/\n"),
        ParseReason::NotFound,
        "a commented line is not a value"
    );
}

#[test]
fn plain_http_is_rejected() {
    assert_eq!(
        reason("repository=http://mirror.example/\n"),
        ParseReason::PlainHttp
    );
}

#[test]
fn a_value_on_a_non_https_scheme_or_without_a_host_is_rejected() {
    for text in [
        "repository=mirror.example/\n",
        "repository=ftp://mirror.example/\n",
        "repository=https://\n",
        "repository=https:///path/\n",
        "repository=https://user@mirror.example/\n",
    ] {
        assert_eq!(reason(text), ParseReason::NotAUrl, "{text:?}");
    }
}

#[test]
fn extra_repository_lines_keep_their_order() {
    let text = "repository=https://a.example/\n\
                repository=https://b.example/\n\
                repository=https://c.example/current/musl\n";
    let config = parse(text);
    assert_eq!(config.base, "https://a.example/");
    assert_eq!(
        config.extra,
        vec![
            String::from("https://b.example/"),
            String::from("https://c.example/current/musl"),
        ]
    );
}

#[test]
fn an_empty_extra_repository_line_is_an_error() {
    let text = "repository=https://a.example/\nrepository=\n";
    assert_eq!(reason(text), ParseReason::EmptyValue);
}

#[test]
fn other_keys_are_not_repository_values() {
    let text = "repository-lock=/var/lock/xbps\nrepository=https://a.example/\n";
    assert_eq!(parse(text).base, "https://a.example/");
}

#[test]
fn control_characters_in_a_repository_value_are_refused() {
    for value in [
        "https://repo.example/\ninclude=/etc/passwd",
        "https://repo.example/\rinclude=/etc/passwd",
        "https://repo.example/\0x",
        "https://repo.example/a\tb",
        "https://repo.example/\u{7f}",
    ] {
        assert_eq!(
            check_repository_value(value).unwrap_err().reason_text(),
            ParseReason::NotAUrl.text(),
            "{value:?}"
        );
    }
}

#[test]
fn check_base_url_accepts_a_mirror_and_refuses_current() {
    assert_eq!(
        check_base_url("https://repo-default.voidlinux.org/").as_deref(),
        Ok("https://repo-default.voidlinux.org/")
    );
    assert_eq!(
        check_base_url("https://repo-default.voidlinux.org").as_deref(),
        Ok("https://repo-default.voidlinux.org/")
    );
    assert_eq!(
        check_base_url("https://repo-de.voidlinux.org/current")
            .unwrap_err()
            .reason_text(),
        ParseReason::EndsWithCurrent.text()
    );
    assert_eq!(
        check_base_url("http://repo-default.voidlinux.org/")
            .unwrap_err()
            .reason_text(),
        ParseReason::PlainHttp.text()
    );
}

#[test]
fn the_rendered_file_names_kxbps_and_one_current_repository() {
    let text = render_config("https://repo-default.voidlinux.org/", "", &[]);
    assert_eq!(
        text,
        "# Written by kxbps; the backup of the previous file is next to this one.\n\
         repository=https://repo-default.voidlinux.org/current\n"
    );
    let config = parse_repository_conf(&text).expect("what we write parses back");
    assert_eq!(config.base, "https://repo-default.voidlinux.org/");
    assert!(config.already_adapted);
}

#[test]
fn missing_file_is_read_error_not_default() {
    let dir = tempdir("missing");
    let path = dir.join("00-repository-main.conf");
    let error = read_config(&path).expect_err("a missing file is an error");
    assert_eq!(error.key(), "errorMirrorConfigRead");
    assert_eq!(error.args(), [display(&path)]);
    assert!(matches!(error, ConfigError::Missing { .. }));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_config_returns_the_base_of_a_real_file() {
    let dir = tempdir("read");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("write fixture");
    assert_eq!(
        read_config(&path).expect("reads").base,
        "https://repo-de.voidlinux.org/"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_config_refuses_a_symlink() {
    let dir = tempdir("read-symlink");
    let real = dir.join("real.conf");
    fs::write(&real, MAIN).expect("write fixture");
    let link = dir.join("00-repository-main.conf");
    symlink(&real, &link).expect("symlink");
    assert!(matches!(
        read_config(&link),
        Err(ConfigError::Symlink { .. })
    ));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn writing_backs_up_the_existing_bytes_and_leaves_a_0644_file() {
    let dir = tempdir("write");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("write fixture");
    let old = fs::read(&path).expect("read fixture");

    let new = render_config("https://repo-default.voidlinux.org/", "", &[]);
    write_config_atomic(&path, new.as_bytes(), Backup::Keep).expect("writes");

    assert_eq!(fs::read(&path).expect("read"), new.as_bytes());
    assert_eq!(
        fs::read(Backup::path_for(&path)).expect("backup"),
        old,
        "the backup holds the previous bytes"
    );
    assert_eq!(
        Backup::path_for(&path)
            .file_name()
            .unwrap()
            .to_string_lossy(),
        "00-repository-main.conf.kxbps-bak"
    );
    let mode = fs::metadata(&path).expect("meta").permissions().mode() & 0o7777;
    assert_eq!(mode, 0o644);
    let backup_mode = fs::metadata(Backup::path_for(&path))
        .expect("backup meta")
        .permissions()
        .mode()
        & 0o7777;
    assert_eq!(backup_mode, 0o644);
    assert!(
        !dir.join(".00-repository-main.conf.kxbps-tmp").exists(),
        "the temp file is renamed away, not left behind"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn writing_never_touches_the_hand_made_old_backup() {
    let dir = tempdir("old");
    let path = dir.join("00-repository-main.conf");
    let old = dir.join("00-repository-main.conf.old");
    fs::write(&path, MAIN).expect("write fixture");
    fs::write(&old, "repository=https://old.example/current\n").expect("write old");
    write_config_atomic(
        &path,
        render_config("https://repo-default.voidlinux.org/", "", &[]).as_bytes(),
        Backup::Keep,
    )
    .expect("writes");
    assert_eq!(
        fs::read(&old).expect("read old"),
        b"repository=https://old.example/current\n"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_write_without_an_existing_file_creates_one_and_a_revert_removes_it() {
    let dir = tempdir("no-existing");
    let path = dir.join("00-repository-main.conf");
    let previous = snapshot_previous(&path).expect("snapshot");
    assert_eq!(previous, Previous::Absent { path: path.clone() });
    write_config_atomic(
        &path,
        render_config("https://repo-default.voidlinux.org/", "", &[]).as_bytes(),
        Backup::Keep,
    )
    .expect("writes");
    assert!(path.exists());
    assert!(
        !Backup::path_for(&path).exists(),
        "no backup when there was nothing to back up"
    );

    revert(&previous).expect("reverts");
    assert!(
        !path.exists(),
        "the file did not exist before and is gone again"
    );
    revert(&previous).expect("a second revert of a gone file is fine");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_revert_puts_the_previous_bytes_back() {
    let dir = tempdir("revert");
    let path = dir.join("00-repository-main.conf");
    fs::write(&path, MAIN).expect("write fixture");
    let previous = snapshot_previous(&path).expect("snapshot");
    write_config_atomic(
        &path,
        render_config("https://repo-default.voidlinux.org/", "", &[]).as_bytes(),
        Backup::Keep,
    )
    .expect("writes");
    assert_ne!(fs::read(&path).expect("read"), MAIN.as_bytes());
    revert(&previous).expect("reverts");
    assert_eq!(fs::read(&path).expect("read"), MAIN.as_bytes());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_symlinked_config_is_refused_and_the_link_survives() {
    let dir = tempdir("symlink");
    let real = dir.join("real.conf");
    fs::write(&real, MAIN).expect("write fixture");
    let link = dir.join("00-repository-main.conf");
    symlink(&real, &link).expect("symlink");

    let error = write_config_atomic(
        &link,
        render_config("https://repo-default.voidlinux.org/", "", &[]).as_bytes(),
        Backup::Keep,
    )
    .expect_err("a symlink is refused");
    assert_eq!(error.key(), "errorMirrorWrite");
    assert!(matches!(error, ConfigError::Symlink { .. }));
    assert_eq!(fs::read(&real).expect("read"), MAIN.as_bytes());
    assert!(
        fs::symlink_metadata(&link)
            .expect("link still there")
            .file_type()
            .is_symlink()
    );
    assert!(
        !Backup::path_for(&link).exists(),
        "nothing is backed up or written through the link"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_parse_error_key_and_arguments_name_the_line() {
    let error = ConfigError::Parse {
        line: String::from("repository=http://mirror.example/"),
        reason: ParseReason::PlainHttp,
    };
    assert_eq!(error.key(), "errorMirrorConfigParse");
    assert_eq!(
        error.args(),
        [
            String::from("repository=http://mirror.example/"),
            String::from(ParseReason::PlainHttp.text())
        ]
    );
}

#[test]
fn rewriting_a_file_changes_only_adapted_repository_lines() {
    let input = "# header\n\
                 repository=https://repo-de.voidlinux.org/current/multilib\n\
                 repository=https://khame.github.io/void-packages/\n\
                 #repository=https://repo-de.voidlinux.org/current/debug\n\
                 architecture=x86_64\n";
    let rewrite = rewrite_adapted_repositories(input, "https://void.sakamoto.pl/", &official())
        .expect("one line changes");
    assert_eq!(
        rewrite.text,
        "# header\n\
         repository=https://void.sakamoto.pl/current/multilib\n\
         repository=https://khame.github.io/void-packages/\n\
         #repository=https://repo-de.voidlinux.org/current/debug\n\
         architecture=x86_64\n"
    );
    assert_eq!(rewrite.urls, ["https://void.sakamoto.pl/current/multilib"]);
}

#[test]
fn a_file_already_on_the_new_base_is_left_alone() {
    let official = BTreeSet::from([String::from("https://void.sakamoto.pl/")]);
    assert!(
        rewrite_adapted_repositories(
            "repository=https://void.sakamoto.pl/current/multilib\n",
            "https://void.sakamoto.pl/",
            &official
        )
        .is_none()
    );
}

#[test]
fn every_adapted_line_in_one_file_is_rewritten() {
    let rewrite = rewrite_adapted_repositories(
        "repository=https://repo-de.voidlinux.org/current/multilib\n\
         repository=https://repo-default.voidlinux.org/current/nonfree\n",
        "https://void.sakamoto.pl/",
        &official(),
    )
    .expect("both change");
    assert_eq!(
        rewrite.text,
        "repository=https://void.sakamoto.pl/current/multilib\n\
         repository=https://void.sakamoto.pl/current/nonfree\n"
    );
    assert_eq!(rewrite.urls.len(), 2);
}

#[test]
fn third_party_current_repositories_are_not_rewritten() {
    let input = "repository=https://vendor.example/current\n\
                 repository=https://vendor.example/current/nonfree\n";
    assert!(
        rewrite_adapted_repositories(input, "https://void.sakamoto.pl/", &official()).is_none()
    );
}

#[test]
fn official_and_third_party_lines_change_independently() {
    let input = "repository=https://repo-de.voidlinux.org/current/multilib\n\
                 repository=https://vendor.example/current/nonfree\n";
    let rewrite = rewrite_adapted_repositories(input, "https://void.sakamoto.pl/", &official())
        .expect("the official line changes");
    assert_eq!(
        rewrite.text,
        "repository=https://void.sakamoto.pl/current/multilib\n\
         repository=https://vendor.example/current/nonfree\n"
    );
    assert_eq!(rewrite.urls, ["https://void.sakamoto.pl/current/multilib"]);
}

#[test]
fn lookalike_bases_are_not_official() {
    let input = "repository=https://repo-default.voidlinux.org.evil/current\n\
                 repository=https://repo-default.voidlinux.org/voidlinux/current\n\
                 repository=https://repo-default.voidlinux.org:8443/current\n\
                 repository=https://repo-default.voidlinux.org/current/foo\n\
                 repository=https://repo-default.voidlinux.org/current/multilib\n";
    let rewrite = rewrite_adapted_repositories(input, "https://void.sakamoto.pl/", &official())
        .expect("the exact official line changes");
    assert_eq!(
        rewrite.text,
        "repository=https://repo-default.voidlinux.org.evil/current\n\
         repository=https://repo-default.voidlinux.org/voidlinux/current\n\
         repository=https://repo-default.voidlinux.org:8443/current\n\
         repository=https://repo-default.voidlinux.org/current/foo\n\
         repository=https://void.sakamoto.pl/current/multilib\n"
    );
    assert_eq!(rewrite.urls.len(), 1);
}

#[test]
fn only_exact_official_bases_with_supported_tails_pass() {
    let official = official();
    assert!(
        official_repository(
            "https://repo-default.voidlinux.org/current/multilib",
            &official
        )
        .is_some()
    );
    for url in [
        "https://vendor.example/current/multilib",
        "https://repo-default.voidlinux.org.evil/current/multilib",
        "https://repo-default.voidlinux.org/voidlinux/current/multilib",
        "https://repo-default.voidlinux.org:8443/current/multilib",
        "https://repo-default.voidlinux.org/current/unknown",
        "https://repo-default.voidlinux.org/current/multilib/",
    ] {
        assert!(official_repository(url, &official).is_none(), "{url}");
    }
}

#[test]
fn open_backup_refuses_a_symlink() {
    let dir = tempdir("open-backup-symlink");
    let target = dir.join("target");
    fs::write(&target, b"untouched").expect("target");
    let backup = dir.join("backup.kxbps-bak");
    symlink(&target, &backup).expect("symlink");

    assert!(super::io::open_backup(&backup).is_err());
    assert_eq!(fs::read(&target).expect("target read"), b"untouched");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_backup_truncates_and_rewrites_an_existing_file() {
    let dir = tempdir("open-backup-existing");
    let backup = dir.join("backup.kxbps-bak");
    fs::write(&backup, b"old bytes longer").expect("old backup");

    let mut file = super::io::open_backup(&backup).expect("open backup");
    file.write_all(b"new").expect("write backup");
    drop(file);

    assert_eq!(fs::read(&backup).expect("read backup"), b"new");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_backup_creates_a_missing_file() {
    let dir = tempdir("open-backup-new");
    let backup = dir.join("backup.kxbps-bak");

    let mut file = super::io::open_backup(&backup).expect("open backup");
    file.write_all(b"created").expect("write backup");
    drop(file);

    assert_eq!(fs::read(&backup).expect("read backup"), b"created");
    let _ = fs::remove_dir_all(&dir);
}
