//! A body taken apart into parts with smooth surfaces.
//!
//! A body is where a function is negative. Where that function is the larger of
//! two others the body is what these two have in common, and where it is the
//! smaller of two it is both together: there its surface has an edge. Where it
//! goes over from one function to another in a jump the body has a face there.
//! Taken apart at all such places, what is left has no edges, or none that show.

use crate::graph::{Bin, Graph, Un, N};

/// How a body is put together from parts, which go by number: from these, a bit
/// for each, and from others that are put together themselves.
#[derive(Clone, Debug, PartialEq)]
pub enum Made {
    /// What all have in common.
    All(u64, Vec<Made>),
    /// Every one of them.
    Any(u64, Vec<Made>),
}

impl Made {
    const EVERYWHERE: Made = Made::All(0, vec![]);
    const NOWHERE: Made = Made::Any(0, vec![]);

    /// Part `k` and nothing else.
    fn of(k: usize) -> Made {
        Made::All(1 << k, vec![])
    }

    /// What all these have in common.
    pub fn all(these: impl IntoIterator<Item = Made>) -> Made {
        let (mut parts, mut others) = (0, vec![]);
        for m in these {
            match m {
                Made::All(p, o) => {
                    parts |= p;
                    others.extend(o);
                }
                Made::Any(p, o) if o.is_empty() && p.count_ones() == 1 => parts |= p,
                m if m == Made::NOWHERE => return m,
                m => others.push(m),
            }
        }
        Made::one(parts, &mut others).unwrap_or(Made::All(parts, others))
    }

    /// All of these together.
    pub fn any(these: impl IntoIterator<Item = Made>) -> Made {
        let (mut parts, mut others) = (0, vec![]);
        for m in these {
            match m {
                Made::Any(p, o) => {
                    parts |= p;
                    others.extend(o);
                }
                Made::All(p, o) if o.is_empty() && p.count_ones() == 1 => parts |= p,
                m if m == Made::EVERYWHERE => return m,
                m => others.push(m),
            }
        }
        Made::one(parts, &mut others).unwrap_or(Made::Any(parts, others))
    }

    /// What is put together from one alone is that one.
    fn one(parts: u64, others: &mut Vec<Made>) -> Option<Made> {
        if parts == 0 && others.len() == 1 { others.pop() } else { None }
    }

    /// What is known of a place that is inside of some parts and may be inside of
    /// others, a bit for each part: whether it belongs to the body even if it is
    /// in none of the others, and on which of them that still hangs.
    pub fn known(&self, inside: u64, maybe: u64) -> (bool, u64) {
        match self {
            Made::All(parts, others) => {
                if parts & !(inside | maybe) != 0 {
                    return (false, 0);
                }
                let mut hangs = parts & maybe;
                for m in others {
                    match m.known(inside, maybe) {
                        (false, 0) => return (false, 0),
                        (false, on) => hangs |= on,
                        _ => {}
                    }
                }
                (hangs == 0, hangs)
            }
            Made::Any(parts, others) => {
                if parts & inside != 0 {
                    return (true, 0);
                }
                let mut hangs = parts & maybe;
                for m in others {
                    match m.known(inside, maybe) {
                        (true, _) => return (true, 0),
                        (false, on) => hangs |= on,
                    }
                }
                (false, hangs)
            }
        }
    }
}

