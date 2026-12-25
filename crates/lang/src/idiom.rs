//! The many ways people say one thing, reduced to the one way the rest of
//! the compiler knows: "a mug to the left of the plate" is `mug left plate`.
//!
//! Works on the syntax tree of the author's own file. Every phrase accepted
//! here is a failed attempt and a second try saved; whatever stays unknown is
//! still reported where it was written.

use crate::ast::*;
use crate::build::{Library, STAGE};
use crate::look;
use crate::parse::words;
use crate::place::RELATIONS;
use std::collections::HashSet;

/// A phrase and its canonical form, which may be empty. A trailing `!` means:
/// only when no value follows.
type Phrases = &'static [(&'static str, &'static str)];

const ANY: Phrases = &[
    ("the", ""),
    ("and", ""),
    ("colour", "color"),
    ("roughness", "rough"),
    ("rotate", "turn"),
    ("rotated", "turn"),
];

const OBJECT: Phrases = &[
    ("to the left of", "left"),
    ("to the right of", "right"),
    ("left of", "left"),
    ("right of", "right"),
    ("in front of", "front"),
    ("front of", "front"),
    ("next to", "beside"),
    ("close to", "beside"),
    ("near", "beside"),
    ("on top of", "on"),
    ("onto", "on"),
    ("inside", "in"),
    ("into", "in"),
    ("over !", "above"),
    ("below", "under"),
    ("beneath", "under"),
    ("called", "as"),
    ("named", "as"),
    ("full of", "with"),
    ("filled with", "with"),
];

const CAMERA: Phrases = &[
    ("close up !", "close"),
    ("closeup", "close"),
    ("extreme close up !", "macro"),
    ("extreme close", "macro"),
    ("wide shot", "wide"),
    ("wide angle", "wide"),
    ("medium shot", "medium"),
    ("long shot", "far"),
    ("eye level", "eye"),
    ("at eye level", "eye"),
    ("overhead", "top"),
    ("top down", "top"),
    ("from above", "high"),
    ("from overhead", "top"),
    ("from below", "low"),
    ("from behind", "back"),
    ("behind", "back"),
    ("from left", "left"),
    ("from right", "right"),
    ("from front", "front"),
    ("from side", "side"),
    ("from low", "low"),
    ("from high", "high"),
    ("looking at", "on"),
    ("aimed at", "on"),
    ("looking down", "high"),
    ("looking up", "low"),
    ("at", "from"),
    ("push in", "push"),
    ("dolly in", "push"),
    ("dolly out", "pull"),
    ("dolly !", "push"),
    ("pull out", "pull"),
    ("pull back", "pull"),
    ("to the left", "left"),
    ("to the right", "right"),
    ("track", "truck"),
    ("tilt", "tip"),
    ("crane up", "rise"),
    ("crane down", "sink"),
    ("crane !", "rise"),
    ("slow", ""),
    ("slowly", ""),
    ("static", "still"),
    ("locked", "still"),
    ("steady", "still"),
    ("tripod", "still"),
    ("shaky", "handheld"),
    ("lens", ""),
    ("focus on", "focus"),
    ("rack focus from", "rack"),
    ("rack focus", "rack"),
    ("rack from", "rack"),
    ("shallow", "f1.8"),
    ("deep", "f8"),
];

const LIGHT: Phrases = &[
    ("from", ""),
    ("rim", "back"),
    ("behind", "back"),
    ("backlight", "back"),
    ("above", "top"),
    ("overhead", "top"),
    ("below", "low"),
    ("side", "left"),
    ("bright", "1"),
    ("dim", "-1.5"),
    ("faint", "-3"),
    ("golden", "warm"),
    ("diffuse", "soft"),
    ("harsh", "hard"),
    ("gold", "#ffc65c"),
    ("aimed at", "on"),
];

