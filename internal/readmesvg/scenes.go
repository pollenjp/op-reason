package readmesvg

import (
	"fmt"
	"math"
)

func opCall(lang, key, clock string) opCallInfo {
	item := dbRef
	if key == "proxmox" {
		item = proxmoxRef
	}
	return opCallInfo{
		time:    exampleDay + " " + clock,
		caller:  "Claude Code (pid 4242)",
		reason:  exampleReasons[lang][key],
		command: "op read " + item,
	}
}

func sceneCall(lang string) string {
	tx := sceneTexts[lang]
	reason := exampleReasons[lang]["proxmox"]
	d := 13.5
	c := newCanvas(screenH+captionH, d, fptr(2.0))
	m := c.m
	parts := []string{
		desk(0, 0, callW, callH, 0),
		taskbar(callH-taskbarH, taskbarH, "10:42", callW),
	}
	tCall, tWindow, tPrompt := 0.8, 1.4, 1.55
	tClick, tValue, tClose, tLog, tTable := 5.7, 6.1, 7.5, 8.9, 9.4

	top := 16.0
	command := fmt.Sprintf(`op --reason "%s" read "%s")`, reason, proxmoxRef)
	toolLines := wrapWords(command, []int{48, 48})
	yTool := make([]float64, len(toolLines))
	for i := range toolLines {
		yTool[i] = 128 + 19*float64(i)
	}
	yResult := yTool[len(yTool)-1] + 28
	trm := newTerm(c, 16, top, 466, yResult+26-top, "Claude Code", 13, false)
	toolAttr := m.atDefault(tCall, nil, 0)
	toolParts := []string{
		toolDot(trm, yTool[0], m.track([]trackChange{{t: 0.0, v: "fill:" + toolWait}, {t: tValue, v: "fill:" + toolDone}}, easeSpec{}, "")),
		trm.line(yTool[0], []textRun{{s: "Bash", fill: termFG, bold: true}, {s: "(" + toolLines[0], fill: termFG}}, 2),
	}
	for i := 1; i < len(toolLines); i++ {
		toolParts = append(toolParts, trm.line(yTool[i], []textRun{{s: toolLines[i], fill: termFG}}, 7))
	}
	tool := gTag(toolAttr, toolParts...)
	result := gTag(
		m.atDefault(tValue, nil, 0),
		resultHook(trm, yResult),
		hiddenValue(trm, yResult, 5, 20),
		trm.line(yResult, []textRun{{s: tx.callHidden, fill: termDim}}, 26),
	)
	parts = append(parts,
		trm.frame,
		trm.content(
			trm.line(74, []textRun{{s: "> ", fill: termDim}, {s: tx.callUser, fill: "#ffffff"}}, 0),
			fmt.Sprintf(`<circle cx="%s" cy="%s" r="3.8" fill="#ffffff"/>`, num(trm.col(0.5)), num(100-4)),
			trm.line(100, []textRun{{s: tx.callAssistant, fill: termFG}}, 2),
			tool,
			result,
		),
	)

	call := opCall(lang, "proxmox", "10:42:07")
	lights := []lightSpec{
		{part: "caller", start: 2.3, end: 3.1},
		{part: "reason", start: 3.2, end: 4.5},
	}
	win, winH, _ := opWindow(c, callW-winRight-winW, winTop, lang, call, lights)
	if winTop+winH > callH-taskbarH {
		panic(fmt.Sprintf("op-reason window (%.1f) exceeds 16:9 desktop work area", winH))
	}
	hidden := "opacity:0;transform:translateY(-8px)"
	shown := "opacity:1;transform:translateY(0)"
	parts = append(parts, gTag(m.at(tWindow, fptr(tClose), 0.3, hidden, shown, ""), win))

	prompt, approve, ph := promptBox(m, promptX, 236, promptW, lang, []float64{tClick}, false, "cli")
	if 236+ph > callH-taskbarH-12 {
		panic(fmt.Sprintf("approval prompt (%.1f) reaches the taskbar", ph))
	}
	parts = append(parts, gTag(m.atDefault(tPrompt, fptr(tClick+0.15), 0.2), prompt))

	ly := 378.0
	logTerm := newTerm(c, 16, ly, callW-32, 130, "Ubuntu", 13, false)
	table := logTable(lang, logCalls[:1])
	var rows []string
	for i, row := range table {
		for _, cell := range row {
			rows = append(rows, logTerm.line(ly+76+19*float64(i), []textRun{{s: cell.cell, fill: termFG}}, float64(cell.at)))
		}
	}
	maxCol := 0
	for _, cell := range table[1] {
		if end := cell.at + cols(cell.cell); end > maxCol {
			maxCol = end
		}
	}
	logAttr := m.atDefault(tLog, nil, 0.3)
	logCaretAttr := m.atDefault(tLog, fptr(tTable), 0)
	tableAttr := m.atDefault(tTable, nil, 0)
	tableParts := make([]string, 0, len(rows)+3)
	tableParts = append(tableParts, logTerm.band(ly+95, 0, float64(maxCol), m.band(9.7, fptr(11.6), "opacity:1")))
	tableParts = append(tableParts, rows...)
	tableParts = append(tableParts, logTerm.prompt(ly+114, ""), logTerm.caret(ly+114, float64(cols(promptPath+"$ "))))
	parts = append(parts, gTag(
		logAttr,
		logTerm.frame,
		logTerm.content(
			logTerm.prompt(ly+56, "op-reason-log"),
			gTag(logCaretAttr, logTerm.caret(ly+56, float64(cols(promptPath+"$ op-reason-log")))),
			gTag(tableAttr, tableParts...),
		),
	))

	restY := callH - taskbarH - 20
	parts = append(parts,
		mouse(m, point{x: 760, y: restY}, []mouseMove{
			{t0: 4.8, t1: 5.6, to: approve},
			{t0: 6.3, t1: 7.1, to: point{x: 800, y: restY}},
		}, nil),
		ripple(m, approve, tClick),
	)
	stepTimes := []float64{0.0, tWindow, 4.8, 6.9, 8.6}
	steps := make([]captionStep, len(stepTimes))
	for i, st := range stepTimes {
		steps[i] = captionStep{start: st, text: tx.callSteps[i]}
	}
	c.add(
		desktop(c, callW, callH, parts...),
		captions(c, screenH, captionH, steps),
	)
	return c.render(tx.callTitle, tx.callDesc)
}

