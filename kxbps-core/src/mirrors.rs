// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mirror catalogue: packaged data with built-in fallback.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use thiserror::Error;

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

/// Built-in fallback catalogue.
pub fn builtin_mirrors() -> &'static [MirrorInfo] {
    &BUILTIN_MIRRORS
}

/// Catalogue file name in share dir.
pub const CATALOG_FILE: &str = "mirrors.txt";

/// Packaged catalogue; the helper trusts only this.
pub const PACKAGED_CATALOG_PATH: &str = "/usr/share/kxbps/mirrors.txt";

/// Catalogue read or parse failure.
#[derive(Debug, Error)]
pub enum CatalogError {
    /// Catalogue file cannot be read.
    #[error("cannot read the mirror catalogue: {0}")]
    Io(#[from] std::io::Error),
    /// Line is not a catalogue row.
    #[error("cannot parse the mirror catalogue: {0}")]
    Parse(String),
    /// The file held no rows at all.
    #[error("the mirror catalogue is empty")]
    Empty,
}

/// Reads and parses catalogue file.
pub fn load_catalog_at(path: &Path) -> Result<Vec<MirrorInfo>, CatalogError> {
    let text = std::fs::read_to_string(path)?;
    let mut catalog = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('|');
        let name = fields.next().unwrap_or_default().trim().to_owned();
        let url = fields.next().unwrap_or_default().trim().to_owned();
        let region = fields.next().unwrap_or_default().trim().to_owned();
        let country = fields.next().unwrap_or_default().trim().to_owned();
        let tier = fields.next().unwrap_or_default().trim().to_owned();
        if fields.next().is_some() {
            return Err(CatalogError::Parse(format!(
                "line {}: extra field",
                number + 1
            )));
        }
        if name.is_empty() || url.is_empty() {
            return Err(CatalogError::Parse(format!(
                "line {}: no name or url",
                number + 1
            )));
        }
        let region = Region::from_tag(&region)
            .ok_or_else(|| CatalogError::Parse(format!("line {}: unknown region", number + 1)))?;
        let tier = tier
            .parse::<u8>()
            .map_err(|_| CatalogError::Parse(format!("line {}: bad tier", number + 1)))?;
        if !(url.starts_with("https://") || url.starts_with("http://")) || !url.ends_with('/') {
            return Err(CatalogError::Parse(format!("line {}: bad url", number + 1)));
        }
        let mirror = MirrorInfo {
            name,
            url,
            region,
            country,
            tier,
        };
        // URL is identity; first row wins.
        if !catalog
            .iter()
            .any(|seen: &MirrorInfo| seen.url == mirror.url)
        {
            catalog.push(mirror);
        }
    }
    if catalog.is_empty() {
        return Err(CatalogError::Empty);
    }
    Ok(catalog)
}

