use std::os::windows::process::CommandExt;

use serde::Serialize;
use tauri::async_runtime::spawn_blocking;

use crate::clean::remover::{self, UndoReport};
use crate::clean::session::Session;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    #[serde(flatten)]
    session: Session,
    backup_bytes: u64,
}

/// Every uninstall Wipe has done, newest first.
#[tauri::command]
pub async fn history_list() -> Result<Vec<HistoryEntry>, String> {
    spawn_blocking(|| {
        Session::list()
            .into_iter()
            .map(|session| HistoryEntry {
                backup_bytes: session.backup_bytes(),
                session,
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    session: Session,
    report: UndoReport,
}

/// Put back everything an uninstall session removed.
#[tauri::command]
pub async fn history_undo(id: String) -> Result<UndoResult, String> {
    spawn_blocking(move || {
        let mut session = Session::load(&id)?;
        let report = remover::undo(&mut session)?;
        Ok(UndoResult { session, report })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Size of one entry's backups, for "Keep the backup?" after a cleanup.
#[tauri::command]
pub async fn history_size(id: String) -> Result<u64, String> {
    spawn_blocking(move || Session::load(&id).map(|s| s.backup_bytes()))
        .await
        .map_err(|e| e.to_string())?
}

/// Delete one entry's backups but keep the entry. Returns the bytes freed.
#[tauri::command]
pub async fn history_discard_backup(id: String) -> Result<u64, String> {
    spawn_blocking(move || Session::discard_backup(&id))
        .await
        .map_err(|e| e.to_string())?
}

/// Delete one entry and its backups. Returns the bytes freed.
#[tauri::command]
pub async fn history_delete(id: String) -> Result<u64, String> {
    spawn_blocking(move || Session::delete(&id))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearResult {
    deleted: usize,
    freed_bytes: u64,
    errors: Vec<String>,
}

/// Delete every entry and its backups. Entries that fail are reported, the rest go.
#[tauri::command]
pub async fn history_clear() -> Result<ClearResult, String> {
    spawn_blocking(|| {
        let mut out = ClearResult {
            deleted: 0,
            freed_bytes: 0,
            errors: Vec::new(),
        };
        for session in Session::list() {
            match Session::delete(&session.id) {
                Ok(bytes) => {
                    out.deleted += 1;
                    out.freed_bytes += bytes;
                }
                Err(e) => out.errors.push(e),
            }
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

/// Open the session's backup folder in File Explorer.
#[tauri::command]
pub fn history_reveal(id: String) -> Result<(), String> {
    let dir = Session::load(&id)?.dir();
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::process::Command::new(std::path::Path::new(&root).join("explorer.exe"))
        .arg(dir)
        .creation_flags(0x0800_0000)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open File Explorer: {e}"))
}
