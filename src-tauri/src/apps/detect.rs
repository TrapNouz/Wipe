//! Collect apps from every source and merge them.

use std::path::PathBuf;

use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};

use super::model::InstalledApp;
use super::portable::Known;
use super::{merge, portable, registry, store};
use crate::{paths, system};

pub fn detect_all() -> Vec<InstalledApp> {
    let all_users = system::is_elevated();
    let (desktop, store_apps) = std::thread::scope(|scope| {
        let store_thread = scope.spawn(|| store::read_all(all_users));
        let desktop = registry::read_all();
        (desktop, store_thread.join().unwrap_or_default())
    });

    // Folders installed apps and services already use. Broad ones such as
    // "C:\Program Files" would hide every portable app, so they are left out.
    let broad = paths::broad_folders();
    let known_paths: Vec<PathBuf> = desktop
        .iter()
        .chain(&store_apps)
        .flat_map(InstalledApp::referenced_paths)
        .chain(service_folders())
        .filter(|p| !paths::is_too_broad(p, &broad))
        .collect();
    let registered: Vec<InstalledApp> = desktop.iter().chain(&store_apps).cloned().collect();
    let scan = portable::scan(&Known::from_apps(&registered, known_paths));

    let mut all = desktop;
    portable::assign_named_folders(&mut all, &scan.named_after_apps);
    all.extend(store_apps);
    all.extend(scan.portable);
    let mut merged = merge::merge(all);
    merged.sort_by_cached_key(|a| a.name.to_lowercase());
    merged
}

/// Folders holding the executables of registered Windows services (read-only).
/// A folder with a service in it belongs to a driver or installed product, not a portable app.
fn service_folders() -> Vec<PathBuf> {
    let Ok(services) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Services", KEY_READ)
    else {
        return Vec::new();
    };
    services
        .enum_keys()
        .flatten()
        .filter_map(|name| services.open_subkey_with_flags(&name, KEY_READ).ok())
        .filter_map(|key| key.get_value::<String, _>("ImagePath").ok())
        .filter_map(|image| {
            let trimmed = image.trim().trim_start_matches(r"\??\");
            paths::command_exe(trimmed)
        })
        .filter_map(|exe| exe.parent().map(PathBuf::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::model::AppSource;

    /// Runs real detection on this machine and prints a summary.
    /// `cargo test detect_on_this_machine -- --ignored --nocapture`
    #[test]
    #[ignore = "reads this machine's installed apps"]
    fn detect_on_this_machine() {
        let started = std::time::Instant::now();
        let apps = detect_all();
        let count = |s: AppSource| apps.iter().filter(|a| a.source == s).count();
        println!(
            "{} apps in {:?}: desktop {}, store {}, portable {}, system {}, with size {}, with location {}",
            apps.len(),
            started.elapsed(),
            count(AppSource::Desktop),
            count(AppSource::Store),
            count(AppSource::Portable),
            apps.iter().filter(|a| a.is_system).count(),
            apps.iter().filter(|a| a.size_bytes.is_some()).count(),
            apps.iter().filter(|a| a.install_location.is_some()).count(),
        );
        for a in apps.iter().filter(|a| a.source == AppSource::Portable) {
            println!("  portable: {} -> {:?}", a.name, a.install_location);
        }
        assert!(!apps.is_empty());
    }
}
