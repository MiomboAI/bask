//! Takes the chance of where it came from out of the light. Out of focus, or
//! finer than a pixel, things share its few samples as luck will have it, and
//! the light changes with what these have met. But the reflectances they met
//! tell how it went: around every pixel light is about a straight line over
//! reflectance, and along this line it is moved to the reflectance that is
//! there by all accounts.
//!
//! The pixels around also tell how far off the light of one may be: as far as
//! theirs is from the line. By itself it would have too few samples to know. But
//! where light is shaded, theirs differs even without any noise. How far the
//! samples of one pixel go apart knows nothing of shades, so that both are asked,
//! and the lower answer is nearer to the truth. That is deceived only where all
//! samples of a pixel had the same luck: so one that stands out alone has to show
//! more than its samples' word.

use super::plane::{eights, Plane};
use super::plate::DARK;
use super::signal::Signal;
use em_base::{Fx8, Mx8};
use std::array::from_fn;

/// How far around a pixel the line is fitted, and over how many pixels.
const NEAR: isize = 2;
const COUNT: f32 = ((2 * NEAR + 1) * (2 * NEAR + 1)) as f32;
/// As long as nothing speaks against it, light goes with reflectance in
/// proportion. It takes a line that explains so many times what chance would
/// to draw it away from there.
const PROOF: f32 = 4.0;
/// Spread of a reflectance, relative to its square, below which a line over it
/// says nothing.
const SPREAD: f32 = 0.01;
/// How much of its own distance from the line a pixel is unsure of: with a
/// spark in it, it knows less than those around.
const OWN: f32 = 0.5;
/// Of how many samples around a pixel that have others in their own the word is
/// worth half as much as that of the pixels: fewer may all have missed what is
/// rare.
const FEW: f32 = 8.0;
/// A pixel stands out if it is so many times as bright as all but one of those
/// next to it. That may be luck if it has fewer samples than this, one less
/// being as good as none, or if it is less than so many times the variance away
/// from the light around, squared: noise has a long tail.
const ALONE: f32 = 1.5;
const LUCKY: f32 = 4.0;
const FAR: f32 = 49.0;

/// Light whose samples have `met` a reflectance, divided by the one that is
/// `there`: three channels each. `count` says how many samples a pixel has, and
/// `apart` how far single ones are from their mean, squared. One without any
/// shows what those around it lead to expect, and is as unsure as a single
/// sample would be.
pub fn even(light: &[Plane], met: &[Plane], apart: &Plane, count: &Plane, there: &[Plane]) -> Signal {
    let [r, g, b, var] = eights(count.w, count.h, |x, y| {
        let mut out = [Fx8::zero(); 4];
        let n = count.load(x, y);
        let (mut shares, mut lights) = (Fx8::zero(), Fx8::splat(1e-20));
        // Variance by the pixels around, and as far as this one is off itself.
        let (mut near, mut own) = (Fx8::zero(), Fx8::zero());
        for c in 0..3 {
            let line = Line::new(&met[c], &light[c], count, x, y);
            let (l, m, there) = (light[c].load(x, y), met[c].load(x, y), there[c].load(x, y));
            let share = there.max(Fx8::splat(DARK)).recip();
            let moved = n.gt(Fx8::zero()).select(l - line.slope * (m - there), line.at(there));
            let off = (l - line.at(m)).sq() * n * OWN;
            out[c] = moved.max(Fx8::zero()) * share;
            near = share.sq().mul_add(line.left.max(off), near);
            own = share.sq().mul_add(off, own);
            // Noise has the colour of the light, by and large.
            let light = line.mid[1].sq();
            (shares, lights) = (share.sq().mul_add(light, shares), lights + light);
        }
        let inside = within(apart, count, x, y) * (shares / lights);
        let luck = (Fx8::splat(LUCKY) - n).clamp(0.0, 1.0);
        let luck = own.lt(inside * (OWN * FAR)).select(Fx8::one(), luck);
        let doubt = stands_out(light, x, y).select(own * luck, Fx8::zero());
        out[3] = near.min(inside).max(doubt);
        out
    });
    let var = var.blur(1).with(count, |v, n| if n > 0.0 { v / n } else { v });
    Signal { c: vec![r, g, b], var }
}

