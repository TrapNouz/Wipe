//! Backups taken right before Wipe removes something: `reg.exe export` for keys and a
//! zip per file or folder. Undo puts them back.

use std::fs::File;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `reg.exe` from System32, never from PATH.
fn reg_exe() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join(r"System32\reg.exe")
}

fn run_reg(args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let output = Command::new(reg_exe())
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not run reg.exe: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if msg.is_empty() {
            format!("reg.exe failed ({})", output.status)
        } else {
            msg
        })
    }
}

/// Export a key (and its subkeys) to a `.reg` file.
pub fn export_key(key: &str, file: &Path) -> Result<(), String> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    run_reg(&[
        "export".as_ref(),
        key.as_ref(),
        file.as_os_str(),
        "/y".as_ref(),
    ])?;
    if file.metadata().map(|m| m.len()).unwrap_or(0) == 0 {
        return Err("The registry backup is empty".into());
    }
    Ok(())
}

/// Import a `.reg` file made by [`export_key`].
pub fn import_key(file: &Path) -> Result<(), String> {
    run_reg(&["import".as_ref(), file.as_os_str()])
}

/// Zip a file or folder. Entries are relative to `target` (a file is stored by name).
/// Returns the total size of the files.
pub fn zip_path(target: &Path, zip_file: &Path) -> Result<u64, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Backup of {} failed: {e}", target.display());
    if let Some(parent) = zip_file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| fail(&e))?;
    }
    let mut zip = ZipWriter::new(File::create(zip_file).map_err(|e| fail(&e))?);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true);
    let mut total = 0;

    let meta = std::fs::symlink_metadata(target).map_err(|e| fail(&e))?;
    if meta.is_file() {
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or_else(|| fail(&"no file name"))?;
        zip.start_file(name, options).map_err(|e| fail(&e))?;
        total += io::copy(&mut File::open(target).map_err(|e| fail(&e))?, &mut zip)
            .map_err(|e| fail(&e))?;
    } else {
        for entry in WalkDir::new(target).follow_links(false).min_depth(1) {
            let entry = entry.map_err(|e| fail(&e))?;
            let rel = entry
                .path()
                .strip_prefix(target)
                .map_err(|e| fail(&e))?
                .to_string_lossy()
                .replace('\\', "/");
            let kind = entry.file_type();
            if kind.is_dir() {
                zip.add_directory(rel, options).map_err(|e| fail(&e))?;
            } else if kind.is_file() {
                zip.start_file(rel, options).map_err(|e| fail(&e))?;
                total += io::copy(
                    &mut File::open(entry.path()).map_err(|e| fail(&e))?,
                    &mut zip,
                )
                .map_err(|e| fail(&e))?;
            }
            // Links inside the folder are skipped; they are not followed or removed.
        }
    }
    zip.finish().map_err(|e| fail(&e))?;
    Ok(total)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Unzipped {
    pub restored: usize,
    /// Files that already exist again at the original place; left untouched.
    pub skipped: usize,
}

/// Restore a zip made by [`zip_path`] to `target`. `is_file` says whether the original
/// was a single file. Existing files are never overwritten.
pub fn unzip_to(zip_file: &Path, target: &Path, is_file: bool) -> Result<Unzipped, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Restore of {} failed: {e}", target.display());
    let mut archive =
        ZipArchive::new(File::open(zip_file).map_err(|e| fail(&e))?).map_err(|e| fail(&e))?;
    let mut result = Unzipped::default();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| fail(&e))?;
        // enclosed_name rejects absolute paths and `..`, so nothing escapes `target`.
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let dest = if is_file {
            target.to_path_buf()
        } else {
            target.join(rel)
        };
        if entry.is_dir() {
            std::fs::create_dir_all(&dest).map_err(|e| fail(&e))?;
            continue;
        }
        if dest.exists() {
            result.skipped += 1;
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| fail(&e))?;
        }
        let mut out = File::create(&dest).map_err(|e| fail(&e))?;
        io::copy(&mut entry, &mut out).map_err(|e| fail(&e))?;
        result.restored += 1;
    }
    if !is_file {
        std::fs::create_dir_all(target).map_err(|e| fail(&e))?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wipe-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn folders_round_trip_through_zip_without_overwriting() {
        let dir = temp("zip");
        let src = dir.join("App");
        std::fs::create_dir_all(src.join("sub\\empty")).unwrap();
        std::fs::write(src.join("a.txt"), "hello").unwrap();
        std::fs::write(src.join("sub\\b.bin"), [1u8, 2, 3]).unwrap();
        let zip = dir.join("backup.zip");
        assert_eq!(zip_path(&src, &zip).unwrap(), 8);

        std::fs::remove_dir_all(&src).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.txt"), "new").unwrap();
        let r = unzip_to(&zip, &src, false).unwrap();
        assert_eq!(
            r,
            Unzipped {
                restored: 1,
                skipped: 1
            }
        );
        assert_eq!(std::fs::read_to_string(src.join("a.txt")).unwrap(), "new");
        assert_eq!(std::fs::read(src.join("sub\\b.bin")).unwrap(), [1, 2, 3]);
        assert!(src.join("sub\\empty").is_dir());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn single_files_round_trip() {
        let dir = temp("file");
        let file = dir.join("settings.ini");
        std::fs::write(&file, "x=1").unwrap();
        let zip = dir.join("f.zip");
        zip_path(&file, &zip).unwrap();
        std::fs::remove_file(&file).unwrap();
        unzip_to(&zip, &file, true).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "x=1");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
