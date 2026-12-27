//! Does a film do what its brief asks for? The list at the end of the brief is
//! held, line by line, against what em-lang knows of the film without
//! rendering it.

mod holds;
mod shown;
mod wants;

use crate::args::{read, Args};
use shown::Shown;

pub fn brief(args: &Args) -> Result<(), String> {
    let [brief, film] = [&args.files[0], &args.files[1]];
    let wants = wants::read(&read(brief)?).map_err(|e| format!("{brief}: {e}"))?;
    let shown = Shown::of(&read(film)?).map_err(|e| format!("{film}: {e}"))?;
    let mut met = 0;
    for (line, want) in &wants {
        match want.holds(&shown) {
            Ok(()) => {
                met += 1;
                say!("yes  {line}");
            }
            Err(instead) => say!("no   {line}: {instead}"),
        }
    }
    say!("{met} of {}", wants.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is not fulfilled, and what there is instead.
    fn misses(brief: &str, film: &str) -> Vec<String> {
        let (wants, shown) = (wants::read(brief).unwrap(), Shown::of(film).unwrap());
        wants.iter().filter_map(|(line, w)| Some(format!("{line}: {}", w.holds(&shown).err()?))).collect()
    }

    const APPLES: &str = "Three balls and one that falls.\n
        - 2 shots
        - 4.5 to 5.5 seconds
        - shot 1 shows 3 balls, sharp, whole, 10 to 60 % high
        - shot 2 shows ball falling, at most 50 % hidden
        - shot 2 ends with 4 balls, at most 50 % hidden
        - every shot is outdoors
        - at least 2 shots show table";

    #[test]
    fn a_film_that_fulfils_its_brief() {
        let film = "sun 40\ntable oak\n  row 3 ball 4 gap 3 at 0,-6\nshot 2s 35mm on row still level front\nshot 3s 35mm on row still front up 30 wide\n  drop ball 4 on table at 0,9 from 15";
        assert_eq!(misses(APPLES, film), Vec::<String>::new());
    }

    #[test]
    fn a_film_that_misses_it_is_told_where() {
        // Too long, and the ball falls behind a board.
        let film = "table oak\n  row 3 ball 4 gap 3\n  box 60,30,2 at 0,-10\nshot 3s 35mm on row still level front\nshot 4s 35mm on row still level front\n  drop ball 4 on table at 0,-22 from 15";
        let all = misses(APPLES, film);
        let begins = |i: usize, s: &str| assert!(all.get(i).is_some_and(|m| m.starts_with(s)), "{s:?} in {all:#?}");
        begins(0, "4.5 to 5.5 seconds: 7.0");
        begins(1, "shot 2 shows ball falling, at most 50 % hidden: drop of ball ");
        begins(2, "shot 2 ends with 4 balls, at most 50 % hidden: row of ball (3) ");
        assert!(all[2].ends_with(" 100 % hidden"), "{all:#?}");
        begins(3, "every shot is outdoors: shot 1: it is a place");
        assert_eq!(all.len(), 4, "{all:#?}");
    }

    #[test]
    fn what_a_camera_does_and_a_title_says() {
        let brief = "- shot 1 goes round box by at least 80 degrees\n- shot 1 comes closer to box by at least 20 %\n- shot 1 says \"LAST LIGHT\"\n- shot 1 is at night";
        let film = |air: &str, moves: &str| format!("box 20\n{air}\nshot 2s 35mm still on box {moves}");
        assert_eq!(misses(brief, &film("moon low", "orbit 90 push 30%\n  title \"Last\" \"light\"")), Vec::<String>::new());
        assert_eq!(
            misses(brief, &film("sun 9:00", "orbit 30")),
            [
                "shot 1 goes round box by at least 80 degrees: by 30",
                "shot 1 comes closer to box by at least 20 %: by 0",
                "shot 1 says \"LAST LIGHT\": nothing",
                "shot 1 is at night: the sun is up"
            ]
        );
    }

    #[test]
    fn every_brief_can_be_read() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../evals/briefs");
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        files.sort();
        for f in &files {
            let wants = wants::read(&std::fs::read_to_string(f).unwrap());
            assert!(wants.as_ref().is_ok_and(|w| w.len() > 2), "{f:?}: {:?}", wants.err());
        }
        assert_eq!(files.len(), 8);
    }
}