func sceneLeak(lang string) string {
	tx := sceneTexts[lang]
	r := exampleReasons[lang]
	d := 12.0
	pw, sy, sh := 422.0, 62.0, 416.0
	h := sy + sh + 58
	c := newCanvas(h, d, fptr(6.2))
	m := c.m
	c.add(fmt.Sprintf(`<rect width="%d" height="%s" fill="#e9edf2"/>`, canvasW, num(h)))
	type leakCall struct {
		tCall  float64
		tAsk   float64
		tClick float64
		tValue float64
		tClose float64
	}
	calls := []leakCall{
		{0.6, 1.2, 2.9, 3.0, 3.6},
		{5.0, 5.5, 7.3, 7.4, 8.0},
	}
	step2 := 4.6
	ty, th := sy+98, 282.0
	callYs := [2]float64{ty + 42, ty + 224}

	for side, px := range []float64{12, 446} {
		reasonMode := side == 1
		head, sub := tx.leakHeads[side][0], tx.leakHeads[side][1]
		c.add(
			svgText(px+4, 32, head, 16, inkColor, true, ""),
			svgText(px+4, 52, sub, 12, muted, false, ""),
		)
		c.add(desk(px, sy, pw, sh, 8))
		trm := newTerm(c, px+10, ty, pw-20, th, tx.leakTerminal, 11, true)
		var presses []float64
		type pendingMove struct {
			t0        float64
			t1        float64
			toApprove bool
			to        point
		}
		var pendingMoves []pendingMove
		var clicks []float64
		restPt := point{x: px + 384, y: sy + 392}
		var parts []string

		midY := ty + 146
		later := tx.leakLater
		laterW := math.Max(estWidth(later, 10, false)*1.15, estWidth(later, 10, false)+12)
		cx := trm.x + trm.w/2
		parts = append(parts, gTag(
			m.atDefault(4.2, nil, 0.2),
			fmt.Sprintf(`<line x1="%s" y1="%s" x2="%s" y2="%s" stroke="#30363d" stroke-dasharray="3 3"/>`,
				num(trm.x+14), num(midY-3), num(cx-laterW/2-10), num(midY-3)),
			fmt.Sprintf(`<line x1="%s" y1="%s" x2="%s" y2="%s" stroke="#30363d" stroke-dasharray="3 3"/>`,
				num(cx+laterW/2+10), num(midY-3), num(trm.x+trm.w-14), num(midY-3)),
			svgText(cx, midY, later, 10, "#8b949e", false, "middle"),
		))

		for k, lc := range calls {
			cy := callYs[k]
			item := dbRef
			if k == 0 {
				item = proxmoxRef
			}
			var first, second string
			if reasonMode {
				why := r["migration"]
				if k == 0 {
					why = r["staging"]
				}
				first = fmt.Sprintf(`op --reason "%s"`, why)
				second = fmt.Sprintf("read %s)", item)
			} else {
				first = fmt.Sprintf("op read %s)", item)
			}
			asked := reasonMode || k == 0
			valueAt := lc.tAsk
			if asked {
				valueAt = lc.tValue
			}
			lines := []string{
				toolDot(trm, cy, m.track([]trackChange{{t: 0.0, v: "fill:" + toolWait}, {t: valueAt, v: "fill:" + toolDone}}, easeSpec{}, "")),
				trm.line(cy, []textRun{{s: "Bash", fill: termFG, bold: true}, {s: "(" + first, fill: termFG}}, 2),
			}
			if second != "" {
				lines = append(lines, trm.line(cy+16, []textRun{{s: second, fill: termFG}}, 7))
			}
			outY := cy + 16
			if second != "" {
				outY = cy + 32
			}
			label := tx.leakNoPrompt
			pillFill := redColor
			if asked {
				label = tx.leakApproved
				pillFill = "#374151"
			}
			pillW := float64(cols(label))*10*advance + 14
			pillX := px + pw - 22 - pillW
			pillSVG := fmt.Sprintf(`<rect x="%s" y="%s" width="%s" height="16" rx="8" fill="%s"/>`,
				num(pillX), num(outY-11.5), num(pillW), pillFill) +
				mono(pillX+7, outY, label, 10, "#ffffff", true)
			if !asked {
				parts = append(parts, fmt.Sprintf(
					`<rect x="%s" y="%s" width="%s" height="48" rx="6" fill="%s" fill-opacity="0.14" stroke="%s" stroke-width="2"%s/>`,
					num(trm.x+6), num(cy-19), num(trm.w-12), redColor, redColor, m.atDefault(lc.tAsk, nil, 0.2),
				))
			}
			result := gTag(m.atDefault(valueAt, nil, 0), resultHook(trm, outY), hiddenValue(trm, outY, 5, 12), pillSVG)
			parts = append(parts, gTag(m.atDefault(lc.tCall, nil, 0), lines...), result)
			if asked {
				presses = append(presses, lc.tClick)
				clicks = append(clicks, lc.tClick)
				pendingMoves = append(pendingMoves,
					pendingMove{t0: lc.tClick - 0.9, t1: lc.tClick - 0.1, toApprove: true},
					pendingMove{t0: lc.tClick + 0.4, t1: lc.tClick + 1.2, to: restPt},
				)
			}
		}
		c.add(trm.frame, trm.content(parts...))

		var spans []timeSpan
		asks := [2]bool{true, reasonMode}
		for k, lc := range calls {
			if asks[k] {
				spans = append(spans, timeSpan{start: lc.tAsk, end: lc.tValue, hasEnd: true})
			}
		}
		bw := 180.0
		bh := promptH(bw, lang, "cli")
		gapTop := callYs[0] + 36.5
		gapH := (callYs[1] - 11.5) - gapTop
		top := gapTop + (gapH-bh)/2
		if bh > gapH {
			panic(fmt.Sprintf("approval prompt (%.1f) hides a call in the terminal (%.1f)", bh, gapH))
		}
		prompt, approve, _ := promptBox(m, px+(pw-bw)/2, top, bw, lang, presses, false, "cli")
		c.add(gTag(m.shown(spans, 0.2, hiddenDecl, shownDecl, ""), prompt))
		if reasonMode {
			for k, lc := range calls {
				why := r["migration"]
				if k == 0 {
					why = r["staging"]
				}
				c.add(gTag(m.atDefault(lc.tAsk, fptr(lc.tClose), 0.25), miniWindow(px+pw-10-300, sy+8, 300, lang, "Claude Code (pid 4242)", why)))
			}
		}
		moves := make([]mouseMove, len(pendingMoves))
		for i, pm := range pendingMoves {
			to := pm.to
			if pm.toApprove {
				to = approve
			}
			moves[i] = mouseMove{t0: pm.t0, t1: pm.t1, to: to}
		}
		c.add(mouse(m, restPt, moves, nil))
		for _, cl := range clicks {
			c.add(ripple(m, approve, cl))
		}
		before, after := tx.leakSteps[side][0], tx.leakSteps[side][1]
		afterColor := redColor
		if reasonMode {
			afterColor = greenCol
		}
		c.add(
			gTag(m.atDefault(0.0, fptr(step2), 0.2), svgText(px+4, sy+sh+26, before, 13, inkColor, false, "")),
			gTag(m.atDefault(step2, nil, 0.2), svgText(px+4, sy+sh+26, after, 13, afterColor, true, "")),
		)
	}
	return c.render(tx.leakTitle, tx.leakDesc)
}

