// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Privileged transaction argv and exit codes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::types::{PlanAction, PlanItem, PlanReason};

/// pkexec path.
pub const PKEXEC: &str = "pkexec";

/// xbps-install path.
pub const XPBS_INSTALL_PATH: &str = "/usr/bin/xbps-install";

/// xbps-remove path.
pub const XPBS_REMOVE_PATH: &str = "/usr/bin/xbps-remove";

/// Absolute xbps-query path.
pub const XPBS_QUERY_PATH: &str = "/usr/bin/xbps-query";

/// Mirror helper path.
pub const MIRROR_APPLY_PATH: &str = "/usr/libexec/kxbps-mirror-apply";

/// Repository helper path.
pub const REPO_APPLY_PATH: &str = "/usr/libexec/kxbps-repo-apply";

/// Transaction helper path.
pub const TRANSACTION_APPLY_PATH: &str = "/usr/libexec/kxbps-transaction-apply";

/// Polkit action for one plan.
pub const TRANSACTION_ACTION_ID: &str = "io.github.khame.kxbps.transaction";

/// Helper paths for this binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperPaths {
    pub mirror: PathBuf,
    pub repo: PathBuf,
    pub transaction: PathBuf,
}

impl HelperPaths {
    /// Packaged helper paths.
    pub fn installed() -> Self {
        Self {
            mirror: PathBuf::from(MIRROR_APPLY_PATH),
            repo: PathBuf::from(REPO_APPLY_PATH),
            transaction: PathBuf::from(TRANSACTION_APPLY_PATH),
        }
    }

    /// Helpers next to `exe`, else packaged.
    pub fn resolve(exe: &Path) -> Self {
        Self {
            mirror: helper_path(MIRROR_APPLY_PATH, exe),
            repo: helper_path(REPO_APPLY_PATH, exe),
            transaction: helper_path(TRANSACTION_APPLY_PATH, exe),
        }
    }
}

/// One helper path for a running binary.
pub fn helper_path(installed: &str, exe: &Path) -> PathBuf {
    let packaged = Path::new("/usr/bin/kxbps");
    if exe == packaged {
        return PathBuf::from(installed);
    }
    let Some(dir) = exe.parent() else {
        return PathBuf::from(installed);
    };
    let Some(name) = Path::new(installed).file_name() else {
        return PathBuf::from(installed);
    };
    let sibling = dir.join(name);
    if sibling.is_file() {
        sibling
    } else {
        PathBuf::from(installed)
    }
}

/// Polkit action for the repository helper.
pub const REPO_ACTION_ID: &str = "io.github.khame.kxbps.repo";

/// Polkit action for the mirror helper.
pub const MIRROR_ACTION_ID: &str = "io.github.khame.kxbps.mirror";

/// xbps-pkgdb path.
pub const XPBS_PKGDB_PATH: &str = "/usr/bin/xbps-pkgdb";

/// Polkit action for hold changes.
pub const HOLD_ACTION_ID: &str = "io.github.khame.kxbps.hold";

/// Which privileged tool a transaction runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transaction {
    /// `xbps-install -y`: install, update or reinstall.
    Install,
    /// xbps-remove; `-R` takes deps.
    Remove { recursive: bool },
}

impl Transaction {
    pub fn for_items(items: &[PlanItem], recursive: bool) -> Option<Self> {
        if items.iter().any(|item| item.action != PlanAction::Remove) {
            Some(Self::Install)
        } else if items.is_empty() {
            None
        } else {
            Some(Self::Remove { recursive })
        }
    }

    /// Polkit action id.
    pub fn action_id(self) -> &'static str {
        match self {
            Self::Install => "io.github.khame.kxbps.install",
            Self::Remove { .. } => "io.github.khame.kxbps.remove",
        }
    }

    /// argv without pkexec.
    pub fn xbps_argv(self, pkgvers: &[String]) -> Vec<String> {
        self.xbps_argv_with(pkgvers, None)
    }

    /// argv with one local repository.
    pub fn xbps_argv_with(self, pkgvers: &[String], repository: Option<&str>) -> Vec<String> {
        match self {
            Self::Install => install_xbps_argv(pkgvers, false, repository),
            Self::Remove { recursive } => {
                let mut list = vec![String::from(XPBS_REMOVE_PATH)];
                if recursive {
                    list.push(String::from("-R"));
                }
                list.push(String::from("-y"));
                list.extend(pkgvers.iter().cloned());
                list
            }
        }
    }

    /// argv with pkexec first.
    pub fn argv(self, pkgvers: &[String]) -> Vec<String> {
        self.argv_with(pkgvers, None)
    }

    /// argv with pkexec and a repository.
    pub fn argv_with(self, pkgvers: &[String], repository: Option<&str>) -> Vec<String> {
        let mut list = Vec::with_capacity(pkgvers.len() + 5);
        list.push(String::from(PKEXEC));
        list.extend(self.xbps_argv_with(pkgvers, repository));
        list
    }

    /// One line for the log.
    pub fn command_line(self, pkgvers: &[String]) -> String {
        crate::format::command_line(&self.argv(pkgvers))
    }
}

