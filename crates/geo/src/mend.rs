//! Corners that a formula put nowhere: 1/x has no height where x is 0.

use crate::mesh::Mesh;
use em_base::V3;

impl Mesh {
    /// Put corners that have no place, or one farther out than `far`, amid
    /// those they are joined to. Where these have none either there is a hole.
    /// False if nothing is left.
    pub fn mend(&mut self, far: f32) -> bool {
        let placed = |p: &V3| [p.x, p.y, p.z].iter().all(|c| c.abs() <= far);
        let astray = |m: &Mesh, i: usize| !placed(&m.p[i]) || !m.n[i].is_finite();
        let lost: Vec<bool> = (0..self.p.len()).map(|i| astray(self, i)).collect();
        if !lost.contains(&true) {
            return true;
        }
        let mut amid = vec![(V3::ZERO, 0.0); self.p.len()];
        for t in &self.tri {
            let known: Vec<V3> = t.iter().map(|&i| self.p[i as usize]).filter(placed).collect();
            let sum = known.iter().fold(V3::ZERO, |s, p| s + *p);
            for i in t.map(|i| i as usize).into_iter().filter(|&i| !placed(&self.p[i])) {
                amid[i] = (amid[i].0 + sum, amid[i].1 + known.len() as f32);
            }
        }
        for (p, (sum, n)) in self.p.iter_mut().zip(amid).filter(|(_, a)| a.1 > 0.0) {
            *p = sum / n;
        }
        *self = self.part(|t| self.tri[t].iter().all(|&i| placed(&self.p[i as usize])));
        self.even_out();
        !self.tri.is_empty()
    }

    /// Give corners whose normal is none that of the faces around them.
    fn even_out(&mut self) {
        let mut around = vec![V3::ZERO; self.p.len()];
        for t in 0..self.tri.len() {
            let face = self.face_normal(t, 0.0);
            self.tri[t].iter().for_each(|&i| around[i as usize] += face);
        }
        self.n.iter_mut().zip(around).filter(|(n, _)| !n.is_finite()).for_each(|(n, a)| *n = a.norm());
    }
}

#[cfg(test)]
mod tests {
    use crate::shapes::height_grid;

    /// A height that is none at one point is that of its surroundings; where
    /// there is none far and wide there is a hole, and what has none anywhere
    /// is nothing.
    #[test]
    fn what_a_formula_puts_nowhere_goes_where_the_rest_is() {
        let made = |h: &dyn Fn(f32, f32) -> f32| {
            let rows: Vec<Vec<f32>> = (0..=20).map(|j| (0..=20).map(|i| h(i as f32 - 10.0, j as f32 - 10.0)).collect()).collect();
            let mut m = height_grid(20.0, 20.0, 20, 20, &rows);
            let any = m.mend(1e7);
            assert!(m.p.iter().chain(&m.n).all(|v| v.is_finite()));
            (any, m)
        };
        let (any, pole) = made(&|x, z| 1.0 / (x * x + z * z));
        let top = pole.p.iter().find(|p| p.x == 0.0 && p.z == 0.0).expect("the middle is still there");
        assert!(any && pole.tri.len() == 800 && (0.5..=1.0).contains(&top.y), "{top:?}");
        let (any, step) = made(&|x, _| 1.0 / x);
        assert!(any && step.tri.len() == 800 && step.p.iter().filter(|p| p.x == 0.0).all(|p| p.y.abs() < 1e-5));
        let (any, half) = made(&|x, _| if x > 0.0 { f32::NAN } else { 2.0 });
        assert!(any && half.tri.len() == 440 && half.bounds().hi.x < 1.0, "{}", half.tri.len());
        assert!(!made(&|_, _| 1e30).0);
        assert!(made(&|x, _| x).1.p.len() == 21 * 21);
    }
}
