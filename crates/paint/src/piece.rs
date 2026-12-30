//! Flat pieces of surfaces with three or four corners, and the samples they cover.

use em_base::{Fx8, Ix8, Mx8, LANES};
use std::array::from_fn;

/// Lines of samples in a row of pixels, and how far from its left edge each takes its samples. No two lie below
/// one another, so that steep edges come out as smooth as flat ones.
pub const LINES: usize = 4;
const ACROSS: [f32; LINES] = [0.375, 0.875, 0.125, 0.625];
const DOWN: [f32; LINES] = [0.125, 0.375, 0.625, 0.875];
/// The middle of a block of eight pixels, and how far from it its outermost samples are, in pixels.
const MIDDLE: [f32; 2] = [4.0, 0.5];
const REACH: [f32; 2] = [3.875, 0.375];

/// Half of what a byte holds: directions from -1 to 1 are kept in one.
pub const HALF: f32 = 127.5;
/// If the way a surface faces changes by no more steps of a byte than this from pixel to pixel, all samples of a pixel may have the
/// same. What turns faster is a sliver in an edge that is rounded, and beside it, where the middle of the pixel can lie, it would
/// have turned to anything.
const GENTLE: f32 = 6.0;

/// A corner on the picture: its place in pixels, how near it is, and how far the surface faces to the right and up
/// there.
#[derive(Copy, Clone, Debug, Default)]
pub struct Corner {
    pub x: f32,
    pub y: f32,
    pub near: f32,
    pub right: f32,
    pub up: f32,
}

/// What a block of eight pixels shows, line by line: how near it is at each sample, and what one sees there. That is the number of a
/// thing in the upper half of a word, and in a byte each how far its surface faces right and up.
#[derive(Copy, Clone)]
pub struct Samples {
    pub near: [Fx8; LINES],
    pub what: [Ix8; LINES],
}

impl Samples {
    pub fn nothing() -> Samples {
        Samples { near: [Fx8::zero(); LINES], what: [Ix8::splat(0); LINES] }
    }

    /// How near it comes.
    pub fn nearest(&self) -> f32 {
        let [a, b, c, d] = self.near;
        a.max(b).max(c.max(d)).most()
    }

    /// What there would be left of it in a mirror: the second pixel comes before the first.
    pub fn mirrored(&self) -> Samples {
        let from = |l: usize| (LANES - l) % LANES;
        Samples { near: self.near.map(|n| Fx8::from_array(from_fn(|l| n.lane(from(l))))), what: self.what.map(|w| Ix8::from_array(from_fn(|l| w.to_array()[from(l)]))) }
    }
}

/// Something that changes evenly over a piece: what it would come to in the upper left corner of the picture, and what a
/// pixel to the right and one down add to that.
type Slope = [f32; 3];

/// Two sides of a piece, each in the four lanes that stand for the lines of a row.
#[derive(Copy, Clone)]
struct Sides {
    /// The upper end, and how far it goes to the right per row.
    x: Fx8,
    y: Fx8,
    goes: Fx8,
    /// The lines that it bounds: from the first to the one before the last.
    first: Ix8,
    end: Ix8,
    /// Where the piece lies left of it.
    right: Mx8,
}

/// A piece ready to be painted. It bulges nowhere inwards, so every line enters it once and leaves it once.
pub struct Piece {
    sides: [Sides; 2],
    near: Slope,
    /// How much nearer the samples of a block are than its corner at the upper left would be, and the least and the most of that.
    steps: [Fx8; LINES],
    reach: [f32; 2],
    /// Between which its corners lie. Beyond them slopes of slivers go astray.
    nearest: f32,
    farthest: f32,
    /// How far it faces right and up, as bytes. Neither changes over a flat one.
    faces: [Slope; 2],
    pub flat: bool,
    gentle: bool,
    /// It can fill a whole block.
    pub wide: bool,
    /// What one sees of a flat one, see `Samples`, and of any other its number alone.
    pub what: u32,
    /// The lines and the pixels between which it lies.
    pub lines: [u32; 2],
    pub across: [f32; 2],
}

pub const RAMP: [f32; LANES] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];

/// The first line of samples at or below `y`.
pub fn line(y: f32) -> f32 {
    (y * LINES as f32 - 0.5).ceil()
}

