package readmesvg

import (
	"fmt"
	"math"
	"sort"
	"strconv"
	"strings"
)

type toastTextData struct {
	word    string
	caller  string
	command string
	dest    string
	why     string
}

func toastTexts(lang, key, host string) toastTextData {
	t := relayTexts[lang]
	spec := relayCalls[key]
	caller := spec.caller
	switch caller {
	case "human":
		caller = notifyTexts[lang].human
	case "claude":
		caller = "Claude Code"
	}
	why := t.passCall
	if spec.answer == "terminal" {
		why = t.passTerminal
	}
	reasonText := t.noReason
	if spec.reason != "" {
		reasonText = relayReasons[lang][spec.reason]
	}
	return toastTextData{
		word:    t.passWord,
		caller:  caller,
		command: strings.ReplaceAll(spec.command, "{host}", host),
		dest:    strings.ReplaceAll(spec.dest, "{host}", host),
		why:     fmt.Sprintf("%s · %s", why, reasonText),
	}
}

func toastSlot(i int) float64 {
	return toastEdge + float64(i)*(cardH+toastGap)
}

func toastMoreY() float64 {
	return toastSlot(maxCards-1) + cardH + moreGap
}

type animSeg struct {
	t    int
	frm  float64
	to   float64
	dur  int
	ease bool
}

func segValue(segs []animSeg, t int) float64 {
	lastIdx := -1
	for i, s := range segs {
		if s.t <= t {
			lastIdx = i
		}
	}
	if lastIdx < 0 {
		return segs[0].frm
	}
	x := segs[lastIdx]
	if x.dur == 0 || t >= x.t+x.dur {
		return x.to
	}
	k := float64(t-x.t) / float64(x.dur)
	if x.ease {
		d := 1 - k
		return x.frm + (x.to-x.frm)*(1-d*d*d)
	}
	return x.frm + (x.to-x.frm)*k
}

type toastVariant struct {
	t     int
	texts toastTextData
	count int
}

type simCard struct {
	id         int
	call       string
	y          []animSeg
	op         []animSeg
	variants   []toastVariant
	bumps      []int
	arms       []int
	fades      []int
	armed      int
	stateKind  string
	stateSince int
	gone       *int
}

func newSimCard(cid int, call string, t int, texts toastTextData, count int) *simCard {
	top := toastSlot(0)
	return &simCard{
		id:        cid,
		call:      call,
		y:         []animSeg{{t: t, frm: top - toastDrop, to: top, dur: enterMS, ease: true}},
		op:        []animSeg{{t: t, frm: 0.0, to: 1.0, dur: appearMS, ease: false}},
		variants:  []toastVariant{{t: t, texts: texts, count: count}},
		arms:      []int{t},
		armed:     t,
		stateKind: "live",
	}
}

type toastEvent struct {
	ms     int
	call   string
	answer string
	texts  toastTextData
}

type pushedEntry struct {
	call  string
	from  int
	until int
}

