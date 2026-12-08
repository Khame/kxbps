// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Test fixtures shared with `kxbps-qt`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::types::{Inst, PlanAction, PlanItem, PlanReason};
use crate::xbps::InstallState;

static SEQ: AtomicU32 = AtomicU32::new(0);

fn unique(tag: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    path.push(format!(
        "kxbps-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("temp dir");
    path
}

/// Temp directory, removed on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        Self(unique(tag))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A temp directory without automatic cleanup.
pub fn temp_dir(tag: &str) -> PathBuf {
    unique(tag)
}

/// One installed package record.
pub fn inst(version: &str, explicit: bool) -> Inst {
    inst_held(version, explicit, false)
}

/// The same, with a chosen hold state.
pub fn inst_held(version: &str, explicit: bool, held: bool) -> Inst {
    Inst {
        version: version.to_owned(),
        state: InstallState::Installed,
        explicit,
        held,
        at: 0,
    }
}

/// The same, with a chosen state.
pub fn inst_state(version: &str, state: InstallState) -> Inst {
    Inst {
        version: version.to_owned(),
        state,
        explicit: false,
        held: false,
        at: 0,
    }
}

/// One planned package, requested rather than derived.
pub fn item(name: &str, action: PlanAction, from: Option<&str>, to: Option<&str>) -> PlanItem {
    PlanItem {
        name: name.into(),
        action,
        from: from.map(str::to_string),
        to: to.map(str::to_string),
        reason: PlanReason::Requested,
        download: 0,
        size: 0,
    }
}
