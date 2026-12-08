// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Synchronous runner for the xbps commands the read layer calls.

use serde::Deserialize;

/// Program name of the query tool.
pub const XPBS_QUERY: &str = "xbps-query";

/// Program name of the transaction tool; `-un` and `-n` do not change anything.
pub const XPBS_INSTALL: &str = "xbps-install";

/// Program name of the removal tool; `-n` only prints the plan.
pub const XPBS_REMOVE: &str = "xbps-remove";

/// Timeout for the read-only commands, which touch only the local database and
/// the already-synced indexes.
pub const READ_TIMEOUT_MS: u32 = 30_000;

/// What the C++ shim returns for one process.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XbpsOutput {
    /// Process exit code, or `-1` when it could not be started or died from a
    /// signal.
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    /// Deadline passed before exit.
    pub timed_out: bool,
    /// False when it never started.
    #[serde(default = "default_started")]
    pub started: bool,
    /// Died from a signal.
    #[serde(default)]
    pub signalled: bool,
}

/// Old replies had a process.
fn default_started() -> bool {
    true
}

impl XbpsOutput {
    /// Both channels, stdout first.
    pub fn text(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }

    /// Exit 0 before the deadline.
    pub fn success(&self) -> bool {
        self.started && !self.signalled && !self.timed_out && self.exit_code == 0
    }
}

/// A request or a reply that cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerError {
    /// The argv list has no program to run.
    EmptyArgv,
    /// The shim answered with something that is not the documented object.
    InvalidReply(String),
}

impl std::fmt::Display for RunnerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyArgv => f.write_str("xbps command has no program"),
            Self::InvalidReply(reason) => {
                write!(f, "xbps runner reply is not understood: {reason}")
            }
        }
    }
}

impl std::error::Error for RunnerError {}

/// Builds an argv list: the program first, then its arguments untouched.
pub fn argv(program: &str, args: &[&str]) -> Vec<String> {
    let mut list = Vec::with_capacity(args.len() + 1);
    list.push(program.to_owned());
    list.extend(args.iter().map(|arg| (*arg).to_owned()));
    list
}

/// `xbps-query -l`: every installed package.
pub fn installed_argv() -> Vec<String> {
    argv(XPBS_QUERY, &["-l"])
}

/// `xbps-install -un`: pending updates in the dry-run plan format.
pub fn updates_argv() -> Vec<String> {
    argv(XPBS_INSTALL, &["-un"])
}

/// `xbps-install -M -un`: pending updates against freshly fetched indexes.
pub fn updates_remote_argv() -> Vec<String> {
    argv(XPBS_INSTALL, &["-M", "-un"])
}

/// Timeout for the fresh check: the indexes come over the network, and a
/// hanging repository must still give the window back.
pub const REMOTE_TIMEOUT_MS: u32 = 120_000;

/// `xbps-query -Rs <pattern>`: repository search.
pub fn search_argv(pattern: &str) -> Vec<String> {
    argv(XPBS_QUERY, &["-Rs", pattern])
}

/// `xbps-query -M -Rs <pattern>`: the same search against freshly fetched indexes.
pub fn remote_search_argv(pattern: &str) -> Vec<String> {
    argv(XPBS_QUERY, &["-M", "-Rs", pattern])
}

/// `xbps-query -s <pattern>`: search the installed packages only.
pub fn installed_search_argv(pattern: &str) -> Vec<String> {
    argv(XPBS_QUERY, &["-s", pattern])
}

/// `xbps-query -L`: configured repositories.
pub fn repos_argv() -> Vec<String> {
    argv(XPBS_QUERY, &["-L"])
}

/// `xbps-query -p <property> <package>`: one package property.
pub fn property_argv(property: &str, package: &str) -> Vec<String> {
    argv(XPBS_QUERY, &["-p", property, package])
}

/// `xbps-query -R -p <property-list> <package>`: the repository-mode property
/// take, which also answers `filename-size`.
pub fn property_repo_argv(property: &str, package: &str) -> Vec<String> {
    argv(XPBS_QUERY, &["-R", "-p", property, package])
}

/// `xbps-query -x <package>`: the dependencies of one package.
pub fn depends_argv(package: &str) -> Vec<String> {
    argv(XPBS_QUERY, &["-x", package])
}

/// `xbps-query -X <package>`: the reverse dependencies of one package.
pub fn required_by_argv(package: &str) -> Vec<String> {
    argv(XPBS_QUERY, &["-X", package])
}

/// `xbps-query -f <package>`: the files a package owns.
pub fn files_argv(package: &str, repository: bool) -> Vec<String> {
    if repository {
        argv(XPBS_QUERY, &["-R", "-f", package])
    } else {
        argv(XPBS_QUERY, &["-f", package])
    }
}

/// `xbps-query -m`: the packages installed on purpose.
pub fn manual_argv() -> Vec<String> {
    argv(XPBS_QUERY, &["-m"])
}

/// `xbps-query -H`: the packages pinned against updates.
pub fn held_argv() -> Vec<String> {
    argv(XPBS_QUERY, &["-H"])
}

