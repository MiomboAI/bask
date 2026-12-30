//! Flames, smoke and vapour, which have no surface: here they end where little of them is left.

use em_base::{v3, Fx8, V3x8, V3};
use em_field::{Graph, Lattice};
use em_geo::nets::{self, Asked, GROUPS};
use em_geo::Shape;
use em_scene::{Item, Material, Scene, Slot, Volume};
use std::sync::Arc;

/// Places at which one looks how dense a cloud is, along its longest side.
const NET: f32 = 24.0;
/// It ends where it has this share of its greatest density.
const END: f32 = 0.1;
/// How much of what lies behind it a flame hides, and how much smoke does.
const FLAME: f32 = 0.7;
const SMOKE: f32 = 0.3;

/// Something with a surface in the place of every cloud in `scene`.
pub fn clouds(scene: &Scene) -> Vec<Item> {
    scene.volumes.iter().filter_map(|v| body(v, scene.time)).collect()
}

/// A cloud as a body that is where the cloud is denser than `level`. Nothing is known of it between the places of its net.
struct Dense {
    net: Arc<Lattice>,
    level: f32,
}

impl nets::Body for Dense {
    type Memory = ();
    fn parts(&self) -> usize {
        1
    }
    fn rough(&self) -> u64 {
        1
    }
    fn slot(&self, _: usize) -> u8 {
        0
    }
    fn known(&self, inside: u64, maybe: u64) -> (bool, u64) {
        (inside != 0, maybe)
    }
    fn at(&self, _: &mut (), asked: Asked, p: &[V3x8], out: &mut [Fx8]) {
        let step = 0.5 * self.net.h;
        let off = |p: V3x8| Fx8::splat(self.level) - self.net.sample(p);
        for (g, &p) in p.iter().enumerate() {
            out[g] = off(p);
            if asked == Asked::Slopes {
                for (k, way) in [v3(step, 0.0, 0.0), v3(0.0, step, 0.0), v3(0.0, 0.0, step)].map(V3x8::splat).into_iter().enumerate() {
                    out[(k + 1) * GROUPS + g] = (off(p + way) - off(p - way)) * (0.5 / step);
                }
            }
        }
    }
    fn within(&self, _: &mut (), _: Asked, _: usize, _: &[[V3x8; 2]], out: &mut [[Fx8; 2]]) -> usize {
        out.fill([-1e9, 1e9].map(Fx8::splat));
        1
    }
}

fn body(v: &Volume, time: f32) -> Option<Item> {
    let step = v.bounds.size().max_comp() / NET;
    let net = v.density.on_net(&v.bounds, step, time);

    let [x, y, z] = net.n;
    let most = (0..x * y * z).map(|k| net.at([k % x, k / x % y, k / x / y])).fold(0.0, f32::max);
    if most <= 0.0 {
        return None;
    }
    let mesh = nets::surface(v.bounds, step, &Dense { net, level: END * most });
    // Smoke has the colour of the light that it sends back, a flame its own.
    let lost = v.scatter + v.absorb;
    let bright = v.emit.max_comp();
    let (colour, slots, hides) = if bright > 0.0 {
        (v.emit / bright, [Slot::EmitR, Slot::EmitG, Slot::EmitB], FLAME)
    } else {
        (v.scatter / lost.max(V3::splat(1e-9)), [Slot::ColorR, Slot::ColorG, Slot::ColorB], SMOKE)
    };
    let mut g = Graph::default();
    let out = [colour.x, colour.y, colour.z, hides].map(|k| g.k(k));
    let made = Material { program: g.compile(&out), slots: slots.into_iter().chain([Slot::Opacity]).collect(), ..Material::default() };
    let place = v.inv.inverse();
    (!mesh.tri.is_empty()).then(|| Item { shape: Arc::new(Shape::new(mesh)), xf: [place; 2], materials: vec![Arc::new(made)], id: 0, light: None, no_shadow: true, off_camera: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Aabb, Xf};
    use em_field::Input;
    use em_scene::Density;

    /// A ball that is densest in the middle, 3 cm around a place and scaled by two.
    #[test]
    fn a_flame_has_a_body_with_its_colour() {
        let mut g = Graph::default();
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| {
            let x = g.input(i);
            g.mul(x, x)
        });
        let (flat, nine) = (g.sum(x, y), g.k(9.0));
        let far = g.sum(flat, z);
        let dense = g.sub(nine, far);
        let flame = |emit: V3| Volume {
            inv: (Xf::translate(v3(20.0, 5.0, 0.0)) * Xf::scale(V3::splat(2.0))).inverse(),
            bounds: Aabb::new(V3::splat(-4.0), V3::splat(4.0)),
            density: Density::Field(Arc::new(g.compile(&[dense]))),
            scatter: V3::splat(0.2),
            absorb: V3::ZERO,
            g: 0.0,
            emit,
        };
        let scene = Scene { volumes: vec![flame(v3(900.0, 400.0, 90.0)), flame(V3::ZERO)], ..Scene::default() };
        let all = clouds(&scene);
        assert_eq!(all.len(), 2);
        // It has a tenth of its density where the square of the distance is nine tenths of 9.
        let (b, r) = (all[0].shape.bounds().transformed(&all[0].xf[0]), 2.0 * (0.9f32 * 9.0).sqrt());
        assert!((b.center() - v3(20.0, 5.0, 0.0)).len() < 0.1 && (b.size() - V3::splat(2.0 * r)).len() < 0.3, "{b:?}");
        let looks = [0, 1].map(|k| crate::tones::look(&all[k].materials[0], &all[k].shape.bounds(), || 1.0));
        assert!(looks[0].tone[3] == 1.0 && looks[0].tone[0] > looks[0].tone[2] && (looks[0].hides - FLAME).abs() < 1e-3, "{looks:?}");
        assert!(looks[1].tone[3] == 0.0 && (looks[1].hides - SMOKE).abs() < 1e-3, "{looks:?}");
        assert!(clouds(&Scene::default()).is_empty());
    }
}
