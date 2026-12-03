use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppSource {
    Desktop,
    Store,
    Portable,
}

/// Where an app's icon comes from. Not sent to the UI; icons are fetched with `app_icon`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconSource {
    /// An .exe, .dll or .ico file and the icon index inside it.
    File { path: PathBuf, index: i32 },
    /// A ready image such as a Store logo (.png).
    Image(PathBuf),
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    /// Stable id: `reg:<scope>:<key>`, `appx:<full name>` or `portable:<path>`.
    pub id: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    /// Unix seconds.
    pub install_date: Option<i64>,
    pub size_bytes: Option<u64>,
    pub install_location: Option<PathBuf>,
    /// True when install_location was guessed from the icon or uninstaller path.
    pub location_inferred: bool,
    pub source: AppSource,
    /// Windows components, updates and entries that cannot be uninstalled. Hidden by default.
    pub is_system: bool,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    /// MSI product code (`{GUID}`), when the uninstall key is one.
    pub product_code: Option<String>,
    /// Every uninstall key that describes this app (several after merging duplicates).
    pub registry_keys: Vec<String>,
    pub package_full_name: Option<String>,
    pub package_family_name: Option<String>,
    #[serde(skip)]
    pub icon_source: Option<IconSource>,
}

impl InstalledApp {
    /// Folders this app's entry points at, used to tell portable apps apart.
    pub fn referenced_paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Some(location) = &self.install_location {
            out.push(location.clone());
        }
        if let Some(IconSource::File { path, .. }) = &self.icon_source
            && let Some(parent) = path.parent()
        {
            out.push(parent.to_path_buf());
        }
        for command in [&self.uninstall_string, &self.quiet_uninstall_string]
            .into_iter()
            .flatten()
        {
            if let Some(parent) = crate::paths::command_exe(command)
                .as_deref()
                .and_then(|p| p.parent())
            {
                out.push(parent.to_path_buf());
            }
        }
        out
    }
}
