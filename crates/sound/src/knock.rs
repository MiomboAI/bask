//! Two bodies meet. How long they touch decides which of their tones are
//! woken, their size and walls which tones those are, and what they are made
//! of how long they last. Centimetres, grams and seconds throughout.

use crate::dsp::*;
use em_base::hash::{combine, Rng};
use em_scene::sound::{Knock, Solid};
use std::f32::consts::TAU;

/// Speed of sound in air, cm/s.
const AIR: f32 = 34_300.0;
/// Tones below this are felt rather than heard, Hz.
const DEEP: f32 = 60.0;

/// The tones of a free body as multiples of its lowest: of a cup, which never
/// is quite round and so has most of them twice, of a rod, a disc and a lump.
const RIM: &[f32] = &[1.0, 1.02, 2.83, 2.87, 5.42, 5.5, 8.77, 12.9];
const ROD: &[f32] = &[1.0, 2.756, 5.404, 8.933, 13.34];
const DISC: &[f32] = &[1.0, 1.73, 2.33, 3.91, 4.11, 6.3, 6.71, 8.2, 9.1];
const LUMP: &[f32] = &[1.0, 1.51, 1.93, 2.4, 2.9];

/// The tones of a body in Hz, and how many alike each of them stands for. All
/// follow from the speed of sound, the thickness and the square of the size.
fn tones(s: &Solid) -> Vec<(f32, f32)> {
    let [a, b, c] = s.size;
    let stiff = s.stock.speed * 1e5 * s.wall;
    let (low, over) = if a > 3.0 * b {
        (1.4 * stiff / (a * a), ROD)
    } else if c < 0.25 * b {
        (stiff / (a * b), DISC)
    } else if s.wall > 0.18 * c {
        (2.5 * stiff / (a * a), LUMP)
    } else {
        // The rim runs along the two sides that are most alike.
        (0.5 * stiff / if a - b < b - c { a * b } else { b * c }, RIM)
    };
    if low > 2.5 * DEEP {
        return over.iter().map(|r| (low * r, 1.0)).collect();
    }
    // The tones of a board or a floor lie so close together that a few of
    // them, spread evenly for the ear, speak for all.
    const FEW: i32 = 14;
    let step = 24f32.powf(1.0 / FEW as f32);
    let hz = (0..FEW).map(|k| low.max(DEEP) * em_base::power(step, k));
    hz.map(|hz| (hz, (hz * (step - 1.0) / (0.58 * low.max(1.0))).max(1.0))).collect()
}

/// Seconds for which the two touch (Hertz).
fn touching(k: &Knock) -> f32 {
    let give: f32 = k.solids.iter().map(|s| 1.0 / (s.stock.density * (s.stock.speed * 1e5).powi(2))).sum();
    let round = 0.4 * k.solids[0].size[1].min(k.solids[1].size[1]);
    2.94 * (k.mass * k.mass * give * give / (round * k.speed)).powf(0.2)
}

/// What a microphone nearby picks up, in units of its own.
fn pressure(k: &Knock, seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let touch = touching(k);
    let mut parts = vec![];
    for s in &k.solids {
        let (side, tones) = (0.5 * s.area, tones(s));
        for &(hz, many) in &tones {
            // A blow that lasts longer than half a swing does not wake it.
            let woken = 1.0 / (1.0 + (2.0 * hz * touch).powi(2));
            // Small things push the air around themselves instead of away, and
            // so do the parts of a body that swing against each other: the
            // more of them, the higher the tone.
            let x = (TAU * hz / AIR).powi(2) * 0.25 * side;
            let away = x / (1.0 + x) * (tones[0].0 / hz).powf(0.7);
            let speed = 2.4 * k.mass * k.speed / s.mass().max(k.mass) * woken * many.sqrt();
            let amp = side * TAU * hz * speed * away;
            let fade = s.stock.ring / (hz.powf(0.7) * tones[0].0.powf(0.3));
            parts.push((hz * rng.range(0.995, 1.005), fade, amp * rng.range(0.4, 1.0)));
        }
    }
    let longest = parts.iter().map(|p| p.1).fold(0.0, f32::max);
    let mut out = vec![0.0; samples(longest.clamp(0.03, 3.0))];
    parts.iter().for_each(|&(hz, fade, amp)| ring(&mut out, hz, fade, amp, 0.0));
    // Being stopped short, the smaller one pushes the air by itself: a click.
    let small = k.solids.iter().map(|s| 0.5 * s.area * s.wall).fold(f32::INFINITY, f32::min);
    let click = 4.0 * small * k.speed / (AIR * touch * touch);
    burst(&mut out, combine(seed, 1), (0.5 / touch).clamp(150.0, 9000.0), 0.7, (12.0 * touch).max(0.0015), click);
    out
}

