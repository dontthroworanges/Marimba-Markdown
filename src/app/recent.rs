//! The files opened or saved lately, newest first, for File › Open recent. Kept one path to a
//! line in `%APPDATA%\Marimba Markdown\recent.txt`, apart from the settings: each
//! window is its own process, so the list is read again before every change.

use super::open_in_app;
use std::path::{Path, PathBuf};

/// How many files are remembered.
pub const MAX: usize = 10;

pub fn load() -> Vec<PathBuf> {
    list_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| parse(&text))
        .unwrap_or_default()
        .into_iter()
        // Not OneDrive's temporary copies, which it deletes: the app used to list them.
        .filter(|path| !open_in_app::is_temporary(path))
        .collect()
}

/// Puts `path` at the top of the list.
pub fn add(path: &Path) -> Vec<PathBuf> {
    // A path from the command line can be relative.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    change(|list| {
        list.retain(|other| !same(other, &path));
        list.insert(0, path);
        list.truncate(MAX);
    })
}

pub fn remove(path: &Path) -> Vec<PathBuf> {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    change(|list| list.retain(|other| !same(other, &path)))
}

pub fn clear() -> Vec<PathBuf> {
    change(Vec::clear)
}

/// How the file at `index` reads in the menu: its number and file name, without the folder. The
/// number keeps labels apart (Reactor reports a menu click by its label): files in different
/// folders can share a name.
pub fn label(index: usize, path: &Path) -> String {
    format!("{}  {}", index + 1, super::file_name(path))
}

fn change(edit: impl FnOnce(&mut Vec<PathBuf>)) -> Vec<PathBuf> {
    let mut list = load();
    edit(&mut list);
    if let Some(path) = list_path() {
        if let Some(folder) = path.parent() {
            _ = std::fs::create_dir_all(folder);
        }
        let text: String = list
            .iter()
            .map(|path| format!("{}\n", path.display()))
            .collect();
        if let Err(error) = std::fs::write(&path, text) {
            crate::log::log!("could not save the recent files: {error}");
        }
    }
    list
}

fn parse(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .take(MAX)
        .map(PathBuf::from)
        .collect()
}

/// Windows names ignore case.
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn list_path() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(folder)
            .join(super::APP_NAME)
            .join("recent.txt"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_limited_and_skips_blank_lines() {
        let text: String = (0..15).map(|n| format!("C:\\KB\\{n}.md\n\n")).collect();
        let list = parse(&text);
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0], PathBuf::from(r"C:\KB\0.md"));
    }

    #[test]
    fn names_ignore_case() {
        assert!(same(
            Path::new(r"C:\KB\Page.md"),
            Path::new(r"c:\kb\PAGE.md")
        ));
    }

    #[test]
    fn labels_show_the_name_only_and_differ() {
        assert_eq!(label(0, Path::new(r"C:\KB\a.md")), "1  a.md");
        assert_eq!(label(1, Path::new(r"C:\Other\a.md")), "2  a.md");
    }
}
