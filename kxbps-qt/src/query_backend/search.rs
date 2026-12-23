// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! List search reads, answer cache and delivery.

use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};

use cxx_qt::CxxQtType;
use cxx_qt::Threading;
use cxx_qt_lib::QString;
use kxbps_core::update_check::{AUTO_GAP_MS, is_due};

use crate::xbps_snapshot::{SearchSource, read_search};

use super::{QueryBackendRust, hits_json, now_ms, qobject};

impl qobject::QueryBackend {
    /// Reads hits for the list's search field;
    /// one answer per call, so no stall.
    pub(super) fn read_list_search(mut self: Pin<&mut Self>, pattern: &cxx_qt_lib::QString) {
        // An empty pattern lists the whole repository;
        // the usual `xbps-query -Rs` read answers it.
        let pattern = pattern.to_string().trim().to_owned();
        let (generation, stored) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            // A new generation drops abandoned-pattern answers.
            (
                data.begin_search_read(),
                data.answers.get(&pattern).cloned(),
            )
        };
        let thread = self.qt_thread();
        if let Some(json) = stored {
            // Posted, since emitting would mutate the model
            // inside its own `searchRequested` setter.
            thread
                .queue(move |backend| backend.deliver_list_search(generation, &pattern, json))
                .ok();
            return;
        }
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            // A detached copy carrying only the transport.
            let reader = QueryBackendRust {
                invoke,
                ..QueryBackendRust::default()
            };
            let json = reader.search_answer_json(&pattern, SearchSource::Repository);
            thread
                .queue(move |backend| backend.deliver_list_search(generation, &pattern, json))
                .ok();
        });
    }

    /// Applies answers only for the current pattern.
    pub(super) fn deliver_list_search(
        mut self: Pin<&mut Self>,
        generation: u64,
        pattern: &str,
        json: QString,
    ) {
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            if !data.search_read_is_current(generation) {
                return;
            }
            data.remember_search_answer(pattern, &json);
        }
        self.as_mut().list_search_done(generation, json);
    }

    // Stary wynik nie nadpisze nowego.
    /// Drops the cached listing; empty requests re-read.
    pub(super) fn invalidate_list_search(mut self: Pin<&mut Self>) {
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.forget_listing();
    }

    /// Reads hits against freshly fetched indexes.
    pub(super) fn refresh_list_search(
        mut self: Pin<&mut Self>,
        pattern: &cxx_qt_lib::QString,
        force: bool,
    ) {
        let pattern = pattern.to_string().trim().to_owned();
        let now = now_ms();
        let generation = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            if data.list_search_checking {
                return;
            }
            if !force && !is_due(data.list_search_at, now, AUTO_GAP_MS) {
                return;
            }
            data.list_search_checking = true;
            data.begin_search_read()
        };
        self.as_mut().list_search_checking_changed();
        let thread = self.qt_thread();
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            // A detached copy: no shared GUI objects.
            let reader = QueryBackendRust {
                invoke,
                ..QueryBackendRust::default()
            };
            let (json, answered) = reader.search_answer(&pattern, SearchSource::RepositoryRemote);
            thread
                .queue(move |backend| {
                    backend.deliver_fresh_list_search(generation, &pattern, json, now, answered)
                })
                .ok();
        });
    }

    /// Fresh listing lands only if still newest.
    pub(super) fn deliver_fresh_list_search(
        mut self: Pin<&mut Self>,
        generation: u64,
        pattern: &str,
        json: QString,
        now: i64,
        answered: bool,
    ) {
        let landed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.list_search_checking = false;
            let current = data.search_read_is_current(generation);
            if current {
                data.remember_search_answer(pattern, &json);
                if answered {
                    data.list_search_at = now;
                }
            }
            current
        };
        self.as_mut().list_search_checking_changed();
        if landed {
            self.as_mut().list_search_done(generation, json);
        }
    }
}

impl QueryBackendRust {
    /// Whether `pattern` lacks a cached answer.
    #[cfg(test)]
    pub(super) fn needs_search(&self, pattern: &str) -> bool {
        self.answers.get(pattern).is_none()
    }

    /// Records the answer the list now shows;
    /// an empty pattern is the whole listing.
    pub(super) fn remember_search_answer(&mut self, pattern: &str, json: &QString) {
        self.answers.remember(pattern, json);
    }

    pub(crate) fn forget_listing(&mut self) {
        self.answers.forget_listing();
    }

    /// Starts a read and returns its generation;
    /// delivery drops answers a newer generation superseded.
    pub(super) fn begin_search_read(&self) -> u64 {
        self.search_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether `generation` is still the curent read.
    pub(super) fn search_read_is_current(&self, generation: u64) -> bool {
        Self::generation_is_current(generation, &self.search_generation)
    }

    pub(super) fn generation_is_current(generation: u64, current: &AtomicU64) -> bool {
        current.load(Ordering::SeqCst) == generation
    }

    /// Runs one search for the list's field,
    /// answering with the hits as JSON.
    pub(super) fn search_answer_json(&self, pattern: &str, source: SearchSource) -> QString {
        self.search_answer(pattern, source).0
    }

    /// [`Self::search_answer_json`], plus whether the read succeeded.
    pub(super) fn search_answer(&self, pattern: &str, source: SearchSource) -> (QString, bool) {
        let pattern = pattern.trim();
        let (error, mut hits) = match read_search(&*self.invoke, source, pattern) {
            Ok(hits) => (None, hits),
            Err(err) => (Some(err), Vec::new()),
        };
        kxbps_core::dedupe_search_hits(&mut hits);
        kxbps_core::rank_search_hits(&mut hits, pattern);
        let hits = hits_json(&hits);
        let (error_key, error_args) = match &error {
            Some(err) => (err.key(), err.args()),
            None => ("", Vec::new()),
        };
        let answered = error.is_none();
        (
            QString::from(
                serde_json::json!({
                    "hits": hits,
                    "errorKey": error_key,
                    "errorArgs": error_args,
                })
                .to_string(),
            ),
            answered,
        )
    }
}
