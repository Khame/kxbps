// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! What should be planned, as one dry run asks for it: the shapes both the Qt
//! layer and the core agree on. The argv lists live next to the process runner.

use crate::types::{InstalledMap, QueueAction, QueueItem};

/// Which dry run answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DryRun {
    /// `xbps-install -n <packages>`: install or update the named packages.
    Install,
    /// `xbps-install -n -Su`: every available update.
    System,
    /// `xbps-remove -n <packages>`: remove the named packages.
    Remove,
}

impl DryRun {
    /// Whether the run asks xbps to remove packages, where a refused
    /// transaction is an answer rather than an error.
    pub fn removes(self) -> bool {
        self == Self::Remove
    }
}

/// The local repository the queue installs from, if any item came from a file.
///
/// Every local item lives in the same state directory, so the first one names
/// the repository for the whole queue.
pub fn local_repository(queue: &[QueueItem]) -> Option<String> {
    queue
        .iter()
        .find_map(|item| item.source.as_ref())
        .and_then(|path| path.parent())
        .map(|dir| dir.display().to_string())
}

/// What one dry run should plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanRequest {
    /// The names the user asks for, in queue order.
    pub names: Vec<String>,
    /// Install or update exactly `names`.
    pub install: bool,
    /// Update everything xbps has a newer version of.
    pub system: bool,
    /// Remove `names`.
    pub remove: bool,
    /// Remove unneeded dependencies too (`xbps-remove -R`). Dry run and
    /// transaction must use the same value, or they name different sets.
    pub recursive: bool,
    /// Reinstall an installed package (`xbps-install -f`). Without the flag
    /// xbps answers "already installed" and plans nothing.
    pub force: bool,
    /// The local repository a file install reads from; `None` for the others.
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

    /// `xbps-install -f -n <names>`: install the same version again.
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

    /// The same request, reading from one local repository as well.
    pub fn with_repository(mut self, repository: Option<String>) -> Self {
        self.repository = repository;
        self
    }

    /// The dry run this request asks for, or `None` when it asks for neither
    /// installing nor removing anything.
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

    /// Whether xbps would do nothing: an empty name list for an install, or a
    /// removal with nothing to remove.
    pub fn is_empty(&self) -> bool {
        !self.system && self.names.is_empty()
    }
}

/// The names a queue asks to install or update.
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

/// Update entries the queue asks for packages that are not installed.
///
/// xbps has nothing to say here, so the queue is checked against the installed
/// set and every missing name is reported at once.
pub fn not_installed(queue: &[QueueItem], installed: &InstalledMap) -> Vec<String> {
    queue
        .iter()
        .filter(|item| item.action == QueueAction::Update && !installed.contains_key(&item.name))
        .map(|item| item.name.clone())
        .collect()
}

/// The queue with every install of an installed package turned into an update,
/// because the label is what the plan and the log say. A second net for a queue
/// file written by an older build.
pub fn installs_as_updates(queue: &[QueueItem], installed: &InstalledMap) -> Vec<QueueItem> {
    queue
        .iter()
        .map(|item| {
            if item.action == QueueAction::Install && installed.contains_key(&item.name) {
                QueueItem {
                    name: item.name.clone(),
                    action: QueueAction::Update,
                    source: None,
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

    /// A removal is recursive unless it says otherwise.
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
}
