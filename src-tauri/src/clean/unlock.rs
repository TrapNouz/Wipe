//! Registry keys whose permissions lock out administrators.
//!
//! Some leftovers belong to SYSTEM or TrustedInstaller, so Windows refuses to back them
//! up or delete them even for an elevated Wipe. [`unlock`] turns on the privileges
//! administrators hold for exactly this (take ownership, backup, restore), makes the
//! signed-in account the owner of the key and of every key below it, and gives that
//! account, Administrators and SYSTEM full control. It is only called by the remover,
//! for a key the guard allowed, right before the key is backed up and removed.

use std::sync::Once;

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, LUID};
use windows::Win32::Security::Authorization::{SE_REGISTRY_WOW64_64KEY, SetNamedSecurityInfoW};
use windows::Win32::Security::{
    ACL, ACL_REVISION, AddAccessAllowedAceEx, AdjustTokenPrivileges, CONTAINER_INHERIT_ACE,
    CreateWellKnownSid, DACL_SECURITY_INFORMATION, GetLengthSid, GetTokenInformation,
    InitializeAcl, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSID, SE_PRIVILEGE_ENABLED, SECURITY_MAX_SID_SIZE,
    TOKEN_ACCESS_MASK, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER,
    TokenUser, WELL_KNOWN_SID_TYPE, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, w};
use winreg::enums::KEY_READ;

use super::regkey::KeyPath;
use crate::paths;

/// `KEY_ALL_ACCESS`.
const FULL_CONTROL: u32 = 0xF003F;

/// Closes a token handle when dropped.
struct Token(HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcessToken and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn token(access: u32) -> Option<Token> {
    let mut handle = HANDLE::default();
    // SAFETY: the pseudo handle of this process and an out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ACCESS_MASK(access), &mut handle) }
        .ok()
        .map(|()| Token(handle))
}

/// Turn on the take-ownership, backup and restore privileges for this process, once.
/// Without administrator rights the process does not hold them and nothing changes.
fn enable_privileges() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let Some(token) = token(TOKEN_ADJUST_PRIVILEGES.0 | TOKEN_QUERY.0) else {
            return;
        };
        for name in [
            w!("SeTakeOwnershipPrivilege"),
            w!("SeBackupPrivilege"),
            w!("SeRestorePrivilege"),
        ] {
            let mut luid = LUID::default();
            // SAFETY: a static privilege name and an out pointer.
            if unsafe { LookupPrivilegeValueW(PCWSTR::null(), name, &mut luid) }.is_err() {
                continue;
            }
            let state = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            // SAFETY: `state` is a valid TOKEN_PRIVILEGES for one privilege.
            let _ = unsafe { AdjustTokenPrivileges(token.0, false, Some(&state), 0, None, None) };
        }
    });
}

/// The signed-in account's SID, as bytes.
fn user_sid() -> Option<Vec<u8>> {
    let token = token(TOKEN_QUERY.0)?;
    let mut needed = 0u32;
    // SAFETY: the first call only asks for the size.
    let _ = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &mut needed) };
    let mut buf = vec![0u64; (needed as usize).div_ceil(8).max(1)];
    // SAFETY: `buf` holds `needed` bytes, aligned for TOKEN_USER.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )
    }
    .ok()?;
    // SAFETY: GetTokenInformation filled a TOKEN_USER whose SID points into `buf`.
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    // SAFETY: a valid SID from the token.
    let len = unsafe { GetLengthSid(sid) } as usize;
    // SAFETY: the SID is `len` bytes long and lives in `buf`.
    Some(unsafe { std::slice::from_raw_parts(sid.0.cast::<u8>(), len) }.to_vec())
}

fn well_known_sid(kind: WELL_KNOWN_SID_TYPE) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; SECURITY_MAX_SID_SIZE as usize];
    let mut size = SECURITY_MAX_SID_SIZE;
    // SAFETY: `buf` holds SECURITY_MAX_SID_SIZE bytes.
    unsafe { CreateWellKnownSid(kind, None, Some(PSID(buf.as_mut_ptr().cast())), &mut size) }
        .ok()?;
    buf.truncate(size as usize);
    Some(buf)
}

