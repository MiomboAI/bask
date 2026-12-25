//! Exposure and white balance, set once per shot the way a careful
//! photographer does: read the light that falls on the subject, glance at
//! how bright the picture is, make sure the highlights hold, and leave dim
//! scenes dim and candle light golden.

use em_base::{color, V3};
use em_render::{Frame, Part};
use em_scene::Look;

/// What the camera is set to: a scale from cd/m^2 to scene-linear values in
/// which 0.18 is mid grey, and per-channel gains.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Exposure {
    pub scale: f32,
    pub balance: V3,
}

/// Pixels to a side of one reading: wide enough to average the noise out.
const PATCH: usize = 4;
/// Say of the light on the subject against that of the picture's brightness.
/// A meter in the hand would give the light all of it; opening up a little
/// for dark things and stopping down for pale ones looks more natural.
const INCIDENT: f32 = 0.72;
/// Stops above a neutral reading: pictures of things on tables, streets and
/// fields are printed a little brighter than the average suggests.
const PUSH: f32 = 0.35;
/// Illuminance below which pictures stay darker, lux, and by how many stops
/// per halving of the light.
const BRIGHT: f32 = 1000.0;
const DIMMING: f32 = 0.16;
/// Scene-linear value that the brightest few per cent of the picture should
/// stay under, and the stops that may be given up for it.
const CEILING: f32 = 3.0;
const YIELD: f32 = 1.2;
/// Albedo from which the light on a surface can be read off it.
const BLACK: f32 = 0.004;
/// Daylight in mired, the unit in which steps of colour temperature look
/// equal, and the share of the way from there that the eye adapts.
const DAY: f32 = 154.0;
const ADAPTED: f32 = 0.6;

/// What the meter sees in one direction.
struct Patch {
    /// Light coming from there.
    light: V3,
    /// Light a white card would send if it lay there.
    card: V3,
    /// Weight of the card's reading; zero for sky, glass, metal and lamps.
    trust: f32,
    /// How much of the subject this is: in focus and near the middle.
    subject: f32,
}

/// Meter the frames of a shot (any size, noise tolerated) and apply the
/// look's corrections.
pub fn meter(frames: &[Frame], look: &Look) -> Exposure {
    let patches: Vec<Vec<Patch>> = frames.iter().map(patches).collect();
    let scale = match look.ev100 {
        // Saturation-based speed: the scale puts 18% grey where a meter would.
        Some(ev) => 1.0 / (1.2 * 2f32.powf(ev)),
        None => {
            // The middle one: a lamp may pass close by in another.
            let mut scales: Vec<f32> = patches.iter().map(|p| automatic(p)).collect();
            scales.sort_by(f32::total_cmp);
            scales[scales.len() / 2]
        }
    };
    Exposure { scale, balance: balance(&patches, look) }
}

fn patches(f: &Frame) -> Vec<Patch> {
    let cam = &f.camera;
    let (eye, fwd) = (cam.xf[0].o, -cam.xf[0].z);
    let focus = cam.focus[0];
    // Blur disc at infinity as a share of the picture's width.
    let blur = cam.pupil() / (cam.half_width() * focus);
    let (nx, ny) = (f.w / PATCH, f.h / PATCH);
    let mut out = Vec::with_capacity(nx * ny);
    for i in 0..nx * ny {
        let (bx, by) = (i % nx, i / nx);
        let (mut body, mut gloss, mut light, mut albedo, mut sharp) = (V3::ZERO, V3::ZERO, V3::ZERO, V3::ZERO, 0.0);
        for j in 0..PATCH * PATCH {
            let p = (by * PATCH + j / PATCH) * f.w + bx * PATCH + j % PATCH;
            body += f.light[Part::Body as usize].mean(p);
            gloss += f.light[Part::Gloss as usize].mean(p);
            light += f.radiance(p);
            albedo += f.guides.body[p];
            let depth = (f.place(p) - eye).dot(fwd).max(1e-3);
            sharp += 1.0 / (1.0 + ((1.0 - focus / depth) * blur / 0.02).powi(2));
        }
        if !light.is_finite() {
            continue;
        }
        let n = (PATCH * PATCH) as f32;
        let (x, y) = ((bx as f32 + 0.5) / nx as f32 - 0.5, (by as f32 + 0.5) / ny as f32 - 0.5);
        // The light on even the blackest paint can be told from the little it
        // sends back; metal and glass have no body to tell it by.
        let card = body / albedo.max(V3::splat(1e-6));
        let solid = (albedo.luma() / n / BLACK).min(1.0);
        out.push(Patch {
            light: light / n,
            card,
            trust: solid * (body + gloss).luma() / light.luma().max(1e-9),
            subject: (-(x * x + y * y) * 5.0).exp() * (0.05 + sharp / n),
        });
    }
    out
}

