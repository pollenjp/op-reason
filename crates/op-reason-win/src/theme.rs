//! The looks of `op-reason.exe`'s windows and toasts: dark and light (following Windows' app mode), across the
//! built-in presets (`blue` default for normal windows, `test` default for test windows, plus `amber`, `teal`,
//! `purple`, and `slate`) and optional 11-role user overrides from `settings.json`.

use op_reason_core::colors::{
    Appearance, ColorMode, ColorPreset, ColorRole, ColorsConfig, HexColor, RoleOverrides,
};

/// Windows' app mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

impl Theme {
    /// From `AppsUseLightTheme` (`HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`): 0 is dark;
    /// anything else, a missing value or one that cannot be read is light, Windows' default.
    pub fn from_apps_use_light_theme(value: Option<u32>) -> Theme {
        match value {
            Some(0) => Theme::Dark,
            _ => Theme::Light,
        }
    }

    pub const fn appearance(self) -> Appearance {
        match self {
            Theme::Dark => Appearance::Dark,
            Theme::Light => Appearance::Light,
        }
    }
}

/// A color, eight bits per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// `0xRRGGBB`.
    pub const fn hex(v: u32) -> Rgb {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    pub const fn from_hex_color(c: HexColor) -> Rgb {
        Rgb(c.0, c.1, c.2)
    }

    pub const fn to_hex_color(self) -> HexColor {
        HexColor(self.0, self.1, self.2)
    }

    /// The relative luminance of WCAG 2.x.
    pub fn luminance(self) -> f64 {
        let lin = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.0) + 0.7152 * lin(self.1) + 0.0722 * lin(self.2)
    }

    /// Returns white or black, whichever yields the higher WCAG contrast ratio on `self` (always >= 4.58:1).
    pub fn best_on(self) -> Rgb {
        let white = Rgb::hex(0xffffff);
        let black = Rgb::hex(0x000000);
        if contrast(white, self) >= contrast(black, self) {
            white
        } else {
            black
        }
    }

    /// Whether white has higher contrast than black on `self` (useful for DWM caption dark mode).
    pub fn is_dark(self) -> bool {
        self.best_on() == Rgb::hex(0xffffff)
    }
}

/// The contrast ratio of two colors (WCAG 2.x): 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (a.luminance(), b.luminance());
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The colors of one look, by role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    /// The window background.
    pub background: Rgb,
    /// The clickable accordion header band and Windows 11 DWM caption bar.
    pub header_bg: Rgb,
    /// The title, the reason, chips, the purpose.
    pub text: Rgb,
    /// Labels, the subtitle, the time, notes, "and N more".
    pub secondary: Rgb,
    /// The date, the small facts, the root line (on the background only).
    pub tertiary: Rgb,
    /// Chips, the switch, the toasts, the chevron pill.
    pub surface: Rgb,
    /// Borders of chips, the header divider, the switch, the toasts; the bar's track.
    pub line: Rgb,
    pub code_bg: Rgb,
    pub code_border: Rgb,
    /// The command's words.
    pub code_text: Rgb,
    /// File names, paths and references in the command; the references' squares.
    pub code_path: Rgb,
    /// The app badge, the tile of an `op` call, the program in the command, links, Allow, "the middle of the screen".
    pub accent: Rgb,
    /// On the accent: the app badge label, Allow's text, the lock.
    pub on_accent: Rgb,
    /// The relay's tile, "no reason given", the bar, "the tray", the notes' mark, and "not found" emphasis.
    pub caution: Rgb,
    /// On the caution color: the key, the "!" of a note.
    pub on_caution: Rgb,
    /// The footer, Deny.
    pub critical: Rgb,
    /// The line while other `op.exe` run.
    pub orange: Rgb,
    /// A person's dot; the toasts' "Passed", check, bar and ring.
    pub success: Rgb,
    /// The check on the success color.
    pub on_success: Rgb,
    /// The toasts' ×N tag.
    pub success_tint: Rgb,
    /// Claude Code's dot.
    pub claude: Rgb,
    pub band_bg: Rgb,
    pub band_border: Rgb,
    pub band_title: Rgb,
    pub band_text: Rgb,
    /// The picture in the band: the screen, its frame, the taskbar, the stand, op-reason's window.
    pub pic_screen: Rgb,
    pub pic_frame: Rgb,
    pub pic_taskbar: Rgb,
    pub pic_stand: Rgb,
    pub pic_window: Rgb,
    /// The part of the switch of the language shown.
    pub switch_shown: Rgb,
    /// The band when 1Password's prompt did not come, and the pointer to the tray.
    pub alert_bg: Rgb,
    /// The elbows of the relay's process tree: not text.
    pub tree: Rgb,
    /// The `TEST` badge pill background in test mode.
    pub test_pill_bg: Rgb,
    /// The `TEST` badge pill text in test mode.
    pub test_pill_fg: Rgb,
    /// The `AUTO` / `自動前段` badge pill background in pre-stage windows.
    pub auto_pill_bg: Rgb,
    /// The `AUTO` / `自動前段` badge pill text in pre-stage windows.
    pub auto_pill_fg: Rgb,
    /// The `AUTO` / `自動前段` badge pill border in pre-stage windows.
    pub auto_pill_border: Rgb,
    /// The top calm reassurance banner background in pre-stage windows.
    pub calm_bg: Rgb,
    /// The top calm reassurance banner border in pre-stage windows.
    pub calm_border: Rgb,
    /// The top calm reassurance banner bold lead text in pre-stage windows.
    pub calm_title: Rgb,
    /// The top calm reassurance banner supporting text in pre-stage windows.
    pub calm_text: Rgb,
    /// The top calm reassurance banner shield and check-mark icon in pre-stage windows.
    pub calm_icon: Rgb,
    /// The low-emphasis secondary card background in pre-stage windows.
    pub sub_card_bg: Rgb,
    /// The low-emphasis secondary card border in pre-stage windows.
    pub sub_card_border: Rgb,
}

