//! Nothing out of focus is finer than its blur disc. What the filter has left
//! of noise there is finer, and it shows: as teeth on the soft outline of a lamp
//! far behind, as specks on a sofa. So a mean over a part of the smallest disc
//! nearby takes the place of every pixel.
//!
//! This is so for the finished picture only. Light before it is multiplied by
//! the reflectance may change from one side of an edge to the other as sharply
//! as it likes, however soft the edge is.

use super::plane::{self, Plane};
use super::signal::Signal;
use em_base::{par, Fx8, V3};

/// How far a mean reaches, in radii of the disc. It weighs less towards its
/// end: this much of it cannot be told from the blur that is there already.
const SHARE: f32 = 0.5;
/// Pixels beyond which it need not go: there is little noise left so wide.
const MOST: isize = 6;

/// What is seen of things far out of focus is a mean over all that lies within
/// the disc, and a few samples of that are noisy, reflectances most of all. But
/// these are never as bright as a lamp: a mean over them changes no faster than
/// the disc is wide, so that one over half of it, however wide, cannot be told
/// from it. This is where such means begin, in pixels, and where nothing else is
/// left.
const FAR: [f32; 2] = [6.0, 9.0];
/// Wide ones are taken from pictures of half the size, and of half of that, up to
/// so many times; from the larger one as long as they reach no further than this.
const HALVED: usize = 3;
const NARROW: [f32; 2] = [4.0, 6.0];
/// How far they may reach is told for squares of the second of these pictures, by
/// all that is sharp within so many squares.
const SQUARE: f32 = 4.0;
const AROUND: isize = 16;

/// How many pixels a mean stands for, by the square of how far it reaches: those
/// near its end count for little.
const MANY: f32 = 1.75;
/// Samples that are many enough see the rim of a disc as sharp as it is, however wide the
/// disc. So every mean is held against one that reaches no further than this, in pixels of
/// each size. It gives way to that as far as the two are more apart than noise alone would
/// have them, of which so many variances are taken for granted.
const CLOSE: f32 = 3.0;
const GRANTED: f32 = 4.0;

/// Where all is far out of focus, and how far means may reach there: for the
/// picture itself, and in their own pixels for the smaller ones.
pub struct Far {
    /// How much a mean counts for against the pixel itself.
    share: Plane,
    reach: Vec<Plane>,
}

impl Far {
    /// By the radius of the smallest `blur` disc in every pixel. Often nothing is.
    pub fn of(blur: &Plane) -> Option<Far> {
        let least = [(1, 0), (0, 1)].into_iter().fold(quarter(blur), free);
        if least.whole().iter().all(|r| *r <= FAR[0]) {
            return None;
        }
        let half = least.twice(blur.w.div_ceil(2), blur.h.div_ceil(2));
        let own = half.twice(blur.w, blur.h);
        let mut reach = vec![half.map(|r| r / 2.0), least.map(|r| r / 4.0)];
        while reach.len() < HALVED {
            reach.push(reach[reach.len() - 1].half().map(|r| r / 2.0));
        }
        let [share] = plane::eights(blur.w, blur.h, |x, y| [between(own.load(x, y), FAR)]);
        Some(Far { share, reach })
    }

    pub fn share(&self) -> &Plane {
        &self.share
    }

    /// What `f` makes of all that a mean reaches there, if every four pixels are
    /// told together.
    pub fn sums<const N: usize>(&self, fours: [Plane; N], f: impl Fn([Fx8; N]) -> Fx8 + Sync) -> Plane {
        let (w, h) = (fours[0].w, fours[0].h);
        let means = par::map_into(fours.into(), |_, p| widely(p, &self.reach));
        let means: [Plane; N] = means.try_into().unwrap_or_else(|_| unreachable!("one for each"));
        let [out] = plane::eights(w, h, |x, y| {
            let many = self.reach[0].load(x, y).sq() * MANY;
            [f(means.each_ref().map(|m| m.load(x, y) * many))]
        });
        out.twice(self.share.w, self.share.h)
    }

    /// Reflectances and the like without the noise that they have there, by what the
    /// samples have `seen` and what a filter of its own has made of that.
    pub fn guides(&self, seen: &[Signal], clean: Vec<Signal>) -> Vec<Signal> {
        par::map_into(clean, |k, clean| {
            let c = match seen[k].c.as_slice() {
                [a] => self.even([a, &seen[k].var], &clean.c),
                [a, b, c] => self.even([a, b, c, &seen[k].var], &clean.c),
                all => unreachable!("a guide of {} channels", all.len()),
            };
            Signal { c, var: clean.var }
        })
    }

