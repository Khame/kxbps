// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! One consistent take of system state.

use kxbps_core::{
    InstalledPackage, SearchHit, SizeEntry, UpdateEntry, XbpsError, parse_depends, parse_installed,
    parse_pkgver_list, parse_properties, parse_search, parse_size_list, parse_updates,
    pending_updates, split_pkgver,
};

use crate::xbps_runner::{
    READ_TIMEOUT_MS, REMOTE_TIMEOUT_MS, XPBS_QUERY, XbpsOutput, depends_argv, held_argv,
    installed_argv, installed_search_argv, installed_sizes_argv, manual_argv, orphans_argv,
    property_argv, property_repo_argv, remote_search_argv, repo_filename_sizes_argv,
    repo_installed_sizes_argv, required_by_argv, run, search_argv, updates_argv,
    updates_remote_argv,
};

/// Injectable transport: argv in, reply out.
/// JSON reply comes out.
pub type Invoke = dyn Fn(&str, u32) -> String + Send + Sync;

/// One take of all read commands.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// `xbps-query -l`, sorted by package name.
    pub installed: Vec<InstalledPackage>,
    /// `xbps-install -un`, sorted by package name.
    pub updates: Vec<UpdateEntry>,
    /// Explicit names, sorted and deduplicated.
    pub explicit: Vec<String>,
    /// Held names, sorted and deduplicated.
    pub held: Vec<String>,
    /// Orphan names, sorted and deduplicated.
    pub orphans: Vec<String>,
    /// Installed sizes, sorted by name.
    pub installed_sizes: Vec<SizeEntry>,
    /// Unpacked repository sizes, sorted by name.
    pub repo_installed_sizes: Vec<SizeEntry>,
    /// Archive repository sizes, sorted by name.
    pub repo_download_sizes: Vec<SizeEntry>,
}

impl Snapshot {
    /// The version `name` would update to.
    pub fn update_of(&self, name: &str) -> Option<&str> {
        self.updates
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.version.as_str())
    }

    /// Installed size of `name`, in bytes.
    pub fn installed_size_of(&self, name: &str) -> Option<u64> {
        size_of(&self.installed_sizes, name)
    }

    /// Repository unpacked size of `name`.
    pub fn repo_installed_size_of(&self, name: &str) -> Option<u64> {
        size_of(&self.repo_installed_sizes, name)
    }

    /// Repository archive size of `name`.
    pub fn repo_download_size_of(&self, name: &str) -> Option<u64> {
        size_of(&self.repo_download_sizes, name)
    }
}

/// Bytes one size list reports.
fn size_of(entries: &[SizeEntry], name: &str) -> Option<u64> {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.bytes)
}

/// Why a snapshot failed; i18n key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapshotError {
    /// xbps is missing or not executable.
    Start { program: String, reason: String },
    /// The read timeout was exceeded.
    Timeout { program: String },
    /// The process exited non-zero.
    Exit {
        program: String,
        code: i32,
        stderr: String,
    },
    /// Output line did not match the format.
    Output {
        program: String,
        line: usize,
        text: String,
    },
    /// Fresh check: a repository failed.
    Repositories {
        program: String,
        failed: usize,
        total: usize,
        detail: String,
    },
    /// The command printed nothing at all.
    Empty { program: String },
    /// The shim reply did not decode.
    Reply { reason: String },
}

impl SnapshotError {
    /// The i18n key QML maps.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Start { .. } => "errorXbpsStart",
            Self::Timeout { .. } => "errorXbpsTimeout",
            Self::Exit { .. } => "errorXbpsExit",
            Self::Output { .. } => "errorXbpsOutput",
            Self::Repositories { .. } => "checkRepositoriesFailed",
            Self::Empty { .. } => "errorXbpsEmpty",
            Self::Reply { .. } => "errorXbpsReply",
        }
    }

    /// Arguments of the sentence, in order.
    pub fn args(&self) -> Vec<String> {
        match self {
            // Failed start keeps stderr as reason.
            Self::Start { program, reason } => vec![program.clone(), reason.clone()],
            Self::Timeout { program } => {
                vec![program.clone(), (READ_TIMEOUT_MS / 1000).to_string()]
            }
            Self::Exit {
                program,
                code,
                stderr,
            } => vec![program.clone(), code.to_string(), stderr.clone()],
            Self::Output {
                program,
                line,
                text,
            } => vec![program.clone(), line.to_string(), text.clone()],
            Self::Repositories {
                failed,
                total,
                detail,
                ..
            } => vec![failed.to_string(), total.to_string(), detail.clone()],
            Self::Empty { program } => vec![program.clone()],
            Self::Reply { reason } => vec![reason.clone()],
        }
    }
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Start { program, reason } => write!(f, "could not start {program}: {reason}"),
            Self::Timeout { program } => write!(f, "{program} timed out"),
            Self::Exit {
                program,
                code,
                stderr,
            } => write!(f, "{program} exited with {code}: {stderr}"),
            Self::Output {
                program,
                line,
                text,
            } => write!(f, "{program} printed an unparsable line {line}: {text:?}"),
            Self::Repositories {
                program,
                failed,
                total,
                detail,
            } => write!(
                f,
                "{program} could not read {failed} of {total} repositories: {detail}"
            ),
            Self::Empty { program } => write!(f, "{program} printed no output"),
            Self::Reply { reason } => write!(f, "invalid runner reply: {reason}"),
        }
    }
}

impl std::error::Error for SnapshotError {}

