package readmesvg

import (
	"fmt"
	"math"
	"strings"
)

func tile(iconName string, x, y float64) string {
	if iconName == "lock" {
		ink := darkColors["on_accent"]
		return box(x, y, tileSize, tileSize, tileRadius, darkColors["accent"], "", 1, "") +
			box(x+9.5, y+7, 9, 10, 4.5, "none", ink, 2, "") +
			box(x+8, y+13, 12, 9, 2, ink, "", 1, "")
	}
	ink := darkColors["on_caution"]
	return box(x, y, tileSize, tileSize, tileRadius, darkColors["caution"], "", 1, "") +
		fmt.Sprintf(`<circle cx="%s" cy="%s" r="4" fill="none" stroke="%s" stroke-width="2"/>`, num(x+10), num(y+14), ink) +
		fmt.Sprintf(`<path d="M%s,%sH%sM%s,%sV%sM%s,%sV%s" fill="none" stroke="%s" stroke-width="2"/>`,
			num(x+14), num(y+14), num(x+22), num(x+19), num(y+14), num(y+18), num(x+22), num(y+14), num(y+17), ink)
}

func shield(x, y float64) string {
	return fmt.Sprintf(
		`<path d="M%s,%sL%s,%sV%sL%s,%sL%s,%sV%sZ" fill="none" stroke="%s" stroke-width="1.5"/>`,
		num(x+6), num(y), num(x+12), num(y+2.5), num(y+7), num(x+6), num(y+14),
		num(x), num(y+7), num(y+2.5), darkColors["critical"],
	)
}

func purposeMark(x, y float64) string {
	cx, cy, ink := x+7, y+8, darkColors["secondary"]
	return fmt.Sprintf(`<circle cx="%s" cy="%s" r="6" fill="none" stroke="%s" stroke-width="1.5"/>`, num(cx), num(cy), ink) +
		fmt.Sprintf(`<path d="M%s,%sH%sM%s,%sL%s,%sL%s,%s" fill="none" stroke="%s" stroke-width="1.2"/>`,
			num(cx-3), num(cy), num(cx+3), num(cx+1), num(cy-2), num(cx+3), num(cy), num(cx+1), num(cy+2), ink)
}

func sketch(kind string, x, y float64) string {
	var prompt string
	if kind == "op" {
		prompt = box(x+22, y+12, 20, 13, 2, darkColors["accent"], "", 1, "")
	} else {
		prompt = box(x+22, y+12, 20, 13, 2, darkColors["accent"], "", 1, ` fill-opacity=".35"`) +
			box(x+22, y+12, 20, 13, 2, "none", darkColors["accent"], 1, ` stroke-dasharray="2 2"`)
	}
	winFill := darkColors["pic_window"]
	if kind == "ask" {
		winFill = darkColors["caution"]
	}
	return box(x, y, sketchW, 40, 3, darkColors["pic_screen"], darkColors["pic_frame"], 1.2, "") +
		box(x+44, y+4, 16, 9, 1.5, winFill, darkColors["secondary"], 0.8, "") +
		prompt +
		box(x+1, y+34, 62, 5, 0, darkColors["pic_taskbar"], "", 1, "") +
		dot(x+57, y+36.5, 2, darkColors["caution"]) +
		box(x+28, y+40, 8, 4, 0, darkColors["pic_stand"], "", 1, "") +
		box(x+22, y+44, 20, 2, 0, darkColors["pic_stand"], "", 1, "")
}

type pillHalves [2][2]float64

func pill(lang string, right, top float64) (string, pillHalves) {
	w0 := estWidth(switchItems[0].label, 11, switchItems[0].code == lang)
	w1 := estWidth(switchItems[1].label, 11, switchItems[1].code == lang)
	ja := w1 + 2*pillPad
	en := w0 + 2*pillPad
	halves := pillHalves{
		{right - ja - en, right - ja},
		{right - ja, right},
	}
	left := halves[0][0]
	shownIdx := 0
	for i, it := range switchItems {
		if it.code == lang {
			shownIdx = i
			break
		}
	}
	sl, sr := halves[shownIdx][0], halves[shownIdx][1]
	var out strings.Builder
	out.WriteString(box(left, top, right-left, pillH, pillH/2, darkColors["surface"], "", 1, ""))
	out.WriteString(box(left+0.5, top+0.5, right-left-1, pillH-1, pillH/2, "none", darkColors["line"], 1, ""))
	out.WriteString(box(sl+2, top+2, sr-sl-4, pillH-4, pillH/2-2, darkColors["switch_shown"], "", 1, ""))
	for i, it := range switchItems {
		shown := it.code == lang
		ink := darkColors["secondary"]
		if shown {
			ink = darkColors["text"]
		}
		out.WriteString(wline(halves[i][0]+pillPad, top+(pillH-lh(11))/2, it.label, 11, ink, shown, "", nil))
	}
	return out.String(), halves
}

type flowPos struct {
	row int
	x   float64
}