/// 1Password-aligned blue dark palette (op-reason default).
pub const BLUE_DARK: Palette = Palette {
    background: Rgb::hex(0x0f1a2b),
    header_bg: Rgb::hex(0x162742),
    text: Rgb::hex(0xf1f6ff),
    secondary: Rgb::hex(0x9db7db),
    tertiary: Rgb::hex(0x88a4c9),
    surface: Rgb::hex(0x1b2d47),
    line: Rgb::hex(0x2c4b75),
    code_bg: Rgb::hex(0x0a121f),
    code_border: Rgb::hex(0x254066),
    code_text: Rgb::hex(0xdce8f9),
    code_path: Rgb::hex(0xe5b07b),
    accent: Rgb::hex(0x4ea1ff),
    on_accent: Rgb::hex(0x000000),
    caution: Rgb::hex(0xfbbf24),
    on_caution: Rgb::hex(0x000000),
    critical: Rgb::hex(0xff99a4),
    orange: Rgb::hex(0xffb35c),
    success: Rgb::hex(0x6ccb5f),
    on_success: Rgb::hex(0x000000),
    success_tint: Rgb::hex(0x173222),
    claude: Rgb::hex(0xc8b2ff),
    band_bg: Rgb::hex(0x142947),
    band_border: Rgb::hex(0x2b558c),
    band_title: Rgb::hex(0xdbeafe),
    band_text: Rgb::hex(0x93c5fd),
    pic_screen: Rgb::hex(0x0e1c33),
    pic_frame: Rgb::hex(0x93c5fd),
    pic_taskbar: Rgb::hex(0x2b558c),
    pic_stand: Rgb::hex(0x4b74a8),
    pic_window: Rgb::hex(0x2c4b75),
    switch_shown: Rgb::hex(0x2b456b),
    alert_bg: Rgb::hex(0x332b00),
    tree: Rgb::hex(0x5b7aa3),
    test_pill_bg: Rgb::hex(0x4a1259),
    test_pill_fg: Rgb::hex(0xf5d0fe),
    auto_pill_bg: Rgb::hex(0x0d3b35),
    auto_pill_fg: Rgb::hex(0x99f6e4),
    auto_pill_border: Rgb::hex(0x2dd4bf),
    calm_bg: Rgb::hex(0x113328),
    calm_border: Rgb::hex(0x268c74),
    calm_title: Rgb::hex(0xd1fae5),
    calm_text: Rgb::hex(0x8ce8c8),
    calm_icon: Rgb::hex(0x34d399),
    sub_card_bg: Rgb::hex(0x0c1524),
    sub_card_border: Rgb::hex(0x264269),
};

/// 1Password-aligned blue light palette (op-reason default).
pub const BLUE_LIGHT: Palette = Palette {
    background: Rgb::hex(0xf4f8ff),
    header_bg: Rgb::hex(0xe3effe),
    text: Rgb::hex(0x0f1e36),
    secondary: Rgb::hex(0x456085),
    tertiary: Rgb::hex(0x4c678c),
    surface: Rgb::hex(0xffffff),
    line: Rgb::hex(0xbfd7f7),
    code_bg: Rgb::hex(0xeaf1fb),
    code_border: Rgb::hex(0xc4d9f5),
    code_text: Rgb::hex(0x132642),
    code_path: Rgb::hex(0x824700),
    accent: Rgb::hex(0x0a60d1),
    on_accent: Rgb::hex(0xffffff),
    caution: Rgb::hex(0x8a5200),
    on_caution: Rgb::hex(0xffffff),
    critical: Rgb::hex(0xc42b1c),
    orange: Rgb::hex(0x9e4d00),
    success: Rgb::hex(0x0f7b0f),
    on_success: Rgb::hex(0xffffff),
    success_tint: Rgb::hex(0xdff6dd),
    claude: Rgb::hex(0x6b47b3),
    band_bg: Rgb::hex(0xe0eefe),
    band_border: Rgb::hex(0x9ec5f8),
    band_title: Rgb::hex(0x0b3566),
    band_text: Rgb::hex(0x1f5596),
    pic_screen: Rgb::hex(0xffffff),
    pic_frame: Rgb::hex(0x1f5596),
    pic_taskbar: Rgb::hex(0x9ec5f8),
    pic_stand: Rgb::hex(0x7aa9e6),
    pic_window: Rgb::hex(0xc2d8f5),
    switch_shown: Rgb::hex(0xdbeafe),
    alert_bg: Rgb::hex(0xfff4ce),
    tree: Rgb::hex(0x96b3d6),
    test_pill_bg: Rgb::hex(0xf5d0fe),
    test_pill_fg: Rgb::hex(0x701a75),
    auto_pill_bg: Rgb::hex(0xccfbf1),
    auto_pill_fg: Rgb::hex(0x0f524d),
    auto_pill_border: Rgb::hex(0x0d9488),
    calm_bg: Rgb::hex(0xe3faf2),
    calm_border: Rgb::hex(0x34b399),
    calm_title: Rgb::hex(0x064e3b),
    calm_text: Rgb::hex(0x0f5c4a),
    calm_icon: Rgb::hex(0x0b6e55),
    sub_card_bg: Rgb::hex(0xecf3fc),
    sub_card_border: Rgb::hex(0xb0ccf2),
};

/// Warm amber / gold dark palette.
pub const AMBER_DARK: Palette = Palette {
    background: Rgb::hex(0x211a12),
    header_bg: Rgb::hex(0x302517),
    text: Rgb::hex(0xfff8ec),
    secondary: Rgb::hex(0xd4bc96),
    tertiary: Rgb::hex(0xb59c76),
    surface: Rgb::hex(0x362b1d),
    line: Rgb::hex(0x6b5230),
    code_bg: Rgb::hex(0x16110b),
    code_border: Rgb::hex(0x523f24),
    code_text: Rgb::hex(0xf5ead8),
    code_path: Rgb::hex(0xf5b971),
    accent: Rgb::hex(0xf0a732),
    on_accent: Rgb::hex(0x000000),
    caution: Rgb::hex(0xfde047),
    on_caution: Rgb::hex(0x000000),
    critical: Rgb::hex(0xffa6b0),
    orange: Rgb::hex(0xffbe6b),
    success: Rgb::hex(0x7cd46e),
    on_success: Rgb::hex(0x000000),
    success_tint: Rgb::hex(0x24381d),
    claude: Rgb::hex(0xd2bcff),
    band_bg: Rgb::hex(0x2e2213),
    band_border: Rgb::hex(0x785626),
    band_title: Rgb::hex(0xfef3c7),
    band_text: Rgb::hex(0xfcd34d),
    pic_screen: Rgb::hex(0x1d160e),
    pic_frame: Rgb::hex(0xfcd34d),
    pic_taskbar: Rgb::hex(0x785626),
    pic_stand: Rgb::hex(0x946e38),
    pic_window: Rgb::hex(0x523f24),
    switch_shown: Rgb::hex(0x4d3d29),
    alert_bg: Rgb::hex(0x3a2e08),
    tree: Rgb::hex(0x8c714d),
    test_pill_bg: Rgb::hex(0x4a1259),
    test_pill_fg: Rgb::hex(0xf5d0fe),
    auto_pill_bg: Rgb::hex(0x0d3b35),
    auto_pill_fg: Rgb::hex(0x99f6e4),
    auto_pill_border: Rgb::hex(0x2dd4bf),
    calm_bg: Rgb::hex(0x113328),
    calm_border: Rgb::hex(0x268c74),
    calm_title: Rgb::hex(0xd1fae5),
    calm_text: Rgb::hex(0x8ce8c8),
    calm_icon: Rgb::hex(0x34d399),
    sub_card_bg: Rgb::hex(0x1a140e),
    sub_card_border: Rgb::hex(0x594428),
};

