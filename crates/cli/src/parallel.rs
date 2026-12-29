//! Runs work on multiple threads.

use std::{
    panic::resume_unwind,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

const MAX_THREADS: usize = 8;

/// Starting a thread takes time, so do it only if there are this many items for each.
const MIN_ITEMS_PER_THREAD: usize = 8;

/// Same as the thread that runs the CLI (see `crates/napi`).
const STACK_SIZE: usize = 8 * 1024 * 1024;

/// Maps items with multiple threads. Results are in the order of items.
pub fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    map_with(items, MIN_ITEMS_PER_THREAD, f)
}

/// Same as `parallel_map`, but for items that take much longer than starting a thread.
/// Items are claimed by threads in order.
pub fn parallel_map_slow<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    map_with(items, 1, f)
}

fn map_with<T: Sync, R: Send>(
    items: &[T],
    min_items_per_thread: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    // This is an error on platforms without threads.
    let threads = thread::available_parallelism()
        .map_or(1, |n| n.get().min(MAX_THREADS))
        .min(items.len() / min_items_per_thread);
    let next = AtomicUsize::new(0);
    let run = || {
        let mut results = vec![];
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                return results;
            };
            results.push((index, f(item)));
        }
    };
    let mut results = thread::scope(|scope| {
        // If a thread cannot be started, go on with the ones that are there.
        let others: Vec<_> = (1..threads)
            .map_while(|_| {
                thread::Builder::new()
                    .stack_size(STACK_SIZE)
                    .spawn_scoped(scope, run)
                    .ok()
            })
            .collect();
        let mut results = run();
        for thread in others {
            results.extend(thread.join().unwrap_or_else(|panic| resume_unwind(panic)));
        }
        results
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::{parallel_map, parallel_map_slow};

    #[test]
    fn keeps_order() {
        for len in [0, 1, 100, 1000] {
            let items: Vec<usize> = (0..len).collect();
            let expected: Vec<usize> = items.iter().map(|n| n * 2).collect();
            assert_eq!(parallel_map(&items, |n| n * 2), expected);
            assert_eq!(parallel_map_slow(&items, |n| n * 2), expected);
        }
    }
}
