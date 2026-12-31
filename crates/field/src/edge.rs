//! Round edges: where the surfaces of two bodies meet, an arc goes from one to the other.

use crate::graph::{Bin, Graph, Un, N};
use crate::program::SAME;
use em_base::{hash, v3, V3};

/// A round edge between two surfaces.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Edge {
    of: [N; 2],
    radius: N,
    /// Which way it faces.
    way: [N; 3],
}

impl Graph {
    /// The larger of `a` and `b`, but with an arc of radius `r` from the surface of one to
    /// that of the other instead of an edge. Edges that they have themselves stay as they
    /// are, sharp or round.
    ///
    /// It is an arc to the last digit between planes, and where round bodies meet a plane or
    /// each other at the same angle all along. Where that angle changes the arc is drawn
    /// between the two planes that touch the surfaces there.
    pub fn round(&mut self, a: N, b: N, r: N) -> N {
        if self.constant(r).is_some_and(|r| r <= 0.0) {
            return self.bin(Bin::Max, a, b);
        }
        let [a, b] = [a, b].map(|n| self.simple(n));
        if [a, b].iter().any(|n| self.even(*n)) {
            return self.bin(Bin::Max, a, b);
        }
        for (n, other) in [(a, b), (b, a)] {
            if let Some((op, two)) = self.sharp_edge(n, other, r) {
                let [x, y] = two.map(|n| self.round(n, other, r));
                return self.bin(op, x, y);
            }
            // An arc must not look deeper into another one than to the middle of that.
            if let Some(Edge { of, radius, .. }) = self.smaller(n, r) {
                let [x, y] = of.map(|n| self.round(n, other, r));
                return self.round(x, y, radius);
            }
        }
        match self.arc_between(a, b, r) {
            Some(arc) => arc,
            None => self.bin(Bin::Max, a, b),
        }
    }

    /// What has the same surface as `n` and is simpler, if there is such a thing: of the larger
    /// or the smaller of two often only one has any.
    fn simple(&mut self, n: N) -> N {
        let n = self.bare(n);
        let Some((op, [a, b])) = self.fold(n) else { return n };
        let [a, b] = [a, b].map(|n| self.bare(n));
        // What is never below nothing adds nothing to a body, and what always is takes nothing
        // away from one.
        let idle = |n: N| if op == Bin::Min { self.range(n)[0] >= 0.0 } else { self.range(n)[1] < 0.0 };
        match (a == b || idle(b), idle(a)) {
            (true, _) => self.simple(a),
            (_, true) => self.simple(b),
            _ => n,
        }
    }

    /// Whether `n` has no surface, being on one side of nothing everywhere.
    fn even(&self, n: N) -> bool {
        let [least, most] = self.range(n);
        least >= 0.0 || most <= 0.0
    }

    /// The largest radius that there is room for between `a` and `b`: that of an arc that
    /// goes as deep into one of them as it is thick.
    pub fn room(&mut self, a: N, b: N) -> f32 {
        let deep = [a, b].map(|n| {
            let n = self.simple(n);
            self.plane(n).map_or(f32::INFINITY, |(n, _)| -self.range(n)[0])
        });
        deep[0].min(deep[1])
    }

    /// `n` as one of two surfaces that have an edge together, if an arc of radius `r` to
    /// `other` may come to that. It does not come to both sides of a plate at once, so these
    /// are one.
    fn sharp_edge(&mut self, n: N, other: N, r: N) -> Option<(Bin, [N; 2])> {
        let (op, [a, b]) = self.fold(n)?;
        if let (Some((p, m)), Some((q, n)), Some((_, way)), Some(r)) = (self.plane(a), self.plane(b), self.plane(other), self.constant(r)) {
            // Where the slopes of two cancel their sum is the same everywhere.
            let (c, thick) = (self.dot(m, n), self.sum(p, q));
            if self.constant(c).is_some_and(|c| c < -0.9999) {
                // The sharper the wedge the deeper it is where the arc ends.
                let lean = self.dot(m, way);
                let deep = r * (1.0 + self.constant(lean).map_or(1.0, f32::abs));
                if self.compile(&[thick]).eval_points(&[V3::ZERO], 0.0)[0] < -1.9999 * deep {
                    return None;
                }
            }
        }
        Some((op, [a, b]))
    }

