//! Writes the data of the data view benchmark into a folder, by default `target/data-view-bench`:
//! `a.ttl` (imports `b.ttl`), `b.ttl` and the catalog. `just data-view-bench` runs it.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use testkit::data_view_bench::{Sizes, catalog, files};

fn main() -> ExitCode {
    let folder = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/data-view-bench"), PathBuf::from);
    let sizes = Sizes::default();
    let (a, b) = files(sizes);
    let written = fs::create_dir_all(&folder)
        .and_then(|()| fs::write(folder.join("a.ttl"), a))
        .and_then(|()| fs::write(folder.join("b.ttl"), b))
        .and_then(|()| fs::write(folder.join("catalog-v001.xml"), catalog()));
    match written {
        Ok(()) => {
            println!(
                "wrote {} ({} rows in the view of {})",
                folder.display(),
                sizes.rows(),
                testkit::data_view_bench::ENTITY
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("cannot write {}: {err}", folder.display());
            ExitCode::FAILURE
        }
    }
}