/// Warm amber / gold light palette.
pub const AMBER_LIGHT: Palette = Palette {
    background: Rgb::hex(0xfdf9f2),
    header_bg: Rgb::hex(0xf9eed9),
    text: Rgb::hex(0x291c0d),
    secondary: Rgb::hex(0x6b5336),
    tertiary: Rgb::hex(0x735a3c),
    surface: Rgb::hex(0xffffff),
    line: Rgb::hex(0xe6cfa8),
    code_bg: Rgb::hex(0xf5ebd8),
    code_border: Rgb::hex(0xdec59b),
    code_text: Rgb::hex(0x2b1e0e),
    code_path: Rgb::hex(0x7d4300),
    accent: Rgb::hex(0xa34806),
    on_accent: Rgb::hex(0xffffff),
    caution: Rgb::hex(0x854d00),
    on_caution: Rgb::hex(0xffffff),
    critical: Rgb::hex(0xc42b1c),
    orange: Rgb::hex(0x9c4c00),
    success: Rgb::hex(0x0f7b0f),
    on_success: Rgb::hex(0xffffff),
    success_tint: Rgb::hex(0xdff6dd),
    claude: Rgb::hex(0x6b47b3),
    band_bg: Rgb::hex(0xfef3c7),
    band_border: Rgb::hex(0xe5a420),
    band_title: Rgb::hex(0x6b2f0c),
    band_text: Rgb::hex(0x7c360b),
    pic_screen: Rgb::hex(0xffffff),
    pic_frame: Rgb::hex(0x7c360b),
    pic_taskbar: Rgb::hex(0xe5a420),
    pic_stand: Rgb::hex(0xc99a49),
    pic_window: Rgb::hex(0xe0cba8),
    switch_shown: Rgb::hex(0xf2e3c6),
    alert_bg: Rgb::hex(0xfff4ce),
    tree: Rgb::hex(0xc2a87e),
    test_pill_bg: Rgb::hex(0xf5d0fe),
    test_pill_fg: Rgb::hex(0x701a75),
    auto_pill_bg: Rgb::hex(0xccfbf1),
    auto_pill_fg: Rgb::hex(0x0f524d),
    auto_pill_border: Rgb::hex(0x0d9488),
    calm_bg: Rgb::hex(0xe3faf2),
    calm_border: Rgb::hex(0x34b399),
    calm_title: Rgb::hex(0x064e3b),
    calm_text: Rgb::hex(0x0f5c4a),
    calm_icon: Rgb::hex(0x0b6e55),
    sub_card_bg: Rgb::hex(0xf7efe2),
    sub_card_border: Rgb::hex(0xd6bc92),
};

/// Cool teal dark palette.
pub const TEAL_DARK: Palette = Palette {
    background: Rgb::hex(0x0f211e),
    header_bg: Rgb::hex(0x15302b),
    text: Rgb::hex(0xecfdf5),
    secondary: Rgb::hex(0x99cfc3),
    tertiary: Rgb::hex(0x84baa8),
    surface: Rgb::hex(0x1a3832),
    line: Rgb::hex(0x2b6156),
    code_bg: Rgb::hex(0x0a1614),
    code_border: Rgb::hex(0x224f46),
    code_text: Rgb::hex(0xdaf7ef),
    code_path: Rgb::hex(0xf0b878),
    accent: Rgb::hex(0x2dd4bf),
    on_accent: Rgb::hex(0x000000),
    caution: Rgb::hex(0xfde047),
    on_caution: Rgb::hex(0x000000),
    critical: Rgb::hex(0xffa6b0),
    orange: Rgb::hex(0xffb35c),
    success: Rgb::hex(0x70d663),
    on_success: Rgb::hex(0x000000),
    success_tint: Rgb::hex(0x163826),
    claude: Rgb::hex(0xd0baff),
    band_bg: Rgb::hex(0x132f2a),
    band_border: Rgb::hex(0x236b5d),
    band_title: Rgb::hex(0xccfbf1),
    band_text: Rgb::hex(0x5eead4),
    pic_screen: Rgb::hex(0x0d211d),
    pic_frame: Rgb::hex(0x5eead4),
    pic_taskbar: Rgb::hex(0x236b5d),
    pic_stand: Rgb::hex(0x3f8f7f),
    pic_window: Rgb::hex(0x2b6156),
    switch_shown: Rgb::hex(0x265249),
    alert_bg: Rgb::hex(0x332b00),
    tree: Rgb::hex(0x4f8a7d),
    test_pill_bg: Rgb::hex(0x4a1259),
    test_pill_fg: Rgb::hex(0xf5d0fe),
    auto_pill_bg: Rgb::hex(0x0d3b35),
    auto_pill_fg: Rgb::hex(0x99f6e4),
    auto_pill_border: Rgb::hex(0x2dd4bf),
    calm_bg: Rgb::hex(0x113328),
    calm_border: Rgb::hex(0x268c74),
    calm_title: Rgb::hex(0xd1fae5),
    calm_text: Rgb::hex(0x8ce8c8),
    calm_icon: Rgb::hex(0x34d399),
    sub_card_bg: Rgb::hex(0x0c1b18),
    sub_card_border: Rgb::hex(0x26544b),
};

/// Cool teal light palette.
pub const TEAL_LIGHT: Palette = Palette {
    background: Rgb::hex(0xf2fbf9),
    header_bg: Rgb::hex(0xdff5f0),
    text: Rgb::hex(0x0d2924),
    secondary: Rgb::hex(0x38665d),
    tertiary: Rgb::hex(0x3d6b62),
    surface: Rgb::hex(0xffffff),
    line: Rgb::hex(0xb2e0d6),
    code_bg: Rgb::hex(0xe6f4f0),
    code_border: Rgb::hex(0xbde3da),
    code_text: Rgb::hex(0x0e2b26),
    code_path: Rgb::hex(0x804600),
    accent: Rgb::hex(0x0d6b63),
    on_accent: Rgb::hex(0xffffff),
    caution: Rgb::hex(0x804c00),
    on_caution: Rgb::hex(0xffffff),
    critical: Rgb::hex(0xc42b1c),
    orange: Rgb::hex(0x9c4c00),
    success: Rgb::hex(0x0f7b0f),
    on_success: Rgb::hex(0xffffff),
    success_tint: Rgb::hex(0xdff6dd),
    claude: Rgb::hex(0x6b47b3),
    band_bg: Rgb::hex(0xdaf7f0),
    band_border: Rgb::hex(0x5eead4),
    band_title: Rgb::hex(0x134e4a),
    band_text: Rgb::hex(0x115e59),
    pic_screen: Rgb::hex(0xffffff),
    pic_frame: Rgb::hex(0x115e59),
    pic_taskbar: Rgb::hex(0x7fdcc9),
    pic_stand: Rgb::hex(0x67bda9),
    pic_window: Rgb::hex(0xb8ded6),
    switch_shown: Rgb::hex(0xd0efe8),
    alert_bg: Rgb::hex(0xfff4ce),
    tree: Rgb::hex(0x83b8ac),
    test_pill_bg: Rgb::hex(0xf5d0fe),
    test_pill_fg: Rgb::hex(0x701a75),
    auto_pill_bg: Rgb::hex(0xccfbf1),
    auto_pill_fg: Rgb::hex(0x0f524d),
    auto_pill_border: Rgb::hex(0x0d9488),
    calm_bg: Rgb::hex(0xe3faf2),
    calm_border: Rgb::hex(0x34b399),
    calm_title: Rgb::hex(0x064e3b),
    calm_text: Rgb::hex(0x0f5c4a),
    calm_icon: Rgb::hex(0x0b6e55),
    sub_card_bg: Rgb::hex(0xeaf6f3),
    sub_card_border: Rgb::hex(0x99d1c5),
};

