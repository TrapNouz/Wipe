//! Microsoft Store (MSIX/AppX) apps via the Windows PackageManager API.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use windows::ApplicationModel::{Package, PackageSignatureKind};
use windows::Management::Deployment::PackageManager;
use windows::core::HSTRING;

use super::model::{AppSource, IconSource, InstalledApp};
use crate::{paths, time};

/// List Store apps. All users needs administrator rights; otherwise the current user's.
pub fn read_all(all_users: bool) -> Vec<InstalledApp> {
    match read(all_users) {
        Ok(apps) => apps,
        Err(err) => {
            eprintln!("Store app detection failed: {err}");
            Vec::new()
        }
    }
}

fn read(all_users: bool) -> windows::core::Result<Vec<InstalledApp>> {
    let manager = PackageManager::new()?;
    let packages = if all_users {
        manager.FindPackages()?
    } else {
        manager.FindPackagesByUserSecurityId(&HSTRING::new())?
    };
    let system_apps =
        std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("SystemApps"));

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for package in packages {
        if let Some(app) = to_app(&package, system_apps.as_deref())
            && seen.insert(app.id.clone())
        {
            out.push(app);
        }
    }
    Ok(out)
}

fn to_app(p: &Package, system_apps: Option<&Path>) -> Option<InstalledApp> {
    if p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(false) {
        return None;
    }
    let id = p.Id().ok()?;
    let full_name = id.FullName().ok()?.to_string_lossy();
    let internal_name = id.Name().ok()?.to_string_lossy();
    let v = id.Version().ok()?;

    let name = p
        .DisplayName()
        .ok()
        .map(|s| s.to_string_lossy())
        .filter(|s| !s.trim().is_empty() && !s.starts_with("ms-resource:"))
        .unwrap_or_else(|| internal_name.clone());
    let publisher = p
        .PublisherDisplayName()
        .ok()
        .map(|s| s.to_string_lossy())
        .filter(|s| !s.trim().is_empty() && !s.starts_with("ms-resource:"));
    let location = p
        .InstalledPath()
        .ok()
        .map(|s| PathBuf::from(s.to_string_lossy()))
        .filter(|path| !path.as_os_str().is_empty());
    let in_system_apps =
        matches!((&location, system_apps), (Some(l), Some(s)) if paths::is_within(l, s));
    let system_signed =
        matches!(p.SignatureKind(), Ok(kind) if kind == PackageSignatureKind::System);
    let logo = p
        .Logo()
        .ok()
        .and_then(|uri| uri.RawUri().ok())
        .and_then(|raw| file_uri_to_path(&raw.to_string_lossy()));

    Some(InstalledApp {
        id: format!("appx:{full_name}"),
        name,
        publisher,
        version: Some(format!(
            "{}.{}.{}.{}",
            v.Major, v.Minor, v.Build, v.Revision
        )),
        install_date: p
            .InstalledDate()
            .ok()
            .map(|d| time::filetime_to_unix(d.universal_time)),
        size_bytes: None,
        install_location: location,
        location_inferred: false,
        source: AppSource::Store,
        is_system: system_signed || in_system_apps,
        uninstall_string: None,
        quiet_uninstall_string: None,
        product_code: None,
        registry_keys: Vec::new(),
        package_full_name: Some(full_name),
        package_family_name: id.FamilyName().ok().map(|s| s.to_string_lossy()),
        icon_source: logo.map(IconSource::Image),
    })
}

/// `file:///C:/Program%20Files/WindowsApps/.../Logo.png` → `C:\Program Files\WindowsApps\...\Logo.png`
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri
        .strip_prefix("file:///")
        .or_else(|| uri.strip_prefix("file://"))?;
    let decoded = percent_decode(rest)?;
    Some(PathBuf::from(decoded.replace('/', "\\")))
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_file_uris() {
        assert_eq!(
            file_uri_to_path("file:///C:/Program%20Files/WindowsApps/App_1.0/Assets/Logo.png"),
            Some(PathBuf::from(
                r"C:\Program Files\WindowsApps\App_1.0\Assets\Logo.png"
            ))
        );
        assert_eq!(file_uri_to_path("ms-appx:///Assets/Logo.png"), None);
    }
}
