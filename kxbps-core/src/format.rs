// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Number and key formatting for Qt/QML.
//! QML builds the sentence; no locale here.

use crate::types::{PlanAction, PlanReason};

/// Rozmiar w jednostkach binarnych.
/// Byte count unit, divided by 1024.
/// Thresholds match the web app's `formatBytes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ByteUnit {
    B,
    KiB,
    MiB,
    GiB,
}

impl ByteUnit {
    /// Unit text, no leading space.
    pub fn symbol(self) -> &'static str {
        match self {
            ByteUnit::B => "B",
            ByteUnit::KiB => "KiB",
            ByteUnit::MiB => "MiB",
            ByteUnit::GiB => "GiB",
        }
    }
}

/// Same split as the web app.
pub fn format_bytes(n: i64) -> (f64, ByteUnit) {
    let value = n as f64;
    let abs = n.unsigned_abs();
    let unit = if abs < 1024 {
        ByteUnit::B
    } else if abs < 1024 * 1024 {
        ByteUnit::KiB
    } else if abs < 1024 * 1024 * 1024 {
        ByteUnit::MiB
    } else {
        ByteUnit::GiB
    };
    let divisor = match unit {
        ByteUnit::B => 1.0,
        ByteUnit::KiB => 1024.0,
        ByteUnit::MiB => 1024.0 * 1024.0,
        ByteUnit::GiB => 1024.0 * 1024.0 * 1024.0,
    };
    (round_to(value / divisor, byte_decimals(n)), unit)
}

/// Decimals for `n`, by size.
/// None under 1 KiB; tests cover it.
pub fn byte_decimals(n: i64) -> u8 {
    let abs = n.unsigned_abs();
    if abs < 1024 {
        0
    } else if abs < 1024 * 1024 {
        if abs < 10 * 1024 { 1 } else { 0 }
    } else if abs < 1024 * 1024 * 1024 {
        1
    } else {
        2
    }
}

fn round_to(value: f64, decimals: u8) -> f64 {
    let factor = 10f64.powi(i32::from(decimals));
    (value * factor).round() / factor
}

/// Argv joined with spaces.
pub fn command_line(argv: &[String]) -> String {
    argv.join(" ")
}

/// `command_line` with the `$` prompt.
pub fn logged_command(argv: &[String]) -> String {
    format!("$ {}", command_line(argv))
}

/// Translation key for a plan action.
pub fn action_key(action: PlanAction) -> &'static str {
    match action {
        PlanAction::Install => "install",
        PlanAction::Remove => "remove",
        PlanAction::Update => "update",
        PlanAction::Reinstall => "reinstall",
    }
}

/// Transltion key for a plan reason.
pub fn reason_key(reason: PlanReason) -> &'static str {
    match reason {
        PlanReason::Requested => "requested",
        PlanReason::Dependency => "dependency",
        PlanReason::Reverse => "reverse",
        PlanReason::Orphan => "orphan",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_below_one_kib_are_integers() {
        assert_eq!(format_bytes(0), (0.0, ByteUnit::B));
        assert_eq!(format_bytes(512), (512.0, ByteUnit::B));
        assert_eq!(format_bytes(-512), (-512.0, ByteUnit::B));
    }

    #[test]
    fn kib_uses_one_decimal_below_ten() {
        assert_eq!(format_bytes(1536), (1.5, ByteUnit::KiB));
        assert_eq!(byte_decimals(1536), 1);
    }

    #[test]
    fn kib_drops_decimals_at_ten_and_above() {
        assert_eq!(format_bytes(15 * 1024), (15.0, ByteUnit::KiB));
        assert_eq!(byte_decimals(15 * 1024), 0);
    }

    #[test]
    fn mib_and_gib_match_the_web_app() {
        assert_eq!(format_bytes(5 * 1024 * 1024), (5.0, ByteUnit::MiB));
        assert_eq!(byte_decimals(5 * 1024 * 1024), 1);
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), (3.0, ByteUnit::GiB));
        assert_eq!(byte_decimals(3 * 1024 * 1024 * 1024), 2);
    }

    #[test]
    fn values_are_rounded_like_to_fixed() {
        // 170_000 / 1024 = 166.015625, no decimals.
        assert_eq!(format_bytes(170_000), (166.0, ByteUnit::KiB));
        // 1600 / 1024 = 1.5625, one decimal.
        assert_eq!(format_bytes(1600), (1.6, ByteUnit::KiB));
        // 1_700_000 / 1024^2 = 1.621..., one dceimal.
        assert_eq!(format_bytes(1_700_000), (1.6, ByteUnit::MiB));
        // 1_700_000_000 / 1024^3 = 1.583..., two decimls.
        assert_eq!(format_bytes(1_700_000_000), (1.58, ByteUnit::GiB));
    }

    #[test]
    fn negative_sizes_keep_their_sign() {
        assert_eq!(format_bytes(-1536), (-1.5, ByteUnit::KiB));
        assert_eq!(format_bytes(-2 * 1024 * 1024), (-2.0, ByteUnit::MiB));
    }

    #[test]
    fn units_are_labelled_like_the_web_app() {
        assert_eq!(ByteUnit::B.symbol(), "B");
        assert_eq!(ByteUnit::KiB.symbol(), "KiB");
        assert_eq!(ByteUnit::MiB.symbol(), "MiB");
        assert_eq!(ByteUnit::GiB.symbol(), "GiB");
    }

    #[test]
    fn keys_are_stable_translation_keys() {
        assert_eq!(action_key(PlanAction::Install), "install");
        assert_eq!(action_key(PlanAction::Remove), "remove");
        assert_eq!(action_key(PlanAction::Update), "update");
        assert_eq!(action_key(PlanAction::Reinstall), "reinstall");
        assert_eq!(reason_key(PlanReason::Requested), "requested");
        assert_eq!(reason_key(PlanReason::Dependency), "dependency");
        assert_eq!(reason_key(PlanReason::Reverse), "reverse");
        assert_eq!(reason_key(PlanReason::Orphan), "orphan");
    }
}