/// Deep purple dark palette.
pub const PURPLE_DARK: Palette = Palette {
    background: Rgb::hex(0x1b1629),
    header_bg: Rgb::hex(0x271f3d),
    text: Rgb::hex(0xf5f3ff),
    secondary: Rgb::hex(0xc4b9e8),
    tertiary: Rgb::hex(0xa89bc9),
    surface: Rgb::hex(0x2d2445),
    line: Rgb::hex(0x51427a),
    code_bg: Rgb::hex(0x120e1c),
    code_border: Rgb::hex(0x423566),
    code_text: Rgb::hex(0xe9e4fc),
    code_path: Rgb::hex(0xf0b878),
    accent: Rgb::hex(0xb39bff),
    on_accent: Rgb::hex(0x000000),
    caution: Rgb::hex(0xfde047),
    on_caution: Rgb::hex(0x000000),
    critical: Rgb::hex(0xffa6b0),
    orange: Rgb::hex(0xffb96b),
    success: Rgb::hex(0x76d669),
    on_success: Rgb::hex(0x000000),
    success_tint: Rgb::hex(0x1f3822),
    claude: Rgb::hex(0xd3beff),
    band_bg: Rgb::hex(0x231c38),
    band_border: Rgb::hex(0x6d54b5),
    band_title: Rgb::hex(0xede9fe),
    band_text: Rgb::hex(0xc4b5fd),
    pic_screen: Rgb::hex(0x171226),
    pic_frame: Rgb::hex(0xc4b5fd),
    pic_taskbar: Rgb::hex(0x6d54b5),
    pic_stand: Rgb::hex(0x806bbf),
    pic_window: Rgb::hex(0x4b3c73),
    switch_shown: Rgb::hex(0x413563),
    alert_bg: Rgb::hex(0x332b00),
    tree: Rgb::hex(0x7c6da3),
    test_pill_bg: Rgb::hex(0x4a1259),
    test_pill_fg: Rgb::hex(0xf5d0fe),
    auto_pill_bg: Rgb::hex(0x0d3b35),
    auto_pill_fg: Rgb::hex(0x99f6e4),
    auto_pill_border: Rgb::hex(0x2dd4bf),
    calm_bg: Rgb::hex(0x113328),
    calm_border: Rgb::hex(0x268c74),
    calm_title: Rgb::hex(0xd1fae5),
    calm_text: Rgb::hex(0x8ce8c8),
    calm_icon: Rgb::hex(0x34d399),
    sub_card_bg: Rgb::hex(0x151121),
    sub_card_border: Rgb::hex(0x47396b),
};

/// Deep purple light palette.
pub const PURPLE_LIGHT: Palette = Palette {
    background: Rgb::hex(0xf8f6ff),
    header_bg: Rgb::hex(0xede8fe),
    text: Rgb::hex(0x1e1438),
    secondary: Rgb::hex(0x584880),
    tertiary: Rgb::hex(0x5c4c85),
    surface: Rgb::hex(0xffffff),
    line: Rgb::hex(0xcfc4f7),
    code_bg: Rgb::hex(0xefeafd),
    code_border: Rgb::hex(0xd6ccfa),
    code_text: Rgb::hex(0x20153b),
    code_path: Rgb::hex(0x824700),
    accent: Rgb::hex(0x6d28d9),
    on_accent: Rgb::hex(0xffffff),
    caution: Rgb::hex(0x8a5200),
    on_caution: Rgb::hex(0xffffff),
    critical: Rgb::hex(0xc42b1c),
    orange: Rgb::hex(0x9e4d00),
    success: Rgb::hex(0x0f7b0f),
    on_success: Rgb::hex(0xffffff),
    success_tint: Rgb::hex(0xdff6dd),
    claude: Rgb::hex(0x6b47b3),
    band_bg: Rgb::hex(0xede9fe),
    band_border: Rgb::hex(0xa78bfa),
    band_title: Rgb::hex(0x4c1d95),
    band_text: Rgb::hex(0x5b21b6),
    pic_screen: Rgb::hex(0xffffff),
    pic_frame: Rgb::hex(0x5b21b6),
    pic_taskbar: Rgb::hex(0xb9a3fa),
    pic_stand: Rgb::hex(0x9f87e8),
    pic_window: Rgb::hex(0xd3c8f5),
    switch_shown: Rgb::hex(0xe5defc),
    alert_bg: Rgb::hex(0xfff4ce),
    tree: Rgb::hex(0xa293cc),
    test_pill_bg: Rgb::hex(0xf5d0fe),
    test_pill_fg: Rgb::hex(0x701a75),
    auto_pill_bg: Rgb::hex(0xccfbf1),
    auto_pill_fg: Rgb::hex(0x0f524d),
    auto_pill_border: Rgb::hex(0x0d9488),
    calm_bg: Rgb::hex(0xe3faf2),
    calm_border: Rgb::hex(0x34b399),
    calm_title: Rgb::hex(0x064e3b),
    calm_text: Rgb::hex(0x0f5c4a),
    calm_icon: Rgb::hex(0x0b6e55),
    sub_card_bg: Rgb::hex(0xf1edfe),
    sub_card_border: Rgb::hex(0xc2b5f2),
};

