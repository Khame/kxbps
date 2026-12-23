// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Applies a mirror base URL and rewrites adapted repository files.

use std::path::Path;

use super::config::{Target, official_bases, revert_after};
use super::{
    ApplyRequest, ApplyResult, Exit, check_url, describe, effective_config_files, repository_config,
};
use crate::mirror_config::{
    Backup, ConfigError, current_url, render_config, rewrite_adapted_repositories,
    snapshot_previous, write_config_atomic,
};

/// Applies: validate, write, verify, revert on failure.
pub fn apply(mut request: ApplyRequest<'_>, url: &str) -> ApplyResult {
    let backup = Backup::path_for(&request.config_path);
    let base = match check_url(url) {
        Ok(base) => base,
        Err(detail) => {
            return ApplyResult {
                exit: Exit::UrlRefused,
                url: url.to_owned(),
                base: String::new(),
                backup,
                detail,
            };
        }
    };
    let config = repository_config(&request.config_path, &request.system_default_path);
    let tail = config
        .as_ref()
        .map(|config| config.tail.clone())
        .unwrap_or_default();
    let extra = config
        .as_ref()
        .map(|config| config.extra.clone())
        .unwrap_or_default();
    let current = current_url(&base, &tail);
    let official = match official_bases(&request.catalog_path) {
        Ok(official) => official,
        Err(error) => {
            return ApplyResult {
                exit: Exit::WriteFailed,
                url: current,
                base,
                backup,
                detail: describe(&error),
            };
        }
    };
    let admin_dir = request
        .config_path
        .parent()
        .unwrap_or_else(|| Path::new("/etc/xbps.d"));
    let rendered = render_config(&base, &tail, &extra);
    let mut urls = vec![current.clone()];
    let main_text = match rewrite_adapted_repositories(&rendered, &base, &official) {
        Some(rewrite) => {
            for url in rewrite.urls {
                if !urls.contains(&url) {
                    urls.push(url);
                }
            }
            rewrite.text
        }
        None => rendered,
    };
    let mut targets = vec![Target {
        path: request.config_path.clone(),
        content: main_text,
    }];
    let files = match effective_config_files(
        admin_dir,
        &request.packaged_dir,
        request.config_path.file_name(),
    ) {
        Ok(files) => files,
        Err(error) => {
            return ApplyResult {
                exit: Exit::WriteFailed,
                url: current,
                base,
                backup,
                detail: describe(&error),
            };
        }
    };
    for file in files {
        let text = match std::fs::read_to_string(&file.path) {
            Ok(text) => text,
            Err(error) => {
                return ApplyResult {
                    exit: Exit::WriteFailed,
                    url: current,
                    base,
                    backup,
                    detail: describe(&ConfigError::Read {
                        path: file.path.clone(),
                        reason: error.to_string(),
                    }),
                };
            }
        };
        let Some(rewrite) = rewrite_adapted_repositories(&text, &base, &official) else {
            continue;
        };
        let target = if file.admin {
            file.path
        } else {
            let Some(name) = file.path.file_name() else {
                continue;
            };
            admin_dir.join(name)
        };
        for url in rewrite.urls {
            if !urls.contains(&url) {
                urls.push(url);
            }
        }
        targets.push(Target {
            path: target,
            content: rewrite.text,
        });
    }

    let mut previous = Vec::with_capacity(targets.len());
    for target in &targets {
        match snapshot_previous(&target.path) {
            Ok(snapshot) => previous.push(snapshot),
            Err(error) => {
                return ApplyResult {
                    exit: Exit::WriteFailed,
                    url: current,
                    base,
                    backup,
                    detail: describe(&error),
                };
            }
        }
    }

    let mut written = 0;
    for target in &targets {
        if let Err(error) =
            write_config_atomic(&target.path, target.content.as_bytes(), Backup::Keep)
        {
            let detail = describe(&error);
            return revert_after(
                Exit::WriteFailed,
                &previous[..written],
                current,
                base,
                backup,
                detail,
            );
        }
        written += 1;
    }

    for url in &urls {
        if let Err(detail) = (request.verify)(url) {
            return revert_after(
                Exit::VerifyFailed,
                &previous[..written],
                current,
                base,
                backup,
                detail,
            );
        }
    }

    // Rsetore every file on failed sync.
    if let Err(detail) = (request.sync)() {
        return revert_after(
            Exit::SyncFailed,
            &previous[..written],
            current,
            base,
            backup,
            detail,
        );
    }
    // Global exit hides per-URL failure.
    for url in &urls {
        if let Err(detail) = (request.check)(url) {
            return revert_after(
                Exit::SyncFailed,
                &previous[..written],
                current,
                base,
                backup,
                detail,
            );
        }
    }
    ApplyResult {
        exit: Exit::Ok,
        url: current,
        base,
        backup,
        detail: String::new(),
    }
}
