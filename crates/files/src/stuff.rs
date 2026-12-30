//! What things are made of, as other programs know it: a few numbers where a
//! film has a pattern.

use em_base::{hash, V3};
use em_body::wide::{wide, W3};
use em_field::Input;
use em_scene::{Item, Material, Slot};
use std::sync::Arc;

/// Places of a surface that are looked at to tell what it is like on the whole.
const PLACES: usize = 64;
/// How much of what lies behind clear stuff shows through it in programs that
/// know no glass. All of it would leave nothing to be seen.
const SHOWN: f32 = 0.8;

#[derive(Clone, Debug, PartialEq)]
pub struct Stuff {
    pub name: String,
    /// Linear, of the light that it sends back, or lets through where it is clear.
    pub color: V3,
    pub rough: f32,
    pub metal: f32,
    /// Light of its own, cd/m^2.
    pub glow: V3,
    /// Share of the light that goes through it as through glass.
    pub clear: f32,
    /// How much of its surface there is: a lace has holes.
    pub cover: f32,
    /// Index of refraction.
    pub ior: f32,
    /// What it takes of the light on every centimetre of its way, as an exponent.
    pub absorb: V3,
    /// Varnish: how much of it, and how rough.
    pub coat: [f32; 2],
    /// A sheet without thickness.
    pub thin: bool,
}

impl Stuff {
    /// The material that slot `slot` of an item has, as it is all over that slot
    /// `time` seconds into the shot.
    pub fn of(item: &Item, slot: usize, time: f32) -> Stuff {
        let m = material(item, slot);
        let sites = sites(item, slot);
        let out = m.program.eval(sites.len(), |i, k| sites[k].input(i, item, time));
        let mean = |s: Slot| {
            let (least, most) = s.range();
            let all = m.slots.iter().position(|x| *x == s).map(|k| &out[k]);
            all.map_or(Slot::DEFAULTS[s as usize], |v| v.iter().map(|x| x.clamp(least, most)).sum::<f32>() / v.len() as f32)
        };
        let rgb = |s: [Slot; 3]| V3::new(mean(s[0]), mean(s[1]), mean(s[2]));
        let clear = mean(Slot::Clear);
        Stuff {
            name: plain(m).into(),
            // Clear stuff has its colour within.
            color: rgb([Slot::ColorR, Slot::ColorG, Slot::ColorB]).mix(V3::ONE, clear),
            rough: mean(Slot::Rough),
            metal: mean(Slot::Metal),
            glow: rgb([Slot::EmitR, Slot::EmitG, Slot::EmitB]),
            clear,
            cover: mean(Slot::Opacity),
            ior: m.ior,
            absorb: m.interior.map_or(V3::ZERO, |i| i.absorb),
            coat: [mean(Slot::Coat), mean(Slot::CoatRough)],
            thin: m.thin,
        }
    }

    /// Its colour for programs that know no glass: that of a centimetre of it.
    pub fn plain(&self) -> V3 {
        self.color * (self.absorb * -self.clear).map(f32::exp)
    }

    /// How much of it such a program should let one see, 0 to 1.
    pub fn alpha(&self) -> f32 {
        self.cover * (1.0 - SHOWN * self.clear)
    }

    /// Its colour as a screen takes it, eight bits each.
    pub fn bytes(&self) -> [u8; 3] {
        shown(self.plain()).map(|c| (c * 255.0).round() as u8)
    }

    /// The light of its own, as far as programs go that know no brighter light
    /// than white.
    pub fn glowing(&self) -> V3 {
        self.glow / self.glow.max_comp().max(1.0)
    }

    /// What a smooth surface of it sends back like a mirror.
    pub fn mirrored(&self) -> V3 {
        V3::splat(((self.ior - 1.0) / (self.ior + 1.0)).powi(2)).mix(self.plain(), self.metal)
    }

    /// The exponent of a highlight [Phong 1975] as wide as one of its roughness.
    pub fn shine(&self) -> f32 {
        2.0 / self.rough.max(0.02).powi(4) - 2.0
    }
}

/// Light as a screen takes it, 0 to 1. Formats that are older than light in
/// numbers have their colours so.
pub fn shown(light: V3) -> W3 {
    wide(light.map(|c| em_base::color::linear_to_srgb(c.clamp(0.0, 1.0))))
}

/// The last material goes for all slots after it.
pub fn material(item: &Item, slot: usize) -> &Arc<Material> {
    &item.materials[slot.min(item.materials.len() - 1)]
}

/// Its name as an author would write it.
pub fn plain(m: &Material) -> &str {
    m.name.trim_start_matches('_')
}

/// A place on the surface of an item, in its own space.
struct Site {
    p: V3,
    n: V3,
    uv: [f32; 2],
}

impl Site {
    fn input(&self, i: Input, item: &Item, time: f32) -> f32 {
        let xf = &item.xf[0];
        match i {
            Input::X => self.p.x,
            Input::Y => self.p.y,
            Input::Z => self.p.z,
            Input::Nx => self.n.x,
            Input::Ny => self.n.y,
            Input::Nz => self.n.z,
            Input::U => self.uv[0],
            Input::V => self.uv[1],
            Input::Wx => xf.point(self.p).x,
            Input::Wy => xf.point(self.p).y,
            Input::Wz => xf.point(self.p).z,
            Input::Up => xf.inverse().normal_by_inverse(self.n).norm().y,
            Input::Facing => 1.0,
            Input::Id => hash::unit(hash::mix32(item.id as u32)),
            Input::Time => time,
            // How it bends and how far away one stands makes no difference on
            // the whole.
            _ => 0.0,
        }
    }
}

/// Places all over a slot of an item: as many on a square centimetre here as
/// there.
fn sites(item: &Item, slot: usize) -> Vec<Site> {
    let mesh = &item.shape.mesh;
    let last = item.materials.len() - 1;
    let own = |t: &usize| (mesh.slot_of(*t) as usize).min(last) == slot.min(last);
    let area = |t: usize| mesh.face_normal(t, 0.0).len() as f64;
    let all: f64 = (0..mesh.tri.len()).filter(own).map(area).sum();
    let mut sites = Vec::with_capacity(PLACES);
    let mut passed = 0.0;
    for t in (0..mesh.tri.len()).filter(own) {
        passed += area(t);
        while sites.len() < PLACES && passed >= (sites.len() as f64 + 0.5) / PLACES as f64 * all {
            let lot = hash::mix32(sites.len() as u32);
            let (a, b) = (hash::unit(lot).sqrt(), hash::unit(hash::mix32(lot)));
            let w = [1.0 - a, a * (1.0 - b), a * b];
            let k = mesh.tri[t].map(|i| i as usize);
            let mix = |f: &dyn Fn(usize) -> V3| f(k[0]) * w[0] + f(k[1]) * w[1] + f(k[2]) * w[2];
            let uv = |i: usize| mesh.uv.get(i).map_or(V3::ZERO, |uv| V3::new(uv[0], uv[1], 0.0));
            sites.push(Site { p: mix(&|i| mesh.p[i]), n: mix(&|i| mesh.n[i]).norm(), uv: [mix(&uv).x, mix(&uv).y] });
        }
    }
    sites
}
