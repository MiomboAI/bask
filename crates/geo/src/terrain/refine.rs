//! Longest-edge bisection, relief sharpening and cached refinement for terrains.

use super::{heights, Builder, Edge, Height, Side, Tri, LOT, NONE, STALE};
use em_base::{par, V3};

impl Builder {
    fn len(&self, a: u32, b: u32) -> f32 {
        (self.p[a as usize] - self.p[b as usize]).len()
    }

    /// Mark a side on both adjacent triangles, recording each triangle the
    /// first time its longest edge is marked so `touched` has no duplicates.
    #[inline(always)]
    fn mark(&mut self, (t, k): Side, touched: &mut Vec<u32>) {
        let own = &mut self.tri[t as usize];
        if k == 0 && !own.marked[0] {
            touched.push(t);
        }
        own.marked[k] = true;
        let ([a, b], n) = ([own.c[k], own.c[(k + 1) % 3]], own.by[k]);
        if n != NONE {
            let other = &mut self.tri[n as usize];
            let s = other.side(a, b);
            if s == 0 && !other.marked[0] {
                touched.push(n);
            }
            other.marked[s] = true;
        }
    }

    /// Look up the surface in the middle of every one of these sides, once per
    /// shared edge.
    pub(super) fn measure(&mut self, sides: impl IntoIterator<Item = Side>, height: Option<&Height>) {
        let first = self.p.len();
        let flat = height.is_none();
        for (t, k) in sides {
            let tri = &self.tri[t as usize];
            if tri.middle[k] == NONE {
                let (a, b) = (tri.c[k], tri.c[(k + 1) % 3]);
                let mid = (self.p[a as usize] + self.p[b as usize]) * 0.5;
                let i = self.p.len() as u32;
                let n = tri.by[k];
                self.tri[t as usize].middle[k] = i;
                if n != NONE {
                    let other = &mut self.tri[n as usize];
                    let s = other.side(a, b);
                    other.middle[s] = i;
                }
                self.p.push(mid);
                if !flat {
                    let len = self.len(a, b);
                    self.spacing.push(len);
                    self.vert_gen.push(0);
                }
                self.halves.push([NONE; 2]);
            }
        }
        let Some(height) = height else { return };
        if self.p.len() == first {
            return;
        }
        let ys = heights(&self.p[first..], &self.spacing[first..], height);
        for (p, y) in self.p[first..].iter_mut().zip(ys) {
            p.y = y;
        }
    }

    /// Look up those corners of the triangles `tris` again that were found
    /// when the mesh was much coarser there: what was then too small to count
    /// would leave them as spikes and pits.
    pub(super) fn sharpen(&mut self, tris: &[u32], height: &Height) {
        const STALE_SQ: f32 = STALE * STALE * 0.999_999;
        let mut stale: Vec<u64> = in_lots(tris, |&t, out| {
            let c = self.tri[t as usize].c;
            let max_sp = self.spacing[c[0] as usize].max(self.spacing[c[1] as usize]).max(self.spacing[c[2] as usize]);
            let len2 = (self.p[c[0] as usize] - self.p[c[1] as usize]).len2();
            if max_sp * max_sp > STALE_SQ * len2 {
                let len = len2.sqrt();
                for i in c {
                    if self.spacing[i as usize] > STALE * len {
                        // Positive `len` bits sort in the same order as `f32::total_cmp`.
                        out.push(((i as u64) << 32) | len.to_bits() as u64);
                    }
                }
            }
        });
        // The finest triangle around a corner decides.
        if stale.is_empty() {
            return;
        }
        stale.sort_unstable();
        stale.dedup_by_key(|s| *s >> 32);
        let (p, len): (Vec<V3>, Vec<f32>) = stale.iter().map(|&s| (self.p[(s >> 32) as usize], f32::from_bits(s as u32))).unzip();
        let next_gen = self.sharpen_gen + 1;
        let mut any_changed = false;
        for (s, y) in stale.into_iter().zip(heights(&p, &len, height)) {
            let i = (s >> 32) as usize;
            let len = f32::from_bits(s as u32);
            if y != self.p[i].y {
                self.p[i].y = y;
                self.vert_gen[i] = next_gen;
                any_changed = true;
            }
            self.spacing[i] = len;
        }
        if any_changed {
            self.sharpen_gen = next_gen;
        }
    }

