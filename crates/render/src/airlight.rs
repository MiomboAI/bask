//! Light from sky and windows in the haze, by place.
//!
//! How much of the sky a piece of air sees is asked anew on every line of
//! sight, and the answer is much the same for all that pass near each other.
//! So some paths go ahead and find out which places will be asked for; each of
//! these is lit once, and the paths of the picture read what is known there.
//!
//! The answers are for light on its way to the lens, since haze sends on most
//! of it nearly straight ahead. Lamps are left out: close to them nothing is
//! smooth. So is the sun, for which there are `Shafts`.

use crate::cells::{Cell, Cells};
use crate::frame::Settings;
use crate::path::{self, Aired};
use crate::prepare::Prepared;
use em_base::{par, V3};
use em_geo::Ray;

/// Paths of the picture for every one that goes ahead, fewest and most of them.
const PATHS: usize = 64;
const SCOUTS: [usize; 2] = [512, 65_536];
/// Handed to a thread at a time.
const LOAD: usize = 1024;
/// Looks at the light outside whenever a place was asked for, fewest and most
/// for one place.
const EACH: usize = 2;
const LEAST: usize = 4;
const MOST: usize = 32;
/// Edge of a place relative to its distance from the lens, and the distance
/// below which it is no longer smaller, cm.
const EDGE: f32 = 0.07;
const NEAR: f32 = 50.0;

#[derive(Default)]
pub struct Airlight {
    cells: Cells<3>,
    any: bool,
}

/// The place that somebody asks for at `p`, `far` from the lens. Random numbers
/// `u` interpolate.
pub fn place(p: V3, far: f32, u: [f32; 4]) -> Cell {
    Cell::within(p, EDGE * far.max(NEAR), u)
}

impl Airlight {
    pub fn new(r: &Prepared, set: &Settings) -> Airlight {
        if set.exact || r.scene.haze.is_none() || !r.lights.is_open() {
            return Airlight::default();
        }
        let scouts = (set.paths() / PATHS).clamp(SCOUTS[0], SCOUTS[1]);
        let load = |k: usize| path::air_ahead(r, set, k * LOAD..scouts.min((k + 1) * LOAD));
        let mut asked = par::map(scouts.div_ceil(LOAD), load).concat();
        asked.sort_by_key(|a| a.cell.key());
        // Under trees leaves are everywhere. A wall is another matter: there is
        // daylight on one side of it only.
        let walls = !r.lights.openings().is_empty();
        let places: Vec<&[Aired]> = asked.chunk_by(|a, b| a.cell == b.cell).filter(|a| !walls || is_whole(r, a)).collect();
        const GROUP: usize = 16;
        let least = if walls { 8 } else { LEAST };
        let light = |k: usize| {
            let group = &places[k * GROUP..places.len().min((k + 1) * GROUP)];
            path::lit_air(r, set, &group.iter().map(|a| looks(a, least)).collect::<Vec<_>>())
        };
        let lit = par::map(places.len().div_ceil(GROUP), light).concat();
        let cells = Cells::new(places.len() * 4);
        for (a, light) in places.iter().zip(&lit) {
            cells.get(a[0].cell, |_| light.to_array());
        }
        Airlight { any: !lit.is_empty(), cells }
    }

    pub fn is_empty(&self) -> bool {
        !self.any
    }

    /// Light that haze at a place sends towards the lens, for all that it
    /// scatters, if it is known.
    pub fn at(&self, place: Cell) -> Option<V3> {
        self.cells.peek(place).map(|[x, y, z]| V3::new(x, y, z))
    }
}

/// From where to look around for the light of a place: from wherever it was
/// asked for, which is surely in the air.
fn looks(place: &[Aired], least: usize) -> Vec<Aired> {
    let n = (place.len() * EACH).clamp(least, MOST);
    (0..n).map(|k| place[k * place.len() / n].clone()).collect()
}

/// Is there nothing between the points of a place?
fn is_whole(r: &Prepared, place: &[Aired]) -> bool {
    place.windows(2).all(|two| {
        let (from, to) = (two[0].p, two[1].p);
        let way = (to - from).len();
        way <= 0.0 || !r.matter.world.blocked(Ray { o: from, d: (to - from) / way, tmin: 0.0, tmax: way }, two[0].s)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{Medium, Within};
    use crate::prepare::ShotCache;
    use em_base::{v3, Xf};
    use em_scene::{Camera, Env, Haze, Scene};

    /// A place's airlight depends only on its own cell and samples, never on
    /// which other places share an 8-lane packet with it.
    #[test]
    fn place_light_is_independent_of_packet_neighbours() {
        let scene = Scene {
            env: Env::Uniform(V3::splat(500.0)),
            haze: Some(Haze { scatter: V3::splat(5e-4), absorb: V3::ZERO, g: 0.6, round: 0.0, through: 0.0, base: 0.0, half_height: 2e3, wisps: 0.0, drift: V3::ZERO }),
            camera: Camera { xf: [Xf::look_at(v3(0.0, 100.0, 200.0), v3(0.0, 100.0, -200.0), V3::Y); 2], ..Camera::default() },
            ..Scene::default()
        };
        let set = Settings { w: 64, h: 64, spp: 2, ..Settings::default() };
        let r = Prepared::new(&scene, &mut ShotCache::default(), &set);
        let mk = |p: V3, far: f32| Aired {
            p,
            within: Within { of: Medium::Haze, across: 1000.0, near: 0.1 },
            s: 0.5,
            cell: place(p, far, [0.25; 4]),
        };
        let a = looks(&[mk(v3(10.0, 120.0, -100.0), 300.0)], LEAST);
        let b = looks(&[mk(v3(-40.0, 90.0, -250.0), 450.0)], LEAST);
        let c = looks(&[mk(v3(25.0, 140.0, -400.0), 600.0)], LEAST);
        assert_eq!(a.len(), LEAST);
        let alone = path::lit_air(&r, &set, std::slice::from_ref(&b))[0];
        let paired = path::lit_air(&r, &set, &[a.clone(), b.clone(), c])[1];
        assert_eq!(alone, paired);
    }
}