    /// The channels of one, the last being how far off they are together.
    fn even<const N: usize>(&self, seen: [&Plane; N], clean: &[Plane]) -> Vec<Plane> {
        let (w, h) = (self.share.w, self.share.h);
        let wide = surely(seen.map(|p| p.half().leaning()), &self.reach, 4.0).map(|p| p.leaning().twice(w, h));
        let [taken] = plane::eights(w, h, |x, y| {
            let share = self.share.load(x, y);
            if share.eq(Fx8::zero()).all() {
                return [share];
            }
            let narrow = seen.map(|p| mean(p, Fx8::splat(CLOSE), x, y));
            [share * known(&narrow, &wide.each_ref().map(|p| p.load(x, y)), 1.0).inv()]
        });
        let mixed = |(clean, wide): (&Plane, &Plane)| {
            let [out] = plane::eights(w, h, |x, y| [taken.load(x, y).mix(clean.load(x, y), wide.load(x, y))]);
            out
        };
        clean.iter().zip(&wide).map(mixed).collect()
    }
}

/// How much a `narrow` mean of some channels tells that the `wide` one hides, if every
/// pixel stands for so many. The last channel is the variance of one.
#[inline(always)]
fn known<const N: usize>(narrow: &[Fx8; N], wide: &[Fx8; N], pixels: f32) -> Fx8 {
    let apart = (0..N - 1).fold(Fx8::splat(1e-20), |s, c| s + (narrow[c] - wide[c]).sq());
    // Few samples may all have missed what makes the noise.
    let noise = narrow[N - 1].max(wide[N - 1]) * (GRANTED / (pixels * CLOSE * CLOSE * MANY));
    (Fx8::one() - noise / apart).max(Fx8::zero())
}

/// Means like those of `widely`, of all channels of a guide together, but narrower where
/// they would hide what is known. Of the last channel, their variance, nothing is. The
/// margins of all lean.
fn surely<const N: usize>(p: [Plane; N], reach: &[Plane], pixels: f32) -> [Plane; N] {
    let (here, smaller) = reach.split_first().expect("one for every size");
    let (w, h) = (p[0].w, p[0].h);
    let wide = (!smaller.is_empty()).then(|| surely(p.each_ref().map(|p| p.half().leaning()), smaller, 4.0 * pixels).map(|p| p.leaning().twice(w, h)));
    plane::eights(w, h, |x, y| {
        let r = here.load(x, y);
        let share = between(r, NARROW);
        let wide: [Fx8; N] = std::array::from_fn(|c| match &wide {
            None => mean(&p[c], r, x, y),
            Some(wide) if share.lt(Fx8::one()).any() => share.mix(mean(&p[c], r.min(Fx8::splat(NARROW[1])), x, y), wide[c].load(x, y)),
            Some(wide) => wide[c].load(x, y),
        });
        let narrow = p.each_ref().map(|p| mean(p, r.min(Fx8::splat(CLOSE)), x, y));
        let known = known(&narrow, &wide, pixels);
        std::array::from_fn(|c| if c < N - 1 { known.mix(wide[c], narrow[c]) } else { wide[c] })
    })
}

/// How much of the way from the first to the second.
fn between(r: Fx8, [from, to]: [f32; 2]) -> Fx8 {
    ((r - from) * (1.0 / (to - from))).clamp(0.0, 1.0)
}

/// Means around every pixel, as far as the first `reach` says. The others are for
/// pictures of half the size, and of half of that. What lies beyond the edges is as if
/// mirrored: sums that belong together would no longer if each went on by itself.
fn widely(p: Plane, reach: &[Plane]) -> Plane {
    let (here, smaller) = reach.split_first().expect("one for every size");
    let p = &p.mirrored();
    let wide = (!smaller.is_empty()).then(|| widely(p.half(), smaller).mirrored().twice(p.w, p.h));
    let [out] = plane::eights(p.w, p.h, |x, y| {
        let r = here.load(x, y);
        let Some(wide) = &wide else { return [mean(p, r, x, y)] };
        let (share, wide) = (between(r, NARROW), wide.load(x, y));
        [if share.lt(Fx8::one()).any() { share.mix(mean(p, r.min(Fx8::splat(NARROW[1])), x, y), wide) } else { wide }]
    });
    out
}