fn automatic(patches: &[Patch]) -> f32 {
    let mut lum: Vec<f32> = patches.iter().map(|p| p.light.luma()).collect();
    lum.sort_by(f32::total_cmp);
    if lum.last().is_none_or(|l| *l <= 0.0) {
        return 1.0;
    }
    let at = |q: f32| lum[((lum.len() - 1) as f32 * q) as usize];
    // Trim both ends so that a lamp or a black corner does not decide.
    let (lo, hi) = (at(0.05).max(at(0.97) * 1e-4), at(0.97));
    let (mut seen, mut lit, mut trust, mut all) = (0.0, 0.0, 0.0, 0.0);
    for p in patches {
        seen += p.subject * p.light.luma().clamp(lo, hi).ln();
        lit += p.subject * p.trust * p.card.luma();
        trust += p.subject * p.trust;
        all += p.subject;
    }
    let seen = (seen / all).exp();
    // Without anything to hold a card to, assume things of middling grey.
    let card = if trust > 0.0 { lit / trust } else { seen / 0.25 };
    let say = INCIDENT * trust / all;
    let mut ev = -say * card.log2() - (1.0 - say) * (seen / 0.18).log2() + PUSH;
    ev -= DIMMING * (BRIGHT / (card * std::f32::consts::PI)).log2().clamp(0.0, 12.0);
    let over = (at(0.96) / CEILING).log2() + ev;
    if over > 0.0 {
        ev -= YIELD * (1.0 - (-over / YIELD).exp());
    }
    ev.exp2()
}

/// Gains that make part of the light's colour neutral.
fn balance(patches: &[Vec<Patch>], look: &Look) -> V3 {
    let neutral = if look.white > 0.0 {
        1e6 / look.white
    } else {
        let mut sum = V3::ZERO;
        for p in patches.iter().flatten() {
            // The light on the subject, or what shines back where no card
            // could tell.
            let (c, k) = if p.trust > 0.0 { (p.card, p.trust) } else { (p.light, 0.05) };
            sum += c * (p.subject * k);
        }
        let seen = if sum.luma() > 0.0 { mired(sum) } else { DAY };
        // Beyond tungsten lamps film and eye stop following.
        (DAY + ADAPTED * (seen - DAY)).min(265.0)
    } - 45.0 * look.warmth;
    let g = V3::ONE / (color::blackbody(1e6 / neutral.max(40.0)) / color::blackbody(1e6 / DAY)).max(V3::splat(0.02));
    g / g.luma()
}

