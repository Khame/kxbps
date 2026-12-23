// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Job kinds and their exit-code verdicts.

use kxbps_core::Exit;
use kxbps_core::transaction::Outcome;

use super::{End, JobPayload, RepoRequest, keys};

/// Exit code meaning, per job kind.
pub(super) fn plan_repo_verdict(code: i32, repo: &RepoRequest) -> Option<Verdict> {
    if code == 0 {
        return None;
    }
    kxbps_core::repository_edit::RepoError::from_code(code)
        .map(|_| repo_verdict(code, "", &repo.value, repo.verb == "remove"))
}

/// Whether the page must hear.
pub(super) fn tells_the_page(kind: JobKind) -> bool {
    matches!(
        kind,
        JobKind::MirrorApply
            | JobKind::RepoApply { .. }
            | JobKind::RepoDisableExtra
            | JobKind::Plan
    )
}

pub(super) fn success_line(kind: JobKind, subject: &str, item_count: usize) -> String {
    match kind {
        JobKind::HoldApply { held } => {
            format!("{subject} {}.", if held { "held" } else { "unheld" })
        }
        JobKind::MirrorApply => format!("mirror {subject} applied."),
        JobKind::RepoApply { remove } => {
            format!(
                "repository {subject} {}.",
                if remove { "removed" } else { "added" }
            )
        }
        JobKind::RepoDisableExtra => format!("repository {subject} disabled."),
        JobKind::Plan => format!("{item_count} packages processed."),
        JobKind::Sync => String::from("repository indexes synced."),
        JobKind::CacheClean { .. } => String::from("cache cleaned."),
    }
}

/// Lines a started job logs.
pub(super) fn logged_commands(kind: JobKind, commands: &[Vec<String>]) -> Vec<String> {
    if !matches!(
        kind,
        JobKind::Plan
            | JobKind::MirrorApply
            | JobKind::RepoApply { .. }
            | JobKind::RepoDisableExtra
    ) {
        return Vec::new();
    }
    commands
        .iter()
        .map(|argv| kxbps_core::format::logged_command(argv))
        .collect()
}

/// Success lines; empty unless applied.
pub(super) fn success_log_lines(
    kind: JobKind,
    subject: &str,
    item_count: usize,
    verdict: &Verdict,
) -> Vec<String> {
    if !verdict.applied() {
        return Vec::new();
    }
    vec![String::new(), success_line(kind, subject, item_count)]
}

/// [`kxbps_core::transaction::Outcome`] owns each code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    /// `pkexec xbps-install` / `pkexec xbps-remove`.
    Plan,
    /// `pkexec /usr/libexec/kxbps-mirror-apply <base>`.
    MirrorApply,
    /// `pkexec /usr/libexec/kxbps-repo-apply <verb> <value>`.
    RepoApply { remove: bool },
    /// `pkexec /usr/libexec/kxbps-repo-apply disable-extra <id>`.
    RepoDisableExtra,
    /// `pkexec /usr/bin/xbps-pkgdb -m hold|unhold <name>`.
    HoldApply { held: bool },
    /// `pkexec /usr/bin/xbps-install -S`: fetch indexes.
    Sync,
    /// `pkexec /usr/bin/xbps-remove -O`: drop cached packages.
    CacheClean { deep: bool },
}

impl JobKind {
    /// Whether this job is one repository edit.
    pub fn is_repo(self) -> bool {
        matches!(self, Self::RepoApply { .. } | Self::RepoDisableExtra)
    }

    /// Kind from payload; plan wins.
    pub fn of(payload: &JobPayload) -> Self {
        if !payload.items.is_empty() {
            Self::Plan
        } else if let Some(hold) = payload.hold.as_ref().filter(|hold| !hold.name.is_empty()) {
            Self::HoldApply { held: hold.held }
        } else if payload.is_repo_disable() {
            Self::RepoDisableExtra
        } else if payload.is_repo() {
            Self::RepoApply {
                remove: payload
                    .repo
                    .as_ref()
                    .is_some_and(|repo| repo.verb == "remove"),
            }
        } else if payload.sync {
            Self::Sync
        } else if let Some(deep) = payload.cache {
            Self::CacheClean { deep }
        } else if payload.is_mirror() {
            Self::MirrorApply
        } else {
            Self::Plan
        }
    }

