// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Root helper for the Repositories page.

use std::ffi::OsString;
use std::path::Path;

use kxbps_core::mirror_apply::{sync_and_check, sync_and_check_confirmed};
use kxbps_core::official_repo::DISABLE_EXTRA_VERB;
use kxbps_core::repository_edit::{
    self, ADD_KEY_VERB, AddOutcome, AddSyncError, CONFIG_DIR, DisableError, KEY_IMPORT,
    PackageFailure, ROLLBACK_FAILED, RepoError, SYNC_FAILED, SYSTEM_CONFIG_DIR, key_import_line,
};
use kxbps_core::transaction::{XPBS_QUERY_PATH, XPBS_REMOVE_PATH};

/// One validated helper request.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    Add(String),
    AddKey(String, String),
    Remove(String),
    DisableExtra(String),
}

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Request, ()> {
    let mut args = args.into_iter();
    let verb = args.next().ok_or(())?.into_string().map_err(|_| ())?;
    let value = args.next().ok_or(())?.into_string().map_err(|_| ())?;
    let extra = args.next().map(|arg| arg.into_string().map_err(|_| ()));
    if args.next().is_some() {
        return Err(());
    }
    match (verb.as_str(), extra) {
        (ADD_KEY_VERB, Some(Ok(fingerprint)))
            if kxbps_core::repository_edit::valid_fingerprint(&fingerprint)
                && kxbps_core::repository_edit::check_url(&value).is_ok() =>
        {
            Ok(Request::AddKey(value, fingerprint))
        }
        (ADD_KEY_VERB, _) => Err(()),
        (_, Some(_)) => Err(()),
        ("add", None) => Ok(Request::Add(value)),
        ("remove", None) => Ok(Request::Remove(value)),
        (DISABLE_EXTRA_VERB, None) => Ok(Request::DisableExtra(value)),
        _ => Err(()),
    }
}

fn main() {
    let request = match parse_args(std::env::args_os().skip(1)) {
        Ok(request) => request,
        Err(()) => usage(),
    };
    let dir = Path::new(CONFIG_DIR);
    match request {
        Request::Add(url) => finish_add(repository_edit::add_with_sync(dir, &url, &sync_and_check)),
        Request::AddKey(url, fingerprint) => {
            finish_add(repository_edit::add_with_sync(dir, &url, &|url| {
                sync_and_check_confirmed(url, &fingerprint)
            }))
        }
        Request::Remove(file) => {
            if let Err(error) =
                repository_edit::remove_keeping(dir, &[Path::new(SYSTEM_CONFIG_DIR)], &file)
            {
                refuse(error);
            }
        }
        Request::DisableExtra(id) => {
            let official = match kxbps_core::mirror_apply::packaged_official_bases() {
                Ok(official) => official,
                Err(error) => {
                    eprintln!("kxbps-repo-apply: official catalogue: {error}");
                    std::process::exit(
                        DisableError::CatalogueUnavailable(error.to_string()).code(),
                    );
                }
            };
            let mut installed = package_installed;
            let mut remove = remove_package;
            let mut remove_file = |path: &Path| std::fs::remove_file(path);
            if let Err(error) = repository_edit::disable_official(
                &id,
                dir,
                Path::new(SYSTEM_CONFIG_DIR),
                &official,
                &mut installed,
                &mut remove,
                &mut remove_file,
            ) {
                refuse_disable(error);
            }
        }
    }
}

fn finish_add(result: Result<AddOutcome, AddSyncError>) {
    match result {
        Ok(_) => {}
        Err(AddSyncError::Refused(error)) => refuse(error),
        Err(AddSyncError::KeyImport(key)) => {
            eprintln!("{}", key_import_line(&key));
            std::process::exit(KEY_IMPORT);
        }
        Err(AddSyncError::SyncFailed(detail)) => {
            eprintln!("kxbps-repo-apply: index sync failed: {detail}");
            std::process::exit(SYNC_FAILED);
        }
        Err(AddSyncError::RollbackFailed(detail)) => {
            eprintln!("kxbps-repo-apply: {detail}");
            std::process::exit(ROLLBACK_FAILED);
        }
    }
}

