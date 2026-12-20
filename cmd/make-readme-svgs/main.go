package main

import (
	"flag"
	"fmt"
	"io"
	"os"

	"github.com/pollenjp/op-reason/internal/readmesvg"
)

func main() {
	os.Exit(run(os.Args[1:], os.Stdout, os.Stderr))
}

func writef(w io.Writer, format string, args ...any) {
	_, _ = fmt.Fprintf(w, format, args...)
}

func run(args []string, stdout, stderr io.Writer) int {
	fs := flag.NewFlagSet("make-readme-svgs", flag.ContinueOnError)
	fs.SetOutput(stderr)
	check := fs.Bool("check", false, "compare the SVGs with the tool's output instead")
	rootFlag := fs.String("root", "", "repository root directory (default: auto-detected from working directory)")
	if err := fs.Parse(args); err != nil {
		return 2
	}
	if fs.NArg() != 0 {
		writef(stderr, "make-readme-svgs: unexpected arguments: %v\n", fs.Args())
		return 2
	}

	root := *rootFlag
	if root == "" {
		wd, err := os.Getwd()
		if err != nil {
			writef(stderr, "make-readme-svgs: %v\n", err)
			return 1
		}
		root, err = readmesvg.FindRepoRoot(wd)
		if err != nil {
			writef(stderr, "make-readme-svgs: %v\n", err)
			return 1
		}
	}

	if *check {
		problems, count := readmesvg.Check(root)
		for _, p := range problems {
			writef(stderr, "make-readme-svgs: %s\n", p)
		}
		if len(problems) > 0 {
			writef(stderr,
				"make-readme-svgs: change the tool (the copies of the Rust texts too), then run go tool make-readme-svgs\n")
			return 1
		}
		writef(stdout, "make-readme-svgs: %d SVGs match the tool\n", count)
		return 0
	}

	warnings, files, err := readmesvg.Write(root)
	for _, w := range warnings {
		writef(stderr, "make-readme-svgs: warning: %s\n", w)
	}
	if err != nil {
		writef(stderr, "make-readme-svgs: %v\n", err)
		return 1
	}
	for _, f := range files {
		writef(stdout, "%s: %d bytes\n", f.RelPath, len(f.Content))
	}
	return 0
}
