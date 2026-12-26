//! Clouds: heaps with flat bases, streaks of ice high above them, and the
//! even grey deck of a dull day. Lengths are in kilometres.

use super::air::Air;
use super::canvas::{Layer, Paint, Tile};
use em_base::{v3, Fx8, Ix8, Mx8, V3, V3x8};
use em_field::noise;
use em_scene::Sky;
use std::f32::consts::PI;
use std::sync::Arc;

const EARTH: f32 = 6360.0;
/// Extinction inside a heap, per kilometre.
const DENSE: f32 = 45.0;
/// Light that has lost all direction dims with 1 / (1 + this times the depth)
/// on its way through (two-stream solution for droplets), and its share.
const SEEPS: f32 = 0.11;
const DIFFUSE: f32 = 0.25;
/// Share of the light of the air that comes straight from the sun.
const BEAM: f32 = 0.8;
/// Height of the ice clouds.
const ICE: f32 = 8.5;
/// Beyond this distance the air hides everything.
const FAR: f32 = 140.0;

/// Lumps are looked up at the outline of their heap, but for this share of the
/// way: there they stand on it, while in free space some would float.
const OUTSIDE: f32 = 0.85;
/// Heaps this close to each other grow together, in units of their distance.
const MERGE: f32 = 0.12;
/// No lump rises higher than this above the outline of its heap.
const HIGH: f32 = 0.3;
/// How far heaps stay beside the way to the sun, per distance.
const CLEAR: f32 = 0.03;

/// A heap as seen from a place: how deep that lies below its smooth outline,
/// in units of the distance between heaps and positive inside, where to look
/// up the lumps that stand on it there, and how large it can carry them, in
/// units of the largest there are.
#[derive(Copy, Clone)]
struct Heap {
    depth: Fx8,
    at: V3x8,
    large: Fx8,
}

impl Heap {
    fn none() -> Heap {
        Heap { depth: splat(-1.0), at: V3x8::zero(), large: Fx8::zero() }
    }

    fn select(m: Mx8, a: Heap, b: Heap) -> Heap {
        Heap { depth: m.select(a.depth, b.depth), at: V3x8::select(m, a.at, b.at), large: m.select(a.large, b.large) }
    }
}

/// A sheet of heaped clouds that grow from a common base.
struct Heaps {
    base: f32,
    /// Distance between neighbouring heaps.
    size: f32,
    /// Height of a heap relative to its radius.
    tall: f32,
    /// Share of the places where a heap could stand that are taken.
    cover: f32,
    /// Direction to the sun, its light, and what comes from above and below.
    to_sun: V3,
    sun: V3,
    above: V3,
    below: V3,
}

pub struct Clouds {
    air: Arc<Air>,
    sun: V3,
    heaps: Vec<Heaps>,
    ice: f32,
    deck: f32,
    /// Luminance of the deck at the zenith.
    pub grey: V3,
}

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

/// Smooth maximum: heaps that touch grow together.
fn join(a: Fx8, b: Fx8, k: f32) -> Fx8 {
    let h = (splat(k) - (a - b).abs()).max(Fx8::zero()) * (1.0 / k);
    a.max(b) + h * h * (k * 0.25)
}

fn phase(g: f32, c: Fx8) -> Fx8 {
    let d = c * (-2.0 * g) + (1.0 + g * g);
    ((d * d.sqrt()) * (4.0 * PI)).recip() * (1.0 - g * g)
}

