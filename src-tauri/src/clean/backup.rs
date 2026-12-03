//! Backups taken right before Wipe removes something, and how Undo puts them back.
//!
//! Since 0.2.0 a file or folder becomes one solid `.tar.zst` (every file in one zstd
//! stream, so similar files compress against each other) and a key becomes a
//! `.reg.zst`. Backups made by 0.1.0 (`.zip` and plain `.reg`) still restore.

use std::fs::File;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

use walkdir::WalkDir;
use zip::ZipArchive;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MIB: u64 = 1024 * 1024;

/// zstd level. 19 squeezes hardest; on big folders it would take minutes, so they get 12
/// (still smaller than the old zip).
fn level_for(bytes: u64) -> i32 {
    if bytes <= 512 * MIB { 19 } else { 12 }
}

/// Window for long-distance matching: repeated files up to 128 MB apart are stored once.
const WINDOW_LOG: u32 = 27;

/// A zstd writer using every core, with long-distance matching and a checksum.
fn encoder(file: File, bytes: u64) -> io::Result<zstd::Encoder<'static, File>> {
    let mut enc = zstd::Encoder::new(file, level_for(bytes))?;
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    enc.multithread(workers)?;
    enc.long_distance_matching(true)?;
    enc.window_log(WINDOW_LOG)?;
    enc.include_checksum(true)?;
    Ok(enc)
}

fn decoder(file: File) -> io::Result<zstd::Decoder<'static, io::BufReader<File>>> {
    let mut dec = zstd::Decoder::new(file)?;
    // Accept any window zstd allows, so a backup always opens.
    dec.window_log_max(31)?;
    Ok(dec)
}

/// Whether a backup file is in the 0.2.0 format.
pub fn is_packed(backup: &Path) -> bool {
    backup
        .to_string_lossy()
        .to_ascii_lowercase()
        .ends_with(".zst")
}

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

/// Export a key to `<file>` compressed with zstd (`registry\1.reg.zst`). `reg.exe` writes
/// UTF-16 text, which shrinks to a small fraction.
pub fn export_key_packed(key: &str, file: &Path) -> Result<(), String> {
    let plain = file.with_extension("");
    export_key(key, &plain)?;
    let result = (|| -> io::Result<()> {
        let mut out = File::create(file)?;
        zstd::stream::copy_encode(File::open(&plain)?, &mut out, 19)?;
        out.sync_all()
    })();
    let _ = std::fs::remove_file(&plain);
    result.map_err(|e| format!("Could not compress the registry backup: {e}"))
}

/// Import a `.reg` file made by [`export_key`], or a `.reg.zst` made by
/// [`export_key_packed`] (unpacked next to it for reg.exe, then removed).
pub fn import_key(file: &Path) -> Result<(), String> {
    if !is_packed(file) {
        return run_reg(&["import".as_ref(), file.as_os_str()]);
    }
    let plain = file.with_extension("");
    (|| -> io::Result<()> {
        let mut out = File::create(&plain)?;
        zstd::stream::copy_decode(File::open(file)?, &mut out)
    })()
    .map_err(|e| format!("Could not read the registry backup: {e}"))?;
    let result = run_reg(&["import".as_ref(), plain.as_os_str()]);
    let _ = std::fs::remove_file(&plain);
    result
}

/// Total size of the files in `target` (a file or a folder). Links are not followed.
fn files_size(target: &Path) -> u64 {
    WalkDir::new(target)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Pack a file or folder into one `.tar.zst`. Entries are relative to `target` (a file
/// is stored by name). Links inside a folder are skipped, as before. Returns the total
/// size of the files.
pub fn pack_path(target: &Path, out_file: &Path) -> Result<u64, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Backup of {} failed: {e}", target.display());
    if let Some(parent) = out_file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| fail(&e))?;
    }
    let meta = std::fs::symlink_metadata(target).map_err(|e| fail(&e))?;
    let total = if meta.is_file() {
        meta.len()
    } else {
        files_size(target)
    };
    let file = File::create(out_file).map_err(|e| fail(&e))?;
    let mut tar = tar::Builder::new(encoder(file, total).map_err(|e| fail(&e))?);
    tar.follow_symlinks(false);

    if meta.is_file() {
        let name = target.file_name().ok_or_else(|| fail(&"no file name"))?;
        tar.append_path_with_name(target, name)
            .map_err(|e| fail(&e))?;
    } else {
        for entry in WalkDir::new(target).follow_links(false).min_depth(1) {
            let entry = entry.map_err(|e| fail(&e))?;
            let rel = entry.path().strip_prefix(target).map_err(|e| fail(&e))?;
            let kind = entry.file_type();
            if kind.is_dir() {
                tar.append_dir(rel, entry.path()).map_err(|e| fail(&e))?;
            } else if kind.is_file() {
                tar.append_path_with_name(entry.path(), rel)
                    .map_err(|e| fail(&e))?;
            }
        }
    }
    let file = tar
        .into_inner()
        .and_then(zstd::Encoder::finish)
        .map_err(|e| fail(&e))?;
    file.sync_all().map_err(|e| fail(&e))?;
    Ok(total)
}

