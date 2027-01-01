//! Means over neighbours on one surface.

use super::table::{Grid, Lines, Table};
use em_base::{par, Fx8, Mx8, V3x8, LANES};

/// What neighbours in a line count from the first to the last. Any four of them
/// share out what there is to look at; of five the first and the last look the
/// same way and count half.
pub const ONCE: [f32; 5] = [0.5, 1.0, 1.0, 1.0, 0.5];
/// The same taken twice, which leaves no trace of the pattern where light changes
/// evenly.
pub const TWICE: [f32; 9] = [0.25, 1.0, 2.0, 3.0, 3.5, 3.0, 2.0, 1.0, 0.25];

/// Lines that are worked out together: those of a tile.
const LINES: usize = TILE;
/// Places along the side of a tile.
pub const TILE: usize = LANES;

/// Number of an item where there is nothing, and outside of the picture.
pub const NOTHING: f32 = -1.0;
pub const BEYOND: f32 = -2.0;

/// What is seen at eight places.
#[derive(Copy, Clone)]
pub struct Sites {
    pub p: V3x8,
    /// Number of the item, or one below zero.
    pub item: Fx8,
    pub n: V3x8,
    /// GGX width of its gloss; less than none if there is more to it than gloss.
    width: Fx8,
}

impl Sites {
    pub fn new(p: V3x8, item: Fx8, n: V3x8, width: Fx8, bare: Mx8) -> Sites {
        Sites { p, item, n, width: bare.select(width, -width - 1e-6) }
    }

    #[inline(always)]
    pub fn of([x, y, z, item, nx, ny, nz, width]: [Fx8; 8]) -> Sites {
        Sites { p: V3x8::new(x, y, z), item, n: V3x8::new(nx, ny, nz), width }
    }

    pub fn columns(&self) -> [Fx8; 8] {
        [self.p.x, self.p.y, self.p.z, self.item, self.n.x, self.n.y, self.n.z, self.width]
    }

    /// Places of the sky, all of which are alike.
    pub const NOTHING: [f32; 8] = [0.0, 0.0, 0.0, NOTHING, 0.0, 1.0, 0.0, 0.0];

    /// Where something is seen.
    #[inline(always)]
    pub fn some(&self) -> Mx8 {
        self.item.ge(Fx8::zero())
    }

    /// Where there is nothing but gloss.
    #[inline(always)]
    pub fn bare(&self) -> Mx8 {
        self.width.ge(Fx8::zero())
    }

    #[inline(always)]
    pub fn width(&self) -> Fx8 {
        self.width.abs()
    }

    /// Which `others` lie on the same surface: they are part of the same thing,
    /// face about the same way and lie about in its plane.
    #[inline(always)]
    pub fn alike(&self, others: &Sites) -> Mx8 {
        self.holds(others.item, others.p) & self.n.dot(others.n).gt(Fx8::splat(0.9))
    }

    /// Do points `p` of `item` lie about in the planes of these places?
    #[inline(always)]
    pub fn holds(&self, item: Fx8, p: V3x8) -> Mx8 {
        let way = p - self.p;
        let off = way.dot(self.n);
        self.item.eq(item) & (off * off).le(way.len2() * 0.06 + 1e-6)
    }
}

/// Marks for tiles of eight by eight places.
pub struct Tiles {
    w: usize,
    of: Vec<bool>,
}

impl Tiles {
    pub fn new(g: &Grid, of: Vec<bool>) -> Tiles {
        Tiles { w: g.w.div_ceil(TILE), of }
    }

    /// That of the place `(x, y)`.
    #[inline(always)]
    pub fn at(&self, x: usize, y: usize) -> bool {
        self.of[y / TILE * self.w + x / TILE]
    }

    pub fn any(&self) -> bool {
        self.of.contains(&true)
    }

    /// Those that are not marked.
    pub fn others(&self) -> Tiles {
        Tiles { w: self.w, of: self.of.iter().map(|t| !t).collect() }
    }