/// The least that any of four corners has of something, and the most.
#[inline(always)]
pub fn least(corners: [&Corner; 4], get: impl Fn(&Corner) -> f32) -> f32 {
    let [a, b, c, d] = corners;
    get(a).min(get(b)).min(get(c).min(get(d)))
}

#[inline(always)]
pub fn most(corners: [&Corner; 4], get: impl Fn(&Corner) -> f32) -> f32 {
    let [a, b, c, d] = corners;
    get(a).max(get(b)).max(get(c).max(get(d)))
}

/// One in the lanes that stand for the lines of one side, and another in those of the next.
#[inline(always)]
fn halves(a: f32, b: f32) -> Fx8 {
    Mx8::first(LINES).select(Fx8::splat(a), Fx8::splat(b))
}

impl Piece {
    /// What stands for all that lies behind everything.
    pub fn nothing() -> Piece {
        let none = Sides { x: Fx8::zero(), y: Fx8::zero(), goes: Fx8::zero(), first: Ix8::splat(0), end: Ix8::splat(0), right: Mx8::splat(false) };
        Piece { sides: [none; 2], near: [0.0; 3], steps: [Fx8::zero(); LINES], reach: [0.0; 2], nearest: 0.0, farthest: 0.0, faces: [[0.0; 3]; 2], flat: true, gentle: true, wide: true, what: 0, lines: [0; 2], across: [0.0; 2] }
    }

    /// Become the piece between four corners in turn, of which the last two are the same if it has three, on a picture with
    /// `count` lines. `behind` tells that one sees its back, which faces the other way. Tells whether there is any of it.
    #[inline(always)]
    pub fn set(&mut self, corners: [&Corner; 4], number: u32, behind: bool, count: f32) -> bool {
        let [a, b, c, d] = corners;
        let (ac, bd) = ([c.x - a.x, c.y - a.y], [d.x - b.x, d.y - b.y]);
        let area = ac[0] * bd[1] - bd[0] * ac[1];
        let per = 1.0 / area;
        let in_picture = |y: f32| line(y).clamp(0.0, count) as u32;
        self.lines = [in_picture(least(corners, |c| c.y)), in_picture(most(corners, |c| c.y))];
        if !per.is_finite() || self.lines[0] >= self.lines[1] {
            return false;
        }
        let clockwise = Mx8::splat(area > 0.0);
        let sides = |a: &Corner, b: &Corner, c: &Corner| {
            let ([ax, bx], [ay, by]) = ([halves(a.x, b.x), halves(b.x, c.x)], [halves(a.y, b.y), halves(b.y, c.y)]);
            // The same side of two pieces is reckoned from the same end, so that no sample falls between them.
            let falls = ay.lt(by);
            let (x, end, y, low) = (falls.select(ax, bx), falls.select(bx, ax), ay.min(by), ay.max(by));
            let line = |y: Fx8| (-(Fx8::splat(0.5) - y * LINES as f32).floor()).clamp(0.0, count).to_int();
            // One that lies level bounds no line, however far it goes.
            Sides { x, y, goes: (end - x) / (low - y).max(Fx8::splat(1e-6)), first: line(y), end: line(low), right: (falls & clockwise) | !(falls | clockwise) }
        };
        self.sides = [sides(a, b, c), sides(c, d, a)];
        let middle = [(a.x + b.x + c.x + d.x) * 0.25, (a.y + b.y + c.y + d.y) * 0.25];
        let slope = |get: fn(&Corner) -> f32| -> Slope {
            let (a, b, c, d) = (get(a), get(b), get(c), get(d));
            let (p, q) = ((c - a) * per, (d - b) * per);
            let (right, down) = (p * bd[1] - q * ac[1], q * ac[0] - p * bd[0]);
            [(a + b + c + d) * 0.25 - right * middle[0] - down * middle[1], right, down]
        };
        let sign = if behind { -HALF } else { HALF };
        let byte = |s: Slope| [s[0] * sign + HALF, s[1] * sign, s[2] * sign];
        self.across = [least(corners, |c| c.x), most(corners, |c| c.x)];
        self.wide = self.across[1] - self.across[0] > LANES as f32 - 1.0;
        self.near = slope(|c| c.near);
        let [_, right, down] = self.near;
        let ramp = Fx8::from_array(RAMP) * right;
        self.steps = from_fn(|l| ramp + (right * ACROSS[l] + down * DOWN[l]));
        let (middle, reach) = (right * MIDDLE[0] + down * MIDDLE[1], right.abs() * REACH[0] + down.abs() * REACH[1]);
        self.reach = [middle - reach, middle + reach];
        (self.farthest, self.nearest) = (least(corners, |c| c.near), most(corners, |c| c.near));
        self.faces = [byte(slope(|c| c.right)), byte(slope(|c| c.up))];
        self.flat = [b, c, d].iter().all(|q| q.right == a.right && q.up == a.up);
        self.gentle = self.faces.iter().all(|s| s[1].abs() + s[2].abs() <= GENTLE);
        self.what = number << 16;
        if self.flat {
            self.what |= (a.right * sign + HALF) as u32 * 256 + (a.up * sign + HALF) as u32;
        }
        true
    }