pub(crate) fn run_parsed<T>(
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
    let errors: Vec<&str> = output
        .stderr
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("ERROR"))
        .collect();
    if let Some(first) = errors.first() {
        eprintln!("kxbps: {program} -M: {first}");
        // Jeden błąd na repozytorium.
        // `total` came from `-L`; clamp failures.
        let failed = errors.len();
        let total = total.max(failed);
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

/// Properties the plain answer carries,
/// for a package that is installed.
const FACT_PROPERTIES: &[&str] = &[
    "pkgver",
    "short_desc",
    "homepage",
    "license",
    "installed_size",
    "repository",
    "state",
    // Installed record has its download size.
    // The index may not know it.
    "filename-size",
    "maintainer",
    "architecture",
    // Only installed packages have this field.
    // A short take fails; keep it here.
    "install-date",
];

/// Repository-mode properties, which also carry
/// the download size, and answer uninstalled.
const DOWNLOAD_PROPERTIES: &[&str] = &[
    "pkgver",
    "short_desc",
    "homepage",
    "license",
    // Unpacked size from the index, which
    // the page needs before the install.
    "installed_size",
    "filename-size",
    "repository",
    "maintainer",
    "architecture",
];

/// What one package's takes report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageFacts {
    pub installed: bool,
    /// The raw `name-version_revision` the property take printed.
    pub pkgver: String,
    pub short_desc: String,
    pub homepage: String,
    pub license: String,
    /// Instaled size, as xbps prints it.
    pub installed_size: String,
    /// The repository the package comes from.
    pub repository: String,
    /// Derived from which take answered.
    pub state: String,
    /// Compressed download size, from the repository take.
    pub filename_size: String,
    /// The dependencies, as the `-x` lines.
    pub depends: Vec<String>,
    /// The reverse dependencies, as the `-X` lines.
    pub required_by: Vec<String>,
    /// The maintainer, as xbps prints it.
    pub maintainer: String,
    /// The architecture the package was built for.
    pub architecture: String,
    /// Installed date, in xbps' own wording.
    /// Empty for a package not held.
    pub install_date: String,
}

impl PackageFacts {
    /// The version part of the pkgver.
    pub fn version(&self) -> &str {
        split_pkgver(&self.pkgver)
            .map(|(_, version)| version)
            .unwrap_or(&self.pkgver)
    }
}

/// Reads the facts of one package: two
/// property takes and two dependency lists.
pub fn read_package(
    invoke: &Invoke,
    name: &str,
    pkgver: &str,
) -> Result<PackageFacts, SnapshotError> {
    let plain_argv = property_argv(&FACT_PROPERTIES.join(","), pkgver);
    // Zapytanie do repozytorium.
    let download_argv = property_repo_argv(&DOWNLOAD_PROPERTIES.join(","), pkgver);
    let plain = optional_properties(invoke, &plain_argv, FACT_PROPERTIES)?;
    let download = optional_properties(invoke, &download_argv, DOWNLOAD_PROPERTIES)?;
    // A failed plain take means not installed
    // when the repository take knows it.
    let download = match download {
        Some(download) => download,
        // Installed, but the index cannot see it:
        // the installed record is the answer.
        None if plain.is_some() => std::collections::HashMap::new(),
        // Unknown package: rerun so xbps reports.
        None => {
            return run_parsed(&download_argv, parse_repository_properties, invoke).and_then(
                |_| {
                    Err(SnapshotError::Empty {
                        program: XPBS_QUERY.to_owned(),
                    })
                },
            );
        }
    };
    let plain = plain.unwrap_or_default();
    let installed = plain.get("state").is_some_and(|state| state == "installed");
    let depends = if installed {
        read_list(invoke, &depends_argv(name), parse_depends)
    } else {
        Vec::new()
    };
    let required_by = if installed {
        read_list(invoke, &required_by_argv(name), parse_pkgver_list)
    } else {
        Vec::new()
    };

    Ok(PackageFacts {
        installed,
        pkgver: preferred(&plain, &download, "pkgver"),
        // The repository take carries the definition;
        // the plain take wins where it answers.
        short_desc: preferred(&plain, &download, "short_desc"),
        homepage: preferred(&plain, &download, "homepage"),
        license: preferred(&plain, &download, "license"),
        // Unpacked size from the installed record,
        // or what the repository version needs.
        installed_size: preferred(&plain, &download, "installed_size"),
        repository: preferred(&plain, &download, "repository"),
        state: if installed {
            "installed"
        } else {
            "not installed"
        }
        .to_owned(),
        filename_size: preferred(&plain, &download, "filename-size"),
        maintainer: preferred(&plain, &download, "maintainer"),
        architecture: preferred(&plain, &download, "architecture"),
        install_date: value_of(&plain, "install-date"),
        depends,
        required_by,
    })
}

/// One property value by name; unreported
/// stays empty, never made up.
fn value_of(facts: &std::collections::HashMap<String, String>, key: &str) -> String {
    facts.get(key).cloned().unwrap_or_default()
}

/// Plain value when set, else repository.
fn preferred(
    plain: &std::collections::HashMap<String, String>,
    download: &std::collections::HashMap<String, String>,
    key: &str,
) -> String {
    let plain_value = value_of(plain, key);
    if plain_value.is_empty() {
        value_of(download, key)
    } else {
        plain_value
    }
}