func simulateToasts(events []toastEvent, end int) ([]*simCard, []*pushedEntry) {
	var held []*simCard
	var leaving []*simCard
	var made []*simCard
	type countKey struct {
		call   string
		answer string
	}
	counts := make(map[countKey]int)
	var pushed []*pushedEntry

	due := func(c *simCard) int {
		switch c.stateKind {
		case "live":
			return c.armed + showMS
		case "fading":
			return c.stateSince + fadeMS
		default:
			return c.stateSince + evictMS + evictLingerMS
		}
	}

	layout := func(t int) {
		for i, c := range held {
			to := toastSlot(i)
			if c.y[len(c.y)-1].to != to {
				c.y = append(c.y, animSeg{t: t, frm: segValue(c.y, t), to: to, dur: enterMS, ease: true})
			}
		}
	}

	advance := func(now int) {
		for {
			found := false
			bestT := 0
			bestLeaving := false
			bestIdx := 0
			for i, c := range held {
				d := due(c)
				if d <= now && (!found || d < bestT) {
					found = true
					bestT = d
					bestLeaving = false
					bestIdx = i
				}
			}
			for i, c := range leaving {
				d := due(c)
				if d <= now && (!found || d < bestT) {
					found = true
					bestT = d
					bestLeaving = true
					bestIdx = i
				}
			}
			if !found {
				return
			}
			t := bestT
			if bestLeaving {
				c := leaving[bestIdx]
				leaving = append(leaving[:bestIdx], leaving[bestIdx+1:]...)
				gone := t
				c.gone = &gone
				continue
			}
			c := held[bestIdx]
			if c.stateKind == "live" {
				c.stateKind = "fading"
				c.stateSince = t
				c.op = append(c.op, animSeg{t: t, frm: segValue(c.op, t), to: 0.0, dur: fadeMS, ease: false})
				c.fades = append(c.fades, t)
			} else {
				held = append(held[:bestIdx], held[bestIdx+1:]...)
				gone := t
				c.gone = &gone
				layout(t)
			}
		}
	}

	for _, ev := range events {
		t := ev.ms
		advance(t)
		ck := countKey{call: ev.call, answer: ev.answer}
		counts[ck]++
		n := counts[ck]

		var hit *simCard
		for _, c := range held {
			if c.call == ev.call {
				hit = c
				break
			}
		}
		if hit != nil {
			hit.variants = append(hit.variants, toastVariant{t: t, texts: ev.texts, count: n})
			hit.bumps = append(hit.bumps, t)
			hit.arms = append(hit.arms, t)
			hit.armed = t
			if hit.stateKind == "fading" {
				hit.op = append(hit.op, animSeg{t: t, frm: segValue(hit.op, t), to: 1.0, dur: appearMS, ease: false})
			}
			hit.stateKind = "live"
			hit.stateSince = 0
			continue
		}
		for _, q := range pushed {
			if q.call == ev.call && q.from <= t && t < q.until {
				q.until = t
			}
		}
		card := newSimCard(len(made)+1, ev.call, t, ev.texts, n)
		made = append(made, card)
		held = append([]*simCard{card}, held...)
		for len(held) > maxCards {
			oldIdx := len(held) - 1
			for k := len(held) - 2; k >= 1; k-- {
				if held[k].armed < held[oldIdx].armed {
					oldIdx = k
				}
			}
			old := held[oldIdx]
			held = append(held[:oldIdx], held[oldIdx+1:]...)
			if old.stateKind == "live" {
				pushed = append(pushed, &pushedEntry{call: old.call, from: t, until: old.armed + showMS})
			}
			old.op = append(old.op, animSeg{t: t, frm: segValue(old.op, t), to: 0.0, dur: evictMS, ease: false})
			old.stateKind = "leaving"
			old.stateSince = t
			leaving = append(leaving, old)
		}
		layout(t)
	}
	advance(end)
	return made, pushed
}

type moreStep struct {
	ms int
	n  int
}

func moreSteps(pushed []*pushedEntry) []moreStep {
	tset := make(map[int]struct{})
	for _, q := range pushed {
		tset[q.from] = struct{}{}
		tset[q.until] = struct{}{}
	}
	times := make([]int, 0, len(tset))
	for t := range tset {
		times = append(times, t)
	}
	sort.Ints(times)
	var steps []moreStep
	for _, t := range times {
		n := 0
		for _, q := range pushed {
			if q.from <= t && t < q.until {
				n++
			}
		}
		if len(steps) == 0 || steps[len(steps)-1].n != n {
			steps = append(steps, moreStep{ms: t, n: n})
		}
	}
	return steps
}

func segStops(segs []animSeg, format func(float64) string) []kfStop {
	stops := []kfStop{{t: 0.0, v: format(segs[0].frm), timing: stepTiming}}
	for k, x := range segs {
		hasNext := k+1 < len(segs)
		nxt := 0
		if hasNext {
			nxt = segs[k+1].t
		}
		timing := stepTiming
		if x.dur != 0 {
			if x.ease {
				timing = easeOutTiming
			} else {
				timing = "linear"
			}
		}
		stops = append(stops, kfStop{t: float64(x.t) / 1000.0, v: format(x.frm), timing: timing})
		if x.dur != 0 && (!hasNext || x.t+x.dur <= nxt) {
			stops = append(stops, kfStop{t: float64(x.t+x.dur) / 1000.0, v: format(x.to), timing: stepTiming})
		}
	}
	return stops
}

