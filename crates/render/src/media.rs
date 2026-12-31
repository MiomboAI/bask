//! Light in the air: phase functions and haze.

use em_base::{v3, Fx8, Ix8, V3x8, V3};
use em_scene::Haze;
use std::f32::consts::{PI, TAU};

/// Henyey-Greenstein density for the cosine between travel directions.
pub fn hg(g: f32, cos: f32) -> f32 {
    let d = 1.0 + g * g - 2.0 * g * cos;
    (1.0 - g * g) / (4.0 * PI * d * d.sqrt())
}

/// The same for light that has wandered about in a cloud before, by way of
/// other parts of it, relative to what the lamp would send if nothing were in
/// between. `depth` is the optical depth on the way to the lamp, `across` that
/// of the whole line of sight on which the light is seen, and `white` the share
/// of it that scattering leaves.
///
/// Fitted to light followed through balls of fog a quarter to sixteen deep,
/// lit from in front, from the side and from behind: off by a tenth on average,
/// where to leave such light out makes a cloud two times too dark at a depth
/// of one or two, and ten times at eight.
pub fn hg_later(g: f32, cos: f32, white: f32, depth: f32, across: f32) -> f32 {
    // The more light keeps its direction, the longer it takes to lose it.
    let k = (1.0 - g).sqrt();
    let all = depth + across;
    let found = 3.0 * white * (1.0 - (-0.26 * k * all).exp()) / (1.0 + 1.4 * k * depth);
    let kept = 1.0 / (1.0 + 0.5 * (1.0 - white) * all);
    found * kept * hg(0.85 * g / (1.0 + 0.4 * k * all), cos)
}

/// How something in the air sends on the light that it meets: by a mean cosine
/// `g`, but for the shares that go round droplets of fog and through them.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Phase {
    g: f32,
    round: f32,
    through: f32,
}

/// Droplets a few times as large as the waves of light bend half of it round
/// their edge, by some degrees only, which makes the glow around a sun in mist,
/// and send the rest on through themselves. Mean cosines of both.
const DROPS: [f32; 2] = [0.985, 0.65];
/// Times that light which only ever goes round droplets is followed: more often
/// in fog so deep that no sun is seen.
const ROUNDS: usize = 7;
/// Powers `DROPS[0]^n` for `n = 2..=ROUNDS`.
const DROP_POWS: [f32; ROUNDS - 1] = {
    let mut p = [0.0; ROUNDS - 1];
    let mut v = DROPS[0] * DROPS[0];
    let mut i = 0;
    while i < ROUNDS - 1 {
        p[i] = v;
        v *= DROPS[0];
        i += 1;
    }
    p
};

impl Phase {
    pub fn dust(g: f32) -> Phase {
        Phase { g, round: 0.0, through: 0.0 }
    }

    pub fn of_haze(h: &Haze) -> Phase {
        Phase { g: h.g, round: h.round, through: h.through }
    }

    fn rest(self) -> f32 {
        1.0 - self.round - self.through
    }

    /// Density for the cosine between travel directions.
    pub fn of(self, cos: f32) -> f32 {
        let part = |share: f32, g: f32| if share > 0.0 { share * hg(g, cos) } else { 0.0 };
        part(self.rest(), self.g) + part(self.round, DROPS[0]) + part(self.through, DROPS[1])
    }

    /// A travel direction after `d`.
    pub fn sample(self, d: V3, u: f32, v: f32) -> V3 {
        let drops = self.round + self.through;
        match u {
            u if u < self.round => hg_sample(DROPS[0], d, u / self.round, v),
            u if u < drops => hg_sample(DROPS[1], d, (u - self.round) / self.through, v),
            u => hg_sample(self.g, d, ((u - drops) / self.rest()).min(1.0), v),
        }
    }

