// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Jedno polecenie, jeden plan.
//! What one dry run should plan.
//! Shared shapes for Qt and core.
//! Argv lives with the process runner.

use crate::types::{InstalledMap, QueueAction, QueueItem};

/// Which dry run answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DryRun {
    /// `xbps-install -n <packages>`: install or update.
    Install,
    /// `xbps-install -n -Su`: every available update.
    System,
    /// `xbps-remove -n <packages>`: remove the named packages.
    Remove,
}

impl DryRun {
    /// Does the run remove packages?
    /// A refusal is an anwer there.
    pub fn removes(self) -> bool {
        self == Self::Remove
    }
}

/// What one dry run should plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanRequest {
    /// Requested names, in queue order.
    pub names: Vec<String>,
    /// Install or update exactly `names`.
    pub install: bool,
    /// Update everything with a newer version.
    pub system: bool,
    /// Remove `names`.
    pub remove: bool,
    /// Also remove unneeded deps (`-R`).
    /// Dry run and apply must macth.
    pub recursive: bool,
    /// Reinstall with `xbps-install -f`.
    /// Without it, xbps plans nothing.
    pub force: bool,
    /// Local repo for file installs; else `None`.
    pub repository: Option<String>,
}

impl PlanRequest {
    /// `xbps-install -n <names>`.
    pub fn install(names: Vec<String>) -> Self {
        Self {
            names,
            install: true,
            ..Self::default()
        }
    }

    /// `xbps-install -f -n <names>`: reinstall.
    pub fn reinstall(names: Vec<String>) -> Self {
        Self {
            names,
            install: true,
            force: true,
            ..Self::default()
        }
    }

    /// `xbps-install -n -Su`.
    pub fn system() -> Self {
        Self {
            system: true,
            ..Self::default()
        }
    }

    /// `xbps-remove -R -n <names>`, recursive by default.
    pub fn remove(names: Vec<String>) -> Self {
        Self::remove_with(names, true)
    }

    /// `xbps-remove -n <names>`, with `-R` when `recursive`.
    pub fn remove_with(names: Vec<String>, recursive: bool) -> Self {
        Self {
            names,
            remove: true,
            recursive,
            ..Self::default()
        }
    }

    /// Same requst, plus one local repo.
    pub fn with_repository(mut self, repository: Option<String>) -> Self {
        self.repository = repository;
        self
    }

    /// The dry run, or `None` if empty.
    pub fn dry_run(&self) -> Option<DryRun> {
        if self.remove {
            Some(DryRun::Remove)
        } else if self.system {
            Some(DryRun::System)
        } else if self.install {
            Some(DryRun::Install)
        } else {
            None
        }
    }

    /// Pusta lista znaczy: nic nie robimy.
    /// True when xbps would do nothing.
    pub fn is_empty(&self) -> bool {
        !self.system && self.names.is_empty()
    }
}

/// Queue names to install or update.
pub fn install_names(queue: &[QueueItem]) -> Vec<String> {
    queue
        .iter()
        .filter(|item| item.action != QueueAction::Remove && item.action != QueueAction::Reinstall)
        .map(|item| item.name.clone())
        .collect()
}

/// The names a queue asks to reinstall.
pub fn reinstall_names(queue: &[QueueItem]) -> Vec<String> {
    queue
        .iter()
        .filter(|item| item.action == QueueAction::Reinstall)
        .map(|item| item.name.clone())
        .collect()
}

/// The names a queue asks to remove.
pub fn remove_names(queue: &[QueueItem]) -> Vec<String> {
    queue
        .iter()
        .filter(|item| item.action == QueueAction::Remove)
        .map(|item| item.name.clone())
        .collect()
}

/// Queued updates for missing packages.
pub fn not_installed(queue: &[QueueItem], installed: &InstalledMap) -> Vec<String> {
    queue
        .iter()
        .filter(|item| item.action == QueueAction::Update && !installed.contains_key(&item.name))
        .map(|item| item.name.clone())
        .collect()
}

