package windist

import (
	"archive/zip"
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"runtime"
	"slices"
	"strings"
	"testing"

	"github.com/pollenjp/op-reason/internal/repover"
)

func writeFakeRepo(t *testing.T, version string) string {
	t.Helper()
	root := t.TempDir()

	winCargoPath := filepath.Join(root, "crates", "op-reason-win", "Cargo.toml")
	if err := os.MkdirAll(filepath.Dir(winCargoPath), 0o755); err != nil {
		t.Fatal(err)
	}
	winCargo := "[workspace.package]\nversion = \"" + version + "\"\n"
	if err := os.WriteFile(winCargoPath, []byte(winCargo), 0o644); err != nil {
		t.Fatal(err)
	}

	allFiles := append(slices.Clone(TopFiles), EntryFiles...)
	for _, rel := range allFiles {
		full := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte("content of "+rel+"\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return root
}

func buildFakeExe(t *testing.T, dir, version string, exitCode int) string {
	t.Helper()
	srcPath := filepath.Join(dir, "fake_op_reason.go")
	src := `package main

import (
	"fmt"
	"os"
	"path/filepath"
)

func main() {
	if filepath.Base(os.Args[0]) != "op-reason.exe" {
		fmt.Fprintf(os.Stderr, "expected argv0 basename op-reason.exe, got %s\n", os.Args[0])
		os.Exit(99)
	}
	if len(os.Args) != 2 || os.Args[1] != "--version" {
		fmt.Fprintf(os.Stderr, "unexpected args: %v\n", os.Args[1:])
		os.Exit(98)
	}
	fmt.Printf("%s\n", ` + `"` + version + `"` + `)
	os.Exit(` + string(rune('0'+exitCode)) + `)
}
`
	if err := os.WriteFile(srcPath, []byte(src), 0o600); err != nil {
		t.Fatal(err)
	}
	binName := "fake-op-reason"
	if runtime.GOOS == "windows" {
		binName += ".exe"
	}
	binPath := filepath.Join(dir, binName)
	cmd := exec.Command("go", "build", "-o", binPath, srcPath)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("go build fake exe: %v\n%s", err, out)
	}
	return binPath
}

func TestBuildWithFakeExe(t *testing.T) {
	root := writeFakeRepo(t, "1.2.3")
	binDir := t.TempDir()
	fakeExe := buildFakeExe(t, binDir, "op-reason 1.2.3", 0)
	outDir := filepath.Join(t.TempDir(), "dist")
	summaryPath := filepath.Join(t.TempDir(), "summary.md")

	res, err := Build(context.Background(), Options{
		Root:            root,
		Exe:             fakeExe,
		Out:             outDir,
		StepSummaryPath: summaryPath,
	})
	if err != nil {
		t.Fatalf("Build() error = %v", err)
	}

	if res.ExeVersion != "op-reason 1.2.3" {
		t.Fatalf("ExeVersion = %q, want %q", res.ExeVersion, "op-reason 1.2.3")
	}

	// Staging directory must be removed after zip creation.
	if _, statErr := os.Stat(filepath.Join(outDir, ArchiveName)); !errors.Is(statErr, os.ErrNotExist) {
		t.Fatalf("staging directory should be removed, stat err = %v", statErr)
	}

	// Verify zip structure and contents.
	zr, err := zip.OpenReader(res.ZipPath)
	if err != nil {
		t.Fatalf("open zip: %v", err)
	}
	defer func() {
		if closeErr := zr.Close(); closeErr != nil {
			t.Errorf("close zip: %v", closeErr)
		}
	}()

	var gotEntries []string
	contents := make(map[string][]byte, len(zr.File))
	for _, f := range zr.File {
		if strings.Contains(f.Name, `\`) {
			t.Fatalf("zip entry contains backslash: %q", f.Name)
		}
		if strings.HasSuffix(f.Name, "/") {
			t.Fatalf("zip must not contain directory entry: %q", f.Name)
		}
		gotEntries = append(gotEntries, f.Name)
		rc, openErr := f.Open()
		if openErr != nil {
			t.Fatalf("open zip entry %s: %v", f.Name, openErr)
		}
		data, readErr := io.ReadAll(rc)
		if closeErr := rc.Close(); closeErr != nil {
			t.Fatalf("close zip entry %s: %v", f.Name, closeErr)
		}
		if readErr != nil {
			t.Fatalf("read zip entry %s: %v", f.Name, readErr)
		}
		contents[f.Name] = data
	}
	slices.Sort(gotEntries)
	wantEntries := ExpectedEntries()
	if !slices.Equal(gotEntries, wantEntries) {
		t.Fatalf("zip entries mismatch.\ngot:  %v\nwant: %v", gotEntries, wantEntries)
	}
	if len(gotEntries) != 11 {
		t.Fatalf("expected 11 zip entries, got %d", len(gotEntries))
	}

	wantExeBytes, err := os.ReadFile(fakeExe)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(contents[ArchiveName+"/op-reason.exe"], wantExeBytes) {
		t.Fatalf("op-reason.exe bytes in zip do not match source exe")
	}
	for _, rel := range TopFiles {
		entry := ArchiveName + "/" + path.Base(rel)
		want := "content of " + rel + "\n"
		if string(contents[entry]) != want {
			t.Fatalf("entry %s = %q, want %q", entry, string(contents[entry]), want)
		}
	}
	for _, rel := range EntryFiles {
		entry := ArchiveName + "/powershell-entry/" + path.Base(rel)
		want := "content of " + rel + "\n"
		if string(contents[entry]) != want {
			t.Fatalf("entry %s = %q, want %q", entry, string(contents[entry]), want)
		}
	}

	// Verify SHA-256 file format (sha256sum format, lowercase hex, two spaces, LF line ending).
	shaRaw, err := os.ReadFile(res.SHA256Path)
	if err != nil {
		t.Fatalf("read sha256 file: %v", err)
	}
	if bytes.Contains(shaRaw, []byte("\r")) {
		t.Fatalf("sha256 file must use LF line ending, got %q", string(shaRaw))
	}
	zipBytes, err := os.ReadFile(res.ZipPath)
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(zipBytes)
	wantHash := hex.EncodeToString(sum[:])
	wantSHAFile := wantHash + "  " + ArchiveName + ".zip\n"
	if string(shaRaw) != wantSHAFile {
		t.Fatalf("sha256 file = %q, want %q", string(shaRaw), wantSHAFile)
	}
	if res.SHA256 != wantHash {
		t.Fatalf("Result.SHA256 = %q, want %q", res.SHA256, wantHash)
	}

	// Verify GITHUB_STEP_SUMMARY output.
	summaryRaw, err := os.ReadFile(summaryPath)
	if err != nil {
		t.Fatalf("read summary: %v", err)
	}
	if !strings.Contains(string(summaryRaw), ArchiveName+".zip SHA-256: "+wantHash) {
		t.Fatalf("summary missing SHA-256 header:\n%s", string(summaryRaw))
	}
	if !strings.Contains(string(summaryRaw), "- `"+ArchiveName+"/powershell-entry/op-reason.ps1`\n") {
		t.Fatalf("summary missing entry list:\n%s", string(summaryRaw))
	}
}

func TestBuildVersionFailures(t *testing.T) {
	root := writeFakeRepo(t, "1.2.3")
	binDir := t.TempDir()

	t.Run("exe exits non-zero", func(t *testing.T) {
		badExe := buildFakeExe(t, binDir, "op-reason 1.2.3", 2)
		_, err := Build(context.Background(), Options{
			Root: root,
			Exe:  badExe,
			Out:  t.TempDir(),
		})
		if err == nil || !strings.Contains(err.Error(), "exited with 2") {
			t.Fatalf("expected exit code 2 error, got %v", err)
		}
	})

	t.Run("exe prints mismatched version", func(t *testing.T) {
		exeFile := filepath.Join(t.TempDir(), "op-reason.exe")
		if err := os.WriteFile(exeFile, []byte("stub"), 0o755); err != nil {
			t.Fatal(err)
		}
		_, err := Build(context.Background(), Options{
			Root: root,
			Exe:  exeFile,
			Out:  t.TempDir(),
			RunExe: func(_ context.Context, _ string, _ ...string) (string, error) {
				return "op-reason 9.9.9\n", nil
			},
		})
		if err == nil || !strings.Contains(err.Error(), `reported "op-reason 9.9.9", expected "op-reason 1.2.3"`) {
			t.Fatalf("expected version mismatch error, got %v", err)
		}
	})

	t.Run("missing version in op-reason-win Cargo.toml", func(t *testing.T) {
		badRoot := writeFakeRepo(t, "1.2.3")
		if err := os.WriteFile(filepath.Join(badRoot, "crates", "op-reason-win", "Cargo.toml"), []byte("[workspace]\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		exeFile := filepath.Join(t.TempDir(), "op-reason.exe")
		if err := os.WriteFile(exeFile, []byte("stub"), 0o755); err != nil {
			t.Fatal(err)
		}
		_, err := Build(context.Background(), Options{
			Root: badRoot,
			Exe:  exeFile,
			Out:  t.TempDir(),
		})
		if err == nil || !strings.Contains(err.Error(), "no version in its [workspace.package] table") {
			t.Fatalf("expected missing version error, got %v", err)
		}
	})
}

func TestBuildInputErrors(t *testing.T) {
	root := writeFakeRepo(t, "1.2.3")
	exeFile := filepath.Join(t.TempDir(), "op-reason.exe")
	if err := os.WriteFile(exeFile, []byte("stub"), 0o755); err != nil {
		t.Fatal(err)
	}

	if _, err := Build(context.Background(), Options{Root: root, Out: t.TempDir()}); err == nil {
		t.Fatal("expected error when Exe is empty")
	}
	if _, err := Build(context.Background(), Options{Root: root, Exe: exeFile}); err == nil {
		t.Fatal("expected error when Out is empty")
	}
	if _, err := Build(context.Background(), Options{Root: root, Exe: filepath.Join(t.TempDir(), "missing.exe"), Out: t.TempDir()}); err == nil {
		t.Fatal("expected error when Exe does not exist")
	}
	if _, err := Build(context.Background(), Options{Root: root, Exe: t.TempDir(), Out: t.TempDir()}); err == nil {
		t.Fatal("expected error when Exe is a directory")
	}

	// Missing source file in repository.
	if err := os.Remove(filepath.Join(root, "LICENSE-MIT")); err != nil {
		t.Fatal(err)
	}
	_, err := Build(context.Background(), Options{
		Root: root,
		Exe:  exeFile,
		Out:  t.TempDir(),
		RunExe: func(_ context.Context, _ string, _ ...string) (string, error) {
			return "op-reason 1.2.3\n", nil
		},
	})
	if err == nil || !strings.Contains(err.Error(), "LICENSE-MIT") {
		t.Fatalf("expected missing LICENSE-MIT error, got %v", err)
	}
}

func TestParityWithMSIAndWXS(t *testing.T) {
	wd, err := os.Getwd()
	if err != nil {
		t.Fatalf("getwd: %v", err)
	}
	root, err := repover.FindRepoRoot(wd)
	if err != nil {
		t.Fatalf("FindRepoRoot: %v", err)
	}

	msiRaw, err := os.ReadFile(filepath.Join(root, ".github", "scripts", "windows-msi.ps1"))
	if err != nil {
		t.Fatalf("read windows-msi.ps1: %v", err)
	}
	msiText := string(msiRaw)
	msiTop := extractPSList(t, msiText, "top")
	msiEntry := extractPSList(t, msiText, "entry")
	if !slices.Equal(TopFiles, msiTop) {
		t.Fatalf("TopFiles mismatch with windows-msi.ps1: go=%v msi=%v", TopFiles, msiTop)
	}
	if !slices.Equal(EntryFiles, msiEntry) {
		t.Fatalf("EntryFiles mismatch with windows-msi.ps1: go=%v msi=%v", EntryFiles, msiEntry)
	}

	wxsRaw, err := os.ReadFile(filepath.Join(root, "installer", "windows", "op-reason.wxs"))
	if err != nil {
		t.Fatalf("read op-reason.wxs: %v", err)
	}
	reWxs := regexp.MustCompile(`Source="\$\(var\.StageDir\)\\([^"]+)"`)
	matches := reWxs.FindAllStringSubmatch(string(wxsRaw), -1)
	var wxsEntries []string
	for _, m := range matches {
		wxsEntries = append(wxsEntries, ArchiveName+"/"+strings.ReplaceAll(m[1], `\`, "/"))
	}
	slices.Sort(wxsEntries)
	if !slices.Equal(ExpectedEntries(), wxsEntries) {
		t.Fatalf("ExpectedEntries mismatch with op-reason.wxs:\nzip=%v\nwxs=%v", ExpectedEntries(), wxsEntries)
	}
}

func extractPSList(t *testing.T, text, varName string) []string {
	t.Helper()
	reAssign := regexp.MustCompile(`(?m)^\$` + regexp.QuoteMeta(varName) + `\s*=\s*@\(([^)]+)\)`)
	m := reAssign.FindStringSubmatch(text)
	if m == nil {
		t.Fatalf("could not find $%s in windows-msi.ps1", varName)
	}
	reItem := regexp.MustCompile(`'([^']+)'`)
	items := reItem.FindAllStringSubmatch(m[1], -1)
	out := make([]string, 0, len(items))
	for _, it := range items {
		out = append(out, it[1])
	}
	return out
}
