//! Named things of one rendered instant, matched to `Scene::items` so a picture
//! can tell what each pixel belongs to without tracing another ray.

use crate::listed::{self, Listed};
use crate::names::{Named, Names};
use crate::survey::is_clear;
use em_base::{Aabb, Xf, V3};
use em_geo::Shape;
use em_scene::Item;
use std::collections::HashMap;
use std::sync::Arc;

/// Deterministic surface points sampled per named thing, used to estimate
/// hidden and cut-off shares against the renderer's own item buffer.
const SAMPLES: usize = 96;
/// Maximum triangles inspected per named thing across all of its pieces so dense
/// foliage and many-copy heaps stay cheap.
const TRI_CAP: usize = 256;

/// One named thing present at the rendered instant.
#[derive(Clone, Debug)]
pub struct CastThing {
    pub name: String,
    pub bounds: Aabb,
    /// Deterministic interior surface samples `(world point, unit outward normal)`.
    pub samples: Vec<(V3, V3)>,
    /// Whether the thing carries a light source of its own.
    pub light: bool,
    /// Whether all of it is clear: what stands behind it shows through.
    pub clear: bool,
}

/// All named things at an instant and which of them owns each `Scene::items` entry.
#[derive(Clone, Default, Debug)]
pub struct Cast {
    pub things: Vec<CastThing>,
    /// Index into `things` for each item in `Scene::items`, or `None` for scenery and lights.
    pub owner: Vec<Option<u32>>,
    /// Name of the place/room, if any.
    pub place: Option<String>,
}

type ItemKey = (usize, [u32; 12]);

fn item_key(shape: &Arc<Shape>, xf: &Xf) -> ItemKey {
    let mut bits = [0u32; 12];
    for (i, v) in [xf.x, xf.y, xf.z, xf.o].iter().enumerate() {
        bits[i * 3] = if v.x == 0.0 { 0 } else { v.x.to_bits() };
        bits[i * 3 + 1] = if v.y == 0.0 { 0 } else { v.y.to_bits() };
        bits[i * 3 + 2] = if v.z == 0.0 { 0 } else { v.z.to_bits() };
    }
    (Arc::as_ptr(shape) as usize, bits)
}

impl Cast {
    /// Build the item-to-thing table directly from the shot's `names` without
    /// cloning geometry for repeated objects.
    pub(crate) fn from_names(items: &[Item], names: &Names, place: Option<String>) -> Cast {
        let mut count: HashMap<&str, usize> = HashMap::new();
        let mut kinds: Vec<Vec<(usize, &Named)>> = vec![];
        let mut index: HashMap<&str, usize> = HashMap::new();
        for n in names.values() {
            let k = count.entry(&n.name).or_default();
            *k += 1;
            if !listed::shows_named(n) {
                continue;
            }
            let slot = *index.entry(&n.name).or_insert_with(|| {
                kinds.push(vec![]);
                kinds.len() - 1
            });
            kinds[slot].push((*k, n));
        }
        let mut entries: Vec<(String, Vec<&Named>)> = Vec::with_capacity(kinds.len());
        for group in kinds {
            if group.len() <= listed::APART {
                for (k, n) in group {
                    let name = if k == 1 { n.name.to_string() } else { format!("{} {k}", n.name) };
                    entries.push((name, vec![n]));
                }
            } else {
                let name = format!("{} x{}", group[0].1.name, group.len());
                entries.push((name, group.into_iter().map(|(_, n)| n).collect()));
            }
        }
        build_cast(items, entries, place)
    }

    /// Build the item-to-thing table from already-gathered `listed` entries
    /// (used when physics replaces an object's solid).
    pub(crate) fn of(items: &[Item], listed: &[Listed], place: Option<String>) -> Cast {
        let entries = listed.iter().filter(|l| !l.is_absent()).map(|l| (l.name.clone(), vec![&l.it])).collect();
        build_cast(items, entries, place)
    }
}

