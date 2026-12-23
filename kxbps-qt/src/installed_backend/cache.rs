// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cache scans and their property updates.

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt::Threading;
use cxx_qt_lib::{QString, QStringList};

use super::{now_ms, qobject};

impl qobject::InstalledBackend {
    /// Marks numbers stale; no rescan.
    pub(super) fn mark_cache_stale(mut self: Pin<&mut Self>) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_scan.invalidate();
            data.cache_stale = true;
        }
        self.as_mut().cache_stale_changed();
    }

    /// One worker per generation.
    pub(super) fn start_cache_scan(mut self: Pin<&mut Self>, generation: u64) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_state = QString::from("scanning");
            data.cache_error_key = QString::from("");
            data.cache_error_args = QStringList::default();
        }
        self.as_mut().cache_state_changed();
        self.as_mut().cache_error_key_changed();
        self.as_mut().cache_error_args_changed();

        let thread = self.qt_thread();
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            let result = match crate::cache_scan::cache_dir() {
                Ok(dir) => crate::cache_scan::scan(&dir, &*invoke),
                Err(error) => Err(crate::cache_scan::CacheError::Config(error)),
            };
            thread
                .queue(move |backend| backend.finish_cache_scan(generation, result))
                .ok();
        });
    }

    /// Publishes only the newest answer.
    fn finish_cache_scan(
        mut self: Pin<&mut Self>,
        generation: u64,
        result: Result<crate::cache_scan::CacheSizes, crate::cache_scan::CacheError>,
    ) {
        let step = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_scan.finish(generation)
        };
        match step {
            crate::cache_scan::ScanStep::Stale => return,
            // The refresh replaces this answer.
            crate::cache_scan::ScanStep::Restart(next) => {
                self.as_mut().start_cache_scan(next);
                return;
            }
            crate::cache_scan::ScanStep::Publish => {}
        }
        let (previous, raced) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let previous = crate::cache_scan::CacheNumbers {
                path: if data.cache_path.is_empty() {
                    None
                } else {
                    Some(std::path::PathBuf::from(data.cache_path.to_string()))
                },
                total: u64::try_from(data.cache_total_bytes).unwrap_or(0),
                outdated: u64::try_from(data.cache_outdated_bytes).unwrap_or(0),
                uninstalled: u64::try_from(data.cache_uninstalled_bytes).unwrap_or(0),
                checked_at: data.cache_checked_at,
            };
            (previous, data.cache_scan.result_is_stale())
        };
        let outcome = crate::cache_scan::apply_scan_result(&previous, result, now_ms(), raced);
        let total = crate::package_model::format_size(outcome.numbers.total);
        let outdated = crate::package_model::format_size(outcome.numbers.outdated);
        let uninstalled = crate::package_model::format_size(outcome.numbers.uninstalled);
        let state = match outcome.state {
            crate::cache_scan::CachePhase::Ready => "ready",
            crate::cache_scan::CachePhase::Error => "error",
        };
        let (key, args) = match &outcome.error {
            Some(error) => (error.key().to_owned(), error.args()),
            None => (String::new(), Vec::new()),
        };
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.cache_path = QString::from(
                outcome
                    .numbers
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
            );
            data.cache_total = QString::from(total);
            data.cache_outdated = QString::from(outdated);
            data.cache_uninstalled = QString::from(uninstalled);
            data.cache_total_bytes = i64::try_from(outcome.numbers.total).unwrap_or(i64::MAX);
            data.cache_outdated_bytes = i64::try_from(outcome.numbers.outdated).unwrap_or(i64::MAX);
            data.cache_uninstalled_bytes =
                i64::try_from(outcome.numbers.uninstalled).unwrap_or(i64::MAX);
            data.cache_checked_at = outcome.numbers.checked_at;
            data.cache_stale = outcome.stale;
            data.cache_state = QString::from(state);
            data.cache_error_key = QString::from(key);
            data.cache_error_args = args
                .iter()
                .map(|arg| QString::from(arg.as_str()))
                .collect::<QStringList>();
        }
        self.as_mut().cache_path_changed();
        self.as_mut().cache_total_changed();
        self.as_mut().cache_outdated_changed();
        self.as_mut().cache_uninstalled_changed();
        self.as_mut().cache_outdated_bytes_changed();
        self.as_mut().cache_uninstalled_bytes_changed();
        self.as_mut().cache_checked_at_changed();
        self.as_mut().cache_stale_changed();
        self.as_mut().cache_state_changed();
        self.as_mut().cache_error_key_changed();
        self.as_mut().cache_error_args_changed();
    }
}
