package releasenotes

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/pollenjp/op-reason/internal/repover"
)

const wantChangesFixture = `## Changes

- **One.** A first item, wrapped over two lines.
- Two
  - nested, wrapped too
- Three

A paragraph, wrapped over lines.

### Below

> a quote
> of two lines

| a | b |
| --- | --- |

` + "```text\ncode stays\n  as it is\n```" + `

## Assets
`

func writeFixtureRepo(t *testing.T, rootVer, winVer, entryVer string) string {
	t.Helper()
	dir := t.TempDir()
	for _, sub := range []string{filepath.Join("crates", "op-reason-win"), "windows"} {
		if err := os.MkdirAll(filepath.Join(dir, sub), 0o755); err != nil {
			t.Fatal(err)
		}
	}

	rootCargo := `[workspace]
members = ["a"]

[package]
version = "9.9.9"

[workspace.package]
version = "` + rootVer + `"
edition = "2024"

[workspace.dependencies]
serde = { version = "1.0" }
`
	if err := os.WriteFile(filepath.Join(dir, "Cargo.toml"), []byte(rootCargo), 0o644); err != nil {
		t.Fatal(err)
	}

	winCargo := "[workspace.package]\nversion = \"" + winVer + "\"\n"
	if err := os.WriteFile(filepath.Join(dir, "crates", "op-reason-win", "Cargo.toml"), []byte(winCargo), 0o644); err != nil {
		t.Fatal(err)
	}

	entryPS1 := "\xef\xbb\xbf# The PowerShell entry\n$ProgressPreference = 'SilentlyContinue'\n$script:Version = '" + entryVer + "'\n"
	if err := os.WriteFile(filepath.Join(dir, "windows", "op-reason.ps1"), []byte(entryPS1), 0o644); err != nil {
		t.Fatal(err)
	}

	changelog := `# Changelog

## Unreleased

- next

## 1.2.3 — 2027-01-01


- **One.** A first item, wrapped
  over two lines.
- Two
  - nested, wrapped
    too
- Three

A paragraph, wrapped
over lines.

### Below

> a quote
> of two lines

| a | b |
| --- | --- |

` + "```text\ncode stays\n  as it is\n```" + `


## 1.2.2 — 2026-12-01

- old
`
	if err := os.WriteFile(filepath.Join(dir, "CHANGELOG.md"), []byte(changelog), 0o644); err != nil {
		t.Fatal(err)
	}
	return dir
}

func TestGenerateNotes(t *testing.T) {
	dir := writeFixtureRepo(t, "1.2.3", "1.2.3", "1.2.3")
	out, err := Generate(Options{Root: dir})
	if err != nil {
		t.Fatalf("Generate() error = %v", err)
	}
	if !strings.HasPrefix(out, wantChangesFixture) {
		t.Fatalf("output prefix mismatch.\ngot:\n%s\nwant prefix:\n%s", out, wantChangesFixture)
	}
	assets := strings.TrimPrefix(out, wantChangesFixture)
	nonEmpty := 0
	for line := range strings.SplitSeq(assets, "\n") {
		if line != "" {
			nonEmpty++
		}
	}
	if nonEmpty != 1 {
		t.Fatalf("expected 1 non-empty line in Assets, got %d:\n%s", nonEmpty, assets)
	}
	for _, needle := range []string{
		"`op-reason-<arch>-linux` is the WSL executable.",
		"`op-reason-windows.msi`",
		"`op-reason-windows.zip`",
		"`.sha256` file.",
	} {
		if !strings.Contains(assets, needle) {
			t.Fatalf("assets missing %q:\n%s", needle, assets)
		}
	}
	for _, forbidden := range []string{"- next", "- old", "Unreleased", "1.2.2"} {
		if strings.Contains(out, forbidden) {
			t.Fatalf("output must not contain %q:\n%s", forbidden, out)
		}
	}
}

func TestGenerateTags(t *testing.T) {
	dir := writeFixtureRepo(t, "1.2.3", "1.2.3", "1.2.3")

	for _, tag := range []string{"v1.2.3", "v1.2.3-rc.1", "v1.2.3-beta"} {
		out, err := Generate(Options{Root: dir, Tag: tag, HasTag: true})
		if err != nil {
			t.Fatalf("tag %q failed: %v", tag, err)
		}
		if !strings.HasPrefix(out, wantChangesFixture) {
			t.Fatalf("tag %q output mismatch", tag)
		}
	}

	for _, tag := range []string{"v1.2.4", "v1.2.30", "v1.2", "1.2.3", "v1.2.3-", "x", ""} {
		out, err := Generate(Options{Root: dir, Tag: tag, HasTag: true})
		if err == nil {
			t.Fatalf("tag %q unexpectedly succeeded (out=%q)", tag, out)
		}
		if out != "" {
			t.Fatalf("tag %q produced stdout on failure: %q", tag, out)
		}
		wantErr := "the tag " + tag + " is neither v1.2.3 nor v1.2.3-<pre-release>"
		if !strings.Contains(err.Error(), wantErr) {
			t.Fatalf("tag %q error = %q, want substring %q", tag, err.Error(), wantErr)
		}
	}
}