    /// What `hg_later` tells of a cloud, for a layer of haze: light that comes
    /// from all around the lamp, `ARRIVES` close to it.
    pub fn wandered(self, cos: f32, white: f32, depth: f32, Within { across, .. }: Within) -> f32 {
        let part = |share: f32, g: f32| if share > 0.0 { share * dust_wandered(g, cos, white, depth, across) } else { 0.0 };
        if self.round > 0.0 {
            part(self.rest(), self.g) + (self.round + self.through) * drops_wandered(cos, white, depth, across)
        } else {
            part(self.rest(), self.g) + part(self.through, DROPS[1])
        }
    }

    /// What `wandered` tells of light from outside, for a lamp in the haze itself.
    /// That shines on what is around it only, and the farther off one is, the more
    /// of its light comes by detours. Fitted to light followed through haze without
    /// end and layers of it over black ground, as for the sun: off by a tenth, where
    /// to leave it out makes the glow around a lamp half as bright at one optical
    /// depth and a thirtieth at four.
    pub fn around_lamp(self, cos: f32, white: f32, depth: f32, Within { across, .. }: Within) -> f32 {
        let part = |share: f32, [more, less, lost, by, g, bends]: [f32; 6]| {
            if share <= 0.0 {
                return 0.0;
            }
            let found = more * depth / (1.0 + depth * (less + lost / across.max(1e-6).powf(by)));
            share * found * kept(white, depth) * hg(g / (1.0 + bends * depth), cos)
        };
        let dust = |g: f32| [3.78 * (1.0 - g), 0.119, 2.15, 0.67, 0.777 * g, 0.353];
        let drops = if self.round > 0.0 { [0.765, 0.317, 2.39, 0.46, 0.66, 0.06] } else { dust(DROPS[1]) };
        part(self.rest(), dust(self.g)) + part(self.round + self.through, drops)
    }

    /// Light that has only ever gone round droplets, more than one: it stays so
    /// close to the straight way that whatever stands there keeps it off too.
    pub fn rounds(self, cos: f32, white: f32, depth: f32, Within { near, .. }: Within) -> f32 {
        if self.round <= 0.0 {
            return 0.0;
        }
        let way = depth + near;
        let step = self.round * white * way;
        let (mut sum, mut share) = (0.0, self.round);
        for (i, &g) in DROP_POWS.iter().enumerate() {
            share *= step / (i + 2) as f32;
            sum += share * hg(g, cos);
        }
        (-depth).exp() * sum
    }
}

/// Mean cosine between the way from a lamp and that on which light arrives that
/// has wandered about in haze.
pub const ARRIVES: f32 = 0.75;

/// The same in a layer of haze that is `high` deep from top to bottom. Fitted to
/// light followed through 660 such layers, which take half of it over 20 m to
/// a kilometre and thin out by half every two to forty metres, with the sun 4 to
/// 60 degrees up: off by a twelfth on average.
fn dust_wandered(g: f32, cos: f32, white: f32, depth: f32, high: f32) -> f32 {
    let k = (1.0 - g).sqrt();
    let all = depth + 45.4 * high;
    let found = 1.78 * white * (1.0 - (-0.0853 * k * all).exp()) / (1.0 + 3.15 * k * depth);
    found * kept(white, all) * hg(0.877 * g / (1.0 + 0.0615 * k * all), cos)
}

/// The same for droplets, but for what `Phase::rounds` tells: off by a sixth,
/// where to leave out all that wanders makes fog three times too dark.
fn drops_wandered(cos: f32, white: f32, depth: f32, high: f32) -> f32 {
    let all = depth + 10.4 * high;
    let found = 1.42 * white * (1.0 - (-0.223 * all).exp()) / (1.0 + 1.08 * depth);
    found * kept(white, all) * hg(0.705 / (1.0 + 0.053 * all), cos)
}

/// Share of the light that is left after so many scatterings.
fn kept(white: f32, all: f32) -> f32 {
    1.0 / (1.0 + 0.5 * (1.0 - white) * all)
}