fn usage() -> ! {
    eprintln!(
        "usage: kxbps-repo-apply add <https://…> | add-key <https://…> <fingerprint> | remove <file.conf> | disable-extra <id>"
    );
    std::process::exit(RepoError::UrlRefused.code())
}

fn refuse(error: RepoError) -> ! {
    eprintln!("kxbps-repo-apply: {}", error.key());
    std::process::exit(error.code())
}

fn refuse_disable(error: DisableError) -> ! {
    eprintln!("kxbps-repo-apply: {}: {}", error.key(), error.detail());
    std::process::exit(error.code())
}

/// Package installed, per xbps-query.
fn package_installed(package: &str) -> Result<bool, String> {
    let output = std::process::Command::new(XPBS_QUERY_PATH)
        .args(["-p", "pkgver", package])
        .output()
        .map_err(|error| format!("{XPBS_QUERY_PATH}: {error}"))?;
    match output.status.code() {
        Some(0) if !output.stdout.is_empty() => Ok(true),
        Some(0) => Err(format!(
            "{XPBS_QUERY_PATH} returned no version for {package}"
        )),
        Some(2) => Ok(false),
        Some(code) => Err(format!(
            "{XPBS_QUERY_PATH} exited with {code}: {}",
            last_line(&output.stderr)
        )),
        None => Err(format!("{XPBS_QUERY_PATH} was terminated by a signal")),
    }
}

/// Remove package; no recursive flag.
fn remove_package(package: &str) -> Result<(), PackageFailure> {
    let status = std::process::Command::new(XPBS_REMOVE_PATH)
        .args(["-y", package])
        .status()
        .map_err(|error| PackageFailure {
            code: None,
            detail: format!("{XPBS_REMOVE_PATH}: {error}"),
        })?;
    if status.success() {
        return Ok(());
    }
    Err(PackageFailure {
        code: status.code(),
        detail: String::from("xbps-remove failed"),
    })
}

fn last_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_three_verbs_parse() {
        assert_eq!(
            parse_args(args(&["add", "https://repo.example.org/current"])),
            Ok(Request::Add(String::from(
                "https://repo.example.org/current"
            )))
        );
        assert_eq!(
            parse_args(args(&["remove", "20-kxbps-x.conf"])),
            Ok(Request::Remove(String::from("20-kxbps-x.conf")))
        );
        assert_eq!(
            parse_args(args(&["disable-extra", "multilib"])),
            Ok(Request::DisableExtra(String::from("multilib")))
        );
    }

    #[test]
    fn a_missing_extra_or_unknown_verb_is_refused() {
        for values in [
            vec![],
            args(&["add"]),
            args(&["disable-extra"]),
            args(&["add", "https://a/", "extra"]),
            args(&["disable-extra", "multilib", "extra"]),
            args(&["delete", "x"]),
        ] {
            assert_eq!(parse_args(values), Err(()));
        }
    }

    #[test]
    fn the_add_key_verb_needs_a_url_and_a_fingerprint() {
        assert_eq!(
            parse_args(args(&[
                "add-key",
                "https://repo.example.org/current",
                "df:ec:10:ef"
            ])),
            Ok(Request::AddKey(
                String::from("https://repo.example.org/current"),
                String::from("df:ec:10:ef")
            ))
        );
        for values in [
            args(&["add-key", "https://repo.example.org/current"]),
            args(&["add-key", "https://repo.example.org/current", ""]),
            args(&[
                "add-key",
                "https://repo.example.org/current",
                "not-a-fingerprint",
            ]),
            args(&["add-key", "http://repo.example.org/current", "df:ec:10:ef"]),
            args(&["add-key", "https://a/", "df:ec:10:ef", "extra"]),
        ] {
            assert_eq!(parse_args(values), Err(()));
        }
    }

    #[test]
    fn a_non_utf8_argument_is_refused() {
        let bad = OsString::from_vec(vec![0xff]);
        assert_eq!(
            parse_args(vec![OsString::from("disable-extra"), bad]),
            Err(())
        );
    }
}
