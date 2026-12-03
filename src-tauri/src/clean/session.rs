//! One uninstall, as recorded in History: `backups\<app>-<timestamp>\manifest.json`
//! next to the `.reg` files and zips of everything Wipe removed.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::apps::model::{AppSource, InstalledApp};
use crate::{appdata, time};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum RestorePoint {
    /// Not requested (turned off in Settings, dry run, or nothing to run).
    #[serde(rename_all = "camelCase")]
    Skipped { reason: String },
    #[serde(rename_all = "camelCase")]
    Created { sequence: i64 },
    /// Windows allows one restore point per 24 hours and returned an earlier one.
    #[serde(rename_all = "camelCase")]
    Reused { sequence: i64, created_at: i64 },
    #[serde(rename_all = "camelCase")]
    Failed { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UninstallStatus {
    /// Still running, or the session was only used to remove an entry.
    NotRun,
    /// Dry run: the uninstaller would have run.
    DryRun,
    /// The app's uninstall entries are gone.
    Removed,
    /// The entries remain (the uninstaller was cancelled or failed).
    StillInstalled,
    /// The entries remain but the app's folder is gone: a leftover entry.
    EntryLeftBehind,
    /// The uninstaller file does not exist.
    UninstallerMissing,
    /// The app has no uninstaller (portable apps).
    NoUninstaller,
    /// Wipe could not start the uninstaller.
    Failed,
    /// Looked for by name: the app was not installed (removed outside Wipe), so only
    /// its leftovers were looked for.
    NotInstalled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Uninstaller {
    pub status: UninstallStatus,
    pub command: Option<String>,
    pub exit_code: Option<u32>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    RegistryKey,
    RegistryValue,
    File,
    Folder,
    Service,
    Task,
    FirewallRule,
}

/// Something Wipe removed (or, in a dry run, would have removed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub kind: ItemKind,
    pub target: String,
    /// A readable name when the target is not one (a value's name, a rule's name).
    #[serde(default)]
    pub label: Option<String>,
    /// Backup file, relative to the session folder.
    pub backup: Option<String>,
    pub size_bytes: u64,
    pub removed: bool,
    pub restored: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    /// Folder name under `backups`.
    pub id: String,
    pub app_id: String,
    pub app_name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub source: AppSource,
    /// Data URL, so History can show the icon after the app is gone.
    pub icon: Option<String>,
    pub install_location: Option<PathBuf>,
    /// True when `install_location` was guessed, not recorded by the installer.
    #[serde(default)]
    pub location_inferred: bool,
    /// The app's uninstall entries when the session started.
    pub registry_keys: Vec<String>,
    #[serde(default)]
    pub package_full_name: Option<String>,
    #[serde(default)]
    pub package_family_name: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub dry_run: bool,
    pub restore_point: RestorePoint,
    pub uninstaller: Uninstaller,
    pub items: Vec<Item>,
    pub undone_at: Option<i64>,
}

impl Session {
    /// Start a session and create its folder.
    pub fn create(app: &InstalledApp, icon: Option<String>, dry_run: bool) -> Result<Self, String> {
        let started_at = time::now();
        let base = format!("{}-{}", appdata::slug(&app.name), time::stamp(started_at));
        let root = appdata::backups();
        let mut id = base.clone();
        let mut n = 2;
        while root.join(&id).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        std::fs::create_dir_all(root.join(&id))
            .map_err(|e| format!("Could not create the backup folder: {e}"))?;
        let session = Self {
            id,
            app_id: app.id.clone(),
            app_name: app.name.clone(),
            publisher: app.publisher.clone(),
            version: app.version.clone(),
            source: app.source,
            icon,
            install_location: app.install_location.clone(),
            location_inferred: app.location_inferred,
            registry_keys: app.registry_keys.clone(),
            package_full_name: app.package_full_name.clone(),
            package_family_name: app.package_family_name.clone(),
            started_at,
            finished_at: None,
            dry_run,
            restore_point: RestorePoint::Skipped {
                reason: "Not requested".into(),
            },
            uninstaller: Uninstaller {
                status: UninstallStatus::NotRun,
                command: None,
                exit_code: None,
                message: None,
            },
            items: Vec::new(),
            undone_at: None,
        };
        session.save()?;
        Ok(session)
    }

    pub fn dir(&self) -> PathBuf {
        appdata::backups().join(&self.id)
    }

    pub fn save(&self) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        appdata::write_atomic(&self.dir().join("manifest.json"), &json)
            .map_err(|e| format!("Could not save the History record: {e}"))
    }

    /// Load a session by id. Ids come from the UI, so only plain folder names are accepted.
    pub fn load(id: &str) -> Result<Self, String> {
        if id.is_empty() || id.contains(['\\', '/', ':']) || id.starts_with('.') {
            return Err("Invalid History id".into());
        }
        let bytes = std::fs::read(appdata::backups().join(id).join("manifest.json"))
            .map_err(|_| "This History entry no longer exists".to_string())?;
        let session: Self =
            serde_json::from_slice(&bytes).map_err(|e| format!("Unreadable History entry: {e}"))?;
        if session.id != id {
            return Err("History entry does not match its folder".into());
        }
        Ok(session)
    }

    /// Every session, newest first. Unreadable folders are skipped.
    pub fn list() -> Vec<Self> {
        let Ok(entries) = std::fs::read_dir(appdata::backups()) else {
            return Vec::new();
        };
        let mut out: Vec<Self> = entries
            .flatten()
            .filter_map(|e| Self::load(&e.file_name().to_string_lossy()).ok())
            .collect();
        out.sort_by_key(|s| std::cmp::Reverse(s.started_at));
        out
    }

    /// Size of the backup folder on disk.
    pub fn backup_bytes(&self) -> u64 {
        crate::apps::size::dir_size(&self.dir())
    }

    /// Delete the backups but keep the History entry, so it still shows what was
    /// removed and when (without Undo). Returns the bytes freed.
    pub fn discard_backup(id: &str) -> Result<u64, String> {
        let mut session = Self::load(id)?;
        let dir = session.dir();
        let before = session.backup_bytes();
        // A moved folder is deleted file by file: if that stops part way, what is left
        // must not look like a whole backup, or Undo would put back a broken app. So it
        // loses Undo before anything is deleted. A packed backup is one file: it is
        // either still whole or gone, which the check after the delete handles.
        let mut moved = false;
        for item in &mut session.items {
            if item.backup.as_ref().is_some_and(|b| dir.join(b).is_dir()) {
                item.backup = None;
                moved = true;
            }
        }
        if moved {
            session.save()?;
        }
        let mut errors = Vec::new();
        for entry in std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .flatten()
        {
            if entry.file_name() == "manifest.json" {
                continue;
            }
            let path = entry.path();
            let r = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if let Err(e) = r {
                errors.push(format!("{}: {e}", path.display()));
            }
        }
        for item in &mut session.items {
            if item.backup.as_ref().is_some_and(|b| !dir.join(b).exists()) {
                item.backup = None;
            }
        }
        session.save()?;
        let result = if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Could not delete all of the backup of {}: {}",
                session.app_name,
                errors.join("; ")
            ))
        };
        super::log::audit(
            id,
            "backup-delete",
            &dir.to_string_lossy(),
            result.as_ref().map(|_| ()).map_err(String::as_str),
        )?;
        result.map(|()| before.saturating_sub(session.backup_bytes()))
    }

    /// Delete a History entry and its backups for good. Only real sessions (a folder in
    /// `backups` with a matching manifest) can be deleted. Returns the bytes freed.
    pub fn delete(id: &str) -> Result<u64, String> {
        let session = Self::load(id)?;
        let dir = session.dir();
        let bytes = session.backup_bytes();
        let result = std::fs::remove_dir_all(&dir)
            .map_err(|e| format!("Could not delete the backup of {}: {e}", session.app_name));
        super::log::audit(
            id,
            "history-delete",
            &dir.to_string_lossy(),
            result.as_ref().map(|_| ()).map_err(String::as_str),
        )?;
        result.map(|()| bytes)
    }
}
