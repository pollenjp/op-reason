package readmesvg

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

type sourceNeedles struct {
	rel     string
	needles []string
}

func rustSources() []sourceNeedles {
	ui := []string{`"Claude Code (pid {pid})"`, `"{repo} · {branch}"`}
	for _, lang := range langs {
		for _, v := range windowTexts[lang].allValues() {
			ui = append(ui, fmt.Sprintf(`"%s"`, v))
		}
	}
	halves := make([]string, 0, len(switchItems))
	for _, it := range switchItems {
		titleCode := strings.ToUpper(it.code[:1]) + it.code[1:]
		halves = append(halves, fmt.Sprintf(`("%s", Lang::%s)`, it.label, titleCode))
	}
	ui = append(ui, fmt.Sprintf("pub const SWITCH: [(&str, Lang); 2] = [%s];", strings.Join(halves, ", ")))
	for _, lang := range langs {
		nt := notifyTexts[lang]
		ui = append(ui, fmt.Sprintf(`"%s"`, nt.toastReason), fmt.Sprintf(`"%s"`, nt.human))
	}

	messages := []string{fmt.Sprintf(`"%s"`, refusalPrefix)}
	for _, lang := range langs {
		messages = append(messages, usageShort[lang]...)
		messages = append(messages, fmt.Sprintf(`"%s"`, noReasonTexts[lang]))
	}

	logview := []string{
		fmt.Sprintf(`"%s".to_string()`, claudeCallerName),
		fmt.Sprintf(`%d, "…")`, reasonClip),
		fmt.Sprintf(`%d, "…")`, commandClip),
		"display_width(c) + 2)",
		fmt.Sprintf("0x%X..=0x%X", wideRanges[0].lo, wideRanges[0].hi),
		fmt.Sprintf("0x%X..=0x%X", wideRanges[len(wideRanges)-1].lo, wideRanges[len(wideRanges)-1].hi),
	}
	for _, lang := range langs {
		t := logTexts[lang]
		code := "Ja"
		if lang == "en" {
			code = "En"
		}
		quoted := make([]string, len(t.header))
		for i, h := range t.header {
			quoted[i] = fmt.Sprintf(`"%s"`, h)
		}
		logview = append(logview, strings.Join(quoted, ", "))
		logview = append(logview,
			fmt.Sprintf(`(Lang::%s, "approved") => "%s"`, code, t.approved),
			fmt.Sprintf(`(Lang::%s, "denied") => "%s"`, code, t.denied),
			fmt.Sprintf(`refused: "%s"`, t.refused),
			fmt.Sprintf(`human: "%s"`, t.human),
			fmt.Sprintf(`(Lang::%s, "no-reason") => "%s"`, code, t.noReason),
		)
	}

	type sizeConst struct {
		name string
		val  float64
	}
	sizes := []sizeConst{
		{"OUTER_WIDTH", winOuter},
		{"PAD_LEFT", padLeft},
		{"PAD_RIGHT", padRight},
		{"PAD_BOTTOM", padBottom},
		{"HDR_PAD_Y", hdrPadY},
		{"SCREEN_MARGIN", winTop},
		{"SECTION_GAP", sectionGap},
		{"TILE", tileSize},
		{"TILE_RADIUS", tileRadius},
		{"TILE_GAP", tileGap},
		{"BADGE_H", badgeH},
		{"BADGE_PAD_X", badgePadX},
		{"BADGE_RADIUS", badgeRadius},
		{"BADGE_GAP", badgeGap},
		{"CHEVRON_W", chevronW},
		{"CHEVRON_H", chevronH},
		{"CHEVRON_RADIUS", chevronRadius},
		{"CHEVRON_GAP", chevronGap},
		{"TITLE_SIZE", titleSize},
		{"REASON_SIZE", reasonSize},
		{"CODE_SIZE", codeSize},
		{"CHIP_H", chipH},
		{"CHIP_PAD", chipPad},
		{"CHIP_MARK", chipMark},
		{"CHIP_GAP", chipGap},
		{"CODE_PAD_X", codePadX},
		{"CODE_PAD_Y", codePadY},
		{"CODE_RADIUS", codeRadius},
		{"MARK_W", markW},
		{"BAND_PAD_X", bandPadX},
		{"BAND_PAD_Y", bandPadY},
		{"BAND_RADIUS", bandRadius},
		{"PILL_H", pillH},
		{"PILL_PAD", pillPad},
		{"PILL_GAP", pillGap},
		{"BAR_H", barH},
		{"BUTTON_H", buttonH},
		{"BUTTON_TOP_GAP", buttonTopGap},
		{"BUTTON_GAP", buttonGap},
		{"BUTTON_PAD_X", buttonPadX},
		{"BUTTON_MIN_W", buttonMinW},
		{"BUTTON_RADIUS", buttonRadius},
		{"TREE_INDENT", treeIndent},
		{"TREE_LINE", treeLine},
		{"TREE_TEXT", treeText},
		{"TREE_PILL_H", treePillH},
		{"TREE_INSET", treeInset},
		{"TREE_GAP", treeGap},
	}
	window := make([]string, 0, len(sizes)+80)
	for _, sc := range sizes {
		window = append(window, fmt.Sprintf("const %s: f32 = %.1f;", sc.name, sc.val))
	}
	window = append(window,
		fmt.Sprintf("const SKETCH: (f32, f32) = (%.1f, %.1f);", sketchW, sketchH),
		fmt.Sprintf("const COUNTDOWN_MS: u32 = %d;", countdownMS),
		`w!("Segoe UI")`,
		`w!("Cascadia Mono")`,
		fmt.Sprintf(`const APP_BADGE: &str = "%s";`, appBadge),
		"let tw = (right_edge - tx).max(120.0);",
		"let header_h = pad_y + content_h + pad_y;",
		"let (_, _, h) = b.label(&fonts.f10, &v.reason_label, (x0, y), width, Ink::Secondary)?;",
		"y += h + 10.0;",
		"ChipKind::Claude | ChipKind::Person | ChipKind::Other | ChipKind::Repo => CHIP_MARK,",
		"let chip_w = (2.0 * CHIP_PAD + mark + w).min(width);",
		"y = yy - CHIP_GAP + SECTION_GAP;",
		"(None, Some(t)) => &t.label, (None, None) => &v.code_label,",
		"let (_, _, h) = b.label(&fonts.f10, label, (x0, y), width, Ink::Secondary)?;",
		"if let Some(tree) = tree { y += h + 6.0; (y, code_h) = b.tree(tree, &v.wholes, y, fit)?;",
		"FactKind::Mono if tree.is_some() => {}",
		"let name_fmt = |solid: bool| if solid { &fonts.f10b } else { &fonts.f10 };",
		"name_w.push(fonts.text(name_fmt(f.solid), &f.label, NO_WRAP)?.1);",
		"let rx = x0 + TREE_INDENT * row.depth as f32; let tx = rx + TREE_TEXT;",
		".map(|(_, w)| w + 12.0)",
		"let avail = (right - TREE_INSET - room - tx).max(60.0);",
		"RowTone::Strong => (&fonts.f12b, Ink::Text), RowTone::Plain => (&fonts.f12, Ink::Secondary), RowTone::Faint => (&fonts.f12, Ink::Tertiary),",
		"let (l, w, h) = fonts.text(name_f, &row.name, avail)?;",
		"let (l, w, h) = fonts.text(&fonts.f11, &row.detail, avail)?; pieces.push(Piece::Text(l, w, h, Ink::Tertiary));",
		"let (l, w, h) = fonts.text(&fonts.f11b, m, avail - 12.0)?;",
		"Piece::Pill(_, w, _, mark) => w + if *mark { 12.0 } else { 14.0 },",
		"Piece::Pill(_, _, h, _) => h.max(TREE_PILL_H),",
		"let at = look::flow(&widths, avail, TREE_GAP);",
		"let mut line_h = vec![TREE_LINE; lines];",
		"line_h[*r] = line_h[*r].max(heights[k]);",
		"let mut yy = top + 2.0;",
		"let mid = top + 2.0 + line_h[0] / 2.0;",
		"(0..i).rev().find(|&k| tree.rows[k].depth + 1 == row.depth)",
		"let px = x0 + TREE_INDENT * tree.rows[p].depth as f32 + 5.0;",
		"self.line((px, mids[p] + 6.0), (px, mid), Ink::Tree, 1.5);",
		"self.line((px, mid), (tx - 4.0, mid), Ink::Tree, 1.5);",
		"Ink::Tree => p.tree,",
		"ChipKind::Claude => Ink::Claude, ChipKind::Person => Ink::Success, _ => Ink::Secondary,",
		"cx: rx + 5.0, cy: mid, r: 5.0,",
		"y: ly + (lh - h) / 2.0,",
		"let (pad, fill, stroke, ink) = if mark { (6.0, None, Some((Ink::Caution, 1.0)), Ink::Caution) } else {",
		"let py = ly + (lh - ph) / 2.0;",
		"self.rect(rect(x, py, widths[k], ph), ph / 2.0, fill, stroke);",
		"x: x + pad, y: py + (ph - h) / 2.0,",
		"y = yy + 2.0; let inner = right - TREE_INSET - tx; if i == tree.boxed { y += 2.0; let (box_h, h) = self.code_box(&tree.code, (tx, y), inner, fit)?;",
		"if let Some(note) = &tree.note { y += 3.0; let (_, _, h) = self.label(&fonts.m10, note, (tx, y), inner, Ink::Tertiary)?; y += h; } y += 4.0; }",
		"let (_, _, h) = self.label(&fonts.m10, line, (tx, y), inner, Ink::Tertiary)?; y += h + 4.0;",
		"let left = x0 + TREE_INDENT * first.depth as f32 - 5.0;",
		"let fr = right - 8.0 * k as f32;",
		"r: Rect { left, top: top - 1.0, right: fr, bottom: end + 1.0 + 3.0 * (n - 1 - k) as f32, }, radius: 6.0, fill: None, stroke: Some((Ink::Accent, if f.solid { 1.5 } else { 1.0 })), dashed: !f.solid,",
		"(0.0, top + 3.0),",
		"self.labels[i].x = fr - 6.0 - w;",
		"let box_h = code_h + 2.0 * CODE_PAD_Y;",
		"let (_, _, h) = b.label(&fonts.m10, note, (x0, y), width, Ink::Tertiary)?;",
		"let (_, _, h) = b.label(&fonts.m10, &fact.text, at, w, Ink::Tertiary)?;",
		"y += BAR_H + 7.0;",
		"let w = width - pill_w - PILL_GAP;",
		`format!(" · {}", v.status)`,
		"y += (h + 5.0).max(PILL_H);",
		"let bx = x0 + BAND_PAD_X + SKETCH.0 + 12.0;",
		"let inner = th + 3.0 + lh;",
		"let bh = inner.max(SKETCH.1) + 2.0 * BAND_PAD_Y;",
		"b.pill_width(lang)? + PILL_GAP",
		"width - MARK_W - pill_w,",
		"let row = if pill_here { h.max(PILL_H) } else { h };",
		"pill = Some(b.pill(lang, right, y + row - PILL_H)?);",
		"let bw = (w + 2.0 * BUTTON_PAD_X).max(BUTTON_MIN_W);",
		"rect(x, y, SKETCH.0, 40.0),",
		"rect(x + 44.0, y + 4.0, 16.0, 9.0),",
		"let prompt = rect(x + 22.0, y + 12.0, 20.0, 13.0);",
		"Sketch::Op => (Some((Ink::Accent, 1.0)), None, false),",
		"Sketch::Ask => (Some((Ink::Accent, 0.35)), Some((Ink::Accent, 1.0)), true),",
		"rect(x + 1.0, y + 34.0, 62.0, 5.0),",
		"rect(x + 28.0, y + 40.0, 8.0, 4.0),",
		"rect(x + 22.0, y + 44.0, 20.0, 2.0),",
		"ink: if l == lang { Ink::Text } else { Ink::Secondary },",
		"&rounded(inset(pill.rects[shown], 2.0), PILL_H / 2.0 - 2.0),",
		"let filled = n == 0 && *button != Button::Deny; let fmt = if filled { &fonts.f12b } else { &fonts.f12 };",
		"let (fill, border) = if b.filled { (Ink::Accent, None) } else if b.button == Button::Deny { (Ink::Surface, Some(Ink::Critical)) } else { (Ink::Surface, Some(Ink::Accent)) };",
		"let ink = if filled { Ink::OnAccent } else if *button == Button::Deny { Ink::Critical } else { Ink::Accent };",
	)

	settings := []string{
		settingsInfo[0],
		`pub const SETTINGS_FILE: &str = "settings.json";`,
		"pub const VERSION: u64 = 1;",
		`assert_eq!(render(None, Lang::Ja), r#"{"v":1,"lang":"ja"}"#);`,
	}

	values := []string{
		fmt.Sprintf("pub const DEFAULT_TIME_LIMIT: u64 = %d * 60;", limitMinutes),
		fmt.Sprintf("pub const DEFAULT_ANSWER_WAIT: u64 = %d;", answerWait),
	}

	var relayUI []string
	for _, lang := range langs {
		for _, v := range relayTexts[lang].allValues() {
			relayUI = append(relayUI, fmt.Sprintf(`"%s"`, v))
		}
	}
	relayUI = append(relayUI,
		`format!("{} {d}", t.destination)`,
		`(Some(d), Some(k)) => Some(format!("{d} · {}", fill(t.host_key, k))),`,
		`format!("{} {k}", t.key)`,
		`text: detail.join(" · "),`,
		"match look::root_command(&root.cmd) { Some(u) => (root_at, u.command, Some(u.frame)),",
		"if f.root.is_some() && !powershell {",
		"let frames = phase == Phase::Ask && !alone;",
		`let pid_of = |p: Option<u32>| p.map(|n| format!("pid {n}")).unwrap_or_default();`,
		"Caller::Claude { .. } => ChipKind::Claude,",
		"Caller::Claude { .. } => t.claude,",
		"let detail = [h.name.clone(), pid_of(h.pid)]",
		`.join(" · ");`,
		"dot: Some(dot), ..plain(0, name, detail, RowTone::Strong)",
		"mark: Some(t.root_mark.to_owned()), ..plain(root_at, &root.name, pid_of(Some(root.pid)), RowTone::Strong)",
		"rows.push(plain(rows.len(), &c.name, pid_of(c.pid), RowTone::Strong));",
		".then(|| (client_at.unwrap_or(root_at), f.command.clone()));",
		"out.push(frame(root_at, t.frame_call, true));",
		"let named = f.root.is_some() && !powershell;",
		"match named.then(|| look::program_name(&code)).flatten() {",
		`Some(name) => t.covers_name.replace("{0}", &name).replace("{1}", &limit),`,
		`format!("{covers}{waiting}"),`,
	)

	look := []string{
		`frame: format!("{head}\"…\""),`,
		"let kind = if i == 0 || (i == 1 && plain_word(&t.value)) {",
		`w.starts_with(['/', '~', '.']) || w.starts_with("op://") || w.contains('\\')`,
		`Some(sub) if name == "git" && plain_word(&sub.value) => {`,
	}

	passToast := []string{
		fmt.Sprintf("pub const SHOW_MS: u64 = %d;", showMS),
		fmt.Sprintf("pub const FADE_MS: u64 = %d;", fadeMS),
		fmt.Sprintf("pub const ENTER_MS: u64 = %d;", enterMS),
		fmt.Sprintf("pub const APPEAR_MS: u64 = %d;", appearMS),
		fmt.Sprintf("pub const EVICT_MS: u64 = %d;", evictMS),
		fmt.Sprintf("pub const BUMP_MS: u64 = %d;", bumpMS),
		fmt.Sprintf("pub const MAX_CARDS: usize = %d;", maxCards),
		fmt.Sprintf("pub const EDGE: f32 = %.1f;", toastEdge),
		fmt.Sprintf("pub const GAP: f32 = %.1f;", toastGap),
		fmt.Sprintf("pub const CARD_W: f32 = %.1f;", cardW),
		fmt.Sprintf("pub const CARD_H: f32 = %.1f;", cardH),
		fmt.Sprintf("pub const DROP: f32 = %.1f;", toastDrop),
		fmt.Sprintf("const EVICT_LINGER_MS: u64 = %d;", evictLingerMS),
		fmt.Sprintf("pub const OPACITY: f32 = %g;", toastOpacity),
		fmt.Sprintf("pub const MORE_GAP: f32 = %.1f;", moreGap),
		fmt.Sprintf("pub const MORE_H: f32 = %.1f;", moreH),
		"slot_y(MAX_CARDS - 1) + CARD_H + MORE_GAP",
		"opacity: shown * OPACITY,",
		"glow: glow * shown,",
	}

	passWindow := []string{
		fmt.Sprintf("const TEXT_X: f32 = %.1f;", toastTextX),
		"const TEXT_W: f32 = CARD_W - TEXT_X - 12.0;",
		fmt.Sprintf("const LINE1_TOP: f32 = %.1f;", toastLine1Top),
		fmt.Sprintf("const LINE2_TOP: f32 = %.1f;", toastLine2Top),
		fmt.Sprintf("const LINE3_TOP: f32 = %.1f;", toastLine3Top),
		fmt.Sprintf("const BODY_SIZE: f32 = %.1f;", toastBody),
		fmt.Sprintf("const SMALL_SIZE: f32 = %.1f;", toastSmall),
		"const BODY_LINE: (f32, f32) = (17.0, 13.0);",
		"const SMALL_LINE: (f32, f32) = (16.0, 12.0);",
		"const CHECK: (f32, f32, f32) = (18.0, 17.5, 8.0);",
		"const RADIUS: f32 = 6.0;",
		"const BAR_TOP: f32 = CARD_H - 5.0;",
		fmt.Sprintf("const DEST_SHARE: f32 = %g;", toastDestShare),
		fmt.Sprintf("const MORE_PAD: f32 = %.1f;", toastMorePad),
		fmt.Sprintf("const MORE_RADIUS: f32 = %.1f;", toastMoreRadius),
		fmt.Sprintf("const SHADOW: (f32, f32) = (0.16, %g);", toastShadow),
		"fill: brush(p.surface, 1.0)?,",
		"border: brush(p.line, 1.0)?,",
		"glow: brush(p.success, 0.9)?,",
		"green: brush(p.success, 1.0)?,",
		"pale: brush(p.success_tint, 1.0)?,",
		"white: brush(p.on_success, 1.0)?,",
		"black: brush(p.text, 1.0)?,",
		"dim: brush(p.secondary, 1.0)?,",
		"window::mono_family(&dw),",
		`&format!(" → {d}"),`,
		"TEXT_W * DEST_SHARE,",
		"rt.DrawTextLayout(at(TEXT_X, LINE2_TOP), &l.command.layout, &p.black, options);",
		"rt.DrawTextLayout(at(TEXT_X, LINE3_TOP), &l.why.layout, &p.dim, options);",
	}

	return []sourceNeedles{
		{rel: "crates/op-reason-win/src/ui.rs", needles: ui},
		{rel: "crates/op-reason-win/src/relay_ui.rs", needles: relayUI},
		{rel: "crates/op-reason-win/src/pass_toast.rs", needles: passToast},
		{rel: "crates/op-reason-win/src/win/pass_window.rs", needles: passWindow},
		{rel: "crates/op-reason-win/src/win/window.rs", needles: window},
		{rel: "crates/op-reason-win/src/look.rs", needles: look},
		{rel: "crates/op-reason-core/src/messages.rs", needles: messages},
		{rel: "crates/op-reason-core/src/logview.rs", needles: logview},
		{rel: "crates/op-reason-core/src/settings/file.rs", needles: settings},
		{rel: "crates/op-reason-core/src/settings/values.rs", needles: values},
	}
}

