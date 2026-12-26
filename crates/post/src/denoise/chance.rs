//! Takes the chance of where it came from out of the light. Out of focus, or
//! finer than a pixel, things share its few samples as luck will have it, and
//! the light changes with what these have met. But the reflectances they met
//! tell how it went: around every pixel light is about a straight line over
//! reflectance, and along this line it is moved to the reflectance that is
//! there by all accounts.

use super::plane::Plane;
use super::plate::DARK;
use super::signal::Signal;
use em_base::{par, Fx8, V3};
use std::array::from_fn;

/// How far around a pixel the line is fitted, and over how many pixels.
const NEAR: isize = 2;
const COUNT: f32 = ((2 * NEAR + 1) * (2 * NEAR + 1)) as f32;
/// As long as nothing speaks against it, light goes with reflectance in
/// proportion. It takes a line that explains so many times what chance would
/// to draw it away from there.
const PROOF: f32 = 16.0;
/// Spread of a reflectance, relative to its square, below which a line over it
/// says nothing.
const SPREAD: f32 = 0.01;
/// Share of the variance that stays, however much is explained.
const LEFT: f32 = 0.05;

/// Three channels in planes.
type Colour = [Plane; 3];

/// A reflectance by pixel, and the variance of what is said about it.
type Told<'a> = (&'a [V3], &'a (dyn Fn(usize) -> f32 + Sync));

/// Light of variance `var` whose samples have `met` a reflectance, divided by
/// the one that is `there` as far as all samples can tell.
pub fn even(w: usize, h: usize, (light, var): (&[V3], &[V3]), (met, noise): Told, (there, doubt): Told) -> Signal {
    let colour = |v: &[V3]| -> Colour { from_fn(|c| Plane::from_fn(w, h, |i| v[i][c])) };
    let known = known(&colour(there), &Plane::from_fn(w, h, doubt));
    let noise = Plane::from_fn(w, h, noise);
    let (light, var, met) = (colour(light), colour(var), colour(met));
    let [r, g, b, var] = fill(w, h, |x, y| {
        let lines: [Line; 3] = from_fn(|c| Line::new(&met[c], &light[c], x, y));
        // The variance of what was met is known for all channels together.
        let luck = noise.load(x, y) / (lines[0].spread + lines[1].spread + lines[2].spread + 1e-12);
        let mut out = [Fx8::zero(); 4];
        for (c, line) in lines.iter().enumerate() {
            let (known, v) = (known[c].load(x, y), var[c].load(x, y));
            let share = known.max(Fx8::splat(DARK)).recip();
            let moved = light[c].load(x, y) - line.slope * (met[c].load(x, y) - known);
            let left = (v - line.slope.sq() * line.spread * luck).max(v * LEFT);
            out[c] = moved.max(Fx8::zero()) * share;
            out[3] = share.sq().mul_add(left, out[3]);
        }
        out
    });
    Signal { c: vec![r, g, b], var: var.blur(1) }
}

/// A reflectance as all samples around a pixel tell it together. What differs
/// by more than their noise is a pattern, and stays: even a small part of what
/// lies across an edge would bring its light along.
fn known(there: &Colour, doubt: &Plane) -> Colour {
    fill(doubt.w, doubt.h, |x, y| {
        let (mut sum, mut squares, mut luck) = ([Fx8::zero(); 3], Fx8::zero(), Fx8::zero());
        for (x, y) in around(x, y) {
            for (s, p) in sum.iter_mut().zip(there) {
                let v = p.load(x, y);
                *s += v;
                squares = v.mul_add(v, squares);
            }
            luck += doubt.load(x, y);
        }
        let mean = sum.map(|s| s * (1.0 / COUNT));
        let spread = mean.iter().fold(squares * (1.0 / COUNT), |s, m| s - m.sq()).max(Fx8::splat(1e-12));
        let luck = luck * (1.0 / COUNT) / spread;
        let pattern = (Fx8::one() - luck * luck * luck).max(Fx8::zero());
        from_fn(|c| mean[c] + (there[c].load(x, y) - mean[c]) * pattern)
    })
}

/// How light goes with the reflectance `met` around eight pixels.
struct Line {
    slope: Fx8,
    /// Variance of the reflectance there.
    spread: Fx8,
}

impl Line {
    #[inline(always)]
    fn new(met: &Plane, light: &Plane, x: isize, y: isize) -> Line {
        let (mut u, mut l, mut uu, mut ul, mut ll) = (Fx8::zero(), Fx8::zero(), Fx8::zero(), Fx8::zero(), Fx8::zero());
        for (x, y) in around(x, y) {
            let (a, b) = (met.load(x, y), light.load(x, y));
            (u, l) = (u + a, l + b);
            (uu, ul, ll) = (a.mul_add(a, uu), a.mul_add(b, ul), b.mul_add(b, ll));
        }
        let mean = |v: Fx8| v * (1.0 / COUNT);
        let (u, l) = (mean(u), mean(l));
        let (spread, both, lights) = ((mean(uu) - u * u).max(Fx8::zero()), mean(ul) - u * l, mean(ll) - l * l);
        // In proportion, and what is off from there.
        let ratio = l / (u + 1e-6);
        let off = both - ratio * spread;
        let rest = (lights - ratio * (both + off)).max(Fx8::zero());
        let (explained, all) = (off * off, spread * rest);
        let chance = (all - explained).max(Fx8::zero()) * (PROOF / (COUNT - 2.0));
        let sure = (Fx8::one() - chance / (explained + 1e-20)).max(Fx8::zero());
        Line { slope: ratio + off * sure / (spread + u * u * SPREAD + 1e-9), spread }
    }
}

