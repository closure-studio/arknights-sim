//! The offline Arknights battle engine is being rewritten based on evidence from reverse engineering the native client.

pub mod engine;
mod entity;
mod math;
pub mod nodes;
mod parts;
mod read;
mod sort;
pub mod stage;
pub mod trace;

/// In input order, each worker taking the next item when ready.
pub fn each<T: Sync, R: Send + Sync>(all: &[T], load: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    let next = AtomicUsize::new(0);
    let made: Vec<_> = all.iter().map(|_| OnceLock::new()).collect();
    let work = || {
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = all.get(i) else { break };
            made[i].get_or_init(|| load(one));
        }
    };
    thread::scope(|scope| {
        let cores = thread::available_parallelism().map_or(1, |n| n.get());
        for _ in 0..cores.min(all.len()) {
            scope.spawn(work);
        }
    });
    let made = made.into_iter().map(OnceLock::into_inner);
    made.map(|made| made.expect("one result for each"))
        .collect()
}
