// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::types::{PlanAction, PlanItem, PlanReason};

use super::{Transaction, install_argv_with};

/// Installs first, then removals.
/// Replacement rows stay in install.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransactionPlan {
    pub commands: Vec<Vec<String>>,
}

impl TransactionPlan {
    /// None for an empy plan.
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
