//! Built-in shapes: toothed wheels and screw threads.

use crate::prims::{Args, Prim, D::*};
use crate::sizes::told;
use em_geo::gears::Wheel;
use em_geo::threads::Thread;
use std::f32::consts::TAU;

/// With fewer teeth than this one lets go before the next takes hold.
const FEWEST: usize = 6;
const MOST: usize = 240;
/// Turns of a thread.
const TURNS: f32 = 500.0;

/// How many teeth `n` says there are. Another wheel has to fit them, so a gear of
/// the library does not give way here as it does with its sizes.
fn teeth_of(a: &Args, n: &str) -> Result<usize, String> {
    let k = a.num(n).round();
    if (FEWEST as f32..=MOST as f32).contains(&k) {
        return Ok(k as usize);
    }
    Err(format!("a wheel that turns another has {FEWEST} to {MOST} teeth, not {}", told(k)))
}

pub const MACHINES: &[Prim] = &[
    Prim {
        // A toothed wheel lying flat, one tooth towards z. It rolls on its like
        // as a circle of its radius: their middles are r1+r2 apart. `play` is
        // how far a tooth can move in the gap it is in. With a `mate` it is a
        // ring as wide as the `rim` for a wheel of so many teeth to run in, and
        // has a gap towards z.
        name: "cog",
        params: &[("teeth", Req), ("radius", Req), ("height", Req), ("hole", Holes), ("mate", Much(0.0)), ("rim", Much(0.0)), ("play", Much(0.0)), ("round", Much(0.0))],
        points: false,
        make: |a| {
            let (teeth, r) = (teeth_of(a, "teeth")?, a.num("radius"));
            let (h, round) = (a.num("height"), a.num("round"));
            let (tight, play) = (Wheel { teeth, r, play: 0.0 }, a.num("play"));
            if a.asked && play > tight.loosest() {
                return Err(format!("play {} takes more than half of each tooth: {} is the most there", told(play), told(tight.loosest())));
            }
            let whole = Wheel { play: play.min(tight.loosest()), ..tight };
            let circle = |r: f32| (0..256).map(|i| TAU * i as f32 / 256.0).map(|a| (r * a.sin(), r * a.cos())).collect::<Vec<_>>();
            if a.on("mate") {
                let mate = teeth_of(a, "mate")?;
                let runs = Wheel { teeth: mate, r: r * mate as f32 / teeth as f32, ..whole };
                let inside = runs.ring(teeth).ok_or_else(|| format!("a wheel of {mate} teeth does not turn in a ring of {teeth}"))?;
                return a.pierced(&circle(2.0 * r - whole.ground() + a.num("rim")), Some(inside), h, round);
            }
            let most = 0.99 * whole.ground();
            if let Some(hole) = a.holes.iter().find(|h| a.asked && h.at == [(0.0, 0.0)] && h.r > most) {
                return Err(format!("hole {} reaches the teeth: {} is the most there", told(hole.r), told(most)));
            }
            a.pierced(&whole.outline(), None, h, round)
        },
    },
    Prim {
        // A rod with a thread that rises by `pitch` in a turn to the right; or
        // with a `wall` around it what such a rod turns in, `play` between them.
        name: "thread",
        params: &[("radius", Req), ("height", Req), ("pitch", Req), ("wall", Much(0.0)), ("play", Much(0.0))],
        points: false,
        make: |a| {
            let t = Thread { r: a.num("radius"), h: a.num("height"), pitch: a.num("pitch") };
            if t.pitch > t.r {
                return Err(format!("pitch {} is too steep for a thread {} wide: {} at most", told(t.pitch), told(t.r), told(t.r)));
            }
            if t.h > TURNS * t.pitch {
                return Err(format!("a thread makes {TURNS} turns at most: a pitch of {} or more", told(1.005 * t.h / TURNS)));
            }
            Ok(if a.on("wall") { t.nut(a.num("wall"), a.num("play")) } else { t.rod() })
        },
    },
];
