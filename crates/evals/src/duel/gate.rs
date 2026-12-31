//! Whether both sides show the same scene. Only then does it mean anything
//! that one of them took longer.

use super::picture::{Agreement, Picture};
use super::plan::Plan;
use super::shop::{Shop, Way, SIZE};
use super::theirs::{self, Setting};
use super::ours;
use crate::args::Args;
use std::fs;
use std::path::Path;

/// Paths for the rival's picture while its exposure is looked for.
const ROUGH: u32 = 16;
/// Brightness of the two may be off by so much, as a share.
const EVEN: f64 = 0.05;
/// How the mean of a finished picture follows a stop of exposure, about: the
/// inverse of that, in stops for a doubling.
const PULL: f64 = 2.0;

/// `evals plan`: write both sides, make a picture of each and compare them.
pub fn plan(args: &Args) -> Result<(), String> {
    let shop = Shop::open(args)?;
    let mut held = 0;
    for file in &args.files {
        let mut p = Plan::open(file)?;
        written(&p, &shop.out.join("scenes"))?;
        let of = |way: &Way, p: &Plan| -> Result<Picture, String> { Picture::read(&shop.picture(p, way)?.0, SIZE[0], SIZE[1]) };
        let ours = of(&Way::ours(16.0, false), &p)?;
        let planned = p.theirs.ev;
        let mut a = ours.agrees(&of(&Way::theirs("pt", ROUGH, "atrous"), &p)?);
        for _ in 0..6 {
            if (a.level - 1.0).abs() < 0.2 * EVEN {
                break;
            }
            p.theirs.ev = ((p.theirs.ev + PULL * a.level.log2()) * 100.0).round() / 100.0;
            a = ours.agrees(&of(&Way::theirs("pt", ROUGH, "atrous"), &p)?);
        }
        let there = p.theirs.ev == planned || (a.level - 1.0).abs() < EVEN;
        held += same(&a) as usize;
        let Agreement { light, outlines, level } = a;
        say!("{}: light {light:.2}, outlines {outlines:.2}, ours {level:.2} times as bright{}", p.name, if same(&a) { "" } else { ": NOT the same scene" });
        if !there || p.theirs.ev != planned {
            say!("  theirs is as bright as ours with \"ev\": {} (the plan has {planned})", p.theirs.ev);
        }
    }
    say!("{held} of {} plans show the same on both sides", args.files.len());
    Ok(())
}

/// What a plan is in the words of each: the kind of file, and what is in it.
pub fn texts(p: &Plan) -> [(&'static str, String); 3] {
    let set = Setting { engine: "pt", half: false, paths: 4, filter: "oidn3", seed: 1, size: SIZE, strict: false };
    [("em", ours::film(p)), ("jolt", theirs::script(p, &set)), ("sculta", theirs::shapes(p))]
}

/// The same as files, for whoever wants to read or to mend them.
fn written(p: &Plan, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    texts(p).into_iter().try_for_each(|(kind, text)| {
        let file = dir.join(&p.name).with_extension(kind);
        fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))
    })
}

/// The gate a plan has to pass.
pub fn same(a: &Agreement) -> bool {
    a.holds() && (a.level - 1.0).abs() < EVEN
}
