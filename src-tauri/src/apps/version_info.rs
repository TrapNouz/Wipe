//! Company, product and version strings from an executable's version resource.

use std::ffi::c_void;
use std::path::Path;

use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::core::{HSTRING, PCWSTR};

use crate::paths;

#[derive(Debug, Default, Clone)]
pub struct VersionInfo {
    pub company: Option<String>,
    pub version: Option<String>,
}

pub fn read(path: &Path) -> Option<VersionInfo> {
    let wide = paths::to_wide(path);
    let file = PCWSTR(wide.as_ptr());
    // SAFETY: `wide` is null-terminated and outlives the calls; `buf` is sized by the API.
    unsafe {
        let size = GetFileVersionInfoSizeW(file, None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(file, None, size, buf.as_mut_ptr().cast()).ok()?;
        let block = buf.as_ptr().cast::<c_void>();

        let lang = query(block, r"\VarFileInfo\Translation")
            .filter(|(_, len)| *len >= 4)
            .map(|(ptr, _)| {
                let pair = ptr.cast::<u16>();
                let lang = std::ptr::read_unaligned(pair);
                let codepage = std::ptr::read_unaligned(pair.add(1));
                format!("{lang:04x}{codepage:04x}")
            })
            .unwrap_or_else(|| "040904b0".to_string());

        let string = |field: &str| -> Option<String> {
            let (ptr, len) = query(block, &format!(r"\StringFileInfo\{lang}\{field}"))?;
            let chars = std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize);
            let value = String::from_utf16_lossy(chars)
                .trim_end_matches('\0')
                .trim()
                .to_string();
            (!value.is_empty()).then_some(value)
        };

        Some(VersionInfo {
            company: string("CompanyName"),
            version: string("ProductVersion").or_else(|| string("FileVersion")),
        })
    }
}

/// # Safety
/// `block` must point at a version-info buffer filled by GetFileVersionInfoW.
unsafe fn query(block: *const c_void, sub_block: &str) -> Option<(*mut c_void, u32)> {
    let mut ptr: *mut c_void = std::ptr::null_mut();
    let mut len = 0u32;
    let sub = HSTRING::from(sub_block);
    // SAFETY: guaranteed by the caller; out-pointers are valid locals.
    let ok = unsafe { VerQueryValueW(block, &sub, &mut ptr, &mut len) }.as_bool();
    (ok && !ptr.is_null() && len > 0).then_some((ptr, len))
}