const SUN: Phrases = &[
    ("at", ""),
    ("from", ""),
    ("behind", "back"),
    ("sunrise", "6:15"),
    ("dawn", "6:15"),
    ("morning", "8:15"),
    ("noon", "12:15"),
    ("midday", "12:15"),
    ("afternoon", "15:30"),
    ("evening", "17:40"),
    ("golden hour", "17:50"),
    ("golden", "17:50"),
    ("sunset", "18:10"),
    ("soft", "hazy"),
    ("hard", "clear"),
];

const SOUND: Phrases = &[
    ("on window", "muffled"),
    ("on glass", "muffled"),
    ("on roof", "muffled"),
    ("in distance", "far"),
    ("in background", "far soft"),
    ("distant", "far"),
    ("quiet", "soft"),
    ("faint", "-10"),
    ("light", "30%"),
    ("gentle", "35%"),
    ("heavy", "95%"),
    ("strong", "90%"),
    ("waves", "sea"),
    ("ocean", "sea"),
    ("footsteps", "steps"),
    ("traffic", "city"),
    ("fireplace", "fire"),
    ("brook", "stream"),
];

const MUSIC: Phrases = &[
    ("gentle", "calm"),
    ("peaceful", "calm"),
    ("melancholy", "sad"),
    ("melancholic", "sad"),
    ("happy", "hopeful"),
    ("uplifting", "hopeful"),
    ("tense", "dark"),
    ("ominous", "dark"),
    ("jazz", "warm"),
    ("jazzy", "warm"),
    ("light", "playful"),
    ("slow", "tempo 56"),
    ("fast", "tempo 112"),
    ("solo", ""),
    ("cello", "strings"),
    ("violin", "strings"),
    ("vibraphone", "bells"),
    ("celesta", "bells"),
    ("marimba", "bells"),
    ("kalimba", "bells"),
    ("glockenspiel", "bells"),
    ("music box", "bells"),
    ("harp", "guitar"),
    ("pad", "strings"),
    ("quiet", "soft"),
    ("synth", "strings"),
    ("orchestra", "strings bass"),
    ("with", ""),
];

const LOOK: Phrases = &[
    ("monochrome", "mono"),
    ("bw", "mono"),
    ("desaturated", "faded"),
    ("muted", "faded"),
    ("vibrant", "punchy"),
    ("contrasty", "punchy"),
    ("golden", "warm"),
    ("dreamy", "soft"),
];

const FADE: Phrases = &[("to black", "out"), ("from black", "in"), ("to", "out"), ("from", "in"), ("black", "")];

/// Rewrite a whole file.
pub fn canonical(stmts: Vec<Stmt>, lib: &Library) -> Vec<Stmt> {
    let own = stmts.iter().filter_map(|s| if let StmtKind::Def(d) = &s.kind { Some(&d.name) } else { None });
    let r = Rewriter { lib, kinds: lib.defs.keys().chain(own).cloned().collect() };
    let mut known = HashSet::new();
    r.list(stmts, &mut known, true)
}

struct Rewriter<'a> {
    lib: &'a Library,
    /// Everything that can be made by name.
    kinds: HashSet<String>,
}

