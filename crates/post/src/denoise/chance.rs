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
//!
//! Far out of focus the samples of twenty-five pixels may all have missed the
//! bright wall behind a tree, and their line leads nowhere near it. But there all
//! pixels see about the same things, so that those of hundreds can say how light
//! goes with reflectance.

use super::focus::Far;
use super::plane::{eights, Plane};
use super::plate::DARK;
use super::signal::Signal;
use em_base::{par, Fx8, Mx8};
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
/// A pixel stands out if it is so many times as bright, or as dark, as those next to
/// it: in a sea that mirrors the sky, all of its few samples may have gone into the
/// water. That may be luck if it has fewer samples than this, one less being as good
/// as none, or if it is less than so many times the variance away from the light
/// around, squared: noise has a long tail.
const ALONE: f32 = 1.5;
const LUCKY: f32 = 4.0;
const FAR: f32 = 49.0;

/// Light whose samples have `met` a reflectance, divided by the one that is
/// `there`: three channels each. `count` says how many samples a pixel has, and
/// `apart` how far single ones are from their mean, squared. One without any
/// shows what those around it lead to expect, and is as unsure as a single
/// sample would be. Some of the picture may be `far` out of focus.
pub fn even(light: &[Plane], met: &[Plane], apart: &Plane, count: &Plane, there: &[Plane], far: Option<&Far>) -> Signal {
    let wide = far.map(|f| (f.share(), widely(light, met, count, f)));
    let [r, g, b, var] = eights(count.w, count.h, |x, y| {
        let mut out = [Fx8::zero(); 4];
        let n = count.load(x, y);
        let (mut shares, mut lights) = (Fx8::zero(), Fx8::splat(1e-20));
        // Variance by the pixels around, and as far as this one is off itself.
        let (mut near, mut own) = (Fx8::zero(), Fx8::zero());
        for c in 0..3 {
            let mut line = Line::new(Sums::around(&met[c], &light[c], count, x, y));
            if let Some((share, slopes)) = &wide {
                line.slope = share.load(x, y).mix(line.slope, slopes[c].load(x, y));
            }
            let (l, m, there) = (light[c].load(x, y), met[c].load(x, y), there[c].load(x, y));
            let share = there.max(Fx8::splat(DARK)).recip();
            let moved = n.gt(Fx8::zero()).select(l - line.slope * (m - there), line.at(there));
            let off = (l - line.at(m)).sq() * n * OWN;
            out[c] = moved.max(Fx8::zero()) * share;
            near = share.sq().mul_add(line.left().max(off), near);
            own = share.sq().mul_add(off, own);
            // Noise has the colour of the light, by and large.
            let light = line.l.sq();
            (shares, lights) = (share.sq().mul_add(light, shares), lights + light);
        }
        let inside = within(apart, count, x, y) * (shares / lights);
        let luck = (Fx8::splat(LUCKY) - n).clamp(0.0, 1.0);
        let luck = own.lt(inside * (OWN * FAR)).select(Fx8::one(), luck);
        let doubt = stands_out(light, count, x, y).select(own * luck, Fx8::zero());
        out[3] = near.min(inside).max(doubt);
        out
    });
    let var = var.blur(1).with(count, |v, n| if n > 0.0 { v / n } else { v });
    Signal { c: vec![r, g, b], var }
}