func darkNeedles() []string {
	out := make([]string, 0, len(darkPalette))
	for _, p := range darkPalette {
		out = append(out, fmt.Sprintf("    %s: Rgb::hex(0x%s),", p.key, p.val[1:]))
	}
	return out
}

func relayHTMLNeedles() []string {
	times := []string{
		fmt.Sprintf("SHOW = %d", showMS),
		fmt.Sprintf("FADE = %d", fadeMS),
		fmt.Sprintf("ENTER = %d", enterMS),
		fmt.Sprintf("APPEAR = %d", appearMS),
		fmt.Sprintf("EVICT = %d", evictMS),
		fmt.Sprintf("BUMP = %d", bumpMS),
		fmt.Sprintf("MAX = %d", maxCards),
		fmt.Sprintf("GAP = %g", toastGap),
		fmt.Sprintf("EDGE = %g", toastEdge),
		fmt.Sprintf("OPACITY = %g", toastOpacity),
		fmt.Sprintf("MORE_GAP = %g", moreGap),
		fmt.Sprintf("MORE_H = %g", moreH),
		fmt.Sprintf("MORE_PAD = %g", toastMorePad),
		fmt.Sprintf("ANSWER_WAIT = %d", answerWait),
		fmt.Sprintf("LIMIT = %d", limitMinutes),
		fmt.Sprintf("COUNTDOWN_MS = %d", countdownMS),
	}
	colors := make([]string, 0, len(darkPalette))
	for _, p := range darkPalette {
		if p.key == "code_path" || p.key == "pic_window" {
			continue
		}
		colors = append(colors, fmt.Sprintf("--op-%s: %s;", strings.ReplaceAll(p.key, "_", "-"), p.val))
	}
	keys := []string{
		"title", "subtitle", "reason", "tree_label", "root_mark", "frame_call", "countdown", "covers_name",
		"band_title", "allow", "deny",
		"pass_word", "pass_call", "pass_terminal", "no_reason",
	}
	var texts []string
	for _, lang := range langs {
		rt := relayTexts[lang]
		for _, k := range keys {
			texts = append(texts, rt.byKey(k))
		}
	}
	for _, lang := range langs {
		plain, tones := unmark(relayTexts[lang].bandLine)
		rs := []rune(plain)
		for i := 0; i < len(rs); {
			t := tones[i]
			j := i + 1
			for j < len(rs) && tones[j] == t {
				j++
			}
			texts = append(texts, string(rs[i:j]))
			i = j
		}
	}
	out := make([]string, 0, len(times)+len(colors)+len(texts))
	out = append(out, times...)
	out = append(out, colors...)
	out = append(out, texts...)
	return out
}

