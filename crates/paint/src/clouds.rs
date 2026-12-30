//! Flames, smoke and vapour, which have no surface: here they end where little of them is left.

use em_base::{v3, V3x8, LANES, V3};
use em_field::Graph;
use em_geo::{Mesh, Shape};
use em_scene::{Item, Material, Scene, Slot, Volume};
use std::f32::consts::PI;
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

fn body(v: &Volume, time: f32) -> Option<Item> {
    let step = v.bounds.size().max_comp() / NET;
    // A simulation has a net of its own, as fine as it needs. There is nothing on the outermost places of this one.
    let own = v.density.on_net(&v.bounds, step, time);
    let n = (v.bounds.size() / step).to_array().map(|s| s.ceil() as usize + 3);
    let place = |k: usize| v3((k % n[0]) as f32, (k / n[0] % n[1]) as f32, (k / n[0] / n[1]) as f32) - V3::ONE;
    let count = n[0] * n[1] * n[2];
    let eights = (0..count).step_by(LANES).map(|k| own.sample(V3x8::from_lanes(|l| v.bounds.lo + place(k + l) * step)).to_array());
    let dense: Vec<f32> = eights.flatten().take(count).collect();
    let most = dense.iter().copied().fold(0.0, f32::max);
    if most <= 0.0 {
        return None;
    }
    let mut mesh = outside(n, &dense, END * most);
    mesh.p.iter_mut().for_each(|p| *p = v.bounds.lo + (*p - V3::ONE) * step);
    mesh.smooth(PI);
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
mod tests {
    use super::*;
    use em_base::{Aabb, Xf};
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
        // It is closed all around and faces out.
        let mesh = &all[0].shape.mesh;
        assert!(all[0].shape.is_whole() && (0..mesh.tri.len()).all(|t| mesh.face_normal(t, 0.0).dot(mesh.p[mesh.tri[t][0] as usize]) > 0.0));
        assert!(mesh.p.iter().zip(&mesh.n).all(|(p, n)| (p.len() - 0.5 * r).abs() < 0.05 && n.dot(p.norm()) > 0.98));
        let looks = [0, 1].map(|k| crate::tones::look(&all[k], 0, &crate::tones::places(&all[k].shape.mesh, 1)[0], 0.0, || 1.0));
        assert!(looks[0].tone[3] == 1.0 && looks[0].tone[0] > looks[0].tone[2] && (looks[0].hides - FLAME).abs() < 1e-3, "{looks:?}");
        assert!(looks[1].tone[3] == 0.0 && (looks[1].hides - SMOKE).abs() < 1e-3, "{looks:?}");
        assert!(clouds(&Scene::default()).is_empty());
    }
}
