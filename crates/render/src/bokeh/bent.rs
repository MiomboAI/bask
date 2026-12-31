//! Light that bends around what stands before a lamp.
//!
//! The edge of a twig close to the lens does not cut a disc as a knife would. Light bends there as it
//! does at the edge of the iris (see `rings` of the lens): it reaches into the shadow, and beside that
//! it is brighter than it would be without a twig, by a third at the most. A step from a fifth to four
//! fifths of the light is .74 units of Fresnel's integrals wide, and the bright fringe is 1.22 units
//! from the edge. The disc is a picture of the pupil, and there such a unit is
//!
//!   the root of  w / 2 * L^2 |a - F| / (|L - F| (L - a))
//!
//! for light of the wavelength w from a lamp at the distance L, where the lens is focused at F and the
//! twig stands at a. Right before the lens that is the unit of the iris; where the lens is focused it is
//! nothing, and edges are sharp. The edge of a twig 2.4 m before an opening of 22 mm, focused at .8 m,
//! is blurred over 5 % of the radius for a lamp 10 m away.
//!
//! What gets past the twigs is known for every pixel (`hidden`). A wave that is there where a line
//! gets by and is not there where it does not, blurred by Fresnel's kernel across and then down, is the
//! wave on the film, and its square is the light. The lamp is no point: each of its points has a
//! shadow of its own, a little aside, and the more of that there is the less is left of the fringe.

use super::spot::Spot;
use crate::lens::Lens;
use crate::matter::Goal;
use crate::prepare::Prepared;
use em_base::V3;
use std::f32::consts::{FRAC_PI_2, PI};

/// Lines from the lens to a lamp that find out how far away is what stands between them: so many
/// that they do not miss a needle in one picture of a film and find it in the next.
const PROBES: usize = 512;
/// All in a disc bends alike, as what is there on the whole from an eighth to three eighths of all
/// that they find, by how much it would bend. So what is close to the focus stays sharp even where
/// something else before the lamp is not, and nothing jumps when a twig comes into its light.
const EIGHTHS: std::ops::RangeInclusive<usize> = 1..=3;
/// The kernel fades from so many units on and is gone at the second number. By then the rings of
/// different colours lie over each other.
const FADES: [f32; 2] = [1.6, 3.2];
/// Shadows that bend by less than the first, pixels, are left as they are, and from the second on
/// they bend as they should.
const FINE: [f32; 2] = [0.6, 1.2];
/// The image of a lamp so many units in radius leaves nothing of the fringe that could be seen.
const WIDE: f32 = 3.0;
/// Wavelengths of the three colours over that of green light, as a root.
const COLOURS: [f32; 3] = [1.067, 1.0, 0.928];

/// How shadows in the disc of one lamp bend.
#[derive(Debug)]
pub(super) struct Bend {
    /// A unit of Fresnel's integrals, pixels, and the radius of the lamp's own image there.
    unit: f32,
    soft: f32,
}

impl Bend {
    /// In the disc of a lamp as pixels of this size show it, if something solid is in its way.
    pub fn of(spot: &Spot, r: &Prepared, pixel: f32) -> Option<Bend> {
        // What moves far smears its edges, and is there once for every instant.
        if !matches!(spot.goal, Goal::Lamp(_)) || spot.when.turn.is_none() {
            return None;
        }
        let mut nearer = spot.nearer(r, PROBES);
        nearer.sort_by(f32::total_cmp);
        let nearer = nearer.get(nearer.len() * EIGHTHS.start() / 8..=nearer.len() * EIGHTHS.end() / 8)?;
        let nearer = nearer.iter().sum::<f32>() / nearer.len() as f32;
        let (radius, own) = spot.radii(pixel);
        let unit = Lens::new(&r.scene.camera).unit(radius * pixel) * radius * nearer.sqrt();
        let soft = own * nearer;
        (unit > FINE[0] && soft < WIDE * unit).then_some(Bend { unit, soft })
    }

