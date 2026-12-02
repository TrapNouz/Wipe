//! Path helpers shared by app detection, sizing and (later) the leftover scanner.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// Expand `%VAR%` references using the process environment. Unknown variables are kept.
pub fn expand_env(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        match std::env::var(name).ok().filter(|_| !name.is_empty()) {
            Some(value) => out.push_str(&value),
            None => {
                out.push('%');
                out.push_str(name);
                out.push('%');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Clean a path read from the registry: strip quotes and spaces, expand variables and
/// drop trailing separators. Returns `None` for empty or relative values.
pub fn clean_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_env(trimmed);
    let without_sep = expanded.trim_end_matches(['\\', '/']);
    let normal = if without_sep.len() == 2 && without_sep.ends_with(':') {
        format!("{without_sep}\\")
    } else {
        without_sep.to_string()
    };
    let path = PathBuf::from(normal);
    path.is_absolute().then_some(path)
}

/// Lowercased form with backslashes and no trailing separator, for comparisons.
pub fn key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// True if `child` is `parent` or inside it. Case-insensitive and component-aware, so
/// `C:\App2` is not inside `C:\App`.
pub fn is_within(child: &Path, parent: &Path) -> bool {
    let c = key(child);
    let p = key(parent);
    if p.is_empty() {
        return false;
    }
    c == p || (c.starts_with(&p) && c.as_bytes().get(p.len()) == Some(&b'\\'))
}

/// Folders that hold many apps or system files. One of these is never treated as a
/// single app's folder: not for sizing, and later never as something to delete.
pub fn broad_folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in [
        "SystemDrive",
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "CommonProgramFiles",
        "CommonProgramFiles(x86)",
        "CommonProgramW6432",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PUBLIC",
        "TEMP",
        "TMP",
    ] {
        if let Some(path) = std::env::var(var).ok().as_deref().and_then(clean_path) {
            out.push(path);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        for sub in ["Programs", "Apps", "Packages", "Temp"] {
            out.push(local.join(sub));
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let profile = PathBuf::from(profile);
        for sub in [
            "Documents",
            "Desktop",
            "Downloads",
            "AppData",
            "AppData\\LocalLow",
        ] {
            out.push(profile.join(sub));
        }
        if let Some(users) = profile.parent() {
            out.push(users.to_path_buf());
        }
    }
    out
}

/// True for a drive root, a relative path, anything inside Windows, or one of
/// `broad` (see [`broad_folders`]).
pub fn is_too_broad(path: &Path, broad: &[PathBuf]) -> bool {
    if !path.is_absolute() || path.parent().is_none() {
        return true;
    }
    if let Some(windows) = std::env::var_os("SystemRoot")
        && is_within(path, Path::new(&windows))
    {
        return true;
    }
    let k = key(path);
    broad.iter().any(|b| key(b) == k)
}

/// Null-terminated UTF-16 for Win32 calls.
pub fn to_wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value
        .as_ref()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// The executable at the start of a command line, such as an UninstallString.
/// Returns `None` for msiexec, rundll32 and other system launchers.
pub fn command_exe(command: &str) -> Option<PathBuf> {
    let cmd = command.trim();
    let raw = if let Some(rest) = cmd.strip_prefix('"') {
        &rest[..rest.find('"')?]
    } else {
        let lower = cmd.to_lowercase();
        let end = lower.find(".exe")? + 4;
        &cmd[..end]
    };
    let path = clean_path(raw)?;
    let file = path.file_name()?.to_string_lossy().to_lowercase();
    let launchers = [
        "msiexec.exe",
        "rundll32.exe",
        "cmd.exe",
        "powershell.exe",
        "wscript.exe",
    ];
    (!launchers.contains(&file.as_str())).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_known_variables_and_keeps_unknown_ones() {
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand_env(r"%SystemRoot%\x"), format!(r"{root}\x"));
        assert_eq!(expand_env("%WIPE_NOT_SET_123%"), "%WIPE_NOT_SET_123%");
        assert_eq!(expand_env("50% off"), "50% off");
    }

    #[test]
    fn cleans_registry_paths() {
        assert_eq!(
            clean_path(r#" "C:\Apps\Foo\" "#),
            Some(PathBuf::from(r"C:\Apps\Foo"))
        );
        assert_eq!(clean_path(r"C:\"), Some(PathBuf::from(r"C:\")));
        assert_eq!(clean_path(""), None);
        assert_eq!(clean_path("relative\\dir"), None);
    }

    #[test]
    fn within_is_component_aware_and_case_insensitive() {
        assert!(is_within(
            Path::new(r"C:\Apps\Foo\bin"),
            Path::new(r"c:\apps\foo")
        ));
        assert!(is_within(
            Path::new(r"C:\Apps\Foo"),
            Path::new(r"C:\Apps\Foo\")
        ));
        assert!(!is_within(
            Path::new(r"C:\Apps\Foo2"),
            Path::new(r"C:\Apps\Foo")
        ));
    }

    #[test]
    fn broad_folders_are_too_broad_but_app_folders_are_not() {
        let broad = broad_folders();
        let pf = std::env::var("ProgramFiles").unwrap();
        assert!(is_too_broad(Path::new(r"C:\"), &broad));
        assert!(is_too_broad(Path::new(&pf), &broad));
        assert!(is_too_broad(
            Path::new(r"C:\Windows\System32\drivers"),
            &broad
        ));
        assert!(!is_too_broad(&Path::new(&pf).join("SomeApp"), &broad));
    }

    #[test]
    fn extracts_uninstaller_executables() {
        assert_eq!(
            command_exe(r#""C:\Program Files\App\unins000.exe" /SILENT"#),
            Some(PathBuf::from(r"C:\Program Files\App\unins000.exe"))
        );
        assert_eq!(
            command_exe(r"C:\Program Files\App\uninstall.exe /S"),
            Some(PathBuf::from(r"C:\Program Files\App\uninstall.exe"))
        );
        assert_eq!(
            command_exe("MsiExec.exe /X{12345678-1234-1234-1234-123456789012}"),
            None
        );
    }
}
