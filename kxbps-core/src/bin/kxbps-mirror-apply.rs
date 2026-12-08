// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! polkit helper for 'Apply to system'.

fn main() {
    let program = std::env::args_os()
        .next()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("kxbps-mirror-apply"));
    let cli = kxbps_core::mirror_apply::Cli::parse(std::env::args_os().skip(1));
    if cli.url.is_none() {
        // No URL: print usage, exit refused.
        eprintln!("{}", kxbps_core::mirror_apply::Cli::usage(&program));
    }
    let result = cli.run();
    if !result.ok() {
        let detail = if result.detail.is_empty() {
            format!("exit {}", result.exit.code())
        } else {
            result.detail.clone()
        };
        eprintln!("kxbps-mirror-apply: {detail}");
    }
    std::process::exit(result.exit.code());
}
