//! Start Menu and Desktop shortcuts that point at the removed app.

use std::path::{Path, PathBuf};

use walkdir::WalkDir;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

/// The user's and all users' `Start Menu\Programs` folders.
pub fn start_menu_folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in ["APPDATA", "ProgramData"] {
        if let Some(base) = std::env::var_os(var) {
            out.push(PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
    }
    out
}

fn desktop_folders() -> Vec<PathBuf> {
    ["USERPROFILE", "PUBLIC"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|base| PathBuf::from(base).join("Desktop"))
        .collect()
}

/// A shortcut file and the path it points at (`None` for shortcuts Windows Installer
/// resolves itself, which name no file).
pub struct Shortcut {
    pub file: PathBuf,
    pub target: Option<PathBuf>,
}

/// Every shortcut in the Start Menu (any depth) and on the Desktops (top level only).
pub fn all() -> Vec<Shortcut> {
    let files: Vec<PathBuf> = start_menu_folders()
        .iter()
        .flat_map(|dir| lnk_files(dir, 8))
        .chain(desktop_folders().iter().flat_map(|dir| lnk_files(dir, 1)))
        .collect();
    // ShellLink is a COM object: resolve on a thread of our own that has COM started.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                // SAFETY: COM is started and stopped on this thread only.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let out = files
                    .into_iter()
                    .map(|file| Shortcut {
                        target: resolve(&file),
                        file,
                    })
                    .collect();
                if com.is_ok() {
                    // SAFETY: balances the successful CoInitializeEx above.
                    unsafe { CoUninitialize() };
                }
                out
            })
            .join()
            .unwrap_or_default()
    })
}

fn lnk_files(dir: &Path, depth: usize) -> Vec<PathBuf> {
    WalkDir::new(dir)
        .max_depth(depth)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(walkdir::DirEntry::into_path)
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .collect()
}

/// The path a `.lnk` file points at, without trying to repair broken links.
fn resolve(file: &Path) -> Option<PathBuf> {
    // SAFETY: plain COM calls on a thread where COM is initialized; the buffer outlives
    // the call that fills it.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist
            .Load(&HSTRING::from(file.as_os_str()), STGM_READ)
            .ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let raw = String::from_utf16_lossy(&buf[..len]);
        crate::paths::clean_path(&raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_menu_folders_exist() {
        assert!(start_menu_folders().iter().any(|p| p.is_dir()));
    }

    #[test]
    #[ignore = "reads every shortcut on this PC; run with --ignored"]
    fn resolves_real_shortcuts() {
        let all = all();
        assert!(!all.is_empty());
        assert!(all.iter().any(|s| s.target.is_some()));
    }
}