func flow(widths []float64, rowW, gap float64) []flowPos {
	out := make([]flowPos, 0, len(widths))
	r := 0
	x := 0.0
	for _, w := range widths {
		if x > 0 && x+w > rowW {
			r++
			x = 0.0
		}
		out = append(out, flowPos{row: r, x: x})
		x += w + gap
	}
	return out
}

func codeText(x, top float64, command string, width float64) (string, float64) {
	rs := []rune(command)
	kinds := make([]string, len(rs))
	for i := range kinds {
		kinds[i] = "plain"
	}
	for _, ws := range colorWords(command) {
		for k := ws.start; k < ws.end; k++ {
			kinds[k] = ws.kind
		}
	}
	type style struct {
		color string
		bold  bool
	}
	look := map[string]style{
		"program": {color: darkColors["accent"], bold: true},
		"path":    {color: darkColors["code_path"], bold: false},
		"plain":   {color: darkColors["code_text"], bold: false},
	}
	n := int(math.Floor(width / (codeSize * advance)))
	spans := wrapAt(command, func(t string) bool {
		return cols(t) <= n
	})
	var b strings.Builder
	for i, sp := range spans {
		var parts []textRun
		for j := sp.a; j < sp.b; {
			k := kinds[j]
			m := j + 1
			for m < sp.b && kinds[m] == k {
				m++
			}
			st := look[k]
			parts = append(parts, textRun{s: string(rs[j:m]), fill: st.color, bold: st.bold})
			j = m
		}
		b.WriteString(runs(x, top+float64(i)*codeSize*monoLine+codeSize*monoAscent, parts, codeSize))
	}
	return b.String(), float64(len(spans)) * codeSize * monoLine
}

type rectBox struct {
	x float64
	y float64
	w float64
	h float64
}

type buttonBox struct {
	x   float64
	y   float64
	w   float64
	h   float64
	ink string
}

type countdownAt struct {
	x        float64
	y        float64
	w        float64
	template string
	rest     string
}

type laid struct {
	shapes    []string
	texts     []string
	top       []string
	h         float64
	rects     map[string]rectBox
	buttons   map[string]buttonBox
	ja        point
	countdown *countdownAt
}

func newLaid() *laid {
	return &laid{
		rects:   make(map[string]rectBox),
		buttons: make(map[string]buttonBox),
	}
}

func (l *laid) svg(countdown string) string {
	return strings.Join(l.shapes, "") + strings.Join(l.texts, "") + countdown + strings.Join(l.top, "")
}

type treeRow struct {
	depth  int
	dot    string
	name   string
	detail string
	mark   string
	tone   string
}

type treeFrame struct {
	first int
	last  int
	label string
	solid bool
}

type treeSmall struct {
	row  int
	line string
}

type treeSpec struct {
	rows   []treeRow
	boxed  int
	small  *treeSmall
	frames []treeFrame
}

type chipSpec struct {
	kind string
	text string
}

type factSpec struct {
	kind string
	text string
}

type countdownSpec struct {
	template string
	status   string
}

type bandSpec struct {
	title   string
	line    string
	picture string
}

type buttonSpec struct {
	kind  string
	label string
}

type windowView struct {
	icon        string
	title       string
	subtitle    string
	time        string
	date        string
	reasonLabel string
	reason      string
	chips       []chipSpec
	codeLabel   string
	code        string
	codeNote    string
	tree        *treeSpec
	facts       []factSpec
	countdown   *countdownSpec
	band        bandSpec
	footer      string
	buttons     []buttonSpec
}

