package main

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/pollenjp/op-reason/internal/readmesvg"
)

func TestCLICheckAndWrite(t *testing.T) {
	wd, err := os.Getwd()
	if err != nil {
		t.Fatalf("getwd: %v", err)
	}
	root, err := readmesvg.FindRepoRoot(wd)
	if err != nil {
		t.Fatalf("FindRepoRoot: %v", err)
	}

	var out, errBuf bytes.Buffer
	if code := run([]string{"--check", "--root", root}, &out, &errBuf); code != 0 {
		t.Fatalf("run(--check) = %d, want 0 (stderr=%s)", code, errBuf.String())
	}
	if !strings.Contains(out.String(), "12 SVGs match the tool") {
		t.Fatalf("unexpected stdout: %q", out.String())
	}

	out.Reset()
	errBuf.Reset()
	if code := run([]string{"extra-arg"}, &out, &errBuf); code != 2 {
		t.Fatalf("run(extra-arg) = %d, want 2", code)
	}

	tmp := t.TempDir()
	out.Reset()
	errBuf.Reset()
	if code := run([]string{"--check", "--root", tmp}, &out, &errBuf); code != 1 {
		t.Fatalf("run(--check on empty dir) = %d, want 1", code)
	}
	if !strings.Contains(errBuf.String(), "readme-1-call.en.svg is missing") {
		t.Fatalf("expected missing SVG message in stderr, got: %s", errBuf.String())
	}

	out.Reset()
	errBuf.Reset()
	if code := run([]string{"--root", tmp}, &out, &errBuf); code != 0 {
		t.Fatalf("run(write to tmp) = %d, want 0", code)
	}
	if _, statErr := os.Stat(filepath.Join(tmp, "docs", "images", "readme-1-call.en.svg")); statErr != nil {
		t.Fatalf("expected generated SVG in tmp: %v", statErr)
	}
}
