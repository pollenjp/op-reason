package readmesvg

import (
	"fmt"
	"math"
	"strconv"
	"strings"
	"unicode"
)

func num(v float64) string {
	s := strconv.FormatFloat(v, 'f', 2, 64)
	s = strings.TrimRight(s, "0")
	s = strings.TrimRight(s, ".")
	if s == "" || s == "-0" {
		return "0"
	}
	return s
}

var svgEscaper = strings.NewReplacer(
	"&", "&amp;",
	"<", "&lt;",
	">", "&gt;",
	`"`, "&quot;",
)

func esc(s string) string {
	return svgEscaper.Replace(s)
}

func isWide(r rune) bool {
	for _, rg := range wideRanges {
		if r >= rg.lo && r <= rg.hi {
			return true
		}
	}
	return false
}

func cols(s string) int {
	n := 0
	for _, ch := range s {
		if unicode.Is(unicode.Cc, ch) {
			continue
		}
		if isWide(ch) {
			n += 2
		} else {
			n++
		}
	}
	return n
}

func clip(s string, n int) string {
	rs := []rune(s)
	if len(rs) <= n {
		return s
	}
	return string(rs[:n]) + "…"
}

func estWidth(s string, size float64, bold bool) float64 {
	w := 0.0
	for _, ch := range s {
		switch {
		case isWide(ch):
			w += 1.0
		case ch == ' ' || ch == '·':
			w += 0.27
		case strings.ContainsRune(`ijlt.,:;'|!()[]/\-`, ch):
			w += 0.3
		case strings.ContainsRune("mwMW@", ch):
			w += 0.85
		case strings.ContainsRune("→×~", ch):
			w += 0.62
		case unicode.IsUpper(ch) || unicode.IsDigit(ch):
			w += 0.58
		default:
			w += 0.5
		}
	}
	mult := 1.0
	if bold {
		mult = 1.06
	}
	return w * size * mult
}

func fit(s string, size, width float64, bold bool) string {
	if estWidth(s, size, bold) <= width {
		return s
	}
	rs := []rune(s)
	for len(rs) > 0 && estWidth(string(rs)+"…", size, bold) > width {
		rs = rs[:len(rs)-1]
	}
	return strings.TrimRightFunc(string(rs), unicode.IsSpace) + "…"
}

func colFit(s string, n int) string {
	if cols(s) <= n {
		return s
	}
	rs := []rune(s)
	for len(rs) > 0 && cols(string(rs))+1 > n {
		rs = rs[:len(rs)-1]
	}
	return string(rs) + "…"
}

const (
	noLineStart = "、。，．・：；？！ー)）]」』〕｝〉》】…ぁぃぅぇぉっゃゅょァィゥェォッャュョ"
	noLineEnd   = "(（[「『〔｛〈《【"
)

type spanRange struct {
	a int
	b int
}

func wrapAt(s string, fits func(string) bool) []spanRange {
	rs := []rune(s)
	var pieces []spanRange
	start := 0
	for i := 1; i < len(rs); i++ {
		a, b := rs[i-1], rs[i]
		if b != ' ' && (a == ' ' || ((isWide(a) || isWide(b)) && !strings.ContainsRune(noLineEnd, a) && !strings.ContainsRune(noLineStart, b))) {
			pieces = append(pieces, spanRange{start, i})
			start = i
		}
	}
	pieces = append(pieces, spanRange{start, len(rs)})

	var lines []spanRange
	var cur *spanRange
	for _, p := range pieces {
		if cur == nil {
			c := p
			cur = &c
		} else if fits(strings.TrimRight(string(rs[cur.a:p.b]), " ")) {
			cur.b = p.b
		} else {
			lines = append(lines, *cur)
			c := p
			cur = &c
		}
		for cur.b-cur.a > 1 && !fits(strings.TrimRight(string(rs[cur.a:cur.b]), " ")) {
			k := cur.b - 1
			for k-cur.a > 1 && !fits(string(rs[cur.a:k])) {
				k--
			}
			lines = append(lines, spanRange{cur.a, k})
			cur = &spanRange{k, cur.b}
		}
	}
	if cur != nil {
		lines = append(lines, *cur)
	}
	out := make([]spanRange, 0, len(lines))
	for _, l := range lines {
		b := l.b
		for b > l.a && rs[b-1] == ' ' {
			b--
		}
		out = append(out, spanRange{l.a, b})
	}
	return out
}