func squeeze(s string) string {
	return strings.Join(strings.Fields(s), " ")
}

func readUTF8(path string) (string, error) {
	b, err := os.ReadFile(path)
	if err != nil {
		return "", err
	}
	return strings.ReplaceAll(string(b), "\r\n", "\n"), nil
}

// CheckSources verifies that the copied texts, constants, colors, and HTML tokens still exist in the repo.
func CheckSources(root string) []string {
	var problems []string
	for _, src := range rustSources() {
		raw, err := readUTF8(filepath.Join(root, filepath.FromSlash(src.rel)))
		if err != nil {
			problems = append(problems, fmt.Sprintf("%s cannot be read: %v", src.rel, err))
			continue
		}
		body := squeeze(raw)
		for _, n := range src.needles {
			if !strings.Contains(body, squeeze(n)) {
				problems = append(problems, fmt.Sprintf("%s no longer has %q", src.rel, n))
			}
		}
	}

	theme, err := readUTF8(filepath.Join(root, filepath.FromSlash(themeRustPath)))
	if err != nil {
		problems = append(problems, fmt.Sprintf("%s cannot be read: %v", themeRustPath, err))
	} else {
		if !strings.Contains(theme, "pub const DARK: Palette = BLUE_DARK;") {
			problems = append(problems, fmt.Sprintf("%s: DARK is no longer BLUE_DARK", themeRustPath))
		}
		dark := ""
		if start := strings.Index(theme, "pub const BLUE_DARK: Palette = Palette {"); start >= 0 {
			if endRel := strings.Index(theme[start:], "};"); endRel >= 0 {
				dark = theme[start : start+endRel]
			}
		}
		for _, n := range darkNeedles() {
			if !strings.Contains(dark, n) {
				problems = append(problems, fmt.Sprintf("%s: BLUE_DARK no longer has %q", themeRustPath, strings.TrimSpace(n)))
			}
		}
	}

	htmlPath := filepath.Join(root, filepath.FromSlash(relayHTMLPath))
	htmlBody, err := readUTF8(htmlPath)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			problems = append(problems, fmt.Sprintf("%s is missing", relayHTMLPath))
		} else {
			problems = append(problems, fmt.Sprintf("%s cannot be read: %v", relayHTMLPath, err))
		}
	} else {
		for _, n := range relayHTMLNeedles() {
			if !strings.Contains(htmlBody, n) {
				problems = append(problems, fmt.Sprintf("%s no longer has %q", relayHTMLPath, n))
			}
		}
	}
	return problems
}