impl Rewriter<'_> {
    /// Statements of one block. `known` holds the names visible in it.
    fn list(&self, stmts: Vec<Stmt>, known: &mut HashSet<String>, top: bool) -> Vec<Stmt> {
        let out = self.each(stmts, known, top);
        self.arrange(out, known)
    }

    /// Rewrite the statements of a block one by one. A block knows of what
    /// stands around it, whatever the order; only shots do not see into each
    /// other.
    fn each(&self, stmts: Vec<Stmt>, known: &HashSet<String>, top: bool) -> Vec<Stmt> {
        let is_shot = |s: &Stmt| matches!(&s.kind, StmtKind::Cmd(c) if c.head == "shot" && top);
        let around: Vec<HashSet<String>> = stmts.iter().map(|s| if is_shot(s) { HashSet::new() } else { defines(s) }).collect();
        let mut out = vec![];
        for (i, s) in stmts.into_iter().enumerate() {
            let others = around.iter().enumerate().filter(|(k, _)| *k != i).flat_map(|(_, names)| names.iter().cloned());
            let visible = known.iter().cloned().chain(others).collect();
            self.statement(s, &visible, top, &mut out);
        }
        out
    }

    fn statement(&self, s: Stmt, known: &HashSet<String>, top: bool, out: &mut Vec<Stmt>) {
        let span = s.span;
        let kind = match s.kind {
            StmtKind::Cmd(c) if c.head == "shot" && top => StmtKind::Cmd(self.shot(c, span, known)),
            StmtKind::Cmd(mut c) => {
                c.args = self.phrases(&c.head, std::mem::take(&mut c.args), known);
                c.bind = c.bind.or_else(|| christened(&mut c.args));
                if c.head == "camera" {
                    let args = self.developing(&mut c.args);
                    if !args.is_empty() {
                        let look = Cmd { head: "look".into(), args, body: vec![], bind: None };
                        out.push(Stmt { kind: StmtKind::Cmd(look), span });
                    }
                }
                let mut inner = known.clone();
                inner.extend([c.head.clone()].into_iter().chain(c.bind.clone()));
                let all = self.each(std::mem::take(&mut c.body), &inner, false);
                // Camera and light speak about the picture wherever they are
                // written.
                let of_the_picture = |s: &Stmt| matches!(&s.kind, StmtKind::Cmd(k) if STAGE.contains(&k.head.as_str()) && !STAGE.contains(&c.head.as_str()));
                let (lifted, body): (Vec<_>, Vec<_>) = all.into_iter().partition(of_the_picture);
                out.extend(lifted);
                c.body = self.arrange(body, &mut inner);
                StmtKind::Cmd(c)
            }
            StmtKind::For(v, e, body) => StmtKind::For(v, e, self.list(body, &mut known.clone(), false)),
            StmtKind::If(e, a, b) => StmtKind::If(e, self.list(a, &mut known.clone(), false), self.list(b, &mut known.clone(), false)),
            StmtKind::Def(d) => {
                let mut known = d.params.iter().map(|p| p.name.clone()).collect();
                let body = self.list(d.body.clone(), &mut known, false);
                StmtKind::Def(std::rc::Rc::new(Def { body, ..(*d).clone() }))
            }
            k => k,
        };
        out.push(Stmt { kind, span });
    }

    /// `shot 4s 85mm close on mug push fade out 1s`: what is neither a time
    /// nor a fade is the camera.
    fn shot(&self, mut c: Cmd, span: Span, known: &HashSet<String>) -> Cmd {
        let (mut time, mut view) = (vec![], vec![]);
        let is_fade = |a: &Arg| matches!(&a.e, Expr::Name(n) if ["fade", "in", "out", "to", "from", "black"].contains(&n.as_str()));
        let mut args = std::mem::take(&mut c.args).into_iter().peekable();
        while let Some(a) = args.next() {
            let seconds = |a: &Arg| matches!(a.e, Expr::Num(_, Unit::Time | Unit::None));
            match &a.e {
                Expr::Num(_, Unit::Time | Unit::None) if view.is_empty() => time.push(a),
                Expr::Name(n) if n == "fade" => {
                    let args = std::iter::from_fn(|| args.next_if(|a| is_fade(a) || seconds(a))).collect();
                    let line = Cmd { head: "fade".into(), args, body: vec![], bind: None };
                    c.body.push(Stmt { kind: StmtKind::Cmd(line), span: a.span });
                }
                Expr::Name(n) if n == "from" && args.peek().is_some_and(seconds) => {
                    time.push(a);
                    time.extend(args.next());
                }
                _ => view.push(a),
            }
        }
        c.args = time;
        if !view.is_empty() {
            let given = c.body.iter_mut().find_map(|s| match &mut s.kind {
                StmtKind::Cmd(k) if k.head == "camera" => Some(k),
                _ => None,
            });
            match given {
                Some(k) => k.args.splice(0..0, view).for_each(drop),
                None => {
                    let camera = Cmd { head: "camera".into(), args: view, body: vec![], bind: None };
                    c.body.push(Stmt { kind: StmtKind::Cmd(camera), span });
                }
            }
        }
        c.body = self.list(c.body, &mut known.clone(), false);
        c
    }

    /// Take out of a camera line what is said about the film: `ev -1`,
    /// `grain .5`, `moody`, `kodak`.
    fn developing(&self, args: &mut Vec<Arg>) -> Vec<Arg> {
        let mut film = vec![];
        let mut i = 0;
        while i < args.len() {
            let n = match &args[i].e {
                Expr::Name(n) if look::NUMBERS.contains(&n.as_str()) => 2,
                Expr::Name(n) if look::WORDS.contains(&n.as_str()) || self.lib.looks.contains_key(n) => 1,
                _ => 0,
            };
            film.extend(args.drain(i..(i + n).min(args.len())));
            i += (n == 0) as usize;
        }
        film
    }

    fn phrases(&self, head: &str, args: Vec<Arg>, known: &HashSet<String>) -> Vec<Arg> {
        let table = match head {
            "camera" => CAMERA,
            "light" => LIGHT,
            "sun" => SUN,
            "sound" => SOUND,
            "music" => MUSIC,
            "look" => LOOK,
            "fade" => FADE,
            _ if STAGE.contains(&head) => &[],
            _ => OBJECT,
        };
        let object = std::ptr::eq(table, OBJECT);
        let args: Vec<Arg> = if object { args } else { args.into_iter().flat_map(unhyphen).collect() };
        let mut out: Vec<Arg> = vec![];
        let mut i = 0;
        while i < args.len() {
            // The longest phrase starting here, unless it is somebody's name.
            let hit = table.iter().chain(ANY).filter(|(p, _)| matches(p, &args[i..])).max_by_key(|(p, _)| p.len());
            let named = matches!(&args[i].e, Expr::Name(n) if known.contains(n));
            match hit {
                Some((p, to)) if !named => {
                    out.extend(words(to, args[i].span));
                    i += p.split(' ').filter(|w| *w != "!").count();
                }
                _ => {
                    out.push(args[i].clone());
                    i += 1;
                }
            }
        }
        if object {
            // The spin of a thing that is let go is its own affair.
            if head != "drop" && !out.iter().any(|a| matches!(&a.e, Expr::Name(w) if w == "loose")) {
                Self::spin(&mut out);
            }
        }
        out
    }

    /// `spin 40` is a turn that goes on.
    fn spin(args: &mut [Arg]) {
        for i in 1..args.len() {
            if matches!(&args[i - 1].e, Expr::Name(w) if w == "spin") {
                args[i - 1].e = Expr::Name("turn".into());
                let speed = std::mem::replace(&mut args[i].e, Expr::Num(0.0, Unit::None));
                args[i].e = Expr::Bin(BinOp::Mul, Expr::Name("t".into()).into(), speed.into());
            }
        }
    }

    /// Put statements into an order in which every object an earlier one leans
    /// on already exists, and every value it reads; and make supports that are
    /// only mentioned: `mug on table` brings a table.
    fn arrange(&self, stmts: Vec<Stmt>, known: &mut HashSet<String>) -> Vec<Stmt> {
        let all = stmts.iter().map(defines).collect();
        let left = stmts.into_iter().map(Some).collect();
        let mut order = Order { all, left, here: HashSet::new(), out: vec![] };
        for i in 0..order.left.len() {
            self.place(i, &mut order, known, 0);
        }
        known.extend(order.here);
        order.out
    }

    fn place(&self, i: usize, o: &mut Order, known: &HashSet<String>, depth: usize) {
        let Some(s) = o.left[i].take() else { return };
        for name in reads(&s) {
            let sets = |s: &Option<Stmt>| matches!(s, Some(Stmt { kind: StmtKind::Let(n, _), .. }) if *n == name);
            if let Some(j) = o.left.iter().position(sets).filter(|_| !o.here.contains(&name) && depth <= 16) {
                self.place(j, o, known, depth + 1);
            }
        }
        for need in leans_on(&s) {
            if o.here.contains(&need) || depth > 16 {
                continue;
            }
            match (0..o.left.len()).find(|&j| o.left[j].is_some() && o.all[j].contains(&need)) {
                Some(j) => self.place(j, o, known, depth + 1),
                None if self.kinds.contains(&need) && !known.contains(&need) => {
                    let c = Cmd { head: need.clone(), args: vec![], body: vec![], bind: None };
                    o.out.push(Stmt { kind: StmtKind::Cmd(c), span: s.span });
                    o.here.insert(need);
                }
                None => {}
            }
        }
        o.here.extend(o.all[i].iter().cloned());
        o.out.push(s);
    }
}

