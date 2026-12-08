// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Root helper for the Repositories page.

use std::ffi::OsString;
use std::path::Path;

use kxbps_core::mirror_apply::sync_and_check;
use kxbps_core::official_repo::DISABLE_EXTRA_VERB;
use kxbps_core::repository_edit::{
    self, AddSyncError, CONFIG_DIR, DisableError, PackageFailure, ROLLBACK_FAILED, RepoError,
    SYNC_FAILED, SYSTEM_CONFIG_DIR,
};
use kxbps_core::transaction::{XPBS_QUERY_PATH, XPBS_REMOVE_PATH};

/// One validated helper request.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    Add(String),
    Remove(String),
    DisableExtra(String),
}

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Request, ()> {
    let mut args = args.into_iter();
    let verb = args.next().ok_or(())?.into_string().map_err(|_| ())?;
    let value = args.next().ok_or(())?.into_string().map_err(|_| ())?;
    if args.next().is_some() {
        return Err(());
    }
    match verb.as_str() {
        "add" => Ok(Request::Add(value)),
        "remove" => Ok(Request::Remove(value)),
        DISABLE_EXTRA_VERB => Ok(Request::DisableExtra(value)),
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
        Request::Add(url) => match repository_edit::add_with_sync(dir, &url, &sync_and_check) {
            Ok(_) => {}
            Err(AddSyncError::Refused(error)) => refuse(error),
            Err(AddSyncError::SyncFailed(detail)) => {
                eprintln!("kxbps-repo-apply: index sync failed: {detail}");
                std::process::exit(SYNC_FAILED);
            }
            Err(AddSyncError::RollbackFailed(detail)) => {
                eprintln!("kxbps-repo-apply: {detail}");
                std::process::exit(ROLLBACK_FAILED);
            }
        },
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

fn usage() -> ! {
    eprintln!("usage: kxbps-repo-apply add <https://…> | remove <file.conf> | disable-extra <id>");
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
    fn a_non_utf8_argument_is_refused() {
        let bad = OsString::from_vec(vec![0xff]);
        assert_eq!(
            parse_args(vec![OsString::from("disable-extra"), bad]),
            Err(())
        );
    }
}