/// One privileged process's allowed work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Privileged {
    /// Runs the plan under one action.
    Transaction(TransactionPlan),
    /// One base URL to switch to.
    Mirror(String),
    /// One repository file, added or removed.
    Repo {
        verb: String,
        value: String,
    },
    Hold {
        name: String,
        held: bool,
    },
    /// Fetch the indexes; no arguments.
    Sync,
    /// Drop cached packages; deep drops more.
    CacheClean {
        deep: bool,
    },
}

impl Privileged {
    /// The argv polkit runs.
    pub fn argv(&self) -> Vec<String> {
        match self {
            Self::Transaction(plan) => transaction_argv(plan),
            Self::Mirror(base) => vec![
                String::from(PKEXEC),
                String::from(MIRROR_APPLY_PATH),
                base.clone(),
            ],
            Self::Repo { verb, value } => vec![
                String::from(PKEXEC),
                String::from(REPO_APPLY_PATH),
                verb.clone(),
                value.clone(),
            ],
            Self::Hold { name, held } => vec![
                String::from(PKEXEC),
                String::from(XPBS_PKGDB_PATH),
                String::from("-m"),
                String::from(if *held { "hold" } else { "unhold" }),
                name.clone(),
            ],
            Self::Sync => vec![
                String::from(PKEXEC),
                String::from(XPBS_INSTALL_PATH),
                String::from("-S"),
            ],
            Self::CacheClean { deep } => {
                let mut list = vec![
                    String::from(PKEXEC),
                    String::from(XPBS_REMOVE_PATH),
                    String::from("-O"),
                ];
                if *deep {
                    list.push(String::from("-O"));
                }
                list
            }
        }
    }

    /// The mirror action's base URL.
    pub fn mirror_base(&self) -> Option<&str> {
        match self {
            Self::Repo { .. }
            | Self::Hold { .. }
            | Self::Sync
            | Self::CacheClean { .. }
            | Self::Transaction(_) => None,
            Self::Mirror(base) => Some(base),
        }
    }

    /// The action id the policy declares.
    pub fn action_id(&self) -> &'static str {
        match self {
            Self::Transaction(_) => TRANSACTION_ACTION_ID,
            Self::Mirror(_) => MIRROR_ACTION_ID,
            Self::Repo { .. } => REPO_ACTION_ID,
            Self::Hold { .. } => HOLD_ACTION_ID,
            // Sync writes /var/db/xbps as install does.
            Self::Sync => "io.github.khame.kxbps.install",
            // Same tool as remove.
            Self::CacheClean { .. } => "io.github.khame.kxbps.remove",
        }
    }

    /// The argv as one log line.
    pub fn command_line(&self) -> String {
        crate::format::command_line(&self.argv())
    }
}

/// Install argv; -f makes a reinstall.
pub fn install_argv(pkgvers: &[String], force: bool) -> Vec<String> {
    install_argv_with(pkgvers, force, None)
}

/// Install argv with a local repository.
pub fn install_argv_with(pkgvers: &[String], force: bool, repository: Option<&str>) -> Vec<String> {
    let mut list = vec![String::from(PKEXEC)];
    list.extend(install_xbps_argv(pkgvers, force, repository));
    list
}

fn install_xbps_argv(pkgvers: &[String], force: bool, repository: Option<&str>) -> Vec<String> {
    let mut list = Vec::with_capacity(pkgvers.len() + 6);
    list.push(String::from(XPBS_INSTALL_PATH));
    // Local install skips -S; works offline.
    if repository.is_none() {
        list.push(String::from("-S"));
    }
    if force {
        list.push(String::from("-f"));
    }
    // Local repo; configured ones stay readable.
    if let Some(dir) = repository {
        list.push(String::from("--repository"));
        list.push(dir.to_owned());
    }
    list.push(String::from("-y"));
    list.extend(pkgvers.iter().cloned());
    list
}