impl Heaps {
    /// The two heaps that are nearest to `p`.
    fn around(&self, p: V3x8) -> [Heap; 2] {
        let q = V3x8::new(p.x, p.y - self.base, p.z) * (1.0 / self.size);
        let bend = noise::gradient::<true>(q * 0.8 + V3x8::splat(v3(3.7, 0.0, 9.1))).1;
        // Heaps gather in streets and leave wide gaps elsewhere.
        let crowd = noise::gradient::<false>(V3x8::new(q.x * 0.21, splat(5.5), q.z * 0.21)).0;
        let share = crowd * 0.8 + self.cover;
        let (x, z) = (q.x + bend.x * 0.16, q.z + bend.z * 0.16);
        let (fx, fz) = (x.floor(), z.floor());
        let (ix, iz) = (fx.to_int(), fz.to_int());
        let [mut first, mut second] = [Heap::none(); 2];
        for k in 0..9 {
            let (cx, cz) = (k % 3 - 1, k / 3 - 1);
            let h = (ix + Ix8::splat(cx)) * Ix8::splat(0x27d4_eb2f) + (iz + Ix8::splat(cz)) * Ix8::splat(0x1656_67b1);
            let h = (h ^ h.shr::<15>()) * Ix8::splat(0x2c1b_3c6d);
            let h = h ^ h.shr::<12>();
            let h = h * Ix8::splat(0x297a_2d39);
            let part = |s: Ix8| (s & Ix8::splat(1023)).to_float() * (1.0 / 1024.0);
            let (jx, jz, u) = (part(h), part(h.shr::<10>()), part(h.shr::<20>()));
            let v = part((h * Ix8::splat(0x1b87_3593)).shr::<13>());
            // Heaps shrink towards the gaps instead of ending abruptly.
            let r = (u * u * 0.55 + 0.22) * (0.75 + 0.5 * self.cover) * ((share - v) * 5.0).saturate();
            let m = V3x8::new(fx + jx + cx as f32, splat(self.base / self.size), fz + jz + cz as f32);
            // Those that would hide the sun stay smaller, to keep its disc
            // clear, or away if little would be left of them.
            let along = m.dot(V3x8::splat(self.to_sun)).max(Fx8::zero());
            let beside = (m.dot(m) - along * along).max(Fx8::zero()).sqrt();
            let room = (beside - along * CLEAR) * 0.8;
            let r = room.gt(r * 0.6).select(r.min(room), Fx8::zero());
            let (dx, dz) = (x - m.x, z - m.z);
            let dy = q.y / ((u * 0.7 + 0.65) * self.tall);
            let far = (dx * dx + dz * dz + dy * dy).sqrt();
            // Towards the outline, as seen from the middle of the heap.
            let out = (r / far.max(splat(0.05)) - 1.0) * (OUTSIDE * self.size);
            let this = Heap {
                depth: r.gt(splat(0.09)).select(r - far, splat(-1.0)),
                at: p + V3x8::new(dx, q.y, dz) * out,
                // Lumps larger than what carries them would float beside it.
                large: r * 2.6,
            };
            let nearer = this.depth.gt(first.depth);
            let next = Heap::select(nearer, first, this);
            first = Heap::select(nearer, this, first);
            second = Heap::select(next.depth.gt(second.depth), next, second);
        }
        [first, second]
    }

    /// Signed depth below the lumpy surface of the heaps around `p`, and by
    /// how much lumps raise it there; `layers` tells how fine they are.
    fn body(&self, p: V3x8, width: Fx8, layers: u32) -> (Fx8, Fx8) {
        let [first, second] = self.around(p);
        let raise = |h: &Heap, near: Mx8| {
            let near = near & h.depth.gt(splat(-HIGH));
            near.select(if near.any() { self.lumps(h, width, layers) } else { Fx8::zero() }, Fx8::zero())
        };
        let raised = raise(&first, Mx8::splat(true));
        // Where two meet each keeps its own lumps, or there would be a seam.
        let other = second.depth + raise(&second, (first.depth - second.depth).lt(splat(0.3)));
        (join(first.depth + raised, other, MERGE), raised)
    }

    /// Rounded lumps on lumps, from the size of a house block to the finest
    /// the `width` of a sample can show; in units of `size`.
    fn lumps(&self, on: &Heap, width: Fx8, layers: u32) -> Fx8 {
        let mut q = on.at * (1.9 / self.size);
        let mut width = width * (1.9 / self.size);
        let (mut amp, mut large, mut sum) = (0.4, on.large, Fx8::zero());
        for _ in 0..layers {
            let keep = (splat(1.6) - width * 2.0).saturate();
            if !keep.gt(Fx8::zero()).any() {
                break;
            }
            // Round on top, with sharp creases between.
            let near = noise::cells::<false>(q, Fx8::zero()).near;
            sum += (splat(0.36) - near * near) * keep * large.min(Fx8::one()) * amp;
            q = q * 2.17 + V3x8::splat(v3(11.3, 4.7, -8.9));
            width = width * 2.17;
            large = large * 2.17;
            amp *= 0.56;
        }
        sum
    }

    /// Droplet density in [0, 1] from the depth inside a heap at height `y`.
    /// It rises slowly at first: where dry air mixes in, a cloud thins out.
    fn density(&self, depth: Fx8, y: Fx8) -> Fx8 {
        let floor = ((y - self.base) * (24.0 / self.size)).saturate();
        let k = (depth * 40.0).saturate();
        k * (k * 0.8 + 0.2) * floor
    }

    /// Wisps torn off the edges, in units of `size`.
    fn wisps(&self, p: V3x8, width: Fx8) -> Fx8 {
        let f = 8.0 / self.size;
        let q = V3x8::new(p.x * f, p.y * (f * 1.7), p.z * f);
        noise::fbm::<false>(q, width * f, 5, 0.6).v * 0.045
    }

