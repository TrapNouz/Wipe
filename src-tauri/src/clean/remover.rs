//! The one function that deletes anything: [`Remover::remove`]. It checks the safety
//! rules, backs up, writes the audit log, honors dry run, and records the item in the
//! session so History can undo it. [`undo`] is its reverse.

use std::path::{Path, PathBuf};

use serde::Serialize;
use walkdir::WalkDir;

use super::guard::{Guard, Target};
use super::log::audit;
use super::regkey::KeyPath;
use super::session::{Item, ItemKind, Session};
use super::{backup, firewall, regvalue, running, service, tasks, unlock};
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
        Target::RegistryValue { key, .. } => regvalue::delete_denied(key),
        Target::Path(path) => delete_denied(path),
        // Services, machine-wide tasks and firewall rules are the system's.
        Target::Service(_) | Target::Task(_) | Target::FirewallRule(_) => true,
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
    /// False when the user set backups to "never": nothing is backed up, so a big folder
    /// is not packed for minutes only to be thrown away. History still lists what was
    /// removed; it just cannot be undone.
    backups: bool,
}

impl<'a> Remover<'a> {
    pub fn new(session: &'a mut Session, guard: &'a Guard) -> Self {
        let dry_run = session.dry_run;
        Self {
            session,
            guard,
            dry_run,
            backups: true,
        }
    }

    /// Remove without backups (Settings > History and backups set to "Delete").
    #[must_use]
    pub fn with_backups(mut self, backups: bool) -> Self {
        self.backups = backups;
        self
    }

    /// Remove one key, file or folder. Nothing is deleted unless the rules pass, the
    /// backup succeeds and the audit log is written first.
    pub fn remove(&mut self, target: &Target, allow_user_data: bool) -> Result<(), String> {
        self.remove_with(target, allow_user_data, false)
    }

    /// Remove a portable app's own folder. On the drive of Wipe's backups it is moved
    /// into the backup instead of packed: instant and no extra space, even for a 50 GB
    /// game. Elsewhere it is packed like any other folder.
    /// A program still running from it is refused (the uninstall sheet offers to close
    /// it first, see `commands::uninstall::close_app`).
    pub fn remove_app_folder(&mut self, folder: &Path) -> Result<(), String> {
        self.remove_with(&Target::Path(folder.to_path_buf()), false, true)
    }

