package releasenotes

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"

	"github.com/pollenjp/op-reason/internal/repover"
)

const utf8BOM = "\xef\xbb\xbf"

// `<arch>` in code: outside of it, Markdown takes <arch> for an HTML tag and drops it.
const assetsSection = `## Assets

See the [README](https://github.com/pollenjp/op-reason#readme) for installation. ` + "`op-reason-<arch>-linux`" + ` is the WSL
executable. ` + "`op-reason-windows.msi`" + ` is the per-user Windows installer (adds ` + "`PATH`" + ` and optional shortcuts; not signed),
and ` + "`op-reason-windows.zip`" + ` holds the same files (` + "`op-reason.exe`" + `, ` + "`launcher.ps1`" + ` and the PowerShell fallback for
machines where Smart App Control blocks ` + "`op-reason.exe`" + ` or the unsigned installer). Install both on a WSL machine. Each
asset has a ` + "`.sha256`" + ` file.`

// Options configures release-notes generation.
type Options struct {
	Root   string
	Tag    string
	HasTag bool
}

// Generate validates all repository versions, optionally validates the release tag, extracts the
// matching CHANGELOG.md section, appends the Assets section, and unwraps wrapped lines for GitHub Releases.
func Generate(opts Options) (string, error) {
	version, err := repover.CargoWorkspaceVersion(filepath.Join(opts.Root, "Cargo.toml"))
	if err != nil {
		return "", err
	}
	if version == "" {
		return "", fmt.Errorf("Cargo.toml has no version in its [workspace.package] table") //nolint:staticcheck // ST1005: Cargo.toml is a literal filename
	}

	winVersion, err := repover.CargoWorkspaceVersion(filepath.Join(opts.Root, "crates", "op-reason-win", "Cargo.toml"))
	if err != nil {
		return "", err
	}
	if winVersion != version {
		return "", fmt.Errorf("crates/op-reason-win/Cargo.toml has version '%s', Cargo.toml has %s", winVersion, version)
	}

	entryVersion, err := repover.PowerShellEntryVersion(filepath.Join(opts.Root, "windows", "op-reason.ps1"))
	if err != nil {
		return "", err
	}
	if entryVersion != version {
		return "", fmt.Errorf("windows/op-reason.ps1 has version '%s', Cargo.toml has %s", entryVersion, version)
	}

	if opts.HasTag && !ValidTag(opts.Tag, version) {
		return "", fmt.Errorf("the tag %s is neither v%s nor v%s-<pre-release> (%s is the version in Cargo.toml)",
			opts.Tag, version, version, version)
	}

	changelogRaw, err := os.ReadFile(filepath.Join(opts.Root, "CHANGELOG.md"))
	if err != nil {
		return "", err
	}
	section := ExtractSection(string(changelogRaw), version)
	if section == "" {
		return "", fmt.Errorf(`CHANGELOG.md has no section "## %s — <date>", or it is empty`, version)
	}

	raw := fmt.Sprintf("## Changes\n\n%s\n\n%s\n", section, assetsSection)
	return Unwrap(raw), nil
}

// ValidTag reports whether tag is v<version> or v<version>-<pre-release> with a non-empty pre-release suffix.
func ValidTag(tag, version string) bool {
	if tag == "v"+version {
		return true
	}
	prefix := "v" + version + "-"
	return strings.HasPrefix(tag, prefix) && len(tag) > len(prefix)
}

// ExtractSection returns the lines between "## <version> ..." and the next "## " heading,
// trimming leading and trailing blank lines.
func ExtractSection(changelog, version string) string {
	changelog = strings.TrimPrefix(changelog, utf8BOM)
	var (
		found    bool
		lines    []string
		first    = -1
		last     = -1
		allLines = strings.Split(changelog, "\n")
	)
	// Ignore the synthetic empty element produced after a trailing newline.
	if len(allLines) > 0 && allLines[len(allLines)-1] == "" {
		allLines = allLines[:len(allLines)-1]
	}
	for _, line := range allLines {
		line = strings.TrimSuffix(line, "\r")
		if strings.HasPrefix(line, "## ") {
			if found {
				break
			}
			fields := strings.Fields(line)
			found = len(fields) >= 2 && fields[1] == version
			continue
		}
		if !found {
			continue
		}
		idx := len(lines)
		lines = append(lines, line)
		if strings.Trim(line, " \t") != "" {
			if first == -1 {
				first = idx
			}
			last = idx
		}
	}
	if first == -1 {
		return ""
	}
	return strings.Join(lines[first:last+1], "\n")
}

// Unwrap joins wrapped lines of paragraphs and list items while preserving block boundaries and fenced code blocks.
func Unwrap(input string) string {
	lines := strings.Split(input, "\n")
	if len(lines) > 0 && lines[len(lines)-1] == "" {
		lines = lines[:len(lines)-1]
	}

	var (
		out   strings.Builder
		buf   string
		fence bool
	)
	flush := func() {
		if buf != "" {
			out.WriteString(buf)
			out.WriteByte('\n')
			buf = ""
		}
	}

	for _, line := range lines {
		line = strings.TrimSuffix(line, "\r")
		trimmedLeft := strings.TrimLeft(line, " \t")

		if strings.HasPrefix(trimmedLeft, "```") {
			flush()
			fence = !fence
			out.WriteString(line)
			out.WriteByte('\n')
			continue
		}
		if fence {
			out.WriteString(line)
			out.WriteByte('\n')
			continue
		}
		if trimmedLeft == "" {
			flush()
			out.WriteByte('\n')
			continue
		}
		if startsBlock(trimmedLeft) {
			flush()
			buf = line
			if strings.HasPrefix(trimmedLeft, "#") {
				flush()
			}
			continue
		}
		if buf != "" {
			buf = buf + " " + trimmedLeft
		} else {
			buf = line
		}
	}
	flush()
	return out.String()
}

// startsBlock matches awk's /^[ \t]*([-*+] |[0-9]+[.)] |#|>|\||<)/ on the left-trimmed line.
func startsBlock(trimmed string) bool {
	if trimmed == "" {
		return false
	}
	switch trimmed[0] {
	case '#', '>', '|', '<':
		return true
	case '-', '*', '+':
		return len(trimmed) >= 2 && trimmed[1] == ' '
	}
	i := 0
	for i < len(trimmed) && trimmed[i] >= '0' && trimmed[i] <= '9' {
		i++
	}
	if i > 0 && i+1 < len(trimmed) && (trimmed[i] == '.' || trimmed[i] == ')') && trimmed[i+1] == ' ' {
		return true
	}
	return false
}