/// Sample a travel direction after scattering.
pub fn hg_sample(g: f32, d: V3, u: f32, v: f32) -> V3 {
    let cos = if g.abs() < 1e-3 {
        1.0 - 2.0 * u
    } else {
        let s = (1.0 - g * g) / (1.0 - g + 2.0 * g * u);
        (1.0 + g * g - s * s) / (2.0 * g)
    };
    let r = (1.0 - cos * cos).max(0.0).sqrt();
    let (s, c) = (TAU * v).sin_cos();
    let (a, b) = d.basis();
    (a * (r * c) + b * (r * s) + d * cos).norm()
}

/// Wisps are this long, as a share of the way that light gets in the haze on
/// average, and so many times as long as high. In fog they are as large as a
/// bush, in the haze of a summer's day as a hill.
const WISP: f32 = 0.09;
const FLAT: f32 = 2.5;
/// Finer wisps in them: layers, each so many times as strong as the last, and
/// the standard deviation of all of them.
const LAYERS: u32 = 3;
const FINER: f32 = 0.6;
const SPREAD: f32 = 0.29;

/// One scattering event picked along a ray segment.
pub struct Scatter {
    pub p: V3,
    /// Throughput multiplier for light scattered towards the viewer at `p`.
    pub weight: V3,
    pub phase: Phase,
    pub within: Option<Within>,
}

/// What a scattering event is in.
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Medium {
    /// A cloud, by its number.
    Cloud(u32),
    /// Haze that the lens sees, straight or in a mirror.
    Haze,
    /// Haze that something else is lit by.
    Blunt,
}

/// The same, and how deep that is: a cloud all along the line of sight on which
/// the event is seen, as density times length, and haze from top to bottom, as
/// optical depth.
#[derive(Copy, Clone)]
pub struct Within {
    pub of: Medium,
    pub across: f32,
    /// Optical depth of haze up to there.
    pub near: f32,
}

/// A stretch of haze that light crosses.
pub struct Way {
    o: V3,
    d: V3,
    len: f32,
    scatter: V3,
    /// What the haze takes per cm, by colour and on the whole.
    takes: V3,
    e: f32,
    gray_takes: bool,
    gray_scatter: bool,
    pub phase: Phase,
    /// Optical depth for unit extinction at the base height, and the logarithm
    /// by which the haze thins out from end to end.
    depth: f32,
    thins: f32,
    wisps: f32,
    drift: V3,
}

impl Way {
    pub fn new(h: &Haze, o: V3, d: V3, len: f32) -> Way {
        // Far enough that uniform haze saturates, near enough for f32.
        let len = len.min(4e6);
        let (depth, thins) = haze_along(h, o, d, len);
        let takes = h.scatter + h.absorb;
        let gray_takes = takes.x == takes.y && takes.y == takes.z;
        let gray_scatter = h.scatter.x == h.scatter.y && h.scatter.y == h.scatter.z;
        let e = if gray_takes { takes.x } else { takes.luma() }.max(1e-12);
        Way { o, d, len, scatter: h.scatter, takes, e, gray_takes, gray_scatter, phase: Phase::of_haze(h), depth, thins, wisps: h.wisps, drift: h.drift }
    }

    /// Share of light that gets through.
    pub fn passes(&self) -> V3 {
        if self.gray_takes {
            V3::splat((-self.takes.x * self.depth).exp())
        } else {
            self.takes.map(|e| (-e * self.depth).exp())
        }
    }

    /// For light scattered on the way as far as `near` in it, in haze that would
    /// be `high` cm deep if it were even.
    pub fn within(&self, near: f32, high: f32) -> Within {
        let of = if self.phase.round > 0.0 { Medium::Haze } else { Medium::Blunt };
        Within { of, across: self.e * high, near }
    }