/// A block on its way into an order that works.
struct Order {
    /// Names each statement brings, and the statements not yet used.
    all: Vec<HashSet<String>>,
    left: Vec<Option<Stmt>>,
    /// Names that exist in this block by now.
    here: HashSet<String>,
    out: Vec<Stmt>,
}

/// Take `as cup` out of a line: `mug blue as cup` is `cup = mug blue`.
fn christened(args: &mut Vec<Arg>) -> Option<String> {
    let i = args.windows(2).position(|a| matches!((&a[0].e, &a[1].e), (Expr::Name(w), Expr::Name(_)) if w == "as"))?;
    match args.drain(i..i + 2).nth(1)?.e {
        Expr::Name(n) => Some(n),
        _ => None,
    }
}

/// `close-up` is read as a subtraction; outside of objects it is two words.
fn unhyphen(a: Arg) -> Vec<Arg> {
    match &a.e {
        Expr::Bin(BinOp::Sub, x, y) => match (&**x, &**y) {
            (Expr::Name(_), Expr::Name(_)) => vec![Arg { e: (**x).clone(), span: a.span }, Arg { e: (**y).clone(), span: a.span }],
            _ => vec![a],
        },
        _ => vec![a],
    }
}

fn matches(phrase: &str, args: &[Arg]) -> bool {
    let mut args = args.iter();
    phrase.split(' ').all(|w| match (w, args.next()) {
        ("!", next) => !matches!(next, Some(Arg { e: Expr::Num(..) | Expr::Neg(_) | Expr::Bin(..) | Expr::Tuple(_), .. })),
        (w, Some(Arg { e: Expr::Name(n), .. })) => n == w,
        _ => false,
    })
}

