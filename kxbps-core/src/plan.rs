// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Zamienia wynik `-n` na kroki planu.
//! Table rows plus refusal lines.

use crate::types::{Blocked, PlanAction, PlanItem, PlanReason};
use crate::xbps::{UpdateEntry, XbpsAction, XbpsError, parse_updates, split_pkgver};

use crate::request::DryRun;

/// xbps exit code: refused for dependecies.
pub const EXIT_UNRESOLVED: i32 = 19;

/// `xbps-remove -n` code: package not installed.
pub const EXIT_NOT_INSTALLED: i32 = 2;

/// xbps exit code: the `xbps` package must be updated first.
pub const EXIT_BUSY: i32 = 16;

/// stderr carries xbps' "update xbps first" refusal.
pub fn xbps_outdated(stderr: &str) -> bool {
    stderr.lines().any(|line| {
        line.contains("The 'xbps' package must be updated, please run `xbps-install -u xbps`")
    })
}

/// One package xbps refused to break.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breaker {
    /// Package to remove, without pkgver.
    pub name: String,
    /// Installed packages that need `name`.
    pub needed_by: Vec<String>,
}

/// Dry run outcome that did not fail.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DryRunOutcome {
    /// Steps in xbps' apply order.
    pub items: Vec<PlanItem>,
    /// Refused removals; empy on install.
    pub blockers: Vec<Breaker>,
}

impl DryRunOutcome {
    /// Blockers as shared [`Blocked`] entries.
    /// Grouped, deduplicated across lines.
    pub fn blocked(&self) -> Vec<Blocked> {
        let mut out: Vec<Blocked> = Vec::new();
        for breaker in &self.blockers {
            let entry = match out.iter_mut().find(|entry| entry.name == breaker.name) {
                Some(entry) => entry,
                None => {
                    out.push(Blocked {
                        name: breaker.name.clone(),
                        needed_by: Vec::new(),
                    });
                    out.last_mut().expect("just pushed")
                }
            };
            for name in &breaker.needed_by {
                if !entry.needed_by.contains(name) {
                    entry.needed_by.push(name.clone());
                }
            }
        }
        out
    }
}

/// Tu xbps miesza dwie rzeczy.
/// Dry run to steps and blcokers.
pub fn read_dry_run(
    run: DryRun,
    installed: &crate::types::InstalledMap,
    requested: &[String],
    stdout: &str,
    stderr: &str,
) -> Result<DryRunOutcome, XbpsError> {
    let entries = parse_updates(stdout)?;
    let blockers = if run.removes() {
        parse_breakers(stderr)
    } else {
        Vec::new()
    };
    Ok(DryRunOutcome {
        items: items_from(run, installed, requested, &entries),
        blockers,
    })
}

/// Install/update steps in xbps' order.
pub fn items_from(
    run: DryRun,
    installed: &crate::types::InstalledMap,
    requested: &[String],
    entries: &[UpdateEntry],
) -> Vec<PlanItem> {
    let mut items = Vec::with_capacity(entries.len());
    for entry in entries {
        let (action, reason) = match (run, entry.action) {
            (DryRun::Remove, _) => (
                PlanAction::Remove,
                removal_reason(installed, requested, entry),
            ),
            (_, XbpsAction::Remove) => (PlanAction::Remove, PlanReason::Dependency),
            (_, XbpsAction::Update) => (PlanAction::Update, install_reason(requested, entry)),
            (_, XbpsAction::Reinstall) => (PlanAction::Reinstall, install_reason(requested, entry)),
            (_, XbpsAction::Install | XbpsAction::Configure) => {
                (PlanAction::Install, install_reason(requested, entry))
            }
        };
        items.push(PlanItem {
            name: entry.name.clone(),
            action,
            // `-n` names the new version only.
            // Removal echoes the installed version.
            from: match action {
                PlanAction::Remove => entry.version.clone().into(),
                PlanAction::Update => installed
                    .get(&entry.name)
                    .map(|inst| inst.version.clone())
                    .filter(|version| *version != entry.version),
                PlanAction::Install | PlanAction::Reinstall => None,
            },
            to: match action {
                PlanAction::Remove => None,
                _ => Some(entry.version.clone()),
            },
            reason,
            download: entry.download_size,
            size: entry.installed_size,
        });
    }
    items
}

fn install_reason(requested: &[String], entry: &UpdateEntry) -> PlanReason {
    if requested.iter().any(|name| name == &entry.name) {
        PlanReason::Requested
    } else {
        PlanReason::Dependency
    }
}

