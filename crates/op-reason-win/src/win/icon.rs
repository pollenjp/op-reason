//! Loads the embedded application icon (`assets/icon.ico`, resource ID [`crate::manifest::APP_ICON_ID`]) for window
//! classes (`hIcon` / `hIconSm`) and the SSH relay's notification-area tray icon.

use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    HICON, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SYSTEM_METRICS_INDEX,
};
use windows::core::PCWSTR;

use crate::manifest::APP_ICON_ID;

/// Loads the embedded application icon at `cx` × `cy` pixels as a shared handle (`LR_SHARED`).
///
/// Because `LR_SHARED` is set, Windows owns the handle for the lifetime of the module and callers must not pass it to
/// `DestroyIcon`. Returns `None` when the current binary does not embed the icon resource (for example, test
/// harnesses).
pub fn load_sized(instance: HINSTANCE, cx: i32, cy: i32) -> Option<HICON> {
    // SAFETY: `APP_ICON_ID` is an integer resource identifier (`MAKEINTRESOURCEW(APP_ICON_ID)`), and `LR_SHARED`
    // returns a module-owned shared icon handle without allocating per-call resources.
    let handle = unsafe {
        LoadImageW(
            Some(instance),
            PCWSTR(usize::from(APP_ICON_ID) as *const u16),
            IMAGE_ICON,
            cx,
            cy,
            LR_SHARED,
        )
    }
    .ok()?;
    if handle.is_invalid() || handle.0.is_null() {
        None
    } else {
        Some(HICON(handle.0))
    }
}

fn metric(index: SYSTEM_METRICS_INDEX, dpi: u32, floor: i32) -> i32 {
    // SAFETY: `GetSystemMetricsForDpi` is a pure query for the given DPI.
    unsafe { GetSystemMetricsForDpi(index, dpi) }.max(floor)
}

/// Loads the standard large application icon (`SM_CXICON` × `SM_CYICON` for system DPI), for `WNDCLASSEXW::hIcon`.
pub fn load_large(instance: HINSTANCE) -> Option<HICON> {
    // SAFETY: `GetDpiForSystem` takes no arguments and has no preconditions.
    let dpi = unsafe { GetDpiForSystem() };
    let cx = metric(SM_CXICON, dpi, 32);
    let cy = metric(SM_CYICON, dpi, 32);
    load_sized(instance, cx, cy)
}

/// Loads the standard small application icon (`SM_CXSMICON` × `SM_CYSMICON` for system DPI), for `WNDCLASSEXW::hIconSm`
/// and the notification-area tray icon.
pub fn load_small(instance: HINSTANCE) -> Option<HICON> {
    // SAFETY: `GetDpiForSystem` takes no arguments and has no preconditions.
    let dpi = unsafe { GetDpiForSystem() };
    let cx = metric(SM_CXSMICON, dpi, 16);
    let cy = metric(SM_CYSMICON, dpi, 16);
    load_sized(instance, cx, cy)
}

/// Loads the `(hIcon, hIconSm)` pair for a `WNDCLASSEXW`, falling back to null handles if the resource is absent.
pub fn class_icons(instance: HINSTANCE) -> (HICON, HICON) {
    (
        load_large(instance).unwrap_or_default(),
        load_small(instance).unwrap_or_default(),
    )
}