    /// The round edge that `n` is, if its radius is less than `r`.
    fn smaller(&self, n: N, r: N) -> Option<Edge> {
        let edge = self.round.get(&n)?;
        (self.constant(edge.radius)? < self.constant(r)?).then_some(*edge)
    }

    /// The arc in the corner between the surfaces of `a` and `b`, which goes on as one of
    /// these where it has touched it. Nothing if the two do not meet.
    fn arc_between(&mut self, a: N, b: N, r: N) -> Option<N> {
        let [(a, m), (b, n)] = [self.plane(a)?, self.plane(b)?];
        let c = self.dot(m, n);
        if self.constant(c).is_some_and(|c| c.abs() > 0.9999) {
            return None;
        }
        // A wedge of less than 3 degrees gets its arc as if it had as many: to its end that
        // would be endlessly far.
        let [least, most] = [-0.999, 1.0].map(|k| self.k(k));
        let c = self.bin(Bin::Max, c, least);
        let c = self.bin(Bin::Min, c, most);
        let high = [self.sum(a, r), self.sum(b, r)];
        let far = self.arc(high[0], high[1], c);
        // Deep in both of them one turns over from facing as one to facing as the other. That
        // is no matter of the surface, but another arc may look there.
        let [half, zero, one, tiny] = [0.5, 0.0, 1.0, 1e-6].map(|k| self.k(k));
        let (apart, deep) = (self.sub(high[0], high[1]), self.sum(high[0], high[1]));
        let deep = self.un(Un::Neg, deep);
        let deep = self.mul(deep, half);
        let deep = self.bin(Bin::Max, deep, tiny);
        let over = self.div(apart, deep);
        let over = self.sum(over, half);
        let over = self.bin(Bin::Max, over, zero);
        let over = self.bin(Bin::Min, over, one);
        let sides = [over, self.sub(one, over)];
        let way = [0, 1, 2].map(|axis| self.across(far, [high[0], high[1], c], sides, [m[axis], n[axis]]));
        let all = self.sub(far, r);
        self.round.insert(all, Edge { of: [a, b], radius: r, way });
        Some(all)
    }

    /// How far a place is from the surface of `n`, taken for a plane by its slopes there,
    /// and which way that faces. Nothing if it has no surface.
    fn plane(&mut self, n: N) -> Option<(N, [N; 3])> {
        let n = self.bare(n);
        let back = self.un(Un::Neg, n);
        if let Some(edge) = self.round.get(&n) {
            return Some((n, edge.way));
        }
        if let Some(edge) = self.round.get(&back).copied() {
            return Some((n, edge.way.map(|w| self.un(Un::Neg, w))));
        }
        let slopes = [0, 1, 2].map(|axis| self.deriv(n, axis));
        let steep = self.dot(slopes, slopes);
        if self.even(n) || self.constant(steep) == Some(0.0) {
            return None;
        }
        // Most functions of bodies are distances: then that is all there is to do.
        if self.is_one(steep) {
            return Some((n, slopes));
        }
        let (steep, tiny) = (self.un(Un::Sqrt, steep), self.k(1e-6));
        let steep = self.bin(Bin::Max, steep, tiny);
        Some((self.div(n, steep), slopes.map(|s| self.div(s, steep))))
    }

    /// Whether `n` is 1 at places near and far.
    fn is_one(&self, n: N) -> bool {
        let part = |k: u32| hash::unit(hash::combine(k, 7)) * 2.0 - 1.0;
        let at: Vec<V3> = (0..64).map(|k| v3(part(k), part(k + 100), part(k + 200)) * 10f32.powf(part(k + 300) * 2.0)).collect();
        self.compile(&[n]).eval_points(&at, 0.0).iter().all(|v| (v - 1.0).abs() < 1e-3)
    }

    fn dot(&mut self, a: [N; 3], b: [N; 3]) -> N {
        let zero = self.k(0.0);
        a.into_iter().zip(b).fold(zero, |sum, (a, b)| {
            let ab = self.mul(a, b);
            self.sum(sum, ab)
        })
    }

