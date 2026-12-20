package readmesvg

var langs = []string{"en", "ja"}

const (
	canvasW   = 880
	screenH   = 495.0
	captionH  = 44.0
	callW     = 1024.0
	callH     = 576.0
	relayW    = 1120.0
	relayH    = 630.0
	taskbarH  = 30.0
	advance   = 0.586
	inkColor  = "#1a1a1a"
	muted     = "#4b5563"
	lineColor = "#c9ced6"
	termBG    = "#0c0c0c"
	termBar   = "#202020"
	termFG    = "#cccccc"
	termDim   = "#8b8b8b"
	termPath  = "#3b8eea"
	toolWait  = "#8b8b8b"
	toolDone  = "#3fb950"
	bandColor = "#fbbf24"
	redColor  = "#b91c1c"
	greenCol  = "#15803d"
	approveCl = "#2563eb"

	uiFont = `"Segoe UI", "Yu Gothic UI", Meiryo, "Hiragino Sans", "Hiragino Kaku Gothic ProN", "Noto Sans CJK JP", ` +
		`"Noto Sans JP", system-ui, sans-serif`
	monoFont = `"Cascadia Mono", Consolas, Menlo, "DejaVu Sans Mono", "Noto Sans Mono", "Noto Sans Mono CJK JP", ` +
		`"BIZ UDGothic", ui-monospace, monospace`
)

const (
	winOuter      = 520.0
	winW          = winOuter - 2*7
	winRight      = 16.0 + 8.0
	winTop        = 16.0
	winCaption    = 30.0
	winRadius     = 8.0
	winBorder     = "#2c4b75"
	winClose      = "#c8c8c8"
	padLeft       = 14.0
	padRight      = 14.0
	padBottom     = 11.0
	hdrPadY       = 10.0
	textW         = winW - 2 - padLeft - padRight
	sectionGap    = 14.0
	tileSize      = 28.0
	tileRadius    = 7.0
	tileGap       = 10.0
	badgeH        = 18.0
	badgePadX     = 6.0
	badgeRadius   = 5.0
	badgeGap      = 6.0
	chevronW      = 24.0
	chevronH      = 24.0
	chevronRadius = 6.0
	chevronGap    = 8.0
	appBadge      = "op-reason"
	titleSize     = 14.0
	reasonSize    = 17.0
	codeSize      = 12.0
	chipH         = 24.0
	chipPad       = 9.0
	chipMark      = 16.0
	chipGap       = 6.0
	codePadX      = 10.0
	codePadY      = 8.0
	codeRadius    = 6.0
	markW         = 18.0
	bandPadX      = 10.0
	bandPadY      = 8.0
	bandRadius    = 8.0
	sketchW       = 64.0
	sketchH       = 46.0
	pillH         = 24.0
	pillPad       = 9.0
	pillGap       = 12.0
	barH          = 4.0
	buttonH       = 30.0
	buttonTopGap  = 14.0
	buttonGap     = 8.0
	buttonPadX    = 14.0
	buttonMinW    = 96.0
	buttonRadius  = 6.0
	treeIndent    = 16.0
	treeLine      = 16.0
	treeText      = 14.0
	treePillH     = 18.0
	treeInset     = 14.0
	treeGap       = 6.0
	countdownMS   = 250
	segoeAscent   = 2210.0 / 2048.0
	segoeLine     = (2210.0 + 514.0) / 2048.0
	monoAscent    = 0.93
	monoLine      = 1.17

	stepTiming = "step-end"
	moveTiming = "cubic-bezier(.4,.1,.2,1)"
	hiddenDecl = "opacity:0"
	shownDecl  = "opacity:1"
)

type kv struct {
	key string
	val string
}

// darkPalette preserves the exact insertion order of DARK in the original generator.
var darkPalette = []kv{
	{"background", "#0f1a2b"},
	{"header_bg", "#162742"},
	{"text", "#f1f6ff"},
	{"secondary", "#9db7db"},
	{"tertiary", "#88a4c9"},
	{"surface", "#1b2d47"},
	{"line", "#2c4b75"},
	{"code_bg", "#0a121f"},
	{"code_border", "#254066"},
	{"code_text", "#dce8f9"},
	{"code_path", "#e5b07b"},
	{"accent", "#4ea1ff"},
	{"on_accent", "#000000"},
	{"caution", "#fbbf24"},
	{"on_caution", "#000000"},
	{"critical", "#ff99a4"},
	{"success", "#6ccb5f"},
	{"on_success", "#000000"},
	{"success_tint", "#173222"},
	{"claude", "#c8b2ff"},
	{"band_bg", "#142947"},
	{"band_border", "#2b558c"},
	{"band_title", "#dbeafe"},
	{"band_text", "#93c5fd"},
	{"pic_screen", "#0e1c33"},
	{"pic_frame", "#93c5fd"},
	{"pic_taskbar", "#2b558c"},
	{"pic_stand", "#4b74a8"},
	{"pic_window", "#2c4b75"},
	{"switch_shown", "#2b456b"},
	{"tree", "#5b7aa3"},
}

var darkColors = func() map[string]string {
	m := make(map[string]string, len(darkPalette))
	for _, p := range darkPalette {
		m[p.key] = p.val
	}
	return m
}()

type runeRange struct {
	lo rune
	hi rune
}

var wideRanges = []runeRange{
	{0x1100, 0x115F},
	{0x2E80, 0x303E},
	{0x3041, 0x33FF},
	{0x3400, 0x4DBF},
	{0x4E00, 0x9FFF},
	{0xA000, 0xA4CF},
	{0xAC00, 0xD7A3},
	{0xF900, 0xFAFF},
	{0xFE30, 0xFE4F},
	{0xFF00, 0xFF60},
	{0xFFE0, 0xFFE6},
	{0x1F300, 0x1F64F},
	{0x1F900, 0x1F9FF},
	{0x20000, 0x3FFFD},
}

const (
	limitMinutes    = 60
	answerWait      = 60
	showMS          = 4000
	fadeMS          = 800
	enterMS         = 240
	appearMS        = 220
	evictMS         = 140
	bumpMS          = 420
	maxCards        = 3
	toastEdge       = 12.0
	toastGap        = 8.0
	cardW           = 300.0
	cardH           = 70.0
	toastDrop       = 12.0
	evictLingerMS   = 40
	toastOpacity    = 0.9
	moreGap         = 4.0
	moreH           = 16.0
	toastTextX      = 36.0
	toastTextW      = cardW - 36.0 - 12.0
	toastLine1Top   = 9.0
	toastLine2Top   = 26.0
	toastLine3Top   = 43.0
	toastBody       = 12.0
	toastSmall      = 11.0
	toastDestShare  = 0.6
	toastShadow     = 0.4
	toastMorePad    = 6.0
	toastMoreRadius = 4.0

	relayHTMLPath = "docs/html/relay-screens.html"
	themeRustPath = "crates/op-reason-win/src/theme.rs"

	promptW    = 260.0
	promptX    = callW - winRight - winW - 12 - promptW
	promptApp  = "WindowsTerminal"
	promptEm   = 1.0 / 23.0
	promptInk  = "#262626"
	promptBlue = "#0572ec"

	easeOutTiming  = "cubic-bezier(.33,1,.68,1)"
	hostKeyFP      = "SHA256:x5QvN2…"
	keyFingerprint = "SHA256:Jq7c0R…"
	noteW          = 340.0
	noteH          = 96.0

	reasonClip  = 48
	commandClip = 60
)

// generatedComment is the line-2 header comment embedded in every generated SVG.
var generatedComment = "<!-- Made by go tool make-readme-svgs: change the tool, not this file -->"
