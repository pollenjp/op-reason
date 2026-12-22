package windist

import (
	"archive/zip"
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/pollenjp/op-reason/internal/repover"
)

// ArchiveName is the top-level directory inside the zip and the output file stem.
const ArchiveName = "op-reason-windows"

// TopFiles are placed directly under op-reason-windows/ in the zip (and mirrored by windows-msi.ps1 / op-reason.wxs).
var TopFiles = []string{
	"launcher/launcher.ps1",
	"skill/SKILL.md",
	"README.md",
	"README.ja.md",
	"LICENSE-MIT",
	"LICENSE-APACHE",
}

// EntryFiles are placed under op-reason-windows/powershell-entry/ in the zip (and mirrored by windows-msi.ps1 / op-reason.wxs).
var EntryFiles = []string{
	"windows/op-reason.ps1",
	"windows/op-reason.cmd",
	"launcher/launcher.ps1",
	"skill/SKILL.md",
}

// ExecFunc invokes an executable and returns its stdout output.
type ExecFunc func(ctx context.Context, exePath string, args ...string) (string, error)

// Options configures Windows distribution zip creation.
type Options struct {
	Root            string
	Exe             string
	Out             string
	StepSummaryPath string
	RunExe          ExecFunc
}

// Result describes the artifacts produced by Build.
type Result struct {
	ExeVersion string
	ZipPath    string
	SHA256Path string
	SHA256     string
	Entries    []string
	Summary    string
}

// ExpectedEntries returns the exact sorted list of zip entry paths expected in op-reason-windows.zip.
func ExpectedEntries() []string {
	entries := make([]string, 0, 1+len(TopFiles)+len(EntryFiles))
	entries = append(entries, ArchiveName+"/op-reason.exe")
	for _, rel := range TopFiles {
		entries = append(entries, ArchiveName+"/"+path.Base(rel))
	}
	for _, rel := range EntryFiles {
		entries = append(entries, ArchiveName+"/powershell-entry/"+path.Base(rel))
	}
	slices.Sort(entries)
	return entries
}

