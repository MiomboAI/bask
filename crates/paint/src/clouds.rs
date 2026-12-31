//! Flames, smoke and vapour, which have no surface: here they end where little of them is left.

use crate::view::View;
use em_base::{v3, Aabb, Fx8, V3x8, Xf, LANES, V3};
use em_field::Graph;
use em_geo::{Mesh, Shape};
use em_scene::{Item, Material, Scene, Slot, Volume};
use std::f32::consts::PI;
use std::sync::Arc;

/// Places of a net: enough to find out where in its box a cloud is, and as many as there may be.
const ROUGH: f32 = 2e4;
const MOST: f32 = 2e5;
/// A step is so many times as long as what could be off its place without being seen, which is a pixel and a half.
const STEP: f32 = 6.0;
/// It ends where this share of its greatest density is left to the eye, for which sixteen times as much of anything is twice as much.
const END: f32 = 0.35;
/// It is painted so many steps of its net farther away than it is. A net blurs what it holds, and what of that comes through the wall of
/// a mug is no steam outside of it.
const BLUR: f32 = 3.0;
/// How much of what lies behind it a flame hides, and how much smoke does.
const FLAME: f32 = 0.7;
const SMOKE: f32 = 0.3;

/// Something with a surface in the place of every cloud of `scene` that is in a picture `w` by `h` pixels large from `view`.
pub fn clouds(scene: &Scene, view: &View, w: usize, h: usize) -> Vec<Item> {
    scene.volumes.iter().filter_map(|v| {
        let place = v.inv.inverse();
        let size = place.mean_scale();
        let seen = Some(STEP * view.leeway(&v.bounds.transformed(&place), w, h) / size).filter(|s| s.is_finite())?;
        let (mesh, step) = body(v, seen, scene.time).filter(|b| !b.0.tri.is_empty())?;
        let away = view.farther(place.point(v.bounds.center()), BLUR * step * size);
        Some(Item { shape: Arc::new(Shape::new(mesh)), xf: [away * place; 2], materials: vec![Arc::new(coloured(v))], id: 0, light: None, no_shadow: true, off_camera: false })
    }).collect()
}

/// About where each flame of `scene` is: a box, and what puts that into the world.
pub fn flames(scene: &Scene) -> Vec<(Aabb, Xf)> {
    let burning = scene.volumes.iter().filter(|v| v.emit.max_comp() > 0.0);
    burning.map(|v| (Net::rough(v, scene.time), v)).map(|(net, v)| (net.around(END * net.most()), v.inv.inverse())).filter(|f| !f.0.is_empty()).collect()
}

/// Smoke has the colour of the light that it sends back, a flame its own.
fn coloured(v: &Volume) -> Material {
    let lost = v.scatter + v.absorb;
    let bright = v.emit.max_comp();
    let (colour, slots, hides) = if bright > 0.0 {
        (v.emit / bright, [Slot::EmitR, Slot::EmitG, Slot::EmitB], FLAME)
    } else {
        (v.scatter / lost.max(V3::splat(1e-9)), [Slot::ColorR, Slot::ColorG, Slot::ColorB], SMOKE)
    };
    let mut g = Graph::default();
    let out = [colour.x, colour.y, colour.z, hides].map(|k| g.k(k));
    Material { program: g.compile(&out), slots: slots.into_iter().chain([Slot::Opacity]).collect(), ..Material::default() }
}

/// How much there is of a cloud on a net of places, as the eye takes it.
struct Net {
    lo: V3,
    step: f32,
    n: [usize; 3],
    dense: Vec<f32>,
}

impl Net {
    /// That of `v` within `b`, with a place more on every side that has nothing, so that its surface is closed.
    fn new(v: &Volume, b: &Aabb, step: f32, time: f32) -> Net {
        // A simulation has a net of its own, as fine as it needs.
        let own = v.density.on_net(b, step, time);
        let n = (b.size() / step).to_array().map(|s| s.ceil() as usize + 3);
        let empty = Net { lo: b.lo - V3::splat(step), step, n, dense: vec![] };
        let count = n[0] * n[1] * n[2];
        let [lo, hi] = [b.lo, b.hi].map(V3x8::splat);
        let eights = (0..count).step_by(LANES).map(|k| {
            let p = V3x8::from_lanes(|l| empty.place(k + l));
            let inside = lo.x.le(p.x) & lo.y.le(p.y) & lo.z.le(p.z) & p.x.le(hi.x) & p.y.le(hi.y) & p.z.le(hi.z);
            inside.select(own.sample(p), Fx8::zero()).max(Fx8::zero())
        });
        Net { dense: eights.flat_map(|d| d.sqrt().sqrt().to_array()).take(count).collect(), ..empty }
    }

    /// The first look at `v`, which tells where in its box it is.
    fn rough(v: &Volume, time: f32) -> Net {
        Net::new(v, &v.bounds, step(&v.bounds, ROUGH), time)
    }

