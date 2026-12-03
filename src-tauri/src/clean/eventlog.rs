//! Event log sources: `HKLM\SYSTEM\CurrentControlSet\Services\EventLog\<log>\<source>`.
//! An app registers one so Windows can show its messages, with a path to a file in its
//! folder that holds the message texts. The key stays behind after many uninstalls.
//!
//! This is the one place under `HKLM\SYSTEM` (besides services) Wipe may remove a key,
//! and only one source key at a time, never a log.

use std::path::PathBuf;

use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

use super::regvalue;
use crate::paths;

/// Below `HKLM`.
pub const ROOT: &str = r"SYSTEM\CurrentControlSet\Services\EventLog";

/// The values that name a source's message files.
const FILE_VALUES: [&str; 3] = [
    "EventMessageFile",
    "CategoryMessageFile",
    "ParameterMessageFile",
];

/// One source: its key (`HKLM\...`) and the log it writes to.
pub struct Source {
    pub key: String,
    pub log: String,
}

fn open(sub: &str) -> Option<RegKey> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(sub, KEY_READ | KEY_WOW64_64KEY)
        .ok()
}

/// Every source of every log.
pub fn all() -> Vec<Source> {
    let Some(root) = open(ROOT) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for log in root.enum_keys().flatten() {
        let Ok(log_key) = root.open_subkey_with_flags(&log, KEY_READ | KEY_WOW64_64KEY) else {
            continue;
        };
        for name in log_key.enum_keys().flatten() {
            out.push(Source {
                key: format!(r"HKLM\{ROOT}\{log}\{name}"),
                log: log.clone(),
            });
        }
    }
    out
}

/// The `log` and `source` of a key path below `HKLM`, as `segments` (lowercase) gives
/// them, when it is exactly one source key.
pub fn parse(segments: &[String]) -> Option<(&str, &str)> {
    let root: Vec<String> = ROOT.split('\\').map(str::to_lowercase).collect();
    match segments {
        [head @ .., log, source] if head == root.as_slice() => Some((log, source)),
        _ => None,
    }
}

/// The message files `key` (a full `HKLM\...` path) names, with variables expanded.
/// Several files may share one value, separated by `;`.
pub fn message_files(key: &str) -> Vec<PathBuf> {
    FILE_VALUES
        .iter()
        .filter_map(|v| regvalue::text(key, v))
        .flat_map(|t| {
            t.split(';')
                .filter_map(|p| normalize(p.trim().trim_matches('"')))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A message file path as Windows reads it: variables expanded, and `\SystemRoot\...`
/// or a bare `system32\...` (as drivers write them) turned into a path in Windows.
fn normalize(raw: &str) -> Option<PathBuf> {
    let expanded = paths::expand_env(raw);
    let p = expanded.strip_prefix(r"\??\").unwrap_or(&expanded);
    if p.is_empty() {
        return None;
    }
    let windows = || std::env::var_os("SystemRoot").map(PathBuf::from);
    if let Some(rest) = p
        .get(..12)
        .filter(|h| h.eq_ignore_ascii_case(r"\SystemRoot\"))
        .map(|_| &p[12..])
    {
        return Some(windows()?.join(rest));
    }
    let path = PathBuf::from(p);
    if path.is_absolute() || p.starts_with('\\') {
        // `\x` with no drive stays as it is: the guard refuses it.
        return Some(path);
    }
    Some(windows()?.join(path))
}

/// True when the key (a full `HKLM\...` path) has keys below it: then it is not a plain
/// source.
pub fn has_subkeys(key: &str) -> bool {
    open(key.trim_start_matches(r"HKLM\")).is_some_and(|k| k.enum_keys().next().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segs(p: &str) -> Vec<String> {
        p.split('\\').map(str::to_lowercase).collect()
    }

    #[test]
    fn parses_only_single_source_keys() {
        assert_eq!(
            parse(&segs(
                r"SYSTEM\CurrentControlSet\Services\EventLog\Application\Acme"
            )),
            Some(("application", "acme"))
        );
        for bad in [
            r"SYSTEM\CurrentControlSet\Services\EventLog\Application",
            r"SYSTEM\CurrentControlSet\Services\EventLog",
            r"SYSTEM\CurrentControlSet\Services\EventLog\Application\Acme\Sub",
            r"SYSTEM\CurrentControlSet\Services\Acme\Application\Acme",
        ] {
            assert_eq!(parse(&segs(bad)), None, "{bad}");
        }
    }

    #[test]
    fn turns_driver_style_paths_into_windows_paths() {
        let windows = PathBuf::from(std::env::var("SystemRoot").unwrap());
        assert_eq!(
            normalize(r"\SystemRoot\system32\drivers\SerCx.sys"),
            Some(windows.join(r"system32\drivers\SerCx.sys"))
        );
        assert_eq!(
            normalize(r"system32\wer.dll"),
            Some(windows.join(r"system32\wer.dll"))
        );
        assert_eq!(
            normalize(r"%SystemRoot%\system32\wer.dll"),
            Some(windows.join(r"system32\wer.dll"))
        );
        assert_eq!(
            normalize(r"C:\Program Files\Bonjour\mDNSResponder.exe"),
            Some(PathBuf::from(r"C:\Program Files\Bonjour\mDNSResponder.exe"))
        );
        assert_eq!(normalize(""), None);
    }

    #[test]
    fn reads_message_files_on_this_machine() {
        let sources = all();
        assert!(!sources.is_empty());
        // Some source on any Windows has a message file, and every one is a full path.
        let files: Vec<PathBuf> = sources.iter().flat_map(|s| message_files(&s.key)).collect();
        assert!(!files.is_empty());
    }
}
