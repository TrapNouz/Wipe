//! The leftover scan: what an uninstalled app left in its folders, the registry and
//! shortcuts, each with a confidence tier. Nothing here deletes anything on its own:
//! [`clean`] hands every item to the one audited delete in [`crate::clean::remover`].

pub mod names;
mod references;
pub mod shortcuts;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

use crate::apps::model::{AppSource, InstalledApp};
use crate::apps::size::dir_size;
use crate::clean::guard::{self, Guard, Target};
use crate::clean::regkey::KeyPath;
use crate::clean::remover::{self, Remover};
use crate::clean::session::{Session, UninstallStatus};
use crate::clean::{firewall, regvalue, service, tasks};
use crate::uninstall::verify;
use crate::{paths, time};
use names::{AppNames, Match};

/// How sure Wipe is that an item belonged to the removed app. Ordered most sure first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tier {
    Safe,
    Likely,
    Risky,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingKind {
    Folder,
    Shortcut,
    RegistryKey,
    RegistryValue,
    Service,
    Task,
    FirewallRule,
}

/// One leftover the review lists.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub kind: FindingKind,
    pub target: String,
    pub tier: Tier,
    /// One line on why Wipe thinks this belonged to the app.
    pub reason: String,
    pub size_bytes: u64,
    /// Inside the user's own folders: always Risky, removed only after confirmation.
    pub user_data: bool,
    /// Wipe runs without administrator rights and Windows would refuse to remove this.
    pub needs_admin: bool,
    /// What to call the item when `target` is not readable: a value's name, a service's
    /// or a firewall rule's display name.
    pub label: Option<String>,
    /// For a registry value: its name (`target` is the key).
    #[serde(skip)]
    value: Option<String>,
}

impl Finding {
    pub fn to_target(&self) -> Target {
        let target = self.target.clone();
        match self.kind {
            FindingKind::RegistryKey => Target::RegistryKey(target),
            FindingKind::RegistryValue => Target::RegistryValue {
                key: target,
                name: self.value.clone().unwrap_or_default(),
            },
            FindingKind::Folder | FindingKind::Shortcut => Target::Path(PathBuf::from(target)),
            FindingKind::Service => Target::Service(target),
            FindingKind::Task => Target::Task(target),
            FindingKind::FirewallRule => Target::FirewallRule(target),
        }
    }

    fn exists(&self) -> bool {
        match self.to_target() {
            Target::RegistryKey(k) => KeyPath::parse(&k).is_some_and(|k| k.exists()),
            Target::RegistryValue { key, name } => regvalue::exists(&key, &name),
            Target::Path(p) => std::fs::symlink_metadata(p).is_ok(),
            Target::Service(name) => service::exists(&name),
            Target::Task(path) => tasks::exists(&path),
            Target::FirewallRule(id) => firewall::exists(&id),
        }
    }
}

/// Leftovers are looked for only once the app is gone (or in a dry run, which changes
/// nothing): scanning an installed app would offer to delete its live files.
pub fn can_scan(session: &Session) -> bool {
    session.undone_at.is_none()
        && matches!(
            session.uninstaller.status,
            UninstallStatus::Removed
                | UninstallStatus::EntryLeftBehind
                | UninstallStatus::UninstallerMissing
                | UninstallStatus::DryRun
                | UninstallStatus::NotInstalled
        )
}

/// An app that is not installed, to look for its leftovers by name: one removed
/// outside Wipe, or one whose History entry was deleted. Refused when the name is too
/// short or generic to search for, or when an installed app has this name.
pub fn by_name(
    name: &str,
    publisher: Option<&str>,
    installed: &[InstalledApp],
) -> Result<InstalledApp, String> {
    let name = name.trim();
    let publisher = publisher.map(str::trim).filter(|p| !p.is_empty());
    if name.chars().count() < 3 || AppNames::new(name, publisher).exact.is_empty() {
        return Err(format!(
            "\"{name}\" is too short or too common to search for. Type the app's full name."
        ));
    }
    // Anything an installed app may be called is refused: "Code" would otherwise find
    // `%APPDATA%\Code`, the live data of Visual Studio Code.
    if let Some(app) = installed.iter().find(|a| names::may_name(name, &a.name)) {
        return Err(format!(
            "\"{name}\" matches {}, which is installed. Uninstall it from Apps; Wipe then looks for its leftovers.",
            app.name
        ));
    }
    Ok(InstalledApp {
        id: format!("name:{}", name.to_lowercase()),
        name: name.to_string(),
        publisher: publisher.map(String::from),
        version: None,
        install_date: None,
        size_bytes: None,
        install_location: None,
        location_inferred: false,
        source: AppSource::Desktop,
        is_system: false,
        uninstall_string: None,
        quiet_uninstall_string: None,
        product_code: None,
        registry_keys: Vec::new(),
        package_full_name: None,
        package_family_name: None,
        icon_source: None,
    })
}

/// The app came back since this session (reinstalled or repaired). The guard exempts
/// the session's own app id, so a scan would then offer the live app's files: Wipe
/// refuses. `installed` is every app detected now.
pub fn reinstalled(session: &Session, installed: &[InstalledApp]) -> bool {
    if session.dry_run {
        return false;
    }
    let status_says = match session.uninstaller.status {
        // Never installed through an entry Wipe knows: `by_name` checks installed apps.
        UninstallStatus::NotInstalled => false,
        // Gone at the time: anything but "gone" now means it came back (also to
        // another folder under the same key, which reads as EntryLeftBehind).
        UninstallStatus::Removed => verify::status(session) != UninstallStatus::Removed,
        UninstallStatus::EntryLeftBehind => !verify::folder_is_gone(session),
        _ => false,
    };
    status_says
        || installed
            .iter()
            .filter(|a| a.id == session.app_id)
            .any(works)
}

