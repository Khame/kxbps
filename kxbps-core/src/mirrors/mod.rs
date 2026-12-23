// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mirror catalogue: packaged data with built-in fallback.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[cfg(test)]
use std::ffi::OsStr;
#[cfg(test)]
use std::path::PathBuf;

/// Region; serialises as its tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Region {
    #[serde(rename = "EU")]
    Eu,
    #[serde(rename = "NA")]
    Na,
    #[serde(rename = "AS")]
    As,
    #[serde(rename = "OC")]
    Oc,
    #[serde(rename = "SA")]
    Sa,
    #[serde(rename = "World")]
    World,
}

impl Region {
    /// Every region in filter-chip order.
    pub const ALL: [Region; 6] = [
        Region::Eu,
        Region::Na,
        Region::As,
        Region::Oc,
        Region::Sa,
        Region::World,
    ];

    /// The web app's tag for this region.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Eu => "EU",
            Self::Na => "NA",
            Self::As => "AS",
            Self::Oc => "OC",
            Self::Sa => "SA",
            Self::World => "World",
        }
    }

    /// Region for tag; None when unknown.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "EU" => Some(Self::Eu),
            "NA" => Some(Self::Na),
            "AS" => Some(Self::As),
            "OC" => Some(Self::Oc),
            "SA" => Some(Self::Sa),
            "World" => Some(Self::World),
            _ => None,
        }
    }
}

/// One selectable mirror.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MirrorInfo {
    /// Place label from the web app.
    pub name: String,
    /// Base URL, http(s), trailing slash.
    pub url: String,
    pub region: Region,
    /// Country; empty when none.
    pub country: String,
    /// Tier 1 official, 2 community.
    pub tier: u8,
}

/// Default selection, first row.
pub const DEFAULT_MIRROR: &str = "https://repo-default.voidlinux.org/";

/// Built-in fallback catalogue.
pub static BUILTIN_MIRRORS: LazyLock<Vec<MirrorInfo>> = LazyLock::new(|| {
    vec![
        MirrorInfo {
            name: String::from("Default redirect"),
            url: String::from(DEFAULT_MIRROR),
            region: Region::World,
            country: String::from(""),
            tier: 1,
        },
        MirrorInfo {
            name: String::from("Helsinki"),
            url: String::from("https://repo-fi.voidlinux.org/"),
            region: Region::Eu,
            country: String::from("Finland"),
            tier: 1,
        },
        MirrorInfo {
            name: String::from("Frankfurt"),
            url: String::from("https://repo-de.voidlinux.org/"),
            region: Region::Eu,
            country: String::from("Germany"),
            tier: 1,
        },
        MirrorInfo {
            name: String::from("Fastly Global CDN"),
            url: String::from("https://repo-fastly.voidlinux.org/"),
            region: Region::World,
            country: String::from(""),
            tier: 1,
        },
        MirrorInfo {
            name: String::from("Chicago"),
            url: String::from("https://mirrors.summithq.com/voidlinux/"),
            region: Region::Na,
            country: String::from("USA"),
            tier: 1,
        },
        MirrorInfo {
            name: String::from("Cloudflare Global CDN"),
            url: String::from("https://mirrors.cicku.me/voidlinux/"),
            region: Region::World,
            country: String::from(""),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("China"),
            url: String::from("https://mirror.nju.edu.cn/voidlinux/"),
            region: Region::As,
            country: String::from("China"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Beijing"),
            url: String::from("https://mirrors.bfsu.edu.cn/voidlinux/"),
            region: Region::As,
            country: String::from("China"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Beijing"),
            url: String::from("https://mirrors.tuna.tsinghua.edu.cn/voidlinux/"),
            region: Region::As,
            country: String::from("China"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Singapore"),
            url: String::from("https://mirror.freedif.org/voidlinux/"),
            region: Region::As,
            country: String::from("Singapore"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("South Korea"),
            url: String::from("https://mirror.heigou.pe.kr/voidlinux/"),
            region: Region::As,
            country: String::from("South Korea"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Denmark"),
            url: String::from("http://ftp.dk.xemacs.org/voidlinux/"),
            region: Region::Eu,
            country: String::from("Denmark"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Denmark"),
            url: String::from("https://mirrors.dotsrc.org/voidlinux/"),
            region: Region::Eu,
            country: String::from("Denmark"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Greece"),
            url: String::from("https://ftp.cc.uoc.gr/mirrors/linux/voidlinux/"),
            region: Region::Eu,
            country: String::from("Greece"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Italy"),
            url: String::from("https://voidlinux.mirror.garr.it/"),
            region: Region::Eu,
            country: String::from("Italy"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Warsaw"),
            url: String::from("https://void.sakamoto.pl/"),
            region: Region::Eu,
            country: String::from("Poland"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Russia"),
            url: String::from("http://ftp.debian.ru/mirrors/voidlinux/"),
            region: Region::Eu,
            country: String::from("Russia"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Russia"),
            url: String::from("https://mirror.yandex.ru/mirrors/voidlinux/"),
            region: Region::Eu,
            country: String::from("Russia"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Sweden"),
            url: String::from("https://ftp.lysator.liu.se/pub/voidlinux/"),
            region: Region::Eu,
            country: String::from("Sweden"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Sweden"),
            url: String::from("https://mirror.accum.se/mirror/voidlinux/"),
            region: Region::Eu,
            country: String::from("Sweden"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Bern"),
            url: String::from("https://mirror.puzzle.ch/voidlinux/"),
            region: Region::Eu,
            country: String::from("Switzerland"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Virginia"),
            url: String::from("https://mirror.vofr.net/voidlinux/"),
            region: Region::Na,
            country: String::from("USA"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Michigan"),
            url: String::from("https://mirrors.lug.mtu.edu/voidlinux/"),
            region: Region::Na,
            country: String::from("USA"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Montreal"),
            url: String::from("https://void.tuxmirrors.xyz/"),
            region: Region::Na,
            country: String::from("Canada"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Canberra"),
            url: String::from("https://mirror.aarnet.edu.au/pub/voidlinux/"),
            region: Region::Oc,
            country: String::from("Australia"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Mirante do Paranapanema"),
            url: String::from("https://void.voidbr.org/voidlinux/"),
            region: Region::Sa,
            country: String::from("Brazil"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Cacoal"),
            url: String::from("https://void.voidlinux.com.br/voidlinux/"),
            region: Region::Sa,
            country: String::from("Brazil"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Quito"),
            url: String::from("https://mirror.linux.ec/voidlinux/"),
            region: Region::Sa,
            country: String::from("Ecuador"),
            tier: 2,
        },
    ]
});

mod catalog;

pub use catalog::{
    CATALOG_FILE, CatalogError, PACKAGED_CATALOG_PATH, builtin_mirrors, catalog_dirs,
    catalog_dirs_from, load_catalog, load_catalog_at, load_catalog_from,
};

#[cfg(test)]
mod tests;
