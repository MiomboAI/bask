//! Built-in things that are more than a surface: emitters, openings,
//! vapour, and the liquid inside a vessel.

use crate::args::Got;
use crate::ast::Span;
use crate::build::Builder;
use crate::error::{err, Result};
use crate::group::{Group, Solid};
use crate::material::MatRef;
use crate::prims::D;
use crate::value::Val;
use em_base::{color, hash, v3, Aabb, Xf, V3};
use em_geo::{shapes, Mesh};
use em_scene::{Light, LightShape, Volume};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

pub struct Lamp {
    pub name: &'static str,
    pub params: &'static [(&'static str, D)],
}

pub const LAMPS: &[Lamp] = &[
    // A glowing ball: `bulb .6 lumens 400 kelvin 2400`.
    Lamp { name: "bulb", params: &[("radius", D::Num(1.0)), ("lumens", D::Num(800.0)), ("kelvin", D::Num(2700.0))] },
    // A glowing rectangle standing in the xy plane, facing +z.
    Lamp {
        name: "panel",
        params: &[("size", D::Req), ("nits", D::Num(5000.0)), ("kelvin", D::Num(5600.0)), ("focus", D::Num(0.0)), ("hidden", D::Off)],
    },
    // An opening that lets the sky into a room, facing +z.
    Lamp { name: "opening", params: &[("size", D::Req)] },
    // A cloud: density is an expression over p and t.
    Lamp {
        name: "vapor",
        params: &[("size", D::Req), ("density", D::Field), ("thick", D::Num(0.05)), ("dark", D::Num(0.0)), ("phase", D::Num(0.5)), ("nits", D::Num(0.0)), ("kelvin", D::Num(1900.0))],
    },
];

pub fn find(name: &str) -> Option<&'static Lamp> {
    LAMPS.iter().find(|l| l.name == name)
}

/// Warm or cool white of unit luminance.
pub fn white(kelvin: f32) -> V3 {
    color::blackbody(kelvin.clamp(1000.0, 20_000.0))
}

impl Builder<'_> {
    pub(crate) fn lamp(&mut self, l: &'static Lamp, got: &Got, at: Span) -> Result<Group> {
        let num = |n: &str| {
            let d = l.params.iter().find(|p| p.0 == n).map_or(0.0, |p| if let D::Num(d) = p.1 { d } else { 0.0 });
            got.vals.get(n).and_then(|v| v.num()).unwrap_or(d)
        };
        let tint = got.edits.sets.iter().rev().find(|s| s.0 == "color").and_then(|s| s.1.v3());
        let light = |k: f32| match tint {
            Some(c) => c / c.luma().max(1e-6),
            None => white(k),
        };
        let size = || -> Result<Vec<f32>> {
            match got.vals.get("size").and_then(Val::nums) {
                Some(s) if s.len() >= 2 || l.name == "vapor" => Ok(s),
                _ => err(at, format!("{} needs a size like 60x90", l.name)),
            }
        };
        match l.name {
            "bulb" => {
                let r = num("radius");
                // Lambertian sphere: flux = radiance * pi * area.
                let area = 4.0 * PI * r * r * 1e-4;
                let emit = light(num("kelvin")) * (num("lumens") / (PI * area));
                let shape = LightShape::Sphere { c: v3(0.0, r, 0.0), r };
                let mesh = move || {
                    let mut m = shapes::sphere(r, 48);
                    m.transform(&Xf::translate(v3(0.0, r, 0.0)));
                    Ok(m)
                };
                self.emitter(hash::combine64(1, r.to_bits() as u64), mesh, Light { shape, emit, focus: 0.0 }, false, at)
            }
            "panel" | "opening" => {
                let s = size()?;
                let (w, h) = (s[0], s[1]);
                let c = v3(0.0, h * 0.5, 0.0);
                let (u, v) = (v3(w * 0.5, 0.0, 0.0), v3(0.0, h * 0.5, 0.0));
                if l.name == "opening" {
                    let light = Light { shape: LightShape::Portal { c, u, v }, emit: V3::ZERO, focus: 0.0 };
                    return Ok(Group { lights: vec![light], ..Group::default() });
                }
                let emit = light(num("kelvin")) * num("nits");
                let mesh = move || {
                    let mut m = shapes::plane(w, h);
                    m.transform(&(Xf::translate(c) * Xf::rotate(V3::X, PI * 0.5)));
                    Ok(m)
                };
                let key = hash::combine64(hash::combine64(2, w.to_bits() as u64), h.to_bits() as u64);
                let shape = LightShape::Rect { c, u, v };
                self.emitter(key, mesh, Light { shape, emit, focus: num("focus") }, num("hidden") > 0.0, at)
            }
            _ => {
                let s = size()?;
                let g = |i: usize| s[i.min(s.len() - 1)];
                let half = v3(g(0) * 0.5, 0.0, g(2) * 0.5);
                let bounds = Aabb::new(-half, half + v3(0.0, g(1), 0.0));
                let Some((e, span)) = got.fields.get("density") else {
                    return err(at, "vapor needs a density over p, like fbm(p*.2-(0,t*6,0))");
                };
                let density = Arc::new(self.field(e, *span, 1..=1)?);
                let k = num("thick");
                let c = tint.unwrap_or(V3::ONE);
                let v = Volume {
                    inv: Xf::ID,
                    bounds,
                    density,
                    scatter: c * k * (1.0 - num("dark")),
                    absorb: V3::splat(k * num("dark")),
                    g: num("phase"),
                    emit: white(num("kelvin")) * num("nits"),
                };
                Ok(Group { volumes: vec![v], ..Group::default() })
            }
        }
    }

    /// A light together with the body the camera sees.
    fn emitter(
        &mut self,
        key: u64,
        mesh: impl FnOnce() -> std::result::Result<Mesh, String>,
        light: Light,
        hidden: bool,
        at: Span,
    ) -> Result<Group> {
        let mat = self.surface(None, &MatRef::default(), at)?;
        let mats = [mat];
        let shape = self.shape(hash::combine64(key, 0x6c616d70), &mats, mesh).unwrap_or_else(|_| unreachable!());
        let mut g = self.piece(shape, mats.into());
        g.pieces[0].light = Some(0);
        g.pieces[0].no_shadow = true;
        g.pieces[0].off_camera = hidden;
        g.lights.push(light);
        Ok(g)
    }

    /// Pour a liquid into whatever `vessel` is, up to `level` of its depth.
    /// The liquid's outline is found by probing the inner wall, so any open
    /// container works.
    pub(crate) fn fill(&mut self, vessel: &mut Group, mat: &MatRef, level: f32, at: Span) -> Result<()> {
        let mat = self.material(mat, at)?;
        let solid = Solid::new(vessel.clone());
        let Some(mesh) = liquid(&solid, level) else {
            return err(at, "nothing here can hold a liquid");
        };
        let shape = Arc::new(em_geo::Shape::new(mesh));
        let mut g = self.piece(shape, [mat].into());
        g.pieces[0].id = hash::combine64(g.pieces[0].id, 0x6c6971);
        vessel.append(&g, 1);
        Ok(())
    }
}

