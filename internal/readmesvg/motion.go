package readmesvg

import (
	"fmt"
	"math"
	"strings"
)

type kfStop struct {
	t      float64
	v      string
	timing string
}

type trackChange struct {
	t float64
	v string
}

type timeSpan struct {
	start  float64
	end    float64
	hasEnd bool
}

type easeSpec struct {
	dur    float64
	timing string
	set    bool
}

type motion struct {
	d     float64
	rest  float64
	rules []string
	names map[string]string
}

func newMotion(duration float64, rest *float64) *motion {
	r := duration
	if rest != nil {
		r = *rest
	}
	return &motion{
		d:     duration,
		rest:  r,
		names: make(map[string]string),
	}
}

func (m *motion) still(merged []kfStop) string {
	for i := 0; i+1 < len(merged); i++ {
		s0 := merged[i]
		s1 := merged[i+1]
		if s0.t <= m.rest && m.rest < s1.t {
			if s0.timing != stepTiming {
				panic(fmt.Sprintf("the rest time %g s falls in a transition (%s to %s s)", m.rest, num(s0.t), num(s1.t)))
			}
			return s0.v
		}
	}
	return merged[len(merged)-1].v
}

func (m *motion) keyframes(stops []kfStop, cls string) string {
	var merged []kfStop
	for _, st := range stops {
		t := math.Min(math.Max(st.t, 0.0), m.d)
		if len(merged) > 0 && math.Abs(merged[len(merged)-1].t-t) < 1e-9 {
			merged[len(merged)-1] = kfStop{t: t, v: st.v, timing: st.timing}
		} else {
			merged = append(merged, kfStop{t: t, v: st.v, timing: st.timing})
		}
	}
	if merged[len(merged)-1].t < m.d-1e-9 {
		merged = append(merged, kfStop{t: m.d, v: merged[len(merged)-1].v, timing: ""})
	}
	var b strings.Builder
	for _, st := range merged {
		b.WriteString(num(st.t / m.d * 100))
		b.WriteString("%{")
		b.WriteString(st.v)
		if st.timing != "" {
			b.WriteString(";animation-timing-function:")
			b.WriteString(st.timing)
		}
		b.WriteString("}")
	}
	body := b.String()
	name, ok := m.names[body]
	if !ok {
		name = fmt.Sprintf("k%d", len(m.names)+1)
		m.names[body] = name
		m.rules = append(m.rules, fmt.Sprintf("@keyframes %s{%s}", name, body))
		m.rules = append(m.rules, fmt.Sprintf(".%s{%s;animation:%s %ss infinite}", name, m.still(merged), name, num(m.d)))
	}
	fullCls := strings.TrimSpace(cls + " " + name)
	return fmt.Sprintf(` class="%s"`, fullCls)
}

func (m *motion) track(changes []trackChange, ease easeSpec, cls string) string {
	allSame := true
	for _, ch := range changes {
		if ch.v != changes[0].v {
			allSame = false
			break
		}
	}
	if allSame {
		c := ""
		if cls != "" {
			c = fmt.Sprintf(` class="%s"`, cls)
		}
		return fmt.Sprintf(`%s style="%s"`, c, changes[0].v)
	}
	stops := []kfStop{{t: 0.0, v: changes[0].v, timing: stepTiming}}
	prev := changes[0].v
	for _, ch := range changes[1:] {
		if ease.set {
			stops = append(stops, kfStop{t: ch.t, v: prev, timing: ease.timing})
			stops = append(stops, kfStop{t: ch.t + ease.dur, v: ch.v, timing: stepTiming})
		} else {
			stops = append(stops, kfStop{t: ch.t, v: ch.v, timing: stepTiming})
		}
		prev = ch.v
	}
	return m.keyframes(stops, cls)
}

func (m *motion) shown(spans []timeSpan, fade float64, hidden, shown, cls string) string {
	changes := []trackChange{{t: 0.0, v: hidden}}
	for _, sp := range spans {
		changes = append(changes, trackChange{t: sp.start, v: shown})
		if sp.hasEnd {
			changes = append(changes, trackChange{t: sp.end, v: hidden})
		}
	}
	if len(changes) > 1 && changes[1].t <= 0 {
		changes = changes[1:]
		changes[0] = trackChange{t: 0.0, v: shown}
	}
	var ease easeSpec
	if fade != 0 {
		ease = easeSpec{dur: fade, timing: "ease-out", set: true}
	}
	return m.track(changes, ease, cls)
}

func (m *motion) at(start float64, end *float64, fade float64, hidden, shown, cls string) string {
	sp := timeSpan{start: start}
	if end != nil {
		sp.end = *end
		sp.hasEnd = true
	}
	return m.shown([]timeSpan{sp}, fade, hidden, shown, cls)
}

