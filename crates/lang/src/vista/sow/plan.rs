//! Batched spatial sampling, horizon/frustum culling and empty-region pruning for sown crops.

use super::{within, Dice, Level, Soil, Spot, Viewpoint, BATCH, BEDS, EVEN, FALLS, FOOTING, MOST, NARROW, SLIPS, STANDS};
use em_base::{hash, par, v3, Aabb, Xf, V3};
use em_field::{Input, Program};
use std::collections::{HashMap, HashSet};

/// All that decides what grows at a place.
pub(super) struct Plan<'a> {
    pub(super) seed: u64,
    /// Size of the thing, and how far away it may still stand.
    pub(super) tall: f32,
    pub(super) far: f32,
    /// Trees do not lean with the slope.
    pub(super) upright: bool,
    pub(super) every: f32,
    pub(super) vary: f32,
    pub(super) face: Option<f32>,
    pub(super) keep: Option<&'a Program>,
    /// Nothing grows deeper in water than this.
    pub(super) wades: f32,
    pub(super) soil: &'a Soil<'a>,
    pub(super) view: &'a Viewpoint,
    /// What stands in the way, and places to keep clear around the lens.
    pub(super) things: Vec<Aabb>,
    pub(super) clear: Vec<(V3, f32)>,
    pub(super) levels: &'a [Level],
}

/// A square of land that is still to be planted: its middle and height, level
/// of detail, and how often it has been halved.
#[derive(Copy, Clone)]
pub(super) struct Square {
    pub(super) x: f32,
    pub(super) z: f32,
    y: f32,
    pub(super) level: usize,
    half: usize,
}

/// Give those another number that share one with a spot before them: it is made
/// of where they are and what they are, and of so many some come out the same.
pub(super) fn number(spots: &mut [Spot]) {
    let mut taken = HashSet::with_capacity(spots.len());
    for s in spots {
        while !taken.insert(s.id) {
            s.id = hash::combine64(s.id, 1);
        }
    }
}

/// What has become of some squares.
#[derive(Default)]
pub(super) struct Planted {
    pub(super) spots: Vec<Spot>,
    /// Those that had to be halved.
    pub(super) left: Vec<Square>,
}

/// True when conservative interval bounds prove every point inside `x × z`
/// is either too deep under water or has `where <= 0`.
pub(super) fn region_empty(soil: &Soil, keep: Option<&Program>, wades: f32, x: [f32; 2], z: [f32; 2]) -> bool {
    let has_water = soil.water.is_some();
    let keep_needs_y = keep.is_some_and(|f| f.reads(Input::Y) || f.reads(Input::Wy));
    if !has_water && keep.is_none() {
        return false;
    }
    let mut y_range = [0.0f32, 0.0f32];
    if has_water || keep_needs_y {
        let [rise_lo, rise_hi] = soil.end.rise_bounds(x, z);
        if let Some((land, origin)) = soil.land {
            let [h_lo, h_hi] = land.bounds([x[0] - origin.x, x[1] - origin.x], [z[0] - origin.z, z[1] - origin.z]);
            if let Some(water) = soil.water {
                let slack = 1e-2 + 1e-4 * rise_hi;
                if water.y - origin.y - h_hi - slack > wades {
                    return true;
                }
            }
            y_range = [h_lo + origin.y + rise_lo, h_hi + origin.y + rise_hi];
        } else if let Some(water) = soil.water {
            if water.y + rise_lo - 1e-2 > wades {
                return true;
            }
        }
    }
    if let Some(keep) = keep {
        let [_, hi] = keep.eval_bounds(x, y_range, z, [0.0, 0.0]);
        if hi <= 0.0 {
            return true;
        }
    }
    false
}