func layOutTree(w *laid, v windowView, y float64) float64 {
	tree := v.tree
	rows, frames := tree.rows, tree.frames
	x0, right := padLeft, padLeft+textW
	type rowTone struct {
		bold bool
		ink  string
	}
	tones := map[string]rowTone{
		"strong": {bold: true, ink: darkColors["text"]},
		"plain":  {bold: false, ink: darkColors["secondary"]},
		"faint":  {bold: false, ink: darkColors["tertiary"]},
	}
	nameW := make([]float64, len(frames))
	for i, f := range frames {
		nameW[i] = estWidth(f.label, 10, f.solid)
	}
	tops := make([]float64, 0, len(rows))
	mids := make([]float64, 0, len(rows))
	ends := make([]float64, 0, len(rows))
	for i, row := range rows {
		rx := x0 + treeIndent*float64(row.depth)
		tx := rx + treeText
		room := 0.0
		for fi, f := range frames {
			if f.first == i {
				if cand := nameW[fi] + 12; cand > room {
					room = cand
				}
			}
		}
		avail := math.Max(right-treeInset-room-tx, 60.0)
		rt := tones[row.tone]
		type rowPart struct {
			s    string
			size float64
			bold bool
			ink  string
			pill bool
		}
		parts := []rowPart{{s: row.name, size: 12, bold: rt.bold, ink: rt.ink, pill: false}}
		if row.detail != "" {
			parts = append(parts, rowPart{s: row.detail, size: 11, bold: false, ink: darkColors["tertiary"], pill: false})
		}
		if row.mark != "" {
			parts = append(parts, rowPart{s: row.mark, size: 11, bold: true, ink: darkColors["caution"], pill: true})
		}
		type partSize struct {
			pw float64
			ph float64
			h  float64
		}
		sized := make([]partSize, len(parts))
		widths := make([]float64, len(parts))
		for pi, p := range parts {
			wLimit := avail
			if p.pill {
				wLimit = avail - 12
			}
			_, h, tw := para(0, 0, p.s, p.size, "", wLimit, p.bold)
			if p.pill {
				sized[pi] = partSize{pw: tw + 12, ph: math.Max(h, treePillH), h: h}
			} else {
				sized[pi] = partSize{pw: tw, ph: h, h: h}
			}
			widths[pi] = sized[pi].pw
		}
		at := flow(widths, avail, treeGap)
		numLines := at[len(at)-1].row + 1
		lineH := make([]float64, numLines)
		for li := range lineH {
			lineH[li] = treeLine
		}
		for pi, pos := range at {
			if sized[pi].ph > lineH[pos.row] {
				lineH[pos.row] = sized[pi].ph
			}
		}
		top := y
		lineY := make([]float64, numLines)
		yy := top + 2
		for li, h := range lineH {
			lineY[li] = yy
			yy += h
		}
		mid := top + 2 + lineH[0]/2
		parent := -1
		for k := i - 1; k >= 0; k-- {
			if rows[k].depth+1 == row.depth {
				parent = k
				break
			}
		}
		if row.depth > 0 && parent >= 0 {
			px := x0 + treeIndent*float64(rows[parent].depth) + 5
			w.shapes = append(w.shapes, fmt.Sprintf(
				`<path d="M%s,%sV%sM%s,%sH%s" fill="none" stroke="%s" stroke-width="1.5"/>`,
				num(px), num(mids[parent]+6), num(mid), num(px), num(mid), num(tx-4), darkColors["tree"],
			))
		}
		if row.dot != "" {
			dotInk := darkColors["secondary"]
			switch row.dot {
			case "claude":
				dotInk = darkColors["claude"]
			case "person":
				dotInk = darkColors["success"]
			}
			w.shapes = append(w.shapes, dot(rx+5, mid, 5, dotInk))
		}
		for pi, p := range parts {
			ps := sized[pi]
			pos := at[pi]
			x, ly, line := tx+pos.x, lineY[pos.row], lineH[pos.row]
			if p.pill {
				py := ly + (line-ps.ph)/2
				w.shapes = append(w.shapes, box(x, py, ps.pw, ps.ph, ps.ph/2, "none", darkColors["caution"], 1, ""))
				rendered, _, _ := para(x+6, py+(ps.ph-ps.h)/2, p.s, p.size, p.ink, avail-12, p.bold)
				w.texts = append(w.texts, rendered)
			} else {
				rendered, _, _ := para(x, ly+(line-ps.h)/2, p.s, p.size, p.ink, avail, p.bold)
				w.texts = append(w.texts, rendered)
			}
		}
		y = yy + 2
		inner := right - treeInset - tx
		if i == tree.boxed {
			y += 2
			code, codeH := codeText(tx+codePadX, y+codePadY, v.code, inner-2*codePadX)
			boxH := codeH + 2*codePadY
			w.shapes = append(w.shapes, box(tx, y, inner, boxH, codeRadius, darkColors["code_bg"], darkColors["code_border"], 1, ""))
			w.texts = append(w.texts, code)
			y += boxH
			if v.codeNote != "" {
				y += 3
				note, h := monoPara(tx, y, v.codeNote, 10, darkColors["tertiary"], inner)
				w.texts = append(w.texts, note)
				y += h
			}
			y += 4
		}
		if tree.small != nil && tree.small.row == i {
			small, h := monoPara(tx, y, tree.small.line, 10, darkColors["tertiary"], inner)
			w.texts = append(w.texts, small)
			y += h + 4
		}
		tops = append(tops, top)
		mids = append(mids, mid)
		ends = append(ends, y)
	}
	for k, f := range frames {
		nw := nameW[k]
		top := tops[f.first]
		fr := right - 8*float64(k)
		left := x0 + treeIndent*float64(rows[f.first].depth) - 5
		bottom := ends[f.last] + 1 + 3*float64(len(frames)-1-k)
		sw := 1.0
		dashed := ` stroke-dasharray="2 2"`
		if f.solid {
			sw = 1.5
			dashed = ""
		}
		w.shapes = append(w.shapes, box(left, top-1, fr-left, bottom-top+1, 6, "none", darkColors["accent"], sw, dashed))
		w.texts = append(w.texts, wline(fr-6-nw, top+3, f.label, 10, darkColors["accent"], f.solid, "", nil))
	}
	return y
}