/// `xbps-query -O`: the installed packages nothing depends on.
pub fn orphans_argv() -> Vec<String> {
    argv(XPBS_QUERY, &["-O"])
}

/// `xbps-query -p installed_size -s ''`: the installed size of every installed package in
/// one take.
pub fn installed_sizes_argv() -> Vec<String> {
    argv(XPBS_QUERY, &["-p", "installed_size", "-s", ""])
}

/// `xbps-query -R -p filename-size -s ''`: the archive size of every package
/// the repository indexes offer.
pub fn repo_filename_sizes_argv() -> Vec<String> {
    argv(XPBS_QUERY, &["-R", "-p", "filename-size", "-s", ""])
}

/// `xbps-query -R -p installed_size -s ''`: the unpacked size of every package
/// the repository indexes offer.
pub fn repo_installed_sizes_argv() -> Vec<String> {
    argv(XPBS_QUERY, &["-R", "-p", "installed_size", "-s", ""])
}

/// Timeout for a privileged transaction: polkit may wait for a password. A
/// transaction that outlives this is treated as failed and never applied.
pub const TRANSACTION_TIMEOUT_MS: u32 = 30 * 60 * 1000;

/// Encodes an argv list for the shim.
pub fn argv_json(argv: &[String]) -> Result<String, RunnerError> {
    if argv.is_empty() || argv[0].is_empty() {
        return Err(RunnerError::EmptyArgv);
    }
    Ok(serde_json::to_string(argv).expect("a list of strings always serialises to a JSON array"))
}

/// Decodes the shim's reply.
pub fn decode_reply(reply: &str) -> Result<XbpsOutput, RunnerError> {
    serde_json::from_str(reply).map_err(|err| RunnerError::InvalidReply(err.to_string()))
}

