use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use tauri::State;
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::Channel;

use crate::apps::detect;
use crate::apps::state::AppsState;
use crate::clean::regkey::KeyPath;
use crate::clean::session::{RestorePoint, Session, UninstallStatus};
use crate::time;
use crate::scan::{self, CleanReport, Finding, FindingKind, ScanProgress, ScanState};
use crate::settings::{KeepBackups, SettingsState};
use crate::uninstall::UninstallControl;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Look for what an uninstalled app left behind. The app list is detected again first,
/// so anything another app installed in the meantime is protected too.
#[tauri::command]
pub async fn scan_leftovers(
    session_id: String,
    deep: bool,
    on_progress: Channel<ScanProgress>,
    apps: State<'_, AppsState>,
    scans: State<'_, ScanState>,
) -> Result<Vec<Finding>, String> {
    let apps = apps.inner().clone();
    let scans = scans.inner().clone();
    spawn_blocking(move || {
        let session = Session::load(&session_id)?;
        if !scan::can_scan(&session) {
            return Err("Wipe looks for leftovers only after an app is uninstalled".into());
        }
        let installed = detect::detect_all();
        apps.set_apps(&installed);
        if scan::reinstalled(&session, &installed) {
            return Err(format!(
                "{} is installed again. Uninstall it first, then look for leftovers.",
                session.app_name
            ));
        }
        // Looked for by name: still refuse if an app of that name is installed now.
        if session.uninstaller.status == UninstallStatus::NotInstalled {
            scan::by_name(&session.app_name, session.publisher.as_deref(), &installed)?;
        }
        // A closed window just drops the updates; the scan itself carries on.
        let findings = scan::scan_reporting(&session, &installed, deep, move |p| {
            let _ = on_progress.send(p);
        });
        scans.put(&session_id, findings.clone());
        Ok(findings)
    })
    .await
    .map_err(|e| format!("The leftover scan stopped unexpectedly: {e}"))?
}

/// Start a History entry for an app that is not installed (removed outside Wipe), so
/// its leftovers can be looked for by name with `scan_leftovers`.
#[tauri::command]
pub async fn scan_by_name(
    name: String,
    publisher: Option<String>,
    apps: State<'_, AppsState>,
) -> Result<Session, String> {
    let apps = apps.inner().clone();
    spawn_blocking(move || {
        let installed = detect::detect_all();
        apps.set_apps(&installed);
        let app = scan::by_name(&name, publisher.as_deref(), &installed)?;
        let mut session = Session::create(&app, None, false)?;
        session.restore_point = RestorePoint::Skipped {
            reason: "Nothing to uninstall".into(),
        };
        session.uninstaller.status = UninstallStatus::NotInstalled;
        session.uninstaller.message = Some("Looked for by name".into());
        session.finished_at = Some(time::now());
        session.save()?;
        Ok(session)
    })
    .await
    .map_err(|e| format!("Wipe stopped unexpectedly: {e}"))?
}

/// Remove the chosen leftovers (by id, from the last scan). Risky ones must also be
/// listed in `confirmed`.
#[tauri::command]
pub async fn clean_leftovers(
    session_id: String,
    ids: Vec<String>,
    confirmed: Vec<String>,
    apps: State<'_, AppsState>,
    scans: State<'_, ScanState>,
    control: State<'_, UninstallControl>,
    settings: State<'_, SettingsState>,
) -> Result<CleanReport, String> {
    let findings = scans
        .get(&session_id)
        .ok_or("Scan again: Wipe no longer has this list of leftovers")?;
    let installed = apps.all();
    let backups = settings.get().keep_backups != KeepBackups::Never;
    let scans = scans.inner().clone();
    let busy = control.start()?;
    spawn_blocking(move || {
        let _busy = busy;
        let session = Session::load(&session_id)?;
        let report = scan::clean(session, &findings, &ids, &confirmed, &installed, backups)?;
        scans.forget(&session_id);
        Ok(report)
    })
    .await
    .map_err(|e| format!("Cleaning stopped unexpectedly: {e}"))?
}

/// Show a leftover: File Explorer for files and folders, Registry Editor for keys and
/// values, the Services, Task Scheduler or Firewall console for the rest.
#[tauri::command]
pub fn reveal_leftover(
    session_id: String,
    id: String,
    scans: State<'_, ScanState>,
) -> Result<(), String> {
    let finding = scans
        .get(&session_id)
        .and_then(|all| all.into_iter().find(|f| f.id == id))
        .ok_or("Scan again: Wipe no longer has this leftover")?;
    match finding.kind {
        FindingKind::RegistryKey | FindingKind::RegistryValue => {
            open_registry_editor(&finding.target)
        }
        FindingKind::Folder | FindingKind::Shortcut => open_explorer(Path::new(&finding.target)),
        FindingKind::Service => open_console("services.msc"),
        FindingKind::Task => open_console("taskschd.msc"),
        FindingKind::FirewallRule => open_console("wf.msc"),
    }
}

/// A management console. `start` goes through the shell, which shows the UAC prompt
/// these consoles need when Wipe itself is not elevated.
fn open_console(name: &str) -> Result<(), String> {
    std::process::Command::new(windows_dir().join(r"System32\cmd.exe"))
        .args(["/c", "start", "", name])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open {name}: {e}"))
}

fn windows_dir() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

fn open_explorer(path: &Path) -> Result<(), String> {
    let mut command = std::process::Command::new(windows_dir().join("explorer.exe"));
    if path.exists() {
        // `/select,` needs the path in the same argument, quoted as one.
        command.raw_arg(format!("/select,\"{}\"", path.display()));
    } else {
        command.arg(path.parent().unwrap_or(path));
    }
    command
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open File Explorer: {e}"))
}

/// Registry Editor opens at the key it last showed, which it reads from its own
/// `LastKey` setting. Wipe sets that, then starts it.
fn open_registry_editor(key: &str) -> Result<(), String> {
    let key = KeyPath::parse(key).ok_or("Invalid key path")?;
    let hive = if key.hive == "HKLM" {
        "HKEY_LOCAL_MACHINE"
    } else {
        "HKEY_CURRENT_USER"
    };
    let (settings, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit")
        .map_err(|e| format!("Could not prepare Registry Editor: {e}"))?;
    settings
        .set_value("LastKey", &format!(r"Computer\{hive}\{}", key.sub))
        .map_err(|e| format!("Could not prepare Registry Editor: {e}"))?;
    // `start` goes through the shell, which shows the UAC prompt Registry Editor needs
    // when Wipe itself is not elevated.
    std::process::Command::new(windows_dir().join(r"System32\cmd.exe"))
        .args(["/c", "start", "", "regedit.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open Registry Editor: {e}"))
}
