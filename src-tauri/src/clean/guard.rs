//! The safety rules every deletion must pass. Checked inside the one audited delete
//! function ([`super::remover`]), so no caller can skip them.

use std::path::{Path, PathBuf};

use super::regkey::KeyPath;
use super::{eventlog, firewall, regvalue, service, tasks};
use crate::apps::model::InstalledApp;
use crate::scan::names::{self, AppNames};
use crate::{appdata, paths};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    RegistryKey(String),
    /// One value in a key: a line in Run, a path in SharedDLLs or MuiCache.
    RegistryValue {
        key: String,
        name: String,
    },
    /// Files and folders found by the leftover scanner.
    Path(PathBuf),
    /// A Windows service, by its name.
    Service(String),
    /// A scheduled task, by its path (`\Vendor\Updater`).
    Task(String),
    /// A Windows Firewall rule, by its id.
    FirewallRule(String),
}

impl Target {
    pub fn display(&self) -> String {
        match self {
            Target::RegistryKey(k) => k.clone(),
            Target::RegistryValue { key, name } => format!(r"{key}\{name}"),
            Target::Path(p) => p.display().to_string(),
            Target::Service(name) => name.clone(),
            Target::Task(path) => path.clone(),
            Target::FirewallRule(id) => id.clone(),
        }
    }
}

/// Keys that hold one entry per app or component (`...\Uninstall\<entry>`,
/// `Classes\CLSID\<class>`). One entry is removable even though the container is
/// shared; `*` matches any one segment. Paths are below `SOFTWARE`, lowercase.
const ENTRY_CONTAINERS: &[&[&str]] = &[
    &["microsoft", "windows", "currentversion", "uninstall"],
    &["microsoft", "windows", "currentversion", "app paths"],
    &["classes", "clsid"],
    &["classes", "wow6432node", "clsid"],
    &["classes", "typelib"],
    &["classes", "wow6432node", "typelib"],
    &["classes", "appid"],
    &["classes", "wow6432node", "appid"],
    &["classes", "applications"],
    &["classes", "installer", "products"],
    &["classes", "installer", "features"],
    &["classes", "installer", "upgradecodes"],
    &["microsoft", "installer", "products"],
    &["microsoft", "installer", "features"],
    &["microsoft", "installer", "upgradecodes"],
    &[
        "microsoft",
        "windows",
        "currentversion",
        "installer",
        "userdata",
        "*",
        "products",
    ],
    &[
        "microsoft",
        "windows",
        "currentversion",
        "installer",
        "userdata",
        "*",
        "components",
    ],
];

/// Classes keys that belong to Windows' shell, never to one app.
const SHELL_CLASSES: &[&str] = &[
    "*",
    "allfilesystemobjects",
    "appid",
    "applications",
    "clsid",
    "component categories",
    "directory",
    "drive",
    "folder",
    "installer",
    "interface",
    "local settings",
    "mime",
    "network",
    "printers",
    "protocols",
    "systemfileassociations",
    "typelib",
    "unknown",
    "wow6432node",
    "http",
    "https",
    "ftp",
    "file",
    "mailto",
    "exefile",
    "dllfile",
    "batfile",
    "cmdfile",
    "comfile",
    "lnkfile",
    "txtfile",
    "inifile",
    "regfile",
    "htmlfile",
];

