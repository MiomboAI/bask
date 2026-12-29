//! `em example`: finished films to start from. They come with the program, so
//! that nobody needs the repository to have one.

use crate::args::Args;
use em_lang::nearest;

macro_rules! films {
    ($($name:literal)*) => {
        &[$(($name, include_str!(concat!("../../../scenes/", $name, ".em")))),*]
    };
}

/// All that are in `scenes`: their names and texts.
const FILMS: &[(&str, &str)] = films![
    "beach" "breakfast" "brook" "calm" "candle" "cliffs" "coffee" "curtain" "desk" "dew" "dipper" "dominoes"
    "evening" "flag" "forest" "glitter" "goodnight" "honey" "lake" "lamps" "lastlight" "latte" "number27" "ocean"
    "orrery" "parts" "pines" "plates" "pool" "rain" "splash" "sunset" "sushi" "tablecloth" "waterfall" "whisky"
    "window"
];

pub fn example(args: &Args) -> Result<(), String> {
    let name = args.file();
    if name.is_empty() {
        say!("{}", list());
        return Ok(());
    }
    let name = name.strip_suffix(".em").unwrap_or(name);
    let Some((_, text)) = FILMS.iter().find(|f| f.0 == name) else {
        let near = nearest(name, FILMS.iter().map(|f| f.0)).map_or(String::new(), |n| format!(" (did you mean {n}?)"));
        return Err(format!("there is no example '{name}'{near}; em example lists them"));
    };
    say!("{}", text.trim_end());
    Ok(())
}

/// For who names an example where a file is wanted.
pub fn hint(file: &str) -> String {
    let name = file.strip_suffix(".em").unwrap_or(file);
    let known = FILMS.iter().any(|f| f.0 == name);
    if known { format!("; em example {name} > {name}.em writes the example of this name") } else { String::new() }
}

/// Every name with what its film says of itself.
fn list() -> String {
    let about = |text: &str| text.lines().next().and_then(|l| l.strip_prefix("// ")).unwrap_or_default().to_string();
    FILMS.iter().map(|(name, text)| format!("{name}: {}", about(text))).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_example_asked_for_as_a_file_is_pointed_to() {
        let missing = |file: &str| Args::parse(["look", file].map(String::from).into_iter()).unwrap().source().unwrap_err();
        assert!(missing("sunset").ends_with("; em example sunset > sunset.em writes the example of this name"), "{}", missing("sunset"));
        assert!(missing("no/such/film.em").starts_with("no/such/film.em: ") && !missing("no/such/film.em").contains("em example"));
    }

    #[test]
    fn every_scene_is_an_example() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes");
        let mut there: Vec<String> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        there.sort();
        assert_eq!(FILMS.iter().map(|f| format!("{}.em", f.0)).collect::<Vec<_>>(), there);
        for line in list().lines() {
            let (name, about) = line.split_once(": ").unwrap();
            assert!(about.len() > 10, "{name} begins with a comment that says what it shows");
        }
    }
}
