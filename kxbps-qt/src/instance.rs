// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! State identity and instance paths.

use std::path::{Path, PathBuf};

/// Canonical state directory.
pub fn base(state_dir: &Path) -> PathBuf {
    if let Ok(path) = state_dir.canonicalize() {
        return path;
    }
    if let (Some(parent), Some(name)) = (state_dir.parent(), state_dir.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(name);
    }
    state_dir.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::base;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    fn root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kxbps-base-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        root
    }

    fn aliased(tag: &str, state: bool) -> (PathBuf, PathBuf, PathBuf) {
        let root = root(tag);
        let real = root.join("real");
        fs::create_dir_all(&real).expect("real");
        if state {
            fs::create_dir_all(real.join("kxbps")).expect("state");
        }
        let alias = root.join("alias");
        symlink(&real, &alias).expect("alias");
        (root, real, alias)
    }

    #[test]
    fn an_existing_state_directory_is_canonical() {
        let (root, real, alias) = aliased("existing", true);
        let expected = real.join("kxbps").canonicalize().expect("canonical");
        assert_eq!(base(&alias.join("kxbps")), expected);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_state_directory_uses_its_parent() {
        let (root, real, alias) = aliased("missing", false);
        let expected = real.canonicalize().expect("canonical").join("kxbps");
        assert_eq!(base(&alias.join("kxbps")), expected);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn two_textual_paths_share_one_base() {
        let (root, real, alias) = aliased("alias", true);
        assert_eq!(base(&real.join("kxbps")), base(&alias.join("kxbps")));
        let _ = fs::remove_dir_all(&root);
    }
}
