//! Bodies joined and cut exactly.
//!
//! The corners of a body are laid on a net of whole numbers, far finer than what anybody sees or
//! makes. From there on nothing is rounded: which side of a plane a point is on is worked out in
//! whole numbers as long as it takes. So faces may lie in one plane, edges may meet corners, and
//! what comes out is closed, however often it is cut again. Every face knows the number that it was
//! brought in with. Triangles are made of it at the end only.

mod face;
mod fill;
mod fresh;
mod levels;
mod ray;
mod settle;
mod space;
mod stock;
mod tree;
mod weave;
mod wide;

use em_base::hash::Map;
use em_base::par;
use face::{Face, Side};
use space::{Space, REACH};
use std::fmt;
pub use stock::Stock;
use tree::Reach;
use weave::Edge;

/// The net on which corners lie. Bodies have to be on the same one to be joined.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Net {
    middle: [f64; 3],
    step: f64,
}

impl Net {
    /// The finest that has room for all that is between two corners.
    pub fn between(low: [f64; 3], high: [f64; 3]) -> Net {
        let half = (0..3).map(|k| 0.5 * (high[k] - low[k])).fold(1e-99, f64::max);
        // The next power of two, so that round numbers stay so, and with some steps to spare.
        let least = half / (REACH - 2) as f64;
        let below = f64::from_bits(least.to_bits() >> 52 << 52);
        let step = if below < least { 2.0 * below } else { below };
        Net { middle: [0, 1, 2].map(|k| (0.5 * (low[k] + high[k]) / step).round() * step), step }
    }

    fn corner(&self, p: [f64; 3]) -> Result<[i64; 3], Fault> {
        let own = [0, 1, 2].map(|k| ((p[k] - self.middle[k]) / self.step).round());
        // What is no number is not within either.
        if own.iter().all(|v| v.abs() <= REACH as f64) { Ok(own.map(|v| v as i64)) } else { Err(Fault::Outside(p)) }
    }

    fn place(&self, p: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| p[k] * self.step + self.middle[k])
    }
}

/// Why something cannot be joined or cut.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Fault {
    /// A face ends at this place and none goes on.
    Open([f64; 3]),
    /// A corner that is not on the net.
    Outside([f64; 3]),
    /// Two bodies that are not on the same net.
    Nets,
    /// What was found out about it does not agree with itself.
    Tangled,
}

impl Fault {
    fn open(space: &Space, edge: &Edge) -> Fault {
        let [a, b] = edge.ends.map(|p| space.points[p as usize].at);
        Fault::Open([0, 1, 2].map(|k| 0.5 * (a[k] + b[k])))
    }

    /// With places as they are off the net.
    fn on(self, net: &Net) -> Fault {
        if let Fault::Open(p) = self { Fault::Open(net.place(p)) } else { self }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Fault::Open([x, y, z]) => write!(f, "it is not closed at {x:.3},{y:.3},{z:.3}"),
            Fault::Outside([x, y, z]) => write!(f, "{x:.3},{y:.3},{z:.3} is too far away"),
            Fault::Nets => write!(f, "the bodies are not on the same net"),
            Fault::Tangled => write!(f, "its faces do not go around anything"),
        }
    }
}

impl std::error::Error for Fault {}

/// A closed body, or several. No two of its faces meet but along the sides that both have.
#[derive(Clone)]
pub struct Solid {
    net: Net,
    space: Space,
    faces: Vec<Face>,
    sides: Vec<Side>,
}

/// Triangles around a body.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin {
    pub p: Vec<[f64; 3]>,
    /// Against the clock as seen from outside.
    pub tri: Vec<[u32; 3]>,
    /// The number of the face that each is a part of.
    pub of: Vec<u32>,
}

impl Solid {
    /// The body within triangles that turn against the clock as seen from outside, each with the
    /// number of its face. They may go through each other: what is within any of them is solid.
    /// Triangles in one plane with one number become one face.
    pub fn new(net: &Net, p: &[[f64; 3]], tri: &[[u32; 3]], of: &[u32]) -> Result<Solid, Fault> {
        let mut space = Space::default();
        let mut seen: Map<[i64; 3], u32> = Map::default();
        let mut corners = Vec::with_capacity(p.len());
        for p in p {
            let at = net.corner(*p)?;
            corners.push(*seen.entry(at).or_insert_with(|| space.corner(at)));
        }
        let (faces, sides, known) = fresh::faces(&mut space, &corners, tri, of);
        let (faces, sides) = settle::settle(&mut space, &faces, &sides, faces.len(), &known, |deep| deep[0] > 0).map_err(|f| f.on(net))?;
        Ok(Solid { net: *net, space, faces, sides })
    }

    /// What is in either.
    pub fn join(self, other: &Solid) -> Result<Solid, Fault> {
        self.with(other, |deep| deep != [0; 2])
    }

    /// What is in this one and not in the other.
    pub fn cut(self, other: &Solid) -> Result<Solid, Fault> {
        self.with(other, |deep| deep == [1, 0])
    }

    /// What is in both.
    pub fn common(self, other: &Solid) -> Result<Solid, Fault> {
        self.with(other, |deep| deep == [1, 1])
    }

    fn with(mut self, other: &Solid, is_solid: impl Fn([i32; 2]) -> bool) -> Result<Solid, Fault> {
        if self.net != other.net {
            return Err(Fault::Nets);
        }
        let taken = self.space.take(&other.space, other.sides.iter().flat_map(|s| s.ends));
        let (second, first) = (self.faces.len(), self.sides.len());
        self.sides.extend(other.sides.iter().map(|s| Side { line: taken.lines[s.line as usize], ends: s.ends.map(|p| taken.points[p as usize]), ..*s }));
        self.faces.extend(other.faces.iter().map(|f| Face { plane: taken.planes[f.plane as usize], sides: f.sides.start + first..f.sides.end + first, ..f.clone() }));
        // No face of a body meets another of it but along their sides.
        let known: Vec<u32> = (0..self.faces.len()).map(|i| (i >= second) as u32).collect();
        let (faces, sides) = settle::settle(&mut self.space, &self.faces, &self.sides, second, &known, is_solid).map_err(|f| f.on(&self.net))?;
        Ok(Solid { faces, sides, ..self })
    }

    /// Whether nothing is left.
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Its triangles. Each corner is there once, and every side has its neighbour.
    pub fn skin(&self) -> Result<Skin, Fault> {
        let all = par::map(self.faces.len(), |i| fill::fill(&self.space, self.faces[i].plane, &self.sides[self.faces[i].sides.clone()]));
        let mut skin = Skin::default();
        let mut number = vec![u32::MAX; self.space.points.len()];
        for (face, tris) in self.faces.iter().zip(all) {
            for t in tris.ok_or(Fault::Tangled)? {
                let t = t.map(|p| {
                    let own = &mut number[p as usize];
                    if *own == u32::MAX {
                        *own = skin.p.len() as u32;
                        skin.p.push(self.net.place(self.space.points[p as usize].at));
                    }
                    *own
                });
                skin.tri.push(if face.up { t } else { [t[0], t[2], t[1]] });
                skin.of.push(face.of);
            }
        }
        Ok(skin)
    }

    /// The box around it, from its lowest to its highest corner. None if it is empty.
    pub fn bounds(&self) -> Option<[[f64; 3]; 2]> {
        let reach = Reach::of(self.faces.iter().flat_map(|f| f.reach.0));
        (!self.is_empty()).then(|| reach.0.map(|p| self.net.place(p)))
    }
}