func glowValue(ms float64) float64 {
	if ms < 0 || ms >= bumpMS {
		return 0.0
	}
	p := ms / bumpMS
	if p < 0.25 {
		return p / 0.25
	}
	return 1 - (p-0.25)/0.75
}

func toastCard(c *canvas, card *simCard) string {
	m := c.m
	rest := int(math.RoundToEven(m.rest * 1000))
	shown := card.y[0].t <= rest && (card.gone == nil || *card.gone > rest)
	restY := toastSlot(0)
	if shown {
		restY = segValue(card.y, rest)
	}
	x := toastEdge
	ystops := segStops(card.y, func(v float64) string {
		return fmt.Sprintf("transform:translateY(%spx)", num(v-restY))
	})
	ostops := segStops(card.op, func(v float64) string {
		return fmt.Sprintf("opacity:%s", num(v))
	})
	if card.gone != nil {
		ostops = append(ostops, kfStop{t: float64(*card.gone) / 1000.0, v: "opacity:0", timing: stepTiming})
	}
	glowAttr := ` style="opacity:0"`
	if len(card.bumps) > 0 {
		type glowStop struct {
			t float64
			v float64
			e string
		}
		glows := []glowStop{{t: 0.0, v: 0.0, e: stepTiming}}
		for k, b := range card.bumps {
			nxt := float64(b + bumpMS)
			if k+1 < len(card.bumps) {
				nxt = float64(card.bumps[k+1])
			}
			bf := float64(b)
			peak := math.Min(bf+float64(bumpMS)/4.0, nxt)
			end := math.Min(bf+float64(bumpMS), nxt)
			endV := 0.0
			if end < bf+float64(bumpMS) {
				endV = glowValue(end - bf)
			}
			glows = append(glows,
				glowStop{t: bf / 1000.0, v: 0.0, e: "linear"},
				glowStop{t: peak / 1000.0, v: glowValue(peak - bf), e: "linear"},
				glowStop{t: end / 1000.0, v: endV, e: stepTiming},
			)
		}
		kf := make([]kfStop, len(glows))
		for i, gs := range glows {
			kf[i] = kfStop{t: gs.t, v: fmt.Sprintf("opacity:%s", num(gs.v)), timing: gs.e}
		}
		glowAttr = m.keyframes(kf, "")
	}

	ends := make([]int, 0, len(card.arms)+len(card.fades)+1)
	if len(card.arms) > 1 {
		ends = append(ends, card.arms[1:]...)
	}
	ends = append(ends, card.fades...)
	if card.gone != nil {
		ends = append(ends, *card.gone)
	}
	sort.Ints(ends)
	bar := []trackChange{{t: 0.0, v: "transform:scaleX(0)"}}
	for _, a := range card.arms {
		end := a + showMS
		for _, e := range ends {
			if e > a {
				end = e
				break
			}
		}
		k := 0
		for a+k*500 < end && k*500 < showMS {
			bar = append(bar, trackChange{
				t: float64(a+k*500) / 1000.0,
				v: fmt.Sprintf("transform:scaleX(%s)", num(1-float64(k*500)/float64(showMS))),
			})
			k++
		}
		bar = append(bar, trackChange{t: float64(end) / 1000.0, v: "transform:scaleX(0)"})
	}
	lx := x + toastTextX
	parts := []string{
		fmt.Sprintf(`<rect x="%s" y="1" width="%s" height="%s" rx="7" fill="#000" fill-opacity="%g"/>`,
			num(x-1), num(cardW+2), num(cardH+2), toastShadow),
		box(x, 0, cardW, cardH, 6, darkColors["surface"], "", 1, ""),
		box(x+0.5, 0.5, cardW-1, cardH-1, 6, "none", darkColors["line"], 1, ""),
		dot(x+18, 17.5, 8, darkColors["success"]),
		fmt.Sprintf(`<path d="M%s,17.8L%s,20.6L%s,14.5" fill="none" stroke="%s" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>`,
			num(x+14), num(x+16.8), num(x+22.2), darkColors["on_success"]),
		fmt.Sprintf(`<rect x="%s" y="%s" width="%s" height="2" fill="%s"%s/>`,
			num(lx), num(cardH-5), num(toastTextW), darkColors["success"], m.track(bar, easeSpec{}, "tl")),
	}

	for k, vr := range card.variants {
		var until *float64
		if k+1 < len(card.variants) {
			until = fptr(float64(card.variants[k+1].t) / 1000.0)
		} else if card.gone != nil {
			until = fptr(float64(*card.gone) / 1000.0)
		}
		wordW := estWidth(vr.texts.word, toastBody, true)
		callerPart := " · " + vr.texts.caller
		headW := wordW + estWidth(callerPart, toastBody, true)
		line1 := fmt.Sprintf(
			`<text x="%s" y="22" font-size="%s" fill="%s" class="b" textLength="%s" lengthAdjust="spacing" xml:space="preserve">%s</text>`+
				`<text x="%s" y="22" font-size="%s" fill="%s" class="b" textLength="%s" lengthAdjust="spacing" xml:space="preserve">%s</text>`,
			num(lx), num(toastBody), darkColors["success"], num(estWidth(vr.texts.word, toastBody, true)), esc(vr.texts.word),
			num(lx+wordW), num(toastBody), darkColors["text"], num(estWidth(callerPart, toastBody, true)), esc(callerPart),
		)
		chip := ""
		if vr.count >= 2 {
			label := fmt.Sprintf("×%d", vr.count)
			cx, cw := lx+headW+6, estWidth(label, toastSmall, true)
			chip = box(cx, 10, cw+10, 15, 4, darkColors["success_tint"], "", 1, "") +
				fmt.Sprintf(`<text x="%s" y="22" font-size="%s" fill="%s" class="b" textLength="%s" lengthAdjust="spacing">%s</text>`,
					num(cx+5), num(toastSmall), darkColors["success"], num(cw), esc(label))
		}
		adv := toastSmall * advance
		dest := colFit(" → "+vr.texts.dest, int(toastTextW*toastDestShare/adv))
		command := colFit(vr.texts.command, int((toastTextW-float64(cols(dest))*adv)/adv))
		destX := lx + float64(cols(command))*adv
		if command != vr.texts.command {
			destX = lx + toastTextW - float64(cols(dest))*adv
		}
		why := fit(vr.texts.why, toastSmall, toastTextW, false)
		lines := line1 +
			chip +
			mono(lx, 39, command, toastSmall, darkColors["text"], false) +
			mono(destX, 39, dest, toastSmall, darkColors["text"], false) +
			fmt.Sprintf(`<text x="%s" y="55" font-size="%s" fill="%s" textLength="%s" lengthAdjust="spacing" xml:space="preserve">%s</text>`,
				num(lx), num(toastSmall), darkColors["secondary"], num(estWidth(why, toastSmall, false)), esc(why))
		parts = append(parts, gTag(m.atDefault(float64(vr.t)/1000.0, until, 0), lines))
	}
	ring := fmt.Sprintf(`<rect x="%s" y="-2.5" width="%s" height="%s" rx="8.5" fill="none" stroke="%s" stroke-width="2.5" stroke-opacity=".9"%s/>`,
		num(x-2.5), num(cardW+5), num(cardH+5), darkColors["success"], glowAttr)
	inner := gTag(m.keyframes(ostops, ""), gTag(fmt.Sprintf(` style="opacity:%s"`, num(toastOpacity)), parts...), ring)
	return fmt.Sprintf(`<g transform="translate(0,%s)">%s</g>`, num(restY), gTag(m.keyframes(ystops, ""), inner))
}

