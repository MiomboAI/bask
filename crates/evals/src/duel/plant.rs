//! Mistakes that are made in scenes on purpose, to see which tool tells.

use super::plan::{Camera, Matter, Plan, Shape, Thing, P};
use em_base::hash::Rng;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Half in the floor.
    Sunk,
    /// A hand above the floor.
    Floats,
    /// At the edge of the picture, half outside.
    Cut,
    /// Wholly behind another thing.
    Hidden,
    /// Two things in the same place.
    Through,
    Dark,
    Burnt,
    Blurred,
}

pub const KINDS: [Kind; 8] = [Kind::Sunk, Kind::Floats, Kind::Cut, Kind::Hidden, Kind::Through, Kind::Dark, Kind::Burnt, Kind::Blurred];

/// How high a hand is, in cm.
const HAND: f64 = 10.0;

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Sunk => "sunk",
            Kind::Floats => "floats",
            Kind::Cut => "cut",
            Kind::Hidden => "hidden",
            Kind::Through => "through",
            Kind::Dark => "dark",
            Kind::Burnt => "burnt",
            Kind::Blurred => "blurred",
        }
    }

    /// What a warning may speak of beside the names of the things concerned.
    /// These are generous to both: a word on the exposure will do for a
    /// picture that is too dark.
    pub fn words(self) -> &'static [&'static str] {
        match self {
            Kind::Cut => &["clipped", "edge of the picture"],
            Kind::Dark => &["dark", "black", "exposure", "blank"],
            Kind::Burnt => &["bright", "white", "burnt", "blown", "exposure", "blank"],
            Kind::Blurred => &["focus", "sharp", "blur"],
            _ => &[],
        }
    }
}

/// The same scene a little otherwise: seen from another side, and with its
/// things not quite where they were. It is still without a mistake: the camera goes
/// no further than leaves in the picture what was in it, and never into a thing or
/// through a wall.
pub fn varied(p: &Plan, seed: u32) -> Plan {
    let (mut p, mut rng) = (p.clone(), Rng::new(seed));
    let mut sway = |by: f64| (2.0 * rng.f() as f64 - 1.0) * by;
    for t in p.things.iter_mut().filter(|t| !t.ground) {
        let by = 0.04 * t.reach();
        (t.at[0], t.at[2]) = (t.at[0] + sway(by), t.at[2] + sway(by));
    }
    let (turn, far, old) = (sway(8.0), sway(0.04), p.camera.clone());
    for less in 0..8 {
        let share = 0.5f64.powi(less);
        let way = turned(minus(old.from, old.to), turn * share);
        p.camera.from = std::array::from_fn(|k| old.to[k] + way[k] * (1.0 + far * share));
        if shows_as_much(&p, &old) {
            return p;
        }
    }
    p.camera = old;
    p
}

/// Whether the plan's camera shows the middle of all that an `old` one did, or what
/// of it was at the edge of the picture already, and whether the way there is free.
fn shows_as_much(p: &Plan, old: &Camera) -> bool {
    let kept = p.subjects().all(|t| across(&p.camera, t.middle()).abs() < across(old, t.middle()).abs().max(0.97) + 0.03);
    let on_the_way = |i: usize| -> P { std::array::from_fn(|k| old.from[k] + (p.camera.from[k] - old.from[k]) * i as f64 / 32.0) };
    kept && !(0..=32).map(on_the_way).any(|at| p.things.iter().any(|t| touches(t, at)))
}

/// How much room a camera needs around it, cm.
const ROOM: f64 = 20.0;

/// Whether a camera at a point would be in a thing or almost so.
fn touches(t: &Thing, at: P) -> bool {
    let [x, y, z] = turned(minus(at, t.at), -t.turn);
    let aside = match t.shape {
        Shape::Box([w, _, d]) => (x.abs() - 0.5 * w).max(z.abs() - 0.5 * d),
        Shape::Ball(r) | Shape::Cylinder(r, _) => x.hypot(z) - r,
        Shape::Ring(large, small) => x.hypot(z) - large - small,
    };
    aside < ROOM && -ROOM < y && y < t.height() + ROOM
}

