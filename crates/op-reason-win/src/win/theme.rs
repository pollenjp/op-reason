//! Windows' app mode, resolved user palettes, and the frame of a window in the look: the caption shows the window's
//! title without a placeholder icon, takes `header_bg` as its Windows 11 caption color, matches dark/light caption
//! text to `header_bg`'s luminance, and uses rounded corners. Every DWM call ignores errors on older Windows.

use std::ffi::c_void;

use op_reason_core::colors;
use op_reason_core::settings;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Controls::{
    SetWindowThemeAttribute, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWICON,
};
use windows::core::{BOOL, PCWSTR, w};

use super::app;
use crate::theme::{self, Palette, Rgb, Theme};

/// Windows' app mode now (`AppsUseLightTheme`; light when it cannot be read).
pub fn current() -> Theme {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: a DWORD out parameter with its size; the names are NUL-terminated constants.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    Theme::from_apps_use_light_theme(read.is_ok().then_some(value))
}

/// Reads `settings.json` fresh and resolves the effective palette for `(theme, test_mode)`.
pub fn configured_palette(theme: Theme, test_mode: bool) -> Palette {
    configured_palette_for(theme, test_mode, false)
}

/// Reads `settings.json` fresh and resolves the effective palette for `(theme, test_mode, pre_stage)`.
pub fn configured_palette_for(theme: Theme, test_mode: bool, pre_stage: bool) -> Palette {
    let text = app::settings_file()
        .and_then(|f| std::fs::read(f).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned());
    let values = settings::values(text.as_deref());
    theme::resolve_for_window(theme, test_mode, pre_stage, &values.colors)
}

/// A color as Windows' COLORREF (`0x00BBGGRR`).
pub fn colorref(c: Rgb) -> COLORREF {
    COLORREF(u32::from(c.0) | (u32::from(c.1) << 8) | (u32::from(c.2) << 16))
}

/// Puts the frame of `hwnd` in the look of `palette`: caption colored with `header_bg` and showing its title text
/// (`op-reason — <title>` / `[TEST] op-reason — <title>`), without the placeholder window icon. Failures are ignored.
pub fn frame_palette(hwnd: HWND, palette: &Palette) {
    caption_color(hwnd, palette.header_bg);
    let options = WTA_OPTIONS {
        dwFlags: WTNCA_NODRAWICON,
        dwMask: WTNCA_NODRAWICON,
    };
    // SAFETY: the value lives across the call, with its size.
    unsafe {
        let _ = SetWindowThemeAttribute(
            hwnd,
            WTA_NONCLIENT,
            &options as *const WTA_OPTIONS as *const c_void,
            size_of::<WTA_OPTIONS>() as u32,
        );
    }
}

/// The caption of `hwnd` in the look of `theme`, using the configured palette's `header_bg`.
pub fn caption(hwnd: HWND, theme: Theme) {
    let p = configured_palette(theme, colors::is_test_window());
    caption_color(hwnd, p.header_bg);
}

/// Applies DWM caption color, dark-mode text matching `bg`'s luminance, and rounded corners. Failures are ignored.
pub fn caption_color(hwnd: HWND, bg: Rgb) {
    let dark = BOOL::from(bg.is_dark());
    let caption = colorref(bg);
    let corners = DWMWCP_ROUND;
    // SAFETY: each value lives across its call, with its size.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const BOOL as *const c_void,
            size_of::<BOOL>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &caption as *const COLORREF as *const c_void,
            size_of::<COLORREF>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corners as *const _ as *const c_void,
            size_of_val(&corners) as u32,
        );
    }
}

/// The frame's border in `color` (Windows 11; the window lit up because 1Password's prompt did not come), or Windows'
/// own border with `None`. Failures are ignored.
pub fn border(hwnd: HWND, color: Option<Rgb>) {
    let value = color.map_or(COLORREF(DWMWA_COLOR_DEFAULT), colorref);
    // SAFETY: the value lives across the call, with its size.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &value as *const COLORREF as *const c_void,
            size_of::<COLORREF>() as u32,
        );
    }
}

/// Whether a `WM_SETTINGCHANGE` says that the app mode may have changed: its `lParam` names `ImmersiveColorSet`.
pub fn changed(lparam: LPARAM) -> bool {
    if lparam.0 == 0 {
        return false;
    }
    let name: Vec<u16> = "ImmersiveColorSet".encode_utf16().collect();
    // SAFETY: Windows passes a NUL-terminated string in lParam of this message; it is read up to the NUL, never past
    // the length of the name and its NUL.
    unsafe {
        let s = PCWSTR(lparam.0 as *const u16);
        for (i, want) in name.iter().enumerate() {
            if *s.0.add(i) != *want {
                return false;
            }
        }
        *s.0.add(name.len()) == 0
    }
}
