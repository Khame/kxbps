// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! xbps wypisuje tabele, nie JSON.
//! Parsers for xbps command output.
//! Strict: xbps tables have no versioned interface.

mod types;

pub use types::{
    InstallState, InstalledPackage, RepoEntry, SearchHit, SizeEntry, UpdateEntry, XbpsAction,
    XbpsError,
};

mod parse;

pub use parse::{
    parse_depends, parse_human_size, parse_installed, parse_pkgver_list, parse_properties,
    parse_property, parse_repos, parse_search, parse_size_list, parse_updates, pkgver,
    split_pkgver,
};

#[cfg(test)]
mod tests;