/// Neutral Windows 11 dark palette (legacy look).
pub const SLATE_DARK: Palette = Palette {
    background: Rgb::hex(0x202020),
    header_bg: Rgb::hex(0x282828),
    text: Rgb::hex(0xffffff),
    secondary: Rgb::hex(0xa8a8a8),
    tertiary: Rgb::hex(0x949494),
    surface: Rgb::hex(0x2b2b2b),
    line: Rgb::hex(0x3c3c3c),
    code_bg: Rgb::hex(0x141414),
    code_border: Rgb::hex(0x333333),
    code_text: Rgb::hex(0xd4d4d4),
    code_path: Rgb::hex(0xe5b07b),
    accent: Rgb::hex(0x60cdff),
    on_accent: Rgb::hex(0x000000),
    caution: Rgb::hex(0xfce100),
    on_caution: Rgb::hex(0x202020),
    critical: Rgb::hex(0xff99a4),
    orange: Rgb::hex(0xffb35c),
    success: Rgb::hex(0x6ccb5f),
    on_success: Rgb::hex(0x000000),
    success_tint: Rgb::hex(0x1f3a1c),
    claude: Rgb::hex(0xc3a6ff),
    band_bg: Rgb::hex(0x1b2a36),
    band_border: Rgb::hex(0x2d4b63),
    band_title: Rgb::hex(0xe6f3fb),
    band_text: Rgb::hex(0x9cc9e8),
    pic_screen: Rgb::hex(0x15202a),
    pic_frame: Rgb::hex(0x9cc9e8),
    pic_taskbar: Rgb::hex(0x2d4b63),
    pic_stand: Rgb::hex(0x4a6b85),
    pic_window: Rgb::hex(0x3c3c3c),
    switch_shown: Rgb::hex(0x454545),
    alert_bg: Rgb::hex(0x332b00),
    tree: Rgb::hex(0x5d5d5d),
    test_pill_bg: Rgb::hex(0x4a1259),
    test_pill_fg: Rgb::hex(0xf5d0fe),
    auto_pill_bg: Rgb::hex(0x0d3b35),
    auto_pill_fg: Rgb::hex(0x99f6e4),
    auto_pill_border: Rgb::hex(0x2dd4bf),
    calm_bg: Rgb::hex(0x113328),
    calm_border: Rgb::hex(0x268c74),
    calm_title: Rgb::hex(0xd1fae5),
    calm_text: Rgb::hex(0x8ce8c8),
    calm_icon: Rgb::hex(0x34d399),
    sub_card_bg: Rgb::hex(0x181818),
    sub_card_border: Rgb::hex(0x3a3a3a),
};

/// Neutral Windows 11 light palette (legacy look).
pub const SLATE_LIGHT: Palette = Palette {
    background: Rgb::hex(0xf9f9f9),
    header_bg: Rgb::hex(0xefefef),
    text: Rgb::hex(0x1a1a1a),
    secondary: Rgb::hex(0x595959),
    tertiary: Rgb::hex(0x666666),
    surface: Rgb::hex(0xffffff),
    line: Rgb::hex(0xe0e0e0),
    code_bg: Rgb::hex(0xf0f0f0),
    code_border: Rgb::hex(0xdcdcdc),
    code_text: Rgb::hex(0x24292f),
    code_path: Rgb::hex(0x8a4b00),
    accent: Rgb::hex(0x005fb8),
    on_accent: Rgb::hex(0xffffff),
    caution: Rgb::hex(0x8e5400),
    on_caution: Rgb::hex(0xffffff),
    critical: Rgb::hex(0xc42b1c),
    orange: Rgb::hex(0xb35900),
    success: Rgb::hex(0x0f7b0f),
    on_success: Rgb::hex(0xffffff),
    success_tint: Rgb::hex(0xdff6dd),
    claude: Rgb::hex(0x7e57c2),
    band_bg: Rgb::hex(0xeaf3fb),
    band_border: Rgb::hex(0xb3d3ee),
    band_title: Rgb::hex(0x0b3550),
    band_text: Rgb::hex(0x2d5f86),
    pic_screen: Rgb::hex(0xffffff),
    pic_frame: Rgb::hex(0x2d5f86),
    pic_taskbar: Rgb::hex(0xb3d3ee),
    pic_stand: Rgb::hex(0x8fb3d1),
    pic_window: Rgb::hex(0xd0d0d0),
    switch_shown: Rgb::hex(0xe6e6e6),
    alert_bg: Rgb::hex(0xfff4ce),
    tree: Rgb::hex(0xb4b4b4),
    test_pill_bg: Rgb::hex(0xf5d0fe),
    test_pill_fg: Rgb::hex(0x701a75),
    auto_pill_bg: Rgb::hex(0xccfbf1),
    auto_pill_fg: Rgb::hex(0x0f524d),
    auto_pill_border: Rgb::hex(0x0d9488),
    calm_bg: Rgb::hex(0xe3faf2),
    calm_border: Rgb::hex(0x34b399),
    calm_title: Rgb::hex(0x064e3b),
    calm_text: Rgb::hex(0x0f5c4a),
    calm_icon: Rgb::hex(0x0b6e55),
    sub_card_bg: Rgb::hex(0xf2f2f2),
    sub_card_border: Rgb::hex(0xc8c8c8),
};

/// Magenta / purple dark palette (test-mode default, shared with ask-reason).
pub const TEST_DARK: Palette = Palette {
    background: Rgb::hex(0x24142b),
    header_bg: Rgb::hex(0x351c40),
    text: Rgb::hex(0xfdf4ff),
    secondary: Rgb::hex(0xd8b4fe),
    tertiary: Rgb::hex(0xc39ee8),
    surface: Rgb::hex(0x3a2245),
    line: Rgb::hex(0xa855f7),
    code_bg: Rgb::hex(0x180d1f),
    code_border: Rgb::hex(0x7e3ab8),
    code_text: Rgb::hex(0xf3e4ff),
    code_path: Rgb::hex(0xf5bd7a),
    accent: Rgb::hex(0xe879f9),
    on_accent: Rgb::hex(0x000000),
    caution: Rgb::hex(0xfde047),
    on_caution: Rgb::hex(0x000000),
    critical: Rgb::hex(0xfda4af),
    orange: Rgb::hex(0xffbe6b),
    success: Rgb::hex(0x86e079),
    on_success: Rgb::hex(0x000000),
    success_tint: Rgb::hex(0x253824),
    claude: Rgb::hex(0xdcc7ff),
    band_bg: Rgb::hex(0x32173d),
    band_border: Rgb::hex(0x9333ea),
    band_title: Rgb::hex(0xf5d0fe),
    band_text: Rgb::hex(0xe9d5ff),
    pic_screen: Rgb::hex(0x1f0f26),
    pic_frame: Rgb::hex(0xe9d5ff),
    pic_taskbar: Rgb::hex(0x9333ea),
    pic_stand: Rgb::hex(0xa855f7),
    pic_window: Rgb::hex(0x63327a),
    switch_shown: Rgb::hex(0x533163),
    alert_bg: Rgb::hex(0x3a2c08),
    tree: Rgb::hex(0x996eb8),
    test_pill_bg: Rgb::hex(0x4a1259),
    test_pill_fg: Rgb::hex(0xf5d0fe),
    auto_pill_bg: Rgb::hex(0x0d3b35),
    auto_pill_fg: Rgb::hex(0x99f6e4),
    auto_pill_border: Rgb::hex(0x2dd4bf),
    calm_bg: Rgb::hex(0x113328),
    calm_border: Rgb::hex(0x268c74),
    calm_title: Rgb::hex(0xd1fae5),
    calm_text: Rgb::hex(0x8ce8c8),
    calm_icon: Rgb::hex(0x34d399),
    sub_card_bg: Rgb::hex(0x1d1024),
    sub_card_border: Rgb::hex(0x8642c7),
};

