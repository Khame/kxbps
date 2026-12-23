// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Package facts: property takes and dependency lists.

use kxbps_core::{XbpsError, parse_depends, parse_pkgver_list, parse_properties, split_pkgver};

use crate::xbps_runner::{
    READ_TIMEOUT_MS, XPBS_QUERY, depends_argv, property_argv, property_repo_argv, required_by_argv,
    run,
};

use super::read::run_parsed;
use super::{Invoke, SnapshotError};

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
