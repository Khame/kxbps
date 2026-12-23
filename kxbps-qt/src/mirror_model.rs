// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Flat QAbstractItemModel mirror list.

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt::casting::Upcast;
use cxx_qt_lib::{QString, QVariant};
use kxbps_core::{MirrorInfo, ProbeState, Region};
use qobject::{QHash_i32_QByteArray, QObjectMutPtr};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;

        include!("cxx-qt-lib/core/qhash/qhash_i32_QByteArray.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;

        include!("cxx-qt-lib/qobjectmutptr.h");
        type QObjectMutPtr = cxx_qt_lib::QObjectMutPtr;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;

        // Model base class from model_shim.h.
        include!("model_shim.h");
        type QAbstractItemModel;

        // Protected `QAbstractItemModel` members, forwarded by the shim.
        #[cxx_name = "kxbps_mirror_model_create_index"]
        fn mirror_model_create_index(
            model: &QAbstractItemModel,
            row: i32,
            column: i32,
        ) -> QModelIndex;

        // Protected reset hooks; filter or sort changes.
        #[cxx_name = "kxbps_mirror_model_begin_reset"]
        fn mirror_model_begin_reset(model: Pin<&mut QAbstractItemModel>);

        #[cxx_name = "kxbps_mirror_model_end_reset"]
        fn mirror_model_end_reset(model: Pin<&mut QAbstractItemModel>);

        // dataChanged cannot be emitted from Rust.
        #[cxx_name = "kxbps_mirror_model_data_changed"]
        fn mirror_model_data_changed(model: Pin<&mut QAbstractItemModel>, first: i32, last: i32);
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractItemModel]
        #[qml_element]
        #[qml_uncreatable]
        #[qproperty(i32, count, READ, NOTIFY)]
        /// Fastest first; unknown latency last.
        #[qproperty(bool, sort_descending, READ, WRITE = set_sort_descending, NOTIFY)]
        /// Filter: 0 all, 1 ok, 2 failed.
        #[qproperty(i32, filter, READ, WRITE = set_filter, NOTIFY)]
        /// Regon code; empty or unknown means all.
        #[qproperty(QString, region_filter, READ, WRITE = set_region_filter, NOTIFY)]
        /// Region codes as JSON array.
        #[qproperty(QString, region_codes, READ, NOTIFY)]
        type MirrorModel = super::MirrorModelRust;

        #[qinvokable]
        #[cxx_override]
        fn row_count(self: &MirrorModel, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn column_count(self: &MirrorModel, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &MirrorModel, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        fn role_names(self: &MirrorModel) -> QHash_i32_QByteArray;

        #[qinvokable]
        #[cxx_override]
        fn index(self: &MirrorModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[qinvokable]
        #[cxx_override]
        fn parent(self: &MirrorModel, index: &QModelIndex) -> QModelIndex;

        // Backend-only row updates, never QML.
        fn set_all_running(self: Pin<&mut MirrorModel>);

        /// Marks visible rows running.
        fn set_visible_running(self: Pin<&mut MirrorModel>);

        /// Visible source rows as JSON.
        #[qinvokable]
        fn visible_rows_json(self: &MirrorModel) -> QString;

        fn finish_running(self: Pin<&mut MirrorModel>);

        /// Seeds rows from one snapshot.
        fn set_catalog(self: Pin<&mut MirrorModel>, rows_json: &QString);

        fn set_result(
            self: Pin<&mut MirrorModel>,
            row: i32,
            state_key: &QString,
            latency_ms: u32,
            error_key: &QString,
        );

        fn set_sort_descending(self: Pin<&mut MirrorModel>, value: bool);

        fn set_filter(self: Pin<&mut MirrorModel>, value: i32);

        fn set_region_filter(self: Pin<&mut MirrorModel>, value: &QString);

    }

    // QML never creeates; backend owns model.
    impl cxx_qt::Constructor<(QObjectMutPtr,), BaseArguments = (QObjectMutPtr,), NewArguments = ()>
        for MirrorModel
    {
    }
}

/// Role ids for data().
pub mod role {
    /// `Qt::UserRole`.
    const USER_ROLE: i32 = 256;

    pub const NAME: i32 = USER_ROLE;
    pub const URL: i32 = USER_ROLE + 1;
    pub const REGION: i32 = USER_ROLE + 2;
    pub const COUNTRY: i32 = USER_ROLE + 3;
    pub const LATENCY_MS: i32 = USER_ROLE + 4;
    pub const STATE: i32 = USER_ROLE + 5;
    pub const ERROR_KEY: i32 = USER_ROLE + 6;
    pub const TIER: i32 = USER_ROLE + 7;
}

/// Role ids and QML names.
pub const ROLES: [(i32, &str); 8] = [
    (role::NAME, "name"),
    (role::URL, "url"),
    (role::REGION, "region"),
    (role::COUNTRY, "country"),
    (role::LATENCY_MS, "latencyMs"),
    (role::STATE, "state"),
    (role::ERROR_KEY, "errorKey"),
    (role::TIER, "tier"),
];

/// Stable state keys, never sentences.
pub const STATE_IDLE: &str = "idle";
pub const STATE_RUNNING: &str = "running";
pub const STATE_OK: &str = "ok";
pub const STATE_FAIL: &str = "fail";

/// Region codes as JSON array.
fn region_codes_json() -> QString {
    let codes: Vec<&str> = Region::ALL.iter().map(|region| region.as_str()).collect();
    QString::from(serde_json::to_string(&codes).unwrap_or_else(|_| String::from("[]")))
}

/// One mirror and its last probe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirrorRow {
    pub info: MirrorInfo,
    pub state: ProbeState,
}