/// Magenta / purple light palette (test-mode default, shared with ask-reason).
pub const TEST_LIGHT: Palette = Palette {
    background: Rgb::hex(0xfcf5ff),
    header_bg: Rgb::hex(0xf5e3fe),
    text: Rgb::hex(0x2e1038),
    secondary: Rgb::hex(0x6b3b7c),
    tertiary: Rgb::hex(0x6e3e80),
    surface: Rgb::hex(0xffffff),
    line: Rgb::hex(0xd8b4fe),
    code_bg: Rgb::hex(0xf3e8ff),
    code_border: Rgb::hex(0xdcc2fa),
    code_text: Rgb::hex(0x2c0e36),
    code_path: Rgb::hex(0x804600),
    accent: Rgb::hex(0x9c18a8),
    on_accent: Rgb::hex(0xffffff),
    caution: Rgb::hex(0x874f00),
    on_caution: Rgb::hex(0xffffff),
    critical: Rgb::hex(0xbe123c),
    orange: Rgb::hex(0x9e4d00),
    success: Rgb::hex(0x0f7b0f),
    on_success: Rgb::hex(0xffffff),
    success_tint: Rgb::hex(0xdff6dd),
    claude: Rgb::hex(0x6b47b3),
    band_bg: Rgb::hex(0xfae8ff),
    band_border: Rgb::hex(0xe879f9),
    band_title: Rgb::hex(0x581c87),
    band_text: Rgb::hex(0x7e22ce),
    pic_screen: Rgb::hex(0xffffff),
    pic_frame: Rgb::hex(0x7e22ce),
    pic_taskbar: Rgb::hex(0xe5a1f7),
    pic_stand: Rgb::hex(0xc880db),
    pic_window: Rgb::hex(0xe0c3ed),
    switch_shown: Rgb::hex(0xefd6fc),
    alert_bg: Rgb::hex(0xfff4ce),
    tree: Rgb::hex(0xb88bc7),
    test_pill_bg: Rgb::hex(0xf5d0fe),
    test_pill_fg: Rgb::hex(0x701a75),
    auto_pill_bg: Rgb::hex(0xccfbf1),
    auto_pill_fg: Rgb::hex(0x0f524d),
    auto_pill_border: Rgb::hex(0x0d9488),
    calm_bg: Rgb::hex(0xe3faf2),
    calm_border: Rgb::hex(0x34b399),
    calm_title: Rgb::hex(0x064e3b),
    calm_text: Rgb::hex(0x0f5c4a),
    calm_icon: Rgb::hex(0x0b6e55),
    sub_card_bg: Rgb::hex(0xf6ebff),
    sub_card_border: Rgb::hex(0xcfa3f7),
};

/// The default dark look (1Password blue).
pub const DARK: Palette = BLUE_DARK;

/// The default light look (1Password blue).
pub const LIGHT: Palette = BLUE_LIGHT;

/// The default palette of a look (`blue`).
pub fn palette(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Dark => &DARK,
        Theme::Light => &LIGHT,
    }
}

/// The built-in palette for a preset, appearance, and mode (`Default` resolves to `Blue` in normal mode and `Test` in
/// test mode).
pub fn preset_palette(preset: ColorPreset, theme: Theme, mode: ColorMode) -> &'static Palette {
    match (preset.resolve(mode), theme) {
        (ColorPreset::Blue, Theme::Dark) => &BLUE_DARK,
        (ColorPreset::Blue, Theme::Light) => &BLUE_LIGHT,
        (ColorPreset::Amber, Theme::Dark) => &AMBER_DARK,
        (ColorPreset::Amber, Theme::Light) => &AMBER_LIGHT,
        (ColorPreset::Teal, Theme::Dark) => &TEAL_DARK,
        (ColorPreset::Teal, Theme::Light) => &TEAL_LIGHT,
        (ColorPreset::Purple, Theme::Dark) => &PURPLE_DARK,
        (ColorPreset::Purple, Theme::Light) => &PURPLE_LIGHT,
        (ColorPreset::Slate, Theme::Dark) => &SLATE_DARK,
        (ColorPreset::Slate, Theme::Light) => &SLATE_LIGHT,
        (ColorPreset::Test, Theme::Dark) => &TEST_DARK,
        (ColorPreset::Test, Theme::Light) => &TEST_LIGHT,
        (ColorPreset::Default, _) => unreachable!("resolved above"),
    }
}

/// Resolves the effective palette for `(theme, test_mode)` from `cfg`, applying any per-role `#rrggbb` overrides and
/// recalculating foreground contrast colors (`on_accent`, `on_caution`, etc.) where needed.
pub fn resolve(theme: Theme, test_mode: bool, cfg: &ColorsConfig) -> Palette {
    let mode = if test_mode {
        ColorMode::Test
    } else {
        ColorMode::Normal
    };
    let mc = cfg.mode(mode);
    let mut p = preset_palette(mc.effective_preset(mode), theme, mode).clone();
    apply_overrides(&mut p, mc.overrides(theme.appearance()));
    p
}

/// Resolves the effective palette for a window, giving the automatic pre-stage metadata lookup window its dedicated
/// `TEAL_DARK` / `TEAL_LIGHT` palette (automatically retreating to `SLATE_DARK` / `SLATE_LIGHT` when the user set
/// `colors.normal.preset` to `teal`), while preserving `TEST` mode priority when `test_mode` is enabled.
pub fn resolve_for_window(
    theme: Theme,
    test_mode: bool,
    pre_stage: bool,
    cfg: &ColorsConfig,
) -> Palette {
    if test_mode {
        return resolve(theme, true, cfg);
    }
    if pre_stage {
        let preset = if cfg.normal.effective_preset(ColorMode::Normal) == ColorPreset::Teal {
            ColorPreset::Slate
        } else {
            ColorPreset::Teal
        };
        return preset_palette(preset, theme, ColorMode::Normal).clone();
    }
    resolve(theme, false, cfg)
}

/// Reads the current color of one of the 11 customizable roles from `p`.
pub fn role_color(p: &Palette, role: ColorRole) -> Rgb {
    match role {
        ColorRole::Background => p.background,
        ColorRole::HeaderBg => p.header_bg,
        ColorRole::Surface => p.surface,
        ColorRole::Border => p.line,
        ColorRole::Accent => p.accent,
        ColorRole::Text => p.text,
        ColorRole::Secondary => p.secondary,
        ColorRole::CodeBg => p.code_bg,
        ColorRole::BandBg => p.band_bg,
        ColorRole::Caution => p.caution,
        ColorRole::Critical => p.critical,
    }
}

