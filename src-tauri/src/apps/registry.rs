//! Desktop apps from the three registry uninstall locations.

use std::path::{Path, PathBuf};

use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
};
use winreg::{HKEY, RegKey};

use super::model::{AppSource, IconSource, InstalledApp};
use crate::{paths, time};

pub const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

struct View {
    root: HKEY,
    flags: u32,
    /// Short tag used in app ids.
    tag: &'static str,
    /// Full path prefix shown to the user and used later for backups.
    display: &'static str,
}

const VIEWS: [View; 3] = [
    View {
        root: HKEY_LOCAL_MACHINE,
        flags: KEY_WOW64_64KEY,
        tag: "hklm64",
        display: "HKLM",
    },
    View {
        root: HKEY_LOCAL_MACHINE,
        flags: KEY_WOW64_32KEY,
        tag: "hklm32",
        display: "HKLM",
    },
    View {
        root: HKEY_CURRENT_USER,
        flags: 0,
        tag: "hkcu",
        display: "HKCU",
    },
];

/// The values Wipe reads from one uninstall key.
#[derive(Debug, Default, Clone)]
pub struct RawEntry {
    pub key_name: String,
    pub key_path: String,
    pub id_tag: String,
    pub display_name: Option<String>,
    pub display_version: Option<String>,
    pub publisher: Option<String>,
    pub install_date: Option<String>,
    pub estimated_size_kb: Option<u32>,
    pub install_location: Option<String>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub display_icon: Option<String>,
    pub system_component: bool,
    pub parent_key_name: Option<String>,
    pub release_type: Option<String>,
    /// Last write time of the key, Unix seconds. Fallback install date.
    pub last_write: Option<i64>,
}

pub fn read_all() -> Vec<InstalledApp> {
    let mut out = Vec::new();
    for view in &VIEWS {
        let root = RegKey::predef(view.root);
        let Ok(uninstall) = root.open_subkey_with_flags(UNINSTALL, KEY_READ | view.flags) else {
            continue;
        };
        let display_path = if view.flags == KEY_WOW64_32KEY {
            UNINSTALL_WOW
        } else {
            UNINSTALL
        };
        for name in uninstall.enum_keys().flatten() {
            let Ok(key) = uninstall.open_subkey_with_flags(&name, KEY_READ | view.flags) else {
                continue;
            };
            let raw = read_entry(&key, &name, view, display_path);
            if let Some(app) = to_app(raw) {
                out.push(app);
            }
        }
    }
    out
}

