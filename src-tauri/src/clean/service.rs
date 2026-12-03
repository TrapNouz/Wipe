//! Windows services an app installed (an updater, a helper that runs in the background).
//! Read from the registry; removed through the Service Control Manager, which stops the
//! service first. The backup is the service's registry key, so undo brings it back
//! after a restart.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::System::Services::{
    CloseServiceHandle, ControlService, DeleteService, OpenSCManagerW, OpenServiceW,
    QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP, SERVICE_STATUS,
    SERVICE_STOPPED,
};
use windows::core::PCWSTR;
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

use crate::paths;

const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

/// `DELETE`, `SERVICE_STOP`, `SERVICE_QUERY_STATUS`.
const SERVICE_ACCESS: u32 = 0x0001_0000 | 0x0020 | 0x0004;

#[derive(Debug, Clone)]
pub struct Service {
    pub name: String,
    pub display_name: Option<String>,
    pub image_path: Option<String>,
    /// SERVICE_KERNEL_DRIVER = 1, SERVICE_WIN32_OWN_PROCESS = 0x10...
    pub kind: u32,
}

impl Service {
    /// Drivers are never removed: a missing driver can stop Windows from starting.
    pub fn is_driver(&self) -> bool {
        self.kind & 0x0B != 0 || self.kind & 0x30 == 0
    }

    /// The program the service runs.
    pub fn exe(&self) -> Option<PathBuf> {
        let raw = paths::expand_env(self.image_path.as_deref()?.trim());
        let raw = raw.strip_prefix(r"\??\").unwrap_or(&raw);
        let exe = paths::command_exe(raw)?;
        if exe.is_absolute() {
            return Some(exe);
        }
        // Drivers and some services write `system32\...`, relative to Windows.
        let windows = std::env::var_os("SystemRoot").map(PathBuf::from)?;
        Some(windows.join(exe))
    }

    /// A name to show: the display name unless it is a resource reference.
    pub fn label(&self) -> String {
        self.display_name
            .clone()
            .filter(|d| !d.starts_with('@') && !d.trim().is_empty())
            .unwrap_or_else(|| self.name.clone())
    }
}

/// The service's registry key, as `HKLM\SYSTEM\...`.
pub fn key(name: &str) -> String {
    format!(r"HKLM\{SERVICES}\{name}")
}

fn services_key() -> Option<RegKey> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(SERVICES, KEY_READ | KEY_WOW64_64KEY)
        .ok()
}

fn read(parent: &RegKey, name: &str) -> Option<Service> {
    let k = parent
        .open_subkey_with_flags(name, KEY_READ | KEY_WOW64_64KEY)
        .ok()?;
    Some(Service {
        name: name.to_string(),
        display_name: k.get_value("DisplayName").ok(),
        image_path: k.get_value("ImagePath").ok(),
        kind: k.get_value::<u32, _>("Type").ok()?,
    })
}

/// Every service and driver Windows knows.
pub fn all() -> Vec<Service> {
    let Some(parent) = services_key() else {
        return Vec::new();
    };
    parent
        .enum_keys()
        .flatten()
        .filter_map(|name| read(&parent, &name))
        .collect()
}

pub fn get(name: &str) -> Option<Service> {
    if name.is_empty() || name.contains(['\\', '/']) {
        return None;
    }
    read(&services_key()?, name)
}

pub fn exists(name: &str) -> bool {
    get(name).is_some()
}

/// Closes a service handle when dropped.
struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenSCManagerW/OpenServiceW and is closed once.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

/// Stop the service (waiting up to 20 seconds) and delete it. Windows removes it once
/// nothing holds it open any more.
pub fn delete(name: &str) -> Result<(), String> {
    let wide = paths::to_wide(name);
    // SAFETY: plain Service Control Manager calls; handles are closed by `Handle`.
    unsafe {
        let manager = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT)
            .map(Handle)
            .map_err(|e| format!("Could not open the service manager: {}", e.message()))?;
        let service = OpenServiceW(manager.0, PCWSTR(wide.as_ptr()), SERVICE_ACCESS)
            .map(Handle)
            .map_err(|e| format!("Could not open the service {name}: {}", e.message()))?;
        let mut status = SERVICE_STATUS::default();
        if QueryServiceStatus(service.0, &mut status).is_ok()
            && status.dwCurrentState != SERVICE_STOPPED
        {
            let _ = ControlService(service.0, SERVICE_CONTROL_STOP, &mut status);
            let started = Instant::now();
            while status.dwCurrentState != SERVICE_STOPPED
                && started.elapsed() < Duration::from_secs(20)
            {
                std::thread::sleep(Duration::from_millis(250));
                if QueryServiceStatus(service.0, &mut status).is_err() {
                    break;
                }
            }
        }
        DeleteService(service.0)
            .map_err(|e| format!("Could not delete the service {name}: {}", e.message()))
    }
}

/// True when `exe` is inside the Windows folder.
pub fn in_windows(exe: &Path) -> bool {
    std::env::var_os("SystemRoot").is_some_and(|w| paths::is_within(exe, Path::new(&w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_services_and_tells_drivers_apart() {
        let all = all();
        assert!(all.len() > 50, "{} services", all.len());
        let eventlog = get("EventLog").expect("the event log service");
        assert!(!eventlog.is_driver());
        assert!(eventlog.exe().is_some_and(|e| in_windows(&e)));
        let tcpip = get("Tcpip").expect("the TCP/IP driver");
        assert!(tcpip.is_driver());
        assert!(get(r"..\Tcpip").is_none());
    }
}