func layOut(v windowView, lang string) *laid {
	w := newLaid()
	x0, width := padLeft, textW
	clientW := padLeft + width + padRight
	right := x0 + width

	padY := hdrPadY
	chevronX := right - chevronW
	rightEdge := chevronX - chevronGap
	w.texts = append(w.texts, wline(rightEdge, padY, v.time, 11, darkColors["secondary"], false, "end", nil))
	rightW := estWidth(v.time, 11, false)
	dateH := 0.0
	if v.date != "" {
		w.texts = append(w.texts, wline(rightEdge, padY+lh(11), v.date, 10, darkColors["tertiary"], false, "end", nil))
		rightW = math.Max(rightW, estWidth(v.date, 10, false))
		dateH = lh(10)
	}
	timeBlockH := lh(11) + dateH
	rightEdge -= rightW + 10.0

	tx := x0 + tileSize + tileGap
	tw := math.Max(rightEdge-tx, 120.0)
	badgeW := estWidth(appBadge, 10, true) + 2*badgePadX
	bx := tx + badgeW + badgeGap
	remW := (tx + tw) - bx
	midY := padY
	if remW >= 120.0 && estWidth(v.title, 12, true) <= remW {
		title, titleH, _ := para(bx, padY+(badgeH-lh(12))/2, v.title, 12, darkColors["text"], remW, true)
		w.texts = append(w.texts, title)
		midY += math.Max(badgeH, titleH) + 2.0
	} else {
		midY += badgeH + 3.0
		title, titleH, _ := para(tx, midY, v.title, titleSize, darkColors["text"], tw, true)
		w.texts = append(w.texts, title)
		midY += titleH + 1.0
	}
	sub, subH, _ := para(tx, midY, v.subtitle, 11, darkColors["secondary"], tw, false)
	w.texts = append(w.texts, sub)
	midY += subH

	contentH := math.Max(math.Max(midY-padY, tileSize), math.Max(timeBlockH, chevronH))
	headerH := padY + contentH + padY
	w.shapes = append(w.shapes, box(0, 0, clientW, headerH, 0, darkColors["header_bg"], "", 1, ""))
	w.shapes = append(w.shapes, fmt.Sprintf(`<line x1="0" y1="%s" x2="%s" y2="%s" stroke="%s"/>`,
		num(headerH), num(clientW), num(headerH), darkColors["line"]))
	w.shapes = append(w.shapes, tile(v.icon, x0, (headerH-tileSize)/2))
	w.shapes = append(w.shapes, box(tx, padY, badgeW, badgeH, badgeRadius, darkColors["accent"], "", 1, ""))
	w.texts = append(w.texts, wline(tx+badgePadX, padY+(badgeH-lh(10))/2, appBadge, 10, darkColors["on_accent"], true, "", nil))
	cy := (headerH - chevronH) / 2
	w.shapes = append(w.shapes, box(chevronX, cy, chevronW, chevronH, chevronRadius, darkColors["surface"], darkColors["line"], 1, ""))
	cx, cm := chevronX+chevronW/2, cy+chevronH/2
	w.shapes = append(w.shapes, fmt.Sprintf(
		`<path d="M%s,%sL%s,%sL%s,%s" fill="none" stroke="%s" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>`,
		num(cx-4), num(cm-2), num(cx), num(cm+2.5), num(cx+4), num(cm-2), darkColors["secondary"],
	))
	y := headerH + sectionGap

	label, h, _ := para(x0, y, v.reasonLabel, 10, darkColors["secondary"], width, false)
	w.texts = append(w.texts, label)
	y += h + 2
	reason, h, rw := para(x0, y, v.reason, reasonSize, darkColors["text"], width, true)
	w.texts = append(w.texts, reason)
	w.rects["reason"] = rectBox{x: x0, y: y, w: rw, h: h}
	y += h + 10

	type chipLaid struct {
		kind  string
		s     string
		cw    float64
		ch    float64
		textH float64
		mark  float64
	}
	chips := make([]chipLaid, 0, len(v.chips))
	for _, ch := range v.chips {
		mark := 0.0
		if ch.kind == "claude" || ch.kind == "person" || ch.kind == "other" || ch.kind == "repo" {
			mark = chipMark
		}
		_, textH, textWVal := para(0, 0, ch.text, 11, darkColors["text"], width-2*chipPad-mark, false)
		chips = append(chips, chipLaid{
			kind:  ch.kind,
			s:     ch.text,
			cw:    math.Min(2*chipPad+mark+textWVal, width),
			ch:    math.Max(textH+8, chipH),
			textH: textH,
			mark:  mark,
		})
	}
	if len(chips) > 0 {
		chipWs := make([]float64, len(chips))
		for i, c := range chips {
			chipWs[i] = c.cw
		}
		at := flow(chipWs, width, chipGap)
		rowH := make([]float64, at[len(at)-1].row+1)
		for i, pos := range at {
			if chips[i].ch > rowH[pos.row] {
				rowH[pos.row] = chips[i].ch
			}
		}
		rowY := make([]float64, len(rowH))
		yy := y
		for i, rh := range rowH {
			rowY[i] = yy
			yy += rh + chipGap
		}
		for i, c := range chips {
			pos := at[i]
			ccx, ccy := x0+pos.x, rowY[pos.row]
			w.shapes = append(w.shapes, box(ccx, ccy, c.cw, c.ch, chipH/2, darkColors["surface"], darkColors["line"], 1, ""))
			mid := ccy + chipH/2
			switch c.kind {
			case "claude":
				w.shapes = append(w.shapes, dot(ccx+chipPad+5, mid, 5, darkColors["claude"]))
			case "person":
				w.shapes = append(w.shapes, dot(ccx+chipPad+5, mid, 5, darkColors["success"]))
			case "other":
				w.shapes = append(w.shapes, dot(ccx+chipPad+5, mid, 5, darkColors["secondary"]))
			case "repo":
				w.shapes = append(w.shapes, box(ccx+chipPad, mid-5, 10, 10, 2, "none", darkColors["secondary"], 1.5, ""))
			}
			ty := ccy + 4
			if c.textH+8 <= chipH {
				ty = ccy + (chipH-c.textH)/2
			}
			rendered, _, _ := para(ccx+chipPad+c.mark, ty, c.s, 11, darkColors["text"], width-2*chipPad-c.mark, false)
			w.texts = append(w.texts, rendered)
			if i == 0 {
				w.rects["caller"] = rectBox{x: ccx, y: ccy, w: c.cw, h: c.ch}
			}
		}
		y = yy - chipGap + sectionGap
	}

	label, h, _ = para(x0, y, v.codeLabel, 10, darkColors["secondary"], width, false)
	w.texts = append(w.texts, label)
	if v.tree != nil {
		y = layOutTree(w, v, y+h+6)
	} else {
		y += h + 4
		code, codeH := codeText(x0+codePadX, y+codePadY, v.code, width-2*codePadX)
		boxH := codeH + 2*codePadY
		w.shapes = append(w.shapes, box(x0, y, width, boxH, codeRadius, darkColors["code_bg"], darkColors["code_border"], 1, ""))
		w.texts = append(w.texts, code)
		y += boxH
		if v.codeNote != "" {
			y += 4
			note, nh := monoPara(x0, y, v.codeNote, 10, darkColors["tertiary"], width)
			w.texts = append(w.texts, note)
			y += nh
		}
	}

	if len(v.facts) > 0 {
		y += 12
		for _, fact := range v.facts {
			var line string
			var fh float64
			switch fact.kind {
			case "purpose":
				w.shapes = append(w.shapes, purposeMark(x0, y))
				line, fh, _ = para(x0+markW, y, fact.text, 12, darkColors["text"], width-markW, false)
				y += fh + 3
			case "mono":
				line, fh = monoPara(x0+markW, y, fact.text, 10, darkColors["tertiary"], width-markW)
				y += fh + 2
			default:
				line, fh, _ = para(x0+markW, y, fact.text, 10, darkColors["tertiary"], width-markW, false)
				y += fh + 2
			}
			w.texts = append(w.texts, line)
		}
	}

	placed := false
	if v.countdown != nil {
		y += sectionGap
		w.rects["bar"] = rectBox{x: x0, y: y, w: width, h: barH}
		y += barH + 7
		parts, halves := pill(lang, right, y)
		w.top = append(w.top, parts)
		w.rects["pill"] = rectBox{x: halves[0][0], y: y, w: right - halves[0][0], h: pillH}
		w.ja = point{x: (halves[1][0] + right) / 2, y: y + pillH/2}
		placed = true
		restStr := ""
		if v.countdown.status != "" {
			restStr = " · " + v.countdown.status
		}
		cw := width - (right - halves[0][0]) - pillGap
		_, ch, _ := para(0, 0, strings.ReplaceAll(v.countdown.template, "{0}", "0000")+restStr, 10, "", cw, false)
		w.countdown = &countdownAt{x: x0, y: y + 5, w: cw, template: v.countdown.template, rest: restStr}
		y += math.Max(ch+5, pillH)
	}

	y += sectionGap
	bandX := x0 + bandPadX + sketchW + 12
	bandW := right - bandPadX - bandX
	_, th, _ := para(0, 0, v.band.title, 12, "", bandW, true)
	_, bl, _ := para(0, 0, v.band.line, 11, "", bandW, false)
	inner := th + 3 + bl
	bh := math.Max(inner, sketchH) + 2*bandPadY
	ty := y + (bh-inner)/2
	w.shapes = append(w.shapes, box(x0, y, width, bh, bandRadius, darkColors["band_bg"], darkColors["band_border"], 1, ""))
	w.shapes = append(w.shapes, sketch(v.band.picture, x0+bandPadX, y+(bh-sketchH)/2))
	bt, _, _ := para(bandX, ty, v.band.title, 12, darkColors["band_title"], bandW, true)
	blLine, _, _ := para(bandX, ty+th+3, v.band.line, 11, darkColors["band_text"], bandW, false)
	w.texts = append(w.texts, bt, blLine)
	y += bh

	if v.footer != "" || !placed {
		y += 12
		pillW := 0.0
		if !placed {
			_, halves := pill(lang, 0, 0)
			pillW = halves[1][1] - halves[0][0] + pillGap
		}
		fh := 0.0
		if v.footer != "" {
			_, fh, _ = para(0, 0, v.footer, 11, "", width-markW-pillW, false)
		}
		row := fh
		if !placed {
			row = math.Max(fh, pillH)
		}
		fty := y
		if !placed && fh < pillH {
			fty = y + (pillH-fh)/2
		}
		if v.footer != "" {
			w.shapes = append(w.shapes, shield(x0, fty+1))
			fl, _, _ := para(x0+markW, fty, v.footer, 11, darkColors["critical"], width-markW-pillW, false)
			w.texts = append(w.texts, fl)
		}
		if !placed {
			top := y + row - pillH
			parts, halves := pill(lang, right, top)
			w.top = append(w.top, parts)
			w.rects["pill"] = rectBox{x: halves[0][0], y: top, w: right - halves[0][0], h: pillH}
			w.ja = point{x: (halves[1][0] + right) / 2, y: top + pillH/2}
		}
		y += row
	}

	if len(v.buttons) > 0 {
		y += buttonTopGap
		x := x0
		for n, btn := range v.buttons {
			filled := n == 0 && btn.kind != "deny"
			btnTW := estWidth(btn.label, 12, filled)
			bw := math.Max(btnTW+2*buttonPadX, buttonMinW)
			left := x
			if btn.kind == "deny" {
				left = math.Max(right-bw, x)
			}
			var ink string
			if filled {
				w.top = append(w.top, box(left, y, bw, buttonH, buttonRadius, darkColors["accent"], "", 1, ""))
				ink = darkColors["on_accent"]
			} else {
				ink = darkColors["accent"]
				if btn.kind == "deny" {
					ink = darkColors["critical"]
				}
				w.top = append(w.top, box(left, y, bw, buttonH, buttonRadius, darkColors["surface"], "", 1, ""))
				w.top = append(w.top, box(left+0.5, y+0.5, bw-1, buttonH-1, buttonRadius, "none", ink, 1, ""))
			}
			w.top = append(w.top, wline(left+(bw-btnTW)/2, y+(buttonH-lh(12))/2, btn.label, 12, ink, filled, "", nil))
			w.buttons[btn.kind] = buttonBox{x: left, y: y, w: bw, h: buttonH, ink: ink}
			x = left + bw + buttonGap
		}
		y += buttonH
	}
	w.h = y + padBottom
	return w
}

