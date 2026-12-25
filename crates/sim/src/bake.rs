//! Running a process once and looking at any moment of it.

use std::collections::VecDeque;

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
    seen: VecDeque<P::State>,
    /// Tick of the first state remembered.
    first: usize,
    /// For large states: how many to remember, and how to start over when an
    /// earlier one is asked for.
    again: Option<(usize, Box<dyn Fn() -> P>)>,
}

impl<P: Process> Bake<P> {
    pub fn new(process: P) -> Bake<P> {
        Bake { seen: [process.state()].into(), process, first: 0, again: None }
    }

    /// One that forgets all but the last few states.
    pub fn brief(keep: usize, make: impl Fn() -> P + 'static) -> Bake<P> {
        let first = Bake::new(make());
        Bake { again: Some((keep, Box::new(make))), ..first }
    }

    /// The states on either side of `t` seconds after the beginning, and how
    /// far `t` lies between them.
    pub fn at(&mut self, t: f32) -> (&P::State, &P::State, f32) {
        self.run(t);
        self.get(t)
    }

    /// Make sure of the states around `t`.
    pub fn run(&mut self, t: f32) {
        let k = (t * RATE).max(0.0) as usize;
        if let Some((_, make)) = self.again.as_ref().filter(|_| k < self.first) {
            self.process = make();
            self.seen = [self.process.state()].into();
            self.first = 0;
        }
        while self.first + self.seen.len() < k + 2 {
            self.process.tick();
            self.seen.push_back(self.process.state());
            if self.again.as_ref().is_some_and(|a| self.seen.len() > a.0) {
                self.seen.pop_front();
                self.first += 1;
            }
        }
    }

    /// `at`, for a moment it has run past already.
    pub fn get(&self, t: f32) -> (&P::State, &P::State, f32) {
        let x = (t * RATE).max(0.0);
        let k = x as usize;
        (&self.seen[k - self.first], &self.seen[k + 1 - self.first], x - k as f32)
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
        let mut c = Bake::brief(3, || Count(0));
        assert_eq!(ask(&mut c, 2.51), late);
        assert_eq!((ask(&mut c, 2.5).0, c.seen.len()), (150, 3));
        assert_eq!(ask(&mut c, 0.1), ask(&mut a, 0.1));
    }
}