func sceneRefuse(lang string) string {
	tx := sceneTexts[lang]
	d := 9.0
	tCommand, tOutput, tEcho, tCode := 0.5, 1.0, 2.2, 2.6
	stderr := append(append([]string(nil), usageShort[lang]...), refusalPrefix+noReasonTexts[lang])
	size, lineH := 11.0, 16.0
	first := 62.0
	n := 1 + len(stderr) + 3
	th := first + float64(n-1)*lineH + 14 - 12
	h := 12 + th + 12 + 44
	c := newCanvas(h, d, nil)
	m := c.m
	c.add(desk(0, 0, canvasW, h-44, 0))
	trm := newTerm(c, 12, 12, 856, th, "Ubuntu", size, false)
	command := fmt.Sprintf(`op read "%s"`, proxmoxRef)
	promptCols := float64(cols(promptPath + "$ "))
	yErr := make([]float64, len(stderr))
	for i := range stderr {
		yErr[i] = first + lineH*float64(i+1)
	}
	yEcho := first + lineH*float64(len(stderr)+1)
	yCode, yLast := yEcho+lineH, yEcho+2*lineH

	caret1Attr := m.atDefault(0.0, fptr(tCommand), 0)
	cmdAttr := m.atDefault(tCommand, nil, 0)
	caret2Attr := m.atDefault(tCommand, fptr(tOutput), 0)
	outAttr := m.atDefault(tOutput, nil, 0)
	errParts := make([]string, 0, len(stderr)+1)
	errParts = append(errParts, trm.band(yErr[len(yErr)-1], 0, float64(cols(stderr[len(stderr)-1])), m.band(tOutput, nil, "opacity:1")))
	for i, s := range stderr {
		errParts = append(errParts, trm.line(yErr[i], []textRun{{s: s, fill: termFG}}, 0))
	}

	parts := []string{
		trm.prompt(first, ""),
		gTag(caret1Attr, trm.caret(first, promptCols)),
		gTag(cmdAttr, trm.line(first, []textRun{{s: command, fill: termFG}}, promptCols)),
		gTag(caret2Attr, trm.caret(first, promptCols+float64(cols(command)))),
		gTag(outAttr, errParts...),
		gTag(m.atDefault(tEcho, nil, 0), trm.prompt(yEcho, "echo $?")),
		gTag(m.atDefault(tEcho, fptr(tCode), 0), trm.caret(yEcho, promptCols+float64(cols("echo $?")))),
		gTag(
			m.atDefault(tCode, nil, 0),
			trm.band(yCode, 0, 1, m.band(tCode, nil, "opacity:1")),
			trm.line(yCode, []textRun{{s: "2", fill: "#ffffff", bold: true}}, 0),
			trm.prompt(yLast, ""),
			trm.caret(yLast, promptCols),
		),
	}
	c.add(trm.frame, trm.content(parts...))
	stepTimes := []float64{0.0, tOutput, tCode}
	steps := make([]captionStep, len(stepTimes))
	for i, st := range stepTimes {
		steps[i] = captionStep{start: st, text: tx.refuseSteps[i]}
	}
	c.add(captions(c, h-44, 44, steps))
	return c.render(tx.refuseTitle, tx.refuseDesc)
}

