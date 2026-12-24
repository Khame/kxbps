// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Probe verdicts, batch targets, and helper checks.

use std::collections::HashSet;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Instant;

use cxx_qt_lib::QString;
use kxbps_core::mirror_apply::{key_from_repodata, key_known};
use kxbps_core::mirror_config::check_base_url;
use kxbps_core::repository_edit::KeyImport;
use kxbps_core::{
    FetchOutcome, FetchSignals, MirrorInfo, PROBE_TIMEOUT_MS, REPO_MAX_BYTES,
    REPO_PROBE_TIMEOUT_MS, RepoProbe, check_probe_url, measure, probe_dir, probe_target,
    validate_repodata, verdict,
};

use super::{ProbeOutcome, qobject};

/// Verdicts: only answered mirrors apply.
#[derive(Default)]
pub struct ProbeVerdicts {
    answered: HashSet<String>,
}

impl ProbeVerdicts {
    pub(super) fn record(&mut self, url: &str, answered: bool) {
        if answered {
            self.answered.insert(url.to_owned());
        } else {
            self.answered.remove(url);
        }
    }

    pub(super) fn allows(&self, url: &str) -> bool {
        self.answered.contains(url)
    }
}

/// Row index for URL.
#[cfg(test)]
pub(super) fn row_of(mirrors: &[MirrorInfo], url: &str) -> Option<i32> {
    mirrors
        .iter()
        .position(|mirror| mirror.url == url)
        .and_then(|row| i32::try_from(row).ok())
}

/// Whether URL may be selected.
pub fn is_selectable_mirror(mirrors: &[MirrorInfo], url: &str) -> bool {
    // Helper refuses plain HTTP.
    check_probe_url(url).is_ok()
        && (mirrors.iter().any(|mirror| mirror.url == url) || check_base_url(url).is_ok())
}

/// Expected batch result count.
pub(super) fn batch_total(targets: &[(i32, String)]) -> i32 {
    i32::try_from(targets.len()).unwrap_or(i32::MAX)
}

/// Whether batch is complete.
pub(super) fn batch_complete(finished: i32, total: i32) -> bool {
    finished >= total
}

/// Visible rows with URLs; index is identity.
pub(super) fn row_targets(mirrors: &[MirrorInfo], visible: &[usize]) -> Vec<(i32, String)> {
    visible
        .iter()
        .filter_map(|row| Some((i32::try_from(*row).ok()?, mirrors.get(*row)?.url.clone())))
        .collect()
}

/// Probe: rule, transport, measurement.
pub(super) fn probe_url(handle: usize, url: &str) -> Option<ProbeOutcome> {
    if let Err(error) = check_probe_url(url) {
        // Never requested: the row says why instead.
        return Some(ProbeOutcome::refused(error));
    }
    let start = Instant::now();
    let code = qobject::probe_head(
        handle,
        &QString::from(url),
        u32::try_from(PROBE_TIMEOUT_MS).unwrap_or(u32::MAX),
    );
    ProbeOutcome::classify(code, measure(start))
}

/// `xbps-uhelper arch`.
fn repo_arch() -> String {
    let arch = std::process::Command::new("xbps-uhelper")
        .arg("arch")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|stdout| parse_arch(&stdout));
    arch.unwrap_or_else(|| std::env::consts::ARCH.to_owned())
}

fn parse_arch(stdout: &str) -> Option<String> {
    let arch = stdout.strip_suffix('\n').unwrap_or(stdout);
    if arch.is_empty()
        || !arch
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return None;
    }
    Some(arch.to_owned())
}

/// One repo probe, with an unknown signing key.
pub(super) fn repo_probe(url: &str, handle: usize) -> Option<(RepoProbe, Option<KeyImport>)> {
    let arch = repo_arch();
    let dir = match probe_dir() {
        Ok(dir) => dir,
        Err(_) => return Some((RepoProbe::Internal, None)),
    };
    let sink = dir.join(format!("{arch}-repodata"));
    let mut status = 0;
    let mut flags = 0;
    let code = qobject::probe_repodata(
        handle,
        &QString::from(probe_target(url, &arch)),
        u32::try_from(REPO_PROBE_TIMEOUT_MS).unwrap_or(u32::MAX),
        &QString::from(sink.to_string_lossy().as_ref()),
        REPO_MAX_BYTES,
        &mut status,
        &mut flags,
    );
    let outcome = match code {
        0 => FetchSignals::from_flags(status, flags).outcome(),
        1 => FetchOutcome::NoResponse,
        _ => FetchOutcome::Io,
    };
    let result = if outcome == FetchOutcome::Downloaded {
        verdict(outcome, validate_repodata(&dir, &arch))
    } else {
        verdict(outcome, false)
    };
    let key = if result == RepoProbe::Ok {
        key_from_repodata(&dir, url, &arch).filter(|key| !key_known(&key.fingerprint))
    } else {
        None
    };
    let _ = std::fs::remove_dir_all(&dir);
    (result != RepoProbe::Shutdown).then_some((result, key))
}

/// Installed helper and polkit action.
pub use kxbps_core::transaction::MIRROR_APPLY_PATH as HELPER_PATH;

/// Repository helper for Repositories page.
pub use kxbps_core::transaction::REPO_APPLY_PATH as REPO_HELPER_PATH;
pub const POLICY_PATH: &str = "/usr/share/polkit-1/actions/io.github.khame.kxbps.policy";

/// Missing pieces for Apply to system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperState {
    /// Helper and policy installed.
    Ready,
    /// No helper at [`HELPER_PATH`].
    MissingHelper,
    /// The helper exists but cannot be executed.
    NotExecutable,
    /// Helper present, polkit action missing.
    MissingPolicy,
}

impl HelperState {
    /// True when apply can run.
    pub fn ready(self) -> bool {
        self == Self::Ready
    }

    /// Reason key; emppty when ready.
    pub fn key(self) -> &'static str {
        match self {
            Self::Ready => "",
            Self::MissingHelper => "errorMirrorHelperMissing",
            Self::NotExecutable => "errorMirrorHelperNotExecutable",
            Self::MissingPolicy => "errorMirrorPolicyMissing",
        }
    }
}

/// Checks helper and policy files.
pub fn helper_state(helper: &Path, policy: &Path) -> HelperState {
    let metadata = match std::fs::metadata(helper) {
        Ok(metadata) => metadata,
        Err(_) => return HelperState::MissingHelper,
    };
    if !metadata.is_file() {
        return HelperState::MissingHelper;
    }
    if metadata.permissions().mode() & 0o111 == 0 {
        return HelperState::NotExecutable;
    }
    if !policy.is_file() {
        return HelperState::MissingPolicy;
    }
    HelperState::Ready
}

#[cfg(test)]
mod tests {
    use super::parse_arch;

    #[test]
    fn repo_arch_accepts_safe_names() {
        for arch in ["x86_64", "x86_64-musl", "aarch64", "armv7l-musl"] {
            assert_eq!(parse_arch(arch).as_deref(), Some(arch));
            assert_eq!(parse_arch(&format!("{arch}\n")).as_deref(), Some(arch));
        }
    }

    #[test]
    fn repo_arch_rejects_unsafe_names() {
        for raw in [
            "",
            "\n",
            "x86_64\n\n",
            "../evil",
            "../evil\n",
            "x86/../tmp",
            "a b",
            "a\tb",
            "a\nb",
            "a\x1bb",
            "a\x7fb",
        ] {
            assert_eq!(parse_arch(raw), None, "{raw:?}");
        }
    }
}
