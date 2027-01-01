//! Nesting of clear bodies: which ones a ray is inside of, who owns the space
//! they share, and what crossing one of their surfaces means.

use crate::matter::Matter;
use em_base::hash::combine64;
use em_base::{Fx8, Mx8};
use em_scene::{Material, Slot};

const NOTHING: u32 = u32::MAX;

/// How light goes in what fills a space.
#[derive(Copy, Clone)]
struct Index {
    /// Index of refraction for yellow light, and by what part of itself it is
    /// greater for blue light than for red.
    n: f32,
    parts: f32,
}

impl Index {
    const AIR: Index = Index { n: 1.0, parts: 0.0 };

    fn of(m: &Material) -> Index {
        Index { n: m.ior, parts: (m.ior - 1.0) / (m.abbe * m.ior) }
    }
}

/// The clear bodies a ray is inside of, by item. Four levels are enough for
/// a bubble in ice in a drink in a glass.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Inside([u32; 4]);

/// The surface of a clear body, as met by a ray.
pub struct Boundary {
    /// The indices on the near and on the far side; `None` where a higher-ranked
    /// body owns the space on both sides, so optically nothing is there.
    sides: Option<[Index; 2]>,
    /// What the ray is inside of once it has crossed.
    pub far: Inside,
}

impl Inside {
    pub const AIR: Inside = Inside([NOTHING; 4]);

    fn without(mut self, item: u32) -> Inside {
        self.0.iter_mut().filter(|e| **e == item).for_each(|e| *e = NOTHING);
        self
    }

    pub(crate) fn with(mut self, item: u32) -> Inside {
        if let Some(e) = self.0.iter_mut().find(|e| **e == NOTHING) {
            *e = item;
        }
        self
    }

    pub fn items(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().copied().filter(|&i| i != NOTHING)
    }

    /// The material that fills the space here: that of the highest rank.
    pub fn owner<'r>(&self, matter: &'r Matter) -> Option<&'r Material> {
        self.items().map(|i| matter.body(i)).max_by_key(|m| m.rank)
    }

    fn index(&self, matter: &Matter) -> Index {
        self.owner(matter).map_or(Index::AIR, Index::of)
    }

    /// Its index of refraction.
    pub fn ior(&self, matter: &Matter) -> f32 {
        self.index(matter).n
    }

    /// How many times as long as in the open light takes from one place to another.
    pub fn slows(&self, matter: &Matter) -> f32 {
        self.owner(matter).map_or(1.0, Material::slows)
    }

    /// Distinguishes what fills the space here, for caches keyed by place.
    pub fn key(&self) -> u64 {
        self.0.into_iter().fold(0u64, |k, i| k.wrapping_add(combine64(0x9e37_79b9, i as u64)))
    }

    /// Meet the surface of `item`, made of `m`, from outside or from within.
    pub fn boundary(&self, matter: &Matter, item: u32, m: &Material, outside: bool) -> Boundary {
        let rest = self.without(item);
        let far = if outside { rest.with(item) } else { rest };
        if rest.owner(matter).is_some_and(|o| o.rank > m.rank) {
            return Boundary { sides: None, far };
        }
        let (around, own) = (rest.index(matter), Index::of(m));
        Boundary { sides: Some(if outside { [around, own] } else { [own, around] }), far }
    }
}

/// Eight rays cross surfaces of items made of the same material.
pub struct Crossing {
    /// Lanes where a boundary is there optically: elsewhere a higher-ranked
    /// body owns the space on both sides.
    pub real: Mx8,
    /// Far index of refraction over near, and by what part of itself this is
    /// greater for blue light than for red.
    pub eta: Fx8,
    pub parts: Fx8,
    /// What the rays are inside of once they have crossed.
    pub far: [Inside; 8],
}

impl Crossing {
    /// Rays that are `inside` of these bodies meet surfaces of the items
    /// `item`, made of `m`, from outside or from within.
    pub fn new(matter: &Matter, m: &Material, item: [u32; 8], outside: Mx8, inside: [Inside; 8]) -> Crossing {
        let (mut real, mut eta, mut parts, mut far) = (0, [1.0; 8], [0.0; 8], inside);
        for l in 0..8 {
            if m.drives(Slot::Clear) && !m.thin {
                let b = inside[l].boundary(matter, item[l], m, outside.has(l));
                far[l] = b.far;
                if let Some([near, far]) = b.sides {
                    real |= 1 << l;
                    (eta[l], parts[l]) = (far.n / near.n, far.parts - near.parts);
                }
            } else {
                real |= 1 << l;
                // A thin sheet that bends nothing in air is a mere filter, and
                // bends nothing in a liquid either.
                eta[l] = if m.thin && m.ior == 1.0 { 1.0 } else { m.ior / inside[l].ior(matter) };
            }
        }
        Crossing { real: Mx8::from_bits(real), eta: Fx8::from_array(eta), parts: Fx8::from_array(parts), far }
    }

    /// Let the paths `idx` that are set in `lanes` cross.
    pub fn store(&self, inside: &mut [Inside], idx: &[u32; 8], lanes: Mx8) {
        lanes.each().for_each(|l| inside[idx[l] as usize] = self.far[l]);
    }
}