/// Installed packages become updates.
/// The label drives plan and log.
pub fn installs_as_updates(queue: &[QueueItem], installed: &InstalledMap) -> Vec<QueueItem> {
    queue
        .iter()
        .map(|item| {
            let already_installed = installed
                .get(&item.name)
                .is_some_and(|inst| inst.state.is_installed());
            if item.action == QueueAction::Install && already_installed {
                QueueItem {
                    name: item.name.clone(),
                    action: QueueAction::Update,
                    // Local file stays the source.
                    // xbps reads the private repo copy.
                    source: item.source.clone(),
                }
            } else {
                item.clone()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Inst;

    fn queue(name: &str, action: QueueAction) -> QueueItem {
        QueueItem {
            name: name.to_owned(),
            action,
            source: None,
        }
    }

    #[test]
    fn a_queue_splits_into_installs_and_removals() {
        let queue = vec![
            queue("vim", QueueAction::Install),
            queue("git", QueueAction::Update),
            queue("7zip", QueueAction::Reinstall),
            queue("zramen", QueueAction::Remove),
        ];
        assert_eq!(install_names(&queue), ["vim", "git"]);
        assert_eq!(reinstall_names(&queue), ["7zip"]);
        assert_eq!(remove_names(&queue), ["zramen"]);
    }

    #[test]
    fn a_request_names_its_dry_run() {
        assert_eq!(PlanRequest::system().dry_run(), Some(DryRun::System));
        assert_eq!(
            PlanRequest::install(vec!["vim".into()]).dry_run(),
            Some(DryRun::Install)
        );
        assert_eq!(
            PlanRequest::remove(vec!["vim".into()]).dry_run(),
            Some(DryRun::Remove)
        );
        assert_eq!(
            PlanRequest::reinstall(vec!["vim".into()]).dry_run(),
            Some(DryRun::Install)
        );
        assert!(PlanRequest::reinstall(vec!["vim".into()]).force);
        assert_eq!(PlanRequest::default().dry_run(), None);
        assert!(PlanRequest::install(Vec::new()).is_empty());
        assert!(!PlanRequest::system().is_empty());
    }

    /// Removal is recursive by default.
    #[test]
    fn a_removal_is_recursive_unless_it_says_otherwise() {
        let names = vec!["vim".to_owned()];
        assert!(PlanRequest::remove(names.clone()).recursive);
        assert!(!PlanRequest::remove_with(names.clone(), false).recursive);
        assert_eq!(
            PlanRequest::remove_with(names, false).dry_run(),
            Some(DryRun::Remove)
        );
    }

    #[test]
    fn an_update_of_an_absent_package_is_named() {
        let installed: InstalledMap = [(
            "vim".to_owned(),
            Inst {
                version: "9.2_1".into(),
                state: crate::xbps::InstallState::Installed,
                explicit: true,
                held: false,
                at: 0,
            },
        )]
        .into_iter()
        .collect();
        let queue = vec![
            queue("vim", QueueAction::Update),
            queue("ghost", QueueAction::Update),
        ];
        assert_eq!(not_installed(&queue, &installed), ["ghost"]);
    }

    #[test]
    fn an_install_of_an_installed_package_becomes_an_update() {
        let installed: InstalledMap = [(
            "vim".to_owned(),
            Inst {
                version: "9.2_1".into(),
                state: crate::xbps::InstallState::Installed,
                explicit: true,
                held: false,
                at: 0,
            },
        )]
        .into_iter()
        .collect();
        let items = vec![
            queue("vim", QueueAction::Install),
            queue("git", QueueAction::Install),
            queue("vim", QueueAction::Update),
        ];
        assert_eq!(
            installs_as_updates(&items, &installed),
            [
                queue("vim", QueueAction::Update),
                queue("git", QueueAction::Install),
                queue("vim", QueueAction::Update)
            ],
            "the installed install is relabelled, the absent one is not"
        );
    }

    #[test]
    fn an_incomplete_record_is_not_promoted_to_an_update() {
        use crate::test_support::inst_state;
        use crate::xbps::InstallState;

        let installed: InstalledMap = [
            (
                "full".to_owned(),
                inst_state("1.0_1", InstallState::Installed),
            ),
            (
                "half".to_owned(),
                inst_state("1.0_1", InstallState::HalfRemoved),
            ),
            ("odd".to_owned(), inst_state("1.0_1", InstallState::Unknown)),
        ]
        .into_iter()
        .collect();
        let items = vec![
            queue("full", QueueAction::Install),
            queue("half", QueueAction::Install),
            queue("odd", QueueAction::Install),
        ];
        let actions: Vec<QueueAction> = installs_as_updates(&items, &installed)
            .iter()
            .map(|item| item.action)
            .collect();
        assert_eq!(
            actions,
            [
                QueueAction::Update,
                QueueAction::Install,
                QueueAction::Install
            ],
            "only a usable install is claimed as an update"
        );
    }

    #[test]
    fn an_update_of_an_incomplete_record_is_not_missing() {
        use crate::test_support::inst_state;
        use crate::xbps::InstallState;

        let installed: InstalledMap = [
            (
                "half".to_owned(),
                inst_state("1.0_1", InstallState::HalfRemoved),
            ),
            ("odd".to_owned(), inst_state("1.0_1", InstallState::Unknown)),
        ]
        .into_iter()
        .collect();
        let queue = vec![
            queue("half", QueueAction::Update),
            queue("odd", QueueAction::Update),
            queue("ghost", QueueAction::Update),
        ];
        assert_eq!(
            not_installed(&queue, &installed),
            ["ghost"],
            "a registered record keeps its update target; the dry run decides"
        );
    }
}