fn read_entry(key: &RegKey, name: &str, view: &View, display_path: &str) -> RawEntry {
    let s = |value: &str| -> Option<String> {
        key.get_value::<String, _>(value)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let dword = |value: &str| key.get_value::<u32, _>(value).ok();
    let last_write = key.query_info().ok().map(|info| {
        let ft = info.last_write_time;
        let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
        time::filetime_to_unix(ticks as i64)
    });

    RawEntry {
        key_name: name.to_string(),
        key_path: format!(r"{}\{}\{}", view.display, display_path, name),
        id_tag: view.tag.to_string(),
        display_name: s("DisplayName"),
        display_version: s("DisplayVersion"),
        publisher: s("Publisher"),
        install_date: s("InstallDate"),
        estimated_size_kb: dword("EstimatedSize"),
        install_location: s("InstallLocation"),
        uninstall_string: s("UninstallString"),
        quiet_uninstall_string: s("QuietUninstallString"),
        display_icon: s("DisplayIcon"),
        system_component: dword("SystemComponent") == Some(1),
        parent_key_name: s("ParentKeyName"),
        release_type: s("ReleaseType"),
        last_write,
    }
}

/// Turn a raw uninstall entry into an app. Entries without a DisplayName are not apps.
pub fn to_app(e: RawEntry) -> Option<InstalledApp> {
    let name = e.display_name.clone()?;
    let is_system = is_system_entry(&e);
    let product_code = is_guid(&e.key_name).then(|| e.key_name.to_uppercase());
    let icon_source = e.display_icon.as_deref().and_then(parse_icon);

    let mut location_inferred = false;
    let install_location = e
        .install_location
        .as_deref()
        .and_then(paths::clean_path)
        .or_else(|| {
            let guess = infer_location(&e, icon_source.as_ref());
            location_inferred = guess.is_some();
            guess
        });

    Some(InstalledApp {
        id: format!("reg:{}:{}", e.id_tag, e.key_name),
        name,
        publisher: e.publisher.clone(),
        version: e.display_version.clone(),
        install_date: e
            .install_date
            .as_deref()
            .and_then(time::parse_yyyymmdd)
            .or(e.last_write),
        size_bytes: e
            .estimated_size_kb
            .filter(|kb| *kb > 0)
            .map(|kb| u64::from(kb) * 1024),
        install_location,
        location_inferred,
        source: AppSource::Desktop,
        is_system,
        uninstall_string: e.uninstall_string.clone(),
        quiet_uninstall_string: e.quiet_uninstall_string.clone(),
        product_code,
        registry_keys: vec![e.key_path.clone()],
        package_full_name: None,
        package_family_name: None,
        icon_source,
    })
}

/// Windows components, updates and entries with no uninstaller.
pub fn is_system_entry(e: &RawEntry) -> bool {
    let update_type = e.release_type.as_deref().is_some_and(|t| {
        matches!(
            t.to_lowercase().as_str(),
            "update" | "hotfix" | "security update" | "service pack"
        )
    });
    let kb_key = e.key_name.len() > 2
        && e.key_name[..2].eq_ignore_ascii_case("kb")
        && e.key_name[2..].bytes().all(|b| b.is_ascii_digit());
    let no_uninstaller = e.uninstall_string.is_none() && e.quiet_uninstall_string.is_none();
    e.system_component || e.parent_key_name.is_some() || update_type || kb_key || no_uninstaller
}

/// `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`
pub fn is_guid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 38
        && b[0] == b'{'
        && b[37] == b'}'
        && b[1..37].iter().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                *c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Parse `DisplayIcon`: `"C:\app.exe",0`, `C:\app.exe,-101` or `C:\app.ico`.
pub fn parse_icon(raw: &str) -> Option<IconSource> {
    let t = raw.trim();
    let (path_part, index) = match t.rsplit_once(',') {
        Some((p, i)) => match i.trim().parse::<i32>() {
            Ok(n) => (p, n),
            Err(_) => (t, 0),
        },
        None => (t, 0),
    };
    let path = paths::clean_path(path_part)?;
    Some(IconSource::File { path, index })
}

/// Guess the install folder from the icon or uninstaller path when InstallLocation is
/// missing. Skips installer caches and Windows folders, which are never the app's folder.
fn infer_location(e: &RawEntry, icon: Option<&IconSource>) -> Option<PathBuf> {
    let candidates = [
        icon.and_then(|i| match i {
            IconSource::File { path, .. } => Some(path.clone()),
            IconSource::Image(_) => None,
        }),
        e.uninstall_string.as_deref().and_then(paths::command_exe),
    ];
    candidates
        .into_iter()
        .flatten()
        .filter_map(|file| file.parent().map(Path::to_path_buf))
        .find(|dir| {
            let k = paths::key(dir);
            !k.contains(r"\package cache\")
                && !k.contains(r"\installer\")
                && !k.contains(r"\temp\")
                && !k.contains(r"\windows\")
                && !k.ends_with(r"\windows")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> RawEntry {
        RawEntry {
            key_name: name.into(),
            key_path: format!(r"HKLM\{UNINSTALL}\{name}"),
            id_tag: "hklm64".into(),
            display_name: Some("Example App".into()),
            uninstall_string: Some(r#""C:\Program Files\Example\uninstall.exe""#.into()),
            ..Default::default()
        }
    }

    #[test]
    fn entries_without_display_name_are_skipped() {
        let mut e = entry("Example");
        e.display_name = None;
        assert!(to_app(e).is_none());
    }

    #[test]
    fn system_components_and_updates_are_flagged() {
        let mut e = entry("Example");
        assert!(!is_system_entry(&e));
        e.system_component = true;
        assert!(is_system_entry(&e));

        let mut update = entry("KB5034441");
        assert!(is_system_entry(&update));
        update.key_name = "Example".into();
        update.release_type = Some("Security Update".into());
        assert!(is_system_entry(&update));

        let mut child = entry("Example");
        child.parent_key_name = Some("Office".into());
        assert!(is_system_entry(&child));

        let mut no_uninstall = entry("Example");
        no_uninstall.uninstall_string = None;
        assert!(is_system_entry(&no_uninstall));
    }

    #[test]
    fn guid_keys_become_product_codes() {
        let app = to_app(entry("{1d8e6291-b0d5-35ec-8441-6616f567a0f7}")).unwrap();
        assert_eq!(
            app.product_code.as_deref(),
            Some("{1D8E6291-B0D5-35EC-8441-6616F567A0F7}")
        );
        assert!(to_app(entry("Example")).unwrap().product_code.is_none());
        assert!(!is_guid("{1d8e6291-b0d5-35ec-8441-6616f567a0f}"));
    }

    #[test]
    fn parses_display_icon_variants() {
        let expected = |p: &str, i| {
            Some(IconSource::File {
                path: PathBuf::from(p),
                index: i,
            })
        };
        assert_eq!(
            parse_icon(r#""C:\App\app.exe",0"#),
            expected(r"C:\App\app.exe", 0)
        );
        assert_eq!(
            parse_icon(r"C:\App\app.exe,-101"),
            expected(r"C:\App\app.exe", -101)
        );
        assert_eq!(
            parse_icon(r"C:\App\app.ico"),
            expected(r"C:\App\app.ico", 0)
        );
    }

    #[test]
    fn infers_location_from_uninstaller_but_not_from_caches() {
        let app = to_app(entry("Example")).unwrap();
        assert_eq!(
            app.install_location,
            Some(PathBuf::from(r"C:\Program Files\Example"))
        );
        assert!(app.location_inferred);

        let mut cached = entry("Example");
        cached.uninstall_string =
            Some(r#""C:\ProgramData\Package Cache\{abc}\setup.exe" /uninstall"#.into());
        assert_eq!(to_app(cached).unwrap().install_location, None);
    }

    #[test]
    fn explicit_location_and_size_are_used() {
        let mut e = entry("Example");
        e.install_location = Some(r"C:\Apps\Example\".into());
        e.estimated_size_kb = Some(2048);
        e.install_date = Some("20240229".into());
        let app = to_app(e).unwrap();
        assert_eq!(
            app.install_location,
            Some(PathBuf::from(r"C:\Apps\Example"))
        );
        assert!(!app.location_inferred);
        assert_eq!(app.size_bytes, Some(2048 * 1024));
        assert_eq!(app.install_date, Some(1_709_164_800));
    }
}
