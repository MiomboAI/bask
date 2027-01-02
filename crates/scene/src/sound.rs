//! What a film sounds like: plain data from the language to the synthesiser.

use em_base::V3;

/// Something to be heard.
#[derive(Clone, Debug)]
pub struct Cue {
    pub voice: Voice,
    /// Seconds from the start of the shot.
    pub from: f32,
    /// `None`: to the end of the shot, or as long as a single event takes.
    pub until: Option<f32>,
    /// Seconds between one beat and the next, for voices that have a beat;
    /// `None` is the usual pace.
    pub every: Option<f32>,
    /// Change from the voice's natural level, dB.
    pub gain: f32,
    /// How much of it: a drizzle or a downpour, a touch or a blow. 0 to 1.
    pub force: f32,
    /// -1 left to 1 right.
    pub pan: f32,
    /// 0 beside the camera, 1 in the distance.
    pub far: f32,
    /// Where the source is, for sounds that belong to an object; the camera
    /// turns it into `pan` and `far`.
    pub at: Option<V3>,
    /// Heard through a wall or a closed window.
    pub muffled: bool,
    /// Identity: a cue that continues over a cut is one sound.
    pub id: u64,
}

impl Cue {
    pub fn new(voice: Voice) -> Cue {
        let far = if voice.surrounds() { 0.0 } else { 0.15 };
        Cue { voice, from: 0.0, until: None, every: None, gain: 0.0, force: 0.6, pan: 0.0, far, at: None, muffled: false, id: 0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Voice {
    // Beds: they last.
    Rain,
    Sea,
    Wind,
    Fire,
    Stream,
    Birds,
    Crickets,
    Bees,
    Lark,
    Room,
    Cafe,
    City,
    Clock,
    Steps(Stuff),
    Pour,
    // Events.
    Thunder,
    Drip,
    Splash,
    Clink(Stuff),
    /// What physics makes two bodies do to each other.
    Knock(Knock),
    Page,
    Cloth,
    Bell,
    Music(Music),
}

/// What something is made of, as far as its weight and its sound go.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Stock {
    /// Weight in g/cm^3.
    pub density: f32,
    /// Speed of sound in it in km/s: how stiff it is for its weight.
    pub speed: f32,
    /// Swings until a blow has died away.
    pub ring: f32,
}

impl Default for Stock {
    /// Firm flesh: fruit, bread, wax and whatever says nothing of itself. It
    /// floats, but most of it under water.
    fn default() -> Stock {
        Stock { density: 0.9, speed: 0.2, ring: 1.5 }
    }
}

/// A solid body as one hears it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Solid {
    pub stock: Stock,
    /// Its three sides in cm, longest first.
    pub size: [f32; 3],
    /// Its surface in cm^2, inside and out.
    pub area: f32,
    /// Thickness of its walls in cm. A massive thing is all wall: a ball
    /// counts as a third of its width.
    pub wall: f32,
}

impl Solid {
    /// In g.
    pub fn mass(&self) -> f32 {
        0.5 * self.stock.density * self.area * self.wall
    }
}

/// Two bodies meeting.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Knock {
    pub solids: [Solid; 2],
    /// Speed at which they meet in cm/s, and the mass behind it in g.
    pub speed: f32,
    pub mass: f32,
}

/// What an impact or a step is made of.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Stuff {
    Glass,
    Ceramic,
    Metal,
    Wood,
    Stone,
    Gravel,
    Snow,
}

pub const STUFF: &[(&str, Stuff)] = &[
    ("glass", Stuff::Glass),
    ("ceramic", Stuff::Ceramic),
    ("metal", Stuff::Metal),
    ("wood", Stuff::Wood),
    ("stone", Stuff::Stone),
    ("gravel", Stuff::Gravel),
    ("snow", Stuff::Snow),
];

/// Every voice the language can name, except music.
pub const VOICES: &[(&str, Voice)] = &[
    ("rain", Voice::Rain),
    ("sea", Voice::Sea),
    ("wind", Voice::Wind),
    ("fire", Voice::Fire),
    ("stream", Voice::Stream),
    ("birds", Voice::Birds),
    ("crickets", Voice::Crickets),
    ("bees", Voice::Bees),
    ("lark", Voice::Lark),
    ("room", Voice::Room),
    ("cafe", Voice::Cafe),
    ("city", Voice::City),
    ("clock", Voice::Clock),
    ("steps", Voice::Steps(Stuff::Wood)),
    ("pour", Voice::Pour),
    ("thunder", Voice::Thunder),
    ("drip", Voice::Drip),
    ("splash", Voice::Splash),
    ("clink", Voice::Clink(Stuff::Ceramic)),
    ("page", Voice::Page),
    ("cloth", Voice::Cloth),
    ("bell", Voice::Bell),
];

