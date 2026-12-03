//! The uninstall flow: restore point, the app's own uninstaller, then a check of what
//! is left. Every step is recorded in a History session.

pub mod command;
pub mod process;
pub mod verify;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;

use crate::apps::model::InstalledApp;
use crate::clean::guard::{Guard, Target};
use crate::clean::remover::Remover;
use crate::clean::restore;
use crate::clean::session::{RestorePoint, Session, UninstallStatus, Uninstaller};
use crate::settings::{KeepBackups, Settings};
use crate::time;
use command::Plan;
use process::Finished;

/// One uninstall at a time, and the "Stop waiting" switch for it.
#[derive(Clone, Default)]
pub struct UninstallControl(Arc<Inner>);

#[derive(Default)]
struct Inner {
    busy: AtomicBool,
    stop: AtomicBool,
}

/// Held while an uninstall runs; frees the slot when dropped.
pub struct Busy(UninstallControl);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.0.busy.store(false, Ordering::SeqCst);
    }
}

impl UninstallControl {
    pub fn start(&self) -> Result<Busy, String> {
        if self.0.busy.swap(true, Ordering::SeqCst) {
            return Err("Another uninstall is still running".into());
        }
        self.0.stop.store(false, Ordering::SeqCst);
        Ok(Busy(self.clone()))
    }

    pub fn stop_waiting(&self) {
        self.0.stop.store(true, Ordering::SeqCst);
    }

