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
//! Where a lamp goes on or out, the frames on the other side of that moment do not
//! help (`switch`).
//!
//! What rushes by has been taken by itself, and no other frame shows the same.
//! It is cleaned along its way (`rush`) and laid over the rest.
//!
//! If there is less than one path for each pixel, only some have light from the
//! surfaces. It counts by its samples in every step and stays at the pixel where
//! it was found: those of several frames fill the picture, and light that was
//! shared out before would have lost its finest detail.

mod chance;
mod fit;
mod focus;
mod kept;
mod merge;
mod motion;
mod nlm;
mod outlier;
mod plane;
mod plate;
mod regions;
mod rush;
mod sieve;
mod signal;
mod switch;
mod tile;

use em_base::{Fx8, V3};
use em_render::{Frame, Overlay, Part};
use fit::Kind;
use focus::Far;
use plane::Plane;
use plate::{under, Guide};
use signal::Signal;
use std::iter::once;

pub use plate::Plate;
pub use sieve::Sieve;

/// Frames before and after that help to clean one.
pub const REACH: usize = 4;

/// Clean radiance of a frame by itself.
pub fn still(f: &Frame) -> Vec<V3> {
    alone(Plate::laid(f))
}

/// The same, where nobody needs the frame any more.
pub fn last(f: Frame) -> Vec<V3> {
    let plate = Plate::laid(&f);
    drop(f);
    alone(plate)
}

fn alone(mut p: Plate<Plane>) -> Vec<V3> {
    let (blur, overlay) = (std::mem::take(&mut p.blur), std::mem::take(&mut p.overlay));
    clean(merge::alone(p), &blur, &overlay)
}

/// Clean radiance of frame `mid` of a window of consecutive frames.
pub fn denoise(window: &[Plate], mid: usize) -> Vec<V3> {
    let here = &window[mid];
    let alike = switch::around(window, mid);
    assert!(window.iter().all(|p| (p.w, p.h) == (here.w, here.h)), "frames of one film are of one size");
    clean(merge::merge(&window[alike.clone()], mid - alike.start), &here.blur.plane(), &here.overlay)
}

/// Clean radiance from all that is known of a frame, with what rushes by laid
/// over it.
fn clean(merged: merge::Merged, blur: &Plane, over: &[Overlay]) -> Vec<V3> {
    let far = Far::of(blur);
    let guides = nlm::filter(&merged.guides, 0.8, 2);
    let guides = match &far {
        Some(f) => f.guides(&merged.guides, guides),
        None => guides,
    };
    let clean = light(merged, &guides, blur, far.as_ref());
    if over.is_empty() { clean } else { over.iter().zip(clean).map(|(o, c)| o.over(c)).collect() }
}

/// Clean radiance from what the samples of a picture have found together, if
/// the `guides` are clean, and the radius of the smallest blur disc in every
/// pixel. Some of it may be `far` out of focus.
fn light(merged: merge::Merged, guides: &[Signal], blur: &Plane, far: Option<&Far>) -> Vec<V3> {
    let merge::Merged { air, shine, lit, .. } = merged;
    let [body, gloss, normal, depth] = [Guide::Body, Guide::Gloss, Guide::Normal, Guide::Depth].map(|g| &guides[g as usize]);
    // How bright a reflectance is tells a fit as much as its colour does.
    let bright = [body.grey(), gloss.grey()];
    let told: Vec<_> = bright.iter().chain(&normal.c).chain(&depth.c).collect();
    // Now the samples of all frames tell what luck has to do with their light.
    let lit = Part::LIT.into_iter().zip(lit).zip([body, gloss]).map(|((part, all), there)| {
        let (light, met) = all.mean.c.split_at(3);
        let (square, met) = met.split_last().expect("seven channels");
        let [apart] = plane::eights(all.weight.w, all.weight.h, |x, y| [light.iter().fold(square.load(x, y), |s, c| s - c.load(x, y).sq()).max(Fx8::zero())]);
        Kind::new(part, chance::even(light, met, &apart, &all.weight, &there.c, far), &all.weight)
    });
    let light: Vec<Kind> = once(Kind::new(Part::Air, air.mean, &air.weight)).chain(lit).collect();
    let blur = focus::nearby(blur);
    let clean = fit::fit(&light, &told, &blur);
    let base = |i: usize| {
        let (body, gloss) = (body.pixel(i), gloss.pixel(i));
        light.iter().zip(&clean).fold(V3::ZERO, |s, (k, c)| s + plane::pixel(c, i) * under(k.part, body, gloss))
    };
    // Soften out-of-focus background noise without blurring crisp individual
    // sun-glint bokeh discs already laid down in `shine`.
    let mut out = focus::soften(plane::all(blur.w, blur.h, base), &blur);
    for (i, px) in out.iter_mut().enumerate() {
        *px += shine.mean.pixel(i);
    }
    out
}
