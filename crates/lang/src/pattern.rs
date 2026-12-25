//! Patterns: noises, and thresholds that stay true when a pattern becomes too
//! fine to see.
//!
//! A noise fades to its mean where its detail is finer than a pixel. What is
//! made from it must not vanish with it: a wall half covered with specks has
//! to become an even half tone, not bare. Noises report the variance they
//! dropped, so a threshold can widen by as much and settle on the share of
//! the surface that is covered.

use crate::ast::Span;
use crate::error::{err, Result};
use crate::eval::Env;
use crate::value::{Val, S};
use em_base::V3;
use em_field::{Bin, Graph, Pattern, Tex, Un};

/// The hump whose running sum is a smoothstep of width 1 has variance 1/20.
const HUMP: f32 = 20.0;

/// Language functions that sum octaves of a pattern, with the octaves and
/// gain they have unless told otherwise.
const LAYERED: &[(&str, Pattern, f32, f32)] = &[
    ("noise", Pattern::Fbm, 1.0, 0.5),
    ("fbm", Pattern::Fbm, 5.0, 0.5),
    ("ridge", Pattern::Fbm, 5.0, 0.5),
    ("spots", Pattern::Spots, 3.0, 1.0),
    ("scratch", Pattern::Scratch, 2.0, 1.0),
];

impl Env {
    /// Variance that footprint filters removed from `x`, if it has any.
    fn lost(&mut self, x: S) -> Option<S> {
        let (S::N(n), Some(g)) = (x, &mut self.graph) else { return None };
        let v = g.lost(n);
        (g.constant(v) != Some(0.0)).then_some(S::N(v))
    }

    /// 0 where `x` is below `a`, 1 above `b`, smooth between.
    pub fn smooth(&mut self, a: S, b: S, x: S) -> S {
        let (w, d) = (self.bin(Bin::Sub, b, a), self.bin(Bin::Sub, x, a));
        let mut k = self.bin(Bin::Div, d, w);
        if let Some(v) = self.lost(x) {
            let ww = self.mul(w, w);
            let r = self.bin(Bin::Div, S::K(HUMP), ww);
            let r = self.mul(v, r);
            let r = self.add(r, S::K(1.0));
            let wider = self.un(Un::Sqrt, r);
            let c = self.add(k, S::K(-0.5));
            let c = self.bin(Bin::Div, c, wider);
            k = self.add(c, S::K(0.5));
        }
        self.ease(k)
    }

    /// 1 where `x` is positive, else 0.
    pub fn above(&mut self, x: S) -> S {
        let Some(v) = self.lost(x) else {
            return self.bin(Bin::Less, S::K(0.0), x);
        };
        let w = self.mul(v, S::K(HUMP));
        let w = self.add(w, S::K(1e-9));
        let w = self.un(Un::Sqrt, w);
        let k = self.bin(Bin::Div, x, w);
        let k = self.add(k, S::K(0.5));
        self.ease(k)
    }

    pub fn abs(&mut self, x: S) -> S {
        let Some(v) = self.lost(x) else {
            return self.un(Un::Abs, x);
        };
        // Mean distance from zero of a value spread around `x`.
        let v = self.mul(v, S::K(std::f32::consts::FRAC_2_PI));
        let xx = self.mul(x, x);
        let s = self.add(xx, v);
        self.un(Un::Sqrt, s)
    }

    /// Smoothstep of 0..1.
    fn ease(&mut self, k: S) -> S {
        let k = self.bin(Bin::Max, k, S::K(0.0));
        let k = self.bin(Bin::Min, k, S::K(1.0));
        let two = self.mul(k, S::K(-2.0));
        let r = self.add(two, S::K(3.0));
        let kk = self.mul(k, k);
        self.mul(kk, r)
    }

    /// Fractional part; a pattern of stripes, so it filters like a noise.
    pub fn fract(&mut self, x: S) -> S {
        match x {
            S::K(v) => S::K(v - v.floor()),
            x => self.texture(Tex::Saw, 0, vec![x]),
        }
    }

    /// Whole part; turns into a ramp where the steps are too fine to see.
    pub fn floor(&mut self, x: S) -> S {
        match x {
            S::K(v) => S::K(v.floor()),
            x => self.texture(Tex::Saw, 2, vec![x]),
        }
    }

    /// Square, with the mean square of what was filtered out.
    pub fn square(&mut self, x: S) -> S {
        let xx = self.mul(x, x);
        match self.lost(x) {
            Some(v) => self.add(xx, v),
            None => xx,
        }
    }

    /// Call pattern function `f`, or `None` if it is not one.
    pub fn pattern(&mut self, f: &str, a: &[Val], at: Span) -> Option<Result<Val>> {
        let layered = LAYERED.iter().find(|l| l.0 == f);
        if layered.is_none() && !matches!(f, "cells" | "cellid" | "crack" | "hash") {
            return None;
        }
        Some(self.pattern_value(f, layered, a, at).map(|s| Val::Num(s, crate::ast::Unit::None)))
    }

    fn pattern_value(&mut self, f: &str, layered: Option<&(&str, Pattern, f32, f32)>, a: &[Val], at: Span) -> Result<S> {
        let most = if layered.is_some() { 3 } else { 1 };
        if a.is_empty() || a.len() > most {
            return err(at, format!("{f}() takes a position such as p*4{}", ["", ", octaves and gain"][(most > 1) as usize]));
        }
        let p = a[0].parts();
        if p.is_empty() || p.len() > 3 {
            return err(at, format!("{f}() takes a position such as p*4, not {}", a[0].what()));
        }
        if let Some(&(_, pattern, octaves, gain)) = layered {
            let k = |i: usize, d: f32| a.get(i).map_or(Some(d), |v| v.num());
            let (Some(octaves), Some(gain)) = (k(1, octaves), k(2, gain)) else {
                return err(at, format!("{f}() octaves and gain must be constants"));
            };
            let (octaves, gain) = (octaves.clamp(1.0, 12.0) as u8, (gain * 256.0).clamp(1.0, 1024.0) as u16);
            let v = self.texture(Tex::Layers { pattern, octaves, gain }, 0, p);
            if f == "ridge" {
                let v = self.abs(v);
                return Ok(self.bin(Bin::Sub, S::K(1.0), v));
            }
            return Ok(v);
        }
        Ok(match f {
            "cells" => self.texture(Tex::Cells, 0, p),
            "cellid" => self.texture(Tex::Cells, 2, p),
            "crack" => self.texture(Tex::Cells, 1, p),
            _ => self.texture(Tex::PerCell, 0, p),
        })
    }

    /// Output `i` of a noise at up to three coordinates.
    pub fn texture(&mut self, kind: Tex, i: u8, mut c: Vec<S>) -> S {
        c.resize(3, S::K(0.0));
        if c.iter().all(|s| s.known().is_some()) {
            // Outside a field: evaluate a throwaway one-point program.
            let mut g = Graph::new();
            let q = [0, 1, 2].map(|k| g.k(c[k].known().unwrap()));
            let t = g.tex(kind, q);
            let o = g.out(t, i);
            return S::K(g.compile(&[o]).eval_points(&[V3::ZERO], 0.0)[0]);
        }
        let q = [self.node(c[0]), self.node(c[1]), self.node(c[2])];
        let g = self.graph.as_mut().expect("symbolic value outside a field");
        let t = g.tex(kind, q);
        S::N(g.out(t, i))
    }
}