/// Descend the cell hierarchy in view to collect `(level, x0, z0, y)` leaf
/// cells before building or coarsening specimens for higher levels.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect_cells(
    top: usize,
    cell_of: impl Fn(usize) -> f32,
    from_of: impl Fn(usize) -> f32,
    far: f32,
    tall: f32,
    wades: f32,
    soil: &Soil,
    view: &Viewpoint,
    keep: Option<&Program>,
) -> Option<Vec<(usize, f32, f32, f32)>> {
    let (mut out, mut stack) = (vec![], vec![]);
    let side = cell_of(top);
    let c = view.middle();
    let reach = (far / side).ceil() as i32;
    if reach as f32 > 0.5 * (MOST as f32).sqrt() {
        return None;
    }
    let (i0, j0) = ((c.x / side).floor() as i32, (c.z / side).floor() as i32);
    let mut init_coords = Vec::with_capacity(((2 * reach + 1) * (2 * reach + 1)) as usize);
    let mut init_queries = Vec::with_capacity(init_coords.capacity());
    let top_half = side * 0.5;
    for j in -reach..=reach {
        for i in -reach..=reach {
            let (x0, z0) = ((i + i0) as f32 * side, (j + j0) as f32 * side);
            if region_empty(soil, keep, wades, [x0, x0 + side], [z0, z0 + side]) {
                continue;
            }
            init_coords.push((x0, z0));
            init_queries.push((x0 + top_half, z0 + top_half, top_half));
        }
    }
    let init_spans = soil.spans(&init_queries);
    for ((x0, z0), (low, high)) in init_coords.into_iter().zip(init_spans) {
        stack.push((top, x0, z0, low, high));
    }
    while let Some((level, x0, z0, low, high)) = stack.pop() {
        let half = cell_of(level) * 0.5;
        let (x, z) = (x0 + half, z0 + half);
        let y = 0.5 * (low + high);
        let r = half * 1.5 + 0.5 * (high - low) + tall;
        let near = (view.distance(v3(x, y, z)) - r).max(0.0);
        // Out of the picture only what throws shadows into it counts.
        let seen = view.sees(v3(x, y, z), r + 2.0 * tall);
        if near > far || (!seen && near > 6.0 * tall) {
            continue;
        }
        if level > 0 && near < from_of(level) {
            let child_half = cell_of(level - 1) * 0.5;
            let mut kids = Vec::with_capacity(4);
            let mut queries = Vec::with_capacity(4);
            for (a, b) in [(0.0, 0.0), (half, 0.0), (0.0, half), (half, half)] {
                let (kx, kz) = (x0 + a, z0 + b);
                if !region_empty(soil, keep, wades, [kx, kx + half], [kz, kz + half]) {
                    kids.push((kx, kz));
                    queries.push((kx + child_half, kz + child_half, child_half));
                }
            }
            if !kids.is_empty() {
                let spans = soil.spans(&queries);
                for ((kx, kz), (klo, khi)) in kids.into_iter().zip(spans) {
                    stack.push((level - 1, kx, kz, klo, khi));
                }
            }
            continue;
        }
        out.push((level, x0, z0, y));
    }
    Some(out)
}