/// Body of liquid inside a vessel standing at the origin.
fn liquid(vessel: &Solid, level: f32) -> Option<Mesh> {
    const SIDES: usize = 128;
    const ROWS: usize = 28;
    let floor = vessel.top_at(0.0, 0.0)?;
    let wall = |y: f32, a: f32| vessel.cast(v3(0.0, y, 0.0), v3(a.cos(), 0.0, a.sin()));
    let closed = |y: f32| (0..24).all(|i| wall(y, TAU * i as f32 / 24.0).is_some());
    // The rim is the highest level still walled in all around.
    let (mut lo, mut hi) = (floor + 1e-3 * (vessel.bounds.hi.y - floor), vessel.bounds.hi.y);
    if !closed(lo) {
        return None;
    }
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if closed(mid) {
            lo = mid
        } else {
            hi = mid
        }
    }
    let top = floor + (lo - floor) * level.clamp(0.02, 0.99);
    // Reach slightly into the wall: overlapping bodies are resolved by rank,
    // a gap would show as a silvery film.
    let bite = 0.03;
    let mut m = Mesh::default();
    let mut rows: Vec<Vec<V3>> = vec![];
    for k in 0..=ROWS {
        // Rows crowd towards the floor, where the wall curves most.
        let f = (k as f32 / ROWS as f32).powi(2);
        let y = floor + (top - floor) * f.max(2e-4);
        let row = (0..SIDES).map(|i| {
            let a = TAU * i as f32 / SIDES as f32;
            let r = wall(y, a).unwrap_or(0.0) + bite;
            v3(r * a.cos(), if k == 0 { floor - bite * 0.5 } else { y }, r * a.sin())
        });
        rows.push(row.collect());
    }
    // Surface with a meniscus climbing the wall.
    let climb = 0.11;
    for inset in [0.0, 0.03, 0.07, 0.12, 0.2, 0.32, 0.5, 0.9] {
        let edge = &rows[ROWS];
        let row = edge.iter().map(|p| {
            let r = p.x.hypot(p.z);
            let k = ((r - bite - inset) / r).max(0.02);
            v3(p.x * k, top + climb * (-inset / 0.16f32).exp(), p.z * k)
        });
        let row = row.collect();
        rows.push(row);
    }
    let mut centre = |y: f32| m.push(v3(0.0, y, 0.0), V3::Y, [0.0, 0.0]);
    let (below, above) = (centre(floor - bite * 0.5), centre(top));
    for r in &rows {
        for p in r {
            m.push(*p, V3::Y, [p.x, p.z]);
        }
    }
    let at = |k: usize, i: usize| 2 + (k * SIDES + i % SIDES) as u32;
    for i in 0..SIDES {
        m.tri.push([below, at(0, i), at(0, i + 1)]);
        for k in 0..rows.len() - 1 {
            m.quad(at(k, i), at(k + 1, i), at(k + 1, i + 1), at(k, i + 1));
        }
        m.tri.push([above, at(rows.len() - 1, i + 1), at(rows.len() - 1, i)]);
    }
    m.smooth(1.0);
    Some(m)
}