func sceneLog(lang string) string {
	tx := sceneTexts[lang]
	d := 10.0
	size, lineH, first := 10.5, 16.0, 62.0
	table := logTable(lang, logCalls)
	th := first + float64(len(table)+1)*lineH + 14 - 12
	h := 12 + th + 12 + 44
	c := newCanvas(h, d, nil)
	m := c.m
	c.add(desk(0, 0, canvasW, h-44, 0))
	trm := newTerm(c, 12, 12, 856, th, "Ubuntu", size, false)
	tCommand, tTable := 0.5, 1.0
	type colSpan struct {
		k     int
		start float64
		end   float64
	}
	spans := []colSpan{
		{3, 1.8, 3.4},
		{4, 3.4, 5.0},
		{1, 5.0, 6.6},
	}
	yRows := make([]float64, len(table))
	for i := range table {
		yRows[i] = first + lineH*float64(i+1)
	}
	yLast := first + lineH*float64(len(table)+1)
	var bands []string
	for _, sp := range spans {
		at := table[0][sp.k].at
		width := 0
		for _, row := range table {
			if w := cols(row[sp.k].cell); w > width {
				width = w
			}
		}
		top, bottom := yRows[0]-size*1.05, yRows[len(yRows)-1]+size*0.45
		bands = append(bands, fmt.Sprintf(
			`<rect x="%s" y="%s" width="%s" height="%s" rx="3" fill="%s" fill-opacity=".26"%s/>`,
			num(trm.col(float64(at))-4), num(top), num(float64(width)*trm.cw+8), num(bottom-top),
			bandColor, m.band(sp.start, fptr(sp.end), "opacity:1"),
		))
	}
	promptCols := float64(cols(promptPath + "$ "))
	tableParts := make([]string, 0, len(bands)+len(table)*len(table[0])+2)
	tableParts = append(tableParts, bands...)
	for i, row := range table {
		for _, cell := range row {
			tableParts = append(tableParts, trm.line(yRows[i], []textRun{{s: cell.cell, fill: termFG}}, float64(cell.at)))
		}
	}
	tableParts = append(tableParts, trm.prompt(yLast, ""), trm.caret(yLast, promptCols))
	parts := []string{
		trm.prompt(first, ""),
		gTag(m.atDefault(0.0, fptr(tCommand), 0), trm.caret(first, promptCols)),
		gTag(m.atDefault(tCommand, nil, 0), trm.line(first, []textRun{{s: "op-reason-log", fill: termFG}}, promptCols)),
		gTag(m.atDefault(tCommand, fptr(tTable), 0), trm.caret(first, promptCols+float64(cols("op-reason-log")))),
		gTag(m.atDefault(tTable, nil, 0), tableParts...),
	}
	c.add(trm.frame, trm.content(parts...))
	stepTimes := []float64{0.0, 1.8, 3.4, 5.0, 6.6}
	steps := make([]captionStep, len(stepTimes))
	for i, st := range stepTimes {
		steps[i] = captionStep{start: st, text: tx.logSteps[i]}
	}
	c.add(captions(c, h-44, 44, steps))
	return c.render(tx.logTitle, tx.logDesc)
}

