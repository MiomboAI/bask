//! Hairs on the glass of a lens, and what a cloth has left there.
//!
//! A thread of lint is a hundredth of a millimetre thick and hides next to nothing, but
//! it is long. Light that goes by it on both sides makes a line in the disc of a lamp far
//! out of focus, with fainter ones next to it: a dark one behind a hair, a bright one
//! behind a thread that lets light through and bends it. Wiping leaves scratches that are
//! finer still, some of them side by side. They lie where dust does (`dust`), so that only
//! one disc in many shows any.

use super::dust::{Spread, FAR, GLASSES};
use em_base::hash::{combine, Rng};
use em_base::Fx8;
use em_scene::Make;
use std::f32::consts::{PI, TAU};

/// Lengths are in radii of the pupil at f/2.
pub struct Stroke {
    /// From one of these to the next.
    points: Vec<(f32, f32)>,
    radius: f32,
    /// What is missing from the wave right behind it: how much, and how late, in radians. A
    /// dark hair takes some of it. One that light goes through holds it up.
    much: f32,
    late: f32,
    shift: f32,
}

/// What is missing if it is held up by the angle `by`: the wave less the late one.
fn held_up(by: f32) -> (f32, f32) {
    (2.0 * (0.5 * by).sin(), 0.5 * (by - PI))
}

/// So many hairs lie on an ordinary lens, and that share of all lenses has been wiped dry. In
/// photographs of lamps describers find one or two such lines in 8 of 45, and many side by side in 2.
const HAIRS: f32 = 0.15;
const WIPED: f32 = 0.07;
/// Half as wide as a hair and as a scratch.
const HAIR: f32 = 0.0008;
const SCRATCH: f32 = 0.0006;

/// Those on one lens. The ordinary one has none.
pub fn strokes(make: &Make) -> Vec<Stroke> {
    if make.seed == 0 {
        return vec![];
    }
    let mut r = Rng::new(combine(0x6861_6972, make.seed));
    let mut all = vec![];
    let place = |r: &mut Rng| {
        let (far, turn) = (FAR * r.f().sqrt(), TAU * r.f());
        ((far * turn.cos(), far * turn.sin()), GLASSES[(r.f() * GLASSES.len() as f32) as usize])
    };
    for _ in 0..(HAIRS * make.dust + r.f()) as usize {
        let (from, shift) = place(&mut r);
        let (long, mut turn) = (0.6 * 1.7f32.powf(r.gauss()), TAU * r.f());
        // It lies in a curl, tighter at one end than at the other.
        let (curl, more) = (1.2 * r.gauss(), 0.8 * r.gauss());
        let mut points = vec![from];
        for i in 0..PARTS {
            let (x, y) = points[i];
            points.push((x + long / PARTS as f32 * turn.cos(), y + long / PARTS as f32 * turn.sin()));
            turn += (curl + more * i as f32 / PARTS as f32) / PARTS as f32 * 2.0;
        }
        let (much, late) = if r.f() < 0.5 { (0.2 + 0.3 * r.f(), 0.0) } else { held_up(0.4 * PI * r.f()) };
        all.push(Stroke { points, radius: HAIR * 1.5f32.powf(r.gauss()), much, late, shift });
    }
    if r.f() < WIPED {
        for _ in 0..1 + (r.f() * 2.0) as usize {
            let ((x, y), shift) = place(&mut r);
            let (turn, far) = (TAU * r.f(), 0.02 + 0.08 * r.f());
            for i in 0..3 + (r.f() * 7.0) as usize {
                let (own, long) = (turn + 0.06 * r.gauss(), 0.35 * 1.8f32.powf(r.gauss()));
                let (aside, along) = (far * (i as f32 + 0.6 * r.gauss()), 0.3 * r.gauss());
                let (sin, cos) = own.sin_cos();
                let from = (x - aside * sin + along * cos, y + aside * cos + along * sin);
                let ((much, late), radius) = (held_up(PI * r.f()), SCRATCH * 1.5f32.powf(r.gauss()));
                all.push(Stroke { points: vec![from, (from.0 + long * cos, from.1 + long * sin)], radius, much, late, shift });
            }
        }
    }
    all
}

/// Straight parts of a hair.
const PARTS: usize = 6;

