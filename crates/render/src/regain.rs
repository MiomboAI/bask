//! Light that a noise filter took for sparks, given back to the surface it
//! fell on.
//!
//! A filter brings single bright samples down to what surrounds them. In a
//! picture made of few paths, light that arrives by way of a wall or through a
//! gap consists of nothing else, and scenery without it is far too dark all
//! shot long. However wild each of those samples is, their sum over a stretch
//! of wall is reliable: so every surface is made as bright on the whole as it
//! was before the filter.

use crate::frame::Frame;
use em_base::{par, V3};

/// Rings of texels to sum over, each twice as wide as the one before: some
/// four thousand texels in all, enough for a few percent.
const RINGS: usize = 5;
const TENT: [f32; 5] = [1.0, 4.0, 6.0, 4.0, 1.0];
/// Say of other surfaces, for things too small to know for themselves.
const OTHERS: f32 = 0.02;

/// `clean` is what a filter made of the panorama `f`.
pub fn regain(f: &Frame, clean: Vec<V3>) -> Vec<V3> {
    let (w, h) = (f.w, f.h);
    let level: Vec<f32> = clean.iter().map(|c| c.luma().max(1e-6)).collect();
    let mut sums: Vec<[V3; 2]> = (0..w * h).map(|i| [f.radiance(i), clean[i]]).collect();
    for ring in 0..RINGS {
        let rows = par::map(h, |y| (0..w).map(|x| gather(f, &level, &sums, x, y, 1 << ring)).collect::<Vec<_>>());
        sums = rows.into_iter().flatten().collect();
    }
    let share = |raw: f32, clean: f32| (raw + 1e-6) / (clean + 1e-6);
    let given = |c: V3, [r, s]: [V3; 2]| c * V3 { x: share(r.x, s.x), y: share(r.y, s.y), z: share(r.z, s.z) };
    clean.into_iter().zip(sums).map(|(c, s)| given(c, s)).collect()
}

/// Mean of both pictures around a texel, over the surface that it shows.
fn gather(f: &Frame, level: &[f32], sums: &[[V3; 2]], x: usize, y: usize, step: isize) -> [V3; 2] {
    let (w, h, i) = (f.w as isize, f.h as isize, y * f.w + x);
    let (mut sum, mut weight) = ([V3::ZERO; 2], 0.0);
    for (dy, ty) in (-2..).zip(TENT) {
        let row = (y as isize + dy * step).clamp(0, h - 1) * w;
        for (dx, tx) in (-2..).zip(TENT) {
            let j = (row + (x as isize + dx * step).rem_euclid(w)) as usize;
            let same = f.item[i] == f.item[j] && f.guides.normal[i].dot(f.guides.normal[j]) > 0.8;
            // Both pictures agree on a lamp or a window, which would drown
            // what the wall beside it has to say.
            let k = tx * ty * if same { 1.0 } else { OTHERS } * (level[i] / level[j]).min(1.0);
            sum = [sum[0] + sums[j][0] * k, sum[1] + sums[j][1] * k];
            weight += k;
        }
    }
    sum.map(|s| s * (1.0 / weight))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// A wall lit by rare samples only, of which a filter left a third, and a
    /// bright window in it that the filter did not touch.
    #[test]
    fn a_wall_gets_its_light_back_and_a_window_keeps_its_own() {
        let (w, h) = (128, 64);
        let mut f = Frame::new(w, h);
        let mut rng = Rng::new(7);
        let window = |i: usize| (40..56).contains(&(i % w)) && (20..36).contains(&(i / w));
        for i in 0..w * h {
            f.item[i] = window(i) as u32;
            f.guides.normal[i] = V3::Z;
            let lucky = rng.f() < 1.0 / 32.0;
            let v = V3::splat(if window(i) { 1000.0 } else if lucky { 32.0 } else { 0.0 });
            f.light[0].half[0][i] = v;
            f.light[0].half[1][i] = v;
        }
        let clean = (0..w * h).map(|i| V3::splat(if window(i) { 1000.0 } else { 0.3 })).collect();
        let whole = regain(&f, clean);
        let wall: Vec<f32> = (0..w * h).filter(|i| !window(*i)).map(|i| whole[i].x).collect();
        let mean = wall.iter().sum::<f32>() / wall.len() as f32;
        assert!((0.9..1.1).contains(&mean), "the wall is {mean} times as bright as it should be");
        assert!(wall.iter().all(|v| (0.6..1.5).contains(v)), "sparks are back");
        assert!((0..w * h).filter(|i| window(*i)).all(|i| (whole[i].x - 1000.0).abs() < 20.0));
    }
}