func unmark(s string) (string, []string) {
	rs := []rune(s)
	var out []rune
	var tones []string
	for i := 0; i < len(rs); {
		var closeCh rune
		switch rs[i] {
		case '⟦':
			closeCh = '⟧'
		case '⟪':
			closeCh = '⟫'
		}
		end := -1
		if closeCh != 0 {
			for j := i + 1; j < len(rs); j++ {
				if rs[j] == closeCh {
					end = j
					break
				}
			}
		}
		if end >= 0 {
			tone := "caution"
			if rs[i] == '⟦' {
				tone = "accent"
			}
			for j := i + 1; j < end; j++ {
				out = append(out, rs[j])
				tones = append(tones, tone)
			}
			i = end + 1
		} else {
			out = append(out, rs[i])
			tones = append(tones, "")
			i++
		}
	}
	return string(out), tones
}

func lh(size float64) float64 {
	return size * segoeLine
}

func hasAnyTone(tones []string) bool {
	for _, t := range tones {
		if t != "" {
			return true
		}
	}
	return false
}

func wline(x, top float64, s string, size float64, fill string, bold bool, anchor string, tones []string) string {
	if s == "" {
		return ""
	}
	if hasAnyTone(tones) {
		rs := []rune(s)
		var b strings.Builder
		at := x
		for i := 0; i < len(rs); {
			t := tones[i]
			j := i + 1
			for j < len(rs) && tones[j] == t {
				j++
			}
			part := string(rs[i:j])
			tint := fill
			switch t {
			case "accent":
				tint = darkColors["accent"]
			case "caution":
				tint = darkColors["caution"]
			}
			b.WriteString(wline(at, top, part, size, tint, bold, "", nil))
			at += estWidth(part, size, bold)
			i = j
		}
		return b.String()
	}
	a := ""
	if anchor != "" {
		a = fmt.Sprintf(` text-anchor="%s"`, anchor)
	}
	c := ""
	if bold {
		c = ` class="b"`
	}
	return fmt.Sprintf(
		`<text x="%s" y="%s" font-size="%s" fill="%s"%s%s textLength="%s" lengthAdjust="spacingAndGlyphs" xml:space="preserve">%s</text>`,
		num(x), num(top+size*segoeAscent), num(size), fill, c, a, num(estWidth(s, size, bold)), esc(s),
	)
}

func para(x, top float64, s string, size float64, fill string, width float64, bold bool) (string, float64, float64) {
	plain, tones := unmark(s)
	rs := []rune(plain)
	spans := wrapAt(plain, func(t string) bool {
		return estWidth(t, size, bold) <= width+1e-6
	})
	var b strings.Builder
	maxW := 0.0
	for i, sp := range spans {
		part := string(rs[sp.a:sp.b])
		b.WriteString(wline(x, top+float64(i)*lh(size), part, size, fill, bold, "", tones[sp.a:sp.b]))
		pw := estWidth(part, size, bold)
		if i == 0 || pw > maxW {
			maxW = pw
		}
	}
	return b.String(), float64(len(spans)) * lh(size), maxW
}

func monoPara(x, top float64, s string, size float64, fill string, width float64) (string, float64) {
	n := int(math.Floor(width / (size * advance)))
	rs := []rune(s)
	spans := wrapAt(s, func(t string) bool {
		return cols(t) <= n
	})
	line := size * monoLine
	var b strings.Builder
	for i, sp := range spans {
		b.WriteString(mono(x, top+float64(i)*line+size*monoAscent, string(rs[sp.a:sp.b]), size, fill, false))
	}
	return b.String(), float64(len(spans)) * line
}