/// Removal: named, needed, or orphan.
fn removal_reason(
    installed: &crate::types::InstalledMap,
    requested: &[String],
    entry: &UpdateEntry,
) -> PlanReason {
    if requested.iter().any(|name| name == &entry.name) {
        return PlanReason::Requested;
    }
    match installed.get(&entry.name) {
        Some(inst) if inst.explicit => PlanReason::Reverse,
        _ => PlanReason::Orphan,
    }
}

/// The refusal lines of `xbps-remove -n`.
pub fn parse_breakers(stderr: &str) -> Vec<Breaker> {
    const MARKER: &str = " in transaction breaks installed pkg ";
    let mut out: Vec<Breaker> = Vec::new();
    for line in stderr.lines() {
        let Some((pkgver, rest)) = line.split_once(MARKER) else {
            continue;
        };
        let Some((name, _)) = split_pkgver(pkgver.trim()) else {
            continue;
        };
        let needed = rest
            .trim_start_matches(['`', '\'', '"'])
            .split(['`', '\'', '"'])
            .next()
            .unwrap_or("")
            .trim();
        // `needed_by` is a bare name here.
        // xbps prints the full pkgver.
        let needed = match split_pkgver(needed) {
            Some((name, _)) => name,
            None => needed,
        };
        if needed.is_empty() {
            continue;
        }
        match out.iter_mut().find(|breaker| breaker.name == name) {
            Some(breaker) => {
                if !breaker.needed_by.iter().any(|other| other == needed) {
                    breaker.needed_by.push(needed.to_owned());
                }
            }
            None => out.push(Breaker {
                name: name.to_owned(),
                needed_by: vec![needed.to_owned()],
            }),
        }
    }
    out
}

/// xbps reported a lock held elsewhere.
pub fn lock_waited_on(stderr: &str) -> bool {
    stderr.lines().any(|line| {
        let line = line.trim();
        if line.contains("package database locked, waiting") {
            return true;
        }
        // URL sits between two fixed halves.
        // Both halves are required.
        line.contains("repository locked: ") && line.contains(": waiting")
    })
}

/// Exact notice and package name.
pub(crate) fn not_installed_name(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix("Package `")?;
    let (name, tail) = rest.split_once("' is not currently installed.")?;
    if name.is_empty() || !tail.is_empty() {
        return None;
    }
    Some(name)
}

/// Whether text carries the notcie.
pub fn is_not_installed(text: &str) -> bool {
    text.lines().any(|line| not_installed_name(line).is_some())
}

/// stderr says the package is installed.
pub fn is_already_installed(stderr: &str) -> bool {
    stderr
        .lines()
        .any(|line| line.contains("already installed"))
}

/// Every line is the installed notice.
pub fn is_only_already_installed(stderr: &str) -> bool {
    let mut noticed = false;
    for line in stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if !is_already_installed(line) {
            return false;
        }
        noticed = true;
    }
    noticed
}

