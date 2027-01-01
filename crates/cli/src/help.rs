//! `em help`: the table of commands as text.

use crate::answer::{Answer, End, Wrong};
use crate::args::Args;
use crate::commands::{find, Command, COMMANDS};
use crate::json::ABOUT;

/// What there is, or what one command can be told.
pub fn help(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let text = match args.file() {
        "" => all(),
        "json" => ABOUT.into(),
        name => about(find(name)?),
    };
    answer.line(text.trim_end());
    Ok(End::Good)
}

fn all() -> String {
    let lines: Vec<_> = COMMANDS.iter().map(|c| (c.call(), c.does.to_string())).collect();
    format!("A film is a text file; em card tells how one is written.\n{}", columns(&lines))
}

fn about(c: &Command) -> String {
    let lines: Vec<_> = c
        .options
        .iter()
        .map(|o| {
            let sign = o.value.as_ref().map_or(String::new(), |v| format!(" {}", v.sign));
            let or = o.default.map_or(String::new(), |d| format!("; otherwise {d}"));
            (o.flag() + &sign, format!("{}{or}", o.does))
        })
        .collect();
    format!("{}: {}\n{}example: {}", c.call(), c.does, columns(&lines), c.example)
}

/// Two columns, the first as wide as it has to be.
fn columns(lines: &[(String, String)]) -> String {
    let wide = lines.iter().map(|l| l.0.len()).max().unwrap_or(0);
    lines.iter().map(|(a, b)| format!("  {a:<wide$}  {b}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet;
    use em_lang::Film;

    #[test]
    fn every_command_is_explained() {
        let all = all();
        for c in COMMANDS {
            assert!(all.contains(&c.call()) && all.contains(c.does), "{}", c.name);
            let about = about(c);
            assert!(c.options.iter().all(|o| about.contains(&o.flag()) && about.contains(o.does)), "{about}");
            assert!(c.options.iter().filter_map(|o| o.default).all(|d| about.contains(&format!("otherwise {d}"))), "{about}");
            // It must stay cheap to read.
            assert!(about.len() < 1300, "{}: {} letters", c.name, about.len());
        }
    }

    /// An example that does not work would be worse than none, and so would a
    /// default that is none.
    #[test]
    fn examples_and_defaults_are_understood() {
        for c in COMMANDS {
            let a = Args::parse(c.example.split(' ').skip(1).map(String::from)).unwrap_or_else(|e| panic!("{}: {e}", c.example));
            assert_eq!(a.command.name, c.name);
            for o in c.options {
                let fits = o.value.as_ref().zip(o.default).is_none_or(|(form, d)| (form.fits)(d));
                assert!(fits, "{} {}", c.name, o.flag());
            }
        }
    }

    #[test]
    fn sizes_are_told_as_they_are() {
        let film = Film::compile("").unwrap();
        let (render, look) = (about(find("render").unwrap()), about(find("look").unwrap()));
        assert!(render.contains(&format!("{}x{}", film.w, film.h)), "{render}");
        assert!(look.contains(&format!(" {} wide", sheet::ALONE)) && look.contains(&format!(" {} shared", sheet::ABREAST)), "{look}");
    }
}