func box(x, y, w, h, rx float64, fill, stroke string, sw float64, more string) string {
	r := ""
	if rx != 0 {
		r = fmt.Sprintf(` rx="%s"`, num(math.Min(rx, math.Min(w/2, h/2))))
	}
	s := ""
	if stroke != "" {
		s = fmt.Sprintf(` stroke="%s"`, stroke)
		if sw != 1 {
			s += fmt.Sprintf(` stroke-width="%s"`, num(sw))
		}
	}
	return fmt.Sprintf(`<rect x="%s" y="%s" width="%s" height="%s"%s fill="%s"%s%s/>`,
		num(x), num(y), num(w), num(h), r, fill, s, more)
}

func dot(cx, cy, r float64, fill string) string {
	return fmt.Sprintf(`<circle cx="%s" cy="%s" r="%s" fill="%s"/>`, num(cx), num(cy), num(r), fill)
}

type cmdToken struct {
	value string
	start int
	end   int
}

func commandTokens(s string) ([]cmdToken, bool) {
	rs := []rune(s)
	var out []cmdToken
	i, n := 0, len(rs)
	for i < n {
		if rs[i] == ' ' || rs[i] == '\t' {
			i++
			continue
		}
		start := i
		var value []rune
		quoted := false
		end := n
		for i < n {
			c := rs[i]
			if !quoted && (c == ' ' || c == '\t') {
				end = i
				break
			}
			i++
			switch {
			case c == '"':
				quoted = !quoted
			case c == '\\' && quoted && i < n && rs[i] == '"':
				i++
				value = append(value, '"')
			default:
				value = append(value, c)
			}
		}
		if quoted {
			return nil, false
		}
		out = append(out, cmdToken{value: string(value), start: start, end: end})
	}
	return out, true
}

func isAlpha(r rune) bool {
	return unicode.IsLetter(r)
}

func isAlnum(r rune) bool {
	return unicode.IsLetter(r) || unicode.IsNumber(r)
}

func plainWord(w string) bool {
	if w == "" {
		return false
	}
	rs := []rune(w)
	if !isAlpha(rs[0]) {
		return false
	}
	for _, c := range rs {
		if !isAlnum(c) && c != '-' && c != '_' {
			return false
		}
	}
	return true
}

