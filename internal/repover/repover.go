package repover

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

const utf8BOM = "\xef\xbb\xbf"

// FindRepoRoot walks upward from startDir looking for the op-reason repository root.
func FindRepoRoot(startDir string) (string, error) {
	dir, err := filepath.Abs(startDir)
	if err != nil {
		return "", err
	}
	for {
		_, errRootCargo := os.Stat(filepath.Join(dir, "Cargo.toml"))
		_, errWinCargo := os.Stat(filepath.Join(dir, "crates", "op-reason-win", "Cargo.toml"))
		if errRootCargo == nil && errWinCargo == nil {
			return dir, nil
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return "", fmt.Errorf("could not locate repository root from %s", startDir)
		}
		dir = parent
	}
}

// CargoWorkspaceVersion extracts the version string from the [workspace.package] table of a Cargo.toml file.
// It returns an empty string and nil error when no version is present in that table.
func CargoWorkspaceVersion(path string) (string, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return "", err
	}
	return ParseCargoWorkspaceVersion(string(raw)), nil
}

// ParseCargoWorkspaceVersion extracts the version from [workspace.package] in TOML text.
func ParseCargoWorkspaceVersion(content string) string {
	content = strings.TrimPrefix(content, utf8BOM)
	var table string
	for line := range strings.SplitSeq(content, "\n") {
		line = strings.TrimSuffix(line, "\r")
		if strings.HasPrefix(line, "[") {
			table = line
			continue
		}
		if table != "[workspace.package]" {
			continue
		}
		if v, ok := parseVersionAssignment(line); ok {
			return v
		}
	}
	return ""
}

func parseVersionAssignment(line string) (string, bool) {
	rest, ok := strings.CutPrefix(line, "version")
	if !ok {
		return "", false
	}
	rest = strings.TrimLeft(rest, " ")
	rest, ok = strings.CutPrefix(rest, "=")
	if !ok {
		return "", false
	}
	rest = strings.TrimLeft(rest, " ")
	rest, ok = strings.CutPrefix(rest, `"`)
	if !ok {
		return "", false
	}
	val, _, found := strings.Cut(rest, `"`)
	if !found {
		return rest, true
	}
	return val, true
}

// PowerShellEntryVersion extracts $script:Version = '...' from a PowerShell entry script.
// It returns an empty string and nil error when no matching assignment is present.
func PowerShellEntryVersion(path string) (string, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return "", err
	}
	return ParsePowerShellEntryVersion(string(raw)), nil
}

// ParsePowerShellEntryVersion extracts $script:Version = '...' from PowerShell source text.
func ParsePowerShellEntryVersion(content string) string {
	content = strings.TrimPrefix(content, utf8BOM)
	for line := range strings.SplitSeq(content, "\n") {
		line = strings.TrimSuffix(line, "\r")
		if !strings.HasPrefix(line, "$script:Version = ") {
			continue
		}
		parts := strings.Split(line, "'")
		if len(parts) >= 2 {
			return parts[1]
		}
		return ""
	}
	return ""
}
