use serde::Serialize;
use tauri::State;
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::Channel;

use crate::apps::state::AppsState;
use crate::clean::session::Session;
use crate::clean::{log, running};
use crate::paths;
use crate::settings::SettingsState;
use crate::uninstall::{self, Phase, UninstallControl};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    phase: Phase,
    session: Session,
}

/// Uninstall an app by id. Progress is streamed as each phase starts.
#[tauri::command]
pub async fn uninstall_app(
    id: String,
    on_progress: Channel<Progress>,
    apps: State<'_, AppsState>,
    settings: State<'_, SettingsState>,
    control: State<'_, UninstallControl>,
) -> Result<Session, String> {
    let app = apps
        .get(&id)
        .ok_or("This app is no longer in the list. Refresh and try again.")?;
    let icon = apps.cached_icon(&id).flatten();
    let all = apps.all();
    let settings = settings.get();
    let control = control.inner().clone();
    let busy = control.start()?;
    spawn_blocking(move || {
        let _busy = busy;
        uninstall::run(&app, &all, icon, &settings, &control, &|phase, session| {
            let _ = on_progress.send(Progress {
                phase,
                session: session.clone(),
            });
        })
    })
    .await
    .map_err(|e| format!("The uninstall stopped unexpectedly: {e}"))?
}

/// A program running from an app's folder.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningProgram {
    pid: u32,
    name: String,
    path: String,
}

/// The app's folder, when it is narrow enough to say "this program belongs to the app"
/// (never a whole drive, Program Files or a user folder).
fn app_folder(apps: &AppsState, id: &str) -> Option<std::path::PathBuf> {
    let folder = apps.get(id)?.install_location?;
    (folder.is_dir() && !paths::is_too_broad(&folder, &paths::broad_folders())).then_some(folder)
}

/// The programs running from the app's folder: the app itself, its tray icon or
/// background process. Checked before an uninstall, so the user can close them first.
#[tauri::command]
pub async fn app_running(
    id: String,
    apps: State<'_, AppsState>,
) -> Result<Vec<RunningProgram>, String> {
    let Some(folder) = app_folder(&apps, &id) else {
        return Ok(Vec::new());
    };
    spawn_blocking(move || {
        running::inside(&folder)
            .into_iter()
            .map(|p| RunningProgram {
                pid: p.pid,
                name: p.name(),
                path: p.exe.display().to_string(),
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Close the programs running from the app's folder, when the user asked to. Windows
/// are asked to close (the app can save); programs without a window are ended. Fails,
/// naming them, if any are still running.
#[tauri::command]
pub async fn close_app(id: String, apps: State<'_, AppsState>) -> Result<(), String> {
    let folder = app_folder(&apps, &id).ok_or("Wipe doesn't know where this app runs from")?;
    spawn_blocking(move || {
        let result = running::close_all(&folder);
        if let Ok(closed) = &result {
            for p in closed {
                log::audit(&id, "close-program", &p.exe.to_string_lossy(), Ok(()))?;
            }
        }
        if let Err(e) = &result {
            log::audit(&id, "close-program", &folder.to_string_lossy(), Err(e.as_str()))?;
        }
        result.map(|_| ())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stop waiting for the running uninstaller. It is not closed.
#[tauri::command]
pub fn uninstall_stop_waiting(control: State<'_, UninstallControl>) {
    control.stop_waiting();
}

/// Check again whether the app from a session is still installed.
#[tauri::command]
pub async fn uninstall_recheck(session_id: String) -> Result<Session, String> {
    spawn_blocking(move || {
        let mut session = Session::load(&session_id)?;
        uninstall::recheck(&mut session)?;
        Ok(session)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Remove the uninstall entries an app left behind, with a backup. Pass the session of
/// the uninstall that left them, or none to start a new History entry for the app.
#[tauri::command]
pub async fn remove_leftover_entry(
    app_id: String,
    session_id: Option<String>,
    apps: State<'_, AppsState>,
    settings: State<'_, SettingsState>,
) -> Result<Session, String> {
    let all = apps.all();
    let app = apps.get(&app_id);
    let icon = apps.cached_icon(&app_id).flatten();
    let dry_run = settings.get().dry_run;
    let backups = settings.get().keep_backups != crate::settings::KeepBackups::Never;
    spawn_blocking(move || {
        let is_new = session_id.is_none();
        let mut session = match session_id {
            Some(id) => Session::load(&id)?,
            None => {
                let app = app.ok_or("This app is no longer in the list")?;
                let mut session = Session::create(&app, icon, dry_run)?;
                uninstall::entry_status(&app, &mut session);
                session
            }
        };
        if session.app_id != app_id {
            return Err("This History entry belongs to another app".into());
        }
        let result = uninstall::remove_entries(&mut session, &all, backups);
        if is_new && session.items.is_empty() {
            // Nothing happened: do not leave an empty entry in History.
            let _ = std::fs::remove_dir_all(session.dir());
            return result.map(|()| session);
        }
        session.finished_at.get_or_insert(crate::time::now());
        session.save()?;
        result.map(|()| session)
    })
    .await
    .map_err(|e| e.to_string())?
}