/// Restore a `.tar.zst` made by [`pack_path`] to `target`. `is_file` says whether the
/// original was a single file. Existing files are never overwritten; files get their
/// original modified time back.
pub fn unpack_to(archive: &Path, target: &Path, is_file: bool) -> Result<Unzipped, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Restore of {} failed: {e}", target.display());
    let dec = decoder(File::open(archive).map_err(|e| fail(&e))?).map_err(|e| fail(&e))?;
    let mut tar = tar::Archive::new(dec);
    let mut result = Unzipped::default();
    for entry in tar.entries().map_err(|e| fail(&e))? {
        let mut entry = entry.map_err(|e| fail(&e))?;
        let rel = entry.path().map_err(|e| fail(&e))?.into_owned();
        // Only plain names: nothing absolute and no `..`, so nothing escapes `target`.
        if rel.as_os_str().is_empty()
            || !rel.components().all(|c| matches!(c, Component::Normal(_)))
        {
            continue;
        }
        let dest = if is_file {
            target.to_path_buf()
        } else {
            target.join(&rel)
        };
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            std::fs::create_dir_all(&dest).map_err(|e| fail(&e))?;
            continue;
        }
        if !kind.is_file() {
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
        if let Ok(secs) = entry.header().mtime() {
            let _ = out.set_modified(UNIX_EPOCH + Duration::from_secs(secs));
        }
        result.restored += 1;
    }
    if !is_file {
        std::fs::create_dir_all(target).map_err(|e| fail(&e))?;
    }
    Ok(result)
}

/// True when `a` and `b` are on the same volume, so a folder can be moved between them
/// without copying. Both paths must exist: they are resolved first, so a junction to
/// another disk (an AppData moved to D:, say) counts as that disk. A volume mounted in a
/// folder resolves to its `\\?\Volume{...}` name and so never matches a drive letter.
pub fn same_drive(a: &Path, b: &Path) -> bool {
    let drive = |p: &Path| {
        let real = std::fs::canonicalize(p).ok()?;
        match real.components().next() {
            Some(Component::Prefix(prefix)) => Some(prefix.as_os_str().to_ascii_lowercase()),
            _ => None,
        }
    };
    drive(a).is_some_and(|d| Some(d) == drive(b))
}

/// Back up a folder by moving it to `dest` (on the same drive): instant, and it takes
/// no extra space, where packing a 50 GB game would take many minutes. The move is one
/// rename, so the folder is either all moved or not touched.
pub fn move_aside(folder: &Path, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Could not create the backup: {e}"))?;
    }
    std::fs::rename(folder, dest).map_err(|e| match e.raw_os_error() {
        Some(5) => format!(
            "Windows refused to move {}: access is denied. Close the app and try again",
            folder.display()
        ),
        _ => format!("Could not move {}: {e}", folder.display()),
    })
}

/// Put a folder moved by [`move_aside`] back. When something is at `target` again (the
/// app was reinstalled), only the files missing there are moved back.
fn restore_moved(backup: &Path, target: &Path) -> Result<Unzipped, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Restore of {} failed: {e}", target.display());
    let files = WalkDir::new(backup)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .count();
    if !target.exists() {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| fail(&e))?;
        }
        std::fs::rename(backup, target).map_err(|e| fail(&e))?;
        return Ok(Unzipped {
            restored: files,
            skipped: 0,
        });
    }
    let mut result = Unzipped::default();
    for entry in WalkDir::new(backup).into_iter().filter_map(Result::ok) {
        let Ok(rel) = entry.path().strip_prefix(backup) else {
            continue;
        };
        let dest = target.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&dest).map_err(|e| fail(&e))?;
        } else if dest.exists() {
            result.skipped += 1;
        } else {
            std::fs::rename(entry.path(), &dest).map_err(|e| fail(&e))?;
            result.restored += 1;
        }
    }
    Ok(result)
}

/// Restore a file or folder backup in any format.
pub fn restore_path(backup: &Path, target: &Path, is_file: bool) -> Result<Unzipped, String> {
    if backup.is_dir() {
        restore_moved(backup, target)
    } else if is_packed(backup) {
        unpack_to(backup, target, is_file)
    } else {
        unzip_to(backup, target, is_file)
    }
}

