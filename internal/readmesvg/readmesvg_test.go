package readmesvg

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func repoRoot(t *testing.T) string {
	t.Helper()
	wd, err := os.Getwd()
	if err != nil {
		t.Fatalf("getwd: %v", err)
	}
	root, err := FindRepoRoot(wd)
	if err != nil {
		t.Fatalf("FindRepoRoot: %v", err)
	}
	return root
}

func TestBuildMatchesCommittedSVGs(t *testing.T) {
	root := repoRoot(t)
	files := Build()
	if len(files) != 12 {
		t.Fatalf("expected 12 SVGs, got %d", len(files))
	}
	for _, f := range files {
		full := filepath.Join(root, filepath.FromSlash(f.RelPath))
		got, err := os.ReadFile(full)
		if err != nil {
			t.Fatalf("read %s: %v", f.RelPath, err)
		}
		if string(got) != f.Content {
			t.Errorf("%s differs from Build() output (committed=%d bytes, generated=%d bytes)",
				f.RelPath, len(got), len(f.Content))
		}
	}
}

func TestCheckPassesOnRepo(t *testing.T) {
	root := repoRoot(t)
	problems, count := Check(root)
	if count != 12 {
		t.Fatalf("expected 12 SVGs, got %d", count)
	}
	if len(problems) > 0 {
		t.Fatalf("Check(%s) returned problems:\n%s", root, strings.Join(problems, "\n"))
	}
}

func copyRepoSourcesForTest(t *testing.T, srcRoot, dstRoot string) {
	t.Helper()
	paths := []string{themeRustPath, relayHTMLPath}
	for _, s := range rustSources() {
		paths = append(paths, s.rel)
	}
	for _, rel := range paths {
		data, err := os.ReadFile(filepath.Join(srcRoot, filepath.FromSlash(rel)))
		if err != nil {
			t.Fatalf("read %s: %v", rel, err)
		}
		dst := filepath.Join(dstRoot, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
			t.Fatalf("mkdir %s: %v", dst, err)
		}
		if err := os.WriteFile(dst, data, 0o644); err != nil {
			t.Fatalf("write %s: %v", dst, err)
		}
	}
}

func TestWriteAndCheckRoundTripAndErrorCases(t *testing.T) {
	srcRoot := repoRoot(t)
	tmp := t.TempDir()
	copyRepoSourcesForTest(t, srcRoot, tmp)

	// Before writing SVGs, Check should report all 12 missing.
	problems, _ := Check(tmp)
	if len(problems) != 12 {
		t.Fatalf("expected 12 missing SVG problems, got %d: %v", len(problems), problems)
	}

	warnings, files, err := Write(tmp)
	if err != nil {
		t.Fatalf("Write: %v", err)
	}
	if len(warnings) != 0 {
		t.Fatalf("unexpected warnings: %v", warnings)
	}
	if len(files) != 12 {
		t.Fatalf("expected 12 written files, got %d", len(files))
	}

	// After Write, Check should succeed cleanly.
	problems, count := Check(tmp)
	if count != 12 || len(problems) != 0 {
		t.Fatalf("expected clean check after Write, got count=%d problems=%v", count, problems)
	}

	// Mutate one SVG and confirm Check catches the diff.
	svgPath := filepath.Join(tmp, filepath.FromSlash(files[0].RelPath))
	if writeErr := os.WriteFile(svgPath, []byte(files[0].Content+" "), 0o644); writeErr != nil {
		t.Fatalf("mutate svg: %v", writeErr)
	}
	problems, _ = Check(tmp)
	if len(problems) != 1 || !strings.Contains(problems[0], "differs from the tool's output") {
		t.Fatalf("expected single diff problem, got %v", problems)
	}

	// Restore SVG and mutate theme.rs to confirm BLUE_DARK color check catches drift.
	if writeErr := os.WriteFile(svgPath, []byte(files[0].Content), 0o644); writeErr != nil {
		t.Fatalf("restore svg: %v", writeErr)
	}
	themePath := filepath.Join(tmp, filepath.FromSlash(themeRustPath))
	themeBytes, readErr := os.ReadFile(themePath)
	if readErr != nil {
		t.Fatalf("read theme: %v", readErr)
	}
	mutatedTheme := strings.Replace(string(themeBytes), "0x0f1a2b", "0x111111", 1)
	if writeErr := os.WriteFile(themePath, []byte(mutatedTheme), 0o644); writeErr != nil {
		t.Fatalf("write mutated theme: %v", writeErr)
	}
	problems, _ = Check(tmp)
	if len(problems) == 0 || !strings.Contains(problems[0], "BLUE_DARK no longer has") {
		t.Fatalf("expected BLUE_DARK drift problem, got %v", problems)
	}

	// Remove relay-screens.html and confirm missing HTML is reported.
	if rmErr := os.Remove(filepath.Join(tmp, filepath.FromSlash(relayHTMLPath))); rmErr != nil {
		t.Fatalf("remove html: %v", rmErr)
	}
	problems = CheckSources(tmp)
	foundMissingHTML := false
	for _, p := range problems {
		if strings.Contains(p, relayHTMLPath+" is missing") {
			foundMissingHTML = true
			break
		}
	}
	if !foundMissingHTML {
		t.Fatalf("expected missing HTML problem, got %v", problems)
	}
}

func TestHelpersEdgeCases(t *testing.T) {
	if got := num(-0.001); got != "0" {
		t.Errorf("num(-0.001) = %q, want 0", got)
	}
	if got := num(12.50); got != "12.5" {
		t.Errorf("num(12.50) = %q, want 12.5", got)
	}
	if got := num(12.00); got != "12" {
		t.Errorf("num(12.00) = %q, want 12", got)
	}

	// cols: ASCII=1, CJK=2, control char=0
	if got := cols("ab\x00日本語"); got != 8 {
		t.Errorf("cols = %d, want 8", got)
	}
	if got := clip("あいうえお", 3); got != "あいう…" {
		t.Errorf("clip = %q, want あいう…", got)
	}

	plain, tones := unmark("a⟦bc⟧d⟪e⟫f⟦unclosed")
	if plain != "abcdef⟦unclosed" {
		t.Errorf("unmark plain = %q", plain)
	}
	if len(tones) != len([]rune(plain)) || tones[1] != "accent" || tones[4] != "caution" || tones[6] != "" {
		t.Errorf("unexpected tones: %v", tones)
	}

	if got := programName(`"C:\Program Files\Git\bin\git.exe" push origin main`); got != "git push" {
		t.Errorf("programName = %q, want git push", got)
	}
	if got := glowValue(-1); got != 0 {
		t.Errorf("glowValue(-1) = %v, want 0", got)
	}
	if got := glowValue(float64(bumpMS) / 4); got != 1 {
		t.Errorf("glowValue(peak) = %v, want 1", got)
	}
	if got := glowValue(float64(bumpMS)); got != 0 {
		t.Errorf("glowValue(end) = %v, want 0", got)
	}
}