/// An installed app that is really there, not a leftover entry: its folder exists (or
/// is unknown) and it has a working uninstaller, a Store package or a portable folder.
/// A leftover entry (folder gone) or one whose uninstaller is missing is not.
fn works(app: &InstalledApp) -> bool {
    let folder = app.install_location.as_ref().is_none_or(|p| p.exists());
    let runnable = match crate::uninstall::command::plan(app) {
        crate::uninstall::command::Plan::Command(_)
        | crate::uninstall::command::Plan::Store { .. }
        | crate::uninstall::command::Plan::Folder(_) => true,
        crate::uninstall::command::Plan::Missing(_) | crate::uninstall::command::Plan::None => {
            false
        }
    };
    folder && runnable
}

/// The last scan of each session, so cleaning acts on ids instead of paths from the UI.
#[derive(Clone, Default)]
pub struct ScanState(Arc<Mutex<HashMap<String, Vec<Finding>>>>);

impl ScanState {
    pub fn put(&self, session_id: &str, findings: Vec<Finding>) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session_id.to_string(), findings);
    }

    pub fn get(&self, session_id: &str) -> Option<Vec<Finding>> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session_id)
            .cloned()
    }

    pub fn forget(&self, session_id: &str) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(session_id);
    }
}

/// What the scan is doing, for the live counters in the UI. `found` counts candidates
/// before the safety check, so the final list can be shorter.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub area: String,
    pub checked: u64,
    pub found: u64,
}

/// Don't flood the UI: at most one update per this many milliseconds, plus one per area.
const PROGRESS_EVERY_MS: u64 = 60;

#[derive(Default)]
struct Progress {
    area: String,
    checked: u64,
    last_sent: Option<Instant>,
    sink: Option<Box<dyn FnMut(ScanProgress)>>,
}

/// Candidates by place, so each is listed once with its most confident tier, and the
/// progress reported while they are collected.
#[derive(Default)]
struct Found(HashMap<String, Finding>, Progress);

impl Found {
    /// Starting on a new place to look.
    fn area(&mut self, area: &str) {
        self.1.area = area.to_string();
        self.report(true);
    }

    /// One more folder, key or shortcut looked at.
    fn checked(&mut self) {
        self.1.checked += 1;
        self.report(false);
    }

    fn report(&mut self, now: bool) {
        let found = self.0.len() as u64;
        let p = &mut self.1;
        let Some(sink) = p.sink.as_mut() else {
            return;
        };
        let at = Instant::now();
        let recent = p
            .last_sent
            .is_some_and(|t| at.duration_since(t) < Duration::from_millis(PROGRESS_EVERY_MS));
        if recent && !now {
            return;
        }
        p.last_sent = Some(at);
        sink(ScanProgress {
            area: p.area.clone(),
            checked: p.checked,
            found,
        });
    }

    fn add(&mut self, kind: FindingKind, target: String, tier: Tier, reason: String) {
        self.put(kind, target, None, None, tier, reason);
    }

    /// One value in a registry key.
    fn add_value(&mut self, key: String, name: String, tier: Tier, reason: String) {
        let label = Some(name.clone());
        self.put(
            FindingKind::RegistryValue,
            key,
            Some(name),
            label,
            tier,
            reason,
        );
    }

    /// A service, task or rule, with the name to show for it.
    fn add_labeled(
        &mut self,
        kind: FindingKind,
        target: String,
        label: String,
        tier: Tier,
        reason: String,
    ) {
        self.put(kind, target, None, Some(label), tier, reason);
    }

    fn put(
        &mut self,
        kind: FindingKind,
        target: String,
        value: Option<String>,
        label: Option<String>,
        tier: Tier,
        reason: String,
    ) {
        let reg = |t: &str| {
            KeyPath::parse(t)
                .map(|k| k.key())
                .unwrap_or_else(|| t.to_lowercase())
        };
        let key = match kind {
            FindingKind::RegistryKey => reg(&target),
            FindingKind::RegistryValue => format!(
                "{}\0{}",
                reg(&target),
                value.as_deref().unwrap_or_default().to_lowercase()
            ),
            FindingKind::Folder | FindingKind::Shortcut => paths::key(Path::new(&target)),
            FindingKind::Service => format!("service:{}", target.to_lowercase()),
            FindingKind::Task => format!("task:{}", target.to_lowercase()),
            FindingKind::FirewallRule => format!("firewall:{}", target.to_lowercase()),
        };
        if self.0.get(&key).is_some_and(|f| f.tier <= tier) {
            return;
        }
        self.0.insert(
            key,
            Finding {
                id: String::new(),
                kind,
                target,
                tier,
                reason,
                size_bytes: 0,
                user_data: false,
                needs_admin: false,
                label,
                value,
            },
        );
    }

    fn contains_path(&self, path: &Path) -> bool {
        self.0.contains_key(&paths::key(path))
    }
}

/// Words used in the reasons.
struct Labels {
    app: String,
    publisher: String,
    /// `Acme Editor's`, `Epic Games'`.
    app_of: String,
    publisher_of: String,
}

fn possessive(name: &str) -> String {
    if name.ends_with('s') {
        format!("{name}'")
    } else {
        format!("{name}'s")
    }
}

/// [`scan_with`] without progress. Tests use this; the app uses [`scan_reporting`].
#[cfg(test)]
pub fn scan(session: &Session, apps: &[InstalledApp], deep: bool) -> Vec<Finding> {
    scan_with(session, apps, deep, Found::default())
}

/// [`scan_with`], calling `on_progress` as it goes.
pub fn scan_reporting(
    session: &Session,
    apps: &[InstalledApp],
    deep: bool,
    on_progress: impl FnMut(ScanProgress) + 'static,
) -> Vec<Finding> {
    let mut found = Found::default();
    found.1.sink = Some(Box::new(on_progress));
    scan_with(session, apps, deep, found)
}