/// Colour temperature in mired of the black body with the same ratio of red
/// to blue.
fn mired(c: V3) -> f32 {
    let want = c.x.max(1e-9) / c.z.max(1e-9);
    let (mut lo, mut hi) = (40.0, 600.0);
    for _ in 0..16 {
        let m = 0.5 * (lo + hi);
        let b = color::blackbody(1e6 / m);
        if b.x < want * b.z {
            lo = m;
        } else {
            hi = m;
        }
    }
    0.5 * (lo + hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall of one albedo under one light, all of it in focus.
    fn wall(albedo: f32, white: V3) -> Frame {
        let mut f = Frame::new(64, 36, 2);
        let eye = f.camera.xf[0].o;
        let p = eye - f.camera.xf[0].z * f.camera.focus[0];
        f.pos.fill(p);
        for i in 0..f.pos.len() {
            show(&mut f, i, albedo, white * albedo, V3::ZERO);
        }
        f
    }

    /// Paint one pixel.
    fn show(f: &mut Frame, i: usize, albedo: f32, body: V3, air: V3) {
        f.guides.body[i] = V3::splat(albedo);
        for (part, light) in [(Part::Body, body), (Part::Air, air)] {
            f.light[part as usize].half.iter_mut().for_each(|h| h[i] = light);
        }
    }

    fn grey(f: &Frame) -> f32 {
        let e = meter(std::slice::from_ref(f), &Look::default());
        e.scale * f.radiance(0).luma()
    }

    #[test]
    fn a_white_wall_prints_white_and_a_black_one_black() {
        let day = V3::splat(3000.0);
        let (white, mid, black) = (grey(&wall(0.8, day)), grey(&wall(0.2, day)), grey(&wall(0.03, day)));
        assert!(white > 0.5 && white < 1.2, "{white}");
        assert!(mid > 0.18 && mid < 0.3, "{mid}");
        assert!(black < 0.1 && black > 0.03, "{black}");
    }

    #[test]
    fn black_lacquer_stays_black_under_its_shine() {
        let day = V3::splat(3000.0);
        let mut f = wall(0.005, day);
        f.light[Part::Gloss as usize].half.iter_mut().for_each(|h| h.fill(day * 0.04));
        let e = meter(std::slice::from_ref(&f), &Look::default());
        assert!(e.scale * f.radiance(0).luma() < 0.12, "{}", e.scale * f.radiance(0).luma());
    }

    #[test]
    fn dim_scenes_stay_dim() {
        let level = |lux: f32| grey(&wall(0.2, V3::splat(lux / std::f32::consts::PI)));
        assert!((level(2000.0) / level(100_000.0) - 1.0).abs() < 1e-3);
        assert!((level(10.0) / level(2000.0)).log2() < -0.8);
        assert!((level(0.1) / level(2000.0)).log2() < -1.7);
    }

    #[test]
    fn a_lamp_in_frame_does_not_close_the_iris() {
        let mut f = wall(0.3, V3::splat(100.0));
        let before = grey(&f);
        for y in 0..5 {
            for x in 40..45 {
                show(&mut f, y * 64 + x, 0.0, V3::ZERO, V3::splat(1e6));
            }
        }
        let e = meter(std::slice::from_ref(&f), &Look::default());
        let after = e.scale * f.radiance(64 * 20).luma();
        assert!((after / before).log2().abs() < 0.2, "{before} -> {after}");
    }

    #[test]
    fn a_blinding_moment_does_not_darken_the_shot() {
        let calm = wall(0.3, V3::splat(100.0));
        let (blind, look) = (wall(0.3, V3::splat(1e5)), Look::default());
        let shot = meter(&[calm.clone(), blind, calm.clone()], &look);
        assert_eq!(shot.scale, meter(&[calm], &look).scale);
    }

    #[test]
    fn candle_light_stays_golden_and_daylight_neutral() {
        let print = |kelvin: f32| {
            let f = wall(0.5, color::blackbody(kelvin) * 100.0);
            let e = meter(std::slice::from_ref(&f), &Look::default());
            let c = f.radiance(0) * e.balance;
            c.x / c.z
        };
        let (candle, bulb, day) = (print(1900.0), print(2900.0), print(5600.0));
        assert!((0.95..1.15).contains(&day), "{day}");
        assert!(bulb > 1.5 && bulb < 2.6, "{bulb}");
        assert!(candle > 1.5 * bulb, "{candle}");
    }
}
