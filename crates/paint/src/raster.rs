//! Pieces to samples: what lies nearest at four places in every pixel.
//!
//! The picture is made from the top down, a few rows at a time and all of them in the same small buffer: to
//! come by memory that nobody has used yet takes longer than to paint in it. So pieces wait in a list for the band
//! of rows in which they begin, and are made ready only when something of them can be seen there.
//!
//! A row is divided into blocks of eight pixels. As long as one piece fills all of a block, only its number is
//! written down and how near it comes there, and that is done for eight blocks at a time. Samples are laid out
//! where edges run.

use crate::ink::Depth;
use crate::piece::{least, line, most, Corner, Piece, Samples, LINES, RAMP};
use em_base::{Fx8, Ix8, Mx8, LANES};
use std::array::from_fn;
use std::mem::take;
use std::ops::Range;

/// Rows of pixels that are painted together, and those above them that are still known.
pub const ROWS: usize = 8;
const ABOVE: usize = 2;
const KEPT: usize = ROWS + ABOVE;
/// Pieces for which there is room from the start. More would have to be copied, and in most pictures no more are in one band.
const AT_ONCE: usize = 260;
/// After so many blocks painted it pays to look again how far away the farthest thing is that shows.
const OFTEN: usize = 64;

/// The end of a list of pieces, and the mark of a block that no single one fills.
const NONE: u32 = u32::MAX;
/// The piece that stands for what is behind everything.
const NOTHING: u32 = 0;

/// When a piece has its turn among those that begin in the same band. What is near comes first: the rest is hidden then before it costs
/// anything.
#[derive(Copy, Clone, PartialEq)]
pub enum Turn {
    /// It is in the nearer half of what it belongs to, or in the farther one.
    First,
    Second,
    /// One sees its back, and most of those are hidden by what they belong to.
    Last,
}

/// A piece whose rows have not come yet.
struct Waiting {
    corners: [u32; 4],
    number: u32,
    /// The next one that begins in the same band.
    next: u32,
}

pub struct Raster {
    h: usize,
    /// Blocks in a row, and how many there is room for: one before the first, and enough after the last to look at eight at a time.
    blocks: usize,
    room: usize,
    pub corners: Vec<Corner>,
    waiting: Vec<Waiting>,
    /// The first piece that begins in every band, for each turn.
    begins: [Vec<u32>; 3],
    /// Pieces that are ready, and which numbers are free for others.
    ready: Vec<Piece>,
    free: Vec<u32>,
    /// Those that go on below the band at hand, and those that have ended in it and in the one before but fill
    /// blocks there.
    live: [Vec<u32>; 3],
    ended: [Vec<u32>; 2],
    /// Whether the piece at hand fills any block.
    filled: bool,
    /// The piece that fills each block of the rows that are known, the one whose samples were laid out there last, and whether
    /// all pieces that show in it are flat.
    whole: Vec<u32>,
    laid: Vec<u32>,
    flat: Vec<bool>,
    /// Between which depths what is in a block lies.
    least: Vec<f32>,
    most: Vec<f32>,
    /// The farthest that anything shows in a block of any row of the band, and how many blocks have been painted since
    /// that was found out.
    floor: Vec<f32>,
    since: usize,
    samples: Vec<Samples>,
    /// The band to be painted next.
    band: usize,
}

/// A block, and what counts for the edges in it: the one left of it, the one above, and the one above that.
pub struct Around<'a> {
    pub own: &'a Samples,
    pub left: &'a Samples,
    pub above: &'a Samples,
    pub next: &'a Samples,
    /// All pieces that show in it are flat.
    pub flat: bool,
}

/// A row that is known, and where its first block is kept.
#[derive(Copy, Clone)]
struct Known {
    y: usize,
    at: usize,
}

/// A row, the one above it and the one above that. Over the edge of the picture it goes on as in a mirror: what is uneven has as many
/// lines on it there as anywhere.
#[derive(Copy, Clone)]
pub struct Row {
    own: Known,
    above: Known,
    next: Known,
}