/// How far a mean may reach by the blur of what lies within squares of the picture.
fn quarter(blur: &Plane) -> Plane {
    let side = SQUARE as isize;
    let (w, h) = (blur.w.div_ceil(side as usize), blur.h.div_ceil(side as usize));
    Plane::from_fn(w, h, |i| {
        let (x, y) = ((i % w) as isize * side, (i / w) as isize * side);
        (0..side * side).map(|k| blur.at(x + k % side, y + k / side)).fold(f32::MAX, f32::min) * SHARE
    })
}

/// Those that reach nothing along a line of squares which allows less. Between two
/// squares they may be longer than at either, but not by more than these are apart.
fn free(reach: Plane, (dx, dy): (isize, isize)) -> Plane {
    let away = |d: isize| Fx8::splat(SQUARE * (d.abs() - 2).max(0) as f32);
    let [out] = plane::eights(reach.w, reach.h, |x, y| [(-AROUND..=AROUND).fold(away(AROUND), |least, d| least.min(reach.load(x + d * dx, y + d * dy).max(away(d))))]);
    out
}

/// A picture but for the noise that is finer than the smallest blur disc
/// `nearby`.
pub fn soften(px: Vec<V3>, nearby: &Plane) -> Vec<V3> {
    let (w, h) = (nearby.w, nearby.h);
    let reach = nearby.map(|b| (b * SHARE).min(MOST as f32));
    let from = plane::colour(w, h, |i| px[i]);
    let to: [Plane; 3] = plane::eights(w, h, |x, y| from.each_ref().map(|p| mean(p, reach.load(x, y), x, y)));
    plane::all(w, h, |i| plane::pixel(&to, i))
}

/// The smallest `blur` disc of anything that a mean might reach from a pixel. If
/// one is missed that belongs to a lamp, its light lies around it as a ring.
pub fn nearby(blur: &Plane) -> Plane {
    least(&least(blur, (1, 0)), (0, 1))
}

/// The smallest value along a line of pixels, as long as a mean may be wide.
fn least(p: &Plane, (dx, dy): (isize, isize)) -> Plane {
    let [out] = plane::eights(p.w, p.h, |x, y| [(1 - MOST..MOST).fold(p.load(x, y), |least, d| least.min(p.load(x + d * dx, y + d * dy)))]);
    out
}

