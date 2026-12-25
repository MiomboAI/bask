//! Data-parallel loops over std threads. Work is handed out by an atomic
//! counter; callers must not let results depend on which thread ran an item.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

static LIMIT: AtomicUsize = AtomicUsize::new(0);

/// Cap the number of worker threads (0 = one per hardware thread).
pub fn set_threads(n: usize) {
    LIMIT.store(n, Relaxed);
}

pub fn threads() -> usize {
    match LIMIT.load(Relaxed) {
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
        n => n,
    }
}

/// Run `f(state, i)` for every `i < n`. `init` builds one scratch state per thread.
pub fn for_each_init<S>(n: usize, init: impl Fn() -> S + Sync, f: impl Fn(&mut S, usize) + Sync) {
    let workers = threads().min(n);
    if workers <= 1 {
        let mut s = init();
        (0..n).for_each(|i| f(&mut s, i));
        return;
    }
    let next = AtomicUsize::new(0);
    let work = || {
        let mut s = init();
        loop {
            let i = next.fetch_add(1, Relaxed);
            if i >= n {
                break;
            }
            f(&mut s, i);
        }
    };
    std::thread::scope(|sc| {
        for _ in 1..workers {
            sc.spawn(work);
        }
        work();
    });
}

pub fn for_each(n: usize, f: impl Fn(usize) + Sync) {
    for_each_init(n, || (), |_, i| f(i));
}

/// Parallel map preserving order.
pub fn map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let out: Vec<Mutex<Option<T>>> = (0..n).map(|_| Mutex::new(None)).collect();
    for_each(n, |i| *out[i].lock().unwrap() = Some(f(i)));
    out.into_iter().map(|m| m.into_inner().unwrap().unwrap()).collect()
}

/// Parallel map that hands the items over, with their numbers.
pub fn map_into<A: Send, B: Send>(items: Vec<A>, f: impl Fn(usize, A) -> B + Sync) -> Vec<B> {
    let items: Vec<Mutex<Option<A>>> = items.into_iter().map(|a| Mutex::new(Some(a))).collect();
    map(items.len(), |i| f(i, items[i].lock().unwrap().take().expect("each item is taken once")))
}

/// Split `data` into chunks of `size` and process each with its chunk index.
pub fn chunks_mut<T: Send>(data: &mut [T], size: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let parts: Vec<Mutex<&mut [T]>> = data.chunks_mut(size).map(Mutex::new).collect();
    for_each(parts.len(), |i| f(i, &mut parts[i].lock().unwrap()));
}

/// Run two closures, the second on another thread when one is free.
pub fn join<A: Send, B: Send>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B + Send) -> (A, B) {
    if threads() <= 1 {
        return (a(), b());
    }
    std::thread::scope(|s| {
        let h = s.spawn(b);
        let ra = a();
        (ra, h.join().expect("worker panicked"))
    })
}