/// Look for what the session's app left behind. `apps` is every app installed now;
/// anything another app may use is left out (the guard decides, as it will on removal).
/// `deep` also searches the whole registry and one folder level deeper, like the
/// advanced mode of other uninstallers; what only it finds is Likely or Risky.
fn scan_with(
    session: &Session,
    apps: &[InstalledApp],
    deep: bool,
    mut found: Found,
) -> Vec<Finding> {
    let others = apps
        .iter()
        .filter(|a| a.id != session.app_id)
        .flat_map(|a| AppNames::new(&a.name, a.publisher.as_deref()).exact)
        .collect();
    let names = AppNames::new(&session.app_name, session.publisher.as_deref()).besides(others);
    let publisher = session
        .publisher
        .clone()
        .unwrap_or_else(|| "its publisher".into());
    let labels = Labels {
        app: session.app_name.clone(),
        app_of: possessive(&session.app_name),
        publisher_of: possessive(&publisher),
        publisher,
    };
    if session.source == AppSource::Store {
        store_data(session, &labels, &mut found);
    } else {
        install_folder(session, &labels, &mut found);
        folders(&names, &labels, &mut found, deep);
        registry(&names, &labels, &mut found, deep);
        uninstall_entries(session, &labels, &mut found);
        shortcuts(session, &names, &labels, &mut found);
        let refs = references::Refs::new(session, &found);
        references::scan(session, &names, &refs, &labels, &mut found, deep);
    }
    found.area("Safety check");
    finish(found, apps, &session.app_id)
}

fn finish(found: Found, apps: &[InstalledApp], app_id: &str) -> Vec<Finding> {
    let guard = Guard::new(apps, app_id);
    let user_data = guard::user_data_folders();
    let mut out: Vec<Finding> = found
        .0
        .into_values()
        .filter(|f| guard.check(&f.to_target(), true).is_ok())
        .map(|mut f| {
            f.needs_admin = remover::needs_admin(&f.to_target());
            let path = Path::new(&f.target);
            match f.kind {
                FindingKind::Folder => {
                    f.user_data = user_data.iter().any(|u| paths::is_within(path, u));
                    if f.user_data {
                        f.tier = Tier::Risky;
                    }
                    f.size_bytes = dir_size(path);
                }
                FindingKind::Shortcut => {
                    f.size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                }
                FindingKind::RegistryKey
                | FindingKind::RegistryValue
                | FindingKind::Service
                | FindingKind::Task
                | FindingKind::FirewallRule => {}
            }
            f
        })
        .collect();
    out.sort_by_cached_key(|f| (f.tier, f.kind, f.target.to_lowercase()));
    for (i, f) in out.iter_mut().enumerate() {
        f.id = format!("f{}", i + 1);
    }
    out
}

fn install_folder(session: &Session, l: &Labels, found: &mut Found) {
    found.area("Install folder");
    if let Some(dir) = &session.install_location
        && dir.is_dir()
    {
        let (tier, reason) = if session.location_inferred {
            (
                Tier::Likely,
                format!("Probably the folder {} was installed in", l.app),
            )
        } else {
            (Tier::Safe, format!("The folder {} was installed in", l.app))
        };
        found.add(FindingKind::Folder, show(dir), tier, reason);
    }
}

fn store_data(session: &Session, l: &Labels, found: &mut Found) {
    found.area("App data");
    let (Some(family), Some(local)) = (
        &session.package_family_name,
        std::env::var_os("LOCALAPPDATA"),
    ) else {
        return;
    };
    let dir = PathBuf::from(local).join("Packages").join(family);
    if dir.is_dir() {
        found.add(
            FindingKind::Folder,
            show(&dir),
            Tier::Safe,
            format!("{} data folder", l.app_of),
        );
    }
}

/// Folders apps keep their files and settings in, with a short name for the reasons.
fn disk_roots() -> Vec<(PathBuf, &'static str)> {
    let mut out: Vec<(PathBuf, &'static str)> = Vec::new();
    for (var, label) in [
        ("ProgramFiles", "Program Files"),
        ("ProgramW6432", "Program Files"),
        ("ProgramFiles(x86)", "Program Files (x86)"),
        ("ProgramData", "ProgramData"),
        ("APPDATA", r"AppData\Roaming"),
        ("LOCALAPPDATA", r"AppData\Local"),
        ("TEMP", "Temp"),
        ("PUBLIC", "Public"),
    ] {
        if let Some(dir) = std::env::var_os(var) {
            out.push((PathBuf::from(dir), label));
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for (sub, label) in [
            (r"AppData\LocalLow", r"AppData\LocalLow"),
            ("Documents", "Documents"),
            ("Saved Games", "Saved Games"),
            ("Pictures", "Pictures"),
            ("Music", "Music"),
            ("Videos", "Videos"),
        ] {
            out.push((profile.join(sub), label));
        }
    }
    let mut seen = HashSet::new();
    out.retain(|(p, _)| seen.insert(paths::key(p)));
    out
}

/// Sub-folders, skipping links and junctions.
fn subdirs(dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| (e.path(), e.file_name().to_string_lossy().to_string()))
        .collect()
}

fn folders(names: &AppNames, l: &Labels, found: &mut Found, deep: bool) {
    for (root, label) in disk_roots() {
        found.area(label);
        for (path, name) in subdirs(&root) {
            found.checked();
            if deep {
                deeper_folders(&path, &name, names, l, label, found);
            }
            if names.is_publisher(&name) {
                found.add(
                    FindingKind::Folder,
                    show(&path),
                    Tier::Risky,
                    format!(
                        "{} folder in {label}. Nothing else from them is installed",
                        l.publisher_of
                    ),
                );
                for (child, child_name) in subdirs(&path) {
                    found.checked();
                    match names.matches(&child_name) {
                        Some(Match::Exact) => found.add(
                            FindingKind::Folder,
                            show(&child),
                            Tier::Likely,
                            format!(
                                "{} folder inside {} folder, in {label}",
                                l.app_of, l.publisher_of
                            ),
                        ),
                        Some(Match::Partial) => found.add(
                            FindingKind::Folder,
                            show(&child),
                            Tier::Risky,
                            format!("Name is similar to {}, in {label}", l.app),
                        ),
                        None => {}
                    }
                }
                continue;
            }
            match names.matches(&name) {
                Some(Match::Exact) => found.add(
                    FindingKind::Folder,
                    show(&path),
                    Tier::Likely,
                    format!("Named after {}, in {label}", l.app),
                ),
                Some(Match::Partial) => found.add(
                    FindingKind::Folder,
                    show(&path),
                    Tier::Risky,
                    format!("Name is similar to {}, in {label}", l.app),
                ),
                None => {}
            }
        }
    }
}

/// Deep scan: folders named after the app one level further down, inside another
/// vendor's or a shared folder. Risky: the parent may be a product family.
fn deeper_folders(
    dir: &Path,
    dir_name: &str,
    names: &AppNames,
    l: &Labels,
    label: &str,
    found: &mut Found,
) {
    if names.is_publisher(dir_name) || names.matches(dir_name).is_some() {
        return;
    }
    for (child, child_name) in subdirs(dir) {
        found.checked();
        if names.matches(&child_name) == Some(Match::Exact) {
            found.add(
                FindingKind::Folder,
                show(&child),
                Tier::Risky,
                format!("Named after {}, inside {dir_name} in {label}", l.app),
            );
        }
    }
}

fn subkeys(hive: &'static str, sub: &str) -> Vec<String> {
    let root = RegKey::predef(if hive == "HKLM" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    });
    root.open_subkey_with_flags(sub, KEY_READ | KEY_WOW64_64KEY)
        .map(|k| k.enum_keys().flatten().collect())
        .unwrap_or_default()
}