/// Bytes that so many corners and pieces take while they wait for their rows.
pub fn bytes(corners: usize, pieces: usize) -> usize {
    corners * size_of::<Corner>() + pieces * size_of::<Waiting>()
}

impl Raster {
    /// For a picture of `w` by `h` pixels.
    pub fn new(w: usize, h: usize) -> Raster {
        let blocks = w.div_ceil(LANES);
        let room = 1 + blocks.next_multiple_of(LANES) + LANES;
        let bands = h.div_ceil(ROWS);
        Raster {
            h,
            blocks,
            room,
            corners: vec![],
            waiting: vec![],
            begins: from_fn(|_| vec![NONE; bands]),
            ready: vec![],
            free: vec![],
            live: from_fn(|_| vec![]),
            ended: [vec![], vec![]],
            filled: false,
            whole: vec![],
            laid: vec![],
            flat: vec![],
            least: vec![],
            most: vec![],
            floor: vec![],
            since: 0,
            samples: vec![],
            band: 0,
        }
    }

    /// Come by all that is needed to paint. That is done when the first band is wanted, so that a picture below others gets
    /// what those have given back.
    fn begin(&mut self) {
        let count = KEPT * self.room;
        self.ready.reserve(AT_ONCE);
        self.ready.push(Piece::nothing());
        self.whole.resize(count, NOTHING);
        self.laid.resize(count, NONE);
        self.flat.resize(count, true);
        self.least.resize(count, 0.0);
        self.most.resize(count, 0.0);
        self.floor.resize(self.blocks.next_multiple_of(LANES), 0.0);
        self.samples.resize(count, Samples::nothing());
    }

    /// Make room for so many more corners and pieces.
    pub fn expect(&mut self, corners: usize, pieces: usize) {
        self.corners.reserve(corners);
        self.waiting.reserve(pieces);
    }

    /// Take a piece between four corners in a row, of which the last two are the same if it has three. Of those that begin in the same
    /// band and have the same turn the one added last is painted first.
    #[inline(always)]
    pub fn add(&mut self, corners: [u32; 4], number: u32, turn: Turn) {
        let all = self.between(corners);
        let in_picture = |y: f32| line(y).clamp(0.0, (self.h * LINES) as f32);
        let (first, end) = (in_picture(least(all, |c| c.y)), in_picture(most(all, |c| c.y)));
        // Of a fine mesh many lie between two lines.
        if first < end {
            let begin = &mut self.begins[turn as usize][first as usize / (LINES * ROWS)];
            self.waiting.push(Waiting { corners, number, next: *begin });
            *begin = self.waiting.len() as u32 - 1;
        }
    }

    /// The four corners with these numbers.
    #[inline(always)]
    pub fn between(&self, [a, b, c, d]: [u32; 4]) -> [&Corner; 4] {
        let all = &self.corners[..];
        [&all[a as usize], &all[b as usize], &all[c as usize], &all[d as usize]]
    }

    /// Where the first block of a row is kept.
    #[inline(always)]
    fn at(&self, row: usize) -> usize {
        row % KEPT * self.room + 1
    }

    #[inline(always)]
    pub fn row(&self, row: usize) -> Row {
        let up = |by: usize| {
            let y = row.abs_diff(by).min(self.h - 1);
            Known { y, at: self.at(y) }
        };
        Row { own: up(0), above: up(1), next: up(2) }
    }