// Check verifies both the copied Rust/HTML sources and byte-exact match of all generated SVGs.
func Check(root string) ([]string, int) {
	problems := CheckSources(root)
	files := Build()
	for _, f := range files {
		full := filepath.Join(root, filepath.FromSlash(f.RelPath))
		raw, err := os.ReadFile(full)
		if err != nil {
			if errors.Is(err, os.ErrNotExist) {
				problems = append(problems, fmt.Sprintf("%s is missing", f.RelPath))
			} else {
				problems = append(problems, fmt.Sprintf("%s cannot be read: %v", f.RelPath, err))
			}
			continue
		}
		if string(raw) != f.Content {
			problems = append(problems, fmt.Sprintf("%s differs from the tool's output", f.RelPath))
		}
	}
	return problems, len(files)
}

// Write generates all SVGs under root with LF line endings and returns any source-check warnings and written files.
func Write(root string) ([]string, []SVGFile, error) {
	warnings := CheckSources(root)
	files := Build()
	for _, f := range files {
		full := filepath.Join(root, filepath.FromSlash(f.RelPath))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			return warnings, nil, fmt.Errorf("create parent dir for %s: %w", f.RelPath, err)
		}
		if err := os.WriteFile(full, []byte(f.Content), 0o644); err != nil {
			return warnings, nil, fmt.Errorf("write %s: %w", f.RelPath, err)
		}
	}
	return warnings, files, nil
}

// FindRepoRoot walks upward from startDir looking for the op-reason repository root.
func FindRepoRoot(startDir string) (string, error) {
	dir, err := filepath.Abs(startDir)
	if err != nil {
		return "", err
	}
	for {
		_, errCargo := os.Stat(filepath.Join(dir, "Cargo.toml"))
		_, errImages := os.Stat(filepath.Join(dir, "docs", "images"))
		if errCargo == nil && errImages == nil {
			return dir, nil
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return "", fmt.Errorf("could not locate repository root from %s", startDir)
		}
		dir = parent
	}
}