    fn add(&mut self, c: [u32; 3], felt: f32) -> u32 {
        self.tri.push(Tri::new(c, felt));
        self.tri.len() as u32 - 1
    }

    /// Side `k` of `t` is what side `was` of `old`, the triangle in whose place
    /// it is, used to be.
    #[inline(always)]
    fn inherit(&mut self, (t, k): Side, was: usize, (o, old): (u32, &Tri)) {
        let n = old.by[was];
        let tri = &mut self.tri[t as usize];
        tri.by[k] = n;
        tri.middle[k] = old.middle[was];
        if n != NONE {
            let other = &mut self.tri[n as usize];
            let side = if other.by[0] == o {
                0
            } else if other.by[1] == o {
                1
            } else {
                debug_assert_eq!(other.by[2], o, "they are neighbours");
                2
            };
            other.by[side] = t;
        }
    }

    /// Side `k` of `t` is one half of an edge with the middle `m`.
    #[inline(always)]
    fn halve(&mut self, (t, k): Side, m: u32) {
        let c = self.tri[t as usize].c;
        let end = if c[k] == m { c[(k + 1) % 3] } else { c[k] };
        let beyond = self.halves[m as usize];
        if beyond[0] != NONE && self.tri[beyond[0] as usize].c.contains(&end) {
            self.join((t, k), beyond[0]);
        } else if beyond[1] != NONE && self.tri[beyond[1] as usize].c.contains(&end) {
            self.join((t, k), beyond[1]);
        } else {
            // The other side has not been cut yet.
            self.halves[m as usize][(beyond[0] != NONE) as usize] = t;
        }
    }

    /// `t` and `n` have side `k` of `t` in common.
    #[inline(always)]
    pub(super) fn join(&mut self, (t, k): Side, n: u32) {
        let c = self.tri[t as usize].c;
        let (a, b) = (c[k], c[(k + 1) % 3]);
        self.tri[t as usize].by[k] = n;
        let other = &mut self.tri[n as usize];
        let side = other.side(a, b);
        other.by[side] = t;
    }

    /// Cut triangle `t` at the marked ones of its sides; `out` gets what comes
    /// out of it.
    fn cut(&mut self, t: u32, out: &mut Vec<u32>) {
        let old = self.tri[t as usize];
        let ([a, b, c], [m, r, q], from) = (old.c, old.middle, (t, &old));
        debug_assert!(old.marked[0], "it is cut across its longest side first");
        // The half with `b`, and the triangle in it that is beside the other.
        let right = if old.marked[1] {
            let far = self.add([c, m, r], 0.25 * old.felt);
            let near = self.add([m, b, r], 0.25 * old.felt);
            self.halve((far, 2), r);
            self.halve((near, 0), m);
            self.halve((near, 1), r);
            self.join((far, 1), near);
            out.extend([far, near]);
            far
        } else {
            let one = self.add([b, c, m], 0.5 * old.felt);
            self.inherit((one, 0), 1, from);
            self.halve((one, 2), m);
            out.push(one);
            one
        };
        // The half with `a` takes its place.
        if old.marked[2] {
            let near = self.add([a, m, q], 0.25 * old.felt);
            self.tri[t as usize] = Tri::new([m, c, q], 0.25 * old.felt);
            self.halve((near, 0), m);
            self.halve((near, 2), q);
            self.halve((t, 1), q);
            self.join((t, 2), near);
            self.join((t, 0), right);
            out.push(near);
        } else {
            self.tri[t as usize] = Tri::new([c, a, m], 0.5 * old.felt);
            self.inherit((t, 0), 2, from);
            self.halve((t, 1), m);
            self.join((t, 2), right);
        }
        out.push(t);
    }
}

/// All that `f` finds in each of `these`, in order.
fn in_lots<S: Sync, T: Send>(these: &[S], f: impl Fn(&S, &mut Vec<T>) + Sync) -> Vec<T> {
    if these.len() <= LOT {
        let mut out = vec![];
        these.iter().for_each(|s| f(s, &mut out));
        return out;
    }
    let lot = |l: usize| {
        let mut out = vec![];
        these[l * LOT..((l + 1) * LOT).min(these.len())].iter().for_each(|s| f(s, &mut out));
        out
    };
    par::map(these.len().div_ceil(LOT), lot).into_iter().flatten().collect()
}

