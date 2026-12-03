//! Wipe's own folders under `%APPDATA%\Wipe`.

use std::io;
use std::path::{Path, PathBuf};

/// `%APPDATA%\Wipe`. Tests set `WIPE_DATA_DIR` to use a temporary folder instead.
pub fn root() -> PathBuf {
    if let Some(dir) = std::env::var_os("WIPE_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    appdata.join("Wipe")
}

/// One folder per uninstall: `backups\<app>-<timestamp>\`.
pub fn backups() -> PathBuf {
    root().join("backups")
}

/// The audit log of every deletion and restore.
pub fn logs() -> PathBuf {
    root().join("logs")
}

pub fn settings_file() -> PathBuf {
    root().join("settings.json")
}

/// Write a file through a temporary name, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// A folder-name-safe form of an app name: letters, digits, `-` and `_`, at most 40 chars.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            out.push(ch);
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
        if out.chars().count() >= 40 {
            break;
        }
    }
    let trimmed = out.trim_end_matches('-');
    if trimmed.is_empty() {
        "app".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_safe_folder_names() {
        assert_eq!(slug("Visual Studio Code (User)"), "Visual-Studio-Code-User");
        assert_eq!(slug("..\\..\\evil"), "evil");
        assert_eq!(slug("***"), "app");
        assert!(slug(&"x".repeat(100)).len() <= 40);
    }
}