/// A plan with one mistake of a kind, and the things of which a warning may
/// speak.
pub fn planted(p: &Plan, kind: Kind, seed: u32) -> (Plan, Vec<String>) {
    let (mut p, mut rng) = (varied(p, seed), Rng::new(seed ^ 0x51));
    let all: Vec<usize> = (0..p.things.len()).filter(|i| !p.things[*i].ground).collect();
    let mut pick = |from: &[usize]| from[(rng.f() * from.len() as f32) as usize % from.len()];
    let solid: Vec<usize> = all.iter().copied().filter(|i| !matches!(p.things[*i].shape, Shape::Ring(..))).collect();
    let one = pick(if kind == Kind::Through { &solid } else { &all });
    let mut names = vec![p.things[one].name.clone()];
    let away = minus(p.camera.to, p.camera.from);
    match kind {
        Kind::Sunk => p.things[one].at[1] -= 0.5 * p.things[one].height(),
        Kind::Floats => p.things[one].at[1] += HAND,
        Kind::Cut => {
            // The camera turns until its middle is at the nearer edge.
            let middle = p.things[one].middle();
            let edge = across(&p.camera, middle).signum();
            let half = (18.0 / p.camera.lens).atan().to_degrees();
            for _ in 0..20 {
                let way = turned(minus(p.camera.to, p.camera.from), (across(&p.camera, middle) - edge) * half);
                p.camera.to = std::array::from_fn(|k| p.camera.from[k] + way[k]);
            }
        }
        Kind::Hidden => {
            let opaque = |i: &&usize| p.things[**i].of != Matter::Glass;
            let large = solid.iter().filter(opaque).max_by(|a, b| p.things[**a].reach().total_cmp(&p.things[**b].reach()));
            let before = p.things[*large.expect("a plan has a solid thing")].clone();
            // Small beside it, or it would look out on both sides of a post.
            let r = (0.15 * before.reach()).min(0.4 * narrow(&before));
            let wide = match before.shape {
                Shape::Box([w, _, d]) => 0.5 * w.hypot(d),
                _ => before.reach(),
            };
            let way = minus(before.at, p.camera.from);
            let far = way[0].hypot(way[2]);
            let by = (wide + 1.5 * r) / far;
            let at = [before.at[0] + by * way[0], 0.0, before.at[2] + by * way[2]];
            p.things.push(Thing { name: "pin".into(), shape: Shape::Ball(r), of: Matter::Matt([0.5, 0.35, 0.08]), at, tilt: 0.0, turn: 0.0, ground: false });
            names = vec!["pin".into()];
        }
        Kind::Through => {
            let others: Vec<usize> = solid.iter().copied().filter(|i| *i != one).collect();
            let other = pick(&others);
            // It comes nearer until a part of it is inside.
            let (a, b) = (p.things[one].clone(), p.things[other].clone());
            let way = minus(a.at, b.at);
            let near = 0.6 * (narrow(&a) + narrow(&b)) / way[0].hypot(way[2]).max(1e-6);
            p.things[one].at = [b.at[0] + near * way[0], a.at[1], b.at[2] + near * way[2]];
            names.push(b.name);
        }
        Kind::Dark => p.camera.stops = -6.0,
        Kind::Burnt => p.camera.stops = 5.0,
        Kind::Blurred => {
            let far = away.iter().map(|v| v * v).sum::<f64>().sqrt();
            (p.camera.stop, p.camera.focus) = (1.4, Some((0.12 * far).max(20.0)));
        }
    }
    (p, names)
}

/// Half of the smaller of its two measures along the floor.
fn narrow(t: &Thing) -> f64 {
    match t.shape {
        Shape::Box([w, _, d]) => 0.5 * w.min(d),
        Shape::Ball(r) | Shape::Cylinder(r, _) => r,
        Shape::Ring(large, small) => large + small,
    }
}