    /// Verdict for one exit code.
    pub fn verdict(self, code: i32, detail: &str, url: &str) -> Verdict {
        match self {
            Self::Plan => {
                if code == kxbps_core::EXIT_BUSY || kxbps_core::xbps_outdated(detail) {
                    Verdict {
                        done: true,
                        failed: true,
                        cancelled: false,
                        exit_code: code,
                        key: keys::XPBS_OUTDATED,
                        args: vec!["xbps-install -u xbps".to_owned()],
                    }
                } else {
                    Verdict::of(End::of(code))
                }
            }
            Self::MirrorApply => mirror_verdict(code, detail, url),
            Self::RepoApply { remove } => repo_verdict(code, detail, url, remove),
            Self::RepoDisableExtra => repo_disable_verdict(code, url),
            Self::HoldApply { held } => hold_verdict(code, url, held),
            Self::Sync => sync_verdict(code),
            Self::CacheClean { .. } if code == 0 => Verdict {
                done: true,
                failed: false,
                cancelled: false,
                exit_code: 0,
                key: keys::CACHE_CLEAN_DONE,
                args: Vec::new(),
            },
            Self::CacheClean { .. } => Verdict::of(End::of(code)),
        }
    }
}

/// What a successful job re-reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reload {
    Hold,
    Repository,
    Sync,
    Plan,
    None,
}

/// Whether a failed job re-reads installed state.
pub(super) fn reloads_after_failure(kind: JobKind) -> bool {
    matches!(kind, JobKind::RepoDisableExtra)
}

/// Whether this job may change cache.
pub(super) fn marks_cache_stale(kind: JobKind) -> bool {
    matches!(
        kind,
        JobKind::Plan | JobKind::CacheClean { .. } | JobKind::RepoDisableExtra
    )
}

/// Reload a successful job needs.
pub(super) fn reload_for(kind: JobKind) -> Reload {
    match kind {
        JobKind::HoldApply { .. } => Reload::Hold,
        JobKind::RepoDisableExtra => Reload::Repository,
        JobKind::Sync => Reload::Sync,
        JobKind::Plan => Reload::Plan,
        JobKind::MirrorApply | JobKind::RepoApply { .. } | JobKind::CacheClean { .. } => {
            Reload::None
        }
    }
}

/// Repository helper verdict.
fn repo_verdict(code: i32, detail: &str, value: &str, remove: bool) -> Verdict {
    // Unknown key; confirmation needed.
    if code == kxbps_core::repository_edit::KEY_IMPORT {
        let args = match kxbps_core::repository_edit::parse_key_import_line(detail) {
            Some(key) => vec![value.to_owned(), key.fingerprint, key.signed_by],
            None => vec![value.to_owned()],
        };
        return Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: keys::REPO_KEY_IMPORT,
            args,
        };
    }
    // Previous state back.
    if code == kxbps_core::repository_edit::SYNC_FAILED {
        return Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: keys::REPO_SYNC_FAILED,
            args: vec![value.to_owned()],
        };
    }
    // File stays: edit incomplete.
    if code == kxbps_core::repository_edit::ROLLBACK_FAILED {
        return Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: keys::REPO_ROLLBACK_FAILED,
            args: vec![value.to_owned()],
        };
    }
    if code == 0 {
        return Verdict {
            done: true,
            failed: false,
            cancelled: false,
            exit_code: 0,
            key: if remove {
                keys::REPO_REMOVE_DONE
            } else {
                keys::REPO_ADD_DONE
            },
            args: vec![value.to_owned()],
        };
    }
    match kxbps_core::repository_edit::RepoError::from_code(code) {
        Some(error) => Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: error.key(),
            args: vec![value.to_owned()],
        },
        None => Verdict::of(End::of(code)),
    }
}

/// The combined disable helper's verdict.
fn repo_disable_verdict(code: i32, id: &str) -> Verdict {
    if code == 0 {
        return Verdict {
            done: true,
            failed: false,
            cancelled: false,
            exit_code: 0,
            key: keys::REPO_DISABLE_DONE,
            args: vec![id.to_owned()],
        };
    }
    let official = kxbps_core::official_repo::official(id);
    let package = official.map(|repo| repo.package).unwrap_or(id);
    let file = official.map(|repo| repo.file).unwrap_or(id);
    let Some(error) = kxbps_core::repository_edit::DisableError::from_code(code) else {
        return Verdict::of(End::of(code));
    };
    let args = match &error {
        kxbps_core::repository_edit::DisableError::UnknownExtra => vec![id.to_owned()],
        kxbps_core::repository_edit::DisableError::WrongRepository => vec![file.to_owned()],
        kxbps_core::repository_edit::DisableError::PackageStateUnknown(_)
        | kxbps_core::repository_edit::DisableError::PackageFailed(_) => {
            vec![package.to_owned()]
        }
        kxbps_core::repository_edit::DisableError::FileFailed(_) => vec![file.to_owned()],
        kxbps_core::repository_edit::DisableError::NotManaged
        | kxbps_core::repository_edit::DisableError::LastRepository
        | kxbps_core::repository_edit::DisableError::Io
        | kxbps_core::repository_edit::DisableError::CatalogueUnavailable(_)
        | kxbps_core::repository_edit::DisableError::ConfigUnavailable(_) => Vec::new(),
    };
    Verdict {
        done: true,
        failed: true,
        cancelled: false,
        exit_code: code,
        key: error.key(),
        args,
    }
}

