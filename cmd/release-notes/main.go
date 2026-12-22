package main

import (
	"flag"
	"fmt"
	"io"
	"os"

	"github.com/pollenjp/op-reason/internal/releasenotes"
	"github.com/pollenjp/op-reason/internal/repover"
)

func main() {
	os.Exit(run(os.Args[1:], os.Stdout, os.Stderr))
}

func writef(w io.Writer, format string, args ...any) {
	_, _ = fmt.Fprintf(w, format, args...)
}

func run(args []string, stdout, stderr io.Writer) int {
	fs := flag.NewFlagSet("release-notes", flag.ContinueOnError)
	fs.SetOutput(stderr)
	rootFlag := fs.String("root", "", "repository root directory (default: auto-detected from working directory)")
	if err := fs.Parse(args); err != nil {
		return 2
	}
	if fs.NArg() > 1 {
		writef(stderr, "release-notes: unexpected arguments: %v\n", fs.Args()[1:])
		return 2
	}

	root := *rootFlag
	if root == "" {
		wd, err := os.Getwd()
		if err != nil {
			writef(stderr, "release-notes: %v\n", err)
			return 1
		}
		root, err = repover.FindRepoRoot(wd)
		if err != nil {
			writef(stderr, "release-notes: %v\n", err)
			return 1
		}
	}

	opts := releasenotes.Options{Root: root}
	if fs.NArg() == 1 {
		opts.Tag = fs.Arg(0)
		opts.HasTag = true
	}

	notes, err := releasenotes.Generate(opts)
	if err != nil {
		writef(stderr, "release-notes: %v\n", err)
		return 1
	}
	if _, err := io.WriteString(stdout, notes); err != nil {
		writef(stderr, "release-notes: %v\n", err)
		return 1
	}
	return 0
}
