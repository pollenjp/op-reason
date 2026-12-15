//! Shared window color configuration schema (`settings.json`'s `"colors"` object) and test-mode environment flag
//! (`OPREASON_TEST_WINDOW`).
//!
//! Schema (`v: 1`):
//! ```json
//! {
//!   "v": 1,
//!   "colors": {
//!     "normal": {
//!       "preset": "default",
//!       "dark": { "background": "#0f1a2b", "header_bg": "#162742" },
//!       "light": { "accent": "#0a66e0" }
//!     },
//!     "test": {
//!       "preset": "default",
//!       "dark": {},
//!       "light": {}
//!     }
//!   }
//! }
//! ```

use std::collections::BTreeMap;
use std::fmt;

/// Environment variable that enables test-mode windows (`[TEST]` badge, `colors.test` palette, initially collapsed).
pub const ENV_TEST_WINDOW: &str = "OPREASON_TEST_WINDOW";

/// Parses `OPREASON_TEST_WINDOW`: `"1"`, `"true"`, `"yes"`, `"on"` (ASCII case-insensitive) enable test mode;
/// everything else (`"0"`, `"false"`, `"off"`, empty, or unset) disables it.
pub fn parse_test_window(value: Option<&str>) -> bool {
    value.is_some_and(|raw| {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Whether `OPREASON_TEST_WINDOW` is enabled in the current process environment.
pub fn is_test_window() -> bool {
    parse_test_window(std::env::var(ENV_TEST_WINDOW).ok().as_deref())
}

/// Which window color mode is configured: normal runs or test runs (`OPREASON_TEST_WINDOW=1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ColorMode {
    Normal,
    Test,
}

impl ColorMode {
    pub const ALL: [ColorMode; 2] = [ColorMode::Normal, ColorMode::Test];

    pub fn as_str(self) -> &'static str {
        match self {
            ColorMode::Normal => "normal",
            ColorMode::Test => "test",
        }
    }

    pub fn parse(word: &str) -> Option<ColorMode> {
        match word {
            "normal" => Some(ColorMode::Normal),
            "test" => Some(ColorMode::Test),
            _ => None,
        }
    }
}

/// Dark or light appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Appearance {
    Dark,
    Light,
}

impl Appearance {
    pub const ALL: [Appearance; 2] = [Appearance::Dark, Appearance::Light];

    pub fn as_str(self) -> &'static str {
        match self {
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        }
    }

    pub fn parse(word: &str) -> Option<Appearance> {
        match word {
            "dark" => Some(Appearance::Dark),
            "light" => Some(Appearance::Light),
            _ => None,
        }
    }
}

/// Built-in palette presets shared with ask-reason (`default` + 6 concrete palettes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ColorPreset {
    /// Mode default (`blue` for normal op-reason windows, `test` for test windows).
    #[default]
    Default,
    /// 1Password-aligned blue palette (op-reason default).
    Blue,
    /// Warm amber / gold palette.
    Amber,
    /// Cool teal palette.
    Teal,
    /// Deep purple palette.
    Purple,
    /// Neutral Windows 11 slate palette (legacy look).
    Slate,
    /// Magenta / purple test-mode palette.
    Test,
}

impl ColorPreset {
    /// All selectable preset values, including `default`.
    pub const ALL: [ColorPreset; 7] = [
        ColorPreset::Default,
        ColorPreset::Blue,
        ColorPreset::Amber,
        ColorPreset::Teal,
        ColorPreset::Purple,
        ColorPreset::Slate,
        ColorPreset::Test,
    ];

