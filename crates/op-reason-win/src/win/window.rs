//! The approval window, drawn with Direct2D and DirectWrite (design `2026-11-26-modern-window-design.md`): top right of
//! the work area, always on top, never takes the focus by itself, not in the taskbar. It draws the [`look::View`] of its
//! texts: a header with a tile, the title and the time; the reason as the largest text; chips for who and where; the
//! command in a monospace box with colored words; the references (an `op` call) or what the signature is for (the
//! relay); the seconds left to answer (the relay); a band with a picture of the screen that marks where 1Password's
//! prompt usually comes and the tray; the orange line while other op.exe run; the red footer. Its colors follow
//! Windows' app mode, dark or light ([`crate::theme`]), also when it changes while the window is open; its caption keeps
//! the close button and the window's text but draws neither ([`super::theme::frame`]).
//!
//! Its controls are the language switch `English | 日本語`, a pill at the right of the footer's row (or of the
//! countdown's row in the relay's window that asks; design `2026-11-15-language-toggle-design.md` §4): a click on the
//! other language lays the window out again in that language and hands the choice to the caller; the links of the
//! references the call reads (design `2026-11-17-refs-in-window-design.md` §4): a click opens the item in the 1Password
//! app; and, in the SSH relay's window (design `2026-11-17-ssh-relay-design.md` §6), a row of buttons at the bottom: a
//! press and a release on a button is the answer, which the owner reads with [`Window::answer`]. None of them activates
//! the window, and the window has no default button: a key typed elsewhere never reaches it.
//!
//! Only its owner brings it to the front, after the click on a button that hands an SSH request on to 1Password
//! ([`Window::come_forward`]; design `2026-11-22-front-after-allow-design.md` §5): the click lets this process set the
//! foreground window. The window then gives the front back when it closes, unless another window took it meanwhile.
//!
//! It opens on the screen of the foreground window, with that screen's DPI, and stays there ([`super::screen`]; design
//! `2026-11-18-pass-toasts-design.md` §5). It is laid out for that screen's work area: a window that would be taller
//! draws its reason smaller, then leaves the band out, then cuts the command's box (design §4.13).
//!
//! The steps in which a window's thread waits on Windows (making the window, showing it, drawing it) are noted in
//! process-wide atomics ([`busy`]), so that the SSH relay's watchdog can say where a window that does not appear waits
//! (design `2026-11-22-front-after-allow-design.md` §12). The relay's windows draw into their device context with
//! Direct2D's software renderer ([`Window::draw_without_gpu`]).

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use op_reason_core::colors;
use op_reason_core::lang::Lang;
use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_UNKNOWN, D2D1_COLOR_F,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_CAP_STYLE_FLAT, D2D1_DASH_STYLE_DASH,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_MITER, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1HwndRenderTarget, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, HDC, InvalidateRect, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, SetForegroundWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, HWND_TOPMOST, IDC_ARROW,
    LoadCursorW, MA_NOACTIVATE, MSG, PM_REMOVE, PeekMessageW, RegisterClassExW, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCCREATE, WM_NCDESTROY, WM_PAINT,
    WM_SETTINGCHANGE, WM_SIZE, WNDCLASSEXW, WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EndMenu, GetCursorPos, HTCLIENT, IDC_HAND, KillTimer, SendMessageW, SetCursor, SetTimer,
    SetWindowTextW, WM_CANCELMODE, WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_SETCURSOR,
    WM_TIMER,
};
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};
use windows_numerics::Vector2;

use super::whole;
use crate::look::{
    self, ChipKind, FactKind, Icon, Reason, RowTone, Sketch, StepState, Tone, Under, Word,
};
use crate::theme::{Palette, Rgb, Theme};
use crate::ui::{self, Both, Button, Rect, Texts};

// The frame and the margins (DIPs).
const OUTER_WIDTH: f32 = 520.0;
const PAD_LEFT: f32 = 14.0;
const PAD_RIGHT: f32 = 14.0;
/// Below the footer's row (the switch) or the buttons: the tests click 21 and 26 DIPs above the client area's bottom.
const PAD_BOTTOM: f32 = 11.0;
const SCREEN_MARGIN: f32 = 16.0;
/// Between the parts of the window.
const SECTION_GAP: f32 = 14.0;
// The header: its band, badges, tile, and accordion toggle chevron.
const HDR_PAD_Y: f32 = 10.0;
const HDR_COLLAPSED_PAD_Y: f32 = 13.0;
const TILE: f32 = 28.0;
const TILE_RADIUS: f32 = 7.0;
const TILE_GAP: f32 = 10.0;
const BADGE_H: f32 = 18.0;
const BADGE_PAD_X: f32 = 6.0;
const BADGE_RADIUS: f32 = 5.0;
const BADGE_GAP: f32 = 6.0;
const CHEVRON_W: f32 = 24.0;
const CHEVRON_H: f32 = 24.0;
const CHEVRON_RADIUS: f32 = 6.0;
const CHEVRON_GAP: f32 = 8.0;
const APP_BADGE: &str = "op-reason";
const TEST_BADGE: &str = "TEST";
// Font sizes (DIPs).
const TITLE_SIZE: f32 = 14.0;
const REASON_SIZE: f32 = 17.0;
/// The reason of a window that would be taller than its screen's work area.
const REASON_COMPACT_SIZE: f32 = 14.0;
const CODE_SIZE: f32 = 12.0;
const REF_SIZE: f32 = 11.0;
// The chips: their height, the room around their text, the mark before it, the gap between chips.
const CHIP_H: f32 = 24.0;
const CHIP_PAD: f32 = 9.0;
const CHIP_MARK: f32 = 16.0;
const CHIP_GAP: f32 = 6.0;
// The command's box.
const CODE_PAD_X: f32 = 10.0;
const CODE_PAD_Y: f32 = 8.0;
const CODE_RADIUS: f32 = 6.0;
/// How far the references, "and N more" and the hint are indented (after their small square).
const REF_INDENT: f32 = 14.0;
/// The column of a mark before a line (a note, the purpose, the footer's shield).
const MARK_W: f32 = 18.0;
// The band and its picture.
const BAND_PAD_X: f32 = 10.0;
const BAND_PAD_Y: f32 = 8.0;
const BAND_RADIUS: f32 = 8.0;
const SKETCH: (f32, f32) = (64.0, 46.0);
// The language switch's pill: its height, the room around each name, the gap before it.
const PILL_H: f32 = 24.0;
const PILL_PAD: f32 = 9.0;
const PILL_GAP: f32 = 12.0;
/// The bar of the seconds left to answer.
const BAR_H: f32 = 4.0;

// The relay's process tree (design `2026-11-27-relay-process-tree-design.md` §3.5): how far each level indents, the
// height of a row's line, where its text starts after its dot or elbow, the height of its pills, how far the boxes
// under the rows end before the right edge (inside the frames), and the gap between a row's parts.
const TREE_INDENT: f32 = 16.0;
const TREE_LINE: f32 = 16.0;
const TREE_TEXT: f32 = 14.0;
const TREE_PILL_H: f32 = 18.0;
const TREE_INSET: f32 = 14.0;
const TREE_GAP: f32 = 6.0;
// A batch's list (design `2026-12-06-batch-approval-design.md` §3.3): the badge of a call's number or state, the gap
// between calls, and how many lines of a command a window too tall for its screen keeps.
const STEP_BADGE: f32 = 20.0;
const STEP_GAP: f32 = 8.0;
const STEP_CODE_LINES: f32 = 2.0;
/// The width of a layout that must not wrap.
const NO_WRAP: f32 = 10_000.0;
/// How long a closing window waits for the threads that open links.
const OPENING_WAIT: Duration = Duration::from_secs(2);
// The row of buttons at the bottom (the SSH relay's window): its height, the gap above it and between buttons, the room
// around a label, the narrowest button and the corners. The tests click 20 DIPs inside the first button's left edge
// and the last button's right edge, 26 DIPs above the client area's bottom (PAD_BOTTOM and half of BUTTON_H).
const BUTTON_H: f32 = 30.0;
const BUTTON_TOP_GAP: f32 = 14.0;
const BUTTON_GAP: f32 = 8.0;
const BUTTON_PAD_X: f32 = 14.0;
const BUTTON_MIN_W: f32 = 96.0;
const BUTTON_RADIUS: f32 = 6.0;
/// Buttons take no press until this long after they appear: a click meant for the window underneath, at the moment this
/// one comes up on top, must not answer it. Again after the full-text window closes: a double click on its close button
/// must not answer either (design `2026-12-06-relay-full-command-design.md` §5.4).
const BUTTON_ARMING: Duration = Duration::from_millis(400);
// The row under a command line shown in part (design `2026-12-06-relay-full-command-design.md` §3.2): the gap above it,
// the height of its button, the room around the button's label, and the gap between the count and the button.
const WHOLE_TOP: f32 = 4.0;
const WHOLE_H: f32 = 18.0;
const WHOLE_PAD_X: f32 = 8.0;
const WHOLE_GAP: f32 = 8.0;

const CLASS_NAME: PCWSTR = w!("op-reason-approval");
/// The timer of [`Window::watch`].
const WATCH_TIMER: usize = 1;
/// The timer that redraws the countdown ([`Window::set_deadline`]).
const COUNTDOWN_TIMER: usize = 2;
const COUNTDOWN_MS: u32 = 250;
/// The timer that pulses the lit border ([`Window::set_alert`]), and the border's width. Each tick draws the whole
/// window with the software renderer: ten frames a second for a pulse a second.
const ALERT_TIMER: usize = 3;
const ALERT_MS: u32 = 100;
const ALERT_W: f32 = 2.5;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0);
const EX_STYLE: WINDOW_EX_STYLE =
    WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0);

/// A step in which the thread of a window waits on Windows ([`busy`]): the window's own, and those of the relay's
/// opening of a window around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Step {
    /// The Direct2D and DirectWrite factories.
    Factories = 1,
    /// The texts laid out, and the screen.
    Layout,
    /// `CreateWindowExW`.
    Create,
    /// `ShowWindow` and topmost.
    Show,
    /// Making the render target.
    Target,
    /// Drawing and presenting a frame.
    Draw,
    /// Writing `holder.json` (the relay).
    Holder,
    /// Starting the window's Windows notification (the relay).
    Toast,
}

impl Step {
    fn name(code: u8) -> &'static str {
        match code {
            1 => "factories",
            2 => "layout",
            3 => "create",
            4 => "show",
            5 => "target",
            6 => "draw",
            7 => "holder",
            8 => "toast",
            _ => "?",
        }
    }
}

/// When the step that runs began, in milliseconds on [`clock_ms`] (0: none runs).
static BUSY_SINCE: AtomicU64 = AtomicU64::new(0);
static BUSY_STEP: AtomicU8 = AtomicU8::new(0);

/// Milliseconds since the first window step of this process (at least 1).
pub fn clock_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// The window step that runs now: when it began ([`clock_ms`]) and its name.
pub fn busy() -> Option<(u64, &'static str)> {
    let since = BUSY_SINCE.load(Ordering::SeqCst);
    (since != 0).then(|| (since, Step::name(BUSY_STEP.load(Ordering::SeqCst))))
}

/// A step running; when dropped, the step that ran before it (if any) is the one that runs again. Process-wide: the
/// relay shows one window at a time.
pub(crate) struct Busy {
    before: (u64, u8),
}

impl Busy {
    pub(crate) fn enter(step: Step) -> Busy {
        let before = (
            BUSY_SINCE.load(Ordering::SeqCst),
            BUSY_STEP.load(Ordering::SeqCst),
        );
        let busy = Busy { before };
        busy.next(step);
        busy
    }

    /// The next step of the same run (its clock starts again).
    pub(crate) fn next(&self, step: Step) {
        BUSY_STEP.store(step as u8, Ordering::SeqCst);
        BUSY_SINCE.store(clock_ms(), Ordering::SeqCst);
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY_STEP.store(self.before.1, Ordering::SeqCst);
        BUSY_SINCE.store(self.before.0, Ordering::SeqCst);
    }
}

/// A color of Direct2D at `alpha`.
pub(super) fn color(c: Rgb, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(c.0) / 255.0,
        g: f32::from(c.1) / 255.0,
        b: f32::from(c.2) / 255.0,
        a: alpha,
    }
}

/// Formats the Win32 caption text (`op-reason — <title>`, or `[TEST] op-reason — <title>` in test mode).
pub(crate) fn caption_title(title: &str, test_mode: bool) -> String {
    if test_mode {
        format!("[TEST] op-reason — {title}")
    } else {
        format!("op-reason — {title}")
    }
}

/// A role of the palette ([`Palette`]), resolved at each draw: the theme may change while the window is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ink {
    Background,
    HeaderBg,
    Text,
    Secondary,
    Tertiary,
    Surface,
    Line,
    CodeBg,
    CodeBorder,
    CodeText,
    CodePath,
    Accent,
    OnAccent,
    Caution,
    OnCaution,
    Critical,
    Orange,
    Success,
    Claude,
    BandBg,
    BandBorder,
    BandTitle,
    BandText,
    PicScreen,
    PicFrame,
    PicTaskbar,
    PicStand,
    PicWindow,
    SwitchShown,
    AlertBg,
    Tree,
    TestPillBg,
    TestPillFg,
    AutoPillBg,
    AutoPillFg,
    AutoPillBorder,
    CalmBg,
    CalmBorder,
    CalmTitle,
    CalmText,
    CalmIcon,
    SubCardBg,
    SubCardBorder,
}

impl Ink {
    const ALL: [Ink; 43] = [
        Ink::Background,
        Ink::HeaderBg,
        Ink::Text,
        Ink::Secondary,
        Ink::Tertiary,
        Ink::Surface,
        Ink::Line,
        Ink::CodeBg,
        Ink::CodeBorder,
        Ink::CodeText,
        Ink::CodePath,
        Ink::Accent,
        Ink::OnAccent,
        Ink::Caution,
        Ink::OnCaution,
        Ink::Critical,
        Ink::Orange,
        Ink::Success,
        Ink::Claude,
        Ink::BandBg,
        Ink::BandBorder,
        Ink::BandTitle,
        Ink::BandText,
        Ink::PicScreen,
        Ink::PicFrame,
        Ink::PicTaskbar,
        Ink::PicStand,
        Ink::PicWindow,
        Ink::SwitchShown,
        Ink::AlertBg,
        Ink::Tree,
        Ink::TestPillBg,
        Ink::TestPillFg,
        Ink::AutoPillBg,
        Ink::AutoPillFg,
        Ink::AutoPillBorder,
        Ink::CalmBg,
        Ink::CalmBorder,
        Ink::CalmTitle,
        Ink::CalmText,
        Ink::CalmIcon,
        Ink::SubCardBg,
        Ink::SubCardBorder,
    ];

    fn rgb(self, p: &Palette) -> Rgb {
        match self {
            Ink::Background => p.background,
            Ink::HeaderBg => p.header_bg,
            Ink::Text => p.text,
            Ink::Secondary => p.secondary,
            Ink::Tertiary => p.tertiary,
            Ink::Surface => p.surface,
            Ink::Line => p.line,
            Ink::CodeBg => p.code_bg,
            Ink::CodeBorder => p.code_border,
            Ink::CodeText => p.code_text,
            Ink::CodePath => p.code_path,
            Ink::Accent => p.accent,
            Ink::OnAccent => p.on_accent,
            Ink::Caution => p.caution,
            Ink::OnCaution => p.on_caution,
            Ink::Critical => p.critical,
            Ink::Orange => p.orange,
            Ink::Success => p.success,
            Ink::Claude => p.claude,
            Ink::BandBg => p.band_bg,
            Ink::BandBorder => p.band_border,
            Ink::BandTitle => p.band_title,
            Ink::BandText => p.band_text,
            Ink::PicScreen => p.pic_screen,
            Ink::PicFrame => p.pic_frame,
            Ink::PicTaskbar => p.pic_taskbar,
            Ink::PicStand => p.pic_stand,
            Ink::PicWindow => p.pic_window,
            Ink::SwitchShown => p.switch_shown,
            Ink::AlertBg => p.alert_bg,
            Ink::Tree => p.tree,
            Ink::TestPillBg => p.test_pill_bg,
            Ink::TestPillFg => p.test_pill_fg,
            Ink::AutoPillBg => p.auto_pill_bg,
            Ink::AutoPillFg => p.auto_pill_fg,
            Ink::AutoPillBorder => p.auto_pill_border,
            Ink::CalmBg => p.calm_bg,
            Ink::CalmBorder => p.calm_border,
            Ink::CalmTitle => p.calm_title,
            Ink::CalmText => p.calm_text,
            Ink::CalmIcon => p.calm_icon,
            Ink::SubCardBg => p.sub_card_bg,
            Ink::SubCardBorder => p.sub_card_border,
        }
    }
}

/// A text laid out at its place (DIPs of the client area).
struct Label {
    layout: IDWriteTextLayout,
    x: f32,
    y: f32,
    h: f32,
    ink: Ink,
    /// Ranges in other inks (UTF-16 units): set as drawing effects at each draw, with that draw's brushes.
    tints: Vec<(u32, u32, Ink)>,
    /// The URL a click on its text opens (a reference of the call).
    link: Option<String>,
    /// Drawn inside this rectangle only (the command's box cut to the work area).
    clip: Option<Rect>,
}

/// A shape, drawn before the texts.
enum Part {
    /// A rectangle with round corners, filled (an ink at an opacity) and stroked (an ink and a width), dashed or not.
    Box {
        r: Rect,
        radius: f32,
        fill: Option<(Ink, f32)>,
        stroke: Option<(Ink, f32)>,
        dashed: bool,
    },
    Dot {
        cx: f32,
        cy: f32,
        r: f32,
        fill: Option<Ink>,
        stroke: Option<(Ink, f32)>,
    },
    Line {
        a: (f32, f32),
        b: (f32, f32),
        ink: Ink,
        width: f32,
    },
}

/// The language switch laid out: its two halves (English, 日本語) and their names.
struct Pill {
    rects: [Rect; 2],
    names: [Label; 2],
}

/// A button of the row: what it answers, where it is, its label.
struct ButtonAt {
    button: Button,
    /// The first button, unless it is Deny: filled with the accent color, its label bold (design
    /// `2026-11-27-relay-process-tree-design.md` §4.4).
    filled: bool,
    rect: Rect,
    label: Label,
}

/// The button of a row under a command line shown in part (its count is a label of the layout): it opens the full text
/// of the view's `wholes[index]` (design `2026-12-06-relay-full-command-design.md` §3.2).
struct WholeAt {
    index: usize,
    rect: Rect,
    label: Label,
}

/// The countdown laid out: its bar, and where the line of the seconds left goes (redrawn each second).
struct CountdownAt {
    bar: Rect,
    x: f32,
    y: f32,
    w: f32,
    /// "N s left to answer" with `{0}` for N.
    template: String,
    /// What follows it: " · " and how long an answer lasts.
    rest: String,
    /// False in collapsed mode, where only the thin bottom bar is shown.
    show_text: bool,
}

/// Everything the window draws, laid out for one language.
struct Layout {
    parts: Vec<Part>,
    labels: Vec<Label>,
    pill: Option<Pill>,
    buttons: Vec<ButtonAt>,
    /// The buttons of the rows under the commands shown in part.
    wholes: Vec<WholeAt>,
    countdown: Option<CountdownAt>,
    /// The clickable accordion header band at the top of the client area.
    header: Rect,
    /// The client area's height (DIPs).
    height: f32,
    /// The height of the command's text, for cutting it when the window would be too tall.
    code_h: f32,
}

/// How much a window that would be taller than the work area gives up (design §4.13); each level includes the ones
/// before it.
#[derive(Clone, Copy, PartialEq)]
enum Fit {
    Full,
    /// The reason drawn smaller.
    SmallReason,
    /// No band.
    NoBand,
    /// The processes between the root and the client in one row (design `2026-11-27-relay-process-tree-design.md`
    /// §3.6).
    FoldTree,
    /// No tree: the command section as before it (the box, the root process and the rest of its line, the ssh
    /// command's small line).
    NoTree,
    /// The command's text cut to this height.
    CutCode(f32),
}

impl Fit {
    fn small_reason(self) -> bool {
        self != Fit::Full
    }

    fn no_band(self) -> bool {
        matches!(
            self,
            Fit::NoBand | Fit::FoldTree | Fit::NoTree | Fit::CutCode(_)
        )
    }

    fn fold_tree(self) -> bool {
        self == Fit::FoldTree
    }

    fn no_tree(self) -> bool {
        matches!(self, Fit::NoTree | Fit::CutCode(_))
    }
}

/// What the left button went down on: the accordion header, a language of the switch, a link (its label), a button,
/// or the button of a row under a command shown in part.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Header,
    Switch(Lang),
    Link(usize),
    Button(usize),
    Whole(usize),
}

/// The text formats, kept to lay the window out again (another language, the orange line).
struct Fonts {
    dw: IDWriteFactory,
    title: IDWriteTextFormat,
    reason: IDWriteTextFormat,
    reason_small: IDWriteTextFormat,
    f12: IDWriteTextFormat,
    f12b: IDWriteTextFormat,
    f11: IDWriteTextFormat,
    f11b: IDWriteTextFormat,
    f10: IDWriteTextFormat,
    f10b: IDWriteTextFormat,
    m12: IDWriteTextFormat,
    m11: IDWriteTextFormat,
    m10: IDWriteTextFormat,
}

