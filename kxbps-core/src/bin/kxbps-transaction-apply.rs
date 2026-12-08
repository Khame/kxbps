// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Transaction plan helper.

use kxbps_core::transaction_apply::{parse, run};

fn main() {
    let plan_json = std::env::args().skip(1).collect::<Vec<_>>().concat();
    let plan = match parse(&plan_json) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("kxbps-transaction-apply: {err}");
            std::process::exit(err.exit_code());
        }
    };
    let runner = |program: &str, args: &[String]| {
        std::process::Command::new(program)
            .args(args)
            .status()
            .map(|status| status.code().unwrap_or(1))
            .map_err(|err| err.to_string())
    };
    match run(&plan, runner) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("kxbps-transaction-apply: {err}");
            std::process::exit(err.exit_code());
        }
    }
}
