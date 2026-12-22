package main

import (
	"context"
	"flag"
	"fmt"
	"io"
	"os"

	"github.com/pollenjp/op-reason/internal/repover"
	"github.com/pollenjp/op-reason/internal/windist"
)

func main() {
	os.Exit(run(context.Background(), os.Args[1:], os.Stdout, os.Stderr, os.Getenv("GITHUB_STEP_SUMMARY")))
}

func writef(w io.Writer, format string, args ...any) {
	_, _ = fmt.Fprintf(w, format, args...)
}

func run(ctx context.Context, args []string, stdout, stderr io.Writer, stepSummaryPath string) int {
	fs := flag.NewFlagSet("windows-dist", flag.ContinueOnError)
	fs.SetOutput(stderr)
	exeFlag := fs.String("exe", "", "path to op-reason.exe (required)")
	outFlag := fs.String("out", "", "output directory for op-reason-windows.zip and its .sha256 (required)")
	rootFlag := fs.String("root", "", "repository root directory (default: auto-detected from working directory)")
	if err := fs.Parse(args); err != nil {
		return 2
	}
	if fs.NArg() != 0 {
		writef(stderr, "windows-dist: unexpected arguments: %v\n", fs.Args())
		return 2
	}
	if *exeFlag == "" || *outFlag == "" {
		writef(stderr, "windows-dist: --exe and --out are required\n")
		return 2
	}

	root := *rootFlag
	if root == "" {
		wd, err := os.Getwd()
		if err != nil {
			writef(stderr, "windows-dist: %v\n", err)
			return 1
		}
		root, err = repover.FindRepoRoot(wd)
		if err != nil {
			writef(stderr, "windows-dist: %v\n", err)
			return 1
		}
	}

	res, err := windist.Build(ctx, windist.Options{
		Root:            root,
		Exe:             *exeFlag,
		Out:             *outFlag,
		StepSummaryPath: stepSummaryPath,
	})
	if err != nil {
		writef(stderr, "windows-dist: %v\n", err)
		return 1
	}

	writef(stdout, "%s\n%s", res.ExeVersion, res.Summary)
	return 0
}
