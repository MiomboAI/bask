//! Large buffers that are used again. What many threads allocate and free one
//! by one stays with the allocator in pieces, and fresh memory has to be cleared
//! by the system page by page: a film, which needs the same sizes for every
//! frame, would pay for both again and again.

use std::sync::Mutex;

/// Buffers of fewer bytes are the allocator's business.
const LARGE: usize = 1 << 18;

/// Buffers that nobody needs at the moment, the longest unused first.
pub struct Spare<T>(Mutex<Vec<Vec<T>>>);

impl<T: Copy> Spare<T> {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Spare<T> {
        Spare(Mutex::new(Vec::new()))
    }

    /// A buffer of `n` values: whatever has been in it before, or `fresh`.
    pub fn take(&self, n: usize, fresh: T) -> Vec<T> {
        if n * size_of::<T>() >= LARGE {
            let mut spare = self.0.lock().unwrap();
            if let Some(k) = spare.iter().rposition(|v| v.len() == n) {
                return spare.remove(k);
            }
            // Others make room for it, so that never more is kept than has been
            // in use at once.
            let (mut gone, mut room) = (0, 0);
            while room < n && gone < spare.len() {
                room += spare[gone].len();
                gone += 1;
            }
            let gone: Vec<_> = spare.drain(..gone).collect();
            drop(spare);
            drop(gone);
        }
        vec![fresh; n]
    }

    /// Put a buffer back.
    pub fn give(&self, v: Vec<T>) {
        if v.len() * size_of::<T>() >= LARGE {
            self.0.lock().unwrap().push(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_more_is_kept_than_was_in_use_at_once() {
        let shelf = Spare::new();
        let kept = || shelf.0.lock().unwrap().iter().map(Vec::len).sum::<usize>();
        let n = LARGE / 4;
        let three = [n, n, 2 * n].map(|n| shelf.take(n, 1.0f32));
        three.into_iter().for_each(|v| shelf.give(v));
        assert_eq!(kept(), 4 * n);
        // One that is there comes back as it is, for one that is not others go.
        let mut again = shelf.take(2 * n, 0.0);
        assert!(again.iter().all(|v| *v == 1.0) && kept() == 2 * n);
        again[0] = 7.0;
        shelf.give(again);
        let other = shelf.take(n + 1, 0.0);
        assert!(other.iter().all(|v| *v == 0.0) && kept() + other.len() <= 4 * n);
        shelf.give(other);
        for i in 0..50 {
            shelf.give(shelf.take(n + 2 + i, 0.0));
            assert!(kept() <= 4 * n + 1, "{} after {i} sizes", kept());
        }
        // Small ones are none of its business.
        shelf.give(vec![0.0; 8]);
        assert!(shelf.0.lock().unwrap().iter().all(|v| v.len() >= n));
    }
}