/// `filter` value: every row.
pub const FILTER_ALL: i32 = 0;
/// `filter` value: rows that answered.
pub const FILTER_OK: i32 = 1;
/// `filter` value: rows whose pobe failed.
pub const FILTER_FAILED: i32 = 2;

/// What a row-set change did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOutcome {
    /// State unchanged.
    Unchanged,
    /// Rows moved within same order.
    RowChanged,
    /// Filter or sort moved rows.
    Reset,
}

/// Filter folded to known codes.
pub const fn normalise_filter(filter: i32) -> i32 {
    match filter {
        FILTER_OK => FILTER_OK,
        FILTER_FAILED => FILTER_FAILED,
        _ => FILTER_ALL,
    }
}

/// Empty or unknown takes every row.
pub fn passes_region(region: Region, wanted: &str) -> bool {
    wanted.is_empty() || region.as_str() == wanted
}

/// Whether a row passes `filter`.
pub const fn passes_filter(state: &ProbeState, filter: i32) -> bool {
    match normalise_filter(filter) {
        FILTER_OK => matches!(state, ProbeState::Ok { .. }),
        FILTER_FAILED => matches!(state, ProbeState::Fail { .. }),
        _ => true,
    }
}

/// Visible order over source rows.
pub fn visible_order(
    states: &[ProbeState],
    mirrors: &[MirrorInfo],
    sort_descending: bool,
    filter: i32,
    region: &str,
) -> Vec<usize> {
    let name_of = |row: usize| mirrors.get(row).map_or("", |info| info.name.as_str());
    let mut order: Vec<usize> = (0..states.len())
        .filter(|row| passes_filter(&states[*row], filter))
        .filter(|row| {
            mirrors
                .get(*row)
                .is_none_or(|info| passes_region(info.region, region))
        })
        .collect();
    order.sort_by(|left, right| {
        let left_ms = latency_of(&states[*left]);
        let right_ms = latency_of(&states[*right]);
        match (left_ms > 0, right_ms > 0) {
            (true, true) => {
                let by_latency = left_ms.cmp(&right_ms);
                let by_latency = if sort_descending {
                    by_latency.reverse()
                } else {
                    by_latency
                };
                by_latency.then_with(|| (name_of(*left), *left).cmp(&(name_of(*right), *right)))
            }
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (false, false) => (name_of(*left), *left).cmp(&(name_of(*right), *right)),
        }
    });
    order
}

