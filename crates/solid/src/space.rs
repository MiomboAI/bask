//! Planes, and the lines and points in which they meet, without a question of rounding [Trettner,
//! Nehring-Wirxel and Kobbelt, EMBER, 2022].
//!
//! All planes go through corners of the bodies that were brought in, whose places are whole
//! numbers. Whatever comes about later lies where such planes meet: a line is that of two planes
//! and a point that of a line and a plane, in fractions of whole numbers that never get longer,
//! however often a body is cut. Each of them is there once, however it came about, so what is in
//! one place has one number.

use crate::wide::{inverse, times, Long, PRIME, W};
use em_base::hash::Map;
use std::cmp::Ordering;
use std::ops::{Mul, Sub};

/// Places of corners are whole numbers between -REACH and REACH.
pub const REACH: i64 = 1 << 25;

#[derive(Clone)]
pub struct Plane {
    /// Where n·x + d is more than 0 is above. The first of `n` that is not 0 is more than that.
    pub n: [i64; 3],
    d: i128,
    nf: [f64; 3],
    df: f64,
}

/// The place x / w.
#[derive(Clone)]
pub struct Point {
    x: [W; 3],
    w: W,
    /// It is a corner, whose numbers are whole: these are `at`.
    whole: bool,
    /// The same but for rounding.
    pub at: [f64; 3],
    key: u64,
}

#[derive(Clone)]
pub struct Line {
    /// Two planes through it.
    planes: [u32; 2],
    /// The first number that is not 0 is more than that.
    pub way: [i128; 3],
    /// The product of any place on it with its way.
    moment: [W; 3],
    key: u64,
}

impl Line {
    fn new(planes: [u32; 2], way: [i128; 3], moment: [W; 3]) -> Line {
        let [x, y, z] = way.map(|v| W::of(v).rest());
        let [a, b, c] = moment.map(W::rest);
        let scale = [x, y, z].into_iter().find(|v| *v != 0).unwrap_or(1);
        Line { planes, way, moment, key: key([x, y, z, a, b, c], scale) }
    }
}

#[derive(Clone, Default)]
pub struct Space {
    pub planes: Vec<Plane>,
    pub lines: Vec<Line>,
    pub points: Vec<Point>,
    of_plane: Map<([i64; 3], i128), u32>,
    of_line: Map<u64, u32>,
    of_point: Map<u64, u32>,
    /// Where a line goes through a plane.
    met: Map<(u32, u32), u32>,
}

