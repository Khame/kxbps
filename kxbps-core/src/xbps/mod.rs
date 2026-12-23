// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! xbps wypisuje tabele, nie JSON.
//! Parsers for xbps command output.
//! Strict: xbps tables have no versioned interface.

use serde::{Deserialize, Serialize};

/// xbps output line that could not parse.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum XbpsError {
    /// Line did not match the format.
    #[error("xbps output line {line} is not understood ({reason}): {text:?}")]
    MalformedLine {
        /// One-based line number in the command's output.
        line: usize,
        /// The line as printed, untrimmed.
        text: String,
        /// What the parser expected, log-sized.
        reason: &'static str,
    },
    /// Expected a line, got nothing.
    #[error("xbps printed no output where at least one line was expected")]
    Empty,
}

/// State column of `xbps-query -l`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InstallState {
    /// `ii`: installed and configured.
    #[serde(rename = "ii")]
    Installed,
    /// `uu`: unpacked but not configured.
    #[serde(rename = "uu")]
    Unpacked,
    /// `hr`: half-removed.
    #[serde(rename = "hr")]
    HalfRemoved,
    /// `??`: state unknown.
    #[serde(rename = "??")]
    Unknown,
}

impl InstallState {
    /// The state as xbps prints it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Installed => "ii",
            Self::Unpacked => "uu",
            Self::HalfRemoved => "hr",
            Self::Unknown => "??",
        }
    }

    /// Counts ii and uu only.
    pub const fn is_installed(self) -> bool {
        matches!(self, Self::Installed | Self::Unpacked)
    }

    /// Parse the state; `None` if unknown.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ii" => Some(Self::Installed),
            "uu" => Some(Self::Unpacked),
            "hr" => Some(Self::HalfRemoved),
            "??" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// One installed package (`xbps-query -l`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPackage {
    /// Package name without the version (`lib32-glibc`).
    pub name: String,
    /// Version and revision (`2.41_1`).
    pub version: String,
    /// The raw `name-version_revision` field (`lib32-glibc-2.41_1`).
    pub pkgver: String,
    pub state: InstallState,
    /// Short description; empty if none.
    pub description: String,
}

/// Action column of `-un` and `-n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum XbpsAction {
    Install,
    Update,
    Remove,
    Configure,
    Reinstall,
}

impl XbpsAction {
    /// The action as xbps prints it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::Remove => "remove",
            Self::Configure => "configure",
            Self::Reinstall => "reinstall",
        }
    }

    /// Parse the action; `None` if unknown.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "install" => Some(Self::Install),
            "update" => Some(Self::Update),
            "remove" => Some(Self::Remove),
            "configure" => Some(Self::Configure),
            "reinstall" => Some(Self::Reinstall),
            _ => None,
        }
    }
}

/// One `-un` line; `-n` prints the same.
/// Updates and Plan share this type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateEntry {
    /// Package name without the version.
    pub name: String,
    /// Version and revision the action applies.
    pub version: String,
    /// The raw `name-version_revision` field.
    pub pkgver: String,
    pub action: XbpsAction,
    /// Target architecture (`x86_64`, `noarch`, …).
    pub arch: String,
    /// Repository URL the package coomes from.
    pub repository: String,
    /// Installed size in bytes.
    pub installed_size: u64,
    /// Download size in bytes.
    pub download_size: u64,
}

/// One hit of `xbps-query -Rs <pattern>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    /// `[*]` means installed; `[-]` means not.
    pub installed: bool,
    /// Package name without the version.
    pub name: String,
    /// Version and revision in the repository index.
    pub version: String,
    /// The raw `name-version_revision` field.
    pub pkgver: String,
    pub description: String,
}

/// One reposiitory of `xbps-query -L`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoEntry {
    /// Index package count; `-1` if unavailable.
    pub count: i64,
    pub url: String,
    /// Index is signed (`(RSA signed)` present).
    pub signed: bool,
}

impl RepoEntry {
    /// Whether xbps could read the repository index.
    pub const fn available(&self) -> bool {
        self.count >= 0
    }
}

