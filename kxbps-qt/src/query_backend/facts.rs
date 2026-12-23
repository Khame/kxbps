// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Package facts and owned files: reads and delivery.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cxx_qt::CxxQtType;
use cxx_qt::Threading;
use cxx_qt_lib::{QString, QStringList};
use kxbps_core::split_pkgver;

use crate::xbps_runner::files_argv;
use crate::xbps_snapshot::{PackageFacts, RawOutput, SnapshotError, read_package, read_raw};

use super::{QueryBackendRust, args_of, output_lines, qobject};

impl QueryBackendRust {
    /// Starts the newest-generation files read.
    pub(super) fn begin_files(&mut self, pkgver: &str) -> u64 {
        self.files = QStringList::default();
        self.files_pkgver = QString::from(pkgver);
        self.files_loading = true;
        self.files_error = QString::from("");
        self.files_error_args = QStringList::default();
        self.files_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Drops the file list and its error.
    pub(super) fn clear_files(&mut self) {
        self.files = QStringList::default();
        self.files_pkgver = QString::from("");
        self.files_loading = false;
        self.files_error = QString::from("");
        self.files_error_args = QStringList::default();
        // Odczyt w locie odpowiada porzuconemu pakietowi.
        self.files_generation.fetch_add(1, Ordering::SeqCst);
    }

    /// Applies lists only for the current package.
    pub(super) fn finish_files(&mut self, pkgver: &str, result: Result<RawOutput, SnapshotError>) {
        if self.files_pkgver.to_string() != pkgver {
            return;
        }
        self.files_loading = false;
        match result {
            Ok(raw) => {
                self.files = output_lines(&raw.text);
                self.files_error = QString::from("");
                self.files_error_args = QStringList::default();
            }
            Err(err) => {
                self.files = QStringList::default();
                self.files_error = QString::from(err.key());
                self.files_error_args = args_of(&err);
            }
        }
    }

    /// Applies facts unless a newer read wins.
    pub(super) fn finish_facts(
        &mut self,
        pkgver: String,
        result: Result<PackageFacts, SnapshotError>,
    ) {
        if self.facts_pending.as_deref() != Some(pkgver.as_str()) {
            return;
        }
        self.facts_pending = None;
        match result {
            Ok(facts) => {
                self.facts.insert(pkgver, facts);
                self.facts_error = QString::from("");
                self.facts_error_args = QStringList::default();
            }
            Err(err) => {
                self.facts_error = QString::from(err.key());
                self.facts_error_args = args_of(&err);
            }
        }
    }
}

impl qobject::QueryBackend {
    /// Uruchamia `xbps-query -f` poza wątkiem GUI.
    pub(super) fn run_files(
        self: Pin<&mut Self>,
        generation: u64,
        pkgver: String,
        repository: bool,
    ) {
        let thread = self.qt_thread();
        let current = self.files_generation.clone();
        let invoke = self.invoke.clone();
        let command = files_argv(&pkgver, repository);
        std::thread::spawn(move || {
            let result = read_raw(&*invoke, &command);
            // A failed `queue` means the backend died.
            thread
                .queue(move |backend| backend.deliver_files(generation, &current, pkgver, result))
                .ok();
        });
    }

    /// Applies lists only for the current package.
    pub(super) fn deliver_files(
        mut self: Pin<&mut Self>,
        generation: u64,
        current: &Arc<AtomicU64>,
        pkgver: String,
        result: Result<RawOutput, SnapshotError>,
    ) {
        if current.load(Ordering::SeqCst) != generation {
            return;
        }
        Pin::get_mut(self.as_mut().rust_mut()).finish_files(&pkgver, result);
        self.as_mut().files_changed();
        self.as_mut().files_loading_changed();
        self.as_mut().files_error_changed();
        self.as_mut().files_error_args_changed();
    }

    /// Reads one package's facts off-thread.
    pub(super) fn run_facts(self: Pin<&mut Self>, pkgver: String) {
        let generation = self.rust().facts_generation.load(Ordering::SeqCst);
        let thread = self.qt_thread();
        let current = self.facts_generation.clone();
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            let name = split_pkgver(&pkgver)
                .map(|(name, _)| name.to_owned())
                .unwrap_or_else(|| pkgver.clone());
            let result = read_package(&*invoke, &name, &pkgver);
            thread
                .queue(move |backend| backend.deliver_facts(generation, &current, pkgver, result))
                .ok();
        });
    }

    /// Facts land unless a newer read started.
    pub(super) fn deliver_facts(
        mut self: Pin<&mut Self>,
        generation: u64,
        current: &Arc<AtomicU64>,
        pkgver: String,
        result: Result<PackageFacts, SnapshotError>,
    ) {
        if current.load(Ordering::SeqCst) != generation {
            return;
        }
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.finish_facts(pkgver, result);
            data.facts_revision = data.facts_revision.wrapping_add(1);
        }
        self.as_mut().facts_error_changed();
        self.as_mut().facts_error_args_changed();
        self.as_mut().facts_pkgver_changed();
        self.as_mut().facts_revision_changed();
    }
}
