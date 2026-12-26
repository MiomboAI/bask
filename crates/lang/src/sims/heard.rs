//! What the simulations sound like: bodies that knock against each other and
//! against the scene or fall into a liquid, and liquids that are poured.

use super::bodies::Cast;
use super::pour::Jug;
use super::{Order, Physics};
use crate::group::Piece;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{Ray, Shape};
use em_scene::sound::{Knock, Solid, Stock, Voice};
use em_scene::Cue;
use em_sim::rigid::{self, Other};
use em_sim::{Obstacle, GRAVITY};
use std::collections::HashMap;

/// Knocks a shot can use; more run together into a noise anyway.
const MOST: usize = 1200;
/// Share of the energy of the hardest knock below which nobody hears one.
const FAINT: f32 = 1e-6;

impl Physics {
    /// What is heard between the scene times `from` and `to`, with times
    /// counted from the first.
    pub fn heard(&self, from: f32, to: f32) -> Vec<Cue> {
        let mut all = self.cast.as_ref().map_or(vec![], |c| [c.heard(from, to), c.splashes(from, to)].concat());
        all.extend(self.flows.iter().filter(|c| c.until > Some(from) && c.from < to).cloned());
        for c in &mut all {
            c.from -= from;
            c.until = c.until.map(|u| u - from);
        }
        all
    }
}

/// The sound of a pour in scene time. What is thick folds without a sound.
pub(super) fn flow(o: &Order, j: &Jug, end: f32) -> Option<Cue> {
    let (volume, lasts) = j.amount(end);
    let quiet = (j.liquid.viscosity / 3.0).min(1.0);
    if volume <= 0.0 || quiet == 1.0 {
        return None;
    }
    let (spout, column) = (o.xf.point(j.from), j.extent().transformed(&o.xf));
    let from = j.after + (2.0 * column.size().y / GRAVITY).sqrt();
    // A glass filled in ten seconds makes the usual sound.
    let rate = volume / lasts / 25.0;
    Some(Cue {
        from,
        until: Some(from + lasts),
        force: (0.6 * rate.powf(0.4) * (1.0 - quiet)).clamp(0.05, 1.0),
        gain: (8.0 * rate.log10() - 12.0 * quiet).clamp(-16.0, 4.0),
        at: Some(v3(spout.x, column.lo.y, spout.z)),
        id: hash::combine64(o.id, 0x666c_6f77),
        ..Cue::new(Voice::Pour)
    })
}

impl Cast {
    /// What falls into a liquid between two scene times, in scene time.
    fn splashes(&self, from: f32, to: f32) -> Vec<Cue> {
        if self.actors.is_empty() {
            return vec![];
        }
        let mut bake = self.bake.borrow_mut();
        bake.run(to - self.begin);
        let blows = bake.process().pools().iter().flat_map(|p| p.blows());
        let cues = blows.map(|(time, b)| {
            // A strawberry that falls 30 cm splashes as loud as splashes are.
            let energy = b.r.powi(3) * b.v.len2() / 2e5;
            let (voice, size) = if b.r < 1.0 { (Voice::Drip, b.r) } else { (Voice::Splash, b.r / 8.0) };
            Cue {
                from: time + self.begin,
                force: size.clamp(0.1, 1.0),
                gain: (7.0 * energy.max(1e-3).log10()).clamp(-20.0, 5.0),
                at: Some(b.at),
                id: hash::combine64(time.to_bits() as u64, b.at.x.to_bits() as u64),
                ..Cue::new(voice)
            }
        });
        cues.filter(|c| (from..to).contains(&c.from)).collect()
    }