/// The square around a pixel.
#[inline(always)]
fn around(x: isize, y: isize) -> impl Iterator<Item = (isize, isize)> {
    (-NEAR..=NEAR).flat_map(move |dy| (-NEAR..=NEAR).map(move |dx| (x + dx, y + dy)))
}

/// Several planes computed together, eight pixels at a time.
fn fill<const N: usize>(w: usize, h: usize, f: impl Fn(isize, isize) -> [Fx8; N] + Sync) -> [Plane; N] {
    let len = w.next_multiple_of(8);
    let rows = par::map(h, |y| {
        let mut row = vec![0.0; N * len];
        for x in (0..w).step_by(8) {
            for (k, v) in f(x as isize, y as isize).into_iter().enumerate() {
                v.store(&mut row[k * len + x..][..8]);
            }
        }
        row
    });
    from_fn(|k| {
        let mut p = Plane::new(w, h);
        p.fill_rows(|y, row| row.copy_from_slice(&rows[y][k * len..][..w]));
        p.pad();
        p
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    const W: usize = 48;
    const H: usize = 32;
    /// Samples by pixel that bring light.
    const N: usize = 4;

    /// A pixel by its samples, `all` of which meet one of two surfaces of the
    /// reflectances `[a, b]`, and the first few of which bring light that
    /// `lamps` throw there. Returns the light that is left beside the true one,
    /// relative to that: its root mean square, and that of light divided by
    /// what its samples have met. Every pixel shows the first surface to a
    /// `share` of its own.
    fn error([a, b]: [f32; 2], lamps: [f32; 2], all: usize, share: impl Fn(usize) -> f32) -> [f32; 2] {
        let (mut light, mut var, mut met, mut there, mut noise) = (vec![], vec![], vec![], vec![], vec![]);
        for i in 0..W * H {
            let mut rng = Rng::new(i as u32 + 1);
            let first: Vec<bool> = (0..all).map(|_| rng.f() < share(i)).collect();
            let of = |[a, b]: [f32; 2], n: usize| {
                let v = first[..n].iter().map(|f| if *f { a } else { b });
                let mean = v.clone().sum::<f32>() / n as f32;
                (mean, v.map(|v| (v - mean).powi(2)).sum::<f32>() / (n * (n - 1)) as f32)
            };
            let ((l, v), m, (t, n)) = (of([a * lamps[0], b * lamps[1]], N), of([a, b], N).0, of([a, b], all));
            light.push(V3::splat(l));
            var.push(V3::splat(v));
            met.push(V3::splat(m));
            there.push(V3::splat(t));
            noise.push(3.0 * n);
        }
        let fewer = (all / N) as f32;
        let out = even(W, H, (&light, &var), (&met, &|i| noise[i] * fewer), (&there, &|i| noise[i]));
        let mix = |[a, b]: [f32; 2], i: usize| a * share(i) + b * (1.0 - share(i));
        // The filter multiplies light by the reflectance that is there.
        let rms = |v: &dyn Fn(usize) -> f32| {
            let off = |i: usize| (v(i) * mix([a, b], i) / mix([a * lamps[0], b * lamps[1]], i) - 1.0).powi(2);
            ((0..W * H).map(off).sum::<f32>() / (W * H) as f32).sqrt()
        };
        [rms(&|i| out.pixel(i).x), rms(&|i| light[i].x / met[i].x)]
    }

    /// Where a pale thing in the shade is out of focus before a dark wall in
    /// the light, pixels show the right mix of both, whatever they have met.
    #[test]
    fn soft_edges_do_not_show_what_samples_have_met() {
        let [now, before] = error([0.1, 0.4], [900.0, 60.0], N, |_| 0.6);
        assert!(before > 0.8 && now < 0.4, "off by {now}, and by {before} without");
    }

    /// Under even light nothing is to be explained.
    #[test]
    fn even_light_stays_even() {
        let [now, _] = error([0.1, 0.4], [200.0, 200.0], N, |_| 0.5);
        assert!(now < 1e-3, "off by {now}");
    }

    /// Leaves finer than a pixel, in the sun before a dark wood: every pixel
    /// has its own share of them, and many glances tell it better than the few
    /// paths that bring light.
    #[test]
    fn glances_tell_how_much_of_a_leaf_a_pixel_shows() {
        let share = |i: usize| Rng::new(i as u32 + 9000).f();
        let [few, many] = [N, 8 * N].map(|all| error([0.5, 0.05], [100.0, 10.0], all, share)[0]);
        assert!(many < 0.6 * few, "off by {many} with glances, by {few} without");
    }
}
