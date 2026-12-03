//! Start an uninstaller and wait until it and every process it started have exited.
//!
//! Many uninstallers copy themselves to %TEMP%, start the copy and exit at once (NSIS,
//! Inno Setup). Waiting on the first process would report "done" too early, so the
//! process is started inside a job object and Wipe waits until the job is empty.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JobObjectBasicAccountingInformation, QueryInformationJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, ResumeThread,
    STARTUPINFOW, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, PWSTR, w};

use super::command;
use crate::paths;

const POLL: Duration = Duration::from_millis(250);

/// Closes a handle when dropped.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: the handle is owned by this wrapper and closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Finished {
    /// Every process exited. The first process's exit code, if known.
    Exited(Option<u32>),
    /// The user chose "Stop waiting"; the uninstaller may still be open.
    StoppedWaiting,
}

/// Run `command_line` and wait. `stop` ends the wait early without killing anything.
pub fn run_and_wait(command_line: &str, stop: &AtomicBool) -> Result<Finished, String> {
    // SAFETY: plain Win32 calls; every handle is wrapped in `Owned`.
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok().map(Owned);

        let mut cmd = paths::to_wide(command_line);
        let cwd = paths::command_exe(command_line).and_then(|exe| exe.parent().map(paths::to_wide));
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        let created = CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_SUSPENDED,
            None,
            cwd.as_ref().map_or(PCWSTR::null(), |c| PCWSTR(c.as_ptr())),
            &startup,
            &mut info,
        );
        if let Err(e) = created {
            if e.code() == ERROR_ELEVATION_REQUIRED.to_hresult() {
                return run_elevated(command_line, stop);
            }
            return Err(format!("Could not start the uninstaller: {}", e.message()));
        }
        let process = Owned(info.hProcess);
        let thread = Owned(info.hThread);
        let in_job = job
            .as_ref()
            .is_some_and(|j| AssignProcessToJobObject(j.0, process.0).is_ok());
        ResumeThread(thread.0);
        drop(thread);

        let Some(code) = wait_process(&process, stop) else {
            return Ok(Finished::StoppedWaiting);
        };
        if in_job && let Some(job) = &job {
            while active_processes(job) > 0 {
                if stop.load(Ordering::SeqCst) {
                    return Ok(Finished::StoppedWaiting);
                }
                std::thread::sleep(POLL);
            }
        }
        Ok(Finished::Exited(code))
    }
}

/// The uninstaller asks for administrator rights and Wipe is not elevated (debug
/// builds). Start it through the UAC prompt and wait on that one process.
fn run_elevated(command_line: &str, stop: &AtomicBool) -> Result<Finished, String> {
    let (file, args) = command::split(command_line);
    let file_w = paths::to_wide(&file);
    let args_w = paths::to_wide(&args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: PCWSTR(args_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call; hProcess is owned below.
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            return Err("The administrator prompt was declined".into());
        }
        return Err(format!("Could not start the uninstaller: {}", e.message()));
    }
    let process = Owned(info.hProcess);
    if process.0.is_invalid() || process.0.0.is_null() {
        return Ok(Finished::Exited(None));
    }
    Ok(match wait_process(&process, stop) {
        Some(code) => Finished::Exited(code),
        None => Finished::StoppedWaiting,
    })
}

/// Wait for one process. `None` if `stop` was set first.
fn wait_process(process: &Owned, stop: &AtomicBool) -> Option<Option<u32>> {
    loop {
        // SAFETY: valid process handle.
        if unsafe { WaitForSingleObject(process.0, POLL.as_millis() as u32) } == WAIT_OBJECT_0 {
            let mut code = 0u32;
            // SAFETY: as above.
            let ok = unsafe { GetExitCodeProcess(process.0, &mut code) }.is_ok();
            return Some(ok.then_some(code));
        }
        if stop.load(Ordering::SeqCst) {
            return None;
        }
    }
}

fn active_processes(job: &Owned) -> u32 {
    let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    // SAFETY: `info` is the struct this information class fills.
    let ok = unsafe {
        QueryInformationJobObject(
            Some(job.0),
            JobObjectBasicAccountingInformation,
            (&raw mut info).cast(),
            size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
            None,
        )
    }
    .is_ok();
    if ok { info.ActiveProcesses } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd() -> String {
        format!(r"{}\System32\cmd.exe", std::env::var("SystemRoot").unwrap())
    }

    #[test]
    fn waits_for_child_processes_and_reports_exit_code() {
        let marker = std::env::temp_dir().join(format!("wipe-job-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        // The parent exits at once with code 3; its detached child writes the marker
        // a moment later. Wipe must wait for the child too.
        let line = format!(
            r#""{c}" /c start "" /b "{c}" /c "ping -n 2 127.0.0.1 >nul & echo done>"{m}"" & exit 3"#,
            c = cmd(),
            m = marker.display()
        );
        let stop = AtomicBool::new(false);
        assert_eq!(
            run_and_wait(&line, &stop).unwrap(),
            Finished::Exited(Some(3))
        );
        assert!(marker.exists(), "returned before the child finished");
        let _ = std::fs::remove_file(&marker);
    }

    #[test]
    fn stop_waiting_returns_early() {
        let line = format!(r#""{}" /c ping -n 30 127.0.0.1 >nul"#, cmd());
        let stop = AtomicBool::new(true);
        assert_eq!(
            run_and_wait(&line, &stop).unwrap(),
            Finished::StoppedWaiting
        );
    }
}