    /// The impacts between two scene times, in scene time.
    fn heard(&self, from: f32, to: f32) -> Vec<Cue> {
        let (from, to) = (from - self.begin, to - self.begin);
        let mut bake = self.bake.borrow_mut();
        bake.run(to);
        let Some(bodies) = bake.process().bodies() else { return vec![] };
        let mut knocks: Vec<rigid::Knock> = bodies.knocks().to_vec();
        knocks.retain(|k| (from..to).contains(&k.time));
        knocks.sort_by(|a, b| b.energy().total_cmp(&a.energy()));
        let least = knocks.first().map_or(0.0, |k| FAINT * k.energy());
        knocks.truncate(MOST);
        // Bodies and obstacles are measured when they are first heard.
        let mut known: HashMap<(Other, usize), Solid> = HashMap::new();
        let mut cues = vec![];
        for k in knocks.iter().filter(|k| k.energy() > least) {
            let mut solid = |o: Other, n: V3| {
                let (body, parts) = match o {
                    Other::Body(i) => {
                        let (a, b, f) = bake.get(k.time);
                        let state = (a.bodies[i].0.mix(b.bodies[i].0, f), a.bodies[i].1.mix(b.bodies[i].1, f));
                        (bodies.pose(i, state), self.actors[i].pieces.iter().map(Part::of).collect())
                    }
                    Other::Mover(i) => (Xf::ID, self.near.iter().filter(|o| o.0.moves()).skip(i).take(1).map(|o| Part::at(o, k.time)).collect()),
                    Other::Still => (Xf::ID, self.near.iter().filter(|o| !o.0.moves()).map(|o| Part::at(o, 0.0)).collect::<Vec<_>>()),
                };
                let hit = struck(&parts, &body, k.place, n);
                *known.entry((o, hit.unwrap_or(usize::MAX))).or_insert_with(|| match (o, hit) {
                    // All of a body that is of one stuff swings together.
                    (Other::Body(_), Some(h)) => measured(parts[h].stock, parts.iter().filter(|p| p.stock == parts[h].stock)),
                    (_, Some(h)) => measured(parts[h].stock, [&parts[h].alone()].into_iter()),
                    _ => floor(Stock::default()),
                })
            };
            let solids = [solid(Other::Body(k.body), k.n), solid(k.other, -k.n)];
            let voice = Voice::Knock(Knock { solids, speed: k.speed, mass: k.mass });
            let id = hash::combine64(self.actors[k.body].tag, k.time.to_bits() as u64);
            cues.push(Cue { from: k.time + self.begin, at: Some(k.place), id, ..Cue::new(voice) });
        }
        cues.sort_by(|a, b| a.from.total_cmp(&b.from));
        cues
    }
}

/// A piece of a body, or an obstacle.
struct Part<'a> {
    shape: &'a Shape,
    xf: Xf,
    stock: Stock,
}

impl<'a> Part<'a> {
    fn of(p: &'a Piece) -> Part<'a> {
        Part { shape: &p.shape, xf: p.xf, stock: p.mats[0].stock }
    }
    fn at((o, stock): &'a (Obstacle, Stock), t: f32) -> Part<'a> {
        Part { shape: &o.shape, xf: o.at(t), stock: *stock }
    }
    /// The same in a frame of its own, as large as it is.
    fn alone(&self) -> Part<'a> {
        let m = Xf::scale(v3(self.xf.x.len(), self.xf.y.len(), self.xf.z.len()));
        Part { xf: m, ..*self }
    }
}

/// The part whose surface lies closest to `p` when looking along `n` into it.
fn struck(parts: &[Part], body: &Xf, p: V3, n: V3) -> Option<usize> {
    /// Contacts are only found to within a fraction of this, in cm.
    const REACH: f32 = 1.0;
    let from = p - n * REACH;
    let away = |part: &Part| {
        let xf = *body * part.xf;
        let b = part.shape.bounds().transformed(&xf);
        if !b.meets(&Aabb::new(p - V3::splat(REACH), p + V3::splat(REACH))) {
            return None;
        }
        let inv = xf.inverse();
        let mut ray = Ray { o: inv.point(from), d: inv.vector(n), tmin: 0.0, tmax: 2.0 * REACH };
        part.shape.hit(&mut ray, 0.0).0.map(|_| (ray.tmax - REACH).abs())
    };
    let near = parts.iter().enumerate().filter_map(|(i, part)| Some((i, away(part)?)));
    near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
}

/// Measure what its sound depends on.
fn measured<'a>(stock: Stock, parts: impl Iterator<Item = &'a Part<'a>>) -> Solid {
    let (mut bounds, mut volume, mut area) = (Aabb::EMPTY, 0.0, 0.0);
    for p in parts {
        bounds = bounds.union(&p.shape.mesh.bounds().transformed(&p.xf));
        let (v, a) = p.shape.mesh.measure(&p.xf);
        (volume, area) = (volume + v, area + a);
    }
    let s = bounds.size();
    let mut size = [s.x, s.y, s.z];
    size.sort_by(|a, b| b.total_cmp(a));
    if volume > 1e-3 * area * size[2] {
        return Solid { stock, size, area, wall: 2.0 * volume / area };
    }
    // An open surface stands for a sheet, or for a floor if it is large.
    if size[0] > 150.0 { floor(stock) } else { Solid { stock, size, area: 2.0 * area, wall: 0.05 } }
}