func (m *motion) atDefault(start float64, end *float64, fade float64) string {
	return m.at(start, end, fade, hiddenDecl, shownDecl, "")
}

func (m *motion) pulse(at, length float64, on, off string) string {
	return m.keyframes([]kfStop{
		{t: 0.0, v: off, timing: stepTiming},
		{t: at, v: on, timing: stepTiming},
		{t: at + length, v: off, timing: stepTiming},
	}, "")
}

func (m *motion) band(start float64, end *float64, peak string) string {
	changes := []trackChange{
		{t: 0.0, v: hiddenDecl},
		{t: start, v: peak},
	}
	if end != nil {
		changes = append(changes, trackChange{t: *end, v: hiddenDecl})
	}
	return m.track(changes, easeSpec{dur: 0.25, timing: "ease", set: true}, "")
}

func fptr(v float64) *float64 {
	return &v
}

type canvas struct {
	w    int
	h    float64
	m    *motion
	defs []string
	body []string
	css  []string
}

func newCanvas(h, duration float64, rest *float64) *canvas {
	return &canvas{
		w: canvasW,
		h: h,
		m: newMotion(duration, rest),
	}
}

func (c *canvas) add(parts ...string) {
	for _, p := range parts {
		if p != "" {
			c.body = append(c.body, p)
		}
	}
}

func (c *canvas) clip(x, y, w, h, rx float64) string {
	cid := fmt.Sprintf("c%d", len(c.defs)+1)
	r := ""
	if rx != 0 {
		r = fmt.Sprintf(` rx="%s"`, num(rx))
	}
	c.defs = append(c.defs, fmt.Sprintf(
		`<clipPath id="%s"><rect x="%s" y="%s" width="%s" height="%s"%s/></clipPath>`,
		cid, num(x), num(y), num(w), num(h), r,
	))
	return cid
}

func (c *canvas) render(title, desc string) string {
	cssLines := make([]string, 0, 6+len(c.css)+len(c.m.rules))
	cssLines = append(cssLines,
		fmt.Sprintf("text{font-family:%s}", uiFont),
		fmt.Sprintf(".m{font-family:%s}", monoFont),
		".b{font-weight:700}",
		".tb{transform-box:fill-box;transform-origin:50% 50%}",
		".blink{animation:blink 1s step-end infinite}@keyframes blink{50%{opacity:0}}",
	)
	cssLines = append(cssLines, c.css...)
	cssLines = append(cssLines, c.m.rules...)
	cssLines = append(cssLines, "@media (prefers-reduced-motion:reduce){*{animation:none!important}}")
	css := strings.Join(cssLines, "\n")

	defs := `<linearGradient id="desk" x1="0" y1="0" x2="1" y2="1">` +
		`<stop offset="0" stop-color="#4c6a8c"/><stop offset="1" stop-color="#93b2cf"/></linearGradient>` +
		`<filter id="shadow" x="-10%" y="-10%" width="120%" height="140%">` +
		`<feDropShadow dx="0" dy="4" stdDeviation="6" flood-color="#000" flood-opacity=".3"/></filter>` +
		fmt.Sprintf(`<clipPath id="canvas"><rect width="%d" height="%s" rx="10"/></clipPath>`, c.w, num(c.h)) +
		strings.Join(c.defs, "")

	return fmt.Sprintf(
		`<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%s" viewBox="0 0 %d %s" role="img" aria-labelledby="title desc">`+"\n"+
			"%s\n"+
			`<title id="title">%s</title>`+"\n"+
			`<desc id="desc">%s</desc>`+"\n"+
			"<style>\n%s\n</style>\n"+
			"<defs>%s</defs>\n"+
			`<g clip-path="url(#canvas)">`+"\n%s\n</g>\n</svg>\n",
		c.w, num(c.h), c.w, num(c.h),
		generatedComment,
		esc(title),
		esc(desc),
		css,
		defs,
		strings.Join(c.body, "\n"),
	)
}

type term struct {
	c           *canvas
	x           float64
	y           float64
	w           float64
	h           float64
	size        float64
	bar         int
	cw          float64
	x0          float64
	frame       string
	contentClip string
}

