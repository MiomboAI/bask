//! What becomes of everything that moves in a shot, in numbers:
//!   cargo run --release -p em-lang --example fallen -- FILM.em SHOT [EVERY]
//! One line for each body: when it is let go, first bounces and comes to rest,
//! and how far it gets; its places every so many ticks if that is asked for;
//! then the knocks, with the densities of the two that met.

use em_base::{Xf, V3};
use em_lang::{Cache, Film};
use em_scene::sound::Voice;
use std::collections::BTreeMap;

const RATE: f32 = 60.0;
/// Shorter ways than this in a tick, in cm, are none.
const STILL: f32 = 0.004;

/// Something with the ticks in which it was there, and where.
struct Path {
    name: String,
    middle: V3,
    at: Vec<(usize, Xf)>,
}

impl Path {
    fn place(&self, k: usize) -> V3 {
        self.at[k].1.point(self.middle)
    }
    fn speed(&self, k: usize) -> V3 {
        (self.place(k) - self.place(k - 1)) * RATE
    }
    /// In radians per second.
    fn turn(&self, k: usize) -> f32 {
        let (a, b) = (&self.at[k - 1].1, &self.at[k].1);
        [(a.x, b.x), (a.y, b.y), (a.z, b.z)].map(|(a, b)| (b - a).len()).into_iter().fold(0.0, f32::max) * RATE
    }
    fn time(&self, k: usize) -> f32 {
        self.at[k].0 as f32 / RATE
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let src = std::fs::read_to_string(&args[1]).expect("a film");
    let shot = args[2].parse::<usize>().expect("the number of a shot") - 1;
    let every: usize = args.get(3).map_or(0, |a| a.parse().expect("so many ticks"));
    let film = Film::compile(&src).unwrap_or_else(|e| panic!("{e:?}"));
    let mut stage = film.stage(shot, Cache::default()).unwrap_or_else(|e| panic!("{e:?}"));
    let mut paths: BTreeMap<u64, Path> = BTreeMap::new();
    for k in 0..(film.shots[shot].dur * RATE) as usize {
        let t = k as f32 / RATE;
        for i in &stage.scene_between(t, t).unwrap_or_else(|e| panic!("{e:?}")).items {
            let new = || Path { name: i.materials[0].name.to_string(), middle: i.shape.bounds().center(), at: vec![] };
            paths.entry(i.id as u64).or_insert_with(new).at.push((k, i.xf[0]));
        }
    }
    for (id, p) in &paths {
        let n = p.at.len();
        let moves = |k: &usize| (p.speed(*k).len() + p.turn(*k)) / RATE > STILL;
        let (Some(first), Some(last)) = ((1..n).find(moves), (1..n).rfind(moves)) else { continue };
        let bounce = (2..n).find(|&k| p.speed(k).y - p.speed(k - 1).y > 3.0);
        println!(
            "{:12} {:4x} from {:.2} s, touches {:.2}, still {:.2}; {:.1?} -> {:.1?}, fastest {:.0} cm/s",
            p.name,
            id % 65536,
            p.time(first - 1),
            bounce.map_or(f32::NAN, |k| p.time(k)),
            p.time(last),
            p.place(0).to_array(),
            p.place(n - 1).to_array(),
            (1..n).map(|k| p.speed(k).len()).fold(0.0, f32::max),
        );
        for k in (1..n.min(last + 3)).filter(|k| every > 0 && k % every == 0) {
            println!("    {:.3} {:7.2?} v {:6.0?} turn {:.1}", p.time(k), p.place(k).to_array(), p.speed(k).to_array(), p.turn(k));
        }
    }
    for c in stage.sounds() {
        if let Voice::Knock(k) = &c.voice {
            println!("{:.3} at {:3.0} cm/s, {:?}", c.from, k.speed, k.solids.map(|s| s.stock.density));
        }
    }
}
