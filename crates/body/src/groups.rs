//! Which of many belong together.

/// They go by their numbers, and each is alone at first.
pub struct Groups(Vec<u32>);

impl Groups {
    pub fn new(many: usize) -> Groups {
        Groups((0..many as u32).collect())
    }

    /// The first of those that `i` is together with.
    pub fn first(&mut self, i: u32) -> u32 {
        let (to, mut i) = (&mut self.0, i as usize);
        while to[i] as usize != i {
            // Half as far the next time.
            to[i] = to[to[i] as usize];
            i = to[i] as usize;
        }
        i as u32
    }

    pub fn unite(&mut self, a: u32, b: u32) {
        let (x, y) = (self.first(a), self.first(b));
        self.0[x.max(y) as usize] = x.min(y);
    }
}