func frameH(w *laid) float64 {
	return 1 + winCaption + w.h + 1
}

func windowSVG(x, y float64, w *laid, inner string) string {
	h := frameH(w)
	gx, gy := x+winW-18, y+1+winCaption/2
	return box(x, y, winW, h, winRadius, darkColors["background"], "", 1, ` filter="url(#shadow)"`) +
		fmt.Sprintf(`<path d="M%s,%sl9,9M%s,%sl-9,9" fill="none" stroke="%s" stroke-width="1.1"/>`,
			num(gx-4.5), num(gy-4.5), num(gx+4.5), num(gy-4.5), winClose) +
		fmt.Sprintf(`<g transform="translate(%s,%s)">%s</g>`, num(x+1), num(y+1+winCaption), inner) +
		box(x+0.5, y+0.5, winW-1, h-1, winRadius-0.5, "none", winBorder, 1, "")
}

func lightRect(r rectBox, attr string, pad float64) string {
	return fmt.Sprintf(
		`<rect x="%s" y="%s" width="%s" height="%s" rx="7" fill="%s" fill-opacity=".18" stroke="%s" stroke-width="1.5"%s/>`,
		num(r.x-4), num(r.y-pad), num(r.w+8), num(r.h+2*pad), bandColor, bandColor, attr,
	)
}

