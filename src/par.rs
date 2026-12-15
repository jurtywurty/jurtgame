//! Spreading work over every CPU core with plain std threads.

use std::sync::atomic::{AtomicUsize, Ordering};

/// How many threads heavy work is split across. `JURTGAME_THREADS` overrides it (1 shows
/// how the web build, which has no threads, would fare).
pub fn threads() -> usize {
    if cfg!(target_arch = "wasm32") {
        return 1;
    }
    if let Some(n) = std::env::var("JURTGAME_THREADS").ok().and_then(|n| n.parse::<usize>().ok()) {
        return n.clamp(1, 32);
    }
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 32)
}

/// `f(0)..f(n)` computed on all cores, returned in order.
/// Threads take the next index as they finish, so uneven jobs still balance.
pub fn map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    // No threads in a browser, and no point in them with one core.
    if threads() == 1 {
        return (0..n).map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let (f, next) = (&f, &next);
    let parts: Vec<Vec<(usize, T)>> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads().min(n).max(1))
            .map(|_| {
                s.spawn(move || {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            return out;
                        }
                        out.push((i, f(i)));
                    }
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().expect("worker thread panicked")).collect()
    });
    let mut slots: Vec<Option<T>> = (0..n).map(|_| None).collect();
    for (i, v) in parts.into_iter().flatten() {
        slots[i] = Some(v);
    }
    slots.into_iter().map(|v| v.expect("every index is computed once")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn map_keeps_order_and_covers_every_index() {
        let v = super::map(1000, |i| i * 2);
        assert_eq!(v, (0..1000).map(|i| i * 2).collect::<Vec<_>>());
        assert!(super::map(0, |i| i).is_empty());
    }
}