    /// How much more cloud than usual there is over a place on the base: it
    /// hangs lower there and is darker. About 0.
    fn thick(&self, p: V3x8, width: Fx8) -> Fx8 {
        let f = 1.6 / self.size;
        noise::fbm::<false>(V3x8::new(p.x * f, splat(3.5), p.z * f), width * f, 5, 0.55).v
    }

    /// Optical depth from `p` towards the sun.
    fn shade(&self, p: V3x8, width: Fx8) -> Fx8 {
        let (mut from, mut tau) = (0.0, Fx8::zero());
        for k in 0..6 {
            let to = 0.035 * 2f32.powi(k);
            let q = p.madd(V3x8::splat(self.to_sun), splat((from + to) * 0.5 * self.size));
            tau += self.density(self.body(q, width, 3).0, q.y) * ((to - from) * self.size * DENSE);
            from = to;
        }
        tau
    }

    /// How much of the `t` km of air in front of a heap the sun shines on, if
    /// seen at this cosine to it. The rest lies in the shadow of the heap:
    /// against the light this is most of the way, and makes it dark.
    fn sunlit(&self, t: Fx8, c: Fx8) -> Fx8 {
        let across = (Fx8::one() - c * c).sqrt().max(splat(0.03));
        let shadow = (c * 4.0).saturate() * (0.5 * self.size) / across;
        t * t / (t + shadow).max(splat(1e-3))
    }

    /// March eight rays through the sheet. Adds light to `light`, dims `pass`
    /// and returns the mean distance of what was seen.
    fn march(&self, d: V3x8, step: f32, light: &mut V3x8, pass: &mut Fx8) -> Fx8 {
        let top = self.base + self.size * self.tall * 1.1;
        let (lo, hi) = (reach(d.y, self.base), reach(d.y, top));
        let c = d.dot(V3x8::splat(self.to_sun));
        // Uneven steps turn terraces on the surface into faint grain.
        let grain = noise_of(d);
        let (mut t, mut seen, mut sum) = (lo + grain * (0.01 * self.size), Fx8::zero(), Fx8::zero());
        for k in 0..300 {
            let live = t.lt(hi) & t.lt(splat(FAR)) & pass.gt(splat(0.015));
            if !live.any() {
                break;
            }
            let p = at(d, t);
            let width = t * step;
            let (mut depth, raised) = self.body(p, width, 7);
            let mut thick = Fx8::zero();
            if depth.gt(splat(-HIGH)).any() {
                depth += self.wisps(p, width);
                thick = self.thick(p, width);
            }
            let rho = live.select(self.density(depth, p.y + thick * (0.05 * self.size)), Fx8::zero());
            let inside = rho.gt(Fx8::zero());
            // Approach the surface as fast as is safe, then take small steps.
            let fine = width.max(splat(0.006 * self.size)).min(splat(0.05 * self.size));
            let fine = fine * ((grain + k as f32 * 0.618).fract() * 0.8 + 0.6);
            // From afar this is as far as lumps may reach, not into them.
            let free = depth.lt(splat(-HIGH)).select((depth + HIGH) * -0.4, depth * -0.32) * self.size;
            let go = inside.select(fine, free.max(fine).min(splat(0.5 * self.size)));
            if inside.any() {
                let tau = self.shade(p, width);
                let mut s = V3x8::zero();
                // Light that has scattered n times: dimmer, softer, deeper.
                let (mut a, mut b, mut g) = (1.0, 1.0, 1.0);
                for _ in 0..6 {
                    let f = phase(0.78 * g, c) * 0.75 + phase(-0.25 * g, c) * 0.25;
                    s += V3x8::splat(self.sun) * (f * (tau * -b).exp() * a);
                    (a, b, g) = (a * 0.62, b * 0.42, g * 0.55);
                }
                // In the end it seeps through and comes out evenly to all
                // sides, which is what lights the far side of a cloud.
                s += V3x8::splat(self.sun) * (tau * SEEPS + 1.0).recip() * (DIFFUSE / PI);
                let h = ((p.y - self.base) * (1.4 / (self.size * self.tall))).saturate();
                let creases = (raised * 2.4 + 0.7).clamp(0.2, 1.0);
                let under = Fx8::one() - thick * (Fx8::one() - h) * 1.1;
                s += V3x8::mix(V3x8::splat(self.below), V3x8::splat(self.above), h) * creases * under;
                let gone = Fx8::one() - (rho * go * -DENSE).exp();
                let w = *pass * gone;
                *light += s * w;
                *pass = *pass - w;
                seen += w * t;
                sum += w;
            }
            t += live.select(go, Fx8::zero());
        }
        seen / sum.max(splat(1e-6))
    }
}