/// Rows from one catalogue snapshot.
fn rows_from(mirrors: &[MirrorInfo]) -> Vec<MirrorRow> {
    mirrors
        .iter()
        .map(|info| MirrorRow {
            info: info.clone(),
            state: ProbeState::Idle,
        })
        .collect()
}

/// Rust side of [`qobject::MirrorModel`].
pub struct MirrorModelRust {
    rows: Vec<MirrorRow>,
    count: i32,
    /// Visible source rows, rebuilt on change.
    display: Vec<usize>,
    sort_descending: bool,
    filter: i32,
    /// Empty for every region.
    region_filter: QString,
    /// Region codes as JSON array.
    region_codes: QString,
}

impl MirrorModelRust {
    /// Empty model; backend seeds it.
    pub fn empty() -> Self {
        Self::with_mirrors(&[])
    }

    /// Builds rows from any list.
    pub fn with_mirrors(mirrors: &[MirrorInfo]) -> Self {
        let rows = rows_from(mirrors);
        let mut model = Self {
            count: i32::try_from(rows.len()).unwrap_or(i32::MAX),
            rows,
            display: Vec::new(),
            sort_descending: false,
            filter: FILTER_ALL,
            region_filter: QString::from(""),
            region_codes: region_codes_json(),
        };
        model.display = model.compute_display();
        model
    }

    /// Replaces rows from one snapshot.
    pub fn replace_catalog(&mut self, mirrors: &[MirrorInfo]) {
        self.rows = rows_from(mirrors);
        self.count = i32::try_from(self.rows.len()).unwrap_or(i32::MAX);
        self.display = self.compute_display();
    }

    pub(crate) fn row_at(&self, row: i32) -> Option<&MirrorRow> {
        usize::try_from(row).ok().and_then(|row| self.rows.get(row))
    }

    /// Recomputes visible order.
    fn compute_display(&self) -> Vec<usize> {
        let states: Vec<ProbeState> = self.rows.iter().map(|row| row.state.clone()).collect();
        let mirrors: Vec<MirrorInfo> = self.rows.iter().map(|row| row.info.clone()).collect();
        let region = self.region_filter.to_string();
        visible_order(
            &states,
            &mirrors,
            self.sort_descending,
            self.filter,
            &region,
        )
    }

    /// Visible order for view and tests.
    pub fn visible_rows(&self) -> Vec<usize> {
        self.display.clone()
    }

    /// How many rows the view shows.
    fn visible_count(&self) -> i32 {
        i32::try_from(self.display.len()).unwrap_or(i32::MAX)
    }

    /// Filter folded to known codes.
    pub const fn filter_value(&self) -> i32 {
        normalise_filter(self.filter)
    }

    /// Source row at visible row.
    fn source_of_visible(&self, row: i32) -> Option<usize> {
        usize::try_from(row)
            .ok()
            .and_then(|row| self.display.get(row).copied())
    }

    /// Visible row showing source row.
    fn visible_of_source(&self, source: usize) -> Option<usize> {
        self.display.iter().position(|row| *row == source)
    }

    /// Sets sort; true when order changed.
    pub fn set_sort_descending(&mut self, value: bool) -> bool {
        if self.sort_descending == value {
            return false;
        }
        self.sort_descending = value;
        self.recompute_display()
    }

    /// Sets filter; true when order changed.
    pub fn set_filter(&mut self, value: i32) -> bool {
        let value = normalise_filter(value);
        if self.filter == value {
            return false;
        }
        self.filter = value;
        self.recompute_display()
    }

