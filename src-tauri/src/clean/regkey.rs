//! Registry key paths written as `HKLM\SOFTWARE\...` or `HKCU\SOFTWARE\...`.
//!
//! Paths name the 32-bit view explicitly (`SOFTWARE\WOW6432Node\...`), so every key is
//! opened in the 64-bit view and means exactly what its path says.

use winreg::RegKey;
use winreg::enums::{
    DELETE, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, KEY_WOW64_64KEY,
};

/// A parsed key path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPath {
    /// `HKLM` or `HKCU`.
    pub hive: &'static str,
    /// Path below the hive, without leading or trailing backslashes.
    pub sub: String,
}

impl KeyPath {
    pub fn parse(path: &str) -> Option<Self> {
        let trimmed = path.trim().trim_matches('\\');
        let (hive, sub) = trimmed.split_once('\\').unwrap_or((trimmed, ""));
        let hive = match hive.to_ascii_uppercase().as_str() {
            "HKLM" | "HKEY_LOCAL_MACHINE" => "HKLM",
            "HKCU" | "HKEY_CURRENT_USER" => "HKCU",
            _ => return None,
        };
        Some(Self {
            hive,
            sub: sub.trim_matches('\\').to_string(),
        })
    }

    pub fn segments(&self) -> Vec<&str> {
        self.sub.split('\\').filter(|s| !s.is_empty()).collect()
    }

    /// The canonical `HIVE\sub` form, lowercased, for comparisons.
    pub fn key(&self) -> String {
        format!("{}\\{}", self.hive, self.sub).to_lowercase()
    }

    pub fn display(&self) -> String {
        format!("{}\\{}", self.hive, self.sub)
    }

    /// The hive's root key.
    pub fn root_key(&self) -> RegKey {
        self.root()
    }

    fn root(&self) -> RegKey {
        RegKey::predef(if self.hive == "HKLM" {
            HKEY_LOCAL_MACHINE
        } else {
            HKEY_CURRENT_USER
        })
    }

    /// Open the key itself in the 64-bit view.
    pub fn open(&self, access: u32) -> std::io::Result<RegKey> {
        self.root()
            .open_subkey_with_flags(&self.sub, access | KEY_WOW64_64KEY)
    }

    /// True when Windows refuses to read or delete the key or one of its subkeys even
    /// though Wipe runs as administrator: its permissions lock out administrators
    /// (owned by SYSTEM or TrustedInstaller). [`super::unlock`] can fix that.
    pub fn locked(&self) -> bool {
        fn walk(key: &RegKey, depth: usize) -> bool {
            depth < 64
                && key.enum_keys().flatten().any(|name| {
                    match key.open_subkey_with_flags(&name, KEY_READ | DELETE | KEY_WOW64_64KEY) {
                        Ok(child) => walk(&child, depth + 1),
                        Err(e) => e.raw_os_error() == Some(5),
                    }
                })
        }
        match self.open(KEY_READ | DELETE) {
            Ok(key) => walk(&key, 0),
            Err(e) => e.raw_os_error() == Some(5),
        }
    }

    pub fn exists(&self) -> bool {
        !self.sub.is_empty()
            && self
                .root()
                .open_subkey_with_flags(&self.sub, KEY_READ | KEY_WOW64_64KEY)
                .is_ok()
    }

    /// True when Windows refuses the access [`delete_tree`](Self::delete_tree) needs
    /// (an `HKLM` key without administrator rights). A missing key is not "denied".
    pub fn delete_denied(&self) -> bool {
        let Some((parent, _)) = self.sub.rsplit_once('\\') else {
            return false;
        };
        self.root()
            .open_subkey_with_flags(parent, KEY_ALL_ACCESS | KEY_WOW64_64KEY)
            .is_err_and(|e| e.raw_os_error() == Some(5))
    }

    /// Delete the key and everything below it.
    pub fn delete_tree(&self) -> Result<(), String> {
        let (parent, name) = self
            .sub
            .rsplit_once('\\')
            .ok_or_else(|| "Refusing to delete a top-level key".to_string())?;
        let parent_key = self
            .root()
            .open_subkey_with_flags(parent, KEY_ALL_ACCESS | KEY_WOW64_64KEY)
            .map_err(|e| format!("Could not open {}\\{parent}: {e}", self.hive))?;
        parent_key
            .delete_subkey_all(name)
            .map_err(|e| format!("Could not delete {}: {e}", self.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hives_and_normalizes() {
        let k = KeyPath::parse(r"HKEY_LOCAL_MACHINE\SOFTWARE\Foo\").unwrap();
        assert_eq!(k.hive, "HKLM");
        assert_eq!(k.sub, r"SOFTWARE\Foo");
        assert_eq!(k.key(), r"hklm\software\foo");
        assert!(KeyPath::parse(r"HKCR\.txt").is_none());
        assert!(KeyPath::parse(r"HKU\S-1-5-18").is_none());
    }

    #[test]
    fn missing_keys_do_not_exist() {
        let k = KeyPath::parse(r"HKCU\SOFTWARE\Wipe-Test-Does-Not-Exist-7f3a").unwrap();
        assert!(!k.exists());
    }
}
