//! The characters that a window or a terminal does not draw as themselves (design
//! `2026-12-06-shown-text-and-ssh-facts-design.md` §2), and how op-reason shows and records them.
//!
//! - **Invisible**: Unicode's format characters (General_Category Cf) and default ignorable code points (Unicode 18):
//!   among them the marks that change the direction of text (Bidi_Control: U+061C, U+200E, U+200F, U+202A–U+202E,
//!   U+2066–U+2069), zero-width spaces and joiners, the byte order mark, variation selectors and tags. They could make a
//!   command, a reason or a path read as something else than it is (`exe.txt` drawn as `txt.exe`), or hide text.
//!   op-reason shows each as its code point, `<U+202E>` ([`mark`]).
//! - **Breaks**: the control characters (C0, DEL, C1) and U+2028, U+2029: they move text to another line or drive a
//!   terminal. A line that op-reason shows has a space for each.
//!
//! The PowerShell entry and the launcher keep the same table (`Test-Invisible` in `windows/op-reason.ps1` and
//! `launcher/launcher.ps1`); a test compares them with [`INVISIBLE`].

use std::fmt::Write as _;

/// The invisible code points, as sorted, disjoint, inclusive ranges: the union of General_Category Cf and
/// Default_Ignorable_Code_Point in Unicode 18.0 (`DerivedGeneralCategory.txt`, `DerivedCoreProperties.txt`).
pub const INVISIBLE: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),   // SOFT HYPHEN
    (0x034F, 0x034F),   // COMBINING GRAPHEME JOINER
    (0x0600, 0x0605),   // ARABIC NUMBER SIGN..ARABIC NUMBER MARK ABOVE
    (0x061C, 0x061C),   // ARABIC LETTER MARK
    (0x06DD, 0x06DD),   // ARABIC END OF AYAH
    (0x070F, 0x070F),   // SYRIAC ABBREVIATION MARK
    (0x0890, 0x0891),   // ARABIC POUND MARK ABOVE..ARABIC PIASTRE MARK ABOVE
    (0x08E2, 0x08E2),   // ARABIC DISPUTED END OF AYAH
    (0x115F, 0x1160),   // HANGUL CHOSEONG FILLER..HANGUL JUNGSEONG FILLER
    (0x17B4, 0x17B5),   // KHMER VOWEL INHERENT AQ..KHMER VOWEL INHERENT AA
    (0x180B, 0x180F),   // MONGOLIAN FREE VARIATION SELECTORS, MONGOLIAN VOWEL SEPARATOR
    (0x200B, 0x200F),   // ZERO WIDTH SPACE..RIGHT-TO-LEFT MARK
    (0x202A, 0x202E),   // LEFT-TO-RIGHT EMBEDDING..RIGHT-TO-LEFT OVERRIDE
    (0x2060, 0x206F),   // WORD JOINER..NOMINAL DIGIT SHAPES (the isolates among them)
    (0x3164, 0x3164),   // HANGUL FILLER
    (0xFE00, 0xFE0F),   // VARIATION SELECTOR-1..VARIATION SELECTOR-16
    (0xFEFF, 0xFEFF),   // ZERO WIDTH NO-BREAK SPACE (byte order mark)
    (0xFFA0, 0xFFA0),   // HALFWIDTH HANGUL FILLER
    (0xFFF0, 0xFFFB),   // reserved, INTERLINEAR ANNOTATION ANCHOR..TERMINATOR
    (0x110BD, 0x110BD), // KAITHI NUMBER SIGN
    (0x110CD, 0x110CD), // KAITHI NUMBER SIGN ABOVE
    (0x13430, 0x1343F), // EGYPTIAN HIEROGLYPH FORMAT CONTROLS
    (0x1BCA0, 0x1BCA3), // SHORTHAND FORMAT LETTER OVERLAP..SHORTHAND FORMAT UP STEP
    (0x1D173, 0x1D17A), // MUSICAL SYMBOL BEGIN BEAM..MUSICAL SYMBOL END PHRASE
    (0xE0000, 0xE0FFF), // LANGUAGE TAG, TAG SPACE..CANCEL TAG, VARIATION SELECTOR-17..-256, reserved
];