    /// How much of each of the ways that two surfaces face is in the one straight away from
    /// the middle of the arc between them. Past the ends of the arc it is `sides`.
    pub(crate) fn shares(&mut self, arc: N, [a, b, c]: [N; 3], sides: [N; 2]) -> [N; 2] {
        let [zero, one, least, tiny] = [0.0, 1.0, SAME, 1e-9].map(|k| self.k(k));
        let (more, less) = (self.sum(one, c), self.sub(one, c));
        let less = self.bin(Bin::Max, less, least);
        let square = self.mul(more, less);
        let far = self.bin(Bin::Max, arc, tiny);
        let far = self.mul(square, far);
        // a - b * c, in terms that all grow with `a` and all grow or all fall with `b`: so its
        // bounds are close, and it is exact where the two are nearly the same.
        let (up, back) = (self.bin(Bin::Max, c, zero), self.un(Un::Neg, c));
        let (down, rest) = (self.bin(Bin::Max, back, zero), self.bin(Bin::Min, less, one));
        let along = [(a, b), (b, a)].map(|(a, b)| {
            let apart = self.sub(a, b);
            let terms = [self.mul(apart, up), self.mul(a, rest), self.mul(b, down)];
            let sum = self.sum(terms[0], terms[1]);
            self.sum(sum, terms[2])
        });
        let between = self.bin(Bin::Min, along[0], along[1]);
        // No share is more than it is where the arc ends on the other surface.
        let square = self.mul(down, down);
        let square = self.sub(one, square);
        let most = self.un(Un::Sqrt, square);
        let most = self.div(one, most);
        [0, 1].map(|k| {
            let share = self.div(along[k], far);
            let share = self.bin(Bin::Max, share, zero);
            let share = self.bin(Bin::Min, share, most);
            self.select(between, share, sides[k])
        })
    }

