//! Tauri reads `tauri.conf.json` and the capabilities at build time.
//!
//! On Windows the application manifest (Common Controls 6) is embedded by the linker into every executable, test
//! executables included: tauri-build embeds it into the binaries only, and a test that links Tauri then fails to
//! start with `STATUS_ENTRYPOINT_NOT_FOUND`.

use std::env;
use std::path::Path;

fn main() {
    // Reruns when another checkout built into the same `target/` (`.cargo/config.toml`).
    println!("cargo:rerun-if-env-changed=NOESIS_CHECKOUT");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc");
    let mut windows = tauri_build::WindowsAttributes::new();
    if msvc {
        windows = tauri_build::WindowsAttributes::new_without_app_manifest();
        // Read when the script runs, not when it is compiled: checkouts sharing `target/` share the compiled script.
        let dir = env::var_os("CARGO_MANIFEST_DIR")
            .unwrap_or_else(|| panic!("cargo sets CARGO_MANIFEST_DIR"));
        let manifest = Path::new(&dir).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .unwrap_or_else(|err| panic!("tauri-build: {err:#}"));
}