impl Fonts {
    fn new(dw: IDWriteFactory) -> Result<Fonts> {
        let loc = locale();
        let mono = mono_family(&dw);
        let normal = DWRITE_FONT_WEIGHT_NORMAL;
        let bold = DWRITE_FONT_WEIGHT_BOLD;
        Ok(Fonts {
            title: format(&dw, bold, TITLE_SIZE, &loc)?,
            reason: format(&dw, bold, REASON_SIZE, &loc)?,
            reason_small: format(&dw, bold, REASON_COMPACT_SIZE, &loc)?,
            f12: format(&dw, normal, 12.0, &loc)?,
            f12b: format(&dw, bold, 12.0, &loc)?,
            f11: format(&dw, normal, 11.0, &loc)?,
            f11b: format(&dw, bold, 11.0, &loc)?,
            f10: format(&dw, normal, 10.0, &loc)?,
            f10b: format(&dw, bold, 10.0, &loc)?,
            m12: format_in(&dw, mono, normal, CODE_SIZE, &loc)?,
            m11: format_in(&dw, mono, normal, REF_SIZE, &loc)?,
            m10: format_in(&dw, mono, normal, 10.0, &loc)?,
            dw,
        })
    }

    /// A text laid out in `fmt`, wrapped at `max_w`: the layout, its width and height.
    fn text(
        &self,
        fmt: &IDWriteTextFormat,
        s: &str,
        max_w: f32,
    ) -> Result<(IDWriteTextLayout, f32, f32)> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: DirectWrite copies the text; the out parameter lives on the stack.
        unsafe {
            let layout = self
                .dw
                .CreateTextLayout(&wide, fmt, max_w.max(1.0), f32::MAX)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            Ok((layout, m.widthIncludingTrailingWhitespace, m.height))
        }
    }

    /// [`Fonts::text`] no taller than `max_h`, its last line ending with `…` when it is cut.
    fn cut_text(
        &self,
        fmt: &IDWriteTextFormat,
        s: &str,
        max_w: f32,
        max_h: f32,
    ) -> Result<(IDWriteTextLayout, f32, f32)> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: DirectWrite copies the text; the trimming sign is made for this format; out parameters on the stack.
        unsafe {
            let layout = self
                .dw
                .CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0))?;
            let sign = self.dw.CreateEllipsisTrimmingSign(fmt)?;
            layout.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                },
                &sign,
            )?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            Ok((
                layout,
                m.widthIncludingTrailingWhitespace,
                m.height.min(max_h),
            ))
        }
    }
}

/// Lays a window's view out ([`look::View`], design §4.2, §4.3).
struct Builder<'a> {
    f: &'a Fonts,
    parts: Vec<Part>,
    labels: Vec<Label>,
    wholes: Vec<WholeAt>,
    /// The text area: from `PAD_LEFT`, this wide.
    width: f32,
}