    /// `x` of one surface and `y` of the other as they are straight away from the middle of
    /// the arc between.
    pub(crate) fn across(&mut self, arc: N, [a, b, c]: [N; 3], sides: [N; 2], [x, y]: [N; 2]) -> N {
        let [p, q] = self.shares(arc, [a, b, c], sides);
        let two = [self.mul(x, p), self.mul(y, q)];
        let each = self.sum(two[0], two[1]);
        if self.constant(c).is_some() {
            return each;
        }
        // Where the two may face the same way nothing is known of either share, but much of
        // both together, and that the second is between 0 and 1 of that.
        let [zero, one, two, near] = [0.0, 1.0, 2.0, 0.8].map(|k| self.k(k));
        let more = self.sum(one, c);
        let most = self.div(two, more);
        let most = self.un(Un::Sqrt, most);
        let whole = self.sum(p, q);
        let whole = self.bin(Bin::Min, whole, most);
        let whole = self.bin(Bin::Max, whole, one);
        let part = self.div(q, whole);
        let part = self.bin(Bin::Max, part, zero);
        let part = self.bin(Bin::Min, part, one);
        let more = self.sub(y, x);
        let more = self.mul(more, part);
        let all = self.sum(x, more);
        let all = self.mul(whole, all);
        let same = self.sub(c, near);
        self.select(same, all, each)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{at_point, Bounder, Bounds, Input};
    use em_base::{hash::Rng, Fx8};

    const UPRIGHT: V3 = V3 { x: 1.0, y: 0.0, z: 1.0 };

    /// How far it is from the surface around `at` that is `r` away from it, going only by the
    /// axes that are picked: a ball, or a rod.
    fn round(g: &mut Graph, at: V3, by: V3, r: f32) -> N {
        let zero = g.k(0.0);
        let sum = [Input::X, Input::Y, Input::Z].into_iter().enumerate().filter(|(k, _)| by[*k] > 0.0).fold(zero, |sum, (k, i)| {
            let (x, at) = (g.input(i), g.k(at[k]));
            let d = g.sub(x, at);
            let d = g.mul(d, d);
            g.sum(sum, d)
        });
        let (far, r) = (g.un(Un::Sqrt, sum), g.k(r));
        g.sub(far, r)
    }

    /// How far it is over the plane that faces this way and lies as high as this.
    fn plane(g: &mut Graph, way: V3, high: f32) -> N {
        let high = g.k(-high);
        [Input::X, Input::Y, Input::Z].into_iter().enumerate().fold(high, |sum, (k, i)| {
            let (x, way) = (g.input(i), g.k(way[k]));
            let part = g.mul(x, way);
            g.sum(sum, part)
        })
    }

    /// Value and slope at these places.
    fn at(g: &mut Graph, n: N, places: &[V3]) -> Vec<(f32, V3)> {
        let slopes = [0, 1, 2].map(|axis| g.deriv(n, axis));
        let v = g.compile(&[&[n], &slopes[..]].concat()).eval(places.len(), |i, k| at_point(i, places[k], 0.0));
        (0..places.len()).map(|k| (v[0][k], v3(v[1][k], v[2][k], v[3][k]))).collect()
    }

    #[test]
    fn between_two_planes_at_any_angle_it_is_an_arc_of_that_radius() {
        for turn in [0.3f32, 0.9, 1.57, 2.2, 2.9] {
            // The second one faces as much another way than the first, which is the ground.
            let (up, way, r) = (V3::Y, v3(turn.sin(), turn.cos(), 0.0), 0.4);
            let mut g = Graph::sharp();
            let (a, b, radius) = (plane(&mut g, up, 0.0), plane(&mut g, way, 0.0), g.k(r));
            let n = g.round(a, b, radius);
            // As deep under one as under the other.
            let middle = (up + way) * (-r / (1.0 + turn.cos()));
            let mut some = vec![];
            for k in 0..=8 {
                let to = turn * k as f32 / 8.0;
                some.extend([0.5, 1.0, 1.5].map(|far| (middle + v3(to.sin(), to.cos(), 0.0) * (r * far), r * far - r, v3(to.sin(), to.cos(), 0.0))));
            }
            // Past the ends of the arc, on each of the planes and above it.
            some.extend([(v3(-r * (turn * 0.5).tan() - 0.1, 0.02, 0.7), 0.02, up), (middle + way * (r + 0.02) + v3(way.y, -way.x, 0.0) * 0.1, 0.02, way)]);
            let places: Vec<V3> = some.iter().map(|s| s.0).collect();
            for ((p, value, slope), (v, s)) in some.iter().zip(at(&mut g, n, &places)) {
                assert!((v - value).abs() < 2e-5 && (s - *slope).len() < 2e-3, "{turn} at {p:?}: {v} {s:?}, not {value} {slope:?}");
            }
        }
    }

    #[test]
    fn a_post_has_a_round_rim_and_a_round_foot() {
        let mut g = Graph::sharp();
        let (post, top, ground, r) = (round(&mut g, V3::ZERO, UPRIGHT, 1.0), plane(&mut g, V3::Y, 2.0), plane(&mut g, V3::Y, 0.0), g.k(0.3));
        let rim = g.round(post, top, r);
        // What is added at the foot is what an arc takes away from all that is around, so this
        // is the body turned inside out.
        let (a, b) = (g.un(Un::Neg, rim), g.un(Un::Neg, ground));
        let foot = g.round(a, b, r);
        let mut some = vec![];
        for k in 0..64 {
            let (around, to) = (k as f32 * 0.7, (k % 9) as f32 / 8.0 * 1.5707963);
            let on = |out: f32, high: f32| v3(around.cos() * out, high, around.sin() * out);
            some.push((on(0.7 + 0.3 * to.sin(), 1.7 + 0.3 * to.cos()), on(-to.sin(), -to.cos())));
            some.push((on(1.3 - 0.3 * to.sin(), 0.3 - 0.3 * to.cos()), on(-to.sin(), -to.cos())));
        }
        let places: Vec<V3> = some.iter().map(|s| s.0).collect();
        for ((p, slope), (v, s)) in some.iter().zip(at(&mut g, foot, &places)) {
            assert!(v.abs() < 1e-5 && (s - *slope).len() < 1e-3, "at {p:?}: {v} {s:?}, not {slope:?}");
        }
    }

    #[test]
    fn three_sides_meet_in_a_part_of_a_ball_and_other_edges_stay_sharp() {
        let mut g = Graph::sharp();
        let sides = [v3(1.0, 0.0, 0.0), V3::Y, v3(0.0, 0.0, 1.0)].map(|way| plane(&mut g, way, 0.0));
        let r = g.k(0.25);
        let two = g.round(sides[0], sides[1], r);
        let all = g.round(two, sides[2], r);
        let way = v3(0.48, 0.6, 0.64);
        assert!(at(&mut g, all, &[way * 0.25 - V3::splat(0.25)])[0].0.abs() < 1e-6);
        // The edge that two of them have already.
        let two = g.bin(Bin::Max, sides[0], sides[1]);
        let some = g.round(two, sides[2], r);
        let values = at(&mut g, some, &[v3(0.0, 0.0, -1.0), v3(-0.1, 0.0, -1.0), v3(0.0, -0.1, -1.0), v3(-1.0, 0.0, 0.0)]);
        assert!(values[..3].iter().all(|v| v.0 == 0.0) && (values[3].0 - 0.25 * (2f32.sqrt() - 1.0)).abs() < 1e-6, "{values:?}");
    }

    #[test]
    fn what_has_no_surface_has_no_edge() {
        let mut g = Graph::sharp();
        let (post, r) = (round(&mut g, V3::ZERO, UPRIGHT, 1.0), g.k(0.3));
        let (tiny, six, zero) = (g.k(1e-9), g.k(6.0), g.k(0.0));
        let far = round(&mut g, V3::ZERO, V3::ONE, 0.0);
        let never = g.bin(Bin::Max, far, tiny);
        for (n, other) in [(post, never), (never, post)] {
            let (all, plain) = (g.round(n, other, r), g.bin(Bin::Max, n, other));
            assert_eq!(all, plain);
        }
        // The same surface twice is there once.
        let top = plane(&mut g, V3::Y, 1.0);
        let steep = g.mul(top, six);
        let twice = g.bin(Bin::Max, top, steep);
        assert_eq!(g.round(post, twice, r), g.round(post, top, r));
        assert_eq!(g.round(post, top, zero), g.bin(Bin::Max, post, top));
    }

    #[test]
    fn there_is_room_for_an_arc_as_deep_as_the_body() {
        let mut g = Graph::sharp();
        let (post, top) = (round(&mut g, V3::ZERO, UPRIGHT, 1.5), plane(&mut g, V3::Y, 2.0));
        assert_eq!(g.room(post, top), 1.5);
        let y = g.input(Input::Y);
        let (y, thick) = (g.un(Un::Abs, y), g.k(0.2));
        let plate = g.sub(y, thick);
        assert_eq!(g.room(post, plate), 0.2);
        // Around a body there is no end of it.
        let (a, b) = (g.un(Un::Neg, post), g.un(Un::Neg, top));
        assert_eq!(g.room(a, b), f32::INFINITY);
    }

    /// Edges upon round edges, where the angle between two changes on the way.
    #[test]
    fn what_is_known_of_a_box_holds_in_it() {
        let mut g = Graph::sharp();
        let ball = round(&mut g, v3(0.77, 1.97, -0.17), V3::ONE, 0.85);
        let (x, one) = (g.input(Input::X), g.k(1.0));
        let x = g.un(Un::Abs, x);
        let wall = g.sub(x, one);
        let post = round(&mut g, v3(0.46, 0.0, -0.27), UPRIGHT, 1.2);
        let bore = round(&mut g, v3(0.36, 1.43, 0.0), v3(1.0, 1.0, 0.0), 1.0);
        let r = [0.09, 0.11, 0.25].map(|r| g.k(r));
        let bore = g.un(Un::Neg, bore);
        let first = g.round(post, bore, r[0]);
        let (a, b) = (g.un(Un::Neg, wall), g.un(Un::Neg, first));
        let second = g.round(a, b, r[1]);
        let a = g.un(Un::Neg, ball);
        let third = g.round(a, second, r[2]);
        let mut rng = Rng::new(3);
        for (which, n) in [first, second, third].into_iter().enumerate() {
            let slopes = [0, 1, 2].map(|k| g.deriv(n, k));
            let p = g.compile(&[&[n], &slopes[..]].concat());
            for _ in 0..3000 {
                let middle = v3(rng.range(-2.0, 2.0), rng.range(0.0, 3.0), rng.range(-2.0, 2.0));
                let half = V3::splat(10f32.powf(rng.range(-3.0, -1.0)));
                let side = |i: Input, v: V3| Fx8::splat(at_point(i, v, 0.0));
                let mut b = [[0f32; 2]; 4];
                p.bounds(&mut Bounder::default(), 1, 0, |i, _| Bounds::new(side(i, middle - half), side(i, middle + half)), |k, _, v| b[k] = [v.lo.lane(0), v.hi.lane(0)]);
                let some: Vec<V3> = (0..16).map(|_| middle + half * v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0))).collect();
                for (k, all) in p.eval(16, |i, l| at_point(i, some[l], 0.0)).iter().enumerate() {
                    for (v, at) in all.iter().zip(&some) {
                        assert!((b[k][0]..=b[k][1]).contains(v), "{which}, output {k}: {v} at {at:?} is not in {:?}", b[k]);
                    }
                }
            }
        }
    }
}