/// Split `name-version_revision` at the last `-`.
/// Version must end in numeric `_revision`.
///
/// # Examples
///
/// ```
/// use kxbps_core::xbps::split_pkgver;
///
/// assert_eq!(split_pkgver("lib32-glibc-2.41_1"), Some(("lib32-glibc", "2.41_1")));
/// assert_eq!(split_pkgver("python3-3.13.1_1"), Some(("python3", "3.13.1_1")));
/// assert_eq!(
///     split_pkgver("linux6.18-headers-6.18.63_1"),
///     Some(("linux6.18-headers", "6.18.63_1"))
/// );
/// assert_eq!(split_pkgver("mksh-R59c_2"), Some(("mksh", "R59c_2")));
/// assert_eq!(split_pkgver("foo-1.0"), None);
/// ```
pub fn split_pkgver(pkgver: &str) -> Option<(&str, &str)> {
    let (name, version) = pkgver.rsplit_once('-')?;
    if name.is_empty() || version.is_empty() {
        return None;
    }
    let (_, revision) = version.rsplit_once('_')?;
    if revision.is_empty() || !revision.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((name, version))
}

/// Join name and version into `pkgver`.
/// Inverse of [`split_pkgver`]; one separator.
///
/// ```
/// use kxbps_core::xbps::pkgver;
/// assert_eq!(pkgver("lib32-glibc", "2.41_1"), "lib32-glibc-2.41_1");
/// ```
pub fn pkgver(name: &str, version: &str) -> String {
    format!("{name}-{version}")
}

/// Parse `xbps-query -l`, one package per line.
pub fn parse_installed(input: &str) -> Result<Vec<InstalledPackage>, XbpsError> {
    let mut packages = Vec::new();
    for (line_no, line) in body_lines(input) {
        let (state_text, rest) = line
            .split_once(char::is_whitespace)
            .ok_or_else(|| malformed(line_no, line, "expected a state and a package name"))?;
        let state = InstallState::parse(state_text)
            .ok_or_else(|| malformed(line_no, line, "unknown package state"))?;
        let (pkgver, description) = split_first_field(rest)
            .ok_or_else(|| malformed(line_no, line, "missing package name"))?;
        let (name, version) = split_pkgver(pkgver)
            .ok_or_else(|| malformed(line_no, line, "cannot split package name and version"))?;
        packages.push(InstalledPackage {
            name: name.to_owned(),
            version: version.to_owned(),
            pkgver: pkgver.to_owned(),
            state,
            description: description.to_owned(),
        });
    }
    if packages.is_empty() {
        return Err(XbpsError::Empty);
    }
    Ok(packages)
}