/// What one of them does in a disc.
struct Line {
    parts: Vec<Part>,
    middle: (f32, f32),
    /// How far from there it can be told from nothing.
    far: f32,
    shift: f32,
    spread: Spread,
    /// How much it takes from the wave right behind it, and how late that is.
    deep: f32,
    turn: f32,
}

struct Part {
    from: (f32, f32),
    along: (f32, f32),
    /// One over the square of its length.
    per: f32,
}

/// Those that show in one disc.
pub struct Lines(Vec<Line>);

impl Lines {
    /// `number` is Fresnel's for the disc at f/2 (`rings`), and `soft` the radius of the
    /// image of the lamp.
    pub fn new(strokes: &[Stroke], number: f32, soft: f32) -> Lines {
        let line = |s: &Stroke| {
            let spread = Spread::of(s.radius, number, soft);
            // A wave behind a line spreads to both sides only.
            let deep = s.much * s.radius * spread.strong().sqrt();
            let reach = spread.reach(2.0 * deep);
            if reach <= 0.0 {
                return None;
            }
            let n = s.points.len() as f32;
            let middle = s.points.iter().fold((0.0, 0.0), |m, p| (m.0 + p.0 / n, m.1 + p.1 / n));
            let wide = s.points.iter().map(|p| (p.0 - middle.0).hypot(p.1 - middle.1)).fold(0.0, f32::max);
            let part = |p: &[(f32, f32)]| {
                let along = (p[1].0 - p[0].0, p[1].1 - p[0].1);
                Part { from: p[0], along, per: (along.0 * along.0 + along.1 * along.1).max(1e-12).recip() }
            };
            Some(Line { parts: s.points.windows(2).map(part).collect(), middle, far: wide + reach, shift: s.shift, turn: 0.5 * spread.phase() + s.late, spread, deep })
        };
        Lines(strokes.iter().filter_map(line).collect())
    }

