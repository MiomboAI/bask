//! Points in rows, kept by coordinate so that eight neighbours in a row are
//! read and written at once.

use em_base::simd::columns8;
use em_base::{Fx8, V3x8, V3};

#[derive(Clone)]
pub struct Points {
    x: Vec<f32>,
    y: Vec<f32>,
    z: Vec<f32>,
}

/// Room behind the last point, for reads that start one off.
const SPARE: usize = 8;

impl Points {
    pub fn new(p: &[V3]) -> Points {
        let of = |axis: usize| p.iter().map(|p| p[axis]).chain([0.0; SPARE]).collect();
        Points { x: of(0), y: of(1), z: of(2) }
    }

    pub fn len(&self) -> usize {
        self.x.len() - SPARE
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline(always)]
    pub fn get(&self, i: usize) -> V3 {
        V3::new(self.x[i], self.y[i], self.z[i])
    }
    #[inline(always)]
    pub fn set(&mut self, i: usize, p: V3) {
        (self.x[i], self.y[i], self.z[i]) = (p.x, p.y, p.z);
    }
    pub fn iter(&self) -> impl Iterator<Item = V3> + '_ {
        (0..self.len()).map(|i| self.get(i))
    }

    /// The eight points from `i` on.
    #[inline(always)]
    pub fn load(&self, i: usize) -> V3x8 {
        let of = |v: &[f32]| Fx8::load(&v[i..i + 8]);
        V3x8::new(of(&self.x), of(&self.y), of(&self.z))
    }
    #[inline(always)]
    pub fn store(&mut self, i: usize, p: V3x8) {
        p.x.store(&mut self.x[i..i + 8]);
        p.y.store(&mut self.y[i..i + 8]);
        p.z.store(&mut self.z[i..i + 8]);
    }

    /// Make `to` the same with rows and columns exchanged.
    pub fn turn(&self, n: [usize; 2], to: &mut Points) {
        turn(&self.x, n, &mut to.x);
        turn(&self.y, n, &mut to.y);
        turn(&self.z, n, &mut to.z);
    }
}

/// Exchange rows and columns of a table of `across` by `down` numbers, both
/// multiples of 8.
pub fn turn(from: &[f32], [across, down]: [usize; 2], to: &mut [f32]) {
    for j in (0..down).step_by(8) {
        for i in (0..across).step_by(8) {
            let row = |l: usize| from[(j + l) * across + i..][..8].try_into().unwrap();
            let columns = columns8(std::array::from_fn(row));
            for (l, c) in columns.into_iter().enumerate() {
                c.store(&mut to[(i + l) * down + j..][..8]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_twice_brings_everything_back() {
        let p: Vec<V3> = (0..16 * 32).map(|i| V3::new(i as f32, -(i as f32), 0.5)).collect();
        let a = Points::new(&p);
        let (mut b, mut c) = (Points::new(&vec![V3::ZERO; p.len()]), Points::new(&vec![V3::ZERO; p.len()]));
        a.turn([16, 32], &mut b);
        assert_eq!(b.get(3 * 32 + 5), p[5 * 16 + 3]);
        b.turn([32, 16], &mut c);
        assert!(c.iter().eq(p.iter().copied()));
    }
}