/// Which pixels are far brighter than all but one of those next to them, or far
/// darker than those but for one corner, as two or three may have had the same luck?
/// In a line there are others like it on both sides, and one corner does not hold
/// them.
#[inline(always)]
fn stands_out(light: &[Plane], count: &Plane, x: isize, y: isize) -> Mx8 {
    const RING: [(isize, isize); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];
    let of = |x: isize, y: isize| light.iter().fold(Fx8::zero(), |s, p| s + p.load(x, y));
    let unknown = Fx8::splat(f32::MAX);
    let mut most = [Fx8::zero(); 2];
    let near = RING.map(|(dx, dy)| {
        let v = of(x + dx, y + dy);
        most = [most[0].max(v), most[1].max(most[0].min(v))];
        // One without samples is not dark.
        count.load(x + dx, y + dy).gt(Fx8::zero()).select(v, unknown)
    });
    let but = |corner: usize| (2..7).fold(unknown, |m, k| m.min(near[(corner + k) % 8]));
    let least = [2, 4, 6].iter().fold(but(0), |m, k| m.max(but(*k)));
    let own = of(x, y);
    own.gt(most[1] * ALONE) | (own * ALONE).lt(least)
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

/// Slopes of the lines over reflectance where all is `far` out of focus, by the
/// samples within the mean that is taken there.
fn widely(light: &[Plane], met: &[Plane], count: &Plane, far: &Far) -> Vec<Plane> {
    par::map(light.len(), |c| {
        let fours = eights(count.w.div_ceil(2), count.h.div_ceil(2), |x, y| {
            let mut s = Sums::none();
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let of = |p: &Plane| Fx8::from_array(from_fn(|l| p.at(2 * (x + l as isize) + dx, 2 * y + dy)));
                s.add(of(&met[c]), of(&light[c]), of(count));
            }
            s.0
        });
        far.sums(fours, |s| Line::new(Sums(s)).slope)
    })
}

/// Over some pixels, each as often as it has samples: that number, reflectance,
/// light, the products of the two, and how many pixels have any.
struct Sums([Fx8; 7]);

impl Sums {
    fn none() -> Sums {
        Sums([Fx8::zero(); 7])
    }

    #[inline(always)]
    fn add(&mut self, met: Fx8, light: Fx8, n: Fx8) {
        let (a, b) = (n * met, n * light);
        let more = [n, a, b, a * met, a * light, b * light, n.min(Fx8::one())];
        self.0.iter_mut().zip(more).for_each(|(s, v)| *s += v);
    }

    /// Of the square around each of eight pixels.
    #[inline(always)]
    fn around(met: &Plane, light: &Plane, count: &Plane, x: isize, y: isize) -> Sums {
        let mut s = Sums::none();
        around(x, y).for_each(|(x, y)| s.add(met.load(x, y), light.load(x, y), count.load(x, y)));
        s
    }
}

/// How light goes with the reflectance met by the samples of some pixels.
struct Line {
    slope: Fx8,
    /// Mean reflectance and light, through which the line goes.
    u: Fx8,
    l: Fx8,
    /// Variance of both and what they share, and what makes the variance of the
    /// light of a single sample from that of the mean.
    spread: Fx8,
    both: Fx8,
    lights: Fx8,
    one: Fx8,
}

impl Line {
    #[inline(always)]
    fn new(Sums([all, u, l, uu, ul, ll, pixels]): Sums) -> Line {
        let (per, free) = (all.max(Fx8::splat(1e-6)).recip(), (pixels - 2.0).max(Fx8::one()).recip());
        let mean = |v: Fx8| v * per;
        let (u, l) = (mean(u), mean(l));
        let (spread, both, lights) = ((mean(uu) - u * u).max(Fx8::zero()), mean(ul) - u * l, mean(ll) - l * l);
        // In proportion, and what is off from there. Of next to nothing nothing is a
        // proportion: a cloth without any gloss may have a sheen, which counts as one.
        let some = u.max(Fx8::splat(DARK));
        let ratio = l / some;
        let off = both - ratio * spread;
        let rest = (lights - ratio * (both + off)).max(Fx8::zero());
        let (explained, whole) = (off * off, spread * rest);
        let chance = (whole - explained).max(Fx8::zero()) * free * PROOF;
        let sure = (Fx8::one() - chance / (explained + 1e-20)).max(Fx8::zero());
        let slope = ratio + off * sure / (spread + some * some * SPREAD);
        Line { slope, u, l, spread, both, lights, one: all * free }
    }

    /// Variance of the light of a single sample about the line.
    #[inline(always)]
    fn left(&self) -> Fx8 {
        (self.lights - self.slope * (self.both + self.both - self.slope * self.spread)).max(Fx8::zero()) * self.one
    }

