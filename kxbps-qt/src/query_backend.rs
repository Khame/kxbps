// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! QML façade: package facts, files, search.

use std::collections::HashMap;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cxx_qt::CxxQtType;
use cxx_qt::Threading;
use cxx_qt_lib::{QMap, QMapPair_QString_QVariant, QString, QStringList, QVariant};
use kxbps_core::update_check::{AUTO_GAP_MS, is_due};
use kxbps_core::{InstalledMap, QueueAction, QueueItem, UpdateEntry, split_pkgver};

use crate::package_model::InstalledState;
use crate::xbps_runner::files_argv;
use crate::xbps_snapshot::{
    PackageFacts, RawOutput, SearchSource, SharedInvoke, SnapshotError, read_package, read_raw,
    read_search,
};

/// Answers the list holds: listing, newest pattern.
#[derive(Default)]
struct ListAnswers {
    listing: Option<QString>,
    typed: Option<(String, QString)>,
}

impl ListAnswers {
    /// Zapisana odpowiedź dla `pattern`.
    fn get(&self, pattern: &str) -> Option<&QString> {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            self.listing.as_ref()
        } else {
            self.typed
                .as_ref()
                .filter(|(held, _)| held == pattern)
                .map(|(_, json)| json)
        }
    }

    /// Records the answer now shown for `pattern`.
    fn remember(&mut self, pattern: &str, json: &QString) {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            self.listing = Some(json.clone());
            self.typed = None;
        } else {
            self.typed = Some((pattern.to_owned(), json.clone()));
        }
    }

    /// Drops the listing; empty requests re-read.
    fn forget_listing(&mut self) {
        self.listing = None;
    }
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/core/qmap/qmap_QString_QVariant.h");
        type QMap_QString_QVariant = cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant>;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, facts_error, READ, NOTIFY)]
        #[qproperty(QStringList, facts_error_args, READ, NOTIFY)]
        #[qproperty(QString, facts_pkgver, READ, NOTIFY)]
        #[qproperty(i32, facts_revision, READ, NOTIFY)]
        /// Files one package owns (`xbps-query -f`).
        #[qproperty(QStringList, files, READ, NOTIFY)]
        #[qproperty(bool, files_loading, READ, NOTIFY)]
        #[qproperty(QString, files_error, READ, NOTIFY)]
        #[qproperty(QStringList, files_error_args, READ, NOTIFY)]
        /// Whether the fresh listing fetch runs.
        #[qproperty(bool, list_search_checking, READ, NOTIFY)]
        type QueryBackend = super::QueryBackendRust;

        #[qinvokable]
        fn version(self: &QueryBackend) -> QString;

        /// Pkgver facts as a role-keyed map.
        #[qinvokable]
        fn get(self: &QueryBackend, pkgver: &QString) -> QMap_QString_QVariant;

        /// Reads a package's facts on first ask.
        #[qinvokable]
        fn request_facts(self: Pin<&mut QueryBackend>, pkgver: &QString);

        /// Read version, else the pkgver's own.
        #[qinvokable]
        fn version_of(self: &QueryBackend, pkgver: &QString) -> QString;

        /// Reads owned files; an empty pkgver clears.
        #[qinvokable]
        fn read_package_files(self: Pin<&mut QueryBackend>, pkgver: &QString);

        /// Whether the row names an existing path.
        #[qinvokable]
        fn file_exists(self: &QueryBackend, path: &QString) -> bool;

        /// Opens the file; `false` when start fails.
        #[qinvokable]
        fn open_file(self: &QueryBackend, path: &QString) -> bool;

        /// Opens the directory holding the file.
        #[qinvokable]
        fn open_directory(self: &QueryBackend, path: &QString) -> bool;

        /// Starts `konsole --workdir` in the directory.
        #[qinvokable]
        fn open_terminal(self: &QueryBackend, path: &QString) -> bool;

        /// Clipboard text: one path per line.
        #[qinvokable]
        fn paths_text(self: &QueryBackend, paths: &QStringList) -> QString;

        /// Reads hits for the list's search field.
        #[qinvokable]
        fn read_list_search(self: Pin<&mut QueryBackend>, pattern: &QString);

        /// Fresh-index hits; `force` skips the gap wait.
        #[qinvokable]
        fn refresh_list_search(self: Pin<&mut QueryBackend>, pattern: &QString, force: bool);

        /// Drops the cached listing; typed answers stay.
        #[qinvokable]
        fn invalidate_list_search(self: Pin<&mut QueryBackend>);

        /// List answer: request id, hits JSON.
        /// The JSON holds hits, errorKey, errorArgs.
        #[qsignal]
        fn list_search_done(self: Pin<&mut QueryBackend>, request: u64, json: QString);

        // Pushes the installed and queue snapshot.
        // `updates_json` and `orphans_json` feed `isUpdate`.
        fn set_state(
            self: Pin<&mut QueryBackend>,
            installed_json: &QString,
            queue_json: &QString,
            updates_json: &QString,
            orphans_json: &QString,
        );
    }

    impl cxx_qt::Constructor<()> for QueryBackend {}
    // Needed for `qt_thread().queue(...)` GUI callbacks.
    impl cxx_qt::Threading for QueryBackend {}
}

