//! Reading of numbered records that speak of each other [ISO 10303-21].

use super::place::Place;
use em_body::wide::{cross, W3};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// The number of another record.
    Of(usize),
    /// A number with a point; those without one only count.
    Number(f64),
    Count(usize),
    Text(String),
    /// One of a few words that there are for it.
    Word(String),
    Many(Vec<Told>),
    /// What a record says that is of several kinds at once.
    Kind(String, Vec<Told>),
    Nothing,
}

/// Records by their numbers: a kind and what it tells. One of several kinds has none
/// of its own.
pub struct Records(BTreeMap<usize, (String, Vec<Told>)>);

impl Records {
    pub fn parse(file: &[u8]) -> Records {
        let text = std::str::from_utf8(file).unwrap();
        assert!(text.starts_with("ISO-10303-21;\nHEADER;") && text.ends_with("ENDSEC;\nEND-ISO-10303-21;\n"));
        let mut all = BTreeMap::new();
        for line in text.split_once("DATA;\n").unwrap().1.lines().take_while(|l| *l != "ENDSEC;") {
            let (n, record) = line.strip_prefix('#').and_then(|l| l.split_once('=')).unwrap();
            let mut rest = record.strip_suffix(';').unwrap();
            let kind = word(&mut rest);
            let Told::Many(told) = told(&mut rest) else { panic!("{line}") };
            assert!(rest.is_empty() && all.insert(n.parse().unwrap(), (kind, told)).is_none(), "{line}");
        }
        let all = Records(all);
        fn check(all: &Records, told: &Told) {
            match told {
                Told::Of(n) => assert!(all.0.contains_key(n), "#{n} is not there"),
                Told::Many(own) | Told::Kind(_, own) => own.iter().for_each(|t| check(all, t)),
                _ => (),
            }
        }
        all.0.values().flat_map(|r| &r.1).for_each(|t| check(&all, t));
        all
    }

    pub fn kind(&self, n: usize) -> &str {
        &self.0[&n].0
    }

    /// The numbers of all of a kind.
    pub fn all<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = usize> + 'a {
        self.0.iter().filter(move |(_, r)| r.0 == kind).map(|(n, _)| *n)
    }

    pub fn told(&self, n: usize) -> &[Told] {
        &self.0[&n].1
    }

    /// What `n` tells under its `kind`, if it is of several.
    pub fn told_as(&self, n: usize, kind: &str) -> &[Told] {
        self.told(n).iter().find_map(|t| if let Told::Kind(k, own) = t { (k == kind).then_some(&own[..]) } else { None }).unwrap()
    }

    pub fn of(&self, n: usize, k: usize) -> usize {
        self.told(n)[k].of()
    }

    pub fn many(&self, n: usize, k: usize) -> Vec<usize> {
        let Told::Many(all) = &self.told(n)[k] else { panic!("{:?}", self.told(n)) };
        all.iter().map(Told::of).collect()
    }

    pub fn number(&self, n: usize, k: usize) -> f64 {
        self.told(n)[k].number()
    }

    pub fn text(&self, n: usize, k: usize) -> &str {
        let Told::Text(t) = &self.told(n)[k] else { panic!("{:?}", self.told(n)) };
        t
    }

    pub fn is(&self, n: usize, k: usize) -> bool {
        self.told(n)[k] == Told::Word("T".into())
    }

    /// A point or a way.
    pub fn triple(&self, n: usize) -> W3 {
        let Told::Many(all) = &self.told(n)[1] else { panic!("{:?}", self.told(n)) };
        [0, 1, 2].map(|k| all[k].number())
    }

    /// Its first axis, the one across, its main one and where it is.
    pub fn place(&self, n: usize) -> Place {
        assert_eq!(self.kind(n), "AXIS2_PLACEMENT_3D");
        let [at, z, x] = [1, 2, 3].map(|k| self.triple(self.of(n, k)));
        Place([x, cross(z, x), z, at])
    }
}

impl Told {
    pub fn of(&self) -> usize {
        if let Told::Of(n) = self { *n } else { panic!("{self:?}") }
    }

    pub fn number(&self) -> f64 {
        if let Told::Number(v) = self { *v } else { panic!("{self:?}") }
    }
}

fn word(rest: &mut &str) -> String {
    let end = rest.find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')).unwrap_or(rest.len());
    let (word, after) = rest.split_at(end);
    *rest = after;
    word.into()
}

fn told(rest: &mut &str) -> Told {
    let first = rest.chars().next().unwrap();
    *rest = match first {
        '(' | '\'' | '.' | '#' | '$' | '*' => &rest[1..],
        _ => rest,
    };
    match first {
        '(' => {
            let mut all = vec![];
            while !rest.starts_with(')') {
                *rest = rest.strip_prefix(',').unwrap_or(rest);
                all.push(told(rest));
            }
            *rest = &rest[1..];
            Told::Many(all)
        }
        '\'' => {
            // One within is there twice.
            let mut text = String::new();
            loop {
                let (part, after) = rest.split_once('\'').unwrap();
                text.push_str(part);
                *rest = after;
                match rest.strip_prefix('\'') {
                    Some(more) => (*rest = more, text.push('\'')).1,
                    None => return Told::Text(text),
                }
            }
        }
        '.' => {
            let word = word(rest);
            *rest = rest.strip_prefix('.').unwrap();
            Told::Word(word)
        }
        '#' => {
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            let (n, after) = rest.split_at(end);
            *rest = after;
            Told::Of(n.parse().unwrap())
        }
        '$' | '*' => Told::Nothing,
        'A'..='Z' => {
            let kind = word(rest);
            let Told::Many(own) = told(rest) else { panic!("{kind}") };
            Told::Kind(kind, own)
        }
        _ => {
            let end = rest.find([',', ')']).unwrap();
            let (n, after) = rest.split_at(end);
            *rest = after;
            if n.contains('.') { Told::Number(n.parse().unwrap()) } else { Told::Count(n.parse().unwrap()) }
        }
    }
}
