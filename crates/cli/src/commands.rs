//! The commands of `em`. What each does and can be told stands here once:
//! command lines are read by it, `em help` prints it, and what does not fit is
//! answered from it.

use crate::answer::{Answer, End, Wrong};
use crate::args::{Args, Form, FILE, FRAMES, HEIGHT, HOSTS, NAME, NAMES, PART, PATHS, PICTURE, PLANE, SECOND, SECONDS, SIDE, SIZE, SOUND, WHOLE};
use crate::{bench, card, check, example, film, help, light, mcp, save, sheet, sound, words};
use em_lang::hint;

#[derive(Debug)]
pub struct Command {
    pub name: &'static str,
    pub takes: Takes,
    pub does: &'static str,
    pub options: &'static [Opt],
    pub example: &'static str,
    pub run: fn(&Args, &Answer) -> Result<End, Wrong>,
}

/// What stands behind a command without a dash.
#[derive(Debug)]
pub enum Takes {
    One(&'static str),
    /// One, and where to put what is made of it.
    Two(&'static str, &'static str),
    /// One or nothing.
    Maybe(&'static str),
    Any(&'static str),
}

#[derive(Debug)]
pub struct Opt {
    pub name: &'static str,
    /// What its value looks like; a switch has none.
    pub value: Option<Form>,
    /// The value that holds if none is given, where there is one for all films.
    pub default: Option<&'static str>,
    pub does: &'static str,
}

impl Opt {
    const fn new(name: &'static str, value: Form, does: &'static str) -> Opt {
        Opt { name, value: Some(value), default: None, does }
    }
    const fn switch(name: &'static str, does: &'static str) -> Opt {
        Opt { name, value: None, default: None, does }
    }
    const fn or(self, default: &'static str) -> Opt {
        Opt { default: Some(default), ..self }
    }
    /// As it is written on a command line.
    pub fn flag(&self) -> String {
        format!("{}{}", if self.name.len() == 1 { "-" } else { "--" }, self.name)
    }
}

const JSON: Opt = Opt::switch("json", "as JSON: em help json");
const SHOT: Opt = Opt::new("shot", WHOLE, "only this shot, counted from 1");
const THREADS: Opt = Opt::new("threads", WHOLE, "how many processors to use; otherwise EM_THREADS or all");

pub const COMMANDS: &[Command] = &[
    Command {
        name: "card",
        takes: Takes::Maybe("TOPIC"),
        does: "the language on one page, or more about a topic",
        options: &[],
        example: "em card physics",
        run: |args, answer| Ok(card::card(args, answer)?),
    },
    Command {
        name: "words",
        takes: Takes::Any("NAME"),
        does: "every thing, material, light and place, or what one of them is and takes",
        options: &[JSON],
        example: "em words mug dusty study",
        run: words::words,
    },
    Command {
        name: "example",
        takes: Takes::Maybe("NAME"),
        does: "the text of a finished film to start from, or a list of them",
        options: &[],
        example: "em example sunset",
        run: example::example,
    },
    Command {
        name: "check",
        takes: Takes::One("FILE"),
        does: "what every shot shows, in words: sizes, framing, light, movement and mistakes",
        options: &[
            Opt::switch("make", "also what about each thing cannot be made or will break, metal milled and plastic or plain colour printed: walls, holes, gaps, loose bits, overhang, inner corners"),
            SHOT,
            THREADS,
            JSON,
        ],
        example: "em check film.em",
        run: check::check,
    },
    Command {
        name: "look",
        takes: Takes::One("FILE"),
        does: "the middle of every shot as a picture (PNG), or moments asked for; --plain: only shapes",
        options: &[
            Opt::new("at", SECONDS, "these seconds of the film, or of the --shot"),
            SHOT,
            Opt::new("size", SIZE, "of every moment; otherwise 960 wide, or 1600 shared side by side"),
            Opt::new("spp", PATHS, "paths of light per pixel, .25 .5 .75 or whole: more are cleaner and slower").or("24"),
            Opt::new("zoom", PART, "the middle K times as large, or what is X right and Y above, in halves of the picture"),
            Opt::switch("raw", "with its noise"),
            Opt::switch("quick", "a sketch; --spp .25 for haze, flames, much glass or grass"),
            Opt::new("exact", WHOLE, "a reference: no filter, no shortcuts, other noise for every N"),
            Opt::new("o", PICTURE, "where to write it").or("look.png"),
            THREADS,
            JSON,
            Opt::switch("plain", "shapes without light, at once; so are these:"),
            Opt::switch("views", "from four sides, without the place"),
            Opt::new("from", SIDE, "front back left right top bottom corner"),
            Opt::new("cut", PLANE, "open across x y or z, halfway or at H: y,3cm"),
            Opt::switch("wire", "all triangles"),
            Opt::switch("names", "names"),
            Opt::switch("clear", "transparent behind"),
        ],
        example: "em look film.em --at 1.5,4 --size 640",
        run: sheet::look,
    },
    Command {
        name: "hear",
        takes: Takes::One("FILE"),
        does: "the sound (WAV), and in words what is heard when",
        options: &[Opt::new("o", SOUND, "where to write it").or("out.wav"), THREADS],
        example: "em hear film.em -o film.wav",
        run: sound::hear,
    },
    Command {
        name: "render",
        takes: Takes::One("FILE"),
        does: "the film with its sound, as .mp4 (plays everywhere), .webm (small) or .mov (a master)",
        options: &[
            Opt::new("size", SIZE, "otherwise as the film says, and if it does not, full HD: 1920x1080"),
            Opt::switch("draft", "as few paths of light as may do: quick, and in dark places a little restless"),
            Opt::new("spp", PATHS, "paths of light per pixel, .25 .5 .75 or a whole number; otherwise as many as each shot turns out to need"),
            SHOT,
            Opt::new("frames", FRAMES, "only these frames of each shot, without sound"),
            Opt::new("on", HOSTS, "machines over ssh, and here"),
            Opt::new("o", FILE, "where to write it").or("out.mp4"),
            Opt::switch("apart", "one stage at a time, to tell the processor time of each"),
            THREADS,
            JSON,
        ],
        example: "em render film.em --size 640 --draft -o film.mp4",
        run: film::render,
    },
    Command {
        name: "save",
        takes: Takes::Two("FILE", "OUT"),
        does: "what stands there at one moment as a model (.glb .stl .3mf .obj .step and more), or a cut through it as a drawing (.svg .dxf .pdf)",
        options: &[
            Opt::new("only", NAME, "one thing by the name that em check calls it by, as it is there but with its foot at the origin, or the place"),
            Opt::new("cut", HEIGHT, "for .svg, .dxf and .pdf, how far up from the ground, or from the foot of the one thing; otherwise half way up"),
            Opt::new("at", SECOND, "this second of the film, or of the shot if --shot is given; otherwise the middle of the first shot"),
            SHOT,
            THREADS,
            JSON,
        ],
        example: "em save film.em mug.glb --only mug",
        run: save::save,
    },
    Command {
        name: "light",
        takes: Takes::One("PLACE"),
        does: "how much light falls on a thing in a place or a film, and from where",
        options: &[
            Opt::new("o", PICTURE, "also a picture of the view all around"),
            Opt::new("spp", WHOLE, "paths of light per pixel").or("16"),
            THREADS,
        ],
        example: "em light study -o around.png",
        run: light::light,
    },
    Command {
        name: "mcp",
        takes: Takes::Maybe("FOLDER"),
        does: "a server (MCP) for language models",
        options: &[],
        example: "em mcp films",
        run: mcp::mcp,
    },
    Command {
        name: "bench",
        takes: Takes::Maybe("DIR"),
        does: "time and error on fixed scenes, for work on the renderer",
        options: &[
            Opt::new("only", NAMES, "only these scenes"),
            Opt::new("spp", PATHS, "paths of light per pixel").or("16"),
            Opt::new("zoom", PART, "the middle K times as large, or what is X right and Y above, in halves of the picture"),
            Opt::switch("alone", "every frame filtered by itself, not with those around it"),
            Opt::switch("refs", "makes the pictures anew that it is compared with"),
            Opt::new("passes", WHOLE, "for those pictures").or("32"),
            Opt::new("o", FILE, "a folder for what has been judged, the truth and the difference"),
            THREADS,
        ],
        example: "em bench --only mug,honey",
        run: bench::bench,
    },
    Command {
        name: "help",
        takes: Takes::Maybe("COMMAND"),
        does: "this list, or what one command can be told",
        options: &[],
        example: "em help look",
        run: help::help,
    },
];

pub fn find(name: &str) -> Result<&'static Command, String> {
    COMMANDS.iter().find(|c| c.name == name).ok_or_else(|| {
        format!("there is no command '{name}'{}; em help lists them", hint(name, COMMANDS.iter().map(|c| c.name)))
    })
}

impl Command {
    /// As it is called: `em look FILE`.
    pub fn call(&self) -> String {
        let rest = match self.takes {
            Takes::One(w) => w.to_string(),
            Takes::Two(a, b) => format!("{a} {b}"),
            Takes::Maybe(w) => format!("[{w}]"),
            Takes::Any(w) => format!("[{w} ..]"),
        };
        format!("em {} {rest}", self.name)
    }

    pub fn option(&self, name: &str) -> Option<&'static Opt> {
        self.options.iter().find(|o| o.name == name)
    }

    /// The answer to an option it does not have.
    pub fn lacks(&self, name: &str) -> String {
        if self.options.is_empty() {
            return format!("em {} has no options", self.name);
        }
        let all: Vec<String> = self.options.iter().map(Opt::flag).collect();
        format!("em {} does not know --{name}, only {}; em help {} explains them", self.name, all.join(" "), self.name)
    }

    /// Whether it can do with these words behind it.
    pub fn takes(&self, words: &[String]) -> Result<(), String> {
        match (&self.takes, words) {
            (Takes::One(w), []) => Err(format!("em {} needs a {w}, as in: {}", self.name, self.example)),
            (Takes::Two(a, b), all) if all.len() != 2 => Err(format!("em {} needs a {a} and an {b}, as in: {}", self.name, self.example)),
            (Takes::One(w) | Takes::Maybe(w), [a, b, ..]) => Err(format!("em {} takes one {w}: {a} or {b}", self.name)),
            _ => Ok(()),
        }
    }
}
