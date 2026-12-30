//! A model as cells of a grid.

use crate::model::Model;
use crate::space::Space;
use crate::wide::W3;

/// Cells along the longest side of a model at most.
const MOST: f64 = 250.0;

/// Cells that a part fills, z up.
pub struct Cells {
    /// The lowest cell of its box in the grid of the model.
    pub lo: [i32; 3],
    pub size: [usize; 3],
    /// Which run of the body a cell belongs to, counted from 1; 0 is empty.
    /// x goes fastest and z slowest.
    pub of: Vec<u8>,
}

/// How large a cell is, cm: 1, 2 or 5 of something, as small as the model lets
/// it be.
pub fn grain(model: &Model) -> f64 {
    let least = model.bounds().size().max_comp() as f64 / MOST;
    let ten = 10f64.powf(least.max(1e-9).log10().floor());
    [1.0, 2.0, 5.0, 10.0].map(|k| k * ten).into_iter().find(|u| *u >= least).unwrap_or(10.0 * ten)
}

/// Where a line goes through a triangle: how far along, whether it comes out of
/// the solid there, and the run of the triangle.
type Crossing = (f64, bool, u8);

/// Which side of the line through `a` and `b` the point `p` is on. Of a side that
/// two triangles share each gets the opposite of the other's answer, so no line
/// slips through between them.
fn left_of(a: &W3, b: &W3, p: [f64; 2]) -> bool {
    if (a[0], a[1], a[2]) < (b[0], b[1], b[2]) { turn(a, b, p) >= 0.0 } else { turn(b, a, p) < 0.0 }
}

/// Twice the area between `p` and the line from `a` to `b`, seen from above.
fn turn(a: &W3, b: &W3, p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// The cells of every part that has a body, each `grain` cm wide.
pub fn cells(model: &Model, grain: f64) -> Vec<Cells> {
    let all: Vec<_> = model.placed().collect();
    let grid = Space { unit: 1.0 / grain, z_up: true };
    em_base::par::map(all.len(), |i| {
        let (part, body) = all[i];
        let p: Vec<W3> = body.p.iter().map(|&p| grid.placed(part, p)).collect();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for q in &p {
            (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(q[k]), hi[k].max(q[k])));
        }
        let lo = lo.map(|c| c.floor());
        let size: [usize; 3] = std::array::from_fn(|k| (hi[k].ceil() - lo[k]).max(1.0) as usize);
        let mut cells = Cells { lo: lo.map(|c| c as i32), size, of: vec![0; size.iter().product()] };
        let run = |t: usize| body.runs.iter().position(|(_, r)| r.contains(&t)).expect("every triangle is in one").min(254) as u8 + 1;
        let tri: Vec<([W3; 3], u8)> = body.outwards(part).enumerate().map(|(t, c)| (c.map(|i| std::array::from_fn(|k| p[i as usize][k] - lo[k])), run(t))).collect();
        if body.is_solid() {
            [2, 0, 1].into_iter().for_each(|along| cells.fill(&tri, along));
        }
        cells.cover(&tri);
        while cells.part() {}
        cells
    })
}

impl Cells {
    fn at(&self, [x, y, z]: [usize; 3]) -> usize {
        x + self.size[0] * (y + self.size[1] * z)
    }

