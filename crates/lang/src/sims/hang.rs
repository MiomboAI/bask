//! `hang linen 120,220`: cloth that is held along one edge and moves with the
//! air for as long as the film shows it.

use super::cloth::{fabric, ground};
use super::{keyed, Order, Task};
use crate::args::Want;
use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece};
use crate::limits;
use crate::material::MatRef;
use crate::place::Place;
use crate::sizes::Measure;
use crate::value::Val;
use crate::vista::Wind;
use em_base::{hash, Aabb, Xf, V3};
use em_geo::Shape;
use em_scene::Slot;
use em_sim::breeze::Breeze;
use em_sim::cloth::Cloth;
use em_sim::sheet::Sheet;
use em_sim::weave::{cloth, Make};
use em_sim::Bake;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Moving cloths by what went into them, each worked out when looked at.
pub type Hangings = HashMap<u64, Rc<OnceCell<RefCell<Bake<Cloth>>>>>;

/// Points in the net of a cloth: it is worked out for as long as it is seen.
const POINTS: f32 = 9e3;
/// States kept in memory.
const KEPT: usize = 8;
/// How long it has been hanging when the scene begins.
const UNDER_WAY: f32 = 4.0;
/// Air that moves through a room by itself, m/s.
const DRAUGHT: f32 = 0.5;
/// How uneven the air moves in a room and in the open.
const UNREST: [f32; 2] = [0.5, 0.3];
/// Longest waves in cm that run through a cloth, however large it is.
const LONGEST: f32 = 80.0;

/// A cloth to be hung, its lower edge at y = 0, and as it looks before.
pub struct Hung {
    sheet: Sheet,
    pub body: [Piece; 1],
}

/// Light passes through what hangs, so it is a single surface.
fn make(sheet: &Sheet) -> Make {
    Make::of(sheet, 0.0)
}

/// The air a film takes place in.
#[derive(Copy, Clone)]
pub struct Air {
    pub wind: Wind,
    pub indoors: bool,
}

impl Air {
    /// What blows on `sheet` at `p`. In a room where nobody spoke of wind there
    /// is a draught from behind whatever hangs there, which faces `front`.
    fn around(&self, sheet: &Sheet, p: V3, front: V3, begin: f32) -> Breeze {
        let draught = self.indoors && self.wind.speed.is_none();
        let wind = if draught { Wind { dir: front, speed: Some(DRAUGHT) } } else { self.wind };
        let unrest = UNREST[!self.indoors as usize];
        let [across, down] = sheet.size();
        let waves = across.min(down).min(LONGEST);
        Breeze::new(Arc::new(move |t| wind.dir * (wind.gust(p, begin + t) * 100.0)), unrest, waves)
    }
}

/// A moving cloth of the shot at hand.
pub(super) struct Hanging {
    pub tag: u64,
    id: u64,
    /// Where the object is that it stands for.
    xf: Xf,
    sheet: Sheet,
    piece: Piece,
    near: Vec<(Arc<Shape>, Xf)>,
    air: Air,
    front: V3,
    room: Aabb,
    baked: Rc<OnceCell<RefCell<Bake<Cloth>>>>,
}

impl Hanging {
    pub fn new(o: &Order, hung: &Hung, solids: &[(Arc<Shape>, Xf)], air: Air, done: &mut Hangings) -> Hanging {
        let k = o.xf.mean_scale();
        let mut sheet = hung.sheet.clone();
        sheet.start.iter_mut().for_each(|p| *p = o.xf.point(*p));
        sheet.h *= k;
        let mut room = Aabb::EMPTY;
        sheet.start.iter().for_each(|p| room.grow(*p));
        // It may swing out by half its size.
        let swing = V3::splat(0.5 * room.size().x.max(room.size().z).min(120.0));
        let room = Aabb::new(room.lo - swing, room.hi + swing);
        let own = &hung.body[0].shape;
        let near = solids.iter().filter(|(s, x)| !Arc::ptr_eq(s, own) && s.bounds().transformed(x).meets(&room));
        let near: Vec<(Arc<Shape>, Xf)> = near.cloned().collect();
        let front = o.xf.vector(V3::Z).norm();
        let numbers = sheet.numbers().chain([front.x, front.z, air.indoors as u8 as f32]);
        let numbers = numbers.chain([air.wind.speed.unwrap_or(-1.0), air.wind.dir.x, air.wind.dir.z]);
        let key = numbers.fold(19, |k, v| hash::combine64(k, v.to_bits() as u64));
        let key = near.iter().fold(key, |k, (s, x)| keyed(hash::combine64(k, Arc::as_ptr(s) as u64), x));
        let baked = done.entry(key).or_default().clone();
        Hanging { tag: o.tag, id: o.id, xf: o.xf, sheet, piece: hung.body[0].clone(), near, air, front, room, baked }
    }

    /// The cloth from scene time `t` on, while the shutter is open.
    pub fn at(&self, t: f32, open: f32) -> Piece {
        let bake = self.baked.get_or_init(|| {
            let ground = (!self.near.is_empty()).then(|| ground(&self.near, self.room, self.sheet.h));
            let air = self.air.around(&self.sheet, self.room.center(), self.front, -UNDER_WAY);
            RefCell::new(Bake::brief(KEPT, Cloth::new(self.sheet.clone(), ground, air)))
        });
        let mut bake = bake.borrow_mut();
        let mut pose = |t: f32| {
            let (a, b, f) = bake.at(t + UNDER_WAY);
            a.iter().zip(b).map(|(a, b)| *a + (*b - *a) * f).collect::<Vec<V3>>()
        };
        let (from, to) = (pose(t), pose(t + open));
        let mut mesh = cloth(&self.sheet, &from, &to, &make(&self.sheet), bake.process().ground());
        mesh.transform(&self.xf.inverse());
        Piece { shape: Arc::new(self.piece.shape.moved(mesh)), xf: self.xf, id: self.id, ..self.piece.clone() }
    }
}

