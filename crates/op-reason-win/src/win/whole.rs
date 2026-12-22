//! The full-text window of the relay's approval window (design `2026-12-06-relay-full-command-design.md` §5): a window of
//! its own that the approval window owns, with a line above a read-only edit control that holds a command line in full.
//!
//! It opens without taking the focus, to the left of its owner ([`look::whole_place`]); a click into it activates it as
//! any window, so that the keyboard can select and copy (Ctrl+C, the edit control's own, and Ctrl+A, which it adds). Esc
//! closes it. Its caption, colors and scroll bar follow Windows' app mode, its fonts the DPI of its screen. Windows
//! keeps it above its owner and closes it with its owner; when it closes, it tells its owner ([`CLOSED`]), whose buttons
//! arm again. It keeps no key and no click of the approval window: that window still answers only a press and a release
//! on one of its buttons.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CreateFontIndirectW, CreateSolidBrush, DEFAULT_CHARSET, DeleteObject,
    FF_MODERN, FIXED_PITCH, FW_NORMAL, FillRect, GetDC, GetTextMetricsW, HBRUSH, HDC, HFONT,
    HGDIOBJ, InvalidateRect, LOGFONTW, ReleaseDC, SelectObject, SetBkColor, SetTextColor,
    TEXTMETRICW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::{SS_ENDELLIPSIS, SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::{
    EM_GETFIRSTVISIBLELINE, EM_LINESCROLL, EM_SETLIMITTEXT, EM_SETSEL, SetWindowTheme, WC_EDITW,
    WC_STATICW,
};
use windows::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CallWindowProcW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, ES_AUTOVSCROLL, ES_MULTILINE, ES_NOHIDESEL, ES_READONLY, GWLP_USERDATA,
    GWLP_WNDPROC, GetClassNameW, GetClientRect, GetParent, GetWindowLongPtrW, GetWindowRect, HMENU,
    IDC_ARROW, LoadCursorW, MINMAXINFO, NONCLIENTMETRICSW, PostMessageW, RegisterClassExW,
    SPI_GETNONCLIENTMETRICS, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_APP, WM_CHAR, WM_CLOSE, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_NCCREATE, WM_NCDESTROY, WM_SETFOCUS, WM_SETFONT,
    WM_SETTINGCHANGE, WM_SIZE, WNDCLASSEXW, WNDPROC, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
    WS_VSCROLL,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::look;
use crate::theme::Theme;
use crate::ui::Rect;

/// Posted to the owner when the window closes, with the window in `lParam` (design §5.4).
pub const CLOSED: u32 = WM_APP + 1;

const CLASS_NAME: PCWSTR = w!("op-reason-full-text");
/// The controls' IDs (the tests find the edit control by its own).
const ID_HEADER: u16 = 1;
pub(super) const ID_TEXT: u16 = 2;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(
    WS_OVERLAPPED.0
        | WS_CAPTION.0
        | WS_SYSMENU.0
        | WS_THICKFRAME.0
        | WS_MAXIMIZEBOX.0
        | WS_CLIPCHILDREN.0,
);
/// Above its owner, which is always on top.
const EX_STYLE: WINDOW_EX_STYLE = WS_EX_TOPMOST;
/// The room around the line and the text, and between them (DIPs).
const PAD: i32 = 10;
const GAP: i32 = 6;
/// The text's size (DIPs): the box's.
const TEXT_SIZE: i32 = 12;
/// The smallest window (DIPs).
const MIN_W: i32 = 320;
const MIN_H: i32 = 200;

/// What the window shows: its caption, the line above its text, and the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    pub title: String,
    pub header: String,
    pub text: String,
}

impl Content {
    /// The content for a row of the approval window: the text is built here, when the row's button is pressed
    /// ([`look::Whole::text`]).
    pub fn of(w: &look::Whole) -> Content {
        Content {
            title: w.title.clone(),
            header: w.header.clone(),
            text: w.text(),
        }
    }
}

struct State {
    owner: HWND,
    header: HWND,
    edit: HWND,
    theme: Theme,
    dpi: u32,
    /// The monospace family of the approval window's box.
    mono: PCWSTR,
    ui_font: HFONT,
    text_font: HFONT,
    background: HBRUSH,
    code_bg: HBRUSH,
    /// The height of the line above the text (pixels): its font's, which Windows' text size changes.
    header_h: i32,
}

