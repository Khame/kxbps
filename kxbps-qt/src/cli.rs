// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command line, and the help it prints.

use crate::instance::{FILTERS, SECTIONS};

/// What the command line asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cli {
    /// Start the window, which reads its own flags from `Qt.application.arguments`.
    Run,
    /// Print [`usage`] and exit without a display.
    Help,
    /// Print [`version_line`] and exit without a display.
    Version,
    /// Print the message to stderr and exit with status 2.
    Invalid(String),
}

/// Reads the flags this module answers and refuses the ones it does not know.
pub fn parse(args: &[String]) -> Cli {
    let rest = args.get(1..).unwrap_or(&[]);
    if rest.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Cli::Help;
    }
    if rest.iter().any(|arg| arg == "--version" || arg == "-V") {
        return Cli::Version;
    }
    let mut index = 0;
    while let Some(arg) = rest.get(index) {
        match arg.as_str() {
            "--tray" => index += 1,
            "--filter" => match rest.get(index + 1) {
                None => return Cli::Invalid("option '--filter' requires a value".into()),
                Some(value) if FILTERS.contains(&value.as_str()) => index += 2,
                Some(value) => {
                    return Cli::Invalid(format!(
                        "invalid filter '{value}' (choose from {})",
                        FILTERS.join(", ")
                    ));
                }
            },
            "--section" => match rest.get(index + 1) {
                None => return Cli::Invalid("option '--section' requires a value".into()),
                Some(value) if SECTIONS.contains(&value.as_str()) => index += 2,
                Some(value) => {
                    return Cli::Invalid(format!(
                        "invalid section '{value}' (choose from {})",
                        SECTIONS.join(", ")
                    ));
                }
            },
            other if other.starts_with('-') => {
                return Cli::Invalid(format!("unknown option '{other}'"));
            }
            other => return Cli::Invalid(format!("unexpected argument '{other}'")),
        }
    }
    Cli::Run
}

/// The text `--help` prints.
pub fn usage() -> String {
    [
        "KXbps — a native KDE package manager for Void Linux.",
        "",
        "Usage: kxbps [OPTION]…",
        "",
        "Options:",
        "  --tray           start hidden in the tray",
        "  --filter TOKEN   open the package table on one filter:",
        "                   installed, updates, all, queued, explicit, orphans, held",
        "  --section NAME   open one page: packages, mirrors, repositories,",
        "                   history, settings, help",
        "  --help, -h       print this text and exit",
        "  --version, -V    print the version and exit",
        "",
        "State lives in ~/.local/share/kxbps/ (queue.json, prefs.json, mirror.json,",
        "history.json).",
        "Reading needs no root; every change goes through polkit.",
    ]
    .join("\n")
}

/// The line `--version` prints.
pub fn version_line() -> String {
    format!("kxbps {}", crate::VERSION)
}

#[cfg(test)]
mod tests {
    use super::{Cli, parse, usage, version_line};
    use crate::instance::{FILTERS, SECTIONS};

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| (*item).to_string()).collect()
    }

    #[test]
    fn help_wins_wherever_it_appears() {
        assert_eq!(parse(&args(&["kxbps", "--help"])), Cli::Help);
        assert_eq!(parse(&args(&["kxbps", "-h"])), Cli::Help);
        assert_eq!(parse(&args(&["kxbps", "--tray", "--help"])), Cli::Help);
    }

    #[test]
    fn version_wins_wherever_it_appears() {
        assert_eq!(parse(&args(&["kxbps", "--version"])), Cli::Version);
        assert_eq!(parse(&args(&["kxbps", "-V"])), Cli::Version);
    }

    #[test]
    fn the_window_flags_still_start_the_window() {
        assert_eq!(parse(&args(&["kxbps"])), Cli::Run);
        assert_eq!(parse(&args(&["kxbps", "--tray"])), Cli::Run);
        assert_eq!(parse(&args(&["kxbps", "--section", "settings"])), Cli::Run);
        assert_eq!(parse(&args(&["kxbps", "--filter", "updates"])), Cli::Run);
    }

    #[test]
    fn usage_names_every_flag_and_every_section() {
        let text = usage();
        for flag in ["--tray", "--filter", "--section", "--help", "--version"] {
            assert!(text.contains(flag), "usage does not mention {flag}");
        }
        for section in [
            "packages",
            "mirrors",
            "repositories",
            "history",
            "settings",
            "help",
        ] {
            assert!(
                text.contains(section),
                "usage does not mention the {section} page"
            );
        }
        for filter in [
            "installed",
            "updates",
            "all",
            "queued",
            "explicit",
            "orphans",
            "held",
        ] {
            assert!(
                text.contains(filter),
                "usage does not mention the {filter} filter"
            );
        }
    }

    #[test]
    fn the_version_line_carries_the_package_version() {
        assert_eq!(version_line(), format!("kxbps {}", crate::VERSION));
    }

    #[test]
    fn an_unknown_option_is_refused() {
        assert_eq!(
            parse(&args(&["kxbps", "--bogus-flag"])),
            Cli::Invalid("unknown option '--bogus-flag'".to_string())
        );
        assert_eq!(
            parse(&args(&["kxbps", "-x"])),
            Cli::Invalid("unknown option '-x'".to_string())
        );
    }

    #[test]
    fn an_unexpected_argument_is_refused() {
        assert_eq!(
            parse(&args(&["kxbps", "packages"])),
            Cli::Invalid("unexpected argument 'packages'".to_string())
        );
    }

    #[test]
    fn a_filter_needs_a_known_value() {
        assert_eq!(
            parse(&args(&["kxbps", "--filter"])),
            Cli::Invalid("option '--filter' requires a value".to_string())
        );
        assert_eq!(
            parse(&args(&["kxbps", "--filter", "bogus"])),
            Cli::Invalid(format!(
                "invalid filter 'bogus' (choose from {})",
                FILTERS.join(", ")
            ))
        );
    }

    #[test]
    fn a_section_needs_a_known_value() {
        assert_eq!(
            parse(&args(&["kxbps", "--section"])),
            Cli::Invalid("option '--section' requires a value".to_string())
        );
        assert_eq!(
            parse(&args(&["kxbps", "--section", "bogus"])),
            Cli::Invalid(format!(
                "invalid section 'bogus' (choose from {})",
                SECTIONS.join(", ")
            ))
        );
    }

    #[test]
    fn help_and_version_win_over_an_invalid_option() {
        assert_eq!(
            parse(&args(&["kxbps", "--bogus-flag", "--help"])),
            Cli::Help
        );
        assert_eq!(
            parse(&args(&["kxbps", "--bogus-flag", "--version"])),
            Cli::Version
        );
    }
}
