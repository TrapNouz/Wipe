//! User settings, kept by the backend so safety options (like dry run) cannot be
//! bypassed by the UI.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::appdata;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Ask Windows for a restore point before each uninstall.
    pub create_restore_point: bool,
    /// Go through every step but change nothing: no uninstaller, no deletions.
    pub dry_run: bool,
    /// Look for a new version of Wipe at startup.
    pub check_for_updates: bool,
    /// What happens to an uninstall's backup once it is finished.
    pub keep_backups: KeepBackups,
    /// Search the whole registry and deeper folders for leftovers (slower; finds more
    /// items that need a look).
    pub deep_scan: bool,
}

/// What happens to an uninstall's History entry and backup once it is finished.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeepBackups {
    /// Ask each time, saying how much space the backup uses.
    #[default]
    Ask,
    /// Keep it in History, for Undo.
    Always,
    /// Delete it (and the History entry) right away: no Undo.
    Never,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            create_restore_point: true,
            dry_run: false,
            check_for_updates: true,
            keep_backups: KeepBackups::Ask,
            deep_scan: false,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read(appdata::settings_file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        appdata::write_atomic(&appdata::settings_file(), &json)
            .map_err(|e| format!("Could not save settings: {e}"))
    }
}

#[derive(Clone)]
pub struct SettingsState(Arc<Mutex<Settings>>);

impl SettingsState {
    pub fn load() -> Self {
        Self(Arc::new(Mutex::new(Settings::load())))
    }

    pub fn get(&self) -> Settings {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set(&self, settings: Settings) -> Result<Settings, String> {
        settings.save()?;
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = settings.clone();
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str(r#"{"dryRun":true}"#).unwrap();
        assert!(s.dry_run);
        assert!(s.create_restore_point);
        assert_eq!(s.keep_backups, KeepBackups::Ask);
        assert!(!s.deep_scan);
        let s: Settings = serde_json::from_str(r#"{"keepBackups":"never"}"#).unwrap();
        assert_eq!(s.keep_backups, KeepBackups::Never);
    }
}
