package main

import (
	"bytes"
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"github.com/pollenjp/op-reason/internal/repover"
	"github.com/pollenjp/op-reason/internal/windist"
)

func TestCLI(t *testing.T) {
	var out, errBuf bytes.Buffer
	if code := run(context.Background(), nil, &out, &errBuf, ""); code != 2 {
		t.Fatalf("run(no flags) = %d, want 2", code)
	}

	out.Reset()
	errBuf.Reset()
	if code := run(context.Background(), []string{"--exe", "a", "--out", "b", "extra"}, &out, &errBuf, ""); code != 2 {
		t.Fatalf("run(extra arg) = %d, want 2", code)
	}

	wd, err := os.Getwd()
	if err != nil {
		t.Fatalf("getwd: %v", err)
	}
	root, err := repover.FindRepoRoot(wd)
	if err != nil {
		t.Fatalf("FindRepoRoot: %v", err)
	}
	version, err := repover.CargoWorkspaceVersion(filepath.Join(root, "crates", "op-reason-win", "Cargo.toml"))
	if err != nil {
		t.Fatalf("CargoWorkspaceVersion: %v", err)
	}

	fakeDir := t.TempDir()
	srcPath := filepath.Join(fakeDir, "fake.go")
	src := "package main\nimport \"fmt\"\nfunc main() { fmt.Println(\"op-reason " + version + "\") }\n"
	if err := os.WriteFile(srcPath, []byte(src), 0o600); err != nil {
		t.Fatal(err)
	}
	binName := "fake"
	if runtime.GOOS == "windows" {
		binName += ".exe"
	}
	binPath := filepath.Join(fakeDir, binName)
	cmd := exec.Command("go", "build", "-o", binPath, srcPath)
	if buildOut, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("go build fake: %v\n%s", err, buildOut)
	}

	outDir := filepath.Join(t.TempDir(), "dist")
	summaryPath := filepath.Join(t.TempDir(), "summary.md")
	out.Reset()
	errBuf.Reset()
	if code := run(context.Background(), []string{"--exe", binPath, "--out", outDir, "--root", root}, &out, &errBuf, summaryPath); code != 0 {
		t.Fatalf("run(valid) = %d, want 0 (stderr=%s)", code, errBuf.String())
	}
	if !strings.Contains(out.String(), "op-reason "+version+"\n") {
		t.Fatalf("stdout missing version line:\n%s", out.String())
	}
	if !strings.Contains(out.String(), windist.ArchiveName+".zip SHA-256: ") {
		t.Fatalf("stdout missing SHA-256 line:\n%s", out.String())
	}
	if _, err := os.Stat(filepath.Join(outDir, windist.ArchiveName+".zip")); err != nil {
		t.Fatalf("expected zip in outDir: %v", err)
	}
	if _, err := os.Stat(filepath.Join(outDir, windist.ArchiveName+".zip.sha256")); err != nil {
		t.Fatalf("expected sha256 in outDir: %v", err)
	}
}
