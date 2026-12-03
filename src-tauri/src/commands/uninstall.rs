use serde::Serialize;
use tauri::State;
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::Channel;

use crate::apps::state::AppsState;
use crate::clean::session::Session;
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
