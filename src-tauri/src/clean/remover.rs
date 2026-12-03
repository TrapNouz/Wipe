//! The one function that deletes anything: [`Remover::remove`]. It checks the safety
//! rules, backs up, writes the audit log, honors dry run, and records the item in the
//! session so History can undo it. [`undo`] is its reverse.

use std::path::{Path, PathBuf};

use serde::Serialize;
use walkdir::WalkDir;

use super::backup;
use super::guard::{Guard, Target};
use super::log::audit;
use super::regkey::KeyPath;
use super::session::{Item, ItemKind, Session};
use crate::time;

/// Why an item is left alone when Wipe runs without administrator rights. The UI looks
/// for "administrator rights" to explain it.
pub const NEEDS_ADMIN: &str = "Needs administrator rights. Run Wipe as administrator to remove it";

/// Windows' "access is denied" error.
const ERROR_ACCESS_DENIED: i32 = 5;

/// True when Wipe runs without administrator rights and Windows would refuse to delete
/// `target` (an `HKLM` key, a folder in Program Files, an all-users shortcut...).
/// Checked before anything is backed up, so nothing is left half done.
pub fn needs_admin(target: &Target) -> bool {
    if crate::system::is_elevated() {
        return false;
    }
    match target {
        Target::RegistryKey(raw) => KeyPath::parse(raw).is_some_and(|k| k.delete_denied()),
        Target::Path(path) => delete_denied(path),
    }
}

/// Ask Windows for delete access to `path` without deleting it. Missing paths and
/// sharing errors are not "denied" (the in-use check reports those).
fn delete_denied(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const FILE_SHARE_ALL: u32 = 0x7;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    std::fs::OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(FILE_SHARE_ALL)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .is_err_and(|e| e.raw_os_error() == Some(ERROR_ACCESS_DENIED))
}

pub struct Remover<'a> {
    session: &'a mut Session,
    guard: &'a Guard,
    dry_run: bool,
}

impl<'a> Remover<'a> {
    pub fn new(session: &'a mut Session, guard: &'a Guard) -> Self {
        let dry_run = session.dry_run;
        Self {
            session,
            guard,
            dry_run,
        }
    }

    /// Remove one key, file or folder. Nothing is deleted unless the rules pass, the
    /// backup succeeds and the audit log is written first.
    pub fn remove(&mut self, target: &Target, allow_user_data: bool) -> Result<(), String> {
        let id = self.session.id.clone();
        let shown = target.display();

        if let Err(reason) = self.guard.check(target, allow_user_data) {
            audit(&id, "refused", &shown, Err(&reason))?;
            return Err(reason);
        }
        if let Target::Path(path) = target
            && let Some(file) = file_in_use(path)
        {
            let reason = format!("In use by a running program ({})", file.display());
            audit(&id, "skipped", &shown, Err(&reason))?;
            return Err(reason);
        }
        if needs_admin(target) {
            audit(&id, "skipped", &shown, Err(NEEDS_ADMIN))?;
            return Err(NEEDS_ADMIN.into());
        }

        let n = self.session.items.len() + 1;
        let dir = self.session.dir();
        // A dry run measures but writes no backup: it changes nothing at all.
        let (kind, backup_rel, size) = match target {
            Target::RegistryKey(raw) => {
                let key = KeyPath::parse(raw).ok_or("Invalid key path")?;
                if !key.exists() {
                    return Err(format!("{shown} no longer exists"));
                }
                let rel = format!("registry\\{n}.reg.zst");
                if !self.dry_run {
                    backup::export_key_packed(&key.display(), &dir.join(&rel))?;
                }
                (ItemKind::RegistryKey, rel, 0)
            }
            Target::Path(path) => {
                let meta = std::fs::symlink_metadata(path)
                    .map_err(|_| format!("{shown} no longer exists"))?;
                let kind = if meta.is_dir() {
                    ItemKind::Folder
                } else {
                    ItemKind::File
                };
                let rel = format!("files\\{n}.tar.zst");
                let size = if self.dry_run {
                    crate::apps::size::dir_size(path).max(meta.len())
                } else {
                    backup::pack_path(path, &dir.join(&rel))?
                };
                (kind, rel, size)
            }
        };

        let action = if self.dry_run { "dry-run" } else { "delete" };
        audit(&id, &format!("{action}:start"), &shown, Ok(()))?;

        let result = if self.dry_run { Ok(()) } else { delete(target) };
        audit(
            &id,
            action,
            &shown,
            result.as_ref().map(|_| ()).map_err(String::as_str),
        )?;

        self.session.items.push(Item {
            kind,
            target: shown,
            backup: (!self.dry_run).then_some(backup_rel),
            size_bytes: size,
            removed: !self.dry_run && result.is_ok(),
            restored: false,
            error: result.as_ref().err().cloned(),
        });
        self.session.save()?;
        result
    }
}

