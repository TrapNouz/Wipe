//! Portable apps: folders with executables that no uninstall entry points at.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use walkdir::WalkDir;

use super::model::{AppSource, IconSource, InstalledApp};
use super::version_info;
use crate::paths;

/// Folders in the scan roots that belong to Windows or are shared by many apps.
const SKIP_DIRS: &[&str] = &[
    "common files",
    "windowsapps",
    "modifiablewindowsapps",
    "internet explorer",
    "microsoft",
    "microsoft.net",
    "reference assemblies",
    "msbuild",
    "uninstall information",
    "dotnet",
    "windows kits",
    "microsoft sdks",
    "microsoft visual studio",
    "iis",
    "iis express",
    "package cache",
    "packages",
    "2.0",
    "temp",
    "hyper-v",
    "xboxservice",
];

/// What installed apps already claim, so their folders are not listed as portable.
#[derive(Default)]
pub struct Known {
    /// Folders used by installed apps and Windows services.
    pub paths: Vec<PathBuf>,
    /// Compact names and publishers of installed apps (see [`compact`]).
    pub names: Vec<String>,
}

impl Known {
    pub fn from_apps(apps: &[InstalledApp], paths: Vec<PathBuf>) -> Self {
        let mut names: Vec<String> = apps
            .iter()
            .flat_map(|a| [Some(a.name.as_str()), a.publisher.as_deref()])
            .flatten()
            .map(compact)
            .filter(|n| !n.is_empty())
            .collect();
        names.sort();
        names.dedup();
        Self { paths, names }
    }

    /// True when the folder name is an installed app's name or publisher, or the start
    /// of one ("nodejs" for "Node.js", "Python" for "Python 3.12.1 (64-bit)").
    pub fn claims_name(&self, folder_name: &str) -> bool {
        let f = compact(folder_name);
        f.len() >= 2 && self.names.iter().any(|n| n.starts_with(&f))
    }
}

/// File names that are never an app's main executable.
const NOT_MAIN_EXE: &[&str] = &[
    "unins", "uninst", "setup", "install", "update", "crash", "helper", "report", "elevat",
];

fn roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(path) = std::env::var_os(var).map(PathBuf::from)
            && !out
                .iter()
                .any(|p: &PathBuf| paths::key(p) == paths::key(&path))
        {
            out.push(path);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        out.push(local.join("Programs"));
        out.push(local.join("Apps"));
    }
    out
}

pub struct ScanResult {
    /// Folders no installed app or service claims.
    pub portable: Vec<InstalledApp>,
    /// Folders unclaimed by path but named after an installed app: (folder, folder name).
    pub named_after_apps: Vec<(PathBuf, String)>,
}

/// Scan the roots for app folders that no installed app or service claims.
pub fn scan(known: &Known) -> ScanResult {
    let mut result = ScanResult {
        portable: Vec::new(),
        named_after_apps: Vec::new(),
    };
    for root in roots() {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            if !is_candidate_dir(&name) || is_referenced(&path, &known.paths) {
                continue;
            }
            if known.claims_name(&name) {
                result.named_after_apps.push((path, name));
            } else if let Some(app) = inspect(&path, &name) {
                result.portable.push(app);
            }
        }
    }
    result
}

/// Give an app without a recorded folder the folder named after it, when exactly one
/// such app matches. Marked as inferred, so later stages treat it with less trust.
pub fn assign_named_folders(apps: &mut [InstalledApp], folders: &[(PathBuf, String)]) {
    for (folder, folder_name) in folders {
        let f = compact(folder_name);
        let mut matches = apps.iter_mut().filter(|a| {
            a.install_location.is_none() && !a.is_system && compact(&a.name).starts_with(&f)
        });
        if let (Some(app), None) = (matches.next(), matches.next()) {
            app.install_location = Some(folder.clone());
            app.location_inferred = true;
        }
    }
}

pub fn is_candidate_dir(name: &str) -> bool {
    let lower = name.to_lowercase();
    !SKIP_DIRS.contains(&lower.as_str())
        && !lower.starts_with("windows")
        && !lower.starts_with("microsoft")
        && !lower.starts_with('.')
}

/// True if an installed app uses this folder, a folder inside it, or a folder around it.
pub fn is_referenced(dir: &Path, known: &[PathBuf]) -> bool {
    known
        .iter()
        .any(|k| paths::is_within(k, dir) || paths::is_within(dir, k))
}

fn inspect(dir: &Path, folder_name: &str) -> Option<InstalledApp> {
    let main_exe = pick_main_exe(dir, folder_name, 3)?;
    let info = version_info::read(&main_exe).unwrap_or_default();
    let install_date = std::fs::metadata(dir)
        .and_then(|m| m.created())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_secs()).ok());

    Some(InstalledApp {
        id: format!("portable:{}", paths::key(dir)),
        name: folder_name.to_string(),
        publisher: info.company,
        version: info.version,
        install_date,
        size_bytes: None,
        install_location: Some(dir.to_path_buf()),
        location_inferred: false,
        source: AppSource::Portable,
        is_system: false,
        uninstall_string: None,
        quiet_uninstall_string: None,
        product_code: None,
        registry_keys: Vec::new(),
        package_full_name: None,
        package_family_name: None,
        icon_source: Some(IconSource::File {
            path: main_exe,
            index: 0,
        }),
    })
}

