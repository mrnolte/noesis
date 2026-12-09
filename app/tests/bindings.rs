//! The TypeScript bindings in `ui/` are generated from the Rust types and must match them: a
//! changed Rust type without `just bindings` fails here, and with it `pnpm -C ui check` fails wherever the UI
//! uses the old shape.

use std::fs;

#[test]
fn typescript_bindings_are_current() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let fresh = dir.path().join("bindings.ts");
    app::bridge::export_bindings(&fresh).unwrap_or_else(|e| panic!("export: {e}"));
    let fresh = fs::read_to_string(&fresh).unwrap_or_else(|e| panic!("{e}"));
    let path = app::bridge::bindings_path();
    let checked_in = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; run `just bindings`", path.display()));
    assert!(
        fresh.replace("\r\n", "\n") == checked_in.replace("\r\n", "\n"),
        "{} is out of date; run `just bindings`",
        path.display()
    );
}