// Build stages the Windows release files, verifies op-reason.exe --version against
// crates/op-reason-win/Cargo.toml, creates op-reason-windows.zip and op-reason-windows.zip.sha256
// (sha256sum format with LF line ending), verifies the zip entries, and appends a summary when
// StepSummaryPath is set.
func Build(ctx context.Context, opts Options) (Result, error) {
	if opts.Root == "" {
		return Result{}, errors.New("repository root is required")
	}
	if opts.Exe == "" {
		return Result{}, errors.New("--exe is required")
	}
	if opts.Out == "" {
		return Result{}, errors.New("--out is required")
	}

	exeInfo, err := os.Stat(opts.Exe)
	if err != nil {
		return Result{}, fmt.Errorf("stat exe %s: %w", opts.Exe, err)
	}
	if exeInfo.IsDir() {
		return Result{}, fmt.Errorf("exe path %s is a directory", opts.Exe)
	}

	expectedVersion, err := repover.CargoWorkspaceVersion(filepath.Join(opts.Root, "crates", "op-reason-win", "Cargo.toml"))
	if err != nil {
		return Result{}, fmt.Errorf("read crates/op-reason-win/Cargo.toml: %w", err)
	}
	if expectedVersion == "" {
		return Result{}, errors.New("crates/op-reason-win/Cargo.toml has no version in its [workspace.package] table")
	}

	if err = os.MkdirAll(opts.Out, 0o755); err != nil {
		return Result{}, fmt.Errorf("create output directory %s: %w", opts.Out, err)
	}
	outDir, err := filepath.Abs(opts.Out)
	if err != nil {
		return Result{}, fmt.Errorf("resolve output directory %s: %w", opts.Out, err)
	}

	stage := filepath.Join(outDir, ArchiveName)
	if err = os.RemoveAll(stage); err != nil {
		return Result{}, fmt.Errorf("clean staging directory %s: %w", stage, err)
	}
	entryDir := filepath.Join(stage, "powershell-entry")
	if err = os.MkdirAll(entryDir, 0o755); err != nil {
		return Result{}, fmt.Errorf("create staging directory %s: %w", entryDir, err)
	}
	defer func() {
		_ = os.RemoveAll(stage)
	}()

	stagedExe := filepath.Join(stage, "op-reason.exe")
	if err = copyFile(opts.Exe, stagedExe, 0o755); err != nil {
		return Result{}, fmt.Errorf("stage op-reason.exe: %w", err)
	}
	for _, rel := range TopFiles {
		src := filepath.Join(opts.Root, filepath.FromSlash(rel))
		dst := filepath.Join(stage, path.Base(rel))
		if err = copyFile(src, dst, 0o644); err != nil {
			return Result{}, fmt.Errorf("stage %s: %w", rel, err)
		}
	}
	for _, rel := range EntryFiles {
		src := filepath.Join(opts.Root, filepath.FromSlash(rel))
		dst := filepath.Join(entryDir, path.Base(rel))
		if err = copyFile(src, dst, 0o644); err != nil {
			return Result{}, fmt.Errorf("stage powershell-entry/%s: %w", rel, err)
		}
	}

	// The name matters: called as op-reason.exe, --version is the wrapper's own and needs no op.exe.
	runExe := opts.RunExe
	if runExe == nil {
		runExe = defaultRunExe
	}
	exeOut, err := runExe(ctx, stagedExe, "--version")
	if err != nil {
		return Result{}, err
	}
	exeVer := strings.TrimSpace(exeOut)
	wantVer := "op-reason " + expectedVersion
	if exeVer != wantVer {
		return Result{}, fmt.Errorf("op-reason.exe reported %q, expected %q", exeVer, wantVer)
	}

	zipPath := filepath.Join(outDir, ArchiveName+".zip")
	if err = os.Remove(zipPath); err != nil && !errors.Is(err, os.ErrNotExist) {
		return Result{}, fmt.Errorf("remove previous zip %s: %w", zipPath, err)
	}
	if err = writeZipFromStage(stage, zipPath); err != nil {
		return Result{}, err
	}
	if err = os.RemoveAll(stage); err != nil {
		return Result{}, fmt.Errorf("remove staging directory %s: %w", stage, err)
	}

	have, err := readZipEntries(zipPath)
	if err != nil {
		return Result{}, err
	}
	want := ExpectedEntries()
	if !slices.Equal(want, have) {
		return Result{}, fmt.Errorf("unexpected entries in %s.zip: %s", ArchiveName, strings.Join(have, ", "))
	}

	hash, err := fileSHA256(zipPath)
	if err != nil {
		return Result{}, err
	}
	shaPath := zipPath + ".sha256"
	shaContent := fmt.Sprintf("%s  %s.zip\n", hash, ArchiveName)
	if err := os.WriteFile(shaPath, []byte(shaContent), 0o644); err != nil {
		return Result{}, fmt.Errorf("write %s: %w", shaPath, err)
	}

	var sb strings.Builder
	fmt.Fprintf(&sb, "%s.zip SHA-256: %s\n\nEntries:\n\n", ArchiveName, hash)
	for _, entry := range have {
		fmt.Fprintf(&sb, "- `%s`\n", entry)
	}
	summary := sb.String()

	if opts.StepSummaryPath != "" {
		if err := appendFile(opts.StepSummaryPath, summary); err != nil {
			return Result{}, fmt.Errorf("write GITHUB_STEP_SUMMARY %s: %w", opts.StepSummaryPath, err)
		}
	}

	return Result{
		ExeVersion: exeVer,
		ZipPath:    zipPath,
		SHA256Path: shaPath,
		SHA256:     hash,
		Entries:    have,
		Summary:    summary,
	}, nil
}

func defaultRunExe(ctx context.Context, exePath string, args ...string) (string, error) {
	cmd := exec.CommandContext(ctx, exePath, args...)
	cmd.Stdin = nil // prevent hanging on stdin in non-interactive environments
	var stdout, stderr bytes.Buffer
	cmd.Stdout = &stdout
	cmd.Stderr = &stderr
	if err := cmd.Run(); err != nil {
		var exitErr *exec.ExitError
		if errors.As(err, &exitErr) {
			msg := strings.TrimSpace(stderr.String())
			if msg != "" {
				return "", fmt.Errorf("op-reason.exe --version exited with %d: %s", exitErr.ExitCode(), msg)
			}
			return "", fmt.Errorf("op-reason.exe --version exited with %d", exitErr.ExitCode())
		}
		return "", fmt.Errorf("run op-reason.exe --version: %w", err)
	}
	return stdout.String(), nil
}

