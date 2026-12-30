//! Where lettering reads best over the pictures of a shot.
//!
//! A designer hangs a title where little goes on behind it, and prints it dark
//! on a pale sky. The small pictures on which a shot is metered tell both.

use crate::{develop, Exposure};
use em_base::{v3, V3};
use em_render::Frame;
use em_scene::{Look, Title};

/// Lightness of a few small pictures along a shot, as code values.
#[derive(Default)]
pub struct Page {
    w: usize,
    h: usize,
    pictures: Vec<Vec<f32>>,
}

/// Soft black of printing ink.
const INK: V3 = v3(0.022, 0.020, 0.019);
/// Heights to try, up to so far from the middle: -1 is the bottom of the
/// picture and 1 its top.
const TRIES: i32 = 12;
const FAR: f32 = 0.7;
/// Room looked at around the letters, in picture heights.
const AROUND: f32 = 0.05;
/// What counts as much as a title at the edge of what is tried rather than in
/// the middle: so much spread of the lightness behind it, or so much of it too
/// close to that of the letters.
const BUSY: f32 = 0.10;
const FAINT: f32 = 0.12;
/// Lightness up to which white letters stand out by themselves, and from which
/// on dark ones do.
const DIM: f32 = 0.55;
const PALE: f32 = 0.62;

impl Page {
    /// `shown` tells what somebody sees of a frame.
    pub fn new(frames: &[Frame], shown: fn(&Frame) -> Vec<V3>, exposure: &Exposure, look: &Look) -> Page {
        let light = |f: &Frame| develop(shown(f), f.w, f.h, exposure, &f.camera, look, 0).iter().map(|p| p.luma()).collect();
        let (w, h) = frames.first().map_or((0, 0), |f| (f.w, f.h));
        Page { w, h, pictures: frames.iter().map(light).collect() }
    }

    /// Hang a title that may hang anywhere where the pictures are calm behind
    /// it, and make it dark if they are pale there and nobody chose a colour.
    pub fn settle(&self, t: &mut Title) {
        if self.pictures.is_empty() || t.outlines.is_empty() || !t.is_free() {
            return;
        }
        let tries = if t.free.place { -TRIES..=TRIES } else { 0..=0 };
        let height = |k: i32| if t.free.place { FAR * k as f32 / TRIES as f32 } else { t.anchor[1] };
        let tones: &[bool] = if t.free.tone { &[false, true] } else { &[t.color.luma() < 0.2] };
        let all = tries.flat_map(|k| tones.iter().map(move |dark| (height(k), *dark)));
        let cost = |(up, dark): (f32, bool)| {
            let far = if t.free.place { (up / FAR).abs() } else { 0.0 };
            far + self.trouble(t, up, dark)
        };
        let (up, dark) = all.min_by(|a, b| cost(*a).total_cmp(&cost(*b))).expect("there is a height to try");
        t.anchor[1] = up;
        if t.free.tone && dark {
            t.color = INK;
        }
    }

    /// How badly dark or white letters read with their anchor `up` there, in
    /// the picture where that is worst.
    fn trouble(&self, t: &Title, up: f32, dark: bool) -> f32 {
        let (w, h) = (self.w as f32, self.h as f32);
        let at = [0.5 * (1.0 + t.anchor[0]) * w, 0.5 * (1.0 - up) * h];
        let points = || t.outlines.iter().flatten().map(|p| [at[0] + p[0] * h, at[1] - p[1] * h]);
        let span = |k: usize, n: usize| {
            let (lo, hi) = points().fold((f32::MAX, f32::MIN), |e, p| (e.0.min(p[k]), e.1.max(p[k])));
            (lo - AROUND * h).clamp(0.0, n as f32 - 1.0) as usize..(hi + AROUND * h).clamp(1.0, n as f32) as usize
        };
        let (across, down) = (span(0, self.w), span(1, self.h));
        let trouble = |light: &Vec<f32>| {
            let behind = || down.clone().flat_map(|y| light[y * self.w..][across.clone()].iter().copied());
            let n = behind().count().max(1) as f32;
            let mean = behind().sum::<f32>() / n;
            let spread = (behind().map(|v| (v - mean).powi(2)).sum::<f32>() / n).sqrt();
            let faint = if dark { PALE - mean } else { mean - DIM };
            spread / BUSY + faint.max(0.0) / FAINT
        };
        self.pictures.iter().map(trouble).fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_scene::Free;

    const W: usize = 96;
    const H: usize = 54;

    /// A page with one picture of `light` at places from 0 to 1, y down.
    fn page(light: impl Fn(f32, f32) -> f32) -> Page {
        let at = |i: usize| light((i % W) as f32 / W as f32, (i / W) as f32 / H as f32);
        Page { w: W, h: H, pictures: vec![(0..W * H).map(at).collect()] }
    }

    fn title(free: Free) -> Title {
        let letters = vec![vec![[-0.3, -0.03], [0.3, -0.03], [0.3, 0.03], [-0.3, 0.03]]];
        Title { outlines: letters, color: V3::ONE, opacity: 1.0, free, ..Title::default() }
    }

    fn settled(p: &Page, free: Free) -> Title {
        let mut t = title(free);
        p.settle(&mut t);
        t
    }

    #[test]
    fn a_title_leaves_the_horizon_for_the_calm_sky() {
        let anywhere = Free { place: true, tone: true };
        // A pale sky over a dark, glittering sea.
        let sea = page(|x, y| if y < 0.5 { 0.8 } else { 0.3 + 0.2 * (x * 90.0).sin() });
        let t = settled(&sea, anywhere);
        assert!(t.anchor[1] > 0.15 && t.anchor[1] < 0.6 && t.color.luma() < 0.1, "{:?} {:?}", t.anchor, t.color);
        // At dusk there is nothing to flee from but the horizon.
        let dusk = page(|_, y| if y < 0.5 { 0.3 } else { 0.05 });
        let t = settled(&dusk, anywhere);
        assert!(t.anchor[1].abs() > 0.1 && t.color == V3::ONE, "{:?} {:?}", t.anchor, t.color);
        assert_eq!(settled(&page(|_, _| 0.2), anywhere).anchor, [0.0, 0.0]);
    }

    #[test]
    fn what_the_author_chose_stays() {
        let pale = page(|_, y| if y < 0.5 { 0.8 } else { 0.2 });
        let t = settled(&pale, Free::default());
        assert_eq!((t.anchor, t.color), ([0.0, 0.0], V3::ONE));
        let t = settled(&pale, Free { place: true, tone: false });
        assert!(t.anchor[1] < 0.0 && t.color == V3::ONE, "white goes where it is dark: {:?}", t.anchor);
        assert_eq!(settled(&pale, Free { place: false, tone: true }).anchor, [0.0, 0.0]);
    }
}
