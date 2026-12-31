//! Rows B and C: what each side takes for a first look at a scene, with its
//! light and without, and for a final picture that is as near to its own truth
//! as the other's.

use super::gate::same;
use super::picture::Picture;
use super::plan::Plan;
use super::runs::{cheapest, to_the_aim, Known, Run, Runs, AIMS};
use super::shop::{load, Shop, Way, SIZE};
use crate::args::Args;

/// Paths of either half of a truth, to begin with, and how near the two have to
/// come to each other, in dB. Noise that is left in them makes a truth darker
/// than it is, since pictures show twice the light less than twice as bright,
/// and nothing that is compared with it could come very near.
const HALF: u32 = 256;
const ALIKE: f64 = 34.0;
/// Processor seconds that one picture may take. A tool that needs more does
/// not get there.
const ENOUGH: f64 = 200.0;
/// How often what counts is measured, both sides in turn.
const ROUNDS: usize = 5;

/// `evals time`: measure what is not measured yet, into `runs.jsonl`.
pub fn time(args: &Args) -> Result<(), String> {
    let shop = Shop::open(args)?;
    let rounds = args.number("rounds", ROUNDS)?;
    let mut runs = Runs::open(&shop.out)?;
    for file in &args.files {
        let p = Plan::open(file)?;
        let truths = [truth(&shop, &p, "ours")?, truth(&shop, &p, "theirs")?];
        let grain = |t: &[Picture; 2]| t[0].apart(&t[1]);
        let a = truths[0][0].agrees(&truths[1][0]);
        eprintln!("{}: light {:.2}, outlines {:.2}, level {:.2}; halves {:.1} and {:.1} dB apart", p.name, a.light, a.outlines, a.level, grain(&truths[0]), grain(&truths[1]));
        if !same(&a) {
            return Err(format!("{}: the two sides do not show the same scene: see `evals plan`", p.name));
        }
        let mut sides = [Side { shop: &shop, plan: &p, truth: &truths[0], name: "ours" }, Side { shop: &shop, plan: &p, truth: &truths[1], name: "theirs" }];
        sides.iter_mut().try_for_each(|s| s.climb(&mut runs))?;
        for round in 1..rounds {
            for s in &sides {
                for way in s.that_count(&runs) {
                    if s.known(&way, &runs).is_some_and(|k| k.runs <= round) {
                        s.run(&way, &mut runs)?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// One tool on one plan.
struct Side<'a> {
    shop: &'a Shop,
    plan: &'a Plan,
    truth: &'a [Picture; 2],
    name: &'static str,
}

impl Side<'_> {
    fn known(&self, way: &Way, runs: &Runs) -> Option<Known> {
        let all = if way.lit() { runs.known(&self.plan.name, self.name) } else { runs.shapes(&self.plan.name, self.name) };
        all.into_iter().find(|k| k.way == way.name())
    }

    /// Every way to take out noise with more and more paths, until it is there.
    fn climb(&mut self, runs: &mut Runs) -> Result<(), String> {
        for ladder in ladders(self.name) {
            for way in ladder {
                let print = self.shop.print(self.plan, &way)?;
                let fresh = runs.all.iter().any(|r| r.plan == self.plan.name && r.side == self.name && r.way == way.name() && r.print == print);
                if !fresh {
                    self.run(&way, runs)?;
                }
                if self.known(&way, runs).is_some_and(|k| k.near >= AIMS[1] || k.seconds[0] > ENOUGH) {
                    break;
                }
            }
        }
        Ok(())
    }

    fn run(&self, way: &Way, runs: &mut Runs) -> Result<(), String> {
        let load = load();
        let (path, took) = self.shop.picture(self.plan, way)?;
        let seen = Picture::read(&path, SIZE[0], SIZE[1])?;
        let (kind, paths) = Run::kind(way);
        let r = Run {
            plan: self.plan.name.clone(),
            side: self.name.into(),
            way: way.name(),
            kind,
            paths,
            print: self.shop.print(self.plan, way)?,
            seconds: took.seconds,
            megabytes: took.megabytes,
            near: seen.near(self.truth),
            shows: seen.agrees(&self.truth[0]),
            load,
        };
        eprintln!("  {} {}: {:.3} s, {:.0} MB, {:.1} dB{}", r.side, r.way, r.seconds, r.megabytes, r.near, if r.shows.holds() { "" } else { ", another picture" });
        runs.add(r)
    }

    /// The ways that the numbers of the rows are read from.
    fn that_count(&self, runs: &Runs) -> Vec<Way> {
        let known = runs.known(&self.plan.name, self.name);
        let mut names: Vec<String> = [cheapest(&known, false), cheapest(&known, true)].into_iter().flatten().map(|k: &Known| k.way.clone()).collect();
        names.extend(AIMS.into_iter().filter_map(|aim| to_the_aim(&known, aim)).flat_map(|(cost, _)| cost.by));
        ladders(self.name).into_iter().flatten().filter(|w| !w.lit() || names.contains(&w.name())).collect()
    }
}

/// The ways to be tried, each ladder by the paths that they take.
fn ladders(side: &str) -> Vec<Vec<Way>> {
    let doubling = |from: u32| (0..).map(move |k| from << k).take_while(|n| *n <= 1024);
    if side == "ours" {
        let climb = |raw: bool| [0.25, 0.5].into_iter().chain(doubling(1).map(f64::from)).map(|n| Way::ours(n, raw)).collect();
        return vec![vec![Way::OurShapes], vec![Way::OurSketch], climb(false), climb(true)];
    }
    let climb = |filter: &'static str| doubling(1).map(|n| Way::theirs("pt", n, filter)).collect();
    let quick = [Way::TheirShapes, Way::their_half(), Way::theirs("realtime", 1, "off"), Way::theirs("fast", 1, "off")];
    quick.map(|w| vec![w]).into_iter().chain([climb("atrous"), climb("oidn3"), climb("off")]).collect()
}

/// What a side's picture of a plan would be without end, in two halves which
/// share no random numbers. They are made once for a scene and a program.
fn truth(shop: &Shop, p: &Plan, side: &'static str) -> Result<[Picture; 2], String> {
    let halves = |paths: u32| {
        let half = |seed: u32| {
            let way = if side == "ours" { Way::OurTruth { paths, seed } } else { Way::their_truth(paths, seed) };
            Picture::read(&shop.kept(p, &way)?, SIZE[0], SIZE[1])
        };
        Ok::<_, String>([half(1)?, half(2)?])
    };
    let mut paths = HALF;
    loop {
        let found = halves(paths)?;
        let more = enough(paths, found[0].apart(&found[1]));
        if more == paths {
            return Ok(found);
        }
        paths = more;
    }
}

/// Paths that halves need which are so many dB `apart` with `paths`: noise
/// falls by 3 dB whenever they are doubled.
fn enough(paths: u32, apart: f64) -> u32 {
    paths << ((ALIKE - apart) / 3.0103).ceil().clamp(0.0, 6.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_truth_gets_the_paths_it_needs() {
        assert_eq!([enough(256, 39.8), enough(256, 34.0), enough(256, 33.9), enough(256, 25.4)], [256, 256, 512, 2048]);
    }
}