/// The helper runs the plan as root.
pub fn transaction_argv(plan: &TransactionPlan) -> Vec<String> {
    let json = plan.plan_json();
    let mut argv = vec![String::from(PKEXEC), String::from(TRANSACTION_APPLY_PATH)];
    // 128 KiB per argument; 60 KiB chunks.
    argv.extend(plan_chunks(&json));
    argv
}

/// Splits the plan at character boundaries.
fn plan_chunks(text: &str) -> Vec<String> {
    const CHUNK: usize = 60 * 1024;
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + CHUNK).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        chunks.push(text[start..end].to_owned());
        start = end;
    }
    chunks
}

/// Mirror helper argv; one base URL.
pub fn mirror_argv(base: &str) -> Vec<String> {
    mirror_argv_with(Path::new(MIRROR_APPLY_PATH), base)
}

/// Mirror argv with the built helper.
pub fn mirror_argv_with(helper: &Path, base: &str) -> Vec<String> {
    vec![
        String::from(PKEXEC),
        helper.display().to_string(),
        base.to_owned(),
    ]
}

/// The argv of one repository edit.
pub fn repo_argv(verb: &str, value: &str) -> Vec<String> {
    repo_argv_with(Path::new(REPO_APPLY_PATH), verb, value)
}

/// Repo argv with the built helper.
pub fn repo_argv_with(helper: &Path, verb: &str, value: &str) -> Vec<String> {
    vec![
        String::from(PKEXEC),
        helper.display().to_string(),
        verb.to_owned(),
        value.to_owned(),
    ]
}

/// Hold argv; held is the target state.
pub fn hold_argv(name: &str, held: bool) -> Vec<String> {
    Privileged::Hold {
        name: name.to_owned(),
        held,
    }
    .argv()
}

/// Disk index sync; read paths use -M.
pub fn sync_argv() -> Vec<String> {
    Privileged::Sync.argv()
}

/// Cache cleanup argv; deep runs twice.
pub fn cache_clean_argv(deep: bool) -> Vec<String> {
    Privileged::CacheClean { deep }.argv()
}

/// Installs first, then removals.
/// Replacement rows stay in install.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransactionPlan {
    pub commands: Vec<Vec<String>>,
}

impl TransactionPlan {
    /// None for an empty plan.
    pub fn for_items(
        items: &[PlanItem],
        recursive: bool,
        repository: Option<&str>,
    ) -> Option<Self> {
        let reinstalls: Vec<&PlanItem> = items
            .iter()
            .filter(|item| item.action == PlanAction::Reinstall)
            .collect();
        let installs: Vec<&PlanItem> = items
            .iter()
            .filter(|item| item.action == PlanAction::Install || item.action == PlanAction::Update)
            .collect();
        // Instalacja usuwa je sama.
        let replaced: HashSet<&str> = items
            .iter()
            .filter(|item| {
                item.action == PlanAction::Remove && item.reason == PlanReason::Dependency
            })
            .map(|item| item.name.as_str())
            .collect();
        let removes: Vec<&PlanItem> = items
            .iter()
            .filter(|item| {
                item.action == PlanAction::Remove && !replaced.contains(item.name.as_str())
            })
            .collect();
        let mut commands = Vec::with_capacity(3);
        // -f would reinstall the plain list too.
        if !reinstalls.is_empty() {
            commands.push(install_argv_with(
                &pkgvers_of(&reinstalls),
                true,
                repository,
            ));
        }
        if !installs.is_empty() {
            commands.push(Transaction::Install.argv_with(&pkgvers_of(&installs), repository));
        }
        if !removes.is_empty() {
            commands.push(Transaction::Remove { recursive }.argv(&pkgvers_of(&removes)));
        }
        if commands.is_empty() {
            None
        } else {
            Some(Self { commands })
        }
    }

    /// argv lists, run in this order.
    pub fn commands(&self) -> Vec<Vec<String>> {
        self.commands.clone()
    }

    /// The plan the helper receives.
    pub fn plan_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| String::from("{}"))
    }
}

/// pkgvers xbps gets; depends on the action.
pub fn pkgvers(items: &[PlanItem]) -> Vec<String> {
    let borrowed: Vec<&PlanItem> = items.iter().collect();
    pkgvers_of(&borrowed)
}

/// pkgvers for borrowed items.
fn pkgvers_of(items: &[&PlanItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            let version = match item.action {
                PlanAction::Remove => item.from.as_deref(),
                _ => item.to.as_deref().or(item.from.as_deref()),
            }
            .unwrap_or("");
            if version.is_empty() {
                item.name.clone()
            } else {
                crate::xbps::pkgver(&item.name, version)
            }
        })
        .collect()
}

