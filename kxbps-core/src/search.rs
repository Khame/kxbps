// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Porządkuje odpowiedź wyszukiwania repozytorium.
//! Exact, prefix, then the rest.
//! xbps' order stays inside each group.

use std::collections::HashMap;

use crate::xbps::SearchHit;

/// One hit per package name; the newest version wins,
/// equal versions keep the first repository's hit.
pub fn dedupe_search_hits(hits: &mut Vec<SearchHit>) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut kept: Vec<SearchHit> = Vec::with_capacity(hits.len());
    for hit in hits.drain(..) {
        match seen.get(&hit.name) {
            Some(&at) if crate::restart::is_newer(&hit.version, &kept[at].version) => {
                kept[at] = hit;
            }
            Some(_) => {}
            None => {
                seen.insert(hit.name.clone(), kept.len());
                kept.push(hit);
            }
        }
    }
    *hits = kept;
}

/// Exact name, prefix hits, then the rest.
/// Case-insensitive; xbps' order inside groups.
pub fn rank_search_hits(hits: &mut [SearchHit], pattern: &str) {
    let pattern = pattern.to_lowercase();
    if pattern.is_empty() {
        return;
    }
    // Stable sort keeps xbps' order.
    hits.sort_by_key(|hit| group_of(hit, &pattern));
}

/// Which group a hit is in.
/// `0` exact, `1` prefix, `2` rest.
fn group_of(hit: &SearchHit, pattern: &str) -> u8 {
    let name = hit.name.to_lowercase();
    if name == pattern {
        0
    } else if name.starts_with(pattern) {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `xbps-query -Rs` line; `[*]` is installed.
    fn hit(tag_installed: bool, name: &str, version: &str) -> SearchHit {
        SearchHit {
            installed: tag_installed,
            name: name.to_owned(),
            version: version.to_owned(),
            pkgver: crate::xbps::pkgver(name, version),
            description: format!("{name} description"),
        }
    }

    fn names(hits: &[SearchHit]) -> Vec<&str> {
        hits.iter().map(|hit| hit.name.as_str()).collect()
    }

    /// `xbps-query -Rs vim` output from this machine.
    /// `vim` is the eighteenth line.
    fn vim_hits() -> Vec<SearchHit> {
        [
            "apvlv",
            "bob",
            "felix",
            "gvim",
            "gvim-huge",
            "iamb",
            "kakoune",
            "neovide",
            "neovim",
            "neovim-qt",
            "neovim-remote",
            "nvimpager",
            "python3-neovim",
            "python3-vint",
            "tree-sitter-vim",
            "tree-sitter-vimdoc",
            "vifm",
            "vim",
            "vim-colorschemes",
            "vim-common",
            "vim-gnupg",
            "vim-huge",
            "vim-huge-python3",
            "vim-x11",
            "vimb",
            "vimiv",
            "vimpager",
            "vimpc",
            "neovim-32bit",
            "vimb-32bit",
        ]
        .into_iter()
        .map(|name| hit(false, name, "1_1"))
        .collect()
    }

    #[test]
    fn the_exact_name_leads_a_real_repository_answer() {
        let mut hits = vim_hits();
        assert_eq!(hits.len(), 30);
        assert_eq!(hits[17].name, "vim", "xbps puts the exact match far down");
        rank_search_hits(&mut hits, "vim");
        assert_eq!(
            hits[0].name, "vim",
            "typing the package name must show that package first"
        );
        assert_eq!(hits.len(), 30, "ranking never drops or adds a hit");
    }

    #[test]
    fn the_groups_are_exact_then_prefix_then_the_rest() {
        let mut hits = vim_hits();
        rank_search_hits(&mut hits, "vim");
        // `vimb-32bit` closes the prefix gorup.
        // Stable sort, not a second alphabetisation.
        let prefix_count = vim_hits()
            .iter()
            .filter(|hit| hit.name.starts_with("vim"))
            .count();
        assert_eq!(
            &names(&hits)[..prefix_count],
            &[
                "vim",
                "vim-colorschemes",
                "vim-common",
                "vim-gnupg",
                "vim-huge",
                "vim-huge-python3",
                "vim-x11",
                "vimb",
                "vimiv",
                "vimpager",
                "vimpc",
                "vimb-32bit",
            ],
        );
        assert!(
            hits[prefix_count..]
                .iter()
                .all(|hit| !hit.name.starts_with("vim")),
            "no prefix hit may follow a non-prefix one"
        );
    }

    #[test]
    fn a_hit_that_only_mentions_the_pattern_keeps_its_xbps_order() {
        // Tail keepps input order, a partition.
        let mut hits = vim_hits();
        let tail_before: Vec<String> = names(&hits)
            .into_iter()
            .filter(|name| !name.starts_with("vim"))
            .map(str::to_owned)
            .collect();
        rank_search_hits(&mut hits, "vim");
        let tail_after: Vec<String> = names(&hits)
            .into_iter()
            .filter(|name| !name.starts_with("vim"))
            .map(str::to_owned)
            .collect();
        assert_eq!(tail_before, tail_after);
    }

    #[test]
    fn the_pattern_is_matched_case_insensitively() {
        let mut hits = vec![
            hit(false, "vimb", "1_1"),
            hit(false, "VIM", "1_1"),
            hit(false, "apvlv", "1_1"),
        ];
        rank_search_hits(&mut hits, "Vim");
        assert_eq!(names(&hits), vec!["VIM", "vimb", "apvlv"]);
    }

    #[test]
    fn a_prefix_match_beats_a_hit_that_only_contains_the_pattern() {
        let mut hits = vec![hit(false, "apvlv", "1_1"), hit(false, "vimb", "1_1")];
        rank_search_hits(&mut hits, "vim");
        assert_eq!(names(&hits), vec!["vimb", "apvlv"]);
    }

    #[test]
    fn duplicate_names_keep_the_newest_version() {
        let mut hits = vec![
            hit(false, "kxbps", "0.14.1_1"),
            hit(false, "vim", "9.2.1031_1"),
            hit(true, "kxbps", "0.14.2_1"),
        ];
        dedupe_search_hits(&mut hits);
        let kept: Vec<(&str, &str)> = hits
            .iter()
            .map(|hit| (hit.name.as_str(), hit.version.as_str()))
            .collect();
        assert_eq!(kept, [("kxbps", "0.14.2_1"), ("vim", "9.2.1031_1")]);
    }

    #[test]
    fn equal_versions_keep_the_first_repository_hit() {
        let mut hits = vec![
            hit(true, "kxbps", "0.14.2_1"),
            hit(false, "kxbps", "0.14.2_1"),
        ];
        dedupe_search_hits(&mut hits);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].installed, "the first hit wins on equal versions");
    }

    #[test]
    fn an_empty_pattern_leaves_the_answer_alone() {
        let mut hits = vim_hits();
        let before = names(&hits)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        rank_search_hits(&mut hits, "");
        let after = names(&hits)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert_eq!(before, after);
    }

    #[test]
    fn an_installed_tag_does_not_move_a_hit() {
        // Tag means installed, not rank.
        let mut hits = vec![
            hit(false, "vimb", "1_1"),
            hit(true, "vim", "1_1"),
            hit(true, "apvlv", "1_1"),
        ];
        rank_search_hits(&mut hits, "vim");
        assert_eq!(names(&hits), vec!["vim", "vimb", "apvlv"]);
    }
}
