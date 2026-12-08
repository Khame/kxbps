// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Helper behind "Apply to system", run as root by polkit with one base URL.
//! The pipeline lives in [`kxbps_core::mirror_apply::Cli`]. Child commands get
//! stdin on `/dev/null`, so a repository asking for a new key fails instead of
//! waiting on a prompt nobody can answer.

fn main() {
    let program = std::env::args_os()
        .next()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("kxbps-mirror-apply"));
    let cli = kxbps_core::mirror_apply::Cli::parse(std::env::args_os().skip(1));
    if cli.url.is_none() {
        // Without a URL, the usage line is the whole answer; the exit code is
        // the "URL refused" one.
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