impl Plan<'_> {
    /// Everything there is to see, unless that is more than can be held.
    pub(super) fn spots(&self, cells: &[(usize, f32, f32, f32)]) -> Option<Vec<Spot>> {
        let (mut land, mut spots) = (self.squares(cells)?, vec![]);
        while !land.is_empty() {
            if land.len() + spots.len() > MOST {
                return None;
            }
            let done = par::map(land.len().div_ceil(BATCH), |k| self.look_at(&land[k * BATCH..((k + 1) * BATCH).min(land.len())]));
            land.clear();
            for d in done {
                spots.extend(d.spots);
                land.extend(d.left);
            }
        }
        number(&mut spots);
        Some(spots)
    }

    /// Expand reached cells into squares as large as the largest beds of
    /// their level, unless there are too many of them.
    pub(super) fn squares(&self, cells: &[(usize, f32, f32, f32)]) -> Option<Vec<Square>> {
        let mut out = vec![];
        for &(level, x0, z0, y) in cells {
            let lv = &self.levels[level];
            if out.len() + lv.beds * lv.beds > MOST {
                return None;
            }
            let at = |k: usize| (k as f32 + 0.5) * lv.gap * lv.n as f32;
            out.extend((0..lv.beds * lv.beds).map(|k| Square { x: x0 + at(k % lv.beds), z: z0 + at(k / lv.beds), y, level, half: 0 }));
        }
        Some(out)
    }

    /// Share of the places that are taken around some points on the land.
    fn share(&self, p: &[V3]) -> Vec<f32> {
        let mut k = self.keep.map_or(vec![1.0; p.len()], |f| f.eval_points(p, 0.0));
        k.iter_mut().zip(p).filter(|(_, p)| self.soil.depth(**p) > self.wades).for_each(|(k, _)| *k = 0.0);
        k
    }

    fn is_blocked(&self, x: f32, z: f32, r: f32) -> bool {
        self.things.iter().any(|b| x + r > b.lo.x && x - r < b.hi.x && z + r > b.lo.z && z - r < b.hi.z)
    }

    /// Does anything within `r` of here stand too close to the lens?
    fn in_the_lens(&self, x: f32, z: f32, r: f32) -> bool {
        self.clear.iter().any(|(e, room)| (e.x - x).hypot(e.z - z) < room + r)
    }

    pub(super) fn look_at(&self, these: &[Square]) -> Planted {
        let corners = |q: &Square| {
            let h = self.levels[q.level].reach(q.half);
            [(0.0, 0.0), (-h, -h), (h, -h), (-h, h), (h, h)].map(|(a, b)| v3(q.x + a, 0.0, q.z + b))
        };
        let dedup_xz = |pts: &[V3]| -> (Vec<V3>, Vec<u32>) {
            let mut map: HashMap<(u32, u32), u32> = HashMap::with_capacity(pts.len());
            let mut uniq: Vec<V3> = Vec::with_capacity(pts.len());
            let mut idx: Vec<u32> = Vec::with_capacity(pts.len());
            for &p in pts {
                let key = ((p.x + 0.0).to_bits(), (p.z + 0.0).to_bits());
                let id = *map.entry(key).or_insert_with(|| {
                    let id = uniq.len() as u32;
                    uniq.push(p);
                    id
                });
                idx.push(id);
            }
            (uniq, idx)
        };
        let has_water = self.soil.water.is_some();
        let share_needs_y = has_water || self.keep.is_some_and(|f| f.reads(Input::Y) || f.reads(Input::Wy));

        // When water is absent and `where` ignores height, evaluate density
        // directly and only probe terrain height on squares whose flatness
        // actually decides whether a whole bed fits.
        let mut uniq_on: Vec<V3> = vec![];
        let mut uniq_shares: Vec<f32> = vec![];
        let mut corner_idx: Vec<u32> = vec![];
        if share_needs_y {
            let raw: Vec<V3> = these.iter().flat_map(corners).collect();
            let (uniq, idx) = dedup_xz(&raw);
            uniq_on = self.soil.on(&uniq);
            uniq_shares = self.share(&uniq_on);
            corner_idx = idx;
        } else if let Some(f) = self.keep {
            let raw: Vec<V3> = these.iter().flat_map(corners).collect();
            let (uniq, idx) = dedup_xz(&raw);
            uniq_shares = f.eval_points(&uniq, 0.0);
            corner_idx = idx;
        }

        // For the height-free path, collect the subset of squares that need a
        // flatness (`bulge`) check and evaluate all their unique corners once.
        let mut bulge_vals: Vec<f32> = vec![];
        if !share_needs_y {
            let mut need_sq: Vec<usize> = vec![];
            let mut raw_bulge: Vec<V3> = vec![];
            for (s_idx, q) in these.iter().enumerate() {
                let lv = &self.levels[q.level];
                if q.half >= lv.halvings() {
                    continue;
                }
                let h = lv.reach(q.half);
                let away = self.view.distance(v3(q.x, q.y, q.z));
                let fade = (2.0 - 2.0 * away / self.far).clamp(0.0, 1.0);
                let (lo, hi) = if self.keep.is_some() {
                    let c = &corner_idx[s_idx * 5..s_idx * 5 + 5];
                    c.iter().fold((1.0f32, 0.0f32), |(l, hi), &i| {
                        let v = uniq_shares[i as usize];
                        (l.min(v), hi.max(v))
                    })
                } else {
                    (1.0, 1.0)
                };
                if hi * fade <= 0.0 {
                    continue;
                }
                let small = q.half + 1 >= lv.halvings() || h < NARROW * self.view.pixel * away;
                let always_whole = q.level > 0 && small && !self.upright;
                if always_whole || !(lo > 0.9 || (q.level > 0 && small)) {
                    continue;
                }
                if self.is_blocked(q.x, q.z, h) || self.in_the_lens(q.x, q.z, h) {
                    continue;
                }
                need_sq.push(s_idx);
                raw_bulge.extend(corners(q));
            }
            if !need_sq.is_empty() {
                let (uniq, idx) = dedup_xz(&raw_bulge);
                let on = self.soil.on(&uniq);
                bulge_vals.resize(these.len(), 0.0);
                for (k, &s_idx) in need_sq.iter().enumerate() {
                    let c = &idx[k * 5..k * 5 + 5];
                    let y0 = on[c[0] as usize].y;
                    let avg = (on[c[1] as usize].y + on[c[2] as usize].y + on[c[3] as usize].y + on[c[4] as usize].y) / 4.0;
                    bulge_vals[s_idx] = avg - y0;
                }
            }
        }

        let mut out = Planted::default();
        // Collect pending bed placements and single-copy probes so every land
        // height and density query in this batch runs together in wide SIMD.
        enum Pending {
            Bed { bed: usize, own: Xf, x: f32, z: f32, r: f32, luck: f32, id: u64 },
            Single { single_idx: usize, bed: usize, own: Xf, x: f32, z: f32, r: f32, roll: f32, fade: f32, id: u64 },
        }
        let mut pending: Vec<Pending> = Vec::with_capacity(these.len());
        let mut single_pts: Vec<V3> = vec![];
        for (s_idx, q) in these.iter().enumerate() {
            let lv = &self.levels[q.level];
            let h = lv.reach(q.half);
            let away = self.view.distance(v3(q.x, q.y, q.z));
            let fade = (2.0 - 2.0 * away / self.far).clamp(0.0, 1.0);
            let (share0, lo, hi) = if !corner_idx.is_empty() {
                let c = &corner_idx[s_idx * 5..s_idx * 5 + 5];
                let s0 = uniq_shares[c[0] as usize];
                let (lo, hi) = c.iter().fold((1.0f32, 0.0f32), |(l, hi), &i| {
                    let v = uniq_shares[i as usize];
                    (l.min(v), hi.max(v))
                });
                (s0, lo, hi)
            } else {
                (1.0, 1.0, 1.0)
            };
            if hi * fade <= 0.0 {
                continue;
            }
            let near = |v: f32| (v / self.every).round() as i64 as u64;
            let id = hash::combine64(hash::combine64(self.seed, q.half as u64), hash::combine64(near(q.x), near(q.z)));
            let mut dice = Dice(id);
            let small = q.half + 1 >= lv.halvings() || h < NARROW * self.view.pixel * away;
            let even = if self.upright { STANDS.0.max(STANDS.1 * self.view.pixel * away) } else { EVEN * self.tall };
            if q.half < lv.halvings() {
                let always_whole = q.level > 0 && small && !self.upright;
                let maybe_whole = always_whole || lo > 0.9 || (q.level > 0 && small);
                if maybe_whole && !self.is_blocked(q.x, q.z, h) && !self.in_the_lens(q.x, q.z, h) {
                    let whole = if always_whole {
                        true
                    } else if share_needs_y {
                        let c = &corner_idx[s_idx * 5..s_idx * 5 + 5];
                        let avg = (uniq_on[c[1] as usize].y + uniq_on[c[2] as usize].y + uniq_on[c[3] as usize].y + uniq_on[c[4] as usize].y) / 4.0;
                        (avg - uniq_on[c[0] as usize].y).abs() < even
                    } else {
                        bulge_vals[s_idx].abs() < even
                    };
                    if whole {
                        let (roll, chance) = (dice.f(), share0 * fade);
                        if roll < chance {
                            let quarter = if self.face.is_some() { 0.0 } else { (dice.next() % 4) as f32 * std::f32::consts::FRAC_PI_2 };
                            pending.push(Pending::Bed {
                                bed: lv.bed(q.half, dice.next() as usize % BEDS),
                                own: Xf::rotate(V3::Y, quarter),
                                x: q.x,
                                z: q.z,
                                r: h,
                                luck: roll / chance,
                                id,
                            });
                        }
                        continue;
                    }
                }
            }
            if lv.n >> q.half > 1 {
                let r = h * 0.5;
                out.left.extend([(-r, -r), (r, -r), (-r, r), (r, r)].map(|(a, b)| Square { x: q.x + a, z: q.z + b, half: q.half + 1, ..*q }));
                continue;
            }
            let (which, m) = within(id, 0, 1, lv.gap, self.vary, self.upright, self.face);
            let (x, z) = (q.x + m.o.x, q.z + m.o.z);
            let roll = dice.f();
            if self.in_the_lens(x, z, 0.0) || self.is_blocked(x, z, 0.3 * lv.gap.min(self.tall)) {
                continue;
            }
            let single_idx = if !share_needs_y && self.keep.is_none() {
                usize::MAX
            } else {
                let idx = single_pts.len();
                single_pts.push(v3(x, 0.0, z));
                idx
            };
            pending.push(Pending::Single {
                single_idx,
                bed: lv.first + which as usize % lv.kinds,
                own: Xf { o: V3::ZERO, ..m },
                x,
                z,
                r: (lv.gap * 0.5).min(FOOTING),
                roll,
                fade,
                id,
            });
        }
        let single_shares = if single_pts.is_empty() {
            vec![]
        } else if share_needs_y {
            self.share(&self.soil.on(&single_pts))
        } else {
            self.keep.expect("single_pts only populated when keep is set").eval_points(&single_pts, 0.0)
        };
        let mut to_plant: Vec<(usize, Xf, f32, f32, bool, f32, u64)> = Vec::with_capacity(pending.len());
        let mut lie_queries: Vec<(f32, f32, f32)> = Vec::with_capacity(pending.len());
        for item in pending {
            match item {
                Pending::Bed { bed, own, x, z, r, luck, id } => {
                    lie_queries.push((x, z, r));
                    to_plant.push((bed, own, x, z, false, luck, id));
                }
                Pending::Single { single_idx, bed, own, x, z, r, roll, fade, id } => {
                    let s = if single_idx == usize::MAX { 1.0 } else { single_shares[single_idx] };
                    let chance = s * fade;
                    if roll < chance {
                        lie_queries.push((x, z, r));
                        to_plant.push((bed, own, x, z, self.upright, roll / chance, id));
                    }
                }
            }
        }
        let lies = self.soil.lies(&lie_queries);
        for ((bed, own, x, z, upright, luck, id), (y, a, b)) in to_plant.into_iter().zip(lies) {
            if luck * (FALLS - SLIPS) >= FALLS - a.hypot(b) {
                continue;
            }
            let (a, b) = if upright { (0.0, 0.0) } else { (a, b) };
            let tilt = Xf { x: v3(1.0, a, 0.0), y: V3::Y, z: v3(0.0, b, 1.0), o: v3(x, y, z) };
            out.spots.push(Spot { bed, xf: tilt * own, id });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::vista::Wish;
    use crate::{Cache, Film};
    use std::sync::Arc;

    /// A `sow` whose `where` is strictly non-positive across its reach builds
    /// no specimens and places no spots; a distant band places spots cleanly
    /// even when closer levels are never reached.
    #[test]
    fn empty_and_distant_crops_prune_unused_levels() {
        let empty = Film::compile(
            r#"
            land 10*sfbm((p.x,0,p.z)*.001,2)
            sow box 40,80,40 every 200 to 5000m where smooth(1500,2500,p.y)
            shot 1s 50mm from 0,150,0 on 0,100,-500
            "#,
        )
        .unwrap();
        let mut stage = empty.stage(0, Cache::default()).unwrap();
        let scene = stage.scene(0).unwrap();
        assert_eq!(scene.items.len(), 1, "only the land should be present");

        let distant = Film::compile(
            r#"
            land 10*sfbm((p.x,0,p.z)*.001,2)
            sow ball 40 every 400 to 600m where smooth(22000,28000,len(p.x,p.z))
            shot 1s 50mm from 0,150,0 on 0,150,-500
            "#,
        )
        .unwrap();
        let mut stage = distant.stage(0, Cache::default()).unwrap();
        let scene = stage.scene(0).unwrap();
        assert!(scene.items.len() > 5, "distant band should still sow spots");
    }

    /// To make a plant takes longer than to look one up: near and far have the very same
    /// one, unless it wants to know how far away it is.
    #[test]
    fn a_thing_that_is_told_nothing_is_made_once_for_near_and_far() {
        let same = |setting: &str| {
            // With something on it: equal stalks alone have one shape between them anyway.
            let film = Film::compile(&format!("def stalk{setting}\n  cyl .2 9\nland\nsow stalk every 30\n  ball 1")).unwrap();
            let sown = film.things().vistas.iter().find_map(|v| if let Wish::Sown(s) = &v.wish { Some(s.clone()) } else { None }).unwrap();
            let single = |kind: u64, crowd: f32| Single { kind, coarse: 1.0, crowd };
            let made = Builder::new(film.library(), &mut Cache::default()).plantlets(&sown, 5, 0.0, &[single(0, 1.0), single(0, 8.0), single(1, 1.0)]).unwrap();
            let [near, far, other] = [0, 1, 2].map(|k: usize| &made[k].0.pieces[0].shape);
            assert!(!Arc::ptr_eq(near, other), "each kind is a thing of its own");
            Arc::ptr_eq(near, far)
        };
        assert!(same(""));
        assert!(!same(" crowd=1"));
    }

    /// `sow ... face <deg>` turns every copy within a narrow band of that
    /// compass heading and keeps fused beds aligned instead of rotating them
    /// by random quarter turns.
    #[test]
    fn face_aligns_sown_copies_and_explicit_sway_applies() {
        let film = Film::compile(
            r#"
            def flag
              box 4,140,40 at 0,70,20
            land
            wind 4 left
            sow flag every 180 to 24m face 30 sway .7
            shot 2s 50mm from 0,160,600 on 0,120,-400
            "#,
        )
        .unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let s0 = stage.scene(0).unwrap();
        let s1 = stage.scene(12).unwrap();
        let target = 30.0f32.to_radians();
        let mut faces_checked = 0;
        let mut moved = false;
        for (a, b) in s0.items.iter().zip(&s1.items) {
            if a.shape.bounds().size().x > 10_000.0 {
                continue;
            }
            let xf = a.xf[0];
            let m = &a.shape.mesh;
            for t in 0..m.tri.len() {
                let n = m.face_normal(t, 0.0);
                // Only the wide +/-X side walls of the 4x140x40 slab (2 * area ~ 5600).
                if n.y.abs() > 10.0 || n.len() < 2000.0 {
                    continue;
                }
                let wn = (xf.x * n.x + xf.y * n.y + xf.z * n.z).norm();
                // Rotating local +X by yaw around +Y gives (cos(yaw), 0, -sin(yaw)).
                let mut diff = ((-wn.z).atan2(wn.x) - target).abs() % std::f32::consts::PI;
                if diff > std::f32::consts::FRAC_PI_2 {
                    diff = std::f32::consts::PI - diff;
                }
                assert!(diff < 12.0f32.to_radians(), "face yaw diff={} deg", diff.to_degrees());
                faces_checked += 1;
            }
            if (a.xf[0].y - b.xf[0].y).len() > 1e-3 {
                moved = true;
            }
        }
        assert!(faces_checked >= 10, "faces_checked={faces_checked}");
        assert!(moved, "explicit sway should bend tall sown copies in wind");
    }
}