/// Parse `-un` and `-n`: six fields.
/// Empty output means up to date.
pub fn parse_updates(input: &str) -> Result<Vec<UpdateEntry>, XbpsError> {
    let mut entries = Vec::new();
    for (line_no, line) in body_lines(input) {
        // xbps-remove prints notices here too.
        if crate::plan::not_installed_name(line).is_some() {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() != 6 {
            return Err(malformed(
                line_no,
                line,
                "expected six fields: pkgver, action, arch, repository, sizes",
            ));
        }
        let (name, version) = split_pkgver(fields[0])
            .ok_or_else(|| malformed(line_no, line, "cannot split package name and version"))?;
        let action = XbpsAction::parse(fields[1])
            .ok_or_else(|| malformed(line_no, line, "unknown action"))?;
        let installed_size = parse_size(line_no, line, fields[4])?;
        let download_size = parse_size(line_no, line, fields[5])?;
        entries.push(UpdateEntry {
            name: name.to_owned(),
            version: version.to_owned(),
            pkgver: fields[0].to_owned(),
            action,
            arch: fields[2].to_owned(),
            repository: fields[3].to_owned(),
            installed_size,
            download_size,
        });
    }
    Ok(entries)
}

/// Parse `-Rs`: flag, pkgver, description.
/// No `[ii]` here; empty is valid.
pub fn parse_search(input: &str) -> Result<Vec<SearchHit>, XbpsError> {
    let mut hits = Vec::new();
    for (line_no, line) in body_lines(input) {
        let (tag, rest) = line
            .split_once(char::is_whitespace)
            .ok_or_else(|| malformed(line_no, line, "expected a state tag and a package name"))?;
        let installed = match tag {
            "[*]" => true,
            "[-]" => false,
            _ => {
                return Err(malformed(line_no, line, "expected [*] or [-] as state tag"));
            }
        };
        let (pkgver, description) = split_first_field(rest)
            .ok_or_else(|| malformed(line_no, line, "missing package name"))?;
        let (name, version) = split_pkgver(pkgver)
            .ok_or_else(|| malformed(line_no, line, "cannot split package name and version"))?;
        hits.push(SearchHit {
            installed,
            name: name.to_owned(),
            version: version.to_owned(),
            pkgver: pkgver.to_owned(),
            description: description.to_owned(),
        });
    }
    Ok(hits)
}

/// Parse `-L`: count, URL, note.
/// `-1` means unreadable; unknown note fails.
pub fn parse_repos(input: &str) -> Result<Vec<RepoEntry>, XbpsError> {
    let mut repos = Vec::new();
    for (line_no, line) in body_lines(input) {
        let trimmed = line.trim_start();
        let (count_text, rest) = trimmed
            .split_once(char::is_whitespace)
            .ok_or_else(|| malformed(line_no, line, "expected a count and a URL"))?;
        let count = count_text
            .parse::<i64>()
            .map_err(|_| malformed(line_no, line, "repository count is not a number"))?;
        let (url, note) = split_first_field(rest)
            .ok_or_else(|| malformed(line_no, line, "missing repository URL"))?;
        // `(Staged)` is skipped, nothing for the caller.
        let note = match note.strip_prefix("(Staged)") {
            Some(rest) => rest.trim_start(),
            None => note,
        };
        let signed = match note {
            "" | "(RSA maybe-signed)" | "(RSA unsigned)" => false,
            "(RSA signed)" => true,
            _ => return Err(malformed(line_no, line, "unknown repository note")),
        };
        repos.push(RepoEntry {
            count,
            url: url.to_owned(),
            signed,
        });
    }
    if repos.is_empty() {
        return Err(XbpsError::Empty);
    }
    Ok(repos)
}

/// Parse `-m`, `-H`, `-O` into names.
/// Empty output is valid.
pub fn parse_pkgver_list(input: &str) -> Result<Vec<String>, XbpsError> {
    let mut names = Vec::new();
    for (line_no, line) in body_lines(input) {
        let (pkgver, rest) = split_first_field(line)
            .ok_or_else(|| malformed(line_no, line, "expected one package name per line"))?;
        if !rest.is_empty() {
            return Err(malformed(
                line_no,
                line,
                "expected one package name per line",
            ));
        }
        let (name, _) = split_pkgver(pkgver)
            .ok_or_else(|| malformed(line_no, line, "cannot split package name and version"))?;
        names.push(name.to_owned());
    }
    Ok(names)
}

/// Parse `-p`: one raw value, trimmed.
/// Empty output is an error.
pub fn parse_property(input: &str) -> Result<String, XbpsError> {
    let value = input.trim();
    if value.is_empty() {
        return Err(XbpsError::Empty);
    }
    Ok(value.to_owned())
}

/// Parse multi-prop `-p`: one value per line.
/// Wrong count is a format change.
pub fn parse_properties(
    input: &str,
    properties: &[&str],
) -> Result<std::collections::HashMap<String, String>, XbpsError> {
    let values: Vec<String> = body_lines(input)
        .map(|(line_no, line)| {
            if line.trim().is_empty() {
                return Err(XbpsError::MalformedLine {
                    line: line_no,
                    text: line.to_owned(),
                    reason: "expected one value per requested property",
                });
            }
            Ok(line.trim().to_owned())
        })
        .collect::<Result<Vec<_>, XbpsError>>()?;
    if values.is_empty() {
        return Err(XbpsError::Empty);
    }
    if values.len() != properties.len() {
        let last = values.last().expect("non-empty");
        return Err(XbpsError::MalformedLine {
            line: values.len(),
            text: last.clone(),
            reason: "expected one value per requested property",
        });
    }
    Ok(properties
        .iter()
        .zip(values.iter())
        .map(|(property, value)| ((*property).to_owned(), value.clone()))
        .collect())
}

/// Prse `-x`, one dependenccy per line.
/// Empty output is valid.
pub fn parse_depends(input: &str) -> Result<Vec<String>, XbpsError> {
    let mut depends = Vec::new();
    for (line_no, line) in body_lines(input) {
        let dependency = line.trim();
        if dependency.is_empty() {
            return Err(malformed(line_no, line, "expected one dependency per line"));
        }
        depends.push(dependency.to_owned());
    }
    Ok(depends)
}

/// One-based line pairs, trailing blanks dropped.
fn body_lines(input: &str) -> impl Iterator<Item = (usize, &str)> {
    input
        .trim_end()
        .lines()
        .enumerate()
        .map(|(index, line)| (index + 1, line))
}

/// Split first field, trim it.
/// The rest keeps internal spacing.
fn split_first_field(rest: &str) -> Option<(&str, &str)> {
    let rest = rest.trim_start();
    if rest.is_empty() {
        return None;
    }
    match rest.find(char::is_whitespace) {
        Some(index) => Some((&rest[..index], rest[index..].trim())),
        None => Some((rest, "")),
    }
}

fn malformed(line: usize, text: &str, reason: &'static str) -> XbpsError {
    XbpsError::MalformedLine {
        line,
        text: text.to_owned(),
        reason,
    }
}

/// One bulk size line.
/// xbps prints humanised; bytes are rebuilt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeEntry {
    /// Package name without the version.
    pub name: String,
    /// Verson and revision the size belongs to.
    pub version: String,
    /// Bytes, rebuilt from the humanised field.
    pub bytes: u64,
    /// Repo URL for a `-R` line.
    pub repository: Option<String>,
}