/// Which pixels are far brighter than all but one of those next to them?
#[inline(always)]
fn stands_out(light: &[Plane], x: isize, y: isize) -> Mx8 {
    let of = |x: isize, y: isize| light.iter().fold(Fx8::zero(), |s, p| s + p.load(x, y));
    let (mut top, mut next) = (Fx8::zero(), Fx8::zero());
    for (dx, dy) in (0..9).filter(|k| *k != 4).map(|k| (k % 3 - 1, k / 3 - 1)) {
        let v = of(x + dx, y + dy);
        next = next.max(top.min(v));
        top = top.max(v);
    }
    of(x, y).gt(next * ALONE)
}

/// Variance of the light of a single sample, by how far those of the pixels
/// around go `apart`, each from its own mean. Beyond all measure where hardly
/// any has more than one.
#[inline(always)]
fn within(apart: &Plane, count: &Plane, x: isize, y: isize) -> Fx8 {
    let of = |x: isize, y: isize| {
        let free = (count.load(x, y) - 1.0).max(Fx8::zero());
        (free.gt(Fx8::zero()).select((free + 1.0) * apart.load(x, y), Fx8::zero()), free)
    };
    let (sum, free) = around(x, y).map(|(x, y)| of(x, y)).fold((Fx8::zero(), Fx8::zero()), |a, b| (a.0 + b.0, a.1 + b.1));
    let (own, alone) = of(x, y);
    let own = own * alone.max(Fx8::one()).recip() * OWN;
    let per = free.max(Fx8::splat(1e-6)).recip();
    free.ge(Fx8::one()).select((sum * per).max(own) * (Fx8::one() + per * FEW), Fx8::splat(f32::MAX))
}