func moreTag(c *canvas, steps []moreStep) string {
	m := c.m
	x, top := toastEdge, toastMoreY()
	var out []string
	for k, st := range steps {
		if st.n == 0 {
			continue
		}
		var until *float64
		if k+1 < len(steps) {
			until = fptr(float64(steps[k+1].ms) / 1000.0)
		}
		label := fmt.Sprintf("+%d", st.n)
		tw := estWidth(label, toastSmall, true)
		w := tw + 2*toastMorePad
		r := toastMoreRadius
		out = append(out, gTag(
			m.atDefault(float64(st.ms)/1000.0, until, 0),
			fmt.Sprintf(`<rect x="%s" y="%s" width="%s" height="%s" rx="%s" fill="#000" fill-opacity="%g"/>`,
				num(x-1), num(top+1), num(w+2), num(moreH+1), num(r+1), toastShadow),
			box(x, top, w, moreH, r, darkColors["surface"], "", 1, ""),
			box(x+0.5, top+0.5, w-1, moreH-1, r, "none", darkColors["line"], 1, ""),
			fmt.Sprintf(`<text x="%s" y="%s" font-size="%s" fill="%s" class="b" textLength="%s" lengthAdjust="spacing">%s</text>`,
				num(x+toastMorePad), num(top+12), num(toastSmall), darkColors["secondary"], num(tw), esc(label)),
		))
	}
	if len(out) == 0 {
		return ""
	}
	return gTag(fmt.Sprintf(` style="opacity:%s"`, num(toastOpacity)), out...)
}

