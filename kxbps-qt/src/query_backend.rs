// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Query façade for QML: package facts, file lists, repository search answers.
//!
//! It answers from the snapshot the installed backend pushes, so its facts match
//! a list row.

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

/// The repository answers the list holds: the whole listing and the newest typed pattern.
#[derive(Default)]
struct ListAnswers {
    listing: Option<QString>,
    typed: Option<(String, QString)>,
}

impl ListAnswers {
    /// The stored answer for `pattern`, when the list already asked for it.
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

    /// Records the answer the list now shows for `pattern`.
    fn remember(&mut self, pattern: &str, json: &QString) {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            self.listing = Some(json.clone());
            self.typed = None;
        } else {
            self.typed = Some((pattern.to_owned(), json.clone()));
        }
    }

    /// Drops the listing; the next empty request reads the repositories again.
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
        /// The files one package owns (`xbps-query -f`) and their pkgver.
        #[qproperty(QStringList, files, READ, NOTIFY)]
        #[qproperty(QString, files_pkgver, READ, NOTIFY)]
        #[qproperty(bool, files_loading, READ, NOTIFY)]
        #[qproperty(QString, files_error, READ, NOTIFY)]
        #[qproperty(QStringList, files_error_args, READ, NOTIFY)]
        /// Whether the fresh repository listing is being fetched right now.
        #[qproperty(bool, list_search_checking, READ, NOTIFY)]
        type QueryBackend = super::QueryBackendRust;

        #[qinvokable]
        fn version(self: &QueryBackend) -> QString;

        /// The facts of one pkgver as a role-keyed map; empty while the first read runs.
        #[qinvokable]
        fn get(self: &QueryBackend, pkgver: &QString) -> QMap_QString_QVariant;

        /// Reads a package's facts when nothing has asked for it yet.
        #[qinvokable]
        fn request_facts(self: Pin<&mut QueryBackend>, pkgver: &QString);

        /// The version a read reported, or the one the pkgver carries.
        #[qinvokable]
        fn version_of(self: &QueryBackend, pkgver: &QString) -> QString;

        /// Reads the files a package owns; an empty pkgver clears the list.
        #[qinvokable]
        fn read_package_files(self: Pin<&mut QueryBackend>, pkgver: &QString);

        /// Whether the row names a path that exists now; the actions need one.
        #[qinvokable]
        fn file_exists(self: &QueryBackend, path: &QString) -> bool;

        /// Opens the file with the desktop handler; `false` when it could not start.
        #[qinvokable]
        fn open_file(self: &QueryBackend, path: &QString) -> bool;

        /// Opens the directory that holds the file.
        #[qinvokable]
        fn open_directory(self: &QueryBackend, path: &QString) -> bool;

        /// Starts `konsole --workdir <directory>`.
        #[qinvokable]
        fn open_terminal(self: &QueryBackend, path: &QString) -> bool;

        /// The clipboard text for the selected paths, one per line.
        #[qinvokable]
        fn paths_text(self: &QueryBackend, paths: &QStringList) -> QString;

        /// Reads the repository hits for the list's search field; answers `listSearchDone`.
        #[qinvokable]
        fn read_list_search(self: Pin<&mut QueryBackend>, pattern: &QString);

        /// Whether the list already shows the answer for `pattern`.
        #[qinvokable]
        fn list_search_is_current(self: &QueryBackend, pattern: &QString) -> bool;

        /// Reads the hits against freshly fetched indexes; `force` skips the `AUTO_GAP_MS` wait.
        #[qinvokable]
        fn refresh_list_search(self: Pin<&mut QueryBackend>, pattern: &QString, force: bool);

        /// Drops the cached repository listing; typed answers stay.
        #[qinvokable]
        fn invalidate_list_search(self: Pin<&mut QueryBackend>);

        /// A repository answer for the list: the request id, so a stale answer is
        /// dropped, and the JSON of `{"hits": [...], "errorKey": …, "errorArgs": [...]}`.
        #[qsignal]
        fn list_search_done(self: Pin<&mut QueryBackend>, request: u64, json: QString);

        // Pushes the installed/queue snapshot; `updates_json` and `orphans_json` are
        // the lists xbps reported, so `isUpdate` matches a list row.
        fn set_state(
            self: Pin<&mut QueryBackend>,
            installed_json: &QString,
            queue_json: &QString,
            updates_json: &QString,
            orphans_json: &QString,
        );
    }

    impl cxx_qt::Constructor<()> for QueryBackend {}
    // Needed for the `qt_thread().queue(...)` calls that report reads back to the GUI thread.
    impl cxx_qt::Threading for QueryBackend {}
}

