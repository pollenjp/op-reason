//! Embeds Windows resources (`RT_VERSION` / `VS_VERSION_INFO`, `RT_GROUP_ICON`, and `RT_MANIFEST`) into
//! `op-reason.exe` in a single `.res` compiled with the Windows SDK's `rc.exe` via `winresource`.
//!
//! `RT_VERSION` populates `FileVersion` / `ProductVersion` (both numeric `VS_FIXEDFILEINFO` and string table, tracking
//! `Cargo.toml`) and metadata (`ProductName`, `FileDescription`, `OriginalFilename`, `InternalName`, `CompanyName`) so
//! PowerShell's `Get-Command op-reason` and `(Get-Item op-reason.exe).VersionInfo` report the real version instead of
//! `0.0.0.0`.
//!
//! `RT_MANIFEST` configures per-monitor DPI awareness (V2), `asInvoker`, the version from `Cargo.toml`, comctl32
//! version 6 (modern standard controls for the settings window), Windows compatibility / UTF-8 code page, and the
//! console allocation policy `detached` (Windows 11 24H2 and later / Windows Server 2025 make `op-reason.exe` no
//! console that it does not inherit; design `docs/superpowers/specs/2026-11-24-relay-no-console-window-design.md`;
//! older Windows ignore the element).

#[cfg(windows)]
#[path = "src/manifest.rs"]
mod manifest;

#[cfg(windows)]
fn env_part(name: &str) -> u16 {
    let raw = std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    manifest::parse_version_part(name, &raw)
}

#[cfg(windows)]
fn embed_resources() {
    let major = env_part("CARGO_PKG_VERSION_MAJOR");
    let minor = env_part("CARGO_PKG_VERSION_MINOR");
    let patch = env_part("CARGO_PKG_VERSION_PATCH");
    let ver_str = manifest::format_version_quad(major, minor, patch);
    let ver_num = manifest::pack_version_u64(major, minor, patch);

    // Write the manifest to a file and pass it via `set_manifest_file` (`1 24 "<path>"`) rather than `set_manifest`:
    // `winresource::set_manifest` wraps each line in RC string literals with leading/trailing spaces, which places a
    // space before `<?xml ...?>` (malformed XML for Windows SxS).
    let manifest_path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"))
        .join("op-reason.exe.manifest");
    std::fs::write(
        &manifest_path,
        manifest::render_manifest(major, minor, patch),
    )
    .expect("could not write the manifest");

    let icon_path = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"),
    )
    .join(manifest::APP_ICON_REL_PATH);
    assert!(
        icon_path.is_file(),
        "application icon is missing: {}",
        icon_path.display()
    );

    let mut res = winresource::WindowsResource::new();
    res.set_language(manifest::LANG_EN_US)
        .set_icon_with_id(
            icon_path
                .to_str()
                .expect("application icon path must be valid UTF-8"),
            &manifest::APP_ICON_ID.to_string(),
        )
        .set_version_info(winresource::VersionInfo::FILEVERSION, ver_num)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, ver_num)
        .set("FileVersion", &ver_str)
        .set("ProductVersion", &ver_str)
        .set("ProductName", manifest::PRODUCT_NAME)
        .set("FileDescription", manifest::FILE_DESCRIPTION)
        .set("OriginalFilename", manifest::ORIGINAL_FILENAME)
        .set("InternalName", manifest::INTERNAL_NAME)
        .set("CompanyName", manifest::COMPANY_NAME)
        .set_manifest_file(
            manifest_path
                .to_str()
                .expect("OUT_DIR manifest path must be valid UTF-8"),
        );

    // Link only into the `op-reason` binary (`cargo:rustc-link-arg-bin=op-reason=...`), leaving integration test
    // harnesses untouched.
    res.compile_for("op-reason")
        .expect("could not compile and link Windows resources");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/manifest.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_resources();
    }
}
