//! The requirements at the end of a brief, one on every line that begins with a
//! dash, in words that whoever makes the film can read as well:
//!
//! ```text
//! - 2 shots
//! - 4.5 to 5.5 seconds
//! - shot 1 shows 3 apples, sharp, whole, 20 to 60 % high
//! - shot 2 shows apple falling, at most 50 % hidden
//! - shot 2 ends with 4 apples
//! - a shot shows tea poured into cup or mug
//! - at least 3 shots show cup
//! - every shot is outdoors
//! - shot 1 goes round chessboard by at least 90 degrees
//! - shot 1 comes closer to chessboard by at least 20 %
//! - shot 1 says "LAST LIGHT"
//! ```

#[derive(Debug, PartialEq)]
pub enum Want {
    Shots(Range),
    Seconds(Range),
    Shot(Which, Fact),
}

/// `3`, `2 to 4`, `at least 2` or `at most 4`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Range {
    pub least: f32,
    pub most: f32,
}

impl Range {
    pub const SOME: Range = Range { least: 1.0, most: f32::INFINITY };

    pub fn takes(&self, v: f32) -> bool {
        (self.least..=self.most).contains(&v)
    }
}

/// `shot 2`, `every shot`, or so many shots, whichever they are.
#[derive(Debug, PartialEq)]
pub enum Which {
    Number(usize),
    Every,
    Many(Range),
}

/// What is asked of a shot.
#[derive(Debug, PartialEq)]
pub enum Fact {
    /// At a moment of the shot there is so much of something in the picture,
    /// and it looks like this.
    Shows { when: When, many: Range, thing: Thing, looks: Vec<Look> },
    /// The camera goes round something by so many degrees, or gets closer to it
    /// by so many percent of the way.
    Round(Thing, Range),
    Closer(Thing, Range),
    Outdoors,
    Night,
    Says(String),
}

/// The words under which something is looked for: any of them will do.
#[derive(Debug, PartialEq)]
pub struct Thing(pub Vec<String>);

#[derive(Debug, PartialEq)]
pub enum When {
    AnyTime,
    Start,
    End,
    /// While that happens to it.
    Falling,
    Moving,
    Poured { into: Option<Thing> },
}

#[derive(Debug, PartialEq)]
pub enum Look {
    Sharp,
    /// Not cut off by the edges of the picture.
    Whole,
    /// In percent of the picture's height.
    High(Range),
    /// In percent of the thing.
    Hidden(Range),
}

/// Every requirement of a brief with the words it is made in.
pub fn read(brief: &str) -> Result<Vec<(String, Want)>, String> {
    let lines = brief.lines().enumerate().filter_map(|(i, l)| Some((i + 1, l.trim().strip_prefix("- ")?.trim())));
    let one = |(i, line): (usize, &str)| {
        let mut words = Words(line);
        let want = words.want().filter(|_| words.0.is_empty());
        want.map(|w| (line.to_string(), w)).ok_or_else(|| match words.0 {
            "" => format!("line {i}: something is missing at the end of '{line}'"),
            rest => format!("line {i}: '{rest}' is no requirement that can be checked"),
        })
    };
    let all: Vec<_> = lines.map(one).collect::<Result<_, _>>()?;
    if all.is_empty() { Err("there are no requirements in it: lines that begin with a dash".into()) } else { Ok(all) }
}

/// What is left of a line. Everything here takes what it understands from the
/// front of it, and leaves the rest.
struct Words<'a>(&'a str);

impl<'a> Words<'a> {
    fn want(&mut self) -> Option<Want> {
        let which = match () {
            _ if self.take("shot") => Which::Number(self.number().filter(|n| n.fract() == 0.0)? as usize),
            _ if self.take("every shot") => Which::Every,
            _ if self.take("a shot") => Which::Many(Range::SOME),
            _ => {
                let many = self.range()?;
                if self.take("seconds") {
                    return Some(Want::Seconds(many));
                }
                if !(self.take("shots") || self.take("shot")) {
                    return None;
                }
                if self.0.is_empty() {
                    return Some(Want::Shots(many));
                }
                Which::Many(many)
            }
        };
        Some(Want::Shot(which, self.fact()?))
    }

    fn fact(&mut self) -> Option<Fact> {
        Some(match () {
            _ if self.verb("shows", "show") => self.shows(When::AnyTime)?,
            _ if self.verb("starts with", "start with") => self.shows(When::Start)?,
            _ if self.verb("ends with", "end with") => self.shows(When::End)?,
            _ if self.verb("goes round", "go round") => Fact::Round(self.thing()?, self.by("degrees")?),
            _ if self.verb("comes closer to", "come closer to") => Fact::Closer(self.thing()?, self.by("%")?),
            _ if self.verb("is outdoors", "are outdoors") => Fact::Outdoors,
            _ if self.verb("is at night", "are at night") => Fact::Night,
            _ if self.verb("says", "say") => Fact::Says(self.quoted()?),
            _ => return None,
        })
    }

