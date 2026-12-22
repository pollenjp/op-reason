package repover

import (
	"os"
	"path/filepath"
	"testing"
)

func TestParseCargoWorkspaceVersion(t *testing.T) {
	cases := []struct {
		name string
		src  string
		want string
	}{
		{
			name: "ignores other tables",
			src: `[workspace]
members = ["a"]

[package]
version = "9.9.9"

[workspace.package]
version = "1.2.3"
edition = "2024"

[workspace.dependencies]
serde = { version = "1.0" }
`,
			want: "1.2.3",
		},
		{
			name: "crlf and bom",
			src:  "\xef\xbb\xbf[workspace.package]\r\nversion=\"0.12.1\"\r\n",
			want: "0.12.1",
		},
		{
			name: "missing workspace package",
			src:  "[package]\nversion = \"1.2.3\"\n",
			want: "",
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := ParseCargoWorkspaceVersion(tc.src); got != tc.want {
				t.Fatalf("ParseCargoWorkspaceVersion() = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestParsePowerShellEntryVersion(t *testing.T) {
	cases := []struct {
		name string
		src  string
		want string
	}{
		{
			name: "bom and comment",
			src:  "\xef\xbb\xbf# comment\r\n$ProgressPreference = 'SilentlyContinue'\r\n$script:Version = '1.2.3'\r\n",
			want: "1.2.3",
		},
		{
			name: "first line with bom",
			src:  "\xef\xbb\xbf$script:Version = '2.0.0'\n",
			want: "2.0.0",
		},
		{
			name: "missing",
			src:  "# no version here\n",
			want: "",
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := ParsePowerShellEntryVersion(tc.src); got != tc.want {
				t.Fatalf("ParsePowerShellEntryVersion() = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestFindRepoRoot(t *testing.T) {
	wd, err := os.Getwd()
	if err != nil {
		t.Fatalf("getwd: %v", err)
	}
	root, err := FindRepoRoot(wd)
	if err != nil {
		t.Fatalf("FindRepoRoot(%q): %v", wd, err)
	}
	// Walking up from crates/op-reason-win must also reach the repo root, not crates/op-reason-win itself.
	winDir := filepath.Join(root, "crates", "op-reason-win")
	gotFromWin, err := FindRepoRoot(winDir)
	if err != nil {
		t.Fatalf("FindRepoRoot(%q): %v", winDir, err)
	}
	if gotFromWin != root {
		t.Fatalf("FindRepoRoot(%q) = %q, want %q", winDir, gotFromWin, root)
	}

	if _, err := FindRepoRoot(t.TempDir()); err == nil {
		t.Fatalf("expected error for temp dir without Cargo.toml")
	}
}