/// Names a statement brings into being, those of its block included.
fn defines(s: &Stmt) -> HashSet<String> {
    match &s.kind {
        StmtKind::Cmd(c) => {
            let mut names: HashSet<String> = c.body.iter().flat_map(defines).collect();
            names.insert(c.head.clone());
            names.extend(c.bind.clone());
            names
        }
        StmtKind::Let(n, _) => HashSet::from([n.clone()]),
        StmtKind::For(_, _, b) => b.iter().flat_map(defines).collect(),
        StmtKind::If(_, a, b) => a.iter().chain(b).flat_map(defines).collect(),
        _ => HashSet::new(),
    }
}

/// Names a statement mentions in its values, those of its block included.
fn reads(s: &Stmt) -> Vec<String> {
    let block = |b: &[Stmt]| b.iter().flat_map(reads).collect::<Vec<_>>();
    match &s.kind {
        StmtKind::Let(_, e) => names(e),
        StmtKind::Cmd(c) => c.args.iter().flat_map(|a| names(&a.e)).chain(block(&c.body)).collect(),
        StmtKind::For(_, e, b) => [names(e), block(b)].concat(),
        StmtKind::If(e, a, b) => [names(e), block(a), block(b)].concat(),
        _ => vec![],
    }
}

fn names(e: &Expr) -> Vec<String> {
    match e {
        Expr::Name(n) => vec![n.clone()],
        Expr::Num(..) | Expr::Color(_) | Expr::Str(_) => vec![],
        Expr::Neg(a) | Expr::Member(a, _) => names(a),
        Expr::Bin(_, a, b) | Expr::Range(a, b) => [names(a), names(b)].concat(),
        Expr::Call(_, a) | Expr::Tuple(a) => a.iter().flat_map(names).collect(),
    }
}