/// Makes the fonts and brushes for the window's DPI and theme now, gives the controls the new fonts, then lets the old
/// ones go.
///
/// # Safety
///
/// `ptr` is the window's state, and no reference into it is held by the caller: the controls' messages may reach the
/// window procedure.
unsafe fn make_gdi(ptr: *mut State) {
    // SAFETY: (caller) a valid state; the reference ends before the messages.
    let (old, header, edit, ui, text) = unsafe {
        let st = &mut *ptr;
        let p =
            super::theme::configured_palette(st.theme, op_reason_core::colors::is_test_window());
        let old: [HGDIOBJ; 4] = [
            st.ui_font.into(),
            st.text_font.into(),
            st.background.into(),
            st.code_bg.into(),
        ];
        st.ui_font = ui_font(st.dpi);
        st.text_font = text_font(st.mono, st.dpi);
        st.header_h = line_height(st.ui_font).max(scale(14, st.dpi)) + scale(2, st.dpi);
        st.background = CreateSolidBrush(super::theme::colorref(p.background));
        st.code_bg = CreateSolidBrush(super::theme::colorref(p.code_bg));
        (old, st.header, st.edit, st.ui_font, st.text_font)
    };
    // SAFETY: the window's own controls; the old objects are no longer selected by them after WM_SETFONT.
    unsafe {
        for (control, font) in [(header, ui), (edit, text)] {
            if !control.is_invalid() {
                SendMessageW(
                    control,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
        }
        delete(old);
    }
}

/// Lets GDI objects go (null ones are skipped).
fn delete(objects: [HGDIOBJ; 4]) {
    for h in objects {
        if !h.is_invalid() {
            // SAFETY: objects this window made and no longer uses.
            unsafe {
                let _ = DeleteObject(h);
            }
        }
    }
}

/// Handed to the window procedure: the state, which it takes at `WM_NCCREATE` (it frees it at `WM_NCDESTROY`).
struct Init {
    state: *mut State,
    taken: bool,
}

/// Opens the window owned by `owner` (the approval window) with `content`, without activating it; `mono` is the box's
/// monospace family. `None` when it cannot be made.
pub fn open(owner: HWND, content: &Content, theme: Theme, mono: PCWSTR) -> Option<HWND> {
    register_class().ok()?;
    let screen = super::screen::of_window(owner);
    let mut or = RECT::default();
    // SAFETY: a valid window handle and an out parameter on the stack.
    unsafe { GetWindowRect(owner, &mut or) }.ok()?;
    let p = look::whole_place(
        rect_f(or),
        rect_f(screen.work),
        screen.dpi.max(1) as f32 / 96.0,
    );
    // SAFETY: a plain query.
    let hinstance = unsafe { GetModuleHandleW(None) }.ok()?;
    let state = Box::into_raw(Box::new(State {
        owner,
        header: HWND::default(),
        edit: HWND::default(),
        theme,
        dpi: screen.dpi,
        mono,
        ui_font: HFONT::default(),
        text_font: HFONT::default(),
        background: HBRUSH::default(),
        code_bg: HBRUSH::default(),
        header_h: scale(18, screen.dpi),
    }));
    let mut init = Init {
        state,
        taken: false,
    };
    // SAFETY: the class is registered; `init` outlives the call, and the window procedure takes the state from it.
    let made = unsafe {
        CreateWindowExW(
            EX_STYLE,
            CLASS_NAME,
            &HSTRING::from(content.title.as_str()),
            STYLE,
            p.left.round() as i32,
            p.top.round() as i32,
            (p.right - p.left).round() as i32,
            (p.bottom - p.top).round() as i32,
            Some(owner),
            None,
            Some(hinstance.into()),
            Some(&mut init as *mut Init as *const c_void),
        )
    };
    let hwnd = match made {
        Ok(h) => h,
        Err(_) => {
            if !init.taken {
                // SAFETY: the window procedure never saw the state.
                drop(unsafe { Box::from_raw(state) });
            }
            return None;
        }
    };
    let control = |class: PCWSTR, style: WINDOW_STYLE, id: u16| {
        // SAFETY: a child window with an empty text; its ID goes in the HMENU argument.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class,
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                Some(hwnd),
                Some(HMENU(usize::from(id) as *mut c_void)),
                Some(hinstance.into()),
                None,
            )
            .unwrap_or_default()
        }
    };
    let header = control(
        WC_STATICW,
        WINDOW_STYLE(SS_LEFT.0 | SS_NOPREFIX.0 | SS_ENDELLIPSIS.0),
        ID_HEADER,
    );
    let edit = control(
        WC_EDITW,
        WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | ES_NOHIDESEL) as u32)
            | WS_VSCROLL,
        ID_TEXT,
    );
    // SAFETY: the state lives until WM_NCDESTROY, which cannot come while this function runs; the reference ends before
    // the calls that send messages to the window.
    unsafe {
        let st = &mut *state;
        st.header = header;
        st.edit = edit;
    }
    // SAFETY: the state is valid and nothing here borrows it.
    unsafe { make_gdi(state) };
    // SAFETY: plain calls on the controls just made.
    unsafe {
        if !edit.is_invalid() {
            // the text is set with WM_SETTEXT, which the limit does not cover; no limit for what the keys could add
            SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(0)), None);
            // the edit control's own procedure goes in its user data (which a control leaves to its program), then
            // `edit_proc` takes its place: replaced with user32's `SetWindowLongPtrW` rather than comctl32's
            // `SetWindowSubclass`, so that nothing here depends on the comctl32 of a program without op-reason.exe's
            // manifest (the tests)
            let own = GetWindowLongPtrW(edit, GWLP_WNDPROC);
            SetWindowLongPtrW(edit, GWLP_USERDATA, own);
            let keys: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = edit_proc;
            SetWindowLongPtrW(edit, GWLP_WNDPROC, keys as usize as isize);
        }
    }
    scroll_bar(edit, theme);
    super::theme::caption(hwnd, theme);
    arrange(hwnd);
    set(hwnd, content, false);
    // SAFETY: shows the window without activating it, above its owner.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Some(hwnd)
}

