//! Flat pieces of surfaces with three or four corners, and the samples they cover.

use em_base::{Fx8, Ix8, LANES};

/// Lines of samples in a row of pixels, and how far from its left edge each takes its samples. No two lie below
/// one another, so that steep edges come out as smooth as flat ones.
pub const LINES: usize = 4;
const ACROSS: [f32; LINES] = [0.375, 0.875, 0.125, 0.625];
/// The middle of a block of eight pixels, and how far from it its outermost samples are, in pixels.
const MIDDLE: [f32; 2] = [4.0, 0.5];
const REACH: [f32; 2] = [3.875, 0.375];

/// Half of what a byte holds: directions from -1 to 1 are kept in one.
pub const HALF: f32 = 127.5;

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

/// Something that changes evenly over a piece: its value in the middle of the corners, and what a pixel to the
/// right and one down add to it.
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
    /// All bits where the piece lies left of it.
    right: Ix8,
}

/// A piece ready to be painted. It bulges nowhere inwards, so every line enters it once and leaves it once.
pub struct Piece {
    sides: [Sides; 2],
    /// The middle of its corners.
    at: [f32; 2],
    near: Slope,
    /// Between which its corners lie. Beyond them slopes of slivers go astray.
    nearest: f32,
    farthest: f32,
    /// How much nearer or farther than its middle a block can be anywhere.
    reach: f32,
    /// How far it faces right and up, as bytes. Neither changes over a flat one.
    right: Slope,
    up: Slope,
    pub flat: bool,
    /// What one sees in its middle, see `Line`.
    pub what: u32,
    /// The lines and the pixels between which it lies.
    pub lines: [u32; 2],
    pub across: [f32; 2],
}

const RAMP: [f32; LANES] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];

/// The first line of samples at or below `y`.
pub fn line(y: f32) -> f32 {
    (y * LINES as f32 - 0.5).ceil()
}

/// The least that any of four corners has of something, and the most.
#[inline(always)]
pub fn least(corners: [&Corner; 4], get: impl Fn(&Corner) -> f32) -> f32 {
    let [a, b, c, d] = corners.map(get);
    a.min(b).min(c.min(d))
}

#[inline(always)]
pub fn most(corners: [&Corner; 4], get: impl Fn(&Corner) -> f32) -> f32 {
    let [a, b, c, d] = corners.map(get);
    a.max(b).max(c.max(d))
}

/// The first four lanes from `a`, the others from `b`.
#[inline(always)]
fn halves<T: Copy>(a: T, b: T) -> [T; LANES] {
    [a, a, a, a, b, b, b, b]
}

impl Piece {
    /// What stands for all that lies behind everything.
    pub fn nothing() -> Piece {
        let none = Sides { x: Fx8::zero(), y: Fx8::zero(), goes: Fx8::zero(), first: Ix8::splat(0), end: Ix8::splat(0), right: Ix8::splat(0) };
        Piece { sides: [none; 2], at: [0.0; 2], near: [0.0; 3], nearest: 0.0, farthest: 0.0, reach: 0.0, right: [0.0; 3], up: [0.0; 3], flat: true, what: 0, lines: [0; 2], across: [0.0; 2] }
    }

