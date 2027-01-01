//! Which lines of a grid are laid: most of a form is sound, and lines through that tell
//! nothing.

use std::ops::Range;

/// Lines of a grid that are to be laid.
pub struct Marks {
    many: [usize; 2],
    /// One bit for each. Every row begins a word of its own, and is so many long.
    bits: Vec<u64>,
    row: usize,
}

impl Marks {
    pub fn none(many: [usize; 2]) -> Marks {
        let row = many[0].div_ceil(64);
        Marks { many, bits: vec![0; row * many[1]], row }
    }

    pub fn all(many: [usize; 2]) -> Marks {
        let mut all = Marks::none(many);
        (0..many[1]).for_each(|y| all.lay(y, 0..many[0]));
        all
    }

    /// These of one row.
    pub fn lay(&mut self, y: usize, x: Range<usize>) {
        for (w, part) in words(&x) {
            self.bits[y * self.row + w] |= part;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.bits.iter().all(|w| *w == 0)
    }

    /// Those beside them as well.
    pub fn spread(mut self) -> Marks {
        let row = self.row;
        if self.is_empty() {
            return self;
        }
        for line in self.bits.chunks_mut(row) {
            let mut left = 0;
            for w in 0..row {
                let own = line[w];
                let right = line.get(w + 1).map_or(0, |next| next << 63);
                line[w] = own | own << 1 | own >> 1 | left | right;
                left = own >> 63;
            }
            // Beyond the end of a row there is none.
            line[row - 1] &= u64::MAX >> ((64 - self.many[0] % 64) % 64);
        }
        let mut below = vec![0; row];
        for k in 0..self.bits.len() {
            let own = self.bits[k];
            self.bits[k] = own | below[k % row] | self.bits.get(k + row).copied().unwrap_or(0);
            below[k % row] = own;
        }
        self
    }
}

/// The words of a row that a part of it is in, and which bits of each.
fn words(x: &Range<usize>) -> impl Iterator<Item = (usize, u64)> {
    let (from, to) = (x.start, x.end.max(x.start + 1) - 1);
    let all = if x.is_empty() { 0..0 } else { from / 64..to / 64 + 1 };
    all.map(move |w| {
        let first = if w == from / 64 { from % 64 } else { 0 };
        let last = if w == to / 64 { to % 64 } else { 63 };
        (w, (u64::MAX << first) & (u64::MAX >> (63 - last)))
    })
}

/// Lines that are laid, by their numbers, one row after the other.
pub struct Cells {
    marks: Marks,
    /// How many there are before those of each word.
    before: Vec<u32>,
    pub count: usize,
    /// How many blocks of `BLOCK` by `BLOCK` with any are to the left of each and below it.
    blocks: Vec<u32>,
    wide: usize,
}

const BLOCK: usize = 8;

impl From<Marks> for Cells {
    fn from(marks: Marks) -> Cells {
        let mut count = 0;
        let before = marks.bits.iter().map(|w| {
            count += w.count_ones() as usize;
            count as u32 - w.count_ones()
        });
        let before = before.collect();
        let wide = marks.row * (64 / BLOCK) + 1;
        let mut blocks = vec![0; wide];
        for rows in marks.bits.chunks(BLOCK * marks.row.max(1)) {
            let mut sum = 0;
            blocks.push(0);
            for w in 0..marks.row {
                let any = rows.iter().skip(w).step_by(marks.row).fold(0, |a, b| a | b);
                for part in any.to_le_bytes() {
                    sum += u32::from(part != 0);
                    blocks.push(blocks[blocks.len() - wide] + sum);
                }
            }
        }
        Cells { marks, before, count, blocks, wide }
    }
}

impl Cells {
    /// The number of a line, if it is laid.
    pub fn number(&self, [x, y]: [usize; 2]) -> Option<usize> {
        let (k, bit) = (y * self.marks.row + x / 64, 1u64 << (x % 64));
        (self.marks.bits[k] & bit != 0).then(|| self.of(k, bit))
    }

    fn of(&self, word: usize, bit: u64) -> usize {
        self.before[word] as usize + (self.marks.bits[word] & (bit - 1)).count_ones() as usize
    }

    /// Whether there may be any in these columns and rows. If not there is none.
    pub fn any(&self, x: &Range<usize>, y: &Range<usize>) -> bool {
        let [left, right] = [x.start / BLOCK, x.end.div_ceil(BLOCK)];
        let [low, high] = [y.start / BLOCK, y.end.div_ceil(BLOCK)].map(|y| &self.blocks[y * self.wide..]);
        high[right] + low[left] != high[left] + low[right]
    }

    /// Those of a part of a row, with their numbers.
    pub fn among(&self, y: usize, x: Range<usize>) -> impl Iterator<Item = (usize, usize)> + '_ {
        let row = y * self.marks.row;
        let mut words = words(&x);
        let (mut w, mut left) = (0, 0);
        std::iter::from_fn(move || {
            while left == 0 {
                let (next, part) = words.next()?;
                (w, left) = (next, self.marks.bits[row + next] & part);
            }
            let bit = left & left.wrapping_neg();
            left ^= bit;
            Some((64 * w + bit.trailing_zeros() as usize, self.of(row + w, bit)))
        })
    }

    /// Where all of them are.
    pub fn places(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        (0..self.marks.many[1]).flat_map(move |y| self.among(y, 0..self.marks.many[0]).map(move |(x, _)| [x, y]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_keep_their_numbers_and_spread_to_every_side() {
        let few = || {
            let mut marks = Marks::none([130, 4]);
            marks.lay(1, 62..66);
            marks.lay(3, 129..130);
            marks
        };
        let cells = Cells::from(few());
        assert_eq!([[62, 1], [65, 1], [129, 3], [66, 1], [62, 2]].map(|at| cells.number(at)), [Some(0), Some(3), Some(4), None, None]);
        assert_eq!((cells.count, cells.among(1, 64..130).collect::<Vec<_>>()), (5, vec![(64, 2), (65, 3)]));
        let cells = Cells::from(few().spread());
        assert_eq!(cells.count, 3 * 6 + 2 * 2);
        assert_eq!(cells.places().filter(|[_, y]| *y == 0).collect::<Vec<_>>(), (61..67).map(|x| [x, 0]).collect::<Vec<_>>());
        assert!(cells.places().zip(0..).all(|(at, k)| cells.number(at) == Some(k)));
        assert_eq!(Cells::from(Marks::all([130, 4])).places().count(), 520);
    }
}
