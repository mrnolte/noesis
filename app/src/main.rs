//! Desktop shell of the IDE; see the `app` library.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Faster than the system allocator when documents load in parallel.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    if let Err(err) = app::run(std::env::args().skip(1)) {
        eprintln!("noesis: {err}");
        std::process::exit(1);
    }
}