/// Shifts a surface color slightly lighter (on dark surfaces) or darker (on light surfaces) for the active switch half.
fn shift_surface(c: Rgb) -> Rgb {
    let shift = |v: u8, delta: i16| (i16::from(v) + delta).clamp(0, 255) as u8;
    let delta = if c.is_dark() { 22 } else { -22 };
    Rgb(shift(c.0, delta), shift(c.1, delta), shift(c.2, delta))
}

/// Applies user role overrides to `p`, keeping derived contrast colors readable.
pub fn apply_overrides(p: &mut Palette, ov: &RoleOverrides) {
    if let Some(c) = ov.get(ColorRole::Background) {
        let rgb = Rgb::from_hex_color(c);
        p.background = rgb;
        let shift = |v: u8, delta: i16| (i16::from(v) + delta).clamp(0, 255) as u8;
        let delta = if rgb.is_dark() { -8 } else { -10 };
        p.sub_card_bg = Rgb(
            shift(rgb.0, delta),
            shift(rgb.1, delta),
            shift(rgb.2, delta),
        );
    }
    if let Some(c) = ov.get(ColorRole::HeaderBg) {
        p.header_bg = Rgb::from_hex_color(c);
    }
    if let Some(c) = ov.get(ColorRole::Surface) {
        let rgb = Rgb::from_hex_color(c);
        p.surface = rgb;
        p.switch_shown = shift_surface(rgb);
    }
    if let Some(c) = ov.get(ColorRole::Border) {
        let rgb = Rgb::from_hex_color(c);
        p.line = rgb;
        p.code_border = rgb;
        p.band_border = rgb;
    }
    if let Some(c) = ov.get(ColorRole::Accent) {
        let rgb = Rgb::from_hex_color(c);
        p.accent = rgb;
        p.on_accent = rgb.best_on();
    }
    if let Some(c) = ov.get(ColorRole::Text) {
        let rgb = Rgb::from_hex_color(c);
        p.text = rgb;
        p.code_text = rgb;
    }
    if let Some(c) = ov.get(ColorRole::Secondary) {
        p.secondary = Rgb::from_hex_color(c);
    }
    if let Some(c) = ov.get(ColorRole::CodeBg) {
        let rgb = Rgb::from_hex_color(c);
        p.code_bg = rgb;
        if ov.get(ColorRole::Text).is_none() && contrast(p.code_text, rgb) < 4.5 {
            p.code_text = rgb.best_on();
        }
    }
    if let Some(c) = ov.get(ColorRole::BandBg) {
        let rgb = Rgb::from_hex_color(c);
        p.band_bg = rgb;
        if contrast(p.band_title, rgb) < 4.5 {
            p.band_title = rgb.best_on();
        }
        if contrast(p.band_text, rgb) < 4.5 {
            p.band_text = rgb.best_on();
        }
    }
    if let Some(c) = ov.get(ColorRole::Caution) {
        let rgb = Rgb::from_hex_color(c);
        p.caution = rgb;
        p.on_caution = rgb.best_on();
    }
    if let Some(c) = ov.get(ColorRole::Critical) {
        p.critical = Rgb::from_hex_color(c);
    }
}

/// A text color and the background it is drawn on.
type Pair = fn(&Palette) -> (Rgb, Rgb);