    /// Fill the cells whose middles are within a closed surface, by lines along
    /// one axis. Where the solid is so thin that a line meets no middle within it,
    /// the cell is filled in which that place is: a wall is one cell thick at
    /// least, whichever way it stands.
    fn fill(&mut self, tri: &[([W3; 3], u8)], along: usize) {
        let [u, v] = [(along + 1) % 3, (along + 2) % 3];
        let (wide, deep, high) = (self.size[u], self.size[v], self.size[along]);
        let mut lines: Vec<Vec<Crossing>> = vec![vec![]; wide * deep];
        for (t, run) in tri {
            let [a, b, c] = t.map(|p| [p[u], p[v], p[along]]);
            let reach = |k: usize, most: usize| {
                let (lo, hi) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
                (lo - 0.5).ceil().max(0.0) as usize..((hi - 0.5).floor() + 1.0).clamp(0.0, most as f64) as usize
            };
            for y in reach(1, deep) {
                for x in reach(0, wide) {
                    let p = [x as f64 + 0.5, y as f64 + 0.5];
                    let out = left_of(&a, &b, p);
                    if left_of(&b, &c, p) != out || left_of(&c, &a, p) != out {
                        continue;
                    }
                    let (i, j, k) = (turn(&b, &c, p), turn(&c, &a, p), turn(&a, &b, p));
                    let far = if i + j + k == 0.0 { a[2] } else { (i * a[2] + j * b[2] + k * c[2]) / (i + j + k) };
                    lines[x + wide * y].push((far, out, *run));
                }
            }
        }
        for (k, line) in lines.iter_mut().enumerate() {
            line.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut mark = |far: usize, run: u8| {
                let mut at = [k % wide, k / wide, 0];
                at.rotate_right(along + 1);
                at[along] = far.min(high - 1);
                let i = self.at(at);
                if self.of[i] == 0 {
                    self.of[i] = run;
                }
            };
            // How many times it is within the solid, and since where.
            let mut within = 0;
            let mut since: Crossing = (0.0, false, 0);
            for &(far, out, run) in line.iter() {
                within += if out { -1 } else { 1 };
                if !out && within == 1 {
                    since = (far, out, run);
                }
                if !out || within != 0 {
                    continue;
                }
                let level = |h: f64| (h - 0.5).ceil().max(0.0) as usize;
                let (from, to) = (level(since.0), level(far));
                let middle = 0.5 * (since.0 + far);
                if from == to {
                    mark(middle as usize, since.2);
                } else if along == 2 {
                    (from..to).for_each(|z| mark(z, if z as f64 + 0.5 < middle { since.2 } else { run }));
                }
            }
        }
    }

