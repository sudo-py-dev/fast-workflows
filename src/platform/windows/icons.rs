//! Shell icons as RGBA pixels.

use crate::icons::{self, Source};
use crate::store::Kind;
use std::ffi::c_void;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{
    ExtractIconExW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
    SHGetFileInfoW,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::PCWSTR;

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        // The icon was created for this call and is owned by this guard.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // GetIconInfo created this bitmap for the caller to delete.
            let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
        }
    }
}

struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // Balanced with the successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// The icon of an `.exe`, or the shell icon for a file or folder type.
///
/// Programs use the icon resources inside the executable. Files and folders use
/// `SHGFI_USEFILEATTRIBUTES`, which picks the icon by type without opening the file, so
/// no icon handler runs on its contents.
pub fn icon(kind: Kind, target: &str) -> Option<Source> {
    // SHGetFileInfoW requires COM on the calling thread.
    let _apartment = Apartment(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
    let path: Vec<u16> = target.encode_utf16().chain([0]).collect();
    let handle = match kind {
        Kind::Program => {
            let mut large = HICON::default();
            // Reads the first large icon resource from the file without running it.
            let count =
                unsafe { ExtractIconExW(PCWSTR(path.as_ptr()), 0, Some(&mut large), None, 1) };
            if count == 0 || large.is_invalid() {
                return None;
            }
            large
        }
        Kind::File | Kind::Folder => {
            let attributes = if kind == Kind::Folder {
                FILE_ATTRIBUTE_DIRECTORY
            } else {
                FILE_ATTRIBUTE_NORMAL
            };
            let mut info = SHFILEINFOW::default();
            // The output struct and its size describe valid writable storage.
            let found = unsafe {
                SHGetFileInfoW(
                    PCWSTR(path.as_ptr()),
                    attributes,
                    Some(&mut info),
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
                )
            };
            if found == 0 || info.hIcon.is_invalid() {
                return None;
            }
            info.hIcon
        }
        Kind::Link => return None,
    };
    pixels(&Icon(handle))
}

fn pixels(icon: &Icon) -> Option<Source> {
    let mut info = ICONINFO::default();
    // The icon handle is valid for the lifetime of the guard.
    unsafe { GetIconInfo(icon.0, &mut info) }.ok()?;
    let color = Bitmap(info.hbmColor);
    let _mask = Bitmap(info.hbmMask);
    if color.0.is_invalid() {
        return None;
    }
    let mut bitmap = BITMAP::default();
    // The output pointer and size describe one BITMAP.
    let read = unsafe {
        GetObjectW(
            HGDIOBJ(color.0.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bitmap as *mut BITMAP).cast::<c_void>()),
        )
    };
    let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
    if read == 0 || !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return None;
    }
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // A negative height asks for top-down rows.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    // The buffer holds exactly `height` rows of 32-bit pixels for the header above.
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            color.0,
            0,
            height as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        lines
    };
    if lines == 0 {
        return None;
    }
    // Icons without an alpha channel are fully opaque.
    let opaque = bgra.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0);
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        if opaque {
            pixel[3] = 255;
        }
    }
    Some(icons::from_rgba(width as u32, height as u32, bgra))
}