    /// Paint the next band and tell its rows. None if the picture is complete.
    pub fn band(&mut self) -> Option<Range<usize>> {
        let band = self.band;
        if band * ROWS >= self.h {
            return None;
        }
        if band == 0 {
            self.begin();
        }
        let rows = band * ROWS..((band + 1) * ROWS).min(self.h);
        for row in rows.clone() {
            let all = self.at(row)..self.at(row) + self.blocks;
            self.whole[all.clone()].fill(NOTHING);
            self.laid[all.clone()].fill(NONE);
            self.flat[all.clone()].fill(true);
            self.least[all.clone()].fill(0.0);
            self.most[all].fill(0.0);
        }
        self.free.append(&mut self.ended[1]);
        self.ended.swap(0, 1);
        for turn in [Turn::First, Turn::Second, Turn::Last] {
            self.sound(&rows);
            let mut live = take(&mut self.live[turn as usize]);
            live.retain(|&id| self.show(id, &rows));
            let mut next = std::mem::replace(&mut self.begins[turn as usize][band], NONE);
            while next != NONE {
                let Waiting { corners, number, next: after } = self.waiting[next as usize];
                let all = self.between(corners);
                if self.hides([least(all, |c| c.x), most(all, |c| c.x)], most(all, |c| c.near)) {
                    // Farther down it may come out from behind what hides it.
                    if most(all, |c| c.y) > rows.end as f32 && rows.end < self.h {
                        let begin = &mut self.begins[turn as usize][band + 1];
                        self.waiting[next as usize].next = std::mem::replace(begin, next);
                    }
                } else {
                    let id = self.free.pop().unwrap_or_else(|| {
                        self.ready.push(Piece::nothing());
                        self.ready.len() as u32 - 1
                    });
                    let all = corners.map(|k| &self.corners[k as usize]);
                    if !self.ready[id as usize].set(all, number, turn == Turn::Last, (self.h * LINES) as f32) {
                        self.free.push(id);
                    } else if self.show(id, &rows) {
                        live.push(id);
                    }
                }
                next = after;
            }
            self.live[turn as usize] = live;
        }
        self.band += 1;
        Some(rows)
    }

    /// Find out how far away the farthest thing is that shows in every block.
    fn sound(&mut self, rows: &Range<usize>) {
        self.since = 0;
        for (k, floor) in self.floor.chunks_exact_mut(LANES).enumerate() {
            let least = rows.clone().map(|r| Fx8::load(&self.least[(r % KEPT) * self.room + 1 + k * LANES..][..LANES]));
            least.fold(Fx8::splat(f32::MAX), |a, b| a.min(b)).store(floor);
        }
    }

    /// Whether all that shows between two places of this band is nearer than that.
    #[inline(always)]
    fn hides(&self, across: [f32; 2], nearest: f32) -> bool {
        let block = |x: f32| (x.max(0.0) as usize / LANES).min(self.blocks - 1);
        self.floor[block(across[0])..=block(across[1])].iter().all(|f| nearest <= *f)
    }

    /// Paint what of a piece shows in these rows, and tell whether it goes on below them.
    #[inline(always)]
    fn show(&mut self, id: u32, rows: &Range<usize>) -> bool {
        let p = &self.ready[id as usize];
        let (first, end) = (p.lines[0] as usize / LINES, (p.lines[1] as usize).div_ceil(LINES));
        self.filled = first < rows.start;
        if !self.hides(p.across, p.nearest([rows.start as f32, rows.end as f32])) {
            for row in rows.start.max(first)..rows.end.min(end) {
                self.fill(id, row);
            }
            if self.since > OFTEN {
                self.sound(rows);
            }
        }
        if end > rows.end {
            return true;
        }
        // Most small ones have left nothing but samples.
        if self.filled { self.ended[0].push(id) } else { self.free.push(id) }
        false
    }

