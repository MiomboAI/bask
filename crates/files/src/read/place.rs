//! Where something is: its three axes and its origin.

use em_body::wide::{six_volumes, W3};

#[derive(Copy, Clone)]
pub struct Place(pub [W3; 4]);

impl Place {
    pub const HERE: Place = Place([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]]);

    pub fn at(&self, p: W3) -> W3 {
        let m = &self.0;
        std::array::from_fn(|k| m[0][k] * p[0] + m[1][k] * p[1] + m[2][k] * p[2] + m[3][k])
    }

    /// Something that has the place `own` within what is at this one.
    pub fn with(&self, own: Place) -> Place {
        let [x, y, z, o] = own.0;
        let turned = Place([self.0[0], self.0[1], self.0[2], [0.0; 3]]);
        Place([turned.at(x), turned.at(y), turned.at(z), self.at(o)])
    }

    /// A triangle as it looks there: in a mirror it goes the other way round.
    pub fn face(&self, [a, b, c]: [usize; 3]) -> [usize; 3] {
        if six_volumes([self.0[0], self.0[1], self.0[2]]) < 0.0 { [a, c, b] } else { [a, b, c] }
    }
}
