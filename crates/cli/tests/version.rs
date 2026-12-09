//! Smoke tests for the `noesis` binary.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_noesis");

#[test]
fn cli_prints_version() {
    let output = Command::new(BIN)
        .arg("--version")
        .output()
        .expect("noesis starts");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert_eq!(stdout.trim(), concat!("noesis ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn cli_rejects_unknown_arguments() {
    let output = Command::new(BIN)
        .arg("--no-such-flag")
        .output()
        .expect("noesis starts");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(stderr.contains("Usage: noesis"), "stderr: {stderr}");
}