/// The knock as it goes into a film. Between a crumb and a hammer lie more
/// decibels than a film can use, so quiet ones are brought closer.
pub fn knock(k: &Knock, seed: u32) -> Vec<f32> {
    /// A marble falling on a glass from a hand's width, and its peak level.
    const USUAL: (f32, f32) = (9e7, -19.0);
    let mut x = pressure(k, seed);
    let peak = x.iter().fold(1e-9f32, |m, v| m.max(v.abs()));
    let level = USUAL.1 + 0.55 * 20.0 * (peak / USUAL.0).log10();
    let gain = db(level.min(-8.0)) / peak;
    x.iter_mut().for_each(|v| *v *= gain);
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_scene::sound::Stock;

    const GLASS: Stock = Stock { density: 2.5, speed: 5.3, ring: 450.0 };
    const CLAY: Stock = Stock { density: 2.3, speed: 4.6, ring: 150.0 };
    const OAK: Stock = Stock { density: 0.65, speed: 3.0, ring: 18.0 };

    fn ball(stock: Stock, d: f32) -> Solid {
        Solid { stock, size: [d; 3], area: 3.14 * d * d, wall: d / 3.0 }
    }
    fn tumbler() -> Solid {
        Solid { stock: GLASS, size: [11.0, 7.4, 7.4], area: 560.0, wall: 0.25 }
    }
    fn bowl() -> Solid {
        Solid { stock: CLAY, size: [16.0, 16.0, 6.5], area: 640.0, wall: 0.5 }
    }
    fn table() -> Solid {
        Solid { stock: OAK, size: [150.0, 90.0, 3.0], area: 28_000.0, wall: 2.9 }
    }
    /// Something falling on something else.
    fn hit(a: Solid, b: Solid, speed: f32) -> Knock {
        Knock { solids: [a, b], speed, mass: 1.0 / (1.0 / a.mass() + 1.0 / b.mass()) }
    }
    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0, |m, v| m.max(v.abs()))
    }
    /// Share of the energy above `hz`.
    fn above(x: &[f32], hz: f32) -> f32 {
        let mut f = Svf::new(hz, 0.7);
        let high: f32 = x.iter().map(|v| f.high(*v).powi(2)).sum();
        high / x.iter().map(|v| v * v).sum::<f32>()
    }
    /// Seconds until only a hundredth of the peak is left.
    fn length(x: &[f32]) -> f32 {
        let least = 0.01 * peak(x);
        x.iter().rposition(|v| v.abs() > least).unwrap_or(0) as f32 / RATE
    }

    #[test]
    fn size_and_walls_give_the_tone() {
        let low = |s: Solid| tones(&s)[0].0;
        assert!((900.0..1600.0).contains(&low(tumbler())), "{}", low(tumbler()));
        let teaspoon = Solid { stock: Stock { density: 7.8, speed: 5.1, ring: 600.0 }, size: [14.0, 3.0, 1.0], area: 40.0, wall: 0.17 };
        assert!((400.0..900.0).contains(&low(teaspoon)), "{}", low(teaspoon));
        assert!(low(ball(GLASS, 1.6)) > 20_000.0, "a marble has no tone one could hear");
        assert!(low(table()) < 70.0 && tones(&table()).len() > 12);
    }

    #[test]
    fn glass_rings_wood_thuds_and_fruit_is_dull() {
        let marble = knock(&hit(ball(GLASS, 1.6), tumbler(), 140.0), 1);
        let wood = knock(&hit(ball(OAK, 3.0), table(), 140.0), 1);
        let berry = knock(&hit(ball(Stock::default(), 1.4), bowl(), 140.0), 1);
        let pebble = knock(&hit(ball(CLAY, 1.4), bowl(), 140.0), 1);
        assert!(length(&marble) > 0.15 && length(&wood) < 0.12, "{} {}", length(&marble), length(&wood));
        assert!(above(&marble, 900.0) > 0.8 && above(&wood, 1500.0) < 0.4, "{} {}", above(&marble, 900.0), above(&wood, 1500.0));
        assert!(above(&berry, 3000.0) < 0.5 * above(&pebble, 3000.0), "{} {}", above(&berry, 3000.0), above(&pebble, 3000.0));
        assert!(peak(&berry) < 0.6 * peak(&pebble), "{} {}", peak(&berry), peak(&pebble));
    }

    #[test]
    fn harder_blows_are_louder_and_brighter() {
        let [soft, hard] = [20.0, 300.0].map(|v| knock(&hit(ball(OAK, 3.0), bowl(), v), 1));
        assert!(peak(&hard) > 2.0 * peak(&soft) && peak(&hard) < 0.4);
        assert!(above(&hard, 2500.0) > above(&soft, 2500.0));
    }
}