impl Builder<'_> {
    fn right(&self) -> f32 {
        PAD_LEFT + self.width
    }

    /// Lays a text out and puts it at (`x`, `y`); returns its index, width and height.
    fn label(
        &mut self,
        fmt: &IDWriteTextFormat,
        s: &str,
        (x, y): (f32, f32),
        max_w: f32,
        ink: Ink,
    ) -> Result<(usize, f32, f32)> {
        let (layout, w, h) = self.f.text(fmt, s, max_w)?;
        self.labels.push(Label {
            layout,
            x,
            y,
            h,
            ink,
            tints: Vec::new(),
            link: None,
            clip: None,
        });
        Ok((self.labels.len() - 1, w, h))
    }

    /// A text with marked words ([`look::marked`]): the accent and the caution color.
    fn marked(
        &mut self,
        fmt: &IDWriteTextFormat,
        s: &str,
        at: (f32, f32),
        max_w: f32,
        ink: Ink,
    ) -> Result<f32> {
        let m = look::marked(s);
        let (i, _, h) = self.label(fmt, &m.text, at, max_w, ink)?;
        self.labels[i].tints = m
            .spans
            .iter()
            .map(|(start, len, tone)| {
                let ink = match tone {
                    Tone::Accent => Ink::Accent,
                    Tone::Caution => Ink::Caution,
                    Tone::Plain => ink,
                };
                (*start, *len, ink)
            })
            .collect();
        Ok(h)
    }

    /// Draws one target-item or `op://` reference row (leading 6×6 square + `&fonts.m11` layout): clickable links are
    /// underlined in `Ink::Accent`, plain lines stay `Ink::Text`, and a trailing caution suffix (such as
    /// `"— not found"` / `"— 見つかりません"`) is emphasized bold in `Ink::Caution` with a matching `Ink::Caution`
    /// square (re-measuring layout height after applying bold so wrapped lines never overlap). When `faint` is true
    /// (`StepState::NotRun`), the whole row dims to `Ink::Tertiary`. Returns the laid-out text height.
    fn link_row(
        &mut self,
        item: &look::StepLink,
        (x, y): (f32, f32),
        text_w: f32,
        faint: bool,
    ) -> Result<f32> {
        let fonts = self.f;
        let ink = if faint {
            Ink::Tertiary
        } else if item.url.is_some() {
            Ink::Accent
        } else {
            Ink::Text
        };
        let (layout, _, mut h) = fonts.text(&fonts.m11, &item.text, text_w)?;
        let mut tints = Vec::new();
        let caution = if item.url.is_none() {
            item.caution_utf16_range()
        } else {
            None
        };
        if item.url.is_some() {
            let length = item.text.encode_utf16().count() as u32;
            // SAFETY: a valid layout; the range is its whole text.
            unsafe {
                layout.SetUnderline(
                    true,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length,
                    },
                )?;
            }
        } else if !faint && let Some((start, length)) = caution {
            // SAFETY: a valid layout; `(start, length)` is an exact UTF-16 suffix of `item.text`.
            unsafe {
                layout.SetFontWeight(
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_RANGE {
                        startPosition: start,
                        length,
                    },
                )?;
                let mut m = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut m)?;
                h = m.height;
            }
            tints.push((start, length, Ink::Caution));
        }
        self.labels.push(Label {
            layout,
            x: x + REF_INDENT,
            y,
            h,
            ink,
            tints,
            link: item.url.clone(),
            clip: None,
        });
        let line = h.min(REF_SIZE * 1.4);
        let sq_ink = if faint {
            Ink::Tertiary
        } else if caution.is_some() {
            Ink::Caution
        } else {
            Ink::CodePath
        };
        self.rect(
            rect(x + 2.0, y + (line - 6.0) / 2.0, 6.0, 6.0),
            1.5,
            Some((sq_ink, 1.0)),
            None,
        );
        Ok(h)
    }

    fn rect(&mut self, r: Rect, radius: f32, fill: Option<(Ink, f32)>, stroke: Option<(Ink, f32)>) {
        self.parts.push(Part::Box {
            r,
            radius,
            fill,
            stroke,
            dashed: false,
        });
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), ink: Ink, width: f32) {
        self.parts.push(Part::Line { a, b, ink, width });
    }

    /// The command in its box with colored words (design §4.6), its top left at (`x`, `y`), `w` wide, cut to the height
    /// that `fit` keeps. Returns the box's height and the command's.
    fn code_box(&mut self, code: &str, at: (f32, f32), w: f32, fit: Fit) -> Result<(f32, f32)> {
        let fonts = self.f;
        self.code_box_with(code, at, w, fit, &fonts.m12, false)
    }

    /// [`Builder::code_box`] in the format `fmt`; `faint` draws the command in the tertiary color, without colored words
    /// (a call of a batch that did not run).
    fn code_box_with(
        &mut self,
        code: &str,
        at: (f32, f32),
        w: f32,
        fit: Fit,
        fmt: &IDWriteTextFormat,
        faint: bool,
    ) -> Result<(f32, f32)> {
        self.code_box_styled(code, at, w, fit, fmt, faint, (Ink::CodeBorder, 1.0))
    }

    /// [`Builder::code_box_with`] with an explicit `(border_ink, border_width)` stroke.
    #[allow(clippy::too_many_arguments)]
    fn code_box_styled(
        &mut self,
        code: &str,
        (x, y): (f32, f32),
        w: f32,
        fit: Fit,
        fmt: &IDWriteTextFormat,
        faint: bool,
        border: (Ink, f32),
    ) -> Result<(f32, f32)> {
        let fonts = self.f;
        let inner_w = w - 2.0 * CODE_PAD_X;
        let (layout, _, code_h) = match fit {
            Fit::CutCode(keep) => fonts.cut_text(fmt, code, inner_w, keep)?,
            _ => fonts.text(fmt, code, inner_w)?,
        };
        let mut tints = Vec::new();
        let words = if faint {
            Vec::new()
        } else {
            look::color_words(code)
        };
        for (start, len, word) in words {
            match word {
                Word::Program => {
                    // SAFETY: a valid layout; the range is inside its text.
                    unsafe {
                        layout.SetFontWeight(
                            DWRITE_FONT_WEIGHT_BOLD,
                            DWRITE_TEXT_RANGE {
                                startPosition: start,
                                length: len,
                            },
                        )?;
                    }
                    tints.push((start, len, Ink::Accent));
                }
                Word::Path => tints.push((start, len, Ink::CodePath)),
                Word::Plain => {}
            }
        }
        let box_h = code_h + 2.0 * CODE_PAD_Y;
        self.rect(
            rect(x, y, w, box_h),
            CODE_RADIUS,
            Some((Ink::CodeBg, 1.0)),
            Some(border),
        );
        self.labels.push(Label {
            layout,
            x: x + CODE_PAD_X,
            y: y + CODE_PAD_Y,
            h: code_h,
            ink: if faint { Ink::Tertiary } else { Ink::CodeText },
            tints,
            link: None,
            clip: matches!(fit, Fit::CutCode(_)).then(|| rect(x, y, w, box_h)),
        });
        Ok((box_h, code_h))
    }

    /// Top reassurance banner of the automatic pre-stage metadata lookup window: emerald/teal background and border,
    /// shield-with-check icon on the left, and three check-marked points with bold lead phrases.
    fn calm_banner(&mut self, calm: &[look::CalmPoint], y: f32) -> Result<f32> {
        let fonts = self.f;
        let x0 = PAD_LEFT;
        let width = self.width;
        let right = self.right();
        let pad_x = 10.0;
        let pad_y = 9.0;
        let shield_w = 20.0;
        let shield_gap = 10.0;
        let check_indent = 14.0;
        let row_gap = 4.0;

        let bg_idx = self.parts.len();
        self.rect(
            rect(x0, y, width, 0.0),
            BAND_RADIUS,
            Some((Ink::CalmBg, 1.0)),
            Some((Ink::CalmBorder, 1.2)),
        );

        let lx = x0 + pad_x + shield_w + shield_gap;
        let tx = lx + check_indent;
        let tw = (right - pad_x - tx).max(80.0);
        let mut cur_y = y + pad_y;
        for pt in calm {
            let (full, lead_u16) = pt.text_and_lead_utf16();
            let (layout, _, h) = fonts.text(&fonts.f11, &full, tw)?;
            if lead_u16 > 0 {
                // SAFETY: `lead_u16` is the exact UTF-16 length of `pt.lead`, which is a prefix of `full`.
                unsafe {
                    layout.SetFontWeight(
                        DWRITE_FONT_WEIGHT_BOLD,
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: lead_u16,
                        },
                    )?;
                }
            }
            let cy = cur_y + h.min(16.0) / 2.0;
            self.line(
                (lx + 0.5, cy + 0.2),
                (lx + 3.2, cy + 2.9),
                Ink::CalmIcon,
                1.7,
            );
            self.line(
                (lx + 3.2, cy + 2.9),
                (lx + 8.5, cy - 2.6),
                Ink::CalmIcon,
                1.7,
            );
            self.labels.push(Label {
                layout,
                x: tx,
                y: cur_y,
                h,
                ink: Ink::CalmText,
                tints: if lead_u16 > 0 {
                    vec![(0, lead_u16, Ink::CalmTitle)]
                } else {
                    Vec::new()
                },
                link: None,
                clip: None,
            });
            cur_y += h + row_gap;
        }

        let inner_h = if calm.is_empty() {
            22.0
        } else {
            (cur_y - row_gap - (y + pad_y)).max(22.0)
        };
        let banner_h = inner_h + 2.0 * pad_y;
        if let Part::Box { r, .. } = &mut self.parts[bg_idx] {
            *r = rect(x0, y, width, banner_h);
        }

        // Shield with check mark vertically centered at the left of the banner (18 × 20 DIPs).
        let sx = x0 + pad_x + 1.0;
        let sy = y + (banner_h - 20.0) / 2.0;
        let shield_pts = [
            (9.0, 0.0),
            (18.0, 3.2),
            (18.0, 10.2),
            (9.0, 20.0),
            (0.0, 10.2),
            (0.0, 3.2),
            (9.0, 0.0),
        ];
        for seg in shield_pts.windows(2) {
            self.line(
                (sx + seg[0].0, sy + seg[0].1),
                (sx + seg[1].0, sy + seg[1].1),
                Ink::CalmIcon,
                1.7,
            );
        }
        self.line(
            (sx + 5.0, sy + 10.0),
            (sx + 8.0, sy + 13.0),
            Ink::CalmIcon,
            1.9,
        );
        self.line(
            (sx + 8.0, sy + 13.0),
            (sx + 13.4, sy + 7.0),
            Ink::CalmIcon,
            1.9,
        );

        Ok(y + banner_h)
    }

    /// Primary internal metadata command(s) in the automatic pre-stage window, highlighted with an accent border:
    /// full-width 12pt box when a single query runs, or numbered state badges with accent-bordered boxes when multiple
    /// queries run across accounts/vaults.
    fn pre_stage_commands(
        &mut self,
        steps: &look::Steps,
        mut y: f32,
        fit: Fit,
    ) -> Result<(f32, f32)> {
        let fonts = self.f;
        let x0 = PAD_LEFT;
        if let [only] = steps.items.as_slice() {
            let faint = only.state == StepState::NotRun;
            let box_fit = if matches!(fit, Fit::CutCode(_)) {
                Fit::CutCode(STEP_CODE_LINES * CODE_SIZE * 1.4)
            } else {
                fit
            };
            let border = if faint {
                (Ink::CodeBorder, 1.0)
            } else {
                (Ink::Accent, 1.5)
            };
            let (box_h, code_h) = self.code_box_styled(
                &only.code,
                (x0, y),
                self.width,
                box_fit,
                &fonts.m12,
                faint,
                border,
            )?;
            return Ok((y + box_h, code_h));
        }

        let right = self.right();
        let tx = x0 + STEP_BADGE + 8.0;
        let keep = Fit::CutCode(STEP_CODE_LINES * REF_SIZE * 1.4);
        let box_fit = if matches!(fit, Fit::CutCode(_)) {
            keep
        } else {
            fit
        };
        for (i, step) in steps.items.iter().enumerate() {
            let top = y;
            let (cx, cy, r) = (
                x0 + STEP_BADGE / 2.0,
                top + STEP_BADGE / 2.0,
                STEP_BADGE / 2.0 - 1.0,
            );
            let faint = step.state == StepState::NotRun;
            let (fill, stroke, number) = match step.state {
                StepState::Waiting => (None, Some((Ink::Secondary, 1.2)), Some(Ink::Secondary)),
                StepState::Running => (Some(Ink::Accent), None, Some(Ink::OnAccent)),
                StepState::Done => (None, Some((Ink::Success, 1.5)), None),
                StepState::Failed => (None, Some((Ink::Critical, 1.5)), None),
                StepState::NotRun => (None, Some((Ink::Tertiary, 1.0)), None),
            };
            self.parts.push(Part::Dot {
                cx,
                cy,
                r,
                fill,
                stroke,
            });
            match step.state {
                StepState::Done => {
                    self.line((cx - 4.5, cy), (cx - 1.5, cy + 3.5), Ink::Success, 1.8);
                    self.line(
                        (cx - 1.5, cy + 3.5),
                        (cx + 4.5, cy - 3.5),
                        Ink::Success,
                        1.8,
                    );
                }
                StepState::Failed => {
                    self.line(
                        (cx - 3.5, cy - 3.5),
                        (cx + 3.5, cy + 3.5),
                        Ink::Critical,
                        1.8,
                    );
                    self.line(
                        (cx - 3.5, cy + 3.5),
                        (cx + 3.5, cy - 3.5),
                        Ink::Critical,
                        1.8,
                    );
                }
                StepState::NotRun => self.line((cx - 4.0, cy), (cx + 4.0, cy), Ink::Tertiary, 1.5),
                StepState::Waiting | StepState::Running => {}
            }
            if let Some(ink) = number {
                let (idx, w, h) =
                    self.label(&fonts.f10b, &(i + 1).to_string(), (0.0, 0.0), NO_WRAP, ink)?;
                self.labels[idx].x = cx - w / 2.0;
                self.labels[idx].y = cy - h / 2.0;
            }
            let border = if faint {
                (Ink::CodeBorder, 1.0)
            } else {
                (Ink::Accent, 1.4)
            };
            let (box_h, _) = self.code_box_styled(
                &step.code,
                (tx, y),
                right - tx,
                box_fit,
                &fonts.m11,
                faint,
                border,
            )?;
            y = (y + box_h).max(top + STEP_BADGE) + STEP_GAP;
        }
        let end_y = if steps.items.is_empty() {
            y
        } else {
            y - STEP_GAP
        };
        Ok((end_y, 0.0))
    }

    /// Low-emphasis secondary card at the bottom of the pre-stage body: recessed background with dashed border,
    /// summarizing the main request's reason, caller/place context, and preview of the main command(s) not run yet.
    fn trigger_card(&mut self, ps: &look::PreStage, y: f32, fit: Fit) -> Result<f32> {
        let fonts = self.f;
        let x0 = PAD_LEFT;
        let width = self.width;
        let right = self.right();
        let pad_x = 10.0;
        let pad_y = 8.0;

        let bg_idx = self.parts.len();
        self.parts.push(Part::Box {
            r: rect(x0, y, width, 0.0),
            radius: 7.0,
            fill: Some((Ink::SubCardBg, 1.0)),
            stroke: Some((Ink::SubCardBorder, 1.0)),
            dashed: true,
        });

        let cx0 = x0 + pad_x;
        let cw = (right - pad_x - cx0).max(80.0);
        let mut cy = y + pad_y;

        let (_, _, head_h) =
            self.label(&fonts.f10b, &ps.trigger_head, (cx0, cy), cw, Ink::Secondary)?;
        cy += head_h + 4.0;

        let reason_max_h = if fit.small_reason() { 18.0 } else { 52.0 };
        let (rl, _, rh) = fonts.cut_text(&fonts.f11, &ps.trigger_reason, cw, reason_max_h)?;
        self.labels.push(Label {
            layout: rl,
            x: cx0,
            y: cy,
            h: rh,
            ink: Ink::Secondary,
            tints: Vec::new(),
            link: None,
            clip: Some(rect(cx0, cy, cw, reason_max_h)),
        });
        cy += rh + 3.0;

        if !ps.trigger_context.1.is_empty() {
            let dot_ink = match ps.trigger_context.0 {
                Some(ChipKind::Claude) => Ink::Claude,
                Some(ChipKind::Person) => Ink::Success,
                _ => Ink::Tertiary,
            };
            self.parts.push(Part::Dot {
                cx: cx0 + 4.0,
                cy: cy + 7.0,
                r: 3.5,
                fill: Some(dot_ink),
                stroke: None,
            });
            let ctx_max_h = if fit.small_reason() { 15.0 } else { 30.0 };
            let ctx_w = (cw - 13.0).max(60.0);
            let (cl, _, ch) =
                fonts.cut_text(&fonts.f10, &ps.trigger_context.1, ctx_w, ctx_max_h)?;
            self.labels.push(Label {
                layout: cl,
                x: cx0 + 13.0,
                y: cy,
                h: ch,
                ink: Ink::Tertiary,
                tints: Vec::new(),
                link: None,
                clip: Some(rect(cx0 + 13.0, cy, ctx_w, ctx_max_h)),
            });
            cy += ch + 5.0;
        }

        if !ps.trigger_commands.is_empty() {
            self.line((cx0, cy), (cx0 + cw, cy), Ink::SubCardBorder, 0.8);
            cy += 5.0;
            let cap = if matches!(fit, Fit::CutCode(_)) {
                3
            } else if fit.small_reason() {
                5
            } else {
                ps.trigger_commands.len()
            };
            let shown = ps.trigger_commands.len().min(cap);
            let cmd_max_h = if fit.small_reason() { 15.0 } else { 30.0 };
            let cmd_w = (cw - 10.0).max(60.0);
            for cmd in &ps.trigger_commands[..shown] {
                self.rect(
                    rect(cx0 + 1.0, cy + 4.5, 4.5, 4.5),
                    1.0,
                    Some((Ink::Tertiary, 1.0)),
                    None,
                );
                let (ml, _, mh) = fonts.cut_text(&fonts.m10, cmd, cmd_w, cmd_max_h)?;
                self.labels.push(Label {
                    layout: ml,
                    x: cx0 + 10.0,
                    y: cy,
                    h: mh,
                    ink: Ink::Secondary,
                    tints: Vec::new(),
                    link: None,
                    clip: Some(rect(cx0 + 10.0, cy, cmd_w, cmd_max_h)),
                });
                cy += mh + 2.0;
            }
            if ps.trigger_commands.len() > shown {
                let rem = (ps.trigger_commands.len() - shown).to_string();
                let more_text = ps.trigger_more.replace("{0}", &rem);
                let (_, _, mh) = self.label(
                    &fonts.f10,
                    &more_text,
                    (cx0 + 10.0, cy),
                    cmd_w,
                    Ink::Tertiary,
                )?;
                cy += mh + 2.0;
            }
            cy -= 2.0;
        }

        let card_h = (cy + pad_y - y).max(24.0);
        if let Part::Box { r, .. } = &mut self.parts[bg_idx] {
            *r = rect(x0, y, width, card_h);
        }
        Ok(y + card_h)
    }

    /// The row under a command line shown in part, from `y`, ending at `right`: the count, then the button that opens the
    /// full text of the view's `wholes[index]` (design `2026-12-06-relay-full-command-design.md` §3.2); the count alone in
    /// a window that has its answer. Returns its height.
    fn whole_row(&mut self, index: usize, w: &look::Whole, right: f32, y: f32) -> Result<f32> {
        let fonts = self.f;
        let top = y + WHOLE_TOP;
        let mut end = right;
        if let Some(button) = &w.button {
            let (layout, label_w, label_h) = fonts.text(&fonts.f10b, button, NO_WRAP)?;
            let r = rect(
                right - label_w - 2.0 * WHOLE_PAD_X,
                top,
                label_w + 2.0 * WHOLE_PAD_X,
                WHOLE_H,
            );
            end = r.left - WHOLE_GAP;
            self.wholes.push(WholeAt {
                index,
                rect: r,
                label: Label {
                    layout,
                    x: r.left + WHOLE_PAD_X,
                    y: top + (WHOLE_H - label_h) / 2.0,
                    h: label_h,
                    ink: Ink::Accent,
                    tints: Vec::new(),
                    link: None,
                    clip: None,
                },
            });
        }
        let (i, count_w, count_h) =
            self.label(&fonts.f10, &w.count, (0.0, 0.0), NO_WRAP, Ink::Tertiary)?;
        self.labels[i].x = end - count_w;
        self.labels[i].y = top + (WHOLE_H - count_h) / 2.0;
        Ok(WHOLE_TOP + WHOLE_H)
    }

    /// A batch's calls from `y` (design `2026-12-06-batch-approval-design.md` §3.3): per call its badge (the number
    /// while it waits or runs, a check, a cross or a dash), its pill and its own reason on the first line, and its
    /// command in a box. Returns where the list ends.
    fn steps(&mut self, steps: &look::Steps, mut y: f32, fit: Fit) -> Result<f32> {
        let fonts = self.f;
        let x0 = PAD_LEFT;
        let right = self.right();
        let tx = x0 + STEP_BADGE + 8.0;
        for (i, step) in steps.items.iter().enumerate() {
            let top = y;
            let (cx, cy, r) = (
                x0 + STEP_BADGE / 2.0,
                top + STEP_BADGE / 2.0,
                STEP_BADGE / 2.0 - 1.0,
            );
            let faint = step.state == StepState::NotRun;
            // the badge
            let (fill, stroke, number) = match step.state {
                StepState::Waiting => (None, Some((Ink::Secondary, 1.2)), Some(Ink::Secondary)),
                StepState::Running => (Some(Ink::Accent), None, Some(Ink::OnAccent)),
                StepState::Done => (None, Some((Ink::Success, 1.5)), None),
                StepState::Failed => (None, Some((Ink::Critical, 1.5)), None),
                StepState::NotRun => (None, Some((Ink::Tertiary, 1.0)), None),
            };
            self.parts.push(Part::Dot {
                cx,
                cy,
                r,
                fill,
                stroke,
            });
            match step.state {
                StepState::Done => {
                    self.line((cx - 4.5, cy), (cx - 1.5, cy + 3.5), Ink::Success, 1.8);
                    self.line(
                        (cx - 1.5, cy + 3.5),
                        (cx + 4.5, cy - 3.5),
                        Ink::Success,
                        1.8,
                    );
                }
                StepState::Failed => {
                    self.line(
                        (cx - 3.5, cy - 3.5),
                        (cx + 3.5, cy + 3.5),
                        Ink::Critical,
                        1.8,
                    );
                    self.line(
                        (cx - 3.5, cy + 3.5),
                        (cx + 3.5, cy - 3.5),
                        Ink::Critical,
                        1.8,
                    );
                }
                StepState::NotRun => self.line((cx - 4.0, cy), (cx + 4.0, cy), Ink::Tertiary, 1.5),
                StepState::Waiting | StepState::Running => {}
            }
            if let Some(ink) = number {
                let (i, w, h) =
                    self.label(&fonts.f10b, &(i + 1).to_string(), (0.0, 0.0), NO_WRAP, ink)?;
                self.labels[i].x = cx - w / 2.0;
                self.labels[i].y = cy - h / 2.0;
            }
            // the first line: the pill, then the call's own reason
            let mut x = tx;
            let mut line_h: f32 = 0.0;
            if let Some((word, deletes)) = &step.pill {
                let ink = if faint {
                    Ink::Tertiary
                } else if *deletes {
                    Ink::Critical
                } else {
                    Ink::Caution
                };
                let (layout, w, h) = fonts.text(&fonts.f10b, word, NO_WRAP)?;
                let ph = h.max(TREE_PILL_H);
                let py = top + (STEP_BADGE - ph) / 2.0;
                self.rect(rect(x, py, w + 14.0, ph), ph / 2.0, None, Some((ink, 1.0)));
                self.labels.push(Label {
                    layout,
                    x: x + 7.0,
                    y: py + (ph - h) / 2.0,
                    h,
                    ink,
                    tints: Vec::new(),
                    link: None,
                    clip: None,
                });
                x += w + 14.0 + TREE_GAP;
                line_h = STEP_BADGE;
            }
            if let Some(reason) = &step.reason {
                let fmt = if fit.small_reason() {
                    &fonts.f11
                } else {
                    &fonts.f12
                };
                let ink = if faint { Ink::Tertiary } else { Ink::Text };
                let (_, _, h) =
                    self.label(fmt, reason, (x, top + 2.0), (right - x).max(60.0), ink)?;
                line_h = line_h.max(h + 4.0);
            }
            y = if line_h > 0.0 {
                top + line_h + 2.0
            } else {
                top
            };
            // the command
            let keep = Fit::CutCode(STEP_CODE_LINES * REF_SIZE * 1.4);
            let box_fit = if matches!(fit, Fit::CutCode(_)) {
                keep
            } else {
                fit
            };
            let (box_h, _) =
                self.code_box_with(&step.code, (tx, y), right - tx, box_fit, &fonts.m11, faint)?;
            y = (y + box_h).max(top + STEP_BADGE);
            if !step.links.is_empty() || step.more.is_some() {
                y += 4.0;
                let link_w = (right - tx - REF_INDENT).max(60.0);
                for item in &step.links {
                    let h = self.link_row(item, (tx, y), link_w, faint)?;
                    y += h + 2.0;
                }
                if let Some(more) = &step.more {
                    let more_ink = if faint { Ink::Tertiary } else { Ink::Secondary };
                    let (_, _, h) =
                        self.label(&fonts.f11, more, (tx + REF_INDENT, y), link_w, more_ink)?;
                    y += h + 2.0;
                }
            }
            y += STEP_GAP;
        }
        Ok(y - STEP_GAP)
    }

    /// The relay's process tree from `y` (design `2026-11-27-relay-process-tree-design.md` §3): a row per process, each
    /// child indented under its parent with an elbow, its box (with the rest of the root's line under it) under its row,
    /// the small line, and the frames around the rows they cover, in the gaps; under the box and the small line, the rows
    /// of `wholes` that the window draws ([`shown_wholes`]). Returns where it ends and the command's height.
    fn tree(
        &mut self,
        tree: &look::Tree,
        wholes: &[look::Whole],
        mut y: f32,
        fit: Fit,
    ) -> Result<(f32, f32)> {
        /// A part of a row: a text, or a text in a pill (the root's kind, or its mark).
        enum Piece {
            Text(IDWriteTextLayout, f32, f32, Ink),
            Pill(IDWriteTextLayout, f32, f32, bool),
        }
        let fonts = self.f;
        let x0 = PAD_LEFT;
        let right = self.right();
        let name_fmt = |solid: bool| if solid { &fonts.f10b } else { &fonts.f10 };
        let mut name_w = Vec::with_capacity(tree.frames.len());
        for f in &tree.frames {
            name_w.push(fonts.text(name_fmt(f.solid), &f.label, NO_WRAP)?.1);
        }
        let mut code_h = 0.0;
        let (under_box, under_small) = shown_wholes(wholes, fit);
        let (mut tops, mut mids, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        for (i, row) in tree.rows.iter().enumerate() {
            let rx = x0 + TREE_INDENT * row.depth as f32;
            let tx = rx + TREE_TEXT;
            // the parts flow onto more lines rather than run under the end, or under a frame's name on its first row
            let room = tree
                .frames
                .iter()
                .zip(&name_w)
                .filter(|(f, _)| f.first == i)
                .map(|(_, w)| w + 12.0)
                .fold(0.0, f32::max);
            let avail = (right - TREE_INSET - room - tx).max(60.0);
            let (name_f, name_ink) = match row.tone {
                RowTone::Strong => (&fonts.f12b, Ink::Text),
                RowTone::Plain => (&fonts.f12, Ink::Secondary),
                RowTone::Faint => (&fonts.f12, Ink::Tertiary),
            };
            let mut pieces = Vec::new();
            let (l, w, h) = fonts.text(name_f, &row.name, avail)?;
            pieces.push(Piece::Text(l, w, h, name_ink));
            if !row.detail.is_empty() {
                let (l, w, h) = fonts.text(&fonts.f11, &row.detail, avail)?;
                pieces.push(Piece::Text(l, w, h, Ink::Tertiary));
            }
            if let Some(p) = &row.pill {
                let (l, w, h) = fonts.text(&fonts.f11, p, avail - 14.0)?;
                pieces.push(Piece::Pill(l, w, h, false));
            }
            if let Some(m) = &row.mark {
                let (l, w, h) = fonts.text(&fonts.f11b, m, avail - 12.0)?;
                pieces.push(Piece::Pill(l, w, h, true));
            }
            let widths: Vec<f32> = pieces
                .iter()
                .map(|p| match p {
                    Piece::Text(_, w, _, _) => *w,
                    Piece::Pill(_, w, _, mark) => w + if *mark { 12.0 } else { 14.0 },
                })
                .collect();
            let heights: Vec<f32> = pieces
                .iter()
                .map(|p| match p {
                    Piece::Text(_, _, h, _) => *h,
                    Piece::Pill(_, _, h, _) => h.max(TREE_PILL_H),
                })
                .collect();
            let at = look::flow(&widths, avail, TREE_GAP);
            let lines = at.last().map_or(1, |a| a.0 + 1);
            let mut line_h = vec![TREE_LINE; lines];
            for (k, (r, _)) in at.iter().enumerate() {
                line_h[*r] = line_h[*r].max(heights[k]);
            }
            let top = y;
            let mut line_y = Vec::with_capacity(lines);
            let mut yy = top + 2.0;
            for h in &line_h {
                line_y.push(yy);
                yy += h;
            }
            let mid = top + 2.0 + line_h[0] / 2.0;
            // the elbow from the parent: down from below its dot or name, then right to this row
            if row.depth > 0
                && let Some(p) = (0..i).rev().find(|&k| tree.rows[k].depth + 1 == row.depth)
            {
                let px = x0 + TREE_INDENT * tree.rows[p].depth as f32 + 5.0;
                self.line((px, mids[p] + 6.0), (px, mid), Ink::Tree, 1.5);
                self.line((px, mid), (tx - 4.0, mid), Ink::Tree, 1.5);
            }
            if let Some(kind) = row.dot {
                let ink = match kind {
                    ChipKind::Claude => Ink::Claude,
                    ChipKind::Person => Ink::Success,
                    _ => Ink::Secondary,
                };
                self.parts.push(Part::Dot {
                    cx: rx + 5.0,
                    cy: mid,
                    r: 5.0,
                    fill: Some(ink),
                    stroke: None,
                });
            }
            for (k, (piece, (r, px))) in pieces.into_iter().zip(at).enumerate() {
                let (x, ly, lh) = (tx + px, line_y[r], line_h[r]);
                match piece {
                    Piece::Text(layout, _, h, ink) => self.labels.push(Label {
                        layout,
                        x,
                        y: ly + (lh - h) / 2.0,
                        h,
                        ink,
                        tints: Vec::new(),
                        link: None,
                        clip: None,
                    }),
                    Piece::Pill(layout, _, h, mark) => {
                        let (pad, fill, stroke, ink) = if mark {
                            (6.0, None, Some((Ink::Caution, 1.0)), Ink::Caution)
                        } else {
                            (
                                7.0,
                                Some((Ink::Surface, 1.0)),
                                Some((Ink::Line, 1.0)),
                                Ink::Claude,
                            )
                        };
                        let ph = heights[k];
                        let py = ly + (lh - ph) / 2.0;
                        self.rect(rect(x, py, widths[k], ph), ph / 2.0, fill, stroke);
                        self.labels.push(Label {
                            layout,
                            x: x + pad,
                            y: py + (ph - h) / 2.0,
                            h,
                            ink,
                            tints: Vec::new(),
                            link: None,
                            clip: None,
                        });
                    }
                }
            }
            y = yy + 2.0;
            let inner = right - TREE_INSET - tx;
            if i == tree.boxed {
                y += 2.0;
                let (box_h, h) = self.code_box(&tree.code, (tx, y), inner, fit)?;
                code_h = h;
                y += box_h;
                if let Some(note) = &tree.note {
                    y += 3.0;
                    let (_, _, h) = self.label(&fonts.m10, note, (tx, y), inner, Ink::Tertiary)?;
                    y += h;
                }
                y += 4.0;
            }
            // the row of the box's line, at the end of the box (inside the frames)
            if i == tree.boxed
                && let Some(k) = under_box
            {
                y += self.whole_row(k, &wholes[k], right - TREE_INSET, y - WHOLE_TOP)?;
            }
            if let Some((_, line)) = tree.small.as_ref().filter(|(k, _)| *k == i) {
                let (_, _, h) = self.label(&fonts.m10, line, (tx, y), inner, Ink::Tertiary)?;
                y += h + 4.0;
                if let Some(k) = under_small {
                    y += self.whole_row(k, &wholes[k], right - TREE_INSET, y - WHOLE_TOP)?;
                }
            }
            tops.push(top);
            mids.push(mid);
            ends.push(y);
        }
        // the frames, the outer one first: each inner one ends 8 DIPs inside the one around it
        let n = tree.frames.len();
        for (k, f) in tree.frames.iter().enumerate() {
            let (Some(&top), Some(&end), Some(first)) =
                (tops.get(f.first), ends.get(f.last), tree.rows.get(f.first))
            else {
                continue;
            };
            let left = x0 + TREE_INDENT * first.depth as f32 - 5.0;
            let fr = right - 8.0 * k as f32;
            self.parts.push(Part::Box {
                r: Rect {
                    left,
                    top: top - 1.0,
                    right: fr,
                    bottom: end + 1.0 + 3.0 * (n - 1 - k) as f32,
                },
                radius: 6.0,
                fill: None,
                stroke: Some((Ink::Accent, if f.solid { 1.5 } else { 1.0 })),
                dashed: !f.solid,
            });
            let (i, w, _) = self.label(
                name_fmt(f.solid),
                &f.label,
                (0.0, top + 3.0),
                NO_WRAP,
                Ink::Accent,
            )?;
            self.labels[i].x = fr - 6.0 - w;
        }
        Ok((y, code_h))
    }

    /// The clickable accordion header band at the top of the client area: tile, `op-reason` badge (plus `TEST` in test
    /// mode), title, subtitle (expanded) or 1-line reason summary (collapsed), time/date (expanded), and chevron toggle
    /// at the right. Returns the header band's height (DIPs).
    fn header(&mut self, t: &Texts, collapsed: bool, test_mode: bool) -> Result<f32> {
        let fonts = self.f;
        let v = &t.view;
        let x0 = PAD_LEFT;
        let right = self.right();
        let client_w = PAD_LEFT + self.width + PAD_RIGHT;
        let pad_y = if collapsed {
            HDR_COLLAPSED_PAD_Y
        } else {
            HDR_PAD_Y
        };

        // Reserve slot 0 for the full-bleed header background rectangle so it draws behind every header part.
        let bg_idx = self.parts.len();
        self.rect(
            rect(0.0, 0.0, client_w, 0.0),
            0.0,
            Some((Ink::HeaderBg, 1.0)),
            None,
        );

        let chevron_x = right - CHEVRON_W;
        let mut right_edge = chevron_x - CHEVRON_GAP;
        let mut time_block_h = 0.0f32;
        if !collapsed {
            let (time_i, time_w, time_h) =
                self.label(&fonts.f11, &v.time, (0.0, pad_y), NO_WRAP, Ink::Secondary)?;
            self.labels[time_i].x = right_edge - time_w;
            let mut right_w = time_w;
            let mut date_h = 0.0;
            if !v.date.is_empty() {
                let (i, w, h) = self.label(
                    &fonts.f10,
                    &v.date,
                    (0.0, pad_y + time_h),
                    NO_WRAP,
                    Ink::Tertiary,
                )?;
                self.labels[i].x = right_edge - w;
                right_w = right_w.max(w);
                date_h = h;
            }
            time_block_h = time_h + date_h;
            right_edge -= right_w + 10.0;
        }

        let tx = x0 + TILE + TILE_GAP;
        let tw = (right_edge - tx).max(120.0);

        // App badge (`op-reason`) and optional `TEST` badge
        let mut bx = tx;
        let (app_layout, app_w, app_h) = fonts.text(&fonts.f10b, APP_BADGE, NO_WRAP)?;
        let app_bw = app_w + 2.0 * BADGE_PAD_X;
        self.rect(
            rect(bx, pad_y, app_bw, BADGE_H),
            BADGE_RADIUS,
            Some((Ink::Accent, 1.0)),
            None,
        );
        self.labels.push(Label {
            layout: app_layout,
            x: bx + BADGE_PAD_X,
            y: pad_y + (BADGE_H - app_h) / 2.0,
            h: app_h,
            ink: Ink::OnAccent,
            tints: Vec::new(),
            link: None,
            clip: None,
        });
        bx += app_bw + BADGE_GAP;

        if test_mode {
            let (test_layout, test_w, test_h) = fonts.text(&fonts.f10b, TEST_BADGE, NO_WRAP)?;
            let test_pad = 5.0;
            let test_bw = test_w + 2.0 * test_pad;
            self.rect(
                rect(bx, pad_y, test_bw, BADGE_H),
                BADGE_RADIUS,
                Some((Ink::TestPillBg, 1.0)),
                Some((Ink::Accent, 1.0)),
            );
            self.labels.push(Label {
                layout: test_layout,
                x: bx + test_pad,
                y: pad_y + (BADGE_H - test_h) / 2.0,
                h: test_h,
                ink: Ink::TestPillFg,
                tints: Vec::new(),
                link: None,
                clip: None,
            });
            bx += test_bw + BADGE_GAP;
        }

        if let Some(ps) = &v.pre_stage {
            let (auto_layout, auto_w, auto_h) = fonts.text(&fonts.f10b, &ps.badge, NO_WRAP)?;
            let auto_pad = 6.0;
            let auto_bw = auto_w + 2.0 * auto_pad;
            self.rect(
                rect(bx, pad_y, auto_bw, BADGE_H),
                BADGE_RADIUS,
                Some((Ink::AutoPillBg, 1.0)),
                Some((Ink::AutoPillBorder, 1.2)),
            );
            self.labels.push(Label {
                layout: auto_layout,
                x: bx + auto_pad,
                y: pad_y + (BADGE_H - auto_h) / 2.0,
                h: auto_h,
                ink: Ink::AutoPillFg,
                tints: Vec::new(),
                link: None,
                clip: None,
            });
            bx += auto_bw + BADGE_GAP;
        }

        let mut mid_y = pad_y;
        let rem_w = (tx + tw) - bx;
        if collapsed {
            // Collapsed: 1-line truncated title next to badges, then 1-line truncated summary below.
            let title_w = rem_w.max(40.0);
            let (title_layout, _, title_h) =
                fonts.cut_text(&fonts.f12b, &t.title, title_w, BADGE_H)?;
            self.labels.push(Label {
                layout: title_layout,
                x: bx,
                y: pad_y + (BADGE_H - title_h).max(0.0) / 2.0,
                h: title_h,
                ink: Ink::Text,
                tints: Vec::new(),
                link: None,
                clip: Some(rect(bx, pad_y, title_w, BADGE_H)),
            });
            mid_y += BADGE_H.max(title_h) + 4.0;
            let (summary_text, summary_ink) = if v.is_pre_stage() {
                (v.subtitle.as_str(), Ink::Secondary)
            } else {
                match &v.reason {
                    Reason::Given(r) => (r.as_str(), Ink::Secondary),
                    Reason::Missing(m) => (m.as_str(), Ink::Caution),
                }
            };
            let summary_max_h = 16.0;
            let (sum_layout, _, sum_h) =
                fonts.cut_text(&fonts.f11, summary_text, tw, summary_max_h)?;
            self.labels.push(Label {
                layout: sum_layout,
                x: tx,
                y: mid_y,
                h: sum_h,
                ink: summary_ink,
                tints: Vec::new(),
                link: None,
                clip: Some(rect(tx, mid_y, tw, summary_max_h)),
            });
            mid_y += sum_h;
        } else {
            // Expanded: keep title inline beside the badges when it fits on one line (except on the dedicated
            // pre-stage lookup window, which always gives its 14pt bold title a dedicated row below `[op-reason] [AUTO]`).
            let inline_ok = !v.is_pre_stage()
                && rem_w >= 120.0
                && fonts
                    .text(&fonts.f12b, &t.title, rem_w)
                    .is_ok_and(|(_, _, h)| h <= 22.0);
            if inline_ok {
                let (title_layout, _, title_h) = fonts.text(&fonts.f12b, &t.title, rem_w)?;
                self.labels.push(Label {
                    layout: title_layout,
                    x: bx,
                    y: pad_y + (BADGE_H - title_h) / 2.0,
                    h: title_h,
                    ink: Ink::Text,
                    tints: Vec::new(),
                    link: None,
                    clip: None,
                });
                mid_y += BADGE_H.max(title_h) + 2.0;
            } else {
                mid_y += BADGE_H + 3.0;
                let (_, _, title_h) =
                    self.label(&fonts.title, &t.title, (tx, mid_y), tw, Ink::Text)?;
                mid_y += title_h + 1.0;
            }
            let (_, _, sub_h) =
                self.label(&fonts.f11, &v.subtitle, (tx, mid_y), tw, Ink::Secondary)?;
            mid_y += sub_h;
        }

        let content_h = (mid_y - pad_y).max(TILE).max(time_block_h).max(CHEVRON_H);
        let header_h = pad_y + content_h + pad_y;
        if let Part::Box { r, .. } = &mut self.parts[bg_idx] {
            *r = rect(0.0, 0.0, client_w, header_h);
        }
        if !collapsed {
            self.line((0.0, header_h), (client_w, header_h), Ink::Line, 1.0);
        }

        // Tile vertically centered in the header band
        self.tile(v.icon, x0, (header_h - TILE) / 2.0);

        // Accordion chevron pill at the right end of the header band
        let cy = (header_h - CHEVRON_H) / 2.0;
        self.rect(
            rect(chevron_x, cy, CHEVRON_W, CHEVRON_H),
            CHEVRON_RADIUS,
            Some((Ink::Surface, 1.0)),
            Some((Ink::Line, 1.0)),
        );
        let cx = chevron_x + CHEVRON_W / 2.0;
        let cm = cy + CHEVRON_H / 2.0;
        if collapsed {
            // Right-pointing chevron `▸`
            self.line((cx - 2.0, cm - 4.0), (cx + 2.5, cm), Ink::Secondary, 1.8);
            self.line((cx + 2.5, cm), (cx - 2.0, cm + 4.0), Ink::Secondary, 1.8);
        } else {
            // Down-pointing chevron `▾`
            self.line((cx - 4.0, cm - 2.0), (cx, cm + 2.5), Ink::Secondary, 1.8);
            self.line((cx, cm + 2.5), (cx + 4.0, cm - 2.0), Ink::Secondary, 1.8);
        }

        Ok(header_h)
    }

    /// The header's tile: a lock or lookup magnifying glass on the accent color, or a key on the caution color.
    fn tile(&mut self, icon: Icon, x: f32, y: f32) {
        let (fill, ink) = match icon {
            Icon::Lock | Icon::Lookup => (Ink::Accent, Ink::OnAccent),
            Icon::Key => (Ink::Caution, Ink::OnCaution),
        };
        self.rect(rect(x, y, TILE, TILE), TILE_RADIUS, Some((fill, 1.0)), None);
        match icon {
            Icon::Lock => {
                self.rect(
                    rect(x + 9.5, y + 7.0, 9.0, 10.0),
                    4.5,
                    None,
                    Some((ink, 2.0)),
                );
                self.rect(
                    rect(x + 8.0, y + 13.0, 12.0, 9.0),
                    2.0,
                    Some((ink, 1.0)),
                    None,
                );
            }
            Icon::Key => {
                self.parts.push(Part::Dot {
                    cx: x + 10.0,
                    cy: y + 14.0,
                    r: 4.0,
                    fill: None,
                    stroke: Some((ink, 2.0)),
                });
                self.line((x + 14.0, y + 14.0), (x + 22.0, y + 14.0), ink, 2.0);
                self.line((x + 19.0, y + 14.0), (x + 19.0, y + 18.0), ink, 2.0);
                self.line((x + 22.0, y + 14.0), (x + 22.0, y + 17.0), ink, 2.0);
            }
            Icon::Lookup => {
                let g = look::lookup_glass(x, y);
                self.parts.push(Part::Dot {
                    cx: g.cx,
                    cy: g.cy,
                    r: g.r,
                    fill: None,
                    stroke: Some((ink, g.lens_stroke)),
                });
                self.line(g.handle_start, g.handle_end, ink, g.handle_stroke);
            }
        }
    }

    /// The footer's shield (12 × 14).
    fn shield(&mut self, x: f32, y: f32) {
        let p = [
            (6.0, 0.0),
            (12.0, 2.5),
            (12.0, 7.0),
            (6.0, 14.0),
            (0.0, 7.0),
            (0.0, 2.5),
            (6.0, 0.0),
        ];
        for w in p.windows(2) {
            self.line(
                (x + w[0].0, y + w[0].1),
                (x + w[1].0, y + w[1].1),
                Ink::Critical,
                1.5,
            );
        }
    }

    /// A note's mark: "!" on a round caution mark.
    fn note_mark(&mut self, x: f32, y: f32) {
        self.parts.push(Part::Dot {
            cx: x + 6.0,
            cy: y + 7.0,
            r: 6.0,
            fill: Some(Ink::Caution),
            stroke: None,
        });
        self.line((x + 6.0, y + 3.8), (x + 6.0, y + 8.0), Ink::OnCaution, 1.8);
        self.parts.push(Part::Dot {
            cx: x + 6.0,
            cy: y + 10.2,
            r: 1.0,
            fill: Some(Ink::OnCaution),
            stroke: None,
        });
    }

    /// The purpose's mark: an arrow into a circle.
    fn purpose_mark(&mut self, x: f32, y: f32) {
        let (cx, cy) = (x + 7.0, y + 8.0);
        self.parts.push(Part::Dot {
            cx,
            cy,
            r: 6.0,
            fill: None,
            stroke: Some((Ink::Secondary, 1.5)),
        });
        self.line((cx - 3.0, cy), (cx + 3.0, cy), Ink::Secondary, 1.2);
        self.line((cx + 1.0, cy - 2.0), (cx + 3.0, cy), Ink::Secondary, 1.2);
        self.line((cx + 3.0, cy), (cx + 1.0, cy + 2.0), Ink::Secondary, 1.2);
    }

    /// The band's picture of the screen (design §4.9), or of 1Password's question when its prompt came (design
    /// `2026-11-26-prompt-guide-design.md` §6).
    fn sketch(&mut self, kind: Sketch, x: f32, y: f32) {
        if kind == Sketch::Prompt {
            self.prompt_sketch(x, y);
            return;
        }
        self.rect(
            rect(x, y, SKETCH.0, 40.0),
            3.0,
            Some((Ink::PicScreen, 1.0)),
            Some((Ink::PicFrame, 1.2)),
        );
        let window = if kind == Sketch::Ask {
            Ink::Caution
        } else {
            Ink::PicWindow
        };
        self.rect(
            rect(x + 44.0, y + 4.0, 16.0, 9.0),
            1.5,
            Some((window, 1.0)),
            Some((Ink::Secondary, 0.8)),
        );
        let prompt = rect(x + 22.0, y + 12.0, 20.0, 13.0);
        let (fill, stroke, dashed) = match kind {
            Sketch::Op => (Some((Ink::Accent, 1.0)), None, false),
            Sketch::Ask => (Some((Ink::Accent, 0.35)), Some((Ink::Accent, 1.0)), true),
            Sketch::Asking => (None, Some((Ink::Accent, 1.0)), true),
            Sketch::Tray | Sketch::Prompt => (None, None, false),
        };
        if fill.is_some() || stroke.is_some() {
            self.parts.push(Part::Box {
                r: prompt,
                radius: 2.0,
                fill,
                stroke,
                dashed,
            });
        }
        self.rect(
            rect(x + 1.0, y + 34.0, 62.0, 5.0),
            0.0,
            Some((Ink::PicTaskbar, 1.0)),
            None,
        );
        let (tx, ty) = (x + 57.0, y + 36.5);
        self.parts.push(Part::Dot {
            cx: tx,
            cy: ty,
            r: match kind {
                Sketch::Asking => 3.0,
                Sketch::Tray => 3.5,
                _ => 2.0,
            },
            fill: Some(Ink::Caution),
            stroke: None,
        });
        if kind == Sketch::Tray {
            // the tray ringed, and an arrow at it from the middle of the screen
            self.parts.push(Part::Dot {
                cx: tx,
                cy: ty,
                r: 6.5,
                fill: None,
                stroke: Some((Ink::Caution, 1.2)),
            });
            self.line(
                (x + 30.0, y + 16.0),
                (tx - 5.0, ty - 5.0),
                Ink::Caution,
                1.6,
            );
            self.line(
                (tx - 5.0, ty - 5.0),
                (tx - 10.5, ty - 6.0),
                Ink::Caution,
                1.6,
            );
            self.line(
                (tx - 5.0, ty - 5.0),
                (tx - 6.0, ty - 10.5),
                Ink::Caution,
                1.6,
            );
        }
        self.rect(
            rect(x + 28.0, y + 40.0, 8.0, 4.0),
            0.0,
            Some((Ink::PicStand, 1.0)),
            None,
        );
        self.rect(
            rect(x + 22.0, y + 44.0, 20.0, 2.0),
            0.0,
            Some((Ink::PicStand, 1.0)),
            None,
        );
    }

    /// A sketch of 1Password's question (design `2026-11-26-prompt-guide-design.md` §6): a dialog with a key, two lines of
    /// words and two buttons, drawn with shapes (not a copy of 1Password's window).
    fn prompt_sketch(&mut self, x: f32, y: f32) {
        self.rect(
            rect(x + 4.0, y + 2.0, 56.0, 42.0),
            4.0,
            Some((Ink::Surface, 1.0)),
            Some((Ink::Line, 1.0)),
        );
        self.parts.push(Part::Dot {
            cx: x + 15.0,
            cy: y + 14.0,
            r: 6.0,
            fill: Some(Ink::Accent),
            stroke: None,
        });
        self.parts.push(Part::Dot {
            cx: x + 13.5,
            cy: y + 14.0,
            r: 2.0,
            fill: None,
            stroke: Some((Ink::OnAccent, 1.2)),
        });
        self.line(
            (x + 15.5, y + 14.0),
            (x + 19.0, y + 14.0),
            Ink::OnAccent,
            1.2,
        );
        self.rect(
            rect(x + 25.0, y + 10.0, 28.0, 3.0),
            1.5,
            Some((Ink::Text, 1.0)),
            None,
        );
        self.rect(
            rect(x + 25.0, y + 16.0, 20.0, 3.0),
            1.5,
            Some((Ink::Secondary, 1.0)),
            None,
        );
        self.rect(
            rect(x + 11.0, y + 29.0, 19.0, 9.0),
            2.0,
            Some((Ink::Accent, 1.0)),
            None,
        );
        self.rect(
            rect(x + 34.0, y + 29.0, 19.0, 9.0),
            2.0,
            None,
            Some((Ink::Line, 1.0)),
        );
    }

    /// The switch's pill ending at `right`, its top at `top`; the language shown bold on its darker (lighter) half.
    fn pill(&self, lang: Lang, right: f32, top: f32) -> Result<Pill> {
        let mut laid = Vec::with_capacity(2);
        for (name, l) in ui::SWITCH {
            let fmt = if l == lang { &self.f.f11b } else { &self.f.f11 };
            laid.push((self.f.text(fmt, name, NO_WRAP)?, l));
        }
        let rects = look::pill([laid[0].0.1, laid[1].0.1], PILL_PAD, right, top, PILL_H);
        let mut names = laid
            .into_iter()
            .zip(rects)
            .map(|(((layout, _, h), l), r)| Label {
                layout,
                x: r.left + PILL_PAD,
                y: top + (PILL_H - h) / 2.0,
                h,
                ink: if l == lang { Ink::Text } else { Ink::Secondary },
                tints: Vec::new(),
                link: None,
                clip: None,
            });
        let (Some(en), Some(ja)) = (names.next(), names.next()) else {
            unreachable!("two languages");
        };
        Ok(Pill {
            rects,
            names: [en, ja],
        })
    }

    /// The width of the pill (it does not depend on where it goes).
    fn pill_width(&self, lang: Lang) -> Result<f32> {
        let p = self.pill(lang, 0.0, 0.0)?;
        Ok(p.rects[1].right - p.rects[0].left)
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

/// The rows of `wholes` that a layout at `fit` draws: under the box, the box's line when the window shows it in part or
/// cuts the box; under the ssh command's small line, its line when the window shows it in part (design
/// `2026-12-06-relay-full-command-design.md` §3.2).
fn shown_wholes(wholes: &[look::Whole], fit: Fit) -> (Option<usize>, Option<usize>) {
    let under_box = wholes
        .iter()
        .position(|w| w.under == Under::Box && (w.cut || matches!(fit, Fit::CutCode(_))));
    let under_small = wholes.iter().position(|w| w.under == Under::Small && w.cut);
    (under_box, under_small)
}

/// Lays `text` out in `lang`, `width` wide; the orange line counts only with `others`. A collapsed layout shows only
/// the clickable header band (plus the thin bottom countdown bar when there is a countdown). An expanded layout taller
/// than `max_h` gives up what design §4.13 says, in turn.
#[allow(clippy::too_many_arguments)]
fn lay_out(
    fonts: &Fonts,
    text: &Texts,
    lang: Lang,
    width: f32,
    others: bool,
    max_h: f32,
    collapsed: bool,
    test_mode: bool,
) -> Result<Layout> {
    if collapsed {
        return build_collapsed(fonts, text, width, test_mode);
    }
    let mut layout = build(fonts, text, lang, width, others, Fit::Full, test_mode)?;
    for fit in [Fit::SmallReason, Fit::NoBand, Fit::FoldTree, Fit::NoTree] {
        if layout.height <= max_h {
            return Ok(layout);
        }
        layout = build(fonts, text, lang, width, others, fit, test_mode)?;
    }
    if layout.height > max_h {
        if text.view.steps.is_some() {
            // a batch: each command's box keeps its first lines (the commands never vanish)
            layout = build(
                fonts,
                text,
                lang,
                width,
                others,
                Fit::CutCode(0.0),
                test_mode,
            )?;
        } else {
            // a cut box gets the row of its line (design `2026-12-06-relay-full-command-design.md` §3.2): counted in
            // first
            let row = match shown_wholes(&text.view.wholes, Fit::CutCode(0.0)) {
                (Some(k), _) if !text.view.wholes[k].cut => WHOLE_TOP + WHOLE_H,
                _ => 0.0,
            };
            let keep = (layout.code_h - (layout.height + row - max_h)).max(2.0 * CODE_SIZE * 1.4);
            if keep < layout.code_h {
                layout = build(
                    fonts,
                    text,
                    lang,
                    width,
                    others,
                    Fit::CutCode(keep),
                    test_mode,
                )?;
            }
        }
    }
    Ok(layout)
}

/// Collapsed accordion card: only the header band (tile, badges, truncated title, 1-line reason summary, chevron),
/// plus a 4px countdown bar at the bottom when the window has a countdown. Buttons, links, and the language switch are
/// hidden to prevent accidental clicks.
fn build_collapsed(fonts: &Fonts, t: &Texts, width: f32, test_mode: bool) -> Result<Layout> {
    let mut b = Builder {
        f: fonts,
        parts: Vec::new(),
        labels: Vec::new(),
        wholes: Vec::new(),
        width,
    };
    let client_w = PAD_LEFT + width + PAD_RIGHT;
    let header_h = b.header(t, true, test_mode)?;
    let (countdown, height) = if t.view.countdown.is_some() {
        (
            Some(CountdownAt {
                bar: rect(0.0, header_h, client_w, BAR_H),
                x: 0.0,
                y: 0.0,
                w: 0.0,
                template: String::new(),
                rest: String::new(),
                show_text: false,
            }),
            header_h + BAR_H,
        )
    } else {
        (None, header_h)
    };
    Ok(Layout {
        parts: b.parts,
        labels: b.labels,
        pill: None,
        buttons: Vec::new(),
        wholes: Vec::new(),
        countdown,
        header: rect(0.0, 0.0, client_w, header_h),
        height,
        code_h: 0.0,
    })
}

/// One expanded layout of the view, top to bottom (design §4.2, §4.3).
fn build(
    fonts: &Fonts,
    t: &Texts,
    lang: Lang,
    width: f32,
    others: bool,
    fit: Fit,
    test_mode: bool,
) -> Result<Layout> {
    let v = &t.view;
    let mut b = Builder {
        f: fonts,
        parts: Vec::new(),
        labels: Vec::new(),
        wholes: Vec::new(),
        width,
    };
    let x0 = PAD_LEFT;
    let right = b.right();
    let client_w = PAD_LEFT + width + PAD_RIGHT;

    // the clickable header band: tile, app/test/auto badges, title, subtitle, time/date, chevron
    let header_h = b.header(t, false, test_mode)?;
    let mut y = header_h + SECTION_GAP;
    let code_h;

    if let Some(ps) = &v.pre_stage {
        // 1. Top calm reassurance banner (replaces bottom yellow `!` warning)
        y = b.calm_banner(&ps.calm, y)?;

        // 2. Primary focus: the internal metadata command(s) running right now
        y += SECTION_GAP;
        let cmd_label = v
            .steps
            .as_ref()
            .map_or(v.code_label.as_str(), |s| s.label.as_str());
        let (_, _, lh) = b.label(&fonts.f11b, cmd_label, (x0, y), width, Ink::Text)?;
        y += lh + 5.0;
        if let Some(steps) = &v.steps {
            (y, code_h) = b.pre_stage_commands(steps, y, fit)?;
        } else {
            let (box_h, h) = b.code_box_styled(
                &v.code,
                (x0, y),
                width,
                fit,
                &fonts.m12,
                false,
                (Ink::Accent, 1.5),
            )?;
            code_h = h;
            y += box_h;
        }

        // 3. Subdued bottom card: the main request that triggered this lookup (not run yet)
        y += SECTION_GAP;
        y = b.trigger_card(ps, y, fit)?;

        // System notes (`shared-cleared`, `lock-skipped`), if any
        for n in &v.notes {
            y += 8.0;
            b.note_mark(x0, y + 1.0);
            let (_, _, h) = b.label(
                &fonts.f11,
                n,
                (x0 + MARK_W, y),
                width - MARK_W,
                Ink::Secondary,
            )?;
            y += h;
        }
    } else {
        // the reason, the largest text (or the words in its place, in the caution color)
        let (_, _, h) = b.label(&fonts.f10, &v.reason_label, (x0, y), width, Ink::Secondary)?;
        y += h + 2.0;
        let (reason, ink) = match &v.reason {
            Reason::Given(r) => (r.as_str(), Ink::Text),
            Reason::Missing(m) => (m.as_str(), Ink::Caution),
        };
        let fmt = if fit.small_reason() {
            &fonts.reason_small
        } else {
            &fonts.reason
        };
        let (_, _, h) = b.label(fmt, reason, (x0, y), width, ink)?;
        y += h + 10.0;

        // the chips, in rows
        let mut chips = Vec::with_capacity(v.chips.len());
        for c in &v.chips {
            let mark = match c.kind {
                ChipKind::Claude | ChipKind::Person | ChipKind::Other | ChipKind::Repo => CHIP_MARK,
                ChipKind::Herdr | ChipKind::Wsl | ChipKind::Folder => 0.0,
            };
            let (layout, w, h) = fonts.text(&fonts.f11, &c.text, width - 2.0 * CHIP_PAD - mark)?;
            let chip_w = (2.0 * CHIP_PAD + mark + w).min(width);
            chips.push((c.kind, layout, chip_w, (h + 8.0).max(CHIP_H), h, mark));
        }
        if !chips.is_empty() {
            let widths: Vec<f32> = chips.iter().map(|c| c.2).collect();
            let at = look::flow(&widths, width, CHIP_GAP);
            let rows = at.last().map_or(0, |a| a.0 + 1);
            let mut row_h = vec![0f32; rows];
            for (i, (r, _)) in at.iter().enumerate() {
                row_h[*r] = row_h[*r].max(chips[i].3);
            }
            let mut row_y = Vec::with_capacity(rows);
            let mut yy = y;
            for h in &row_h {
                row_y.push(yy);
                yy += h + CHIP_GAP;
            }
            for ((kind, layout, w, h, text_h, mark), (r, cx)) in chips.into_iter().zip(at) {
                let (cx, cy) = (x0 + cx, row_y[r]);
                b.rect(
                    rect(cx, cy, w, h),
                    CHIP_H / 2.0,
                    Some((Ink::Surface, 1.0)),
                    Some((Ink::Line, 1.0)),
                );
                let mid = cy + CHIP_H / 2.0;
                let dot = match kind {
                    ChipKind::Claude => Some(Ink::Claude),
                    ChipKind::Person => Some(Ink::Success),
                    ChipKind::Other => Some(Ink::Secondary),
                    _ => None,
                };
                if let Some(ink) = dot {
                    b.parts.push(Part::Dot {
                        cx: cx + CHIP_PAD + 5.0,
                        cy: mid,
                        r: 5.0,
                        fill: Some(ink),
                        stroke: None,
                    });
                } else if kind == ChipKind::Repo {
                    b.rect(
                        rect(cx + CHIP_PAD, mid - 5.0, 10.0, 10.0),
                        2.0,
                        None,
                        Some((Ink::Secondary, 1.5)),
                    );
                }
                let ty = if text_h + 8.0 <= CHIP_H {
                    cy + (CHIP_H - text_h) / 2.0
                } else {
                    cy + 4.0
                };
                b.labels.push(Label {
                    layout,
                    x: cx + CHIP_PAD + mark,
                    y: ty,
                    h: text_h,
                    ink: Ink::Text,
                    tints: Vec::new(),
                    link: None,
                    clip: None,
                });
            }
            y = yy - CHIP_GAP + SECTION_GAP;
        }

        // the relay's process tree with the box under its row (on a short screen, the processes between in one row; on a
        // shorter one, none), or the command in its box with colored words
        let tree = if fit.no_tree() {
            None
        } else if fit.fold_tree() {
            v.tree_short.as_ref().or(v.tree.as_ref())
        } else {
            v.tree.as_ref()
        };
        let label = match (&v.steps, tree) {
            (Some(steps), _) => &steps.label,
            (None, Some(t)) => &t.label,
            (None, None) => &v.code_label,
        };
        let (_, _, h) = b.label(&fonts.f10, label, (x0, y), width, Ink::Secondary)?;
        let (under_box, under_small) = shown_wholes(&v.wholes, fit);
        if let Some(steps) = &v.steps {
            // a batch: its calls in the place of the command
            y += h + 6.0;
            y = b.steps(steps, y, fit)?;
            code_h = 0.0;
        } else if let Some(tree) = tree {
            y += h + 6.0;
            (y, code_h) = b.tree(tree, &v.wholes, y, fit)?;
        } else {
            y += h + 4.0;
            let (box_h, h) = b.code_box(&v.code, (x0, y), width, fit)?;
            code_h = h;
            y += box_h;
            if let Some(note) = &v.code_note {
                y += 4.0;
                let (_, _, h) = b.label(&fonts.m10, note, (x0, y), width, Ink::Tertiary)?;
                y += h;
            }
            if let Some(k) = under_box {
                y += b.whole_row(k, &v.wholes[k], right, y)?;
            }
        }

        // the target item and/or references of an op call: a small square before each, the links underlined
        for r in [&t.target, &t.refs].into_iter().flatten() {
            y += 12.0;
            let (_, _, h) = b.label(&fonts.f10, &r.head, (x0, y), width, Ink::Secondary)?;
            y += h + 4.0;
            for item in &r.items {
                let h = b.link_row(item, (x0, y), width - REF_INDENT, false)?;
                y += h + 2.0;
            }
            for line in [&r.more, &r.hint].into_iter().flatten() {
                let (_, _, h) = b.label(
                    &fonts.f11,
                    line,
                    (x0 + REF_INDENT, y),
                    width - REF_INDENT,
                    Ink::Secondary,
                )?;
                y += h + 2.0;
            }
        }

        // the relay: what the signature is for, the destination and the key, the ssh command
        if !v.facts.is_empty() {
            y += 12.0;
            for fact in &v.facts {
                let at = (x0 + MARK_W, y);
                let w = width - MARK_W;
                match fact.kind {
                    FactKind::Purpose => {
                        b.purpose_mark(x0, y);
                        let (_, _, h) = b.label(&fonts.f12, &fact.text, at, w, Ink::Text)?;
                        y += h + 3.0;
                    }
                    FactKind::Detail => {
                        let (_, _, h) = b.label(&fonts.f10, &fact.text, at, w, Ink::Tertiary)?;
                        y += h + 2.0;
                    }
                    // the tree shows the ssh command under the client's row
                    FactKind::Mono if tree.is_some() => {}
                    FactKind::Mono => {
                        let (_, _, h) = b.label(&fonts.m10, &fact.text, at, w, Ink::Tertiary)?;
                        y += h + 2.0;
                        if let Some(k) = under_small {
                            y += b.whole_row(k, &v.wholes[k], right, y - 2.0)? + 2.0;
                        }
                    }
                }
            }
        }

        // the notes of an op call
        for n in &v.notes {
            y += 8.0;
            b.note_mark(x0, y + 1.0);
            let (_, _, h) = b.label(
                &fonts.f11,
                n,
                (x0 + MARK_W, y),
                width - MARK_W,
                Ink::Secondary,
            )?;
            y += h;
        }
    }

    // the seconds left to answer (the relay's window that asks), with the switch at the right of its row
    let mut pill = None;
    let mut countdown = None;
    if let Some(template) = &v.countdown {
        y += SECTION_GAP;
        let bar = rect(x0, y, width, BAR_H);
        y += BAR_H + 7.0;
        let p = b.pill(lang, right, y)?;
        let pill_w = p.rects[1].right - p.rects[0].left;
        let w = width - pill_w - PILL_GAP;
        let rest = if v.status.is_empty() {
            String::new()
        } else {
            format!(" · {}", v.status)
        };
        // measured with the widest number (an answer wait of an hour), so that the row keeps its height
        let (_, _, h) = fonts.text(
            &fonts.f10,
            &format!("{}{rest}", template.replace("{0}", "0000")),
            w,
        )?;
        countdown = Some(CountdownAt {
            bar,
            x: x0,
            y: y + 5.0,
            w,
            template: template.clone(),
            rest,
            show_text: true,
        });
        pill = Some(p);
        y += (h + 5.0).max(PILL_H);
    }

    // the band: where 1Password's prompt usually comes, and the tray (kept on a small screen while 1Password asks); a
    // window without a band (a pre-approval's that stays) leaves it out
    if (!fit.no_band() || v.band.keep) && !v.band.title.is_empty() {
        y += SECTION_GAP;
        let bx = x0 + BAND_PAD_X + SKETCH.0 + 12.0;
        let bw = right - BAND_PAD_X - bx;
        // the alert colors when 1Password's prompt did not come
        let (bg, border, title_ink, line_ink) = if v.band.alert {
            (Ink::AlertBg, Ink::Caution, Ink::Caution, Ink::Text)
        } else {
            (Ink::BandBg, Ink::BandBorder, Ink::BandTitle, Ink::BandText)
        };
        let first = b.labels.len();
        let th = b.marked(&fonts.f12b, &v.band.title, (bx, 0.0), bw, title_ink)?;
        let lh = b.marked(&fonts.f11, &v.band.line, (bx, 0.0), bw, line_ink)?;
        let inner = th + 3.0 + lh;
        let bh = inner.max(SKETCH.1) + 2.0 * BAND_PAD_Y;
        let ty = y + (bh - inner) / 2.0;
        b.labels[first].y = ty;
        b.labels[first + 1].y = ty + th + 3.0;
        // the box goes under the texts: parts are drawn first
        b.rect(
            rect(x0, y, width, bh),
            BAND_RADIUS,
            Some((bg, 1.0)),
            Some((border, 1.0)),
        );
        b.sketch(v.band.sketch, x0 + BAND_PAD_X, y + (bh - SKETCH.1) / 2.0);
        y += bh;
    }

    // the orange line, while other op.exe run
    if others && !t.others.is_empty() {
        y += 10.0;
        let (_, _, h) = b.label(&fonts.f11b, &t.others, (x0, y), width, Ink::Orange)?;
        y += h;
    }

    // the footer, with the switch at the right of its row's bottom when the countdown has not taken it
    let pill_here = pill.is_none();
    if !v.footer.is_empty() || pill_here {
        y += 12.0;
        let pill_w = if pill_here {
            b.pill_width(lang)? + PILL_GAP
        } else {
            0.0
        };
        let mut h = 0.0;
        let mut text_i = None;
        if !v.footer.is_empty() {
            let (i, _, fh) = b.label(
                &fonts.f11,
                &v.footer,
                (x0 + MARK_W, y),
                width - MARK_W - pill_w,
                Ink::Critical,
            )?;
            text_i = Some(i);
            h = fh;
        }
        let row = if pill_here { h.max(PILL_H) } else { h };
        let ty = if pill_here && h < PILL_H {
            y + (PILL_H - h) / 2.0
        } else {
            y
        };
        if let Some(i) = text_i {
            b.labels[i].y = ty;
            b.shield(x0, ty + 1.0);
        }
        if pill_here {
            pill = Some(b.pill(lang, right, y + row - PILL_H)?);
        }
        y += row;
    }

    // the buttons (the relay's window that asks): Deny at the right end
    let mut buttons = Vec::with_capacity(t.buttons.len());
    if !t.buttons.is_empty() {
        y += BUTTON_TOP_GAP;
        let mut x = x0;
        for (n, (button, label)) in t.buttons.iter().enumerate() {
            let filled = n == 0 && *button != Button::Deny;
            let fmt = if filled { &fonts.f12b } else { &fonts.f12 };
            let (layout, w, h) = fonts.text(fmt, label, NO_WRAP)?;
            let bw = (w + 2.0 * BUTTON_PAD_X).max(BUTTON_MIN_W);
            let left = if *button == Button::Deny {
                (right - bw).max(x)
            } else {
                x
            };
            let ink = if filled {
                Ink::OnAccent
            } else if *button == Button::Deny {
                Ink::Critical
            } else {
                Ink::Accent
            };
            buttons.push(ButtonAt {
                button: *button,
                filled,
                rect: rect(left, y, bw, BUTTON_H),
                label: Label {
                    layout,
                    x: left + (bw - w) / 2.0,
                    y: y + (BUTTON_H - h) / 2.0,
                    h,
                    ink,
                    tints: Vec::new(),
                    link: None,
                    clip: None,
                },
            });
            x = left + bw + BUTTON_GAP;
        }
        y += BUTTON_H;
    }
    y += PAD_BOTTOM;
    Ok(Layout {
        parts: b.parts,
        labels: b.labels,
        pill,
        buttons,
        wholes: b.wholes,
        countdown,
        header: rect(0.0, 0.0, client_w, header_h),
        height: y,
        code_h,
    })
}

/// Where the window draws ([`State::make_surface`]).
enum Surface {
    /// A render target of the window: Direct2D's choice (the GPU when there is one), presented at the display's
    /// refresh.
    Hwnd(ID2D1HwndRenderTarget),
    /// A DC render target on Direct2D's software renderer, bound to the window's device context in WM_PAINT: no swap
    /// chain and no wait for the display's refresh (the relay's windows).
    Dc(ID2D1DCRenderTarget),
}

impl Surface {
    fn rt(&self) -> &ID2D1RenderTarget {
        match self {
            Surface::Hwnd(t) => t,
            Surface::Dc(t) => t,
        }
    }
}

struct State {
    d2d: ID2D1Factory,
    /// The dashes of the prompt in the band's picture.
    dash: Option<ID2D1StrokeStyle>,
    target: Option<Surface>,
    fonts: Fonts,
    /// The width of the text area (DIPs).
    width: f32,
    /// The tallest client area that fits the work area (DIPs).
    max_h: f32,
    texts: Both,
    /// The language shown.
    lang: Lang,
    layout: Layout,
    show_others: bool,
    theme: Theme,
    /// Resolved palette (preset + overrides) for `(theme, test_mode, pre_stage)`.
    palette: Palette,
    /// Test mode (`OPREASON_TEST_WINDOW=1`): `[TEST]` caption/badge, test palette, dashed border, initially collapsed.
    test_mode: bool,
    /// Automatic pre-stage metadata lookup window: dedicated teal/slate palette and accent outer frame.
    pre_stage: bool,
    /// Accordion collapsed state (header card + optional thin countdown bar only).
    collapsed: bool,
    dpi: u32,
    destroyed: bool,
    /// Draw emoji in color (turned off if drawing fails with it).
    color_fonts: bool,
    /// A frame was drawn and presented (EndDraw succeeded at least once).
    painted: bool,
    /// The op.exe whose end must break a modal loop (moving the window, its system menu).
    watched: Option<HANDLE>,
    /// What the left button went down on (a click is a press and a release on the same word or link).
    pressed: Option<Target>,
    /// Told the language chosen with the switch (taken out while it runs).
    on_choose: Option<Box<dyn FnMut(Lang)>>,
    /// The threads that open links (waited for a moment when the window closes).
    opening: Vec<JoinHandle<()>>,
    /// When the buttons appeared ([`BUTTON_ARMING`]).
    buttons_since: Instant,
    /// The button pressed and released (the answer).
    answer: Option<Button>,
    /// Set when the window came to the front ([`Window::come_forward`]): the window that was in front then (null when
    /// there was none), to give the front back to when this one closes.
    front_before: Option<HWND>,
    /// Draw with Direct2D's software renderer into the window's device context ([`Window::draw_without_gpu`]).
    software: bool,
    /// The end of the answer wait and its length ([`Window::set_deadline`]).
    deadline: Option<(Instant, Duration)>,
    /// The line of the seconds left as last laid out: the seconds and the layout.
    countdown_text: Option<(u64, IDWriteTextLayout)>,
    /// Lit up since then ([`Window::set_alert`]), pulsing when Windows' animation effects are on.
    alert: Option<Instant>,
    pulse: bool,
    /// The full-text window, while it is open, and the row of the view whose line it shows (design
    /// `2026-12-06-relay-full-command-design.md` §5).
    whole: Option<(HWND, usize)>,
}

impl State {
    /// The link under the point (DIPs of the client area): the index of its label. Only the text itself counts
    /// (DirectWrite's hit test), on any of its lines.
    fn link_at(&self, x: f32, y: f32) -> Option<usize> {
        self.layout.labels.iter().enumerate().find_map(|(i, l)| {
            l.link.as_ref()?;
            let (lx, ly) = (x - l.x, y - l.y);
            if lx < 0.0 || ly < 0.0 || ly >= l.h {
                return None;
            }
            let mut trailing = BOOL(0);
            let mut inside = BOOL(0);
            let mut m = DWRITE_HIT_TEST_METRICS::default();
            // SAFETY: a valid layout and out parameters on the stack.
            unsafe {
                l.layout
                    .HitTestPoint(lx, ly, &mut trailing, &mut inside, &mut m)
                    .ok()?;
            }
            inside.as_bool().then_some(i)
        })
    }

    /// What a press or a release at the point is on: the accordion header, the switch's other language, a link, or a
    /// button.
    fn target(&self, x: f32, y: f32) -> Option<Target> {
        if self.layout.header.contains(x, y) {
            return Some(Target::Header);
        }
        self.layout
            .pill
            .as_ref()
            .and_then(|p| look::pill_hit(&p.rects, self.lang, x, y))
            .map(Target::Switch)
            .or_else(|| self.link_at(x, y).map(Target::Link))
            .or_else(|| {
                self.layout
                    .buttons
                    .iter()
                    .position(|b| b.rect.contains(x, y))
                    .map(Target::Button)
            })
            .or_else(|| {
                self.layout
                    .wholes
                    .iter()
                    .position(|w| w.rect.contains(x, y))
                    .map(Target::Whole)
            })
    }

    /// Lays the window out in `lang`. Everything is built before anything is replaced, so a failure keeps the old
    /// layout.
    fn relayout(&mut self, lang: Lang) -> Result<()> {
        let layout = lay_out(
            &self.fonts,
            self.texts.get(lang),
            lang,
            self.width,
            self.show_others,
            self.max_h,
            self.collapsed,
            self.test_mode,
        )?;
        self.layout = layout;
        self.lang = lang;
        self.countdown_text = None;
        Ok(())
    }

    /// Where the window draws: by default a render target of its own (Direct2D's choice: the GPU when there is one,
    /// presented at the display's refresh); for the relay's windows ([`Window::draw_without_gpu`]) a DC render target
    /// on Direct2D's software renderer, and the default only if that cannot be made.
    fn make_surface(&self, hwnd: HWND) -> Result<Surface> {
        if self.software {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: self.dpi as f32,
                dpiY: self.dpi as f32,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            // SAFETY: the properties live across the call.
            if let Ok(t) = unsafe { self.d2d.CreateDCRenderTarget(&props) } {
                return Ok(Surface::Dc(t));
            }
        }
        let mut rc = RECT::default();
        // SAFETY: valid window handle and out parameter.
        unsafe { GetClientRect(hwnd, &mut rc)? };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_UNKNOWN,
                alphaMode: D2D1_ALPHA_MODE_UNKNOWN,
            },
            dpiX: self.dpi as f32,
            dpiY: self.dpi as f32,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: (rc.right - rc.left).max(1) as u32,
                height: (rc.bottom - rc.top).max(1) as u32,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        // SAFETY: properties live across the call.
        Ok(Surface::Hwnd(unsafe {
            self.d2d.CreateHwndRenderTarget(&props, &hprops)?
        }))
    }

    /// The share of the answer wait left and the seconds left (rounded up); all of it before the deadline is known.
    fn left(&self) -> (f32, Option<u64>) {
        match self.deadline {
            Some((end, total)) => {
                let left = end.saturating_duration_since(Instant::now());
                let share = left.as_secs_f32() / total.as_secs_f32().max(0.001);
                (
                    share.clamp(0.0, 1.0),
                    Some(left.as_secs_f32().ceil() as u64),
                )
            }
            None => (1.0, None),
        }
    }

    /// The line of the seconds left, laid out again when the second changed.
    fn countdown_line(&mut self, secs: Option<u64>) -> Result<()> {
        let Some(c) = self.layout.countdown.as_ref().filter(|c| c.show_text) else {
            return Ok(());
        };
        let key = secs.unwrap_or(u64::MAX);
        if self.countdown_text.as_ref().is_some_and(|(s, _)| *s == key) {
            return Ok(());
        }
        let n = secs.map_or_else(|| "…".to_owned(), |s| s.to_string());
        let s = format!("{}{}", c.template.replace("{0}", &n), c.rest);
        let (layout, _, _) = self.fonts.text(&self.fonts.f10, &s, c.w)?;
        self.countdown_text = Some((key, layout));
        Ok(())
    }

    /// Draws a frame: into the window's device context `hdc` of WM_PAINT for a DC render target.
    fn render(&mut self, hwnd: HWND, hdc: HDC) -> Result<()> {
        let busy = Busy::enter(Step::Target);
        if self.target.is_none() {
            self.target = Some(self.make_surface(hwnd)?);
        }
        busy.next(Step::Draw);
        let bound = match self.target.as_ref() {
            Some(Surface::Dc(dc)) => {
                let mut rc = RECT::default();
                // SAFETY: valid window handle, its paint DC and out parameters.
                unsafe { GetClientRect(hwnd, &mut rc).and_then(|()| dc.BindDC(hdc, &rc)) }.is_ok()
            }
            Some(Surface::Hwnd(_)) => true,
            None => return Ok(()),
        };
        if !bound {
            self.target = None;
            return Ok(());
        }
        let (share, secs) = self.left();
        self.countdown_line(secs)?;
        let Some(surface) = self.target.as_ref() else {
            return Ok(());
        };
        let t = surface.rt();
        let p = &self.palette;
        // Brushes, drawing effects and positions first, so that nothing can return between BeginDraw and EndDraw.
        let mut brushes: Vec<ID2D1SolidColorBrush> = Vec::with_capacity(Ink::ALL.len());
        for ink in Ink::ALL {
            // SAFETY: the color lives across the call.
            brushes.push(unsafe { t.CreateSolidColorBrush(&color(ink.rgb(p), 1.0), None)? });
        }
        let brush = |i: Ink| &brushes[Ink::ALL.iter().position(|x| *x == i).unwrap_or(0)];
        let mut faint = Vec::new();
        for part in &self.layout.parts {
            faint.push(match part {
                Part::Box {
                    fill: Some((ink, alpha)),
                    ..
                } if *alpha < 1.0 => {
                    // SAFETY: the color lives across the call.
                    Some(unsafe { t.CreateSolidColorBrush(&color(ink.rgb(p), *alpha), None)? })
                }
                _ => None,
            });
        }
        for l in &self.layout.labels {
            for (start, len, ink) in &l.tints {
                // SAFETY: a valid layout and a brush of this target; the range is inside its text.
                unsafe {
                    l.layout.SetDrawingEffect(
                        brush(*ink),
                        DWRITE_TEXT_RANGE {
                            startPosition: *start,
                            length: *len,
                        },
                    )?;
                }
            }
        }
        // the lit border, at its opacity now (a pulse a second)
        let alert = match self.alert {
            Some(since) => {
                let opacity = if self.pulse {
                    let phase = since.elapsed().as_secs_f32() * std::f32::consts::TAU;
                    0.55 + 0.45 * (0.5 + 0.5 * phase.cos())
                } else {
                    1.0
                };
                // SAFETY: the color lives across the call.
                Some(unsafe { t.CreateSolidColorBrush(&color(p.caution, opacity), None)? })
            }
            None => None,
        };
        let client = Rect {
            left: 0.0,
            top: 0.0,
            right: PAD_LEFT + self.width + PAD_RIGHT,
            bottom: self.layout.height,
        };
        let pressed = match self.pressed {
            Some(Target::Button(i)) => Some(i),
            _ => None,
        };
        let pressed_whole = match self.pressed {
            Some(Target::Whole(i)) => Some(i),
            _ => None,
        };
        let options = if self.color_fonts {
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
        } else {
            D2D1_DRAW_TEXT_OPTIONS_NONE
        };
        let dash = self.dash.as_ref();
        let text = |l: &Label| {
            // SAFETY: (caller) inside BeginDraw and EndDraw, with a brush of this target.
            unsafe {
                if let Some(c) = l.clip {
                    t.PushAxisAlignedClip(&d2d_rect(c), D2D1_ANTIALIAS_MODE_ALIASED);
                }
                t.DrawTextLayout(Vector2 { X: l.x, Y: l.y }, &l.layout, brush(l.ink), options);
                if l.clip.is_some() {
                    t.PopAxisAlignedClip();
                }
            }
        };
        // SAFETY: Direct2D drawing between BeginDraw and EndDraw on the target we own.
        let r = unsafe {
            t.BeginDraw();
            t.Clear(Some(&color(p.background, 1.0)));
            for (part, faint) in self.layout.parts.iter().zip(&faint) {
                match part {
                    Part::Box {
                        r,
                        radius,
                        fill,
                        stroke,
                        dashed,
                    } => {
                        let rr = rounded(*r, *radius);
                        if let Some((ink, _)) = fill {
                            t.FillRoundedRectangle(&rr, faint.as_ref().unwrap_or(brush(*ink)));
                        }
                        if let Some((ink, width)) = stroke {
                            let style = if *dashed { dash } else { None };
                            t.DrawRoundedRectangle(&rr, brush(*ink), *width, style);
                        }
                    }
                    Part::Dot {
                        cx,
                        cy,
                        r,
                        fill,
                        stroke,
                    } => {
                        let e = D2D1_ELLIPSE {
                            point: Vector2 { X: *cx, Y: *cy },
                            radiusX: *r,
                            radiusY: *r,
                        };
                        if let Some(ink) = fill {
                            t.FillEllipse(&e, brush(*ink));
                        }
                        if let Some((ink, width)) = stroke {
                            t.DrawEllipse(&e, brush(*ink), *width, None);
                        }
                    }
                    Part::Line { a, b, ink, width } => {
                        t.DrawLine(
                            Vector2 { X: a.0, Y: a.1 },
                            Vector2 { X: b.0, Y: b.1 },
                            brush(*ink),
                            *width,
                            None,
                        );
                    }
                }
            }
            for l in &self.layout.labels {
                text(l);
            }
            if let Some(c) = &self.layout.countdown {
                t.FillRoundedRectangle(&rounded(c.bar, BAR_H / 2.0), brush(Ink::Line));
                let filled = Rect {
                    right: c.bar.left + (c.bar.right - c.bar.left) * share,
                    ..c.bar
                };
                if share > 0.0 {
                    t.FillRoundedRectangle(&rounded(filled, BAR_H / 2.0), brush(Ink::Caution));
                }
                if c.show_text
                    && let Some((_, layout)) = &self.countdown_text
                {
                    t.DrawTextLayout(
                        Vector2 { X: c.x, Y: c.y },
                        layout,
                        brush(Ink::Secondary),
                        options,
                    );
                }
            }
            if let Some(pill) = &self.layout.pill {
                let all = Rect {
                    left: pill.rects[0].left,
                    ..pill.rects[1]
                };
                t.FillRoundedRectangle(&rounded(all, PILL_H / 2.0), brush(Ink::Surface));
                t.DrawRoundedRectangle(
                    &rounded(inset(all, 0.5), PILL_H / 2.0),
                    brush(Ink::Line),
                    1.0,
                    None,
                );
                let shown = usize::from(self.lang == Lang::Ja);
                t.FillRoundedRectangle(
                    &rounded(inset(pill.rects[shown], 2.0), PILL_H / 2.0 - 2.0),
                    brush(Ink::SwitchShown),
                );
                for name in &pill.names {
                    text(name);
                }
            }
            for (i, b) in self.layout.buttons.iter().enumerate() {
                let rr = rounded(b.rect, BUTTON_RADIUS);
                let (fill, border) = if b.filled {
                    (Ink::Accent, None)
                } else if b.button == Button::Deny {
                    (Ink::Surface, Some(Ink::Critical))
                } else {
                    (Ink::Surface, Some(Ink::Accent))
                };
                t.FillRoundedRectangle(&rr, brush(fill));
                // a pressed button: a wider border, in its label's color (the fill and the label stay)
                if pressed == Some(i) {
                    t.DrawRoundedRectangle(
                        &rounded(inset(b.rect, 1.0), BUTTON_RADIUS - 1.0),
                        brush(b.label.ink),
                        2.0,
                        None,
                    );
                } else if let Some(ink) = border {
                    t.DrawRoundedRectangle(
                        &rounded(inset(b.rect, 0.5), BUTTON_RADIUS),
                        brush(ink),
                        1.0,
                        None,
                    );
                }
                text(&b.label);
            }
            // the buttons of the rows under the commands shown in part: outlined pills, a wider border while pressed
            for (i, w) in self.layout.wholes.iter().enumerate() {
                t.FillRoundedRectangle(&rounded(w.rect, WHOLE_H / 2.0), brush(Ink::Surface));
                let (by, width) = if pressed_whole == Some(i) {
                    (1.0, 2.0)
                } else {
                    (0.5, 1.0)
                };
                t.DrawRoundedRectangle(
                    &rounded(inset(w.rect, by), WHOLE_H / 2.0 - by),
                    brush(Ink::Accent),
                    width,
                    None,
                );
                text(&w.label);
            }
            if let Some(lit) = &alert {
                t.DrawRoundedRectangle(
                    &rounded(inset(client, ALERT_W / 2.0), 6.0),
                    lit,
                    ALERT_W,
                    None,
                );
            } else if self.test_mode {
                t.DrawRoundedRectangle(
                    &rounded(inset(client, 1.0), 4.0),
                    brush(Ink::Line),
                    2.0,
                    dash,
                );
            } else if self.pre_stage {
                t.DrawRoundedRectangle(
                    &rounded(inset(client, 1.0), 4.0),
                    brush(Ink::Accent),
                    2.0,
                    None,
                );
            }
            t.EndDraw(None, None)
        };
        if r.is_ok() {
            self.painted = true;
        } else {
            // D2DERR_RECREATE_TARGET and friends: rebuild the target. The first failure also turns color fonts off
            // and paints again; after that, wait for the next paint request rather than loop.
            self.target = None;
            if self.color_fonts {
                self.color_fonts = false;
                // SAFETY: valid window handle.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
        }
        Ok(())
    }
}

fn d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn rounded(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: d2d_rect(r),
        radiusX: radius,
        radiusY: radius,
    }
}

fn inset(r: Rect, by: f32) -> Rect {
    Rect {
        left: r.left + by,
        top: r.top + by,
        right: r.right - by,
        bottom: r.bottom - by,
    }
}

/// Makes the process per-monitor DPI aware (V2). The manifest says the same; this covers a build without it.
pub fn set_dpi_awareness() {
    // SAFETY: process-wide setting; failure (already set by the manifest) is fine.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn register_class() -> Result<()> {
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
            // Another thread of the relay registered it first
            if e.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
                return Err(e);
            }
        }
    }
    let _ = DONE.set(true);
    Ok(())
}