/// An ACL giving each SID full control of the key and the keys created below it.
fn full_control_acl(sids: &mut [Vec<u8>]) -> Result<Vec<u64>, String> {
    // ACL header + one ACCESS_ALLOWED_ACE (8 bytes before the SID) per SID, rounded up.
    let size = 8 + sids.iter().map(|s| 8 + s.len() + 4).sum::<usize>();
    let mut buf = vec![0u64; size.div_ceil(8)];
    let acl = buf.as_mut_ptr().cast::<ACL>();
    // SAFETY: `buf` is large enough for the ACL and its aces.
    unsafe { InitializeAcl(acl, (buf.len() * 8) as u32, ACL_REVISION) }
        .map_err(|e| format!("Could not build permissions: {}", e.message()))?;
    for sid in sids.iter_mut() {
        // SAFETY: as above; `sid` is a valid SID.
        unsafe {
            AddAccessAllowedAceEx(
                acl,
                ACL_REVISION,
                CONTAINER_INHERIT_ACE,
                FULL_CONTROL,
                PSID(sid.as_mut_ptr().cast()),
            )
        }
        .map_err(|e| format!("Could not build permissions: {}", e.message()))?;
    }
    Ok(buf)
}

/// `MACHINE\SOFTWARE\...` or `CURRENT_USER\SOFTWARE\...`, as SetNamedSecurityInfo wants.
fn object_name(key: &KeyPath) -> String {
    let root = if key.hive == "HKLM" {
        "MACHINE"
    } else {
        "CURRENT_USER"
    };
    format!("{root}\\{}", key.sub)
}

/// Make `key` and every key below it removable by this account. See the module docs.
pub fn unlock(key: &KeyPath) -> Result<(), String> {
    enable_privileges();
    let mut owner = user_sid().ok_or("Could not read the signed-in account")?;
    let mut sids = vec![owner.clone()];
    sids.extend(well_known_sid(WinBuiltinAdministratorsSid));
    sids.extend(well_known_sid(WinLocalSystemSid));
    let acl = full_control_acl(&mut sids)?;
    unlock_tree(key, &mut owner, &acl, 0)
}

fn unlock_tree(key: &KeyPath, owner: &mut [u8], acl: &[u64], depth: usize) -> Result<(), String> {
    if depth > 64 {
        return Err(format!("{} is nested too deeply", key.display()));
    }
    let name = paths::to_wide(object_name(key));
    // Ownership first: an owner may always change the permissions. Without the
    // privilege (not elevated) this fails, and the permissions step decides.
    // SAFETY: valid name, SID and ACL buffers for the duration of the calls.
    unsafe {
        let _ = SetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_REGISTRY_WOW64_64KEY,
            OWNER_SECURITY_INFORMATION,
            Some(PSID(owner.as_mut_ptr().cast())),
            None,
            None,
            None,
        );
        let set = SetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_REGISTRY_WOW64_64KEY,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(acl.as_ptr().cast::<ACL>()),
            None,
        );
        if set != ERROR_SUCCESS {
            return Err(format!(
                "Windows refused to change the permissions of {}: {}",
                key.display(),
                windows::core::Error::from(set.to_hresult()).message()
            ));
        }
    }
    let children: Vec<String> = key
        .open(KEY_READ)
        .map(|k| k.enum_keys().flatten().collect())
        .unwrap_or_default();
    for child in children {
        let child = KeyPath {
            hive: key.hive,
            sub: format!("{}\\{child}", key.sub),
        };
        unlock_tree(&child, owner, acl, depth + 1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    /// A key whose permissions lock out everyone (its owner can still change them),
    /// like a TrustedInstaller key looks to an administrator.
    #[test]
    fn unlocks_a_key_nobody_may_open() {
        let sub = format!(r"SOFTWARE\WipeUnlockTest{}", std::process::id());
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(format!(r"{sub}\Child"))
            .unwrap();
        k.set_value("v", &"x").unwrap();
        drop(k);
        let key = KeyPath::parse(&format!(r"HKCU\{sub}")).unwrap();
        let child = KeyPath::parse(&format!(r"HKCU\{sub}\Child")).unwrap();

        // An empty, protected DACL on the child: no access for anyone.
        let empty = full_control_acl(&mut []).unwrap();
        let name = paths::to_wide(object_name(&child));
        // SAFETY: valid buffers for the call.
        let set = unsafe {
            SetNamedSecurityInfoW(
                PCWSTR(name.as_ptr()),
                SE_REGISTRY_WOW64_64KEY,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(empty.as_ptr().cast::<ACL>()),
                None,
            )
        };
        assert_eq!(set, ERROR_SUCCESS);
        assert!(key.locked(), "the child should be locked");

        unlock(&key).unwrap();
        assert!(!key.locked());
        key.delete_tree().unwrap();
        assert!(!key.exists());
    }
}
