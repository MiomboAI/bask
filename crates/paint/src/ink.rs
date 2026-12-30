//! From samples to a row of the picture: even colours, shaded by the direction a surface faces, and ink along
//! every edge.

use crate::piece::{HALF, LINES};
use crate::raster::{Around, ROWS};
use crate::tones::{Look, Tone};
use em_base::simd::columns4;
use em_base::{Fx8, Ix8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;

/// Ink, and how much of it an edge gets.
pub const INK: [f32; 3] = [0.07, 0.08, 0.10];
const COVER: f32 = 0.82;

/// What a line of the hatching on the face of a cut leaves of its colour.
const HATCH: f32 = 0.55;

/// This share of the samples in a part of the picture can have ink on them before one line can no longer be told from the next.
const DENSE: f32 = 0.4;

/// How strong ink is in the eight pixels of a block in row `row` of those that are painted together, where such shares of the
/// samples have any: in the rows above these and in these, left of the block, in it and right of it. Where lines lie closer than
/// anybody can tell them apart they fade, or they would hide what they belong to.
#[inline(always)]
pub fn strength(inked: [[f32; 3]; 2], row: usize) -> Fx8 {
    let down = (row as f32 + 0.5) / ROWS as f32;
    let [a, b, c] = from_fn(|k| inked[0][k] + (inked[1][k] - inked[0][k]) * down);
    // From the middle of one block to that of the next.
    let across = Fx8::from_array([9.0, 11.0, 13.0, 15.0, 1.0, 3.0, 5.0, 7.0]) * (1.0 / 16.0);
    let share = across.mul_add(Fx8::from_array([b - a, b - a, b - a, b - a, c - b, c - b, c - b, c - b]), Fx8::from_array([a, a, a, a, b, b, b, b]));
    let fades = (Fx8::splat(DENSE) / share.max(Fx8::splat(DENSE))).min(Fx8::one());
    fades * fades
}

/// By how much the way a surface faces may change from pixel to pixel without an edge: so many steps of either
/// byte that tells it, and none of those above them, which tell whose surface it is.
const TURN: i32 = 36 << 8 | 36;
/// The bytes of a word that tell which way a surface faces.
const WAY: i32 = 0xffff;
/// How many pixels farther something of the same thing has to lie to be behind it and not beside it.
const BEHIND: f32 = 4.0;
/// Steps grow towards the rim of what is round. An edge is where one is so many times as large as the last.
const LEAP: f32 = 3.0;

/// How large a step between two pixels is: a share of how near they are, and so much more.
#[derive(Copy, Clone, Debug)]
pub struct Depth {
    pub share: f32,
    pub more: f32,
}

impl Depth {
    /// How much farther something is a pixel to the side if one looks at it at 45 degrees.
    pub fn pixel(&self, near: f32) -> f32 {
        near * self.share + self.more
    }
}

/// Light from the upper left, and enough of it from everywhere that something white in the shade is not taken for grey: what faces so
/// far right and up.
#[inline(always)]
fn shade(right: Fx8, up: Fx8) -> Fx8 {
    let front = (Fx8::one() - right.mul_add(right, up * up)).max(Fx8::zero()).sqrt();
    let lamp = right.mul_add(Fx8::splat(-0.42), up.mul_add(Fx8::splat(0.66), front * 0.62));
    lamp.max(Fx8::zero()).mul_add(Fx8::splat(0.5), up.mul_add(Fx8::splat(0.05), Fx8::splat(0.55)))
}

/// Where in line `l` of a block there is an edge: another thing begins there, the surface bends, or it steps back or forth.
#[inline(always)]
fn edges(a: &Around, l: usize, depth: Depth) -> Mx8 {
    let (near, what) = (a.own.near[l], a.own.what[l]);
    let least = near.mul_add(Fx8::splat(depth.share * BEHIND), Fx8::splat(depth.more * BEHIND));
    // What is a pixel to the side and what a pixel farther, and how near both are.
    let goes_on = |[there, farther]: [Ix8; 2], [beside, before]: [Fx8; 2]| {
        let leap = (beside - before).abs().mul_add(Fx8::splat(LEAP), least);
        // What bends as much before that is only round, or uneven.
        let turn = (there.bytes_apart(farther) & Ix8::splat(WAY)).bytes_added(Ix8::splat(TURN));
        what.like(there, turn) & (near - beside).abs().le(leap)
    };
    let beside = near.moved_up(a.left.near[l]);
    let there = what.from_bits().moved_up(a.left.what[l].from_bits()).map(Fx8::to_bits);
    !(goes_on(there, beside) & goes_on([a.above.what[l], a.next.what[l]], [a.above.near[l], a.next.near[l]]))
}

/// What the picture is painted with.
pub struct Paints {
    tones: Vec<Tone>,
    /// Which share of what lies behind it each hides.
    hides: Vec<f32>,
    /// The first number of what is seen where a body is cut: such faces are hatched, and those that touch each other lean to
    /// different sides. What is left of the colour of eight pixels in this row for both.
    cuts: u32,
    hatch: [Fx8; 2],
    pub depth: Depth,
    /// Colours of flat pieces that were wanted before.
    mixed: Vec<Mixed>,
}

/// The colour of all that is seen under one word, 0 to 1 and as the bytes of eight pixels.
#[derive(Copy, Clone)]
struct Mixed {
    what: u32,
    colour: [f32; 3],
    bytes: [u8; BYTES],
}

/// Bytes of a block of eight pixels.
pub const BYTES: usize = LANES * 3;
/// How many colours are kept, a power of two.
const KEPT: usize = 256;

impl Paints {
    pub fn new(looks: &[Look], cuts: u32, depth: Depth) -> Paints {
        let (tones, hides) = looks.iter().map(|l| (l.tone, l.hides)).unzip();
        let mut paints = Paints { tones, hides, cuts, hatch: [Fx8::one(); 2], depth, mixed: vec![] };
        let nothing = paints.mix(0);
        paints.mixed = vec![nothing; KEPT];
        paints
    }

    /// Have this where nothing is.
    pub fn lay_on(&mut self, ground: Tone) {
        if self.tones[0] != ground {
            self.tones[0] = ground;
            let nothing = self.mix(0);
            self.mixed.fill(nothing);
        }
    }

    /// Get ready for the pixels of a row.
    pub fn begin(&mut self, row: usize) {
        self.hatch = [row, LANES - row % LANES].map(|y| Fx8::from_array(from_fn(|x| if (x + y) % LANES == 0 { HATCH } else { 1.0 })));
    }

    pub fn is_cut(&self, what: u32) -> bool {
        what >> 16 >= self.cuts
    }

    fn mix(&self, what: u32) -> Mixed {
        let c = self.coloured(Ix8::splat(what as i32));
        let mut bytes = [0; BYTES];
        write(c, &mut bytes);
        Mixed { what, colour: [c.x.lane(0), c.y.lane(0), c.z.lane(0)], bytes }
    }

    fn flat(&mut self, what: u32) -> &Mixed {
        let at = (what.wrapping_mul(0x9e37_79b1) >> 24) as usize % KEPT;
        if self.mixed[at].what != what {
            self.mixed[at] = self.mix(what);
        }
        &self.mixed[at]
    }

    /// Blocks that show one flat piece and nothing else.
    #[inline(always)]
    pub fn run(&mut self, what: u32, out: &mut [u8]) {
        let bytes = self.flat(what).bytes;
        out.chunks_exact_mut(BYTES).for_each(|o| o.copy_from_slice(&bytes));
    }

    /// Eight pixels without an edge.
    #[inline(always)]
    pub fn even(&self, what: Ix8, out: &mut [u8]) {
        write(self.coloured(what), out);
    }

    /// Eight pixels with the ink on them, as strong as that; tells the share of the samples that have any.
    #[inline(always)]
    pub fn edged(&mut self, a: &Around, strong: Fx8, out: &mut [u8]) -> f32 {
        let part = 1.0 / LINES as f32;
        let (whats, flat) = (&a.own.what, a.flat);
        let ink: [Mx8; LINES] = [edges(a, 0, self.depth), edges(a, 1, self.depth), edges(a, 2, self.depth), edges(a, 3, self.depth)];
        let count = ink.iter().map(|i| i.bits().count_ones()).sum::<u32>() as f32 / (LANES * LINES) as f32;
        if !flat && count == 0.0 {
            // On a surface that bends evenly one sample tells as much as all of them.
            write(self.coloured(whats[0]), out);
            return count;
        }
        let covers = strong * COVER;
        let mut cover = Fx8::zero();
        ink.iter().for_each(|i| cover += i.select(covers * part, Fx8::zero()));
        let mut sum = V3x8::new(cover * INK[0], cover * INK[1], cover * INK[2]);
        // How much of each sample is left to see.
        let shows = ink.map(|i| i.select(covers.inv() * part, Fx8::splat(part)));
        if !flat || (self.cuts as usize) < self.tones.len() {
            for (what, shows) in whats.iter().zip(shows) {
                sum += self.coloured(*what) * shows;
            }
            write(sum, out);
            return count;
        }
        // Few flat pieces meet in one place, and each has one colour.
        let mut rest = [u8::MAX; LINES];
        for l in 0..LINES {
            while rest[l] != 0 {
                let what = whats[l].to_array()[rest[l].trailing_zeros() as usize];
                let mut all = Fx8::zero();
                for k in l..LINES {
                    let own = whats[k].eq(Ix8::splat(what));
                    all += own.select(shows[k], Fx8::zero());
                    rest[k] &= !own.bits() as u8;
                }
                let [r, g, b] = self.flat(what as u32).colour;
                sum += V3x8::new(all * r, all * g, all * b);
            }
        }
        write(sum, out);
        count
    }

    /// Lay something that one sees through over eight pixels where it is nearer than what is `solid` there, with ink on its edges.
    /// Tells the share of the samples that have any.
    #[inline(always)]
    pub fn over(&self, clear: &Around, solid: &[Fx8; LINES], strong: Fx8, out: &mut [u8]) -> f32 {
        let part = Fx8::splat(1.0 / LINES as f32);
        let (mut sum, mut hides, mut cover) = (V3x8::splat(V3::ZERO), Fx8::zero(), Fx8::zero());
        for (l, solid) in solid.iter().enumerate() {
            let (near, what) = (clear.own.near[l], clear.own.what[l]);
            let numbers = what.shr::<16>().to_array();
            let own = Fx8::from_array(numbers.map(|n| self.hides[n as usize]));
            let share = near.gt(*solid).select(own * part, Fx8::zero());
            sum += self.coloured(what) * share;
            hides += share;
            // Its outline runs along the pixels beside it as well.
            let near = near.max(near.moved_up(clear.left.near[l])[0]).max(clear.above.near[l]);
            cover += (edges(clear, l, self.depth) & near.gt(*solid)).select(part, Fx8::zero());
        }
        let ink = cover * strong * COVER;
        let below = |k: usize| Fx8::from_array(from_fn(|l| out[l * 3 + k] as f32 / 255.0));
        let [r, g, b] = from_fn(|k| {
            let c = below(k).mul_add(hides.inv(), [sum.x, sum.y, sum.z][k]);
            c.mul_add(ink.inv(), ink * INK[k])
        });
        write(V3x8::new(r, g, b), out);
        cover.sum() / LANES as f32
    }

    /// The colour of eight places on surfaces, 0 to 1.
    #[inline(always)]
    fn coloured(&self, what: Ix8) -> V3x8 {
        let byte = |v: Ix8| (v & Ix8::splat(255)).to_float().mul_add(Fx8::splat(1.0 / HALF), Fx8::splat(-1.0));
        let light = shade(byte(what.shr::<8>()), byte(what));
        let number = what.shr::<16>();
        let all = number.to_array();
        let tone = |n: i32| &self.tones[n as usize];
        let [r, g, b, own] = if number.eq(Ix8::splat(all[0])).all() { tone(all[0]).map(Fx8::splat) } else { columns4(all.map(tone)) };
        let mut light = own.mix(light, Fx8::one());
        if (self.cuts as usize) < self.tones.len() {
            let leans = (number & Ix8::splat(1)).eq(Ix8::splat(0)).select(self.hatch[0], self.hatch[1]);
            light = number.gt(Ix8::splat(self.cuts as i32 - 1)).select(light * leans, light);
        }
        V3x8::new(r * light, g * light, b * light)
    }
}

/// Take such a share of its light away from each of eight pixels.
#[inline(always)]
pub fn dim(out: &mut [u8], dark: Fx8) {
    let [r, g, b] = from_fn(|k| Fx8::from_array(from_fn(|l| out[l * 3 + k] as f32 / 255.0)) * dark.inv());
    write(V3x8::new(r, g, b), out);
}

/// Red, green and blue of eight pixels as bytes.
#[inline(always)]
fn write(c: V3x8, out: &mut [u8]) {
    let byte = |v: Fx8| v.saturate().mul_add(Fx8::splat(255.0), Fx8::splat(0.5)).to_int();
    (byte(c.x) | byte(c.y).shl::<8>() | byte(c.z).shl::<16>()).store24(out);
}
