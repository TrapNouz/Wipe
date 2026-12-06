//! Programs running from a folder.
//!
//! A running program's `.exe` and DLLs can't be moved or deleted, yet opening them
//! exclusively still works (Windows maps them into memory, it doesn't keep them open),
//! so the open-file check alone misses them: a portable app's background process
//! (`wsmd.exe` in `Programs\WSM\bin`) made the whole delete fail with "access is denied".

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
    TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};
use windows::core::{BOOL, PWSTR};

use crate::paths;

/// How long programs with a window get to close (and maybe ask to save) before Wipe
/// gives up on them.
const CLOSE_WAIT: Duration = Duration::from_secs(8);
/// How long an ended process gets to exit.
const END_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct Running {
    pub pid: u32,
    pub exe: PathBuf,
}

impl Running {
    /// The program's file name, as Task Manager shows it.
    pub fn name(&self) -> String {
        self.exe
            .file_name()
            .map_or_else(|| self.exe.display().to_string(), |n| n.to_string_lossy().into_owned())
    }
}

/// Closes a handle when dropped.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this wrapper and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Every process whose program file is in `folder` (Wipe itself excluded). Processes
/// Windows won't describe (protected ones) are not listed.
pub fn inside(folder: &Path) -> Vec<Running> {
    let me = std::process::id();
    let mut out = Vec::new();
    // SAFETY: plain Win32 calls; the snapshot handle is owned below.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let snapshot = Owned(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot.0, &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            if pid != 0
                && pid != me
                && let Some(exe) = image_path(pid)
                && paths::is_within(&exe, folder)
            {
                out.push(Running { pid, exe });
            }
            more = Process32NextW(snapshot.0, &mut entry).is_ok();
        }
    }
    out
}

fn image_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is owned; the buffer outlives the call.
    unsafe {
        let process = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// Close every program running from `folder` so it can be removed. Programs with a
/// window are asked to close, as clicking X would, so they can save; one that stays open
/// is left alone (it may be asking to save something). Programs without a window
/// (background processes, services run as the user) are ended. Returns what was closed;
/// fails, naming them, if any are still running.
pub fn close_all(folder: &Path) -> Result<Vec<Running>, String> {
    let running = inside(folder);
    if running.is_empty() {
        return Ok(running);
    }
    // SAFETY: handles are owned; a failed open leaves `None`.
    let handles: Vec<Option<Owned>> = running
        .iter()
        .map(|p| unsafe {
            OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, p.pid)
                .ok()
                .map(Owned)
        })
        .collect();
    let exited = |h: &Option<Owned>| {
        // SAFETY: valid process handle.
        h.as_ref()
            .is_some_and(|h| unsafe { WaitForSingleObject(h.0, 0) } == WAIT_OBJECT_0)
    };

    let windowed: Vec<bool> = running.iter().map(|p| close_windows(p.pid)).collect();
    let deadline = Instant::now() + CLOSE_WAIT;
    while Instant::now() < deadline
        && windowed
            .iter()
            .zip(&handles)
            .any(|(&w, h)| w && h.is_some() && !exited(h))
    {
        std::thread::sleep(Duration::from_millis(200));
    }

    for ((_, &has_window), handle) in running.iter().zip(&windowed).zip(&handles) {
        if has_window || exited(handle) {
            continue;
        }
        if let Some(h) = handle {
            // SAFETY: valid handle opened with PROCESS_TERMINATE | PROCESS_SYNCHRONIZE.
            unsafe {
                if TerminateProcess(h.0, 1).is_ok() {
                    WaitForSingleObject(h.0, END_WAIT.as_millis() as u32);
                }
            }
        }
    }

    let left = inside(folder);
    if left.is_empty() {
        return Ok(running);
    }
    let mut names: Vec<String> = left.iter().map(Running::name).collect();
    names.sort();
    names.dedup();
    Err(format!(
        "{} is still running and Wipe could not close it",
        names.join(", ")
    ))
}

/// Ask the visible windows of `pid` to close. True if it has any.
fn close_windows(pid: u32) -> bool {
    struct Search {
        pid: u32,
        found: bool,
    }
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` is the `Search` passed to EnumWindows below, alive for the call.
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut owner = 0u32;
        // SAFETY: plain Win32 calls on a window handle EnumWindows gave.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner == search.pid && IsWindowVisible(hwnd).as_bool() {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                search.found = true;
            }
        }
        BOOL(1)
    }
    let mut search = Search { pid, found: false };
    // SAFETY: `search` outlives the synchronous enumeration.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut search as isize)) };
    search.found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy of a console program (no window) running from a throwaway folder is found,
    /// ended, and the folder can then be deleted.
    #[test]
    fn finds_and_ends_a_background_program_in_a_folder() {
        let dir = std::env::temp_dir().join(format!("wipe-running-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let exe = dir.join(r"bin\waiter.exe");
        std::fs::copy(Path::new(&root).join(r"System32\PING.EXE"), &exe).unwrap();
        let mut child = std::process::Command::new(&exe)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();

        let found = inside(&dir);
        assert!(found.iter().any(|p| p.pid == child.id()), "{found:?}");
        assert_eq!(found[0].name(), "waiter.exe");
        assert!(std::fs::remove_dir_all(&dir).is_err(), "a running program locks its folder");

        let closed = close_all(&dir).unwrap();
        assert_eq!(closed.len(), 1);
        assert!(child.try_wait().unwrap().is_some(), "the program was ended");
        assert!(inside(&dir).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(close_all(&dir).unwrap().is_empty(), "nothing to close in a missing folder");
    }
}
