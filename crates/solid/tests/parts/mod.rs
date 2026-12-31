//! Bodies to be joined and cut, and what is asked of what comes out.
#![allow(dead_code)]

use em_base::hash::Rng;
use em_solid::{Net, Skin, Solid};
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

pub type P3 = [f64; 3];

/// Triangles that turn against the clock as seen from outside.
#[derive(Clone, Default)]
pub struct Part {
    pub p: Vec<P3>,
    pub tri: Vec<[u32; 3]>,
    pub of: Vec<u32>,
}

impl Part {
    /// Standing on y = 0, on an outline that turns from x to z.
    pub fn prism(outline: &[[f64; 2]], high: f64) -> Part {
        let n = outline.len() as u32;
        let p = [0.0, high].iter().flat_map(|y| outline.iter().map(|q| [q[0], *y, q[1]])).collect();
        let mut part = Part { p, ..Part::default() };
        for i in 1..n - 1 {
            part.add([0, i, i + 1], 0);
            part.add([n, n + i + 1, n + i], 1);
        }
        for i in 0..n {
            let j = (i + 1) % n;
            part.add([i, i + n, j + n], 2 + i);
            part.add([i, j + n, j], 2 + i);
        }
        part
    }

    fn add(&mut self, t: [u32; 3], of: u32) {
        self.tri.push(t);
        self.of.push(of);
    }

    pub fn block(w: f64, h: f64, d: f64) -> Part {
        Part::prism(&[[-w / 2.0, -d / 2.0], [w / 2.0, -d / 2.0], [w / 2.0, d / 2.0], [-w / 2.0, d / 2.0]], h)
    }

    pub fn cyl(r: f64, h: f64, n: usize) -> Part {
        Part::prism(&(0..n).map(|k| (TAU * k as f64 / n as f64).sin_cos()).map(|(s, c)| [r * c, r * s]).collect::<Vec<_>>(), h)
    }

    pub fn ball(r: f64, n: usize) -> Part {
        let rows = n / 2;
        let round = |k: usize, all: f64, of: usize| (all * k as f64 / of as f64).sin_cos();
        let row = |j: usize| (0..n).map(move |i| (round(j, PI, rows), round(i, TAU, n))).map(move |((s, c), (t, u))| [r * s * u, r * c, r * s * t]);
        let mut ball = Part { p: [[0.0, r, 0.0]].into_iter().chain((1..rows).flat_map(row)).chain([[0.0, -r, 0.0]]).collect(), ..Part::default() };
        let at = |j: usize, i: usize| (1 + (j - 1) * n + i % n) as u32;
        let last = ball.p.len() as u32 - 1;
        for i in 0..n {
            ball.add([0, at(1, i + 1), at(1, i)], 0);
            for j in 1..rows - 1 {
                ball.add([at(j, i), at(j, i + 1), at(j + 1, i + 1)], 0);
                ball.add([at(j, i), at(j + 1, i + 1), at(j + 1, i)], 0);
            }
            ball.add([last, at(rows - 1, i), at(rows - 1, i + 1)], 0);
        }
        ball
    }

    pub fn moved(mut self, d: P3) -> Part {
        self.p.iter_mut().for_each(|p| (0..3).for_each(|k| p[k] += d[k]));
        self
    }

    pub fn turned(mut self, axis: usize, a: f64) -> Part {
        let ((s, c), i, j) = (a.sin_cos(), (axis + 1) % 3, (axis + 2) % 3);
        self.p.iter_mut().for_each(|p| (p[i], p[j]) = (c * p[i] - s * p[j], s * p[i] + c * p[j]));
        self
    }

    pub fn and(mut self, o: &Part) -> Part {
        let (base, of) = (self.p.len() as u32, self.of.iter().max().map_or(0, |f| f + 1));
        self.p.extend(&o.p);
        self.tri.extend(o.tri.iter().map(|t| t.map(|i| i + base)));
        self.of.extend(o.of.iter().map(|f| f + of));
        self
    }

    pub fn volume(&self) -> f64 {
        volume(&self.p, &self.tri)
    }

    pub fn solid(&self, net: &Net) -> Solid {
        Solid::new(net, &self.p, &self.tri, &self.of).unwrap_or_else(|f| panic!("{f}"))
    }
}

/// Room for what these tests make.
pub fn net() -> Net {
    Net::between([-8.0; 3], [8.0; 3])
}

pub fn volume(p: &[P3], tri: &[[u32; 3]]) -> f64 {
    tri.iter().map(|t| t.map(|i| p[i as usize])).map(|[a, b, c]| {
        (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
    }).sum()
}

/// How many sides of triangles do not have their neighbours.
pub fn open(skin: &Skin) -> usize {
    let mut sides: BTreeMap<[u32; 2], i32> = BTreeMap::new();
    for t in &skin.tri {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *sides.entry([a.min(b), a.max(b)]).or_default() += if a < b { 1 } else { -1 };
        }
    }
    sides.values().filter(|n| **n != 0).count()
}

/// The volume of a body, whose triangles have to be closed.
pub fn filled(solid: &Solid) -> f64 {
    let skin = solid.skin().unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(open(&skin), 0, "open sides of {} triangles", skin.tri.len());
    volume(&skin.p, &skin.tri)
}

/// Any body, turned any way; or `square` to the axes and on a coarse grid, so that faces and edges
/// fall together with those of others.
pub fn any(rng: &mut Rng, square: bool) -> Part {
    let mut r = |a: f64, b: f64| a + (b - a) * rng.f() as f64;
    let part = match r(0.0, 4.0) as usize {
        0 => Part::block(r(0.4, 1.4), r(0.4, 1.4), r(0.4, 1.4)),
        1 => Part::cyl(r(0.1, 0.5), 2.5, r(3.0, 43.0) as usize),
        2 => Part::ball(r(0.3, 0.8), 8 + 2 * r(0.0, 12.0) as usize),
        _ => Part::cyl(r(0.1, 0.4), 3.0, 24),
    };
    let (turns, place) = ([r(0.0, 6.0), r(0.0, 6.0)], [0; 3].map(|_| r(-0.5, 1.5)));
    if square {
        part.turned(1, 0.5 * PI * turns[0].floor()).moved(place.map(|v| (4.0 * v).round() / 4.0))
    } else {
        part.turned(0, turns[0]).turned(1, turns[1]).moved(place)
    }
}
