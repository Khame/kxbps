// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Strict transaction-helper validation.

use std::fmt;
use std::path::Path;

use crate::transaction::{PKEXEC, TransactionPlan, XPBS_INSTALL_PATH, XPBS_REMOVE_PATH};

/// One validated xbps command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub program: &'static str,
    pub args: Vec<String>,
}

/// Why a plan was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidJson(String),
    EmptyPlan,
    EmptyCommand,
    EmbeddedNul,
    MissingPkexec,
    MissingProgram,
    ForeignProgram(String),
    MissingSync,
    SyncWithRepository,
    MissingYes,
    UnsupportedArgument(String),
    MissingOperand,
    EmptyOperand,
    OptionLikeOperand(String),
    BadRepository(String),
    Spawn { program: String, reason: String },
}

impl Error {
    /// Exit code for the helper.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Spawn { .. } => 1,
            _ => 2,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(reason) => write!(f, "invalid plan JSON: {reason}"),
            Self::EmptyPlan => f.write_str("empty plan"),
            Self::EmptyCommand => f.write_str("empty command"),
            Self::EmbeddedNul => f.write_str("argument contains NUL"),
            Self::MissingPkexec => f.write_str("command must start with pkexec"),
            Self::MissingProgram => f.write_str("missing xbps program"),
            Self::ForeignProgram(program) => write!(f, "program not allowed: {program}"),
            Self::MissingSync => f.write_str("install needs -S or --repository"),
            Self::SyncWithRepository => f.write_str("-S and --repository are exclusive"),
            Self::MissingYes => f.write_str("missing -y"),
            Self::UnsupportedArgument(argument) => write!(f, "unsupported argument: {argument}"),
            Self::MissingOperand => f.write_str("no package operands"),
            Self::EmptyOperand => f.write_str("empty package operand"),
            Self::OptionLikeOperand(argument) => {
                write!(f, "option-like package operand: {argument}")
            }
            Self::BadRepository(path) => write!(f, "bad repository path: {path}"),
            Self::Spawn { program, reason } => write!(f, "cannot run {program}: {reason}"),
        }
    }
}

impl std::error::Error for Error {}

/// Parse and validate one plan.
pub fn parse(json: &str) -> Result<TransactionPlan, Error> {
    serde_json::from_str(json).map_err(|err| Error::InvalidJson(err.to_string()))
}

/// Validate every command before running.
pub fn validate(plan: &TransactionPlan) -> Result<Vec<Command>, Error> {
    if plan.commands.is_empty() {
        return Err(Error::EmptyPlan);
    }
    plan.commands
        .iter()
        .map(|argv| validate_command(argv))
        .collect()
}

fn validate_command(argv: &[String]) -> Result<Command, Error> {
    if argv.is_empty() {
        return Err(Error::EmptyCommand);
    }
    if argv.iter().any(|argument| argument.contains('\0')) {
        return Err(Error::EmbeddedNul);
    }
    if argv.first().map(String::as_str) != Some(PKEXEC) {
        return Err(Error::MissingPkexec);
    }
    let Some(program) = argv.get(1) else {
        return Err(Error::MissingProgram);
    };
    let args = &argv[2..];
    match program.as_str() {
        XPBS_INSTALL_PATH => validate_install(args),
        XPBS_REMOVE_PATH => validate_remove(args),
        other => Err(Error::ForeignProgram(other.to_owned())),
    }
}

fn validate_install(args: &[String]) -> Result<Command, Error> {
    let mut index = 0;
    let sync = args.get(index).map(String::as_str) == Some("-S");
    if sync {
        index += 1;
    }
    if args.get(index).map(String::as_str) == Some("-f") {
        index += 1;
    }
    let repository = args.get(index).map(String::as_str) == Some("--repository");
    if repository {
        index += 1;
        let Some(path) = args.get(index) else {
            return Err(Error::BadRepository(String::new()));
        };
        if !Path::new(path).is_absolute() {
            return Err(Error::BadRepository(path.clone()));
        }
        index += 1;
    }
    match (sync, repository) {
        (false, false) => return Err(Error::MissingSync),
        (true, true) => return Err(Error::SyncWithRepository),
        _ => {}
    }
    if args.get(index).map(String::as_str) != Some("-y") {
        return Err(match args.get(index) {
            Some(argument) => Error::UnsupportedArgument(argument.clone()),
            None => Error::MissingYes,
        });
    }
    index += 1;
    validate_operands(&args[index..])?;
    Ok(Command {
        program: XPBS_INSTALL_PATH,
        args: args.to_vec(),
    })
}

