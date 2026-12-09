//! Writes the TypeScript bindings of the app to `ui/src/lib/api/bindings.ts` (`just bindings`).

fn main() {
    let path = app::bridge::bindings_path();
    match app::bridge::export_bindings(&path) {
        Ok(()) => println!("wrote {}", path.display()),
        Err(err) => {
            eprintln!("cannot write {}: {err}", path.display());
            std::process::exit(1);
        }
    }
}
