//! Work on large documents spread over the cores: span mapping and building a source text.

use std::thread;

/// Items per thread below which the work stays on one thread.
pub(crate) const PARALLEL_CHUNK: usize = 8192;

/// `f` over chunks of `items`, on several threads if `items` are many, with the results in order. A chunk whose
/// thread panics is done again on the calling thread.
pub(crate) fn map_chunks<T, R>(items: &[T], f: impl Fn(&[T]) -> Vec<R> + Sync) -> Vec<R>
where
    T: Sync,
    R: Send,
{
    let threads = threads();
    if threads <= 1 || items.len() <= PARALLEL_CHUNK {
        return f(items);
    }
    let size = items.len().div_ceil(threads).max(PARALLEL_CHUNK);
    let f = &f;
    thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(size)
            .map(|chunk| (chunk, scope.spawn(move || f(chunk))))
            .collect();
        handles
            .into_iter()
            .flat_map(|(chunk, handle)| handle.join().unwrap_or_else(|_| f(chunk)))
            .collect()
    })
}

/// The number of threads work is spread over: one per core.
pub(crate) fn threads() -> usize {
    thread::available_parallelism().map_or(1, |n| n.get())
}

/// `f` on each of `items`, on up to `threads` threads, with the results in order. Unlike [`map_chunks`] it spreads
/// even a few items, for items that each take long (parsing a segment). A part whose thread panics is done again on
/// the calling thread.
pub(crate) fn map_each<T, R>(items: &[T], threads: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R>
where
    T: Sync,
    R: Send,
{
    if threads <= 1 || items.len() <= 1 {
        return items.iter().map(&f).collect();
    }
    let size = items.len().div_ceil(threads);
    let f = &f;
    thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(size)
            .map(|part| {
                (
                    part,
                    scope.spawn(move || part.iter().map(f).collect::<Vec<_>>()),
                )
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|(part, handle)| {
                handle
                    .join()
                    .unwrap_or_else(|_| part.iter().map(f).collect())
            })
            .collect()
    })
}

/// Splits `items`, sorted by `key`, into up to one part per core, without splitting a run of equal keys.
pub(crate) fn split_runs<T, K: PartialEq>(items: &[T], key: impl Fn(&T) -> K) -> Vec<&[T]> {
    let threads = threads();
    if threads <= 1 || items.len() <= PARALLEL_CHUNK {
        return vec![items];
    }
    let size = items.len().div_ceil(threads).max(PARALLEL_CHUNK);
    let mut parts = Vec::new();
    let mut start = 0;
    while start < items.len() {
        let mut end = (start + size).min(items.len());
        while end < items.len() && key(&items[end - 1]) == key(&items[end]) {
            end += 1;
        }
        parts.push(&items[start..end]);
        start = end;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_chunks_keeps_the_order() {
        let items: Vec<usize> = (0..100_000).collect();
        let doubled = map_chunks(&items, |chunk| chunk.iter().map(|i| i * 2).collect());
        assert_eq!(doubled, items.iter().map(|i| i * 2).collect::<Vec<_>>());
    }

    #[test]
    fn split_runs_keeps_equal_keys_together() {
        let items: Vec<usize> = (0..100_000).map(|i| i / 7).collect();
        let parts = split_runs(&items, |i| *i);
        assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), items.len());
        for pair in parts.windows(2) {
            assert_ne!(pair[0].last(), pair[1].first());
        }
    }
}