/// Puts `content` in the window: its caption, the line above its text, and the text, scrolled to its start, or with
/// `keep_place` (the same line in the other language) at the line that was at the top.
pub fn set(hwnd: HWND, content: &Content, keep_place: bool) {
    let Some((header, edit)) = controls(hwnd) else {
        return;
    };
    // SAFETY: valid window handles; the strings outlive the calls.
    unsafe {
        let top = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, None, None)
            .0
            .max(0);
        let _ = SetWindowTextW(hwnd, &HSTRING::from(content.title.as_str()));
        let _ = SetWindowTextW(header, &HSTRING::from(content.header.as_str()));
        let _ = SetWindowTextW(edit, &HSTRING::from(content.text.as_str()));
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(0)));
        if keep_place && top > 0 {
            SendMessageW(edit, EM_LINESCROLL, Some(WPARAM(0)), Some(LPARAM(top)));
        }
    }
}

/// Closes the window.
pub fn close(hwnd: HWND) {
    // SAFETY: a window of this thread; a stale handle fails without harm.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// The line above the text and the edit control of the window (`None` when it is gone, or the handle names another
/// window now).
fn controls(hwnd: HWND) -> Option<(HWND, HWND)> {
    let mut class = [0u16; 32];
    // SAFETY: a plain query into a buffer on the stack.
    let n = unsafe { GetClassNameW(hwnd, &mut class) }.max(0) as usize;
    // SAFETY: the class name is a NUL-terminated constant.
    if class.get(..n) != Some(unsafe { CLASS_NAME.as_wide() }) {
        return None;
    }
    // SAFETY: a window of this class holds the state pointer from WM_NCCREATE until WM_NCDESTROY, and 0 otherwise.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        ptr.as_ref().map(|st| (st.header, st.edit))
    }
}

fn rect_f(r: RECT) -> Rect {
    Rect {
        left: r.left as f32,
        top: r.top as f32,
        right: r.right as f32,
        bottom: r.bottom as f32,
    }
}

fn scale(dip: i32, dpi: u32) -> i32 {
    (i64::from(dip) * i64::from(dpi) / 96) as i32
}

