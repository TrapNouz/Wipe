//! App icons as data URLs: extracted from executables, read from .ico files, or Store logos.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::SHDefExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::PCWSTR;

use super::model::{IconSource, InstalledApp};
use super::portable::pick_main_exe;
use crate::paths;

const ICON_SIZE: u32 = 64;
const MAX_IMAGE_BYTES: u64 = 2 * 1024 * 1024;

/// Find the best icon for an app: its DisplayIcon or logo, the MSI's cached icon, or
/// the main executable in its folder.
pub fn resolve_source(app: &InstalledApp) -> Option<IconSource> {
    match &app.icon_source {
        Some(IconSource::Image(path)) => {
            if let Some(found) = resolve_scaled(path) {
                return Some(IconSource::Image(found));
            }
        }
        Some(src @ IconSource::File { path, .. }) if path.is_file() => return Some(src.clone()),
        _ => {}
    }
    if let (Some(code), Some(windows)) = (&app.product_code, std::env::var_os("SystemRoot")) {
        let cached = PathBuf::from(windows).join("Installer").join(code);
        if let Ok(entries) = std::fs::read_dir(cached) {
            for entry in entries.flatten() {
                let path = entry.path();
                let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
                if matches!(ext.as_deref(), Some("ico" | "exe")) {
                    return Some(IconSource::File { path, index: 0 });
                }
            }
        }
    }
    let location = app.install_location.as_deref()?;
    if paths::is_too_broad(location, &paths::broad_folders()) || !location.is_dir() {
        return None;
    }
    pick_main_exe(location, &app.name, 2).map(|path| IconSource::File { path, index: 0 })
}

/// Render an icon source as a `data:` URL.
pub fn render(src: &IconSource) -> Option<String> {
    match src {
        IconSource::Image(path) => image_data_url(path),
        IconSource::File { path, index } => {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            match ext.as_str() {
                "ico" | "png" => image_data_url(path),
                _ => extract_png(path, *index)
                    .map(|png| format!("data:image/png;base64,{}", STANDARD.encode(png))),
            }
        }
    }
}

fn image_data_url(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "ico" => "image/x-icon",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "image/png",
    };
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

/// Store manifests name `Assets\StoreLogo.png`, but the file on disk is usually a
/// scaled variant such as `StoreLogo.scale-200.png`. Pick the best one.
pub fn resolve_scaled(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    let dir = path.parent()?;
    let stem = path.file_stem()?.to_string_lossy().to_lowercase();
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let prefix = format!("{stem}.");
    let suffix = format!(".{ext}");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            (name.starts_with(&prefix) && name.ends_with(&suffix))
                .then(|| (rank_variant(&name), e.path()))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, p)| p)
}

pub fn rank_variant(name: &str) -> i32 {
    let mut rank = 10;
    for (marker, score) in [
        ("scale-200", 100),
        ("targetsize-64", 95),
        ("scale-150", 90),
        ("targetsize-48", 85),
        ("scale-100", 80),
        ("targetsize-32", 60),
    ] {
        if name.contains(marker) {
            rank = score;
            break;
        }
    }
    if name.contains("contrast-") {
        rank -= 70;
    }
    if name.contains("altform-unplated") {
        rank += 5;
    }
    rank
}

/// Extract icon `index` from an .exe/.dll as PNG bytes.
fn extract_png(path: &Path, index: i32) -> Option<Vec<u8>> {
    let wide = paths::to_wide(path);
    let mut icon = HICON::default();
    // SAFETY: COM init is per thread and may already be done (S_FALSE); `wide` is
    // null-terminated; `icon` is a valid out-pointer and destroyed below.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        SHDefExtractIconW(
            PCWSTR(wide.as_ptr()),
            index,
            0,
            Some(&mut icon),
            None,
            ICON_SIZE,
        )
        .ok()
        .ok()?;
        if icon.is_invalid() {
            return None;
        }
        let png = hicon_to_png(icon);
        let _ = DestroyIcon(icon);
        png
    }
}

/// # Safety
/// `icon` must be a valid icon handle.
unsafe fn hicon_to_png(icon: HICON) -> Option<Vec<u8>> {
    let mut info = ICONINFO::default();
    // SAFETY: valid handle per the contract; bitmaps are freed before returning.
    unsafe {
        GetIconInfo(icon, &mut info).ok()?;
        let result = bitmaps_to_rgba(info.hbmColor, info.hbmMask);
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
        let (width, height, rgba) = result?;
        encode_png(width, height, &rgba)
    }
}

/// # Safety
/// Both handles must come from GetIconInfo.
unsafe fn bitmaps_to_rgba(color: HBITMAP, mask: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if color.is_invalid() {
        return None;
    }
    // SAFETY: handles are valid; buffers are sized from the bitmap dimensions.
    unsafe {
        let mut bm = BITMAP::default();
        let got = GetObjectW(
            color.into(),
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast::<c_void>()),
        );
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        let mut pixels = read_bits(color, w, h)?;

        // Icons without an alpha channel use the mask: black = opaque, white = clear.
        if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            let mask_bits = if mask.is_invalid() {
                None
            } else {
                read_bits(mask, w, h)
            };
            for (i, px) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let transparent = mask_bits.as_ref().is_some_and(|m| m[i * 4] != 0);
                px[3] = if transparent { 0 } else { 255 };
            }
        }
        // BGRA → RGBA
        for px in pixels.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        Some((w as u32, h as u32, pixels))
    }
}

/// # Safety
/// `bitmap` must be a valid bitmap handle at least `w`×`h`.
unsafe fn read_bits(bitmap: HBITMAP, w: i32, h: i32) -> Option<Vec<u8>> {
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    // SAFETY: `buf` holds w*h 32-bit pixels; the DC is deleted before returning.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            Some(buf.as_mut_ptr().cast()),
            &mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        (lines == h).then_some(buf)
    }
}

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_large_plain_logo_variants() {
        assert!(rank_variant("storelogo.scale-200.png") > rank_variant("storelogo.scale-100.png"));
        assert!(
            rank_variant("storelogo.scale-100.png")
                > rank_variant("storelogo.scale-200_contrast-black.png")
        );
    }

    #[test]
    fn extracts_an_icon_from_notepad() {
        let windows = std::env::var("SystemRoot").unwrap();
        let src = IconSource::File {
            path: PathBuf::from(windows).join("notepad.exe"),
            index: 0,
        };
        let url = render(&src).expect("notepad.exe has an icon");
        assert!(url.starts_with("data:image/png;base64,"));
    }
}