func sceneLang(lang string) string {
	tx := sceneTexts[lang]
	r := exampleReasons[lang]
	d := 14.0
	c := newCanvas(screenH+captionH, d, fptr(4.8))
	m := c.m
	parts := []string{
		desk(0, 0, callW, callH, 0),
		taskbar(callH-taskbarH, taskbarH, "10:43", callW),
	}
	tCall, tWindow, tPrompt := 0.6, 1.2, 1.35
	tLang := 3.7
	tSwitch := tLang + 0.05
	tClick, tValue, tClose := 6.6, 6.95, 7.6
	tCall2, tWindow2 := 8.6, 9.2

	ty := 384.0
	trm := newTerm(c, 16, ty, callW-32, 148, "Claude Code", 13, false)
	y1, yValue, y2 := ty+56, ty+86, ty+118

	bash := func(y float64, reason, item string, done *float64) string {
		changes := []trackChange{{t: 0.0, v: "fill:" + toolWait}}
		if done != nil {
			changes = append(changes, trackChange{t: *done, v: "fill:" + toolDone})
		}
		return toolDot(trm, y, m.track(changes, easeSpec{}, "")) +
			trm.line(y, []textRun{
				{s: "Bash", fill: termFG, bold: true},
				{s: fmt.Sprintf(`(op --reason "%s" read "%s")`, reason, item), fill: termFG},
			}, 2)
	}

	parts = append(parts,
		trm.frame,
		trm.content(
			gTag(m.atDefault(tCall, nil, 0), bash(y1, r["proxmox"], proxmoxRef, fptr(tValue))),
			gTag(
				m.atDefault(tValue, nil, 0),
				resultHook(trm, yValue),
				hiddenValue(trm, yValue, 5, 20),
				trm.line(yValue, []textRun{{s: tx.callHidden, fill: termDim}}, 26),
			),
			gTag(m.atDefault(tCall2, nil, 0), bash(y2, r["db"], dbRef, nil)),
		),
	)

	wx := callW - winRight - winW
	firstCall, secondCall := opCall(lang, "proxmox", "10:42:07"), opCall(lang, "db", "10:43:18")
	winEn, _, linkPt := opWindow(c, wx, winTop, "en", firstCall, nil)
	winJa, _, _ := opWindow(c, wx, winTop, "ja", firstCall, nil)
	winNext, _, _ := opWindow(c, wx, winTop, "ja", secondCall, []lightSpec{{part: "pill", start: tWindow2 + 0.5, end: 11.6}})
	slideH := "opacity:0;transform:translateY(-8px)"
	slideS := "opacity:1;transform:translateY(0)"
	parts = append(parts,
		gTag(m.at(tWindow, fptr(tClose), 0.3, slideH, slideS, ""), gTag(m.atDefault(0.0, fptr(tSwitch), 0), winEn), gTag(m.atDefault(tSwitch, nil, 0), winJa)),
		gTag(m.at(tWindow2, nil, 0.3, slideH, slideS, ""), winNext),
	)

	pw, px, py := promptW, promptX, 146.0
	prompt, approve, ph := promptBox(m, px, py, pw, lang, []float64{tClick}, true, "cli")
	glow := fmt.Sprintf(
		`<rect x="%s" y="%s" width="%s" height="%s" rx="11" fill="none" stroke="%s" stroke-width="8" stroke-opacity=".35"%s/>`,
		num(px-4), num(py-4), num(pw+8), num(ph+8), approveCl, m.band(tSwitch, fptr(5.2), "opacity:1"),
	)
	badgeW := math.Max(estWidth(tx.langBadge, 13, true)+38, 200)
	mid := px + pw/2
	bx, by := mid-badgeW/2, py+ph+12
	if by+26 > 384-6 {
		panic("the note under the approval prompt reaches the terminal")
	}
	badge := fmt.Sprintf(`<path d="M%s,%sl6,-6l6,6Z" fill="%s"/>`, num(mid-6), num(by), approveCl) +
		fmt.Sprintf(`<rect x="%s" y="%s" width="%s" height="26" rx="13" fill="%s"/>`, num(bx), num(by), num(badgeW), approveCl) +
		svgText(mid, by+17.5, tx.langBadge, 13, "#ffffff", true, "middle")
	parts = append(parts,
		gTag(m.shown([]timeSpan{
			{start: tPrompt, end: tClick + 0.15, hasEnd: true},
			{start: tWindow2 + 0.15, hasEnd: false},
		}, 0.2, hiddenDecl, shownDecl, ""), prompt, glow),
		gTag(m.atDefault(tSwitch+0.15, fptr(tClick), 0.2), badge),
	)

	card := `<rect x="16" y="16" width="344" height="76" rx="8" fill="#111827" fill-opacity=".92"/>` +
		fmt.Sprintf(`<path d="M30,30h12l4,4v14h-16Z" fill="none" stroke="%s" stroke-width="1.6" stroke-linejoin="round"/>`, bandColor) +
		fmt.Sprintf(`<path d="M33,40l3,3l6,-6" fill="none" stroke="%s" stroke-width="1.8"/>`, bandColor) +
		svgText(56, 44, tx.langSaved, 13, "#f9fafb", true, "") +
		mono(30, 66, settingsInfo[0], 11.5, "#d1d5db", false) +
		mono(30, 82, settingsInfo[1], 11.5, bandColor, true)
	parts = append(parts, gTag(m.atDefault(tSwitch+0.6, nil, 0.3), card))

	restPt := point{x: px - 70, y: py + ph/2}
	parts = append(parts,
		mouse(m, restPt, []mouseMove{
			{t0: 2.4, t1: 3.2, to: linkPt},
			{t0: 5.6, t1: 6.4, to: approve},
			{t0: 7.0, t1: 7.8, to: restPt},
		}, []timeSpan{{start: 3.2, end: tSwitch, hasEnd: true}}),
		ripple(m, linkPt, tLang),
		ripple(m, approve, tClick),
	)
	stepTimes := []float64{0.0, 2.4, tSwitch, tClose + 0.2}
	steps := make([]captionStep, len(stepTimes))
	for i, st := range stepTimes {
		steps[i] = captionStep{start: st, text: tx.langSteps[i]}
	}
	c.add(
		desktop(c, callW, callH, parts...),
		captions(c, screenH, captionH, steps),
	)
	return c.render(tx.langTitle, tx.langDesc)
}

type sceneDef struct {
	name string
	make func(string) string
}

var scenes = []sceneDef{
	{"readme-1-call", sceneCall},
	{"readme-2-approval-leak", sceneLeak},
	{"readme-3-no-reason", sceneRefuse},
	{"readme-4-log", sceneLog},
	{"readme-5-language", sceneLang},
	{"readme-6-relay-screens", sceneRelay},
}

// SVGFile holds a generated SVG relative path (under docs/images) and its UTF-8 content.
type SVGFile struct {
	RelPath string
	Content string
}

// Build generates all 12 README SVGs in deterministic order.
func Build() []SVGFile {
	out := make([]SVGFile, 0, len(scenes)*len(langs))
	for _, sc := range scenes {
		for _, lang := range langs {
			out = append(out, SVGFile{
				RelPath: fmt.Sprintf("docs/images/%s.%s.svg", sc.name, lang),
				Content: sc.make(lang),
			})
		}
	}
	return out
}
