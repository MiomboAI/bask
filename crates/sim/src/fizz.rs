//! Bubbles that a sparkling drink lets go by itself: strings of them from a few
//! spots on the glass, each bubble larger and faster the longer it has risen.

use crate::bubbles::Bubble;
use crate::vessel::Vessel;
use em_base::hash::{combine, Rng};
use em_base::v3;
use std::f32::consts::TAU;

/// Spots per cm^2 of glass under the drink that let bubbles go.
const SPOTS: f32 = 0.12;
/// Radius a bubble has when it lets go, cm, and how much larger it is a second
/// later, as a share.
const BORN: (f32, f32) = (0.011, 0.019);
const GROWS: f32 = 1.1;
/// Small bubbles are the faster the larger they are: cm/s for a cm of radius.
const PACE: f32 = 240.0;

/// The bubbles at time `t` in a drink that stands `level` high and sparkles so
/// `much`, in the order of their numbers.
pub fn strings(v: &Vessel, level: f32, much: f32, seed: u32, t: f32) -> Vec<Bubble> {
    let wetted = TAU * v.wall(0.5 * level, 0.0) * level;
    (0..(much * SPOTS * wetted) as u32).flat_map(|i| string(v, level, Rng::new(combine(seed, i)), i, t)).collect()
}

fn string(v: &Vessel, level: f32, mut r: Rng, i: u32, t: f32) -> Vec<Bubble> {
    let (a, from) = (TAU * r.f(), 0.9 * level * r.f().powf(1.7));
    let (born, rate, sways) = (r.range(BORN.0, BORN.1), r.range(2.0, 7.0), r.range(0.01, 0.04));
    // So many has this spot let go since long ago, and how far is the next?
    let beat = 1000.0 + rate * t + r.f();
    let (count, next) = (beat.floor() as u32, beat.fract());
    let at = |k: u32, high: f32, r: f32| {
        // It winds its way up, close to the glass.
        let (to, way) = (sways * (high - from).min(1.0), 7.0 * high + k as f32);
        let out = v.wall(from, a).min(v.wall(high, a)) - r - 0.01 - to;
        let (x, z) = (out * a.cos() + to * way.cos(), out * a.sin() + to * way.sin());
        Bubble { id: i << 16 | k & 0xffff, p: v.foot + v3(x, high, z), r }
    };
    let mut all: Vec<Bubble> = (0..count)
        .map(|k| {
            let age = (k as f32 + next) / rate;
            let high = from + PACE * born * (age + 0.5 * GROWS * age * age);
            (k, high, born * (1.0 + GROWS * age))
        })
        .take_while(|(_, high, r)| high + r < level)
        .map(|(k, high, r)| at(count - k, high, r))
        .collect();
    all.reverse();
    // The next one still clings to the glass and grows.
    all.push(at(count + 1, from, born * next.sqrt()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::V3;

    #[test]
    fn bubbles_rise_in_the_glass_and_none_is_born_twice() {
        let side = |_: V3, d: V3| (d.y < 0.0).then_some(12.0).or(Some(3.0));
        let v = Vessel::find(v3(0.0, 12.0, 0.0), side).expect("a glass");
        let (a, b) = (strings(&v, 7.0, 1.0, 5, 2.0), strings(&v, 7.0, 1.0, 5, 2.02));
        assert!(a.len() > 20, "{}", a.len());
        assert!(a.windows(2).all(|w| w[0].id < w[1].id));
        for x in &a {
            assert!((0.0..7.0).contains(&x.p.y) && x.p.x.hypot(x.p.z) < 3.0, "{x:?}");
            if let Ok(k) = b.binary_search_by_key(&x.id, |y| y.id) {
                let up = b[k].p.y - x.p.y;
                assert!((0.0..0.4).contains(&up) && b[k].r >= x.r, "{up}");
            }
        }
    }
}
