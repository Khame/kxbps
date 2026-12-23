// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use cxx_qt_lib::QString;
use kxbps_core::{MirrorInfo, ProbeState, Region};

use super::latency_of;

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
pub(super) fn region_codes_json() -> QString {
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
pub(super) fn rows_from(mirrors: &[MirrorInfo]) -> Vec<MirrorRow> {
    mirrors
        .iter()
        .map(|info| MirrorRow {
            info: info.clone(),
            state: ProbeState::Idle,
        })
        .collect()
}
