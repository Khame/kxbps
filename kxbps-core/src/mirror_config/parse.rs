// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::probe::{ProbeError, check_probe_url};

use super::{CURRENT, ConfigError, ParseReason, SystemConfig};

/// Parses 00-repostiory-main.conf.
///
/// # Examples
///
/// ```
/// use kxbps_core::mirror_config::{ParseReason, parse_repository_conf};
///
/// let config =
///     parse_repository_conf("# host\nrepository=https://repo-default.voidlinux.org/\n").unwrap();
/// assert_eq!(config.base, "https://repo-default.voidlinux.org/");
/// assert_eq!(config.tail, "");
/// assert_eq!(
///     parse_repository_conf("repository=https://repo-default.voidlinux.org/current/musl\n")
///         .unwrap()
///         .tail,
///     "musl"
/// );
/// assert_eq!(
///     parse_repository_conf("repository=http://mirror.example/\n").unwrap_err().reason_text(),
///     ParseReason::PlainHttp.text()
/// );
/// ```
pub fn parse_repository_conf(input: &str) -> Result<SystemConfig, ConfigError> {
    let mut values: Vec<String> = Vec::new();
    for raw in input.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "repository" {
            continue;
        }
        let value = value.trim();
        if value.is_empty() {
            return Err(parse_error(line, ParseReason::EmptyValue));
        }
        values.push(value.to_owned());
    }
    if values.is_empty() {
        return Err(parse_error("", ParseReason::NotFound));
    }
    let first = values.remove(0);
    let mut config = check_repository_value(&first)?;
    config.extra = values;
    Ok(config)
}

/// Whether host is a plain host name or host:port.
pub(crate) fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
}

/// Validates repository value, splits base and tail.
pub fn check_repository_value(value: &str) -> Result<SystemConfig, ConfigError> {
    let line = format!("repository={value}");
    if value.chars().any(|c| c < ' ' || c == '\u{7f}') {
        return Err(parse_error(&line, ParseReason::NotAUrl));
    }
    if let Err(ProbeError::PlainHttp) = check_probe_url(value) {
        return Err(parse_error(&line, ParseReason::PlainHttp));
    }
    let rest = value
        .strip_prefix("https://")
        .ok_or_else(|| parse_error(&line, ParseReason::NotAUrl))?;
    let (host_path, current) = match split_current(rest) {
        Some((host, tail)) => (host, Some(tail)),
        None => (rest, None),
    };
    if host_path.is_empty() || host_path.starts_with('/') {
        return Err(parse_error(&line, ParseReason::NotAUrl));
    }
    let (host, path) = host_path.split_once('/').unwrap_or((host_path, ""));
    let host_ok = valid_host(host);
    let valid_path = !path.split('/').any(|segment| segment.starts_with('.'));
    if !host_ok || !valid_path {
        return Err(parse_error(&line, ParseReason::NotAUrl));
    }
    let tail = match current {
        None => String::new(),
        Some(tail) if valid_tail(tail) => tail.to_owned(),
        Some(_) => return Err(parse_error(&line, ParseReason::BadTail)),
    };
    let trimmed = format!("https://{}", host_path.trim_end_matches('/'));
    Ok(SystemConfig {
        base: format!("{trimmed}/"),
        tail,
        already_adapted: current.is_some(),
        extra: Vec::new(),
    })
}

/// Splits host path from current tail.
fn split_current(rest: &str) -> Option<(&str, &str)> {
    let mut from = 0;
    while let Some(offset) = rest[from..].find(CURRENT) {
        let start = from + offset;
        let after = &rest[start + CURRENT.len()..];
        if after.is_empty() {
            return Some((&rest[..start], ""));
        }
        if let Some(tail) = after.strip_prefix('/') {
            return Some((&rest[..start], tail));
        }
        from = start + CURRENT.len();
    }
    None
}

/// Whether tail is a plain relative path.
fn valid_tail(tail: &str) -> bool {
    tail.is_empty()
        || tail.split('/').all(|segment| {
            !segment.is_empty()
                && !segment.starts_with('.')
                && segment
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
}

/// Refuses /current, plain HTTP and invaild values.
pub fn check_base_url(url: &str) -> Result<String, ConfigError> {
    let config = check_repository_value(url)?;
    if config.already_adapted {
        let line = format!("repository={url}");
        return Err(parse_error(&line, ParseReason::EndsWithCurrent));
    }
    Ok(config.base)
}

fn parse_error(line: &str, reason: ParseReason) -> ConfigError {
    ConfigError::Parse {
        line: line.to_owned(),
        reason,
    }
}
