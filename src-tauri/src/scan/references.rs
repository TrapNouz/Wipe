//! Leftovers found by what they point at rather than by their name: registry values,
//! COM classes, file types, Windows Installer records, services, scheduled tasks and
//! firewall rules that point into the removed app's folders.
//!
//! Each is named by a path into one of those folders, so these are listed as Safe (they
//! can only belong to the app). The deep scan adds broader searches whose results are
//! Likely or Risky.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
use winreg::{RegKey, RegValue};

use super::names::{AppNames, Match};
use super::{FindingKind, Found, Labels, Tier};
use crate::clean::guard::refers_to;
use crate::clean::session::Session;
use crate::clean::{eventlog, firewall, regvalue, service, tasks};
use crate::paths;

/// The removed app's folders, as compared with paths in the registry.
pub(super) struct Refs {
    dirs: Vec<String>,
}

impl Refs {
    /// The install folder and the folders already found as Safe or Likely, except the
    /// user's own folders and anything too broad.
    pub(super) fn new(session: &Session, found: &Found) -> Self {
        let broad = paths::broad_folders();
        let user = crate::clean::guard::user_data_folders();
        let mut dirs: Vec<PathBuf> = session.install_location.iter().cloned().collect();
        dirs.extend(
            found
                .0
                .values()
                .filter(|f| f.kind == FindingKind::Folder && f.tier <= Tier::Likely)
                .map(|f| PathBuf::from(&f.target)),
        );
        let mut seen = HashSet::new();
        let dirs = dirs
            .into_iter()
            .filter(|d| !paths::is_too_broad(d, &broad))
            .filter(|d| !user.iter().any(|u| paths::is_within(d, u)))
            .map(|d| paths::key(&d))
            .filter(|k| k.len() > 6 && seen.insert(k.clone()))
            .collect();
        Self { dirs }
    }

