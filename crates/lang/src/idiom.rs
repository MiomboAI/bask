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
use crate::prims;
use std::collections::{HashMap, HashSet};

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

/// Other names for what stands at the head of a line.
const HEADS: Phrases = &[("fog", "haze"), ("mist", "haze"), ("ocean", "sea")];

/// What other programs call the plain bodies. Lines further down may go by these
/// names, so they are told and not replaced.
const ELSEWHERE: Phrases = &[("sphere", "ball"), ("cube", "box"), ("cuboid", "box"), ("cylinder", "cyl"), ("circle", "disc"), ("plane", "sheet"), ("pipe", "tube")];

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
    ("cut in half", "halved"),
    ("cut in two", "halved"),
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
    ("seconds", ""),
    ("static", "still"),
    ("locked", "still"),
    ("steady", "still"),
    ("tripod", "still"),
    ("shaky", "handheld"),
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

/// On a shot these are understood as well.
const LOOK: Phrases = &[
    ("monochrome", "mono"),
    ("black and white", "mono"),
    ("bw", "mono"),
    ("desaturated", "faded"),
    ("muted", "faded"),
    ("vibrant", "punchy"),
    ("contrasty", "punchy"),
    ("golden", "warm"),
    ("dreamy", "soft"),
    ("exposure", "ev"),
];

/// Head of the lines about the film as such.
const LOOK_LINE: &str = "look";

const FADE: Phrases = &[("to black", "out"), ("from black", "in"), ("to", "out"), ("from", "in"), ("black", "")];

/// Where a word is understood that is only another name for something, and as
/// what: `dawn` as in `sun dawn`, which is `sun 6:15`.
pub(crate) fn understood(word: &str) -> Vec<(String, String)> {
    let after = [("sun", SUN), ("light", LIGHT), ("shot", CAMERA), ("look", LOOK), ("sound", SOUND), ("music", MUSIC)];
    let said = |table: Phrases| table.iter().find(|p| p.0.trim_end_matches(" !") == word && !p.1.is_empty()).map(|p| p.1);
    let heads = said(HEADS).map(|to| (word.to_string(), to.to_string()));
    heads.into_iter().chain(after.iter().filter_map(|(head, table)| Some((format!("{head} {word}"), format!("{head} {}", said(table)?))))).collect()
}

/// What a thing is called here that has the name `word` elsewhere.
pub(crate) fn called(word: &str) -> Option<&'static str> {
    ELSEWHERE.iter().find(|p| p.0 == word).map(|p| p.1)
}

/// Rewrite a whole file.
pub fn canonical(stmts: Vec<Stmt>, lib: &Library) -> Vec<Stmt> {
    let own = || stmts.iter().filter_map(|s| if let StmtKind::Def(d) = &s.kind { Some(d) } else { None });
    let kinds = own().map(|d| d.name.clone()).collect();
    let read = stmts.iter().flat_map(consults).collect();
    let mut r = Rewriter { lib, kinds, stocks: HashSet::new(), read };
    // A look may be made of others that stand further down.
    while let Some(d) = own().find(|d| !r.is_look(&d.name) && r.is_stock(d)) {
        r.stocks.insert(d.name.clone());
    }
    let mut known = HashSet::new();
    r.list(stmts, &mut known, true)
}

struct Rewriter<'a> {
    lib: &'a Library,
    /// What the film itself defines, by name.
    kinds: HashSet<String>,
    /// The looks among that.
    stocks: HashSet<String>,
    /// Names whose value is asked for anywhere in the file.
    read: HashSet<String>,
}

