//! Where the programs run: each in a sealed box on four processors, with what
//! it took written down.

use super::ours;
use super::plan::Plan;
use super::theirs::{self, Setting};
use crate::args::Args;
use em_base::hash;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SIZE: [usize; 2] = [640, 360];

/// What Jolteon's best noise filter has learnt. It comes from elsewhere, and
/// without it a win of ours would mean nothing.
const LEARNT: &str = "weights/rtvsd_col_alb_nrm_i8.tza";

/// What takes less than this many processor seconds is done again and again for
/// so long, and the mean counts: what a program took is told in hundredths only.
const LONG: f64 = 0.5;

/// One way to make a picture of a scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Paths per pixel, with our noise filter or without.
    Ours { paths: f64, raw: bool },
    /// Our sketch, which has light but follows no paths.
    OurSketch,
    /// Shapes and colours without the light of the scene, as we draw them and as
    /// Sculta does.
    OurShapes,
    TheirShapes,
    /// The same as it would be without end, by random numbers of its own.
    OurTruth { paths: u32, seed: u32 },
    Theirs(Setting),
}

/// The random numbers that their pictures begin with unless told otherwise.
const SEED: u32 = 42;

impl Way {
    pub fn ours(paths: f64, raw: bool) -> Way {
        Way::Ours { paths, raw }
    }

    pub fn theirs(engine: &'static str, paths: u32, filter: &'static str) -> Way {
        Way::Theirs(Setting { engine, half: false, paths, filter, seed: SEED, size: SIZE, strict: false })
    }

    /// Jolteon's quickest engine, which works at half the size and enlarges.
    pub fn their_half() -> Way {
        Way::Theirs(Setting { engine: "realtime", half: true, paths: 1, filter: "off", seed: SEED, size: SIZE, strict: false })
    }

    pub fn their_truth(paths: u32, seed: u32) -> Way {
        Way::Theirs(Setting { engine: "pt", half: false, paths, filter: "off", seed: SEED + 1000 * seed, size: SIZE, strict: false })
    }

    pub fn side(&self) -> &'static str {
        if let Way::Theirs(_) | Way::TheirShapes = self { "theirs" } else { "ours" }
    }

    /// Whether the light of the scene is in it.
    pub fn lit(&self) -> bool {
        !matches!(self, Way::OurShapes | Way::TheirShapes)
    }

    /// Short, and good for a file.
    pub fn name(&self) -> String {
        match self {
            Way::Ours { paths, raw } => format!("look-{paths}{}", if *raw { "-raw" } else { "" }),
            Way::OurSketch => "look-quick".into(),
            Way::OurShapes => "look-plain".into(),
            Way::TheirShapes => "sculta".into(),
            Way::OurTruth { paths, seed } => format!("exact-{paths}-{seed}"),
            Way::Theirs(Setting { engine: "pt", paths, filter, seed, .. }) => format!("pt-{paths}-{filter}{}", if *seed == SEED { String::new() } else { format!("-{seed}") }),
            Way::Theirs(s) => format!("{}{}", s.engine, if s.half { "-half" } else { "" }),
        }
    }
}

/// What a run took, and what it said.
#[derive(Clone, Debug)]
pub struct Took {
    /// Processor seconds, the system's for it included.
    pub seconds: f64,
    pub megabytes: f64,
    pub said: String,
    pub well: bool,
}

pub struct Shop {
    /// The script that runs a program in its box.
    sealed: PathBuf,
    /// Where the programs are that it runs.
    programs: PathBuf,
    /// Where scenes, pictures and reports go.
    pub out: PathBuf,
}

impl Shop {
    /// From the options `out` and `box`; the programs are where the box has
    /// them from, too.
    pub fn open(args: &Args) -> Result<Shop, String> {
        let out = PathBuf::from(args.get("out"));
        fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        let home = std::env::var("DUEL").unwrap_or("target/duel".into());
        let shop = Shop { sealed: args.maybe("box").unwrap_or("evals/duel/box").into(), programs: Path::new(&home).join("programs"), out };
        let missing = ["em", "jolteon", "sculta", LEARNT].into_iter().find(|p| !shop.programs.join(p).exists());
        missing.map_or(Ok(shop), |p| Err(format!("there is no {p} in {home}/programs: evals/duel/fetch puts it there")))
    }

    /// Of a scene as a side has it and of the program that shows it: what is
    /// measured holds for these only.
    pub fn print(&self, p: &Plan, way: &Way) -> Result<String, String> {
        let (scene, program) = match way {
            Way::TheirShapes => (theirs::shapes(p) + &theirs::view(p, SIZE), "sculta"),
            Way::Theirs(_) => (theirs::script(p, &Setting { engine: "pt", half: false, paths: 1, filter: "off", seed: 1, size: SIZE, strict: false }), "jolteon"),
            _ => (ours::film(p), "em"),
        };
        let program = self.programs.join(program);
        let bytes = fs::read(&program).map_err(|e| format!("{}: {e}", program.display()))?;
        Ok(format!("{:016x}", hash::combine64(hash::bytes64(scene.as_bytes()), hash::bytes64(&bytes))))
    }

