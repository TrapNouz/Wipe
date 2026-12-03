//! The leftover scan: what an uninstalled app left in its folders, the registry and
//! shortcuts, each with a confidence tier. Nothing here deletes anything on its own:
//! [`clean`] hands every item to the one audited delete in [`crate::clean::remover`].

pub mod names;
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
}

impl Finding {
    pub fn to_target(&self) -> Target {
        match self.kind {
            FindingKind::RegistryKey => Target::RegistryKey(self.target.clone()),
            FindingKind::Folder | FindingKind::Shortcut => {
                Target::Path(PathBuf::from(&self.target))
            }
        }
    }

    fn exists(&self) -> bool {
        match self.to_target() {
            Target::RegistryKey(k) => KeyPath::parse(&k).is_some_and(|k| k.exists()),
            Target::Path(p) => std::fs::symlink_metadata(p).is_ok(),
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
        )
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
        let key = match kind {
            FindingKind::RegistryKey => KeyPath::parse(&target)
                .map(|k| k.key())
                .unwrap_or_else(|| target.to_lowercase()),
            _ => paths::key(Path::new(&target)),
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
pub fn scan(session: &Session, apps: &[InstalledApp]) -> Vec<Finding> {
    scan_with(session, apps, Found::default())
}

/// [`scan_with`], calling `on_progress` as it goes.
pub fn scan_reporting(
    session: &Session,
    apps: &[InstalledApp],
    on_progress: impl FnMut(ScanProgress) + 'static,
) -> Vec<Finding> {
    let mut found = Found::default();
    found.1.sink = Some(Box::new(on_progress));
    scan_with(session, apps, found)
}

/// Look for what the session's app left behind. `apps` is every app installed now;
/// anything another app may use is left out (the guard decides, as it will on removal).
fn scan_with(session: &Session, apps: &[InstalledApp], mut found: Found) -> Vec<Finding> {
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
        folders(&names, &labels, &mut found);
        registry(&names, &labels, &mut found);
        uninstall_entries(session, &labels, &mut found);
        shortcuts(session, &names, &labels, &mut found);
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
                FindingKind::RegistryKey => {}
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

fn folders(names: &AppNames, l: &Labels, found: &mut Found) {
    for (root, label) in disk_roots() {
        found.area(label);
        for (path, name) in subdirs(&root) {
            found.checked();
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

fn registry(names: &AppNames, l: &Labels, found: &mut Found) {
    for (hive, base) in [
        ("HKCU", "SOFTWARE"),
        ("HKCU", r"SOFTWARE\WOW6432Node"),
        ("HKLM", "SOFTWARE"),
        ("HKLM", r"SOFTWARE\WOW6432Node"),
    ] {
        found.area("Registry");
        for name in subkeys(hive, base) {
            found.checked();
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
pub fn clean(
    mut session: Session,
    findings: &[Finding],
    selected: &[String],
    confirmed: &[String],
    apps: &[InstalledApp],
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
        let mut remover = Remover::new(&mut session, &guard);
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
        let findings = scan(&s, &[]);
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
        let unconfirmed = clean(s.clone(), &findings, &selected, &[], &[]).unwrap();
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
        let report = clean(s, &findings, &vendor_only, &vendor_only, &[]).unwrap();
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
}