type relayCallInfo struct {
	time      string
	pid       string
	reason    string
	rootName  string
	rootPID   string
	rootFrame string
	rootCmd   string
	client    string
	clientPID string
	command   string
	dest      string
	user      string
}

func relayView(lang string, call relayCallInfo) windowView {
	t := relayTexts[lang]
	tm, dt := splitTime(call.time)
	rows := []treeRow{
		{depth: 0, dot: "claude", name: t.claude, detail: "claude.exe · pid " + call.pid, tone: "strong"},
		{depth: 1, name: call.rootName, detail: "pid " + call.rootPID, mark: t.rootMark, tone: "strong"},
		{depth: 2, name: call.client, detail: "pid " + call.clientPID, tone: "strong"},
	}
	detail := strings.Join([]string{
		fmt.Sprintf("%s %s · %s", t.destination, call.dest, strings.ReplaceAll(t.hostKey, "{0}", hostKeyFP)),
		fmt.Sprintf("%s %s", t.key, keyFingerprint),
	}, " · ")
	covers := strings.ReplaceAll(strings.ReplaceAll(t.coversName, "{0}", programName(call.rootCmd)), "{1}", strconv.Itoa(limitMinutes))
	return windowView{
		icon:        "key",
		title:       t.title,
		subtitle:    t.subtitle,
		time:        tm,
		date:        dt,
		reasonLabel: t.reason,
		reason:      call.reason,
		chips:       []chipSpec{{kind: "claude", text: strings.ReplaceAll(t.claudePID, "{0}", call.pid)}},
		codeLabel:   t.treeLabel,
		code:        call.rootCmd,
		codeNote:    call.rootFrame,
		tree: &treeSpec{
			rows:  rows,
			boxed: 1,
			small: &treeSmall{row: 2, line: call.command},
			frames: []treeFrame{
				{first: 1, last: 2, label: t.frameCall, solid: true},
			},
		},
		facts: []factSpec{
			{kind: "purpose", text: strings.ReplaceAll(t.userauth, "{0}", call.user)},
			{kind: "detail", text: detail},
		},
		countdown: &countdownSpec{template: t.countdown, status: covers},
		band:      bandSpec{title: t.bandTitle, line: t.bandLine, picture: "ask"},
		footer:    "",
		buttons: []buttonSpec{
			{kind: "allow", label: t.allow},
			{kind: "deny", label: t.deny},
		},
	}
}