/// The UI's reading of an exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Exit code 0.
    Success,
    /// 126: dialog dismissed or polkit failed.
    DialogDismissed,
    /// 127: not authorized.
    Denied,
    /// -1: pkexec missing or not executable.
    PkexecMissing,
    /// xbps' own code, passed through.
    XbpsFailed(i32),
}

impl Outcome {
    /// Maps the code; never changes it.
    pub fn from_exit_code(code: i32) -> Self {
        match code {
            0 => Self::Success,
            126 => Self::DialogDismissed,
            127 => Self::Denied,
            -1 => Self::PkexecMissing,
            other => Self::XbpsFailed(other),
        }
    }

    pub fn success(self) -> bool {
        self == Self::Success
    }

    /// Job label key; empty on success.
    pub fn key(self) -> &'static str {
        match self {
            Self::Success => "",
            Self::DialogDismissed => "jobAuthDismissed",
            Self::Denied => "jobAuthDenied",
            Self::PkexecMissing => "jobPkexecMissing",
            Self::XbpsFailed(_) => "jobXbpsFailed",
        }
    }

    /// key() args: none or the exit code.
    pub fn args(self) -> Vec<String> {
        match self {
            Self::XbpsFailed(code) => vec![code.to_string()],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::item;
    use crate::types::PlanReason;

    fn v(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    /// Removal row from install run.
    fn replaced(name: &str, from: &str) -> PlanItem {
        let mut item = item(name, PlanAction::Remove, Some(from), None);
        item.reason = PlanReason::Dependency;
        item
    }

    /// -S syncs disk indexes; removals skip it.
    #[test]
    fn an_install_transaction_syncs_the_indexes_before_it_installs() {
        let install = Transaction::Install.argv(&v(&["vim-9.2.1031_1"]));
        assert_eq!(install[1], "/usr/bin/xbps-install");
        assert_eq!(install[2], "-S");
        let remove = Transaction::Remove { recursive: false }.argv(&v(&["tzdata-2025.1_1"]));
        assert_eq!(
            remove,
            ["pkexec", "/usr/bin/xbps-remove", "-y", "tzdata-2025.1_1"]
        );
    }

    /// Reinstall is its own -f command.
    #[test]
    fn a_reinstall_is_its_own_forced_command() {
        let plan = TransactionPlan::for_items(
            &[
                item(
                    "7zip",
                    PlanAction::Reinstall,
                    Some("26.06_1"),
                    Some("26.06_1"),
                ),
                item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            ],
            false,
            None,
        )
        .expect("commands");
        assert_eq!(
            plan.commands(),
            [
                v(&[
                    "pkexec",
                    "/usr/bin/xbps-install",
                    "-S",
                    "-f",
                    "-y",
                    "7zip-26.06_1"
                ]),
                v(&[
                    "pkexec",
                    "/usr/bin/xbps-install",
                    "-S",
                    "-y",
                    "vim-9.2.1031_1"
                ]),
            ]
        );
    }

    #[test]
    fn install_runs_xbps_install_through_pkexec_after_yes() {
        let argv = Transaction::Install.argv(&v(&["vim-9.2.1031_1", "git-2.51.0_1"]));
        assert_eq!(
            argv,
            [
                "pkexec",
                "/usr/bin/xbps-install",
                "-S",
                "-y",
                "vim-9.2.1031_1",
                "git-2.51.0_1"
            ]
        );
    }

    #[test]
    fn a_recursive_removal_puts_r_before_yes() {
        let argv = Transaction::Remove { recursive: true }.argv(&v(&["tzdata-2025.1_1"]));
        assert_eq!(
            argv,
            [
                "pkexec",
                "/usr/bin/xbps-remove",
                "-R",
                "-y",
                "tzdata-2025.1_1"
            ]
        );
    }

    #[test]
    fn remove_runs_xbps_remove_through_pkexec_after_yes() {
        let argv = Transaction::Remove { recursive: false }.argv(&v(&["tzdata-2025.1_1"]));
        assert_eq!(
            argv,
            ["pkexec", "/usr/bin/xbps-remove", "-y", "tzdata-2025.1_1"]
        );
    }

    #[test]
    fn no_argv_ever_mentions_sudo() {
        for transaction in [
            Transaction::Install,
            Transaction::Remove { recursive: false },
        ] {
            let argv = transaction.argv(&v(&["a-1_1", "b-2_1"]));
            assert_eq!(argv.first().map(String::as_str), Some("pkexec"));
            assert!(
                !argv.iter().any(|arg| arg.contains("sudo")),
                "{argv:?} escalates through polkit only"
            );
            assert!(
                argv.iter().all(|arg| !arg.contains(' ')),
                "each package stays its own argument: {argv:?}"
            );
        }
    }

    #[test]
    fn a_package_with_spaces_stays_one_argument() {
        let argv = Transaction::Install.argv(&v(&["my package-1.0_1"]));
        assert_eq!(argv.len(), 5);
        assert_eq!(argv[4], "my package-1.0_1");
    }

    #[test]
    fn the_action_ids_are_the_ones_the_policy_annotates() {
        assert_eq!(
            Transaction::Install.action_id(),
            "io.github.khame.kxbps.install"
        );
        assert_eq!(
            Transaction::Remove { recursive: false }.action_id(),
            "io.github.khame.kxbps.remove"
        );
    }

    #[test]
    fn a_plan_with_any_install_step_installs_and_an_all_remove_plan_removes() {
        let mixed = [
            item("vim", PlanAction::Install, None, Some("1_1")),
            item("tzdata", PlanAction::Remove, Some("2_1"), None),
        ];
        assert_eq!(
            Transaction::for_items(&mixed, false),
            Some(Transaction::Install),
            "installs and updates go through xbps-install"
        );
        let updates = [item("linux", PlanAction::Update, Some("1_1"), Some("2_1"))];
        assert_eq!(
            Transaction::for_items(&updates, false),
            Some(Transaction::Install)
        );
        let removes = [item("tzdata", PlanAction::Remove, Some("2_1"), None)];
        assert_eq!(
            Transaction::for_items(&removes, false),
            Some(Transaction::Remove { recursive: false })
        );
        assert_eq!(Transaction::for_items(&[], false), None);
    }

    #[test]
    fn pkgvers_use_the_target_version_to_install_and_the_installed_one_to_remove() {
        let items = [
            item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            item(
                "git",
                PlanAction::Update,
                Some("2.50.0_1"),
                Some("2.51.0_1"),
            ),
            item("tzdata", PlanAction::Remove, Some("2025.1_1"), None),
            item("bash", PlanAction::Reinstall, Some("5.2_1"), Some("5.2_1")),
        ];
        assert_eq!(
            pkgvers(&items),
            v(&[
                "vim-9.2.1031_1",
                "git-2.51.0_1",
                "tzdata-2025.1_1",
                "bash-5.2_1"
            ])
        );
    }

    #[test]
    fn a_step_without_a_version_falls_back_to_its_name() {
        assert_eq!(
            pkgvers(&[item("vim", PlanAction::Install, None, None)]),
            v(&["vim"])
        );
    }

    #[test]
    fn a_transaction_plan_is_the_argv_qml_would_read() {
        let items = [item("vim", PlanAction::Install, None, Some("9.2.1031_1"))];
        let plan =
            TransactionPlan::for_items(&items, false, None).expect("a plan has a transaction");
        assert_eq!(
            plan.commands(),
            [v(&[
                "pkexec",
                "/usr/bin/xbps-install",
                "-S",
                "-y",
                "vim-9.2.1031_1"
            ])]
        );
        assert_eq!(
            Transaction::Install.command_line(&v(&["vim-9.2.1031_1"])),
            "pkexec /usr/bin/xbps-install -S -y vim-9.2.1031_1"
        );
        assert_eq!(TransactionPlan::for_items(&[], false, None), None);
    }

    #[test]
    fn the_whole_plan_goes_through_one_helper_argv() {
        let items = [
            item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            item("tzdata", PlanAction::Remove, Some("2025.1_1"), None),
        ];
        let plan = TransactionPlan::for_items(&items, false, None)
            .expect("a mixed plan has a transaction");
        assert_eq!(
            transaction_argv(&plan),
            vec![
                String::from("pkexec"),
                String::from("/usr/libexec/kxbps-transaction-apply"),
                plan.plan_json(),
            ]
        );
        assert_eq!(
            Privileged::Transaction(plan.clone()).action_id(),
            "io.github.khame.kxbps.transaction"
        );
        assert_eq!(
            Privileged::Transaction(plan.clone()).command_line(),
            format!(
                "pkexec {} {}",
                "/usr/libexec/kxbps-transaction-apply",
                plan.plan_json()
            )
        );
    }

    #[test]
    fn a_huge_plan_is_split_below_the_argument_cap() {
        let items: Vec<_> = (0..4000)
            .map(|index| {
                item(
                    &format!("package-with-a-long-name-{index}"),
                    PlanAction::Install,
                    None,
                    Some("1.0_1"),
                )
            })
            .collect();
        let plan = TransactionPlan::for_items(&items, false, None).expect("plan");
        let json = plan.plan_json();
        assert!(json.len() > 60 * 1024, "fixture too small");
        let argv = transaction_argv(&plan);
        assert!(argv.len() > 3, "the plan must span several arguments");
        for chunk in &argv[2..] {
            assert!(chunk.len() <= 60 * 1024, "chunk over the cap");
        }
        assert_eq!(argv[2..].concat(), json);
    }

    /// Install performs replacement rows.
    #[test]
    fn a_replacement_row_from_the_install_run_stays_in_the_install_command() {
        let items = [
            item(
                "SDL3",
                PlanAction::Update,
                Some("3.4.20_1"),
                Some("3.4.22_1"),
            ),
            item(
                "icu-devel",
                PlanAction::Update,
                Some("78.3_1"),
                Some("79.1_1"),
            ),
            replaced("libicu78-devel", "78.3_1"),
        ];
        let plan = TransactionPlan::for_items(&items, true, None).expect("a plan has commands");
        assert_eq!(
            plan.commands(),
            [v(&[
                "pkexec",
                "/usr/bin/xbps-install",
                "-S",
                "-y",
                "SDL3-3.4.22_1",
                "icu-devel-79.1_1"
            ])],
            "the install already removes the replacement"
        );
    }

    /// Requested removals keep their command.
    #[test]
    fn a_requested_removal_beside_a_replacement_keeps_its_command() {
        let items = [
            item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            replaced("libicu78-devel", "78.3_1"),
            item("nano", PlanAction::Remove, Some("8.0_1"), None),
        ];
        let plan = TransactionPlan::for_items(&items, true, None).expect("a plan has commands");
        assert_eq!(
            plan.commands(),
            [
                v(&[
                    "pkexec",
                    "/usr/bin/xbps-install",
                    "-S",
                    "-y",
                    "vim-9.2.1031_1"
                ]),
                v(&["pkexec", "/usr/bin/xbps-remove", "-R", "-y", "nano-8.0_1"]),
            ]
        );
    }

    /// A queued duplicate adds nothing.
    #[test]
    fn a_requested_removal_of_a_replaced_package_is_already_satisfied() {
        let items = [
            item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            replaced("libicu78-devel", "78.3_1"),
            item("libicu78-devel", PlanAction::Remove, Some("78.3_1"), None),
            item("nano", PlanAction::Remove, Some("8.0_1"), None),
        ];
        let plan = TransactionPlan::for_items(&items, true, None).expect("a plan has commands");
        assert_eq!(
            plan.commands()[1],
            v(&["pkexec", "/usr/bin/xbps-remove", "-R", "-y", "nano-8.0_1"]),
            "the install already removes the replaced package"
        );
    }

    #[test]
    fn a_mixed_plan_installs_first_and_removes_afterwards() {
        let items = [
            item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            item("tzdata", PlanAction::Remove, Some("2025.1_1"), None),
            item(
                "git",
                PlanAction::Update,
                Some("2.50.0_1"),
                Some("2.51.0_1"),
            ),
        ];
        let plan =
            TransactionPlan::for_items(&items, false, None).expect("a mixed plan has commands");
        assert_eq!(
            plan.commands(),
            [
                v(&[
                    "pkexec",
                    "/usr/bin/xbps-install",
                    "-S",
                    "-y",
                    "vim-9.2.1031_1",
                    "git-2.51.0_1"
                ]),
                v(&["pkexec", "/usr/bin/xbps-remove", "-y", "tzdata-2025.1_1"]),
            ],
            "installs and updates go to xbps-install, removals to xbps-remove"
        );
        let install = &plan.commands()[0];
        assert!(
            !install.iter().any(|arg| arg == "tzdata-2025.1_1"),
            "a removal never reaches the install argv: {install:?}"
        );
    }

    /// -O drops cached; second -O drops more.
    #[test]
    fn a_cache_cleanup_is_xbps_remove_with_o() {
        assert_eq!(
            cache_clean_argv(false),
            ["pkexec", "/usr/bin/xbps-remove", "-O"]
        );
        assert_eq!(
            cache_clean_argv(true),
            ["pkexec", "/usr/bin/xbps-remove", "-O", "-O"]
        );
        assert_eq!(
            Privileged::CacheClean { deep: true }.action_id(),
            "io.github.khame.kxbps.remove"
        );
    }

    #[test]
    fn an_all_remove_plan_is_one_remove_command() {
        let items = [
            item("tzdata", PlanAction::Remove, Some("2025.1_1"), None),
            item("nano", PlanAction::Remove, Some("8.0_1"), None),
        ];
        let plan =
            TransactionPlan::for_items(&items, false, None).expect("a removal plan has commands");
        assert_eq!(
            plan.commands(),
            [v(&[
                "pkexec",
                "/usr/bin/xbps-remove",
                "-y",
                "tzdata-2025.1_1",
                "nano-8.0_1"
            ])]
        );
    }

    #[test]
    fn a_recursive_removal_plan_removes_with_r() {
        let items = [
            item("tzdata", PlanAction::Remove, Some("2025.1_1"), None),
            item("nano", PlanAction::Remove, Some("8.0_1"), None),
        ];
        let plan =
            TransactionPlan::for_items(&items, true, None).expect("a removal plan has commands");
        assert_eq!(
            plan.commands(),
            [v(&[
                "pkexec",
                "/usr/bin/xbps-remove",
                "-R",
                "-y",
                "tzdata-2025.1_1",
                "nano-8.0_1"
            ])]
        );
    }

    /// -R is removal-only; never for install.
    #[test]
    fn a_recursive_mixed_plan_keeps_r_out_of_the_install_command() {
        let items = [
            item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            item("tzdata", PlanAction::Remove, Some("2025.1_1"), None),
        ];
        let plan =
            TransactionPlan::for_items(&items, true, None).expect("a mixed plan has commands");
        let commands = plan.commands();
        assert!(
            !commands[0].iter().any(|arg| arg == "-R"),
            "the install command stays as it was: {:?}",
            commands[0]
        );
        assert_eq!(
            commands[1],
            v(&[
                "pkexec",
                "/usr/bin/xbps-remove",
                "-R",
                "-y",
                "tzdata-2025.1_1"
            ])
        );
    }

    #[test]
    fn an_all_install_plan_is_one_command_per_force_flag() {
        let items = [
            item("vim", PlanAction::Install, None, Some("9.2.1031_1")),
            item(
                "git",
                PlanAction::Reinstall,
                Some("2.51.0_1"),
                Some("2.51.0_1"),
            ),
        ];
        let plan = TransactionPlan::for_items(&items, false, None).expect("a plan has commands");
        assert_eq!(
            plan.commands(),
            [
                v(&[
                    "pkexec",
                    "/usr/bin/xbps-install",
                    "-S",
                    "-f",
                    "-y",
                    "git-2.51.0_1"
                ]),
                v(&[
                    "pkexec",
                    "/usr/bin/xbps-install",
                    "-S",
                    "-y",
                    "vim-9.2.1031_1"
                ]),
            ]
        );
    }

    #[test]
    fn an_empty_plan_has_no_commands() {
        assert_eq!(TransactionPlan::for_items(&[], false, None), None);
        assert!(TransactionPlan::default().commands().is_empty());
    }

    #[test]
    fn a_mirror_is_one_base_url_after_pkexec() {
        let privileged = Privileged::Mirror(String::from("https://repo-default.voidlinux.org/"));
        assert_eq!(
            privileged.argv(),
            [
                "pkexec",
                "/usr/libexec/kxbps-mirror-apply",
                "https://repo-default.voidlinux.org/"
            ],
            "the base URL is one element; nothing re-splits it"
        );
        assert_eq!(
            privileged.argv(),
            mirror_argv("https://repo-default.voidlinux.org/")
        );
        assert_eq!(privileged.action_id(), "io.github.khame.kxbps.mirror");
        assert_eq!(
            privileged.mirror_base(),
            Some("https://repo-default.voidlinux.org/")
        );
        assert_eq!(
            privileged.command_line(),
            "pkexec /usr/libexec/kxbps-mirror-apply https://repo-default.voidlinux.org/"
        );
        assert!(
            !privileged.argv().iter().any(|arg| arg == "sudo"),
            "escalation is polkit only"
        );
    }

    #[test]
    fn a_mirror_url_with_spaces_or_quotes_stays_one_argument() {
        let base = "https://mirror.example/with space/?q=\"x\";rm -rf /";
        let argv = Privileged::Mirror(String::from(base)).argv();
        assert_eq!(argv.len(), 3, "{argv:?}");
        assert_eq!(argv[2], base, "no shell ever sees this string");
    }

    #[test]
    fn the_mirror_path_and_action_are_the_ones_the_policy_authorizes() {
        assert_eq!(MIRROR_APPLY_PATH, "/usr/libexec/kxbps-mirror-apply");
        assert_eq!(MIRROR_ACTION_ID, "io.github.khame.kxbps.mirror");
        assert_eq!(mirror_argv("https://a/")[1], MIRROR_APPLY_PATH);
    }

    #[test]
    fn a_packaged_binary_runs_the_packaged_helpers() {
        let paths = HelperPaths::resolve(Path::new("/usr/bin/kxbps"));
        assert_eq!(paths.repo, PathBuf::from(REPO_APPLY_PATH));
        assert_eq!(paths.mirror, PathBuf::from(MIRROR_APPLY_PATH));
    }

    #[test]
    fn a_build_tree_binary_runs_the_helper_built_next_to_it() {
        let dir = crate::test_support::temp_dir("helpers");
        let helper = dir.join("kxbps-repo-apply");
        std::fs::write(&helper, b"#!/bin/sh\n").expect("fixture");
        let exe = dir.join("kxbps");
        let paths = HelperPaths::resolve(&exe);
        assert_eq!(paths.repo, helper, "the built helper wins");
        assert_eq!(
            paths.mirror,
            PathBuf::from(MIRROR_APPLY_PATH),
            "no mirror helper was built, so the packaged one is the answer"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn argv_names_the_helper_it_was_given() {
        let helper = Path::new("/tmp/opencode/kxbps-repo-apply");
        assert_eq!(
            repo_argv_with(helper, "remove", "10-khame.conf"),
            [
                String::from("pkexec"),
                String::from("/tmp/opencode/kxbps-repo-apply"),
                String::from("remove"),
                String::from("10-khame.conf"),
            ]
        );
        assert_eq!(
            mirror_argv_with(helper, "https://a/"),
            [
                String::from("pkexec"),
                String::from("/tmp/opencode/kxbps-repo-apply"),
                String::from("https://a/"),
            ]
        );
    }

    #[test]
    fn exit_codes_map_to_the_documented_outcomes() {
        assert_eq!(Outcome::from_exit_code(0), Outcome::Success);
        assert_eq!(Outcome::from_exit_code(126), Outcome::DialogDismissed);
        assert_eq!(Outcome::from_exit_code(127), Outcome::Denied);
        assert_eq!(Outcome::from_exit_code(-1), Outcome::PkexecMissing);
        assert_eq!(Outcome::from_exit_code(19), Outcome::XbpsFailed(19));
        assert_eq!(Outcome::from_exit_code(1), Outcome::XbpsFailed(1));
    }

    #[test]
    fn only_zero_is_success() {
        assert!(Outcome::from_exit_code(0).success());
        for code in [1, 19, 126, 127, -1] {
            assert!(!Outcome::from_exit_code(code).success(), "{code}");
        }
    }

    #[test]
    fn every_failure_has_a_key_and_the_xbps_code_travels_as_its_argument() {
        assert_eq!(Outcome::Success.key(), "");
        assert!(Outcome::Success.args().is_empty());
        assert_eq!(Outcome::DialogDismissed.key(), "jobAuthDismissed");
        assert!(Outcome::DialogDismissed.args().is_empty());
        assert_eq!(Outcome::Denied.key(), "jobAuthDenied");
        assert_eq!(Outcome::PkexecMissing.key(), "jobPkexecMissing");
        assert_eq!(Outcome::XbpsFailed(19).key(), "jobXbpsFailed");
        assert_eq!(Outcome::XbpsFailed(19).args(), v(&["19"]));
    }

    #[test]
    fn a_hold_is_one_pkgdb_command_in_the_direction_asked() {
        assert_eq!(
            hold_argv("vim", true),
            v(&["pkexec", "/usr/bin/xbps-pkgdb", "-m", "hold", "vim"])
        );
        assert_eq!(
            hold_argv("vim", false),
            v(&["pkexec", "/usr/bin/xbps-pkgdb", "-m", "unhold", "vim"])
        );
    }

    #[test]
    fn a_sync_is_one_install_command_with_no_packages_and_no_yes() {
        assert_eq!(
            sync_argv(),
            v(&["pkexec", "/usr/bin/xbps-install", "-S"]),
            "no -y: there is nothing to confirm, the indexes are the whole job"
        );
    }

    #[test]
    fn the_sync_rides_on_the_install_action() {
        let sync = Privileged::Sync;
        assert_eq!(sync.action_id(), "io.github.khame.kxbps.install");
        assert_eq!(sync.mirror_base(), None);
        assert_eq!(sync.command_line(), "pkexec /usr/bin/xbps-install -S");
    }

    #[test]
    fn the_hold_has_its_own_policy_action() {
        let hold = Privileged::Hold {
            name: String::from("vim"),
            held: true,
        };
        assert_eq!(hold.action_id(), "io.github.khame.kxbps.hold");
        assert_eq!(hold.mirror_base(), None);
    }
}
