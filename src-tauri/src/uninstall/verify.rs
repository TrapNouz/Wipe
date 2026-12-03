//! Is the app still installed after its uninstaller ran?

use windows::Management::Deployment::PackageManager;
use windows::core::HSTRING;

use crate::apps::model::AppSource;
use crate::clean::regkey::KeyPath;
use crate::clean::session::{Session, UninstallStatus};

/// Remove a Store package for the current user and wait for Windows to finish.
pub fn remove_store_package(full_name: &str) -> Result<(), String> {
    let manager = PackageManager::new().map_err(|e| e.message())?;
    let operation = manager
        .RemovePackageAsync(&HSTRING::from(full_name))
        .map_err(|e| e.message())?;
    operation.join().map(|_| ()).map_err(|e| {
        let msg = e.message();
        if msg.trim().is_empty() {
            format!("Windows could not remove the package ({})", e.code())
        } else {
            msg
        }
    })
}

fn store_package_present(session: &Session) -> bool {
    let (Some(family), Some(full)) = (&session.package_family_name, &session.package_full_name)
    else {
        return false;
    };
    let Ok(manager) = PackageManager::new() else {
        return true;
    };
    let Ok(packages) = manager
        .FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))
    else {
        return true;
    };
    packages.into_iter().any(|p| {
        p.Id()
            .and_then(|id| id.FullName())
            .is_ok_and(|n| n.to_string_lossy().eq_ignore_ascii_case(full))
    })
}

/// Entries of this app that still exist.
pub fn remaining_keys(session: &Session) -> Vec<String> {
    session
        .registry_keys
        .iter()
        .filter(|k| KeyPath::parse(k).is_some_and(|k| k.exists()))
        .cloned()
        .collect()
}

/// Work out the outcome from what is left on the machine.
pub fn status(session: &Session) -> UninstallStatus {
    // A portable app is its folder.
    if session.source == AppSource::Portable {
        return if folder_is_gone(session) {
            UninstallStatus::Removed
        } else {
            UninstallStatus::StillInstalled
        };
    }
    let still_there = if session.source == AppSource::Store {
        store_package_present(session)
    } else {
        !remaining_keys(session).is_empty()
    };
    if !still_there {
        return UninstallStatus::Removed;
    }
    if session.source != AppSource::Store && folder_is_gone(session) {
        UninstallStatus::EntryLeftBehind
    } else {
        UninstallStatus::StillInstalled
    }
}

/// True when the app had a known folder and it no longer exists.
pub fn folder_is_gone(session: &Session) -> bool {
    session
        .install_location
        .as_ref()
        .is_some_and(|p| !p.exists())
}
