//! Things that light passes in a straight line: window panes, cut-out leaves,
//! sheer cloth. A shadow ray does not end at them, it only loses light.

use crate::matter::{Matter, Sight};
use crate::path::surface::{locate, look_up, surface, Lane};
use crate::path::GROUP;
use em_base::{Fx8, V3x8, V3};
use em_field::Machine;
use em_geo::{Hit, Placed, Ray, World};
use em_scene::{Material, Slot};
use em_shade::Bsdf;

/// Layers that light may cross; hardly any is left after more.
const MOST: usize = 12;

pub struct Veils {
    /// The veils alone, and which item of the scene each of them is.
    world: World,
    items: Vec<u32>,
}

impl Veils {
    pub fn new(veils: impl Iterator<Item = (u32, Placed)>) -> Veils {
        let (items, placed): (Vec<u32>, Vec<Placed>) = veils.unzip();
        Veils { world: World::new(placed), items }
    }

    /// Dim lines of sight through `m` by the veils they cross.
    pub fn dim(&self, m: &Matter, machine: &mut Machine, sights: &mut [&mut Sight]) {
        if self.items.is_empty() {
            return;
        }
        let mut live: Vec<(Ray, usize)> =
            (0..sights.len()).filter(|&i| !sights[i].is_dark()).map(|i| (sights[i].ray, i)).collect();
        for layer in 0..=MOST {
            let mut met: Vec<(u32, Hit, Ray, usize)> = vec![];
            for &(ray, i) in &live {
                let h = self.world.hit(ray, sights[i].s);
                if h.item != Hit::NONE {
                    let h = Hit { item: self.items[h.item as usize], ..h };
                    met.push((m.material_at(&h), h, ray, i));
                }
            }
            if layer == MOST {
                met.iter().for_each(|&(.., i)| sights[i].left = V3::ZERO);
                return;
            }
            met.sort_unstable_by_key(|&(mat, .., i)| (mat, i));
            live.clear();
            for same in met.chunk_by(|a, b| a.0 == b.0) {
                for part in same.chunks(GROUP) {
                    let mut lanes: Vec<Lane> =
                        part.iter().map(|&(_, h, ray, i)| locate(m, i as u32, &h, ray.d, sights[i].s, 0.0)).collect();
                    let passed = let_by(m, machine, &m.materials[part[0].0 as usize], &mut lanes, |k| part[k].2.d);
                    for (&(_, h, ray, i), left) in part.iter().zip(passed) {
                        sights[i].left = sights[i].left * left;
                        if !sights[i].is_dark() {
                            // Start behind this layer.
                            live.push((Ray { tmin: h.t * 1.000_01 + 1e-3, ..ray }, i));
                        }
                    }
                }
            }
        }
    }
}

/// Shares of light that surfaces of material `m` let by in the directions `d`.
fn let_by(matter: &Matter, machine: &mut Machine, m: &Material, lanes: &mut [Lane], d: impl Fn(usize) -> V3) -> Vec<V3> {
    let slots = look_up(matter, machine, m, lanes);
    let n = lanes.len();
    let group = |g: usize| {
        let at = |l: usize| (g * 8 + l).min(n - 1);
        let solid = slots[Slot::Opacity as usize][g];
        let normal = V3x8::from_lanes(|l| lanes[at(l)].n);
        let wo = V3x8::from_lanes(|l| -d(at(l)));
        let bsdf = Bsdf::new(&surface(m, &slots, g), normal, V3x8::from_lanes(|l| lanes[at(l)].t), wo, Fx8::splat(m.ior));
        let across = if m.thin { bsdf.mirror_shares().1 } else { V3x8::zero() };
        (V3x8::gray(solid.inv()) + across * solid).to_lanes()
    };
    let mut out = (0..n.div_ceil(8)).flat_map(group).collect::<Vec<_>>();
    out.truncate(n);
    out
}