/// The user's locale name, NUL-terminated (the text formats' locale).
pub(super) fn locale() -> Vec<u16> {
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH long.
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if n <= 0 {
        return "en-US\0".encode_utf16().collect();
    }
    buf[..n as usize].to_vec()
}

/// A Segoe UI text format that wraps words.
pub(super) fn format(
    dw: &IDWriteFactory,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
    locale: &[u16],
) -> Result<IDWriteTextFormat> {
    format_in(dw, w!("Segoe UI"), weight, size, locale)
}

/// A text format of `family` that wraps words.
pub(super) fn format_in(
    dw: &IDWriteFactory,
    family: PCWSTR,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
    locale: &[u16],
) -> Result<IDWriteTextFormat> {
    // SAFETY: the strings are NUL-terminated and outlive the call.
    unsafe {
        let f = dw.CreateTextFormat(
            family,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(locale.as_ptr()),
        )?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        Ok(f)
    }
}

/// The monospace family of the command (design §4.5): Cascadia Mono when the system has it (Windows 11), else Consolas.
pub(super) fn mono_family(dw: &IDWriteFactory) -> PCWSTR {
    let mut fonts: Option<IDWriteFontCollection> = None;
    // SAFETY: an out parameter on the stack, and plain queries of the collection.
    let cascadia = unsafe {
        dw.GetSystemFontCollection(&mut fonts, false).is_ok()
            && fonts.is_some_and(|c| {
                let mut index = 0u32;
                let mut exists = BOOL(0);
                c.FindFamilyName(w!("Cascadia Mono"), &mut index, &mut exists)
                    .is_ok()
                    && exists.as_bool()
            })
    };
    if cascadia {
        w!("Cascadia Mono")
    } else {
        w!("Consolas")
    }
}

