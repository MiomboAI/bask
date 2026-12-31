//! Two faces from one skeleton: how thick each kind of stroke is and how it
//! ends.

use crate::letters::{MARKED, MARKS, SERIF, SHARED};
use crate::pen::{add, curve, travel, Hand, Node, P};
use crate::union::{union, Loop};

#[derive(Copy, Clone, Debug)]
pub struct Face {
    /// Thickness of upright, level, heavy and light diagonal strokes, and of
    /// curves where they leave a stem.
    thick: [f64; 5],
    hand: Hand,
    serifs: Option<Serifs>,
}

#[derive(Copy, Clone, Debug)]
struct Serifs {
    /// Way out from the stem, thickness at the tip, height of the bracket.
    reach: f64,
    tip: f64,
    bracket: f64,
}

/// Capitals and figures are drawn a little heavier.
const TALL: f64 = 1.08;

impl Face {
    /// A humanist sans. `weight` 1 is regular.
    pub fn sans(weight: f64) -> Face {
        Face { thick: [84.0, 70.0, 82.0, 74.0, 44.0].map(|w| w * weight), hand: Hand { tension: 0.95, slant: 5.0 }, serifs: None }
    }

    /// A book face with the stress of a broad nib.
    pub fn serif(weight: f64) -> Face {
        let thin = weight.sqrt();
        Face {
            thick: [82.0 * weight, 32.0 * thin, 86.0 * weight, 36.0 * thin, 24.0 * thin],
            hand: Hand { tension: 1.0, slant: 20.0 },
            serifs: Some(Serifs { reach: 56.0, tip: 17.0, bracket: 52.0 }),
        }
    }

    /// Clean outlines of a character, `None` if the face does not have it.
    pub fn glyph(&self, c: char) -> Option<Vec<Loop>> {
        // Nobody types an apostrophe the way it is printed.
        let c = if c == '\'' { '’' } else { c };
        let own = if self.serifs.is_some() { SERIF } else { &[] };
        let find = |c: char| own.iter().chain(SHARED).find(|g| g.0 == c).map(|g| g.1);
        if let Some(g) = find(c) {
            return Some(union(&self.solids(g, tall(c))));
        }
        if c == 'ı' {
            let stem = find('i')?.split(';').next()?;
            return Some(union(&self.solids(stem, false)));
        }
        let (base, mark) = MARKED.iter().find_map(|(set, mark)| {
            let (marked, plain) = set.split_once(' ')?;
            Some((plain.chars().nth(marked.chars().position(|m| m == c)?)?, *mark))
        })?;
        let mut all = self.glyph(base)?;
        let (lo, hi) = extent(&all);
        let up = if tall(base) && mark != '¸' { 205.0 } else { 0.0 };
        let sign = self.solids(MARKS.iter().find(|m| m.0 == mark)?.1, false);
        all.extend(union(&sign).into_iter().map(|l| l.into_iter().map(|p| (p.0 + 0.5 * (lo + hi), p.1 + up)).collect()));
        Some(all)
    }

    /// The ways the pen takes for a character of the face without serifs, each from its beginning to its end; a dot is a way of
    /// one point. Marks above and below are left out, but an i always has its dot.
    pub fn ways(&self, c: char) -> Option<Vec<Vec<P>>> {
        let own = |c: char| SHARED.iter().find(|g| g.0 == if c == 'ı' { 'i' } else { c }).map(|g| g.1);
        let bare = || MARKED.iter().find_map(|(set, _)| {
            let (marked, plain) = set.split_once(' ')?;
            plain.chars().nth(marked.chars().position(|m| m == c)?)
        });
        let glyph = own(c).or_else(|| own(bare()?))?;
        let way = |stroke: &str| {
            let nodes: Vec<Node> = stroke.split_whitespace().map(|n| self.node(n.trim_end_matches('*'), tall(c)).0).collect();
            if nodes.len() == 1 { vec![nodes[0].p] } else { self.hand.way(&nodes, stroke.trim_end().ends_with('*')) }
        };
        Some(glyph.split(';').map(way).collect())
    }

