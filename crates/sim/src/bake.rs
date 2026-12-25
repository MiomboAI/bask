//! Running a process once and looking at any moment of it.

/// Ticks per second of every simulation.
pub const RATE: f32 = 60.0;

/// Something that advances by `1 / RATE` seconds at a time.
pub trait Process {
    type State;
    fn state(&self) -> Self::State;
    fn tick(&mut self);
}

/// A process with a memory. It runs as far as anyone has looked, always in
/// whole ticks from the start, so the order of questions changes nothing.
pub struct Bake<P: Process> {
    process: P,
    seen: Vec<P::State>,
}

impl<P: Process> Bake<P> {
    pub fn new(process: P) -> Bake<P> {
        Bake { seen: vec![process.state()], process }
    }

    /// The states on either side of `t` seconds after the beginning, and how
    /// far `t` lies between them.
    pub fn at(&mut self, t: f32) -> (&P::State, &P::State, f32) {
        self.run(t);
        self.get(t)
    }

    /// Make sure of everything up to `t`.
    pub fn run(&mut self, t: f32) {
        while self.seen.len() < (t * RATE).max(0.0) as usize + 2 {
            self.process.tick();
            self.seen.push(self.process.state());
        }
    }

    /// `at`, for a moment it has run past already.
    pub fn get(&self, t: f32) -> (&P::State, &P::State, f32) {
        let x = (t * RATE).max(0.0);
        let k = x as usize;
        (&self.seen[k], &self.seen[k + 1], x - k as f32)
    }

    /// The process itself, for what never changes.
    pub fn process(&self) -> &P {
        &self.process
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Count(u32);
    impl Process for Count {
        type State = u32;
        fn state(&self) -> u32 {
            self.0
        }
        fn tick(&mut self) {
            self.0 += 1;
        }
    }

    #[test]
    fn any_order_of_questions_gives_the_same_answers() {
        let mut a = Bake::new(Count(0));
        let mut b = Bake::new(Count(0));
        let ask = |s: &mut Bake<Count>, t: f32| {
            let (x, y, f) = s.at(t);
            (*x, *y, f)
        };
        let late = ask(&mut a, 2.51);
        assert_eq!(late.0, 150);
        assert_eq!(ask(&mut a, 0.1), ask(&mut b, 0.1));
        assert_eq!(ask(&mut b, 2.51), late);
        assert_eq!(ask(&mut a, -1.0), (0, 1, 0.0));
    }
}