/// `rest` (the path below `SOFTWARE`) is one entry of an [`ENTRY_CONTAINERS`] key, or one
/// app's file type (`Classes\Acme.Document`).
fn is_single_entry(rest: &[String]) -> bool {
    let in_container = ENTRY_CONTAINERS.iter().any(|c| {
        rest.len() == c.len() + 1
            && c.iter()
                .zip(rest)
                .all(|(want, got)| *want == "*" || want == got)
    });
    let file_type = rest.len() == 2
        && rest[0] == "classes"
        && !rest[1].starts_with('.')
        && !SHELL_CLASSES.contains(&rest[1].as_str())
        && !names::is_system_name(&names::compact(&rest[1]));
    in_container || file_type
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
            Target::RegistryValue { key, name } => self.check_value(key, name),
            Target::Path(path) => self.check_path(path, allow_user_data),
            Target::Service(name) => self.check_service(name),
            Target::Task(path) => self.check_task(path),
            Target::FirewallRule(id) => self.check_rule(id),
        }
    }

    /// The other installed app whose folder `text` (a command line, a path) points into.
    fn mentions_other(&self, text: &str) -> Option<&str> {
        let text = paths::expand_env(text).to_lowercase().replace('/', "\\");
        self.other_paths
            .iter()
            .find_map(|(dir, name)| refers_to(&text, &paths::key(dir)).then_some(name.as_str()))
    }

    fn check_value(&self, key: &str, name: &str) -> Result<(), String> {
        let k = KeyPath::parse(key).ok_or("Only HKLM and HKCU values can be removed")?;
        let segs: Vec<String> = k.segments().iter().map(|s| s.to_lowercase()).collect();
        if segs.first().map(String::as_str) != Some("software") || segs.len() < 2 {
            return Err("Only values under SOFTWARE can be removed".into());
        }
        if segs.iter().any(|s| s == "." || s == "..") {
            return Err("Invalid key path".into());
        }
        if name.is_empty() {
            return Err("A key's default value is never removed on its own".into());
        }
        let data = regvalue::text(key, name).unwrap_or_default();
        if let Some(owner) = self
            .mentions_other(name)
            .or_else(|| self.mentions_other(&data))
        {
            return Err(format!("{owner} uses this value"));
        }
        Ok(())
    }

    fn check_service(&self, name: &str) -> Result<(), String> {
        let svc = service::get(name).ok_or("This service no longer exists")?;
        if svc.is_driver() {
            return Err("Drivers are never removed".into());
        }
        let exe = svc
            .exe()
            .ok_or("Wipe cannot tell which program this service runs")?;
        if service::in_windows(&exe) {
            return Err("Services that run a Windows program are never removed".into());
        }
        if let Some(owner) = self.named_after_other(name) {
            return Err(format!(
                "{owner} is still installed and may use this service"
            ));
        }
        if let Some(owner) = svc
            .image_path
            .as_deref()
            .and_then(|p| self.mentions_other(p))
        {
            return Err(format!("{owner} uses this service"));
        }
        Ok(())
    }

    fn check_task(&self, path: &str) -> Result<(), String> {
        let lower = path.to_lowercase();
        if !lower.starts_with('\\') || lower.split('\\').any(|s| s == "..") {
            return Err("Invalid task path".into());
        }
        if lower.starts_with("\\microsoft\\") {
            return Err("Windows' own tasks are never removed".into());
        }
        let task = tasks::get(path).ok_or("This task no longer exists")?;
        if let Some(owner) = task.commands().iter().find_map(|c| self.mentions_other(c)) {
            return Err(format!("{owner} uses this task"));
        }
        if let Some(owner) = self.named_after_other(task.name()) {
            return Err(format!("{owner} is still installed and may use this task"));
        }
        Ok(())
    }

    fn check_rule(&self, id: &str) -> Result<(), String> {
        let rule = firewall::get(id).ok_or("This firewall rule no longer exists")?;
        let app = rule.app().ok_or("Only rules for one program are removed")?;
        if service::in_windows(&app) {
            return Err("Rules for Windows programs are never removed".into());
        }
        if let Some(owner) = self.mentions_other(&app.to_string_lossy()) {
            return Err(format!("{owner} uses this rule"));
        }
        Ok(())
    }

    /// Under `HKLM\SYSTEM`, only one event log source of an app may go: its message files
    /// must be outside Windows and not in another installed app's folder.
    fn check_event_source(&self, key: &str, segs: &[String]) -> Result<(), String> {
        let Some((log, source)) = eventlog::parse(segs) else {
            return Err("HKLM\\SYSTEM is never touched".into());
        };
        if eventlog::has_subkeys(key) {
            return Err("Only a plain event log source can be removed".into());
        }
        self.check_event_files(log, source, &eventlog::message_files(key))
    }

    /// The part of [`Self::check_event_source`] that reads no registry.
    fn check_event_files(&self, log: &str, source: &str, files: &[PathBuf]) -> Result<(), String> {
        if source.eq_ignore_ascii_case(log) || names::is_system_name(&names::compact(source)) {
            return Err("Windows' own event log sources are never removed".into());
        }
        if files.is_empty() {
            return Err("Wipe cannot tell which program this event log source belongs to".into());
        }
        let windows_program = |f: &PathBuf| {
            !f.is_absolute()
                || service::in_windows(f)
                || f.components().any(|c| {
                    names::is_system_name(&names::compact(&c.as_os_str().to_string_lossy()))
                })
        };
        if files.iter().any(windows_program) {
            return Err("Event log sources of Windows programs are never removed".into());
        }
        if let Some(owner) = files
            .iter()
            .find_map(|f| self.mentions_other(&f.to_string_lossy()))
        {
            return Err(format!("{owner} uses this event log source"));
        }
        if let Some(owner) = self.named_after_other(source) {
            return Err(format!(
                "{owner} is still installed and may use this event log source"
            ));
        }
        Ok(())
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
                return self.check_event_source(&key.display(), &segs);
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
        if shared && !is_single_entry(rest) {
            return Err("Microsoft, Windows and shared keys are never removed".into());
        }
        // A vendor key (one level below SOFTWARE) holds the vendor's other products, so
        // it is refused while one of them, or anything with its name, is installed.
        let last = key.segments().last().copied().unwrap_or_default();
        if !is_single_entry(rest)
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

/// `text` (lowercase) names `dir` (as [`paths::key`]) or something inside it.
pub fn refers_to(text: &str, dir: &str) -> bool {
    if dir.len() < 4 {
        return false;
    }
    text.match_indices(dir).any(|(i, _)| {
        let after = text[i + dir.len()..].chars().next();
        let before = text[..i].chars().next_back();
        matches!(after, None | Some('\\' | '"' | ' ' | ',' | ';' | '|'))
            && matches!(before, None | Some('"' | ' ' | '=' | ',' | ';' | '|' | '@'))
    })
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
            r"HKLM\SOFTWARE\Classes\CLSID",
            r"HKLM\SOFTWARE\Classes\CLSID\{x}\InprocServer32",
            r"HKLM\SOFTWARE\Classes\.txt",
            r"HKLM\SOFTWARE\Classes\Directory",
            r"HKLM\SOFTWARE\Classes\Microsoft.Office",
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

    #[test]
    fn allows_one_entry_of_shared_containers() {
        let g = guard();
        for k in [
            r"HKLM\SOFTWARE\Classes\CLSID\{01234567-89ab-cdef-0123-456789abcdef}",
            r"HKLM\SOFTWARE\Classes\WOW6432Node\CLSID\{01234567-89ab-cdef-0123-456789abcdef}",
            r"HKCU\SOFTWARE\Classes\TypeLib\{01234567-89ab-cdef-0123-456789abcdef}",
            r"HKLM\SOFTWARE\Classes\Installer\Products\76543210BA98FEDC1032547698BADCFE",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\76543210BA98FEDC1032547698BADCFE",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\target.exe",
            r"HKCU\SOFTWARE\Classes\Target.Document",
            r"HKCU\SOFTWARE\Classes\Applications\target.exe",
        ] {
            assert!(g.check(&key(k), false).is_ok(), "{k} should be allowed");
        }
    }

    #[test]
    fn values_are_checked_against_other_apps_folders() {
        let g = guard();
        let run = r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
        let value = |name: &str| Target::RegistryValue {
            key: run.into(),
            name: name.into(),
        };
        assert!(g.check(&value("WipeGuardMissing"), false).is_ok());
        assert!(g.check(&value(r"C:\Apps\Other\other.exe"), false).is_err());
        assert!(g.check(&value(""), false).is_err(), "default value");
        let system = Target::RegistryValue {
            key: r"HKLM\SYSTEM\CurrentControlSet\Control".into(),
            name: "x".into(),
        };
        assert!(g.check(&system, false).is_err());
    }

    #[test]
    fn refuses_windows_services_drivers_and_tasks() {
        let g = guard();
        assert!(g.check(&Target::Service("EventLog".into()), false).is_err());
        assert!(g.check(&Target::Service("Tcpip".into()), false).is_err());
        assert!(g.check(&Target::Service(r"..\x".into()), false).is_err());
        assert!(
            g.check(
                &Target::Task(r"\Microsoft\Windows\Defrag\ScheduledDefrag".into()),
                false
            )
            .is_err()
        );
        assert!(g.check(&Target::Task("relative".into()), false).is_err());
        assert!(
            g.check(&Target::FirewallRule("WipeGuardMissing".into()), false)
                .is_err()
        );
    }

    #[test]
    fn allows_only_an_apps_own_event_log_source() {
        let g = guard();
        let files = |p: &str| vec![PathBuf::from(p)];
        let windows = format!(r"{}\System32\wer.dll", std::env::var("SystemRoot").unwrap());
        assert!(
            g.check_event_files("application", "target", &files(r"C:\Apps\Target\msg.dll"))
                .is_ok()
        );
        for (log, source, file) in [
            ("application", "application", r"C:\Apps\Target\msg.dll"),
            (
                "application",
                "microsoft-windows-foo",
                r"C:\Apps\Target\msg.dll",
            ),
            ("application", "target", windows.as_str()),
            ("application", "target", r"C:\Apps\Other\msg.dll"),
            ("application", "other", r"C:\Apps\Target\msg.dll"),
            (
                "system",
                "windefend",
                r"C:\Program Files\Windows Defender\MpEvMsg.dll",
            ),
            (
                "application",
                "wmpnetworksvc",
                r"C:\Program Files\Windows Media Player\wmpnetwk.exe",
            ),
            (
                "application",
                "edgeupdate",
                r"C:\Program Files (x86)\Microsoft\EdgeUpdate\u.dll",
            ),
            ("system", "sercx", r"\SystemRoot\system32\drivers\SerCx.sys"),
        ] {
            assert!(
                g.check_event_files(log, source, &files(file)).is_err(),
                "{source} {file}"
            );
        }
        assert!(g.check_event_files("application", "target", &[]).is_err());
        // Only one source key, never a log or anything else under SYSTEM.
        for k in [
            r"HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application",
            r"HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\Application",
            r"HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\Target\Sub",
            r"HKLM\SYSTEM\CurrentControlSet\Services\Target",
        ] {
            assert!(g.check(&key(k), false).is_err(), "{k}");
        }
        // Every source on this PC whose files are in Windows or a Microsoft folder is
        // refused. (Any other one is allowed here only because this test guard knows
        // just three made-up apps.)
        for s in eventlog::all() {
            let windows = eventlog::message_files(&s.key).iter().any(|f| {
                let lower = f.to_string_lossy().to_lowercase();
                service::in_windows(f)
                    || lower.contains(r"\microsoft")
                    || lower.contains(r"\windows")
            });
            if windows {
                assert!(g.check(&key(&s.key), false).is_err(), "{}", s.key);
            }
        }
    }

    #[test]
    fn finds_folder_references_in_text() {
        let dir = r"c:\program files\acme";
        assert!(refers_to(r#""c:\program files\acme\a.exe" /x"#, dir));
        assert!(refers_to(r"c:\program files\acme", dir));
        assert!(refers_to(r"app=c:\program files\acme\a.exe|", dir));
        assert!(!refers_to(r"c:\program files\acme2\a.exe", dir));
        assert!(!refers_to(r"d:\c:\program files\acme\a.exe", dir));
    }
}