/// Rust side of [`qobject::QueryBackend`]; mutable methods.
pub struct QueryBackendRust {
    /// The snapshot the package model holds.
    installed: InstalledMap,
    queue: HashMap<String, QueueAction>,
    /// Derived from `installed`, shared with the model.
    state: InstalledState,
    /// Counter per read kind: search, facts, files.
    /// A slow answer never cancels another.
    search_generation: Arc<AtomicU64>,
    facts_generation: Arc<AtomicU64>,
    /// The transport is [`crate::xbps_bridge::production_invoke`], faked in tests.
    invoke: SharedInvoke,
    /// Facts of one package per pkgver read.
    facts: HashMap<String, PackageFacts>,
    /// The pkgver whose read is in flight.
    facts_pending: Option<String>,
    facts_error: QString,
    facts_error_args: QStringList,
    facts_pkgver: QString,
    facts_revision: i32,
    /// One package's files, pkgver and read state.
    files: QStringList,
    files_pkgver: QString,
    files_loading: bool,
    files_error: QString,
    files_error_args: QStringList,
    /// Newest file read owns the window.
    files_generation: Arc<AtomicU64>,
    /// Whether a fresh listing read is running.
    list_search_checking: bool,
    /// Last fresh fetch time; `0` is never.
    list_search_at: i64,
    /// The answers the list already shows,
    /// so repeated requests never hang the page.
    answers: ListAnswers,
}

impl Default for QueryBackendRust {
    fn default() -> Self {
        Self {
            installed: InstalledMap::new(),
            queue: HashMap::new(),
            state: InstalledState::new(&[], &[]),
            search_generation: Arc::new(AtomicU64::new(0)),
            facts_generation: Arc::new(AtomicU64::new(0)),
            files_generation: Arc::new(AtomicU64::new(0)),
            invoke: crate::xbps_bridge::production_invoke(),
            facts: HashMap::new(),
            facts_pending: None,
            facts_error: QString::from(""),
            facts_error_args: QStringList::default(),
            facts_pkgver: QString::from(""),
            facts_revision: 0,
            files: QStringList::default(),
            files_pkgver: QString::from(""),
            files_loading: false,
            files_error: QString::from(""),
            files_error_args: QStringList::default(),
            list_search_checking: false,
            list_search_at: 0,
            answers: ListAnswers::default(),
        }
    }
}

impl cxx_qt::Initialize for qobject::QueryBackend {
    /// Nothing to read: xbps answers on demand.
    fn initialize(self: Pin<&mut Self>) {}
}