func relayWindow(c *canvas, x, y float64, lang string, call relayCallInfo, opened, closed, press float64) (string, float64, point) {
	m := c.m
	w := layOut(relayView(lang, call), lang)
	barRect := w.rects["bar"]
	tick := float64(countdownMS) / 1000.0
	nTicks := int(math.Ceil((closed - opened) / tick))
	share := make([]trackChange, 0, nTicks)
	share = append(share, trackChange{t: 0.0, v: "transform:scaleX(1)"})
	for k := 1; k < nTicks; k++ {
		share = append(share, trackChange{
			t: opened + float64(k)*tick,
			v: fmt.Sprintf("transform:scaleX(%.4f)", 1.0-float64(k)*tick/float64(answerWait)),
		})
	}
	var countdown strings.Builder
	countdown.WriteString(box(barRect.x, barRect.y, barRect.w, barRect.h, barH/2, darkColors["line"], "", 1, ""))
	countdown.WriteString(box(barRect.x, barRect.y, barRect.w, barRect.h, barH/2, darkColors["caution"], "", 1, m.track(share, easeSpec{}, "tl")))
	cd := w.countdown
	nSecs := int(math.Ceil(closed - opened))
	for k := range nSecs {
		line, _, _ := para(cd.x, cd.y, strings.ReplaceAll(cd.template, "{0}", strconv.Itoa(answerWait-k))+cd.rest, 10, darkColors["secondary"], cd.w, false)
		start := opened + float64(k)
		if k == 0 {
			start = 0.0
		}
		until := opened + float64(k+1)
		var end *float64
		if until < closed {
			end = fptr(until)
		}
		countdown.WriteString(gTag(m.atDefault(start, end, 0), line))
	}
	btn := w.buttons["allow"]
	pressAttr := m.pulse(press, 0.25, shownDecl, hiddenDecl)
	pressed := box(btn.x+1, btn.y+1, btn.w-2, btn.h-2, buttonRadius-1, "none", btn.ink, 2, pressAttr)
	svg := windowSVG(x, y, w, w.svg(countdown.String())+pressed)
	return svg, frameH(w), point{x: x + 1 + btn.x + btn.w/2, y: y + 1 + winCaption + btn.y + btn.h/2}
}

func notification(x, y, w float64, lang string, lines [3]string) string {
	app := sceneTexts[lang].relayApp
	title := fit(lines[0], 12.5, w-28, true)
	body0 := fit(lines[1], 12, w-28, false)
	body1 := fit(lines[2], 12, w-28, false)
	return fmt.Sprintf(`<rect x="%s" y="%s" width="%s" height="96" rx="8" fill="#f9f9f9" stroke="#d6d6d6" filter="url(#shadow)"/>`, num(x), num(y), num(w)) +
		fmt.Sprintf(`<rect x="%s" y="%s" width="13" height="13" rx="2.5" fill="#2671be"/>`, num(x+14), num(y+12)) +
		fmt.Sprintf(`<path d="M%s,%sl3,3l-3,3" fill="none" stroke="#fff" stroke-width="1.4"/>`, num(x+17), num(y+15.5)) +
		wline(x+34, y+11.5, app, 10.5, "#5f5f5f", false, "", nil) +
		wline(x+14, y+32.5, title, 12.5, inkColor, true, "", nil) +
		wline(x+14, y+52, body0, 12, "#333333", false, "", nil) +
		wline(x+14, y+70, body1, 12, "#333333", false, "", nil)
}

func editorWindow(x, y, w, h float64) string {
	ratios := [3]float64{0.72, 0.54, 0.86}
	n := int(math.Floor((h - 70) / 16))
	var bars strings.Builder
	for i := range n {
		fmt.Fprintf(&bars,
			`<rect x="%s" y="%s" width="%s" height="7" rx="3.5" fill="#fff" fill-opacity=".08"/>`,
			num(x+14), num(y+54+16*float64(i)), num((w-28)*ratios[i%3]),
		)
	}
	return fmt.Sprintf(`<rect x="%s" y="%s" width="%s" height="%s" rx="8" fill="#262b31" stroke="#3c444c" filter="url(#shadow)"/>`, num(x), num(y), num(w), num(h)) +
		fmt.Sprintf(`<path d="M%s,%sV%sa8,8 0 0 1 8,-8H%sa8,8 0 0 1 8,8V%sZ" fill="#31373e"/>`, num(x), num(y+30), num(y+8), num(x+w-8), num(y+30)) +
		fmt.Sprintf(`<line x1="%s" y1="%s" x2="%s" y2="%s" stroke="#3c444c"/>`, num(x), num(y+40), num(x+w), num(y+40)) +
		bars.String()
}