    /// These and all their neighbours.
    pub fn grown(&self) -> Tiles {
        let h = self.of.len() / self.w;
        let near = |i: usize, n: usize| i.saturating_sub(1)..(i + 2).min(n);
        let any = |x: usize, y: usize| near(y, h).any(|y| near(x, self.w).any(|x| self.of[y * self.w + x]));
        Tiles { w: self.w, of: (0..self.of.len()).map(|i| any(i % self.w, i / self.w)).collect() }
    }
}

/// Means over the neighbours of each place that lie `apart` from each other on the
/// same surface, along lines and then across; `counts` tells what each counts.
/// Only the tiles that are `wanted` get any, if so told.
pub fn smooth<const N: usize>(sites: &Table<8>, of: &Table<N>, counts: &[f32], apart: usize, wanted: Option<&Tiles>) -> Table<N> {
    let more = wanted.map(Tiles::grown);
    let along = pass(sites, of, counts, (apart, 0), more.as_ref(), |_, _| Fx8::one(), Fx8::recip);
    pass(sites, &along, counts, (0, apart), wanted, |_, _| Fx8::one(), Fx8::recip)
}

/// Which share of all neighbours that such a mean is taken over lies on the surface of
/// each place, in the tiles that are `wanted`.
pub fn company(sites: &Table<8>, counts: &[f32], wanted: &Tiles) -> Table<1> {
    let per = |_| Fx8::splat(1.0 / counts.iter().sum::<f32>());
    let along = pass(sites, &Table::new(sites.g, [1.0]), counts, (1, 0), Some(&wanted.grown()), |_, _| Fx8::one(), per);
    pass(sites, &along, counts, (0, 1), Some(wanted), |_, _| Fx8::one(), per)
}

/// Means of shares from farther away, but only of such as differ by less than `alike`.
/// `of` are three parts and then what each is a part of.
pub fn even_out(sites: &Table<8>, of: &Table<6>, counts: &[f32], alike: f32, wanted: &Tiles) -> Table<6> {
    let share = |[a, b, c, all_a, all_b, all_c]: &[Fx8; 6]| (*a + *b + *c) / (*all_a + *all_b + *all_c).max(Fx8::splat(1e-6));
    let near = |a: &[Fx8; 6], b: &[Fx8; 6]| ((share(a) - share(b)).abs() * (-1.0 / alike) + 1.0).max(Fx8::zero());
    let along = pass(sites, of, counts, (4, 0), Some(wanted), near, Fx8::recip);
    pass(sites, &along, counts, (0, 4), Some(wanted), near, Fx8::recip)
}