/// Whether `c` is drawn as nothing, or changes how the text around it is drawn ([`INVISIBLE`]).
pub fn is_invisible(c: char) -> bool {
    let u = c as u32;
    INVISIBLE
        .binary_search_by(|&(lo, hi)| {
            if hi < u {
                std::cmp::Ordering::Less
            } else if lo > u {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Whether `c` breaks a line or drives a terminal: a control character (C0, DEL, C1), U+2028 or U+2029.
pub fn is_break(c: char) -> bool {
    c.is_control() || c == '\u{2028}' || c == '\u{2029}'
}

/// The code point of `c` as op-reason shows an invisible character: `<U+202E>` (at least four hexadecimal digits).
pub fn mark(c: char) -> String {
    format!("<U+{:04X}>", c as u32)
}

/// `text` as one line that shows what it holds: a space for each break ([`is_break`]), the code point for each
/// invisible character ([`mark`]). The windows, the toasts and the notifications show caller's text this way, and so
/// do the command lines and the reasons that the records keep.
pub fn line(text: &str) -> String {
    if !text.chars().any(|c| is_break(c) || is_invisible(c)) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        if is_break(c) {
            out.push(' ');
        } else if is_invisible(c) {
            let _ = write!(out, "<U+{:04X}>", c as u32);
        } else {
            out.push(c);
        }
    }
    out
}

/// Serialized JSON with the characters that JSON leaves as they are and a terminal or an editor would not show as
/// themselves (DEL, C1 controls, U+2028, U+2029 and the invisible characters) written as `\uXXXX` (two escapes, a
/// surrogate pair, above U+FFFF). The value stays the same for a JSON reader; the line shows the escape instead of a
/// character that could hide or reorder text. Characters below U+007F are never touched (they cannot be raw inside a
/// string, and the line's structure stays as it is).
pub fn json(text: &str) -> String {
    let hidden = |c: char| c >= '\u{7f}' && (is_break(c) || is_invisible(c));
    if !text.chars().any(hidden) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        if hidden(c) {
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_disjoint() {
        for w in INVISIBLE.windows(2) {
            assert!(w[0].0 <= w[0].1 && w[0].1 < w[1].0, "{w:x?}");
        }
    }

    #[test]
    fn invisible_characters() {
        // the marks that change the direction of text (Bidi_Control), all of them
        for c in [
            '\u{061C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}',
            '\u{202E}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ] {
            assert!(is_invisible(c), "{:04X}", c as u32);
        }
        // zero width, joiners, soft hyphen, BOM, fillers, variation selectors, tags
        for c in [
            '\u{200B}',
            '\u{200C}',
            '\u{200D}',
            '\u{2060}',
            '\u{00AD}',
            '\u{FEFF}',
            '\u{3164}',
            '\u{115F}',
            '\u{FE0F}',
            '\u{E0001}',
            '\u{E0041}',
            '\u{E007F}',
            '\u{E0100}',
            '\u{1D173}',
            '\u{FFF9}',
        ] {
            assert!(is_invisible(c), "{:04X}", c as u32);
        }
        // visible text, spaces and the characters around the ranges
        for c in [
            'a',
            ' ',
            '日',
            'ア',
            '😀',
            '\u{3000}',
            '\u{00A0}',
            '\u{2000}',
            '\u{200A}',
            '\u{2010}',
            '\u{2029}',
            '\u{2070}',
            '\u{FE10}',
            '\u{FFFC}',
            '\u{FFFD}',
            '\u{E1000}',
            '\u{0085}',
        ] {
            assert!(!is_invisible(c), "{:04X}", c as u32);
        }
    }

    #[test]
    fn breaks() {
        for c in [
            '\n', '\r', '\t', '\u{1b}', '\u{7f}', '\u{85}', '\u{9f}', '\u{2028}', '\u{2029}',
        ] {
            assert!(is_break(c), "{:04X}", c as u32);
        }
        for c in [' ', 'a', '\u{a0}', '\u{202E}'] {
            assert!(!is_break(c), "{:04X}", c as u32);
        }
    }

    #[test]
    fn a_line_shows_what_it_holds() {
        assert_eq!(line("git push"), "git push");
        assert_eq!(line("fix\u{202E}gnp.exe"), "fix<U+202E>gnp.exe");
        assert_eq!(line("a\nb\u{2028}c\u{85}d"), "a b c d");
        assert_eq!(line("ma\u{200B}in"), "ma<U+200B>in");
        assert_eq!(line("x\u{E0041}\u{E0042}"), "x<U+E0041><U+E0042>");
        assert_eq!(line("理由\u{2066}です"), "理由<U+2066>です");
        assert_eq!(mark('\u{AD}'), "<U+00AD>");
        // the marks themselves are plain text: shown again, they stay as they are
        let once = line("a\u{202E}b");
        assert_eq!(line(&once), once);
    }

    #[test]
    fn json_escapes_what_it_leaves_raw() {
        let raw = serde_json::to_string(&serde_json::json!({
            "reason": "a\u{202E}b\u{2028}c\u{85}d\u{7f}",
            "cwd": "~/日本/x\u{E0041}",
            "tab": "\t",
        }))
        .unwrap();
        let escaped = json(&raw);
        // the escapes as text (as in json.rs): a backslash from a variable
        let bs = '\\';
        let want = format!(r#""reason":"a{bs}u202eb{bs}u2028c{bs}u0085d{bs}u007f""#);
        assert!(escaped.contains(&want), "{escaped}");
        let want = format!(r#""cwd":"~/日本/x{bs}udb40{bs}udc41""#);
        assert!(
            escaped.contains(&want),
            "Japanese stays; a tag becomes a surrogate pair: {escaped}"
        );
        assert!(escaped.contains(r#""tab":"\t""#), "{escaped}");
        let back: serde_json::Value = serde_json::from_str(&escaped).unwrap();
        let orig: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, orig, "the same value for a JSON reader");
        let plain = r#"{"a":"日本","b":1}"#;
        assert_eq!(json(plain), plain);
    }
}
