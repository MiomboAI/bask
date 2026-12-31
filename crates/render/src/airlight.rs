//! Light from sky and windows in the haze, by place.
//!
//! How much of the sky a piece of air sees is asked anew on every line of
//! sight, and the answer is much the same for all that pass near each other.
//! Because haze daylight is only read along camera rays, places are kept in a
//! small camera-frustum picture (screen grid times logarithmic depth slices).
//! Some paths go ahead and find out which voxels will be asked for; each is
//! lit once, and camera rays read it directly with stochastic trilinear
//! interpolation.
//!
//! Lamps are left out: close to them nothing is smooth. So is the sun, for
//! which there are `Shafts`.

use crate::camera::Projection;
use crate::frame::Settings;
use crate::path::{self, Aired};
use crate::prepare::Prepared;
use em_base::{par, Fx8, Mx8, V3x8, LANES, V3};
use em_geo::Ray;

/// Paths of the picture for every one that goes ahead, fewest and most of them.
const PATHS: usize = 64;
const SCOUTS: [usize; 2] = [512, 65_536];
/// Handed to a thread at a time.
const LOAD: usize = 1024;
/// Looks at the light outside for one voxel, fewest and most.
const LEAST: usize = 4;
const MOST: usize = 12;
const WALL_LEAST: usize = 8;
const WALL_MOST: usize = 16;
/// Nearest depth slice edge, cm.
const NEAR: f32 = 50.0;

/// Camera-frustum voxel grid: `(x, y)` on the mid-shutter screen times
/// logarithmic distance slices along the line of sight.
pub(crate) struct Grid {
    proj: Projection,
    w: usize,
    h: usize,
    d: usize,
    inv_near: f32,
    inv_log: f32,
}

impl Grid {
    fn new(r: &Prepared, set: &Settings, scouts: usize) -> Option<Grid> {
        if r.scene.camera.panorama {
            return None;
        }
        let haze = r.scene.haze.as_ref()?;
        let (w, d) = if scouts < 1500 { (14, 14) } else { (24, 24) };
        let h = ((w as f32 * set.h as f32 / set.w as f32).round() as usize).clamp(8, 24);
        let half_dist = (std::f32::consts::LN_2 / haze.scatter.luma().max(1e-9)).clamp(2_000.0, 200_000.0);
        let z_far = (half_dist * 4.0).clamp(5_000.0, 500_000.0);
        let inv_log = (d - 1) as f32 / (z_far / NEAR).ln();
        Some(Grid {
            proj: Projection::new(&r.scene.camera, w, h),
            w,
            h,
            d,
            inv_near: 1.0 / NEAR,
            inv_log,
        })
    }

    fn len(&self) -> usize {
        self.w * self.h * self.d
    }

    fn project(&self, at: V3x8, far: Fx8) -> (Mx8, [f32; LANES], [f32; LANES], [f32; LANES]) {
        let (seen, x, y) = self.proj.eight(at);
        let z = (far * self.inv_near).max(Fx8::one()).ln() * self.inv_log;
        (seen, x.to_array(), y.to_array(), z.to_array())
    }

    fn voxel(&self, x: f32, y: f32, z: f32, u: [f32; 3]) -> usize {
        let (wf, hf, df) = (self.w as f32, self.h as f32, self.d as f32);
        let ix = (x - 0.5 + u[0]).floor().clamp(0.0, wf - 1.0) as usize;
        let iy = (y - 0.5 + u[1]).floor().clamp(0.0, hf - 1.0) as usize;
        let iz = (z - 0.5 + u[2]).floor().clamp(0.0, df - 1.0) as usize;
        (iz * self.h + iy) * self.w + ix
    }

    /// Map eight 3D points at distances `far` from the lens to jittered voxel
    /// indices; returns `None` for lanes outside the frustum.
    pub(crate) fn locate8(&self, at: V3x8, far: Fx8, u: [Fx8; 3]) -> [Option<u32>; LANES] {
        let (seen, x, y, z) = self.project(at, far);
        let (u0, u1, u2) = (u[0].to_array(), u[1].to_array(), u[2].to_array());
        let (wf, hf, df) = (self.w as f32, self.h as f32, self.d as f32);
        std::array::from_fn(|l| {
            if !seen.has(l) || x[l] < 0.0 || x[l] >= wf || y[l] < 0.0 || y[l] >= hf {
                return None;
            }
            Some(self.voxel(x[l], y[l], z[l].min(df - 1.0), [u0[l], u1[l], u2[l]]) as u32)
        })
    }

    /// Look up eight points in `voxels` with stochastic trilinear jitter.
    /// Outdoors (`!walls`), falls back to the containing voxel before returning
    /// `None`; behind walls, rejected boundary voxels always stay `None`.
    fn lookup8(&self, voxels: &[[f32; 3]], walls: bool, at: V3x8, far: Fx8, u: [Fx8; 3]) -> [Option<V3>; LANES] {
        let (seen, x, y, z) = self.project(at, far);
        let (u0, u1, u2) = (u[0].to_array(), u[1].to_array(), u[2].to_array());
        let (wf, hf, df) = (self.w as f32, self.h as f32, self.d as f32);
        std::array::from_fn(|l| {
            if !seen.has(l) || x[l] < 0.0 || x[l] >= wf || y[l] < 0.0 || y[l] >= hf {
                return None;
            }
            let zc = z[l].min(df - 1.0);
            let v = voxels[self.voxel(x[l], y[l], zc, [u0[l], u1[l], u2[l]])];
            if v[0].is_finite() {
                return Some(V3::new(v[0], v[1], v[2]));
            }
            if !walls {
                let (cx, cy, cz) = ((x[l] as usize).min(self.w - 1), (y[l] as usize).min(self.h - 1), (zc as usize).min(self.d - 1));
                let v = voxels[(cz * self.h + cy) * self.w + cx];
                if v[0].is_finite() {
                    return Some(V3::new(v[0], v[1], v[2]));
                }
            }
            None
        })
    }
}