/// `near` tells how much each counts by what is known of them, and `per` one over what
/// their sum is divided by.
fn pass<const N: usize>(
    sites: &Table<8>,
    of: &Table<N>,
    counts: &[f32],
    (dx, dy): (usize, usize),
    wanted: Option<&Tiles>,
    near: impl Fn(&[Fx8; N], &[Fx8; N]) -> Fx8 + Sync,
    per: impl Fn(Fx8) -> Fx8 + Sync,
) -> Table<N> {
    let g = sites.g;
    let mut out = Table::new(g, [0.0; N]);
    let reach = counts.len() / 2;
    let work = |k: usize, mut out: Lines<N>| {
        for j in 0..out.len() {
            let y = k * LINES + j;
            // Those above the first line and below the last are left out.
            let around = counts.iter().enumerate().filter_map(|(i, c)| {
                let y = (y + i * dy).checked_sub(reach * dy).filter(|y| *y < g.h)?;
                Some((Fx8::splat(*c), (i * dx) as isize - (reach * dx) as isize, y))
            });
            let around: Vec<_> = around.collect();
            for x in (0..g.w).step_by(LANES).filter(|x| wanted.is_none_or(|w| w.at(*x, y))) {
                let (own, known) = (Sites::of(sites.along(x as isize, y)), of.along(x as isize, y));
                let (mut sum, mut count) = ([Fx8::zero(); N], Fx8::splat(1e-9));
                for (c, by, y) in &around {
                    let x = x as isize + by;
                    let other = of.along(x, *y);
                    let w = own.alike(&Sites::of(sites.along(x, *y))).select(*c * near(&known, &other), Fx8::zero());
                    count += w;
                    for (s, v) in sum.iter_mut().zip(other) {
                        *s = v.mul_add(w, *s);
                    }
                }
                let per = per(count);
                out.put_along(x, j, sum.map(|s| s * per));
            }
        }
    };
    let parts = out.parts(LINES);
    if g.w * g.h < 16_384 || par::threads() <= 1 {
        parts.into_iter().enumerate().for_each(|(k, out)| work(k, out));
    } else {
        par::map_into(parts, work);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::V3;

    /// A flat wall whose right part from `edge` on belongs to another thing.
    fn wall(g: Grid, edge: usize) -> Table<8> {
        let mut sites = Table::new(g, Sites::NOTHING);
        for (k, mut lines) in sites.parts(TILE).into_iter().enumerate() {
            for (j, x) in (0..lines.len()).flat_map(|j| (0..g.w).map(move |x| (j, x))) {
                let item = (x >= edge) as u32 as f32;
                lines.put_one((x, j), [x as f32, (k * TILE + j) as f32, 0.0, item, 0.0, 0.0, 1.0, 0.0]);
            }
        }
        sites
    }

    fn filled(g: Grid, of: impl Fn(usize, usize) -> f32) -> Table<1> {
        let mut t = Table::new(g, [0.0]);
        for (k, mut lines) in t.parts(TILE).into_iter().enumerate() {
            for (j, x) in (0..lines.len()).flat_map(|j| (0..g.w).map(move |x| (j, x))) {
                lines.put_one((x, j), [of(x, k * TILE + j)]);
            }
        }
        t
    }

    #[test]
    fn a_mean_stays_on_its_surface() {
        let g = Grid::new(40, 24, 8);
        let light = filled(g, |x, _| if x < 17 { 1.0 } else { 5.0 });
        let out = smooth(&wall(g, 17), &light, &TWICE, 1, None);
        for (x, y) in [(16, 3), (17, 3), (0, 0), (39, 23)] {
            let own = if x < 17 { 1.0 } else { 5.0 };
            assert!((out.one(x, y)[0] - own).abs() < 1e-4, "{x} {y}: {:?}", out.one(x, y));
        }
        // Across the edge there is no company.
        let company = company(&wall(g, 17), &ONCE, &Tiles::new(&g, vec![true; 15]));
        let [middle, edge] = [8, 16].map(|x| company.one(x, 12)[0]);
        assert!((middle - 1.0).abs() < 1e-4 && (edge - 0.625).abs() < 1e-4, "{middle} {edge}");
    }

    #[test]
    fn a_mean_leaves_even_change_as_it_is_and_nothing_of_the_pattern() {
        let g = Grid::new(40, 40, 8);
        // Light that grows to the right, and on it one of four places that shines.
        let light = filled(g, |x, y| x as f32 + if (x % 4, y % 4) == (0, 0) { 16.0 } else { 0.0 });
        let out = smooth(&wall(g, 99), &light, &TWICE, 1, None);
        for (x, y) in [(16, 16), (17, 18), (22, 13), (19, 21)] {
            assert!((out.one(x, y)[0] - (x as f32 + 1.0)).abs() < 1e-3, "{x} {y}: {:?}", out.one(x, y));
        }
    }

    #[test]
    fn points_beside_a_plane_do_not_lie_on_it() {
        let own = Sites::new(V3x8::zero(), Fx8::one(), V3x8::splat(V3::Z), Fx8::zero(), Mx8::splat(false));
        let at = |z: f32| own.holds(Fx8::one(), V3x8::splat(V3::new(3.0, 0.0, z))).any();
        assert!(at(0.5) && !at(1.0));
        assert!(!own.holds(Fx8::zero(), V3x8::zero()).any());
    }
}
