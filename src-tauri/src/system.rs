//! Facts about the running system: version, elevation, Windows build, window backdrop.

use serde::Serialize;
use tauri::window::{Effect, EffectsBuilder};
use tauri::{AppHandle, State, WebviewWindow};
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

/// First Windows 11 build. Mica needs it.
const FIRST_WINDOWS_11_BUILD: u32 = 22_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BackdropKind {
    Mica,
    Blur,
    None,
}

/// The backdrop applied at startup, kept in Tauri state.
pub struct Backdrop(pub BackdropKind);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    version: String,
    is_elevated: bool,
    os_build: u32,
    backdrop: BackdropKind,
    /// False when this build has no updater public key, so it cannot verify (and so
    /// never installs) an update.
    updates_configured: bool,
}

#[tauri::command]
pub fn system_info(app: AppHandle, backdrop: State<'_, Backdrop>) -> SystemInfo {
    SystemInfo {
        version: app.package_info().version.to_string(),
        is_elevated: is_elevated(),
        os_build: os_build().unwrap_or(0),
        backdrop: backdrop.0,
        updates_configured: updater_pubkey(&app).is_some(),
    }
}

/// The updater's public key from `tauri.conf.json`, if one is set.
fn updater_pubkey(app: &AppHandle) -> Option<String> {
    app.config()
        .plugins
        .0
        .get("updater")?
        .get("pubkey")?
        .as_str()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(String::from)
}

/// Which native backdrop suits this Windows build. Mica on Windows 11; plain blur on
/// Windows 10, because acrylic lags while dragging there.
pub fn backdrop_for_build(build: u32) -> BackdropKind {
    if build >= FIRST_WINDOWS_11_BUILD {
        BackdropKind::Mica
    } else if build > 0 {
        BackdropKind::Blur
    } else {
        BackdropKind::None
    }
}

/// Apply the native backdrop. Returns what was applied so the UI can fall back to a
/// solid background when nothing was.
pub fn apply_backdrop(window: &WebviewWindow) -> BackdropKind {
    let kind = backdrop_for_build(os_build().unwrap_or(0));
    let effect = match kind {
        BackdropKind::Mica => Effect::Mica,
        BackdropKind::Blur => Effect::Blur,
        BackdropKind::None => return BackdropKind::None,
    };
    match window.set_effects(EffectsBuilder::new().effect(effect).build()) {
        Ok(()) => kind,
        Err(_) => BackdropKind::None,
    }
}

/// Windows build number, such as 26100. Read from the registry because
/// GetVersionEx lies to unmanifested callers.
pub fn os_build() -> Option<u32> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .ok()?
        .get_value::<String, _>("CurrentBuildNumber")
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// True when the process runs with an elevated (administrator) token.
pub fn is_elevated() -> bool {
    // SAFETY: IsUserAnAdmin takes no arguments and only reads the process token.
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_11_gets_mica() {
        assert_eq!(backdrop_for_build(22_000), BackdropKind::Mica);
        assert_eq!(backdrop_for_build(26_100), BackdropKind::Mica);
    }

    #[test]
    fn windows_10_gets_blur() {
        assert_eq!(backdrop_for_build(19_045), BackdropKind::Blur);
    }

    #[test]
    fn unknown_build_gets_no_backdrop() {
        assert_eq!(backdrop_for_build(0), BackdropKind::None);
    }

    #[test]
    fn os_build_reads_a_plausible_number() {
        let build = os_build().expect("CurrentBuildNumber is readable without elevation");
        assert!(build >= 10_240, "Windows 10 or later, got {build}");
    }
}