    /// Let the light in these rows, each from some column on, bend. Where there is less than none
    /// nobody has asked.
    pub fn light(&self, rows: &mut [(usize, Vec<V3>)]) {
        let asked = || rows.iter().flat_map(|(_, line)| line).filter(|v| v.y >= 0.0).map(|v| v.y);
        if asked().fold(0.0, f32::max) - asked().fold(1.0, f32::min) < 0.5 {
            return;
        }
        let from = rows.iter().filter(|(_, line)| !line.is_empty()).map(|(from, _)| *from).min().unwrap_or(0);
        let wide = rows.iter().map(|(from, line)| from + line.len()).max().unwrap_or(0) - from;
        // The wave of one point of the lamp, as far as the whole of it tells: that is cut where the
        // light of the lamp is halved.
        let steep = (FRAC_PI_2 * self.soft).max(1.0);
        let mut wave = Plane::new(wide, rows.len());
        let mut above = vec![1.0; wide];
        for ((first, line), out) in rows.iter().zip(wave.0.chunks_exact_mut(wide)) {
            let mut last = None;
            for (x, out) in out.iter_mut().enumerate() {
                let here = (x + from).checked_sub(*first).and_then(|x| line.get(x)).filter(|v| v.y >= 0.0);
                last = here.map(|v| ((v.y - 0.5) * steep + 0.5).clamp(0.0, 1.0)).or(last);
                *out = last.unwrap_or(above[x]);
            }
            above.copy_from_slice(out);
        }
        // Where half of the light gets by everywhere, as through needles too fine to be told apart,
        // there is no edge.
        let even = wave.even();
        let fade = ((self.unit - FINE[0]) / (FINE[1] - FINE[0])).min(1.0);
        for (c, finer) in COLOURS.into_iter().enumerate() {
            let kernel = kernel(self.unit * finer);
            let mut more = wave.square(&kernel);
            for ((more, wave), even) in more.0.iter_mut().zip(&wave.0).zip(&even) {
                *more = (*more - wave + even) * fade;
            }
            let more = more.blurred(self.soft);
            for ((first, line), more) in rows.iter_mut().zip(more.0.chunks_exact(wide)) {
                // A row that shows nothing of the lamp has no columns and begins anywhere.
                for (v, more) in line.iter_mut().zip(&more[first.saturating_sub(from)..]).filter(|(v, _)| v.y >= 0.0) {
                    let bent = (v.to_array()[c] + more).max(0.0);
                    match c {
                        0 => v.x = bent,
                        1 => v.y = bent,
                        _ => v.z = bent,
                    }
                }
            }
        }
    }
}

/// Fresnel's kernel along a line for pixels of which `unit` make one of its units, from as far as it
/// goes on one side to as far on the other: what each pixel adds to the wave, two numbers.
fn kernel(unit: f32) -> Vec<(f32, f32)> {
    const PARTS: usize = 16;
    let far = (FADES[1] * unit).ceil() as isize;
    let one = |x: isize| {
        let part = |i: usize| {
            let v = (x as f32 + (i as f32 + 0.5) / PARTS as f32 - 0.5) / unit;
            let left = ((FADES[1] - v.abs()) / (FADES[1] - FADES[0])).clamp(0.0, 1.0);
            let (sin, cos) = (FRAC_PI_2 * v * v).sin_cos();
            let left = left * left * (3.0 - 2.0 * left);
            (cos * left, sin * left)
        };
        (0..PARTS).map(part).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1))
    };
    let all: Vec<(f32, f32)> = (-far..=far).map(one).collect();
    // All of them together leave light as it is where nothing is in the way.
    let (re, im) = all.iter().fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    let whole = re * re + im * im;
    all.into_iter().map(|(a, b)| ((a * re + b * im) / whole, (b * re - a * im) / whole)).collect()
}

/// A number for every pixel of some rows, all of the same length. Beyond its rim it goes on as it ends.
struct Plane(Vec<f32>, usize);

impl Plane {
    fn new(wide: usize, high: usize) -> Plane {
        Plane(vec![0.0; wide * high], wide)
    }

    /// Add to `out` what the pixels of its rows, `off` further on, have times `k`.
    fn across(&self, off: isize, k: f32, out: &mut Plane) {
        let (wide, near) = (self.1, off.unsigned_abs().min(self.1));
        for (from, to) in self.0.chunks_exact(wide).zip(out.0.chunks_exact_mut(wide)) {
            let (from, to, ends, end) = match off < 0 {
                true => {
                    let (ends, to) = to.split_at_mut(near);
                    (&from[..wide - near], to, ends, from[0])
                }
                false => {
                    let (to, ends) = to.split_at_mut(wide - near);
                    (&from[near..], to, ends, from[wide - 1])
                }
            };
            to.iter_mut().zip(from).for_each(|(to, from)| *to += from * k);
            ends.iter_mut().for_each(|to| *to += end * k);
        }
    }

    /// The same for the rows so many further down.
    fn down(&self, off: isize, k: f32, out: &mut Plane) {
        let (wide, last) = (self.1, self.0.len() / self.1 - 1);
        for (y, to) in out.0.chunks_exact_mut(wide).enumerate() {
            let from = y.saturating_add_signed(off).min(last) * wide;
            to.iter_mut().zip(&self.0[from..][..wide]).for_each(|(to, from)| *to += from * k);
        }
    }

    /// The light of a wave like this once it has come through a `kernel` across and down.
    fn square(&self, kernel: &[(f32, f32)]) -> Plane {
        let (wide, high) = (self.1, self.0.len() / self.1);
        let off = |i: usize| i as isize - (kernel.len() / 2) as isize;
        let [mut re, mut im, mut across_re, mut across_im] = [0; 4].map(|_| Plane::new(wide, high));
        for (i, (a, b)) in kernel.iter().enumerate() {
            self.across(off(i), *a, &mut across_re);
            self.across(off(i), *b, &mut across_im);
        }
        for (i, (a, b)) in kernel.iter().enumerate() {
            across_re.down(off(i), *a, &mut re);
            across_im.down(off(i), -b, &mut re);
            across_re.down(off(i), *b, &mut im);
            across_im.down(off(i), *a, &mut im);
        }
        re.0.iter_mut().zip(&im.0).for_each(|(a, b)| *a = *a * *a + b * b);
        re
    }