    /// Paint a row of a piece, where it is nearer than what is there.
    #[inline(always)]
    fn fill(&mut self, id: u32, row: usize) {
        let p = &self.ready[id as usize];
        let ends = p.covers(row, (self.blocks * LANES) as f32);
        let [from, to] = ends;
        let covered = from.lt(to);
        if !covered.any() {
            return;
        }
        let at = self.at(row);
        // The blocks that any line has something of, and those that all lines have all of.
        let up = |x: f32| (x as usize).div_ceil(LANES);
        let any = covered.select(from, Fx8::splat(f32::MAX)).least() as usize / LANES..up(to.most());
        self.since += any.len();
        let whole = if p.wide { up(from.most())..to.least() as usize / LANES } else { 0..0 };
        if whole.start >= whole.end {
            for k in any {
                self.part(id, row, at, k, false, &ends);
            }
            return;
        }
        for k in (any.start..whole.start).chain(whole.end..any.end) {
            self.part(id, row, at, k, false, &ends);
        }
        for k in whole.clone().step_by(LANES) {
            let [least, most] = self.ready[id as usize].bounds8((k * LANES) as f32, row as f32);
            let all = at + k..at + k + LANES;
            let (there_least, there_most) = (&mut self.least[all.clone()], &mut self.most[all.clone()]);
            let inside = Mx8::first((whole.end - k).min(LANES));
            let hidden = most.le(Fx8::load(there_least));
            let over = Fx8::load(there_most).le(least) & inside;
            over.select(least, Fx8::load(there_least)).store(there_least);
            over.select(most, Fx8::load(there_most)).store(there_most);
            let there = &mut self.whole[all];
            over.select_int(Ix8::splat(id as i32), Ix8::load(there)).store(there);
            self.filled |= over.any();
            let mut mixed = (inside & !hidden & !over).bits();
            while mixed != 0 {
                self.part(id, row, at, k + mixed.trailing_zeros() as usize, true, &ends);
                mixed &= mixed - 1;
            }
        }
    }

    /// Paint those samples of a block of the row kept `at` that lie between the ends of their line; `all` tells that all of them do.
    #[inline(always)]
    fn part(&mut self, id: u32, row: usize, at: usize, block: usize, all: bool, [from, to]: &[Fx8; 2]) {
        let at = at + block;
        let (x, y) = ((block * LANES) as f32, row as f32);
        let p = &self.ready[id as usize];
        let corner = p.corner(x, y);
        let [least, most] = p.bounds(corner);
        if most <= self.least[at] {
            return;
        }
        let before = self.whole[at];
        if before != NONE {
            let ahead = p.ahead(&self.ready[before as usize], x, y);
            if ahead[1] <= 0.0 {
                return;
            }
            if all && ahead[0] > 0.0 {
                (self.whole[at], self.least[at], self.most[at]) = (id, least, most);
                self.filled = true;
                return;
            }
            self.lay(at, block, row);
            self.whole[at] = NONE;
            self.flat[at] = self.ready[before as usize].flat;
        }
        let p = &self.ready[id as usize];
        self.flat[at] &= p.flat;
        let there = &mut self.samples[at];
        let place = Fx8::from_array(RAMP) + x;
        let (seen, from, to) = (p.seen(x, y), from.to_array(), to.to_array());
        let mut least = Fx8::splat(f32::MAX);
        for l in 0..LINES {
            let near = p.near(corner, l);
            let shows = Fx8::splat(from[l]).le(place) & place.lt(Fx8::splat(to[l])) & there.near[l].lt(near);
            there.near[l] = shows.select(near, there.near[l]);
            there.what[l] = shows.select_int(seen[l], there.what[l]);
            least = least.min(there.near[l]);
        }
        (self.least[at], self.most[at]) = (least.least(), self.most[at].max(most));
    }

    /// Lay out the samples of a block that is kept `at` and filled by one piece.
    #[inline(always)]
    fn lay(&mut self, at: usize, block: usize, row: usize) {
        let id = self.whole[at];
        if self.laid[at] == id {
            return;
        }
        self.laid[at] = id;
        self.samples[at] = if id == NOTHING { Samples::nothing() } else { self.ready[id as usize].samples((block * LANES) as f32, row as f32) };
    }

    /// How many blocks from `block` on show one piece and nothing else, and that without an edge to what lies left of them
    /// or above, and which piece that is.
    #[inline(always)]
    pub fn run(&self, row: Row, block: usize, depth: Depth) -> (usize, &Piece) {
        let (here, up) = (row.own.at + block, row.above.at + block);
        let id = self.whole[here];
        if id == NONE || (block > 0 && self.whole[here - 1] != id && !self.goes_on(id, row, block, depth, true)) {
            return (0, &self.ready[NOTHING as usize]);
        }
        let mut count = 0;
        while count < self.blocks - block {
            let same = |at: usize| Ix8::load(&self.whole[at + count..at + count + LANES]).eq(Ix8::splat(id as i32));
            let own = same(here);
            let more = (own & same(up)).bits().trailing_ones() as usize;
            count += more;
            if more < LANES {
                if own.bits() >> more & 1 == 0 || block + count >= self.blocks || !self.goes_on(id, row, block + count, depth, false) {
                    break;
                }
                count += 1;
            }
        }
        (count.min(self.blocks - block), &self.ready[id as usize])
    }