/// The system's message font at `dpi` (the line above the text).
fn ui_font(dpi: u32) -> HFONT {
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure's size is passed in cbSize.
    let read = unsafe {
        SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some(&mut metrics as *mut NONCLIENTMETRICSW as *mut c_void),
            0,
            dpi,
        )
    }
    .is_ok();
    let font = if read {
        metrics.lfMessageFont
    } else {
        logfont(w!("Segoe UI"), scale(12, dpi), false)
    };
    // SAFETY: a valid LOGFONTW.
    unsafe { CreateFontIndirectW(&font) }
}

/// A line's height in `font` (its cell and its leading), pixels; 0 when it cannot be measured.
fn line_height(font: HFONT) -> i32 {
    // SAFETY: the screen's DC, released before returning; the font is selected into it and back out.
    unsafe {
        let dc = GetDC(None);
        if dc.is_invalid() {
            return 0;
        }
        let old = SelectObject(dc, font.into());
        let mut tm = TEXTMETRICW::default();
        let read = GetTextMetricsW(dc, &mut tm).as_bool();
        SelectObject(dc, old);
        ReleaseDC(None, dc);
        if read {
            tm.tmHeight + tm.tmExternalLeading
        } else {
            0
        }
    }
}

/// The box's monospace family at [`TEXT_SIZE`] DIPs (the text).
fn text_font(family: PCWSTR, dpi: u32) -> HFONT {
    let font = logfont(family, scale(TEXT_SIZE, dpi), true);
    // SAFETY: a valid LOGFONTW.
    unsafe { CreateFontIndirectW(&font) }
}

/// A font `height` pixels high (the em), of `family`; `fixed`: a fixed pitch, which the font mapper keeps when the family
/// is missing.
fn logfont(family: PCWSTR, height: i32, fixed: bool) -> LOGFONTW {
    let mut font = LOGFONTW {
        lfHeight: -height.max(1),
        lfWeight: FW_NORMAL.0 as i32,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: CLEARTYPE_QUALITY,
        lfPitchAndFamily: if fixed {
            FIXED_PITCH.0 | FF_MODERN.0
        } else {
            0
        },
        ..Default::default()
    };
    // SAFETY: the families are NUL-terminated constants.
    let name = unsafe { family.as_wide() };
    for (dst, src) in font.lfFaceName.iter_mut().take(31).zip(name) {
        *dst = *src;
    }
    font
}

/// The edit control's scroll bar in the look of `theme` (the dark one is the Explorer's dark theme, Windows 10 1809 and
/// later; an older Windows keeps its own).
fn scroll_bar(edit: HWND, theme: Theme) {
    if edit.is_invalid() {
        return;
    }
    let name = match theme {
        Theme::Dark => w!("DarkMode_Explorer"),
        Theme::Light => w!("Explorer"),
    };
    // SAFETY: a valid window handle and constant strings.
    unsafe {
        let _ = SetWindowTheme(edit, name, PCWSTR::null());
    }
}

