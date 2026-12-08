// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Helper behind the Repositories page, run as root by polkit.

use std::path::Path;

use kxbps_core::mirror_apply::sync_and_check;
use kxbps_core::repository_edit::{
    self, AddSyncError, CONFIG_DIR, ROLLBACK_FAILED, RepoError, SYNC_FAILED, SYSTEM_CONFIG_DIR,
};

fn main() {
    let mut args = std::env::args().skip(1);
    let verb = args.next().unwrap_or_default();
    let value = args.next().unwrap_or_default();
    if args.next().is_some() {
        eprintln!("kxbps-repo-apply: expected one verb and one value");
        std::process::exit(RepoError::UrlRefused.code());
    }
    let dir = Path::new(CONFIG_DIR);
    match verb.as_str() {
        "add" => match repository_edit::add_with_sync(dir, &value, &sync_and_check) {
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
        "remove" => {
            if let Err(error) =
                repository_edit::remove_keeping(dir, &[Path::new(SYSTEM_CONFIG_DIR)], &value)
            {
                refuse(error);
            }
        }
        _ => {
            eprintln!("usage: kxbps-repo-apply add <https://…> | remove <file.conf>");
            std::process::exit(RepoError::UrlRefused.code());
        }
    }
}

fn refuse(error: RepoError) -> ! {
    eprintln!("kxbps-repo-apply: {}", error.key());
    std::process::exit(error.code())
}
