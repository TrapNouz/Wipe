//! Which uninstaller to run for an app.

use std::path::PathBuf;

use crate::apps::model::{AppSource, InstalledApp};
use crate::paths;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// A command line to start (an .exe uninstaller or msiexec).
    Command(String),
    /// Remove a Store package.
    Store { full_name: String },
    /// A portable app: Wipe removes its folder itself (with a backup).
    Folder(PathBuf),
    /// The command points at a file that no longer exists.
    Missing(String),
    /// Nothing to run (entries without an uninstaller).
    None,
}

impl Plan {
    pub fn describe(&self) -> Option<String> {
        match self {
            Plan::Command(c) | Plan::Missing(c) => Some(c.clone()),
            Plan::Store { full_name } => Some(format!("Remove Store package {full_name}")),
            Plan::Folder(dir) => Some(format!("Remove the folder {}", dir.display())),
            Plan::None => None,
        }
    }
}

fn msiexec() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\msiexec.exe")
}

/// Pick the uninstaller. The app's normal (interactive) uninstaller is preferred, so the
/// user sees the vendor's own prompts; the quiet one is the fallback.
pub fn plan(app: &InstalledApp) -> Plan {
    if app.source == AppSource::Store {
        return app
            .package_full_name
            .clone()
            .map_or(Plan::None, |full_name| Plan::Store { full_name });
    }
    if app.source == AppSource::Portable {
        return app
            .install_location
            .clone()
            .map_or(Plan::None, Plan::Folder);
    }
    let command = app
        .uninstall_string
        .as_deref()
        .or(app.quiet_uninstall_string.as_deref())
        .map(|c| paths::expand_env(c.trim()));

    let is_msi = command
        .as_deref()
        .is_none_or(|c| c.to_lowercase().contains("msiexec"));
    if is_msi && let Some(code) = &app.product_code {
        // `MsiExec.exe /I{GUID}` opens the repair/modify UI; `/X` uninstalls.
        return Plan::Command(format!("\"{}\" /X{code}", msiexec()));
    }

    let Some(command) = command.filter(|c| !c.is_empty()) else {
        return Plan::None;
    };
    match paths::command_exe(&command) {
        Some(exe) if !exe.exists() => Plan::Missing(command),
        _ => Plan::Command(command),
    }
}

/// The `steam://uninstall/123` style link in a launcher's uninstall command
/// (`"...\steam.exe" steam://uninstall/123`, `Uplay.exe uplay://uninstall/635`). Such
/// commands hand the job to the launcher's own window and the launcher keeps running,
/// so Wipe must not wait for the process: it opens the link and watches the app instead.
pub fn launcher_url(command: &str) -> Option<String> {
    let (_, args) = split(command);
    args.split_whitespace()
        .map(|a| a.trim_matches('"'))
        .find(|a| {
            let Some((scheme, rest)) = a.split_once("://") else {
                return false;
            };
            !scheme.is_empty()
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
                && !["http", "https", "file"].contains(&scheme.to_ascii_lowercase().as_str())
                && rest.to_ascii_lowercase().starts_with("uninstall")
        })
        .map(str::to_string)
}

/// Split a command line into the program and its arguments, for ShellExecute.
pub fn split(command: &str) -> (String, String) {
    let cmd = command.trim();
    if let Some(rest) = cmd.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
    }
    let lower = cmd.to_lowercase();
    if let Some(i) = lower.find(".exe") {
        let end = i + 4;
        return (cmd[..end].to_string(), cmd[end..].trim().to_string());
    }
    match cmd.split_once(' ') {
        Some((exe, args)) => (exe.to_string(), args.trim().to_string()),
        None => (cmd.to_string(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::model::InstalledApp;

    fn app(uninstall: Option<&str>, code: Option<&str>) -> InstalledApp {
        InstalledApp {
            id: "x".into(),
            name: "X".into(),
            publisher: None,
            version: None,
            install_date: None,
            size_bytes: None,
            install_location: None,
            location_inferred: false,
            source: AppSource::Desktop,
            is_system: false,
            uninstall_string: uninstall.map(Into::into),
            quiet_uninstall_string: None,
            product_code: code.map(Into::into),
            registry_keys: vec![],
            package_full_name: None,
            package_family_name: None,
            icon_source: None,
        }
    }

    #[test]
    fn msi_install_commands_become_uninstalls() {
        let code = "{12345678-1234-1234-1234-123456789012}";
        let p = plan(&app(Some(&format!("MsiExec.exe /I{code}")), Some(code)));
        let Plan::Command(c) = p else { panic!("{p:?}") };
        assert!(c.ends_with(&format!("/X{code}")), "{c}");
        assert!(c.to_lowercase().contains(r"system32\msiexec.exe"));
    }

    #[test]
    fn missing_uninstallers_are_detected() {
        let p = plan(&app(
            Some(r#""C:\Nope\Wipe-test-missing\unins000.exe" /x"#),
            None,
        ));
        assert!(matches!(p, Plan::Missing(_)));
        assert_eq!(plan(&app(None, None)), Plan::None);
    }

    #[test]
    fn existing_uninstallers_run_as_written() {
        let notepad = format!(
            r"{}\System32\notepad.exe",
            std::env::var("SystemRoot").unwrap()
        );
        assert_eq!(plan(&app(Some(&notepad), None)), Plan::Command(notepad));
    }

    #[test]
    fn finds_launcher_uninstall_links() {
        assert_eq!(
            launcher_url(r#""C:\Program Files (x86)\Steam\steam.exe" steam://uninstall/1164940"#)
                .as_deref(),
            Some("steam://uninstall/1164940")
        );
        assert_eq!(
            launcher_url(r#""C:\Ubisoft\Uplay.exe" "uplay://uninstall/635""#).as_deref(),
            Some("uplay://uninstall/635")
        );
        assert_eq!(launcher_url(r#""C:\A\unins000.exe" /SILENT"#), None);
        assert_eq!(
            launcher_url(r#""C:\A\x.exe" https://uninstall.example.com"#),
            None
        );
        assert_eq!(launcher_url(r#""C:\Steam\steam.exe" steam://run/10"#), None);
    }

    #[test]
    fn splits_quoted_and_unquoted_commands() {
        assert_eq!(
            split(r#""C:\Program Files\A\unins000.exe" /SILENT"#),
            (r"C:\Program Files\A\unins000.exe".into(), "/SILENT".into())
        );
        assert_eq!(
            split(r"C:\Program Files\A\uninstall.exe /S"),
            (r"C:\Program Files\A\uninstall.exe".into(), "/S".into())
        );
        assert_eq!(split("foo bar"), ("foo".into(), "bar".into()));
    }
}