func programName(command string) string {
	words, ok := commandTokens(command)
	if !ok || len(words) == 0 {
		words = []cmdToken{{value: "", start: 0, end: 0}}
	}
	first := strings.ReplaceAll(words[0].value, `\`, "/")
	if idx := strings.LastIndex(first, "/"); idx >= 0 {
		first = first[idx+1:]
	}
	shown := first
	if strings.HasSuffix(strings.ToLower(first), ".exe") {
		shown = first[:len(first)-4]
	}
	if strings.ToLower(shown) == "git" && len(words) > 1 && plainWord(words[1].value) {
		return fmt.Sprintf("%s %s", shown, words[1].value)
	}
	return shown
}

type wordSpan struct {
	start int
	end   int
	kind  string
}

func pathWord(w string) bool {
	if strings.HasPrefix(w, "/") || strings.HasPrefix(w, "~") || strings.HasPrefix(w, ".") ||
		strings.HasPrefix(w, "op://") || strings.Contains(w, `\`) {
		return true
	}
	rs := []rune(w)
	for k := 1; k < len(rs)-1; k++ {
		if rs[k] == '.' && isAlnum(rs[k-1]) && isAlnum(rs[k+1]) {
			return true
		}
	}
	return false
}

func colorWords(command string) []wordSpan {
	words, ok := commandTokens(command)
	if !ok {
		if command != "" {
			return []wordSpan{{start: 0, end: len([]rune(command)), kind: "plain"}}
		}
		return nil
	}
	var out []wordSpan
	for i, w := range words {
		program := i == 0 || (i == 1 && plainWord(w.value))
		if i == 1 && program {
			out[len(out)-1] = wordSpan{start: out[len(out)-1].start, end: w.end, kind: "program"}
		} else {
			kind := "plain"
			switch {
			case program:
				kind = "program"
			case pathWord(w.value):
				kind = "path"
			}
			out = append(out, wordSpan{start: w.start, end: w.end, kind: kind})
		}
	}
	return out
}

func svgText(x, y float64, s string, size float64, fill string, bold bool, anchor string) string {
	a := ""
	if anchor != "" {
		a = fmt.Sprintf(` text-anchor="%s"`, anchor)
	}
	c := ""
	if bold {
		c = ` class="b"`
	}
	return fmt.Sprintf(`<text x="%s" y="%s" font-size="%s" fill="%s"%s%s>%s</text>`,
		num(x), num(y), num(size), fill, c, a, esc(s))
}

func mono(x, y float64, s string, size float64, fill string, bold bool) string {
	body := strings.TrimLeft(s, " ")
	// Leading spaces are ASCII bytes so byte diff == rune diff.
	x += float64(len(s)-len(body)) * size * advance
	body = strings.TrimRight(body, " ")
	if body == "" {
		return ""
	}
	cls := "m"
	if bold {
		cls = "m b"
	}
	return fmt.Sprintf(
		`<text x="%s" y="%s" font-size="%s" fill="%s" class="%s" textLength="%s" lengthAdjust="spacing" xml:space="preserve">%s</text>`,
		num(x), num(y), num(size), fill, cls, num(float64(cols(body))*size*advance), esc(body),
	)
}

type textRun struct {
	s    string
	fill string
	bold bool
}

func runs(x, y float64, parts []textRun, size float64) string {
	var b strings.Builder
	col := 0
	for _, part := range parts {
		b.WriteString(mono(x+float64(col)*size*advance, y, part.s, size, part.fill, part.bold))
		col += cols(part.s)
	}
	return b.String()
}

func gTag(attr string, parts ...string) string {
	var b strings.Builder
	b.WriteString("<g")
	b.WriteString(attr)
	b.WriteString(">")
	for _, p := range parts {
		b.WriteString(p)
	}
	b.WriteString("</g>")
	return b.String()
}

func splitTime(timeStr string) (string, string) {
	day, clock, ok := strings.Cut(timeStr, " ")
	if !ok {
		return "", day
	}
	return clock, day
}

func wrapWords(words string, widths []int) []string {
	var lines []string
	line := ""
	for _, word := range strings.Split(words, " ") {
		idx := len(lines)
		if idx >= len(widths) {
			idx = len(widths) - 1
		}
		if line != "" && cols(line+" "+word) > widths[idx] {
			lines = append(lines, line)
			line = word
		} else if line != "" {
			line = line + " " + word
		} else {
			line = word
		}
	}
	return append(lines, line)
}

type tableCell struct {
	at   int
	cell string
}

func logTable(lang string, calls []logCallEntry) [][]tableCell {
	t := logTexts[lang]
	rows := [][]string{append([]string(nil), t.header...)}
	for _, c := range calls {
		var label string
		switch c.result {
		case "refused":
			label = fmt.Sprintf("%s (%s)", t.refused, t.noReason)
		case "approved":
			label = t.approved
		case "denied":
			label = t.denied
		default:
			panic("unknown log result: " + c.result)
		}
		who := t.human
		if c.caller == "claude" {
			who = claudeCallerName
		}
		why := "-"
		if c.reason != "" {
			why = clip(exampleReasons[lang][c.reason], reasonClip)
		}
		rows = append(rows, []string{c.time, label, c.secs, who, why, clip("op "+c.args, commandClip)})
	}
	ncols := len(rows[0])
	widths := make([]int, ncols)
	for k := range ncols {
		for _, r := range rows {
			if w := cols(r[k]); w > widths[k] {
				widths[k] = w
			}
		}
	}
	starts := make([]int, ncols)
	acc := 0
	for k := range ncols {
		starts[k] = acc + 2*k
		acc += widths[k]
	}
	out := make([][]tableCell, len(rows))
	for i, r := range rows {
		row := make([]tableCell, ncols)
		for k, cell := range r {
			row[k] = tableCell{at: starts[k], cell: cell}
		}
		out[i] = row
	}
	return out
}
