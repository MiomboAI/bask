//! What a film shows, shot by shot, as far as a brief can ask for it.

use em_lang::{Cache, Error, Event, Film, Glimpse, Sight, Stage, What};
use std::mem::take;

/// So many seconds before it lands, a thing is a few centimetres above that
/// place, and not yet behind the rim of the cup that it falls into.
const BEFORE: f32 = 0.02;

pub struct Shown {
    pub seconds: f32,
    pub shots: Vec<Shot>,
}

pub struct Shot {
    /// What its titles say.
    pub says: Vec<String>,
    /// None if it is only lettering on black.
    pub scene: Option<Seen>,
}

pub struct Seen {
    /// The start of the shot, its middle and its end.
    pub looks: [Glimpse; 3],
    /// What happens, and how the thing looks to which it happens: just before
    /// it lands, or halfway through. For what is poured it is the thing that it
    /// is poured onto. None if that is not in the picture then.
    pub events: Vec<(Event, Option<Sight>)>,
}

impl Shown {
    pub fn of(film: &str) -> Result<Shown, String> {
        let told = |e: Vec<Error>| e.iter().map(Error::to_string).collect::<Vec<_>>().join("; ");
        let film = Film::compile(film).map_err(told)?;
        let mut cache = Cache::default();
        let mut shots = vec![];
        for (i, shot) in film.shots.iter().enumerate() {
            let mut stage = film.stage(i, take(&mut cache)).map_err(told)?;
            let scene = if shot.card { None } else { Some(Seen::on(&mut stage, shot.dur).map_err(told)?) };
            shots.push(Shot { says: stage.says(), scene });
            cache = take(&mut stage.cache);
        }
        Ok(Shown { seconds: film.shots.iter().map(|s| s.dur).sum(), shots })
    }
}

impl Seen {
    fn on(stage: &mut Stage, dur: f32) -> Result<Seen, Vec<Error>> {
        let looks = [stage.glimpse(0.0)?, stage.glimpse(0.5 * dur)?, stage.glimpse(dur)?];
        let mut events = vec![];
        for e in stage.events()? {
            let (from, until) = (e.from.max(0.0), e.until.min(dur));
            let (when, what) = match &e.what {
                What::Falls { lands } => ((lands - BEFORE).clamp(from, dur), Some(&e.name)),
                What::Pours { onto } => (0.5 * (from + until), onto.as_ref()),
                What::Moves => (0.5 * dur, Some(&e.name)),
            };
            let look = stage.glimpse(when)?;
            let seen = look.sights.into_iter().find(|s| Some(&s.name) == what);
            events.push((e, seen));
        }
        Ok(Seen { looks, events })
    }
}
