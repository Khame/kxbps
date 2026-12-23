// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! One consistent take of system state.

use kxbps_core::{
    InstalledPackage, SizeEntry, UpdateEntry, XbpsError, parse_depends, parse_pkgver_list,
    parse_properties, split_pkgver,
};

use crate::xbps_runner::{
    READ_TIMEOUT_MS, XPBS_QUERY, depends_argv, property_argv, property_repo_argv, required_by_argv,
    run,
};

#[path = "xbps_snapshot/read.rs"]
mod read;
use read::run_parsed;
pub use read::{
    RawOutput, RemoteUpdates, SearchSource, command_lines, read_raw, read_remote_updates,
    read_remote_updates_logged, read_search, read_snapshot,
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
use crate::xbps_runner::REMOTE_TIMEOUT_MS;

#[cfg(test)]
#[path = "xbps_snapshot/tests.rs"]
mod tests;
