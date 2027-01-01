//! Built-in things that are more than a surface: emitters and vapour.

use crate::args::Got;
use crate::ast::Span;
use crate::build::Builder;
use crate::error::{err, Result};
use crate::group::Group;
use crate::material::MatRef;
use crate::prims::D;
use crate::value::Val;
use em_base::{color, hash, v3, Aabb, Xf, V3};
use em_geo::{shapes, Mesh};
use em_scene::{Density, Light, LightShape, Volume};
use std::f32::consts::PI;
use std::sync::Arc;

pub struct Lamp {
    pub name: &'static str,
    pub params: &'static [(&'static str, D)],
}

pub const LAMPS: &[Lamp] = &[
    // A glowing ball: `bulb .6 lumens 400 kelvin 2400`. Of a `hidden` one the
    // camera sees only the light.
    Lamp {
        name: "bulb",
        params: &[("radius", D::Much(1.0)), ("lumens", D::Much(800.0)), ("kelvin", D::Num(2700.0)), ("hidden", D::Off)],
    },
    // A glowing rectangle, or a disc if `round`, standing in the xy plane and
    // facing +z. `fade` darkens its edge, `focus` narrows its beam.
    Lamp {
        name: "panel",
        params: &[("size", D::Size(2)), ("nits", D::Much(5000.0)), ("kelvin", D::Num(5600.0)), ("focus", D::Much(0.0)), ("fade", D::Much(0.0)), ("round", D::Off), ("hidden", D::Off)],
    },
    // A cloud: density is an expression over p and t. With `nits` it glows, and
    // sheds the light it shows.
    Lamp {
        name: "vapor",
        params: &[("size", D::Size(3)), ("density", D::Field), ("thick", D::Much(0.05)), ("dark", D::Much(0.0)), ("phase", D::Num(0.5)), ("nits", D::Much(0.0)), ("kelvin", D::Num(1900.0))],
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
        // What it is made of shows only while it is out. In all other films it is of what is
        // around it, which is one material less.
        let named = if self.flies { got.mat.clone().or_else(|| Some(MatRef::named("opal"))) } else { None };
        let body = named.unwrap_or_else(|| self.skin.main());
        let num = |n: &str| {
            let d = l.params.iter().find(|p| p.0 == n).map_or(0.0, |p| if let D::Num(d) | D::Much(d) = p.1 { d } else { 0.0 });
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
                    Ok((m, false))
                };
                self.emitter(&body, hash::combine64(1, r.to_bits() as u64), mesh, Light::new(shape, emit), num("hidden") > 0.0, at)
            }
            "panel" => {
                let s = size()?;
                let (w, h) = (s[0], s[1]);
                let c = v3(0.0, h * 0.5, 0.0);
                let (u, v) = (v3(w * 0.5, 0.0, 0.0), v3(0.0, h * 0.5, 0.0));
                let emit = light(num("kelvin")) * num("nits");
                let round = num("round") > 0.0;
                let r = w.min(h) * 0.5;
                let mesh = move || {
                    let mut m = if round { shapes::lathe(&[(r, 0.0), (0.0, 0.0)], 64) } else { shapes::plane(w, h) };
                    m.transform(&(Xf::translate(c) * Xf::rotate(V3::X, PI * 0.5)));
                    Ok((m, false))
                };
                let key = [w.to_bits(), h.to_bits(), round as u32].iter().fold(2, |k, b| hash::combine64(k, *b as u64));
                let shape = if round { LightShape::Disc { c, n: V3::Z, r } } else { LightShape::Rect { c, u, v } };
                let light = Light { focus: num("focus"), fade: num("fade"), ..Light::new(shape, emit) };
                self.emitter(&body, key, mesh, light, num("hidden") > 0.0, at)
            }
            _ => {
                let s = size()?;
                let g = |i: usize| s[i.min(s.len() - 1)];
                let half = v3(g(0) * 0.5, 0.0, g(2) * 0.5);
                let bounds = Aabb::new(-half, half + v3(0.0, g(1), 0.0));
                let Some((e, span)) = got.fields.get("density") else {
                    return err(at, "vapor needs a density over p, like fbm(p*.2-(0,t*6,0))");
                };
                let density = Density::Field(Arc::new(self.field(e, *span, 1..=1)?));
                let k = num("thick");
                let c = tint.unwrap_or(V3::ONE);
                let v = Volume {
                    inv: Xf::ID,
                    bounds,
                    density,
                    scatter: c * k * (1.0 - num("dark")),
                    absorb: V3::splat(k * num("dark")),
                    g: num("phase"),
                    // Where it is dense enough to hide what is behind, it
                    // looks that bright.
                    emit: light(num("kelvin")) * num("nits") * k,
                };
                Ok(Group { volumes: vec![v], ..Group::default() })
            }
        }
    }

    /// A light together with the `body` the camera sees.
    fn emitter(
        &mut self,
        body: &MatRef,
        key: u64,
        mesh: impl FnOnce() -> std::result::Result<(Mesh, bool), String>,
        light: Light,
        hidden: bool,
        at: Span,
    ) -> Result<Group> {
        let mat = self.material(body, at)?;
        let mats = [mat];
        let shape = self.shape(hash::combine64(key, 0x6c616d70), &mats, mesh).or_else(|e| err(at, e))?;
        let mut g = self.piece(shape, mats.into());
        g.pieces[0].light = Some(0);
        g.pieces[0].off_camera = hidden;
        g.lights.push(light);
        Ok(g)
    }
}