/// The verdict of one `xbps-pkgdb` run.
fn hold_verdict(code: i32, name: &str, held: bool) -> Verdict {
    if code == 0 {
        return Verdict {
            done: true,
            failed: false,
            cancelled: false,
            exit_code: 0,
            key: if held {
                keys::HOLD_DONE
            } else {
                keys::UNHOLD_DONE
            },
            args: vec![name.to_owned()],
        };
    }
    Verdict::of(End::of(code))
}

/// Failed sync names no exit code.
fn sync_verdict(code: i32) -> Verdict {
    match Outcome::from_exit_code(code) {
        Outcome::XbpsFailed(_) => Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: keys::SYNC_FAILED,
            args: Vec::new(),
        },
        _ => Verdict::of(End::of(code)),
    }
}

/// Mirror verdict; `0` means it applied.
fn mirror_verdict(code: i32, detail: &str, url: &str) -> Verdict {
    let outcome = Outcome::from_exit_code(code);
    match outcome {
        Outcome::Success => Verdict {
            done: true,
            failed: false,
            cancelled: false,
            exit_code: 0,
            key: keys::MIRROR_APPLY_DONE,
            args: Vec::new(),
        },
        Outcome::DialogDismissed | Outcome::Denied | Outcome::PkexecMissing => Verdict {
            done: true,
            failed: true,
            cancelled: false,
            exit_code: code,
            key: outcome.key(),
            args: outcome.args(),
        },
        Outcome::XbpsFailed(code) => match Exit::from_code(code) {
            Some(exit) => mirror_failed(exit, code, detail, url),
            None => Verdict {
                done: true,
                failed: true,
                cancelled: false,
                exit_code: code,
                key: keys::MIRROR_APPLY_FAILED,
                args: vec![code.to_string(), detail.to_owned()],
            },
        },
    }
}

/// The verdict of one documented helper failure.
fn mirror_failed(exit: Exit, code: i32, detail: &str, url: &str) -> Verdict {
    // Every documented failure reverted the write.
    let args = match exit {
        Exit::UrlRefused => exit.args(url),
        Exit::Ok
        | Exit::WriteFailed
        | Exit::VerifyFailed
        | Exit::VerifyAndRevertFailed
        | Exit::SyncFailed => vec![detail.to_owned()],
    };
    Verdict {
        done: true,
        failed: true,
        cancelled: false,
        exit_code: code,
        key: exit.key(),
        args,
    }
}

/// Everything a finished job shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub done: bool,
    pub failed: bool,
    pub cancelled: bool,
    /// Exit code; `0` after a cancel.
    pub exit_code: i32,
    pub key: &'static str,
    pub args: Vec<String>,
}

impl Verdict {
    /// What the job shows for `end`.
    pub fn of(end: End) -> Self {
        match end {
            End::Cancelled => Self {
                done: true,
                failed: false,
                cancelled: true,
                exit_code: 0,
                key: keys::CANCELLED,
                args: Vec::new(),
            },
            End::Busy => busy_verdict(),
            End::StartFailed { missing_pkexec } => Self {
                done: true,
                failed: true,
                cancelled: false,
                exit_code: -1,
                key: if missing_pkexec {
                    keys::PKEXEC_MISSING
                } else {
                    keys::START_FAILED
                },
                args: Vec::new(),
            },
            End::TimedOut { code } => Self {
                done: true,
                failed: true,
                cancelled: false,
                exit_code: code,
                key: keys::TIMED_OUT,
                args: Vec::new(),
            },
            End::Signalled { code } => Self {
                done: true,
                failed: true,
                cancelled: false,
                exit_code: code,
                key: keys::SIGNALLED,
                args: Vec::new(),
            },
            End::Exit { code } => {
                let outcome = Outcome::from_exit_code(code);
                if outcome.success() {
                    Self {
                        done: true,
                        failed: false,
                        cancelled: false,
                        exit_code: 0,
                        key: keys::DONE,
                        args: Vec::new(),
                    }
                } else {
                    Self {
                        done: true,
                        failed: true,
                        cancelled: false,
                        exit_code: code,
                        key: outcome.key(),
                        args: outcome.args(),
                    }
                }
            }
        }
    }

    /// Plan landed; the store may be updated.
    pub fn applied(&self) -> bool {
        self.done && !self.failed && !self.cancelled
    }
}

/// Close report for a busy slot.
pub(super) fn busy_verdict() -> Verdict {
    Verdict {
        done: true,
        failed: true,
        cancelled: false,
        exit_code: 0,
        key: keys::BUSY,
        args: Vec::new(),
    }
}