/// Paarse bulk sizes: `pkgver: size` per line.
/// An empty answer is vaid.
pub fn parse_size_list(input: &str) -> Result<Vec<SizeEntry>, XbpsError> {
    let mut entries = Vec::new();
    for (line_no, line) in body_lines(input) {
        let (pkgver, rest) = line
            .split_once(": ")
            .ok_or_else(|| malformed(line_no, line, "expected `<pkgver>: <size>`"))?;
        let (name, version) = split_pkgver(pkgver.trim())
            .ok_or_else(|| malformed(line_no, line, "cannot split package name and version"))?;
        let (size_text, repository) = match rest.split_once(" (") {
            Some((size, repo)) => (size.trim(), Some(repo.trim_end_matches(')').to_owned())),
            None => (rest.trim(), None),
        };
        let bytes = parse_human_size(size_text)
            .ok_or_else(|| malformed(line_no, line, "size is not a byte count"))?;
        entries.push(SizeEntry {
            name: name.to_owned(),
            version: version.to_owned(),
            bytes,
            repository,
        });
    }
    Ok(entries)
}

/// Humanised size to bytes; rounded.
pub fn parse_human_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    if number.is_empty() {
        return None;
    }
    let value: f64 = number.parse().ok()?;
    let multiplier: u64 = match unit.trim() {
        "B" => 1,
        "KB" => 1024,
        "MB" => 1024 * 1024,
        "GB" => 1024 * 1024 * 1024,
        _ => return None,
    };
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let bytes = value * multiplier as f64;
    if bytes >= u64::MAX as f64 {
        return None;
    }
    Some(bytes as u64)
}

fn parse_size(line: usize, text: &str, field: &str) -> Result<u64, XbpsError> {
    field
        .parse::<u64>()
        .map_err(|_| malformed(line, text, "size is not a byte count"))
}

#[cfg(test)]
mod tests;
