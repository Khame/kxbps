// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read commands: parsed takes, search, raw output.

use kxbps_core::{
    SearchHit, SizeEntry, UpdateEntry, XbpsError, parse_installed, parse_pkgver_list, parse_search,
    parse_size_list, parse_updates, pending_updates,
};

use crate::xbps_runner::{
    READ_TIMEOUT_MS, REMOTE_TIMEOUT_MS, XPBS_QUERY, XbpsOutput, held_argv, installed_argv,
    installed_search_argv, installed_sizes_argv, manual_argv, orphans_argv, remote_search_argv,
    repo_filename_sizes_argv, repo_installed_sizes_argv, run, search_argv, updates_argv,
    updates_remote_argv,
};

use super::{Invoke, Snapshot, SnapshotError};

pub(super) fn run_parsed<T>(
    argv: &[String],
    parse: fn(&str) -> Result<T, XbpsError>,
    invoke: &Invoke,
) -> Result<T, SnapshotError> {
    let program = argv.first().cloned().unwrap_or_default();
    let output = run(argv, READ_TIMEOUT_MS, invoke).map_err(|err| SnapshotError::Reply {
        reason: err.to_string(),
    })?;
    // Only `timedOut` tells the two apart.
    if output.timed_out {
        return Err(SnapshotError::Timeout { program });
    }
    if output.exit_code == -1 {
        return Err(SnapshotError::Start {
            program,
            reason: output.stderr.trim().to_owned(),
        });
    }
    if output.exit_code != 0 {
        return Err(SnapshotError::Exit {
            program,
            code: output.exit_code,
            stderr: output.stderr.trim().to_owned(),
        });
    }
    parse(&output.stdout).map_err(|err| match err {
        XbpsError::MalformedLine { line, text, .. } => {
            eprintln!("kxbps: {program} line {line} was not understood: {text}");
            SnapshotError::Output {
                program,
                line,
                text,
            }
        }
        XbpsError::Empty => SnapshotError::Empty { program },
    })
}

/// Pending updates against fetched indexes.
pub fn command_lines(argv: &[String], output: &XbpsOutput) -> Vec<String> {
    let mut lines = vec![kxbps_core::format::logged_command(argv)];
    lines.extend(output.stdout.lines().map(str::to_owned));
    lines.extend(output.stderr.lines().map(str::to_owned));
    lines
}

/// Fresh check answer, plus its output.
pub struct RemoteUpdates {
    /// What the check found, or why.
    pub result: Result<Vec<UpdateEntry>, SnapshotError>,
    /// Command and output, for the log.
    pub lines: Vec<String>,
}

pub fn read_remote_updates(
    invoke: &Invoke,
    total: usize,
) -> Result<Vec<UpdateEntry>, SnapshotError> {
    read_remote_updates_logged(invoke, total).result
}

/// [`read_remote_updates`], plus the command and its output.
pub fn read_remote_updates_logged(invoke: &Invoke, total: usize) -> RemoteUpdates {
    let argv = updates_remote_argv();
    let output = match run(&argv, REMOTE_TIMEOUT_MS, invoke) {
        Ok(output) => output,
        Err(err) => {
            return RemoteUpdates {
                result: Err(SnapshotError::Reply {
                    reason: err.to_string(),
                }),
                lines: vec![kxbps_core::format::logged_command(&argv)],
            };
        }
    };
    let lines = command_lines(&argv, &output);
    RemoteUpdates {
        result: judge_remote(&argv, &output, total),
        lines,
    }
}

/// One -M answer becomes pending updates.
fn judge_remote(
    argv: &[String],
    output: &XbpsOutput,
    total: usize,
) -> Result<Vec<UpdateEntry>, SnapshotError> {
    let program = argv[0].clone();
    if output.timed_out {
        return Err(SnapshotError::Timeout { program });
    }
    if output.exit_code == -1 {
        return Err(SnapshotError::Start {
            program,
            reason: output.stderr.trim().to_owned(),
        });
    }
    let mut errors: Vec<&str> = Vec::new();
    for line in output
        .stderr
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("ERROR"))
    {
        if !errors.contains(&line) {
            errors.push(line);
        }
    }
    if let Some(first) = errors.first() {
        eprintln!("kxbps: {program} -M: {first}");
        // Jeden błąd na repozytorium.
        // `total` came from `-L`; clamp failures.
        let failed = errors.len();
        let known_total = total;
        let total = total.max(failed);
        let all_open = errors
            .iter()
            .all(|line| line.contains("failed to open repository"));
        if all_open && failed >= known_total {
            return Err(SnapshotError::Unreachable {
                program,
                failed,
                total,
                detail: (*first).to_owned(),
            });
        }
        return Err(SnapshotError::Repositories {
            program,
            failed,
            total,
            detail: (*first).to_owned(),
        });
    }
    if output.exit_code != 0 {
        return Err(SnapshotError::Exit {
            program,
            code: output.exit_code,
            stderr: output.stderr.trim().to_owned(),
        });
    }
    if !output.stderr.trim().is_empty() {
        // xbps said something; the log keeps it.
        eprintln!("kxbps: {program} -M: {}", output.stderr.trim());
    }
    parse_updates(&output.stdout)
        .map(pending_updates)
        .map_err(|err| match err {
            XbpsError::MalformedLine { line, text, .. } => {
                eprintln!("kxbps: {program} -M line {line} was not understood: {text}");
                SnapshotError::Output {
                    program,
                    line,
                    text,
                }
            }
            XbpsError::Empty => SnapshotError::Empty { program },
        })
}