pub fn cross<T: Copy + Mul<Output = T> + Sub<Output = T>>(a: [T; 3], b: [T; 3]) -> [T; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn less(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// The product of two ways across planes, whose numbers may have twice as many digits.
pub fn across(a: [i64; 3], b: [i64; 3]) -> [i128; 3] {
    cross(a.map(i128::from), b.map(i128::from))
}

/// The sign of a whole number.
pub fn sign(a: i128) -> i32 {
    a.signum() as i32
}

/// Which of three numbers is the largest, whatever its sign.
pub fn main_axis(v: [i64; 3]) -> usize {
    (0..3).max_by_key(|&k| (v[k].unsigned_abs(), 3 - k)).expect("there are three")
}

/// A number for what is the same in all multiples of `v`, from remainders: that of equal things is
/// equal, and that of others nearly never.
fn key<const N: usize>(v: [u64; N], scale: u64) -> u64 {
    // Any numbers will do that nobody would hit upon.
    let by = [0x0a3c_59ac_2b1d_4e27, 0x1c69_b3f7_4ac4_ae35, 0x05d5_8a62_e3b8_0c4b, 0x1f83_d9ab_fb41_bd6b, 0x0be0_cd19_137e_2179, 0x1367_1f1b_5bf6_0d2f];
    times(v.into_iter().zip(by).fold(0, |sum, (v, k)| (sum + times(v, k)) % PRIME), inverse(scale))
}

/// The number that a thing has in a table, or a key that is free for it. Of two things with one
/// key the second has the next.
fn find(table: &Map<u64, u32>, mut key: u64, is: impl Fn(u32) -> bool) -> Result<u32, u64> {
    loop {
        match table.get(&key) {
            Some(&i) if is(i) => return Ok(i),
            Some(_) => key += 1,
            None => return Err(key),
        }
    }
}

impl Space {
    /// The plane through `p` across `n`, which is not 0, and whether that looks up.
    pub fn plane(&mut self, n: [i64; 3], p: [i64; 3]) -> (u32, bool) {
        let g = n.iter().fold(0, |g, v| divisor(g, v.unsigned_abs())) as i64;
        let up = n.iter().find(|v| **v != 0).is_some_and(|v| *v > 0);
        let n = n.map(|v| if up { v / g } else { -v / g });
        let d = -(0..3).map(|k| n[k] as i128 * p[k] as i128).sum::<i128>();
        (self.known_plane(&Plane { n, d, nf: n.map(|v| v as f64), df: d as f64 }), up)
    }

    fn known_plane(&mut self, plane: &Plane) -> u32 {
        let planes = &mut self.planes;
        *self.of_plane.entry((plane.n, plane.d)).or_insert_with(|| {
            planes.push(plane.clone());
            planes.len() as u32 - 1
        })
    }

    /// A plane through two corners of `plane` that goes along one of the axes.
    pub fn across(&mut self, plane: u32, ends: [u32; 2]) -> u32 {
        let [a, b] = ends.map(|p| self.whole(p));
        let mut axis = [0; 3];
        axis[main_axis(self.planes[plane as usize].n)] = 1;
        self.plane(cross(less(b, a), axis), a).0
    }

    /// The numbers of a corner.
    pub fn whole(&self, corner: u32) -> [i64; 3] {
        // The other kind of number holds them as they are.
        self.points[corner as usize].at.map(|v| v as i64)
    }

    pub fn corner(&mut self, p: [i64; 3]) -> u32 {
        self.known_point(Point::new(p.map(|v| W::of(v as i128)), W::of(1), true, p.map(|v| v as f64)))
    }

    fn known_point(&mut self, point: Point) -> u32 {
        find(&self.of_point, point.key, |i| self.points[i as usize].is(&point)).unwrap_or_else(|free| {
            self.points.push(point);
            self.of_point.insert(free, self.points.len() as u32 - 1);
            self.points.len() as u32 - 1
        })
    }

    /// The line in which two planes meet, unless they never do.
    pub fn line(&mut self, a: u32, b: u32) -> Option<u32> {
        let [p, q] = [a, b].map(|i| &self.planes[i as usize]);
        let mut way = across(p.n, q.n);
        let first = way.iter().position(|v| *v != 0)?;
        let mut moment = [0, 1, 2].map(|k| W::product(q.n[k] as i128, p.d) - W::product(p.n[k] as i128, q.d));
        if way[first] < 0 {
            way = way.map(|v| -v);
            moment = moment.map(|m| -m);
        }
        Some(self.known_line(Line::new([a, b], way, moment)))
    }

    /// The line from one corner to one further along it, in which these planes meet.
    pub fn side_line(&mut self, ends: [u32; 2], planes: [u32; 2]) -> u32 {
        let [a, b] = ends.map(|p| self.whole(p));
        let way = less(b, a);
        self.known_line(Line::new(planes, way.map(i128::from), cross(a, way).map(|m| W::of(m as i128))))
    }

    fn known_line(&mut self, line: Line) -> u32 {
        let within = |i: u32| self.lines[i as usize].planes.iter().all(|p| line.lies_in(&self.planes[*p as usize]));
        find(&self.of_line, line.key, within).unwrap_or_else(|free| {
            self.lines.push(line);
            self.of_line.insert(free, self.lines.len() as u32 - 1);
            self.lines.len() as u32 - 1
        })
    }

    /// A plane through a line that is not `plane`.
    pub fn beside(&self, line: u32, plane: u32) -> u32 {
        let [a, b] = self.lines[line as usize].planes;
        if a == plane { b } else { a }
    }

    /// Where a line goes through a plane that it does not lie in or beside.
    pub fn meet(&mut self, line: u32, plane: u32) -> u32 {
        if let Some(point) = self.met.get(&(line, plane)) {
            return *point;
        }
        let point = self.lines[line as usize].meet(&self.planes[plane as usize]);
        let point = self.known_point(point);
        self.met.insert((line, plane), point);
        point
    }

    /// 1 for a point above a plane, -1 below it, 0 on it.
    pub fn side(&self, plane: u32, point: u32) -> i32 {
        let (q, p) = (&self.planes[plane as usize], &self.points[point as usize]);
        let near = q.side_of(p.at);
        if near != 0 { near } else { q.exactly(p) }
    }

    /// The same for many places, each of which is that of a point.
    pub fn sides<'b>(&self, plane: u32, [x, y, z]: [&[f64]; 3], points: impl Iterator<Item = &'b u32>, out: &mut Vec<i32>) {
        let q = &self.planes[plane as usize];
        out.clear();
        out.extend(x.iter().zip(y).zip(z).map(|((x, y), z)| q.side_of([*x, *y, *z])));
        for (side, point) in out.iter_mut().zip(points).filter(|s| *s.0 == 0) {
            *side = q.exactly(&self.points[*point as usize]);
        }
    }

    /// 1 if all of a box between two corners is surely above a plane, -1 if it is below, or else 0.
    pub fn apart(&self, plane: u32, [low, high]: &[[f64; 3]; 2]) -> i32 {
        let q = &self.planes[plane as usize];
        // More than what is rounded anywhere on the net.
        let slack = 1e-14 * REACH as f64 * q.nf.iter().map(|n| n.abs()).sum::<f64>();
        let height = |most: bool| (0..3).map(|k| q.nf[k] * if (q.nf[k] > 0.0) == most { high[k] } else { low[k] }).sum::<f64>() + q.df;
        (height(false) > slack) as i32 - (height(true) < -slack) as i32
    }

    /// Which of two points is further along axis `k`.
    pub fn compare(&self, a: u32, b: u32, k: usize) -> Ordering {
        if a == b {
            return Ordering::Equal;
        }
        let [p, q] = [a, b].map(|i| &self.points[i as usize]);
        let (d, e) = (p.at[k] - q.at[k], 2e-15 * (p.at[k].abs() + q.at[k].abs()));
        if d.abs() > e {
            return d.total_cmp(&0.0);
        }
        (Long::from(p.x[k]) * q.w - Long::from(q.x[k]) * p.w).sign().cmp(&0)
    }

    /// The order of points along any line that goes where its first number leads.
    pub fn order(&self, a: u32, b: u32) -> Ordering {
        (0..3).map(|k| self.compare(a, b, k)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
    }

    /// 1 if three points turn from axis `i` towards axis `j`, -1 if they turn back, 0 if they are in
    /// one line as seen along the third.
    pub fn turn(&self, [i, j]: [usize; 2], [a, b, c]: [u32; 3]) -> i32 {
        let [p, q, r] = [a, b, c].map(|i| &self.points[i as usize]);
        let (x, y) = ([q.at[i] - p.at[i], r.at[i] - p.at[i]], [q.at[j] - p.at[j], r.at[j] - p.at[j]]);
        let twice = x[0] * y[1] - x[1] * y[0];
        // As far as rounding may have moved the three, and how long the sides are.
        let near = 1e-15 * [p, q, r].iter().fold(0.0, |m: f64, p| m.max(p.at[i].abs()).max(p.at[j].abs()));
        let long = x[0].abs() + x[1].abs() + y[0].abs() + y[1].abs();
        if twice.abs() > 4.0 * near * (long + near) {
            return if twice > 0.0 { 1 } else { -1 };
        }
        let product = |a: &Point, b: &Point, c: &Point| (Long::from(a.x[i]) * b.x[j] - Long::from(b.x[i]) * a.x[j]) * c.w;
        (product(p, q, r) + product(q, r, p) + product(r, p, q)).sign()
    }

    /// Take in what another space has: numbers for its planes, lines and points here. Only those
    /// points are taken that are asked for.
    pub fn take(&mut self, other: &Space, points: impl Iterator<Item = u32>) -> Taken {
        let planes: Vec<u32> = other.planes.iter().map(|p| self.known_plane(p)).collect();
        let lines = other.lines.iter().map(|l| self.known_line(Line { planes: l.planes.map(|p| planes[p as usize]), ..l.clone() })).collect();
        let mut taken = Taken { planes, lines, points: vec![u32::MAX; other.points.len()] };
        for p in points {
            if taken.points[p as usize] == u32::MAX {
                taken.points[p as usize] = self.known_point(other.points[p as usize].clone());
            }
        }
        taken
    }
}

/// A place on an edge, for a look around: longer numbers than those of points, and as exact.
pub struct Spot {
    x: [Long; 3],
    w: Long,
    pub at: [f64; 3],
}

impl Space {
    /// The place between two points that divides what is between them as `parts` say.
    pub fn between(&self, [a, b]: [u32; 2], parts: [i64; 2]) -> Spot {
        let [p, q] = [a, b].map(|i| &self.points[i as usize]);
        let [s, t] = parts.map(|n| W::of(n as i128));
        let [u, v] = parts.map(|n| n as f64 / (parts[0] + parts[1]) as f64);
        Spot {
            x: [0, 1, 2].map(|k| Long::from(p.x[k]) * q.w * s + Long::from(q.x[k]) * p.w * t),
            w: Long::from(p.w) * q.w * W::of((parts[0] + parts[1]) as i128),
            at: [0, 1, 2].map(|k| u * p.at[k] + v * q.at[k]),
        }
    }

    /// How far above a plane a place is, times what no other plane changes.
    pub fn height(&self, plane: u32, spot: &Spot) -> Long {
        let q = &self.planes[plane as usize];
        (0..3).fold(spot.w * W::of(q.d), |sum, k| sum + spot.x[k] * W::of(q.n[k] as i128))
    }

    /// 1 if a point is further along `way`, whose numbers are small, than a place, -1 if less far.
    pub fn further(&self, way: [i64; 3], point: u32, spot: &Spot) -> i32 {
        let p = &self.points[point as usize];
        let about = (0..3).map(|k| way[k] as f64 * (p.at[k] - spot.at[k])).sum::<f64>();
        if about.abs() > 1.0 {
            return if about > 0.0 { 1 } else { -1 };
        }
        let own = (0..3).fold(W::default(), |sum, k| sum + p.x[k] * way[k] as i128);
        let other = (0..3).fold(Long::from(W::default()), |sum, k| sum + spot.x[k] * W::of(way[k] as i128));
        (spot.w * own - other * p.w).sign()
    }
}

/// What the numbers of one space are in another.
pub struct Taken {
    pub planes: Vec<u32>,
    pub lines: Vec<u32>,
    pub points: Vec<u32>,
}

/// The largest number that divides both.
fn divisor(a: u64, b: u64) -> u64 {
    if a == 0 || b == 0 {
        return a | b;
    }
    // Twos are what both have in common or do not matter.
    let (twos, mut a, mut b) = ((a | b).trailing_zeros(), a >> a.trailing_zeros(), b >> b.trailing_zeros());
    while a != b {
        (a, b) = (a.min(b), a.abs_diff(b));
        b >>= b.trailing_zeros();
    }
    a << twos
}

impl Plane {
    /// 1 for a place above it, -1 below it, and 0 if rounding leaves that open.
    #[inline(always)]
    fn side_of(&self, p: [f64; 3]) -> i32 {
        let t = [self.nf[0] * p[0], self.nf[1] * p[1], self.nf[2] * p[2]];
        let (v, e) = (t[0] + t[1] + t[2] + self.df, 2e-15 * (t[0].abs() + t[1].abs() + t[2].abs() + self.df.abs()));
        (v > e) as i32 - (v < -e) as i32
    }

    fn exactly(&self, p: &Point) -> i32 {
        if p.whole {
            return sign((0..3).map(|k| self.n[k] as i128 * p.at[k] as i64 as i128).sum::<i128>() + self.d);
        }
        (0..3).fold(p.w * self.d, |sum, k| sum + p.x[k] * self.n[k] as i128).sign()
    }
}

impl Point {
    fn new(x: [W; 3], w: W, whole: bool, at: [f64; 3]) -> Point {
        Point { x, w, whole, at, key: key(x.map(W::rest), w.rest().max(1)) }
    }

    fn is(&self, o: &Point) -> bool {
        self.x.iter().zip(&o.x).all(|(a, b)| Long::from(*a) * o.w == Long::from(*b) * self.w)
    }
}

impl Line {
    /// The x and w of the place where it goes through a plane. If it never does, w is 0, and if it
    /// lies in it, so is x.
    fn through(&self, plane: &Plane) -> ([W; 3], W) {
        let (n, way, m) = (plane.n.map(i128::from), self.way, &self.moment);
        let x = [0, 1, 2].map(|k| {
            let [i, j] = [(k + 1) % 3, (k + 2) % 3];
            m[j] * n[i] - m[i] * n[j] - W::product(way[k], plane.d)
        });
        (x, (0..3).fold(W::default(), |sum, k| sum + W::product(way[k], n[k])))
    }

    fn lies_in(&self, plane: &Plane) -> bool {
        let (x, w) = self.through(plane);
        w.sign() == 0 && x.iter().all(|x| x.sign() == 0)
    }

    fn meet(&self, plane: &Plane) -> Point {
        let (x, w) = self.through(plane);
        let (x, w) = if w.sign() < 0 { (x.map(|x| -x), -w) } else { (x, w) };
        let real = w.real();
        Point::new(x, w, false, x.map(|x| x.real() / real))
    }
}