    #[cfg(test)]
    pub(super) fn of(dirs: &[&str]) -> Self {
        Self {
            dirs: dirs.iter().map(|d| paths::key(Path::new(d))).collect(),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.dirs.is_empty()
    }

    /// `text` (a path, a command line) points into one of the app's folders.
    pub(super) fn hit(&self, text: &str) -> bool {
        if text.len() < 4 {
            return false;
        }
        let text = paths::expand_env(text).to_lowercase().replace('/', "\\");
        let text = text.strip_prefix(r"\??\").unwrap_or(&text);
        self.dirs.iter().any(|d| refers_to(text, d))
    }

    pub(super) fn hit_path(&self, path: &Path) -> bool {
        self.hit(&path.to_string_lossy())
    }
}

fn root(hive: &str) -> RegKey {
    RegKey::predef(if hive == "HKLM" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    })
}

fn open(hive: &str, sub: &str) -> Option<RegKey> {
    root(hive)
        .open_subkey_with_flags(sub, KEY_READ | KEY_WOW64_64KEY)
        .ok()
}

fn child(key: &RegKey, sub: &str) -> Option<RegKey> {
    key.open_subkey_with_flags(sub, KEY_READ | KEY_WOW64_64KEY)
        .ok()
}

fn subkeys(key: &RegKey) -> Vec<String> {
    key.enum_keys().flatten().collect()
}

fn values(key: &RegKey) -> Vec<(String, RegValue<'static>)> {
    key.enum_values().flatten().collect()
}

/// The default value of `key\sub` (or of `key` when `sub` is empty) as text.
fn default_of(key: &RegKey, sub: &str) -> Option<String> {
    let opened = if sub.is_empty() {
        None
    } else {
        Some(child(key, sub)?)
    };
    let k = opened.as_ref().unwrap_or(key);
    regvalue::text_of(&k.get_raw_value("").ok()?)
}

fn named_text(key: &RegKey, name: &str) -> Option<String> {
    regvalue::text_of(&key.get_raw_value(name).ok()?)
}

/// Run every reference search. `deep` adds the broad ones.
pub(super) fn scan(
    session: &Session,
    names: &AppNames,
    refs: &Refs,
    l: &Labels,
    found: &mut Found,
    deep: bool,
) {
    if !refs.is_empty() {
        startup(refs, l, found);
        app_paths(refs, l, found);
        path_values(refs, l, found);
        com(refs, l, found);
        file_types(refs, l, found);
        firewall_rules(refs, l, found);
        event_logs(refs, l, found);
    }
    installer(session, refs, l, found, deep);
    services(refs, names, l, found);
    scheduled_tasks(refs, names, l, found);
    if deep && !refs.is_empty() {
        all_values(refs, l, found);
    }
}

/// Run keys: programs that start with Windows.
fn startup(refs: &Refs, l: &Labels, found: &mut Found) {
    found.area("Startup");
    let mut started: Vec<String> = Vec::new();
    for (hive, sub) in [
        ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
        ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce"),
        ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
        ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce"),
        (
            "HKLM",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            "HKLM",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce",
        ),
    ] {
        let Some(key) = open(hive, sub) else { continue };
        for (name, value) in values(&key) {
            found.checked();
            if regvalue::text_of(&value).is_some_and(|t| refs.hit(&t)) {
                started.push(name.to_lowercase());
                found.add_value(
                    format!(r"{hive}\{sub}"),
                    name,
                    Tier::Safe,
                    format!("Starts a program from {} folder when you sign in", l.app_of),
                );
            }
        }
    }
    // Task Manager's on/off switch for those startup entries.
    for (hive, sub) in [
        (
            "HKCU",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        ),
        (
            "HKCU",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
        ),
        (
            "HKLM",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        ),
        (
            "HKLM",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
        ),
    ] {
        let Some(key) = open(hive, sub) else { continue };
        for (name, _) in values(&key) {
            found.checked();
            if started.contains(&name.to_lowercase()) {
                found.add_value(
                    format!(r"{hive}\{sub}"),
                    name,
                    Tier::Safe,
                    format!("Task Manager's startup switch for {}", l.app),
                );
            }
        }
    }
}

/// App Paths: lets Windows start a program by its file name (`acme.exe` in Run).
fn app_paths(refs: &Refs, l: &Labels, found: &mut Found) {
    found.area("App Paths");
    for (hive, sub) in [
        (
            "HKLM",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
        ),
        (
            "HKLM",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
        ),
        (
            "HKCU",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
        ),
    ] {
        let Some(key) = open(hive, sub) else { continue };
        for name in subkeys(&key) {
            found.checked();
            let Some(entry) = child(&key, &name) else {
                continue;
            };
            let points = default_of(&entry, "").is_some_and(|t| refs.hit(&t))
                || named_text(&entry, "Path").is_some_and(|t| refs.hit(&t));
            if points {
                found.add(
                    FindingKind::RegistryKey,
                    format!(r"{hive}\{sub}\{name}"),
                    Tier::Safe,
                    format!("Lets Windows find {} program by name", l.app_of),
                );
            }
        }
    }
}

/// Lists of paths Windows keeps, one value per file or folder.
fn path_values(refs: &Refs, l: &Labels, found: &mut Found) {
    found.area("Windows records");
    let shared = format!("Shared file count for a file in {} folder", l.app_of);
    let compat = format!("Compatibility setting for a program in {} folder", l.app_of);
    let usage = format!("Taskbar usage record of a program in {} folder", l.app_of);
    let lists: [(&str, &str, &str); 9] = [
        (
            "HKLM",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs",
            &shared,
        ),
        (
            "HKLM",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\SharedDLLs",
            &shared,
        ),
        (
            "HKLM",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders",
            "Windows Installer record of the app's folder",
        ),
        (
            "HKCU",
            r"SOFTWARE\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
            "Windows' cached name of the app's program",
        ),
        (
            "HKCU",
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
            &compat,
        ),
        (
            "HKLM",
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
            &compat,
        ),
        (
            "HKCU",
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
            &compat,
        ),
        (
            "HKCU",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppSwitched",
            &usage,
        ),
        (
            "HKCU",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\ShowJumpView",
            &usage,
        ),
    ];
    for (hive, sub, reason) in lists {
        let Some(key) = open(hive, sub) else { continue };
        for (name, _) in values(&key) {
            found.checked();
            if refs.hit(&name) {
                found.add_value(
                    format!(r"{hive}\{sub}"),
                    name,
                    Tier::Safe,
                    reason.to_string(),
                );
            }
        }
    }
}

/// The `Classes` keys of the machine (both views) and of the user.
const CLASSES: [(&str, &str); 3] = [
    ("HKLM", r"SOFTWARE\Classes"),
    ("HKLM", r"SOFTWARE\Classes\WOW6432Node"),
    ("HKCU", r"SOFTWARE\Classes"),
];

/// COM classes and type libraries whose files are in the app's folders, with the
/// ProgIDs and AppIDs that belong to those classes.
fn com(refs: &Refs, l: &Labels, found: &mut Found) {
    found.area("Components");
    for (hive, classes) in CLASSES {
        if let Some(clsids) = open(hive, &format!(r"{classes}\CLSID")) {
            for clsid in subkeys(&clsids) {
                found.checked();
                let Some(class) = child(&clsids, &clsid) else {
                    continue;
                };
                let points = ["InprocServer32", "LocalServer32", "InprocHandler32"]
                    .iter()
                    .any(|s| default_of(&class, s).is_some_and(|t| refs.hit(&t)));
                if !points {
                    continue;
                }
                found.add(
                    FindingKind::RegistryKey,
                    format!(r"{hive}\{classes}\CLSID\{clsid}"),
                    Tier::Safe,
                    format!("Component in {} folder", l.app_of),
                );
                for sub in ["ProgID", "VersionIndependentProgID"] {
                    if let Some(progid) = default_of(&class, sub) {
                        progid_of_class(hive, classes, progid.trim(), &clsid, l, found);
                    }
                }
                if let Some(appid) = named_text(&class, "AppID")
                    && open(hive, &format!(r"{classes}\AppID\{appid}")).is_some()
                {
                    found.add(
                        FindingKind::RegistryKey,
                        format!(r"{hive}\{classes}\AppID\{appid}"),
                        Tier::Safe,
                        format!("Settings of a component in {} folder", l.app_of),
                    );
                }
            }
        }
        let Some(typelibs) = open(hive, &format!(r"{classes}\TypeLib")) else {
            continue;
        };
        for lib in subkeys(&typelibs) {
            found.checked();
            let Some(lib_key) = child(&typelibs, &lib) else {
                continue;
            };
            let points = subkeys(&lib_key).iter().any(|version| {
                child(&lib_key, version).is_some_and(|v| {
                    subkeys(&v).iter().any(|lcid| {
                        child(&v, lcid).is_some_and(|c| {
                            ["win32", "win64"]
                                .iter()
                                .any(|p| default_of(&c, p).is_some_and(|t| refs.hit(&t)))
                        })
                    })
                })
            });
            if points {
                found.add(
                    FindingKind::RegistryKey,
                    format!(r"{hive}\{classes}\TypeLib\{lib}"),
                    Tier::Safe,
                    format!("Type library in {} folder", l.app_of),
                );
            }
        }
    }
}

/// A ProgID named by one of the app's classes, when it still points back at that class.
fn progid_of_class(
    hive: &str,
    classes: &str,
    progid: &str,
    clsid: &str,
    l: &Labels,
    found: &mut Found,
) {
    if progid.is_empty() || progid.contains('\\') {
        return;
    }
    let Some(key) = open(hive, &format!(r"{classes}\{progid}")) else {
        return;
    };
    if default_of(&key, "CLSID").is_some_and(|c| c.trim().eq_ignore_ascii_case(clsid)) {
        found.add(
            FindingKind::RegistryKey,
            format!(r"{hive}\{classes}\{progid}"),
            Tier::Safe,
            format!("Name of a component in {} folder", l.app_of),
        );
    }
}

/// File types and "Open with" entries whose command or icon is in the app's folders,
/// and the extensions' "Open with" lines naming those types.
fn file_types(refs: &Refs, l: &Labels, found: &mut Found) {
    found.area("File types");
    let opens = |key: &RegKey| {
        [r"shell\open\command", r"shell\edit\command", "DefaultIcon"]
            .iter()
            .any(|s| default_of(key, s).is_some_and(|t| refs.hit(&t)))
    };
    for (hive, classes) in [CLASSES[0], CLASSES[2]] {
        let Some(root) = open(hive, classes) else {
            continue;
        };
        let mut types: HashSet<String> = HashSet::new();
        let names = subkeys(&root);
        for name in names.iter().filter(|n| !n.starts_with('.')) {
            found.checked();
            let lower = name.to_lowercase();
            if [
                "clsid",
                "typelib",
                "interface",
                "appid",
                "applications",
                "installer",
                "wow6432node",
                "local settings",
            ]
            .contains(&lower.as_str())
            {
                continue;
            }
            if child(&root, name).is_some_and(|k| opens(&k)) {
                types.insert(lower);
                found.add(
                    FindingKind::RegistryKey,
                    format!(r"{hive}\{classes}\{name}"),
                    Tier::Safe,
                    format!("File type that opens with {}", l.app),
                );
            }
        }
        if let Some(apps) = child(&root, "Applications") {
            for exe in subkeys(&apps) {
                found.checked();
                if child(&apps, &exe).is_some_and(|k| opens(&k)) {
                    found.add(
                        FindingKind::RegistryKey,
                        format!(r"{hive}\{classes}\Applications\{exe}"),
                        Tier::Safe,
                        format!("\"Open with\" entry for {}", l.app),
                    );
                }
            }
        }
        if types.is_empty() {
            continue;
        }
        for ext in names.iter().filter(|n| n.starts_with('.')) {
            found.checked();
            let Some(list) = child(&root, &format!(r"{ext}\OpenWithProgids")) else {
                continue;
            };
            for (name, _) in values(&list) {
                if types.contains(&name.to_lowercase()) {
                    found.add_value(
                        format!(r"{hive}\{classes}\{ext}\OpenWithProgids"),
                        name,
                        Tier::Safe,
                        format!("\"Open with\" line for {ext} files"),
                    );
                }
            }
        }
    }
}

/// `{12345678-ABCD-EF01-2345-6789ABCDEF01}` as Windows Installer stores it
/// (`87654321DCBA10FE325476981BADCFE0`).
pub(super) fn packed_guid(guid: &str) -> Option<String> {
    let hex: String = guid
        .trim_matches(|c| c == '{' || c == '}')
        .split('-')
        .collect();
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let rev = |s: &str| s.chars().rev().collect::<String>();
    let pairs = |s: &str| {
        s.as_bytes()
            .chunks(2)
            .map(|p| format!("{}{}", p[1] as char, p[0] as char))
            .collect::<String>()
    };
    Some(
        format!(
            "{}{}{}{}",
            rev(&hex[0..8]),
            rev(&hex[8..12]),
            rev(&hex[12..16]),
            pairs(&hex[16..32])
        )
        .to_uppercase(),
    )
}

/// In `key`, the values named after one of `codes`: the whole key when they are its
/// only values, otherwise just those values.
fn product_lines(
    hive: &str,
    sub: &str,
    key: &RegKey,
    codes: &[String],
    tier: Tier,
    reason: &str,
    found: &mut Found,
) {
    let names: Vec<String> = values(key).into_iter().map(|(n, _)| n).collect();
    let ours: Vec<&String> = names
        .iter()
        .filter(|n| codes.iter().any(|c| c.eq_ignore_ascii_case(n)))
        .collect();
    if ours.is_empty() {
        return;
    }
    if ours.len() == names.len() && subkeys(key).is_empty() {
        found.add(
            FindingKind::RegistryKey,
            format!(r"{hive}\{sub}"),
            tier,
            reason.to_string(),
        );
    } else {
        for name in ours {
            found.add_value(
                format!(r"{hive}\{sub}"),
                name.clone(),
                tier,
                reason.to_string(),
            );
        }
    }
}

/// Windows Installer's own records of an MSI app: they stay when an uninstall fails
/// half way, and make Windows think the app is still there.
fn installer(session: &Session, refs: &Refs, l: &Labels, found: &mut Found, deep: bool) {
    found.area("Windows Installer");
    let codes: Vec<String> = session
        .registry_keys
        .iter()
        .filter_map(|k| k.rsplit('\\').next())
        .filter_map(packed_guid)
        .collect();
    if codes.is_empty() {
        return;
    }
    let reason = format!("Windows Installer record of {}", l.app);
    let user_data = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData";
    let sids = open("HKLM", user_data)
        .map(|k| subkeys(&k))
        .unwrap_or_default();
    for code in &codes {
        let mut keys = vec![
            (
                "HKLM",
                format!(r"SOFTWARE\Classes\Installer\Products\{code}"),
            ),
            (
                "HKLM",
                format!(r"SOFTWARE\Classes\Installer\Features\{code}"),
            ),
            (
                "HKCU",
                format!(r"SOFTWARE\Microsoft\Installer\Products\{code}"),
            ),
            (
                "HKCU",
                format!(r"SOFTWARE\Microsoft\Installer\Features\{code}"),
            ),
        ];
        for sid in &sids {
            keys.push(("HKLM", format!(r"{user_data}\{sid}\Products\{code}")));
        }
        for (hive, sub) in keys {
            found.checked();
            if open(hive, &sub).is_some() {
                found.add(
                    FindingKind::RegistryKey,
                    format!(r"{hive}\{sub}"),
                    Tier::Safe,
                    reason.clone(),
                );
            }
        }
    }
    // Upgrade codes list the products of one family.
    for (hive, base) in [
        ("HKLM", r"SOFTWARE\Classes\Installer\UpgradeCodes"),
        ("HKCU", r"SOFTWARE\Microsoft\Installer\UpgradeCodes"),
    ] {
        let Some(key) = open(hive, base) else {
            continue;
        };
        for upgrade in subkeys(&key) {
            found.checked();
            if let Some(k) = child(&key, &upgrade) {
                let sub = format!(r"{base}\{upgrade}");
                product_lines(hive, &sub, &k, &codes, Tier::Safe, &reason, found);
            }
        }
    }
    // Every file an MSI installs is a component that lists the products using it.
    // Tens of thousands of keys, so only in a deep scan. Only components this app alone
    // used, whose file was in its folders and is gone, are listed: a shared runtime's
    // components, or ones whose file is still there, stay.
    if !deep || refs.is_empty() {
        return;
    }
    found.area("Windows Installer components");
    let reason = format!("Windows Installer record of a removed file of {}", l.app);
    for sid in &sids {
        let base = format!(r"{user_data}\{sid}\Components");
        let Some(key) = open("HKLM", &base) else {
            continue;
        };
        for component in subkeys(&key) {
            found.checked();
            let Some(k) = child(&key, &component) else {
                continue;
            };
            let lines = values(&k);
            let only_ours = !lines.is_empty()
                && lines
                    .iter()
                    .all(|(n, _)| codes.iter().any(|c| c.eq_ignore_ascii_case(n)));
            if !only_ours || !subkeys(&k).is_empty() {
                continue;
            }
            let file_gone = lines.iter().all(|(_, v)| {
                regvalue::text_of(v).is_some_and(|t| {
                    let path = Path::new(&t);
                    path.is_absolute() && refs.hit_path(path) && !path.exists()
                })
            });
            if file_gone {
                found.add(
                    FindingKind::RegistryKey,
                    format!(r"HKLM\{base}\{component}"),
                    Tier::Likely,
                    reason.clone(),
                );
            }
        }
    }
}

fn services(refs: &Refs, names: &AppNames, l: &Labels, found: &mut Found) {
    found.area("Services");
    for svc in service::all() {
        found.checked();
        if svc.is_driver() {
            continue;
        }
        let Some(exe) = svc.exe() else { continue };
        if service::in_windows(&exe) {
            continue;
        }
        if refs.hit_path(&exe) {
            found.add_labeled(
                FindingKind::Service,
                svc.name.clone(),
                svc.label(),
                Tier::Safe,
                format!("Service that runs a program from {} folder", l.app_of),
            );
        } else if !exe.exists()
            && (names.matches(&svc.name) == Some(Match::Exact)
                || names.matches(&svc.label()) == Some(Match::Exact))
        {
            found.add_labeled(
                FindingKind::Service,
                svc.name.clone(),
                svc.label(),
                Tier::Likely,
                format!("Service named after {} whose program is gone", l.app),
            );
        }
    }
}

fn scheduled_tasks(refs: &Refs, names: &AppNames, l: &Labels, found: &mut Found) {
    found.area("Scheduled tasks");
    for task in tasks::all() {
        found.checked();
        if task.path.to_lowercase().starts_with(r"\microsoft\") {
            continue;
        }
        let commands = task.commands();
        if commands.iter().any(|c| refs.hit(c)) {
            found.add_labeled(
                FindingKind::Task,
                task.path.clone(),
                task.name().to_string(),
                Tier::Safe,
                format!(
                    "Scheduled task that runs a program from {} folder",
                    l.app_of
                ),
            );
            continue;
        }
        let program_gone = commands
            .first()
            .and_then(|c| paths::command_exe(&paths::expand_env(c)))
            .is_some_and(|exe| exe.is_absolute() && !exe.exists());
        let named = task
            .path
            .split('\\')
            .any(|part| names.matches(part) == Some(Match::Exact));
        if program_gone && named {
            found.add_labeled(
                FindingKind::Task,
                task.path.clone(),
                task.name().to_string(),
                Tier::Likely,
                format!("Scheduled task named after {} whose program is gone", l.app),
            );
        }
    }
}

/// Event log sources whose message files are in the app's folders.
fn event_logs(refs: &Refs, l: &Labels, found: &mut Found) {
    found.area("Event logs");
    for source in eventlog::all() {
        found.checked();
        if eventlog::message_files(&source.key)
            .iter()
            .any(|f| refs.hit_path(f))
        {
            found.add(
                FindingKind::RegistryKey,
                source.key,
                Tier::Safe,
                format!(
                    "Lets Windows show {} messages in the {} event log",
                    l.app_of, source.log
                ),
            );
        }
    }
}

fn firewall_rules(refs: &Refs, l: &Labels, found: &mut Found) {
    found.area("Firewall");
    for rule in firewall::all() {
        found.checked();
        if rule.app().is_some_and(|app| refs.hit_path(&app)) {
            found.add_labeled(
                FindingKind::FirewallRule,
                rule.id.clone(),
                rule.name(),
                Tier::Safe,
                format!("Firewall rule for a program in {} folder", l.app_of),
            );
        }
    }
}

/// Deep scan: every value under the user's and the machine's `SOFTWARE` whose name or
/// text points into the app's folders. Anything found only this way is Risky: it may be
/// another program's list of recent files.
fn all_values(refs: &Refs, l: &Labels, found: &mut Found) {
    found.area("Whole registry");
    let listed: HashSet<String> = found
        .0
        .values()
        .filter(|f| f.kind == FindingKind::RegistryKey)
        .map(|f| f.target.to_lowercase())
        .collect();
    let mut walk = ValueWalk {
        refs,
        reason: format!("Points to {} folder", l.app_of),
        listed,
        found,
    };
    for hive in ["HKCU", "HKLM"] {
        if let Some(software) = open(hive, "SOFTWARE") {
            walk.key(hive, "SOFTWARE", &software, 0);
        }
    }
}

/// Huge keys the whole-registry walk leaves out: Windows Installer's file records are
/// searched by `installer`, and the others hold Windows' own data.
const WALK_SKIPS: [&str; 3] = [
    r"\microsoft\windows\currentversion\installer\userdata",
    r"\microsoft\windows nt\currentversion\appcompatflags\inventoryapplicationfile",
    r"\microsoft\windows\currentversion\component based servicing",
];

struct ValueWalk<'a> {
    refs: &'a Refs,
    reason: String,
    /// Keys already listed (lowercase): their values go with them.
    listed: HashSet<String>,
    found: &'a mut Found,
}

