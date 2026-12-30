//! The units and directions that formats have. Ours are centimetres with y up.

use crate::body::Body;
use crate::model::Part;
use crate::wide::{wide, W3};
use em_base::{Xf, V3};

#[derive(Copy, Clone)]
pub struct Space {
    /// So many of its units are a centimetre.
    pub unit: f64,
    /// Else y is.
    pub z_up: bool,
}

pub const METRES: Space = Space { unit: 0.01, z_up: false };
pub const CENTIMETRES: Space = Space { unit: 1.0, z_up: false };
/// Millimetres, as machines have them.
pub const PRINTED: Space = Space { unit: 10.0, z_up: true };

impl Space {
    fn turned(&self, [x, y, z]: W3) -> W3 {
        if self.z_up { [x, -z, y] } else { [x, y, z] }
    }

    pub fn point(&self, p: W3) -> W3 {
        self.turned(p.map(|c| c * self.unit))
    }

    /// The place `p` of a body where its part has it. Single precision would
    /// make a crumb at the end of a table coarse.
    pub fn placed(&self, part: &Part, p: V3) -> W3 {
        let [x, y, z, o] = [part.xf.x, part.xf.y, part.xf.z, part.xf.o].map(wide);
        let p = wide(p);
        self.point(std::array::from_fn(|k| x[k] * p[0] + y[k] * p[1] + z[k] * p[2] + o[k]))
    }

    /// A body where its part has it in single precision, and those of its
    /// triangles that are still ones then, each with its run. What is too small for
    /// that leaves no gap.
    pub fn single(&self, part: &Part, body: &Body) -> (Vec<[f32; 3]>, Vec<(usize, [u32; 3])>) {
        let p: Vec<[f32; 3]> = body.p.iter().map(|&p| self.placed(part, p).map(|c| c as f32)).collect();
        let runs = body.runs.iter().enumerate().flat_map(|(k, (_, run))| run.clone().map(move |_| k));
        let tri = runs.zip(body.outwards(part)).filter(|(_, t)| {
            let [a, b, c] = t.map(|i| p[i as usize]);
            a != b && b != c && c != a
        });
        let tri = tri.collect();
        (p, tri)
    }

    /// The same turn, size and place there: where its three axes point, and its
    /// origin.
    pub fn columns(&self, m: &Xf) -> [W3; 4] {
        let [x, y, z] = [m.x, m.y, m.z].map(|v| self.turned(wide(v)));
        let o = self.point(wide(m.o));
        if self.z_up { [x, z.map(|c| -c), y, o] } else { [x, y, z, o] }
    }

    /// So many digits behind the point tell the places of `body` to a millionth
    /// of its size where `xf` puts it, and to a thousandth of a unit at least.
    pub fn digits(&self, body: &Body, xf: &Xf) -> usize {
        let size = body.bounds(xf).size().max_comp() as f64 * self.unit;
        (6.0 - size.max(1e-9).log10()).ceil().clamp(3.0, 9.0) as usize
    }
}

/// A round length, cm, as one says it: `2mm`, `10cm`.
pub fn length(v: f64) -> String {
    let (v, unit) = if v < 1.0 { (v * 10.0, "mm") } else { (v, "cm") };
    format!("{}{unit}", (v * 1e6).round() / 1e6)
}
