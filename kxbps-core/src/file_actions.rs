// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the package file list can do with one path: open it, show it in its
//! directory, start a terminal there or copy it. The window never runs anything
//! privileged from this list.

use std::fs;
use std::path::{Path, PathBuf};

/// One file the list can act on, with the directory that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTarget {
    pub path: PathBuf,
    pub directory: PathBuf,
}

/// The action target for one package file; `None` when the path is gone.
pub fn target(path: &Path) -> Option<FileTarget> {
    // `symlink_metadata` keeps a link to a missing file out: opening it would
    // fail in the handler, after the click.
    fs::symlink_metadata(path).ok()?;
    let directory = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())?
        .to_path_buf();
    Some(FileTarget {
        path: path.to_path_buf(),
        directory,
    })
}

/// `konsole --workdir <directory>`: the terminal KXbps targets.
pub fn terminal_argv(directory: &Path) -> Vec<String> {
    vec![
        "konsole".to_owned(),
        "--workdir".to_owned(),
        directory.display().to_string(),
    ]
}

/// The clipboard text for one or more paths, one per line.
pub fn copy_text(paths: &[String]) -> String {
    paths.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn target_is_none_for_a_missing_path() {
        let dir = TempDir::new("file-actions-missing");
        assert_eq!(target(&dir.path().join("absent.conf")), None);
    }

    #[test]
    fn target_names_the_file_and_its_directory() {
        let dir = TempDir::new("file-actions-file");
        let file = dir.path().join("kxbps.conf");
        fs::write(&file, b"x").expect("write file");

        assert_eq!(
            target(&file),
            Some(FileTarget {
                path: file.clone(),
                directory: dir.path().to_path_buf(),
            })
        );
    }

    #[test]
    fn target_of_a_directory_keeps_its_parent() {
        let dir = TempDir::new("file-actions-directory");
        let nested = dir.path().join("share");
        fs::create_dir(&nested).expect("mkdir");

        assert_eq!(
            target(&nested),
            Some(FileTarget {
                path: nested.clone(),
                directory: dir.path().to_path_buf(),
            })
        );
    }

    #[test]
    fn terminal_argv_runs_konsole_in_the_directory() {
        assert_eq!(
            terminal_argv(Path::new("/usr/share/doc")),
            ["konsole", "--workdir", "/usr/share/doc"]
        );
    }

    #[test]
    fn copy_text_joins_several_paths_one_per_line() {
        let paths = vec!["/etc/a.conf".to_owned(), "/etc/b.conf".to_owned()];

        assert_eq!(copy_text(&paths), "/etc/a.conf\n/etc/b.conf");
        assert_eq!(copy_text(&[]), "");
    }
}