    /// Mark the cells that the surface goes through where nothing is filled near
    /// it: a sheet, and a thread that no line has met.
    fn cover(&mut self, tri: &[([W3; 3], u8)]) {
        let mut skin = vec![0; self.of.len()];
        for ([a, b, c], run) in tri {
            let long = |a: &W3, b: &W3| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max);
            let steps = (2.0 * long(a, b).max(long(b, c)).max(long(c, a))).ceil().max(1.0) as usize;
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let (u, v) = (i as f64 / steps as f64, j as f64 / steps as f64);
                    let at = std::array::from_fn(|k| ((a[k] + (b[k] - a[k]) * u + (c[k] - a[k]) * v) as usize).min(self.size[k] - 1));
                    skin[self.at(at)] = *run;
                }
            }
        }
        let empty: Vec<usize> = (0..skin.len()).filter(|&i| skin[i] > 0 && self.of[i] == 0).collect();
        // Where the solid is thick, one of the cells around is filled.
        let mut thin = vec![false; skin.len()];
        empty.iter().filter(|&&i| self.around(i).all(|k| self.of[k] == 0)).for_each(|&i| thin[i] = true);
        // One more on the way back leaves no gap between a thread and its solid.
        for i in empty {
            if thin[i] || self.around(i).any(|k| thin[k]) {
                self.of[i] = skin[i];
            }
        }
    }

    /// The cells around one.
    fn around(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let [wide, deep, _] = self.size;
        let here = [i % wide, i / wide % deep, i / wide / deep];
        (0..27).filter(|n| *n != 13).filter_map(move |n| {
            let step = [n % 3, n / 3 % 3, n / 9];
            let at: [usize; 3] = std::array::from_fn(|k| (here[k] + step[k]).wrapping_sub(1));
            (0..3).all(|k| at[k] < self.size[k]).then(|| self.at(at))
        })
    }

    /// Two cells that touch along an edge alone get a third beside them: the
    /// surface around them would be on both sides of that edge. Were there any?
    fn part(&mut self) -> bool {
        let mut any = false;
        for z in 0..self.size[2] {
            for y in 0..self.size[1] {
                for x in 0..self.size[0] {
                    for (u, v) in [(0, 1), (0, 2), (1, 2)] {
                        let here = [x, y, z];
                        if here[u] + 1 == self.size[u] || here[v] + 1 == self.size[v] {
                            continue;
                        }
                        let step = |du: usize, dv: usize| {
                            let mut at = here;
                            at[u] += du;
                            at[v] += dv;
                            self.at(at)
                        };
                        let four = [step(0, 0), step(1, 1), step(1, 0), step(0, 1)];
                        let [a, b, c, d] = four.map(|i| self.of[i]);
                        if a > 0 && b > 0 && c == 0 && d == 0 {
                            self.of[four[2]] = a;
                            any = true;
                        } else if a == 0 && b == 0 && c > 0 && d > 0 {
                            self.of[four[0]] = c;
                            any = true;
                        }
                    }
                }
            }
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::{item, stuff};
    use em_base::{v3, Xf, V3};
    use em_geo::{shapes, Mesh};
    use em_scene::Thing;

    fn count(mesh: Mesh, xf: Xf, grain: f64) -> f64 {
        let thing = Thing { name: "it".into(), on: None, origin: V3::ZERO, items: vec![item(mesh, xf, &[&stuff("clay", &[])])] };
        cells(&Model::new("it", &[thing], 0.0), grain)[0].of.iter().filter(|c| **c > 0).count() as f64 * grain.powi(3)
    }

    #[test]
    fn a_solid_fills_as_many_cells_as_it_is_large() {
        // Its faces go through the middles of cells and along their sides.
        assert_eq!(count(shapes::rounded_box(v3(4.0, 3.0, 2.0), 0.0, 1), Xf::ID, 0.5), 24.0);
        let ball = count(shapes::sphere(5.0, 96), Xf::translate(v3(0.31, 7.2, -4.0)), 0.1);
        assert!((ball / 523.6 - 1.0).abs() < 2e-3, "{ball}");
        // A mirror image is as full.
        assert_eq!(count(shapes::rounded_box(v3(4.0, 3.0, 2.0), 0.0, 1), Xf::scale(v3(-1.0, 1.0, 1.0)), 0.5), 24.0);
    }

    #[test]
    fn what_is_thinner_than_a_cell_is_still_there() {
        // A wall thinner than a cell, lying, standing and as a sheet.
        for size in [v3(10.0, 0.01, 10.0), v3(0.01, 10.0, 10.0), v3(10.0, 10.0, 0.01)] {
            assert_eq!(count(shapes::rounded_box(size, 0.0, 1), Xf::translate(v3(5.0, 5.0, 5.0)), 0.5), 50.0, "{size:?}");
        }
        assert_eq!(count(shapes::plane(9.9, 9.9), Xf::translate(v3(5.0, 0.12, 5.0)), 0.5), 50.0);
        // A needle of half a cell on a block: no line goes along it.
        let mut pin = shapes::rounded_box(v3(0.2, 6.0, 0.2), 0.0, 1);
        pin.transform(&Xf::translate(v3(0.5, 0.9, 0.5)));
        pin.append(&shapes::rounded_box(v3(3.0, 1.0, 3.0), 0.0, 1));
        let thing = Thing { name: "pin".into(), on: None, origin: V3::ZERO, items: vec![item(pin, Xf::translate(v3(1.5, 0.0, 1.5)), &[&stuff("steel", &[])])] };
        let pin = &cells(&Model::new("it", &[thing], 0.0), 0.5)[0];
        assert!((0..pin.size[2]).all(|z| (0..pin.size[0] * pin.size[1]).any(|i| pin.of[i + pin.size[0] * pin.size[1] * z] > 0)), "it has a gap");
    }

    #[test]
    fn no_two_cells_touch_along_an_edge_alone() {
        let mut c = Cells { lo: [0; 3], size: [2, 2, 2], of: vec![1, 0, 0, 1, 0, 0, 0, 0] };
        while c.part() {}
        assert_eq!(c.of, [1, 1, 0, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn cells_have_a_size_that_one_can_say() {
        let of = |long: f32| {
            let thing = Thing { name: "it".into(), on: None, origin: V3::ZERO, items: vec![item(shapes::rounded_box(v3(long, 1.0, 1.0), 0.0, 1), Xf::ID, &[&stuff("clay", &[])])] };
            grain(&Model::new("it", &[thing], 0.0))
        };
        for (long, want) in [(40.0, 0.2), (12.0, 0.05), (25.0, 0.1), (1700.0, 10.0)] {
            assert!((of(long) / want - 1.0).abs() < 1e-9, "{long}: {}", of(long));
        }
    }
}