    fn place(&self, k: usize) -> V3 {
        let n = &self.n;
        self.lo + v3((k % n[0]) as f32, (k / n[0] % n[1]) as f32, (k / n[0] / n[1]) as f32) * self.step
    }

    fn most(&self) -> f32 {
        self.dense.iter().copied().fold(0.0, f32::max)
    }

    /// The box around all places where there is more than so much.
    fn around(&self, level: f32) -> Aabb {
        let mut b = Aabb::EMPTY;
        self.dense.iter().enumerate().filter(|d| *d.1 > level).for_each(|(k, _)| b.grow(self.place(k)));
        b
    }
}

/// How far apart so many places are if they fill a box.
fn step(b: &Aabb, places: f32) -> f32 {
    (b.size().x * b.size().y * b.size().z / places).cbrt()
}

/// The surface of `v` from a net with steps as long as `seen`, or longer ones if there would be too many of them, and how long they are.
fn body(v: &Volume, seen: f32, time: f32) -> Option<(Mesh, f32)> {
    let mut net = Net::rough(v, time);
    if net.most() == 0.0 {
        return None;
    }
    // A flame fills a tenth of its box, and only there the net has to be fine.
    if seen < net.step {
        let (some, more) = (net.around(0.25 * END * net.most()), V3::splat(net.step));
        let wide = Aabb::new(some.lo - more, some.hi + more);
        net = Net::new(v, &wide, seen.max(step(&wide, MOST)), time);
    }
    let mut mesh = outside(net.n, &net.dense, END * net.most());
    mesh.p.iter_mut().for_each(|p| *p = net.lo + *p * net.step);
    mesh.smooth(PI);
    Some((mesh, net.step))
}