    fn remove_with(
        &mut self,
        target: &Target,
        allow_user_data: bool,
        move_folder: bool,
    ) -> Result<(), String> {
        let id = self.session.id.clone();
        let shown = target.display();

        if let Err(reason) = self.guard.check(target, allow_user_data) {
            audit(&id, "refused", &shown, Err(&reason))?;
            return Err(reason);
        }
        if let Target::Path(path) = target
            && let Some(what) = in_use(path)
        {
            let reason = format!("In use by a running program ({what})");
            audit(&id, "skipped", &shown, Err(&reason))?;
            return Err(reason);
        }
        if needs_admin(target) {
            audit(&id, "skipped", &shown, Err(NEEDS_ADMIN))?;
            return Err(NEEDS_ADMIN.into());
        }

        let n = self.session.items.len() + 1;
        let dir = self.session.dir();
        let backing = !self.dry_run && self.backups;
        // Where a moved folder goes; `None` when the folder is packed instead.
        let moved_to = match target {
            Target::Path(path)
                if move_folder && backing && path.is_dir() && backup::same_drive(path, &dir) =>
            {
                Some(format!("files\\{n}.folder"))
            }
            _ => None,
        };
        // A dry run measures but writes no backup: it changes nothing at all.
        let (kind, backup_rel, size, label) = match target {
            Target::RegistryKey(raw) => {
                let key = KeyPath::parse(raw).ok_or("Invalid key path")?;
                if !key.exists() {
                    return Err(format!("{shown} no longer exists"));
                }
                // A key whose permissions lock out administrators (owned by SYSTEM or
                // TrustedInstaller): take ownership first, or nothing can be done.
                if !self.dry_run && crate::system::is_elevated() && key.locked() {
                    let unlocked = unlock::unlock(&key);
                    audit(
                        &id,
                        "unlock",
                        &shown,
                        unlocked.as_ref().map(|_| ()).map_err(String::as_str),
                    )?;
                    unlocked?;
                }
                let rel = format!("registry\\{n}.reg.zst");
                if backing {
                    backup::export_key_packed(&key.display(), &dir.join(&rel))?;
                }
                (ItemKind::RegistryKey, rel, 0, None)
            }
            Target::RegistryValue { key, name } => {
                if !regvalue::exists(key, name) {
                    return Err(format!("{shown} no longer exists"));
                }
                let rel = format!("registry\\{n}.value.json");
                if backing {
                    regvalue::save(key, name, &dir.join(&rel))?;
                }
                (ItemKind::RegistryValue, rel, 0, Some(name.clone()))
            }
            Target::Path(path) => {
                let meta = std::fs::symlink_metadata(path)
                    .map_err(|_| format!("{shown} no longer exists"))?;
                let kind = if meta.is_dir() {
                    ItemKind::Folder
                } else {
                    ItemKind::File
                };
                if let Some(rel) = &moved_to {
                    // Moved in the delete step below, after the audit line.
                    let size = crate::apps::size::dir_size(path);
                    (kind, rel.clone(), size, None)
                } else {
                    let rel = format!("files\\{n}.tar.zst");
                    let size = if !backing {
                        crate::apps::size::dir_size(path).max(meta.len())
                    } else {
                        backup::pack_path(path, &dir.join(&rel))?
                    };
                    (kind, rel, size, None)
                }
            }
            Target::Service(name) => {
                let svc = service::get(name).ok_or_else(|| format!("{shown} no longer exists"))?;
                let rel = format!("services\\{n}.reg.zst");
                if backing {
                    backup::export_key_packed(&service::key(name), &dir.join(&rel))?;
                }
                (ItemKind::Service, rel, 0, Some(svc.label()))
            }
            Target::Task(path) => {
                let task = tasks::get(path).ok_or_else(|| format!("{shown} no longer exists"))?;
                let rel = format!("tasks\\{n}.xml");
                if backing {
                    let file = dir.join(&rel);
                    if let Some(parent) = file.parent() {
                        std::fs::create_dir_all(parent)
                            .map_err(|e| format!("Could not create the backup: {e}"))?;
                    }
                    std::fs::write(&file, &task.xml)
                        .map_err(|e| format!("Could not write the backup: {e}"))?;
                }
                (ItemKind::Task, rel, 0, Some(task.name().to_string()))
            }
            Target::FirewallRule(rule_id) => {
                let rule =
                    firewall::get(rule_id).ok_or_else(|| format!("{shown} no longer exists"))?;
                let rel = format!("firewall\\{n}.value.json");
                if backing {
                    regvalue::save(firewall::RULES_KEY, rule_id, &dir.join(&rel))?;
                }
                (ItemKind::FirewallRule, rel, 0, Some(rule.name()))
            }
        };

        let action = if self.dry_run { "dry-run" } else { "delete" };
        audit(&id, &format!("{action}:start"), &shown, Ok(()))?;

        let result = match (&moved_to, target) {
            _ if self.dry_run => Ok(()),
            (Some(rel), Target::Path(path)) => backup::move_aside(path, &dir.join(rel)),
            _ => delete(target),
        };
        audit(
            &id,
            action,
            &shown,
            result.as_ref().map(|_| ()).map_err(String::as_str),
        )?;

        self.session.items.push(Item {
            kind,
            target: shown,
            label,
            // A folder that could not be moved is untouched and has no backup.
            backup: (backing && !(moved_to.is_some() && result.is_err())).then_some(backup_rel),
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

/// What keeps `path` from being removed, if anything: a program running from it, or a
/// file a running program has open. Checked before anything is backed up or deleted, so
/// a folder is not left half removed.
fn in_use(path: &Path) -> Option<String> {
    if let Some(p) = running::inside(path).first() {
        return Some(p.name());
    }
    file_in_use(path).map(|f| f.display().to_string())
}

/// The first file under `path` that a running program has open, if any.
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
        Target::RegistryValue { key, name } => regvalue::delete(key, name),
        Target::Service(name) => service::delete(name),
        Target::Task(path) => tasks::delete(path),
        Target::FirewallRule(id) => firewall::delete(id),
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
    match item.kind {
        ItemKind::RegistryKey | ItemKind::RegistryValue => {
            item.target.to_ascii_uppercase().starts_with("HKLM\\")
        }
        ItemKind::Service | ItemKind::FirewallRule => true,
        ItemKind::Task => error.to_lowercase().contains("access is denied"),
        ItemKind::File | ItemKind::Folder => error.contains("os error 5"),
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoReport {
    pub restored: usize,
    /// Files left alone because something already exists at the original place.
    pub skipped_files: usize,
    /// Removed items that had no backup (backups off, or deleted later): they stay removed.
    pub not_backed_up: usize,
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
            if item.removed {
                report.not_backed_up += 1;
            }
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
        // A service's key comes back as it was; Windows starts using it after a restart.
        ItemKind::RegistryKey | ItemKind::Service => backup::import_key(backup),
        ItemKind::RegistryValue | ItemKind::FirewallRule => regvalue::restore(backup),
        ItemKind::Task => {
            if tasks::exists(target) {
                return Ok(());
            }
            let xml = std::fs::read_to_string(backup)
                .map_err(|e| format!("Could not read the backup of {target}: {e}"))?;
            tasks::register(target, &xml)
        }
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