    /// Light that has come this way or near it to a point `within` a line of sight
    /// and goes on along that at `cos`, for a lamp that would send one if there
    /// were no haze: by detours of the kind `of`.
    pub fn detours(&self, of: fn(Phase, f32, f32, f32, Within) -> f32, within: Within, cos: f32) -> V3 {
        let by = |scatter: f32, takes: f32| of(self.phase, cos, scatter / takes.max(1e-12), takes * self.depth, within);
        let (s, t) = (self.scatter, self.takes);
        if self.gray_takes && self.gray_scatter {
            V3::splat(by(s.x, t.x))
        } else {
            v3(by(s.x, t.x), by(s.y, t.y), by(s.z, t.z))
        }
    }

    /// True when the segment has positive optical depth.
    #[inline(always)]
    pub fn has_depth(&self) -> bool {
        1.0 - (-self.e * self.depth).exp() > 0.0
    }

    /// Distances and optical depths of points along the way, without computing
    /// throughput weights or wisp noise.
    pub fn positions(&self, u: Fx8) -> (Fx8, Fx8) {
        let total = 1.0 - (-self.e * self.depth).exp();
        if total <= 0.0 {
            return (Fx8::zero(), Fx8::zero());
        }
        let target = -(Fx8::one() - u * total).ln() * (1.0 / self.e);
        let t = crossed(self.thins, target * (1.0 / self.depth.max(1e-20))) * self.len;
        (t, target * self.e)
    }

    /// Points on the way, one for every `u` in [0, 1), where the haze scatters
    /// most: how far they are, their world positions, the throughput for light
    /// that it scatters there to the start, and the optical depth up to there.
    pub fn points_at(&self, u: Fx8) -> (Fx8, V3x8, V3x8, Fx8) {
        let total = 1.0 - (-self.e * self.depth).exp();
        if total <= 0.0 {
            return (Fx8::zero(), V3x8::splat(self.o), V3x8::zero(), Fx8::zero());
        }
        let inv_e = 1.0 / self.e;
        let target = -(Fx8::one() - u * total).ln() * inv_e;
        let t = crossed(self.thins, target * (1.0 / self.depth.max(1e-20))) * self.len;
        let at = self.at(t);
        let base = V3x8::splat(self.scatter * (total * inv_e));
        let weight = if self.gray_takes {
            base
        } else {
            (V3x8::splat(V3::splat(self.e) - self.takes) * target).exp() * base
        };
        let weight = if self.wisps == 0.0 { weight } else { weight * self.thick(at) };
        (t, at, weight, target * self.e)
    }

    /// Points on the way, one for every `u` in [0, 1), where the haze scatters
    /// most: how far they are, the throughput for light that it scatters there to
    /// the start, and the optical depth up to there.
    #[cfg(test)]
    pub fn points(&self, u: Fx8) -> (Fx8, V3x8, Fx8) {
        let (t, _, weight, near) = self.points_at(u);
        (t, weight, near)
    }

    /// How much more haze there is at some places than on the whole. Only the
    /// light that it scatters tells: over a long way it takes as much as if it
    /// were even.
    fn thick(&self, p: V3x8) -> Fx8 {
        if self.wisps == 0.0 {
            return Fx8::one();
        }
        let fine = self.e / WISP;
        let q = (p - V3x8::splat(self.drift)) * V3x8::splat(v3(fine, fine * FLAT, fine));
        let more = wisp_fbm(q) * (self.wisps / SPREAD);
        (more + 1.0).max(Fx8::splat(0.1))
    }

    pub fn at(&self, t: Fx8) -> V3x8 {
        V3x8::splat(self.o) + V3x8::splat(self.d) * t
    }
}