impl ValueWalk<'_> {
    fn key(&mut self, hive: &str, path: &str, key: &RegKey, depth: usize) {
        self.found.checked();
        let full = format!(r"{hive}\{path}");
        // A listed key goes with everything in it. The walk stops there, so the keys
        // below a listed one are never reached.
        let lower = full.to_lowercase();
        if self.listed.contains(&lower) || WALK_SKIPS.iter().any(|s| lower.ends_with(s)) {
            return;
        }
        for (name, value) in values(key) {
            let text = regvalue::text_of(&value).unwrap_or_default();
            if !name.is_empty() && (self.refs.hit(&name) || self.refs.hit(&text)) {
                self.found
                    .add_value(full.clone(), name, Tier::Risky, self.reason.clone());
            }
        }
        if depth >= 12 {
            return;
        }
        for name in subkeys(key) {
            // Classes are searched by the component and file type steps.
            if depth == 0 && name.eq_ignore_ascii_case("Classes") {
                continue;
            }
            if let Some(sub) = child(key, &name) {
                self.key(hive, &format!(r"{path}\{name}"), &sub, depth + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_product_codes_like_windows_installer() {
        assert_eq!(
            packed_guid("{12345678-ABCD-EF01-2345-6789ABCDEF01}").as_deref(),
            Some("87654321DCBA10FE32547698BADCFE10")
        );
        assert_eq!(packed_guid("Acme Editor"), None);
    }

    #[test]
    fn matches_paths_into_the_apps_folders_only() {
        let refs = Refs::of(&[r"C:\Program Files\Acme"]);
        assert!(refs.hit(r#""C:\Program Files\Acme\acme.exe" --tray"#));
        assert!(refs.hit(r"c:/program files/acme/x.dll"));
        assert!(refs.hit(r"\??\C:\Program Files\Acme\svc.exe"));
        assert!(refs.hit(r"C:\Program Files\Acme\acme.exe.FriendlyAppName"));
        assert!(!refs.hit(r"C:\Program Files\AcmeOther\acme.exe"));
        assert!(!refs.hit(r"C:\Program Files\Other\acme.exe"));
    }
}