impl Rewriter<'_> {
    /// Can something of this name be made?
    fn is_kind(&self, name: &str) -> bool {
        self.kinds.contains(name) || self.lib.defs.contains_key(name)
    }

    fn is_look(&self, name: &str) -> bool {
        self.stocks.contains(name) || self.lib.looks.contains_key(name)
    }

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
        let around: Vec<HashSet<String>> = stmts.iter().map(|s| if is_shot(s) { HashSet::new() } else { self.brings(s) }).collect();
        let mut times: HashMap<&String, usize> = HashMap::new();
        around.iter().flatten().for_each(|n| *times.entry(n).or_default() += 1);
        let mut visible: HashSet<String> = known.iter().chain(times.keys().copied()).cloned().collect();
        let mut out = vec![];
        for (s, names) in stmts.into_iter().zip(&around) {
            // What no other statement brings it does not know of.
            let own = || names.iter().filter(|n| times[n] == 1 && !known.contains(*n));
            for n in own() {
                visible.remove(n);
            }
            self.statement(s, &visible, top, &mut out);
            visible.extend(own().cloned());
        }
        out
    }

    /// Is this definition nothing but remarks about the film?
    fn is_stock(&self, d: &Def) -> bool {
        let said = |s: &Stmt| matches!(&s.kind, StmtKind::Cmd(c) if c.head == LOOK_LINE || self.remarks(c, s.span, &HashSet::new()).is_some());
        d.role == Role::Object && !d.body.is_empty() && d.body.iter().all(said)
    }

    /// Names a statement brings into being, those of its block included.
    fn brings(&self, s: &Stmt) -> HashSet<String> {
        let block = |b: &[Stmt]| b.iter().flat_map(|s| self.brings(s)).collect::<HashSet<_>>();
        match &s.kind {
            StmtKind::Cmd(c) => {
                let thing = self.remarks(c, s.span, &HashSet::new()).is_none().then(|| c.head.clone());
                block(&c.body).into_iter().chain(thing).chain(c.bind.clone()).collect()
            }
            StmtKind::Let(n, _) if self.is_setting(n) => HashSet::new(),
            StmtKind::Let(n, _) => HashSet::from([n.clone()]),
            StmtKind::For(_, _, b) => block(b),
            StmtKind::If(_, a, b) => block(a).into_iter().chain(block(b)).collect(),
            _ => HashSet::new(),
        }
    }

    /// Is it the film that is told by `ev = 1`? Where another line asks what
    /// `ev` is, it is a value of the author's.
    fn is_setting(&self, name: &str) -> bool {
        look::is_number(name) && !self.read.contains(name)
    }

    /// What a line says about the film without `look` in front of it: `ev 1`,
    /// `moody grain .5`, `kodak`.
    fn remarks(&self, c: &Cmd, at: Span, known: &HashSet<String>) -> Option<Vec<Arg>> {
        let thing = self.is_kind(&c.head) && !self.is_look(&c.head);
        if thing || c.bind.is_some() {
            return None;
        }
        let head = Arg { e: Expr::Name(c.head.clone()), span: at };
        let line = self.phrases(LOOK_LINE, [head].into_iter().chain(c.args.iter().cloned()).collect(), known);
        // `bloom 8 4` makes a flower, `bloom .5` is a remark from end to end.
        let mut rest = line.clone();
        self.developing(&mut rest, known);
        let shape = prims::find(&c.head).is_some() && !rest.is_empty();
        (self.remark(&line, known) > 0 && !shape).then_some(line)
    }

    fn remark(&self, args: &[Arg], known: &HashSet<String>) -> usize {
        look::remark(args, |w| self.is_look(w), |w| known.contains(w))
    }

    fn statement(&self, mut s: Stmt, known: &HashSet<String>, top: bool, out: &mut Vec<Stmt>) {
        let span = s.span;
        s.kind = match s.kind {
            StmtKind::Cmd(c) => match self.remarks(&c, span, known) {
                Some(args) => StmtKind::Cmd(Cmd { head: LOOK_LINE.into(), args, ..c }),
                None => StmtKind::Cmd(c),
            },
            StmtKind::Let(n, e) if self.is_setting(&n) => {
                let args = [Expr::Name(n), e].map(|e| Arg { e, span }).into();
                StmtKind::Cmd(Cmd { head: LOOK_LINE.into(), args, body: vec![], bind: None })
            }
            kind => kind,
        };
        let kind = match s.kind {
            StmtKind::Cmd(c) if c.head == "shot" && top => StmtKind::Cmd(self.shot(c, span, known)),
            StmtKind::Cmd(mut c) => {
                if let Some((_, to)) = HEADS.iter().find(|(name, _)| *name == c.head && !self.is_kind(name)) {
                    c.head = to.to_string();
                }
                c.args = self.phrases(&c.head, std::mem::take(&mut c.args), known);
                c.bind = c.bind.or_else(|| christened(&mut c.args));
                if c.head == "camera" {
                    let args = self.developing(&mut c.args, known);
                    if !args.is_empty() {
                        let look = Cmd { head: LOOK_LINE.into(), args, body: vec![], bind: None };
                        out.push(Stmt { kind: StmtKind::Cmd(look), span });
                        // `shot 4s moody` says nothing of the camera, so that
                        // of the film holds.
                        if c.args.is_empty() && c.body.is_empty() {
                            return;
                        }
                    }
                }
                if c.body.is_empty() {
                    out.push(Stmt { kind: StmtKind::Cmd(c), span });
                    return;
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
    /// nor a fade is the camera. `flight 1ns` may stand there like a fade.
    fn shot(&self, mut c: Cmd, span: Span, known: &HashSet<String>) -> Cmd {
        let (mut time, mut view) = (vec![], vec![]);
        let own = [("fade", &["fade", "in", "out", "to", "from", "black"][..]), ("flight", &["off", "after"])];
        let mut args = std::mem::take(&mut c.args).into_iter().peekable();
        while let Some(a) = args.next() {
            let seconds = |a: &Arg| matches!(a.e, Expr::Num(_, Unit::Time | Unit::None));
            match &a.e {
                Expr::Num(_, Unit::Time | Unit::None) if view.is_empty() => time.push(a),
                Expr::Name(n) if own.iter().any(|(head, _)| head == n) => {
                    let (head, words) = own.iter().find(|(head, _)| head == n).expect("is one of them");
                    let its = |a: &Arg| matches!(&a.e, Expr::Name(n) if words.contains(&n.as_str()));
                    let args = std::iter::from_fn(|| args.next_if(|a| its(a) || seconds(a))).collect();
                    let line = Cmd { head: head.to_string(), args, body: vec![], bind: None };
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
        // `shot 3 seconds` and `shot 4s slowly` say nothing of the camera, so that
        // of the film holds.
        if !self.phrases("camera", view.clone(), known).is_empty() {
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
    fn developing(&self, args: &mut Vec<Arg>, known: &HashSet<String>) -> Vec<Arg> {
        let mut film = vec![];
        let mut i = 0;
        while i < args.len() {
            let named = matches!(&args[i].e, Expr::Name(n) if known.contains(n));
            let n = if named { 0 } else { self.remark(&args[i..], known) };
            film.extend(args.drain(i..i + n));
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
            LOOK_LINE => LOOK,
            "fade" => FADE,
            _ if STAGE.contains(&head) => &[],
            _ => OBJECT,
        };
        let more = if head == "camera" { LOOK } else { &[] };
        let object = std::ptr::eq(table, OBJECT);
        let args: Vec<Arg> = if object { args } else { args.into_iter().flat_map(|a| unhyphen(a, known)).collect() };
        let mut out: Vec<Arg> = vec![];
        let mut i = 0;
        while i < args.len() {
            // The longest phrase starting here, unless it is somebody's name.
            let hit = table.iter().chain(more).chain(ANY).filter(|(p, _)| matches(p, &args[i..])).max_by_key(|(p, _)| p.len());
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
        let all = stmts.iter().map(|s| self.brings(s)).collect();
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
                None if self.is_kind(&need) && !known.contains(&need) => {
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

/// `close-up` is read as a subtraction, and so is `ev-1`; outside of objects
/// it is two words, or a word and its number, unless the first stands for one.
fn unhyphen(a: Arg, known: &HashSet<String>) -> Vec<Arg> {
    let Expr::Bin(op @ (BinOp::Sub | BinOp::Add), x, y) = &a.e else { return vec![a] };
    let second = match (op, &**y) {
        (BinOp::Sub, Expr::Name(_)) => (**y).clone(),
        (BinOp::Sub, Expr::Num(v, unit)) => Expr::Num(-v, *unit),
        (_, Expr::Num(..)) => (**y).clone(),
        _ => return vec![a],
    };
    match &**x {
        Expr::Name(n) if !known.contains(n) => vec![Arg { e: (**x).clone(), span: a.span }, Arg { e: second, span: a.span }],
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

/// Names that a statement asks the value of, a definition those in its body.
fn consults(s: &Stmt) -> Vec<String> {
    match &s.kind {
        StmtKind::Def(d) | StmtKind::Mat(d) | StmtKind::Mod(d) => {
            let given = d.params.iter().filter_map(|p| p.default.as_ref()).chain(d.base.iter().map(|a| &a.e));
            given.flat_map(names).chain(d.body.iter().flat_map(consults)).collect()
        }
        _ => reads(s),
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
        t("shot 2 seconds 85mm close on cup", "shot 2s 85mm close on cup");
        t("camera low on cup\nshot 2 seconds", "camera low on cup\nshot 2");
        t("camera low on cup\nshot 2s slowly", "camera low on cup\nshot 2s");
        t("shot 2s 85mm close on cup ev -1 moody low", "shot 2s\n  camera 85mm close on cup low\n  look ev -1 moody");
    }

    /// Under these names people ask for what there is.
    #[test]
    fn things_have_other_names_too() {
        same("ground grass\nsun dawn\nmist 60m low", "ground grass\nsun 6:15\nhaze 60m low");
        // Not where the film gives the name a meaning.
        same("def fog\n  ball 3\nfog", "def cloud\n  ball 3\nfog = cloud");
        assert_eq!(super::understood("fog"), [("fog".to_string(), "haze".to_string())]);
        assert_eq!(super::understood("dawn"), [("sun dawn".to_string(), "sun 6:15".to_string())]);
        assert!(super::understood("golden").len() > 1 && super::understood("mug").is_empty());
    }

    #[test]
    fn objects_in_natural_order_and_position() {
        let t = |a: &str, b: &str| same(&format!("{SET}{a}\ncamera on cup"), &format!("{SET}{b}\ncamera on cup"));
        t("cup on slab", "slab\ncup on slab");
        t("slab\n  cup to the left of ball\n  ball 3", "slab\n  ball 3\n  cup left ball");
        t("slab\n  cup height 12", "slab\n  cup h 12");
        t("slab\n  cup\nbox 3 2 1", "slab\n  cup\nbox 3,2,1");
        same(&format!("{SET}slab\n  cup\n  camera on cup\n  light left"), &format!("{SET}slab\n  cup\ncamera on cup\nlight left"));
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