    /// Share of the light that they leave where it passes the pupil points `(x, y)`, all
    /// within `around` of `middle`, on its way to `(hx, hy)`, which lie around `film`.
    #[inline(always)]
    pub fn pass(&self, (x, y): (Fx8, Fx8), (hx, hy): (Fx8, Fx8), middle: (f32, f32), film: (f32, f32), around: f32) -> Fx8 {
        let mut left = Fx8::one();
        for l in &self.0 {
            let (dx, dy) = (middle.0 + l.shift * film.0 - l.middle.0, middle.1 + l.shift * film.1 - l.middle.1);
            if dx * dx + dy * dy > (l.far + around).powi(2) {
                continue;
            }
            let (x, y) = (x + hx * l.shift, y + hy * l.shift);
            let r2 = l.parts.iter().fold(Fx8::splat(f32::MAX), |least, p| {
                let (px, py) = (x - p.from.0, y - p.from.1);
                let t = ((px * p.along.0 + py * p.along.1) * p.per).clamp(0.0, 1.0);
                let (dx, dy) = (px - t * p.along.0, py - t * p.along.1);
                least.min(dx * dx + dy * dy)
            });
            left *= l.spread.passes(r2, l.deep, l.turn);
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn across((much, late): (f32, f32), radius: f32, number: f32) -> Vec<f32> {
        let stroke = Stroke { points: vec![(0.0, -0.4), (0.0, 0.4)], radius, much, late, shift: 0.0 };
        let lines = Lines::new(&[stroke], number, 0.0);
        let (none, at) = (Fx8::zero(), |i: i32| i as f32 * 0.002);
        (-250..=250).map(|i| lines.pass((Fx8::splat(at(i)), none), (none, none), (at(i), 0.0), (0.0, 0.0), 0.0).lane(0)).collect()
    }

    /// A hair takes about as much light as it hides, and leaves a dark line many times as
    /// wide as it is itself, with fainter ones next to it. One that only bends light takes
    /// none, and its line is bright.
    #[test]
    fn hairs_are_lines_with_fainter_ones_beside_them() {
        let (radius, step) = (0.003, 0.002);
        let dark = across((1.0, 0.0), radius, 600.0);
        let middle = dark.len() / 2;
        assert!((0.75..0.96).contains(&dark[middle]), "{}", dark[middle]);
        assert!(dark.iter().any(|v| *v > 1.02) && (dark[0] - 1.0).abs() < 0.01);
        // What a line with the profile of a bell leaves of the light: one less it, squared.
        let hidden: f32 = (-400..=400).map(|i| (i as f32 * radius * 0.01).powi(2)).map(|x2| 1.0 - (1.0 - (-x2 / radius.powi(2)).exp()).powi(2)).sum::<f32>() * radius * 0.01;
        let taken: f32 = dark.iter().map(|v| (1.0 - v) * step).sum();
        assert!((taken / hidden - 1.0).abs() < 0.15, "{taken} of {hidden}");
        assert!(across(held_up(0.2 * PI), radius, 600.0)[middle] > 1.05);
    }

    /// What lies on a glass far from the iris shows further aside in the discs at the side of
    /// the picture, and all of a curl shows whatever is looked at together.
    #[test]
    fn hairs_are_elsewhere_in_other_discs() {
        let hair = |points: Vec<(f32, f32)>, shift: f32| Lines::new(&[Stroke { points, radius: 0.003, much: 1.0, late: 0.0, shift }], 600.0, 0.0);
        let at = |lines: &Lines, (x, y): (f32, f32), film: (f32, f32), around: f32| {
            let of = |(x, y): (f32, f32)| (Fx8::splat(x), Fx8::splat(y));
            lines.pass(of((x, y)), of(film), (x, y), film, around).lane(0)
        };
        let straight = hair(vec![(0.0, -0.4), (0.0, 0.4)], 0.9);
        // The middle of the line and of all that is beside it.
        let lies = |film: (f32, f32)| {
            let (sum, all) = (-500..=500).map(|i| i as f32 * 0.002).map(|x| (x, (at(&straight, (x, 0.0), film, 0.0) - 1.0).powi(2))).fold((0.0, 0.0), |(s, a), (x, v)| (s + x * v, a + v));
            sum / all
        };
        assert!(lies((0.0, 0.0)).abs() < 0.003 && (lies((0.5, 0.0)) + 0.45).abs() < 0.003, "{} {}", lies((0.0, 0.0)), lies((0.5, 0.0)));
        let curl = hair((0..7).map(|i| i as f32 * 0.5).map(|a| (0.3 * a.cos(), 0.3 * a.sin())).collect(), 0.4);
        for i in 0..900 {
            let (p, film) = (((i % 30) as f32 * 0.03 - 0.45, (i / 30) as f32 * 0.03 - 0.45), (0.3, -0.2));
            let (one, many) = (at(&curl, p, film, 0.0), at(&curl, p, film, 0.2));
            assert!((one - many).abs() < 0.012, "{p:?}: {one} and {many}");
        }
    }

    /// Three lenses in four have none, and hardly one has many.
    #[test]
    fn most_lenses_are_clean() {
        let all: Vec<usize> = (1..=99).map(|n| strokes(&Make::number(n, 1.4).0).len()).collect();
        let (any, many) = (all.iter().filter(|n| **n > 0).count(), all.iter().filter(|n| **n > 2).count());
        assert!((16..30).contains(&any) && (2..12).contains(&many), "{any} have some, {many} many");
    }

    /// A wide lamp blurs them away, and an ordinary lens has none.
    #[test]
    fn wide_lamps_show_no_hairs() {
        // The first lens that has more than a hair or two.
        let make = (1..).map(|seed| Make { seed, dust: 3.0, ..Make::default() }).find(|make| strokes(make).len() > 3).unwrap();
        assert!(strokes(&Make::default()).is_empty());
        // How far the light is from even in all that the lens lets pass anywhere.
        let most = |soft: f32| {
            let lines = Lines::new(&strokes(&make), 600.0, soft);
            let (none, at) = (Fx8::zero(), |i: i32| i as f32 * 0.01);
            let off = |x: f32, y: f32| (lines.pass((Fx8::splat(x), Fx8::splat(y)), (none, none), (x, y), (0.0, 0.0), 0.0).lane(0) - 1.0).abs();
            (-250..=250).flat_map(|j| (-250..=250).map(move |i| (at(i), at(j)))).map(|(x, y)| off(x, y)).fold(0.0, f32::max)
        };
        assert!(most(0.0) > 0.1 && most(0.6) < 0.05, "{} {}", most(0.0), most(0.6));
    }
}