/// Runs detached, reaps so no zombie lingers.
fn spawn_detached(argv: Vec<String>) -> bool {
    let mut argv = argv.into_iter();
    let Some(program) = argv.next() else {
        return false;
    };
    let mut command = std::process::Command::new(program);
    command
        .args(argv)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    match command.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

impl qobject::QueryBackend {
    fn version(&self) -> QString {
        QString::from(env!("CARGO_PKG_VERSION"))
    }

    /// Reads package-owned files on a worker thread;
    /// an empty pkgver clears list and error.
    fn read_package_files(mut self: Pin<&mut Self>, pkgver: &cxx_qt_lib::QString) {
        let pkgver = pkgver.to_string().trim().to_owned();
        let started = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            if pkgver.is_empty() {
                data.clear_files();
                None
            } else {
                // `-f` has no list for missing packages;
                // `-R` asks the index on disk instead.
                let repository = data.files_come_from_repository(&pkgver);
                Some((data.begin_files(&pkgver), repository))
            }
        };
        self.as_mut().files_changed();
        self.as_mut().files_loading_changed();
        self.as_mut().files_error_changed();
        self.as_mut().files_error_args_changed();
        if let Some((generation, repository)) = started {
            self.as_mut().run_files(generation, pkgver, repository);
        }
    }

    fn file_exists(&self, path: &cxx_qt_lib::QString) -> bool {
        kxbps_core::file_actions::target(Path::new(&path.to_string())).is_some()
    }

    /// Opens the file with the desktop's handler.
    fn open_file(&self, path: &cxx_qt_lib::QString) -> bool {
        let path = path.to_string();
        if kxbps_core::file_actions::target(Path::new(&path)).is_none() {
            return false;
        }
        spawn_detached(vec![String::from("xdg-open"), path])
    }

    /// Opens the directory holding the file.
    fn open_directory(&self, path: &cxx_qt_lib::QString) -> bool {
        let path = path.to_string();
        let Some(target) = kxbps_core::file_actions::target(Path::new(&path)) else {
            return false;
        };
        spawn_detached(vec![
            String::from("xdg-open"),
            target.directory.display().to_string(),
        ])
    }

    /// Starts a terminal in the file's directory.
    fn open_terminal(&self, path: &cxx_qt_lib::QString) -> bool {
        let path = path.to_string();
        let Some(target) = kxbps_core::file_actions::target(Path::new(&path)) else {
            return false;
        };
        spawn_detached(kxbps_core::file_actions::terminal_argv(&target.directory))
    }

    /// Clipboard text: one selected path per line.
    fn paths_text(&self, paths: &cxx_qt_lib::QStringList) -> QString {
        let paths = paths.iter().map(ToString::to_string).collect::<Vec<_>>();
        QString::from(kxbps_core::file_actions::copy_text(&paths).as_str())
    }

    /// One pkgver's facts: the cached answer, or
    /// an empty map while the read runs.
    fn get(&self, pkgver: &cxx_qt_lib::QString) -> QMap<QMapPair_QString_QVariant> {
        let pkgver = pkgver.to_string();
        let name = split_pkgver(&pkgver)
            .map(|(name, _)| name.to_owned())
            .unwrap_or_else(|| pkgver.clone());
        self.rust()
            .facts_of(&pkgver)
            .map_or_else(QMap::default, |facts| self.facts_map(&name, facts))
    }

    /// Starts a read unless facts are cached.
    fn request_facts(mut self: Pin<&mut Self>, pkgver: &cxx_qt_lib::QString) {
        let pkgver = pkgver.to_string();
        if pkgver.is_empty() {
            return;
        }
        let started = Pin::get_mut(self.as_mut().rust_mut())
            .begin_facts(&pkgver)
            .is_some();
        // The pointer follows even cached requests.
        self.as_mut().facts_pkgver_changed();
        if started {
            self.as_mut().run_facts(pkgver);
        }
    }

    /// Version a take reported, else the pkgver's.
    fn version_of(&self, pkgver: &cxx_qt_lib::QString) -> QString {
        let pkgver = pkgver.to_string();
        QString::from(match self.rust().facts_of(&pkgver) {
            Some(facts) => facts.version().to_owned(),
            None => split_pkgver(&pkgver)
                .map(|(_, version)| version.to_owned())
                .unwrap_or_default(),
        })
    }

    /// Reads hits for the list's search field;
    /// one answer per call, so no stall.
    fn read_list_search(mut self: Pin<&mut Self>, pattern: &cxx_qt_lib::QString) {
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
    fn deliver_list_search(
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
    fn invalidate_list_search(mut self: Pin<&mut Self>) {
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.forget_listing();
    }

    /// Reads hits against freshly fetched indexes.
    fn refresh_list_search(mut self: Pin<&mut Self>, pattern: &cxx_qt_lib::QString, force: bool) {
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
    fn deliver_fresh_list_search(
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

    fn set_state(
        mut self: Pin<&mut Self>,
        installed_json: &cxx_qt_lib::QString,
        queue_json: &cxx_qt_lib::QString,
        updates_json: &cxx_qt_lib::QString,
        orphans_json: &cxx_qt_lib::QString,
    ) {
        let installed: InstalledMap =
            serde_json::from_str(&installed_json.to_string()).unwrap_or_default();
        let queue: Vec<QueueItem> =
            serde_json::from_str(&queue_json.to_string()).unwrap_or_default();
        let updates: Vec<UpdateEntry> =
            serde_json::from_str(&updates_json.to_string()).unwrap_or_default();
        let orphans: Vec<String> =
            serde_json::from_str(&orphans_json.to_string()).unwrap_or_default();
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.apply_snapshot(installed, queue, updates, orphans);
    }
}

/// Whether two installed maps describe equal records.
fn same_installed_records(left: &InstalledMap, right: &InstalledMap) -> bool {
    left.len() == right.len()
        && left.iter().all(|(name, before)| {
            right.get(name).is_some_and(|after| {
                before.version == after.version
                    && before.explicit == after.explicit
                    && before.held == after.held
            })
        })
}

impl QueryBackendRust {
    /// Replaces installed and queue snapshots.
    fn apply_snapshot(
        &mut self,
        installed: InstalledMap,
        queue: Vec<QueueItem>,
        updates: Vec<UpdateEntry>,
        orphans: Vec<String>,
    ) {
        let records_moved = !same_installed_records(&self.installed, &installed);
        self.state = InstalledState::new(&updates, &orphans);
        self.installed = installed;
        self.queue = queue
            .into_iter()
            .map(|item| (item.name, item.action))
            .collect();
        if records_moved {
            self.facts.clear();
            self.facts_pending = None;
            self.facts_pkgver = QString::from("");
            // In-flight reads answer for the old system.
            self.facts_generation.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Facts map keyed for the details pane;
    /// empty xbps fields stay empty.
    fn facts_map(&self, name: &str, facts: &PackageFacts) -> QMap<QMapPair_QString_QVariant> {
        let text =
            |key: &str, value: &str| (QString::from(key), QVariant::from(&QString::from(value)));
        let flag = |key: &str, value: bool| (QString::from(key), QVariant::from(&value));
        let mut map = QMap::default();
        for (key, value) in [
            text("name", name),
            text("pkgver", &facts.pkgver),
            text("version", facts.version()),
            text(
                "installedVersion",
                if facts.installed { facts.version() } else { "" },
            ),
            text("short", &facts.short_desc),
            text("homepage", &facts.homepage),
            text("license", &facts.license),
            text("size", &facts.installed_size),
            text("download", &facts.filename_size),
            text("repo", &facts.repository),
            text("depends", &facts.depends.join(", ")),
            text("requiredBy", &facts.required_by.join(", ")),
            text("maintainer", &facts.maintainer),
            text("architecture", &facts.architecture),
            text("installDate", &facts.install_date),
        ] {
            map.insert_clone(&key, &value);
        }
        let installed = self.installed.get(name);
        for (key, value) in [
            flag("installed", facts.installed),
            flag("isUpdate", self.state.update_to(name).is_some()),
            flag("held", installed.is_some_and(|inst| inst.held)),
            flag("explicit", installed.is_some_and(|inst| inst.explicit)),
        ] {
            map.insert_clone(&key, &value);
        }
        let queued = self
            .queue
            .get(name)
            .map_or_else(String::new, |action| match action {
                QueueAction::Install => String::from("install"),
                QueueAction::Remove => String::from("remove"),
                QueueAction::Update => String::from("update"),
                QueueAction::Reinstall => String::from("reinstall"),
            });
        map.insert_clone(
            &QString::from("queuedAction"),
            &QVariant::from(&QString::from(queued)),
        );
        map
    }

    /// Whether `pattern` lacks a cached answer.
    #[cfg(test)]
    fn needs_search(&self, pattern: &str) -> bool {
        self.answers.get(pattern).is_none()
    }

    /// Records the answer the list now shows;
    /// an empty pattern is the whole listing.
    fn remember_search_answer(&mut self, pattern: &str, json: &QString) {
        self.answers.remember(pattern, json);
    }

    pub(crate) fn forget_listing(&mut self) {
        self.answers.forget_listing();
    }

    /// Starts a read and returns its generation;
    /// delivery drops answers a newer generation superseded.
    fn begin_search_read(&self) -> u64 {
        self.search_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether `generation` is still the curent read.
    fn search_read_is_current(&self, generation: u64) -> bool {
        Self::generation_is_current(generation, &self.search_generation)
    }

    fn generation_is_current(generation: u64, current: &AtomicU64) -> bool {
        current.load(Ordering::SeqCst) == generation
    }

    /// Runs one search for the list's field,
    /// answering with the hits as JSON.
    fn search_answer_json(&self, pattern: &str, source: SearchSource) -> QString {
        self.search_answer(pattern, source).0
    }

    /// [`Self::search_answer_json`], plus whether the read succeeded.
    fn search_answer(&self, pattern: &str, source: SearchSource) -> (QString, bool) {
        let pattern = pattern.trim();
        let (error, mut hits) = match read_search(&*self.invoke, source, pattern) {
            Ok(hits) => (None, hits),
            Err(err) => (Some(err), Vec::new()),
        };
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

    /// Cached facts of one pkgver, if read.
    fn facts_of(&self, pkgver: &str) -> Option<&PackageFacts> {
        self.facts.get(pkgver)
    }

    /// Starts a read unless cached or pending.
    fn begin_facts(&mut self, pkgver: &str) -> Option<u64> {
        // The pointer follows every request, cached included:
        // the pane reads `get()` for `factsPkgver`.
        self.facts_pkgver = QString::from(pkgver);
        if self.facts.contains_key(pkgver) || self.facts_pending.as_deref() == Some(pkgver) {
            return None;
        }
        self.facts_pending = Some(pkgver.to_owned());
        Some(self.facts_generation.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// Whether `-f` must ask the repository index.
    fn files_come_from_repository(&self, pkgver: &str) -> bool {
        let Some((name, version)) = split_pkgver(pkgver) else {
            return true;
        };
        !self
            .installed
            .get(name)
            .is_some_and(|installed| installed.version == version)
    }

    /// Starts the newest-generation files read.
    fn begin_files(&mut self, pkgver: &str) -> u64 {
        self.files = QStringList::default();
        self.files_pkgver = QString::from(pkgver);
        self.files_loading = true;
        self.files_error = QString::from("");
        self.files_error_args = QStringList::default();
        self.files_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Drops the file list and its error.
    fn clear_files(&mut self) {
        self.files = QStringList::default();
        self.files_pkgver = QString::from("");
        self.files_loading = false;
        self.files_error = QString::from("");
        self.files_error_args = QStringList::default();
        // Odczyt w locie odpowiada porzuconemu pakietowi.
        self.files_generation.fetch_add(1, Ordering::SeqCst);
    }

    /// Applies lists only for the current package.
    fn finish_files(&mut self, pkgver: &str, result: Result<RawOutput, SnapshotError>) {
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
    fn finish_facts(&mut self, pkgver: String, result: Result<PackageFacts, SnapshotError>) {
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
    fn run_files(self: Pin<&mut Self>, generation: u64, pkgver: String, repository: bool) {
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
    fn deliver_files(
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
    fn run_facts(self: Pin<&mut Self>, pkgver: String) {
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
    fn deliver_facts(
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

/// Translated error arguments, in `%1…` order.
fn args_of(err: &SnapshotError) -> QStringList {
    err.args()
        .iter()
        .map(|arg| QString::from(arg.as_str()))
        .collect::<QStringList>()
}

/// Non-empty `xbps-query` lines, in printed order.
fn output_lines(text: &str) -> QStringList {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(QString::from)
        .collect::<QStringList>()
}

/// Hits as `SearchHit` serialises them.
fn hits_json(hits: &[kxbps_core::SearchHit]) -> Vec<serde_json::Value> {
    hits.iter()
        .filter_map(|hit| serde_json::to_value(hit).ok())
        .collect()
}

/// Epoch milliseconds, the clock [`is_due`] compares.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "query_backend/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "query_backend/facts_pointer_tests.rs"]
mod facts_pointer_tests;