func newTerm(c *canvas, x, y, w, h float64, title string, size float64, small bool) *term {
	bar := 30
	x0Off := 14.0
	tabW := 152.0
	titleYOff := 9.0
	titleSize := 12.0
	if small {
		bar = 24
		x0Off = 12.0
		tabW = 172.0
		titleYOff = 7.0
		titleSize = 11.0
	}
	t := &term{
		c:    c,
		x:    x,
		y:    y,
		w:    w,
		h:    h,
		size: size,
		bar:  bar,
		cw:   size * advance,
		x0:   x + x0Off,
	}
	cid := c.clip(x, y, w, h, 8)
	r := 6.0
	tx := x + 8
	tt := y + 5
	yb := y + float64(bar)
	tab := fmt.Sprintf(
		`<path d="M%s,%sV%sa6,6 0 0 1 6,-6H%sa6,6 0 0 1 6,6V%sZ" fill="%s"/>`,
		num(tx), num(yb), num(tt+r), num(tx+tabW-r), num(yb), termBG,
	)
	bx := x + w
	cy := y + float64(bar)/2 + 2
	buttons := fmt.Sprintf(
		`<g stroke="#9a9a9a" stroke-width="1" fill="none">`+
			`<line x1="%s" y1="%s" x2="%s" y2="%s"/>`+
			`<rect x="%s" y="%s" width="8" height="8"/>`+
			`<path d="M%s,%sl8,8M%s,%sl-8,8"/></g>`,
		num(bx-78), num(cy), num(bx-70), num(cy),
		num(bx-49.5), num(cy-4.5),
		num(bx-22), num(cy-4), num(bx-14), num(cy-4),
	)
	t.frame = fmt.Sprintf(
		`<rect x="%s" y="%s" width="%s" height="%s" rx="8" fill="%s" filter="url(#shadow)"/>`+
			`<g clip-path="url(#%s)"><rect x="%s" y="%s" width="%s" height="%d" fill="%s"/>%s%s%s</g>`+
			`<rect x="%s" y="%s" width="%s" height="%s" rx="7.5" fill="none" stroke="#3a3a3a"/>`,
		num(x), num(y), num(w), num(h), termBG,
		cid, num(x), num(y), num(w), bar, termBar, tab,
		svgText(tx+12, yb-titleYOff, title, titleSize, "#e6e6e6", false, ""),
		buttons,
		num(x+0.5), num(y+0.5), num(w-1), num(h-1),
	)
	t.contentClip = c.clip(x+1, yb, w-2, h-float64(bar)-1, 0)
	return t
}

func (t *term) col(n float64) float64 {
	return t.x0 + n*t.cw
}

func (t *term) content(parts ...string) string {
	return fmt.Sprintf(`<g clip-path="url(#%s)">%s</g>`, t.contentClip, strings.Join(parts, ""))
}

func (t *term) line(y float64, parts []textRun, col float64) string {
	return runs(t.col(col), y, parts, t.size)
}

func (t *term) prompt(y float64, command string) string {
	parts := []textRun{
		{s: promptPath, fill: termPath},
		{s: "$ ", fill: termFG},
	}
	if command != "" {
		parts = append(parts, textRun{s: command, fill: termFG})
	}
	return t.line(y, parts, 0)
}

func (t *term) caret(y, col float64) string {
	return fmt.Sprintf(
		`<rect class="blink" x="%s" y="%s" width="%s" height="%s" fill="%s"/>`,
		num(t.col(col)), num(y-t.size*0.86), num(t.cw), num(t.size*1.1), termFG,
	)
}

func (t *term) band(y, col, ncols float64, attr string) string {
	return fmt.Sprintf(
		`<rect x="%s" y="%s" width="%s" height="%s" rx="3" fill="%s" fill-opacity=".26"%s/>`,
		num(t.col(col)-4), num(y-t.size*1.02), num(ncols*t.cw+8), num(t.size*1.42), bandColor, attr,
	)
}

func hiddenValue(t *term, y, col float64, n int) string {
	r := t.size * 0.22
	var b strings.Builder
	for i := range n {
		fmt.Fprintf(&b, `<circle cx="%s" cy="%s" r="%s" fill="%s"/>`,
			num(t.col(col+float64(i)+0.5)), num(y-t.size*0.33), num(r), termFG)
	}
	return b.String()
}

func toolDot(t *term, y float64, colorAttr string) string {
	return fmt.Sprintf(`<circle cx="%s" cy="%s" r="%s"%s/>`,
		num(t.col(0.5)), num(y-t.size*0.34), num(t.size*0.29), colorAttr)
}

func resultHook(t *term, y float64) string {
	x := t.col(2.3)
	return fmt.Sprintf(`<path d="M%s,%sV%sH%s" fill="none" stroke="%s" stroke-width="1.2"/>`,
		num(x), num(y-t.size*1.0), num(y-t.size*0.33), num(x+t.cw*1.4), termDim)
}

