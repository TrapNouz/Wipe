//! Windows Firewall rules an app added for itself ("allow acme.exe"). Windows keeps each
//! rule as one registry value; Wipe reads them there, removes a rule through Windows
//! Firewall (so it stops applying at once), and backs it up as that value, which undo
//! writes back (Windows applies it again after a restart).

use std::os::windows::process::CommandExt;
use std::path::PathBuf;

use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

use super::regvalue;
use crate::paths;

pub const RULES_KEY: &str =
    r"HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct Rule {
    /// The rule's id: the registry value's name.
    pub id: String,
    /// `v2.31|Action=Allow|Active=TRUE|Dir=In|App=C:\...\acme.exe|Name=Acme|`.
    pub data: String,
}

impl Rule {
    fn field(&self, name: &str) -> Option<String> {
        self.data
            .split('|')
            .find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
            .map(str::to_string)
    }

    /// The program the rule is for.
    pub fn app(&self) -> Option<PathBuf> {
        self.field("App")
            .map(|a| PathBuf::from(paths::expand_env(&a)))
    }

    pub fn name(&self) -> String {
        self.field("Name")
            .filter(|n| !n.starts_with('@'))
            .unwrap_or_else(|| self.id.clone())
    }
}

fn rules_key() -> Option<RegKey> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            RULES_KEY.trim_start_matches(r"HKLM\"),
            KEY_READ | KEY_WOW64_64KEY,
        )
        .ok()
}

pub fn all() -> Vec<Rule> {
    let Some(key) = rules_key() else {
        return Vec::new();
    };
    key.enum_values()
        .flatten()
        .filter_map(|(id, value)| {
            Some(Rule {
                data: regvalue::text_of(&value)?,
                id,
            })
        })
        .collect()
}

pub fn get(id: &str) -> Option<Rule> {
    Some(Rule {
        data: regvalue::text(RULES_KEY, id)?,
        id: id.to_string(),
    })
}

pub fn exists(id: &str) -> bool {
    regvalue::exists(RULES_KEY, id)
}

/// Remove the rule through Windows Firewall. If PowerShell cannot (it is missing or
/// the rule is unknown to it), the stored value is removed instead, which takes effect
/// after a restart.
pub fn delete(id: &str) -> Result<(), String> {
    let system = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    // The id is passed in an environment variable, never inside the command text.
    let removed =
        std::process::Command::new(system.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Remove-NetFirewallRule -Name $env:WIPE_RULE_ID -ErrorAction Stop",
            ])
            .env("WIPE_RULE_ID", id)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success());
    if removed && !exists(id) {
        return Ok(());
    }
    regvalue::delete(RULES_KEY, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rule_fields() {
        let r = Rule {
            id: "{X}".into(),
            data: r"v2.31|Action=Allow|Active=TRUE|Dir=In|App=%ProgramFiles%\Acme\acme.exe|Name=Acme Sync|".into(),
        };
        let app = r.app().unwrap();
        assert!(app.ends_with(r"Acme\acme.exe"), "{app:?}");
        assert!(!app.to_string_lossy().contains('%'));
        assert_eq!(r.name(), "Acme Sync");
        assert!(all().iter().all(|r| !r.id.is_empty()));
    }
}