/// Runs one command through `invoke`, which stands in for the C++ shim.
pub fn run(
    argv: &[String],
    timeout_ms: u32,
    invoke: impl FnOnce(&str, u32) -> String,
) -> Result<XbpsOutput, RunnerError> {
    let request = argv_json(argv)?;
    decode_reply(&invoke(&request, timeout_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_commands_have_the_documented_argv() {
        assert_eq!(installed_argv(), ["xbps-query", "-l"]);
        assert_eq!(updates_argv(), ["xbps-install", "-un"]);
        assert_eq!(
            updates_remote_argv(),
            ["xbps-install", "-M", "-un"],
            "the fresh check fetches the indexes into memory"
        );
        assert_eq!(repos_argv(), ["xbps-query", "-L"]);
        assert_eq!(search_argv("vim"), ["xbps-query", "-Rs", "vim"]);
        assert_eq!(
            remote_search_argv("vim"),
            ["xbps-query", "-M", "-Rs", "vim"],
            "the fresh listing fetches the indexes into memory"
        );
        assert_eq!(files_argv("neovim", false), ["xbps-query", "-f", "neovim"]);
        assert_eq!(
            files_argv("gimp-3.2.8_2", true),
            ["xbps-query", "-R", "-f", "gimp-3.2.8_2"],
            "a package that is not installed has no file list in the installed database"
        );
        assert_eq!(
            property_argv("pkgver", "vim"),
            ["xbps-query", "-p", "pkgver", "vim"]
        );
        assert_eq!(
            property_repo_argv("pkgver,short_desc", "vim-9.2.1031_1"),
            [
                "xbps-query",
                "-R",
                "-p",
                "pkgver,short_desc",
                "vim-9.2.1031_1"
            ]
        );
        assert_eq!(installed_search_argv("lib"), ["xbps-query", "-s", "lib"]);
        assert_eq!(depends_argv("bash"), ["xbps-query", "-x", "bash"]);
        assert_eq!(required_by_argv("bash"), ["xbps-query", "-X", "bash"]);
        assert_eq!(manual_argv(), ["xbps-query", "-m"]);
        assert_eq!(held_argv(), ["xbps-query", "-H"]);
        assert_eq!(orphans_argv(), ["xbps-query", "-O"]);
    }

    #[test]
    fn a_search_pattern_with_spaces_stays_one_argument() {
        assert_eq!(
            search_argv("vim plugin"),
            ["xbps-query", "-Rs", "vim plugin"]
        );
    }

    #[test]
    fn both_channels_read_as_one_text() {
        let output = XbpsOutput {
            exit_code: 2,
            stdout: "Package `zramen' is not currently installed.".to_owned(),
            stderr: "ERROR: warning".to_owned(),
            timed_out: false,
            started: true,
            signalled: false,
        };
        assert_eq!(
            output.text(),
            "Package `zramen' is not currently installed.\nERROR: warning"
        );
    }

    #[test]
    fn the_bulk_size_takes_use_an_empty_pattern_as_one_argument() {
        // `-s ''` is what makes xbps print every package; the empty string is
        // one argv element, never a shell artifact.
        assert_eq!(
            installed_sizes_argv(),
            ["xbps-query", "-p", "installed_size", "-s", ""]
        );
        assert_eq!(
            repo_filename_sizes_argv(),
            ["xbps-query", "-R", "-p", "filename-size", "-s", ""]
        );
        assert_eq!(
            repo_installed_sizes_argv(),
            ["xbps-query", "-R", "-p", "installed_size", "-s", ""]
        );
        let encoded = argv_json(&repo_filename_sizes_argv()).expect("argv encodes");
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&encoded).expect("decodes"),
            ["xbps-query", "-R", "-p", "filename-size", "-s", ""],
            "the empty pattern survives the round trip as its own element"
        );
    }

    #[test]
    fn argv_json_encodes_a_json_array() {
        let encoded = argv_json(&installed_argv()).expect("argv encodes");
        assert_eq!(encoded, r#"["xbps-query","-l"]"#);
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&encoded).expect("decodes"),
            installed_argv()
        );
    }

    #[test]
    fn argv_json_rejects_an_empty_list() {
        assert_eq!(argv_json(&[]), Err(RunnerError::EmptyArgv));
        assert_eq!(
            argv_json(&[String::new(), "-l".to_owned()]),
            Err(RunnerError::EmptyArgv)
        );
    }

    #[test]
    fn decode_reply_reads_every_field() {
        let reply =
            r#"{"exitCode":0,"stdout":"ii vim-9.2.1031_1 Editor\n","stderr":"","timedOut":false}"#;
        let output = decode_reply(reply).expect("reply decodes");
        assert_eq!(output.exit_code, 0);
        assert_eq!(output.stdout, "ii vim-9.2.1031_1 Editor\n");
        assert_eq!(output.stderr, "");
        assert!(!output.timed_out);
        assert!(output.started);
        assert!(!output.signalled);
        assert!(output.success());
    }

    #[test]
    fn decode_reply_reads_the_new_process_state_fields() {
        let reply = r#"{"exitCode":-1,"stdout":"","stderr":"no","timedOut":true,"started":false,"signalled":true}"#;
        let output = decode_reply(reply).expect("reply decodes");
        assert!(!output.started);
        assert!(output.signalled);
        assert!(output.timed_out);
        assert!(!output.success());
    }

    #[test]
    fn a_failed_or_timed_out_process_is_not_success() {
        let failed = XbpsOutput {
            exit_code: 2,
            stdout: String::new(),
            stderr: "Package 'x' not found".to_owned(),
            timed_out: false,
            started: true,
            signalled: false,
        };
        assert!(!failed.success());

        let killed = XbpsOutput {
            exit_code: -1,
            stdout: String::new(),
            stderr: String::new(),
            timed_out: true,
            started: true,
            signalled: false,
        };
        assert!(!killed.success());

        let not_started = XbpsOutput {
            exit_code: -1,
            stdout: String::new(),
            stderr: "No such file".to_owned(),
            timed_out: false,
            started: false,
            signalled: false,
        };
        assert!(!not_started.success());

        let signalled = XbpsOutput {
            exit_code: -1,
            stdout: String::new(),
            stderr: String::new(),
            timed_out: false,
            started: true,
            signalled: true,
        };
        assert!(!signalled.success());
    }

    #[test]
    fn decode_reply_rejects_a_missing_field() {
        let error = decode_reply(r#"{"exitCode":0,"stdout":"","stderr":""}"#)
            .expect_err("timedOut is required");
        assert!(matches!(error, RunnerError::InvalidReply(_)));
    }

    #[test]
    fn decode_reply_rejects_text_that_is_not_json() {
        let error = decode_reply("not json").expect_err("text does not decode");
        assert!(matches!(error, RunnerError::InvalidReply(_)));
        assert!(error.to_string().contains("not understood"));
    }

    #[test]
    fn run_passes_the_encoded_argv_and_timeout_to_the_shim() {
        let reply = r#"{"exitCode":0,"stdout":"ok","stderr":"","timedOut":false}"#;
        let mut seen_request = String::new();
        let mut seen_timeout = 0;
        let output = run(&installed_argv(), 1234, |request, timeout| {
            seen_request = request.to_owned();
            seen_timeout = timeout;
            reply.to_owned()
        })
        .expect("run decodes the reply");
        assert_eq!(seen_request, r#"["xbps-query","-l"]"#);
        assert_eq!(seen_timeout, 1234);
        assert_eq!(output.stdout, "ok");
        assert!(output.success());
    }

    #[test]
    fn run_does_not_call_the_shim_for_an_empty_argv() {
        let output = run(&[], READ_TIMEOUT_MS, |_, _| {
            panic!("the shim must not be called");
        });
        assert_eq!(output, Err(RunnerError::EmptyArgv));
    }

    #[test]
    fn run_reports_a_reply_it_cannot_decode() {
        let output = run(&installed_argv(), READ_TIMEOUT_MS, |_, _| "{}".to_owned());
        assert!(matches!(output, Err(RunnerError::InvalidReply(_))));
    }
}