    /// Whether what lies left of a block that a flat piece fills, or above it, is the same surface.
    #[inline(always)]
    fn goes_on(&self, id: u32, row: Row, block: usize, depth: Depth, left: bool) -> bool {
        let p = &self.ready[id as usize];
        if !p.flat {
            return false;
        }
        let (row, block) = if left { (row.own, block - 1) } else { (row.above, block) };
        let (at, x, y) = (row.at + block, (block * LANES) as f32, row.y as f32);
        let other = self.whole[at];
        // Half a pixel nearer or farther is no step.
        let step = 0.5 * depth.pixel(p.nearest_corner());
        if other != NONE {
            let o = &self.ready[other as usize];
            let [least, most] = p.ahead(o, x, y);
            return o.flat && o.what == p.what && least > -step && most < step;
        }
        // To the left only the last pixel counts.
        let counts = if left { Mx8::from_bits(1 << (LANES - 1)) } else { Mx8::splat(true) };
        let (there, corner) = (&self.samples[at], p.corner(x, y));
        (0..LINES).all(|l| {
            let same = there.what[l].eq(Ix8::splat(p.what as i32)) & (there.near[l] - p.near(corner, l)).abs().lt(Fx8::splat(step));
            (same | !counts).all()
        })
    }

    /// The samples of a block.
    #[inline(always)]
    pub fn samples(&mut self, row: Row, block: usize) -> &Samples {
        self.known(row.own, block)
    }

    /// Which share of each pixel of a block shows nothing at all.
    #[inline(always)]
    pub fn bare(&self, row: Row, block: usize) -> Fx8 {
        let at = row.own.at + block;
        match self.whole[at] {
            NOTHING => Fx8::one(),
            NONE => self.samples[at].what.iter().fold(Fx8::zero(), |sum, w| sum + w.eq(Ix8::splat(0)).select(Fx8::splat(1.0 / LINES as f32), Fx8::zero())),
            _ => Fx8::zero(),
        }
    }

    /// The samples of a block, which one piece may fill.
    #[inline(always)]
    fn known(&mut self, row: Known, block: usize) -> &Samples {
        let at = row.at + block;
        if self.whole[at] != NONE {
            self.lay(at, block, row.y);
        }
        &self.samples[at]
    }

