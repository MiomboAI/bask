//! How light gets through a cloud of droplets.
//!
//! Droplets throw light on nearly straight ahead, so it takes many of them to
//! turn it round. What the sun sends in goes on as a beam that widens on its way
//! and gives a thin edge before the sun its glow; what has been turned round
//! diffuses through the body, white where it came in and dimmer the more cloud
//! lies between. Two depths tell of both: how much cloud there is towards the
//! light, and how much behind. The light of the sky comes in the same way, from
//! six sides.

use super::super::air::Air;
use super::march::{Detail, Droplets};
use em_base::{v3, Fx8, V3x8, V3};
use std::f32::consts::PI;

/// Mean cosine by which droplets turn light.
const AHEAD: f32 = 0.85;
/// Half of that light only bends round them, and by so many radians, if they
/// are 4.5 micrometres wide from the middle: this is the bright lining of clouds
/// next to the moon. Long waves bend further, as the three primaries do here:
/// so the lining is bluish close to the moon and brownish around that.
const BENT: f32 = 0.028;
const WAVES: V3 = v3(1.11, 1.0, 0.85);
/// Extinction where droplets are densest, per kilometre.
pub const DENSE: f32 = 42.0;
/// Places looked at on the way out of a cloud, each stretch twice as long as
/// the one before; length of the first in units of the distance of heaps.
const PLACES: usize = 5;
const FIRST: f32 = 0.028;
/// Depth below the surface at which light has forgotten where it came from.
const SKIN: f32 = 0.7;
/// Cosine of the angle to the sun within which an eye looks nearly along the way
/// that the light comes, and by how much more it is where both are the same.
pub const BESIDE: f32 = 0.9962;
const SAME: f32 = 0.0034;
/// How much sooner light is used up because a cloud has flanks.
const LEAK: f32 = 0.35;
/// Sunlight that thick cloud turns round on its lit side: with this it sends
/// four fifths of it back, as measured.
const TURNED: f32 = 1.05;

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

/// Henyey and Greenstein's phase function.
pub fn phase(g: Fx8, c: Fx8) -> Fx8 {
    let g2 = g * g;
    let d = g2 + 1.0 - c * g * 2.0;
    (Fx8::one() - g2) / (d * d.sqrt() * (4.0 * PI))
}

/// Light that falls on a cloud: from the sun, and from the sky and the ground on
/// six sides, of which the first faces the sun.
pub struct Lamps {
    sun: V3,
    /// Direction, and what falls on a plane that faces it, lux. Opposite sides
    /// follow each other.
    sides: [(V3, V3); 6],
}

impl Lamps {
    /// For a cloud about `high` km up, over ground that sends back `ground`.
    pub fn new(air: &Air, to_sun: V3, high: f32, ground: V3) -> Lamps {
        let side = to_sun.cross(if to_sun.y < 0.99 { V3::Y } else { V3::X }).norm();
        let over = side.cross(to_sun);
        let mut sides = [to_sun, -to_sun, side, -side, over, -over].map(|d| (d, V3::ZERO));
        let n = 600;
        for k in 0..n {
            let y = 1.0 - 2.0 * (k as f32 + 0.5) / n as f32;
            let (s, c) = (k as f32 * 2.399_963).sin_cos();
            let r = (1.0 - y * y).sqrt();
            let d = v3(r * c, y, r * s);
            let light = if y > 0.0 { air.sky(d) } else { ground };
            for (n, sum) in &mut sides {
                *sum += light * (n.dot(d).max(0.0) * 4.0 * PI / 600.0);
            }
        }
        Lamps { sun: air.beam(high), sides }
    }

    pub fn to_sun(&self) -> V3 {
        self.sides[0].0
    }

    /// Horizontal axis perpendicular to the sun's meridian (`sides[2]`).
    pub fn side(&self) -> V3 {
        self.sides[2].0
    }
}

