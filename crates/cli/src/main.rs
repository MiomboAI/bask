//! `em`: render, inspect and measure films written in Emulsion.

mod args;
mod check;
mod encode;
mod film;
mod sheet;

use args::Args;

const HELP: &str = "em render FILE [-o out.mp4] [--shot N] [--frames A..B] [--size W[xH]] [--spp N] [--draft]
em look FILE [-o sheet.png] [--at T,T,..] [--shot N] [--size W] [--spp N]   pictures of chosen moments
em check FILE                      errors, layout and framing as text
em words                           the whole vocabulary of the standard library";

fn main() {
    let args = Args::parse(std::env::args().skip(1));
    em_base::par::set_threads(args.num("threads").unwrap_or(0.0) as usize);
    let run = match args.command.as_str() {
        "render" => film::render(&args),
        "look" => sheet::look(&args),
        "check" => check::check(&args),
        "words" => check::words(),
        _ => Err(HELP.to_string()),
    };
    if let Err(e) = run {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
