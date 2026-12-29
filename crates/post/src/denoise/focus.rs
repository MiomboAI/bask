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
    pub fn sums<const N: usize>(&self, fours: &[Plane; N], f: impl Fn([Fx8; N]) -> Fx8 + Sync) -> Plane {
        let means: [Plane; N] = par::array(|k| widely(&fours[k], &self.reach));
        let [out] = plane::eights(fours[0].w, fours[0].h, |x, y| {
            let many = self.reach[0].load(x, y).sq() * MANY;
            [f(means.each_ref().map(|m| m.load(x, y) * many))]
        });
        out.twice(self.share.w, self.share.h)
    }

    fn even(&self, p: &Plane) -> Plane {
        let wide = widely(&p.half(), &self.reach).twice(p.w, p.h);
        let [out] = plane::eights(p.w, p.h, |x, y| [self.share.load(x, y).mix(p.load(x, y), wide.load(x, y))]);
        out
    }

    /// Reflectances and the like without the noise that they have there.
    pub fn guides(&self, guides: Vec<Signal>) -> Vec<Signal> {
        par::map_into(guides, |_, g| Signal { c: g.c.iter().map(|p| self.even(p)).collect(), var: g.var.clone() })
    }
}

/// How much of the way from the first to the second.
fn between(r: Fx8, [from, to]: [f32; 2]) -> Fx8 {
    ((r - from) * (1.0 / (to - from))).clamp(0.0, 1.0)
}

/// Means around every pixel, as far as the first `reach` says. The others are for
/// pictures of half the size, and of half of that.
fn widely(p: &Plane, reach: &[Plane]) -> Plane {
    let (here, smaller) = reach.split_first().expect("one for every size");
    let wide = (!smaller.is_empty()).then(|| widely(&p.half(), smaller).twice(p.w, p.h));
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

    /// Far out of focus the reflectances on both sides of a soft outline lose their
    /// patches, and the outline stays as it was. A post in focus stands on one side:
    /// nothing changes near it, and nothing of it gets into the means.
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
        let patches: Vec<f32> = (0..w * h).map(|_| 0.1 * (rng.f() - 0.5)).collect();
        let guide = Plane::from_fn(w, h, |i| if i % w == post { 5.0 } else { edge(i % w) + patches[i / w / 3 * w + i % w / 3] });
        let blur = Plane::from_fn(w, h, |i| if i % w == post { 0.0 } else { BLUR });
        let out = Far::of(&blur).expect("some of it").guides(vec![Signal { c: vec![guide.clone()], var: Plane::default() }]).remove(0).c.remove(0);
        let far: Vec<usize> = (0..w * h).filter(|i| (30..150).contains(&(i % w)) && (30..h - 30).contains(&(i / w))).collect();
        let off = |p: &Plane| (far.iter().map(|i| (p.pixel(*i) - edge(i % w)).powi(2)).sum::<f32>() / far.len() as f32).sqrt();
        assert!(off(&out) < 0.2 * off(&guide), "{} of {}", off(&out), off(&guide));
        assert!((0..w * h).filter(|i| (i % w).abs_diff(post) < 10).all(|i| out.pixel(i) == guide.pixel(i)), "the post is touched");
        assert!((0..w * h).filter(|i| i % w != post).all(|i| out.pixel(i) < 0.7), "it lies around itself");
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