/// Unfiltered `LAYERS`-octave gradient fBm matching
/// `em_field::noise::fbm::<false>(p, Fx8::zero(), LAYERS, FINER).v`, hoisting
/// lattice-hash terms and corner offsets out of the eight corners.
#[inline(always)]
fn wisp_fbm(p: V3x8) -> Fx8 {
    const M: [[f32; 3]; 3] = [
        [0.788_078, -0.208_106, 0.579_331],
        [0.521_089, 0.726_561, -0.447_857],
        [-0.327_717, 0.654_829, 0.681_029],
    ];
    let mut q = V3x8::new(
        p.x * M[0][0] + p.y * M[0][1] + p.z * M[0][2],
        p.x * M[1][0] + p.y * M[1][1] + p.z * M[1][2],
        p.x * M[2][0] + p.y * M[2][1] + p.z * M[2][2],
    );
    let fade = |t: Fx8| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let one = Ix8::splat(1);
    let (px, py, pz) = (Ix8::splat(0x27d4_eb2f), Ix8::splat(0x1656_67b1), Ix8::splat(0x9e37_79b1u32 as i32));
    let mix = Ix8::splat(0x85eb_ca77u32 as i32);
    let mask = Ix8::splat(1023);
    let k = Fx8::splat(1.0 / 512.0);
    let neg1 = Fx8::splat(-1.0);
    let shift = V3x8::new(Fx8::splat(17.13), Fx8::splat(-9.71), Fx8::splat(31.37));
    let (mut sum, mut amp) = (Fx8::zero(), 1.25f32);
    for _ in 0..LAYERS {
        let fl = V3x8::new(q.x.floor(), q.y.floor(), q.z.floor());
        let (ix, iy, iz) = (fl.x.to_int(), fl.y.to_int(), fl.z.to_int());
        let (dx0, dy0, dz0) = (q.x - fl.x, q.y - fl.y, q.z - fl.z);
        let (dx1, dy1, dz1) = (dx0 - 1.0, dy0 - 1.0, dz0 - 1.0);
        let (u, v, w) = (fade(dx0), fade(dy0), fade(dz0));
        let (hx0, hx1) = (ix * px, (ix + one) * px);
        let (hy0, hy1) = (iy * py, (iy + one) * py);
        let (hz0, hz1) = (iz * pz, (iz + one) * pz);
        let (hxy00, hxy10, hxy01, hxy11) = (hx0 + hy0, hx1 + hy0, hx0 + hy1, hx1 + hy1);
        let dot = |hxy: Ix8, hz: Ix8, dx: Fx8, dy: Fx8, dz: Fx8| {
            let mut h = hxy + hz;
            h = (h ^ h.shr::<15>()) * mix;
            h = h ^ h.shr::<13>();
            let gx = (h & mask).to_float().mul_add(k, neg1);
            let gy = (h.shr::<10>() & mask).to_float().mul_add(k, neg1);
            let gz = (h.shr::<20>() & mask).to_float().mul_add(k, neg1);
            gx.mul_add(dx, gy.mul_add(dy, gz * dz))
        };
        let x00 = u.mix(dot(hxy00, hz0, dx0, dy0, dz0), dot(hxy10, hz0, dx1, dy0, dz0));
        let x10 = u.mix(dot(hxy01, hz0, dx0, dy1, dz0), dot(hxy11, hz0, dx1, dy1, dz0));
        let x01 = u.mix(dot(hxy00, hz1, dx0, dy0, dz1), dot(hxy10, hz1, dx1, dy0, dz1));
        let x11 = u.mix(dot(hxy01, hz1, dx0, dy1, dz1), dot(hxy11, hz1, dx1, dy1, dz1));
        sum = w.mix(v.mix(x00, x10), v.mix(x01, x11)).mul_add(Fx8::splat(amp), sum);
        q = q * 2.0 + shift;
        amp *= FINER;
    }
    sum
}

/// Haze along a way of length `len`: its optical depth for unit extinction at
/// the base height, and the logarithm by which it thins out from end to end.
fn haze_along(h: &Haze, o: V3, d: V3, len: f32) -> (f32, f32) {
    if !h.half_height.is_finite() {
        return (len, 0.0);
    }
    let [y0, y1] = [o.y, o.y + d.y * len].map(|y| (y - h.base).max(0.0) * std::f32::consts::LN_2 / h.half_height);
    let thins = y1 - y0;
    if thins.abs() < 1e-3 {
        return ((-0.5 * (y0 + y1)).exp() * len, 0.0);
    }
    (((-y0).exp() - (-y1).exp()) / thins * len, thins)
}