    fn stop_flag(&self) -> &AtomicBool {
        &self.0.stop
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    RestorePoint,
    Uninstalling,
    Verifying,
    Done,
}

/// Uninstall `app`. `emit` is called as each phase starts, with the session so far.
/// `apps` (every installed app) is for the safety rules when Wipe removes a portable
/// app's folder itself.
pub fn run(
    app: &InstalledApp,
    apps: &[InstalledApp],
    icon: Option<String>,
    settings: &Settings,
    control: &UninstallControl,
    emit: &dyn Fn(Phase, &Session),
) -> Result<Session, String> {
    let mut session = Session::create(app, icon, settings.dry_run)?;
    let plan = command::plan(app);
    session.uninstaller.command = plan.describe();

    let runnable = matches!(plan, Plan::Command(_) | Plan::Store { .. });
    session.restore_point = if matches!(plan, Plan::Folder(_)) {
        skipped("Wipe keeps a backup of the folder instead")
    } else if !runnable {
        skipped("There is no uninstaller to run")
    } else if settings.dry_run {
        skipped("Dry run")
    } else if !settings.create_restore_point {
        skipped("Turned off in Settings")
    } else {
        emit(Phase::RestorePoint, &session);
        restore::begin(&format!("Wipe: uninstall {}", app.name))
    };
    session.save()?;

    emit(Phase::Uninstalling, &session);
    let finished = match (&plan, settings.dry_run) {
        (Plan::Command(_) | Plan::Store { .. } | Plan::Folder(_), true) => {
            set(&mut session, UninstallStatus::DryRun, None);
            None
        }
        (Plan::Folder(folder), false) => {
            // Same rules, backup and audit log as every other deletion.
            let guard = Guard::new(apps, &app.id);
            let result = Remover::new(&mut session, &guard)
                .with_backups(settings.keep_backups != KeepBackups::Never)
                .remove_app_folder(folder);
            match result {
                Ok(()) => Some(Finished::Exited(None)),
                Err(e) => {
                    let message = if e.starts_with("In use by a running program") {
                        format!("Close {} and try again. {e}", app.name)
                    } else {
                        e
                    };
                    set(&mut session, UninstallStatus::Failed, Some(message));
                    None
                }
            }
        }
        (Plan::Missing(_), _) => {
            set(
                &mut session,
                UninstallStatus::UninstallerMissing,
                Some("The uninstaller file no longer exists".into()),
            );
            None
        }
        (Plan::None, _) => {
            set(
                &mut session,
                UninstallStatus::NoUninstaller,
                Some("This app has no uninstaller".into()),
            );
            None
        }
        (Plan::Store { full_name }, false) => match verify::remove_store_package(full_name) {
            Ok(()) => Some(Finished::Exited(Some(0))),
            Err(e) => {
                set(&mut session, UninstallStatus::Failed, Some(e));
                None
            }
        },
        (Plan::Command(line), false) => {
            let result = {
                // "Gone" means the app changed from how it looked before: its entry is
                // removed or its folder deleted. An entry whose folder was already
                // missing only counts once the entry goes too.
                let before = verify::status(&session);
                let gone = || {
                    let now = verify::status(&session);
                    now != UninstallStatus::StillInstalled && now != before
                };
                match command::launcher_url(line) {
                    Some(url) => process::hand_to_launcher(&url, control.stop_flag(), &gone),
                    None => process::run_and_wait(line, control.stop_flag(), &gone),
                }
            };
            match result {
                Ok(f) => Some(f),
                Err(e) => {
                    set(&mut session, UninstallStatus::Failed, Some(e));
                    None
                }
            }
        }
    };

    if let Some(finished) = finished {
        emit(Phase::Verifying, &session);
        let exit_code = match finished {
            Finished::Exited(code) => code,
            Finished::StoppedWaiting => None,
        };
        let mut status = verify::status(&session);
        // Some uninstallers finish in the background after their window closes.
        let mut tries = 0;
        while status != UninstallStatus::Removed
            && finished != Finished::StoppedWaiting
            && tries < 8
        {
            std::thread::sleep(Duration::from_millis(500));
            status = verify::status(&session);
            tries += 1;
        }
        session.uninstaller.status = status;
        session.uninstaller.exit_code = exit_code;
        session.uninstaller.message = explain(status, exit_code, &finished);
    }

    restore::end(
        &session.restore_point,
        session.uninstaller.status != UninstallStatus::Removed,
    );
    session.finished_at = Some(time::now());
    session.save()?;
    emit(Phase::Done, &session);
    Ok(session)
}

/// Check again (after "Stop waiting", or when an uninstaller finished on its own).
pub fn recheck(session: &mut Session) -> Result<(), String> {
    if matches!(
        session.uninstaller.status,
        UninstallStatus::StillInstalled | UninstallStatus::EntryLeftBehind
    ) {
        let status = verify::status(session);
        session.uninstaller.status = status;
        session.uninstaller.message = explain(
            status,
            session.uninstaller.exit_code,
            &Finished::Exited(None),
        );
        session.save()?;
    }
    Ok(())
}

/// Remove the uninstall entries an app left behind. Only allowed when the app is clearly
/// gone: its uninstaller is missing, or its folder no longer exists.
pub fn remove_entries(
    session: &mut Session,
    apps: &[InstalledApp],
    backups: bool,
) -> Result<(), String> {
    let allowed = matches!(
        session.uninstaller.status,
        UninstallStatus::EntryLeftBehind | UninstallStatus::UninstallerMissing
    ) || verify::folder_is_gone(session);
    if !allowed {
        return Err("This app still looks installed. Run its uninstaller instead.".into());
    }
    let keys = verify::remaining_keys(session);
    if keys.is_empty() {
        return Err("The entry is already gone".into());
    }
    let guard = Guard::new(apps, &session.app_id);
    let mut remover = Remover::new(session, &guard).with_backups(backups);
    let mut errors = Vec::new();
    for key in keys {
        if let Err(e) = remover.remove(&Target::RegistryKey(key), false) {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// Status for a session started only to remove an entry (from the detail panel).
pub fn entry_status(app: &InstalledApp, session: &mut Session) {
    let status = match command::plan(app) {
        Plan::Missing(_) => UninstallStatus::UninstallerMissing,
        _ => verify::status(session),
    };
    session.uninstaller.status = status;
    session.uninstaller.command = command::plan(app).describe();
}

fn skipped(reason: &str) -> RestorePoint {
    RestorePoint::Skipped {
        reason: reason.into(),
    }
}

fn set(session: &mut Session, status: UninstallStatus, message: Option<String>) {
    session.uninstaller = Uninstaller {
        status,
        command: session.uninstaller.command.take(),
        exit_code: None,
        message,
    };
}

fn explain(status: UninstallStatus, code: Option<u32>, finished: &Finished) -> Option<String> {
    if *finished == Finished::StoppedWaiting && status != UninstallStatus::Removed {
        return Some("Wipe stopped waiting. The uninstaller may still be open.".into());
    }
    match (status, code) {
        (UninstallStatus::Removed, Some(3010 | 1641)) => {
            Some("Restart Windows to finish removing the app.".into())
        }
        (UninstallStatus::Removed, _) => None,
        (UninstallStatus::EntryLeftBehind, _) => {
            Some("The app's folder is gone, but its entry is still listed.".into())
        }
        (_, Some(1602)) => Some("The uninstall was cancelled.".into()),
        (_, Some(0) | None) => {
            Some("The app is still installed. The uninstaller may have been cancelled.".into())
        }
        (_, Some(n)) => Some(format!("The uninstaller ended with error code {n}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::registry;
    use crate::clean::remover;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

    /// A fake app in HKCU whose "uninstaller" is a cmd line. Removed on drop.
    struct Fixture {
        key_name: String,
        folder: std::path::PathBuf,
    }

    impl Fixture {
        fn new(tag: &str, uninstaller: impl Fn(&str, &std::path::Path) -> String) -> Self {
            let key_name = format!("WipeFixture-{tag}-{}", std::process::id());
            let folder = std::env::temp_dir().join(&key_name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("app.txt"), "fixture").unwrap();
            let full = format!(r"HKCU\{UNINSTALL}\{key_name}");
            let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey(format!(r"{UNINSTALL}\{key_name}"))
                .unwrap();
            key.set_value("DisplayName", &key_name).unwrap();
            key.set_value("Publisher", &"Wipe tests").unwrap();
            key.set_value("InstallLocation", &folder.display().to_string())
                .unwrap();
            key.set_value("UninstallString", &uninstaller(&full, &folder))
                .unwrap();
            Self { key_name, folder }
        }

        fn app(&self) -> InstalledApp {
            registry::read_all()
                .into_iter()
                .find(|a| a.name == self.key_name)
                .expect("fixture is detected")
        }

        fn key_exists(&self) -> bool {
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(format!(r"{UNINSTALL}\{}", self.key_name))
                .is_ok()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER)
                .delete_subkey_all(format!(r"{UNINSTALL}\{}", self.key_name));
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn cmd() -> String {
        format!(r"{}\System32\cmd.exe", std::env::var("SystemRoot").unwrap())
    }

    fn settings(dry_run: bool) -> Settings {
        Settings {
            create_restore_point: false,
            dry_run,
            check_for_updates: false,
            ..Settings::default()
        }
    }

    #[test]
    #[ignore = "writes test entries to HKCU; run with --ignored"]
    fn uninstall_flow_end_to_end() {
        let data = std::env::temp_dir().join(format!("wipe-data-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        // SAFETY: this ignored test runs alone (`--ignored --test-threads=1`).
        unsafe { std::env::set_var("WIPE_DATA_DIR", &data) };
        let control = UninstallControl::default();
        let phases = std::sync::Mutex::new(Vec::new());
        let emit = |p: Phase, _: &Session| phases.lock().unwrap().push(p);

        // 1. A real uninstall: the uninstaller removes its key and folder.
        let full = Fixture::new("full", |key, dir| {
            format!(
                r#""{}" /c reg delete "{key}" /f >nul & rmdir /s /q "{}""#,
                cmd(),
                dir.display()
            )
        });
        let app = full.app();
        let s = run(&app, &[], None, &settings(false), &control, &emit).unwrap();
        assert_eq!(
            s.uninstaller.status,
            UninstallStatus::Removed,
            "{:?}",
            s.uninstaller
        );
        assert!(!full.key_exists() && !full.folder.exists());
        assert_eq!(
            *phases.lock().unwrap(),
            [Phase::Uninstalling, Phase::Verifying, Phase::Done]
        );

        // 2. Dry run changes nothing.
        let dry = Fixture::new("dry", |key, _| {
            format!(r#""{}" /c reg delete "{key}" /f"#, cmd())
        });
        let s = run(&dry.app(), &[], None, &settings(true), &control, &emit).unwrap();
        assert_eq!(s.uninstaller.status, UninstallStatus::DryRun);
        assert!(dry.key_exists());

        // 3. The uninstaller removes the folder but leaves its entry behind.
        let left = Fixture::new("left", |_, dir| {
            format!(r#""{}" /c rmdir /s /q "{}""#, cmd(), dir.display())
        });
        let app = left.app();
        let mut s = run(&app, &[], None, &settings(false), &control, &emit).unwrap();
        assert_eq!(s.uninstaller.status, UninstallStatus::EntryLeftBehind);
        assert!(left.key_exists());

        remove_entries(&mut s, &[app.clone(), dry.app()], true).unwrap();
        assert!(!left.key_exists(), "entry removed");
        assert_eq!(s.items.len(), 1);
        assert!(s.items[0].removed);
        let backup = s.dir().join(s.items[0].backup.as_ref().unwrap());
        assert!(backup.exists(), "registry backup written");

        // 4. Undo puts the entry back.
        let report = remover::undo(&mut s).unwrap();
        assert_eq!(report.restored, 1, "{:?}", report.errors);
        assert!(left.key_exists(), "entry restored");
        assert!(s.undone_at.is_some());

        // 5. History lists all three sessions and the audit log has the deletion.
        assert_eq!(Session::list().len(), 3);
        let logs: String = std::fs::read_dir(data.join("logs"))
            .unwrap()
            .flatten()
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect();
        assert!(logs.contains("\"action\":\"delete\"") && logs.contains("\"action\":\"restore\""));

        drop((full, dry, left));
        let _ = std::fs::remove_dir_all(&data);
    }

    fn portable(folder: &std::path::Path) -> InstalledApp {
        InstalledApp {
            id: format!("portable:{}", crate::paths::key(folder)),
            name: "WipePortableFixture".into(),
            publisher: None,
            version: None,
            install_date: None,
            size_bytes: None,
            install_location: Some(folder.to_path_buf()),
            location_inferred: false,
            source: crate::apps::model::AppSource::Portable,
            is_system: false,
            uninstall_string: None,
            quiet_uninstall_string: None,
            product_code: None,
            registry_keys: vec![],
            package_full_name: None,
            package_family_name: None,
            icon_source: None,
        }
    }

    #[test]
    #[ignore = "uses Wipe's data folder; run with --ignored --test-threads=1"]
    fn portable_app_is_moved_into_its_backup_and_undone() {
        let data = std::env::temp_dir().join(format!("wipe-pdata-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        // SAFETY: this ignored test runs alone (`--ignored --test-threads=1`).
        unsafe { std::env::set_var("WIPE_DATA_DIR", &data) };
        let folder =
            std::env::temp_dir().join(format!("WipePortableFixture{}", std::process::id()));
        std::fs::create_dir_all(folder.join("data")).unwrap();
        std::fs::write(folder.join("app.exe"), "fake exe").unwrap();
        std::fs::write(folder.join(r"data\save.dat"), "save").unwrap();
        let app = portable(&folder);
        let control = UninstallControl::default();
        let emit = |_: Phase, _: &Session| {};
        assert_eq!(command::plan(&app), Plan::Folder(folder.clone()));

        // A dry run touches nothing.
        let s = run(
            &app,
            std::slice::from_ref(&app),
            None,
            &settings(true),
            &control,
            &emit,
        )
        .unwrap();
        assert_eq!(s.uninstaller.status, UninstallStatus::DryRun);
        assert!(folder.join("app.exe").exists());

        // While the app runs (a file is open), nothing is moved.
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _open = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(folder.join("app.exe"))
                .unwrap();
            let s = run(
                &app,
                std::slice::from_ref(&app),
                None,
                &settings(false),
                &control,
                &emit,
            )
            .unwrap();
            assert_eq!(s.uninstaller.status, UninstallStatus::Failed);
            let msg = s.uninstaller.message.unwrap_or_default();
            assert!(msg.starts_with("Close WipePortableFixture"), "{msg}");
            assert!(folder.join(r"data\save.dat").exists());
            assert!(s.items.iter().all(|i| i.backup.is_none()));
        }

        // The real thing: the folder is moved into the backup, not packed.
        let mut s = run(
            &app,
            std::slice::from_ref(&app),
            None,
            &settings(false),
            &control,
            &emit,
        )
        .unwrap();
        assert_eq!(
            s.uninstaller.status,
            UninstallStatus::Removed,
            "{:?}",
            s.uninstaller
        );
        assert!(!folder.exists());
        let item = &s.items[0];
        assert!(item.removed && item.size_bytes > 0);
        let backup = s.dir().join(item.backup.as_ref().unwrap());
        assert!(backup.join(r"data\save.dat").exists(), "moved as a folder");

        // Undo moves it back.
        let report = remover::undo(&mut s).unwrap();
        assert_eq!(report.restored, 1, "{:?}", report.errors);
        assert_eq!(
            std::fs::read_to_string(folder.join(r"data\save.dat")).unwrap(),
            "save"
        );
        assert!(!backup.exists());

        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The Ardia report: with backups set to "never", nothing may be packed, and deleting a
    /// backup must keep the History entry.
    #[test]
    #[ignore = "uses Wipe's data folder; run with --ignored --test-threads=1"]
    fn never_backs_up_and_deleting_a_backup_keeps_history() {
        let data = std::env::temp_dir().join(format!("wipe-ndata-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        // SAFETY: this ignored test runs alone (`--ignored --test-threads=1`).
        unsafe { std::env::set_var("WIPE_DATA_DIR", &data) };
        let control = UninstallControl::default();
        let emit = |_: Phase, _: &Session| {};
        let make = |tag: &str| {
            let folder = std::env::temp_dir().join(format!("WipeNever{tag}{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("app.exe"), "fake exe").unwrap();
            folder
        };

        // "Never": removed, no backup written, entry still in History.
        let folder = make("A");
        let app = portable(&folder);
        let never = Settings {
            keep_backups: KeepBackups::Never,
            ..settings(false)
        };
        let s = run(
            &app,
            std::slice::from_ref(&app),
            None,
            &never,
            &control,
            &emit,
        )
        .unwrap();
        assert_eq!(s.uninstaller.status, UninstallStatus::Removed);
        assert!(!folder.exists());
        assert!(s.items[0].removed && s.items[0].backup.is_none());
        let files: Vec<_> = std::fs::read_dir(s.dir()).unwrap().flatten().collect();
        assert_eq!(files.len(), 1, "only manifest.json");
        // Undo says what it could not put back instead of claiming success.
        let mut never_session = Session::load(&s.id).unwrap();
        let report = crate::clean::remover::undo(&mut never_session).unwrap();
        assert_eq!((report.restored, report.not_backed_up), (0, 1));

        // With a backup, "Delete backup" frees it and keeps the entry.
        let folder = make("B");
        let app = portable(&folder);
        let s = run(
            &app,
            std::slice::from_ref(&app),
            None,
            &settings(false),
            &control,
            &emit,
        )
        .unwrap();
        assert!(s.items[0].backup.is_some());
        let freed = Session::discard_backup(&s.id).unwrap();
        assert!(freed > 0);
        let kept = Session::load(&s.id).unwrap();
        assert!(kept.items[0].removed && kept.items[0].backup.is_none());
        assert_eq!(Session::list().len(), 2);

        // A delete that stops part way (a file held open) never leaves a moved folder
        // that Undo would put back half empty.
        let folder = make("C");
        std::fs::write(folder.join("data.bin"), "more").unwrap();
        let app = portable(&folder);
        let s = run(
            &app,
            std::slice::from_ref(&app),
            None,
            &settings(false),
            &control,
            &emit,
        )
        .unwrap();
        let moved = s.dir().join(s.items[0].backup.as_ref().unwrap());
        assert!(moved.is_dir(), "moved, not packed");
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(moved.join("app.exe"))
                .unwrap()
        };
        assert!(Session::discard_backup(&s.id).is_err());
        drop(held);
        let kept = Session::load(&s.id).unwrap();
        assert!(kept.items[0].backup.is_none(), "no Undo from a partial folder");

        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn restoring_a_moved_folder_keeps_files_that_came_back() {
        let root = std::env::temp_dir().join(format!("wipe-moved-{}", std::process::id()));
        let backup = root.join("backup");
        let target = root.join("App");
        std::fs::create_dir_all(backup.join("sub")).unwrap();
        std::fs::write(backup.join("a.txt"), "old").unwrap();
        std::fs::write(backup.join(r"sub\b.txt"), "old").unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("a.txt"), "new").unwrap();
        let r = crate::clean::backup::restore_path(&backup, &target, false).unwrap();
        assert_eq!((r.restored, r.skipped), (1, 1));
        assert_eq!(
            std::fs::read_to_string(target.join("a.txt")).unwrap(),
            "new"
        );
        assert!(target.join(r"sub\b.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn entries_of_installed_apps_cannot_be_removed() {
        let app = InstalledApp {
            id: "reg:hkcu:x".into(),
            name: "X".into(),
            publisher: None,
            version: None,
            install_date: None,
            size_bytes: None,
            install_location: Some(std::env::temp_dir()),
            location_inferred: false,
            source: crate::apps::model::AppSource::Desktop,
            is_system: false,
            uninstall_string: None,
            quiet_uninstall_string: None,
            product_code: None,
            registry_keys: vec![format!(r"HKCU\{UNINSTALL}\x")],
            package_full_name: None,
            package_family_name: None,
            icon_source: None,
        };
        let mut s = Session {
            id: "t".into(),
            app_id: app.id.clone(),
            app_name: "X".into(),
            publisher: None,
            version: None,
            source: app.source,
            icon: None,
            install_location: app.install_location.clone(),
            location_inferred: false,
            registry_keys: app.registry_keys.clone(),
            package_full_name: None,
            package_family_name: None,
            started_at: 0,
            finished_at: None,
            dry_run: false,
            restore_point: skipped("test"),
            uninstaller: Uninstaller {
                status: UninstallStatus::StillInstalled,
                command: None,
                exit_code: None,
                message: None,
            },
            items: vec![],
            undone_at: None,
        };
        let err = remove_entries(&mut s, &[app], true).unwrap_err();
        assert!(err.contains("still looks installed"), "{err}");
    }
}