    /// Sets region filter; true when moved.
    pub fn set_region_filter(&mut self, value: &str) -> bool {
        let wanted =
            if value.is_empty() || !Region::ALL.iter().any(|region| region.as_str() == value) {
                String::new()
            } else {
                value.to_owned()
            };
        if self.region_filter.to_string() == wanted {
            return false;
        }
        self.region_filter = QString::from(wanted.as_str());
        self.recompute_display()
    }

    /// Region filter for tests.
    pub fn region_filter_value(&self) -> String {
        self.region_filter.to_string()
    }

    fn recompute_display(&mut self) -> bool {
        let next = self.compute_display();
        if next == self.display {
            return false;
        }
        self.display = next;
        true
    }

    /// Records one source row's prbe result.
    pub fn assign(&mut self, row: i32, state: ProbeState) -> AssignOutcome {
        let Some(source) = usize::try_from(row)
            .ok()
            .filter(|row| *row < self.rows.len())
        else {
            return AssignOutcome::Unchanged;
        };
        if self.rows[source].state == state {
            return AssignOutcome::Unchanged;
        }
        let was_visible = self.visible_of_source(source).is_some();
        self.rows[source].state = state;
        let region = self.region_filter.to_string();
        let passes = passes_filter(&self.rows[source].state, self.filter)
            && passes_region(self.rows[source].info.region, &region);
        let moved = self.recompute_display();
        if moved && was_visible != passes {
            // Row entered or left filter.
            return AssignOutcome::Reset;
        }
        if moved && was_visible && passes {
            // Same rows, new latency place.
            return AssignOutcome::Reset;
        }
        AssignOutcome::RowChanged
    }

    /// Marks visible rows running.
    pub fn mark_visible_running(&mut self) -> bool {
        let mut changed = false;
        for source in self.display.clone() {
            if self.rows[source].state != ProbeState::Running {
                self.rows[source].state = ProbeState::Running;
                changed = true;
            }
        }
        changed
    }

    /// Marks every row running.
    pub fn mark_all_running(&mut self) -> bool {
        let mut changed = false;
        for entry in &mut self.rows {
            if entry.state != ProbeState::Running {
                entry.state = ProbeState::Running;
                changed = true;
            }
        }
        changed
    }

    /// Resets cancelled rows to idle.
    pub fn clear_running(&mut self) -> bool {
        let mut changed = false;
        for entry in &mut self.rows {
            if entry.state == ProbeState::Running {
                entry.state = ProbeState::Idle;
                changed = true;
            }
        }
        changed
    }
}

impl Default for MirrorModelRust {
    fn default() -> Self {
        Self::empty()
    }
}

impl cxx_qt::Constructor<(QObjectMutPtr,)> for qobject::MirrorModel {
    type BaseArguments = (QObjectMutPtr,);
    type NewArguments = ();
    type InitializeArguments = ();

    fn route_arguments(
        arguments: (QObjectMutPtr,),
    ) -> (
        Self::NewArguments,
        Self::BaseArguments,
        Self::InitializeArguments,
    ) {
        let (parent,) = arguments;
        ((), (parent,), ())
    }

    fn new(_: Self::NewArguments) -> MirrorModelRust {
        MirrorModelRust::empty()
    }
}

impl qobject::MirrorModel {
    fn row_count(&self, parent: &cxx_qt_lib::QModelIndex) -> i32 {
        if parent.is_valid() {
            0
        } else {
            i32::try_from(self.display.len()).unwrap_or(i32::MAX)
        }
    }

    fn column_count(&self, parent: &cxx_qt_lib::QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { 1 }
    }

