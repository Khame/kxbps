// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Helper behind one whole transaction plan, run as root by polkit with a
//! single authorization for the plan's commands.

use kxbps_core::transaction::{PKEXEC, TransactionPlan};

fn main() {
    let mut args = std::env::args().skip(1);
    let plan_json = args.next().unwrap_or_default();
    if args.next().is_some() {
        eprintln!("kxbps-transaction-apply: expected one plan");
        std::process::exit(2);
    }
    let plan: TransactionPlan = serde_json::from_str(&plan_json).unwrap_or_default();
    let mut code = 0;
    for command in plan.commands() {
        let mut argv = command.clone();
        if argv.first().map(String::as_str) == Some(PKEXEC) {
            argv.remove(0);
        }
        let Ok(status) = std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .status()
        else {
            eprintln!("kxbps-transaction-apply: cannot run {}", argv[0]);
            std::process::exit(1);
        };
        if !status.success() {
            code = status.code().unwrap_or(1);
            break;
        }
    }
    std::process::exit(code);
}