#[derive(Default)]
pub struct Airlight {
    grid: Option<Grid>,
    voxels: Vec<[f32; 3]>,
    walls: bool,
}

impl Airlight {
    pub fn new(r: &Prepared, set: &Settings) -> Airlight {
        if set.exact || r.scene.haze.is_none() || !r.lights.is_open() {
            return Airlight::default();
        }
        let scouts = (set.paths() / PATHS).clamp(SCOUTS[0], SCOUTS[1]);
        let Some(grid) = Grid::new(r, set, scouts) else {
            return Airlight::default();
        };
        let load = |k: usize| path::air_ahead(r, set, &grid, k * LOAD..scouts.min((k + 1) * LOAD));
        let mut buckets: Vec<Vec<Aired>> = vec![vec![]; grid.len()];
        for chunk in par::map(scouts.div_ceil(LOAD), load) {
            for a in chunk {
                buckets[a.voxel as usize].push(a);
            }
        }
        // Under trees leaves are everywhere. A wall is another matter: there is
        // daylight on one side of it only.
        let walls = !r.lights.openings().is_empty();
        let places: Vec<Vec<Aired>> = buckets
            .into_iter()
            .filter(|a| !a.is_empty() && (!walls || is_whole(r, a)))
            .collect();
        const GROUP: usize = 16;
        let (least, most) = if walls { (WALL_LEAST, WALL_MOST) } else { (LEAST, MOST) };
        let light = |k: usize| {
            let group = &places[k * GROUP..places.len().min((k + 1) * GROUP)];
            path::lit_air(r, set, &group.iter().map(|a| looks(a, least, most)).collect::<Vec<_>>())
        };
        let lit = par::map(places.len().div_ceil(GROUP), light).concat();
        if lit.is_empty() {
            return Airlight::default();
        }
        let mut voxels = vec![[f32::NAN; 3]; grid.len()];
        for (a, light) in places.iter().zip(&lit) {
            voxels[a[0].voxel as usize] = light.to_array();
        }
        Airlight { grid: Some(grid), voxels, walls }
    }

    pub fn is_empty(&self) -> bool {
        self.grid.is_none()
    }

    /// Light that haze at eight places sends towards the lens, for all that it
    /// scatters, where known.
    pub fn at8(&self, at: V3x8, far: Fx8, u: [Fx8; 3]) -> [Option<V3>; LANES] {
        match &self.grid {
            Some(grid) => grid.lookup8(&self.voxels, self.walls, at, far, u),
            None => [None; LANES],
        }
    }
}

/// From where to look around for the light of a voxel: from wherever it was
/// asked for, which is surely in the air.
fn looks(place: &[Aired], least: usize, most: usize) -> Vec<Aired> {
    let n = place.len().clamp(least, most);
    (0..n).map(|k| place[k * place.len() / n].clone()).collect()
}

/// Is there nothing between the points of a place?
fn is_whole(r: &Prepared, place: &[Aired]) -> bool {
    place.windows(2).all(|two| {
        let (from, to) = (two[0].p, two[1].p);
        let way = (to - from).len();
        way <= 0.0 || !r.matter.world.blocked(Ray { o: from, d: (to - from) / way, tmin: 0.0, tmax: way }, two[0].s)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{Medium, Within};
    use crate::prepare::ShotCache;
    use em_base::{v3, Xf};
    use em_scene::{Camera, Env, Haze, Scene};

    /// A voxel's airlight depends only on its own index and samples, never on
    /// which other voxels share an 8-lane packet with it.
    #[test]
    fn place_light_is_independent_of_packet_neighbours() {
        let scene = Scene {
            env: Env::Uniform(V3::splat(500.0)),
            haze: Some(Haze { scatter: V3::splat(5e-4), absorb: V3::ZERO, g: 0.6, round: 0.0, through: 0.0, base: 0.0, half_height: 2e3, wisps: 0.0, drift: V3::ZERO }),
            camera: Camera { xf: [Xf::look_at(v3(0.0, 100.0, 200.0), v3(0.0, 100.0, -200.0), V3::Y); 2], ..Camera::default() },
            ..Scene::default()
        };
        let set = Settings { w: 64, h: 64, spp: 2, ..Settings::default() };
        let r = Prepared::new(&scene, &mut ShotCache::default(), &set);
        let mk = |p: V3, voxel: u32| Aired {
            p,
            within: Within { of: Medium::Haze, across: 1000.0, near: 0.1 },
            s: 0.5,
            voxel,
        };
        let a = looks(&[mk(v3(10.0, 120.0, -100.0), 17)], LEAST, MOST);
        let b = looks(&[mk(v3(-40.0, 90.0, -250.0), 42)], LEAST, MOST);
        let c = looks(&[mk(v3(25.0, 140.0, -400.0), 99)], LEAST, MOST);
        assert_eq!(a.len(), LEAST);
        let alone = path::lit_air(&r, &set, std::slice::from_ref(&b))[0];
        let paired = path::lit_air(&r, &set, &[a.clone(), b.clone(), c])[1];
        assert_eq!(alone, paired);
    }
}