type opCallInfo struct {
	time    string
	caller  string
	reason  string
	command string
}

func opView(lang string, call opCallInfo) windowView {
	t := windowTexts[lang]
	tm, dt := splitTime(call.time)
	return windowView{
		icon:        "lock",
		title:       t.title,
		subtitle:    t.subtitle,
		time:        tm,
		date:        dt,
		reasonLabel: t.reason,
		reason:      call.reason,
		chips: []chipSpec{
			{kind: "claude", text: call.caller},
			{kind: "repo", text: fmt.Sprintf("%s · %s", repoName, branchName)},
			{kind: "folder", text: promptPath},
		},
		codeLabel: t.command,
		code:      call.command,
		band:      bandSpec{title: t.bandTitle, line: t.bandLine, picture: "op"},
		footer:    t.footer,
	}
}

type lightSpec struct {
	part  string
	start float64
	end   float64
}

func opWindow(c *canvas, x, y float64, lang string, call opCallInfo, lights []lightSpec) (string, float64, point) {
	w := layOut(opView(lang, call), lang)
	var over strings.Builder
	for _, lg := range lights {
		pad := 3.0
		if lg.part == "reason" {
			pad = 1.0
		}
		over.WriteString(lightRect(w.rects[lg.part], c.m.band(lg.start, fptr(lg.end), "opacity:1"), pad))
	}
	ja := w.ja
	return windowSVG(x, y, w, w.svg("")+over.String()), frameH(w), point{x: x + 1 + ja.x, y: y + 1 + winCaption + ja.y}
}