/// How much cloud there is from `p` along `d`, as light that is turned
/// about feels it.
fn ahead(cloud: &dyn Droplets, p: V3x8, d: V3, width: Fx8, bubbles: u32) -> Fx8 {
    let size = cloud.size();
    let (mut from, mut tau) = (0.0, Fx8::zero());
    for k in 0..PLACES {
        let long = FIRST * em_base::power(2.0, k as i32);
        let q = p.madd(V3x8::splat(d), splat((0.5 * long + from) * size));
        // What is further away counts as a whole.
        let look = Detail { bubbles: bubbles.saturating_sub(k as u32 / 2), rags: false, over: [long, long * d.y.abs()] };
        let wide = width.max(splat(0.3 * long * size));
        tau += cloud.droplets(q, wide, look).0 * (long * size * DENSE);
        from += long;
    }
    tau * (1.0 - AHEAD)
}

/// Optical depths from `p` along the five ambient directions (away from the sun
/// and the four sides), optionally reusing cached depths along `±side`.
pub fn ambient(cloud: &dyn Droplets, p: V3x8, width: Fx8, lamps: &Lamps, cached_side: Option<[Fx8; 2]>) -> [Fx8; 5] {
    let [s_pos, s_neg] = cached_side.unwrap_or_else(|| [
        ahead(cloud, p, lamps.sides[2].0, width, 1),
        ahead(cloud, p, lamps.sides[3].0, width, 1),
    ]);
    [
        ahead(cloud, p, lamps.sides[1].0, width, 1),
        s_pos,
        s_neg,
        ahead(cloud, p, lamps.sides[4].0, width, 1),
        ahead(cloud, p, lamps.sides[5].0, width, 1),
    ]
}

/// Light that a place in a cloud sends on to an eye, given the precomputed
/// ambient depths along the five non-sun sides, if the way there makes an angle
/// of cosine `c` with that to the sun, and there is as much cloud `beyond` on
/// it as light would have to go through unturned.
pub fn glow(cloud: &dyn Droplets, p: V3x8, width: Fx8, c: Fx8, beyond: Fx8, rest: [Fx8; 5], lamps: &Lamps) -> V3x8 {
    let mut depth = [ahead(cloud, p, lamps.sides[0].0, width, 4), rest[0], rest[1], rest[2], rest[3], rest[4]];
    // The way of the eye is known much better than that of the light.
    let same = ((c - BESIDE) * (1.0 / SAME)).saturate();
    depth[0] += (beyond * (1.0 - AHEAD) - depth[0]) * same;
    // Nothing is lost inside, so what has been turned about is a mean of what
    // comes in on all sides, and the nearest count most.
    let near = depth.map(|a| (a + SKIN).sq().recip());
    let all = near.iter().fold(Fx8::zero(), |s, n| s + *n).recip();
    // The beam, and what has been turned round, which falls off evenly from
    // the lit side of a cloud to the other.
    let (to, behind) = (depth[0], depth[1]);
    // Of the beam a part has only been bent, again and again; the rest has the
    // spread that leaves the mean cosine of both as it must be.
    let met = to * (1.0 / (1.0 - AHEAD));
    let (bent, times) = ((met * -0.5).exp() * 0.5, met * 0.5 + 1.0);
    let lining = |wave: f32| phase((times * (-BENT * wave)).exp(), c) * bent;
    let turned = (to * -1.0).exp() * AHEAD - bent * (times * -BENT).exp();
    let wide = Fx8::one() - bent;
    let beam = V3x8::new(lining(WAVES.x), lining(WAVES.y), lining(WAVES.z)) + V3x8::gray(phase(turned / wide, c) * wide);
    let beam = beam * (to * (to * LEAK + 0.75) + 1.0).recip();
    let through = to + behind;
    let back = (behind + SKIN) / (through + 2.0 * SKIN) * through / ((through + 0.25) * (to * LEAK + 1.0).sq()) * (TURNED / PI);
    let mut out = V3x8::splat(lamps.sun) * (beam + V3x8::gray(back));
    for (near, (_, light)) in near.iter().zip(&lamps.sides) {
        out += V3x8::splat(*light) * (*near * all * (1.0 / PI));
    }
    out
}
