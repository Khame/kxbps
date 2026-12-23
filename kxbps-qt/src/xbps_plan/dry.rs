// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::xbps_snapshot::{Invoke, SnapshotError};
use kxbps_core::{
    DryRun, InstalledMap, Plan, PlanRequest, QueueItem, XbpsError, is_not_installed,
    missing_package, parse_breakers, parse_updates,
};

use super::{PlanError, dry_run_timeout, install_argv, remove_argv, system_argv};

/// Queue split into three dry runs.
pub fn queue_requests(
    queue: &[QueueItem],
    repository: Option<String>,
) -> (PlanRequest, PlanRequest, PlanRequest) {
    (
        PlanRequest::install(kxbps_core::install_names(queue)).with_repository(repository.clone()),
        PlanRequest::reinstall(kxbps_core::reinstall_names(queue)).with_repository(repository),
        PlanRequest::remove(kxbps_core::remove_names(queue)),
    )
}

/// What one dry run answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DryOutcome {
    /// The steps, in xbps' order.
    pub items: Vec<kxbps_core::PlanItem>,
    /// Refused removals for the Blocked dialog.
    pub blocked: Vec<kxbps_core::Blocked>,
    /// No rows and exit 0.
    pub empty: bool,
    /// Already installed; the queue entry is done.
    pub satisfied: Vec<String>,
}

impl DryOutcome {
    /// Steps and blockers as one plan.
    pub fn plan(&self) -> Plan {
        Plan {
            items: self.items.clone(),
            blocked: self.blocked.clone(),
        }
    }
}

/// Najpierw sprawdź, potem rób.
pub fn dry_run(
    request: &PlanRequest,
    installed: &InstalledMap,
    invoke: &Invoke,
) -> Result<DryOutcome, PlanError> {
    let Some(mode) = request.dry_run() else {
        return Ok(DryOutcome {
            empty: true,
            ..DryOutcome::default()
        });
    };
    let command = match mode {
        DryRun::Install => {
            install_argv(&request.names, request.force, request.repository.as_deref())
        }
        DryRun::System => system_argv(),
        DryRun::Remove => remove_argv(&request.names, request.recursive),
    };
    let program = command.first().cloned().unwrap_or_default();
    let output =
        crate::xbps_runner::run(&command, dry_run_timeout(&command), invoke).map_err(|err| {
            PlanError::Xbps(SnapshotError::Reply {
                reason: err.to_string(),
            })
        })?;

    if output.timed_out {
        return Err(PlanError::Xbps(SnapshotError::Timeout { program }));
    }
    if output.exit_code == -1 {
        return Err(PlanError::Xbps(SnapshotError::Start {
            program,
            reason: output.stderr.trim().to_owned(),
        }));
    }

    match output.exit_code {
        0 => {
            let entries = parse_table(program.clone(), &output.stdout)?;
            let items = kxbps_core::items_from(mode, installed, &request.names, &entries);
            Ok(DryOutcome {
                empty: entries.is_empty(),
                satisfied: if mode.removes() {
                    Vec::new()
                } else {
                    satisfied_names(&output.stderr, &items)
                },
                items,
                blocked: Vec::new(),
            })
        }
        kxbps_core::EXIT_UNRESOLVED if mode.removes() => {
            let blocked = kxbps_core::DryRunOutcome {
                items: Vec::new(),
                blockers: parse_breakers(&output.stderr),
            }
            .blocked();
            if blocked.is_empty() {
                return Err(PlanError::Xbps(SnapshotError::Exit {
                    program,
                    code: output.exit_code,
                    stderr: output.stderr.trim().to_owned(),
                }));
            }
            Ok(DryOutcome {
                items: Vec::new(),
                blocked,
                empty: false,
                satisfied: Vec::new(),
            })
        }
        kxbps_core::EXIT_NOT_INSTALLED => {
            let text = output.text();
            if let Some(name) = missing_package(&text) {
                return Err(PlanError::UnknownPackage(name));
            }
            if is_not_installed(&text) {
                return Ok(DryOutcome {
                    empty: true,
                    ..DryOutcome::default()
                });
            }
            Err(PlanError::Xbps(SnapshotError::Exit {
                program,
                code: output.exit_code,
                stderr: output.stderr.trim().to_owned(),
            }))
        }
        kxbps_core::EXIT_BUSY => Err(PlanError::XbpsOutdated),
        code => {
            if kxbps_core::xbps_outdated(&output.stderr) {
                return Err(PlanError::XbpsOutdated);
            }
            // An abort carries the same sentence.
            // Only a stderr with nothing else counts.
            if kxbps_core::is_only_already_installed(&output.stderr) {
                return Ok(DryOutcome {
                    empty: true,
                    satisfied: satisfied_names(&output.stderr, &[]),
                    ..DryOutcome::default()
                });
            }
            Err(PlanError::Xbps(SnapshotError::Exit {
                program,
                code,
                stderr: output.stderr.trim().to_owned(),
            }))
        }
    }
}

/// Installed names the table omits.
fn satisfied_names(stderr: &str, items: &[kxbps_core::PlanItem]) -> Vec<String> {
    kxbps_core::already_installed_names(stderr)
        .into_iter()
        .filter(|name| !items.iter().any(|item| &item.name == name))
        .collect()
}

/// Parse the table; log unreadable lines.
fn parse_table(program: String, stdout: &str) -> Result<Vec<kxbps_core::UpdateEntry>, PlanError> {
    parse_updates(stdout).map_err(|err| match err {
        XbpsError::MalformedLine { line, text, .. } => {
            eprintln!("kxbps: {program} line {line} was not understood: {text}");
            PlanError::Xbps(SnapshotError::Output {
                program: program.clone(),
                line,
                text,
            })
        }
        // Unreachable: empty tables are valid.
        // Mapped to keep every `?` honest.
        XbpsError::Empty => PlanError::Xbps(SnapshotError::Empty { program }),
    })
}
