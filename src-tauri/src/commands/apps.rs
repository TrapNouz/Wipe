use serde::Serialize;
use tauri::State;
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::Channel;

use crate::apps::model::InstalledApp;
use crate::apps::state::AppsState;
use crate::apps::{detect, icons, size};

/// Detect every installed app. Replaces the backend's app list.
#[tauri::command]
pub async fn list_apps(state: State<'_, AppsState>) -> Result<Vec<InstalledApp>, String> {
    let apps = spawn_blocking(detect::detect_all)
        .await
        .map_err(|e| format!("App detection failed: {e}"))?;
    state.set_apps(&apps);
    Ok(apps)
}

/// The app's icon as a data URL, or `None` when it has none. Cached per app.
#[tauri::command]
pub async fn app_icon(id: String, state: State<'_, AppsState>) -> Result<Option<String>, String> {
    if let Some(cached) = state.cached_icon(&id) {
        return Ok(cached);
    }
    let Some(app) = state.get(&id) else {
        return Ok(None);
    };
    let icon =
        spawn_blocking(move || icons::resolve_source(&app).and_then(|src| icons::render(&src)))
            .await
            .map_err(|e| format!("Icon extraction failed: {e}"))?;
    state.store_icon(&id, icon.clone());
    Ok(icon)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SizeUpdate {
    id: String,
    size_bytes: u64,
}

/// Measure the folders of apps with no recorded size, streaming each result.
#[tauri::command]
pub async fn measure_sizes(
    state: State<'_, AppsState>,
    on_size: Channel<SizeUpdate>,
) -> Result<(), String> {
    let state = state.inner().clone();
    spawn_blocking(move || {
        size::measure_missing(&state, |id, bytes| {
            let _ = on_size.send(SizeUpdate {
                id: id.to_string(),
                size_bytes: bytes,
            });
        });
    })
    .await
    .map_err(|e| format!("Size measuring failed: {e}"))
}