    /// Become the piece between four corners in turn, of which the last two are the same if it has three, on a picture with
    /// `count` lines. `behind` tells that one sees its back, which faces the other way. Tells whether there is any of it.
    #[inline(always)]
    pub fn set(&mut self, corners: [&Corner; 4], number: u32, behind: bool, count: f32) -> bool {
        let [a, b, c, d] = corners;
        let (ac, bd) = ([c.x - a.x, c.y - a.y], [d.x - b.x, d.y - b.y]);
        let area = ac[0] * bd[1] - bd[0] * ac[1];
        let per = 1.0 / area;
        self.lines = [least(corners, |c| c.y), most(corners, |c| c.y)].map(|y| line(y).clamp(0.0, count) as u32);
        if !per.is_finite() || self.lines[0] >= self.lines[1] {
            return false;
        }
        let (mut x, mut y, mut goes, mut first, mut end, mut right) = ([0.0; 4], [0.0; 4], [0.0; 4], [0; 4], [0; 4], [0; 4]);
        for k in 0..4 {
            let (p, q) = (corners[k], corners[(k + 1) % 4]);
            // The same side of two pieces is reckoned from the same end, so that no sample falls between them.
            let (top, low) = if p.y < q.y { (p, q) } else { (q, p) };
            [first[k], end[k]] = [top.y, low.y].map(|y| line(y).clamp(0.0, count) as i32);
            // One that lies level bounds no line, however far it goes.
            (x[k], y[k], goes[k]) = (top.x, top.y, (low.x - top.x) / (low.y - top.y).max(1e-6));
            right[k] = -(((p.y < q.y) == (area > 0.0)) as i32);
        }
        for (k, s) in self.sides.iter_mut().enumerate() {
            let k = 2 * k;
            *s = Sides {
                x: Fx8::from_array(halves(x[k], x[k + 1])),
                y: Fx8::from_array(halves(y[k], y[k + 1])),
                goes: Fx8::from_array(halves(goes[k], goes[k + 1])),
                first: Ix8::from_array(halves(first[k], first[k + 1])),
                end: Ix8::from_array(halves(end[k], end[k + 1])),
                right: Ix8::from_array(halves(right[k], right[k + 1])),
            };
        }
        let slope = |get: fn(&Corner) -> f32| -> Slope {
            let (a, b, c, d) = (get(a), get(b), get(c), get(d));
            let (p, q) = ((c - a) * per, (d - b) * per);
            [(a + b + c + d) * 0.25, p * bd[1] - q * ac[1], q * ac[0] - p * bd[0]]
        };
        let sign = if behind { -HALF } else { HALF };
        let byte = |s: Slope| [s[0] * sign + HALF, s[1] * sign, s[2] * sign];
        self.at = [(a.x + b.x + c.x + d.x) * 0.25, (a.y + b.y + c.y + d.y) * 0.25];
        self.across = [least(corners, |c| c.x), most(corners, |c| c.x)];
        self.near = slope(|c| c.near);
        (self.farthest, self.nearest) = (least(corners, |c| c.near), most(corners, |c| c.near));
        self.reach = self.near[1].abs() * REACH[0] + self.near[2].abs() * REACH[1];
        (self.right, self.up) = (byte(slope(|c| c.right)), byte(slope(|c| c.up)));
        self.flat = [b, c, d].iter().all(|q| q.right == a.right && q.up == a.up);
        self.what = number << 16 | (self.right[0] as u32) << 8 | self.up[0] as u32;
        true
    }

    /// The samples it covers in every line of a row that is `w` pixels wide, from the first up to the second.
    #[inline(always)]
    pub fn covers(&self, row: usize, w: f32) -> [[i32; LINES]; 2] {
        let line = Ix8::splat((row * LINES) as i32) + Ix8::from_array([0, 1, 2, 3, 0, 1, 2, 3]);
        let y = Fx8::from_array([0.125, 0.375, 0.625, 0.875, 0.125, 0.375, 0.625, 0.875]) + row as f32;
        let across = Fx8::from_array([ACROSS[0], ACROSS[1], ACROSS[2], ACROSS[3], ACROSS[0], ACROSS[1], ACROSS[2], ACROSS[3]]);
        // At most one side on the left bounds a line and one on the right; the others say nothing.
        let mut ends = [Ix8::splat(0); 2];
        for s in &self.sides {
            let sample = -(across - (y - s.y).mul_add(s.goes, s.x)).floor();
            let here = s.end.gt(line) & !s.first.gt(line);
            let sample = here.select(sample.clamp(0.0, w), Fx8::zero()).to_int();
            let right = sample & s.right;
            ends = [ends[0] | (sample ^ right), ends[1] | right];
        }
        ends.map(|e| {
            let e = e.to_array();
            std::array::from_fn(|l| e[l] | e[l + LINES])
        })
    }