    /// Blurred by the image of a round lamp of that radius, pixels.
    fn blurred(self, radius: f32) -> Plane {
        if radius < 0.3 {
            return self;
        }
        // The share of a round face on one side of a line that is so far from its middle.
        let aside = |x: f32| {
            let c = (x / radius).clamp(-1.0, 1.0);
            0.5 + (c * (1.0 - c * c).sqrt() + c.asin()) / PI
        };
        let far = (radius + 0.5) as isize;
        let (wide, high) = (self.1, self.0.len() / self.1);
        let [mut across, mut out] = [0; 2].map(|_| Plane::new(wide, high));
        let share = |x: isize| aside(x as f32 + 0.5) - aside(x as f32 - 0.5);
        (-far..=far).for_each(|x| self.across(x, share(x), &mut across));
        (-far..=far).for_each(|y| across.down(y, share(y), &mut out));
        out
    }

    /// How much less light a wave has than its strength says, where that is about the same all around.
    fn even(&self) -> Vec<f32> {
        let (wide, high) = (self.1, self.0.len() / self.1);
        let one = |i: usize| {
            let (x, y, here) = (i % wide, i / wide, self.0[i]);
            if here == 0.0 || here == 1.0 {
                return 0.0;
            }
            let near = [i - (x > 0) as usize, i + (x + 1 < wide) as usize, i - wide * (y > 0) as usize, i + wide * (y + 1 < high) as usize].map(|i| self.0[i]);
            let range = near.iter().fold(here, |a, b| a.max(*b)) - near.iter().fold(here, |a, b| a.min(*b));
            (here - here * here) * (1.0 - 2.0 * range).max(0.0)
        };
        (0..self.0.len()).map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Light in a row across the edge of something that ends at column 100.
    fn beside_an_edge(bend: Bend) -> Vec<V3> {
        let one = |x: usize| V3::splat(if x < 100 { 0.0 } else { 1.0 });
        let mut rows: Vec<(usize, Vec<V3>)> = (0..90).map(|_| (7, (0..200).map(one).collect())).collect();
        rows.push((0, vec![]));
        bend.light(&mut rows);
        rows.swap_remove(45).1
    }

    /// Beside a straight edge light is what Fresnel's integrals say: a quarter at the edge itself,
    /// from a fifth to four fifths of it within .74 units, and most of it, 1.37, 1.22 units away.
    #[test]
    fn an_edge_has_the_shadow_that_fresnel_found() {
        for unit in [4.0f32, 8.0, 12.0] {
            let line = beside_an_edge(Bend { unit, soft: 0.0 });
            // The edge is between two pixels.
            let at = |v: f32| {
                let x = 99.5 + v * unit;
                line[x as usize].y * (1.0 - x.fract()) + line[x as usize + 1].y * x.fract()
            };
            let place = |want: f32| (0..400).map(|i| i as f32 * 0.01 - 2.0).find(|v| at(*v) > want).unwrap();
            let (peak, far) = (0..300).map(|i| i as f32 * 0.01).map(|v| (at(v), v)).fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a });
            assert!((at(0.0) - 0.25).abs() < 0.02 && (place(0.8) - place(0.2) - 0.74).abs() < 0.05, "{unit}: {} {}", at(0.0), place(0.8) - place(0.2));
            assert!((peak - 1.37).abs() < 0.05 && (far - 1.22).abs() < 0.12, "{unit}: {peak} at {far}");
            assert!(at(-4.0) < 0.01 && (at(5.0) - 1.0).abs() < 0.02, "{unit}: {} {}", at(-4.0), at(5.0));
        }
    }

    /// No light is lost to it, and a wide lamp has next to nothing of the fringe.
    #[test]
    fn a_wide_lamp_has_a_pale_fringe() {
        let most = |soft: f32| beside_an_edge(Bend { unit: 6.0, soft }).iter().map(|v| v.y).fold(0.0, f32::max);
        // As the rims of discs have it: see `rings`.
        for (soft, want) in [(0.0, 1.37), (0.54, 1.21), (1.0, 1.09), (2.0, 1.03)] {
            assert!((most(soft * 6.0) - want).abs() < 0.03, "{soft}: {} for {want}", most(soft * 6.0));
        }
        let sum = beside_an_edge(Bend { unit: 6.0, soft: 0.0 }).iter().map(|v| v.y).sum::<f32>();
        assert!((sum - 100.0).abs() < 1.0, "{sum}");
    }

    /// Where every place sees half of the lamp nothing changes.
    #[test]
    fn what_has_no_edge_stays_as_it_is() {
        let of = |x: usize| if x < 60 { 0.5 } else { 0.5 + 0.004 * (x - 60) as f32 };
        let mut rows: Vec<(usize, Vec<V3>)> = (0..90).map(|_| (0, (0..180).map(|x| V3::splat(of(x))).collect())).collect();
        rows[80].1[170] = V3::ZERO;
        Bend { unit: 5.0, soft: 0.5 }.light(&mut rows);
        assert!((10..150).all(|x| (rows[40].1[x].y - of(x)).abs() < 0.02), "{:?}", rows[40].1);
    }
}
