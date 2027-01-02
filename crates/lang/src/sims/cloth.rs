//! `drape linen on table`: cloth that has come to rest on something.

use super::asked::Uses;
use super::keyed;
use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece, Solid};
use crate::limits;
use crate::material::Mat;
use crate::skin::PLAIN;
use crate::sizes::{told, Measure};
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{shapes, Mesh, Shape};
use em_sim::breeze::Breeze;
use em_sim::cloth::Cloth;
use em_sim::sdf::distance;
use em_sim::sheet::{Fabric, Sheet};
use em_sim::weave::{cloth, Make};
use em_sim::{Grid, Process};
use std::rc::Rc;
use std::sync::Arc;

/// Points in the net of a cloth.
const POINTS: f32 = 24e3;
/// Seconds after which a cloth lies still at the latest.
const RESTS: f32 = 4.0;
/// The same for one with a net of its own, and how long a hand holds it before
/// it lets go.
const SOON: f32 = 1.1;
const HELD: f32 = 0.5;
/// How finely the folds of such a one are drawn, in cm.
const DRAWN: f32 = 0.35;

/// The fabric a material stands for: weight per area and stiffness as textile
/// labs give them, in g/m^2 and gf cm^2/cm. Thickness follows from the weight.
pub(super) fn fabric(m: &Mat) -> (Fabric, f32) {
    let [weight, stiff] = m.fabric;
    let fabric = Fabric { weight: weight * 1e-4, stiff: stiff * 981.0 };
    let thick = if m.mat.thin { 0.0 } else { (fabric.weight / m.stock.density).clamp(0.02, 0.4) };
    (fabric, thick)
}