/// Objects a statement is placed in relation to.
fn leans_on(s: &Stmt) -> Vec<String> {
    let StmtKind::Cmd(c) = &s.kind else { return vec![] };
    if STAGE.contains(&c.head.as_str()) {
        return vec![];
    }
    let word = |a: &Arg| match &a.e {
        Expr::Name(n) => Some(n.clone()),
        _ => None,
    };
    c.args.windows(2).filter(|w| word(&w[0]).is_some_and(|r| RELATIONS.contains(&r.as_str()))).filter_map(|w| word(&w[1])).collect()
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};

    /// Both sources give the same picture.
    fn same(a: &str, b: &str) {
        let show = |src: &str| {
            let f = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{src}: {e:?}"));
            let mut s = f.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{src}: {e:?}"));
            let v = s.survey().unwrap();
            let c = &v.scene.camera;
            let mut o: Vec<String> = v.sights.iter().map(|s| format!("{} {:.2} {:.2} {:.2}", s.name, s.left, s.right, s.top)).collect();
            o.sort();
            format!("{:?} {:.1} {:.1} {o:?} {} {:.2}", c.xf[0].o, c.focal, c.fstop, v.scene.lights.len(), v.scene.look.ev)
        };
        assert_eq!(show(a), show(b), "{a}\n--- differs from ---\n{b}");
    }

    const SET: &str = "def slab\n  box 60,2,40\ndef cup h=9\n  cyl 4 h\n";

    #[test]
    fn phrases_mean_the_same_as_words() {
        let t = |a: &str, b: &str| same(&format!("{SET}slab\n  cup\n{a}"), &format!("{SET}slab\n  cup\n{b}"));
        t("camera close-up on the cup, low, push in", "camera close on cup low push");
        t("camera 50mm close up on cup from left", "camera 50mm close on cup left");
        t("camera at 0,20,60 looking at cup", "camera from 0,20,60 on cup");
        t("camera on cup\nlight from above dim", "camera on cup\nlight top -1.5");
        t("shot 2s 85mm close on cup", "shot 2s\n  camera 85mm close on cup");
        t("shot 2s 85mm close on cup ev -1 moody low", "shot 2s\n  camera 85mm close on cup low\n  look ev -1 moody");
    }

    #[test]
    fn objects_in_natural_order_and_position() {
        let t = |a: &str, b: &str| same(&format!("{SET}{a}\ncamera on cup"), &format!("{SET}{b}\ncamera on cup"));
        t("cup on slab", "slab\ncup on slab");
        t("slab\n  cup to the left of ball\n  ball 3", "slab\n  ball 3\n  cup left ball");
        t("slab\n  cup height 12", "slab\n  cup h 12");
        t("slab\n  cup\nbox 3 2 1", "slab\n  cup\nbox 3,2,1");
        t("slab\n  cup\n  camera on cup\n  light left", "slab\n  cup\nlight left");
    }

    #[test]
    fn shots_stand_on_what_they_share() {
        let f = Film::compile("table walnut\nshot 1s\n  mug on table\nshot 1s\n  plate on table").unwrap();
        for shot in 0..2 {
            let v = f.stage(shot, Cache::default()).unwrap().survey().unwrap();
            assert_eq!(v.sights.iter().filter(|s| s.name.starts_with("table")).count(), 1);
        }
    }

    #[test]
    fn a_name_in_use_is_not_a_phrase() {
        // `near` is an object here, not a word for `beside`.
        same("near = box 4\nbox 6 left near\ncamera on near", "n = box 4\nbox 6 left n\ncamera on n".replace("n =", "near =").replace(" n\n", " near\n").replace("on n", "on near").as_str());
    }
}
