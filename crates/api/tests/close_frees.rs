//! What a project holds ends with it: after closing, the memory of its model, findings and indexes is free again,
//! while the core goes on.

use api::{CloseOptions, Core, OpenOptions};
use camino::Utf8PathBuf;

/// The allocator of the binaries, counted.
#[global_allocator]
static GLOBAL: cap::Cap<mimalloc::MiMalloc> = cap::Cap::new(mimalloc::MiMalloc, usize::MAX);

#[test]
fn closing_a_project_frees_what_it_held() {
    let folder = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("acme-mfg"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    // The words of the app load on their first use and stay for the process; they belong to no project.
    let _ = api::foreign("").english();
    let before = GLOBAL.allocated();
    core.open_project(&folder, &options)
        .unwrap_or_else(|e| panic!("{folder}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let problems = core.check().unwrap_or_else(|e| panic!("{e}"));
    drop(problems);
    let open = GLOBAL.allocated().saturating_sub(before);
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    // Tasks of the project may still wind down: the memory has to be free within a while.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let left = GLOBAL.allocated().saturating_sub(before);
        if left * 10 < open {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{left} bytes of {open} still held after closing"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