impl Builder<'_> {
    /// The size of a cloth as it was asked for, of which there is no more
    /// than so many cm² at `most`.
    pub(super) fn cut(&self, size: [f32; 2], most: f32, at: Span) -> Result<[f32; 2]> {
        let [w, h] = size;
        if self.is_authors() && (w.max(h) > limits::WIDE || w * h > most) {
            let most = told(most * 1e-4);
            return err(at, format!("a cloth of {} x {} cm is too large: {most} m² and {} cm to a side at most", told(w), told(h), limits::WIDE));
        }
        Ok(size.map(|s| s.clamp(2.0, limits::WIDE)))
    }

    /// How rumpled a cloth is, as it was asked for.
    pub(super) fn rumpled(&self, much: f32, at: Span) -> Result<f32> {
        let most = limits::RUMPLED;
        if self.is_authors() && !(0.0..=most).contains(&much) {
            return err(at, format!("rumpled {}: it goes from 0, ironed, to {most}, half as wide for all its folds", told(much)));
        }
        Ok(much.clamp(0.0, most))
    }

    /// `drape linen 120,90 on table turn 45 rumpled .8`: a cloth let down on
    /// something, over whatever stands there. Later things stand on it. `net .8`
    /// ties its points so many cm apart, `gathered 30` lays it down in folds, so
    /// wide all in all, `held 20,45,-30` holds it by a point at a height, and
    /// `dropped` lets go of that.
    pub(super) fn draped(&mut self, c: &Cmd, at: Span, support: Option<&Rc<Solid>>, names: &Names) -> Result<Group> {
        let mut asked = self.asked(&c.head, &Uses { settings: &["cut", "rumpled", "net", "gathered", "held", "dropped"], posture: &["turn"], beside: false, high: false }, &c.args, at, support, names)?;
        // It falls over all that stands there, and hides both that and what
        // carries it.
        let mut hidden: Vec<Rc<Solid>> = support.cloned().into_iter().collect();
        if let Some((_, Some(t))) = &asked.got.place.relation {
            asked.base = Some(names[t].whole.top());
            hidden = vec![names[t].solid.clone(), names[t].whole.clone()];
            hidden.dedup_by(|a, b| Rc::ptr_eq(a, b));
        }
        // Within a thing it is made of what that is made of.
        if asked.got.mat.is_none() && self.skin.main().name == PLAIN {
            return err(at, "drape takes a fabric, as in: drape linen on table");
        }
        let mat = self.surface(asked.got.mat.clone(), &asked.got.edits, at)?;
        if self.is_authors() {
            asked.got.check("cut", Measure::Length, None)?;
        }
        let b = asked.bounds();
        // Off a table it hangs down a hand or two, off a plate it lies.
        let over = (0.4 * b.hi.y).clamp(4.0, 28.0);
        let size = match asked.got.vals.get("cut").map(|v| v.nums()) {
            None if asked.base.is_none() => [120.0; 2],
            None => [b.size().x + 2.0 * over, b.size().z + 2.0 * over],
            Some(Some(v)) if v.len() == 1 => [v[0]; 2],
            Some(Some(v)) if v.len() == 2 => [v[0], v[1]],
            _ => return err(at, "a cloth is cut to a width, or to width,depth"),
        };
        let rumpled = self.rumpled(asked.num("rumpled")?.unwrap_or(0.4), at)?;
        let (fabric, thick) = fabric(&mat);
        let size = self.cut(size, limits::DRAPED, at)?;
        let net = asked.num("net")?;
        let points = net.map_or(POINTS, |net| (size[0] * size[1] / (net * net).max(0.01)).min(POINTS));
        let mut sheet = Sheet::cut(fabric, size, points);
        sheet.crease(rumpled, self.env.draw() * 100.0);
        // Nobody lays a cloth down quite square or quite smooth.
        let turn = asked.got.place.turn.unwrap_or(0.0) + 2.0 * (self.env.draw() - 0.5);
        match asked.num("gathered")? {
            Some(width) => sheet.pleat(width.max(1.0), || self.env.draw()),
            None => sheet.wave(0.4 + 0.3 * rumpled, || self.env.draw()),
        }
        let held = match asked.got.vals.get("held").map(|v| v.nums()) {
            None => false,
            Some(Some(v)) if v.len() == 3 => {
                sheet.hold(v3(v[0], v[1], v[2]));
                true
            }
            _ => return err(at, "held takes x,y,z: which point of the cloth, x,z from its middle, and how high"),
        };
        let dropped = asked.got.vals.contains_key("dropped");
        let solid = asked.base.as_deref();
        let middle = solid.map_or(V3::ZERO, |s| s.middle()) + asked.shift;
        let to = Xf::rotate(V3::Y, -turn.to_radians());
        sheet.start.iter_mut().for_each(|p| *p = to.vector(*p) + v3(middle.x, 0.0, middle.z));
        let (low, reach) = sheet.start.iter().fold((f32::INFINITY, Aabb::EMPTY), |(low, mut b), p| {
            b.grow(*p);
            (low.min(p.y), b)
        });
        let up = if held { b.hi.y } else { b.hi.y - low + 0.5 };
        sheet.start.iter_mut().for_each(|p| p.y += up);

        let parts: Vec<(Arc<Shape>, Xf)> = solid.map_or(vec![], |s| s.group.solids().map(|(p, x)| (p.shape.clone(), x)).collect());
        let numbers = sheet.numbers().chain([thick, dropped as u8 as f32, net.is_some() as u8 as f32]);
        let key = numbers.fold(17, |k, v| hash::combine64(k, v.to_bits() as u64));
        let key = parts.iter().fold(key, |k, (s, x)| keyed(hash::combine64(k, s.key()), x));
        self.busy = self.busy.and(0, !self.cache.shapes.has(self.shape_key(key)) as usize).fitting(at)?;
        let foreseen = self.busy.foreseen || self.cache.proof;
        let lay = || {
            if foreseen {
                // Something as large, for what stands on it.
                let mut flat = shapes::plane(size[0], size[1]);
                flat.transform(&(Xf::translate(v3(middle.x, b.hi.y, middle.z)) * to));
                return Ok((flat, false));
            }
            // One that is let go spreads out from where it hung.
            let aside = if dropped { 0.6 * size[0].max(size[1]) } else { 3.0 };
            let margin = v3(aside, 0.0, aside);
            let region = Aabb::new(v3(reach.lo.x, -1.0, reach.lo.z) - margin, v3(reach.hi.x, b.hi.y + 2.0, reach.hi.z) + margin);
            Ok((rested(sheet, thick, &parts, region, net.is_some(), dropped), false))
        };
        let shape = self.shape(key, &[], lay).or_else(|e| err(at, e))?;
        let id = self.env.seed;
        let piece = Piece { shape, xf: Xf::ID, mats: [mat].into(), id, light: None, no_shadow: false, off_camera: false, slight: false };
        hidden.iter().for_each(|s| s.cover_with(&piece));
        Ok(Group { pieces: vec![piece], ..Group::default() })
    }
}