    /// The samples it covers in every line of a row that is `w` pixels wide, from the first up to the second: those of a line are in two
    /// lanes, and of one of which it has nothing the second is no farther than the first.
    #[inline(always)]
    pub fn covers(&self, row: usize, w: f32) -> [Fx8; 2] {
        let line = Ix8::splat((row * LINES) as i32) + Ix8::from_array([0, 1, 2, 3, 0, 1, 2, 3]);
        let twice = |a: [f32; LINES]| Fx8::from_array(from_fn(|l| a[l % LINES]));
        let (across, y) = (twice(ACROSS), twice(DOWN) + row as f32);
        // At most one side on the left bounds a line and one on the right; the others say nothing.
        let mut ends = [Fx8::zero(); 2];
        for s in &self.sides {
            let sample = -(across - (y - s.y).mul_add(s.goes, s.x)).floor();
            let here = s.end.gt(line) & !s.first.gt(line);
            let sample = here.select(sample.clamp(0.0, w), Fx8::zero());
            ends = [ends[0].max(s.right.select(Fx8::zero(), sample)), ends[1].max(s.right.select(sample, Fx8::zero()))];
        }
        [ends[0].max(ends[0].turned(LINES)), ends[1].max(ends[1].turned(LINES))]
    }

    /// How near the upper left corner of the block at `x`, `y` would be. All its samples are reckoned from there.
    #[inline(always)]
    pub fn corner(&self, x: f32, y: f32) -> f32 {
        at(&self.near, x, y)
    }

    /// Between which depths it lies in the block with such a corner.
    #[inline(always)]
    pub fn bounds(&self, corner: f32) -> [f32; 2] {
        [(corner + self.reach[0]).max(self.farthest), (corner + self.reach[1]).min(self.nearest)]
    }

    /// The same for eight blocks from the one at `x`, `y` on.
    #[inline(always)]
    pub fn bounds8(&self, x: f32, y: f32) -> [Fx8; 2] {
        let corners = Fx8::from_array(RAMP).mul_add(Fx8::splat(self.near[1] * LANES as f32), Fx8::splat(self.corner(x, y)));
        [(corners + self.reach[0]).max(Fx8::splat(self.farthest)), (corners + self.reach[1]).min(Fx8::splat(self.nearest))]
    }

    /// The least and the most that it is nearer than another one in a block, if both went on over all of it.
    #[inline(always)]
    pub fn ahead(&self, of: &Piece, x: f32, y: f32) -> [f32; 2] {
        let mid = at(&self.near, x + MIDDLE[0], y + MIDDLE[1]) - at(&of.near, x + MIDDLE[0], y + MIDDLE[1]);
        let reach = (self.near[1] - of.near[1]).abs() * REACH[0] + (self.near[2] - of.near[2]).abs() * REACH[1];
        [mid - reach, mid + reach]
    }

    /// How near its nearest corner is.
    pub fn nearest_corner(&self) -> f32 {
        self.nearest
    }

    /// The nearest that any of it comes between two rows.
    pub fn nearest(&self, rows: [f32; 2]) -> f32 {
        let most = |k: usize, ends: [f32; 2]| self.near[k + 1] * ends[(self.near[k + 1] > 0.0) as usize];
        (self.near[0] + most(0, self.across) + most(1, rows)).min(self.nearest)
    }

