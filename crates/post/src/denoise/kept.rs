//! Planes of the frames that wait in a window: nine of a film, with more than
//! forty numbers for every pixel. 16 bits are enough for each of them.

use super::plane::{self, Places, Plane, Shape};
use em_base::spare::Spare;
use em_base::{par, Fx8, Ix8};
use std::ops::Deref;

/// How a number is written.
#[derive(Copy, Clone, Debug)]
pub enum Form {
    /// Light, reflectances, variances: never negative, and anywhere between
    /// moonlight and the sun. The upper half of the number, without the sign:
    /// right to .2 per cent.
    Amount,
    /// Parts of a direction, from -1 to 1, in even steps.
    Part,
}

/// Half of the steps from -1 to 1, and of what 16 bits more would count.
const STEPS: f32 = 32767.0;
const HIGH: f32 = 65536.0;

impl Form {
    #[inline(always)]
    fn write(self, v: Fx8) -> Ix8 {
        match self {
            Form::Amount => (v.max(Fx8::zero()).to_bits() + Ix8::splat(1 << 14)).shr::<15>(),
            Form::Part => (v.clamp(-1.0, 1.0) * STEPS).round().to_int(),
        }
    }

    #[inline(always)]
    fn read(self, v: Ix8) -> Fx8 {
        match self {
            Form::Amount => v.shl::<15>().from_bits(),
            Form::Part => v.shl::<16>().to_float() * (1.0 / (STEPS * HIGH)),
        }
    }
}

pub struct Kept {
    shape: Shape,
    form: Form,
    data: Vec<u16>,
}

/// Those of frames that have left the window, for the next ones.
static SPARE: Spare<u16> = Spare::new();

impl Drop for Kept {
    fn drop(&mut self) {
        SPARE.give(std::mem::take(&mut self.data));
    }
}

impl Deref for Kept {
    type Target = Shape;
    fn deref(&self) -> &Shape {
        &self.shape
    }
}

impl Kept {
    pub fn new(p: Plane, form: Form) -> Kept {
        let shape = *p;
        let mut data = SPARE.take(p.whole().len(), 0);
        par::chunks_mut(&mut data, shape.stride, |y, row| {
            let mut from = p.whole()[y * shape.stride..][..shape.stride].chunks_exact(8);
            let mut to = row.chunks_exact_mut(8);
            to.by_ref().zip(from.by_ref()).for_each(|(to, from)| form.write(Fx8::load(from)).store16(to));
            // What is left of a row, by itself.
            let (to, from) = (to.into_remainder(), from.remainder());
            let mut last = [0.0; 8];
            last[..from.len()].copy_from_slice(from);
            to.copy_from_slice(&form.write(Fx8::from_array(last)).to_array().map(|v| v as u16)[..from.len()]);
        });
        Kept { shape, form, data }
    }

    /// As it was before.
    pub fn plane(&self) -> Plane {
        let [p] = plane::eights(self.w, self.h, |x, y| [self.load(x, y)]);
        p
    }

    /// Eight pixels from `(x, y)` rightwards; all may lie in the margin.
    #[inline(always)]
    pub fn load(&self, x: isize, y: isize) -> Fx8 {
        self.form.read(Ix8::load16(&self.data[self.index(x, y)..][..8]))
    }

    #[inline(always)]
    pub fn fetch(&self, p: &Places) -> Fx8 {
        match p {
            Places::Run(first) => self.form.read(Ix8::load16(&self.data[*first..][..8])),
            Places::Each(at) => self.form.read(Ix8::from_array(at.map(|i| self.data[i as usize] as i32))),
        }
    }

    /// Values one after another from a place on, a whole number of eights.
    #[inline(always)]
    pub fn run(&self, first: usize, to: &mut [f32]) {
        let from = &self.data[first..first + to.len()];
        for (to, from) in to.chunks_exact_mut(8).zip(from.chunks_exact(8)) {
            self.form.read(Ix8::load16(from)).store(to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    #[test]
    fn half_the_room_is_enough() {
        let (w, h) = (45, 7);
        // From a hundred thousandth of a billionth to the square of the sun.
        let amounts = Plane::from_fn(w, h, |i| if i % 9 == 0 { 0.0 } else { (Rng::new(i as u32).f() * 100.0 - 34.0).exp2() });
        let parts = Plane::from_fn(w, h, |i| Rng::new(i as u32).f() * 2.0 - 1.0);
        for (p, form, [of, steps]) in [(amounts, Form::Amount, [2e-3, 0.0]), (parts, Form::Part, [1e-6, 0.51 / STEPS])] {
            let k = Kept::new(p.clone(), form);
            let mut row = [0.0; 16];
            for (x, y) in [(-16, -16), (0, 0), (11, 3), (w as isize, h as isize + 15)] {
                let (a, b) = (p.load(x, y).to_array(), k.load(x, y).to_array());
                assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= a.abs() * of + steps), "{form:?} at {x},{y}: {a:?} {b:?}");
                assert_eq!(k.fetch(&Places::Each([k.index(x, y) as u32; 8])).to_array(), [b[0]; 8]);
            }
            k.run(k.index(4, 2), &mut row);
            assert_eq!(row[8..], k.load(12, 2).to_array());
        }
    }
}