/// Installed names, in output order.
pub fn already_installed_names(stderr: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in stderr.lines() {
        let line = line.trim();
        let Some(rest) = line
            .strip_prefix("ERROR: Package `")
            .or_else(|| line.strip_prefix("Package `"))
        else {
            continue;
        };
        let Some((name, _)) = rest.split_once("' already installed") else {
            continue;
        };
        let name = name.trim();
        if !name.is_empty() && !names.iter().any(|seen| seen == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// stderr says the package is unknown.
/// That is a real failure.
pub fn missing_package(stderr: &str) -> Option<String> {
    for line in stderr.lines() {
        // Other lines say nothing about missing packages.
        // Warnings come before the answer.
        let Some(rest) = line
            .strip_prefix("ERROR: Package ")
            .or_else(|| line.strip_prefix("Package "))
        else {
            continue;
        };
        // Installed notice also starts with `ERROR:`.
        // Only "not found" means unknown.
        let name = rest
            .split(" not found")
            .next()
            .filter(|_| rest.contains(" not found"))
            .unwrap_or("")
            .trim()
            .trim_matches(['`', '\'', '"']);
        if !name.is_empty() {
            return Some(name.to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::inst;

    fn installed(entries: &[(&str, &str, bool)]) -> crate::types::InstalledMap {
        entries
            .iter()
            .map(|(name, version, explicit)| ((*name).to_owned(), inst(version, *explicit)))
            .collect()
    }

    /// Captured on Void with xbps 0.60.7.
    const INSTALL_HELLO: &str =
        "hello-2.12.3_1 install x86_64 https://repo-de.voidlinux.org/current 220488 73301\n";

    #[test]
    fn an_install_dry_run_becomes_install_steps() {
        let outcome = read_dry_run(
            DryRun::Install,
            &installed(&[]),
            &["hello".to_owned()],
            INSTALL_HELLO,
            "",
        )
        .expect("the table parses");
        assert_eq!(outcome.blockers, Vec::new());
        assert_eq!(
            outcome.items,
            vec![PlanItem {
                name: "hello".into(),
                action: PlanAction::Install,
                from: None,
                to: Some("2.12.3_1".into()),
                reason: PlanReason::Requested,
                download: 73301,
                size: 220488,
            }]
        );
    }

    #[test]
    fn dependencies_are_reasons_not_requested_packages() {
        let table = "\
bash-5.2.037_1 install x86_64 https://repo-de.voidlinux.org/current 8100000 1800000
vim-9.2.1031_1 install x86_64 https://repo-de.voidlinux.org/current 4194304 1468006
";
        let items = read_dry_run(
            DryRun::Install,
            &installed(&[]),
            &["vim".to_owned()],
            table,
            "",
        )
        .expect("parses")
        .items;
        assert_eq!(items[0].reason, PlanReason::Dependency);
        assert_eq!(items[1].reason, PlanReason::Requested);
    }

    #[test]
    fn an_update_keeps_the_installed_version_as_from() {
        let table = "chromium-157.0.8103.50_1 update x86_64 https://repo-de.voidlinux.org/current 426243959 153176879\n";
        let items = read_dry_run(
            DryRun::System,
            &installed(&[("chromium", "156.0_1", true)]),
            &[],
            table,
            "",
        )
        .expect("parses")
        .items;
        assert_eq!(items[0].action, PlanAction::Update);
        assert_eq!(items[0].from.as_deref(), Some("156.0_1"));
        assert_eq!(items[0].to.as_deref(), Some("157.0.8103.50_1"));
        assert_eq!(items[0].reason, PlanReason::Dependency);
    }

    #[test]
    fn an_empty_dry_run_is_a_valid_empty_plan() {
        let outcome =
            read_dry_run(DryRun::System, &installed(&[]), &[], "", "").expect("empty is valid");
        assert_eq!(outcome, DryRunOutcome::default());
    }

    /// Captured on Void with xbps 0.60.7.
    const REMOVE_BLOCKED_STDERR: &str = "\
acpid-2.0.34_4 in transaction breaks installed pkg 'base-system-0.114_2'
ERROR: Transaction aborted due to unresolved dependencies.
";

    #[test]
    fn a_blocked_removal_is_read_from_stderr() {
        let blockers = parse_breakers(REMOVE_BLOCKED_STDERR);
        assert_eq!(
            blockers,
            vec![Breaker {
                name: "acpid".into(),
                needed_by: vec!["base-system".into()],
            }]
        );
        let blocked = DryRunOutcome {
            items: Vec::new(),
            blockers,
        }
        .blocked();
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].name, "acpid");
        assert_eq!(blocked[0].needed_by, vec!["base-system".to_owned()]);
    }

    #[test]
    fn several_refusals_of_one_package_keep_every_dependent() {
        let stderr = "\
glibc-2.41_1 in transaction breaks installed pkg 'bash-5.2_1'
glibc-2.41_1 in transaction breaks installed pkg 'vim-9.2_1'
ERROR: Transaction aborted due to unresolved dependencies.
";
        let blocked = DryRunOutcome {
            items: Vec::new(),
            blockers: parse_breakers(stderr),
        }
        .blocked();
        assert_eq!(blocked[0].needed_by, vec!["bash", "vim"]);
    }

    #[test]
    fn an_install_run_never_reads_blockers() {
        let outcome = read_dry_run(
            DryRun::Install,
            &installed(&[]),
            &["hello".to_owned()],
            INSTALL_HELLO,
            REMOVE_BLOCKED_STDERR,
        )
        .expect("parses");
        assert!(outcome.blockers.is_empty());
    }

    #[test]
    fn a_removal_dry_run_lists_removals_without_a_target_version() {
        let table = "zramen-0.2.4_1 remove x86_64 https://repo-de.voidlinux.org/current 0 848\n";
        let items = read_dry_run(
            DryRun::Remove,
            &installed(&[("zramen", "0.2.4_1", true)]),
            &["zramen".to_owned()],
            table,
            "",
        )
        .expect("parses")
        .items;
        assert_eq!(items[0].action, PlanAction::Remove);
        assert_eq!(items[0].from.as_deref(), Some("0.2.4_1"));
        assert_eq!(items[0].to, None);
        assert_eq!(items[0].size, 0);
        assert_eq!(items[0].reason, PlanReason::Requested);
    }

    #[test]
    fn a_not_installed_removal_is_a_notice_not_an_error() {
        assert_eq!(
            not_installed_name("Package `zramen' is not currently installed."),
            Some("zramen")
        );
        assert_eq!(
            not_installed_name("Package `foo-1.0_1' is not currently installed."),
            Some("foo-1.0_1")
        );
        assert_eq!(
            not_installed_name("Package `' is not currently installed."),
            None
        );
        assert_eq!(
            not_installed_name("Package `zramen' is not currently installed"),
            None
        );
        assert_eq!(
            not_installed_name("warning: Package `zramen' is not currently installed."),
            None
        );
        assert_eq!(
            not_installed_name("Package `zramen' is not currently installed. Extra"),
            None
        );
        assert_eq!(
            not_installed_name("The package is not currently installed."),
            None
        );
        assert_eq!(
            not_installed_name("htop-3.5.3_1 remove x86_64 https://r/current 1 2"),
            None
        );
        assert!(is_not_installed(
            "Package `zramen' is not currently installed."
        ));
        assert!(!is_not_installed(
            "ERROR: Transaction aborted due to unresolved dependencies."
        ));
    }

    /// Looks like an error but exits 0.
    /// Installed notice is prefixed `ERROR:`.
    #[test]
    fn already_installed_is_worded_like_an_error_and_is_not_one() {
        let stderr = "ERROR: Package `bash' already installed.";
        assert!(is_already_installed(stderr));
        assert!(!is_not_installed(stderr));
        assert_eq!(missing_package(stderr), None);
    }

    #[test]
    fn the_already_installed_names_are_read_back() {
        let stderr = "ERROR: Package `autofs' already installed.\n\
                      ERROR: Package `libvips' already installed.\n\
                      Package `vim' is not currently installed.";
        assert_eq!(
            already_installed_names(stderr),
            ["autofs".to_owned(), "libvips".to_owned()]
        );
        assert!(already_installed_names("").is_empty());
        assert!(
            already_installed_names("ERROR: Package 'nosuchpkg' not found in repository pool.")
                .is_empty(),
            "a missing package is not an installed one"
        );
    }

    /// Non-zero exit: notice only when alone.
    /// An abort can carry it too.
    #[test]
    fn only_a_stderr_of_notices_is_a_notice() {
        assert!(is_only_already_installed(
            "ERROR: Package `bash' already installed."
        ));
        assert!(is_only_already_installed(
            "ERROR: Package `bash' already installed.\nPackage `vim' already installed.\n"
        ));
        assert!(!is_only_already_installed(""));
        assert!(
            !is_only_already_installed(
                "ERROR: Package `mpv' already installed.\n\
                 gst-plugins-base1-1.28.9_1: broken, unresolvable shlib `libtheoradec.so.1'\n\
                 ERROR: Transaction aborted due to unresolved shlibs."
            ),
            "an abort is not a notice"
        );
    }

    #[test]
    fn a_missing_package_is_named() {
        assert_eq!(
            missing_package("ERROR: Package 'nosuchpkg-zzz' not found in repository pool."),
            Some("nosuchpkg-zzz".to_owned())
        );
        assert_eq!(missing_package(""), None);
    }

    /// Warnings may come before the answer.
    /// A prefixless line must not stop us.
    #[test]
    fn a_missing_package_is_found_after_an_unrelated_line() {
        let stderr = "\
WARNING: something else happened
ERROR: Package 'nosuchpkg-zzz' not found in repository pool.
";
        assert_eq!(missing_package(stderr), Some("nosuchpkg-zzz".to_owned()));
    }

    #[test]
    fn a_line_that_is_not_a_refusal_is_skipped() {
        assert_eq!(
            parse_breakers("ERROR: Transaction aborted\nnot a breaker\n"),
            []
        );
    }

    #[test]
    fn the_xbps_outdated_sentence_is_recognised() {
        assert!(xbps_outdated(
            "The 'xbps' package must be updated, please run `xbps-install -u xbps`\n"
        ));
    }

    #[test]
    fn other_stderr_is_not_xbps_outdated() {
        assert!(!xbps_outdated(""));
        assert!(!xbps_outdated(
            "ERROR: Transaction aborted due to unresolved shlibs."
        ));
    }

    #[test]
    fn exit_busy_is_16() {
        assert_eq!(EXIT_BUSY, 16);
    }
}
