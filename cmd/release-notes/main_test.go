package main

import (
	"bytes"
	"os"
	"strings"
	"testing"

	"github.com/pollenjp/op-reason/internal/repover"
)

func TestCLI(t *testing.T) {
	wd, err := os.Getwd()
	if err != nil {
		t.Fatalf("getwd: %v", err)
	}
	root, err := repover.FindRepoRoot(wd)
	if err != nil {
		t.Fatalf("FindRepoRoot: %v", err)
	}

	var out, errBuf bytes.Buffer
	if code := run([]string{"--root", root}, &out, &errBuf); code != 0 {
		t.Fatalf("run() = %d, want 0 (stderr=%s)", code, errBuf.String())
	}
	if errBuf.Len() != 0 {
		t.Fatalf("unexpected stderr: %q", errBuf.String())
	}
	if !strings.HasPrefix(out.String(), "## Changes\n\n") || !strings.Contains(out.String(), "\n\n## Assets\n\n") {
		t.Fatalf("unexpected stdout:\n%s", out.String())
	}

	out.Reset()
	errBuf.Reset()
	if code := run([]string{"--root", root, "v0.0.0-wrong"}, &out, &errBuf); code != 1 {
		t.Fatalf("run(wrong tag) = %d, want 1", code)
	}
	if out.Len() != 0 {
		t.Fatalf("expected empty stdout on failure, got %q", out.String())
	}
	if !strings.Contains(errBuf.String(), "release-notes: the tag v0.0.0-wrong is neither") {
		t.Fatalf("unexpected stderr: %q", errBuf.String())
	}

	out.Reset()
	errBuf.Reset()
	if code := run([]string{"v1.0.0", "extra"}, &out, &errBuf); code != 2 {
		t.Fatalf("run(extra args) = %d, want 2", code)
	}
}
