//! The last detected app list, kept in the backend so later commands act on ids
//! instead of trusting paths sent by the UI.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use super::model::InstalledApp;

#[derive(Default)]
struct Inner {
    apps: HashMap<String, InstalledApp>,
    /// Data URLs; `None` means "looked, no icon".
    icons: HashMap<String, Option<String>>,
}

#[derive(Clone, Default)]
pub struct AppsState(Arc<Mutex<Inner>>);

impl AppsState {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_apps(&self, apps: &[InstalledApp]) {
        let mut inner = self.lock();
        inner.apps = apps.iter().map(|a| (a.id.clone(), a.clone())).collect();
    }

    pub fn get(&self, id: &str) -> Option<InstalledApp> {
        self.lock().apps.get(id).cloned()
    }

    pub fn all(&self) -> Vec<InstalledApp> {
        self.lock().apps.values().cloned().collect()
    }

    pub fn set_size(&self, id: &str, bytes: u64) {
        if let Some(app) = self.lock().apps.get_mut(id) {
            app.size_bytes = Some(bytes);
        }
    }

    pub fn cached_icon(&self, id: &str) -> Option<Option<String>> {
        self.lock().icons.get(id).cloned()
    }

    pub fn store_icon(&self, id: &str, icon: Option<String>) {
        self.lock().icons.insert(id.to_string(), icon);
    }
}
