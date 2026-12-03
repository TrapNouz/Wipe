//! The safety rules every deletion must pass. Checked inside the one audited delete
//! function ([`super::remover`]), so no caller can skip them.

use std::path::{Path, PathBuf};

use super::regkey::KeyPath;
use crate::apps::model::InstalledApp;
use crate::scan::names::{self, AppNames};
use crate::{appdata, paths};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    RegistryKey(String),
    /// Files and folders found by the leftover scanner.
    Path(PathBuf),
}

impl Target {
    pub fn display(&self) -> String {
        match self {
            Target::RegistryKey(k) => k.clone(),
            Target::Path(p) => p.display().to_string(),
        }
    }
}

/// Top-level `SOFTWARE` children that belong to Windows or are shared by many apps.
const SHARED_SOFTWARE_KEYS: [&str; 7] = [
    "microsoft",
    "windows",
    "classes",
    "policies",
    "clients",
    "registeredapplications",
    "wow6432node",
];

pub struct Guard {
    /// Uninstall keys of every other installed app, as `KeyPath::key()`.
    other_keys: Vec<String>,
    /// Folders other installed apps point at, with the app's name.
    other_paths: Vec<(PathBuf, String)>,
    broad: Vec<PathBuf>,
    /// The user's own files: only removable with a Risky-tier confirmation.
    user_data: Vec<PathBuf>,
    /// Compact names and publishers of every other app, with a name to show. A folder
    /// or key with one of these names may belong to that app or vendor.
    other_names: Vec<(String, String)>,
    /// Folders inside which names of Windows components are allowed (Start Menu
    /// shortcuts, Store app data).
    system_name_exceptions: Vec<PathBuf>,
}

impl Guard {
    /// Rules for removing what belongs to the app with `target_id`. Every other app in
    /// `apps` is protected.
    pub fn new(apps: &[InstalledApp], target_id: &str) -> Self {
        let broad = paths::broad_folders();
        let others = apps.iter().filter(|a| a.id != target_id);
        let mut other_keys = Vec::new();
        let mut other_paths = Vec::new();
        let mut other_names = Vec::new();
        for app in others {
            let n = AppNames::new(&app.name, app.publisher.as_deref());
            for exact in n.exact {
                other_names.push((exact, app.name.clone()));
            }
            if let (Some(publisher), Some(shown)) = (n.publisher, &app.publisher) {
                other_names.push((publisher, format!("Another app from {shown}")));
            }
            other_keys.extend(
                app.registry_keys
                    .iter()
                    .filter_map(|k| KeyPath::parse(k))
                    .map(|k| k.key()),
            );
            for path in app.referenced_paths() {
                if !paths::is_too_broad(&path, &broad) {
                    other_paths.push((path, app.name.clone()));
                }
            }
        }
        Self {
            other_keys,
            other_paths,
            broad,
            user_data: user_data_folders(),
            other_names,
            system_name_exceptions: system_name_exceptions(),
        }
    }

    /// The installed app (or vendor) whose name this folder or key has, if any.
    fn named_after_other(&self, name: &str) -> Option<&str> {
        let c = names::compact(name);
        self.other_names
            .iter()
            .find(|(n, _)| *n == c)
            .map(|(_, shown)| shown.as_str())
    }

    pub fn check(&self, target: &Target, allow_user_data: bool) -> Result<(), String> {
        match target {
            Target::RegistryKey(key) => self.check_key(key),
            Target::Path(path) => self.check_path(path, allow_user_data),
        }
    }

    fn check_key(&self, raw: &str) -> Result<(), String> {
        let key = KeyPath::parse(raw)
            .ok_or_else(|| "Only HKLM and HKCU keys can be removed".to_string())?;
        let segs: Vec<String> = key.segments().iter().map(|s| s.to_lowercase()).collect();
        if segs.iter().any(|s| s == "." || s == "..") {
            return Err("Invalid key path".into());
        }
        match segs.first().map(String::as_str) {
            Some("software") => {}
            Some("system") if key.hive == "HKLM" => {
                return Err("HKLM\\SYSTEM is never touched".into());
            }
            _ => return Err("Only keys under SOFTWARE can be removed".into()),
        }
        // Path below SOFTWARE (or SOFTWARE\WOW6432Node).
        let rest = if segs.get(1).map(String::as_str) == Some("wow6432node") {
            &segs[2..]
        } else {
            &segs[1..]
        };
        if rest.is_empty() {
            return Err("A hive root is never removed".into());
        }
        let shared = SHARED_SOFTWARE_KEYS.contains(&rest[0].as_str())
            || names::is_system_name(&names::compact(&rest[0]));
        if shared && !is_single_uninstall_entry(rest) {
            return Err("Microsoft, Windows and shared keys are never removed".into());
        }
        // A vendor key (one level below SOFTWARE) holds the vendor's other products, so
        // it is refused while one of them, or anything with its name, is installed.
        let last = key.segments().last().copied().unwrap_or_default();
        if !is_single_uninstall_entry(rest)
            && let Some(owner) = self.named_after_other(last)
        {
            return Err(format!("{owner} is still installed and may use this key"));
        }
        let canonical = key.key();
        for other in &self.other_keys {
            if *other == canonical || other.starts_with(&format!("{canonical}\\")) {
                return Err("Another installed app uses this key".into());
            }
        }
        Ok(())
    }