/// A random number in [0, 1) for every direction.
fn noise_of(d: V3x8) -> Fx8 {
    let h = (d.x.to_bits() * Ix8::splat(0x27d4_eb2f)) ^ (d.y.to_bits() * Ix8::splat(0x1656_67b1)) ^ d.z.to_bits();
    let h = (h ^ h.shr::<15>()) * Ix8::splat(0x2c1b_3c6d);
    (h ^ h.shr::<12>()).shr::<8>().to_float() * (1.0 / 16_777_216.0)
}

/// Distance along a ray from the ground until it is `h` above the round earth.
fn reach(sin: Fx8, h: f32) -> Fx8 {
    let b = sin * EARTH;
    (b * b + (2.0 * EARTH * h + h * h)).sqrt() - b
}

/// Position on a ray, heights measured from the curved ground.
fn at(d: V3x8, t: Fx8) -> V3x8 {
    let flat = d.x * d.x + d.z * d.z;
    V3x8::new(d.x * t, d.y * t + t * t * flat * (0.5 / EARTH), d.z * t)
}

impl Clouds {
    /// Painter for the clouds of `sky`, or none on a clear day.
    pub fn new(sky: &Sky, air: Arc<Air>) -> Option<Clouds> {
        if sky.overcast.max(sky.cumulus).max(sky.broken).max(sky.cirrus) <= 0.0 {
            return None;
        }
        let ground = sky.ground * (air.dome + air.direct * sky.sun.y.max(0.0)) * (0.35 / PI);
        let sheet = |base: f32, size: f32, tall: f32, cover: f32| Heaps {
            base,
            size,
            tall,
            cover,
            to_sun: sky.sun,
            sun: air.beam(base + size * tall * 0.3),
            above: air.dome * (0.7 / PI),
            below: ground + air.dome * (0.12 / PI),
        };
        let mut heaps = vec![];
        if sky.cumulus > 0.0 {
            heaps.push(sheet(1.1, 1.9, 0.62, sky.cumulus));
        }
        if sky.broken > 0.0 {
            heaps.push(sheet(2.3, 1.2, 0.3, sky.broken));
        }
        // An overcast sky passes about a third of the light, as measured.
        let grey = (air.dome.luma() + air.direct.luma() * sky.sun.y.max(0.0)) * 0.35 / (PI * 7.0 / 9.0);
        Some(Clouds { sun: sky.sun, heaps, ice: sky.cirrus, deck: sky.overcast, grey: v3(0.97, 1.0, 1.05) * grey, air })
    }

    fn ice(&self, d: V3x8, step: f32) -> (V3x8, Fx8, Fx8) {
        let t = reach(d.y, ICE);
        let p = d * t * (1.0 / 5.0);
        let width = t * step * (1.0 / 5.0) / d.y.max(splat(0.02));
        // Fall streaks drawn out along the wind and gently bent.
        let (x, z) = (p.x * 0.82 + p.z * 0.57, p.z * 0.82 - p.x * 0.57);
        let bend = noise::fbm::<false>(V3x8::new(x * 0.13, splat(1.5), z * 0.16), width * 0.16, 3, 0.45).v;
        let (u, v) = (x * 0.17 + bend * 0.5, z + bend * 1.7);
        let threads = noise::fbm::<false>(V3x8::new(u, splat(7.3), v * 1.5), width * 1.5, 7, 0.62).v;
        let patch = noise::fbm::<false>(V3x8::new(x * 0.1, splat(-3.1), z * 0.15), width * 0.15, 4, 0.5).v;
        let n = (patch * 1.2 + threads * 0.6 + (self.ice * 1.2 - 0.45)).saturate();
        let tau = n * n * self.ice * 0.9 / d.y.max(splat(0.12)).sqrt();
        let c = d.dot(V3x8::splat(self.sun));
        // The bulk of what crystals bend, what their edges throw close around
        // the sun, and what goes everywhere.
        let f = phase(0.66, c) * 0.4 + phase(0.96, c) * 0.15 + phase(0.0, c) * 0.9;
        let light = V3x8::splat(self.air.beam(ICE)) * f + V3x8::splat(self.air.dome * (0.35 / PI));
        (light, (tau * -1.0).exp(), t)
    }

