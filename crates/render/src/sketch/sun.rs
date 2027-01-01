//! The sun itself, where the camera looks at it.

use super::eye::Eye;
use super::MIDDLE;
use crate::camera::Projection;
use crate::frame::Settings;
use crate::matter::{Goal, Sight};
use crate::prepare::Prepared;
use em_base::{par, Fx8, V3};
use em_field::Machine;
use em_geo::Ray;
use std::f32::consts::PI;

/// As good as infinitely far away, cm.
const AWAY: f32 = 1e7;
/// A pixel is about as wide as a disc of this radius.
const PIXEL: f32 = 0.56;

/// Add its disc to the picture `px`, unless it is so far out of focus that it is drawn
/// like a lamp.
pub fn shine(r: &Prepared, set: &Settings, eye: &Eye, seen: &Projection, px: &mut [V3]) {
    let Some((dir, angle)) = r.lights.sun_disc().filter(|_| !r.bokeh.draws_sun() && !r.scene.camera.panorama) else { return };
    let Some((x, y)) = seen.of(eye.at + dir * AWAY) else { return };
    let sun = r.lights.sun().map(|i| &r.lights.list()[i as usize]).expect("it has a disc");
    // How many pixels there are to a radian in this place of the picture.
    let per = 1.0 / (2.0 * eye.spread * dir.dot(eye.ahead));
    let (radius, blur) = (angle * per, eye.blur(Fx8::zero()).lane(0).abs().max(PIXEL));
    let reach = radius + blur + 1.0;
    let span = |at: f32, size: usize| (at - reach).max(0.0) as usize..((at + reach).max(0.0) as usize + 1).min(size);
    let (across, down) = (span(x, set.w), span(y, set.h));
    let line = |k: usize| {
        let y = down.start + k;
        let mut shown = vec![];
        for x in across.clone() {
            let d = eye.way(x, y);
            let off = d.cross(dir).len().atan2(d.dot(dir));
            let share = common(radius, blur, off * per) / (PI * blur * blur);
            if share <= 0.0 {
                continue;
            }
            // From beside it towards the nearest point of the disc.
            let to = if off > angle { d.mix(dir, 1.0 - angle / off).norm() } else { d };
            let mu = (1.0 - (off / angle).min(1.0).powi(2)).max(0.0).sqrt();
            let emit = r.sky.as_ref().map_or(sun.emit, |sky| sky.sun_disc().radiance(Fx8::splat(to.y), Fx8::splat(mu)).lane(0));
            let ray = Ray { o: eye.at, d: to, tmin: 0.0, tmax: f32::INFINITY };
            shown.push((y * set.w + x, share, emit, Sight { goal: Goal::Sun, lens: true, seed: (y * set.w + x) as u32, ..Sight::new(ray, MIDDLE) }));
        }
        r.dim(&mut Machine::default(), &mut shown.iter_mut().map(|s| &mut s.3).collect::<Vec<_>>());
        shown
    };
    let lines = if across.len() * down.len() < 1024 || down.len() <= 1 || par::threads() <= 1 {
        (0..down.len()).map(line).collect()
    } else {
        par::map(down.len(), line)
    };
    for (i, share, emit, sight) in lines.into_iter().flatten() {
        px[i] += emit * sight.left * share;
    }
}

/// The area that two discs of these radii have in common, so far apart.
fn common(a: f32, b: f32, apart: f32) -> f32 {
    if apart >= a + b {
        return 0.0;
    }
    if apart <= (a - b).abs() {
        return PI * a.min(b).powi(2);
    }
    let part = |r: f32, s: f32| {
        let c = ((apart * apart + r * r - s * s) / (2.0 * apart * r)).clamp(-1.0, 1.0);
        r * r * (c.acos() - c * (1.0 - c * c).sqrt())
    };
    part(a, b) + part(b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discs_overlap() {
        assert_eq!((common(3.0, 1.0, 4.0), common(3.0, 1.0, 1.0)), (0.0, PI));
        // By counting points.
        for (a, b, apart) in [(3.0f32, 1.0f32, 3.0f32), (2.0, 2.0, 1.0), (1.0, 4.0, 3.5)] {
            let n = 1000;
            let at = |i: i32| (i as f32 + 0.5) / n as f32 * a;
            let inside = (-n..n).flat_map(|i| (-n..n).map(move |j| (i, j)));
            let hits = inside.filter(|&(i, j)| at(i).hypot(at(j)) < a && (at(i) - apart).hypot(at(j)) < b).count();
            let should = hits as f32 * (a / n as f32).powi(2);
            assert!((common(a, b, apart) / should - 1.0).abs() < 0.01, "{a} {b} {apart}");
        }
    }
}