/// Places the line and the text in the client area.
fn arrange(hwnd: HWND) {
    // SAFETY: the state pointer is valid until WM_NCDESTROY; the values are read before the calls, which send messages.
    let Some((header, edit, dpi, line)) = (unsafe {
        (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State)
            .as_ref()
            .map(|st| (st.header, st.edit, st.dpi, st.header_h))
    }) else {
        return;
    };
    let mut rc = RECT::default();
    // SAFETY: valid window handle and out parameter.
    if unsafe { GetClientRect(hwnd, &mut rc) }.is_err() {
        return;
    }
    let (pad, gap) = (scale(PAD, dpi), scale(GAP, dpi));
    let w = (rc.right - 2 * pad).max(1);
    let text_top = pad + line + gap;
    // SAFETY: moves the window's own controls.
    unsafe {
        let _ = SetWindowPos(
            header,
            None,
            pad,
            pad,
            w,
            line,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = SetWindowPos(
            edit,
            None,
            pad,
            text_top,
            w,
            (rc.bottom - text_top - pad).max(1),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn register_class() -> windows::core::Result<()> {
    static DONE: OnceLock<bool> = OnceLock::new();
    if DONE.get().is_some() {
        return Ok(());
    }
    // SAFETY: registering a window class with a static name and a valid window procedure.
    unsafe {
        let hinstance = GetModuleHandleW(None)?.into();
        let (h_icon, h_icon_sm) = super::icon::class_icons(hinstance);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
            hIcon: h_icon,
            hIconSm: h_icon_sm,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            let e = windows::core::Error::from_thread();
            // another thread of the relay registered it first
            if e.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
                return Err(e);
            }
        }
    }
    let _ = DONE.set(true);
    Ok(())
}

/// The edit control's keys: Ctrl+A selects all (`TranslateMessage` makes it the character 1), Esc closes the window; the
/// rest goes to the edit control's own procedure, kept in its user data.
unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: messages of the edit control of a window of this thread; its own procedure was saved before this one
    // replaced it, and a procedure is a function pointer that is never null (0 is none).
    unsafe {
        match msg {
            WM_CHAR if wparam.0 == 1 => {
                SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                LRESULT(0)
            }
            // the Esc character after its key: no beep
            WM_CHAR if wparam.0 == 0x1B => LRESULT(0),
            WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => {
                if let Ok(top) = GetParent(hwnd) {
                    let _ = PostMessageW(Some(top), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            _ => {
                let own: WNDPROC =
                    std::mem::transmute::<isize, WNDPROC>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
                match own {
                    Some(_) => CallWindowProcW(own, hwnd, msg, wparam, lparam),
                    None => DefWindowProcW(hwnd, msg, wparam, lparam),
                }
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA holds the State pointer from WM_NCCREATE until WM_NCDESTROY; each handler takes a
    // short-lived reference that does not span calls which may re-enter this procedure.
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let init = &mut *(cs.lpCreateParams as *mut Init);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, init.state as isize);
            init.taken = true;
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        match msg {
            WM_SIZE => {
                arrange(hwnd);
                LRESULT(0)
            }
            WM_ERASEBKGND => {
                let mut rc = RECT::default();
                if GetClientRect(hwnd, &mut rc).is_ok() {
                    FillRect(HDC(wparam.0 as *mut c_void), &rc, (*ptr).background);
                }
                LRESULT(1)
            }
            // the read-only edit control and the line above it: the box's colors, and the secondary color on the
            // window's background
            WM_CTLCOLORSTATIC => {
                let st = &*ptr;
                let p = super::theme::configured_palette(
                    st.theme,
                    op_reason_core::colors::is_test_window(),
                );
                let dc = HDC(wparam.0 as *mut c_void);
                let (fg, bg, brush) = if lparam.0 == st.edit.0 as isize {
                    (p.code_text, p.code_bg, st.code_bg)
                } else {
                    (p.secondary, p.background, st.background)
                };
                SetTextColor(dc, super::theme::colorref(fg));
                SetBkColor(dc, super::theme::colorref(bg));
                LRESULT(brush.0 as isize)
            }
            WM_GETMINMAXINFO => {
                let dpi = (*ptr).dpi;
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT {
                    x: scale(MIN_W, dpi),
                    y: scale(MIN_H, dpi),
                };
                LRESULT(0)
            }
            WM_DPICHANGED => {
                (*ptr).dpi = u32::from((wparam.0 & 0xFFFF) as u16).max(1);
                make_gdi(ptr);
                let r = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                arrange(hwnd);
                LRESULT(0)
            }
            // Windows' app mode changed: the caption, the colors and the scroll bar follow
            WM_SETTINGCHANGE if super::theme::changed(lparam) => {
                let now = super::theme::current();
                let (changed, edit) = {
                    let st = &mut *ptr;
                    let changed = st.theme != now;
                    st.theme = now;
                    (changed, st.edit)
                };
                if changed {
                    make_gdi(ptr);
                    super::theme::caption(hwnd, now);
                    scroll_bar(edit, now);
                    let _ = InvalidateRect(Some(hwnd), None, true);
                    let _ = InvalidateRect(Some(edit), None, true);
                }
                LRESULT(0)
            }
            // activated by a click into it: the keys go to the text
            WM_SETFOCUS => {
                let edit = (*ptr).edit;
                if !edit.is_invalid() {
                    let _ = SetFocus(Some(edit));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            // the owner arms its buttons again, and forgets this window (design §5.4)
            WM_DESTROY => {
                let _ = PostMessageW(
                    Some((*ptr).owner),
                    CLOSED,
                    WPARAM(0),
                    LPARAM(hwnd.0 as isize),
                );
                LRESULT(0)
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let st = Box::from_raw(ptr);
                delete([
                    st.ui_font.into(),
                    st.text_font.into(),
                    st.background.into(),
                    st.code_bg.into(),
                ]);
                drop(st);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