impl Graph {
    /// Take the function `n` of a body apart. Its parts are added to those that
    /// there are, up to `most` in all; with no room left a part keeps its edges.
    pub fn apart(&mut self, n: N, parts: &mut Vec<N>, most: usize) -> Made {
        match self.range(n) {
            [least, _] if least >= 0.0 => return Made::NOWHERE,
            [_, highest] if highest < 0.0 => return Made::EVERYWHERE,
            _ => {}
        }
        if parts.len() + 2 <= most {
            if let Some((op, [a, b])) = self.fold(n) {
                let two = [self.apart(a, parts, most - 1), self.apart(b, parts, most)];
                return if op == Bin::Max { Made::all(two) } else { Made::any(two) };
            }
        }
        if parts.len() + 4 <= most {
            if let Some((c, [a, b])) = self.choice(n) {
                let (a, b) = (self.apart(a, parts, most - 3), self.apart(b, parts, most - 2));
                // What is in both is in the body right across the jump.
                let mut made = Made::all([a.clone(), b.clone()]);
                let above = self.un(Un::Neg, c);
                for (side, one, other, most) in [(above, &a, &b, most - 1), (c, &b, &a, most)] {
                    if *one != Made::NOWHERE && *other != Made::EVERYWHERE {
                        let side = self.apart(side, parts, most);
                        made = Made::any([made, Made::all([side, one.clone()])]);
                    }
                }
                return made;
            }
        }
        let bare = self.bare(n);
        Made::of(parts.iter().position(|p| self.bare(*p) == bare).unwrap_or_else(|| {
            parts.push(n);
            parts.len() - 1
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Input;
    use em_base::{hash::Rng, v3, V3};

    /// A tray of walls that are thin, on a foot that is round.
    fn tray(g: &mut Graph) -> N {
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| g.input(i));
        let (ax, az) = (g.un(Un::Abs, x), g.un(Un::Abs, z));
        let less = |g: &mut Graph, n: N, k: f32| {
            let k = g.k(k);
            g.sub(n, k)
        };
        let (a, b) = (less(g, ax, 3.0), less(g, az, 2.0));
        let outer = g.bin(Bin::Max, a, b);
        // The hollow, less than nothing within it, comes away.
        let floor = g.un(Un::Neg, y);
        let hollow = g.bin(Bin::Max, outer, floor);
        let wall = g.k(0.04);
        let hollow = g.sum(hollow, wall);
        let left = g.un(Un::Neg, hollow);
        let tray = g.bin(Bin::Max, outer, left);
        let (xx, zz) = (g.mul(x, x), g.mul(z, z));
        let foot = g.sum(xx, zz);
        let foot = less(g, foot, 1.0);
        let foot = g.bin(Bin::Max, foot, y);
        g.bin(Bin::Min, tray, foot)
    }

    #[test]
    fn parts_tell_what_the_whole_does() {
        let mut g = Graph::sharp();
        let n = tray(&mut g);
        let mut parts = vec![];
        let made = g.apart(n, &mut parts, 64);
        // Four walls outside, four inside, the floor, the foot and its top.
        assert_eq!(parts.len(), 11, "{made:?}");
        assert!(agree(&mut g, n, &parts, &made) > 100);
    }

    /// Whether what is put together from `parts` is where `n` is negative, at many
    /// places; at how many of them it is.
    fn agree(g: &mut Graph, n: N, parts: &[N], made: &Made) -> usize {
        let mut r = Rng::new(5);
        let at: Vec<V3> = (0..4000).map(|_| v3(r.range(-3.2, 3.2), r.range(-1.0, 1.0), r.range(-2.2, 2.2))).collect();
        let is = g.compile(&[n]).eval_points(&at, 0.0);
        let of = g.compile(parts).eval(at.len(), |i, k| crate::at_point(i, at[k], 0.0));
        for k in 0..at.len() {
            let inside = (0..parts.len()).filter(|&p| of[p][k] < 0.0).fold(0, |m, p| m | 1u64 << p);
            assert_eq!(made.known(inside, 0), (is[k] < 0.0, 0), "at {:?}", at[k]);
        }
        is.iter().filter(|v| **v < 0.0).count()
    }

    #[test]
    fn what_is_there_twice_is_one_part_and_what_has_no_surface_is_none() {
        let mut g = Graph::sharp();
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| g.input(i));
        let (three, tiny) = (g.k(3.0), g.k(1e-9));
        let steep = g.mul(x, three);
        let over = g.bin(Bin::Max, x, steep);
        let (yy, zz) = (g.mul(y, y), g.mul(z, z));
        let far = g.sum(yy, zz);
        let far = g.un(Un::Sqrt, far);
        let far = g.bin(Bin::Max, far, tiny);
        let n = g.bin(Bin::Min, far, over);
        let mut parts = vec![];
        let made = g.apart(n, &mut parts, 64);
        assert_eq!(parts.len(), 1, "{made:?}");
        assert!(agree(&mut g, n, &parts, &made) > 1000);
    }

    #[test]
    fn a_jump_is_a_face() {
        let mut g = Graph::sharp();
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| g.input(i));
        let [half, one, zero, tiny] = [0.5, 1.0, 0.0, 0.02].map(|k| g.k(k));
        // Merlons: a wall across that is lower between -1 and 1.
        let ax = g.un(Un::Abs, x);
        let above = g.bin(Bin::Less, one, ax);
        let step = g.mul(above, half);
        let wall = g.sub(y, step);
        let mut parts = vec![];
        let made = g.apart(wall, &mut parts, 64);
        // Two heights, and from one to the other in two places, seen from either side.
        assert_eq!(parts.len(), 6, "{made:?}");
        assert!(agree(&mut g, wall, &parts, &made) > 1000);
        // Inside of both heights nothing hangs on where it jumps.
        let at = g.compile(&parts).eval(1, |i, _| crate::at_point(i, v3(1.0, -0.9, 0.0), 0.0));
        let some = |is: &dyn Fn(f32) -> bool| (0..parts.len()).filter(|&p| is(at[p][0])).fold(0, |m, p| m | 1u64 << p);
        let (inside, on) = (some(&|v| v < 0.0), some(&|v| v == 0.0));
        assert!(on != 0 && made.known(inside, on) == (true, 0), "{made:?}: {at:?}");
        // Where one of two is the same all over there is no more than the other.
        let deep = g.select(z, y, tiny);
        let high = g.select(z, y, zero);
        let less = g.sub(high, tiny);
        for (n, want) in [(deep, Made::All(0b11, vec![])), (less, Made::Any(0b11, vec![]))] {
            let mut parts = vec![];
            assert_eq!(g.apart(n, &mut parts, 64), want);
            agree(&mut g, n, &parts, &want);
        }
    }

    #[test]
    fn what_is_known_hangs_on_no_more_than_it_must() {
        let made = Made::any([Made::all([Made::of(0), Made::of(1)]), Made::of(2)]);
        assert_eq!(made.known(0b001, 0b110), (false, 0b110));
        assert_eq!(made.known(0b000, 0b110), (false, 0b100));
        assert_eq!(made.known(0b100, 0b011), (true, 0));
        assert_eq!(made.known(0b001, 0b000), (false, 0));
    }

    #[test]
    fn without_room_a_part_keeps_its_edges() {
        let mut g = Graph::sharp();
        let n = tray(&mut g);
        for most in 1..12 {
            let mut parts = vec![];
            let made = g.apart(n, &mut parts, most);
            assert!(parts.len() <= most, "{most}: {made:?}");
            let v = g.compile(&parts).eval(1, |i, _| crate::at_point(i, v3(2.98, 0.3, 0.1), 0.0));
            let inside = (0..parts.len()).filter(|&p| v[p][0] < 0.0).fold(0, |m, p| m | 1u64 << p);
            assert_eq!(made.known(inside, 0), (true, 0), "{most}");
        }
    }
}