    fn data(&self, index: &cxx_qt_lib::QModelIndex, role: i32) -> cxx_qt_lib::QVariant {
        let Some(source) = self.source_of_visible(index.row()) else {
            return cxx_qt_lib::QVariant::default();
        };
        let Some(row) = self.row_at(i32::try_from(source).unwrap_or(i32::MAX)) else {
            return cxx_qt_lib::QVariant::default();
        };
        match role {
            role::NAME => text(&row.info.name),
            role::URL => text(&row.info.url),
            role::REGION => text(row.info.region.as_str()),
            role::COUNTRY => text(&row.info.country),
            role::LATENCY_MS => integer(latency_of(&row.state)),
            role::STATE => text(state_name(&row.state)),
            role::ERROR_KEY => text(error_name(&row.state)),
            role::TIER => integer(u32::from(row.info.tier)),
            _ => cxx_qt_lib::QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash_i32_QByteArray {
        crate::model_roles::role_names(&ROLES)
    }

    fn index(
        &self,
        row: i32,
        column: i32,
        parent: &cxx_qt_lib::QModelIndex,
    ) -> cxx_qt_lib::QModelIndex {
        if parent.is_valid()
            || column != 0
            || row < 0
            || usize::try_from(row).map_or(true, |row| row >= self.display.len())
        {
            return cxx_qt_lib::QModelIndex::default();
        }
        let base = <qobject::MirrorModel as Upcast<qobject::QAbstractItemModel>>::upcast(self);
        qobject::mirror_model_create_index(base, row, column)
    }

    fn parent(&self, _index: &cxx_qt_lib::QModelIndex) -> cxx_qt_lib::QModelIndex {
        cxx_qt_lib::QModelIndex::default()
    }

    /// Marks all running; no reset.
    fn visible_rows_json(&self) -> cxx_qt_lib::QString {
        cxx_qt_lib::QString::from(
            serde_json::to_string(&self.visible_rows()).unwrap_or_else(|_| String::from("[]")),
        )
    }

    fn set_visible_running(mut self: Pin<&mut Self>) {
        let (changed, reset, rows) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let changed = data.mark_visible_running();
            let reset = changed && data.recompute_display();
            (changed, reset, data.visible_count())
        };
        if changed {
            reset_visible(base(self.as_mut()), reset, rows);
        }
    }

    fn set_all_running(mut self: Pin<&mut Self>) {
        let (changed, reset, rows) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let changed = data.mark_all_running();
            let reset = changed && data.recompute_display();
            (changed, reset, data.visible_count())
        };
        if changed {
            reset_visible(base(self.as_mut()), reset, rows);
        }
    }

    /// Ends early batch; unanswered rows idle.
    fn finish_running(mut self: Pin<&mut Self>) {
        let (changed, reset, rows) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let changed = data.clear_running();
            let reset = changed && data.recompute_display();
            (changed, reset, data.visible_count())
        };
        if changed {
            reset_visible(base(self.as_mut()), reset, rows);
        }
    }

    /// Seeds rows from one snapshot.
    fn set_catalog(mut self: Pin<&mut Self>, rows_json: &cxx_qt_lib::QString) {
        let mirrors = parse_catalog_json(&rows_json.to_string());
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let before = data.count;
            data.replace_catalog(&mirrors);
            data.count != before
        };
        qobject::mirror_model_begin_reset(base(self.as_mut()));
        qobject::mirror_model_end_reset(base(self.as_mut()));
        if changed {
            self.as_mut().count_changed();
        }
    }

    /// Announces one row's result.
    fn set_result(
        mut self: Pin<&mut Self>,
        row: i32,
        state_key: &cxx_qt_lib::QString,
        latency_ms: u32,
        error_key: &cxx_qt_lib::QString,
    ) {
        let state = parse_state(&state_key.to_string(), latency_ms, &error_key.to_string());
        let (outcome, visible, rows) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let outcome = data.assign(row, state);
            let visible = usize::try_from(row)
                .ok()
                .and_then(|row| data.visible_of_source(row));
            (outcome, visible, data.visible_count())
        };
        match outcome {
            AssignOutcome::Unchanged => {}
            AssignOutcome::Reset => reset_visible(base(self.as_mut()), true, rows),
            AssignOutcome::RowChanged => {
                if let Some(visible) = visible {
                    let visible = i32::try_from(visible).unwrap_or(i32::MAX);
                    qobject::mirror_model_data_changed(base(self.as_mut()), visible, visible);
                }
            }
        }
    }

    /// Flips order; reses when moved.
    fn set_sort_descending(mut self: Pin<&mut Self>, value: bool) {
        let (moved, changed, rows) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            // Compare before and after write.
            let before = data.sort_descending;
            let moved = data.set_sort_descending(value);
            (moved, data.sort_descending != before, data.visible_count())
        };
        if changed {
            self.as_mut().sort_descending_changed();
        }
        if moved {
            reset_visible(base(self.as_mut()), true, rows);
        }
    }

    /// Changes filter; resets when moved.
    fn set_region_filter(mut self: Pin<&mut Self>, value: &cxx_qt_lib::QString) {
        let text = value.to_string();
        let (changed, moved, rows) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            let before = data.region_filter.to_string();
            let moved = data.set_region_filter(&text);
            (
                before != data.region_filter.to_string(),
                moved,
                data.visible_count(),
            )
        };
        if changed {
            self.as_mut().region_filter_changed();
        }
        if moved {
            reset_visible(base(self.as_mut()), true, rows);
        }
    }

    fn set_filter(mut self: Pin<&mut Self>, value: i32) {
        let (changed, moved, rows) = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            // Compare normalized values, not input.
            let before = data.filter;
            let changed = data.set_filter(value);
            (changed, data.filter != before, data.visible_count())
        };
        if moved {
            self.as_mut().filter_changed();
        }
        if changed {
            reset_visible(base(self.as_mut()), true, rows);
        }
    }
}