/// Windows' "another program has this file open" error.
const ERROR_SHARING_VIOLATION: i32 = 32;

/// The first file under `path` that a running program has open, if any. Checked before
/// anything is backed up or deleted, so a folder is not left half removed.
fn file_in_use(path: &Path) -> Option<PathBuf> {
    use std::os::windows::fs::OpenOptionsExt;
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .find(|e| {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(e.path())
                .is_err_and(|err| err.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
        })
        .map(walkdir::DirEntry::into_path)
}

fn delete(target: &Target) -> Result<(), String> {
    match target {
        Target::RegistryKey(raw) => KeyPath::parse(raw)
            .ok_or_else(|| "Invalid key path".to_string())?
            .delete_tree(),
        Target::Path(path) => {
            let res = if path.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            };
            res.map_err(|e| {
                if e.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                    format!(
                        "Windows refused to delete part of {}: access is denied",
                        path.display()
                    )
                } else {
                    format!("Could not delete {}: {e}", path.display())
                }
            })
        }
    }
}

/// Whether putting `item` back failed for lack of administrator rights: machine-wide
/// keys (reg.exe only says "Error accessing the registry"), or access denied on a path.
fn restore_needs_admin(item: &Item, error: &str) -> bool {
    if item.kind == ItemKind::RegistryKey {
        return item.target.to_ascii_uppercase().starts_with("HKLM\\");
    }
    error.contains("os error 5")
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoReport {
    pub restored: usize,
    /// Files left alone because something already exists at the original place.
    pub skipped_files: usize,
    pub errors: Vec<String>,
}

/// Put back everything the session removed, newest first. Items whose deletion failed
/// part way are restored too: unzipping never overwrites, so only the missing files
/// come back.
pub fn undo(session: &mut Session) -> Result<UndoReport, String> {
    let mut report = UndoReport::default();
    let dir = session.dir();
    let id = session.id.clone();
    for item in session.items.iter_mut().rev() {
        if item.restored || (!item.removed && item.error.is_none()) {
            continue;
        }
        let Some(rel) = &item.backup else {
            continue;
        };
        let backup = dir.join(rel);
        let result = restore_item(item.kind, &item.target, &backup, &mut report);
        audit(
            &id,
            "restore",
            &item.target,
            result.as_ref().map(|_| ()).map_err(String::as_str),
        )?;
        match result {
            Ok(()) => {
                item.restored = true;
                report.restored += 1;
            }
            // Putting back an HKLM key or a Program Files folder needs the same rights
            // removing it did.
            Err(e) if !crate::system::is_elevated() && restore_needs_admin(item, &e) => {
                report.errors.push(format!(
                    "{}: needs administrator rights. Run Wipe as administrator and undo again",
                    item.target
                ))
            }
            Err(e) => report.errors.push(e),
        }
    }
    if report.errors.is_empty() {
        session.undone_at = Some(time::now());
    }
    session.save()?;
    Ok(report)
}

fn restore_item(
    kind: ItemKind,
    target: &str,
    backup: &Path,
    report: &mut UndoReport,
) -> Result<(), String> {
    if !backup.exists() {
        return Err(format!("The backup for {target} is missing"));
    }
    match kind {
        ItemKind::RegistryKey => backup::import_key(backup),
        ItemKind::File | ItemKind::Folder => {
            let r = backup::restore_path(backup, &PathBuf::from(target), kind == ItemKind::File)?;
            report.skipped_files += r.skipped;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Long Dark case: an HKLM uninstall entry while Wipe is not elevated. The check
    /// only opens things; it never deletes.
    #[test]
    fn admin_only_targets_are_found_before_anything_is_touched() {
        let elevated = crate::system::is_elevated();
        let hklm = Target::RegistryKey(
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\WipeTestMissing"
                .into(),
        );
        let program_files = Target::Path(
            PathBuf::from(std::env::var("ProgramFiles").unwrap()).join("Common Files"),
        );
        assert_eq!(needs_admin(&hklm), !elevated);
        assert_eq!(needs_admin(&program_files), !elevated);

        let own = std::env::temp_dir().join(format!("wipe-admin-test-{}", std::process::id()));
        std::fs::create_dir_all(&own).unwrap();
        assert!(!needs_admin(&Target::Path(own.clone())));
        std::fs::remove_dir(&own).unwrap();
        assert!(
            !needs_admin(&Target::Path(own)),
            "a missing path is not 'denied'"
        );
        assert!(!needs_admin(&Target::RegistryKey(
            r"HKCU\SOFTWARE\WipeTestMissing\Child".into()
        )));
    }
}