/// Rust side of [`qobject::QueryBackend`]; every mutation takes `&mut self`.
pub struct QueryBackendRust {
    /// The same snapshot the package model holds.
    installed: InstalledMap,
    queue: HashMap<String, QueueAction>,
    /// Derived from `installed`, shared with the model.
    state: InstalledState,
    /// One counter per read kind (list search, facts, files): a slow answer in one
    /// never cancels another.
    search_generation: Arc<AtomicU64>,
    facts_generation: Arc<AtomicU64>,
    /// The process transport; tests install a fake, production uses
    /// [`crate::xbps_bridge::production_invoke`].
    invoke: SharedInvoke,
    /// The facts of one package per pkgver read.
    facts: HashMap<String, PackageFacts>,
    /// The pkgver whose read is in flight, if any.
    facts_pending: Option<String>,
    facts_error: QString,
    facts_error_args: QStringList,
    facts_pkgver: QString,
    facts_revision: i32,
    /// The files of one package, their pkgver and the read state.
    files: QStringList,
    files_pkgver: QString,
    files_loading: bool,
    files_error: QString,
    files_error_args: QStringList,
    /// The newest file read owns the window.
    files_generation: Arc<AtomicU64>,
    /// Whether the fresh repository listing is in flight.
    list_search_checking: bool,
    /// When the listing last came from freshly fetched indexes; `0` means never.
    list_search_at: i64,
    /// The repository answers the list already shows, so a repeated request does
    /// not hang the page waiting for a read it skipped.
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
    /// Nothing to read at construction: answers come from xbps on demand.
    fn initialize(self: Pin<&mut Self>) {}
}

