//! Noise filtering, from a window of traced frames to one clean picture.
//!
//! Every frame is made ready once (`plate`): fireflies are brought down
//! (`outlier`) and light is divided by the reflectance that patterns it, so
//! that texture never enters the filter. The frames of a window are averaged
//! along the `motion` as far as they agree (`merge`), the guides are cleaned
//! by comparison with themselves (`nlm`), and the noise that is left in the
//! light is taken out by local regression on the guides (`fit`), at several
//! sizes of the picture. Where a square of pixels shares its paths, light from
//! surfaces is a smaller picture (`lit`) until it is clean, and then the guides
//! tell how it goes on between the squares (`enlarge`).

mod chance;
mod enlarge;
mod fit;
mod lit;
mod merge;
mod motion;
mod nlm;
mod outlier;
mod plane;
mod plate;
mod signal;
mod tile;

use em_base::V3;
use em_render::{Frame, Part};
use plate::{under, Guide};

pub use plate::Plate;

/// Frames before and after that help to clean one.
pub const REACH: usize = 4;

/// Clean radiance of a frame by itself.
pub fn still(f: &Frame) -> Vec<V3> {
    denoise(&[Plate::new(f)], 0)
}

/// Clean radiance of frame `mid` of a window of consecutive frames.
pub fn denoise(window: &[Plate], mid: usize) -> Vec<V3> {
    let whole = merge::merge(window, mid, 0);
    let guides = whole.guides.each_ref().map(|g| nlm::filter(g, 0.8, 2));
    let (body, gloss) = (&guides[Guide::Body as usize], &guides[Guide::Gloss as usize]);
    // How bright a reflectance is tells a fit as much as its colour does.
    let told = [body.grey(), gloss.grey()];
    let shape = [Guide::Normal, Guide::Depth].iter().flat_map(|g| &guides[*g as usize].c);
    let told: Vec<_> = told.iter().chain(shape).collect();
    let mut light = fit::fit(window[mid].layers[0].kinds, &whole.light, &told);
    if let Some(from) = window[mid].layers.get(1) {
        let small = told.iter().map(|g| g.half()).collect::<Vec<_>>();
        let small = small.iter().collect::<Vec<_>>();
        let clean = fit::fit(from.kinds, &merge::merge(window, mid, 1).light, &small);
        light.extend(clean.iter().map(|c| enlarge::enlarge(c, &small, &told)));
    }
    let shine = |part: Part, i: usize| plane::pixel(&light[part as usize], i) * under(part, body.pixel(i), gloss.pixel(i));
    let whole = |i: usize| Part::ALL.into_iter().fold(V3::ZERO, |s, part| s + shine(part, i));
    window[mid].overlay.iter().enumerate().map(|(i, o)| o.over(whole(i))).collect()
}