    fn check_path(&self, path: &Path, allow_user_data: bool) -> Result<(), String> {
        if !path.is_absolute() {
            return Err("Only absolute paths can be removed".into());
        }
        if paths::is_too_broad(path, &self.broad)
            || self.broad.iter().any(|b| paths::is_within(b, path))
        {
            return Err("System and shared folders are never removed".into());
        }
        let wipe = appdata::root();
        if paths::is_within(path, &wipe) || paths::is_within(&wipe, path) {
            return Err("Wipe's own backups and logs are never removed".into());
        }
        let excepted = self
            .system_name_exceptions
            .iter()
            .any(|e| paths::is_within(path, e) && !paths::is_within(e, path));
        if !excepted
            && path
                .components()
                .any(|c| names::is_system_name(&names::compact(&c.as_os_str().to_string_lossy())))
        {
            return Err("Microsoft and Windows folders are never removed".into());
        }
        if let Some(name) = path.file_name()
            && let Some(owner) = self.named_after_other(&name.to_string_lossy())
        {
            return Err(format!(
                "{owner} is still installed and may use this folder"
            ));
        }
        for (other, name) in &self.other_paths {
            if paths::is_within(path, other) || paths::is_within(other, path) {
                return Err(format!("{name} uses this folder"));
            }
        }
        // A shortcut on the Desktop is not one of the user's own files.
        let shortcut = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            && !path.is_dir();
        if !allow_user_data && !shortcut && self.user_data.iter().any(|u| paths::is_within(path, u))
        {
            return Err("Your own files need a Risky confirmation".into());
        }
        if let Ok(meta) = std::fs::symlink_metadata(path)
            && meta.file_type().is_symlink()
        {
            return Err("Links and junctions are not removed".into());
        }
        Ok(())
    }
}

/// `Microsoft\Windows\CurrentVersion\Uninstall\<one entry>`: an app's own uninstall entry.
fn is_single_uninstall_entry(rest: &[String]) -> bool {
    rest.len() == 5 && rest[..4] == ["microsoft", "windows", "currentversion", "uninstall"]
}

fn system_name_exceptions() -> Vec<PathBuf> {
    let mut out = crate::scan::shortcuts::start_menu_folders();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        out.push(PathBuf::from(local).join("Packages"));
    }
    out
}