    /// Overlapping strokes of a glyph.
    fn solids(&self, glyph: &str, tall: bool) -> Vec<Vec<Loop>> {
        let mut out = vec![];
        for stroke in glyph.split(';') {
            let ring = stroke.trim_end().ends_with('*');
            let read: Vec<(Node, Vec<char>)> = stroke.split_whitespace().map(|n| self.node(n.trim_end_matches('*'), tall)).collect();
            let mut nodes: Vec<Node> = read.iter().map(|n| n.0).collect();
            if nodes.len() == 1 {
                let (p, r) = (nodes[0].p, 0.6 * self.thick[0] * if tall { TALL } else { 1.0 });
                out.push(vec![(0..40).map(|i| (i as f64 / 40.0 * std::f64::consts::TAU).sin_cos()).map(|(s, c)| (p.0 + c * r, p.1 + s * r)).collect()]);
                continue;
            }
            if let Some(serifs) = &self.serifs {
                for i in [0, nodes.len() - 1] {
                    let d = nodes[i].dir.unwrap_or_else(|| travel(&nodes, i));
                    let outward = if i == 0 { (-d.0, -d.1) } else { d };
                    for ending in &read[i].1 {
                        out.extend(serifs.add(&mut nodes[i], outward, *ending).into_iter().map(|l| vec![l]));
                    }
                }
            }
            out.push(self.hand.draw(&nodes, ring));
        }
        out
    }

    /// Read one node of the notation in `letters`: the pen and the endings
    /// only a serif face has.
    fn node(&self, s: &str, tall: bool) -> (Node, Vec<char>) {
        let split = |s: &str| s.char_indices().find(|(i, c)| !(c.is_ascii_digit() || *c == '-' && *i == 0)).map_or(s.len(), |c| c.0);
        let (x, rest) = s.split_once(',').expect("nodes are x,y");
        let end = split(rest);
        let mut n = Node { p: (x.parse().expect("a number"), rest[..end].parse().expect("a number")), width: 0.0, dir: None, cut: None };
        let mut endings = vec![];
        // Beaks point away from the edge an arm lies along.
        let mut beak = 'b';
        let mut rest = &rest[end..];
        while let Some(c) = rest.chars().next() {
            rest = &rest[c.len_utf8()..];
            match c {
                'V' | 'H' | 'T' | 'B' | 'D' | 'U' | 'J' => {
                    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
                    let share = rest[..end].parse::<f64>().map_or(1.0, |p| p * 0.01);
                    rest = &rest[end..];
                    let kind = match c {
                        'V' => 0,
                        'D' => 2,
                        'U' => 3,
                        'J' => 4,
                        _ => 1,
                    };
                    n.width = self.thick[kind] * share * if tall { TALL } else { 1.0 };
                    let hang = [('T', -0.5), ('B', 0.5)].iter().find(|h| h.0 == c).map_or(0.0, |h| h.1);
                    n.p.1 += hang * n.width;
                    beak = [('T', 'd'), ('B', 'u')].iter().find(|b| b.0 == c).map_or('b', |b| b.1);
                }
                '^' => n.dir = Some((0.0, 1.0)),
                'v' => n.dir = Some((0.0, -1.0)),
                '<' => n.dir = Some((-1.0, 0.0)),
                '>' => n.dir = Some((1.0, 0.0)),
                '@' => {
                    let end = split(rest);
                    let a: f64 = rest[..end].parse().expect("degrees");
                    n.dir = Some((a.to_radians().cos(), a.to_radians().sin()));
                    rest = &rest[end..];
                }
                '-' => n.cut = Some((1.0, 0.0)),
                '|' => n.cut = Some((0.0, 1.0)),
                'b' => endings.push(beak),
                's' | 'f' | 'k' | 'l' => endings.push(c),
                '.' => {}
                _ => panic!("unknown sign '{c}' in a letter"),
            }
        }
        (n, endings)
    }
}

