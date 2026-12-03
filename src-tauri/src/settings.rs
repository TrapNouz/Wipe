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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            create_restore_point: true,
            dry_run: false,
            check_for_updates: true,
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
    }
}
