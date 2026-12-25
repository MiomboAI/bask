//! A small stack that costs nothing to create, for tree walks that run
//! millions of times a second.

use std::mem::MaybeUninit;

pub struct Stack<T: Copy, const N: usize> {
    items: [MaybeUninit<T>; N],
    len: usize,
}

impl<T: Copy, const N: usize> Default for Stack<T, N> {
    #[inline(always)]
    fn default() -> Self {
        Stack { items: [const { MaybeUninit::uninit() }; N], len: 0 }
    }
}

impl<T: Copy, const N: usize> Stack<T, N> {
    #[inline(always)]
    pub fn push(&mut self, v: T) {
        self.items[self.len].write(v);
        self.len += 1;
    }
    #[inline(always)]
    pub fn pop(&mut self) -> Option<T> {
        self.len = self.len.checked_sub(1)?;
        // Everything below `len` has been written.
        Some(unsafe { self.items[self.len].assume_init() })
    }
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.len
    }
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Let the top entry sink to its place among those from `base` up, which
    /// are in order: entries for which `before(top, entry)` holds stay above.
    #[inline(always)]
    pub fn sink(&mut self, base: usize, before: impl Fn(&T, &T) -> bool) {
        let live = &mut self.items[..self.len];
        let mut k = live.len() - 1;
        while k > base {
            let (a, b) = unsafe { (live[k].assume_init(), live[k - 1].assume_init()) };
            if !before(&a, &b) {
                break;
            }
            live.swap(k, k - 1);
            k -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_order() {
        let mut s: Stack<u32, 8> = Stack::default();
        s.push(100);
        for v in [3, 9, 1, 5] {
            s.push(v);
            // Largest first, so the smallest is popped next.
            s.sink(1, |a, b| a > b);
        }
        assert_eq!(s.len(), 5);
        assert_eq!(std::iter::from_fn(|| s.pop()).collect::<Vec<_>>(), [1, 3, 5, 9, 100]);
        assert!(s.is_empty());
    }

    #[test]
    #[should_panic]
    fn overflow_is_caught() {
        let mut s: Stack<u32, 2> = Stack::default();
        (0..3).for_each(|v| s.push(v));
    }
}