func miniWindow(x, y, w float64, lang, caller, reason string) string {
	t := windowTexts[lang]
	h, capH, k := 86.0, 17.0, 18.0/tileSize
	gx, gy := x+w-11, y+capH/2+0.5
	tx, ty := x+9, y+capH+4
	chipW, cy := 2*7+11+estWidth(caller, 9, false), y+63
	return box(x, y, w, h, 6, darkColors["background"], "", 1, ` filter="url(#shadow)"`) +
		fmt.Sprintf(`<path d="M%s,%sl7,7M%s,%sl-7,7" fill="none" stroke="%s"/>`,
			num(gx-3.5), num(gy-3.5), num(gx+3.5), num(gy-3.5), winClose) +
		box(tx, ty, 18, 18, tileRadius*k, darkColors["accent"], "", 1, "") +
		box(tx+9.5*k, ty+7*k, 9*k, 10*k, 4.5*k, "none", darkColors["on_accent"], 2*k, "") +
		box(tx+8*k, ty+13*k, 12*k, 9*k, 2*k, darkColors["on_accent"], "", 1, "") +
		wline(tx+25, ty+(18-lh(10.5))/2, t.title, 10.5, darkColors["text"], true, "", nil) +
		wline(x+9, y+41, reason, 12.5, darkColors["text"], true, "", nil) +
		box(x+9, cy, chipW, 17, 8.5, darkColors["surface"], darkColors["line"], 1, "") +
		dot(x+9+7+3.5, cy+8.5, 3.5, darkColors["claude"]) +
		wline(x+9+7+11, cy+(17-lh(9))/2, caller, 9, darkColors["text"], false, "", nil) +
		box(x+0.5, y+0.5, w-1, h-1, 5.5, "none", winBorder, 1, "")
}

var promptIcons = map[string]string{
	"app": `<rect x="2" y="2" width="52" height="52" rx="12" fill="#1f1f1f"/>` +
		`<path d="M14,20L24,28L14,36" fill="none" stroke="#fff" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>` +
		`<path d="M28,38H42" stroke="#fff" stroke-width="4" stroke-linecap="round"/>`,
	"1p": fmt.Sprintf(`<circle cx="28" cy="28" r="27" fill="%s"/><circle cx="28" cy="28" r="20.5" fill="#fff"/>`, promptBlue) +
		`<circle cx="28" cy="24" r="5.6" fill="#1f2a44"/><path d="M25,27.5L23.4,37.5H32.6L31,27.5Z" fill="#1f2a44"/>`,
	"cli": `<rect x="1.4" y="1.4" width="53.2" height="53.2" rx="11" fill="#5b6b7f"/><circle cx="28" cy="21" r="9.8" fill="#fff"/>` +
		`<path d="M11.2,49Q28,29.4 44.8,49Z" fill="#fff"/>`,
	"ssh": `<rect x="1.4" y="1.4" width="53.2" height="53.2" rx="11" fill="#4a5563"/>` +
		`<path d="M11.2,15.4L19.6,21L11.2,26.6" fill="none" stroke="#fff" stroke-width="3.6" stroke-linecap="round" stroke-linejoin="round"/>` +
		`<circle cx="37.8" cy="36.4" r="7.3" fill="none" stroke="#f6c26b" stroke-width="4.2"/>` +
		`<path d="M32.2,41.3L19.6,49M23.8,46.2L21.3,42.3" stroke="#f6c26b" stroke-width="4.2" stroke-linecap="round"/>`,
	"hello": `<circle cx="6.5" cy="7.6" r="1.4" fill="#fff"/><circle cx="13.5" cy="7.6" r="1.4" fill="#fff"/>` +
		`<path d="M5.4,11.6Q10,16.4 14.6,11.6" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/>`,
}

func promptIcon(name string, x, y, size float64) string {
	unit := 56.0
	if name == "hello" {
		unit = 20.0
	}
	return fmt.Sprintf(`<g transform="translate(%s,%s) scale(%.5f)">%s</g>`, num(x), num(y), size/unit, promptIcons[name])
}

func rich(cx, y float64, parts []richRun, size float64, fill string) string {
	room := 0.0
	var spans strings.Builder
	for _, p := range parts {
		room += estWidth(p.text, size, p.bold)
		if p.bold {
			fmt.Fprintf(&spans, `<tspan class="b">%s</tspan>`, esc(p.text))
		} else {
			spans.WriteString(esc(p.text))
		}
	}
	return fmt.Sprintf(
		`<text x="%s" y="%s" font-size="%s" fill="%s" text-anchor="middle" textLength="%s" lengthAdjust="spacingAndGlyphs" xml:space="preserve">%s</text>`,
		num(cx), num(y), num(size), fill, num(room), spans.String(),
	)
}

type promptRow struct {
	name string
	h    float64
}

func promptKindOf(lang, kind string) promptKindText {
	p := promptTexts[lang]
	if kind == "ssh" {
		return p.ssh
	}
	return p.cli
}

