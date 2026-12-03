use tauri::State;

use crate::settings::{Settings, SettingsState};

#[tauri::command]
pub fn get_settings(settings: State<'_, SettingsState>) -> Settings {
    settings.get()
}

#[tauri::command]
pub fn set_settings(
    value: Settings,
    settings: State<'_, SettingsState>,
) -> Result<Settings, String> {
    settings.set(value)
}
