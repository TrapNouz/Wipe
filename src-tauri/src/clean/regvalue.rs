//! Single registry values: a program's line in Run, its path in SharedDLLs or MuiCache,
//! a firewall rule. Backed up as JSON with the value's type and raw bytes, so undo puts
//! back exactly what was there.

use std::path::Path;

use serde::{Deserialize, Serialize};
use winreg::RegValue;
use winreg::enums::{KEY_READ, KEY_SET_VALUE, RegType};

use super::regkey::KeyPath;

#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    key: String,
    name: String,
    /// The registry type number (REG_SZ = 1...).
    kind: u32,
    /// The raw bytes, in hex.
    data: String,
}

fn kind_of(t: &RegType) -> u32 {
    t.clone() as u32
}

fn type_from(n: u32) -> Option<RegType> {
    use RegType::*;
    [
        REG_NONE,
        REG_SZ,
        REG_EXPAND_SZ,
        REG_BINARY,
        REG_DWORD,
        REG_DWORD_BIG_ENDIAN,
        REG_LINK,
        REG_MULTI_SZ,
        REG_RESOURCE_LIST,
        REG_FULL_RESOURCE_DESCRIPTOR,
        REG_RESOURCE_REQUIREMENTS_LIST,
        REG_QWORD,
    ]
    .into_iter()
    .find(|t| kind_of(t) == n)
}

pub fn read(key: &str, name: &str) -> Option<RegValue<'static>> {
    KeyPath::parse(key)?
        .open(KEY_READ)
        .ok()?
        .get_raw_value(name)
        .ok()
}

pub fn exists(key: &str, name: &str) -> bool {
    read(key, name).is_some()
}

/// The value as text, for string types (REG_MULTI_SZ lines joined by spaces).
pub fn text_of(value: &RegValue) -> Option<String> {
    match value.vtype {
        RegType::REG_SZ | RegType::REG_EXPAND_SZ | RegType::REG_MULTI_SZ => {
            let wide: Vec<u16> = value
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            let s = String::from_utf16_lossy(&wide);
            Some(
                s.split('\0')
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        }
        _ => None,
    }
}

pub fn text(key: &str, name: &str) -> Option<String> {
    read(key, name).as_ref().and_then(text_of)
}

/// True when Windows refuses to change values in `key` (an `HKLM` key without
/// administrator rights).
pub fn delete_denied(key: &str) -> bool {
    KeyPath::parse(key).is_some_and(|k| {
        k.open(KEY_SET_VALUE)
            .is_err_and(|e| e.raw_os_error() == Some(5))
    })
}

/// Write the value to `file` as JSON.
pub fn save(key: &str, name: &str, file: &Path) -> Result<(), String> {
    let value = read(key, name).ok_or_else(|| format!(r"{key}\{name} no longer exists"))?;
    let saved = Saved {
        key: key.to_string(),
        name: name.to_string(),
        kind: kind_of(&value.vtype),
        data: value.bytes.iter().map(|b| format!("{b:02x}")).collect(),
    };
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create the backup: {e}"))?;
    }
    let json = serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?;
    std::fs::write(file, json).map_err(|e| format!("Could not write the backup: {e}"))
}

pub fn delete(key: &str, name: &str) -> Result<(), String> {
    let k = KeyPath::parse(key).ok_or("Invalid key path")?;
    k.open(KEY_SET_VALUE)
        .map_err(|e| format!("Could not open {key}: {e}"))?
        .delete_value(name)
        .map_err(|e| format!(r"Could not delete {key}\{name}: {e}"))
}

/// Put a saved value back. A value that exists again is left as it is.
pub fn restore(file: &Path) -> Result<(), String> {
    let raw = std::fs::read(file).map_err(|e| format!("Could not read the backup: {e}"))?;
    let saved: Saved =
        serde_json::from_slice(&raw).map_err(|e| format!("The backup is damaged: {e}"))?;
    if exists(&saved.key, &saved.name) {
        return Ok(());
    }
    let vtype = type_from(saved.kind).ok_or("The backup has an unknown value type")?;
    let bytes = (0..saved.data.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(saved.data.get(i..i + 2).unwrap_or("zz"), 16))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| "The backup is damaged")?;
    let key = KeyPath::parse(&saved.key).ok_or("The backup names an invalid key")?;
    // The key may be gone too (a Run key never is, but a vendor's own key may be).
    let (handle, _) = key
        .root_key()
        .create_subkey_with_flags(&key.sub, KEY_SET_VALUE | winreg::enums::KEY_WOW64_64KEY)
        .map_err(|e| format!("Could not open {}: {e}", saved.key))?;
    handle
        .set_raw_value(
            &saved.name,
            &RegValue {
                bytes: bytes.into(),
                vtype,
            },
        )
        .map_err(|e| format!(r"Could not restore {}\{}: {e}", saved.key, saved.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    #[test]
    fn saves_deletes_and_restores_a_value() {
        let sub = format!(r"SOFTWARE\WipeValueTest{}", std::process::id());
        let key = format!(r"HKCU\{sub}");
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(&sub)
            .unwrap();
        let name = r"C:\Program Files\Acme\acme.exe";
        k.set_value(name, &r#""C:\Program Files\Acme\acme.exe" --tray"#)
            .unwrap();
        k.set_value("n", &7u32).unwrap();

        let dir = std::env::temp_dir().join(format!("wipe-value-{}", std::process::id()));
        for (n, file) in [(name, "a.json"), ("n", "b.json")] {
            let file = dir.join(file);
            save(&key, n, &file).unwrap();
            delete(&key, n).unwrap();
            assert!(!exists(&key, n));
            restore(&file).unwrap();
            assert!(exists(&key, n));
        }
        assert_eq!(
            text(&key, name).as_deref(),
            Some(r#""C:\Program Files\Acme\acme.exe" --tray"#)
        );
        assert_eq!(k.get_value::<u32, _>("n").unwrap(), 7);

        let _ = std::fs::remove_dir_all(&dir);
        RegKey::predef(HKEY_CURRENT_USER)
            .delete_subkey_all(&sub)
            .unwrap();
    }
}