impl Voice {
    /// Lasts until told otherwise, as opposed to happening once.
    pub fn lasts(&self) -> bool {
        use Voice::*;
        !matches!(self, Thunder | Drip | Splash | Clink(_) | Knock(_) | Page | Cloth | Bell)
    }
    /// Asked for by the film, does this stand for `other`, which physics
    /// brought about?
    pub fn replaces(&self, other: &Voice) -> bool {
        matches!((self, other), (Voice::Clink(_), Voice::Knock(_)) | (Voice::Pour, Voice::Pour))
    }
    /// Goes on in even beats.
    pub fn beats(&self) -> bool {
        matches!(self, Voice::Clock | Voice::Steps(_))
    }
    /// Comes from all around rather than from one spot.
    pub fn surrounds(&self) -> bool {
        use Voice::*;
        matches!(self, Rain | Sea | Wind | Birds | Crickets | Bees | Lark | Room | Cafe | City | Thunder | Music(_))
    }
    /// Leaves no silence between other sounds.
    pub fn fills(&self) -> bool {
        self.lasts() && self.surrounds() && !matches!(self, Voice::Music(_))
    }
    /// Only heard in the open air.
    pub fn outdoors(&self) -> bool {
        use Voice::*;
        matches!(self, Rain | Sea | Wind | Stream | Birds | Crickets | Bees | Lark | City | Thunder)
    }
}

/// A score is written by rule from these few choices.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Music {
    /// Instruments in order of importance; empty means felt piano and strings.
    pub players: Vec<Player>,
    /// The first decides the harmony, all of them the pace.
    pub moods: Vec<Mood>,
    /// Beats per minute; `None` follows the moods.
    pub tempo: Option<f32>,
    /// One per bar, repeated; empty means a progression that suits the mood.
    pub chords: Vec<Chord>,
}

/// A chord as distances in semitones.
#[derive(Clone, Debug, PartialEq)]
pub struct Chord {
    /// Root and lowest note, 0 = C to 11 = B.
    pub root: i32,
    pub bass: i32,
    /// Above the root, ascending; may pass the octave.
    pub tones: Vec<i32>,
}

impl Chord {
    /// Read a symbol such as `Dm9`, `F#7sus4` or `C/E`.
    pub fn parse(s: &str) -> Option<Chord> {
        let (name, bass) = s.split_once('/').map_or((s, None), |(a, b)| (a, Some(b)));
        let (root, kind) = pitch(name)?;
        let tones: &[i32] = match kind {
            "" | "maj" => &[0, 4, 7],
            "m" | "min" => &[0, 3, 7],
            "7" => &[0, 4, 7, 10],
            "maj7" => &[0, 4, 7, 11],
            "m7" => &[0, 3, 7, 10],
            "9" => &[0, 4, 7, 10, 14],
            "maj9" => &[0, 4, 7, 11, 14],
            "m9" => &[0, 3, 7, 10, 14],
            "add9" => &[0, 4, 7, 14],
            "madd9" => &[0, 3, 7, 14],
            "6" => &[0, 4, 7, 9],
            "m6" => &[0, 3, 7, 9],
            "5" => &[0, 7],
            "sus2" => &[0, 2, 7],
            "sus4" | "sus" => &[0, 5, 7],
            "7sus4" => &[0, 5, 7, 10],
            "9sus4" => &[0, 5, 7, 10, 14],
            "dim" => &[0, 3, 6],
            "m7b5" => &[0, 3, 6, 10],
            "dim7" => &[0, 3, 6, 9],
            "aug" | "+" => &[0, 4, 8],
            "m11" => &[0, 3, 7, 10, 14, 17],
            "13" => &[0, 4, 7, 10, 14, 21],
            "7b9" => &[0, 4, 7, 10, 13],
            _ => return None,
        };
        let bass = match bass {
            Some(b) => pitch(b).filter(|p| p.1.is_empty())?.0,
            None => root,
        };
        Some(Chord { root, bass, tones: tones.to_vec() })
    }
}

/// Note name at the start of `s`, and the rest.
fn pitch(s: &str) -> Option<(i32, &str)> {
    let natural = [9, 11, 0, 2, 4, 5, 7][(s.chars().next()?.to_ascii_uppercase() as usize).checked_sub(65).filter(|k| *k < 7)?];
    let rest = &s[1..];
    Some(match rest.chars().next() {
        Some('#') => ((natural + 1) % 12, &rest[1..]),
        Some('b') => ((natural + 11) % 12, &rest[1..]),
        _ => (natural, rest),
    })
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Player {
    Piano,
    Strings,
    Guitar,
    Bass,
    Bells,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Sad,
    Hopeful,
    Dark,
    Warm,
    Playful,
}

pub const PLAYERS: &[(&str, Player)] = &[
    ("piano", Player::Piano),
    ("strings", Player::Strings),
    ("guitar", Player::Guitar),
    ("bass", Player::Bass),
    ("bells", Player::Bells),
];

pub const MOODS: &[(&str, Mood)] = &[
    ("calm", Mood::Calm),
    ("sad", Mood::Sad),
    ("hopeful", Mood::Hopeful),
    ("dark", Mood::Dark),
    ("warm", Mood::Warm),
    ("playful", Mood::Playful),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chord_symbols() {
        assert_eq!(Chord::parse("Dm9"), Some(Chord { root: 2, bass: 2, tones: vec![0, 3, 7, 10, 14] }));
        assert_eq!(Chord::parse("C/E"), Some(Chord { root: 0, bass: 4, tones: vec![0, 4, 7] }));
        assert_eq!(Chord::parse("Bbmaj7").map(|c| c.root), Some(10));
        assert_eq!(Chord::parse("Hm"), None);
        assert_eq!(Chord::parse("Cfoo"), None);
    }
}
