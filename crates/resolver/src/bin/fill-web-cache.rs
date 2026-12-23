//! Puts files into a web cache as if they had just been loaded from the web, for a run of the app that is not to ask
//! the network (the UI tests, with a profile of their own).
//!
//! `fill-web-cache <cache folder> [<address> <content type> <file>]…`

use std::fs;
use std::process::ExitCode;
use std::time::SystemTime;

use camino::Utf8PathBuf;
use resolver::{Cache, Response};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((folder, files)) = args
        .split_first()
        .filter(|(_, files)| files.len().is_multiple_of(3))
    else {
        eprintln!("usage: fill-web-cache <cache folder> [<address> <content type> <file>]…");
        return ExitCode::from(2);
    };
    let cache = Cache::new(Utf8PathBuf::from(folder));
    for entry in files.chunks(3) {
        let [address, content_type, file] = entry else {
            continue;
        };
        let stored = fs::read(file).and_then(|bytes| {
            cache.store(
                &Response {
                    requested: address,
                    iri: address,
                    bytes: bytes.into(),
                    content_type: Some(content_type.clone()),
                    ..Response::default()
                },
                SystemTime::now(),
            )
        });
        if let Err(err) = stored {
            eprintln!("cannot store {file} as {address}: {err}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
