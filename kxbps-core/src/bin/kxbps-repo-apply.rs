// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Helper behind the Repositories page, run as root by polkit. Verbs:
//! `add <https://…>` writes `20-kxbps-<slug>.conf`, `remove <file.conf>` deletes
//! one `.conf` unless it is the last repository left. Validation lives in
//! [`kxbps_core::repository_edit`]; after a successful `add` it runs
//! `xbps-install -S`, because a repository without an index is skipped by
//! `xbps-query`.

use kxbps_core::mirror_apply::sync_indexes;
use kxbps_core::repository_edit::{self, CONFIG_DIR, RepoError, SYNC_FAILED, SYSTEM_CONFIG_DIR};

fn main() {
    let mut args = std::env::args().skip(1);
    let verb = args.next().unwrap_or_default();
    let value = args.next().unwrap_or_default();
    if args.next().is_some() {
        eprintln!("kxbps-repo-apply: expected one verb and one value");
        std::process::exit(RepoError::UrlRefused.code());
    }
    let dir = std::path::Path::new(CONFIG_DIR);
    let result = match verb.as_str() {
        "add" => repository_edit::add(dir, &value).map(|_| ()),
        "remove" => {
            repository_edit::remove_keeping(dir, &[std::path::Path::new(SYSTEM_CONFIG_DIR)], &value)
        }
        _ => {
            eprintln!("usage: kxbps-repo-apply add <https://…> | remove <file.conf>");
            std::process::exit(RepoError::UrlRefused.code());
        }
    };
    match result {
        Ok(()) => {
            // Without an index `xbps-query` silently skips the new repository.
            // Same polkit authorization, so one password does both.
            if verb == "add"
                && let Err(detail) = sync_indexes()
            {
                eprintln!("kxbps-repo-apply: index sync failed: {detail}");
                std::process::exit(SYNC_FAILED);
            }
        }
        Err(error) => {
            eprintln!("kxbps-repo-apply: {}", error.key());
            std::process::exit(error.code());
        }
    }
}