    fn deck(&self, d: V3x8, step: f32) -> V3x8 {
        let t = reach(d.y, 1.0);
        let p = d * t;
        let width = t * step / d.y.max(splat(0.02));
        let n = noise::fbm::<false>(V3x8::new(p.x * 0.4, splat(2.2), p.z * 0.55), width * 0.5, 5, 0.55).v;
        V3x8::splat(self.grey) * ((d.y * 2.0 + 1.0) * (1.0 / 3.0) * (n * 0.28 + 1.0))
    }

    fn look(&self, d: V3x8, step: f32) -> (V3x8, Fx8) {
        let mut out = V3x8::zero();
        let mut pass = Fx8::one();
        // Light of a layer at distance `t` on its way through the air, of
        // which the sun shines on the first `sunlit` km.
        let mut behind_air = |light: V3x8, share: Fx8, t: Fx8, sunlit: Fx8| {
            let (l, s, t, near, d) = (light.to_lanes(), share.to_array(), t.to_array(), sunlit.to_array(), d.to_lanes());
            out += V3x8::from_lanes(|i| {
                if s[i] <= 0.0 {
                    return l[i];
                }
                let (gain, thru) = self.air.between(d[i], t[i]);
                gain.mix(self.air.between(d[i], near[i]).0, BEAM) * s[i] + thru * l[i]
            });
        };
        for h in &self.heaps {
            let (mut light, before) = (V3x8::zero(), pass);
            let t = h.march(d, step, &mut light, &mut pass);
            behind_air(light, before - pass, t, h.sunlit(t, d.dot(V3x8::splat(self.sun))));
        }
        if self.ice > 0.0 {
            let (light, thru, t) = self.ice(d, step);
            let share = pass * (Fx8::one() - thru);
            behind_air(light * share, share, t, t);
            pass = pass * thru;
        }
        // The deck hides whatever is above it.
        let deck = self.deck(d, step) * (pass * self.deck);
        (out + deck, pass * (1.0 - self.deck))
    }
}

impl Paint for Clouds {
    fn paint(&self, tile: &Tile) -> Vec<Layer> {
        let dirs = tile.directions();
        let mut out = Vec::with_capacity(dirs.len());
        for c in dirs.chunks(8) {
            let d = V3x8::from_lanes(|i| c[i.min(c.len() - 1)]);
            let (light, pass) = self.look(d, tile.step());
            let (l, p) = (light.to_lanes(), pass.to_array());
            out.extend((0..c.len()).map(|i| Layer { light: l[i], pass: p[i] }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    /// Light and share of passed light of a cloudy sky with the sun `up`
    /// degrees high, `off` degrees beside it and `high` above the horizon;
    /// and the light of the clear sky there.
    fn seen(up: f32, off: f32, high: f32) -> (f32, f32, f32) {
        let turned = |up: f32, off: f32| {
            let (e, a) = (up.to_radians(), off.to_radians());
            v3(e.cos() * a.sin(), e.sin(), -e.cos() * a.cos())
        };
        let sky = Sky { sun: turned(up, 0.0), cumulus: 0.5, ..Sky::default() };
        let air = Arc::new(Air::new(sky.sun, V3::ONE, sky.haze, sky.ground));
        let d = turned(high, off);
        let clear = air.sky(d).luma();
        let (light, pass) = Clouds::new(&sky, air).expect("clouds").look(V3x8::splat(d), 0.001);
        (light.to_lanes()[0].luma(), pass.to_array()[0], clear)
    }

    /// Brightness of the thick clouds in a band of the sky, relative to the
    /// clear sky beside them.
    fn thick(up: f32, from: f32) -> f32 {
        let all = (0..60).map(|i| seen(up, from + (i % 12) as f32 * 1.5, 5.0 + (i / 12) as f32 * 2.0));
        let mut dense: Vec<f32> = all.filter(|s| s.1 < 0.02).map(|s| s.0 / s.2).collect();
        assert!(dense.len() > 8, "only {} views meet a cloud", dense.len());
        dense.sort_by(f32::total_cmp);
        dense[dense.len() / 2]
    }

    #[test]
    fn clouds_are_dark_against_a_low_sun_and_bright_opposite() {
        let (against, opposite) = (thick(4.0, 6.0), thick(8.0, 160.0));
        assert!(against < 0.6, "{against} of the sky beside them");
        assert!(opposite > 1.5, "{opposite} of the sky beside them");
    }

    #[test]
    fn the_sun_stays_clear() {
        for up in [3.0, 8.0, 20.0, 45.0, 70.0] {
            let (_, pass, _) = seen(up, 0.0, up);
            assert!(pass > 0.95, "only {pass} of the sun {up} degrees up gets through");
        }
    }
}
