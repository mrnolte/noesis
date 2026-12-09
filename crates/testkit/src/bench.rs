//! Helpers of the `criterion` benchmarks of all crates.

use std::fmt::Display;
use std::time::{Duration, Instant};

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, SamplingMode};

/// Inputs from this size on take long per run and are measured with [`tune`]'s settings for large inputs.
pub const LARGE: usize = 1 << 20;

/// Sets the sampling of the next benchmarks of `group` for an input of `bytes`. Small inputs: 20 samples in about
/// 5 s. Large ones ([`LARGE`] and more) take up to seconds per run: ten samples of at least one run each (flat
/// sampling); criterion then notes that it needed longer than the target time.
pub fn tune(group: &mut BenchmarkGroup<'_, WallTime>, bytes: usize) {
    group.warm_up_time(Duration::from_secs(1));
    if bytes >= LARGE {
        group
            .sample_size(10)
            .sampling_mode(SamplingMode::Flat)
            .measurement_time(Duration::from_secs(10));
    } else {
        group
            .sample_size(20)
            .sampling_mode(SamplingMode::Auto)
            .measurement_time(Duration::from_secs(5));
    }
}

/// Runs `routine` `iters` times and returns the time spent in it; each result is dropped outside the measurement
/// (for `Bencher::iter_custom`).
pub fn time_each<T>(iters: u64, mut routine: impl FnMut() -> T) -> Duration {
    time_with(iters, || (), |()| routine())
}

/// Like [`time_each`], with an input that `setup` makes outside the measurement for each run.
pub fn time_with<I, T>(
    iters: u64,
    mut setup: impl FnMut() -> I,
    mut routine: impl FnMut(I) -> T,
) -> Duration {
    let mut total = Duration::ZERO;
    for _ in 0..iters {
        let input = setup();
        let start = Instant::now();
        let output = std::hint::black_box(routine(input));
        total += start.elapsed();
        drop(output);
    }
    total
}

/// `value`, or a panic naming `what`.
pub fn must<T, E: Display>(value: Result<T, E>, what: impl Display) -> T {
    match value {
        Ok(value) => value,
        Err(err) => panic!("{what}: {err}"),
    }
}

/// The file name of a corpus path, the benchmarks' parameter.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The Turtle files the benchmarks generate, as `(name, text)`: the first file of the data view benchmark (about
/// 1.2 MB) and the same eight times as large (about 10 MB).
pub fn generated_turtle() -> Vec<(&'static str, String)> {
    use crate::data_view_bench::{Sizes, files};
    vec![
        ("turtle-1.2mb", files(Sizes::default()).0),
        ("turtle-10mb", files(Sizes::scaled(8)).0),
    ]
}

/// A byte offset inside a word of `text` (a letter or digit after another one) at or after `from`, where typing
/// keeps a name or literal a name or literal; `None` if there is none.
pub fn offset_in_word(text: &str, from: usize, to: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    (from.max(1)..to.min(bytes.len()))
        .find(|&i| bytes[i - 1].is_ascii_alphanumeric() && bytes[i].is_ascii_alphanumeric())
}
