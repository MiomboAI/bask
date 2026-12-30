//! From samples to a row of the picture: even colours, shaded by the direction a surface faces, and ink along
//! every edge.

use crate::piece::{HALF, LINES};
use crate::raster::Line;
use crate::tones::Tone;
use em_base::simd::columns4;
use em_base::{Fx8, Ix8, Mx8, V3x8, LANES};

/// Ink, and how much of it an edge gets.
const INK: [f32; 3] = [0.07, 0.08, 0.10];
const COVER: f32 = 0.82;

/// By how much the way a surface faces may change from pixel to pixel without an edge: so many steps of either
/// byte that tells it, and none of those above them, which tell whose surface it is.
const TURN: i32 = 36 << 8 | 36;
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

/// Light from the upper left and a little of it from everywhere, on what faces so far right and up.
#[inline(always)]
fn shade(right: Fx8, up: Fx8) -> Fx8 {
    let front = (Fx8::one() - right.mul_add(right, up * up)).max(Fx8::zero()).sqrt();
    let lamp = right.mul_add(Fx8::splat(-0.42), up.mul_add(Fx8::splat(0.66), front * 0.62));
    lamp.max(Fx8::zero()).mul_add(Fx8::splat(0.62), up.mul_add(Fx8::splat(0.06), Fx8::splat(0.44)))
}

/// Where in a line there is an edge: another thing begins there, the surface bends, or it steps back or forth.
#[inline(always)]
fn edges(l: &Line, depth: Depth) -> Mx8 {
    let least = l.near.mul_add(Fx8::splat(depth.share * BEHIND), Fx8::splat(depth.more * BEHIND));
    let goes_on = |(what, near, before): (Ix8, Fx8, Fx8)| {
        let leap = (near - before).abs().mul_add(Fx8::splat(LEAP), least);
        l.what.like(what, Ix8::splat(TURN)) & (l.near - near).abs().le(leap)
    };
    !(goes_on(l.left) & goes_on(l.above))
}

/// What the picture is painted with.
pub struct Paints {
    tones: Vec<Tone>,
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
    pub fn new(tones: Vec<Tone>, depth: Depth) -> Paints {
        let mut paints = Paints { tones, depth, mixed: vec![] };
        let nothing = paints.mix(0);
        paints.mixed = vec![nothing; KEPT];
        paints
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

    /// Eight pixels with the ink on them. `flat` tells that all pieces that show there are.
    #[inline(always)]
    pub fn edged(&mut self, lines: &[Line; LINES], flat: bool, out: &mut [u8]) {
        let part = 1.0 / LINES as f32;
        let ink = lines.each_ref().map(|l| edges(l, self.depth));
        let mut cover = Fx8::zero();
        ink.iter().for_each(|i| cover += i.select(Fx8::splat(COVER * part), Fx8::zero()));
        let mut sum = V3x8::new(cover * INK[0], cover * INK[1], cover * INK[2]);
        // How much of each sample is left to see.
        let shows = ink.map(|i| i.select(Fx8::splat((1.0 - COVER) * part), Fx8::splat(part)));
        if !flat {
            for (l, shows) in lines.iter().zip(shows) {
                sum += self.coloured(l.what) * shows;
            }
            return write(sum, out);
        }
        // Few flat pieces meet in one place, and each has one colour.
        let mut rest = [u8::MAX; LINES];
        for l in 0..LINES {
            while rest[l] != 0 {
                let what = lines[l].what.to_array()[rest[l].trailing_zeros() as usize];
                let mut all = Fx8::zero();
                for k in l..LINES {
                    let own = lines[k].what.eq(Ix8::splat(what));
                    all += own.select(shows[k], Fx8::zero());
                    rest[k] &= !own.bits() as u8;
                }
                let [r, g, b] = self.flat(what as u32).colour;
                sum += V3x8::new(all * r, all * g, all * b);
            }
        }
        write(sum, out);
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
        let light = own.mix(light, Fx8::one());
        V3x8::new(r * light, g * light, b * light)
    }
}

/// Red, green and blue of eight pixels as bytes.
#[inline(always)]
fn write(c: V3x8, out: &mut [u8]) {
    let byte = |v: Fx8| v.saturate().mul_add(Fx8::splat(255.0), Fx8::splat(0.5)).to_int();
    let all = (byte(c.x) | byte(c.y).shl::<8>() | byte(c.z).shl::<16>()).to_array();
    for (px, c) in out.chunks_exact_mut(3).zip(all) {
        px.copy_from_slice(&c.to_le_bytes()[..3]);
    }
}