    /// Light that goes with a reflectance.
    #[inline(always)]
    fn at(&self, met: Fx8) -> Fx8 {
        self.slope.mul_add(met - self.u, self.l)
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
        let out = even(&planes(&light), &planes(&met), &count(|i| apart[i]), &count(|_| N as f32), &there, None);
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

    /// A pixel whose samples have found no light on something pale has nothing to give for
    /// the darker thing that is there, however bright it is around.
    #[test]
    fn no_light_is_less_than_none() {
        let (dark, pale) = (|i: usize| i == 12 * W + 20, |i: usize| (i % W + i / W) % 2 == 0);
        let met = colour(W, H, |i| V3::splat(if dark(i) { 0.5 } else if pale(i) { 0.9 } else { 0.1 }));
        let light = colour(W, H, |i| V3::splat(if dark(i) { 0.0 } else if pale(i) { 90.0 } else { 10.0 }));
        let out = even(&light, &met, &count(|_| 0.0), &count(|_| 4.0), &colour(W, H, |_| V3::splat(0.1)), None);
        let least = (0..W * H).map(|i| out.pixel(i).x).fold(f32::MAX, f32::min);
        assert!(least >= 0.0, "{least}");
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
        let out = even(&planes(&light), &surface, &count(|_| 0.0), &count(|_| 1.0), &surface, None);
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
            let out = even(&planes(&light), &white, &count(|_| apart), &count(|_| n), &white, None);
            (0..W * H).map(|i| out.var.pixel(i)).sum::<f32>() / (W * H) as f32 * n / (3.0 * sigma * sigma)
        };
        let known = 3.0 * sigma * sigma * (n - 1.0) / n;
        assert!((0.8..1.2).contains(&told(known)), "{} of the variance", told(known));
        assert!(told(1e9) > 20.0, "pixels alone are told by {} times as much", told(1e9));
    }

