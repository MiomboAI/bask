//! `em`: render, inspect and measure films written in Emulsion.

/// Print a line. A reader that has stopped listening is not an error.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

mod args;
mod bench;
mod card;
mod check;
mod clock;
mod effort;
mod encode;
mod film;
mod light;
mod phrase;
mod report;
mod sheet;
mod sound;
mod take;
mod truth;
mod window;
mod source;

use args::Args;

const HELP: &str = "em render FILE [-o out.mp4] [--shot N] [--frames A..B] [--size W[xH]] [--spp N] [--draft] [--apart]
                                   .mp4 plays everywhere, .webm is small, .mov is a master;
                                   every shot gets the paths per pixel it needs, unless --spp says
                                   (.25 .5 .75 or a whole number) or --draft: as few as may do;
                                   --apart tells the processor time of every stage
em look FILE [-o sheet.png] [--at T,T,..] [--shot N] [--size W] [--spp N]   a picture of every shot, or of
                                   moments of the film (with --shot: of the shot)
em hear FILE [-o out.wav]          the soundtrack alone, and what is heard when
em check FILE                      errors, layout and framing as text
em light PLACE [-o around.png]     how much light a set gives, from where, and the view all around
em card [TOPIC]                    the language on one page, and more about a topic
em words                           the things, materials, places and lights there are
em bench [--spp N] [--only A,B] [--zoom N] [--alone] [--refs]   processor time and error on fixed scenes";

fn main() {
    let done = Args::parse(std::env::args().skip(1)).and_then(run);
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run(args: Args) -> Result<(), String> {
    let env = std::env::var("EM_THREADS").ok().and_then(|v| v.parse().ok());
    em_base::par::set_threads(args.num("threads").or(env).unwrap_or(0.0) as usize);
    match args.command.as_str() {
        "render" => film::render(&args),
        "look" => sheet::look(&args),
        "hear" => sound::hear(&args),
        "check" => check::check(&args),
        "light" => light::light(&args),
        "card" => card::card(&args.file),
        "words" => check::words(),
        "bench" => bench::bench(&args),
        _ => Err(HELP.to_string()),
    }
}