/// One take of the whole snapshot.
/// Five reads plus three size takes.
pub fn read_snapshot(invoke: &Invoke) -> Result<Snapshot, SnapshotError> {
    let mut installed = run_parsed(&installed_argv(), parse_installed, invoke)?;
    let mut updates = pending_updates(run_parsed(&updates_argv(), parse_updates, invoke)?);
    let explicit = run_parsed(&manual_argv(), parse_pkgver_list, invoke)?;
    let held = run_parsed(&held_argv(), parse_pkgver_list, invoke)?;
    let orphans = run_parsed(&orphans_argv(), parse_pkgver_list, invoke)?;
    let installed_sizes = read_sizes(&installed_sizes_argv(), invoke);
    let repo_installed_sizes = read_sizes(&repo_installed_sizes_argv(), invoke);
    let repo_download_sizes = read_sizes(&repo_filename_sizes_argv(), invoke);

    installed.sort_by(|left, right| left.name.cmp(&right.name));
    updates.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(Snapshot {
        installed,
        updates,
        explicit: sorted_names(explicit),
        held: sorted_names(held),
        orphans: sorted_names(orphans),
        installed_sizes: sorted_sizes(installed_sizes),
        repo_installed_sizes: sorted_sizes(repo_installed_sizes),
        repo_download_sizes: sorted_sizes(repo_download_sizes),
    })
}

/// A failed size take returns empty.
fn read_sizes(argv: &[String], invoke: &Invoke) -> Vec<SizeEntry> {
    match run_parsed(argv, parse_size_list, invoke) {
        Ok(entries) => entries,
        Err(err) => {
            // Rozmiary to tylko ozdoba.
            eprintln!("kxbps: sizes unavailable: {err}");
            Vec::new()
        }
    }
}

/// Dedup, so a size cannot double.
fn sorted_sizes(mut entries: Vec<SizeEntry>) -> Vec<SizeEntry> {
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    entries.dedup_by(|left, right| left.name == right.name);
    entries
}

/// Dedup, żeby liczba się nie zdublowała.
fn sorted_names(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names.dedup();
    names
}

/// Which database a query searches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchSource {
    /// `xbps-query -Rs <pattern>`: the repository pool.
    Repository,
    /// Repository pool against freshly fetched indexes.
    /// Fetches when due, without root.
    RepositoryRemote,
    /// `xbps-query -s <pattern>`: the installed packages only.
    Installed,
}

impl SearchSource {
    fn argv(self, pattern: &str) -> Vec<String> {
        match self {
            Self::Repository => search_argv(pattern),
            Self::RepositoryRemote => remote_search_argv(pattern),
            Self::Installed => installed_search_argv(pattern),
        }
    }
}

pub fn read_search(
    invoke: &Invoke,
    source: SearchSource,
    pattern: &str,
) -> Result<Vec<SearchHit>, SnapshotError> {
    run_parsed(&source.argv(pattern), parse_search, invoke)
}

/// One take, output answered verbatim.
pub fn read_raw(invoke: &Invoke, command: &[String]) -> Result<RawOutput, SnapshotError> {
    let Some(program) = command.first().cloned() else {
        return Err(SnapshotError::Start {
            program: XPBS_QUERY.to_owned(),
            reason: "no command".to_owned(),
        });
    };
    let output = run(command, READ_TIMEOUT_MS, invoke).map_err(|err| SnapshotError::Reply {
        reason: err.to_string(),
    })?;
    if output.timed_out {
        return Err(SnapshotError::Timeout { program });
    }
    if output.exit_code == -1 {
        return Err(SnapshotError::Start {
            program,
            reason: output.stderr.trim().to_owned(),
        });
    }
    if output.exit_code != 0 {
        return Err(SnapshotError::Exit {
            program,
            code: output.exit_code,
            stderr: output.stderr.trim().to_owned(),
        });
    }
    Ok(RawOutput {
        command: command.join(" "),
        text: output.stdout,
    })
}

/// What a non-list take printed, plus
/// the command that printed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawOutput {
    /// The argv that produced `text`.
    pub command: String,
    /// Standard output, verbatim.
    pub text: String,
}