/// Share of a way through haze that thins out by `thins` after which a share
/// `q` of its optical depth has been crossed.
fn crossed(thins: f32, q: Fx8) -> Fx8 {
    if thins == 0.0 {
        q
    } else if thins < 0.0 {
        crossed(-thins, q.inv()).inv()
    } else {
        (-(Fx8::one() - q * (1.0 - (-thins).exp())).ln() * (1.0 / thins)).min(Fx8::one())
    }
}

/// Share of light that `len` of haze lets through.
pub fn through_haze(h: &Haze, o: V3, d: V3, len: f32) -> V3 {
    Way::new(h, o, d, len).passes()
}

/// Safe distance to step off a surface at `p`.
#[inline(always)]
pub fn offset(p: V3) -> f32 {
    1e-4 + p.map(f32::abs).max_comp() * 4e-6
}

/// `offset` for eight points.
#[inline(always)]
pub fn offsets(p: V3x8) -> Fx8 {
    p.x.abs().max(p.y.abs()).max(p.z.abs()) * 4e-6 + 1e-4
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3};

    #[test]
    fn phase_function_is_normalised_and_sampled_correctly() {
        for g in [-0.4, 0.0, 0.7] {
            let mut r = Rng::new(5);
            let n = 40_000;
            let (mut one, mut mean) = (0.0, 0.0);
            for _ in 0..n {
                one += hg(g, hg_sample(0.0, V3::Y, r.f(), r.f()).y) * 4.0 * PI / n as f32;
                mean += hg_sample(g, V3::Y, r.f(), r.f()).y / n as f32;
            }
            assert!((one - 1.0).abs() < 0.03 && (mean - g).abs() < 0.02, "g {g}: {one} {mean}");
        }
    }

    /// Eight evenly spread numbers.
    fn even() -> Fx8 {
        Fx8::from_array(std::array::from_fn(|k| (k as f32 + 0.5) / 8.0))
    }

    #[test]
    fn haze_scatters_what_it_removes() {
        let h = Haze { scatter: V3::splat(1e-3), absorb: V3::ZERO, g: 0.0, round: 0.0, through: 0.0, base: 0.0, half_height: 300.0, wisps: 0.0, drift: V3::ZERO };
        let way = Way::new(&h, v3(0.0, 100.0, 0.0), v3(0.8, 0.6, 0.0), 2000.0);
        let light = way.points(even()).1.x.to_array();
        assert!(light.iter().all(|w| (w + way.passes().x - 1.0).abs() < 1e-3), "{light:?}");
    }

    #[test]
    fn wisps_travel_with_the_wind_and_add_nothing_on_the_whole() {
        let haze = Haze { scatter: V3::splat(2e-4), absorb: V3::ZERO, g: 0.0, round: 0.0, through: 0.0, base: 0.0, half_height: f32::INFINITY, wisps: 0.0, drift: V3::ZERO };
        let wind = v3(130.0, 0.0, -40.0);
        let (now, later) = (Haze { wisps: 0.5, ..haze }, Haze { wisps: 0.5, drift: wind, ..haze });
        let light = |h: &Haze, o: V3| Way::new(h, o, V3::X, 6000.0).points(even()).1.x.to_array();
        let mut r = Rng::new(7);
        let (mut mean, mut square, n) = (0.0, 0.0, 4000);
        for _ in 0..n {
            let o = v3(r.f() * 1e5, r.f() * 1e3, r.f() * 1e5);
            let (a, b, c) = (light(&haze, o), light(&now, o), light(&later, o + wind));
            for l in 0..8 {
                let k = b[l] / a[l];
                mean += k / (8 * n) as f32;
                square += k * k / (8 * n) as f32;
                assert!((k - c[l] / a[l]).abs() < 0.02, "{k} at first, {} further on", c[l] / a[l]);
            }
        }
        let differ = (square - mean * mean).sqrt();
        assert!((mean - 1.0).abs() < 0.03 && (differ - 0.5).abs() < 0.08, "{mean} on the whole, {differ} apart");
    }

    #[test]
    fn haze_is_looked_at_where_it_is() {
        let h = Haze { scatter: V3::splat(2e-3), absorb: V3::ZERO, g: 0.0, round: 0.0, through: 0.0, base: 0.0, half_height: 50.0, wisps: 0.0, drift: V3::ZERO };
        for (o, d) in [(v3(0.0, 10.0, 0.0), v3(0.6, 0.8, 0.0)), (v3(0.0, 400.0, 0.0), v3(0.6, -0.8, 0.0)), (v3(0.0, 30.0, 0.0), V3::X)] {
            // Light removed up to the point looked at, against what was asked for.
            let way = Way::new(&h, o, d, 480.0);
            let whole = 1.0 - way.passes().x;
            for (u, t) in even().to_array().into_iter().zip(way.points(even()).0.to_array()) {
                let part = 1.0 - through_haze(&h, o, d, t).x;
                assert!((part / whole - u).abs() < 0.01, "{u}: {}", part / whole);
            }
        }
    }

    /// Achromatic haze fast paths match the general three-channel paths across
    /// transmittance, point sampling and multiple-scattering detours.
    #[test]
    fn achromatic_way_matches_general_path() {
        let h = Haze { scatter: V3::splat(8e-4), absorb: V3::splat(1e-4), g: 0.65, round: 0.3, through: 0.2, base: 0.0, half_height: 400.0, wisps: 0.0, drift: V3::ZERO };
        let gray = Way::new(&h, v3(0.0, 50.0, 0.0), v3(0.8, 0.6, 0.0), 1500.0);
        let mut general = Way::new(&h, v3(0.0, 50.0, 0.0), v3(0.8, 0.6, 0.0), 1500.0);
        general.gray_takes = false;
        general.gray_scatter = false;
        assert_eq!(gray.passes(), general.passes());
        let (t0, at0, w0, n0) = gray.points_at(even());
        let (t1, w1, n1) = general.points(even());
        assert!(gray.has_depth());
        assert!(!Way::new(&h, v3(0.0, 50.0, 0.0), V3::X, 0.0).has_depth());
        assert_eq!(t0.to_array(), t1.to_array());
        assert_eq!(at0.to_lanes(), gray.at(t0).to_lanes());
        assert_eq!(n0.to_array(), n1.to_array());
        for l in 0..8 {
            assert!((w0.lane(l) - w1.lane(l)).len() < 1e-6);
        }
        let within = gray.within(0.25, 600.0);
        for of in [Phase::rounds, Phase::wandered, Phase::around_lamp] {
            for cos in [-0.5, 0.4, 0.95] {
                assert_eq!(gray.detours(of, within, cos), general.detours(of, within, cos));
            }
        }
    }

    /// Hoisted wisp noise matches `em_field::noise::fbm` across arbitrary points.
    #[test]
    fn hoisted_wisp_fbm_matches_field_fbm() {
        let mut r = Rng::new(29);
        for _ in 0..400 {
            let pts: [V3; 8] = std::array::from_fn(|_| v3(r.range(-40.0, 40.0), r.range(-40.0, 40.0), r.range(-40.0, 40.0)));
            let p = V3x8::from_lanes(|l| pts[l]);
            let got = wisp_fbm(p);
            let want = em_field::noise::fbm::<false>(p, Fx8::zero(), LAYERS, FINER).v;
            assert!((got - want).abs().lt(Fx8::splat(2e-5)).all(), "{got:?} vs {want:?}");
        }
    }
}
