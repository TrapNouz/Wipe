//! System Restore points around an uninstall.

use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Restore::{
    APPLICATION_UNINSTALL, BEGIN_SYSTEM_CHANGE, CANCELLED_OPERATION, END_SYSTEM_CHANGE,
    RESTOREPOINTINFOW, SRSetRestorePointW, STATEMGRSTATUS,
};

use super::session::RestorePoint;
use crate::time;

/// A restore point older than this was not made by us: Windows reused it.
const REUSED_AFTER_SECS: i64 = 300;

/// Ask Windows for a restore point before the uninstaller runs.
pub fn begin(description: &str) -> RestorePoint {
    // The struct is packed, so fill the description before building it.
    let mut text = [0u16; 256];
    for (dst, src) in text.iter_mut().zip(description.encode_utf16().take(255)) {
        *dst = src;
    }
    let info = RESTOREPOINTINFOW {
        dwEventType: BEGIN_SYSTEM_CHANGE,
        dwRestorePtType: APPLICATION_UNINSTALL,
        llSequenceNumber: 0,
        szDescription: text,
    };
    let mut status = STATEMGRSTATUS::default();
    // SAFETY: both structs are valid for the call and live until it returns.
    let ok = unsafe { SRSetRestorePointW(&info, &mut status) }.as_bool();
    // Copy fields out of the packed struct before using them.
    let code = { status.nStatus };
    let sequence = { status.llSequenceNumber };
    if !ok || code != ERROR_SUCCESS {
        return RestorePoint::Failed {
            reason: describe_error(code.0),
        };
    }
    // Windows returns an earlier point (and success) if one was made in the last 24 hours.
    match creation_time(sequence) {
        Some(created_at) if time::now() - created_at > REUSED_AFTER_SECS => RestorePoint::Reused {
            sequence,
            created_at,
        },
        _ => RestorePoint::Created { sequence },
    }
}

/// Close the restore point. `cancelled` when nothing changed (the uninstall did not run).
pub fn end(point: &RestorePoint, cancelled: bool) {
    let RestorePoint::Created { sequence } = point else {
        return;
    };
    let info = RESTOREPOINTINFOW {
        dwEventType: END_SYSTEM_CHANGE,
        dwRestorePtType: if cancelled {
            CANCELLED_OPERATION
        } else {
            APPLICATION_UNINSTALL
        },
        llSequenceNumber: *sequence,
        szDescription: [0; 256],
    };
    let mut status = STATEMGRSTATUS::default();
    // SAFETY: as in `begin`.
    let _ = unsafe { SRSetRestorePointW(&info, &mut status) };
}

fn describe_error(code: u32) -> String {
    match code {
        5 => "Windows needs administrator rights to create a restore point".into(),
        1058 => "System Restore is turned off on this PC".into(),
        112 => "Not enough disk space for a restore point".into(),
        0 => "Windows did not create a restore point".into(),
        n => format!("Windows could not create a restore point (error {n})"),
    }
}

/// When the restore point was created, as Unix seconds. `None` if Windows will not say.
fn creation_time(sequence: i64) -> Option<i64> {
    let script = format!(
        "$p = Get-CimInstance -Namespace root/default -ClassName SystemRestore \
         -Filter 'SequenceNumber={sequence}' -ErrorAction Stop | Select-Object -First 1; \
         if ($p) {{ ([DateTimeOffset]$p.CreationTime).ToUnixTimeSeconds() }}"
    );
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let exe = std::path::Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let output = Command::new(exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without administrator rights Windows refuses; this checks Wipe reports it cleanly.
    #[test]
    #[ignore = "calls System Restore; run with --ignored from a non-elevated shell"]
    fn reports_a_clear_reason_when_not_elevated() {
        let point = begin("Wipe test (not elevated)");
        println!("restore point: {point:?}");
        if let RestorePoint::Failed { reason } = &point {
            assert!(!reason.is_empty());
        }
        end(&point, true);
    }
}