impl Builder {
    #[inline(always)]
    fn cache_valid(&self, tri: &Tri, flat: bool) -> bool {
        if tri.excess < 0.0 {
            return false;
        }
        if flat {
            return true;
        }
        let c = tri.c;
        let m = tri.middle[0];
        self.vert_gen[c[0] as usize] <= tri.gen
            && self.vert_gen[c[1] as usize] <= tri.gen
            && self.vert_gen[c[2] as usize] <= tri.gen
            && self.vert_gen[m as usize] <= tri.gen
    }

    #[inline(always)]
    fn judge_tri(&self, t: u32, flat: bool, excess: &(dyn Fn(&Edge) -> f32 + Sync)) -> (f32, f32, bool) {
        let tri = &self.tri[t as usize];
        if self.cache_valid(tri, flat) {
            return (tri.felt, tri.excess, false);
        }
        let c = tri.c;
        if flat {
            let (p, q) = (self.p[c[0] as usize], self.p[c[1] as usize]);
            let mid = (p + q) * 0.5;
            let len = (q - p).len();
            let edge = Edge { mid, len, error: 0.0, n: V3::Y };
            return (0.0, excess(&edge).max(0.0), true);
        }
        let mid = self.p[tri.middle[0] as usize];
        let [p, q, r] = c.map(|i| self.p[i as usize]);
        let error = (mid.y - 0.5 * (p.y + q.y)).abs().max(tri.felt);
        let pq = q - p;
        let len2 = pq.len2();
        // Cutting does not make a sheer drop any smoother.
        if pq.x * pq.x + pq.z * pq.z < 0.0025 * len2 {
            return (error, 0.0, true);
        }
        let edge = Edge { mid, len: len2.sqrt(), error, n: pq.cross(r - p).norm() };
        (error, excess(&edge).max(0.0), true)
    }

    /// Cut the longest edges of the triangles `tris` where `excess` exceeds
    /// `limit`; returns the triangles that came out of it.
    pub(super) fn refine(&mut self, tris: &[u32], height: Option<&Height>, excess: &(dyn Fn(&Edge) -> f32 + Sync), limit: f32) -> Vec<u32> {
        let flat = height.is_none();
        if let Some(h) = height {
            self.sharpen(tris, h);
            self.measure(tris.iter().map(|&t| (t, 0)), height);
        }
        let gen = self.sharpen_gen;
        let mut stack: Vec<Side> = vec![];
        let mut touched: Vec<u32> = vec![];
        if tris.len() <= LOT || par::threads() <= 1 {
            for &t in tris {
                let (error, ex, updated) = self.judge_tri(t, flat, excess);
                let tri = &mut self.tri[t as usize];
                if updated {
                    tri.felt = error;
                    tri.excess = ex;
                    tri.gen = gen;
                }
                if ex > limit && !tri.marked[0] {
                    self.mark((t, 0), &mut touched);
                    stack.push((t, 0));
                }
            }
        } else {
            let mut judged = vec![(0.0f32, 0.0f32, false); tris.len()];
            par::chunks_mut(&mut judged, LOT, |l, slice| {
                let base = l * LOT;
                for (i, dst) in slice.iter_mut().enumerate() {
                    *dst = self.judge_tri(tris[base + i], flat, excess);
                }
            });
            for (&t, (error, ex, updated)) in tris.iter().zip(judged) {
                let tri = &mut self.tri[t as usize];
                if updated {
                    tri.felt = error;
                    tri.excess = ex;
                    tri.gen = gen;
                }
                if ex > limit && !tri.marked[0] {
                    self.mark((t, 0), &mut touched);
                    stack.push((t, 0));
                }
            }
        }
        // A triangle can only be cut across its longest edge: cutting another
        // of its edges means cutting that one first.
        let mut k = 0;
        while k < stack.len() {
            let (t, side) = stack[k];
            for t in [t, self.tri[t as usize].by[side]] {
                if t != NONE && !self.tri[t as usize].marked[0] {
                    self.mark((t, 0), &mut touched);
                    stack.push((t, 0));
                }
            }
            k += 1;
        }
        self.measure(stack, height);
        touched.sort_unstable();
        let mut fresh = Vec::with_capacity(touched.len() * 2);
        touched.iter().for_each(|&t| self.cut(t, &mut fresh));
        fresh
    }
}