/// Zip a file or folder the way 0.1.0 did. Kept to test restoring old backups.
#[cfg(test)]
pub fn zip_path(target: &Path, zip_file: &Path) -> Result<u64, String> {
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};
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

    #[test]
    fn folders_round_trip_through_tar_zst_without_overwriting() {
        let dir = temp("pack");
        let src = dir.join("App");
        std::fs::create_dir_all(src.join("sub\\empty")).unwrap();
        std::fs::write(src.join("a.txt"), "hello").unwrap();
        std::fs::write(src.join("sub\\b.bin"), [1u8, 2, 3]).unwrap();
        // A long path needs tar's long-name extension.
        let deep = src.join("x".repeat(60)).join("y".repeat(60));
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("z.txt"), "deep").unwrap();
        let old = UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        File::options()
            .write(true)
            .open(src.join("a.txt"))
            .unwrap()
            .set_modified(old)
            .unwrap();

        let packed = dir.join("files\\1.tar.zst");
        assert_eq!(pack_path(&src, &packed).unwrap(), 12);
        assert!(is_packed(&packed));

        std::fs::remove_dir_all(&src).unwrap();
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("sub\\b.bin"), "new").unwrap();
        let r = restore_path(&packed, &src, false).unwrap();
        assert_eq!(
            r,
            Unzipped {
                restored: 2,
                skipped: 1
            }
        );
        assert_eq!(std::fs::read_to_string(src.join("a.txt")).unwrap(), "hello");
        assert_eq!(
            std::fs::metadata(src.join("a.txt"))
                .unwrap()
                .modified()
                .unwrap(),
            old
        );
        assert_eq!(
            std::fs::read_to_string(src.join("sub\\b.bin")).unwrap(),
            "new"
        );
        assert_eq!(std::fs::read_to_string(deep.join("z.txt")).unwrap(), "deep");
        assert!(src.join("sub\\empty").is_dir());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn single_files_round_trip_through_tar_zst() {
        let dir = temp("packfile");
        let file = dir.join("settings.ini");
        std::fs::write(&file, "x=1").unwrap();
        let packed = dir.join("2.tar.zst");
        pack_path(&file, &packed).unwrap();
        std::fs::remove_file(&file).unwrap();
        restore_path(&packed, &file, true).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "x=1");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_zip_backups_still_restore() {
        let dir = temp("oldzip");
        let src = dir.join("App");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.txt"), "old").unwrap();
        let zip = dir.join("files\\1.zip");
        zip_path(&src, &zip).unwrap();
        std::fs::remove_dir_all(&src).unwrap();
        assert!(!is_packed(&zip));
        restore_path(&zip, &src, false).unwrap();
        assert_eq!(std::fs::read_to_string(src.join("a.txt")).unwrap(), "old");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn registry_keys_round_trip_compressed() {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let path = format!(r"SOFTWARE\Wipe-Test-Packed-{}", std::process::id());
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(format!(r"{path}\Child")).unwrap();
        key.set_value("Name", &"value with ünïcode").unwrap();
        drop(key);

        let dir = temp("regpack");
        let packed = dir.join("registry\\1.reg.zst");
        export_key_packed(&format!(r"HKCU\{path}"), &packed).unwrap();
        assert!(packed.exists());
        assert!(
            !dir.join("registry\\1.reg").exists(),
            "the plain export is removed"
        );

        hkcu.delete_subkey_all(&path).unwrap();
        import_key(&packed).unwrap();
        let back: String = hkcu
            .open_subkey(format!(r"{path}\Child"))
            .unwrap()
            .get_value("Name")
            .unwrap();
        assert_eq!(back, "value with ünïcode");
        assert!(
            !dir.join("registry\\1.reg").exists(),
            "the unpacked copy is removed"
        );
        hkcu.delete_subkey_all(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Compares the old zip with the new format on a real folder:
    /// `$env:WIPE_BENCH_DIR="C:\Program Files\Some App"; cargo test --release bench -- --ignored --nocapture`
    #[test]
    #[ignore = "needs WIPE_BENCH_DIR"]
    fn bench_backup_size() {
        let Some(src) = std::env::var_os("WIPE_BENCH_DIR").map(PathBuf::from) else {
            return;
        };
        let dir = temp("bench");
        let t = std::time::Instant::now();
        let total = zip_path(&src, &dir.join("old.zip")).unwrap();
        let zip_time = t.elapsed();
        let t = std::time::Instant::now();
        pack_path(&src, &dir.join("new.tar.zst")).unwrap();
        let pack_time = t.elapsed();
        let size = |n: &str| std::fs::metadata(dir.join(n)).unwrap().len();
        let (zip, packed) = (size("old.zip"), size("new.tar.zst"));
        println!(
            "files {:.1} MB | zip {:.1} MB in {zip_time:.1?} | tar.zst {:.1} MB in {pack_time:.1?} ({:.0}% of zip)",
            total as f64 / MIB as f64,
            zip as f64 / MIB as f64,
            packed as f64 / MIB as f64,
            packed as f64 * 100.0 / zip as f64
        );
        let t = std::time::Instant::now();
        let out = dir.join("restored");
        let r = unpack_to(&dir.join("new.tar.zst"), &out, false).unwrap();
        println!("restored {} files in {:.1?}", r.restored, t.elapsed());
        assert_eq!(files_size(&out), total);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