impl Builder<'_> {
    /// `hang linen 120,220 full 1.8`, `hang silk 90,60 side`.
    pub(crate) fn hung(&mut self, c: &Cmd, at: Span, names: &Names) -> Result<(Group, Place)> {
        let want = [("size", Want::Value), ("full", Want::Named), ("side", Want::Switch), ("rumpled", Want::Named)];
        let want: Vec<_> = want.map(|(n, w)| (n.to_string(), w)).into();
        let got = self.arguments(&c.head, &want, false, &c.args, names)?;
        if self.is_authors() {
            got.check("size", Measure::Length, None)?;
        }
        let Some([w, h]) = got.vals.get("size").and_then(|v| v.nums()).and_then(|v| <[f32; 2]>::try_from(v).ok()) else {
            return err(at, "hang takes a fabric and its width,height, as in: hang linen 120,220");
        };
        let num = |n: &str, usual: f32| match got.vals.get(n).map(|v| v.num()) {
            None => Ok(usual),
            Some(Some(v)) => Ok(v),
            Some(None) => err(at, format!("{n} takes a number")),
        };
        let (full, rumpled) = (num("full", 1.8)?.clamp(1.0, 4.0), self.rumpled(num("rumpled", 0.12)?, at)?);
        let side = got.vals.contains_key("side");
        let mut mat = self.surface(got.mat.clone(), &got.edits, at)?;
        if !mat.mat.drives(Slot::Through) {
            // Against the light a cloth glows, the more the less it weighs.
            let glow = 0.8 * (-mat.fabric[0] / 165.0).exp();
            let glow = MatRef { sets: vec![("through".into(), Val::k(glow))], ..MatRef::default() };
            mat = self.surface(got.mat.clone(), &glow.edited(&got.edits), at)?;
        }
        let (fabric, _) = fabric(&mat);
        let [w, h] = self.cut([w, h], limits::HUNG / if side { 1.0 } else { full }, at)?;
        let mut sheet = Sheet::cut(fabric, [if side { w } else { w * full }, h], POINTS);
        sheet.crease(rumpled, self.env.draw() * 100.0);
        if side { sheet.hoist() } else { sheet.gather(w, || self.env.draw()) }
        let still = cloth(&sheet, &sheet.start, &sheet.start, &make(&sheet), None);
        let id = self.env.seed;
        let shape = Arc::new(Shape::new(still));
        let body = [Piece { shape, xf: Xf::ID, mats: [mat].into(), id, light: None, no_shadow: false, off_camera: false, slight: false }];
        let order = Order { tag: id, id, xf: Xf::ID, task: Task::Hung(Rc::new(Hung { sheet, body })) };
        Ok((Group { sims: vec![order], ..Group::default() }, got.place))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::Aabb;

    /// Where the cloth is that shines in `linen`, in some frames.
    fn seen(source: &str, frames: &[usize]) -> Vec<(Aabb, Vec<em_base::V3>)> {
        let film = Film::compile(source).unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let mut at = |f: usize| {
            let scene = stage.scene(f).unwrap();
            let i = scene.items.iter().find(|i| i.materials[0].name == "linen").unwrap();
            let p: Vec<_> = i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p)).collect();
            assert_eq!(i.xf[0], i.xf[1], "only the cloth moves, not the thing");
            (i.shape.bounds().transformed(&i.xf[0]), p)
        };
        frames.iter().map(|&f| at(f)).collect()
    }

    #[test]
    fn a_curtain_hangs_from_its_rail_and_moves_with_the_draught() {
        let film = "void\ncurtain linen 60 90 at 10,0,-5\nshot 1s";
        let all = seen(film, &[12, 0, 12]);
        assert_eq!(all[0].1, all[2].1, "whichever frame is asked first");
        let b = all[0].0;
        assert!((b.hi.y - 90.0).abs() < 0.3 && b.lo.y > -2.0 && b.lo.y < 3.0, "{b:?}");
        assert!(b.lo.x > -30.0 && b.hi.x < 50.0 && b.size().z > 3.0, "{b:?}");
        let moved = all[0].1.iter().zip(&all[1].1).map(|(p, q)| (*p - *q).len());
        let most = moved.fold(0.0, f32::max);
        assert!(most > 0.05 && most < 20.0, "{most} cm in half a second");
    }

    #[test]
    fn a_flag_flies_with_the_wind() {
        let film = |side: &str| format!("sun 40\nwind 7 {side}\nflag linen 60 40 pole 150\nshot 1s");
        let (from_left, from_right) = (seen(&film("left"), &[6])[0].0, seen(&film("right"), &[6])[0].0);
        assert!(from_left.hi.x > 35.0 && from_left.lo.x > -10.0, "{from_left:?}");
        assert!(from_right.lo.x < -35.0 && from_right.hi.x < 12.0, "{from_right:?}");
    }
}