fn build_cast(items: &[Item], entries: Vec<(String, Vec<&Named>)>, place: Option<String>) -> Cast {
    // Intrusive chain per key avoids one Vec allocation per scene item.
    let mut head: HashMap<ItemKey, u32> = HashMap::with_capacity(items.len());
    let mut next = vec![u32::MAX; items.len()];
    for (i, item) in items.iter().enumerate() {
        if !item.off_camera {
            let key = item_key(&item.shape, &item.xf[0]);
            if let Some(prev) = head.insert(key, i as u32) {
                next[i] = prev;
            }
        }
    }

    let mut kept: Vec<(String, Vec<&Named>)> = Vec::with_capacity(entries.len());
    let mut order: Vec<(usize, usize)> = Vec::with_capacity(entries.len());
    for (name, members) in entries {
        let mut piece_count = 0usize;
        let mut has_visible = false;
        for m in &members {
            piece_count += m.solid.group.pieces.len();
            if !has_visible && m.solid.group.pieces.iter().any(|p| !p.off_camera) {
                has_visible = true;
            }
        }
        if !has_visible {
            continue;
        }
        order.push((kept.len(), piece_count));
        kept.push((name, members));
    }

    // Assign larger groups first so specific named children keep ownership of their own pieces.
    order.sort_by(|a, b| b.1.cmp(&a.1));
    let mut owner = vec![None; items.len()];
    for (thing_idx, _) in order {
        for m in &kept[thing_idx].1 {
            for p in &m.solid.group.pieces {
                if p.off_camera {
                    continue;
                }
                let mut cur = head.get(&item_key(&p.shape, &p.xf)).copied().unwrap_or(u32::MAX);
                while cur != u32::MAX {
                    owner[cur as usize] = Some(thing_idx as u32);
                    cur = next[cur as usize];
                }
            }
        }
    }

    // Drop pure container groups whose pieces all belong to named children, and
    // only sample surfaces for the surviving things.
    let (mut owned, mut clear) = (vec![false; kept.len()], vec![true; kept.len()]);
    for (idx, item) in owner.iter().zip(items).filter_map(|(o, item)| Some(((*o)? as usize, item))) {
        owned[idx] = true;
        clear[idx] &= item.materials.iter().all(|m| is_clear(m));
    }
    let mut remap = vec![None; kept.len()];
    let mut things = Vec::with_capacity(kept.len());
    for (i, (name, members)) in kept.into_iter().enumerate() {
        let is_container = members.len() == 1 && *members[0].kind == *"group";
        if owned[i] || !is_container {
            remap[i] = Some(things.len() as u32);
            let bounds = members.iter().fold(Aabb::EMPTY, |a, m| a.union(&m.solid.bounds));
            let light = members.iter().any(|m| !m.solid.group.shining().is_empty());
            things.push(CastThing { name, bounds, samples: sample_surface(&members), light, clear: clear[i] });
        }
    }
    for slot in &mut owner {
        *slot = slot.and_then(|i| remap[i as usize]);
    }
    Cast { things, owner, place }
}

/// Area-weighted interior points `(p, n)` on a thing's triangles, capped across
/// all of its pieces so dense foliage or large heaps stay fast.
fn sample_surface(members: &[&Named]) -> Vec<(V3, V3)> {
    let mut total_tris = 0usize;
    for m in members {
        for (piece, _) in m.solid.group.solids() {
            if !piece.off_camera && !piece.slight {
                total_tris += piece.shape.mesh.tri.len();
            }
        }
    }
    if total_tris == 0 {
        return vec![];
    }
    let stride = total_tris.div_ceil(TRI_CAP).max(1);
    let mut tris: Vec<([V3; 3], V3, f32)> = Vec::with_capacity(total_tris.min(TRI_CAP));
    let mut total = 0.0f32;
    let mut skip = 0usize;
    for m in members {
        for (piece, xf) in m.solid.group.solids() {
            if piece.off_camera || piece.slight {
                continue;
            }
            let mesh = &piece.shape.mesh;
            let len = mesh.tri.len();
            if skip >= len {
                skip -= len;
                continue;
            }
            let mut t = skip;
            while t < len {
                let [a, b, c] = mesh.tri[t].map(|i| xf.point(mesh.p[i as usize]));
                let cross = (b - a).cross(c - a);
                let area = cross.len();
                if area > 1e-8 {
                    let n = cross / area;
                    tris.push(([a, b, c], n, area));
                    total += area;
                }
                t += stride;
            }
            skip = t - len;
        }
    }
    if tris.is_empty() || total <= 0.0 {
        return vec![];
    }
    let mut out = Vec::with_capacity(SAMPLES);
    // Low-discrepancy R2 sequence for evenly spread barycentric coordinates.
    const G1: f32 = 0.754_877_7;
    const G2: f32 = 0.569_840_3;
    let mut acc = 0.0f32;
    let mut ti = 0usize;
    let step = total / SAMPLES as f32;
    for k in 0..SAMPLES {
        let target = (k as f32 + 0.5) * step;
        while ti + 1 < tris.len() && acc + tris[ti].2 < target {
            acc += tris[ti].2;
            ti += 1;
        }
        let ([a, b, c], n, _) = tris[ti];
        let mut u = ((k as f32 + 1.0) * G1).fract();
        let mut v = ((k as f32 + 1.0) * G2).fract();
        if u + v > 1.0 {
            u = 1.0 - u;
            v = 1.0 - v;
        }
        // Pull slightly inward from all three triangle edges to avoid silhouette grazing.
        let (u, v) = (0.03 + 0.91 * u, 0.03 + 0.91 * v);
        let w = (1.0 - u - v).max(0.0);
        out.push((a * w + b * u + c * v, n));
    }
    out
}