    /// All samples of a pixel may have met the same small lamp, or missed the sky
    /// that a sea mirrors. A few that agree prove nothing, but many do, and so does a
    /// line of such pixels.
    #[test]
    fn a_pixel_that_stands_out_alone_is_unsure() {
        let at = 10 * W + 20;
        for [there, around] in [[90.0, 1.0], [1.0, 90.0]] {
            let unsure = |n: f32, some: fn(usize) -> bool, such: &(dyn Fn(usize) -> bool + Sync)| {
                let light = colour(W, H, |i| V3::splat(if !some(i) { 0.0 } else if such(i) { there } else { around }));
                let white = planes(&vec![V3::ONE; W * H]);
                let out = even(&light, &white, &count(|_| 1.0), &count(|i| if some(i) { n } else { 0.0 }), &white, None);
                (out.var.pixel(at) / 3.0).sqrt() / 89.0
            };
            let (one, line) = (|i: usize| i == at, |i: usize| i / W == at / W);
            let told = [unsure(2.0, |_| true, &one), unsure(16.0, |_| true, &one), unsure(2.0, |_| true, &line)];
            assert!(told[0] > 0.2 && told[1] < 0.01 && told[2] < 0.01, "{there} in {around}: {told:?} alone, with many samples, in a line");
            // Every other pixel has samples.
            let few = unsure(2.0, |i| (i % W + i / W) % 2 == 0, &one);
            assert!(few > 0.2, "{there} in {around}: {few} beside pixels without samples");
            // Now and then all paths of three pixels that touch have gone into the water.
            // Three bright ones may well be a lamp.
            let three = unsure(2.0, |_| true, &|i: usize| [at, at + 1, at + W].contains(&i));
            assert_eq!(three > 0.2, there < around, "{there} in {around}: {three} as one of three");
        }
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
        let out = even(&of(&lit), &of(&albedo), &apart, &count(|i| if some(i) { n } else { 0.0 }), &colour(W, H, |i| V3::splat(albedo(i))), None);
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

    /// A carpet has no gloss, only a sheen, which counts as gloss. Other things out
    /// of focus there have a little. One of the few samples has brought light: that
    /// does not make the pixels beside it blaze.
    #[test]
    fn sheen_without_gloss_is_no_lamp() {
        let some = |i: usize| (i % W + i / W * 2) % 4 == 0;
        let bright = 12 * W + 20;
        let light = colour(W, H, |i| V3::splat(if i == bright { 0.06 } else { 0.0 }));
        let [none, few] = [0.0, 0.007].map(|r| colour(W, H, move |_| V3::splat(r)));
        let out = even(&light, &none, &count(|_| 0.0), &count(|i| if some(i) { 1.0 } else { 0.0 }), &few, None);
        let most = (0..W * H).map(|i| out.pixel(i).x * DARK).fold(0.0, f32::max);
        assert!((0.03..0.07).contains(&most), "a light of .06 has become {most}");
    }

    /// Every fourth pixel has a sample, and a `share` of these meet the second of two
    /// surfaces. What `even` makes of their light, if it is known how much of either
    /// is there: how far off it is, relative to the light that is there, and its mean.
    fn mixed(met: [f32; 2], lit: [f32; 2], share: f32, far: Option<&Far>) -> [f32; 2] {
        let some = |i: usize| (i % W + i / W * 2) % 4 == 0;
        let second = |i: usize| Rng::new(i as u32 + 77).f() < share;
        let of = |v: [f32; 2]| colour(W, H, move |i| V3::splat(if some(i) { v[second(i) as usize] } else { 0.0 }));
        let mean = |v: [f32; 2]| v[0] + (v[1] - v[0]) * share;
        let there = colour(W, H, |_| V3::splat(mean(met)));
        let out = even(&of(lit), &of(met), &count(|_| 0.0), &count(|i| if some(i) { 1.0 } else { 0.0 }), &there, far);
        let all: Vec<f32> = (0..W * H).map(|i| out.pixel(i).x * mean(met).max(DARK) / mean(lit)).collect();
        let n = all.len() as f32;
        [(all.iter().map(|v| (v - 1.0).powi(2)).sum::<f32>() / n).sqrt(), all.iter().sum::<f32>() / n]
    }

    /// Between the needles of a tree far out of focus shows a bright wall, which few
    /// samples meet. Those that have not are no speck in the dark if hundreds of
    /// others tell how much a wall brings.
    #[test]
    fn what_few_have_met_leaves_no_specks_far_out_of_focus() {
        let far = Far::of(&count(|_| 40.0)).expect("all of it");
        let [alone, together] = [None, Some(&far)].map(|f| mixed([0.07, 0.4], [3.0, 60.0], 0.06, f)[0]);
        assert!(alone > 0.25 && together < 0.05, "off by {alone} alone, by {together} together");
    }

    /// At the edge of a large lamp out of focus most of the lens sees only that, and
    /// what is behind it is met by few: it keeps its light.
    #[test]
    fn what_is_mostly_hidden_keeps_its_light() {
        let far = Far::of(&count(|_| 40.0)).expect("all of it");
        for share in [0.1, 0.3, 0.6] {
            let [_, mean] = mixed([0.0, 0.3], [0.0, 1.0], share, Some(&far));
            assert!((0.95..1.05).contains(&mean), "{mean} of the light behind a lamp that leaves {share}");
        }
    }

    /// A dark wall with bright patches, far out of focus, more of them the further down,
    /// and one of the two in brighter light: how light goes with reflectance is told by
    /// sums over many pixels, next to the edge of the picture as well as in its middle.
    #[test]
    fn light_is_as_well_known_at_the_edge_of_a_picture() {
        let far = Far::of(&count(|_| 40.0)).expect("all of it");
        let met = [0.012, 1.0];
        let mix = |[a, b]: [f32; 2], s: f32| a + (b - a) * s;
        for (more, lamps) in [(0.3, [2.0, 1.0]), (0.1, [3.0, 1.0]), (0.1, [1.0, 3.0])] {
            let lit = [met[0] * lamps[0], met[1] * lamps[1]];
            let share = |i: usize| 0.02 + more * (i / W) as f32 / H as f32;
            let some = |i: usize| (0..N).filter(|n| Rng::new((i * N + n) as u32 + 1).f() < share(i)).count() as f32 / N as f32;
            let [light, met_there, there] = [colour(W, H, |i| V3::splat(mix(lit, some(i)))), colour(W, H, |i| V3::splat(mix(met, some(i)))), colour(W, H, |i| V3::splat(mix(met, share(i))))];
            let out = even(&light, &met_there, &count(|_| 0.0), &count(|_| N as f32), &there, Some(&far));
            let off = |i: usize| (out.pixel(i).x * mix(met, share(i)) / mix(lit, share(i)) - 1.0).powi(2);
            let edge = ((0..2 * W).chain(W * (H - 2)..W * H).map(off).sum::<f32>() / (4 * W) as f32).sqrt();
            assert!(edge < 0.004, "off by {edge} at the edge under {lamps:?}");
        }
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
