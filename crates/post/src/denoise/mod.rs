//! Noise filtering, from a window of traced frames to one clean picture.
//!
//! Every frame is made ready once (`plate`): fireflies are brought down
//! (`outlier`) and light is divided by the reflectance that patterns it, so
//! that texture never enters the filter. The frames of a window are averaged
//! along the `motion` as far as they agree (`merge`), the guides are cleaned
//! by comparison with themselves (`nlm`), and the noise that is left in the
//! light is taken out by local regression on the guides (`fit`), at several
//! sizes of the picture. The sun in smooth surfaces is left as it is by then:
//! samples know it well, and a glint looks like nothing else but noise. In the
//! end noise goes that is finer than anything can
//! be which is out of `focus`.
//!
//! If there is less than one path for each pixel, only some have light from the
//! surfaces. It counts by its samples in every step and stays at the pixel where
//! it was found: those of several frames fill the picture, and light that was
//! shared out before would have lost its finest detail.

mod chance;
mod fit;
mod focus;
mod merge;
mod motion;
mod nlm;
mod outlier;
mod plane;
mod plate;
mod regions;
mod signal;
mod tile;

use em_base::V3;
use em_render::{Frame, Part};
use fit::Kind;
use plate::{under, Guide};
use std::iter::once;

pub use plate::Plate;

/// Frames before and after that help to clean one.
pub const REACH: usize = 4;

/// Clean radiance of a frame by itself.
pub fn still(f: &Frame) -> Vec<V3> {
    denoise(&[Plate::new(f)], 0)
}

/// Clean radiance of frame `mid` of a window of consecutive frames.
pub fn denoise(window: &[Plate], mid: usize) -> Vec<V3> {
    let here = &window[mid];
    assert!(window.iter().all(|p| (p.w, p.h) == (here.w, here.h)), "frames of one film are of one size");
    let merge::Merged { air, shine, lit, guides } = merge::merge(window, mid);
    let guides: Vec<_> = guides.iter().map(|g| nlm::filter(g, 0.8, 2)).collect();
    let [body, gloss, normal, depth] = [Guide::Body, Guide::Gloss, Guide::Normal, Guide::Depth].map(|g| &guides[g as usize]);
    // How bright a reflectance is tells a fit as much as its colour does.
    let bright = [body.grey(), gloss.grey()];
    let told: Vec<_> = bright.iter().chain(&normal.c).chain(&depth.c).collect();
    // Now the samples of all frames tell what luck has to do with their light.
    let lit = Part::LIT.into_iter().zip(lit).zip([body, gloss]).map(|((part, all), there)| {
        let (light, met) = all.mean.c.split_at(3);
        Kind::new(part, chance::even(light, met, &all.weight, &there.c), &all.weight)
    });
    let light: Vec<Kind> = once(Kind::new(Part::Air, air.mean, &air.weight)).chain(lit).collect();
    let blur = focus::nearby(&here.blur);
    let clean = fit::fit(&light, &told, &blur);
    let sum = |i: usize| {
        let (body, gloss) = (body.pixel(i), gloss.pixel(i));
        light.iter().zip(&clean).fold(shine.mean.pixel(i), |s, (k, c)| s + plane::pixel(c, i) * under(k.part, body, gloss))
    };
    let clean = focus::soften(plane::all(here.w, here.h, sum), &blur);
    here.overlay.iter().zip(clean).map(|(o, c)| o.over(c)).collect()
}
