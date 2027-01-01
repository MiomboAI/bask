//! Pictures that are changed line by line where they lie, each line by itself or made of those
//! around it as they have been. A second picture to write to would do as well, but a large one costs
//! more to come by than to fill.

use em_base::{par, Fx8, V3x8, LANES, V3};

/// How far filters look beyond the ends of a line.
const ROOM: usize = 2;

/// A line with each of its three colours by itself, so that eight pixels from anywhere are at hand.
/// It goes on beyond either end as it ends there, as far as filters look.
#[derive(Clone)]
pub struct Line {
    pixels: usize,
    colours: [Vec<f32>; 3],
}

impl Line {
    pub fn new(pixels: usize) -> Line {
        // Whoever reads eight at a time does not stop at the end.
        Line { pixels, colours: [0; 3].map(|_| vec![0.0; pixels + 2 * ROOM + 3 * LANES]) }
    }

    /// Make it of what there is for eight pixels from one on.
    #[inline(always)]
    pub fn fill(&mut self, of: impl Fn(usize) -> V3x8) {
        let [x, y, z] = &mut self.colours;
        for from in (0..self.pixels).step_by(LANES) {
            let c = of(from);
            c.x.store(&mut x[ROOM + from..]);
            c.y.store(&mut y[ROOM + from..]);
            c.z.store(&mut z[ROOM + from..]);
        }
        let end = ROOM + self.pixels;
        for c in &mut self.colours {
            let (first, last) = (c[ROOM], c[end - 1]);
            c[..ROOM].fill(first);
            c[end..end + ROOM].fill(last);
        }
    }

    /// Eight pixels from `x` on, which may lie before the first.
    #[inline(always)]
    pub fn at(&self, x: isize) -> V3x8 {
        let [r, g, b] = self.colours.each_ref().map(|c| Fx8::load(&c[ROOM.wrapping_add_signed(x)..]));
        V3x8 { x: r, y: g, z: b }
    }

    /// Those with these numbers.
    #[inline(always)]
    pub fn of(&self, pixels: &[u32; LANES]) -> V3x8 {
        let [r, g, b] = self.colours.each_ref().map(|c| Fx8::load_at(&c[ROOM..], pixels));
        V3x8 { x: r, y: g, z: b }
    }

    /// Let it run the other way round.
    pub fn turn(&mut self) {
        self.colours.iter_mut().for_each(|c| c[..self.pixels + 2 * ROOM].reverse());
    }

    fn read(&mut self, px: &[V3]) {
        self.fill(|x| V3x8::load(&px[x..]));
    }
}

/// Lines as they have been before any was changed, as far as they are needed around one of them:
/// each at its number in turns.
pub struct Old(Vec<Line>);

impl Old {
    pub fn line(&self, y: usize) -> &Line {
        &self.0[y % self.0.len()]
    }
}

/// How many lines a thread changes in one go, of a picture `w` by `h`: all if there is
/// but one thread or the picture is small, and else enough that spawning threads and reading
/// around each run do not matter.
fn share(w: usize, h: usize) -> usize {
    match par::threads() {
        1 => h.max(1),
        _ if w * h < 32_768 => h.max(1),
        n => h.div_ceil(n).max(32),
    }
}

/// Let `f` write every line of a picture `w` pixels wide by itself, given its number. What it needs
/// beside that is made for a run of lines, by `from` for those from one on.
pub fn each<S>(px: &mut [V3], w: usize, from: impl Fn(usize) -> S + Sync, f: impl Fn(&mut S, usize, &mut [V3]) + Sync) {
    let h = px.len() / w;
    let tall = share(w, h);
    if tall >= h {
        let mut own = from(0);
        px.chunks_exact_mut(w).enumerate().for_each(|(y, line)| f(&mut own, y, line));
        return;
    }
    par::chunks_mut(px, w * tall, |part, lines| {
        let mut own = from(part * tall);
        (part * tall..).zip(lines.chunks_exact_mut(w)).for_each(|(y, line)| f(&mut own, y, line));
    });
}

/// The same with the pixels of a line in eights.
pub fn eights<S>(px: &mut [V3], w: usize, from: impl Fn(usize) -> S + Sync, f: impl Fn(&mut S, usize, &mut [V3x8]) + Sync) {
    each(px, w, |y| (from(y), vec![V3x8::zero(); w.div_ceil(LANES)]), |(own, eights), y, line| {
        eights.iter_mut().zip(line.chunks(LANES)).for_each(|(c, px)| *c = V3x8::load(px));
        f(own, y, eights);
        eights.iter().zip(line.chunks_mut(LANES)).for_each(|(c, px)| c.store(px));
    });
}