func TestGenerateVersionMismatches(t *testing.T) {
	t.Run("op-reason-win differs", func(t *testing.T) {
		dir := writeFixtureRepo(t, "1.2.3", "1.2.4", "1.2.3")
		out, err := Generate(Options{Root: dir})
		if err == nil || out != "" {
			t.Fatalf("expected error and empty stdout, got out=%q err=%v", out, err)
		}
		want := "crates/op-reason-win/Cargo.toml has version '1.2.4', Cargo.toml has 1.2.3"
		if !strings.Contains(err.Error(), want) {
			t.Fatalf("err = %q, want %q", err.Error(), want)
		}
	})

	t.Run("powershell entry differs", func(t *testing.T) {
		dir := writeFixtureRepo(t, "1.2.3", "1.2.3", "1.3.0")
		out, err := Generate(Options{Root: dir})
		if err == nil || out != "" {
			t.Fatalf("expected error and empty stdout, got out=%q err=%v", out, err)
		}
		want := "windows/op-reason.ps1 has version '1.3.0', Cargo.toml has 1.2.3"
		if !strings.Contains(err.Error(), want) {
			t.Fatalf("err = %q, want %q", err.Error(), want)
		}
	})

	t.Run("powershell entry differs even with matching tag", func(t *testing.T) {
		dir := writeFixtureRepo(t, "1.2.3", "1.2.3", "1.3.0")
		out, err := Generate(Options{Root: dir, Tag: "v1.2.3", HasTag: true})
		if err == nil || out != "" {
			t.Fatalf("expected error and empty stdout, got out=%q err=%v", out, err)
		}
		want := "windows/op-reason.ps1 has version '1.3.0'"
		if !strings.Contains(err.Error(), want) {
			t.Fatalf("err = %q, want %q", err.Error(), want)
		}
	})

	t.Run("no version in workspace.package", func(t *testing.T) {
		dir := writeFixtureRepo(t, "1.2.3", "1.2.3", "1.2.3")
		cargo := "[workspace]\nmembers = [\"a\"]\n\n[package]\nversion = \"1.2.3\"\n"
		if err := os.WriteFile(filepath.Join(dir, "Cargo.toml"), []byte(cargo), 0o644); err != nil {
			t.Fatal(err)
		}
		out, err := Generate(Options{Root: dir})
		if err == nil || out != "" {
			t.Fatalf("expected error and empty stdout, got out=%q err=%v", out, err)
		}
		want := "Cargo.toml has no version in its [workspace.package] table"
		if !strings.Contains(err.Error(), want) {
			t.Fatalf("err = %q, want %q", err.Error(), want)
		}
	})
}

func TestGenerateChangelogEdgeCases(t *testing.T) {
	t.Run("missing section", func(t *testing.T) {
		dir := writeFixtureRepo(t, "2.0.0", "2.0.0", "2.0.0")
		out, err := Generate(Options{Root: dir})
		if err == nil || out != "" {
			t.Fatalf("expected error and empty stdout, got out=%q err=%v", out, err)
		}
		want := `CHANGELOG.md has no section "## 2.0.0 — <date>", or it is empty`
		if !strings.Contains(err.Error(), want) {
			t.Fatalf("err = %q, want %q", err.Error(), want)
		}
	})

	t.Run("empty section", func(t *testing.T) {
		dir := writeFixtureRepo(t, "1.2.3", "1.2.3", "1.2.3")
		cl := "# Changelog\n\n## 1.2.3 — 2027-01-01\n\n\n## 1.2.2 — 2026-12-01\n\n- old\n"
		if err := os.WriteFile(filepath.Join(dir, "CHANGELOG.md"), []byte(cl), 0o644); err != nil {
			t.Fatal(err)
		}
		out, err := Generate(Options{Root: dir})
		if err == nil || out != "" {
			t.Fatalf("expected error and empty stdout, got out=%q err=%v", out, err)
		}
		want := `CHANGELOG.md has no section "## 1.2.3 — <date>", or it is empty`
		if !strings.Contains(err.Error(), want) {
			t.Fatalf("err = %q, want %q", err.Error(), want)
		}
	})

	t.Run("last section without date", func(t *testing.T) {
		dir := writeFixtureRepo(t, "1.2.3", "1.2.3", "1.2.3")
		cl := "# Changelog\n\n## 1.2.3\n\nThe first\nrelease.\n"
		if err := os.WriteFile(filepath.Join(dir, "CHANGELOG.md"), []byte(cl), 0o644); err != nil {
			t.Fatal(err)
		}
		out, err := Generate(Options{Root: dir, Tag: "v1.2.3", HasTag: true})
		if err != nil {
			t.Fatalf("Generate() error = %v", err)
		}
		wantPrefix := "## Changes\n\nThe first release.\n\n## Assets\n"
		if !strings.HasPrefix(out, wantPrefix) {
			t.Fatalf("output mismatch.\ngot:\n%s\nwant prefix:\n%s", out, wantPrefix)
		}
	})

	t.Run("crlf and ordered list and html", func(t *testing.T) {
		in := "1. first\r\n   line\r\n2) second\r\n* star\r\n+ plus\r\n<details>\r\nsummary\r\n</details>\r\n"
		got := Unwrap(in)
		want := "1. first line\n2) second\n* star\n+ plus\n<details> summary\n</details>\n"
		if got != want {
			t.Fatalf("Unwrap() =\n%q\nwant:\n%q", got, want)
		}
	})
}

func TestGenerateThisRepository(t *testing.T) {
	wd, err := os.Getwd()
	if err != nil {
		t.Fatalf("getwd: %v", err)
	}
	root, err := repover.FindRepoRoot(wd)
	if err != nil {
		t.Fatalf("FindRepoRoot: %v", err)
	}
	out, err := Generate(Options{Root: root})
	if err != nil {
		t.Fatalf("Generate(repo) error = %v", err)
	}
	if !strings.HasPrefix(out, "## Changes\n\n") || !strings.Contains(out, "\n\n## Assets\n\n") {
		t.Fatalf("unexpected release notes for this repository:\n%s", out)
	}
}