func relayCall(lang string) relayCallInfo {
	return relayCallInfo{
		time:      exampleDay + " 10:42:07",
		pid:       "4242",
		reason:    relayReasons[lang]["service"],
		rootName:  "bash.exe",
		rootPID:   "5150",
		rootFrame: `bash -c -l "…"`,
		rootCmd:   `ssh deploy@web-02 "systemctl status app"`,
		client:    "ssh.exe",
		clientPID: "5236",
		command:   relayCalls["deploy"].command,
		dest:      relayCalls["deploy"].dest,
		user:      "deploy",
	}
}

func sceneRelay(lang string) string {
	tx := sceneTexts[lang]
	r := relayTexts[lang]
	d := 33.0
	c := newCanvas(screenH+captionH, d, fptr(24.4))
	c.css = append(c.css, ".tl{transform-box:fill-box;transform-origin:0 50%}")
	m := c.m
	parts := []string{
		desk(0, 0, relayW, relayH, 0),
		editorWindow(64, 48, 540, 490),
		taskbar(relayH-taskbarH, taskbarH, "10:42", relayW),
	}
	events := []toastEvent{
		{ms: 300, call: "pwsh", answer: "a1", texts: toastTexts(lang, "pwsh", "")},
	}
	for i := range 8 {
		events = append(events, toastEvent{
			ms:     6000 + 300*i,
			call:   "ansible",
			answer: "a2",
			texts:  toastTexts(lang, "ansible", fmt.Sprintf("web-%02d", i+1)),
		})
	}
	for _, item := range []struct {
		t int
		k string
	}{
		{13200, "c1"},
		{14000, "c2"},
		{14800, "c3"},
		{16000, "c4"},
		{16400, "c5"},
	} {
		events = append(events, toastEvent{
			ms:     item.t,
			call:   item.k,
			answer: "a-" + item.k,
			texts:  toastTexts(lang, item.k, ""),
		})
	}
	events = append(events, toastEvent{ms: 23400, call: "pwsh2", answer: "a1", texts: toastTexts(lang, "pwsh", "")})
	for _, t := range []int{26700, 27100, 27500} {
		events = append(events, toastEvent{ms: t, call: "deploy", answer: "a-deploy", texts: toastTexts(lang, "deploy", "")})
	}

	tOpen, tNotify, tPress, tClose := 22.8, 22.9, 25.5, 26.1
	call := relayCall(lang)
	win, winH, allow := relayWindow(c, relayW-winRight-winW, winTop, lang, call, tOpen, tClose, tPress)
	if winTop+winH > relayH-taskbarH {
		panic(fmt.Sprintf("relay window (%.1f) exceeds 16:9 desktop work area", winH))
	}
	noteTop := relayH - taskbarH - 12 - noteH
	parts = append(parts, gTag(m.at(tOpen, fptr(tClose), 0.3, "opacity:0;transform:translateY(-8px)", "opacity:1;transform:translateY(0)", ""), win))
	note := notification(
		relayW-12-noteW,
		noteTop,
		noteW,
		lang,
		[3]string{
			r.title,
			strings.ReplaceAll(notifyTexts[lang].toastReason, "{0}", call.reason),
			"Claude Code · " + call.command,
		},
	)
	parts = append(parts, gTag(m.at(tNotify, fptr(tClose), 0.3, "opacity:0;transform:translateX(24px)", "opacity:1;transform:translateX(0)", ""), note))

	cards, pushed := simulateToasts(events, int(math.RoundToEven(d*1000)))
	for _, card := range cards {
		parts = append(parts, toastCard(c, card))
	}
	parts = append(parts, moreTag(c, moreSteps(pushed)))

	restPt := point{x: 480, y: relayH - taskbarH - 24}
	parts = append(parts,
		mouse(m, restPt, []mouseMove{
			{t0: 24.6, t1: 25.3, to: allow},
			{t0: 25.9, t1: 26.6, to: restPt},
		}, nil),
		ripple(m, allow, tPress),
	)
	stepTimes := []float64{0.0, 5.6, 13.0, 15.8, 18.4, 22.4}
	steps := make([]captionStep, len(stepTimes))
	for i, st := range stepTimes {
		steps[i] = captionStep{start: st, text: tx.relaySteps[i]}
	}
	c.add(
		desktop(c, relayW, relayH, parts...),
		captions(c, screenH, captionH, steps),
	)
	return c.render(tx.relayTitle, tx.relayDesc)
}