/// How far it is to the nearest of `parts` or the floor at y = 0, as finely
/// as a net of cloth with threads `h` apart needs to know.
pub(super) fn ground(parts: &[(Arc<Shape>, Xf)], region: Aabb, h: f32) -> Arc<Grid> {
    let floor = shapes::plane(1e4, 1e4);
    let all: Vec<(&Mesh, Xf)> = parts.iter().map(|(s, x)| (&s.mesh, *x)).chain([(&floor, Xf::ID)]).collect();
    Arc::new(distance(&all, region, (0.6 * h).max(0.2), 2.5 * h))
}

/// What becomes of a sheet that is let go over `parts`: soon, or well watched,
/// and `dropped` by a hand that held it first.
fn rested(sheet: Sheet, thick: f32, parts: &[(Arc<Shape>, Xf)], region: Aabb, soon: bool, dropped: bool) -> Mesh {
    let (ground, mut make) = (ground(parts, region, sheet.h), Make::of(&sheet, thick));
    let mut c = Cloth::new(sheet, Some(ground.clone()), Breeze::still());
    if soon {
        make.fine = make.fine.min(DRAWN);
        c.hasten();
    }
    if dropped {
        c.settle(HELD);
        c.let_go();
    }
    c.settle(if soon { SOON } else { RESTS });
    let p = if soon { c.stilled() } else { c.state() };
    cloth(&c.sheet, &p, &p, &make, Some(&ground))
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::Aabb;
    use std::sync::Arc;

    fn bounds(source: &str) -> Vec<(String, Aabb)> {
        let film = Film::compile(source).unwrap();
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        scene.items.iter().map(|i| (i.materials[0].name.clone(), i.shape.bounds().transformed(&i.xf[0]))).collect()
    }

    #[test]
    fn a_cloth_hangs_from_the_point_it_is_held_by_until_that_lets_go() {
        let of = |how: &str| bounds(&format!("def it\n  drape linen 20,30 net 1 held 9,34,-14 {how}\nit\nvoid"))[0].1;
        let (held, dropped) = (of(""), of("dropped"));
        assert!(held.hi.y > 33.0 && held.lo.y < 4.0 && held.size().x < 20.0, "{held:?}");
        assert!(dropped.hi.y < 9.0 && dropped.lo.y > 0.0, "{dropped:?}");
    }

    #[test]
    fn a_cloth_hangs_over_the_edge_and_a_cup_stands_on_it() {
        let all = bounds("table steel 40 30\n  drape linen\n  ball 2 gold\n");
        let of = |name: &str| all.iter().find(|a| a.0 == name).unwrap().1;
        let (top, cloth, ball) = (of("steel").hi.y, of("linen"), of("gold"));
        assert!(cloth.lo.y < top - 10.0 && cloth.hi.y > top && cloth.hi.y < top + 2.5, "{cloth:?} {top}");
        assert!(ball.lo.y > top + 0.03 && ball.lo.y < cloth.hi.y + 0.1, "{ball:?} on {top}");
    }

    #[test]
    fn a_cloth_that_lies_in_two_shots_is_laid_once() {
        let film = Film::compile("void\ndrape linen 5,5\nshot 1s\nshot 1s low").unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let cloth = stage.scene(0).unwrap().items[0].shape.clone();
        let mut next = film.stage(1, stage.cache).unwrap();
        assert!(Arc::ptr_eq(&cloth, &next.scene(0).unwrap().items[0].shape));
    }
}