/// Let `f` change every line of a picture `w` pixels wide. It gets what `with` makes for a run of
/// them, the number of the line, all lines that are no further than `reach` from it as they have
/// been, and the line itself.
pub fn change<S>(px: &mut [V3], w: usize, reach: usize, with: impl Fn() -> S + Sync, f: impl Fn(&mut S, usize, &Old, &mut [V3]) + Sync) {
    let h = px.len() / w;
    if h == 0 {
        return;
    }
    let tall = share(w, h);
    if tall >= h {
        let mut old = Old(vec![Line::new(w); 2 * reach + 1]);
        let mut own = with();
        let mut next = 0;
        for j in 0..h {
            while next <= j + reach && next < h {
                old.0[next % (2 * reach + 1)].read(&px[next * w..][..w]);
                next += 1;
            }
            f(&mut own, j, &old, &mut px[j * w..][..w]);
        }
        return;
    }
    // What lies around the lines of one thread is read before another changes it.
    let around = |from: usize| {
        let to = (from + tall).min(h);
        let mut old = Old(vec![Line::new(w); 2 * reach + 1]);
        let mut below = vec![Line::new(w); (h - to).min(reach)];
        (from.saturating_sub(reach)..from).for_each(|y| old.0[y % (2 * reach + 1)].read(&px[y * w..][..w]));
        below.iter_mut().zip(to..).for_each(|(line, y)| line.read(&px[y * w..][..w]));
        (old, below)
    };
    let around: Vec<_> = (0..h).step_by(tall).map(around).collect();
    let parts = px.chunks_mut(tall * w).zip(around).collect();
    par::map_into(parts, |part, (lines, (mut old, mut below))| {
        let (from, tall) = (part * tall, lines.len() / w);
        let mut own = with();
        // Up to so far they have been read.
        let mut next = 0;
        for j in 0..tall {
            while next <= j + reach && next < tall + below.len() {
                let line = &mut old.0[(from + next) % (2 * reach + 1)];
                match next.checked_sub(tall) {
                    Some(k) => std::mem::swap(line, &mut below[k]),
                    None => line.read(&lines[next * w..][..w]),
                }
                next += 1;
            }
            f(&mut own, from + j, &old, &mut lines[j * w..][..w]);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever changes a line sees those around it as if none had been changed, on however many
    /// threads.
    #[test]
    fn lines_are_made_of_those_that_were() {
        for (w, h) in [(5, 131), (256, 131)] {
            let before: Vec<V3> = (0..w * h).map(|i| V3::new(1.0, 2.0, 3.0) * (i * i % 97) as f32).collect();
            for reach in [0, 1, 3] {
                let around = |y: usize| y.saturating_sub(reach)..(y + reach + 1).min(h);
                let mut px = before.clone();
                change(&mut px, w, reach, || (), |_, y, old, line| {
                    for x in (0..w).step_by(LANES) {
                        let sum = around(y).fold(V3x8::zero(), |s, y| s + old.line(y).at(x as isize));
                        sum.store(&mut line[x..]);
                    }
                });
                let want = |i: usize| around(i / w).fold(V3::ZERO, |s, y| s + before[y * w + i % w]);
                assert!((0..w * h).all(|i| px[i] == want(i)), "{w}x{h}, {reach} lines away");
            }
        }
    }

    #[test]
    fn a_line_goes_on_as_it_ends() {
        for n in [1, 7, 8, 19] {
            let mut line = Line::new(n);
            line.fill(|x| V3x8::from_lanes(|l| V3::new(1.0, 10.0, 100.0) * (x + l + 1) as f32));
            let at = |x: isize| V3::new(1.0, 10.0, 100.0) * (x.clamp(0, n as isize - 1) + 1) as f32;
            let end = (n + ROOM) as isize;
            for from in -(ROOM as isize)..end {
                assert!((0..8).filter(|l| from + l < end).all(|l| line.at(from).lane(l as usize) == at(from + l)), "{n} pixels, from {from}");
            }
            assert_eq!(line.of(&[0; 8]).lane(7), at(0));
        }
    }
}