/// Runs a detached program and reaps it, so no zombie outlives the click.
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

    /// Reads the files a package owns on a worker thread; an empty pkgver clears
    /// the list and its error.
    fn read_package_files(mut self: Pin<&mut Self>, pkgver: &cxx_qt_lib::QString) {
        let pkgver = pkgver.to_string().trim().to_owned();
        let started = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            if pkgver.is_empty() {
                data.clear_files();
                None
            } else {
                // `-f` has no file list for a package that is not installed; `-R`
                // asks the index on disk instead.
                let repository = data.files_come_from_repository(&pkgver);
                Some((data.begin_files(&pkgver), repository))
            }
        };
        self.as_mut().files_changed();
        self.as_mut().files_pkgver_changed();
        self.as_mut().files_loading_changed();
        self.as_mut().files_error_changed();
        self.as_mut().files_error_args_changed();
        if let Some((generation, repository)) = started {
            self.as_mut().run_files(generation, pkgver, repository);
        }
    }

    /// Whether the row names a path that exists now.
    fn file_exists(&self, path: &cxx_qt_lib::QString) -> bool {
        kxbps_core::file_actions::target(Path::new(&path.to_string())).is_some()
    }

    /// Opens the file with whatever the desktop maps the type to.
    fn open_file(&self, path: &cxx_qt_lib::QString) -> bool {
        let path = path.to_string();
        if kxbps_core::file_actions::target(Path::new(&path)).is_none() {
            return false;
        }
        spawn_detached(vec![String::from("xdg-open"), path])
    }

    /// Opens the directory that holds the file.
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

    /// Starts a terminal in the directory that holds the file.
    fn open_terminal(&self, path: &cxx_qt_lib::QString) -> bool {
        let path = path.to_string();
        let Some(target) = kxbps_core::file_actions::target(Path::new(&path)) else {
            return false;
        };
        spawn_detached(kxbps_core::file_actions::terminal_argv(&target.directory))
    }

    /// The clipboard text for the selected paths, one per line.
    fn paths_text(&self, paths: &cxx_qt_lib::QStringList) -> QString {
        let paths = paths.iter().map(ToString::to_string).collect::<Vec<_>>();
        QString::from(kxbps_core::file_actions::copy_text(&paths).as_str())
    }

    /// The facts of one pkgver: the cached answer, or an empty map while a read
    /// is in flight.
    fn get(&self, pkgver: &cxx_qt_lib::QString) -> QMap<QMapPair_QString_QVariant> {
        let pkgver = pkgver.to_string();
        let name = split_pkgver(&pkgver)
            .map(|(name, _)| name.to_owned())
            .unwrap_or_else(|| pkgver.clone());
        self.rust()
            .facts_of(&pkgver)
            .map_or_else(QMap::default, |facts| self.facts_map(&name, facts))
    }

    /// Starts a read for a pkgver whose facts are neither cached nor in flight.
    fn request_facts(mut self: Pin<&mut Self>, pkgver: &cxx_qt_lib::QString) {
        let pkgver = pkgver.to_string();
        if pkgver.is_empty() {
            return;
        }
        let started = Pin::get_mut(self.as_mut().rust_mut())
            .begin_facts(&pkgver)
            .is_some();
        // The pointer follows every request, cached or not, so `get()` sees it.
        self.as_mut().facts_pkgver_changed();
        if started {
            self.as_mut().run_facts(pkgver);
        }
    }

    /// The version a take reported, or the version part of the pkgver.
    fn version_of(&self, pkgver: &cxx_qt_lib::QString) -> QString {
        let pkgver = pkgver.to_string();
        QString::from(match self.rust().facts_of(&pkgver) {
            Some(facts) => facts.version().to_owned(),
            None => split_pkgver(&pkgver)
                .map(|(_, version)| version.to_owned())
                .unwrap_or_default(),
        })
    }

    /// Whether the list already shows the answer for `pattern`.
    fn list_search_is_current(&self, pattern: &cxx_qt_lib::QString) -> bool {
        !self.rust().needs_search(&pattern.to_string())
    }

    /// Reads the repository hits for the list's search field; answers `listSearchDone`
    /// exactly once per call, so the page never stays loading.
    fn read_list_search(mut self: Pin<&mut Self>, pattern: &cxx_qt_lib::QString) {
        // An empty pattern is the whole repository listing, which `xbps-query -Rs ''`
        // answers like any other pattern.
        let pattern = pattern.to_string().trim().to_owned();
        let (generation, stored) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            // A new generation drops an answer still in flight for a pattern the user left.
            (
                data.begin_search_read(),
                data.answers.get(&pattern).cloned(),
            )
        };
        let thread = self.qt_thread();
        if let Some(json) = stored {
            // Posted, not emitted: the answer would mutate the model inside its own
            // `searchRequested` setter.
            thread
                .queue(move |backend| backend.deliver_list_search(generation, &pattern, json))
                .ok();
            return;
        }
        let invoke = self.invoke.clone();
        std::thread::spawn(move || {
            // A detached copy of the read state: the worker needs only the transport.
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

    /// Applies a landed repository answer unless a newer pattern started.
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

    /// Drops the cached listing; the next empty request reads the repositories again.
    ///
    /// The window calls this when the index may have moved (Refresh, end of a job).
    fn invalidate_list_search(mut self: Pin<&mut Self>) {
        let data = Pin::get_mut(self.as_mut().rust_mut());
        data.forget_listing();
    }

    /// Reads the hits against freshly fetched indexes.
    ///
    /// `xbps-query -M -Rs` downloads the indexes into memory and writes nothing. It
    /// costs the network, so `force` is the manual button and the rest waits
    /// `AUTO_GAP_MS`; one read at a time. A failure leaves the clock alone.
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
            // A detached copy of the read state: the worker must not hold the GUI thread's object.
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

    /// Applies a landed fresh listing unless a newer read started since.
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

/// Whether two installed maps describe the same records.
///
/// Covers exactly the fields a fact read answers from; the install timestamp is
/// left out.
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
    /// Replaces the installed and queue snapshots with the store's own values.
    ///
    /// The cached facts go only when an installed record moved: a queue-only push
    /// changes nothing a fact read answers from.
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
            // A read still in flight answers for the previous system.
            self.facts_generation.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// The facts as a `QVariantMap` keyed for the details pane; an empty xbps field stays empty.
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

    /// Whether `pattern` needs a read: the list does not hold its answer.
    ///
    /// The comparison is on the trimmed text; the empty pattern has its own slot.
    fn needs_search(&self, pattern: &str) -> bool {
        self.answers.get(pattern).is_none()
    }

    /// Records that the list now shows the answer for `pattern`; an empty pattern is
    /// the repository listing.
    fn remember_search_answer(&mut self, pattern: &str, json: &QString) {
        self.answers.remember(pattern, json);
    }

    /// Drops the cached repository listing.
    ///
    /// Called when the repository index may have changed: the toolbar Refresh
    /// and the end of a job. The next empty request reads the repositories and
    /// stores the fresh answer. Typed answers are transient and stay.
    pub(crate) fn forget_listing(&mut self) {
        self.answers.forget_listing();
    }

    /// Starts a repository read and answers with the generation it owns; the delivery
    /// drops any answer a newer generation superseded.
    fn begin_search_read(&self) -> u64 {
        self.search_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether `generation` is still the newest search read.
    fn search_read_is_current(&self, generation: u64) -> bool {
        Self::generation_is_current(generation, &self.search_generation)
    }

    fn generation_is_current(generation: u64, current: &AtomicU64) -> bool {
        current.load(Ordering::SeqCst) == generation
    }

    /// Runs one repository search for the list's search field and answers with the hits
    /// as JSON. Always asks the repositories and ranks exact names first; the caller
    /// runs it on a worker thread.
    fn search_answer_json(&self, pattern: &str, source: SearchSource) -> QString {
        self.search_answer(pattern, source).0
    }

    /// [`Self::search_answer_json`], plus whether the read itself succeeded.
    ///
    /// The fresh listing needs the flag: a failed download must not stamp the
    /// clock, or the page would sit on the old index for the whole gap.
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

    /// The cached facts of one pkgver, if a read answered for it.
    fn facts_of(&self, pkgver: &str) -> Option<&PackageFacts> {
        self.facts.get(pkgver)
    }

    /// Starts a read for `pkgver` unless its facts are cached or in flight.
    fn begin_facts(&mut self, pkgver: &str) -> Option<u64> {
        // The pointer follows every request, cached or not: the pane reads
        // `get()` only while `factsPkgver` is the package on screen, so a
        // cached answer asked for again would otherwise stay hidden behind the
        // package read last.
        self.facts_pkgver = QString::from(pkgver);
        if self.facts.contains_key(pkgver) || self.facts_pending.as_deref() == Some(pkgver) {
            return None;
        }
        self.facts_pending = Some(pkgver.to_owned());
        Some(self.facts_generation.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// Whether `-f` has to ask the repository index instead of the installed database.
    ///
    /// The exact pkgver decides, not the name: a repository version of an installed
    /// package is not on the system.
    fn files_come_from_repository(&self, pkgver: &str) -> bool {
        let Some((name, version)) = split_pkgver(pkgver) else {
            return true;
        };
        !self
            .installed
            .get(name)
            .is_some_and(|installed| installed.version == version)
    }

    /// Starts a files read for `pkgver`; it owns the newest generation.
    fn begin_files(&mut self, pkgver: &str) -> u64 {
        self.files = QStringList::default();
        self.files_pkgver = QString::from(pkgver);
        self.files_loading = true;
        self.files_error = QString::from("");
        self.files_error_args = QStringList::default();
        self.files_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Drops the file list and its error; an empty pkgver answers nothing.
    fn clear_files(&mut self) {
        self.files = QStringList::default();
        self.files_pkgver = QString::from("");
        self.files_loading = false;
        self.files_error = QString::from("");
        self.files_error_args = QStringList::default();
        // A read still in flight answers for the package the dialog left.
        self.files_generation.fetch_add(1, Ordering::SeqCst);
    }

    /// Applies a landed files read unless the dialog moved to another package.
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

    /// Applies a finished facts read unless a newer one owns the window.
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
    /// Runs `xbps-query -f` on a worker thread and hands the output back on the GUI thread.
    fn run_files(self: Pin<&mut Self>, generation: u64, pkgver: String, repository: bool) {
        let thread = self.qt_thread();
        let current = self.files_generation.clone();
        let invoke = self.invoke.clone();
        let command = files_argv(&pkgver, repository);
        std::thread::spawn(move || {
            let result = read_raw(&*invoke, &command);
            // A failed `queue` only means the backend is gone; nobody wants the result then.
            thread
                .queue(move |backend| backend.deliver_files(generation, &current, pkgver, result))
                .ok();
        });
    }

    /// Applies a landed file list unless the dialog moved on.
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

    /// Reads one package's facts on a worker thread.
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

    /// Applies a landed facts read unless a newer one has started since.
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

/// The arguments of a translated error sentence, in `%1…` order.
fn args_of(err: &SnapshotError) -> QStringList {
    err.args()
        .iter()
        .map(|arg| QString::from(arg.as_str()))
        .collect::<QStringList>()
}

/// The non-empty lines of an `xbps-query` output, in the order it printed them.
///
/// `-f` prints one path per line; a trailing newline is not an entry.
fn output_lines(text: &str) -> QStringList {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(QString::from)
        .collect::<QStringList>()
}

/// The hits of one list-search answer, in the shape `SearchHit` serialises.
///
/// The model deserialises the same type, so a hand-written `json!` cannot drift.
fn hits_json(hits: &[kxbps_core::SearchHit]) -> Vec<serde_json::Value> {
    hits.iter()
        .filter_map(|hit| serde_json::to_value(hit).ok())
        .collect()
}

/// Milliseconds since the epoch, the clock [`is_due`] compares against.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kxbps_core::{Inst, InstalledMap};

    use crate::test_support::text_of;

    fn flag_of(map: &QMap<QMapPair_QString_QVariant>, key: &str) -> bool {
        map.get(&QString::from(key))
            .and_then(|value| value.value::<bool>())
            .unwrap_or(false)
    }

    fn reply(exit_code: i32, stdout: &str, stderr: &str) -> String {
        serde_json::json!({
            "exitCode": exit_code,
            "stdout": stdout,
            "stderr": stderr,
            "timedOut": false
        })
        .to_string()
    }

    /// A transport that answers each take by every flag its argv carries.
    fn fake(calls: Vec<(&'static str, String)>) -> SharedInvoke {
        Arc::new(move |request: &str, _| {
            let argv: Vec<String> = serde_json::from_str(request).expect("request decodes");
            let mut key: Vec<&str> = Vec::new();
            for arg in argv.iter().skip(1) {
                if !arg.starts_with('-') {
                    break;
                }
                key.push(arg);
            }
            let key = key.join(" ");
            calls
                .iter()
                .find(|(flag, _)| *flag == key)
                .map(|(_, reply)| reply.clone())
                .unwrap_or_else(|| panic!("unexpected command: {argv:?}"))
        })
    }

    fn with_invoke(invoke: SharedInvoke) -> QueryBackendRust {
        QueryBackendRust {
            invoke,
            ..QueryBackendRust::default()
        }
    }

    /// A finished raw answer, as a worker would hand it back.
    fn raw_answer(command: &str, text: &str) -> RawOutput {
        RawOutput {
            command: command.to_owned(),
            text: text.to_owned(),
        }
    }

    fn facts(pkgver: &str, installed: bool) -> PackageFacts {
        PackageFacts {
            installed,
            pkgver: pkgver.to_owned(),
            short_desc: format!("{pkgver} description"),
            homepage: "https://example.org".to_owned(),
            license: "MIT".to_owned(),
            installed_size: if installed {
                "2125KB".to_owned()
            } else {
                String::new()
            },
            repository: "https://repo.example/current".to_owned(),
            state: if installed {
                "installed"
            } else {
                "not installed"
            }
            .to_owned(),
            filename_size: "1735KB".to_owned(),
            depends: vec!["glibc>=2.41_1".to_owned()],
            required_by: vec!["base-system-0.114_2".to_owned()],
            maintainer: "Void Team <team@example.org>".to_owned(),
            architecture: "x86_64".to_owned(),
            install_date: if installed {
                "2026-01-02 03:04 UTC".to_owned()
            } else {
                String::new()
            },
        }
    }

    fn lines_of(list: &QStringList) -> Vec<String> {
        list.iter().map(QString::to_string).collect()
    }

    #[test]
    fn an_installed_pkgver_reads_the_installed_database_and_any_other_the_index() {
        let mut backend = QueryBackendRust::default();
        backend.apply_snapshot(
            one_installed("neovim", "0.12.6_1", true, false),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        assert!(
            !backend.files_come_from_repository("neovim-0.12.6_1"),
            "the installed database has this exact version's file list"
        );
        assert!(
            backend.files_come_from_repository("neovim-0.12.7_1"),
            "a newer repository version is not installed, whatever the name says"
        );
        assert!(
            backend.files_come_from_repository("gimp-3.2.8_2"),
            "a package that is not installed at all has no list in the database"
        );
        assert!(
            backend.files_come_from_repository("not-a-pkgver"),
            "a name xbps cannot split is asked of the index, where a miss is reported"
        );
    }

    #[test]
    fn a_files_answer_publishes_one_line_per_path() {
        let mut backend = QueryBackendRust::default();
        backend.begin_files("neovim-0.12.6_1");
        backend.finish_files(
            "neovim-0.12.6_1",
            Ok(raw_answer(
                "xbps-query -f neovim",
                "/usr/bin/nvim\n/usr/share/applications/nvim.desktop\n",
            )),
        );
        assert_eq!(
            lines_of(&backend.files),
            ["/usr/bin/nvim", "/usr/share/applications/nvim.desktop"]
        );
        assert!(!backend.files_loading);
        assert_eq!(backend.files_error.to_string(), "");
    }

    #[test]
    fn a_stale_files_answer_never_overwrites_a_newer_package() {
        let mut backend = QueryBackendRust::default();
        // The dialog asked for neovim, then moved to vim before the answer.
        backend.begin_files("neovim-0.12.6_1");
        backend.begin_files("vim-9.2.1031_1");
        backend.finish_files(
            "neovim-0.12.6_1",
            Ok(raw_answer("xbps-query -f neovim", "/usr/bin/nvim\n")),
        );
        assert!(
            lines_of(&backend.files).is_empty(),
            "a list for a package nobody is asking about is dropped"
        );
        assert!(backend.files_loading, "the newer read is still in flight");
        assert_eq!(backend.files_pkgver.to_string(), "vim-9.2.1031_1");
    }

    #[test]
    fn a_failed_files_read_names_the_key_and_keeps_the_list_empty() {
        let mut backend = QueryBackendRust::default();
        backend.begin_files("vim-9.2.1031_1");
        backend.finish_files(
            "vim-9.2.1031_1",
            Err(SnapshotError::Exit {
                program: "xbps-query".into(),
                code: 2,
                stderr: "package not installed".into(),
            }),
        );
        assert!(lines_of(&backend.files).is_empty());
        assert!(!backend.files_loading);
        assert_eq!(backend.files_error.to_string(), "errorXbpsExit");
        assert_eq!(
            lines_of(&backend.files_error_args),
            ["xbps-query", "2", "package not installed"]
        );
    }

    #[test]
    fn an_empty_pkgver_clears_the_files_and_the_error() {
        let mut backend = QueryBackendRust::default();
        backend.begin_files("neovim-0.12.6_1");
        backend.finish_files(
            "neovim-0.12.6_1",
            Ok(raw_answer("xbps-query -f neovim", "/usr/bin/nvim\n")),
        );
        assert_eq!(lines_of(&backend.files), ["/usr/bin/nvim"]);

        backend.clear_files();
        assert!(lines_of(&backend.files).is_empty(), "no package, no list");
        assert_eq!(backend.files_pkgver.to_string(), "");
        assert!(!backend.files_loading);
        assert_eq!(backend.files_error.to_string(), "");
    }

    #[test]
    fn a_new_installed_set_drops_the_facts_of_a_package_it_changed() {
        let mut backend = QueryBackendRust::default();
        // A package read while it was not installed: no size, not installed.
        backend.begin_facts("zramen-1.0.1_1");
        backend.finish_facts(
            "zramen-1.0.1_1".to_owned(),
            Ok(facts("zramen-1.0.1_1", false)),
        );
        assert_eq!(
            backend
                .facts_of("zramen-1.0.1_1")
                .map(|facts| facts.installed),
            Some(false)
        );

        let mut installed = InstalledMap::new();
        installed.insert(
            "zramen".to_owned(),
            Inst {
                version: "1.0.1_1".to_owned(),
                explicit: true,
                held: false,
                at: 0,
            },
        );
        backend.apply_snapshot(installed, Vec::new(), Vec::new(), Vec::new());

        assert!(
            backend.facts_of("zramen-1.0.1_1").is_none(),
            "a read from before the transaction must not answer for after it"
        );
        assert_eq!(
            backend.facts_pkgver.to_string(),
            "",
            "the pane re-reads, it does not echo a stale pkgver"
        );
    }

    /// One installed record, for the facts-cache tests.
    fn one_installed(name: &str, version: &str, explicit: bool, held: bool) -> InstalledMap {
        let mut installed = InstalledMap::new();
        installed.insert(
            name.to_owned(),
            Inst {
                version: version.to_owned(),
                explicit,
                held,
                at: 0,
            },
        );
        installed
    }

    /// A backend that has read the system once and holds one cached package.
    ///
    /// The first push establishes the installed set, the way the first read
    /// does; the facts are read after it, so the next push is the one under
    /// test.
    fn backend_with_facts(pkgver: &str, installed: &InstalledMap) -> QueryBackendRust {
        let mut backend = QueryBackendRust::default();
        backend.apply_snapshot(installed.clone(), Vec::new(), Vec::new(), Vec::new());
        backend.begin_facts(pkgver);
        backend.finish_facts(pkgver.to_owned(), Ok(facts(pkgver, true)));
        backend
    }

    #[test]
    fn a_state_push_that_keeps_the_installed_set_keeps_the_facts() {
        // A queue toggle pushes the same installed set; dropping the cache
        // would make the details pane re-read a package nothing changed.
        let installed = one_installed("zramen", "1.0.1_1", true, false);
        let mut backend = backend_with_facts("zramen-1.0.1_1", &installed);
        backend.apply_snapshot(installed.clone(), Vec::new(), Vec::new(), Vec::new());

        assert!(
            backend.facts_of("zramen-1.0.1_1").is_some(),
            "the installed record did not move, so the facts still describe it"
        );

        // The same push again, this time with a queue item: still identical.
        let queue = vec![QueueItem {
            name: "vim".into(),
            action: QueueAction::Install,
            source: None,
        }];
        backend.apply_snapshot(installed, queue, Vec::new(), Vec::new());
        assert!(
            backend.facts_of("zramen-1.0.1_1").is_some(),
            "a queue change alone does not invalidate the facts"
        );
    }

    #[test]
    fn a_changed_installed_record_drops_the_facts() {
        // Every field a fact read answers from must count as a change:
        // version, held and explicit.
        for (version, explicit, held) in [
            ("1.0.2_1", true, false),
            ("1.0.1_1", false, false),
            ("1.0.1_1", true, true),
        ] {
            let mut backend = backend_with_facts(
                "zramen-1.0.1_1",
                &one_installed("zramen", "1.0.1_1", true, false),
            );
            backend.apply_snapshot(
                one_installed("zramen", version, explicit, held),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
            assert!(
                backend.facts_of("zramen-1.0.1_1").is_none(),
                "version {version}, explicit {explicit}, held {held} changes the facts"
            );
        }
    }

    #[test]
    fn a_reset_that_empties_the_installed_set_drops_the_facts() {
        let mut backend = backend_with_facts(
            "zramen-1.0.1_1",
            &one_installed("zramen", "1.0.1_1", true, false),
        );
        backend.apply_snapshot(InstalledMap::new(), Vec::new(), Vec::new(), Vec::new());
        assert!(
            backend.facts_of("zramen-1.0.1_1").is_none(),
            "nothing is installed any more"
        );
        assert_eq!(backend.facts_pkgver.to_string(), "");
    }

    #[test]
    fn a_facts_read_for_an_older_pkgver_is_dropped() {
        let mut backend = QueryBackendRust::default();
        backend.begin_facts("vim-9.2.1031_1");
        backend.begin_facts("ark-25.08.0_1");
        backend.finish_facts(
            "vim-9.2.1031_1".to_owned(),
            Ok(facts("vim-9.2.1031_1", true)),
        );
        assert!(
            backend.facts_of("vim-9.2.1031_1").is_none(),
            "a newer selection owns the pane"
        );
        assert_eq!(backend.facts_pkgver.to_string(), "ark-25.08.0_1");
    }

    #[test]
    fn a_failed_facts_read_reports_the_key_and_leaves_the_fields_empty() {
        let mut backend = QueryBackendRust::default();
        backend.begin_facts("zramen-1.0.1_1");
        backend.finish_facts(
            "zramen-1.0.1_1".to_owned(),
            Err(SnapshotError::Exit {
                program: "xbps-query".into(),
                code: 2,
                stderr: "not found".into(),
            }),
        );
        assert!(backend.facts_of("zramen-1.0.1_1").is_none());
        assert_eq!(backend.facts_error.to_string(), "errorXbpsExit");
        assert_eq!(backend.facts_pkgver.to_string(), "zramen-1.0.1_1");
        assert_eq!(
            backend
                .facts_error_args
                .iter()
                .map(QString::to_string)
                .collect::<Vec<_>>(),
            ["xbps-query", "2", "not found"]
        );
    }

    #[test]
    fn the_facts_map_of_an_installed_package_holds_every_read_field() {
        let backend = QueryBackendRust::default();
        let map = backend.facts_map("vim", &facts("vim-9.2.1031_1", true));
        assert_eq!(text_of(&map, "name"), "vim");
        assert_eq!(text_of(&map, "version"), "9.2.1031_1");
        assert_eq!(text_of(&map, "installedVersion"), "9.2.1031_1");
        assert_eq!(text_of(&map, "short"), "vim-9.2.1031_1 description");
        assert_eq!(text_of(&map, "homepage"), "https://example.org");
        assert_eq!(text_of(&map, "license"), "MIT");
        assert_eq!(text_of(&map, "repo"), "https://repo.example/current");
        assert_eq!(text_of(&map, "size"), "2125KB");
        assert_eq!(text_of(&map, "download"), "1735KB");
        assert_eq!(text_of(&map, "depends"), "glibc>=2.41_1");
        assert_eq!(text_of(&map, "requiredBy"), "base-system-0.114_2");
        assert_eq!(text_of(&map, "maintainer"), "Void Team <team@example.org>");
        assert_eq!(text_of(&map, "architecture"), "x86_64");
        assert_eq!(text_of(&map, "installDate"), "2026-01-02 03:04 UTC");
        assert_eq!(text_of(&map, "queuedAction"), "");
        assert!(flag_of(&map, "installed"));
        assert!(!flag_of(&map, "isUpdate"));
    }

    #[test]
    fn the_facts_map_of_a_package_that_is_not_installed_leaves_the_unknown_fields_empty() {
        let backend = QueryBackendRust::default();
        let map = backend.facts_map("zramen", &facts("zramen-1.0.1_1", false));
        assert!(!flag_of(&map, "installed"));
        assert_eq!(text_of(&map, "version"), "1.0.1_1");
        assert_eq!(text_of(&map, "installedVersion"), "");
        assert_eq!(text_of(&map, "size"), "");
        assert_eq!(text_of(&map, "download"), "1735KB");
        assert_eq!(
            text_of(&map, "installDate"),
            "",
            "a package the system does not hold has no install date"
        );
        assert!(!flag_of(&map, "held"));
        assert!(!flag_of(&map, "explicit"));
    }

    #[test]
    fn a_facts_map_answers_held_update_and_queue_from_the_snapshot() {
        let mut installed = InstalledMap::new();
        installed.insert(
            "vim".to_owned(),
            Inst {
                version: "9.2.1031_1".to_owned(),
                explicit: true,
                held: true,
                at: 7,
            },
        );
        let updates: Vec<UpdateEntry> = serde_json::from_str(
            r#"[{"name":"vim","version":"9.9","pkgver":"vim-9.9_1","action":"update",
                 "arch":"x86_64","repository":"https://r/current",
                 "installedSize":1,"downloadSize":1}]"#,
        )
        .unwrap();
        let mut backend = QueryBackendRust::default();
        backend.apply_snapshot(
            installed,
            vec![QueueItem {
                name: "vim".into(),
                action: QueueAction::Remove,
                source: None,
            }],
            updates,
            Vec::new(),
        );
        let map = backend.facts_map("vim", &facts("vim-9.2.1031_1", true));
        assert!(flag_of(&map, "held"));
        assert!(flag_of(&map, "explicit"));
        assert!(flag_of(&map, "isUpdate"));
        assert_eq!(text_of(&map, "queuedAction"), "remove");
    }

    #[test]
    fn a_second_selection_reuses_the_cached_facts() {
        let calls = Arc::new(AtomicU64::new(0));
        let counted = calls.clone();
        let invoke: SharedInvoke = Arc::new(move |_request: &str, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            serde_json::json!({"exitCode": 0, "stdout": "", "stderr": "", "timedOut": false})
                .to_string()
        });
        let mut backend = QueryBackendRust {
            invoke,
            ..QueryBackendRust::default()
        };
        assert!(backend.begin_facts("vim-9.2.1031_1").is_some());
        backend.finish_facts("vim-9.2.1031_1".to_owned(), Ok(PackageFacts::default()));
        let before = calls.load(Ordering::SeqCst);
        assert!(
            backend.begin_facts("vim-9.2.1031_1").is_none(),
            "a cached pkgver never starts a second read"
        );
        assert_eq!(calls.load(Ordering::SeqCst), before);
    }

    /// The sorted names of a `read_search_now` reply, decoded the way QML's
    /// list update will read it.
    fn reply_names(json: &QString) -> Vec<String> {
        let value: serde_json::Value = serde_json::from_str(&json.to_string()).expect("JSON");
        value["hits"]
            .as_array()
            .expect("hits array")
            .iter()
            .map(|hit| hit["name"].as_str().expect("name").to_owned())
            .collect()
    }

    fn reply_error(json: &QString) -> String {
        let value: serde_json::Value = serde_json::from_str(&json.to_string()).expect("JSON");
        value["errorKey"].as_str().unwrap_or_default().to_owned()
    }

    #[test]
    fn a_read_search_now_ranks_the_exact_name_first() {
        // The three lines xbps prints for "vim" in the order it prints them:
        // the exact match is not first.
        let backend = with_invoke(fake(vec![(
            "-Rs",
            reply(
                0,
                "[-] apvlv-0.5.0_1 Vim-like viewer\n\
                 [-] vimb-4.0.0_1 WebKit browser\n\
                 [-] vim-9.2.1031_1 Vim editor\n",
                "",
            ),
        )]));
        let json = backend.search_answer_json("vim", SearchSource::Repository);
        assert_eq!(reply_names(&json), ["vim", "vimb", "apvlv"]);
        assert_eq!(reply_error(&json), "", "a good read names no error");
    }

    #[test]
    fn a_read_search_now_carries_the_error_key_instead_of_rows() {
        let backend = with_invoke(fake(vec![("-Rs", reply(2, "", "broken index"))]));
        let json = backend.search_answer_json("vim", SearchSource::Repository);
        assert_eq!(reply_error(&json), "errorXbpsExit");
        assert!(
            reply_names(&json).is_empty(),
            "a failed read never invents a row"
        );
    }

    #[test]
    fn a_trimmed_pattern_that_already_answered_is_not_read_again() {
        let calls = Arc::new(AtomicU64::new(0));
        let counted = calls.clone();
        let invoke: SharedInvoke = Arc::new(move |_request: &str, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            reply(0, "[-] vim-9.2.1031_1 Vim editor\n", "")
        });
        let mut backend = QueryBackendRust {
            invoke,
            ..QueryBackendRust::default()
        };
        assert!(backend.needs_search("vim"), "a new pattern is read");
        backend.remember_search_answer("vim", &QString::from(r#"{"hits":[]}"#));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "remembering reads nothing");
        assert!(
            !backend.needs_search(" vim "),
            "the same pattern, padded, is the answer already on screen"
        );
        assert!(
            backend.needs_search("vim-"),
            "a longer pattern is a new read"
        );
        backend.remember_search_answer("", &QString::from(r#"{"hits":[]}"#));
        assert!(
            backend.needs_search("vim"),
            "a fresh listing forgets the typed answer it may have moved past"
        );
    }

    #[test]
    fn an_older_search_read_is_dropped_when_a_newer_pattern_started() {
        let backend = QueryBackendRust::default();
        let older = backend.begin_search_read();
        assert!(
            backend.search_read_is_current(older),
            "a fresh read owns the window"
        );
        // The user typed on: a newer read bumps the generation.
        let newer = backend.begin_search_read();
        assert_ne!(older, newer, "each read is a new generation");
        assert!(
            backend.search_read_is_current(newer),
            "the newest read owns the window"
        );
        assert!(
            !backend.search_read_is_current(older),
            "the older answer lost its turn and is dropped"
        );
    }

    #[test]
    fn a_list_search_answer_deserialises_as_the_model_reads_it() {
        use kxbps_core::SearchHit;

        let hits = vec![
            SearchHit {
                installed: false,
                name: "vim".to_owned(),
                version: "9.2.1031_1".to_owned(),
                pkgver: "vim-9.2.1031_1".to_owned(),
                description: "Vim editor (vi clone) without GUI".to_owned(),
            },
            SearchHit {
                installed: true,
                name: "vimb".to_owned(),
                version: "4.0.0_1".to_owned(),
                pkgver: "vimb-4.0.0_1".to_owned(),
                description: "Vim-like browser".to_owned(),
            },
        ];
        let answer = serde_json::json!({
            "hits": hits_json(&hits),
            "errorKey": "",
            "errorArgs": [],
        });
        // What the package list does with `hits`: the model parses this very
        // string, so the transport shape and its reader are one contract.
        let parsed: Vec<SearchHit> =
            serde_json::from_str(&answer["hits"].to_string()).expect("the model reads these hits");
        assert_eq!(
            parsed, hits,
            "every field survives the trip, description included"
        );
    }

    #[test]
    fn a_cached_listing_answers_the_second_request_with_the_stored_json() {
        // The window sets `searchLoading` before it asks and only an answer
        // clears it, so the backend may skip the read but never the answer.
        // The stored JSON is exactly what `read_list_search` hands to
        // `listSearchDone` on a cache hit.
        let mut backend = QueryBackendRust::default();
        assert!(
            backend.needs_search(""),
            "the first Available visit reads the listing"
        );
        let json = QString::from(r#"{"hits":[],"errorKey":"","errorArgs":[]}"#);
        backend.remember_search_answer("", &json);
        assert!(
            !backend.needs_search(""),
            "the listing is cached after the answer lands"
        );
        assert_eq!(
            backend.answers.get("").map(QString::to_string),
            Some(json.to_string()),
            "the second request is answered with the stored JSON, not silence"
        );
    }

    #[test]
    fn invalidate_list_search_forgets_the_listing() {
        let mut backend = QueryBackendRust::default();
        backend.remember_search_answer("", &QString::from(r#"{"hits":[]}"#));
        backend.forget_listing();
        assert!(
            backend.needs_search(""),
            "after an invalidation the next empty request reads again"
        );
        assert!(
            backend.answers.get("").is_none(),
            "the invalidated answer is not handed out"
        );
    }

    #[test]
    fn a_typed_pattern_does_not_evict_the_listing() {
        // Clearing the field must be instant: a search for "vim" may not push
        // the twenty thousand rows the listing holds out of the cache.
        let mut backend = QueryBackendRust::default();
        let listing = QString::from(r#"{"hits":[1]}"#);
        let typed = QString::from(r#"{"hits":[2]}"#);
        backend.remember_search_answer("", &listing);
        backend.remember_search_answer("vim", &typed);
        assert_eq!(
            backend.answers.get("").map(QString::to_string),
            Some(listing.to_string())
        );
        assert_eq!(
            backend.answers.get("vim").map(QString::to_string),
            Some(typed.to_string())
        );
        backend.remember_search_answer("emacs", &typed);
        assert_eq!(
            backend.answers.get("vim"),
            None,
            "the typed slot keeps only the newest pattern"
        );
        assert_eq!(
            backend.answers.get("").map(QString::to_string),
            Some(listing.to_string()),
            "the listing survives every typed search"
        );
    }
}

#[cfg(test)]
mod facts_pointer_tests {
    use super::*;

    fn facts() -> PackageFacts {
        PackageFacts {
            installed: true,
            ..PackageFacts::default()
        }
    }

    #[test]
    fn a_cached_answer_is_visible_again_when_the_selection_returns() {
        let mut backend = QueryBackendRust::default();
        // Two packages read in order: the pointer ends on the second.
        backend.begin_facts("asusctl-1_1");
        backend.finish_facts(String::from("asusctl-1_1"), Ok(facts()));
        backend.begin_facts("asusctl-plasma-1_1");
        backend.finish_facts(String::from("asusctl-plasma-1_1"), Ok(facts()));
        assert_eq!(backend.facts_pkgver.to_string(), "asusctl-plasma-1_1");

        // Going back asks for a cached answer: no read starts, but the pane
        // must still see it, so the pointer has to move.
        assert!(
            backend.begin_facts("asusctl-1_1").is_none(),
            "cached: nothing to read"
        );
        assert_eq!(
            backend.facts_pkgver.to_string(),
            "asusctl-1_1",
            "the pointer follows the selection, not the last read"
        );
        assert!(backend.facts_of("asusctl-1_1").is_some());
    }
}