    /// How near it is in the middle of the block at `x`, `y`.
    #[inline(always)]
    fn mid(&self, x: f32, y: f32) -> f32 {
        self.near[0] + self.near[1] * (x + MIDDLE[0] - self.at[0]) + self.near[2] * (y + MIDDLE[1] - self.at[1])
    }

    /// Between which depths it lies in the block at `x`, `y`.
    #[inline(always)]
    pub fn bounds(&self, x: f32, y: f32) -> [f32; 2] {
        let mid = self.mid(x, y);
        [(mid - self.reach).max(self.farthest), (mid + self.reach).min(self.nearest)]
    }

    /// The same for eight blocks from there on.
    #[inline(always)]
    pub fn bounds8(&self, x: f32, y: f32) -> [Fx8; 2] {
        let mid = Fx8::from_array(RAMP).mul_add(Fx8::splat(self.near[1] * LANES as f32), Fx8::splat(self.mid(x, y)));
        [(mid - self.reach).max(Fx8::splat(self.farthest)), (mid + self.reach).min(Fx8::splat(self.nearest))]
    }

    /// The least and the most that it is nearer than another one in a block, if both went on over all of it.
    #[inline(always)]
    pub fn ahead(&self, of: &Piece, x: f32, y: f32) -> [f32; 2] {
        let mid = self.mid(x, y) - of.mid(x, y);
        let reach = (self.near[1] - of.near[1]).abs() * REACH[0] + (self.near[2] - of.near[2]).abs() * REACH[1];
        [mid - reach, mid + reach]
    }

    /// How near its nearest corner is.
    pub fn nearest_corner(&self) -> f32 {
        self.nearest
    }

    /// The nearest that any of it comes between two rows.
    pub fn nearest(&self, rows: [f32; 2]) -> f32 {
        let most = |k: usize, ends: [f32; 2]| self.near[k + 1] * (ends[(self.near[k + 1] > 0.0) as usize] - self.at[k]);
        (self.near[0] + most(0, self.across) + most(1, rows)).min(self.nearest)
    }

    /// Eight samples of line `l` in the block at `x`, `y`: how near they are, and what one sees there.
    #[inline(always)]
    pub fn samples(&self, l: usize, x: f32, y: f32) -> (Fx8, Ix8) {
        let (x, y) = (x + ACROSS[l] - self.at[0], y + (l as f32 + 0.5) / LINES as f32 - self.at[1]);
        let near = along(&self.near, x, y).min(Fx8::splat(self.nearest)).max(Fx8::splat(self.farthest));
        (near, self.sight(x, y))
    }

    /// What one sees in the middle of the eight pixels at `x`, `y`.
    #[inline(always)]
    pub fn pixels(&self, x: f32, y: f32) -> Ix8 {
        self.sight(x + 0.5 - self.at[0], y + 0.5 - self.at[1])
    }

    #[inline(always)]
    fn sight(&self, x: f32, y: f32) -> Ix8 {
        if self.flat {
            return Ix8::splat(self.what as i32);
        }
        let byte = |s: &Slope| along(s, x, y).clamp(0.0, 255.0).to_int();
        Ix8::splat((self.what & 0xffff_0000) as i32) | byte(&self.right).shl::<8>() | byte(&self.up)
    }
}

/// `slope` at eight places a pixel apart, the first of them at `x`, `y` from where it is reckoned.
#[inline(always)]
fn along(slope: &Slope, x: f32, y: f32) -> Fx8 {
    Fx8::from_array(RAMP).mul_add(Fx8::splat(slope[1]), Fx8::splat(slope[0] + slope[1] * x + slope[2] * y))
}