    /// The 6 concrete palettes (every preset other than `default`).
    pub const CONCRETE: [ColorPreset; 6] = [
        ColorPreset::Blue,
        ColorPreset::Amber,
        ColorPreset::Teal,
        ColorPreset::Purple,
        ColorPreset::Slate,
        ColorPreset::Test,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ColorPreset::Default => "default",
            ColorPreset::Blue => "blue",
            ColorPreset::Amber => "amber",
            ColorPreset::Teal => "teal",
            ColorPreset::Purple => "purple",
            ColorPreset::Slate => "slate",
            ColorPreset::Test => "test",
        }
    }

    pub fn parse(word: &str) -> Option<ColorPreset> {
        match word {
            "default" => Some(ColorPreset::Default),
            "blue" => Some(ColorPreset::Blue),
            "amber" => Some(ColorPreset::Amber),
            "teal" => Some(ColorPreset::Teal),
            "purple" => Some(ColorPreset::Purple),
            "slate" => Some(ColorPreset::Slate),
            "test" => Some(ColorPreset::Test),
            _ => None,
        }
    }

    /// Resolves `Default` to the concrete preset for `mode` (`blue` for normal, `test` for test).
    pub fn resolve(self, mode: ColorMode) -> ColorPreset {
        match self {
            ColorPreset::Default => match mode {
                ColorMode::Normal => ColorPreset::Blue,
                ColorMode::Test => ColorPreset::Test,
            },
            other => other,
        }
    }
}

/// The 11 customizable color roles shared across op-reason and ask-reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ColorRole {
    Background,
    HeaderBg,
    Surface,
    Border,
    Accent,
    Text,
    Secondary,
    CodeBg,
    BandBg,
    Caution,
    Critical,
}

impl ColorRole {
    /// All 11 customizable color roles in canonical display order.
    pub const ALL: [ColorRole; 11] = [
        ColorRole::Background,
        ColorRole::HeaderBg,
        ColorRole::Surface,
        ColorRole::Border,
        ColorRole::Accent,
        ColorRole::Text,
        ColorRole::Secondary,
        ColorRole::CodeBg,
        ColorRole::BandBg,
        ColorRole::Caution,
        ColorRole::Critical,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ColorRole::Background => "background",
            ColorRole::HeaderBg => "header_bg",
            ColorRole::Surface => "surface",
            ColorRole::Border => "border",
            ColorRole::Accent => "accent",
            ColorRole::Text => "text",
            ColorRole::Secondary => "secondary",
            ColorRole::CodeBg => "code_bg",
            ColorRole::BandBg => "band_bg",
            ColorRole::Caution => "caution",
            ColorRole::Critical => "critical",
        }
    }

    pub fn parse(word: &str) -> Option<ColorRole> {
        match word {
            "background" => Some(ColorRole::Background),
            "header_bg" => Some(ColorRole::HeaderBg),
            "surface" => Some(ColorRole::Surface),
            "border" => Some(ColorRole::Border),
            "accent" => Some(ColorRole::Accent),
            "text" => Some(ColorRole::Text),
            "secondary" => Some(ColorRole::Secondary),
            "code_bg" => Some(ColorRole::CodeBg),
            "band_bg" => Some(ColorRole::BandBg),
            "caution" => Some(ColorRole::Caution),
            "critical" => Some(ColorRole::Critical),
            _ => None,
        }
    }
}

/// An sRGB color in `#rrggbb` form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HexColor(pub u8, pub u8, pub u8);

impl HexColor {
    /// Parses `#RRGGBB` (ASCII hex digits, case-insensitive).
    pub fn parse(text: &str) -> Option<HexColor> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(HexColor(r, g, b))
    }

    /// Formats as normalized lowercase `#rrggbb`.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// Returns `(r, g, b)`.
    pub const fn rgb(self) -> (u8, u8, u8) {
        (self.0, self.1, self.2)
    }
}

impl fmt::Display for HexColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// Per-role `#rrggbb` overrides for one `(mode, appearance)` pair.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleOverrides {
    roles: BTreeMap<ColorRole, HexColor>,
}

impl RoleOverrides {
    pub fn get(&self, role: ColorRole) -> Option<HexColor> {
        self.roles.get(&role).copied()
    }

