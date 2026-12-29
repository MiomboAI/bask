//! Running a process once and looking at any moment of it.

use std::collections::VecDeque;

/// Ticks per second of every simulation.
pub const RATE: f32 = 60.0;

/// Of a process with large states so many moments are kept at the most, to go on from when
/// an earlier one is asked for, and so many ticks lie between them at first.
const MARKS: usize = 8;
const APART: usize = 30;

/// Something that advances by `1 / RATE` seconds at a time.
pub trait Process {
    type State;
    fn state(&self) -> Self::State;
    fn tick(&mut self);
}

/// A process with a memory. It runs as far as anyone has looked, always in
/// whole ticks from the start or as it was on its way, so the order of
/// questions changes nothing.
pub struct Bake<P: Process> {
    process: P,
    seen: VecDeque<P::State>,
    /// Tick of the first state remembered.
    first: usize,
    /// For large states: how many to remember, and where to go on from when an
    /// earlier one is asked for.
    brief: Option<(usize, Marks<P>)>,
}

/// A process as it was at its beginning and at even distances after that. The
/// further it runs the further apart they are, so that no question costs more
/// than a small part of the whole way.
struct Marks<P> {
    kept: Vec<P>,
    apart: usize,
    copy: fn(&P) -> P,
}

impl<P> Marks<P> {
    /// The number of the last one that is not after `tick`.
    fn before(&self, tick: usize) -> usize {
        (tick / self.apart).min(self.kept.len() - 1)
    }

    /// The `process` comes by `tick`.
    fn pass(&mut self, tick: usize, process: &P) {
        if tick == self.kept.len() * self.apart {
            self.kept.push((self.copy)(process));
            if self.kept.len() > MARKS {
                let mut even = false;
                self.kept.retain(|_| {
                    even = !even;
                    even
                });
                self.apart *= 2;
            }
        }
    }
}

impl<P: Process + Clone> Bake<P> {
    /// One that forgets all but the last few states.
    pub fn brief(keep: usize, process: P) -> Bake<P> {
        let marks = Marks { kept: vec![process.clone()], apart: APART, copy: P::clone };
        Bake { brief: Some((keep, marks)), ..Bake::new(process) }
    }
}

impl<P: Process> Bake<P> {
    pub fn new(process: P) -> Bake<P> {
        Bake { seen: [process.state()].into(), process, first: 0, brief: None }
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
        if let Some((keep, marks)) = &self.brief {
            let mark = marks.before(k);
            // Going on from a mark ahead saves the ticks up to it and loses the states of
            // the question before: only where that is more than these are.
            if k < self.first || mark * marks.apart >= self.first + self.seen.len() + keep {
                self.process = (marks.copy)(&marks.kept[mark]);
                self.seen = [self.process.state()].into();
                self.first = mark * marks.apart;
            }
        }
        while self.first + self.seen.len() < k + 2 {
            self.process.tick();
            self.seen.push_back(self.process.state());
            if let Some((keep, marks)) = &mut self.brief {
                marks.pass(self.first + self.seen.len() - 1, &self.process);
                if self.seen.len() > *keep {
                    self.seen.pop_front();
                    self.first += 1;
                }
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
    use std::{cell::Cell, rc::Rc};

    /// Counts its ticks, and those of all its copies.
    #[derive(Clone, Default)]
    struct Count(u32, Rc<Cell<usize>>);
    impl Process for Count {
        type State = u32;
        fn state(&self) -> u32 {
            self.0
        }
        fn tick(&mut self) {
            self.0 += 1;
            self.1.set(self.1.get() + 1);
        }
    }

    #[test]
    fn any_order_of_questions_gives_the_same_answers() {
        let mut a = Bake::new(Count::default());
        let mut b = Bake::new(Count::default());
        let ask = |s: &mut Bake<Count>, t: f32| {
            let (x, y, f) = s.at(t);
            (*x, *y, f)
        };
        let late = ask(&mut a, 2.51);
        assert_eq!(late.0, 150);
        assert_eq!(ask(&mut a, 0.1), ask(&mut b, 0.1));
        assert_eq!(ask(&mut b, 2.51), late);
        assert_eq!(ask(&mut a, -1.0), (0, 1, 0.0));
        let mut c = Bake::brief(3, Count::default());
        assert_eq!(ask(&mut c, 2.51), late);
        assert_eq!((ask(&mut c, 2.5).0, c.seen.len()), (150, 3));
        assert_eq!(ask(&mut c, 0.1), ask(&mut a, 0.1));
        // On and back in any stride, by the marks and between them.
        for k in 0..400 {
            let t = (k * 7919 % 1217) as f32 / 60.0;
            assert_eq!(ask(&mut c, t), ask(&mut a, t), "at {t} s");
        }
    }

    /// The middle of a shot, its start, its end and then all of it: what has
    /// been played once is not played from the beginning again.
    #[test]
    fn an_earlier_moment_does_not_start_over() {
        let mut c = Bake::brief(8, Count::default());
        let ticks = c.process.1.clone();
        let mut costs = |t: f32| {
            let before = ticks.replace(0);
            c.run(t);
            (before, ticks.get()).1
        };
        assert_eq!(costs(6.5), 391);
        assert!(costs(4.5) <= 61 && costs(8.5) <= 180);
        assert!(costs(4.0) <= 61);
        let film: usize = (0..120).map(|f| costs(4.0 + f as f32 / 24.0)).sum();
        assert!(film <= 300, "{film}");
        assert!(c.brief.unwrap().1.kept.len() <= MARKS);
    }

    /// An exposure asks for its opening, for its closing and then for moments between
    /// the two (crates/sim/src/fog.rs `exposed`), also where a moment kept on the way to a
    /// later question lies just there.
    #[test]
    fn an_exposure_across_a_kept_moment_has_all_its_ticks() {
        for (open, close) in [(208.8, 210.0), (207.6, 210.0), (205.2, 211.2)] {
            let mut c = Bake::brief(8, Count::default());
            c.run(3.9);
            c.run(3.0);
            c.run(open / RATE);
            c.run(close / RATE);
            assert_eq!(*c.get(open / RATE).0, open as u32);
            assert_eq!(*c.get(close / RATE).1, close as u32 + 1);
        }
    }
}
