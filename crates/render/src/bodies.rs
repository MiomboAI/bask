//! Nesting of clear bodies: which ones a ray is inside of, who owns the space
//! they share, and what crossing one of their surfaces means.

use crate::matter::Matter;
use em_scene::Material;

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

    /// The material that fills the space here: that of the highest rank.
    pub fn owner<'r>(&self, matter: &'r Matter) -> Option<&'r Material> {
        self.0.iter().filter(|&&i| i != NOTHING).map(|&i| matter.body(i)).max_by_key(|m| m.rank)
    }

    /// Meet the surface of `item`, made of `m`, from outside or from within.
    pub fn boundary(&self, matter: &Matter, item: u32, m: &Material, outside: bool) -> Boundary {
        let rest = self.without(item);
        let far = if outside { rest.with(item) } else { rest };
        let other = rest.owner(matter);
        if other.is_some_and(|o| o.rank > m.rank) {
            return Boundary { eta: None, far };
        }
        let around = other.map_or(1.0, |o| o.ior);
        Boundary { eta: Some(if outside { m.ior / around } else { around / m.ior }), far }
    }
}
