//! The limit for ten alternating label edits on pinned corpus files; run in release mode.

#[path = "../benches/support/mod.rs"]
mod support;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[test]
#[ignore = "large corpus, release measurement"]
fn large_local_rules_within_200ms() {
    for path in ["fetched/go/go-base.owl", "fetched/go/chebi_import.owl"] {
        let mut fixture = support::Fixture::load(path);
        eprintln!("{path}: first build {:?}", fixture.build);
        let mut samples: Vec<_> = (0..10).map(|_| fixture.follow()).collect();
        samples.sort();
        eprintln!("{path}: median {:?}, max {:?}", samples[5], samples[9]);
        assert!(
            samples[9] <= std::time::Duration::from_millis(200),
            "{path}: {samples:?}"
        );
    }
}
