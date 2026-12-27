//! What a judge says: of every picture, how likely it is to be rendered.

use super::key::Key;
use crate::json::Json;

pub struct Verdict {
    /// The file it stands in.
    pub judge: String,
    pub answers: Vec<Answer>,
}

pub struct Answer {
    /// Its number in the key.
    pub picture: usize,
    /// 0 for surely a photograph to 100 for surely rendered.
    pub render: f64,
    pub why: String,
}

impl Answer {
    /// Which of the two the judge takes it for, if it had to choose. One who
    /// says 50 has not found a render.
    pub fn says_render(&self) -> bool {
        self.render > 50.0
    }
}

impl Verdict {
    /// `{"p01.jpg": 80, "p02.jpg": {"render": 5, "why": "..."}}`. What else a
    /// judge writes about a picture is its own affair.
    pub fn read(judge: &str, j: &Json, key: &Key) -> Result<Verdict, String> {
        let all = j.object().ok_or("a verdict is an object: {\"p01.jpg\": 80, ...}")?;
        let mut answers: Vec<Answer> = vec![];
        for (name, said) in all {
            let picture = key.0.iter().position(|p| p.name == *name).ok_or_else(|| format!("{name} is not in the key"))?;
            if answers.iter().any(|a| a.picture == picture) {
                return Err(format!("{name} is there twice"));
            }
            let render = said.num().or_else(|| said.get("render")?.num()).filter(|v| (0.0..=100.0).contains(v));
            let render = render.ok_or_else(|| format!("{name}: say how likely it is to be rendered, from 0 to 100: 80, or {{\"render\": 80, \"why\": \"...\"}}"))?;
            let why = said.get("why").and_then(Json::text).unwrap_or_default().trim().into();
            answers.push(Answer { picture, render, why });
        }
        Ok(Verdict { judge: judge.into(), answers })
    }

    /// Pictures of the key it says nothing about.
    pub fn left_out<'k>(&self, key: &'k Key) -> Vec<&'k str> {
        let open = |i: &usize| self.answers.iter().all(|a| a.picture != *i);
        (0..key.0.len()).filter(open).map(|i| key.0[i].name.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(verdict: &str) -> Result<(Vec<(usize, f64, String)>, Vec<String>), String> {
        let entry = |n: usize| format!("\"p{n}\": {{\"kind\": \"photo\", \"path\": \"\"}}");
        let key = Key::read(&Json::read(&format!("{{{},{},{}}}", entry(1), entry(2), entry(3))).unwrap()).unwrap();
        let v = Verdict::read("a", &Json::read(verdict).unwrap(), &key)?;
        let left = v.left_out(&key).into_iter().map(String::from).collect();
        Ok((v.answers.into_iter().map(|a| (a.picture, a.render, a.why)).collect(), left))
    }

    #[test]
    fn a_number_or_a_number_with_a_reason() {
        let (answers, left) = read("{\"p3\": 80, \"p1\": {\"glance\": 9, \"render\": 2.5, \"why\": \" crumbs \"}}").unwrap();
        assert_eq!(answers, [(2, 80.0, String::new()), (0, 2.5, "crumbs".into())]);
        assert_eq!(left, ["p2"]);
    }

    #[test]
    fn what_could_be_counted_wrongly_is_refused() {
        for (verdict, about) in [
            ("{\"p4\": 1}", "p4 is not in the key"),
            ("{\"p1\": 1, \"p1\": 99}", "p1 is there twice"),
            ("{\"p1\": 101}", "p1: say how likely"),
            ("{\"p1\": {\"why\": \"flat\"}}", "p1: say how likely"),
            ("{\"p1\": \"render\"}", "p1: say how likely"),
            ("[80]", "a verdict is an object"),
        ] {
            let e = read(verdict).expect_err(verdict);
            assert!(e.starts_with(about), "{verdict}: {e}");
        }
    }
}