/// Every text color of the windows and the toasts on its background: each must meet 4.5:1 (WCAG AA) in every preset
/// and both looks.
pub const TEXT_PAIRS: &[(&str, Pair)] = &[
    ("text on the background", |p| (p.text, p.background)),
    ("secondary on the background", |p| {
        (p.secondary, p.background)
    }),
    ("tertiary on the background", |p| (p.tertiary, p.background)),
    ("text on header_bg", |p| (p.text, p.header_bg)),
    ("secondary on header_bg", |p| (p.secondary, p.header_bg)),
    ("tertiary on header_bg", |p| (p.tertiary, p.header_bg)),
    ("text on the surface (chips, the toasts)", |p| {
        (p.text, p.surface)
    }),
    ("secondary on the surface (the toasts, the switch)", |p| {
        (p.secondary, p.surface)
    }),
    ("text on the switch's shown part", |p| {
        (p.text, p.switch_shown)
    }),
    ("the command's words", |p| (p.code_text, p.code_bg)),
    ("the command's paths", |p| (p.code_path, p.code_bg)),
    ("the command's program", |p| (p.accent, p.code_bg)),
    ("links on the background", |p| (p.accent, p.background)),
    ("no reason given on the background", |p| {
        (p.caution, p.background)
    }),
    ("the footer on the background", |p| {
        (p.critical, p.background)
    }),
    ("the orange line on the background", |p| {
        (p.orange, p.background)
    }),
    ("Allow's / app badge label", |p| (p.on_accent, p.accent)),
    ("TEST badge label", |p| (p.test_pill_fg, p.test_pill_bg)),
    ("AUTO / pre-stage badge label", |p| {
        (p.auto_pill_fg, p.auto_pill_bg)
    }),
    ("the calm banner's bold lead", |p| (p.calm_title, p.calm_bg)),
    ("the calm banner's detail", |p| (p.calm_text, p.calm_bg)),
    ("the calm banner's icon", |p| (p.calm_icon, p.calm_bg)),
    ("the secondary card's text", |p| {
        (p.secondary, p.sub_card_bg)
    }),
    ("the secondary card's tertiary line", |p| {
        (p.tertiary, p.sub_card_bg)
    }),
    ("the terminal button's label", |p| (p.accent, p.surface)),
    ("Deny's label", |p| (p.critical, p.surface)),
    ("the band's title", |p| (p.band_title, p.band_bg)),
    ("the band's line", |p| (p.band_text, p.band_bg)),
    ("the middle of the screen in the band", |p| {
        (p.accent, p.band_bg)
    }),
    ("the tray in the band", |p| (p.caution, p.band_bg)),
    ("Passed on a toast", |p| (p.success, p.surface)),
    ("the ×N tag", |p| (p.success, p.success_tint)),
    ("the alert band's title", |p| (p.caution, p.alert_bg)),
    ("the alert band's line", |p| (p.text, p.alert_bg)),
    ("the pointer's line", |p| (p.secondary, p.surface)),
    ("the pointer's seconds", |p| (p.caution, p.surface)),
    ("the pill of the tree's root", |p| (p.claude, p.surface)),
    ("the count of a cut line", |p| (p.tertiary, p.background)),
    ("the full-text button's label", |p| (p.accent, p.surface)),
    ("the full text", |p| (p.code_text, p.code_bg)),
    ("the line above the full text", |p| {
        (p.secondary, p.background)
    }),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_and_light_from_the_registry_value() {
        assert_eq!(Theme::from_apps_use_light_theme(Some(0)), Theme::Dark);
        assert_eq!(Theme::from_apps_use_light_theme(Some(1)), Theme::Light);
        assert_eq!(
            Theme::from_apps_use_light_theme(Some(2)),
            Theme::Light,
            "any other value: Windows' default"
        );
        assert_eq!(
            Theme::from_apps_use_light_theme(None),
            Theme::Light,
            "missing or unreadable: Windows' default"
        );
    }

    #[test]
    fn every_preset_meets_aa_in_both_looks() {
        for preset in ColorPreset::CONCRETE {
            for theme in [Theme::Dark, Theme::Light] {
                let p = preset_palette(preset, theme, ColorMode::Normal);
                for (name, pair) in TEXT_PAIRS {
                    let (fg, bg) = pair(p);
                    let c = contrast(fg, bg);
                    assert!(
                        c >= 4.5,
                        "{preset:?}/{theme:?}: {name} is {c:.2}:1 ({fg:?} on {bg:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn defaults_and_overrides_resolve_as_expected() {
        let empty = ColorsConfig::default();
        assert_eq!(resolve(Theme::Dark, false, &empty), BLUE_DARK);
        assert_eq!(resolve(Theme::Light, false, &empty), BLUE_LIGHT);
        assert_eq!(resolve(Theme::Dark, true, &empty), TEST_DARK);
        assert_eq!(resolve(Theme::Light, true, &empty), TEST_LIGHT);

        let mut cfg = ColorsConfig::default();
        cfg.normal.preset = Some(ColorPreset::Amber);
        cfg.normal
            .dark
            .set(ColorRole::Accent, Some(HexColor(0x00, 0x22, 0x66)));
        cfg.normal
            .dark
            .set(ColorRole::Caution, Some(HexColor(0xff, 0xff, 0x99)));
        let p = resolve(Theme::Dark, false, &cfg);
        assert_eq!(p.background, AMBER_DARK.background);
        assert_eq!(p.accent, Rgb(0x00, 0x22, 0x66));
        assert_eq!(
            p.on_accent,
            Rgb::hex(0xffffff),
            "dark accent gets white text"
        );
        assert_eq!(p.caution, Rgb(0xff, 0xff, 0x99));
        assert_eq!(
            p.on_caution,
            Rgb::hex(0x000000),
            "bright caution gets black text"
        );
    }

    #[test]
    fn pre_stage_uses_teal_falls_back_to_slate_when_normal_is_teal_and_respects_test_mode() {
        let empty = ColorsConfig::default();
        assert_eq!(
            resolve_for_window(Theme::Dark, false, false, &empty),
            BLUE_DARK
        );
        assert_eq!(
            resolve_for_window(Theme::Light, false, false, &empty),
            BLUE_LIGHT
        );
        assert_eq!(
            resolve_for_window(Theme::Dark, false, true, &empty),
            TEAL_DARK
        );
        assert_eq!(
            resolve_for_window(Theme::Light, false, true, &empty),
            TEAL_LIGHT
        );

        // Any non-teal normal preset keeps TEAL for the pre-stage window, ignoring normal role overrides.
        let mut amber = ColorsConfig::default();
        amber.normal.preset = Some(ColorPreset::Amber);
        amber
            .normal
            .dark
            .set(ColorRole::Background, Some(HexColor(0x10, 0x10, 0x10)));
        assert_eq!(
            resolve_for_window(Theme::Dark, false, true, &amber),
            TEAL_DARK
        );
        assert_eq!(
            resolve_for_window(Theme::Light, false, true, &amber),
            TEAL_LIGHT
        );

        // When the user configured `colors.normal.preset = "teal"`, fall back to SLATE so the two windows stay distinct.
        let mut teal = ColorsConfig::default();
        teal.normal.preset = Some(ColorPreset::Teal);
        let normal_dark = resolve_for_window(Theme::Dark, false, false, &teal);
        let pre_dark = resolve_for_window(Theme::Dark, false, true, &teal);
        assert_eq!(normal_dark, TEAL_DARK);
        assert_eq!(pre_dark, SLATE_DARK);
        assert_ne!(normal_dark.background, pre_dark.background);

        let normal_light = resolve_for_window(Theme::Light, false, false, &teal);
        let pre_light = resolve_for_window(Theme::Light, false, true, &teal);
        assert_eq!(normal_light, TEAL_LIGHT);
        assert_eq!(pre_light, SLATE_LIGHT);
        assert_ne!(normal_light.background, pre_light.background);

        // OPREASON_TEST_WINDOW=1 keeps the TEST mode palette priority even on pre-stage windows.
        assert_eq!(
            resolve_for_window(Theme::Dark, true, true, &empty),
            TEST_DARK
        );
        assert_eq!(
            resolve_for_window(Theme::Light, true, true, &teal),
            TEST_LIGHT
        );

        // Explicit WCAG-AA >= 4.5:1 check across TEAL and SLATE fallback in both Dark and Light for all pre-stage pairs.
        for (label, p) in [
            ("TEAL_DARK", &TEAL_DARK),
            ("TEAL_LIGHT", &TEAL_LIGHT),
            ("SLATE_DARK", &SLATE_DARK),
            ("SLATE_LIGHT", &SLATE_LIGHT),
        ] {
            for (pair_name, fg, bg) in [
                ("AUTO pill", p.auto_pill_fg, p.auto_pill_bg),
                ("calm banner bold lead", p.calm_title, p.calm_bg),
                ("calm banner detail", p.calm_text, p.calm_bg),
                ("calm banner icon", p.calm_icon, p.calm_bg),
                ("sub-card secondary", p.secondary, p.sub_card_bg),
                ("sub-card tertiary", p.tertiary, p.sub_card_bg),
            ] {
                let c = contrast(fg, bg);
                assert!(
                    c >= 4.5,
                    "{label}: {pair_name} contrast is {c:.2}:1 ({fg:?} on {bg:?})"
                );
            }
        }
    }

    #[test]
    fn best_on_always_meets_wcag_aa() {
        for r in [0u8, 64, 128, 192, 255] {
            for g in [0u8, 64, 128, 192, 255] {
                for b in [0u8, 64, 128, 192, 255] {
                    let bg = Rgb(r, g, b);
                    let fg = bg.best_on();
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "best_on({bg:?}) = {fg:?} gave {c:.2}:1");
                }
            }
        }
    }

    #[test]
    fn contrast_of_black_and_white() {
        let c = contrast(Rgb::hex(0x000000), Rgb::hex(0xffffff));
        assert!((c - 21.0).abs() < 1e-9, "{c}");
        assert!((contrast(Rgb::hex(0x777777), Rgb::hex(0x777777)) - 1.0).abs() < 1e-9);
    }
}
