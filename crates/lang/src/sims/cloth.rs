//! `drape linen on table`: cloth that has come to rest on something.

use super::asked::Uses;
use super::keyed;
use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece, Solid};
use crate::material::Mat;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{shapes, Mesh, Shape};
use em_sim::breeze::Breeze;
use em_sim::cloth::Cloth;
use em_sim::sdf::distance;
use em_sim::sheet::{Fabric, Sheet};
use em_sim::weave::{cloth, Make};
use em_sim::{Grid, Process};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Cloths at rest, by what went into them.
pub type Cloths = HashMap<u64, Arc<Shape>>;

/// Points in the net of a cloth.
const POINTS: f32 = 24e3;
/// Seconds after which a cloth lies still at the latest.
const RESTS: f32 = 4.0;

/// The fabric a material stands for: weight per area and stiffness as textile
/// labs give them, in g/m^2 and gf cm^2/cm. Thickness follows from the weight.
pub(super) fn fabric(m: &Mat) -> (Fabric, f32) {
    let [weight, stiff] = m.fabric;
    let fabric = Fabric { weight: weight * 1e-4, stiff: stiff * 981.0 };
    let thick = if m.mat.thin { 0.0 } else { (fabric.weight / m.stock.density).clamp(0.02, 0.4) };
    (fabric, thick)
}

impl Builder<'_> {
    /// `drape linen 120,90 on table turn 45 rumpled .8`: a cloth let down on
    /// something, over whatever stands there. Later things stand on it.
    pub(super) fn draped(&mut self, c: &Cmd, at: Span, support: Option<&Rc<Solid>>, names: &Names) -> Result<Group> {
        let mut asked = self.asked(&c.head, &Uses { settings: &["cut", "rumpled"], posture: &["turn"], beside: false, high: false }, &c.args, at, support, names)?;
        // It falls over all that stands there, and hides both that and what
        // carries it.
        let mut hidden: Vec<Rc<Solid>> = support.cloned().into_iter().collect();
        if let Some((_, Some(t))) = &asked.got.place.relation {
            asked.base = Some(names[t].whole.top());
            hidden = vec![names[t].solid.clone(), names[t].whole.clone()];
            hidden.dedup_by(|a, b| Rc::ptr_eq(a, b));
        }
        let Some(mat) = &asked.got.mat else { return err(at, "drape takes a fabric, as in: drape linen on table") };
        let mat = self.material(&mat.clone().edited(&asked.got.edits), at)?;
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
        let rumpled = asked.num("rumpled")?.unwrap_or(0.4).max(0.0);
        let (fabric, thick) = fabric(&mat);
        let mut sheet = Sheet::cut(fabric, size.map(|s| s.clamp(2.0, 2000.0)), POINTS);
        sheet.crease(rumpled, self.env.draw() * 100.0);
        // Nobody lays a cloth down quite square or quite smooth.
        let turn = asked.got.place.turn.unwrap_or(0.0) + 2.0 * (self.env.draw() - 0.5);
        sheet.wave(0.4 + 0.3 * rumpled, || self.env.draw());
        let solid = asked.base.as_deref();
        let middle = solid.map_or(V3::ZERO, |s| s.middle()) + asked.shift;
        let to = Xf::rotate(V3::Y, -turn.to_radians());
        sheet.start.iter_mut().for_each(|p| *p = to.vector(*p) + v3(middle.x, 0.0, middle.z));
        let (low, reach) = sheet.start.iter().fold((f32::INFINITY, Aabb::EMPTY), |(low, mut b), p| {
            b.grow(*p);
            (low.min(p.y), b)
        });
        let up = b.hi.y - low + 0.5;
        sheet.start.iter_mut().for_each(|p| p.y += up);

        let parts: Vec<(Arc<Shape>, Xf)> = solid.map_or(vec![], |s| s.group.solids().map(|(p, x)| (p.shape.clone(), x)).collect());
        let numbers = sheet.numbers().chain([thick]);
        let key = numbers.fold(17, |k, v| hash::combine64(k, v.to_bits() as u64));
        let key = parts.iter().fold(key, |k, (s, x)| keyed(hash::combine64(k, Arc::as_ptr(s) as u64), x));
        let done = self.cache.bakes.cloths.get(&key).cloned();
        let shape = done.unwrap_or_else(|| {
            let margin = v3(3.0, 0.0, 3.0);
            let region = Aabb::new(v3(reach.lo.x, -1.0, reach.lo.z) - margin, v3(reach.hi.x, b.hi.y + 2.0, reach.hi.z) + margin);
            Arc::new(Shape::new(rested(sheet, thick, &parts, region)))
        });
        self.cache.bakes.cloths.insert(key, shape.clone());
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

/// What becomes of a sheet that is let go over `parts`.
fn rested(sheet: Sheet, thick: f32, parts: &[(Arc<Shape>, Xf)], region: Aabb) -> Mesh {
    let (ground, make) = (ground(parts, region, sheet.h), Make::of(&sheet, thick));
    let mut c = Cloth::new(sheet, Some(ground.clone()), Breeze::still());
    c.settle(RESTS);
    let p = c.state();
    cloth(&c.sheet, &p, &p, &make, Some(&ground))
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::Aabb;

    fn bounds(source: &str) -> Vec<(String, Aabb)> {
        let film = Film::compile(source).unwrap();
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        scene.items.iter().map(|i| (i.materials[0].name.clone(), i.shape.bounds().transformed(&i.xf[0]))).collect()
    }

    #[test]
    fn a_cloth_hangs_over_the_edge_and_a_cup_stands_on_it() {
        let all = bounds("table steel 40 30\n  drape linen\n  ball 2 gold\n");
        let of = |name: &str| all.iter().find(|a| a.0 == name).unwrap().1;
        let (top, cloth, ball) = (of("steel").hi.y, of("linen"), of("gold"));
        assert!(cloth.lo.y < top - 10.0 && cloth.hi.y > top && cloth.hi.y < top + 2.5, "{cloth:?} {top}");
        assert!(ball.lo.y > top + 0.03 && ball.lo.y < cloth.hi.y + 0.1, "{ball:?} on {top}");
    }
}
