//! What a thing is made of, in two words: the colour the camera sees of it,
//! and the material that shows most.

use crate::cover::surface_at;
use crate::eval::COLORS;
use em_base::{color, hash, v3, V3};
use em_field::Input;
use em_geo::Hit;
use em_scene::{Material, Scene, Slot};

/// Points of a thing that are asked for their colour.
const POINTS: usize = 64;
/// What is clear is judged as if one looked through so much of it, cm.
const THICK: f32 = 1.0;
/// A clear thing takes on a colour if it lets through less than this.
const PALE: f32 = 0.75;

/// How much a step in lightness counts against one in hue: brown stays brown
/// where the sun falls on it.
const LIGHTNESS: f32 = 0.35;

/// One point of a thing.
struct Touch<'a> {
    of: &'a Material,
    /// By daylight, or as it colours what lies behind it.
    color: V3,
    clear: bool,
}

/// `brown walnut`, `clear glass`. `hits` are the places where rays from the
/// camera meet the thing, each with the way it came.
pub(super) fn stuff(scene: &Scene, hits: &[(&Hit, V3)]) -> String {
    let step = hits.len().div_ceil(POINTS).max(1);
    let all: Vec<Touch> = hits.iter().step_by(step).filter_map(|(h, d)| touch(scene, h, *d)).collect();
    let count = |name: &str| all.iter().filter(|t| t.of.name == name).count();
    // The first of those that show equally much.
    let Some(most) = all.iter().rev().max_by_key(|t| count(&t.of.name)) else { return String::new() };
    let own: Vec<&Touch> = all.iter().filter(|t| t.of.name == most.of.name).collect();
    let mean = own.iter().fold(V3::ZERO, |s, t| s + t.color) / own.len() as f32;
    let clear = own.iter().filter(|t| t.clear).count() * 2 > own.len();
    let name = named(most.of);
    match if clear && mean.x.min(mean.y).min(mean.z) > PALE { "clear" } else { hue(mean) } {
        // `gold`, not `gold_yellow gold`.
        hue if hue.contains(name) || name.contains(hue) => name.into(),
        hue => format!("{hue} {name}"),
    }
}

/// The materials in a scene, those with the largest surface first.
pub(crate) fn matters(scene: &Scene) -> Vec<String> {
    let mut all: Vec<(&str, f32)> = vec![];
    for item in &scene.items {
        let mesh = &item.shape.mesh;
        let size = item.xf[0].mean_scale().powi(2);
        for t in 0..mesh.tri.len() {
            let name = named(&item.materials[(mesh.slot_of(t) as usize).min(item.materials.len() - 1)]);
            let area = mesh.face_normal(t, 0.0).len() * size;
            match all.iter_mut().find(|m| m.0 == name) {
                Some(m) => m.1 += area,
                None => all.push((name, area)),
            }
        }
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.into_iter().map(|m| m.0.to_string()).collect()
}

/// Some materials are of use only within the library, and say so.
fn named(m: &Material) -> &str {
    m.name.trim_start_matches('_')
}

/// The word of the language for a colour.
pub(crate) fn hue(c: V3) -> &'static str {
    let lab = |c: V3| color::lab(c) * v3(LIGHTNESS, 1.0, 1.0);
    let far = |hex: u32| (lab(color::hex(hex)) - lab(c)).len2();
    COLORS.iter().min_by(|a, b| far(a.1).total_cmp(&far(b.1))).expect("there are colours").0
}

fn touch<'a>(scene: &'a Scene, h: &Hit, d: V3) -> Option<Touch<'a>> {
    let item = scene.items.get(h.item as usize)?;
    let (mesh, xf, t) = (&item.shape.mesh, &item.xf[0], h.tri as usize);
    let of = super::material(item, h);
    let (p, n) = surface_at(mesh, xf, t, h.u, h.v);
    let inv = xf.inverse();
    let (po, no) = (inv.point(p), inv.vector(n).norm());
    let uv = |k: usize| {
        let [a, b, c] = mesh.tri[t].map(|i| mesh.uv[i as usize][k]);
        a * (1.0 - h.u - h.v) + b * h.u + c * h.v
    };
    let out = of.program.eval(1, |i, _| match i {
        Input::X => po.x,
        Input::Y => po.y,
        Input::Z => po.z,
        Input::Nx => no.x,
        Input::Ny => no.y,
        Input::Nz => no.z,
        Input::Wx => p.x,
        Input::Wy => p.y,
        Input::Wz => p.z,
        Input::U => uv(0),
        Input::V => uv(1),
        Input::Up => n.y,
        Input::Facing => n.dot(d).abs(),
        Input::Id => hash::unit(hash::mix32(item.id as u32)),
        Input::Time => scene.time,
        // Relief and wear make no difference from afar.
        _ => 0.0,
    });
    let slot = |s: Slot| {
        let (least, most) = s.range();
        of.slots.iter().position(|x| *x == s).map_or(Slot::DEFAULTS[s as usize], |k| out[k][0]).clamp(least, most)
    };
    let through = of.interior.map(|m| (m.absorb * -THICK).map(f32::exp));
    Some(match through.filter(|_| slot(Slot::Clear) > 0.5) {
        Some(color) => Touch { of, color, clear: true },
        None => {
            let color = v3(slot(Slot::ColorR), slot(Slot::ColorG), slot(Slot::ColorB));
            // Metal mostly mirrors things that it lights itself, and so looks
            // deeper than it is: gold yellow, copper orange.
            Touch { of, color: if slot(Slot::Metal) > 0.5 { color * color } else { color }, clear: false }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cache, Film};

    #[test]
    fn colours_are_told_in_the_words_of_the_language() {
        for (name, hex) in COLORS.iter().filter(|c| c.0 != "grey") {
            assert_eq!(hue(color::hex(*hex)), *name);
        }
        assert_eq!((hue(V3::ZERO), hue(V3::ONE)), ("black", "white"));
        // Walnut, teak and the red of a signal, none of which has a word of
        // its own that is as light.
        assert_eq!([v3(0.225, 0.108, 0.05), v3(0.25, 0.135, 0.062), v3(1.0, 0.0, 0.0)].map(hue), ["brown", "brown", "red"]);
    }

    #[test]
    fn things_are_told_by_what_shows_most() {
        let of = |thing: &str| {
            let film = Film::compile(&format!("{thing}\nvoid\ncamera front level on {}", thing.split(' ').next().unwrap())).unwrap();
            let shot = film.stage(0, Cache::default()).unwrap().survey().unwrap();
            shot.sights[0].stuff.clone()
        };
        assert_eq!(of("box 10 color #a8201a"), "red matte");
        assert_eq!(of("box 10 gold"), "yellow gold");
        assert_eq!(of("ball 5 glass"), "clear glass");
        assert_eq!(of("box 10 leather blue"), "blue leather");
    }
}