fn scale(dip: f32, dpi: u32) -> i32 {
    (dip * dpi as f32 / 96.0).round() as i32
}

/// The outer size in pixels for a client height in DIPs.
fn outer_size(client_h_dip: f32, dpi: u32) -> Result<(i32, i32)> {
    let mut frame = RECT::default();
    // SAFETY: valid out parameter.
    unsafe { AdjustWindowRectExForDpi(&mut frame, STYLE, false, EX_STYLE, dpi)? };
    let frame_h = frame.bottom - frame.top;
    Ok((scale(OUTER_WIDTH, dpi), scale(client_h_dip, dpi) + frame_h))
}

/// The approval window. Lives on the thread that created it.
pub struct Window {
    hwnd: HWND,
    state: *mut State,
}

impl Window {
    /// Creates the window (hidden) in `lang`. `others` shows the orange line from the start. `on_choose` is told the
    /// language chosen with the switch, after the window has switched.
    pub fn create(
        texts: &Both,
        lang: Lang,
        others: bool,
        on_choose: Box<dyn FnMut(Lang)>,
    ) -> Result<Window> {
        Self::create_with_test_mode(texts, lang, others, on_choose, colors::is_test_window())
    }

    /// Creates the window (hidden) with an explicit `test_mode` flag (`true` opens collapsed with the `[TEST]` badge
    /// and test palette).
    pub fn create_with_test_mode(
        texts: &Both,
        lang: Lang,
        others: bool,
        on_choose: Box<dyn FnMut(Lang)>,
        test_mode: bool,
    ) -> Result<Window> {
        let busy = Busy::enter(Step::Factories);
        register_class()?;
        // SAFETY: factory creation and layout calls with valid arguments; the state pointer is handed to the
        // window and freed in Drop after the window is destroyed.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            busy.next(Step::Layout);
            let fonts = Fonts::new(dw)?;
            let dash = d2d
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_FLAT,
                        endCap: D2D1_CAP_STYLE_FLAT,
                        dashCap: D2D1_CAP_STYLE_FLAT,
                        lineJoin: D2D1_LINE_JOIN_MITER,
                        miterLimit: 10.0,
                        dashStyle: D2D1_DASH_STYLE_DASH,
                        dashOffset: 0.0,
                    },
                    None,
                )
                .ok();

            let screen = super::screen::of_foreground();
            let dpi = screen.dpi;
            let theme = super::theme::current();
            let pre_stage = texts.is_pre_stage();
            let palette = super::theme::configured_palette_for(theme, test_mode, pre_stage);
            let collapsed = test_mode;

            // The text width: the outer width minus the side frames and the padding; the tallest client area that
            // fits the work area with the margins and the frame.
            let mut frame = RECT::default();
            AdjustWindowRectExForDpi(&mut frame, STYLE, false, EX_STYLE, dpi)?;
            let k = 96.0 / dpi.max(1) as f32;
            let width = OUTER_WIDTH - (frame.right - frame.left) as f32 * k - PAD_LEFT - PAD_RIGHT;
            let max_h = (screen.work.bottom - screen.work.top) as f32 * k
                - 2.0 * SCREEN_MARGIN
                - (frame.bottom - frame.top) as f32 * k;

            let layout = lay_out(
                &fonts,
                texts.get(lang),
                lang,
                width,
                others,
                max_h,
                collapsed,
                test_mode,
            )?;
            let title = HSTRING::from(caption_title(&texts.get(lang).title, test_mode));

            let hinstance = GetModuleHandleW(None)?;
            let state = Box::into_raw(Box::new(State {
                d2d,
                dash,
                target: None,
                fonts,
                width,
                max_h,
                texts: texts.clone(),
                lang,
                layout,
                show_others: others,
                theme,
                palette: palette.clone(),
                test_mode,
                pre_stage,
                collapsed,
                dpi,
                destroyed: false,
                color_fonts: true,
                painted: false,
                watched: None,
                pressed: None,
                on_choose: Some(on_choose),
                opening: Vec::new(),
                buttons_since: Instant::now(),
                answer: None,
                front_before: None,
                software: false,
                deadline: None,
                countdown_text: None,
                alert: None,
                pulse: false,
                whole: None,
            }));
            let (w, h) = match outer_size((*state).layout.height, dpi) {
                Ok(s) => s,
                Err(e) => {
                    drop(Box::from_raw(state));
                    return Err(e);
                }
            };
            let area = screen.work;
            let margin = scale(SCREEN_MARGIN, dpi);
            let x = area.right - w - margin;
            let y = area.top + margin;
            busy.next(Step::Create);
            let hwnd = match CreateWindowExW(
                EX_STYLE,
                CLASS_NAME,
                &title,
                STYLE,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(hinstance.into()),
                Some(state as *const c_void),
            ) {
                Ok(h) => h,
                Err(e) => {
                    drop(Box::from_raw(state));
                    return Err(e);
                }
            };
            super::theme::frame_palette(hwnd, &palette);
            if !test_mode && pre_stage {
                super::theme::border(hwnd, Some(palette.accent));
            }
            Ok(Window { hwnd, state })
        }
    }

    /// Shows the window without activating it, then puts it on top (topmost has to be applied after showing).
    pub fn show(&self) {
        let _busy = Busy::enter(Step::Show);
        // SAFETY: valid window handle on its own thread.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// A frame was drawn (what the record calls `shown`).
    pub fn painted(&self) -> bool {
        // SAFETY: `state` stays valid until Drop.
        unsafe { (*self.state).painted }
    }

    /// Watches op.exe from a timer: moving the window or opening its system menu runs a modal loop inside
    /// `DispatchMessageW`, where the caller's wait cannot see op.exe end or Ctrl+C. The timer still runs there and
    /// breaks the loop when either happens. `process` must stay valid while the window lives.
    pub fn watch(&self, process: HANDLE) {
        // SAFETY: `state` stays valid until Drop; the reference ends before SetTimer.
        unsafe {
            (*self.state).watched = Some(process);
            let _ = SetTimer(Some(self.hwnd), WATCH_TIMER, 250, None);
        }
    }

    /// The user closed the window (the call goes on).
    pub fn is_open(&self) -> bool {
        // SAFETY: `state` stays valid until Drop.
        unsafe { !(*self.state).destroyed }
    }

    /// Draws the window with Direct2D's software renderer into its device context at each WM_PAINT (before
    /// [`Window::show`]): no GPU, no swap chain and no wait for the display's refresh. The SSH relay's window stopped
    /// answering at its first frame on a real desktop, with a build that the machine had never run (design
    /// `2026-11-22-front-after-allow-design.md` §12); a window this small draws as fast without the GPU.
    pub fn draw_without_gpu(&self) {
        // SAFETY: `state` stays valid until Drop; no Win32 call while the reference lives.
        unsafe {
            let st = &mut *self.state;
            st.software = true;
            st.target = None;
        }
    }

    /// The end of the answer wait, `total` long (the relay's window that asks): its bar and seconds are drawn from it
    /// and redrawn by a timer.
    pub fn set_deadline(&self, deadline: Instant, total: Duration) {
        // SAFETY: `state` stays valid until Drop; the reference ends before SetTimer.
        unsafe {
            (*self.state).deadline = Some((deadline, total));
            let _ = SetTimer(Some(self.hwnd), COUNTDOWN_TIMER, COUNTDOWN_MS, None);
        }
    }

    /// Lights the window up (a border in the caution color inside it, pulsing unless Windows' animation effects are off,
    /// and the frame's border on Windows 11) or puts it back: 1Password's prompt did not come (design
    /// `2026-11-26-prompt-guide-design.md` §6). Nothing here activates the window.
    pub fn set_alert(&self, on: bool) {
        if !self.is_open() {
            return;
        }
        // SAFETY: `state` stays valid until Drop; the reference ends before the Win32 calls.
        let (changed, border_color) = unsafe {
            let st = &mut *self.state;
            let changed = st.alert.is_some() != on;
            if changed {
                st.alert = on.then(Instant::now);
                st.pulse = on && super::pass_window::animation_on();
            }
            let border = if on {
                Some(st.palette.caution)
            } else if !st.test_mode && st.pre_stage {
                Some(st.palette.accent)
            } else {
                None
            };
            (changed, border)
        };
        if !changed {
            return;
        }
        super::theme::border(self.hwnd, border_color);
        // SAFETY: valid window handle on its own thread.
        unsafe {
            if on && (*self.state).pulse {
                let _ = SetTimer(Some(self.hwnd), ALERT_TIMER, ALERT_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), ALERT_TIMER);
            }
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// The button that was pressed and released, once one was.
    pub fn answer(&self) -> Option<Button> {
        // SAFETY: `state` stays valid until Drop.
        unsafe { (*self.state).answer }
    }

    /// Brings the window to the front and activates it, right after the click on a button that hands an SSH request on
    /// to 1Password (design `2026-11-22-front-after-allow-design.md` §5.1). This process received that click, the last
    /// input, so Windows lets it set the foreground window although the window never activated itself. Remembers the
    /// window that was in front, to give the front back when this one closes. Returns whether the window is in front
    /// now.
    pub fn come_forward(&self) -> bool {
        if !self.is_open() {
            return false;
        }
        // SAFETY: plain queries and a request about our own window, on its thread. No reference into the state is held
        // across them: activating the window runs its procedure.
        let (before, now) = unsafe {
            let before = GetForegroundWindow();
            if before == self.hwnd {
                return true;
            }
            let _ = SetForegroundWindow(self.hwnd);
            (before, GetForegroundWindow())
        };
        let came = now == self.hwnd;
        if came {
            // SAFETY: `state` stays valid until Drop.
            unsafe { (*self.state).front_before = Some(before) };
        }
        came
    }

    /// The window came to the front ([`Window::come_forward`]).
    pub fn came_forward(&self) -> bool {
        // SAFETY: `state` stays valid until Drop.
        unsafe { (*self.state).front_before.is_some() }
    }

    /// Gives the front back to the window that had it before [`Window::come_forward`] (design
    /// `2026-11-22-front-after-allow-design.md` §5.3): only while this window still has the front or no window has it
    /// (1Password's prompt, or a window the person went to, keeps it), and only to a window that is still there, shown
    /// and not minimized. The foreground process may set the foreground window.
    fn give_back(&self) {
        // SAFETY: `state` stays valid until Drop; the value is taken out before the Win32 calls.
        let Some(before) = (unsafe { (*self.state).front_before.take() }) else {
            return;
        };
        // SAFETY: plain queries and a request to Windows; `before` may be stale, which IsWindow answers.
        unsafe {
            let now = GetForegroundWindow();
            if before.is_invalid() || !(now == self.hwnd || now.is_invalid()) {
                return;
            }
            if IsWindow(Some(before)).as_bool()
                && IsWindowVisible(before).as_bool()
                && !IsIconic(before).as_bool()
            {
                let _ = SetForegroundWindow(before);
            }
        }
    }

    /// Fits the window's height to its layout (the top right corner stays) and redraws it.
    fn fit(&self) {
        // SAFETY: `state` stays valid until Drop; the values are read before the Win32 calls, which re-enter the
        // window procedure.
        let (client_h, dpi) = unsafe { ((*self.state).layout.height, (*self.state).dpi) };
        // SAFETY: valid window handle on its own thread.
        unsafe {
            if let Ok((w, h)) = outer_size(client_h, dpi) {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    w,
                    h,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// Puts new texts in (the same window: a changed count of waiting calls, the buttons gone after an answer) and lays
    /// the window out again in the language shown; the top right corner stays.
    pub fn set_texts(&self, texts: &Both) {
        if !self.is_open() {
            return;
        }
        // SAFETY: `state` stays valid until Drop; the reference ends before the Win32 calls, which re-enter the window
        // procedure.
        let (title, palette, border) = unsafe {
            let st = &mut *self.state;
            let old = std::mem::replace(&mut st.texts, texts.clone());
            let had = st.layout.buttons.len();
            if st.relayout(st.lang).is_err() {
                st.texts = old;
                return;
            }
            st.pre_stage = st.texts.is_pre_stage();
            st.palette = super::theme::configured_palette_for(st.theme, st.test_mode, st.pre_stage);
            // the same buttons (a new count of waiting calls): a press in progress stays; new buttons arm again
            if st.layout.buttons.len() != had {
                st.pressed = None;
                st.buttons_since = Instant::now();
            }
            let border = if st.alert.is_some() {
                Some(st.palette.caution)
            } else if !st.test_mode && st.pre_stage {
                Some(st.palette.accent)
            } else {
                None
            };
            (
                HSTRING::from(caption_title(&st.texts.get(st.lang).title, st.test_mode)),
                st.palette.clone(),
                border,
            )
        };
        super::theme::frame_palette(self.hwnd, &palette);
        super::theme::border(self.hwnd, border);
        // SAFETY: valid window handle on its own thread.
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &title);
        }
        self.fit();
    }

    /// Shows or hides the "other op.exe" line and fits the height.
    pub fn set_others(&self, show: bool) {
        if !self.is_open() {
            return;
        }
        // Read what we need, then call Win32 without holding a reference into the state: SetWindowPos runs the
        // window procedure, which takes its own reference.
        // SAFETY: `state` stays valid until Drop; the reference ends before the calls below.
        let changed = unsafe {
            let st = &mut *self.state;
            if st.show_others == show {
                false
            } else {
                st.show_others = show;
                let lang = st.lang;
                st.relayout(lang).is_ok()
            }
        };
        if changed {
            self.fit();
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // The front goes back first, while this window may still have it.
        self.give_back();
        // SAFETY: destroy the window first (its procedure reads the state), then free the state.
        let opening = unsafe {
            if !(*self.state).destroyed {
                let _ = DestroyWindow(self.hwnd);
            }
            let opening = std::mem::take(&mut (*self.state).opening);
            drop(Box::from_raw(self.state));
            opening
        };
        // A link clicked just before the call ended: give the shell a moment to hand it on.
        let t0 = Instant::now();
        for t in opening {
            while !t.is_finished() && t0.elapsed() < OPENING_WAIT {
                std::thread::sleep(Duration::from_millis(20));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

/// The process of the window in front, 0 when there is none.
pub fn front_pid() -> u32 {
    let mut pid = 0u32;
    // SAFETY: plain queries with an out parameter on the stack; a null window gives no process.
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_invalid() {
            GetWindowThreadProcessId(fg, Some(&mut pid));
        }
    }
    pid
}

/// Lets the process `pid` set the foreground window until the next input that is not for it (1Password, to bring its
/// prompt in front of a window that came to the front; design `2026-11-22-front-after-allow-design.md` §5.2). Only the
/// process that may set the foreground window itself can hand that on.
pub fn let_come_forward(pid: u32) {
    // SAFETY: a plain call without pointers.
    unsafe {
        let _ = AllowSetForegroundWindow(pid);
    }
}

/// Handles every queued message of this thread.
pub fn pump() {
    let mut msg = MSG::default();
    // SAFETY: standard message loop on the calling thread.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// The point of a mouse message in DIPs of the client area.
fn dip_point(lparam: LPARAM, dpi: u32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16;
    let k = 96.0 / dpi.max(1) as f32;
    (f32::from(x) * k, f32::from(y) * k)
}

/// Whether the mouse pointer is on the switch's other language, a link or a button.
///
/// # Safety
///
/// `ptr` is the window's state.
unsafe fn pointer_on_target(hwnd: HWND, ptr: *mut State) -> bool {
    let mut pt = POINT::default();
    // SAFETY: valid window handle and out parameter.
    let found = unsafe { GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).as_bool() };
    if !found {
        return false;
    }
    // SAFETY: (caller) a valid state; the reference ends in this function.
    let st = unsafe { &*ptr };
    let k = 96.0 / st.dpi.max(1) as f32;
    st.target(pt.x as f32 * k, pt.y as f32 * k).is_some()
}

/// Switches the window to `lang` (texts, caption, height) and then tells the owner. Nothing here activates the
/// window: the caption and the size change with SWP_NOACTIVATE, and the click never activated it (MA_NOACTIVATE).
///
/// # Safety
///
/// `ptr` is the window's state, and no reference into it is held by the caller: the calls below re-enter the window
/// procedure.
unsafe fn choose(hwnd: HWND, ptr: *mut State, lang: Lang) {
    // SAFETY: (caller) a valid state; the reference ends before the Win32 calls.
    let (title, client_h, dpi) = unsafe {
        let st = &mut *ptr;
        if st.relayout(lang).is_err() {
            return;
        }
        (
            HSTRING::from(caption_title(&st.texts.get(lang).title, st.test_mode)),
            st.layout.height,
            st.dpi,
        )
    };
    // SAFETY: valid window handle on its own thread.
    unsafe {
        let _ = SetWindowTextW(hwnd, &title);
        if let Ok((w, h)) = outer_size(client_h, dpi) {
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                w,
                h,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    // the full-text window follows the language (design `2026-12-06-relay-full-command-design.md` §5.2)
    // SAFETY: (caller) a valid state; the reference ends before the Win32 calls.
    let update = unsafe {
        let st = &*ptr;
        st.whole.and_then(|(h, index)| {
            let w = st.texts.get(lang).view.wholes.get(index)?;
            Some((h, whole::Content::of(w)))
        })
    };
    if let Some((h, content)) = update {
        // the same line in the other language: the reader keeps their place
        whole::set(h, &content, true);
    }
    // The callback is taken out of the state while it runs, so that no reference into the state is held then.
    // SAFETY: (caller) the state stays valid until the window is dropped, which cannot happen during this message.
    let callback = unsafe { (*ptr).on_choose.take() };
    if let Some(mut tell) = callback {
        tell(lang);
        // SAFETY: as above.
        unsafe { (*ptr).on_choose = Some(tell) };
    }
}

/// Toggles the window between its compact header card and full expanded view without activating it or changing its
/// width.
///
/// # Safety
///
/// `ptr` is the window's state, and no reference into it is held by the caller: the calls below re-enter the window
/// procedure.
unsafe fn toggle_collapsed(hwnd: HWND, ptr: *mut State) {
    // SAFETY: (caller) a valid state; the reference ends before the Win32 calls.
    let resized = unsafe {
        let st = &mut *ptr;
        st.collapsed = !st.collapsed;
        if st.relayout(st.lang).is_err() {
            st.collapsed = !st.collapsed;
            None
        } else {
            Some((st.layout.height, st.dpi))
        }
    };
    let Some((client_h, dpi)) = resized else {
        return;
    };
    // SAFETY: valid window handle on its own thread.
    unsafe {
        if let Ok((w, h)) = outer_size(client_h, dpi) {
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                w,
                h,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Opens the full text of the row `i` in the full-text window, or puts it there when that window is open. The text is
/// built here, when the row's button was pressed (design `2026-12-06-relay-full-command-design.md` §5). Nothing here
/// activates either window.
///
/// # Safety
///
/// `ptr` is the window's state, and no reference into it is held by the caller: the calls below send messages.
unsafe fn open_whole(hwnd: HWND, ptr: *mut State, i: usize) {
    // SAFETY: (caller) a valid state; the reference ends before the Win32 calls.
    let picked = unsafe {
        let st = &*ptr;
        // the question has its answer (a click on a row in the same batch of messages as the answer's): nothing opens
        if st.answer.is_some() {
            return;
        }
        st.layout.wholes.get(i).and_then(|at| {
            let w = st.texts.get(st.lang).view.wholes.get(at.index)?;
            Some((
                at.index,
                whole::Content::of(w),
                st.theme,
                mono_family(&st.fonts.dw),
                st.whole.map(|(h, _)| h),
            ))
        })
    };
    let Some((index, content, theme, mono, open)) = picked else {
        return;
    };
    // SAFETY: a plain query; a stale handle answers false.
    let open = open.filter(|&h| unsafe { IsWindow(Some(h)) }.as_bool());
    let shown = match open {
        Some(h) => {
            whole::set(h, &content, false);
            Some(h)
        }
        None => whole::open(hwnd, &content, theme, mono),
    };
    // SAFETY: (caller) as above.
    unsafe { (*ptr).whole = shown.map(|h| (h, index)) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA holds the State pointer from WM_NCCREATE until WM_NCDESTROY; each handler takes a
    // short-lived reference that does not span calls which may re-enter this procedure.
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let _ = (*ptr).render(hwnd, hdc);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_SIZE => {
                // a DC render target is bound to the client area at each paint
                if let Some(Surface::Hwnd(t)) = (*ptr).target.as_ref() {
                    let mut rc = RECT::default();
                    if GetClientRect(hwnd, &mut rc).is_ok() {
                        let _ = t.Resize(&D2D_SIZE_U {
                            width: (rc.right - rc.left).max(1) as u32,
                            height: (rc.bottom - rc.top).max(1) as u32,
                        });
                    }
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let dpi = u32::from((wparam.0 & 0xFFFF) as u16);
                {
                    let st = &mut *ptr;
                    st.dpi = dpi;
                    if let Some(t) = st.target.as_ref() {
                        t.rt().SetDpi(dpi as f32, dpi as f32);
                    }
                }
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
                LRESULT(0)
            }
            // Windows' app mode changed: the frame and the colors follow, the layout stays
            WM_SETTINGCHANGE if super::theme::changed(lparam) => {
                let now = super::theme::current();
                let updated = {
                    let st = &mut *ptr;
                    let changed = st.theme != now;
                    st.theme = now;
                    if changed {
                        st.palette =
                            super::theme::configured_palette_for(now, st.test_mode, st.pre_stage);
                        let border = if st.alert.is_some() {
                            Some(st.palette.caution)
                        } else if !st.test_mode && st.pre_stage {
                            Some(st.palette.accent)
                        } else {
                            None
                        };
                        Some((st.palette.clone(), border))
                    } else {
                        None
                    }
                };
                if let Some((palette, border)) = updated {
                    super::theme::frame_palette(hwnd, &palette);
                    super::theme::border(hwnd, border);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // The hand over the header, switch's other language, links and buttons; elsewhere the class's arrow.
            WM_SETCURSOR
                if (lparam.0 & 0xFFFF) as u32 == HTCLIENT && pointer_on_target(hwnd, ptr) =>
            {
                match LoadCursorW(None, IDC_HAND) {
                    Ok(hand) => {
                        SetCursor(Some(hand));
                        LRESULT(1)
                    }
                    Err(_) => DefWindowProcW(hwnd, msg, wparam, lparam),
                }
            }
            WM_LBUTTONDOWN => {
                let capture = {
                    let st = &mut *ptr;
                    let (x, y) = dip_point(lparam, st.dpi);
                    let target = st.target(x, y);
                    let early = matches!(target, Some(Target::Button(_) | Target::Whole(_)))
                        && st.buttons_since.elapsed() < BUTTON_ARMING;
                    st.pressed = if early { None } else { target };
                    matches!(
                        st.pressed,
                        Some(Target::Header | Target::Button(_) | Target::Whole(_))
                    )
                };
                if capture {
                    // the release comes here even outside the window, so that only a press and a release on the
                    // same target acts
                    SetCapture(hwnd);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                let had_capture = {
                    let st = &mut *ptr;
                    let was = matches!(
                        st.pressed,
                        Some(Target::Header | Target::Button(_) | Target::Whole(_))
                    );
                    if was {
                        st.pressed = None;
                    }
                    was
                };
                if had_capture {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (chosen, had_capture) = {
                    let st = &mut *ptr;
                    let (x, y) = dip_point(lparam, st.dpi);
                    let pressed = st.pressed.take();
                    (
                        st.target(x, y).filter(|t| pressed == Some(*t)),
                        matches!(
                            pressed,
                            Some(Target::Header | Target::Button(_) | Target::Whole(_))
                        ),
                    )
                };
                if had_capture {
                    let _ = ReleaseCapture();
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                match chosen {
                    Some(Target::Header) => toggle_collapsed(hwnd, ptr),
                    Some(Target::Switch(lang)) => choose(hwnd, ptr, lang),
                    Some(Target::Link(i)) => {
                        let st = &mut *ptr;
                        if let Some(url) = st.layout.labels.get(i).and_then(|l| l.link.clone())
                            && let Some(t) = super::shell::open_item(&url)
                        {
                            st.opening.push(t);
                        }
                    }
                    Some(Target::Button(i)) => {
                        // the answer; the full-text window goes with the question: after a click that allows,
                        // 1Password's prompt comes (design `2026-12-06-relay-full-command-design.md` §5.3)
                        let popup = {
                            let st = &mut *ptr;
                            if st.answer.is_none() {
                                st.answer = st.layout.buttons.get(i).map(|b| b.button);
                            }
                            st.whole.take()
                        };
                        if let Some((h, _)) = popup {
                            whole::close(h);
                        }
                    }
                    Some(Target::Whole(i)) => open_whole(hwnd, ptr, i),
                    None => {}
                }
                LRESULT(0)
            }
            // the full-text window closed: forgotten, and the buttons take no press for a moment, so that a double
            // click on its close button does not answer (design `2026-12-06-relay-full-command-design.md` §5.4)
            whole::CLOSED => {
                let st = &mut *ptr;
                if st.whole.is_some_and(|(h, _)| h.0 as isize == lparam.0) {
                    st.whole = None;
                }
                st.buttons_since = Instant::now();
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == WATCH_TIMER => {
                let ended = (*ptr)
                    .watched
                    .is_some_and(|h| WaitForSingleObject(h, 0) == WAIT_OBJECT_0);
                if ended || super::console::interrupted() {
                    // end a menu loop and a move/size loop, so that the caller's wait runs again
                    let _ = EndMenu();
                    let _ = SendMessageW(hwnd, WM_CANCELMODE, None, None);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == ALERT_TIMER => {
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == COUNTDOWN_TIMER => {
                if (*ptr).layout.countdown.is_some() {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                } else {
                    let _ = KillTimer(Some(hwnd), COUNTDOWN_TIMER);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                (*ptr).destroyed = true;
                (*ptr).target = None;
                LRESULT(0)
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// The rows under the commands shown in part and the full-text window, in this process on the desktop (design
/// `2026-12-06-relay-full-command-design.md` §9): Windows only, like this module.
#[cfg(test)]
mod tests {
    use op_reason_core::args;
    use op_reason_core::ssh::call::CMD_MAX;
    use op_reason_core::ssh::wire::Purpose;
    use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory};
    use windows::Win32::UI::Controls::EM_GETSEL;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, VK_ESCAPE};
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GetDlgItem, GetWindow, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        WM_CHAR, WM_KEYDOWN,
    };

    use super::*;
    use crate::relay_opts::Mode;
    use crate::relay_ui::{
        self, COMMAND_SHOWN, Caller, Facts, Line, Phase, Request, Root, Tree, TreeProc,
    };

    /// A call of Claude Code's Bash tool: its root's line a wrapper around a command with `verbose` words `-v`, its ssh
    /// command with `options` options.
    fn facts(verbose: usize, options: usize) -> Facts {
        let root = format!(
            r#"bash -c "source /home/u/.claude/shell-snapshots/snapshot-bash-1-x.sh 2>/dev/null || true && eval 'ssh host sudo tee /etc/app.env {}' && pwd -P >| /tmp/claude-1-cwd""#,
            "-v ".repeat(verbose)
        );
        let command = format!(
            "ssh.exe -T git@github.com {}",
            "-o SendEnv=*** ".repeat(options)
        );
        let proc = |name: &str, pid: u32| TreeProc {
            name: name.into(),
            pid: Some(pid),
        };
        Facts {
            time: "2026-12-06 09:00:00".into(),
            mode: Mode::PerCall,
            caller: Caller::Claude { pid: Some(4242) },
            root: Some(Root {
                name: "bash.exe".into(),
                pid: 31337,
                cmd: args::clip(&root, CMD_MAX, "…"),
                claude_powershell: false,
            }),
            herdr: None,
            distro: None,
            place: None,
            reason: "write the runner's settings".into(),
            reason_source: None,
            command: args::clip(&command, COMMAND_SHOWN, "…"),
            destination: Some("host".into()),
            host_key: None,
            forwarded: None,
            request: Request::Sign {
                purpose: Purpose::UserAuth { user: "git".into() },
                comment: None,
                fingerprint: "SHA256:k".into(),
            },
            limit_minutes: 60,
            waiting: 0,
            terminal: false,
            single: false,
            tree: Some(Tree {
                head: Some(proc("claude.exe", 4242)),
                between: vec![proc("git.exe", 31400)],
                unseen: false,
                client: Some(proc("ssh.exe", 31500)),
            }),
            per_ssh: false,
            root_line: Some(Line::whole(&root)),
            command_line: Some(Line::whole(&command)),
        }
    }

    fn pump_for(d: Duration) {
        let t0 = Instant::now();
        while t0.elapsed() < d {
            pump();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The approval window of `f` that asks, shown and drawn, its buttons armed.
    fn window(f: &Facts) -> Window {
        window_in(f, Phase::Ask)
    }

    /// The approval window of `f` in `phase`, shown and drawn, its buttons armed.
    fn window_in(f: &Facts, phase: Phase) -> Window {
        let w = Window::create_with_test_mode(
            &relay_ui::both(f, phase),
            Lang::En,
            false,
            Box::new(|_| {}),
            false,
        )
        .expect("the window");
        w.draw_without_gpu();
        w.show();
        pump_for(BUTTON_ARMING + Duration::from_millis(150));
        w
    }

    /// What the test reads of the window's state; no reference is kept across a message.
    fn wholes(w: &Window) -> Vec<Rect> {
        // SAFETY: the state is valid while the window lives; the reference ends here.
        unsafe { (*w.state).layout.wholes.iter().map(|x| x.rect).collect() }
    }

    fn buttons(w: &Window) -> Vec<Rect> {
        // SAFETY: as above.
        unsafe { (*w.state).layout.buttons.iter().map(|b| b.rect).collect() }
    }

    fn popup(w: &Window) -> Option<(HWND, usize)> {
        // SAFETY: as above.
        unsafe { (*w.state).whole }
    }

    /// A press and a release at the middle of `r` (DIPs of the client area), as the mouse sends them.
    fn click(w: &Window, r: Rect) {
        // SAFETY: as above.
        let k = unsafe { (*w.state).dpi } as f32 / 96.0;
        let x = (((r.left + r.right) / 2.0) * k).round() as isize;
        let y = (((r.top + r.bottom) / 2.0) * k).round() as isize;
        let at = LPARAM((y << 16) | (x & 0xFFFF));
        // SAFETY: messages to a window of this thread.
        unsafe {
            SendMessageW(w.hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(at));
            SendMessageW(w.hwnd, WM_LBUTTONUP, Some(WPARAM(0)), Some(at));
        }
        pump();
    }

    fn text_of(h: HWND) -> String {
        // SAFETY: plain queries into a buffer of the length asked for.
        unsafe {
            let n = GetWindowTextLengthW(h).max(0) as usize;
            let mut buf = vec![0u16; n + 1];
            let got = GetWindowTextW(h, &mut buf).max(0) as usize;
            String::from_utf16_lossy(&buf[..got])
        }
    }

    fn alive(h: HWND) -> bool {
        // SAFETY: a plain query.
        unsafe { IsWindow(Some(h)).as_bool() }
    }

    fn edit_of(popup: HWND) -> HWND {
        // SAFETY: a plain query.
        unsafe { GetDlgItem(Some(popup), i32::from(whole::ID_TEXT)) }.expect("the edit control")
    }

    #[test]
    fn a_rows_button_opens_the_full_text_in_a_window_of_its_own() {
        let f = facts(400, 40);
        let view = relay_ui::both(&f, Phase::Ask).en.view;
        let w = window(&f);
        let rows = wholes(&w);
        assert_eq!(rows.len(), 2, "the root's line and the ssh command");
        let (before, buttons_before) = (rows.clone(), buttons(&w));
        click(&w, rows[0]);
        let (h, index) = popup(&w).expect("the full-text window");
        assert_eq!(index, 0);
        assert!(alive(h));
        // SAFETY: plain queries.
        unsafe {
            assert_eq!(
                GetWindow(h, GW_OWNER).ok(),
                Some(w.hwnd),
                "the approval window owns it"
            );
            assert_ne!(GetActiveWindow(), h, "it opened without taking the focus");
            assert!(IsWindowVisible(h).as_bool());
            let (mut mine, mut owner) = (RECT::default(), RECT::default());
            let _ = GetWindowRect(h, &mut mine);
            let _ = GetWindowRect(w.hwnd, &mut owner);
            assert!(
                mine.right <= owner.left,
                "at the left of the approval window: {mine:?} {owner:?}"
            );
        }
        assert_eq!(
            text_of(edit_of(h)),
            view.wholes[0].text(),
            "built when pressed"
        );
        assert_eq!(text_of(h), "Root command in full · bash.exe (pid 31337)");
        assert_eq!(buttons(&w), buttons_before, "the buttons where they were");
        assert_eq!(wholes(&w), before);
        assert_eq!(w.answer(), None, "a row's button answers nothing");
        // the other row: the same window, the other line
        click(&w, rows[1]);
        assert_eq!(popup(&w), Some((h, 1)));
        assert_eq!(text_of(edit_of(h)), view.wholes[1].text());
        assert_eq!(text_of(h), "ssh command in full");
    }

    #[test]
    fn after_the_full_text_closes_the_buttons_take_no_press_for_a_moment() {
        let w = window(&facts(400, 40));
        click(&w, wholes(&w)[0]);
        let (h, _) = popup(&w).expect("the full-text window");
        // SAFETY: a message to a window of this thread.
        unsafe {
            SendMessageW(h, WM_CLOSE, None, None);
        }
        pump();
        assert!(!alive(h));
        assert_eq!(popup(&w), None, "forgotten");
        let allow = buttons(&w)[0];
        click(&w, allow);
        assert_eq!(
            w.answer(),
            None,
            "a press right after it closed is not counted"
        );
        pump_for(BUTTON_ARMING + Duration::from_millis(150));
        click(&w, allow);
        assert_eq!(w.answer(), Some(Button::Allow));
    }

    #[test]
    fn an_answer_or_the_end_of_the_approval_window_closes_it() {
        let w = window(&facts(400, 40));
        click(&w, wholes(&w)[1]);
        let (h, _) = popup(&w).expect("the full-text window");
        let deny = *buttons(&w).last().expect("Deny");
        click(&w, deny);
        assert_eq!(w.answer(), Some(Button::Deny));
        assert!(!alive(h), "the answer closed it");
        let w = window(&facts(400, 40));
        click(&w, wholes(&w)[0]);
        let (h, _) = popup(&w).expect("the full-text window");
        drop(w);
        assert!(!alive(h), "closed with the approval window");
    }

    #[test]
    fn ctrl_a_selects_all_and_esc_closes_it() {
        let w = window(&facts(400, 40));
        click(&w, wholes(&w)[0]);
        let (h, _) = popup(&w).expect("the full-text window");
        let edit = edit_of(h);
        let (mut start, mut end) = (7u32, 7u32);
        // SAFETY: messages to a window of this thread; the out parameters live across the call.
        unsafe {
            // Ctrl+A, as TranslateMessage hands it on
            SendMessageW(edit, WM_CHAR, Some(WPARAM(1)), Some(LPARAM(0)));
            SendMessageW(
                edit,
                EM_GETSEL,
                Some(WPARAM(&mut start as *mut u32 as usize)),
                Some(LPARAM(&mut end as *mut u32 as isize)),
            );
        }
        assert_eq!((start, end), (0, text_len(edit)), "all of it selected");
        // SAFETY: as above.
        unsafe {
            SendMessageW(
                edit,
                WM_KEYDOWN,
                Some(WPARAM(usize::from(VK_ESCAPE.0))),
                Some(LPARAM(0)),
            );
        }
        pump();
        assert!(!alive(h), "Esc closed it");
        assert_eq!(w.answer(), None);
    }

    fn text_len(h: HWND) -> u32 {
        // SAFETY: a plain query.
        unsafe { GetWindowTextLengthW(h).max(0) as u32 }
    }

    #[test]
    fn a_box_cut_to_fit_a_short_screen_gets_the_row_of_its_line() {
        // the root's line some 800 characters long, its command wrapping onto many lines of the box: under the record's
        // 1000, so the view shows all of it; the ssh command short
        let f = facts(200, 2);
        let both = relay_ui::both(&f, Phase::Ask);
        assert!(
            both.en.view.wholes.iter().all(|w| !w.cut),
            "short lines: {:?}",
            both.en.view.wholes
        );
        // SAFETY: a factory and fonts, as the window makes them.
        let fonts = unsafe {
            Fonts::new(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DirectWrite"))
                .expect("fonts")
        };
        let width = 490.0;
        let tall = lay_out(
            &fonts,
            &both.en,
            Lang::En,
            width,
            false,
            10_000.0,
            false,
            false,
        )
        .expect("layout");
        assert!(tall.wholes.is_empty(), "nothing cut, no row");
        assert!(
            tall.code_h > 6.0 * CODE_SIZE,
            "the box has lines to cut: {}",
            tall.code_h
        );
        // a screen a little shorter than the window without the tree: the box is cut, its row counted in, and it fits
        let no_tree =
            build(&fonts, &both.en, Lang::En, width, false, Fit::NoTree, false).expect("layout");
        let max_h = no_tree.height - 40.0;
        let short = lay_out(
            &fonts,
            &both.en,
            Lang::En,
            width,
            false,
            max_h,
            false,
            false,
        )
        .expect("layout");
        assert_eq!(
            short.wholes.iter().map(|x| x.index).collect::<Vec<_>>(),
            [0],
            "the box cut to fit: the row of its line"
        );
        assert!(
            short.height <= max_h + 1.0,
            "the cut window fits: {} > {max_h}",
            short.height
        );
    }

    #[test]
    fn the_language_switch_puts_the_full_text_in_the_other_language() {
        let w = window(&facts(400, 40));
        click(&w, wholes(&w)[0]);
        let (h, _) = popup(&w).expect("the full-text window");
        assert_eq!(text_of(h), "Root command in full · bash.exe (pid 31337)");
        // SAFETY: the window's own state; no reference is held across the call.
        unsafe { choose(w.hwnd, w.state, Lang::Ja) };
        pump();
        assert_eq!(text_of(h), "起点のコマンドの全文 · bash.exe (pid 31337)");
        assert!(text_of(edit_of(h)).contains("\r\n起点のコマンド行の全体:\r\n"));
        assert_eq!(popup(&w), Some((h, 0)), "the same window, the same line");
    }

    #[test]
    fn the_windows_while_1password_asks_give_the_count_without_a_button() {
        let f = facts(400, 40);
        let w = window(&f);
        click(&w, *buttons(&w).last().expect("Deny"));
        assert_eq!(w.answer(), Some(Button::Deny));
        // the window after an answer, and show-only's
        w.set_texts(&relay_ui::both(&f, Phase::Asking));
        pump();
        assert!(wholes(&w).is_empty(), "no button to press");
        // SAFETY: the state is valid while the window lives; the reference ends here.
        let counts = unsafe {
            (*w.state)
                .texts
                .en
                .view
                .wholes
                .iter()
                .map(|x| (x.count.clone(), x.button.is_none()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            counts,
            [
                ("1,362 chars".to_owned(), true),
                ("626 chars".to_owned(), true)
            ],
            "the counts stay"
        );
        let show = Facts {
            mode: Mode::ShowOnly,
            ..f
        };
        let w = window_in(&show, Phase::Asking);
        assert!(wholes(&w).is_empty(), "show-only: no button either");
    }

    fn header_rect(w: &Window) -> Rect {
        // SAFETY: the state is valid while the window lives; the reference ends here.
        unsafe { (*w.state).layout.header }
    }

    fn outer_rect(h: HWND) -> RECT {
        let mut r = RECT::default();
        // SAFETY: plain query into a stack struct.
        unsafe {
            let _ = GetWindowRect(h, &mut r);
        }
        r
    }

    #[test]
    fn caption_title_includes_app_name_and_test_prefix() {
        assert_eq!(
            caption_title("1Password CLI approval request", false),
            "op-reason — 1Password CLI approval request"
        );
        assert_eq!(
            caption_title("1Password CLI approval request", true),
            "[TEST] op-reason — 1Password CLI approval request"
        );
    }

    #[test]
    fn test_mode_opens_collapsed_and_header_click_toggles_height_without_activating() {
        let f = facts(20, 2);
        let both = relay_ui::both(&f, Phase::Ask);
        let w = Window::create_with_test_mode(&both, Lang::En, false, Box::new(|_| {}), true)
            .expect("test window");
        w.draw_without_gpu();
        w.show();
        pump_for(Duration::from_millis(60));

        assert_eq!(
            text_of(w.hwnd),
            format!("[TEST] op-reason — {}", both.en.title)
        );
        // SAFETY: reading state fields while window lives.
        let (collapsed_init, collapsed_h_dip, has_countdown, switch_hidden) = unsafe {
            let st = &*w.state;
            (
                st.collapsed,
                st.layout.height,
                st.layout.countdown.is_some(),
                st.layout.pill.is_none(),
            )
        };
        assert!(collapsed_init, "test mode opens collapsed");
        assert!(
            (58.0..=84.0).contains(&collapsed_h_dip),
            "compact collapsed height: {collapsed_h_dip}"
        );
        assert!(buttons(&w).is_empty(), "buttons hidden while collapsed");
        assert!(switch_hidden, "language switch hidden while collapsed");
        assert!(has_countdown, "countdown bar kept in collapsed relay card");

        let rect_collapsed = outer_rect(w.hwnd);
        click(&w, header_rect(&w));
        // SAFETY: plain query.
        assert_ne!(
            unsafe { GetActiveWindow() },
            w.hwnd,
            "click did not activate"
        );
        let rect_expanded = outer_rect(w.hwnd);
        assert_eq!(
            rect_expanded.right - rect_expanded.left,
            rect_collapsed.right - rect_collapsed.left,
            "width stays unchanged on expand"
        );
        assert!(
            (rect_expanded.bottom - rect_expanded.top)
                > (rect_collapsed.bottom - rect_collapsed.top) + 120,
            "expanded height is much taller: {rect_expanded:?} vs {rect_collapsed:?}"
        );
        assert!(!buttons(&w).is_empty(), "buttons appear when expanded");

        // Clicking the header again collapses back to the exact compact height.
        click(&w, header_rect(&w));
        let rect_recollapsed = outer_rect(w.hwnd);
        assert_eq!(
            rect_recollapsed.right - rect_recollapsed.left,
            rect_collapsed.right - rect_collapsed.left
        );
        assert_eq!(
            rect_recollapsed.bottom - rect_recollapsed.top,
            rect_collapsed.bottom - rect_collapsed.top
        );
        assert!(buttons(&w).is_empty());
    }

    #[test]
    fn pre_stage_window_draws_teal_palette_switches_language_and_fits_short_screens() {
        use op_reason_core::contract::{Facts as CoreFacts, FactsCaller, Place};

        let core_facts = CoreFacts {
            time: "2027-01-02 19:00:00".into(),
            caller: FactsCaller {
                kind: "claude".into(),
                pid: Some(4242),
                session: Some("demo".into()),
                detail: Some("Windows Terminal".into()),
            },
            herdr: None,
            place: Place {
                repo: Some("pollenjp/op-reason".into()),
                branch: Some("feat/item-links".into()),
                cwd: "~\\work\\op-reason".into(),
            },
            reason: "古いデプロイ用の API token の項目を消す".into(),
            command: "op item delete \"deploy token\" --vault Private".into(),
            notes: Vec::new(),
            refs: None,
            target: None,
        };
        let pre = Both::build_resolve(
            &core_facts,
            &["op item list --vault Private --include-archive --format json".into()],
            &[StepState::Running],
            &["op item delete \"deploy token\" --vault Private".into()],
        );

        // Normal run: opens expanded with dedicated teal (or slate fallback) pre-stage styling and paints cleanly.
        let w = Window::create_with_test_mode(&pre, Lang::Ja, false, Box::new(|_| {}), false)
            .expect("pre-stage window");
        w.draw_without_gpu();
        w.show();
        pump_for(Duration::from_millis(80));
        assert!(w.painted(), "Direct2D painted the pre-stage window");
        assert_eq!(text_of(w.hwnd), "op-reason — リンク表示のための内部取得");
        // SAFETY: reading state while window lives on this thread.
        let (is_pre, bg) = unsafe { ((*w.state).pre_stage, (*w.state).palette.background) };
        assert!(is_pre);
        assert!(
            [
                crate::theme::TEAL_DARK.background,
                crate::theme::TEAL_LIGHT.background,
                crate::theme::SLATE_DARK.background,
                crate::theme::SLATE_LIGHT.background,
            ]
            .contains(&bg),
            "unexpected pre-stage background: {bg:?}"
        );

        // Language switch updates caption and layout without activating.
        // SAFETY: window's own state; no reference held across the call.
        unsafe { choose(w.hwnd, w.state, Lang::En) };
        pump_for(Duration::from_millis(40));
        assert_eq!(
            text_of(w.hwnd),
            "op-reason — Internal lookup for item links"
        );

        // Test mode priority: `[TEST]` caption and TEST palette win when `test_mode` is true.
        let wt = Window::create_with_test_mode(&pre, Lang::En, false, Box::new(|_| {}), true)
            .expect("test pre-stage window");
        wt.draw_without_gpu();
        wt.show();
        pump_for(Duration::from_millis(60));
        assert_eq!(
            text_of(wt.hwnd),
            "[TEST] op-reason — Internal lookup for item links"
        );
        // SAFETY: reading state while window lives.
        let test_bg = unsafe { (*wt.state).palette.background };
        assert!(
            [
                crate::theme::TEST_DARK.background,
                crate::theme::TEST_LIGHT.background,
            ]
            .contains(&test_bg),
            "unexpected test background: {test_bg:?}"
        );

        // Short screen degradation with a 10-call batch and multi-query pre-stage never overflows or panics.
        let many_next: Vec<String> = (1..=10)
            .map(|k| format!("op item delete \"deploy token {k}\" --vault Private"))
            .collect();
        let pre_many = Both::build_resolve(
            &core_facts,
            &[
                "op item list --vault Private --include-archive --format json".into(),
                "op item list --vault Shared --include-archive --format json".into(),
            ],
            &[StepState::Done, StepState::Running],
            &many_next,
        );
        // SAFETY: DirectWrite factory for layout measurement.
        let fonts = unsafe {
            Fonts::new(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DirectWrite"))
                .expect("fonts")
        };
        let full = lay_out(
            &fonts,
            &pre_many.ja,
            Lang::Ja,
            476.0,
            true,
            10_000.0,
            false,
            false,
        )
        .expect("full pre-stage layout");
        let tight = lay_out(
            &fonts,
            &pre_many.ja,
            Lang::Ja,
            476.0,
            true,
            340.0,
            false,
            false,
        )
        .expect("tight pre-stage layout");
        assert!(
            tight.height < full.height,
            "short-screen fit shrinks pre-stage layout ({} < {})",
            tight.height,
            full.height
        );
    }

    #[test]
    fn not_found_suffix_uses_bold_caution_across_single_batch_and_wrapping() {
        use crate::resolve::{Candidate, Outcome, ResolvedCall};
        use crate::ui::BatchStep;
        use op_reason_core::batch::Effect;
        use op_reason_core::contract::{
            Facts as CoreFacts, FactsCaller, ItemTarget, Place, RefSource, Refs,
        };

        let weight_at = |layout: &IDWriteTextLayout, pos: u32| -> DWRITE_FONT_WEIGHT {
            let mut w = DWRITE_FONT_WEIGHT_NORMAL;
            // SAFETY: valid layout and stack out parameter; `pos` is inside the layout's UTF-16 text.
            unsafe {
                layout
                    .GetFontWeight(pos, &mut w, None)
                    .expect("GetFontWeight")
            };
            w
        };
        let metrics_of = |layout: &IDWriteTextLayout| -> DWRITE_TEXT_METRICS {
            let mut m = DWRITE_TEXT_METRICS::default();
            // SAFETY: valid layout and stack out parameter.
            unsafe { layout.GetMetrics(&mut m).expect("GetMetrics") };
            m
        };
        let has_square = |layout: &Layout, ink: Ink| {
            layout.parts.iter().any(|p| {
                matches!(
                    p,
                    Part::Box {
                        r,
                        fill: Some((fill_ink, _)),
                        stroke: None,
                        ..
                    } if *fill_ink == ink
                        && (r.right - r.left - 6.0).abs() < 0.1
                        && (r.bottom - r.top - 6.0).abs() < 0.1
                )
            })
        };

        let long_item = "🔑 very-long-missing-item-name-for-wrap-check-🚀";
        let r = Refs {
            total: 2,
            from: vec![RefSource {
                kind: "file".into(),
                name: Some("app.env.tpl".into()),
            }],
            list: vec![
                "op://$APP_ENV/sentry/dsn".into(),
                "op://Private/missing-secret/token".into(),
            ],
            account: None,
        };
        let core_facts = CoreFacts {
            time: "2027-01-02 21:00:00".into(),
            caller: FactsCaller {
                kind: "claude".into(),
                pid: Some(4242),
                session: Some("demo".into()),
                detail: Some("Windows Terminal".into()),
            },
            herdr: None,
            place: Place {
                repo: Some("pollenjp/op-reason".into()),
                branch: Some("feat/item-links".into()),
                cwd: "~\\work\\op-reason".into(),
            },
            reason: "見つからない項目の強調描画を確認する".into(),
            command: format!("op item delete \"{long_item}\" --vault Private"),
            notes: Vec::new(),
            refs: Some(r.clone()),
            target: Some(ItemTarget {
                kind: "item".into(),
                item: long_item.into(),
                vault: Some("Private".into()),
                account: None,
            }),
        };
        let single_resolved = ResolvedCall {
            target: Some((
                ItemTarget {
                    kind: "item".into(),
                    item: long_item.into(),
                    vault: Some("Private".into()),
                    account: None,
                },
                Outcome::NotFound,
            )),
            refs: Some((
                r,
                vec![
                    ("op://$APP_ENV/sentry/dsn".into(), None),
                    (
                        "op://Private/missing-secret/token".into(),
                        Some(Outcome::NotFound),
                    ),
                ],
            )),
        };
        let single = Both::build_resolved(&core_facts, &single_resolved);

        // SAFETY: DirectWrite factory for layout measurement.
        let fonts = unsafe {
            Fonts::new(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DirectWrite"))
                .expect("fonts")
        };

        // Narrow width forces wrapping on the long emoji+Japanese+ASCII NotFound target line without losing range/height.
        let ja_target_range = single.ja.target.as_ref().unwrap().items[0]
            .caution_utf16_range()
            .expect("ja target range");
        let ja_ref_range = single.ja.refs.as_ref().unwrap().items[1]
            .caution_utf16_range()
            .expect("ja ref range");
        let narrow_ja = lay_out(
            &fonts,
            &single.ja,
            Lang::Ja,
            220.0,
            true,
            10_000.0,
            false,
            false,
        )
        .expect("narrow ja layout");
        let caution_labels: Vec<&Label> = narrow_ja
            .labels
            .iter()
            .filter(|l| {
                l.tints.iter().any(|&(_, _, ink)| ink == Ink::Caution) && l.ink == Ink::Text
            })
            .collect();
        assert_eq!(
            caution_labels.len(),
            2,
            "target NotFound and op:// NotFound (and NOT op://$APP_ENV) get caution tints"
        );
        assert_eq!(
            caution_labels[0].tints,
            vec![(ja_target_range.0, ja_target_range.1, Ink::Caution)]
        );
        assert_eq!(
            caution_labels[1].tints,
            vec![(ja_ref_range.0, ja_ref_range.1, Ink::Caution)]
        );
        let m_wrapped = metrics_of(&caution_labels[0].layout);
        assert!(
            m_wrapped.lineCount >= 2,
            "narrow width wraps long NotFound line: lineCount={}",
            m_wrapped.lineCount
        );
        assert!(
            (caution_labels[0].h - m_wrapped.height).abs() < 0.01,
            "Label.h matches re-measured height after bold: {} vs {}",
            caution_labels[0].h,
            m_wrapped.height
        );
        assert_eq!(
            weight_at(&caution_labels[0].layout, 0),
            DWRITE_FONT_WEIGHT_NORMAL,
            "item name stays normal weight"
        );
        assert_eq!(
            weight_at(&caution_labels[0].layout, ja_target_range.0 - 1),
            DWRITE_FONT_WEIGHT_NORMAL,
            "space before suffix stays normal weight"
        );
        assert_eq!(
            weight_at(&caution_labels[0].layout, ja_target_range.0),
            DWRITE_FONT_WEIGHT_BOLD,
            "em-dash starts bold range"
        );
        assert_eq!(
            weight_at(
                &caution_labels[0].layout,
                ja_target_range.0 + ja_target_range.1 - 1
            ),
            DWRITE_FONT_WEIGHT_BOLD,
            "last char of suffix stays bold"
        );
        assert!(
            has_square(&narrow_ja, Ink::Caution),
            "NotFound row uses Ink::Caution marker"
        );
        assert!(
            has_square(&narrow_ja, Ink::CodePath),
            "plain op://$APP_ENV row keeps Ink::CodePath marker"
        );

        // Batch: step 1 linked, step 2 Waiting NotFound (bold caution), step 3 NotRun NotFound (faint Tertiary).
        let batch_steps = vec![
            BatchStep {
                reason: None,
                command: "op item get \"deploy token\" --vault Private".into(),
                effect: Effect::Read,
            },
            BatchStep {
                reason: None,
                command: "op item delete \"no-such-item-check-i5\" --vault Private".into(),
                effect: Effect::Delete,
            },
            BatchStep {
                reason: None,
                command: "op item delete \"skipped-missing\" --vault Private".into(),
                effect: Effect::Delete,
            },
        ];
        let batch_resolved = vec![
            ResolvedCall {
                target: Some((
                    ItemTarget {
                        kind: "item".into(),
                        item: "deploy token".into(),
                        vault: Some("Private".into()),
                        account: None,
                    },
                    Outcome::Resolved {
                        account_id: Some("ABCDEFGHIJKLMNOPQRSTUVWXYZ".into()),
                        candidate: Candidate {
                            vault_id: "abcdefghijklmnopqrstuvwxyz".into(),
                            vault_name: "Private".into(),
                            item_id: "0123456789abcdefghijklmnop".into(),
                            title: "deploy token".into(),
                        },
                    },
                )),
                refs: None,
            },
            ResolvedCall {
                target: Some((
                    ItemTarget {
                        kind: "item".into(),
                        item: "no-such-item-check-i5".into(),
                        vault: Some("Private".into()),
                        account: None,
                    },
                    Outcome::NotFound,
                )),
                refs: None,
            },
            ResolvedCall {
                target: Some((
                    ItemTarget {
                        kind: "item".into(),
                        item: "skipped-missing".into(),
                        vault: Some("Private".into()),
                        account: None,
                    },
                    Outcome::NotFound,
                )),
                refs: None,
            },
        ];
        let batch = Both::build_batch_resolved(
            &core_facts,
            &batch_steps,
            &batch_resolved,
            &[StepState::Done, StepState::Running, StepState::NotRun],
        );
        let batch_en = lay_out(
            &fonts,
            &batch.en,
            Lang::En,
            476.0,
            true,
            10_000.0,
            false,
            false,
        )
        .expect("batch en layout");
        let en_nf_range = batch.en.view.steps.as_ref().unwrap().items[1].links[0]
            .caution_utf16_range()
            .expect("batch step 2 range");
        let batch_caution: Vec<&Label> = batch_en
            .labels
            .iter()
            .filter(|l| {
                l.ink != Ink::BandText && l.tints.iter().any(|&(_, _, ink)| ink == Ink::Caution)
            })
            .collect();
        assert_eq!(
            batch_caution.len(),
            1,
            "only active NotFound step (not NotRun step) gets bold caution suffix"
        );
        assert_eq!(batch_caution[0].ink, Ink::Text);
        assert_eq!(
            batch_caution[0].tints,
            vec![(en_nf_range.0, en_nf_range.1, Ink::Caution)]
        );
        assert_eq!(
            weight_at(&batch_caution[0].layout, 0),
            DWRITE_FONT_WEIGHT_NORMAL
        );
        assert_eq!(
            weight_at(&batch_caution[0].layout, en_nf_range.0),
            DWRITE_FONT_WEIGHT_BOLD
        );

        // Smoke-paint real Direct2D window for both JA single-call and EN batch with NotFound rows.
        let w = Window::create_with_test_mode(&single, Lang::Ja, false, Box::new(|_| {}), false)
            .expect("single not-found window");
        w.draw_without_gpu();
        w.show();
        pump_for(Duration::from_millis(60));
        assert!(w.painted(), "Direct2D painted single-call NotFound window");

        let wb = Window::create_with_test_mode(&batch, Lang::En, false, Box::new(|_| {}), false)
            .expect("batch not-found window");
        wb.draw_without_gpu();
        wb.show();
        pump_for(Duration::from_millis(60));
        assert!(wb.painted(), "Direct2D painted batch NotFound window");
    }
}