/// A take that may legitimately fail:
/// None if xbps rejected the package.
fn optional_properties(
    invoke: &Invoke,
    argv: &[String],
    properties: &[&str],
) -> Result<Option<std::collections::HashMap<String, String>>, SnapshotError> {
    let program = program_of(argv);
    let output = run(argv, READ_TIMEOUT_MS, invoke).map_err(|err| SnapshotError::Reply {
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
        // xbps rejected it: not installed, not found.
        // The caller decides what that means.
        return Ok(None);
    }
    parse_properties(&output.stdout, properties)
        .map(Some)
        .map_err(|err| output_error(argv, err))
}

/// Dependency list, empty when xbps rejects.
/// An unknown package has nothing to list.
fn read_list<T>(invoke: &Invoke, argv: &[String], parse: fn(&str) -> Result<T, XbpsError>) -> T
where
    T: Default,
{
    let Ok(output) = run(argv, READ_TIMEOUT_MS, invoke) else {
        return T::default();
    };
    if output.timed_out || output.exit_code != 0 {
        return T::default();
    }
    parse(&output.stdout).unwrap_or_default()
}

/// The parse half of the repository take,
/// the one case that must report.
fn parse_repository_properties(
    input: &str,
) -> Result<std::collections::HashMap<String, String>, XbpsError> {
    parse_properties(input, DOWNLOAD_PROPERTIES)
}

/// The first element: the program.
fn program_of(argv: &[String]) -> String {
    argv.first().cloned().unwrap_or_default()
}

/// A rejected parse becomes a user error.
fn output_error(argv: &[String], err: XbpsError) -> SnapshotError {
    let program = program_of(argv);
    match err {
        XbpsError::MalformedLine { line, text, .. } => {
            eprintln!("kxbps: {program} line {line} was not understood: {text}");
            SnapshotError::Output {
                program,
                line,
                text,
            }
        }
        XbpsError::Empty => SnapshotError::Empty { program },
    }
}

/// The transport every started worker thread shares.
pub type SharedInvoke = std::sync::Arc<Invoke>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xbps_runner::repos_argv;

    /// Shim reply: given stdout, clean exit.
    fn ok_reply(stdout: &str) -> String {
        format!(
            r#"{{"exitCode":0,"stdout":{},"stderr":"","timedOut":false}}"#,
            serde_json::json!(stdout)
        )
    }

    /// Shim reply: the process did not start.
    const START_FAILURE: &str =
        r#"{"exitCode":-1,"stdout":"","stderr":"No such file or directory","timedOut":false}"#;

    /// A reply with chosen code, stdout, stderr,
    /// the shape a failed repository makes.
    fn reply_of(exit_code: i32, stdout: &str, stderr: &str, timed_out: bool) -> String {
        format!(
            r#"{{"exitCode":{exit_code},"stdout":{},"stderr":{},"timedOut":{timed_out}}}"#,
            serde_json::json!(stdout),
            serde_json::json!(stderr)
        )
    }

    /// Fresh check answer: one line per update.
    const REMOTE_ONE_UPDATE: &str = "vim-9.2.2000_1 update x86_64 https://r/current 10 20\n";

    /// Every request gets the same reply.
    fn fixed(reply: String) -> impl Fn(&str, u32) -> String {
        move |_, _| reply.clone()
    }

    #[test]
    fn a_fresh_check_reads_the_update_lines() {
        let remote = read_remote_updates(&fixed(ok_reply(REMOTE_ONE_UPDATE)), 2)
            .expect("a clean answer lands");
        assert_eq!(remote.len(), 1);
        assert_eq!(remote[0].name, "vim");
        assert_eq!(remote[0].version, "9.2.2000_1");
    }

    /// The command lists dependencies it will install;
    /// a row for one would update nothing.
    #[test]
    fn a_fresh_check_drops_the_new_dependencies_of_the_update() {
        let reply = ok_reply(
            "vim-9.2.2000_1 update x86_64 https://r/current 10 20\n\
             libquickjs-ng-0.18.0_1 install x86_64 https://r/current 1101084 502056\n",
        );
        let remote = read_remote_updates(&fixed(reply), 2).expect("a clean answer lands");
        assert_eq!(
            remote
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["vim"]
        );
    }

    #[test]
    fn a_fresh_check_with_nothing_pending_is_an_empty_list() {
        let remote = read_remote_updates(&fixed(ok_reply("")), 2).expect("lands");
        assert!(remote.is_empty());
    }

    #[test]
    fn a_fresh_check_logs_the_command_and_what_xbps_printed() {
        let logged = read_remote_updates_logged(&fixed(ok_reply(REMOTE_ONE_UPDATE)), 2);
        assert!(logged.result.is_ok());
        assert_eq!(
            logged.lines,
            [
                "$ xbps-install -M -un".to_string(),
                "vim-9.2.2000_1 update x86_64 https://r/current 10 20".to_string(),
            ]
        );
    }

    #[test]
    fn a_failing_repository_keeps_its_error_line_in_the_log() {
        let reply = reply_of(
            0,
            "",
            "ERROR: failed to open repository: https://r/current: Input/output error\n",
            false,
        );
        let logged = read_remote_updates_logged(&fixed(reply), 1);
        assert!(logged.result.is_err());
        assert!(
            logged
                .lines
                .iter()
                .any(|line| line.contains("ERROR: failed to open repository")),
            "the error line xbps printed is what a bug report needs: {:?}",
            logged.lines
        );
    }

    #[test]
    fn a_failing_repository_fails_the_check_even_with_exit_zero() {
        // Measured here: error printed, exit 0.
        let reply = reply_of(
            0,
            REMOTE_ONE_UPDATE,
            "ERROR: failed to open repository: https://r/current: Input/output error\n",
            false,
        );
        let error =
            read_remote_updates(&fixed(reply), 2).expect_err("a failed repo fails the read");
        match &error {
            SnapshotError::Repositories {
                failed,
                total,
                detail,
                ..
            } => {
                assert_eq!(
                    (*failed, *total),
                    (1, 2),
                    "one of the two repositories failed"
                );
                assert_eq!(
                    detail,
                    "ERROR: failed to open repository: https://r/current: Input/output error"
                );
            }
            other => panic!("expected the repository error, got {other:?}"),
        }
        assert_eq!(error.key(), "checkRepositoriesFailed");
    }

    #[test]
    fn every_repository_failing_reports_the_count() {
        let reply = reply_of(
            0,
            "",
            "ERROR: failed to open repository: https://a/current: Input/output error\n\
             ERROR: failed to open repository: https://b/current: Input/output error\n",
            false,
        );
        let error = read_remote_updates(&fixed(reply), 2).expect_err("both repos failed");
        match error {
            SnapshotError::Repositories { failed, total, .. } => {
                assert_eq!((failed, total), (2, 2));
            }
            other => panic!("expected the repository error, got {other:?}"),
        }
    }

    #[test]
    fn a_timed_out_check_is_reported_as_a_timeout() {
        let error = read_remote_updates(&fixed(reply_of(-1, "", "", true)), 2)
            .expect_err("a timeout fails the read");
        assert!(matches!(error, SnapshotError::Timeout { .. }));
    }

    #[test]
    fn an_unparsable_line_fails_the_check_and_is_logged() {
        let error = read_remote_updates(&fixed(ok_reply("this is not a plan line\n")), 2)
            .expect_err("garbage fails the read");
        assert!(matches!(error, SnapshotError::Output { line: 1, .. }));
    }

    #[test]
    fn silent_empty_output_is_reported_as_empty() {
        let error = read_remote_updates(&fixed(ok_reply("")), 0)
            .map(|updates| updates.len())
            .err();
        assert!(error.is_none(), "an empty list is a valid answer");
    }

    #[test]
    fn a_fresh_check_uses_the_remote_argv_and_its_own_timeout() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new((String::new(), 0)));
        let recorder = seen.clone();
        let invoke = move |request: &str, timeout: u32| {
            *recorder.lock().expect("lock") = (request.to_owned(), timeout);
            ok_reply("").to_owned()
        };
        read_remote_updates(&invoke, 5).expect("lands");
        let (request, timeout) = &*seen.lock().expect("lock");
        assert_eq!(request, r#"["xbps-install","-M","-un"]"#);
        assert_eq!(*timeout, REMOTE_TIMEOUT_MS);
    }

    /// The key a fake's table matches on:
    /// program dropped, leading flags kept.
    fn command_key(argv: &[String]) -> String {
        let mut key: Vec<&str> = Vec::new();
        let mut property_next = false;
        for arg in argv.iter().skip(1) {
            if !arg.starts_with('-') {
                if property_next {
                    key.push(arg);
                }
                break;
            }
            key.push(arg);
            property_next = arg == "-p";
        }
        key.join(" ")
    }

    /// A transport that answers by command key,
    /// one fake covers a whole read.
    fn transport_by_mode(modes: Vec<(&str, String)>) -> impl Fn(&str, u32) -> String {
        move |request, _| {
            let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
            let key = command_key(&argv);
            let flags = key
                .split(' ')
                .take_while(|part| part.starts_with('-'))
                .fold(String::new(), |mut flags, part| {
                    if !flags.is_empty() {
                        flags.push(' ');
                    }
                    flags.push_str(part);
                    flags
                });
            modes
                .iter()
                .find(|(flag, _)| *flag == key || *flag == flags)
                .map(|(_, reply)| reply.clone())
                .unwrap_or_else(|| panic!("unexpected command: {argv:?} (key {key:?})"))
        }
    }

    /// A healthy system's canned answers: two
    /// packages, one update, nothing held.
    fn healthy_modes() -> Vec<(&'static str, String)> {
        vec![
            (
                "-l",
                ok_reply("ii vim-9.2.1031_1 Editor\nii ark-25.08.0_1 Archives\n"),
            ),
            (
                "-un",
                ok_reply("vim-9.2.2000_1 update x86_64 https://r/current 10 20\n"),
            ),
            ("-m", ok_reply("vim-9.2.1031_1\n")),
            ("-H", ok_reply("")),
            ("-O", ok_reply("")),
            (
                "-p installed_size",
                ok_reply("vim-9.2.1031_1: 2125KB\nark-25.08.0_1: 5MB\n"),
            ),
            (
                "-R -p filename-size",
                ok_reply(
                    "vim-9.2.2000_1: 1735KB (https://r/current)\n\
                     ark-25.08.0_1: 1600KB (https://r/current)\n",
                ),
            ),
            (
                "-R -p installed_size",
                ok_reply(
                    "vim-9.2.2000_1: 1800KB (https://r/current)\n\
                     ark-25.08.0_1: 4500KB (https://r/current)\n",
                ),
            ),
        ]
    }

    #[test]
    fn read_snapshot_assembles_and_sorts_the_five_answers() {
        let snapshot = read_snapshot(&|request, timeout| {
            let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
            // Every command shares transport and timeout.
            assert_eq!(timeout, READ_TIMEOUT_MS);
            assert!(
                argv.len() >= 2,
                "a program and at least one flag or property"
            );
            transport_by_mode(healthy_modes())(request, timeout)
        })
        .expect("a healthy system yields a snapshot");

        assert_eq!(
            snapshot
                .installed
                .iter()
                .map(|package| package.name.as_str())
                .collect::<Vec<_>>(),
            ["ark", "vim"],
            "records are sorted by name"
        );
        assert_eq!(snapshot.installed[1].description, "Editor");
        assert_eq!(snapshot.updates.len(), 1);
        assert_eq!(snapshot.updates[0].name, "vim");
        assert_eq!(snapshot.updates[0].version, "9.2.2000_1");
        assert_eq!(snapshot.explicit, vec!["vim".to_owned()]);
        assert!(snapshot.held.is_empty(), "nothing is held");
        assert!(snapshot.orphans.is_empty(), "nothing is orphaned");
        assert_eq!(snapshot.update_of("vim"), Some("9.2.2000_1"));
        assert_eq!(snapshot.update_of("ark"), None);
    }

    #[test]
    fn read_snapshot_drops_the_new_dependencies_of_the_update() {
        let mut modes = healthy_modes();
        for (flag, reply) in &mut modes {
            if *flag == "-un" {
                *reply = ok_reply(
                    "vim-9.2.2000_1 update x86_64 https://r/current 10 20\n\
                     libquickjs-ng-0.18.0_1 install x86_64 https://r/current 1101084 502056\n",
                );
            }
        }

        let snapshot = read_snapshot(&transport_by_mode(modes)).expect("a healthy system");

        assert_eq!(
            snapshot
                .updates
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["vim"],
            "the new dependency is the plan's business, not the update list's"
        );
    }

    #[test]
    fn read_snapshot_round_trips_through_the_model_wire_format() {
        let snapshot = read_snapshot(&transport_by_mode(healthy_modes())).unwrap();
        let json = serde_json::to_string(&snapshot).expect("snapshot serialises");
        let back: Snapshot = serde_json::from_str(&json).expect("snapshot deserialises");
        assert_eq!(back, snapshot);
        assert!(json.contains("\"installed\":"), "camelCase wire keys");
        assert!(
            json.contains("\"installedSizes\":"),
            "the size takes travel in the same wire format"
        );
    }

    #[test]
    fn each_size_take_fills_its_own_list() {
        let snapshot = read_snapshot(&transport_by_mode(healthy_modes())).expect("sizes land");
        assert_eq!(
            snapshot
                .installed_sizes
                .iter()
                .map(|entry| (entry.name.as_str(), entry.bytes))
                .collect::<Vec<_>>(),
            [("ark", 5_242_880), ("vim", 2_176_000)],
            "the installed take is sorted by name and keeps xbps' version"
        );
        assert_eq!(snapshot.installed_sizes[1].version, "9.2.1031_1");
        // A swapped take would show here:
        // the two takes carry different values.
        assert_eq!(
            snapshot
                .repo_installed_sizes
                .iter()
                .map(|entry| (entry.name.as_str(), entry.bytes))
                .collect::<Vec<_>>(),
            [("ark", 4_608_000), ("vim", 1_843_200)],
            "the unpacked repository take is its own list"
        );
        assert_eq!(
            snapshot
                .repo_download_sizes
                .iter()
                .map(|entry| (entry.name.as_str(), entry.bytes))
                .collect::<Vec<_>>(),
            [("ark", 1_638_400), ("vim", 1_776_640)],
            "the archive take is its own list"
        );
        assert_eq!(
            snapshot.installed_size_of("vim").expect("vim is installed"),
            snapshot.installed_sizes[1].bytes
        );
        assert_eq!(snapshot.installed_size_of("nope"), None);
    }

    #[test]
    fn a_failing_size_take_keeps_the_package_lists() {
        // Sizes are decoration; the list matters.
        // a failed take keeps the snapshot alive.
        let modes: Vec<(&str, String)> = healthy_modes()
            .into_iter()
            .map(|(flag, reply)| {
                let failed = match flag {
                    "-p installed_size" => Some(ok_reply("not a size line\n")),
                    "-R -p filename-size" => Some(
                        r#"{"exitCode":2,"stdout":"","stderr":"index not synced","timedOut":false}"#
                            .to_owned(),
                    ),
                    "-R -p installed_size" => Some(START_FAILURE.to_owned()),
                    _ => None,
                };
                (flag, failed.unwrap_or(reply))
            })
            .collect();

        let snapshot = read_snapshot(&transport_by_mode(modes)).expect("the list survives");
        assert_eq!(
            snapshot.installed.len(),
            2,
            "the packages the user has are still listed"
        );
        assert_eq!(snapshot.updates.len(), 1);
        assert!(
            snapshot.installed_sizes.is_empty(),
            "a rejected size line leaves this take empty, not invented"
        );
        assert!(
            snapshot.repo_installed_sizes.is_empty(),
            "a repository take that cannot start leaves its list empty"
        );
        assert!(
            snapshot.repo_download_sizes.is_empty(),
            "a repository take that exits non-zero leaves its list empty"
        );
    }

    #[test]
    fn a_size_take_with_an_empty_answer_is_not_a_repository_failure() {
        // An unsynced index prints nothing, exits 0:
        // an empty list still counts.
        let modes: Vec<(&str, String)> = healthy_modes()
            .into_iter()
            .map(|(flag, reply)| {
                if flag.contains("-p ") {
                    (flag, ok_reply(""))
                } else {
                    (flag, reply)
                }
            })
            .collect();
        let snapshot = read_snapshot(&transport_by_mode(modes)).expect("the list survives");
        assert_eq!(snapshot.installed.len(), 2);
        assert!(snapshot.installed_sizes.is_empty());
        assert!(snapshot.repo_installed_sizes.is_empty());
        assert!(snapshot.repo_download_sizes.is_empty());
        assert_eq!(snapshot.installed_size_of("vim"), None);
    }

    #[test]
    fn read_snapshot_sorts_and_deduplicates_the_list_modes() {
        let modes = vec![
            ("-l", ok_reply("ii vim-9.2.1031_1 Editor\n")),
            ("-un", ok_reply("")),
            (
                "-m",
                ok_reply("vim-9.2.1031_1\nark-25.08.0_1\nvim-9.2.1031_1\n"),
            ),
            ("-H", ok_reply("linux-6.18.63_1\nlinux-6.18.63_1\n")),
            ("-O", ok_reply("x-1_1\na-2_1\n")),
            ("-p installed_size", ok_reply("vim-9.2.1031_1: 2125KB\n")),
            ("-R -p filename-size", ok_reply("")),
            ("-R -p installed_size", ok_reply("")),
        ];
        let snapshot = read_snapshot(&transport_by_mode(modes)).unwrap();
        assert_eq!(snapshot.explicit, vec!["ark", "vim"]);
        assert_eq!(snapshot.held, vec!["linux"]);
        assert_eq!(snapshot.orphans, vec!["a", "x"]);
    }

    #[test]
    fn a_start_failure_reports_the_program_and_reason() {
        let modes = vec![("-l", START_FAILURE.to_owned())];
        let error = read_snapshot(&transport_by_mode(modes)).expect_err("xbps is missing");
        assert_eq!(error.key(), "errorXbpsStart");
        assert_eq!(
            error.args(),
            vec!["xbps-query", "No such file or directory"]
        );
    }

    #[test]
    fn a_timeout_and_a_non_zero_exit_report_distinct_keys() {
        let modes = vec![(
            "-l",
            r#"{"exitCode":-1,"stdout":"","stderr":"","timedOut":true}"#.to_owned(),
        )];
        let error = read_snapshot(&transport_by_mode(modes)).expect_err("slow xbps");
        assert_eq!(error.key(), "errorXbpsTimeout");
        assert_eq!(error.args(), vec!["xbps-query", "30"]);

        let modes = vec![(
            "-l",
            r#"{"exitCode":2,"stdout":"","stderr":"broken pkgdb","timedOut":false}"#.to_owned(),
        )];
        let error = read_snapshot(&transport_by_mode(modes)).expect_err("xbps failed");
        assert_eq!(error.key(), "errorXbpsExit");
        assert_eq!(error.args(), vec!["xbps-query", "2", "broken pkgdb"]);
    }

    #[test]
    fn unparsable_output_reports_the_offending_line() {
        let modes = vec![("-l", ok_reply("ii vim-9.2.1031_1 Editor\nbroken line\n"))];
        let error = read_snapshot(&transport_by_mode(modes)).expect_err("bad output");
        assert_eq!(error.key(), "errorXbpsOutput");
        assert_eq!(error.args(), vec!["xbps-query", "2", "broken line"]);
    }

    #[test]
    fn an_empty_installed_listing_is_its_own_error() {
        let modes = vec![("-l", ok_reply(""))];
        let error = read_snapshot(&transport_by_mode(modes)).expect_err("no packages at all");
        assert_eq!(error.key(), "errorXbpsEmpty");
        assert_eq!(error.args(), vec!["xbps-query"]);
    }

    #[test]
    fn an_undecodable_reply_is_an_internal_error() {
        let modes = vec![("-l", "not json".to_owned())];
        let error = read_snapshot(&transport_by_mode(modes)).expect_err("broken shim");
        assert_eq!(error.key(), "errorXbpsReply");
        assert_eq!(
            error.args().len(),
            1,
            "the technical reason is the only arg"
        );
    }

    #[test]
    fn a_failure_in_a_later_command_still_fails_the_whole_snapshot() {
        // `-l` works, `-un` cannot start.
        // The snapshot is all or nothing.
        let modes = vec![
            ("-l", ok_reply("ii vim-9.2.1031_1 Editor\n")),
            ("-un", START_FAILURE.to_owned()),
        ];
        let error = read_snapshot(&transport_by_mode(modes)).expect_err("updates failed");
        assert_eq!(error.key(), "errorXbpsStart");
        assert_eq!(error.args()[0], "xbps-install");
    }

    #[test]
    fn every_key_is_a_translation_key() {
        // QML maps these names to sentences;
        // a rename here shows the raw key.
        let keys = [
            SnapshotError::Start {
                program: String::new(),
                reason: String::new(),
            }
            .key(),
            SnapshotError::Timeout {
                program: String::new(),
            }
            .key(),
            SnapshotError::Exit {
                program: String::new(),
                code: 0,
                stderr: String::new(),
            }
            .key(),
            SnapshotError::Output {
                program: String::new(),
                line: 0,
                text: String::new(),
            }
            .key(),
            SnapshotError::Empty {
                program: String::new(),
            }
            .key(),
            SnapshotError::Reply {
                reason: String::new(),
            }
            .key(),
        ];
        for key in keys {
            assert!(key.starts_with("errorXbps"), "{key} is not an error key");
        }
    }

    #[test]
    fn a_shared_transport_forwards_every_call() {
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = calls.clone();
        let shared: SharedInvoke = std::sync::Arc::new(move |request: &str, _: u32| {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            format!("echo:{request}")
        });
        let worker = shared.clone();
        let handle = std::thread::spawn(move || worker("[1]", 2));
        assert_eq!(handle.join().expect("worker ran"), "echo:[1]");
        assert_eq!(shared("[]", 1), "echo:[]");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn read_search_returns_the_hits_of_the_pattern() {
        let hits = read_search(
            &transport_by_mode(vec![(
                "-Rs",
                ok_reply("[*] vim-9.2.1031_1 Editor\n[-] bash-5.3_2 Bourne Again Shell\n"),
            )]),
            SearchSource::Repository,
            "vim",
        )
        .expect("a search answer lands");
        assert_eq!(hits.len(), 2);
        assert!(hits[0].installed, "the installed tag wins");
        assert_eq!(hits[0].name, "vim");
        assert_eq!(hits[0].version, "9.2.1031_1");
        assert_eq!(hits[1].name, "bash");
        assert!(!hits[1].installed);
    }

    #[test]
    fn read_search_asks_the_installed_database_when_the_source_says_so() {
        let hits = read_search(
            &transport_by_mode(vec![(
                "-s",
                ok_reply("[*] bash-5.3_2 Bourne Again Shell\n"),
            )]),
            SearchSource::Installed,
            "bash",
        )
        .expect("an installed search answer lands");
        assert_eq!(hits.len(), 1);
        assert!(hits[0].installed);
    }

    #[test]
    fn the_fresh_repository_source_asks_for_the_indexes_in_memory() {
        let hits = read_search(
            &transport_by_mode(vec![(
                "-M -Rs",
                ok_reply("[*] kxbps-0.11.0_2 Native KDE Plasma front end\n"),
            )]),
            SearchSource::RepositoryRemote,
            "kxbps",
        )
        .expect("a fresh listing lands");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "kxbps");
    }

    #[test]
    fn read_search_accepts_an_empty_answer() {
        let hits = read_search(
            &transport_by_mode(vec![("-Rs", ok_reply(""))]),
            SearchSource::Repository,
            "vim",
        )
        .expect("no hits");
        assert!(hits.is_empty(), "an unknown pattern has no hits");
    }

    #[test]
    fn read_raw_answers_verbatim_and_names_the_command() {
        let repos = "1 https://repo.voidlinux.org/current (RSA signed)\n\
                     0 https://repo.voidlinux.org/multilib (RSA signed)\n";
        let output = read_raw(
            &transport_by_mode(vec![("-L", ok_reply(repos))]),
            &repos_argv(),
        )
        .expect("a repository list lands");
        assert_eq!(
            output.text, repos,
            "the block shows exactly what xbps printed"
        );
        assert_eq!(output.command, "xbps-query -L");

        let depends = "glibc>=2.41_1\nzlib>=1.3\n";
        let output = read_raw(
            &transport_by_mode(vec![("-x", ok_reply(depends))]),
            &depends_argv("vim"),
        )
        .expect("a dependency list lands");
        assert_eq!(output.text, depends);
        assert_eq!(output.command, "xbps-query -x vim");
    }

    #[test]
    fn a_failed_raw_take_is_a_key_not_text() {
        let modes = vec![(
            "-p",
            r#"{"exitCode":2,"stdout":"","stderr":"missing","timedOut":false}"#.to_owned(),
        )];
        let error = read_raw(&transport_by_mode(modes), &property_argv("state", "vim"))
            .expect_err("no answer");
        assert_eq!(error.key(), "errorXbpsExit");
        assert_eq!(error.args(), ["xbps-query", "2", "missing"]);
    }

    #[test]
    fn a_failed_search_names_the_program_and_the_key() {
        let modes = vec![(
            "-Rs",
            r#"{"exitCode":2,"stdout":"","stderr":"broken index","timedOut":false}"#.to_owned(),
        )];
        let error = read_search(&transport_by_mode(modes), SearchSource::Repository, "vim")
            .expect_err("a broken index fails the search");
        assert_eq!(error.key(), "errorXbpsExit");
        assert_eq!(error.args(), vec!["xbps-query", "2", "broken index"]);
    }

    #[test]
    fn read_package_reads_the_facts_of_one_installed_package() {
        let invoke = transport_by_mode(vec![
            (
                "-p",
                ok_reply(
                    "vim-9.2.1031_1\nVim editor (vi clone)\nhttps://www.vim.org\nVim\n2125KB\nhttps://repo-de.voidlinux.org/current\ninstalled\n1700KB\nVoid Team <team@example.org>\nx86_64\n2026-01-02 03:04 UTC\n",
                ),
            ),
            (
                "-R -p",
                ok_reply(
                    "vim-9.2.1031_1\nVim editor (vi clone)\nhttps://www.vim.org\nVim\n4851KB\n1735KB\nhttps://repo-de.voidlinux.org/current\nVoid Team <team@example.org>\nx86_64\n",
                ),
            ),
            ("-x", ok_reply("glibc>=2.41_1\n")),
            ("-X", ok_reply("base-system-0.114_2\n")),
        ]);
        // Podglądamy wysyłane polecenia.
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        let spy: std::sync::Arc<Invoke> =
            std::sync::Arc::new(move |request: &str, timeout: u32| {
                let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
                log.lock().expect("spy lock").push(argv);
                invoke(request, timeout)
            });
        {
            let facts = read_package(&*spy, "vim", "vim-9.2.1031_1").expect("the facts land");
            assert!(facts.installed);
            assert_eq!(facts.short_desc, "Vim editor (vi clone)");
            assert_eq!(facts.pkgver, "vim-9.2.1031_1");
            assert_eq!(facts.homepage, "https://www.vim.org");
            assert_eq!(facts.license, "Vim");
            assert_eq!(facts.installed_size, "2125KB");
            assert_eq!(facts.repository, "https://repo-de.voidlinux.org/current");
            assert_eq!(facts.state, "installed");
            assert_eq!(facts.filename_size, "1700KB");
            assert_eq!(facts.maintainer, "Void Team <team@example.org>");
            assert_eq!(facts.architecture, "x86_64");
            assert_eq!(facts.install_date, "2026-01-02 03:04 UTC");
            assert_eq!(facts.depends, vec!["glibc>=2.41_1".to_owned()]);
            assert_eq!(facts.required_by, vec!["base-system".to_owned()]);
            assert_eq!(facts.version(), "9.2.1031_1");
        }
        assert_eq!(
            *seen.lock().expect("spy lock"),
            vec![
                vec![
                    "xbps-query",
                    "-p",
                    "pkgver,short_desc,homepage,license,installed_size,repository,state,filename-size,maintainer,architecture,install-date",
                    "vim-9.2.1031_1",
                ],
                vec![
                    "xbps-query",
                    "-R",
                    "-p",
                    "pkgver,short_desc,homepage,license,installed_size,filename-size,repository,maintainer,architecture",
                    "vim-9.2.1031_1",
                ],
                vec!["xbps-query", "-x", "vim"],
                vec!["xbps-query", "-X", "vim"],
            ],
            "the four takes are sent as separate argv elements"
        );
    }

    #[test]
    fn read_package_answers_a_package_that_is_not_installed_from_the_repository_take() {
        // For an uninstalled package xbps exits 2,
        // an answer the repository take completes.
        let invoke = transport_by_mode(vec![
            (
                "-p",
                r#"{"exitCode":2,"stdout":"","stderr":"Package 'zramen-1.0.1_1' not installed.","timedOut":false}"#
                    .to_owned(),
            ),
            (
                "-R -p",
                ok_reply(
                    "zramen-1.0.1_1\nManage zram swap space\nhttps://github.com/atweiden/zramen\nUnlicense\n2307B\n5505B\nhttps://repo-de.voidlinux.org/current\nVoid Team <team@example.org>\nx86_64\n",
                ),
            ),
            (
                "-x",
                r#"{"exitCode":2,"stdout":"","stderr":"Package 'zramen' not found.","timedOut":false}"#
                    .to_owned(),
            ),
            (
                "-X",
                r#"{"exitCode":2,"stdout":"","stderr":"Package 'zramen' not found.","timedOut":false}"#
                    .to_owned(),
            ),
        ]);
        let facts =
            read_package(&invoke, "zramen", "zramen-1.0.1_1").expect("the repository answers");
        assert!(!facts.installed);
        assert_eq!(facts.pkgver, "zramen-1.0.1_1");
        assert_eq!(facts.short_desc, "Manage zram swap space");
        assert_eq!(facts.license, "Unlicense");
        assert_eq!(facts.filename_size, "5505B");
        assert_eq!(facts.state, "not installed");
        assert_eq!(
            facts.installed_size, "2307B",
            "the repository says what the package will take on disk"
        );
        assert!(
            facts.depends.is_empty(),
            "xbps cannot list dependencies of a package that is not installed"
        );
        assert!(facts.required_by.is_empty());
        assert_eq!(
            facts.maintainer, "Void Team <team@example.org>",
            "the repository take carries the maintainer"
        );
        assert_eq!(facts.architecture, "x86_64");
        assert_eq!(
            facts.install_date, "",
            "xbps omits the install date of a package it does not hold"
        );
    }

    #[test]
    fn read_package_keeps_the_installed_record_when_the_repository_is_newer() {
        // The installed record is the user's package;
        // the repository take adds the download size.
        let invoke = transport_by_mode(vec![
            (
                "-p",
                ok_reply(
                    "vim-9.2.1031_1\nVim editor (vi clone)\nhttps://www.vim.org\nVim\n2125KB\nhttps://repo-de.voidlinux.org/current\ninstalled\n1900KB\nVoid Team <team@example.org>\nx86_64\n2026-01-02 03:04 UTC\n",
                ),
            ),
            (
                "-R -p",
                ok_reply(
                    "vim-9.2.2000_1\nVim editor (vi clone)\nhttps://www.vim.org\nVim\n5000KB\n1800KB\nhttps://repo-de.voidlinux.org/current\nVoid Team <team@example.org>\nx86_64\n",
                ),
            ),
            ("-x", ok_reply("glibc>=2.41_1\n")),
            ("-X", ok_reply("")),
        ]);
        let facts = read_package(&invoke, "vim", "vim-9.2.1031_1").expect("both takes answer");
        assert!(facts.installed);
        assert_eq!(
            facts.pkgver, "vim-9.2.1031_1",
            "the installed record wins over a newer repository version"
        );
        assert_eq!(facts.version(), "9.2.1031_1");
        assert_eq!(
            facts.filename_size, "1900KB",
            "the installed record's download size wins, like every other field"
        );
        assert_eq!(
            facts.installed_size, "2125KB",
            "the installed record's size wins over the repository's"
        );
    }

    #[test]
    fn the_download_size_survives_a_missing_repository_record() {
        // The installed record knows its download size;
        // an index that lacks it; show both.
        let invoke = transport_by_mode(vec![
            (
                "-p",
                ok_reply(
                    "asusctl-1_1\nDaemon\nhttps://example.org\nMPL-2.0\n44MB\n/srv/xbps/binpkgs\ninstalled\n14MB\nVoid Team <team@example.org>\nx86_64\n2026-01-02 03:04 UTC\n",
                ),
            ),
            (
                "-R -p",
                r#"{"exitCode":2,"stdout":"","stderr":"Package 'asusctl-1_1' not found","timedOut":false}"#
                    .to_owned(),
            ),
            ("-x", ok_reply("glibc>=2.41_1\n")),
            ("-X", ok_reply("")),
        ]);
        let facts =
            read_package(&invoke, "asusctl", "asusctl-1_1").expect("the installed record answers");
        assert!(facts.installed);
        assert_eq!(
            facts.filename_size, "14MB",
            "the download size comes from the installed record"
        );
        assert_eq!(facts.installed_size, "44MB");
    }

    #[test]
    fn read_package_of_a_missing_package_asks_for_no_dependency_lists() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        let invoke = transport_by_mode(vec![
            (
                "-p",
                r#"{"exitCode":2,"stdout":"","stderr":"Package 'nope-1_1' not installed.","timedOut":false}"#
                    .to_owned(),
            ),
            (
                "-R -p",
                ok_reply(
                    "nope-1_1\nNot here\nhttps://example.org\nMIT\n4321B\n1234B\nhttps://repo-de.voidlinux.org/current\nVoid Team <team@example.org>\nx86_64\n",
                ),
            ),
            // `-x`/`-X` are absent: a call panics.
        ]);
        let spy: std::sync::Arc<Invoke> =
            std::sync::Arc::new(move |request: &str, timeout: u32| {
                let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
                log.lock().expect("spy lock").push(argv);
                invoke(request, timeout)
            });
        let facts = read_package(&*spy, "nope", "nope-1_1").expect("the repository answers");
        assert!(!facts.installed);
        assert_eq!(facts.state, "not installed");
        assert_eq!(facts.installed_size, "4321B");
        assert!(facts.depends.is_empty());
        assert!(facts.required_by.is_empty());
        assert_eq!(
            seen.lock().expect("spy lock").len(),
            2,
            "only the two property takes ran; no -x/-X for a package that is not installed"
        );
    }

    #[test]
    fn read_package_fails_when_neither_take_knows_the_package() {
        let not_found = r#"{"exitCode":2,"stdout":"","stderr":"Package 'nope-1_1' not found.","timedOut":false}"#;
        let invoke = transport_by_mode(vec![
            ("-p", not_found.to_owned()),
            ("-R -p", not_found.to_owned()),
            ("-x", not_found.to_owned()),
            ("-X", not_found.to_owned()),
        ]);
        let error = read_package(&invoke, "nope", "nope-1_1").expect_err("nobody knows it");
        assert_eq!(error.key(), "errorXbpsExit");
        assert_eq!(
            error.args(),
            vec!["xbps-query", "2", "Package 'nope-1_1' not found."]
        );
    }

    #[test]
    fn read_package_fails_loudly_on_a_short_property_answer() {
        let invoke = transport_by_mode(vec![
            ("-p", ok_reply("vim-9.2.1031_1\nVim editor (vi clone)\n")),
            ("-R -p", ok_reply("")),
            ("-x", ok_reply("")),
            ("-X", ok_reply("")),
        ]);
        let error = read_package(&invoke, "vim", "vim-9.2.1031_1").expect_err("short answer");
        assert_eq!(error.key(), "errorXbpsOutput");
    }
}