fn registry(names: &AppNames, l: &Labels, found: &mut Found, deep: bool) {
    for (hive, base) in [
        ("HKCU", "SOFTWARE"),
        ("HKCU", r"SOFTWARE\WOW6432Node"),
        ("HKLM", "SOFTWARE"),
        ("HKLM", r"SOFTWARE\WOW6432Node"),
    ] {
        found.area("Registry");
        for name in subkeys(hive, base) {
            found.checked();
            if deep {
                deeper_keys(hive, &format!(r"{base}\{name}"), &name, names, l, found, 1);
            }
            let key = format!(r"{hive}\{base}\{name}");
            if names.is_publisher(&name) {
                found.add(
                    FindingKind::RegistryKey,
                    key.clone(),
                    Tier::Risky,
                    format!(
                        "{} settings key. Nothing else from them is installed",
                        l.publisher_of
                    ),
                );
                for child in subkeys(hive, &format!(r"{base}\{name}")) {
                    found.checked();
                    let child_key = format!(r"{key}\{child}");
                    match names.matches(&child) {
                        Some(Match::Exact) => found.add(
                            FindingKind::RegistryKey,
                            child_key,
                            Tier::Safe,
                            format!("{} settings key under {}", l.app_of, l.publisher),
                        ),
                        Some(Match::Partial) => found.add(
                            FindingKind::RegistryKey,
                            child_key,
                            Tier::Risky,
                            format!("Name is similar to {}", l.app),
                        ),
                        None => {}
                    }
                }
                continue;
            }
            match names.matches(&name) {
                Some(Match::Exact) => found.add(
                    FindingKind::RegistryKey,
                    key,
                    Tier::Likely,
                    format!("Settings key named after {}", l.app),
                ),
                Some(Match::Partial) => found.add(
                    FindingKind::RegistryKey,
                    key,
                    Tier::Risky,
                    format!("Name is similar to {}", l.app),
                ),
                None => {}
            }
        }
    }
}

/// Deep scan: keys named after the app up to three levels below `SOFTWARE`, inside
/// another vendor's key. Risky, like [`deeper_folders`].
fn deeper_keys(
    hive: &'static str,
    path: &str,
    name: &str,
    names: &AppNames,
    l: &Labels,
    found: &mut Found,
    depth: usize,
) {
    let skip = ["classes", "wow6432node", "policies", "microsoft", "clients"];
    if depth > 3
        || (depth == 1 && skip.contains(&name.to_lowercase().as_str()))
        || names.is_publisher(name)
        || names.matches(name).is_some()
    {
        return;
    }
    for child in subkeys(hive, path) {
        found.checked();
        let child_path = format!(r"{path}\{child}");
        if names.matches(&child) == Some(Match::Exact) {
            found.add(
                FindingKind::RegistryKey,
                format!(r"{hive}\{child_path}"),
                Tier::Risky,
                format!("Settings key named after {}, inside {name}", l.app),
            );
        } else {
            deeper_keys(hive, &child_path, &child, names, l, found, depth + 1);
        }
    }
}

fn uninstall_entries(session: &Session, l: &Labels, found: &mut Found) {
    found.area("Installed apps");
    for key in verify::remaining_keys(session) {
        found.add(
            FindingKind::RegistryKey,
            key,
            Tier::Safe,
            format!("{} entry in Installed apps", l.app_of),
        );
    }
}