    pub fn set(&mut self, role: ColorRole, color: Option<HexColor>) {
        match color {
            Some(c) => {
                self.roles.insert(role, c);
            }
            None => {
                self.roles.remove(&role);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.roles.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (ColorRole, HexColor)> + '_ {
        self.roles.iter().map(|(&r, &c)| (r, c))
    }
}

/// Color configuration for one mode (`normal` or `test`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModeColors {
    /// Explicit preset, or `None` for the mode default (`default`).
    pub preset: Option<ColorPreset>,
    pub dark: RoleOverrides,
    pub light: RoleOverrides,
}

impl ModeColors {
    pub fn overrides(&self, appearance: Appearance) -> &RoleOverrides {
        match appearance {
            Appearance::Dark => &self.dark,
            Appearance::Light => &self.light,
        }
    }

    pub fn overrides_mut(&mut self, appearance: Appearance) -> &mut RoleOverrides {
        match appearance {
            Appearance::Dark => &mut self.dark,
            Appearance::Light => &mut self.light,
        }
    }

    /// Effective concrete preset for `mode`.
    pub fn effective_preset(&self, mode: ColorMode) -> ColorPreset {
        self.preset.unwrap_or(ColorPreset::Default).resolve(mode)
    }

    /// Configured preset as stored (`default` when unset or explicitly `default`).
    pub fn stored_preset(&self) -> ColorPreset {
        self.preset.unwrap_or(ColorPreset::Default)
    }
}

/// Complete `"colors"` configuration in `settings.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColorsConfig {
    pub normal: ModeColors,
    pub test: ModeColors,
}

impl ColorsConfig {
    pub fn mode(&self, mode: ColorMode) -> &ModeColors {
        match mode {
            ColorMode::Normal => &self.normal,
            ColorMode::Test => &self.test,
        }
    }

    pub fn mode_mut(&mut self, mode: ColorMode) -> &mut ModeColors {
        match mode {
            ColorMode::Normal => &mut self.normal,
            ColorMode::Test => &mut self.test,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_color_parses_and_normalizes_case_insensitively() {
        assert_eq!(HexColor::parse("#0f1a2b"), Some(HexColor(0x0f, 0x1a, 0x2b)));
        assert_eq!(HexColor::parse("#0F1A2B"), Some(HexColor(0x0f, 0x1a, 0x2b)));
        assert_eq!(HexColor::parse("#AbCdEf").unwrap().to_hex(), "#abcdef");
        for bad in [
            "", "#", "#123", "#12345", "#1234567", "0f1a2b", "#gggggg", " #0f1a2b", "#0f1a2b ",
        ] {
            assert_eq!(HexColor::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn presets_and_roles_round_trip() {
        assert_eq!(ColorPreset::ALL.len(), 7);
        assert_eq!(ColorPreset::CONCRETE.len(), 6);
        for p in ColorPreset::ALL {
            assert_eq!(ColorPreset::parse(p.as_str()), Some(p));
        }
        assert_eq!(
            ColorPreset::Default.resolve(ColorMode::Normal),
            ColorPreset::Blue
        );
        assert_eq!(
            ColorPreset::Default.resolve(ColorMode::Test),
            ColorPreset::Test
        );
        assert_eq!(
            ColorPreset::Amber.resolve(ColorMode::Test),
            ColorPreset::Amber
        );

        assert_eq!(ColorRole::ALL.len(), 11);
        for r in ColorRole::ALL {
            assert_eq!(ColorRole::parse(r.as_str()), Some(r));
        }
        for m in ColorMode::ALL {
            assert_eq!(ColorMode::parse(m.as_str()), Some(m));
        }
        for a in Appearance::ALL {
            assert_eq!(Appearance::parse(a.as_str()), Some(a));
        }
    }

    #[test]
    fn parse_test_window_handles_truthy_and_falsy_values() {
        for on in ["1", "true", "TRUE", "yes", "on", " 1 "] {
            assert!(parse_test_window(Some(on)), "{on:?}");
        }
        for off in ["", "0", "false", "no", "off", "2", "nope"] {
            assert!(!parse_test_window(Some(off)), "{off:?}");
        }
        assert!(!parse_test_window(None));
    }
}