fn validate_remove(args: &[String]) -> Result<Command, Error> {
    let mut index = 0;
    if args.get(index).map(String::as_str) == Some("-R") {
        index += 1;
    }
    if args.get(index).map(String::as_str) != Some("-y") {
        return Err(match args.get(index) {
            Some(argument) => Error::UnsupportedArgument(argument.clone()),
            None => Error::MissingYes,
        });
    }
    index += 1;
    validate_operands(&args[index..])?;
    Ok(Command {
        program: XPBS_REMOVE_PATH,
        args: args.to_vec(),
    })
}

fn validate_operands(operands: &[String]) -> Result<(), Error> {
    if operands.is_empty() {
        return Err(Error::MissingOperand);
    }
    for operand in operands {
        if operand.is_empty() {
            return Err(Error::EmptyOperand);
        }
        if operand.starts_with('-') {
            return Err(Error::OptionLikeOperand(operand.clone()));
        }
    }
    Ok(())
}

/// Run validated commands in order.
pub fn run<F>(plan: &TransactionPlan, mut runner: F) -> Result<i32, Error>
where
    F: FnMut(&str, &[String]) -> Result<i32, String>,
{
    for command in validate(plan)? {
        match runner(command.program, &command.args) {
            Ok(0) => {}
            Ok(code) => return Ok(code),
            Err(reason) => {
                return Err(Error::Spawn {
                    program: command.program.to_owned(),
                    reason,
                });
            }
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::item;
    use crate::types::{PlanAction, PlanItem};

    fn v(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn plan(commands: &[&[&str]]) -> TransactionPlan {
        TransactionPlan {
            commands: commands.iter().map(|command| v(command)).collect(),
        }
    }

    fn plan_of(commands: Vec<Vec<String>>) -> TransactionPlan {
        TransactionPlan { commands }
    }

    fn install() -> Vec<String> {
        v(&["pkexec", XPBS_INSTALL_PATH, "-S", "-y", "vim-9.2.1031_1"])
    }

    fn remove() -> Vec<String> {
        v(&["pkexec", XPBS_REMOVE_PATH, "-y", "tzdata-2025.1_1"])
    }

    fn generated(items: &[PlanItem], recursive: bool, repository: Option<&str>) -> TransactionPlan {
        TransactionPlan::for_items(items, recursive, repository).expect("generated plan")
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(matches!(parse("not-json"), Err(Error::InvalidJson(_))));
        assert!(matches!(parse("[]"), Err(Error::InvalidJson(_))));
    }

    #[test]
    fn an_empty_plan_is_rejected() {
        assert_eq!(validate(&TransactionPlan::default()), Err(Error::EmptyPlan));
    }

    #[test]
    fn an_empty_command_is_rejected() {
        assert_eq!(validate(&plan(&[&[]])), Err(Error::EmptyCommand));
    }

    #[test]
    fn json_nul_in_package_operand_is_rejected() {
        let plan =
            parse(r#"{"commands":[["pkexec","/usr/bin/xbps-install","-S","-y","vim\u0000evil"]]}"#)
                .expect("valid JSON");
        assert_eq!(validate(&plan), Err(Error::EmbeddedNul));
    }

    #[test]
    fn json_nul_in_repository_path_is_rejected() {
        let plan = parse(
            r#"{"commands":[["pkexec","/usr/bin/xbps-install","--repository","/tmp/repo\u0000evil","-y","vim"]]}"#,
        )
        .expect("valid JSON");
        assert_eq!(validate(&plan), Err(Error::EmbeddedNul));
    }

    #[test]
    fn a_nul_anywhere_is_rejected() {
        for command in [
            v(&["pkexec", XPBS_INSTALL_PATH, "-S", "-y", "vim\0evil"]),
            v(&[
                "pkexec",
                XPBS_INSTALL_PATH,
                "--repository",
                "/tmp/repo\0evil",
                "-y",
                "vim",
            ]),
            v(&["pkexec", XPBS_INSTALL_PATH, "-S\0", "-y", "vim"]),
            v(&["pkexec\0", XPBS_INSTALL_PATH, "-S", "-y", "vim"]),
        ] {
            assert_eq!(validate(&plan_of(vec![command])), Err(Error::EmbeddedNul));
        }
    }

    #[test]
    fn a_valid_first_and_nul_later_package_runs_nothing() {
        let plan = plan_of(vec![
            install(),
            v(&["pkexec", XPBS_INSTALL_PATH, "-S", "-y", "vim\0evil"]),
        ]);
        let mut calls = 0;
        let result = run(&plan, |_, _| {
            calls += 1;
            Ok(0)
        });
        assert_eq!(result, Err(Error::EmbeddedNul));
        assert_eq!(calls, 0);
    }

    #[test]
    fn a_valid_first_and_nul_later_repository_runs_nothing() {
        let plan = plan_of(vec![
            install(),
            v(&[
                "pkexec",
                XPBS_INSTALL_PATH,
                "--repository",
                "/tmp/repo\0evil",
                "-y",
                "vim",
            ]),
        ]);
        let mut calls = 0;
        let result = run(&plan, |_, _| {
            calls += 1;
            Ok(0)
        });
        assert_eq!(result, Err(Error::EmbeddedNul));
        assert_eq!(calls, 0);
    }

    #[test]
    fn a_foreign_program_is_rejected() {
        assert_eq!(
            validate(&plan(&[&["pkexec", "/bin/echo", "hi"]])),
            Err(Error::ForeignProgram("/bin/echo".to_owned()))
        );
    }

    #[test]
    fn a_command_must_start_with_pkexec() {
        assert_eq!(
            validate(&plan(&[&[XPBS_INSTALL_PATH, "-S", "-y", "vim"]])),
            Err(Error::MissingPkexec)
        );
    }

    #[test]
    fn every_generated_form_validates() {
        let install = [item("vim", PlanAction::Install, None, Some("9.2.1031_1"))];
        let update = [item(
            "git",
            PlanAction::Update,
            Some("2.50.0_1"),
            Some("2.51.0_1"),
        )];
        let reinstall = [item(
            "7zip",
            PlanAction::Reinstall,
            Some("26.06_1"),
            Some("26.06_1"),
        )];
        let remove = [item("tzdata", PlanAction::Remove, Some("2025.1_1"), None)];
        let mixed = [install[0].clone(), remove[0].clone()];
        for plan in [
            generated(&install, false, None),
            generated(&update, false, None),
            generated(&reinstall, false, None),
            generated(&remove, false, None),
            generated(&remove, true, None),
            generated(&install, false, Some("/tmp/kxbps-repo")),
            generated(&reinstall, false, Some("/tmp/kxbps-repo")),
            generated(&mixed, false, None),
        ] {
            assert!(validate(&plan).is_ok(), "{plan:?}");
        }
    }

    #[test]
    fn a_valid_multi_command_plan_runs_in_order() {
        let plan = plan_of(vec![install(), remove()]);
        let mut calls = Vec::new();
        let code = run(&plan, |program, args| {
            calls.push((program.to_owned(), args.to_vec()));
            Ok(0)
        })
        .expect("valid plan");
        assert_eq!(code, 0);
        assert_eq!(
            calls,
            vec![
                (
                    XPBS_INSTALL_PATH.to_owned(),
                    v(&["-S", "-y", "vim-9.2.1031_1"])
                ),
                (XPBS_REMOVE_PATH.to_owned(), v(&["-y", "tzdata-2025.1_1"])),
            ]
        );
    }

    #[test]
    fn a_failed_command_stops_the_plan() {
        let plan = plan_of(vec![install(), remove()]);
        let mut calls = 0;
        let code = run(&plan, |_, _| {
            calls += 1;
            Ok(7)
        })
        .expect("valid plan");
        assert_eq!(code, 7);
        assert_eq!(calls, 1);
    }

    /// Failed install skips the removal.
    #[test]
    fn a_failed_install_never_reaches_the_removal() {
        let plan = plan_of(vec![install(), remove()]);
        let mut calls = 0;
        let code = run(&plan, |_, _| {
            calls += 1;
            Ok(2)
        })
        .expect("valid plan");
        assert_eq!(code, 2);
        assert_eq!(calls, 1, "the removal must not run after a failed install");
    }

    /// Removal failure is reported.
    #[test]
    fn a_failed_removal_after_a_successful_install_is_reported() {
        let plan = plan_of(vec![install(), remove()]);
        let mut calls = 0;
        let code = run(&plan, |_, _| {
            calls += 1;
            if calls == 1 { Ok(0) } else { Ok(2) }
        })
        .expect("valid plan");
        assert_eq!(code, 2, "the removal failure is not hidden");
        assert_eq!(calls, 2);
    }

    #[test]
    fn a_valid_first_and_invalid_later_command_runs_nothing() {
        let plan = plan_of(vec![install(), v(&["pkexec", "/bin/echo", "hi"])]);
        let mut calls = 0;
        let result = run(&plan, |_, _| {
            calls += 1;
            Ok(0)
        });
        assert!(matches!(result, Err(Error::ForeignProgram(_))));
        assert_eq!(calls, 0);
    }

    #[test]
    fn an_empty_later_command_runs_nothing() {
        let plan = plan_of(vec![install(), Vec::new()]);
        let mut calls = 0;
        let result = run(&plan, |_, _| {
            calls += 1;
            Ok(0)
        });
        assert!(matches!(result, Err(Error::EmptyCommand)));
        assert_eq!(calls, 0);
    }

    #[test]
    fn unsupported_options_are_rejected() {
        for args in [
            &["pkexec", XPBS_INSTALL_PATH, "-S", "-Z", "-y", "vim"][..],
            &["pkexec", XPBS_INSTALL_PATH, "-S", "-y", "-f", "vim"][..],
            &["pkexec", XPBS_REMOVE_PATH, "-S", "-y", "vim"][..],
            &["pkexec", XPBS_REMOVE_PATH, "-f", "-y", "vim"][..],
        ] {
            assert!(validate(&plan(&[args])).is_err(), "{args:?}");
        }
    }

    #[test]
    fn option_like_operands_are_rejected() {
        for args in [
            &["pkexec", XPBS_INSTALL_PATH, "-S", "-y", "-vim"][..],
            &["pkexec", XPBS_INSTALL_PATH, "-S", "-y", "--force"][..],
            &["pkexec", XPBS_REMOVE_PATH, "-y", "-R"][..],
        ] {
            assert!(
                matches!(validate(&plan(&[args])), Err(Error::OptionLikeOperand(_))),
                "{args:?}"
            );
        }
    }

    #[test]
    fn empty_operands_are_rejected() {
        for args in [
            &["pkexec", XPBS_INSTALL_PATH, "-S", "-y"][..],
            &["pkexec", XPBS_INSTALL_PATH, "-S", "-y", ""][..],
            &["pkexec", XPBS_REMOVE_PATH, "-y"][..],
            &["pkexec", XPBS_REMOVE_PATH, "-y", ""][..],
        ] {
            assert!(validate(&plan(&[args])).is_err(), "{args:?}");
        }
    }

    #[test]
    fn repository_forms_are_validated() {
        for args in [
            &[
                "pkexec",
                XPBS_INSTALL_PATH,
                "--repository",
                "/tmp/repo",
                "-y",
                "vim",
            ][..],
            &[
                "pkexec",
                XPBS_INSTALL_PATH,
                "-f",
                "--repository",
                "/tmp/repo",
                "-y",
                "vim",
            ][..],
        ] {
            assert!(validate(&plan(&[args])).is_ok(), "{args:?}");
        }
        for args in [
            &[
                "pkexec",
                XPBS_INSTALL_PATH,
                "--repository",
                "repo",
                "-y",
                "vim",
            ][..],
            &["pkexec", XPBS_INSTALL_PATH, "--repository", "", "-y", "vim"][..],
            &[
                "pkexec",
                XPBS_INSTALL_PATH,
                "-S",
                "--repository",
                "/tmp/repo",
                "-y",
                "vim",
            ][..],
        ] {
            assert!(validate(&plan(&[args])).is_err(), "{args:?}");
        }
    }

    #[test]
    fn install_requires_sync_or_repository() {
        assert_eq!(
            validate(&plan(&[&["pkexec", XPBS_INSTALL_PATH, "-y", "vim"]])),
            Err(Error::MissingSync)
        );
    }

    #[test]
    fn a_spawn_failure_is_reported() {
        let plan = plan_of(vec![install()]);
        let result = run(&plan, |_, _| Err("no such file".to_owned()));
        assert_eq!(
            result,
            Err(Error::Spawn {
                program: XPBS_INSTALL_PATH.to_owned(),
                reason: "no such file".to_owned(),
            })
        );
        assert_eq!(result.unwrap_err().exit_code(), 1);
    }

    #[test]
    fn invalid_input_exits_two() {
        assert_eq!(Error::EmptyPlan.exit_code(), 2);
        assert_eq!(Error::ForeignProgram("/bin/echo".to_owned()).exit_code(), 2);
    }
}