    /// The samples of a block and of those that count for its edges.
    #[inline(always)]
    pub fn around(&mut self, row: Row, block: usize) -> Around<'_> {
        self.known(row.next, block);
        self.known(row.above, block);
        self.known(row.own, block);
        let [own, above, next] = [row.own, row.above, row.next].map(|r| r.at + block);
        if block > 0 {
            self.known(row.own, block - 1);
        } else {
            self.samples[own - 1] = self.samples[own].mirrored();
        }
        let id = self.whole[own];
        let flat = if id == NONE { self.flat[own] } else { self.ready[id as usize].flat };
        let all = &self.samples;
        Around { own: &all[own], left: &all[own - 1], above: &all[above], next: &all[next], flat }
    }

    pub fn blocks(&self) -> usize {
        self.blocks
    }

    /// How many pieces have been made ready at the same time, at most.
    #[cfg(test)]
    pub fn made(&self) -> usize {
        self.ready.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// Pieces with three or four corners, from less than a pixel to more than the picture large, each in a plane of its own.
    fn some(rng: &mut Rng, count: usize, w: f32, h: f32) -> Vec<[Corner; 4]> {
        let mut all = vec![];
        while all.len() < count {
            let size = 0.3 * 400f32.powf(rng.f());
            let (x, y) = (rng.f() * w, rng.f() * h);
            let from = rng.f() * 6.3;
            let turn = [0.0, 1.2 + rng.f(), 2.8 + rng.f(), 4.5 + rng.f()];
            let (near, along, down) = (0.2 + rng.f(), (rng.f() - 0.5) * 0.002, (rng.f() - 0.5) * 0.002);
            let bend = if rng.f() < 0.5 { 0.0 } else { 0.1 / size };
            let mut q = turn.map(|a| {
                let (s, c) = (from + a).sin_cos();
                let (dx, dy) = (c * size, s * size * 0.7);
                Corner { x: x + dx, y: y + dy, near: near + along * dx + down * dy, right: 0.3 + bend * dx, up: 0.2 - bend * dy }
            });
            if rng.f() < 0.5 {
                q[3] = q[2];
            }
            if q.iter().all(|c| c.near > 0.01) {
                all.push(q);
            }
        }
        all
    }

    /// Everything that covers sample `k` of line `l` in a block: how near it is there and what one sees of it.
    fn there(pieces: &[&Piece], row: usize, block: usize, l: usize, k: usize) -> Vec<(f32, u32)> {
        let covers = |p: &&&Piece| {
            let [from, to] = p.covers(row, 4096.0);
            (from.lane(l)..to.lane(l)).contains(&((block * LANES + k) as f32))
        };
        let (x, y) = ((block * LANES) as f32, row as f32);
        let sample = |p: &&Piece| (p.near(p.corner(x, y), l).lane(k), p.seen(x, y)[l].to_array()[k] as u32);
        pieces.iter().filter(covers).map(sample).chain([(0.0, 0)]).collect()
    }

    #[test]
    fn every_sample_shows_what_lies_nearest_there() {
        let (w, h) = (100, 53);
        for seed in 0..30 {
            let mut rng = Rng::new(seed);
            let count = [3, 30, 200][seed as usize % 3];
            let (mut raster, mut pieces) = (Raster::new(w, h), vec![]);
            for (k, q) in some(&mut rng, count, w as f32, h as f32).iter().enumerate() {
                let turn = [Turn::Last, Turn::First, Turn::Second][k % 3];
                raster.corners.extend(q);
                raster.add([0, 1, 2, 3].map(|c| (4 * k + c) as u32), k as u32 + 1, turn);
                let mut p = Piece::nothing();
                if p.set(q.each_ref(), k as u32 + 1, turn == Turn::Last, (h * LINES) as f32) {
                    pieces.push(p);
                }
            }
            while let Some(rows) = raster.band() {
                for (row, block) in rows.flat_map(|r| (0..w.div_ceil(LANES)).map(move |b| (r, b))) {
                    let near_row: Vec<&Piece> = pieces.iter().filter(|p| p.lines[0] as usize / LINES <= row && row <= p.lines[1] as usize / LINES).collect();
                    let place = raster.row(row);
                    let (count, piece) = raster.run(place, block, Depth { share: 0.0, more: 1e-4 });
                    let even = (count > 0 && piece.flat).then_some(piece.what);
                    let own = *raster.around(place, block).own;
                    for (l, k) in (0..LINES).flat_map(|l| (0..LANES).map(move |k| (l, k))) {
                        let there = there(&near_row, row, block, l, k);
                        let nearest = there.iter().fold(0.0f32, |m, p| m.max(p.0));
                        let (near, what) = (own.near[l].lane(k), own.what[l].to_array()[k] as u32);
                        // Of two that are as near as each other either may show.
                        let right = |what: u32| there.iter().any(|p| p.1 == what && nearest - p.0 < 1e-5);
                        let place = || format!("seed {seed}, sample {k} of line {l} of block {block} in row {row}");
                        assert!((near - nearest).abs() < 1e-5 && right(what), "{}: {near} {what:x}, but there are {there:x?}", place());
                        assert!(even.is_none_or(right), "{}: not even, there are {there:x?}", place());
                    }
                }
            }
        }
    }
}