/// The executable that best represents the app in `dir`: one named like the folder,
/// otherwise the largest that is not an installer or helper.
pub fn pick_main_exe(dir: &Path, app_name: &str, depth: usize) -> Option<PathBuf> {
    let wanted = compact(app_name);
    let mut best: Option<(u8, u64, PathBuf)> = None;
    for entry in WalkDir::new(dir)
        .max_depth(depth)
        .into_iter()
        .filter_map(Result::ok)
        .take(2_000)
    {
        let path = entry.path();
        let is_exe = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        if !is_exe || !entry.file_type().is_file() {
            continue;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if NOT_MAIN_EXE.iter().any(|bad| stem.contains(bad)) {
            continue;
        }
        let compact_stem = compact(&stem);
        let rank = if compact_stem == wanted {
            3
        } else if !compact_stem.is_empty()
            && (wanted.contains(&compact_stem) || compact_stem.contains(&wanted))
        {
            2
        } else {
            1
        };
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if best
            .as_ref()
            .is_none_or(|(r, s, _)| (rank, size) > (*r, *s))
        {
            best = Some((rank, size, path.to_path_buf()));
        }
    }
    best.map(|(_, _, path)| path)
}

/// Lowercase letters and digits only: "Notepad++ 8" → "notepad8".
fn compact(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_windows_and_shared_folders() {
        assert!(!is_candidate_dir("Common Files"));
        assert!(!is_candidate_dir("Windows Defender"));
        assert!(!is_candidate_dir("Microsoft Office"));
        assert!(!is_candidate_dir("WindowsApps"));
        assert!(is_candidate_dir("Blender"));
    }

    #[test]
    fn folders_named_after_installed_apps_are_not_portable() {
        let known = Known {
            paths: Vec::new(),
            names: ["nodejs", "python31214bit", "elgato", "blender"]
                .map(String::from)
                .to_vec(),
        };
        assert!(known.claims_name("nodejs"));
        assert!(known.claims_name("Python"));
        assert!(known.claims_name("Elgato"));
        assert!(!known.claims_name("Krita"));
        assert!(!known.claims_name("B"), "one-letter folders never match");
    }

    #[test]
    fn named_folder_goes_to_the_single_matching_app() {
        let blank = |name: &str| InstalledApp {
            id: name.into(),
            name: name.into(),
            publisher: None,
            version: None,
            install_date: None,
            size_bytes: None,
            install_location: None,
            location_inferred: false,
            source: AppSource::Desktop,
            is_system: false,
            uninstall_string: None,
            quiet_uninstall_string: None,
            product_code: None,
            registry_keys: Vec::new(),
            package_full_name: None,
            package_family_name: None,
            icon_source: None,
        };
        let mut apps = vec![
            blank("Node.js"),
            blank("Go Programming Language amd64"),
            blank("Go Programming Language 386"),
        ];
        assign_named_folders(
            &mut apps,
            &[
                (PathBuf::from(r"C:\Program Files\nodejs"), "nodejs".into()),
                (PathBuf::from(r"C:\Program Files\Go"), "Go".into()),
            ],
        );
        assert_eq!(
            apps[0].install_location,
            Some(PathBuf::from(r"C:\Program Files\nodejs"))
        );
        assert!(apps[0].location_inferred);
        assert_eq!(
            apps[1].install_location, None,
            "two Go apps match, so neither gets the folder"
        );
    }

    #[test]
    fn folders_used_by_installed_apps_are_not_portable() {
        let known = vec![PathBuf::from(r"C:\Program Files\Vendor\Product")];
        assert!(is_referenced(Path::new(r"C:\Program Files\Vendor"), &known));
        assert!(is_referenced(
            Path::new(r"C:\Program Files\Vendor\Product"),
            &known
        ));
        assert!(!is_referenced(
            Path::new(r"C:\Program Files\Vendor2"),
            &known
        ));
    }

    #[test]
    fn picks_the_exe_named_like_the_folder() {
        let dir = std::env::temp_dir().join(format!("wipe-test-pick-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("unins000.exe"), vec![0u8; 4096]).unwrap();
        std::fs::write(dir.join("bin").join("big-helper-tool.exe"), vec![0u8; 2048]).unwrap();
        std::fs::write(dir.join("bin").join("other.exe"), vec![0u8; 1024]).unwrap();
        std::fs::write(dir.join("Cool App.exe"), vec![0u8; 10]).unwrap();

        let picked = pick_main_exe(&dir, "CoolApp", 3).unwrap();
        assert_eq!(picked.file_name().unwrap(), "Cool App.exe");

        std::fs::remove_file(dir.join("Cool App.exe")).unwrap();
        let picked = pick_main_exe(&dir, "CoolApp", 3).unwrap();
        assert_eq!(
            picked.file_name().unwrap(),
            "other.exe",
            "helpers and uninstallers are skipped"
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