/// Where a point is across the picture: -1 at its left edge, 1 at its right.
fn across(c: &Camera, p: P) -> f64 {
    let ([x, y, z], d) = (minus(c.to, c.from), minus(p, c.from));
    let far = (x * d[0] + y * d[1] + z * d[2]) / (x * x + y * y + z * z).sqrt();
    (x * d[2] - z * d[0]) / x.hypot(z) / far * c.lens / 18.0
}

fn minus(a: P, b: P) -> P {
    std::array::from_fn(|k| a[k] - b[k])
}

/// Turned about the upright axis: what looks away from the front turns to the
/// right by so many degrees.
fn turned([x, y, z]: P, degrees: f64) -> P {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [x * cos - z * sin, y, x * sin + z * cos]
}

#[cfg(test)]
mod tests {
    use super::super::ours;
    use super::*;
    use em_lang::{Cache, Film};

    fn plans() -> Vec<Plan> {
        ["studio3", "yard", "bench", "hall"].map(|n| Plan::open(&format!("{}/../../evals/duel/plans/{n}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).into()
    }

    /// A box around it, as the plan has it, wherever it is turned.
    fn meet(a: &Thing, b: &Thing) -> bool {
        let (d, r) = (minus(a.middle(), b.middle()), narrow(a) + narrow(b));
        d[0].hypot(d[2]) < r && d[1].abs() < 0.5 * (a.height() + b.height())
    }

    #[test]
    fn what_is_planted_is_there_and_nothing_else() {
        for p in &plans() {
            for seed in 0..6 {
                let v = varied(p, seed);
                let things: Vec<&Thing> = v.subjects().collect();
                let pairs = |v: &[&Thing]| (0..v.len()).flat_map(|i| (0..i).map(move |j| (i, j))).filter(|(i, j)| meet(v[*i], v[*j])).count();
                assert_eq!(pairs(&things), 0, "{} {seed}", p.name);
                let of = |kind| planted(p, kind, seed);
                let (q, names) = of(Kind::Through);
                assert_eq!((names.len(), pairs(&q.subjects().collect::<Vec<_>>()) > 0), (2, true), "{} {seed}: {names:?}", p.name);
                let (q, names) = of(Kind::Cut);
                let t = q.things.iter().find(|t| t.name == names[0]).unwrap();
                assert!((across(&q.camera, t.middle()).abs() - 1.0).abs() < 1e-6, "{} {seed}", p.name);
                // The same by the check's own reckoning, from half of it.
                let film = Film::compile(&ours::film(&q)).unwrap();
                let survey = film.stage(0, Cache::default()).unwrap().survey().unwrap();
                let s = survey.sights.iter().find(|s| s.name == names[0]).unwrap();
                assert!(s.left == 0.0 || s.right == 1.0, "{} {seed}: {s:?}", p.name);
            }
        }
    }

    /// The check finds nothing wrong with any of them, least of all that something
    /// is out of the picture.
    #[test]
    fn varied_scenes_are_without_a_mistake() {
        for p in &plans() {
            for seed in 0..8 {
                let v = varied(p, seed);
                assert!(shows_as_much(&v, &p.camera), "{} {seed}", p.name);
                assert_ne!(v.camera.from, p.camera.from, "{} {seed}", p.name);
            }
        }
        // Ten metres to the side the camera is outside of the hall.
        let hall = plans().pop().unwrap();
        let mut out = hall.clone();
        out.camera.from[0] += 1000.0;
        assert!(!shows_as_much(&out, &hall.camera));
    }

    #[test]
    fn what_is_hidden_cannot_be_seen_at_all() {
        for p in plans() {
            for seed in 0..4 {
                let (q, _) = planted(&p, Kind::Hidden, seed);
                let film = Film::compile(&ours::film(&q)).unwrap();
                let survey = film.stage(0, Cache::default()).unwrap().survey().unwrap();
                assert!(survey.missed.iter().any(|m| m.name == "pin"), "{} {seed}: {:?}", p.name, survey.missed);
            }
        }
    }
}