/// Resets visible set or announces rows.
fn reset_visible(mut model: Pin<&mut qobject::QAbstractItemModel>, reset: bool, rows: i32) {
    if reset {
        qobject::mirror_model_begin_reset(model.as_mut());
        qobject::mirror_model_end_reset(model);
        return;
    }
    if rows > 0 {
        qobject::mirror_model_data_changed(model, 0, rows - 1);
    }
}

/// Parses snapshot JSON from backend.
pub(crate) fn parse_catalog_json(rows_json: &str) -> Vec<MirrorInfo> {
    serde_json::from_str(rows_json).unwrap_or_default()
}

fn base(model: Pin<&mut qobject::MirrorModel>) -> Pin<&mut qobject::QAbstractItemModel> {
    <qobject::MirrorModel as Upcast<qobject::QAbstractItemModel>>::upcast_pin(model)
}

/// Stte wire name.
pub const fn state_name(state: &ProbeState) -> &'static str {
    match state {
        ProbeState::Idle => STATE_IDLE,
        ProbeState::Running => STATE_RUNNING,
        ProbeState::Ok { .. } => STATE_OK,
        ProbeState::Fail { .. } => STATE_FAIL,
    }
}

/// Latency in ms; 0 when none.
pub fn latency_of(state: &ProbeState) -> u32 {
    match state {
        ProbeState::Ok { ms } => u32::try_from(*ms).unwrap_or(u32::MAX),
        _ => 0,
    }
}

/// Failed row's core probe key.
pub fn error_name(state: &ProbeState) -> &str {
    match state {
        ProbeState::Fail { error } => error.as_str(),
        _ => "",
    }
}

/// Builds state from wire values.
pub fn parse_state(key: &str, latency_ms: u32, error_key: &str) -> ProbeState {
    match key {
        STATE_RUNNING => ProbeState::Running,
        STATE_OK => ProbeState::Ok {
            ms: u64::from(latency_ms),
        },
        STATE_FAIL => ProbeState::Fail {
            error: error_key.to_string(),
        },
        _ => ProbeState::Idle,
    }
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

fn integer(value: u32) -> QVariant {
    QVariant::from(&i32::try_from(value).unwrap_or(i32::MAX))
}

#[cfg(test)]
#[path = "mirror_model/tests.rs"]
mod tests;