fn shortcuts(session: &Session, names: &AppNames, l: &Labels, found: &mut Found) {
    let exact = |name: &str| names.matches(name) == Some(Match::Exact);
    found.area("Shortcuts");
    for s in shortcuts::all() {
        found.checked();
        let stem = s
            .file
            .file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        match &s.target {
            Some(target) if !target.exists() => {
                let in_install_folder = session
                    .install_location
                    .as_ref()
                    .is_some_and(|dir| paths::is_within(target, dir));
                let parent_named = target
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|n| exact(&n.to_string_lossy()));
                if in_install_folder || parent_named || exact(&stem) {
                    found.add(
                        FindingKind::Shortcut,
                        show(&s.file),
                        Tier::Safe,
                        "Shortcut to a file that no longer exists".into(),
                    );
                }
            }
            None if exact(&stem) => found.add(
                FindingKind::Shortcut,
                show(&s.file),
                Tier::Likely,
                format!("Shortcut named after {}", l.app),
            ),
            _ => {}
        }
    }
    // A Start Menu folder named after the app, once every shortcut in it is listed.
    for root in shortcuts::start_menu_folders() {
        for (dir, name) in subdirs(&root) {
            if !exact(&name) {
                continue;
            }
            let all_listed = walkdir::WalkDir::new(&dir)
                .follow_links(false)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|e| !e.file_type().is_dir())
                .all(|e| {
                    e.file_name().eq_ignore_ascii_case("desktop.ini")
                        || found.contains_path(e.path())
                });
            if all_listed {
                found.add(
                    FindingKind::Folder,
                    show(&dir),
                    Tier::Likely,
                    format!("Start Menu folder of {}", l.app),
                );
            }
        }
    }
}

fn show(path: &Path) -> String {
    path.display().to_string()
}

/// Something the user chose that was not removed, and why.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotRemoved {
    pub target: String,
    pub kind: FindingKind,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanReport {
    pub session: Session,
    /// Removed now (in a dry run: would have been removed).
    pub removed: usize,
    /// Already gone when Wipe got to them. Not a failure.
    pub already_gone: usize,
    pub freed_bytes: u64,
    pub not_removed: Vec<NotRemoved>,
}