/// Catalogue dirs: binary prefix, XDG.
pub fn catalog_dirs_from(exe: Option<&Path>, xdg_data_dirs: Option<&OsStr>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(exe) = exe
        && let Some(parent) = exe.parent().and_then(Path::parent)
    {
        dirs.push(parent.join("share").join("kxbps"));
    }
    let mut bases: Vec<PathBuf> = match xdg_data_dirs {
        Some(value) if !value.is_empty() => value
            .to_string_lossy()
            .split(':')
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .collect(),
        _ => Vec::new(),
    };
    if bases.is_empty() {
        bases = vec![
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ];
    }
    for base in bases {
        let dir = base.join("kxbps");
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Catalogue lookup directories, in order.
pub fn catalog_dirs() -> Vec<PathBuf> {
    let exe = std::env::current_exe().ok();
    let xdg = std::env::var_os("XDG_DATA_DIRS");
    catalog_dirs_from(exe.as_deref(), xdg.as_deref())
}

/// First parseable catalogue, else builtin.
pub fn load_catalog() -> Vec<MirrorInfo> {
    load_catalog_from(&catalog_dirs())
}

/// load_catalog with explicit lookup order.
pub fn load_catalog_from(dirs: &[PathBuf]) -> Vec<MirrorInfo> {
    dirs.iter()
        .map(|dir| dir.join(CATALOG_FILE))
        .find_map(|path| load_catalog_at(&path).ok())
        .unwrap_or_else(|| builtin_mirrors().to_vec())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::probe::{ProbeError, check_probe_url};

    /// Independent web list; drift fails tests.
    const WEB_LIST: &str = "\
Default redirect|https://repo-default.voidlinux.org/|World||1
Helsinki|https://repo-fi.voidlinux.org/|EU|Finland|1
Frankfurt|https://repo-de.voidlinux.org/|EU|Germany|1
Fastly Global CDN|https://repo-fastly.voidlinux.org/|World||1
Chicago|https://mirrors.summithq.com/voidlinux/|NA|USA|1
Cloudflare Global CDN|https://mirrors.cicku.me/voidlinux/|World||2
China|https://mirror.nju.edu.cn/voidlinux/|AS|China|2
Beijing|https://mirrors.bfsu.edu.cn/voidlinux/|AS|China|2
Beijing|https://mirrors.tuna.tsinghua.edu.cn/voidlinux/|AS|China|2
Singapore|https://mirror.freedif.org/voidlinux/|AS|Singapore|2
South Korea|https://mirror.heigou.pe.kr/voidlinux/|AS|South Korea|2
Denmark|http://ftp.dk.xemacs.org/voidlinux/|EU|Denmark|2
Denmark|https://mirrors.dotsrc.org/voidlinux/|EU|Denmark|2
Greece|https://ftp.cc.uoc.gr/mirrors/linux/voidlinux/|EU|Greece|2
Italy|https://voidlinux.mirror.garr.it/|EU|Italy|2
Warsaw|https://void.sakamoto.pl/|EU|Poland|2
Russia|http://ftp.debian.ru/mirrors/voidlinux/|EU|Russia|2
Russia|https://mirror.yandex.ru/mirrors/voidlinux/|EU|Russia|2
Sweden|https://ftp.lysator.liu.se/pub/voidlinux/|EU|Sweden|2
Sweden|https://mirror.accum.se/mirror/voidlinux/|EU|Sweden|2
Bern|https://mirror.puzzle.ch/voidlinux/|EU|Switzerland|2
Virginia|https://mirror.vofr.net/voidlinux/|NA|USA|2
Michigan|https://mirrors.lug.mtu.edu/voidlinux/|NA|USA|2
Montreal|https://void.tuxmirrors.xyz/|NA|Canada|2
Canberra|https://mirror.aarnet.edu.au/pub/voidlinux/|OC|Australia|2
Mirante do Paranapanema|https://void.voidbr.org/voidlinux/|SA|Brazil|2
Cacoal|https://void.voidlinux.com.br/voidlinux/|SA|Brazil|2
Quito|https://mirror.linux.ec/voidlinux/|SA|Ecuador|2";

    /// Splits WEB_LIST into mirror rows.
    fn web_list() -> Vec<(String, String, String, String, u8)> {
        WEB_LIST
            .lines()
            .map(|line| {
                let mut fields = line.split('|');
                let row = (
                    fields.next().expect("name").to_owned(),
                    fields.next().expect("url").to_owned(),
                    fields.next().expect("region").to_owned(),
                    fields.next().expect("country").to_owned(),
                    fields
                        .next()
                        .expect("tier")
                        .parse()
                        .expect("tier is a number"),
                );
                assert!(fields.next().is_none(), "extra field in {line:?}");
                row
            })
            .collect()
    }

    #[test]
    fn list_is_not_empty() {
        let mirrors = builtin_mirrors();
        assert!(!mirrors.is_empty());
        assert_eq!(mirrors.len(), 28);
        assert_eq!(mirrors.len(), web_list().len());
    }

    #[test]
    fn list_matches_the_web_app() {
        let actual: Vec<(String, String, String, String, u8)> = builtin_mirrors()
            .iter()
            .map(|m| {
                (
                    m.name.clone(),
                    m.url.clone(),
                    m.region.as_str().to_owned(),
                    m.country.clone(),
                    m.tier,
                )
            })
            .collect();
        assert_eq!(actual, web_list());
    }

    /// xmirror tier split: 5 + 23.
    #[test]
    fn the_tier_column_matches_xmirror() {
        let tier_one: Vec<&str> = builtin_mirrors()
            .iter()
            .filter(|m| m.tier == 1)
            .map(|m| m.url.as_str())
            .collect();
        assert_eq!(
            tier_one,
            [
                "https://repo-default.voidlinux.org/",
                "https://repo-fi.voidlinux.org/",
                "https://repo-de.voidlinux.org/",
                "https://repo-fastly.voidlinux.org/",
                "https://mirrors.summithq.com/voidlinux/",
            ]
        );
        assert!(builtin_mirrors().iter().all(|m| m.tier == 1 || m.tier == 2));
        assert_eq!(builtin_mirrors().iter().filter(|m| m.tier == 2).count(), 23);
    }

    #[test]
    fn default_mirror_is_the_web_app_default_and_the_first_row() {
        assert_eq!(DEFAULT_MIRROR, "https://repo-default.voidlinux.org/");
        assert_eq!(builtin_mirrors()[0].url, DEFAULT_MIRROR);
        assert_eq!(builtin_mirrors()[0].name, "Default redirect");
        assert_eq!(builtin_mirrors()[0].region, Region::World);
    }

    #[test]
    fn every_url_uses_http_or_https_and_ends_with_a_slash() {
        for mirror in builtin_mirrors() {
            assert!(
                mirror.url.starts_with("https://") || mirror.url.starts_with("http://"),
                "{} is not http(s)",
                mirror.url
            );
            assert!(
                mirror.url.ends_with('/'),
                "{} needs a trailing slash",
                mirror.url
            );
        }
    }

    #[test]
    fn plain_http_mirrors_are_rejected_by_the_probe_rule() {
        let plain: Vec<&str> = builtin_mirrors()
            .iter()
            .map(|m| m.url.as_str())
            .filter(|url| url.starts_with("http://"))
            .collect();
        // Two plain-HTTP entries the web app carries.
        assert_eq!(
            plain,
            [
                "http://ftp.dk.xemacs.org/voidlinux/",
                "http://ftp.debian.ru/mirrors/voidlinux/",
            ]
        );
        for url in plain {
            assert_eq!(check_probe_url(url), Err(ProbeError::PlainHttp), "{url}");
        }
    }

    #[test]
    fn probe_rule_verdict_matches_the_scheme_of_every_mirror() {
        for mirror in builtin_mirrors() {
            let expected = if mirror.url.starts_with("http://") {
                Err(ProbeError::PlainHttp)
            } else {
                Ok(())
            };
            assert_eq!(check_probe_url(&mirror.url), expected, "{}", mirror.url);
        }
    }

    #[test]
    fn urls_are_unique() {
        let unique: HashSet<&str> = builtin_mirrors().iter().map(|m| m.url.as_str()).collect();
        assert_eq!(unique.len(), builtin_mirrors().len());
    }

    #[test]
    fn every_region_tag_round_trips_and_all_is_in_chip_order() {
        let tags: Vec<&str> = Region::ALL.iter().map(|r| r.as_str()).collect();
        assert_eq!(tags, ["EU", "NA", "AS", "OC", "SA", "World"]);
        for mirror in builtin_mirrors() {
            assert!(tags.contains(&mirror.region.as_str()));
        }
    }

    #[test]
    fn names_are_never_empty() {
        for mirror in builtin_mirrors() {
            assert!(!mirror.name.is_empty(), "{} has no name", mirror.url);
        }
    }

    #[test]
    fn serialises_with_the_role_names_the_qt_model_exposes() {
        let json = serde_json::to_value(&builtin_mirrors()[1]).expect("serialise");
        assert_eq!(
            json,
            serde_json::json!({
                "name": "Helsinki",
                "url": "https://repo-fi.voidlinux.org/",
                "region": "EU",
                "country": "Finland",
                "tier": 1,
            })
        );
    }

    #[test]
    fn every_region_is_covered_by_at_least_one_mirror() {
        for region in Region::ALL {
            assert!(
                builtin_mirrors().iter().any(|m| m.region == region),
                "no mirror in {}",
                region.as_str()
            );
        }
    }

    #[test]
    fn the_catalogue_file_parses_its_rows() {
        let dir = crate::test_support::temp_dir("catalog-parse");
        let path = dir.join("mirrors.txt");
        std::fs::write(
            &path,
            "Helsinki|https://repo-fi.voidlinux.org/|EU|Finland|1\n",
        )
        .expect("write");
        let loaded = load_catalog_at(&path).expect("the row parses");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Helsinki");
        assert_eq!(loaded[0].url, "https://repo-fi.voidlinux.org/");
        assert_eq!(loaded[0].region, Region::Eu);
        assert_eq!(loaded[0].country, "Finland");
        assert_eq!(loaded[0].tier, 1);
    }

    #[test]
    fn the_catalogue_file_rejects_a_row_without_a_tier() {
        let dir = crate::test_support::temp_dir("catalog-parse-bad");
        let path = dir.join("mirrors.txt");
        std::fs::write(
            &path,
            "Helsinki|https://repo-fi.voidlinux.org/|EU|Finland\n",
        )
        .expect("write");
        assert!(load_catalog_at(&path).is_err());
    }

    #[test]
    fn a_missing_catalogue_file_is_an_error() {
        let dir = crate::test_support::temp_dir("catalog-missing");
        assert!(load_catalog_at(&dir.join("absent.txt")).is_err());
    }

    #[test]
    fn the_packaged_catalogue_matches_the_builtin_fallback() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/mirrors.txt");
        let loaded = load_catalog_at(&path).expect("the packaged catalogue parses");
        assert_eq!(loaded, *builtin_mirrors());
    }

    #[test]
    fn lookup_takes_the_first_directory_that_has_the_file() {
        let first = crate::test_support::temp_dir("catalog-first");
        let second = crate::test_support::temp_dir("catalog-second");
        std::fs::write(
            first.join(CATALOG_FILE),
            "First|https://first.example/voidlinux/|EU|Poland|1\n",
        )
        .expect("write first");
        std::fs::write(
            second.join(CATALOG_FILE),
            "Second|https://second.example/voidlinux/|EU|Poland|1\n",
        )
        .expect("write second");
        let loaded = load_catalog_from(&[first, second]);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].url, "https://first.example/voidlinux/");
    }

    #[test]
    fn lookup_skips_a_malformed_file_and_uses_the_next() {
        let broken = crate::test_support::temp_dir("catalog-broken");
        let good = crate::test_support::temp_dir("catalog-good");
        std::fs::write(broken.join(CATALOG_FILE), "not a catalogue row\n").expect("write broken");
        std::fs::write(
            good.join(CATALOG_FILE),
            "Good|https://good.example/voidlinux/|EU|Poland|2\n",
        )
        .expect("write good");
        let loaded = load_catalog_from(&[broken, good]);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].url, "https://good.example/voidlinux/");
    }

    #[test]
    fn lookup_falls_back_to_the_builtin_list_when_nothing_parses() {
        let empty = crate::test_support::temp_dir("catalog-empty");
        let loaded = load_catalog_from(&[empty]);
        assert_eq!(loaded, *builtin_mirrors());
    }

    #[test]
    fn an_empty_catalogue_file_is_unusable() {
        let dir = crate::test_support::temp_dir("catalog-zero");
        let path = dir.join(CATALOG_FILE);
        std::fs::write(&path, "").expect("write");
        assert!(matches!(load_catalog_at(&path), Err(CatalogError::Empty)));
    }

    #[test]
    fn a_comments_only_catalogue_is_unusable() {
        let dir = crate::test_support::temp_dir("catalog-comments");
        let path = dir.join(CATALOG_FILE);
        std::fs::write(&path, "# only comments\n\n   \n# more\n").expect("write");
        assert!(matches!(load_catalog_at(&path), Err(CatalogError::Empty)));
    }

    #[test]
    fn lookup_skips_an_empty_file_and_uses_the_next() {
        let empty = crate::test_support::temp_dir("catalog-empty-first");
        let good = crate::test_support::temp_dir("catalog-empty-second");
        std::fs::write(empty.join(CATALOG_FILE), "# nothing here\n").expect("write empty");
        std::fs::write(
            good.join(CATALOG_FILE),
            "Good|https://good.example/voidlinux/|EU|Poland|2\n",
        )
        .expect("write good");
        let loaded = load_catalog_from(&[empty, good]);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].url, "https://good.example/voidlinux/");
    }

    #[test]
    fn lookup_falls_back_when_every_candidate_is_empty() {
        let first = crate::test_support::temp_dir("catalog-empty-a");
        let second = crate::test_support::temp_dir("catalog-empty-b");
        std::fs::write(first.join(CATALOG_FILE), "").expect("write first");
        std::fs::write(second.join(CATALOG_FILE), "# comments only\n").expect("write second");
        let loaded = load_catalog_from(&[first, second]);
        assert!(!loaded.is_empty());
        assert_eq!(loaded, *builtin_mirrors());
    }

    #[test]
    fn xdg_lookup_uses_the_installed_layout() {
        let prefix = crate::test_support::temp_dir("catalog-prefix");
        let data = crate::test_support::temp_dir("catalog-xdg");
        let bin = prefix.join("bin").join("kxbps");
        let installed = data.join("kxbps");
        std::fs::create_dir_all(&installed).expect("mkdir xdg");
        std::fs::write(
            installed.join(CATALOG_FILE),
            "XDG unique|https://xdg-unique.invalid/voidlinux/|EU|Poland|1\n",
        )
        .expect("write xdg");

        let dirs = catalog_dirs_from(Some(&bin), Some(data.as_os_str()));
        assert_eq!(dirs.first(), Some(&prefix.join("share").join("kxbps")));
        assert!(dirs.contains(&installed));

        let loaded = load_catalog_from(&dirs);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].url, "https://xdg-unique.invalid/voidlinux/");

        // Prefix catalogue wins when present.
        let prefix_dir = prefix.join("share").join("kxbps");
        std::fs::create_dir_all(&prefix_dir).expect("mkdir prefix");
        std::fs::write(
            prefix_dir.join(CATALOG_FILE),
            "Prefix unique|https://prefix-unique.invalid/voidlinux/|EU|Poland|1\n",
        )
        .expect("write prefix");
        let loaded = load_catalog_from(&dirs);
        assert_eq!(loaded[0].url, "https://prefix-unique.invalid/voidlinux/");
    }

    #[test]
    fn xdg_defaults_apply_when_unset_or_empty() {
        let exe = PathBuf::from("/opt/kxbps/bin/kxbps");
        let expected = vec![
            PathBuf::from("/opt/kxbps/share/kxbps"),
            PathBuf::from("/usr/local/share/kxbps"),
            PathBuf::from("/usr/share/kxbps"),
        ];
        assert_eq!(catalog_dirs_from(Some(&exe), None), expected);
        assert_eq!(
            catalog_dirs_from(Some(&exe), Some(OsStr::new(""))),
            expected
        );
    }

    #[test]
    fn xdg_relative_entries_are_ignored() {
        let dirs = catalog_dirs_from(None, Some(OsStr::new("relative/share:/var/lib/flatpak")));
        assert_eq!(dirs, vec![PathBuf::from("/var/lib/flatpak/kxbps")]);
        assert_eq!(
            catalog_dirs_from(None, Some(OsStr::new("relative/share"))),
            vec![
                PathBuf::from("/usr/local/share/kxbps"),
                PathBuf::from("/usr/share/kxbps"),
            ]
        );
    }

    #[test]
    fn a_repeated_url_keeps_its_first_row() {
        let dir = crate::test_support::temp_dir("catalog-duplicate");
        let path = dir.join(CATALOG_FILE);
        std::fs::write(
            &path,
            "First name|https://same.example/voidlinux/|EU|Poland|1\n\
             Second name|https://same.example/voidlinux/|EU|Poland|2\n",
        )
        .expect("write");
        let loaded = load_catalog_at(&path).expect("parses");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "First name");
    }
}