    /// `3 apples falling, sharp`
    fn shows(&mut self, when: When) -> Option<Fact> {
        let many = self.range().unwrap_or(Range::SOME);
        let thing = self.thing()?;
        let when = match () {
            _ if self.take("falling") => When::Falling,
            _ if self.take("moving") => When::Moving,
            _ if self.take("poured into") => When::Poured { into: Some(self.thing()?) },
            _ if self.take("poured") => When::Poured { into: None },
            _ => when,
        };
        let mut looks = vec![];
        while self.take(",") {
            looks.push(self.look()?);
        }
        Some(Fact::Shows { when, many, thing, looks })
    }

    fn look(&mut self) -> Option<Look> {
        if self.take("sharp") {
            return Some(Look::Sharp);
        }
        if self.take("whole") {
            return Some(Look::Whole);
        }
        let range = self.range()?;
        match () {
            _ if self.take("% high") => Some(Look::High(range)),
            _ if self.take("% hidden") => Some(Look::Hidden(range)),
            _ => None,
        }
    }

    /// `cup or mug`
    fn thing(&mut self) -> Option<Thing> {
        let mut names = vec![self.name()?];
        while self.take("or") {
            names.push(self.name()?);
        }
        Some(Thing(names))
    }

    /// `by at least 90 degrees`
    fn by(&mut self, unit: &str) -> Option<Range> {
        let range = self.take("by").then(|| self.range())??;
        self.take(unit).then_some(range)
    }

    fn range(&mut self) -> Option<Range> {
        if self.take("at least") {
            return Some(Range { least: self.number()?, ..Range::SOME });
        }
        if self.take("at most") {
            return Some(Range { least: 0.0, most: self.number()? });
        }
        let least = self.number()?;
        let most = if self.take("to") { self.number()? } else { least };
        Some(Range { least, most })
    }

    fn number(&mut self) -> Option<f32> {
        let end = self.0.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(self.0.len());
        let v = self.0[..end].parse().ok()?;
        self.skip(end);
        Some(v)
    }

    fn name(&mut self) -> Option<String> {
        let end = self.0.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(self.0.len());
        let name = &self.0[..end];
        let begins = name.starts_with(char::is_alphabetic);
        begins.then(|| {
            self.skip(end);
            name.into()
        })
    }

    fn quoted(&mut self) -> Option<String> {
        let (text, _) = self.0.strip_prefix('"')?.split_once('"')?;
        self.skip(text.len() + 2);
        Some(text.into())
    }

    /// One shot does it, or several do.
    fn verb(&mut self, one: &str, several: &str) -> bool {
        self.take(one) || self.take(several)
    }

    /// Whether these words come next, as whole words.
    fn take(&mut self, words: &str) -> bool {
        let ends = |rest: &str| !(words.ends_with(char::is_alphanumeric) && rest.starts_with(char::is_alphanumeric));
        let next = self.0.strip_prefix(words).is_some_and(ends);
        if next {
            self.skip(words.len());
        }
        next
    }

    fn skip(&mut self, bytes: usize) {
        self.0 = self.0[bytes..].trim_start();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirements_are_read_from_the_dashes() {
        let brief = "# A brief\n\nTwo cups - or more.\n\n- 2 shots\n- 3.5 to 4 seconds\n- a shot shows black_tea poured into cup or mug, at least 20 % high, sharp\n- shot 2 ends with 4 apples, at most 50% hidden, whole\n- at least 2 shots show cup moving\n- shot 1 says \"A, B\"\n";
        let all: Vec<Want> = read(brief).unwrap().into_iter().map(|w| w.1).collect();
        let range = |least, most| Range { least, most };
        let thing = |w: &[&str]| Thing(w.iter().map(|w| w.to_string()).collect());
        let from = |least| range(least, f32::INFINITY);
        let shows = |when, many, thing, looks| Fact::Shows { when, many, thing, looks };
        let expected = [
            Want::Shots(range(2.0, 2.0)),
            Want::Seconds(range(3.5, 4.0)),
            Want::Shot(
                Which::Many(from(1.0)),
                shows(When::Poured { into: Some(thing(&["cup", "mug"])) }, from(1.0), thing(&["black_tea"]), vec![Look::High(from(20.0)), Look::Sharp]),
            ),
            Want::Shot(Which::Number(2), shows(When::End, range(4.0, 4.0), thing(&["apples"]), vec![Look::Hidden(range(0.0, 50.0)), Look::Whole])),
            Want::Shot(Which::Many(from(2.0)), shows(When::Moving, from(1.0), thing(&["cup"]), vec![])),
            Want::Shot(Which::Number(1), Fact::Says("A, B".into())),
        ];
        assert_eq!(all, expected);
    }

    #[test]
    fn what_cannot_be_checked_is_told() {
        let e = |t: &str| read(t).unwrap_err();
        assert_eq!(e("- 1 shot\n- every shot is beautiful"), "line 2: 'is beautiful' is no requirement that can be checked");
        assert_eq!(e("- shot 1 shows cup, 20 % wide"), "line 1: '% wide' is no requirement that can be checked");
        assert_eq!(e("- shot 1 shows"), "line 1: something is missing at the end of 'shot 1 shows'");
        assert_eq!(e("- shot 1 showscup"), "line 1: 'showscup' is no requirement that can be checked");
        assert_eq!(e("Nothing."), "there are no requirements in it: lines that begin with a dash");
    }
}