/// Mean around eight pixels, as far as each `reach`es.
#[inline(always)]
fn mean(p: &Plane, reach: Fx8, x: isize, y: isize) -> Fx8 {
    let own = p.load(x, y);
    // Nothing is nearer than the next pixel.
    let most = reach.to_array().into_iter().fold(0.0, f32::max).ceil() as isize - 1;
    if most < 1 {
        return own;
    }
    let per = reach.sq().max(Fx8::splat(1.0)).recip();
    let (mut sum, mut all) = (own, Fx8::one());
    for dy in -most..=most {
        for dx in -most..=most {
            if (dx, dy) == (0, 0) {
                continue;
            }
            let share = (Fx8::one() - per * (dx * dx + dy * dy) as f32).max(Fx8::zero()).sq();
            sum = share.mul_add(p.load(x + dx, y + dy), sum);
            all += share;
        }
    }
    sum * all.recip()
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// Behind a post in focus, one pixel wide, lies a noisy ramp out of focus.
    /// The noise goes, the ramp stays, and so does all of the post.
    #[test]
    fn noise_goes_where_nothing_is_sharp() {
        let (w, h, post) = (96, 48, 40);
        let ramp = |i: usize| 1.0 + 0.02 * (i % w) as f32;
        let mut rng = Rng::new(5);
        let noisy: Vec<V3> = (0..w * h).map(|i| V3::splat(if i % w == post { 9.0 } else { ramp(i) + 0.2 * (rng.f() - 0.5) })).collect();
        let blur = Plane::from_fn(w, h, |i| if i % w == post { 0.0 } else { 30.0 });
        let out = soften(noisy.clone(), &nearby(&blur));
        assert!((0..h).all(|y| (post - 3..=post + 3).all(|x| out[y * w + x] == noisy[y * w + x])), "the post is touched");
        let far: Vec<usize> = (0..w * h).filter(|i| (60..w - 8).contains(&(i % w))).collect();
        let off = |px: &[V3]| (far.iter().map(|i| (px[*i].x - ramp(*i)).powi(2)).sum::<f32>() / far.len() as f32).sqrt();
        assert!(off(&out) < 0.25 * off(&noisy), "{} of {}", off(&out), off(&noisy));
    }

    /// Far out of focus the reflectances on both sides of a soft outline lose the patches
    /// that another filter has left, and the outline stays as it was. A post in focus
    /// stands on one side: nothing changes near it, and nothing of it gets into the means.
    #[test]
    fn patches_go_where_all_is_far_out_of_focus() {
        const BLUR: f32 = 40.0;
        let (w, h, post) = (256, 128, 200);
        // What a disc of this radius sees of an edge between .2 and .6.
        let edge = |x: usize| {
            let t = ((x as f32 - 90.0) / BLUR).clamp(-1.0, 1.0);
            0.4 + 0.4 / std::f32::consts::PI * (t * (1.0 - t * t).sqrt() + t.asin())
        };
        let mut rng = Rng::new(9);
        let noise: Vec<f32> = (0..w * h).map(|_| 0.1 * (rng.f() - 0.5)).collect();
        let of = |from: fn(usize) -> usize| Plane::from_fn(w, h, |i| if i % w == post { 5.0 } else { edge(i % w) + noise[from(i / 256) * w + from(i % 256)] });
        let (seen, guide) = (of(|x| x), of(|x| x / 3));
        let blur = Plane::from_fn(w, h, |i| if i % w == post { 0.0 } else { BLUR });
        let out = guided(&blur, &seen, &guide, |_| 0.1f32.powi(2) / 12.0);
        let far: Vec<usize> = (0..w * h).filter(|i| (30..150).contains(&(i % w)) && (30..h - 30).contains(&(i / w))).collect();
        let off = |p: &Plane| (far.iter().map(|i| (p.pixel(*i) - edge(i % w)).powi(2)).sum::<f32>() / far.len() as f32).sqrt();
        assert!(off(&out) < 0.2 * off(&guide), "{} of {}", off(&out), off(&guide));
        assert!((0..w * h).filter(|i| (i % w).abs_diff(post) < 10).all(|i| out.pixel(i) == guide.pixel(i)), "the post is touched");
        assert!((0..w * h).filter(|i| i % w != post).all(|i| out.pixel(i) < 0.7), "it lies around itself");
    }

    /// What becomes of a guide of one channel, by what has been seen of it and what another
    /// filter has made of that.
    fn guided(blur: &Plane, seen: &Plane, clean: &Plane, var: impl Fn(usize) -> f32 + Sync) -> Plane {
        let of = |p: &Plane| Signal { c: vec![p.clone()], var: Plane::from_fn(p.w, p.h, &var) };
        Far::of(blur).expect("some of it").guides(&[of(seen)], vec![of(clean)]).remove(0).c.remove(0)
    }

    /// Something small and pale, far out of focus, is a disc with a sharp rim. A few
    /// samples do not tell where that is, but then they leave no noise either, and many
    /// see it as it is.
    #[test]
    fn rims_are_as_sharp_as_samples_tell() {
        const SIDE: usize = 160;
        let far = |i: usize| ((i % SIDE) as f32 - 79.5).hypot((i / SIDE) as f32 - 79.5);
        let [few, many] = [16, 2048].map(|n| {
            let met = |i: usize| {
                let mut rng = Rng::new(i as u32 + 1);
                (0..n).filter(|_| rng.f() < 0.02 && far(i) < 40.0).count() as f32 / n as f32
            };
            let seen = Plane::from_fn(SIDE, SIDE, |i| 0.05 + 0.85 * met(i));
            let var = |i: usize| 0.85f32.powi(2) * met(i) * (1.0 - met(i)) / n as f32;
            guided(&Plane::from_fn(SIDE, SIDE, |_| 40.0), &seen, &seen, var)
        });
        // Share of the way from the ground to the disc, for rings of two pixels.
        let ring = |p: &Plane, r: f32| {
            let all: Vec<f32> = (0..SIDE * SIDE).filter(|i| (far(*i) - r).abs() < 1.0).map(|i| p.pixel(i)).collect();
            (all.iter().sum::<f32>() / all.len() as f32 - 0.05) / (0.85 * 0.02)
        };
        assert!(ring(&many, 36.0) > 0.9 && ring(&many, 44.0) < 0.1, "from {} to {}", ring(&many, 36.0), ring(&many, 44.0));
        let middle: Vec<f32> = (0..SIDE * SIDE).filter(|i| far(*i) < 20.0).map(|i| few.pixel(i)).collect();
        let mean = middle.iter().sum::<f32>() / middle.len() as f32;
        let off = (middle.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / middle.len() as f32).sqrt();
        assert!((mean / 0.067 - 1.0).abs() < 0.03 && off < 0.05 * mean, "{mean} give or take {off} by few samples");
    }

    /// Reflectances that rise from one side of the picture to the other do so up to its
    /// edges, however far a mean reaches beyond them.
    #[test]
    fn means_do_not_bend_slopes_at_the_edges() {
        let (w, h) = (256, 96);
        let ramp = |i: usize| 0.2 + 0.5 * (i % w) as f32 / w as f32;
        for blur in [20.0, 40.0, 112.0] {
            // So noisy that nobody trusts what a few pixels say.
            let seen = Plane::from_fn(w, h, ramp);
            let out = guided(&Plane::from_fn(w, h, |_| blur), &seen, &seen, |_| 1e3);
            let off = (0..w * h).map(|i| (out.pixel(i) / ramp(i) - 1.0).abs()).fold(0.0, f32::max);
            assert!(off < 0.003, "{blur}: off by {off}");
        }
    }

    /// At the edge of a picture a mean has only one side to go by, and so more noise is left
    /// there than inside, but by no more than that.
    #[test]
    fn edges_are_almost_as_clean_as_the_middle() {
        const SEEDS: u32 = 12;
        let (w, h) = (256, 144);
        for blur in [20.0, 40.0] {
            let mut squares = [(0.0f32, 0usize); 3];
            for seed in 0..SEEDS {
                let seen = Plane::from_fn(w, h, |i| 0.5 + 0.1 * Rng::new(seed * 100_000 + i as u32 + 1).gauss());
                let out = guided(&Plane::from_fn(w, h, |_| blur), &seen, &seen, |_| 1e3);
                for i in 0..w * h {
                    let (x, y) = (i % w, i / w);
                    let (beside, below) = (x.min(w - 1 - x), y.min(h - 1 - y));
                    let near = beside.min(below);
                    // Two lines along the edges, without the corners; the corners; and what is far inside.
                    let k = match near {
                        0 | 1 if beside.max(below) > 40 => 0,
                        0 | 1 if beside.max(below) < 2 => 1,
                        41.. => 2,
                        _ => continue,
                    };
                    squares[k] = (squares[k].0 + (out.pixel(i) - 0.5).powi(2), squares[k].1 + 1);
                }
            }
            let [edge, corner, inside] = squares.map(|(s, n)| (s / n as f32).sqrt());
            assert!(edge < 2.0 * inside && corner < 3.6 * inside, "{blur}: {edge} at the edges and {corner} in the corners for {inside}");
        }
    }

    /// A sum over all that a mean reaches is one over as many pixels as it says: that is how
    /// far chance takes it.
    #[test]
    fn sums_are_over_as_many_as_they_say() {
        let (w, h) = (320, 256);
        for blur in [30.0, 60.0] {
            let far = Far::of(&Plane::from_fn(w, h, |_| blur)).expect("all of it");
            let noise = Plane::from_fn(w / 2, h / 2, |i| Rng::new(i as u32 + 1).gauss());
            let ones = Plane::from_fn(w / 2, h / 2, |_| 1.0);
            // The variance of a sum of so many is as large as their number. Along the edges
            // there are fewer.
            let of = |square: bool| {
                let p = far.sums([noise.clone(), ones.clone()], move |[sum, many]| if square { sum * sum } else { many });
                let within: Vec<usize> = (0..w * h).filter(|i| (40..w - 40).contains(&(i % w)) && (40..h - 40).contains(&(i / w))).collect();
                within.iter().map(|i| p.pixel(*i)).sum::<f32>() / within.len() as f32
            };
            let (square, many) = (of(true), of(false));
            assert!((0.6..1.6).contains(&(square / many)), "{blur}: {square} for {many}");
        }
    }

    /// Around a lamp in focus the night far behind it stays dark on all sides.
    #[test]
    fn sharp_lamps_have_no_ring() {
        let (w, h, lamp) = (64, 48, 24 * 64 + 31);
        let blur = Plane::from_fn(w, h, |i| if i == lamp { 0.0 } else { 30.0 });
        let light: Vec<V3> = (0..w * h).map(|i| V3::splat(if i == lamp { 1e4 } else { 1e-3 })).collect();
        let out = soften(light.clone(), &nearby(&blur));
        assert!(out.iter().zip(&light).all(|(o, l)| (o.x / l.x - 1.0).abs() < 1e-3));
    }
}