/// A reflectance as all samples around a pixel tell it together. What differs
/// by more than their noise, whose variance is `doubt`, is a pattern, and stays:
/// even a small part of what lies across an edge would bring its light along.
pub fn known(there: &[Plane], doubt: &Plane) -> [Plane; 3] {
    eights(doubt.w, doubt.h, |x, y| {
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

/// How light goes with the reflectance `met` around eight pixels, by their
/// samples.
struct Line {
    slope: Fx8,
    /// Mean reflectance and light, through which the line goes.
    mid: [Fx8; 2],
    /// Variance of the light of a single sample about the line.
    left: Fx8,
}

impl Line {
    #[inline(always)]
    fn new(met: &Plane, light: &Plane, count: &Plane, x: isize, y: isize) -> Line {
        let (mut u, mut l, mut uu, mut ul, mut ll) = (Fx8::zero(), Fx8::zero(), Fx8::zero(), Fx8::zero(), Fx8::zero());
        // Samples, and pixels that have any.
        let (mut all, mut pixels) = (Fx8::zero(), Fx8::zero());
        for (x, y) in around(x, y) {
            let (a, b, n) = (met.load(x, y), light.load(x, y), count.load(x, y));
            let (na, nb) = (n * a, n * b);
            (u, l) = (u + na, l + nb);
            (uu, ul, ll) = (na.mul_add(a, uu), na.mul_add(b, ul), nb.mul_add(b, ll));
            (all, pixels) = (all + n, pixels + n.min(Fx8::one()));
        }
        let (per, free) = (all.max(Fx8::splat(1e-6)).recip(), (pixels - 2.0).max(Fx8::one()).recip());
        let mean = |v: Fx8| v * per;
        let (u, l) = (mean(u), mean(l));
        let (spread, both, lights) = ((mean(uu) - u * u).max(Fx8::zero()), mean(ul) - u * l, mean(ll) - l * l);
        // In proportion, and what is off from there.
        let ratio = l / (u + 1e-6);
        let off = both - ratio * spread;
        let rest = (lights - ratio * (both + off)).max(Fx8::zero());
        let (explained, whole) = (off * off, spread * rest);
        let chance = (whole - explained).max(Fx8::zero()) * free * PROOF;
        let sure = (Fx8::one() - chance / (explained + 1e-20)).max(Fx8::zero());
        let slope = ratio + off * sure / (spread + u * u * SPREAD + 1e-9);
        let left = (lights - slope * (both + both - slope * spread)).max(Fx8::zero()) * all * free;
        Line { slope, mid: [u, l], left }
    }

    /// Light that goes with a reflectance.
    #[inline(always)]
    fn at(&self, met: Fx8) -> Fx8 {
        self.slope.mul_add(met - self.mid[0], self.mid[1])
    }
}

/// The square around a pixel.
#[inline(always)]
fn around(x: isize, y: isize) -> impl Iterator<Item = (isize, isize)> {
    (-NEAR..=NEAR).flat_map(move |dy| (-NEAR..=NEAR).map(move |dx| (x + dx, y + dy)))
}

#[cfg(test)]
mod tests {
    use super::super::plane::colour;
    use super::*;
    use em_base::{hash::Rng, V3};

    const W: usize = 48;
    const H: usize = 32;
    /// Samples by pixel that bring light.
    const N: usize = 4;

    fn planes(v: &[V3]) -> [Plane; 3] {
        colour(W, H, |i| v[i])
    }

    /// How many samples every pixel has.
    fn count(of: impl Fn(usize) -> f32 + Sync) -> Plane {
        Plane::from_fn(W, H, of)
    }

    /// A pixel by its samples, `all` of which meet one of two surfaces of the
    /// reflectances `[a, b]`, and the first few of which bring light that
    /// `lamps` throw there. Returns the light that is left beside the true one,
    /// relative to that: its root mean square, and that of light divided by
    /// what its samples have met. Every pixel shows the first surface to a
    /// `share` of its own.
    fn error([a, b]: [f32; 2], lamps: [f32; 2], all: usize, share: impl Fn(usize) -> f32) -> [f32; 2] {
        let (mut light, mut apart, mut met, mut there, mut noise) = (vec![], vec![], vec![], vec![], vec![]);
        for i in 0..W * H {
            let mut rng = Rng::new(i as u32 + 1);
            let first: Vec<bool> = (0..all).map(|_| rng.f() < share(i)).collect();
            let of = |[a, b]: [f32; 2], n: usize| {
                let v = first[..n].iter().map(|f| if *f { a } else { b });
                let mean = v.clone().sum::<f32>() / n as f32;
                (mean, v.map(|v| (v - mean).powi(2)).sum::<f32>() / (n * (n - 1)) as f32)
            };
            let ((l, s), m, (t, n)) = (of([a * lamps[0], b * lamps[1]], N), of([a, b], N).0, of([a, b], all));
            light.push(V3::splat(l));
            apart.push(3.0 * s * (N - 1) as f32);
            met.push(V3::splat(m));
            there.push(V3::splat(t));
            noise.push(3.0 * n);
        }
        let there = known(&planes(&there), &Plane::from_fn(W, H, |i| noise[i]));
        let out = even(&planes(&light), &planes(&met), &count(|i| apart[i]), &count(|_| N as f32), &there);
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

    /// The variance is that of the light, and a pixel with a spark in it knows
    /// that it knows less.
    #[test]
    fn pixels_around_tell_how_far_off_light_is() {
        let (albedo, sigma, spark) = (0.4, 5.0, 10 * W + 20);
        let lit = |i: usize| 100.0 * albedo + Rng::new(i as u32 + 1).gauss() * sigma + if i == spark { 200.0 } else { 0.0 };
        let light: Vec<V3> = (0..W * H).map(|i| V3::splat(lit(i))).collect();
        let surface = vec![V3::splat(albedo); W * H];
        let surface = planes(&surface);
        let out = even(&planes(&light), &surface, &count(|_| 0.0), &count(|_| 1.0), &surface);
        let told = |i: usize| out.var.pixel(i) * albedo * albedo / (3.0 * sigma * sigma);
        let far: Vec<f32> = (16 * W..W * H).map(told).collect();
        let mean = far.iter().sum::<f32>() / far.len() as f32;
        assert!((0.9..1.4).contains(&mean), "{mean} of the variance");
        assert!(told(spark) > 50.0, "{} times that of the others beside a spark", told(spark));
    }

    /// A ring of steel has shades and lights a few pixels wide. As little as its
    /// samples go apart, they are no noise.
    #[test]
    fn shades_are_no_noise() {
        let (n, sigma) = (16.0f32, 10.0);
        let shade = |i: usize| 100.0 * (1.5 + ((i % W) as f32 * 0.6).sin());
        let lit = |i: usize| shade(i) + Rng::new(i as u32 + 1).gauss() * sigma / n.sqrt();
        let light: Vec<V3> = (0..W * H).map(|i| V3::splat(lit(i))).collect();
        let white = planes(&vec![V3::ONE; W * H]);
        let told = |apart: f32| {
            let out = even(&planes(&light), &white, &count(|_| apart), &count(|_| n), &white);
            (0..W * H).map(|i| out.var.pixel(i)).sum::<f32>() / (W * H) as f32 * n / (3.0 * sigma * sigma)
        };
        let known = 3.0 * sigma * sigma * (n - 1.0) / n;
        assert!((0.8..1.2).contains(&told(known)), "{} of the variance", told(known));
        assert!(told(1e9) > 20.0, "pixels alone are told by {} times as much", told(1e9));
    }

    /// All samples of a pixel may have met the same small lamp. A few that agree
    /// prove nothing, but many do, and so does a line of such pixels.
    #[test]
    fn a_pixel_that_stands_out_alone_is_unsure() {
        let at = 10 * W + 20;
        let unsure = |n: f32, bright: &(dyn Fn(usize) -> bool + Sync)| {
            let light = colour(W, H, |i| V3::splat(if bright(i) { 90.0 } else { 1.0 }));
            let white = planes(&vec![V3::ONE; W * H]);
            let out = even(&light, &white, &count(|_| 1.0), &count(|_| n), &white);
            (out.var.pixel(at) / 3.0).sqrt() / 89.0
        };
        let (one, line) = (|i: usize| i == at, |i: usize| i / W == at / W);
        assert!(unsure(2.0, &one) > 0.2, "{}", unsure(2.0, &one));
        assert!(unsure(16.0, &one) < 0.01, "{} with many samples", unsure(16.0, &one));
        assert!(unsure(2.0, &line) < 0.01, "{} in a line", unsure(2.0, &line));
    }

    /// One pixel of four has samples. What falls on the others is told by
    /// those, be they as pale or not, and nobody is less sure of it.
    #[test]
    fn pixels_without_samples_go_by_those_around() {
        let (sigma, n) = (0.1, 4.0f32);
        let some = |i: usize| (i % W + i / W * 2) % 4 == 0;
        let albedo = |i: usize| if i % W / 3 % 2 == 0 { 0.1 } else { 0.4 };
        let lit = |i: usize| albedo(i) * 100.0 * (1.0 + sigma * Rng::new(i as u32 + 1).gauss() / n.sqrt());
        let of = |f: &(dyn Fn(usize) -> f32 + Sync)| colour(W, H, |i| V3::splat(if some(i) { f(i) } else { 0.0 }));
        let apart = count(|i| if some(i) { 3.0 * (albedo(i) * 100.0 * sigma).powi(2) * (n - 1.0) / n } else { 0.0 });
        let out = even(&of(&lit), &of(&albedo), &apart, &count(|i| if some(i) { n } else { 0.0 }), &colour(W, H, |i| V3::splat(albedo(i))));
        let mean = |f: &dyn Fn(usize) -> f32, having: bool| {
            let all: Vec<f32> = (0..W * H).filter(|i| some(*i) == having).map(f).collect();
            all.iter().sum::<f32>() / all.len() as f32
        };
        let off = |i: usize| (out.pixel(i).x * 0.01 - 1.0).powi(2);
        let (own, others) = (mean(&off, true).sqrt(), mean(&off, false).sqrt());
        assert!(own < 0.06 && others < 0.05, "off by {own}, by {others} without samples");
        let told = |i: usize| out.var.pixel(i) * 1e-4 / 3.0;
        let (own, others) = (mean(&told, true) * n, mean(&told, false));
        assert!((0.6..1.6).contains(&(others / own)), "variance of a sample: {own}, {others} without samples");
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