pub fn user_data_folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for sub in [
            "Documents",
            "Desktop",
            "Downloads",
            "Pictures",
            "Music",
            "Videos",
            "Saved Games",
        ] {
            out.push(profile.join(sub));
        }
    }
    for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Some(dir) = std::env::var_os(var) {
            out.push(PathBuf::from(dir));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::model::AppSource;

    fn app(id: &str, key: &str, location: Option<&str>) -> InstalledApp {
        InstalledApp {
            id: id.into(),
            name: id.into(),
            publisher: None,
            version: None,
            install_date: None,
            size_bytes: None,
            install_location: location.map(PathBuf::from),
            location_inferred: false,
            source: AppSource::Desktop,
            is_system: false,
            uninstall_string: None,
            quiet_uninstall_string: None,
            product_code: None,
            registry_keys: vec![key.into()],
            package_full_name: None,
            package_family_name: None,
            icon_source: None,
        }
    }

    const U: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

    fn guard() -> Guard {
        let mut vendor = app(
            "vendor",
            r"HKLM\SOFTWARE\Acme\Shared\Uninst",
            Some(r"C:\Apps\Acme"),
        );
        vendor.publisher = Some("Acme Inc.".into());
        Guard::new(
            &[
                app(
                    "target",
                    &format!(r"HKLM\{U}\Target"),
                    Some(r"C:\Apps\Target"),
                ),
                app("other", &format!(r"HKLM\{U}\Other"), Some(r"C:\Apps\Other")),
                vendor,
            ],
            "target",
        )
    }

    fn key(k: &str) -> Target {
        Target::RegistryKey(k.into())
    }

    #[test]
    fn allows_the_apps_own_uninstall_entry_and_vendor_product_keys() {
        let g = guard();
        assert!(g.check(&key(&format!(r"HKLM\{U}\Target")), false).is_ok());
        assert!(
            g.check(
                &key(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\T"),
                false
            )
            .is_ok()
        );
        assert!(g.check(&key(r"HKCU\SOFTWARE\Acme\Target"), false).is_ok());
    }

    #[test]
    fn refuses_system_roots_vendors_and_microsoft_keys() {
        let g = guard();
        for k in [
            r"HKLM\SYSTEM\CurrentControlSet\Services\Foo",
            r"HKLM",
            r"HKLM\SOFTWARE",
            r"HKLM\SOFTWARE\Acme",
            r"HKLM\SOFTWARE\WOW6432Node\Acme",
            r"HKLM\SOFTWARE\Microsoft\Office",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Target\Sub",
            r"HKLM\SOFTWARE\Classes\CLSID\{x}",
            r"HKCR\.txt",
            r"HKCU\Control Panel\Desktop",
        ] {
            assert!(g.check(&key(k), false).is_err(), "{k} must be refused");
        }
    }

    #[test]
    fn refuses_keys_other_apps_use() {
        let g = guard();
        assert!(g.check(&key(&format!(r"HKLM\{U}\Other")), false).is_err());
        assert!(g.check(&key(r"HKLM\SOFTWARE\Acme\Shared"), false).is_err());
    }

    #[test]
    fn refuses_broad_shared_and_user_folders() {
        let g = guard();
        let win = std::env::var("SystemRoot").unwrap();
        let profile = std::env::var("USERPROFILE").unwrap();
        for p in [
            r"C:\".to_string(),
            win.clone(),
            format!(r"{win}\System32\drivers"),
            std::env::var("ProgramFiles").unwrap(),
            profile.clone(),
            r"C:\Apps\Other\data".into(),
            r"C:\Apps".into(),
            "relative".into(),
        ] {
            assert!(
                g.check(&Target::Path(p.clone().into()), false).is_err(),
                "{p} must be refused"
            );
        }
        let docs = PathBuf::from(&profile).join(r"Documents\Target");
        assert!(g.check(&Target::Path(docs.clone()), false).is_err());
        assert!(g.check(&Target::Path(docs), true).is_ok());
        assert!(
            g.check(&Target::Path(r"C:\Apps\Target".into()), false)
                .is_ok()
        );
    }

    #[test]
    fn vendor_keys_are_allowed_only_when_the_vendor_has_nothing_else_installed() {
        let g = guard();
        assert!(g.check(&key(r"HKCU\SOFTWARE\Acme"), false).is_err());
        assert!(g.check(&key(r"HKCU\SOFTWARE\Initech"), false).is_ok());
        assert!(g.check(&key(r"HKCU\SOFTWARE\Other"), false).is_err());
    }

    #[test]
    fn refuses_wipe_data_microsoft_folders_and_folders_named_after_other_apps() {
        let g = guard();
        let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap());
        for p in [
            crate::appdata::root(),
            local.join(r"Microsoft\Teams"),
            PathBuf::from(r"C:\Data\Acme"),
            PathBuf::from(r"C:\Data\Other"),
        ] {
            assert!(g.check(&Target::Path(p.clone()), false).is_err(), "{p:?}");
        }
        let pkg = local.join(r"Packages\Microsoft.Solitaire_8wekyb3d8bbwe");
        assert!(g.check(&Target::Path(pkg), false).is_ok());
        let start = crate::scan::shortcuts::start_menu_folders()[0].join("Target");
        assert!(g.check(&Target::Path(start), false).is_ok());
    }

    #[test]
    fn desktop_shortcuts_need_no_risky_confirmation() {
        let g = guard();
        let desktop = PathBuf::from(std::env::var("USERPROFILE").unwrap()).join("Desktop");
        assert!(
            g.check(&Target::Path(desktop.join("Target.lnk")), false)
                .is_ok()
        );
        assert!(
            g.check(&Target::Path(desktop.join("notes.txt")), false)
                .is_err()
        );
    }
}