/// The surface around all places of a net where `dense` is more than `level`, in steps of the net: it has a corner in every cell that it
/// goes through, in the middle of where it crosses the sides of that, and a piece across every step from one place to the next that
/// leads out of it.
fn outside(n: [usize; 3], dense: &[f32], level: f32) -> Mesh {
    let next = [1, n[0], n[0] * n[1]];
    let mut mesh = Mesh::default();
    let mut corner = vec![u32::MAX; dense.len()];
    let crosses = |k: usize, a: usize| (dense[k] > level) != (dense[k + next[a]] > level);
    // Steps along each axis, from the four places that they begin at around a cell or that lie around them.
    let around = |a: usize| [0, next[(a + 1) % 3], next[(a + 1) % 3] + next[(a + 2) % 3], next[(a + 2) % 3]];
    let cells = (0..dense.len()).filter(|k| [k % n[0], k / n[0] % n[1], k / n[0] / n[1]].iter().zip(n).all(|(k, n)| k + 1 < n));
    for k in cells.clone() {
        let (mut sum, mut count) = (V3::ZERO, 0.0);
        for a in 0..3 {
            for from in around(a).map(|o| k + o).into_iter().filter(|from| crosses(*from, a)) {
                let mut at = [from % n[0], from / n[0] % n[1], from / n[0] / n[1]].map(|v| v as f32);
                at[a] += (dense[from] - level) / (dense[from] - dense[from + next[a]]);
                sum += v3(at[0], at[1], at[2]);
                count += 1.0;
            }
        }
        if count > 0.0 {
            corner[k] = mesh.push(sum / count, V3::Y, [0.0; 2]);
        }
    }
    for k in cells {
        for a in (0..3).filter(|a| crosses(k, *a)) {
            let mut q = around(a).map(|o| corner[k + o - around(a)[2]]);
            // Seen from outside its corners go round against the clock.
            if dense[k] <= level {
                q.reverse();
            }
            mesh.tri.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]]);
        }
    }
    mesh
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tests::thing;
    use crate::view::Lines;
    use crate::{Painter, Style, ROWS};
    use em_field::{Input, Lattice};
    use em_geo::shapes;
    use em_scene::Density;

    /// A ball that is densest in the middle, 3 cm around 20, 5, 0 and scaled by two, and one of which nothing is left.
    pub(crate) fn balls(emit: V3) -> [Volume; 2] {
        let mut g = Graph::default();
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| {
            let x = g.input(i);
            g.mul(x, x)
        });
        let (flat, nine) = (g.sum(x, y), g.k(9.0));
        let far = g.sum(flat, z);
        let (dense, none) = (g.sub(nine, far), g.k(0.0));
        [dense, none].map(|d| Volume {
            inv: (Xf::translate(v3(20.0, 5.0, 0.0)) * Xf::scale(V3::splat(2.0))).inverse(),
            bounds: Aabb::new(V3::splat(-4.0), V3::splat(4.0)),
            density: Density::Field(Arc::new(g.compile(&[d]))),
            scatter: V3::splat(0.2),
            absorb: V3::ZERO,
            g: 0.0,
            emit,
        })
    }

    /// How far from its middle a ball has as little of its density as makes its end: where the square of the distance is nearly 9.
    fn radius() -> f32 {
        2.0 * ((1.0 - END.powi(4)) * 9.0).sqrt()
    }

    /// From 120 cm before their middle.
    const THERE: Xf = Xf { o: v3(-20.0, -5.0, -120.0), ..Xf::ID };

    #[test]
    fn a_flame_has_a_body_with_its_colour() {
        let ([flame, _], [smoke, gone]) = (balls(v3(900.0, 400.0, 90.0)), balls(V3::ZERO));
        let scene = Scene { volumes: vec![flame, smoke, gone], ..Scene::default() };
        // It is 10 cm large, and seen so many pixels large.
        let from = |pixels: usize, eye: Xf| clouds(&scene, &View { eye, lines: Lines::Meeting(0.5) }, 10 * pixels, 10 * pixels);
        let all = from(8, THERE);
        assert_eq!(all.len(), 2);
        // It is a little farther away than it should be, and looks as large as if it were not.
        let r = radius();
        let off = |all: &[Item]| {
            let b = all[0].shape.bounds().transformed(&all[0].xf[0]);
            let c = b.center() - v3(20.0, 5.0, 0.0);
            assert!(c.z < -0.4 && c.z > -2.0, "{c:?}");
            c.x.hypot(c.y).max((b.size() * (120.0 / (120.0 - c.z)) - V3::splat(2.0 * r)).max_comp().abs())
        };
        // The more of it is seen the finer it is, and where it is not in the picture there is nothing.
        let near = from(80, THERE);
        let count = |all: &[Item]| all[0].shape.mesh.tri.len();
        assert!(off(&all) < 0.3 && off(&near) < 0.2 && count(&near) > 4 * count(&all), "{} {} {} {}", off(&all), off(&near), count(&all), count(&near));
        assert!(from(8, Xf::translate(v3(-20.0, -5.0, 120.0))).is_empty());
        // It is closed all around and faces out.
        let mesh = &near[0].shape.mesh;
        assert!(near[0].shape.is_whole() && (0..mesh.tri.len()).all(|t| mesh.face_normal(t, 0.0).dot(mesh.p[mesh.tri[t][0] as usize]) > 0.0));
        assert!(mesh.p.iter().zip(&mesh.n).all(|(p, n)| (p.len() - 0.5 * r).abs() < 0.06 && n.dot(p.norm()) > 0.97));
        let looks = [0, 1].map(|k| crate::tones::look(&all[k], 0, &crate::tones::places(&all[k].shape.mesh, 1)[0], 0.0, |_| 1.0));
        assert!(looks[0].tone[3] == 1.0 && looks[0].tone[0] > looks[0].tone[2] && (looks[0].hides - FLAME).abs() < 1e-3, "{looks:?}");
        assert!(looks[1].tone[3] == 0.0 && (looks[1].hides - SMOKE).abs() < 1e-3, "{looks:?}");
    }

    #[test]
    fn what_a_net_blurs_through_a_wall_is_not_seen_outside_of_it() {
        let view = View { eye: THERE, lines: Lines::Meeting(0.5) };
        let [smoke, _] = balls(V3::ZERO);
        // A wall hides all of the ball but so much of its front.
        let seen = |out: f32| {
            let wall = thing(shapes::rounded_box(v3(90.0, 90.0, 2.0), 0.0, 1), Xf::translate(v3(20.0, -40.0, radius() - out - 1.0)), [0.5; 3]);
            let [with, without] = [vec![smoke.clone()], vec![]].map(|volumes| {
                let mut painter = Painter::new(&Scene { items: vec![wall.clone()], volumes, ..Scene::default() }, view, &Style::default(), 160, 96);
                let mut all = vec![0; 160 * 96 * 3];
                all.chunks_mut(ROWS * 160 * 3).for_each(|band| painter.paint(band, 160 * 3));
                all
            });
            with != without
        };
        assert!(!seen(-1.0) && !seen(0.5) && seen(4.0));
    }

    /// Smoke of a simulation can have a wisp so thin that the first look at it goes past that on both sides, and its net goes on where the
    /// second look ends.
    #[test]
    fn a_wisp_that_leads_out_of_the_net_ends_there() {
        let n = [65; 3];
        let dense = (0..65 * 65 * 65).map(|k| {
            let [x, y, z] = [k % 65, k / 65 % 65, k / 65 / 65].map(|v: usize| v as f32);
            let ball = (1.0 - (v3(x, y, z) - V3::splat(32.0)).len() / 10.0).max(0.0);
            if y == 27.0 && z == 27.0 && x < 32.0 { 1.0 } else { ball }
        });
        let net = Lattice::new(V3::ZERO, 1.0, n, dense.collect());
        let smoke = Volume { inv: Xf::ID, bounds: Aabb::new(V3::ZERO, net.hi()), density: Density::Lattice(Arc::new(net)), scatter: V3::ONE, absorb: V3::ZERO, g: 0.0, emit: V3::ZERO };
        let own = Shape::new(body(&smoke, 0.1, 0.0).unwrap().0);
        let b = own.bounds();
        assert!(own.is_whole() && b.lo.x > 10.0 && b.lo.x < 22.0 && b.hi.max_comp() < 43.0, "{b:?}");
    }
}
