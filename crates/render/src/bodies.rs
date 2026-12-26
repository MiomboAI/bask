//! Nesting of clear bodies: which ones a ray is inside of, who owns the space
//! they share, and what crossing one of their surfaces means.

use crate::matter::Matter;
use em_base::{Fx8, Mx8};
use em_scene::{Material, Slot};

const NOTHING: u32 = u32::MAX;

/// The clear bodies a ray is inside of, by item. Four levels are enough for
/// a bubble in ice in a drink in a glass.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Inside([u32; 4]);

/// The surface of a clear body, as met by a ray.
pub struct Boundary {
    /// Far index of refraction over near; `None` where a higher-ranked body
    /// owns the space on both sides, so optically nothing is there.
    pub eta: Option<f32>,
    /// What the ray is inside of once it has crossed.
    pub far: Inside,
}

impl Inside {
    pub const AIR: Inside = Inside([NOTHING; 4]);

    fn without(mut self, item: u32) -> Inside {
        self.0.iter_mut().filter(|e| **e == item).for_each(|e| *e = NOTHING);
        self
    }

    fn with(mut self, item: u32) -> Inside {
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

    /// Its index of refraction.
    pub fn ior(&self, matter: &Matter) -> f32 {
        self.owner(matter).map_or(1.0, |m| m.ior)
    }

    /// Meet the surface of `item`, made of `m`, from outside or from within.
    pub fn boundary(&self, matter: &Matter, item: u32, m: &Material, outside: bool) -> Boundary {
        let rest = self.without(item);
        let far = if outside { rest.with(item) } else { rest };
        if rest.owner(matter).is_some_and(|o| o.rank > m.rank) {
            return Boundary { eta: None, far };
        }
        let around = rest.ior(matter);
        Boundary { eta: Some(if outside { m.ior / around } else { around / m.ior }), far }
    }
}

/// Eight rays cross surfaces of items made of the same material.
pub struct Crossing {
    /// Lanes where a boundary is there optically: elsewhere a higher-ranked
    /// body owns the space on both sides.
    pub real: Mx8,
    /// Far index of refraction over near.
    pub eta: Fx8,
    /// What the rays are inside of once they have crossed.
    pub far: [Inside; 8],
}

impl Crossing {
    /// Rays that are `inside` of these bodies meet surfaces of the items
    /// `item`, made of `m`, from outside or from within.
    pub fn new(matter: &Matter, m: &Material, item: [u32; 8], outside: Mx8, inside: [Inside; 8]) -> Crossing {
        let (mut real, mut eta, mut far) = (0, [1.0; 8], inside);
        for l in 0..8 {
            if m.drives(Slot::Clear) && !m.thin {
                let b = inside[l].boundary(matter, item[l], m, outside.has(l));
                real |= (b.eta.is_some() as u32) << l;
                (eta[l], far[l]) = (b.eta.unwrap_or(1.0), b.far);
            } else {
                real |= 1 << l;
                // A thin sheet that bends nothing in air is a mere filter, and
                // bends nothing in a liquid either.
                eta[l] = if m.thin && m.ior == 1.0 { 1.0 } else { m.ior / inside[l].ior(matter) };
            }
        }
        Crossing { real: Mx8::from_bits(real), eta: Fx8::from_array(eta), far }
    }

    /// Let the paths `idx` that are set in `lanes` cross.
    pub fn store(&self, inside: &mut [Inside], idx: &[u32; 8], lanes: Mx8) {
        lanes.each().for_each(|l| inside[idx[l] as usize] = self.far[l]);
    }
}