/// Remove the chosen findings through the audited remover. Risky ones must also be in
/// `confirmed`. Deepest paths go first, so a folder is removed after what is inside it.
/// `backups` is false when the user set backups to "never".
pub fn clean(
    mut session: Session,
    findings: &[Finding],
    selected: &[String],
    confirmed: &[String],
    apps: &[InstalledApp],
    backups: bool,
) -> Result<CleanReport, String> {
    if !can_scan(&session) {
        return Err("This uninstall can no longer be cleaned up".into());
    }
    let mut chosen: Vec<&Finding> = findings
        .iter()
        .filter(|f| selected.contains(&f.id))
        .collect();
    chosen.sort_by_key(|f| std::cmp::Reverse(f.target.matches('\\').count()));

    let first_new = session.items.len();
    let mut already_gone = 0;
    let mut not_removed = Vec::new();
    let guard = Guard::new(apps, &session.app_id);
    {
        let mut remover = Remover::new(&mut session, &guard).with_backups(backups);
        for f in chosen {
            let confirmed_risky = confirmed.contains(&f.id);
            let refusal = if f.tier == Tier::Risky && !confirmed_risky {
                Some("Risky items need your confirmation".to_string())
            } else if !f.exists() {
                already_gone += 1;
                None
            } else {
                remover
                    .remove(&f.to_target(), f.user_data && confirmed_risky)
                    .err()
            };
            if let Some(reason) = refusal {
                not_removed.push(NotRemoved {
                    target: f.target.clone(),
                    kind: f.kind,
                    reason,
                });
            }
        }
    }
    let done: Vec<_> = session.items[first_new..]
        .iter()
        .filter(|i| i.error.is_none())
        .collect();
    let removed = done.len();
    let freed_bytes = done.iter().map(|i| i.size_bytes).sum();
    session.finished_at = Some(time::now());
    session.save()?;
    Ok(CleanReport {
        session,
        removed,
        already_gone,
        freed_bytes,
        not_removed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clean::session::{RestorePoint, Uninstaller};

    fn session(name: &str, publisher: Option<&str>, location: Option<PathBuf>) -> Session {
        Session {
            id: "scan-test".into(),
            app_id: "reg:test".into(),
            app_name: name.into(),
            publisher: publisher.map(String::from),
            version: None,
            source: AppSource::Desktop,
            icon: None,
            install_location: location,
            location_inferred: false,
            registry_keys: vec![],
            package_full_name: None,
            package_family_name: None,
            started_at: 0,
            finished_at: None,
            dry_run: false,
            restore_point: RestorePoint::Skipped {
                reason: "test".into(),
            },
            uninstaller: Uninstaller {
                status: UninstallStatus::Removed,
                command: None,
                exit_code: None,
                message: None,
            },
            items: vec![],
            undone_at: None,
        }
    }

    #[test]
    fn only_finished_uninstalls_are_scanned() {
        let mut s = session("A", None, None);
        assert!(can_scan(&s));
        s.uninstaller.status = UninstallStatus::StillInstalled;
        assert!(!can_scan(&s));
        s.uninstaller.status = UninstallStatus::DryRun;
        assert!(can_scan(&s));
        s.undone_at = Some(1);
        assert!(!can_scan(&s));
    }

    fn installed(name: &str) -> InstalledApp {
        let mut app = by_name("Placeholder", None, &[]).unwrap();
        app.name = name.into();
        app.id = format!("reg:test:{name}");
        app
    }

    #[test]
    fn looks_up_apps_by_name_only_when_none_is_installed() {
        let app = by_name("  Ardia  ", Some("Ardia Labs"), &[installed("Other Tool")]).unwrap();
        assert_eq!(app.name, "Ardia");
        assert_eq!(app.id, "name:ardia");
        assert_eq!(app.publisher.as_deref(), Some("Ardia Labs"));
        assert!(app.install_location.is_none() && app.registry_keys.is_empty());
        // An installed app of that name, written differently, is refused.
        let err = by_name("ardia", None, &[installed("Ardia")]).unwrap_err();
        assert!(err.contains("is installed"), "{err}");
        // So is part of an installed app's name, which would find its live data.
        let vscode = [installed("Microsoft Visual Studio Code")];
        assert!(by_name("Code", None, &vscode).is_err());
        assert!(by_name("Studio Code", None, &vscode).is_err());
        assert!(by_name("Chrome", None, &[installed("Google Chrome")]).is_err());
        assert!(by_name("Google Chrome Beta", None, &[installed("Google Chrome")]).is_err());
        // A name that only appears inside another word is fine.
        assert!(by_name("Ardia", None, &[installed("Cardiac Monitor")]).is_ok());
        // Names too short or common to search for.
        assert!(by_name("ab", None, &[]).is_err());
        assert!(by_name("   ", None, &[]).is_err());
        assert!(by_name("Microsoft", None, &[]).is_err());
    }

    #[test]
    fn an_app_that_came_back_is_not_scanned_from_history() {
        let dir = std::env::temp_dir().join(format!("wipe-reinstalled-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A portable app is its folder: there again means installed again.
        let mut s = session("Tool", None, Some(dir.clone()));
        s.source = AppSource::Portable;
        assert!(reinstalled(&s, &[]));
        s.dry_run = true;
        assert!(!reinstalled(&s, &[]), "a dry run never removed it");
        s.dry_run = false;
        // An entry left behind with its folder back: reinstalled.
        s.source = AppSource::Desktop;
        s.uninstaller.status = UninstallStatus::EntryLeftBehind;
        assert!(reinstalled(&s, &[]));

        // Same entry (same id) installed and working again, whatever the old status.
        let notepad = format!(r"{}\System32\notepad.exe", std::env::var("SystemRoot").unwrap());
        let mut again = installed("Tool");
        again.id = s.app_id.clone();
        again.install_location = Some(dir.clone());
        again.uninstall_string = Some(format!("\"{notepad}\" /uninstall"));
        s.uninstaller.status = UninstallStatus::UninstallerMissing;
        assert!(reinstalled(&s, std::slice::from_ref(&again)));
        // Still the broken entry (its uninstaller missing): not reinstalled.
        let mut broken = again.clone();
        broken.uninstall_string = Some(r#""C:\Nope\wipe-test\unins000.exe""#.into());
        assert!(!reinstalled(&s, std::slice::from_ref(&broken)));
        // Another app's id never counts.
        let mut other = again.clone();
        other.id = "reg:test:other".into();
        assert!(!reinstalled(&s, std::slice::from_ref(&other)));

        std::fs::remove_dir_all(&dir).unwrap();
        // A leftover entry whose folder is gone is not an install.
        s.uninstaller.status = UninstallStatus::EntryLeftBehind;
        assert!(!reinstalled(&s, std::slice::from_ref(&again)));
        s.source = AppSource::Portable;
        s.uninstaller.status = UninstallStatus::Removed;
        assert!(!reinstalled(&s, &[]));
        // A desktop app with no entries left is gone.
        s.source = AppSource::Desktop;
        assert!(!reinstalled(&s, &[]));
    }

    #[test]
    fn progress_reports_each_area_and_throttles_ticks() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let seen = Rc::new(RefCell::new(Vec::<ScanProgress>::new()));
        let mut found = Found::default();
        let sink = Rc::clone(&seen);
        found.1.sink = Some(Box::new(move |p| sink.borrow_mut().push(p)));
        found.area("Registry");
        for _ in 0..5000 {
            found.checked();
        }
        found.add(
            FindingKind::Folder,
            r"C:\Leftover".into(),
            Tier::Safe,
            "r".into(),
        );
        found.area("Shortcuts");
        let seen = seen.borrow();
        assert!(seen.len() < 100, "{} updates for 5000 ticks", seen.len());
        assert_eq!(seen[0].area, "Registry");
        let last = seen.last().unwrap();
        assert_eq!(
            (last.area.as_str(), last.checked, last.found),
            ("Shortcuts", 5000, 1)
        );
    }

    #[test]
    fn keeps_the_most_confident_tier_per_place() {
        let mut found = Found::default();
        found.add(
            FindingKind::Folder,
            r"C:\X\App".into(),
            Tier::Risky,
            "a".into(),
        );
        found.add(
            FindingKind::Folder,
            r"c:\x\app\".into(),
            Tier::Safe,
            "b".into(),
        );
        found.add(
            FindingKind::Folder,
            r"C:\X\App".into(),
            Tier::Likely,
            "c".into(),
        );
        assert_eq!(found.0.len(), 1);
        let f = found.0.values().next().unwrap();
        assert_eq!((f.tier, f.reason.as_str()), (Tier::Safe, "b"));
    }

    /// A throwaway app with leftovers in AppData and HKCU, removed on drop.
    struct Leftovers {
        name: String,
        dirs: Vec<PathBuf>,
        key: String,
    }

    impl Leftovers {
        fn new() -> Self {
            let name = format!("WipeScanFixture{}", std::process::id());
            let roaming = PathBuf::from(std::env::var("APPDATA").unwrap());
            let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap());
            let dirs = vec![
                roaming.join(&name),
                local.join("WipeScanVendor").join(&name),
                local.join("WipeScanVendor"),
                local.join(format!("{name}Helper")),
            ];
            for d in &dirs {
                std::fs::create_dir_all(d).unwrap();
            }
            std::fs::write(dirs[0].join("settings.json"), "{}").unwrap();
            let key = format!(r"SOFTWARE\WipeScanVendor\{name}");
            RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey(&key)
                .unwrap()
                .0
                .set_value("Path", &"x")
                .unwrap();
            Self { name, dirs, key }
        }
    }

    impl Drop for Leftovers {
        fn drop(&mut self) {
            for d in &self.dirs {
                let _ = std::fs::remove_dir_all(d);
            }
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(r"SOFTWARE\WipeScanVendor");
        }
    }

    #[test]
    #[ignore = "writes test leftovers to AppData and HKCU; run with --ignored"]
    fn finds_and_cleans_leftovers_end_to_end() {
        let data = std::env::temp_dir().join(format!("wipe-scan-data-{}", std::process::id()));
        // SAFETY: this ignored test runs alone (`--ignored --test-threads=1`).
        unsafe { std::env::set_var("WIPE_DATA_DIR", &data) };
        let fx = Leftovers::new();

        let mut s = session(&fx.name, Some("WipeScanVendor"), None);
        s.id = format!("scan-{}", std::process::id());
        std::fs::create_dir_all(s.dir()).unwrap();
        let findings = scan(&s, &[], false);
        let tier_of = |target: &Path| {
            findings
                .iter()
                .find(|f| paths::key(Path::new(&f.target)) == paths::key(target))
                .map(|f| f.tier)
        };
        assert_eq!(tier_of(&fx.dirs[0]), Some(Tier::Likely), "{findings:#?}");
        assert_eq!(tier_of(&fx.dirs[1]), Some(Tier::Likely));
        assert_eq!(tier_of(&fx.dirs[2]), Some(Tier::Risky), "vendor folder");
        assert_eq!(tier_of(&fx.dirs[3]), Some(Tier::Risky), "similar name");
        let key = findings
            .iter()
            .find(|f| f.target.eq_ignore_ascii_case(&format!(r"HKCU\{}", fx.key)))
            .expect("settings key under the vendor");
        assert_eq!(key.tier, Tier::Safe);

        // Clean everything except Risky, plus one confirmed Risky item.
        let risky_vendor = findings
            .iter()
            .find(|f| f.tier == Tier::Risky && f.target.ends_with("WipeScanVendor"))
            .unwrap();
        let selected: Vec<String> = findings
            .iter()
            .filter(|f| f.tier != Tier::Risky || f.id == risky_vendor.id)
            .filter(|f| f.target.contains("WipeScan"))
            .map(|f| f.id.clone())
            .collect();
        let unconfirmed = clean(s.clone(), &findings, &selected, &[], &[], true).unwrap();
        assert!(
            unconfirmed
                .not_removed
                .iter()
                .any(|n| n.reason.contains("confirmation"))
        );
        let s = unconfirmed.session;
        assert!(
            !fx.dirs[0].exists() && !fx.dirs[1].exists(),
            "Likely folders removed"
        );
        assert!(fx.dirs[2].exists(), "unconfirmed Risky folder kept");

        let vendor_only = vec![risky_vendor.id.clone()];
        let report = clean(s, &findings, &vendor_only, &vendor_only, &[], true).unwrap();
        assert_eq!(report.removed, 1, "{:?}", report.not_removed);
        assert!(!fx.dirs[2].exists());

        // Undo brings everything back.
        let mut s = report.session;
        let undo = crate::clean::remover::undo(&mut s).unwrap();
        assert!(undo.errors.is_empty(), "{:?}", undo.errors);
        assert!(fx.dirs[0].join("settings.json").exists());
        assert!(
            KeyPath::parse(&format!(r"HKCU\{}", fx.key))
                .unwrap()
                .exists()
        );

        drop(fx);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Per-user traces that point into an app's folder, the kind a name search misses.
    struct References {
        dir: PathBuf,
        exe: String,
        clsid: String,
        progid: String,
        task: String,
    }

    const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
    const MUI: &str = r"SOFTWARE\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
    const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";

    impl References {
        fn new() -> Self {
            let pid = std::process::id();
            let dir = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap())
                .join(format!("WipeRefFixture{pid}"));
            std::fs::create_dir_all(&dir).unwrap();
            let exe = dir.join("fixture.exe").display().to_string();
            std::fs::write(&exe, "x").unwrap();
            let fx = Self {
                dir,
                exe,
                clsid: format!("{{0FA1B2C3-D4E5-4F60-8172-{pid:012X}}}"),
                progid: format!("WipeRefFixture{pid}.Document"),
                task: format!(r"\WipeRefFixture{pid}"),
            };
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let set = |sub: &str, name: &str, value: &str| {
                hkcu.create_subkey(sub)
                    .unwrap()
                    .0
                    .set_value(name, &value)
                    .unwrap();
            };
            let quoted = format!("\"{}\" --tray", fx.exe);
            set(RUN, &format!("WipeRefFixture{pid}"), &quoted);
            set(MUI, &format!("{}.FriendlyAppName", fx.exe), "Fixture");
            set(&format!(r"{APP_PATHS}\wiperef{pid}.exe"), "", &fx.exe);
            let classes = r"SOFTWARE\Classes";
            set(
                &format!(r"{classes}\CLSID\{}\InprocServer32", fx.clsid),
                "",
                &fx.exe,
            );
            set(
                &format!(r"{classes}\CLSID\{}\ProgID", fx.clsid),
                "",
                &fx.progid,
            );
            set(&format!(r"{classes}\{}\CLSID", fx.progid), "", &fx.clsid);
            set(
                &format!(r"{classes}\{}\shell\open\command", fx.progid),
                "",
                &quoted,
            );
            let xml = format!(
                r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><TimeTrigger><StartBoundary>2030-01-01T00:00:00</StartBoundary></TimeTrigger></Triggers>
  <Settings><Enabled>false</Enabled></Settings>
  <Actions Context="Author"><Exec><Command>{}</Command></Exec></Actions>
</Task>"#,
                fx.exe
            );
            crate::clean::tasks::register(&fx.task, &xml).unwrap();
            fx
        }
    }

    impl Drop for References {
        fn drop(&mut self) {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let pid = std::process::id();
            if let Ok(k) = hkcu.open_subkey_with_flags(RUN, winreg::enums::KEY_ALL_ACCESS) {
                let _ = k.delete_value(format!("WipeRefFixture{pid}"));
            }
            if let Ok(k) = hkcu.open_subkey_with_flags(MUI, winreg::enums::KEY_ALL_ACCESS) {
                let _ = k.delete_value(format!("{}.FriendlyAppName", self.exe));
            }
            let _ = hkcu.delete_subkey_all(format!(r"{APP_PATHS}\wiperef{pid}.exe"));
            let _ = hkcu.delete_subkey_all(format!(r"SOFTWARE\Classes\CLSID\{}", self.clsid));
            let _ = hkcu.delete_subkey_all(format!(r"SOFTWARE\Classes\{}", self.progid));
            let _ = crate::clean::tasks::delete(&self.task);
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    #[ignore = "writes test entries to HKCU and a scheduled task; run with --ignored"]
    fn finds_cleans_and_restores_references_end_to_end() {
        let data = std::env::temp_dir().join(format!("wipe-ref-data-{}", std::process::id()));
        // SAFETY: this ignored test runs alone (`--ignored --test-threads=1`).
        unsafe { std::env::set_var("WIPE_DATA_DIR", &data) };
        let fx = References::new();
        let name = format!("Wipe Ref Fixture {}", std::process::id());
        let mut s = session(&name, None, Some(fx.dir.clone()));
        s.id = format!("ref-{}", std::process::id());
        std::fs::create_dir_all(s.dir()).unwrap();

        let started = Instant::now();
        let findings = scan(&s, &[], false);
        eprintln!(
            "scan took {:?}, {} findings",
            started.elapsed(),
            findings.len()
        );
        let pid = std::process::id();
        let wanted: Vec<(FindingKind, String)> = vec![
            (FindingKind::Folder, fx.dir.display().to_string()),
            (FindingKind::RegistryValue, format!(r"HKCU\{RUN}")),
            (FindingKind::RegistryValue, format!(r"HKCU\{MUI}")),
            (
                FindingKind::RegistryKey,
                format!(r"HKCU\{APP_PATHS}\wiperef{pid}.exe"),
            ),
            (
                FindingKind::RegistryKey,
                format!(r"HKCU\SOFTWARE\Classes\CLSID\{}", fx.clsid),
            ),
            (
                FindingKind::RegistryKey,
                format!(r"HKCU\SOFTWARE\Classes\{}", fx.progid),
            ),
            (FindingKind::Task, fx.task.clone()),
        ];
        let mut ids = Vec::new();
        for (kind, target) in &wanted {
            let f = findings
                .iter()
                .find(|f| f.kind == *kind && f.target.eq_ignore_ascii_case(target))
                .unwrap_or_else(|| panic!("{kind:?} {target} not found in {findings:#?}"));
            assert_eq!(f.tier, Tier::Safe, "{f:?}");
            ids.push(f.id.clone());
        }
        // Only the fixture's own values, not the rest of Run or MuiCache.
        let values: Vec<_> = findings
            .iter()
            .filter(|f| f.kind == FindingKind::RegistryValue)
            .collect();
        assert!(
            values.iter().all(|f| f
                .label
                .as_deref()
                .is_some_and(|l| l.contains("WipeRefFixture"))),
            "{values:#?}"
        );

        // Tests run without administrator rights, so the task counts as needing them
        // and is checked on its own in `clean::tasks`.
        let removable: Vec<String> = findings
            .iter()
            .filter(|f| ids.contains(&f.id) && !f.needs_admin)
            .map(|f| f.id.clone())
            .collect();
        let report = clean(s, &findings, &removable, &[], &[], true).unwrap();
        assert!(report.not_removed.is_empty(), "{:?}", report.not_removed);
        assert!(!fx.dir.exists());
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        assert!(
            hkcu.open_subkey(format!(r"SOFTWARE\Classes\CLSID\{}", fx.clsid))
                .is_err()
        );
        let run = format!(r"HKCU\{RUN}");
        let run_value = format!("WipeRefFixture{pid}");
        assert!(!crate::clean::regvalue::exists(&run, &run_value));

        let mut s = report.session;
        let undo = crate::clean::remover::undo(&mut s).unwrap();
        assert!(undo.errors.is_empty(), "{:?}", undo.errors);
        assert!(Path::new(&fx.exe).exists());
        assert!(crate::clean::regvalue::exists(&run, &run_value));
        assert!(
            hkcu.open_subkey(format!(
                r"SOFTWARE\Classes\{}\shell\open\command",
                fx.progid
            ))
            .is_ok()
        );

        drop(fx);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Read-only: scan for a few apps that are still installed, as if they were gone,
    /// to see what the reference search finds and how long it takes. Changes nothing.
    #[test]
    #[ignore = "slow, reads the whole registry; run with --ignored --nocapture"]
    fn probe_installed_apps() {
        // WIPE_PROBE=<part of a name> probes the matching apps instead of the first 8.
        let only = std::env::var("WIPE_PROBE").ok().map(|s| s.to_lowercase());
        let apps = crate::apps::detect::detect_all();
        let picks: Vec<&InstalledApp> = apps
            .iter()
            .filter(|a| a.source == AppSource::Desktop && a.install_location.is_some())
            .filter(|a| {
                only.as_ref()
                    .is_none_or(|o| a.name.to_lowercase().contains(o))
            })
            .take(8)
            .collect();
        for app in picks {
            let mut s = session(
                &app.name,
                app.publisher.as_deref(),
                app.install_location.clone(),
            );
            s.app_id = app.id.clone();
            s.registry_keys = app.registry_keys.clone();
            for deep in [false, true] {
                let started = Instant::now();
                let found = scan(&s, &apps, deep);
                eprintln!(
                    "{} (deep {deep}): {} findings in {:?}",
                    app.name,
                    found.len(),
                    started.elapsed()
                );
                for f in found
                    .iter()
                    .filter(|f| !matches!(f.kind, FindingKind::Folder | FindingKind::Shortcut))
                {
                    eprintln!(
                        "    {:?} {:?} {} {} | {}",
                        f.tier,
                        f.kind,
                        f.target,
                        f.label.as_deref().unwrap_or(""),
                        f.reason
                    );
                }
            }
        }
    }
}