    /// A picture that is made only once for a scene and a program.
    pub fn kept(&self, p: &Plan, way: &Way) -> Result<PathBuf, String> {
        let path = self.out.join("truth").join(format!("{}-{}-{}.png", p.name, way.name(), self.print(p, way)?));
        if !path.exists() {
            fs::create_dir_all(path.parent().expect("has a folder")).map_err(|e| format!("{}: {e}", path.display()))?;
            eprintln!("{}: {} {}, which takes minutes", p.name, way.side(), way.name());
            let (made, _) = self.picture(p, way)?;
            fs::rename(&made, &path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(path)
    }

    /// Make a picture of a plan. Its file is named after the way it was made.
    pub fn picture(&self, p: &Plan, way: &Way) -> Result<(PathBuf, Took), String> {
        let dir = self.out.join(&p.name);
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let png = format!("{}-{}.png", way.side(), way.name());
        let write = |name: &str, text: &str| fs::write(dir.join(name), text).map_err(|e| format!("{name}: {e}"));
        let size = format!("{}x{}", SIZE[0], SIZE[1]);
        let line: Vec<String> = match way {
            Way::Theirs(set) => {
                let script = format!("theirs-{}.jolt", way.name());
                write(&script, &theirs::script(p, set))?;
                let strict = if set.strict { None } else { Some("--no-strict".into()) };
                ["jolteon", "eval", &script, "--out", &png].map(String::from).into_iter().chain(strict).collect()
            }
            Way::TheirShapes => {
                write("theirs.sculta", &theirs::shapes(p))?;
                write("view.json", &theirs::view(p, SIZE))?;
                ["sculta", "render", "--scene", "--camera", "view.json", "--out", &png, "theirs.sculta"].map(String::from).into()
            }
            _ => {
                write("ours.em", &ours::film(p))?;
                let how = match way {
                    Way::OurTruth { paths, seed } => format!("--spp {paths} --exact {seed}"),
                    Way::Ours { paths, raw } => format!("--spp {paths}{}", if *raw { " --raw" } else { "" }),
                    Way::OurSketch => "--quick".into(),
                    Way::OurShapes => "--plain".into(),
                    Way::Theirs(_) | Way::TheirShapes => unreachable!("handled above"),
                };
                ["em", "look", "ours.em", "--size", &size, "-o", &png].into_iter().chain(how.split(' ')).map(String::from).collect()
            }
        };
        let _ = fs::remove_file(dir.join(&png));
        let mut took = self.run(&dir, &line)?;
        if took.seconds < LONG {
            took.seconds = self.mean(&dir, &line, (LONG / took.seconds.max(0.01)).ceil())?;
        }
        let path = dir.join(png);
        if !path.exists() {
            return Err(format!("{}: {} made no picture:\n{}", p.name, line.join(" "), took.said));
        }
        Ok((path, took))
    }

    /// Processor seconds of one run out of so many, one after the other in one box.
    fn mean(&self, dir: &Path, line: &[String], times: f64) -> Result<f64, String> {
        let again = format!("i=0; while [ $i -lt {times} ]; do \"$@\"; i=$((i + 1)); done");
        let all: Vec<String> = ["sh", "-c", &again, "sh"].map(String::from).into_iter().chain(line.iter().cloned()).collect();
        Ok(self.run(dir, &all)?.seconds / times)
    }

    /// Run a program in a folder.
    pub fn run(&self, dir: &Path, line: &[String]) -> Result<Took, String> {
        let done = Command::new(&self.sealed).arg(dir).args(line).output().map_err(|e| format!("{}: {e}", self.sealed.display()))?;
        let said = String::from_utf8_lossy(&done.stdout).into_owned() + &String::from_utf8_lossy(&done.stderr);
        let took = fs::read_to_string(dir.join("took")).map_err(|e| format!("{} did not run: {e}\n{said}", line.join(" ")))?;
        let _ = fs::remove_file(dir.join("took"));
        // Something may stand before the numbers, that it ended with an error.
        let n: Vec<f64> = took.lines().last().unwrap_or("").split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let [user, system, kb] = n[..] else { return Err(format!("{}: what it took is {took:?}", line.join(" "))) };
        Ok(Took { seconds: user + system, megabytes: kb / 1024.0, said, well: done.status.success() })
    }
}

/// How busy the machine is, for the record: processes that want to run.
pub fn load() -> f64 {
    let load = fs::read_to_string("/proc/loadavg").ok().and_then(|l| l.split(' ').next()?.parse().ok());
    load.unwrap_or(0.0)
}
