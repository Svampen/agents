//! The folder whose sessions are asked for.

use std::path::Path;

use anyhow::{Context, Result};

/// `raw` (or `cwd`) as an absolute path with forward slashes, no trailing
/// separator and, on Windows, an upper-case drive letter: the form opencode
/// stores.
pub fn resolve(raw: Option<&str>, cwd: &Path, windows: bool) -> Result<String> {
    let cwd = cwd.to_str().context("the current folder is not UTF-8")?;
    let given = normalize(raw.unwrap_or(cwd), windows);
    let absolute = std::path::absolute(&given).context("not a usable folder path")?;
    let absolute = absolute.to_str().context("the folder is not UTF-8")?;
    Ok(normalize(absolute, windows))
}

/// The spelling only; nothing is looked up. On Windows `\` becomes `/` and
/// Git Bash's `/c/x` becomes `C:/x`.
pub fn normalize(path: &str, windows: bool) -> String {
    let mut path = if windows {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    if windows {
        let b = path.as_bytes();
        if b.len() >= 2
            && b[0] == b'/'
            && b[1].is_ascii_alphabetic()
            && (b.len() == 2 || b[2] == b'/')
        {
            let rest = path.get(3..).unwrap_or("");
            path = format!("{}:/{rest}", char::from(b[1]));
        }
        if path.as_bytes().get(1) == Some(&b':') {
            path[..1].make_ascii_uppercase();
        }
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_owned()
    } else if windows && trimmed.ends_with(':') {
        format!("{trimmed}/")
    } else {
        trimmed.to_owned()
    }
}

/// Whether two spellings name the same folder.
pub fn same(a: &str, b: &str, windows: bool) -> bool {
    let (a, b) = (normalize(a, windows), normalize(b, windows));
    if windows {
        a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderKind {
    /// `.git` is a file.
    LinkedWorktree,
    /// The folder is gone, typically a removed worktree.
    Missing,
    MainCheckout,
    NoGit,
}

impl FolderKind {
    /// Whether every session of the folder belongs to the same work.
    pub fn uses_all_sessions(self) -> bool {
        matches!(self, Self::LinkedWorktree | Self::Missing)
    }
}

pub fn folder_kind(dir: &str) -> FolderKind {
    let dir = Path::new(dir);
    let git = dir.join(".git");
    if git.is_file() {
        FolderKind::LinkedWorktree
    } else if git.is_dir() {
        FolderKind::MainCheckout
    } else if dir.exists() {
        FolderKind::NoGit
    } else {
        FolderKind::Missing
    }
}