func copyFile(src, dst string, mode fs.FileMode) (retErr error) {
	in, err := os.Open(src)
	if err != nil {
		return err
	}
	defer func() {
		if closeErr := in.Close(); closeErr != nil && retErr == nil {
			retErr = closeErr
		}
	}()

	out, err := os.OpenFile(dst, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, mode)
	if err != nil {
		return err
	}
	defer func() {
		if closeErr := out.Close(); closeErr != nil && retErr == nil {
			retErr = closeErr
		}
	}()

	if _, err := io.Copy(out, in); err != nil {
		return err
	}
	return nil
}

func writeZipFromStage(stage, zipPath string) (retErr error) {
	type stagedFile struct {
		diskPath  string
		entryName string
		info      fs.FileInfo
	}
	var files []stagedFile
	err := filepath.WalkDir(stage, func(p string, d fs.DirEntry, walkErr error) error {
		if walkErr != nil {
			return walkErr
		}
		if d.IsDir() {
			return nil
		}
		rel, err := filepath.Rel(stage, p)
		if err != nil {
			return err
		}
		info, err := d.Info()
		if err != nil {
			return err
		}
		files = append(files, stagedFile{
			diskPath:  p,
			entryName: ArchiveName + "/" + filepath.ToSlash(rel),
			info:      info,
		})
		return nil
	})
	if err != nil {
		return fmt.Errorf("walk staging directory: %w", err)
	}
	slices.SortFunc(files, func(a, b stagedFile) int {
		return strings.Compare(a.entryName, b.entryName)
	})

	zf, err := os.Create(zipPath)
	if err != nil {
		return fmt.Errorf("create %s: %w", zipPath, err)
	}
	defer func() {
		if closeErr := zf.Close(); closeErr != nil && retErr == nil {
			retErr = fmt.Errorf("close %s: %w", zipPath, closeErr)
		}
	}()

	zw := zip.NewWriter(zf)
	defer func() {
		if closeErr := zw.Close(); closeErr != nil && retErr == nil {
			retErr = fmt.Errorf("finalize %s: %w", zipPath, closeErr)
		}
	}()

	for _, f := range files {
		hdr, err := zip.FileInfoHeader(f.info)
		if err != nil {
			return fmt.Errorf("zip header for %s: %w", f.entryName, err)
		}
		hdr.Name = f.entryName
		hdr.Method = zip.Deflate

		w, err := zw.CreateHeader(hdr)
		if err != nil {
			return fmt.Errorf("create zip entry %s: %w", f.entryName, err)
		}
		if err := copyFileToWriter(f.diskPath, w); err != nil {
			return fmt.Errorf("write zip entry %s: %w", f.entryName, err)
		}
	}
	return nil
}

func copyFileToWriter(diskPath string, dst io.Writer) (retErr error) {
	in, err := os.Open(diskPath)
	if err != nil {
		return err
	}
	defer func() {
		if closeErr := in.Close(); closeErr != nil && retErr == nil {
			retErr = closeErr
		}
	}()
	_, err = io.Copy(dst, in)
	return err
}

func readZipEntries(zipPath string) (entries []string, retErr error) {
	r, err := zip.OpenReader(zipPath)
	if err != nil {
		return nil, fmt.Errorf("open zip %s: %w", zipPath, err)
	}
	defer func() {
		if closeErr := r.Close(); closeErr != nil && retErr == nil {
			retErr = fmt.Errorf("close zip %s: %w", zipPath, closeErr)
		}
	}()
	entries = make([]string, 0, len(r.File))
	for _, f := range r.File {
		entries = append(entries, f.Name)
	}
	slices.Sort(entries)
	return entries, nil
}

func fileSHA256(p string) (hash string, retErr error) {
	f, err := os.Open(p)
	if err != nil {
		return "", fmt.Errorf("open %s for sha256: %w", p, err)
	}
	defer func() {
		if closeErr := f.Close(); closeErr != nil && retErr == nil {
			retErr = fmt.Errorf("close %s: %w", p, closeErr)
		}
	}()
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		return "", fmt.Errorf("hash %s: %w", p, err)
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

func appendFile(p, content string) (retErr error) {
	f, err := os.OpenFile(p, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o644)
	if err != nil {
		return err
	}
	defer func() {
		if closeErr := f.Close(); closeErr != nil && retErr == nil {
			retErr = closeErr
		}
	}()
	_, err = io.WriteString(f, content)
	return err
}