func promptRows(lang, kind string) []promptRow {
	lines := promptKindOf(lang, kind).lines
	rows := []promptRow{
		{"pad", 1.05},
		{"title", 1.625},
		{"gap", 0.6},
		{"icons", 2.9},
		{"gap", 0.6},
	}
	for range lines {
		rows = append(rows, promptRow{"line", 1.3})
	}
	rows = append(rows, promptRow{"gap", 0.7}, promptRow{"card", 3.0})
	if kind == "ssh" {
		rows = append(rows, promptRow{"gap", 0.55}, promptRow{"all", 1.2})
	}
	rows = append(rows, promptRow{"gap", 0.7}, promptRow{"buttons", 1.75}, promptRow{"pad", 1.0})
	return rows
}

func promptH(w float64, lang, kind string) float64 {
	sum := 0.0
	for _, r := range promptRows(lang, kind) {
		sum += r.h
	}
	return sum * w * promptEm
}

func promptBox(m *motion, x, y, w float64, lang string, presses []float64, focus bool, kind string) (string, point, float64) {
	p := promptTexts[lang]
	kt := promptKindOf(lang, kind)
	lines, cancel := kt.lines, kt.cancel
	e := w * promptEm
	h := promptH(w, lang, kind)
	cx := x + w/2
	var out strings.Builder
	out.WriteString(box(x, y, w, h, 0.6*e, "#f7f7f7", "#c6c6c6", 1, ` filter="url(#shadow)"`))
	if focus {
		out.WriteString(box(x-2.5, y-2.5, w+5, h+5, 0.6*e+2.5, "none", approveCl, 2, ""))
	}
	top := y
	k := 0
	var okRect rectBox
	for _, row := range promptRows(lang, kind) {
		rh := row.h * e
		mid := top + rh/2
		switch row.name {
		case "title":
			out.WriteString(rich(cx, mid+0.45*1.25*e, []richRun{{text: p.title, bold: true}}, 1.25*e, promptInk))
		case "icons":
			s, ck, ln := rh, 1.0*e, 1.4*e
			left := cx - s - ln - ck/2
			out.WriteString(promptIcon("app", left, top, s))
			fmt.Fprintf(&out, `<line x1="%s" y1="%s" x2="%s" y2="%s" stroke="#c9c9c9" stroke-width="%s"/>`,
				num(left+s), num(mid), num(cx+ck/2+ln), num(mid), num(0.12*e))
			out.WriteString(dot(cx, mid, ck/2, "#53b53d"))
			fmt.Fprintf(&out, `<path d="M%s,%sl%s,%sl%s,%s" fill="none" stroke="#fff" stroke-width="%s" stroke-linecap="round" stroke-linejoin="round"/>`,
				num(cx-0.29*e), num(mid+0.03*e), num(0.2*e), num(0.19*e), num(0.38*e), num(-0.41*e), num(0.16*e))
			out.WriteString(promptIcon("1p", cx+ck/2+ln, top, s))
		case "line":
			out.WriteString(rich(cx, mid+0.36*e, lines[k], e, promptInk))
			k++
		case "card":
			cl, cw := x+e, w-2*e
			out.WriteString(box(cl, top, cw, rh, 0.5*e, "#ffffff", "#e1e1e1", 1, ""))
			out.WriteString(svgText(cl+0.9*e, mid+0.38*e, "›", 1.1*e, "#808080", false, ""))
			out.WriteString(promptIcon(kind, cl+1.7*e, mid-0.95*e, 1.9*e))
			out.WriteString(svgText(cl+4.0*e, mid+0.37*e, promptNames[kind], 1.05*e, promptInk, true, ""))
		case "all":
			bx := x + 1.9*e
			out.WriteString(box(bx, mid-0.5*e, e, e, 0.2*e, "#ffffff", "#b0b0b0", 1, ""))
			out.WriteString(svgText(bx+1.6*e, mid+0.33*e, p.all, 0.92*e, promptInk, false, ""))
		case "buttons":
			size := 0.95 * e
			aw := 1.1*e + 0.35*e + estWidth(p.authorize, size, false) + 1.6*e
			nw := estWidth(cancel, size, false) + 1.6*e
			ax := x + w - e - aw
			nx := ax - 0.5*e - nw
			okRect = rectBox{x: ax, y: top, w: aw, h: rh}
			out.WriteString(box(nx, top, nw, rh, 0.4*e, "#efefef", "#e1e1e1", 1, ""))
			out.WriteString(rich(nx+nw/2, mid+0.34*size, []richRun{{text: cancel, bold: false}}, size, promptInk))
			out.WriteString(box(ax, top, aw, rh, 0.4*e, promptBlue, "", 1, ""))
			out.WriteString(promptIcon("hello", ax+0.8*e, mid-0.55*e, 1.1*e))
			out.WriteString(rich(ax+aw-0.8*e-estWidth(p.authorize, size, false)/2, mid+0.34*size,
				[]richRun{{text: p.authorize, bold: false}}, size, "#ffffff"))
		}
		top += rh
	}
	for _, t := range presses {
		out.WriteString(box(okRect.x, okRect.y, okRect.w, okRect.h, 0.4*e, "#000", "", 1, m.pulse(t, 0.18, "opacity:.22", hiddenDecl)))
	}
	return out.String(), point{x: okRect.x + okRect.w/2, y: okRect.y + okRect.h/2}, h
}