fn tall(c: char) -> bool {
    c.is_uppercase() || c.is_ascii_digit() || "!?&%#/".contains(c)
}

/// Leftmost and rightmost point.
pub fn extent(loops: &[Loop]) -> (f64, f64) {
    loops.iter().flatten().fold((f64::MAX, f64::MIN), |e, p| (e.0.min(p.0), e.1.max(p.0)))
}

impl Serifs {
    /// The serif at the end of a stroke that runs out in direction `d`. May
    /// recut the end so that both fit.
    fn add(&self, end: &mut Node, d: P, kind: char) -> Vec<Loop> {
        match kind {
            's' => vec![self.slab(end, d, 1.0, 1.0)],
            'k' => vec![self.slab(end, d, 0.0, 1.0)],
            'l' => vec![self.slab(end, d, 1.0, 0.0)],
            'f' => vec![self.flag(end)],
            'd' => vec![self.beak(end, d, -1.0, 1.0)],
            'u' => vec![self.beak(end, d, 1.0, 1.15)],
            _ => vec![self.beak(end, d, 1.0, 0.56), self.beak(end, d, -1.0, 0.56)],
        }
    }

    /// Bracketed serif across the end of an upright or slanting stroke.
    fn slab(&self, end: &Node, d: P, left: f64, right: f64) -> Loop {
        let half = 0.5 * end.width / d.1.abs();
        let inward = (-d.0, -d.1);
        let deep = self.tip + self.bracket;
        // Corner of the stroke where the bracket ends.
        let foot = |side: f64| add((end.p.0 + side * half, end.p.1), inward, deep / d.1.abs());
        let mut l = vec![];
        for (side, reach) in [(-1.0, left), (1.0, right)] {
            let x = end.p.0 + side * (half + self.reach * reach);
            let (corner, tip) = ((x, end.p.1), (x, end.p.1 - d.1.signum() * self.tip));
            let mut half = vec![corner];
            if reach > 0.0 {
                half.push(tip);
                curve(tip, (-side, 0.0), foot(side), inward, 1.0, &mut half);
            } else {
                half.push(foot(side));
            }
            if side < 0.0 {
                half.reverse();
            }
            l.extend(half);
        }
        l
    }

    /// The slanting head of a small letter's stem.
    fn flag(&self, end: &mut Node) -> Loop {
        const SLANT: f64 = 0.42;
        let (half, top) = (0.5 * end.width, end.p.1);
        let (reach, left) = (0.9 * self.reach, end.p.0 - half);
        end.p.1 = top - SLANT * half;
        end.cut = Some((1.0, SLANT));
        let tip = (left - reach, top - SLANT * (2.0 * half + reach));
        let foot = (left, tip.1 - self.tip - self.bracket);
        let mut l = vec![(end.p.0, end.p.1), tip, (tip.0, tip.1 - self.tip)];
        curve(l[2], (1.0, 0.1), foot, (0.0, -1.0), 1.0, &mut l);
        l.push((end.p.0, foot.1));
        l
    }

    /// The upright wedge at the end of a level arm, `up` or down from it.
    fn beak(&self, end: &Node, d: P, up: f64, size: f64) -> Loop {
        let (x, side, half) = (end.p.0, d.0.signum(), 0.5 * end.width);
        let long = 2.7 * self.reach * size;
        let tip = (x + side * 12.0, end.p.1 + up * long);
        let inner = (x - side * 1.5 * self.reach, end.p.1 + up * half);
        let mut l = vec![(x, end.p.1 - up * half), tip, (tip.0 - side * 9.0, tip.1)];
        curve(l[2], (-side * 0.12, -up), inner, (-side, 0.0), 1.0, &mut l);
        l.push((inner.0, end.p.1 - up * half));
        l
    }
}