const (
	arrowPath = `<path d="M0,0V18L5,13L8.5,21L11.5,19.8L8,12H15Z" fill="#fff" stroke="#000" stroke-width="1.4" stroke-linejoin="round"/>`
	handPath  = `<path d="M-1.8,13.4V1.8A1.8,1.8 0 0 1 1.8,1.8V8.6A1.6,1.6 0 0 1 5,8.6V9.6A1.6,1.6 0 0 1 8.2,9.6V11` +
		`A1.4,1.4 0 0 1 11,11V15.6C11,18.6 9.6,21 7,21H2.6C1,21 0,20.2 -0.8,19L-5,13.9A1.3,1.3 0 0 1 -3.2,12.2Z` +
		`M1.8,8.6V11.6M5,9.6V12M8.2,11V12.6" fill="#fff" stroke="#000" stroke-width="1.2" stroke-linejoin="round"/>`
)

type point struct {
	x float64
	y float64
}

type mouseMove struct {
	t0 float64
	t1 float64
	to point
}

func mouse(m *motion, start point, moves []mouseMove, hand []timeSpan) string {
	base := start
	for _, mv := range moves {
		if mv.t1 <= m.rest {
			base = mv.to
		}
	}
	shift := func(p point) string {
		return fmt.Sprintf("transform:translate(%spx,%spx)", num(p.x-base.x), num(p.y-base.y))
	}
	pos := start
	stops := []kfStop{{t: 0.0, v: shift(pos), timing: stepTiming}}
	for _, mv := range moves {
		stops = append(stops, kfStop{t: mv.t0, v: shift(pos), timing: moveTiming})
		stops = append(stops, kfStop{t: mv.t1, v: shift(mv.to), timing: stepTiming})
		pos = mv.to
	}
	shape := arrowPath
	if len(hand) > 0 {
		shape = gTag(m.shown(hand, 0, shownDecl, hiddenDecl, ""), arrowPath) +
			gTag(m.shown(hand, 0, hiddenDecl, shownDecl, ""), handPath)
	}
	return fmt.Sprintf(`<g transform="translate(%s,%s)">%s</g>`, num(base.x), num(base.y), gTag(m.keyframes(stops, ""), shape))
}

func ripple(m *motion, at point, t float64) string {
	attr := m.keyframes([]kfStop{
		{t: 0.0, v: "opacity:0;transform:scale(.45)", timing: stepTiming},
		{t: t, v: "opacity:.95;transform:scale(.45)", timing: "ease-out"},
		{t: t + 0.45, v: "opacity:0;transform:scale(2.6)", timing: stepTiming},
	}, "tb")
	return fmt.Sprintf(`<circle cx="%s" cy="%s" r="9" fill="none" stroke="%s" stroke-width="2.5"%s/>`,
		num(at.x), num(at.y), approveCl, attr)
}

type captionStep struct {
	start float64
	text  string
}

func captions(c *canvas, y, h float64, steps []captionStep) string {
	var b strings.Builder
	fmt.Fprintf(&b, `<rect y="%s" width="%d" height="%s" fill="#111827"/>`, num(y), c.w, num(h))
	mid := y + h/2
	for i, st := range steps {
		var end *float64
		if i+1 < len(steps) {
			end = fptr(steps[i+1].start)
		}
		b.WriteString(gTag(
			c.m.atDefault(st.start, end, 0.2),
			fmt.Sprintf(`<circle cx="28" cy="%s" r="11" fill="#fbbf24"/>`, num(mid)),
			svgText(28, mid+4.5, fmt.Sprintf("%d", i+1), 12.5, "#111827", true, "middle"),
			svgText(48, mid+5, st.text, 14, "#f9fafb", false, ""),
		))
	}
	return b.String()
}

func desktop(c *canvas, w, h float64, parts ...string) string {
	scale := float64(canvasW) / w
	cid := c.clip(0, 0, w, h, 0)
	return fmt.Sprintf(`<g transform="scale(%.8f)"><g clip-path="url(#%s)">%s</g></g>`, scale, cid, strings.Join(parts, ""))
}

func taskbar(y, h float64, clock string, w float64) string {
	var icons strings.Builder
	for i := range 5 {
		fmt.Fprintf(&icons,
			`<rect x="%s" y="%s" width="18" height="18" rx="4" fill="#fff" fill-opacity=".55"/>`,
			num(w/2-61+float64(i)*26), num(y+(h-18)/2),
		)
	}
	return fmt.Sprintf(`<rect y="%s" width="%s" height="%s" fill="#141820" fill-opacity=".82"/>`, num(y), num(w), num(h)) +
		icons.String() +
		svgText(w-14, y+h/2+4.5, clock, 12, "#ffffff", false, "end")
}

func desk(x, y, w, h, rx float64) string {
	r := ""
	if rx != 0 {
		r = fmt.Sprintf(` rx="%s"`, num(rx))
	}
	return fmt.Sprintf(`<rect x="%s" y="%s" width="%s" height="%s"%s fill="url(#desk)"/>`, num(x), num(y), num(w), num(h), r)
}
