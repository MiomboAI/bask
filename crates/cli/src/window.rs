//! Frames around the one being cleaned, traced once and kept while they are
//! needed. The noise filter looks a few frames ahead and back within a shot.

use em_post::denoise::REACH;
use std::collections::VecDeque;

/// A window that slides over the frames `0..frames` of a shot. A frame gets
/// the same neighbours wherever the rendering starts.
pub struct Window<T> {
    frames: usize,
    reach: usize,
    /// Number of the first frame kept.
    first: usize,
    kept: VecDeque<T>,
}

impl<T> Window<T> {
    pub fn new(frames: usize) -> Window<T> {
        Window { frames, reach: REACH, first: 0, kept: VecDeque::new() }
    }

    /// Every frame by itself.
    pub fn alone(frames: usize) -> Window<T> {
        Window { reach: 0, ..Window::new(frames) }
    }

    /// The frames around frame `f` and which of them it is. `make` is called
    /// for those that are missing, in order. `f` must not go back.
    pub fn around<E>(&mut self, f: usize, mut make: impl FnMut(usize) -> Result<T, E>) -> Result<(&[T], usize), E> {
        let from = f.saturating_sub(self.reach);
        self.kept.drain(..from.saturating_sub(self.first).min(self.kept.len()));
        self.first = from;
        for next in from + self.kept.len()..(f + self.reach + 1).min(self.frames) {
            self.kept.push_back(make(next)?);
        }
        Ok((self.kept.make_contiguous(), f - from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reaches two frames to each side.
    fn window(frames: usize) -> Window<usize> {
        Window { reach: 2, ..Window::new(frames) }
    }

    fn numbers(w: &mut Window<usize>, f: usize, made: &mut Vec<usize>) -> (Vec<usize>, usize) {
        let make = |k: usize| {
            made.push(k);
            Ok::<_, ()>(k)
        };
        let (kept, mid) = w.around(f, make).unwrap();
        (kept.to_vec(), mid)
    }

    #[test]
    fn a_frame_sees_the_same_neighbours_from_any_start() {
        let mut made = vec![];
        let mut whole = window(6);
        let all: Vec<_> = (0..6).map(|f| numbers(&mut whole, f, &mut made)).collect();
        assert_eq!(made, [0, 1, 2, 3, 4, 5], "each frame is traced once");
        assert_eq!(all[0], (vec![0, 1, 2], 0));
        assert_eq!(all[3], (vec![1, 2, 3, 4, 5], 2));
        assert_eq!(all[5], (vec![3, 4, 5], 2));
        for start in 1..6 {
            assert_eq!(numbers(&mut window(6), start, &mut vec![]), all[start]);
        }
        // Frames that were left out in between are not missed.
        let mut jump = window(20);
        numbers(&mut jump, 2, &mut vec![]);
        assert_eq!(numbers(&mut jump, 12, &mut vec![]), (vec![10, 11, 12, 13, 14], 2));
        assert_eq!(numbers(&mut Window::alone(6), 4, &mut vec![]), (vec![4], 0));
    }
}