/// Ground of some stuff.
fn floor(stock: Stock) -> Solid {
    const BOARDS: f32 = 3.0;
    Solid { stock, size: [500.0, 400.0, BOARDS], area: 4e5, wall: BOARDS }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_scene::sound::{Knock, Voice};
    use em_scene::Cue;

    fn heard(src: &str) -> Vec<Cue> {
        Film::compile(src).unwrap().stage(0, Cache::default()).unwrap().sounds()
    }
    fn knocks(cues: &[Cue]) -> Vec<(f32, Knock)> {
        cues.iter().filter_map(|c| if let Voice::Knock(k) = &c.voice { Some((c.from, *k)) } else { None }).collect()
    }

    #[test]
    fn what_falls_is_heard_when_it_lands_and_by_what_it_is_made_of() {
        let all = heard("shot 2s\n  table\n    drop ball 1 glass from 20\n  camera on table");
        let k = knocks(&all);
        // 20 cm take 0.2 s.
        assert!((k[0].0 - 0.2).abs() < 0.03, "{}", k[0].0);
        let [ball, table] = k[0].1.solids;
        assert_eq!((ball.stock.density, table.stock.density), (2.5, 0.65));
        assert!((ball.size[0] - 2.0).abs() < 0.05 && (ball.wall - 0.667).abs() < 0.05, "{ball:?}");
        assert!(table.size[0] > 140.0 && table.wall > 1.0 && table.wall < 5.0, "{table:?}");
        assert!(k.windows(2).all(|w| w[0].0 <= w[1].0));
        assert!(all.iter().all(|c| c.at.is_some() || c.voice == Voice::Room));
    }

    #[test]
    fn a_strawberry_falls_into_milk_with_a_splash() {
        let all = heard("shot 2s\n  table\n    b = bowl with milk 70%\n    drop strawberry on b from 30\n  camera on b");
        let splash: Vec<&Cue> = all.iter().filter(|c| c.voice == Voice::Splash).collect();
        assert!(splash.len() == 1 && (splash[0].from - 0.25).abs() < 0.05, "{splash:?}");
    }

    #[test]
    fn walls_are_measured_not_guessed() {
        let k = knocks(&heard("shot 2s\n  table\n    tumbler loose\n    ball 1 steel at -20,1 push 150,0,0\n  camera on table"));
        let glass = k.iter().flat_map(|k| k.1.solids).find(|s| s.stock.density == 2.5).expect("the glass was hit");
        assert!(glass.wall < 0.6 && glass.size[0] > 10.0, "{glass:?}");
    }

    #[test]
    fn thin_liquids_gurgle_and_honey_is_silent() {
        let pour = |what: &str| {
            let all = heard(&format!("shot 4s\n  table\n    bowl\n      pour {what} from 20 rate 20 after 1 for 2\n  camera on bowl"));
            all.into_iter().find(|c| c.voice == Voice::Pour)
        };
        let milk = pour("milk").expect("milk is heard");
        assert!((milk.from - 1.2).abs() < 0.1 && (milk.until.unwrap() - 3.2).abs() < 0.1, "{milk:?}");
        assert!(pour("honey").is_none());
    }

    #[test]
    fn a_sound_the_film_asks_for_takes_the_place_of_the_same_from_physics() {
        let film = |more: &str| heard(&format!("shot 2s\n  table\n    drop ball 1 glass from 20\n  camera on table{more}"));
        assert!(!knocks(&film("")).is_empty());
        assert!(knocks(&film("\n  sound clink .2s")).is_empty());
        assert!(!knocks(&film("\n  sound rain")).is_empty());
        assert!(film("\n  sound none").is_empty());
        assert_eq!(film("\n  sound none\n  sound rain").len(), 1);
    }
}