    /// How near the samples of line `l` are in the block with such a corner.
    #[inline(always)]
    pub fn near(&self, corner: f32, l: usize) -> Fx8 {
        (self.steps[l] + corner).min(Fx8::splat(self.nearest)).max(Fx8::splat(self.farthest))
    }

    /// All of the block at `x`, `y` if nothing else is in it.
    #[inline(always)]
    pub fn samples(&self, x: f32, y: f32) -> Samples {
        let corner = self.corner(x, y);
        Samples { near: from_fn(|l| self.near(corner, l)), what: self.seen(x, y) }
    }

    /// What one sees in the middles of the eight pixels at `x`, `y`.
    #[inline(always)]
    pub fn pixels(&self, x: f32, y: f32) -> Ix8 {
        if self.flat { Ix8::splat(self.what as i32) } else { self.turned(x + 0.5, y + 0.5) }
    }

    /// What one sees at the samples of the block there, line by line.
    #[inline(always)]
    pub fn seen(&self, x: f32, y: f32) -> [Ix8; LINES] {
        if self.gentle {
            return [self.pixels(x, y); LINES];
        }
        let [right, up] = &self.faces;
        let (first_right, first_up) = (along(right, x, y), along(up, x, y));
        let more = |s: &Slope, l: usize| s[1] * ACROSS[l] + s[2] * DOWN[l];
        from_fn(|l| self.facing(first_right + more(right, l), first_up + more(up, l)))
    }

    #[inline(always)]
    fn turned(&self, x: f32, y: f32) -> Ix8 {
        self.facing(along(&self.faces[0], x, y), along(&self.faces[1], x, y))
    }

    /// What one sees where it faces so far right and up.
    #[inline(always)]
    fn facing(&self, right: Fx8, up: Fx8) -> Ix8 {
        let byte = |v: Fx8| v.clamp(0.0, 255.0).to_int();
        Ix8::splat(self.what as i32) | byte(right).shl::<8>() | byte(up)
    }
}

/// `slope` at a place of the picture.
#[inline(always)]
fn at(slope: &Slope, x: f32, y: f32) -> f32 {
    slope[0] + slope[1] * x + slope[2] * y
}

/// The same at eight places a pixel apart, the first of them there.
#[inline(always)]
fn along(slope: &Slope, x: f32, y: f32) -> Fx8 {
    Fx8::from_array(RAMP).mul_add(Fx8::splat(slope[1]), Fx8::splat(at(slope, x, y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strip from left to right with its upper side at `y`, which faces up more and more on the way from there to its lower side.
    fn strip(y: f32, high: f32, up: [f32; 2]) -> Piece {
        let corner = |x: f32, down: f32, up: f32| Corner { x, y: y + down, near: 0.5, right: 0.0, up };
        let mut p = Piece::nothing();
        assert!(p.set([&corner(0.0, 0.0, up[0]), &corner(40.0, 0.0, up[0]), &corner(40.0, high, up[1]), &corner(0.0, high, up[1])], 7, false, 400.0));
        p
    }

    /// Where a rounded edge is less than a pixel wide the samples on it face as it does there, whatever it would do farther on.
    #[test]
    fn a_sample_faces_as_the_surface_does_where_it_lies() {
        let up = |p: &Piece, l: usize| (p.seen(8.0, 3.0)[l].to_array()[5] & 255) as f32 / HALF - 1.0;
        let edge = strip(3.3, 0.2, [0.0, 0.8]);
        assert!((up(&edge, 1) - 0.3).abs() < 0.01, "the second line is 0.075 below its upper side: {}", up(&edge, 1));
        // On what turns slowly nobody could tell one sample of a pixel from the next, and that it goes by its number stays the same.
        let slow = strip(0.0, 40.0, [0.0, 0.8]);
        for l in 0..LINES {
            assert!((up(&slow, l) - 0.8 * (3.0 + DOWN[l]) / 40.0).abs() < 0.02, "{l}: {}", up(&slow, l));
        }
        assert!([edge, slow].iter().all(|p| p.seen(8.0, 3.0).iter().all(|s| s.shr::<16>().to_array() == [7; LANES])));
    }
}
