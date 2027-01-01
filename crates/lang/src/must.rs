//! Film rules (`must ...`): author-written checks verified by `em check` without
//! altering any rendered picture.

use crate::ast::{BinOp, Cmd, Expr, Span, Stmt, StmtKind, Unit};
use crate::error::{err, Error, Result};
use crate::group::{Group, Piece, Solid};
use crate::listed::Listed;
use crate::names::Names;
use crate::place::contact;
use crate::scenery::Surroundings;
use crate::sizes::told;
use crate::survey::{above, lift, touch, within, Picture, Sight};
use em_base::{v3, Aabb, V3};
use em_sim::vessel::Vessel;
use std::f32::consts::TAU;
use std::rc::Rc;

/// Comparison operator for numeric `must` rules.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Cmp {
    fn from_str(s: &str) -> Option<Cmp> {
        Some(match s {
            "<" => Cmp::Lt,
            "<=" => Cmp::Le,
            ">" => Cmp::Gt,
            ">=" => Cmp::Ge,
            "==" => Cmp::Eq,
            "!=" => Cmp::Ne,
            _ => return None,
        })
    }

    fn from_bin(op: BinOp) -> Option<Cmp> {
        Some(match op {
            BinOp::Lt => Cmp::Lt,
            BinOp::Le => Cmp::Le,
            BinOp::Gt => Cmp::Gt,
            BinOp::Ge => Cmp::Ge,
            BinOp::Eq => Cmp::Eq,
            BinOp::Ne => Cmp::Ne,
            _ => return None,
        })
    }

    fn sign(self) -> &'static str {
        match self {
            Cmp::Lt => "<",
            Cmp::Le => "<=",
            Cmp::Gt => ">",
            Cmp::Ge => ">=",
            Cmp::Eq => "==",
            Cmp::Ne => "!=",
        }
    }

    /// Does `actual` satisfy `self want`, with `tol` for equality and rounding?
    fn holds(self, actual: f32, want: f32, tol: f32) -> bool {
        let eps = 1e-3 * tol.max(1.0);
        match self {
            Cmp::Lt => actual < want,
            Cmp::Le => actual <= want + eps,
            Cmp::Gt => actual > want,
            Cmp::Ge => actual >= want - eps,
            Cmp::Eq => (actual - want).abs() <= tol.max(want.abs() * 0.01),
            Cmp::Ne => (actual - want).abs() > tol.max(want.abs() * 0.01),
        }
    }
}

/// What a `must` rule checks.
#[derive(Clone, Debug)]
pub enum Check {
    /// `must A on B`: A stands on B.
    On(String, String),
    /// `must A in B`: A lies inside B (cavity or closed body).
    In(String, String),
    /// `must A touch B`: surfaces of A and B meet.
    Touch(String, String),
    /// `must gap A B <op> <len>`: shortest surface distance between A and B, cm.
    Gap(String, String, Cmp, f32),
    /// `must size A <op> <len>`: largest extent of A, cm.
    Size(String, Cmp, f32),
    /// `must weight A <op> <mass>`: mass of A from closed volume and material density, g.
    Weight(String, Cmp, f32),
    /// `must holds A <op> <vol>`: vessel capacity of A, ml (= cm^3).
    Holds(String, Cmp, f32),
    /// `must see A <op> <pct>%`: visible share of A in the picture, 0..1.
    See(String, Cmp, f32),
}

/// One parsed `must` rule.
#[derive(Clone, Debug)]
pub struct Rule {
    pub check: Check,
    /// Explicit time in seconds (`at 3s`); `None` checks across the whole shot.
    pub at: Option<f32>,
    /// Written outside any `shot` (times are in film seconds rather than shot seconds).
    pub film_wide: bool,
    pub span: Span,
    /// Concise rendering of the rule for failure messages.
    pub text: String,
}

impl Rule {
    pub fn needs_sight(&self) -> bool {
        matches!(self.check, Check::See(..))
    }

    pub fn with_local_time(&self, t: Option<f32>) -> Rule {
        Rule { at: t, film_wide: false, ..self.clone() }
    }
}

/// Remove `must` lines from a block, parsing each into a `Rule` so it never
/// enters layout or alters any rendered picture.
pub(crate) fn take_rules(body: &mut Vec<Stmt>, film_wide: bool, errors: &mut Vec<Error>) -> Vec<Rule> {
    let mut rules = vec![];
    body.retain(|s| {
        let StmtKind::Cmd(c) = &s.kind else { return true };
        if c.head != "must" {
            return true;
        }
        match parse_rule(c, s.span, film_wide) {
            Ok(r) => rules.push(r),
            Err(e) => errors.push(e),
        }
        false
    });
    rules
}

/// Flat piece of a `must` line after unpacking tight comparisons like `vase>2cm`.
#[derive(Clone)]
enum Part {
    Word(String, Span),
    Op(Cmp, Span),
    Num(f32, Unit, Span),
}

impl Part {
    fn span(&self) -> Span {
        match self {
            Part::Word(_, s) | Part::Op(_, s) | Part::Num(_, _, s) => *s,
        }
    }
}

fn expr_to_parts(e: &Expr, span: Span, out: &mut Vec<Part>) -> Result<()> {
    match e {
        Expr::Name(n) => {
            if let Some(op) = Cmp::from_str(n) {
                out.push(Part::Op(op, span));
            } else {
                out.push(Part::Word(n.clone(), span));
            }
        }
        Expr::Member(base, field) => {
            let mut left = vec![];
            expr_to_parts(base, span, &mut left)?;
            if let [Part::Word(w, _)] = &left[..] {
                out.push(Part::Word(format!("{w}.{field}"), span));
            } else {
                return err(span, "expected a thing name in must");
            }
        }
        Expr::Num(v, u) => out.push(Part::Num(*v, *u, span)),
        Expr::Neg(inner) => match &**inner {
            Expr::Num(v, u) => out.push(Part::Num(-*v, *u, span)),
            _ => return err(span, "expected a number in must"),
        },
        Expr::Bin(op, a, b) => {
            let Some(cmp) = Cmp::from_bin(*op) else {
                return err(span, "must compares with < <= > >= == !=");
            };
            expr_to_parts(a, span, out)?;
            out.push(Part::Op(cmp, span));
            expr_to_parts(b, span, out)?;
        }
        _ => return err(span, USAGE),
    }
    Ok(())
}

const USAGE: &str = "must takes: on, in, touch, gap, size, weight, holds, or see (e.g. must mug on table, must gap mug vase > 2cm)";

/// Read a thing name, optionally numbered (`box 2`) when followed by a keyword or operator.
fn take_name(parts: &[Part], i: &mut usize, span: Span) -> Result<String> {
    let Some(Part::Word(mut name, _)) = parts.get(*i).cloned() else {
        return err(parts.get(*i).map_or(span, Part::span), "expected a thing name in must");
    };
    *i += 1;
    if let Some(Part::Num(k, Unit::None, _)) = parts.get(*i) {
        if *k >= 2.0 && k.fract() == 0.0 && *k < 1e5 {
            name = format!("{name} {}", *k as usize);
            *i += 1;
        }
    }
    Ok(name)
}

fn take_cmp(parts: &[Part], i: &mut usize, span: Span) -> Result<Cmp> {
    match parts.get(*i) {
        Some(Part::Op(op, _)) => {
            *i += 1;
            Ok(*op)
        }
        other => err(other.map_or(span, Part::span), "expected <, <=, >, >=, == or != in must"),
    }
}

fn take_num(parts: &[Part], i: &mut usize, span: Span, want: &[Unit], what: &str) -> Result<(f32, Unit)> {
    match parts.get(*i) {
        Some(Part::Num(v, u, s)) => {
            if !want.contains(u) {
                return err(*s, format!("expected {what} in must"));
            }
            *i += 1;
            Ok((*v, *u))
        }
        other => err(other.map_or(span, Part::span), format!("expected {what} in must")),
    }
}

fn parse_rule(c: &Cmd, span: Span, film_wide: bool) -> Result<Rule> {
    let mut parts = Vec::with_capacity(c.args.len());
    for a in &c.args {
        expr_to_parts(&a.e, a.span, &mut parts)?;
    }
    if parts.is_empty() {
        return err(span, USAGE);
    }
    // Optional trailing `at <time>`.
    let mut at = None;
    if parts.len() >= 2 {
        if let Part::Word(w, s_at) = &parts[parts.len() - 2] {
            if w == "at" {
                let s_at = *s_at;
                match parts.last().unwrap() {
                    Part::Num(v, Unit::Time | Unit::None, s_t) => {
                        if *v < 0.0 {
                            return err(*s_t, "must time cannot be negative");
                        }
                        at = Some(*v);
                        parts.truncate(parts.len() - 2);
                    }
                    other => return err(other.span().max_or(s_at), "at takes a time in seconds, e.g. at 3s"),
                }
            }
        }
    }
    let mut i = 0;
    let first = match parts.first() {
        Some(Part::Word(w, _)) => w.as_str(),
        _ => return err(span, USAGE),
    };
    let check = match first {
        "gap" => {
            i = 1;
            let a = take_name(&parts, &mut i, span)?;
            let b = take_name(&parts, &mut i, span)?;
            let op = take_cmp(&parts, &mut i, span)?;
            let (v, _) = take_num(&parts, &mut i, span, &[Unit::Length, Unit::None], "a length (e.g. 2cm)")?;
            Check::Gap(a, b, op, v)
        }
        "size" => {
            i = 1;
            let a = take_name(&parts, &mut i, span)?;
            let op = take_cmp(&parts, &mut i, span)?;
            let (v, _) = take_num(&parts, &mut i, span, &[Unit::Length, Unit::None], "a length (e.g. 80cm)")?;
            Check::Size(a, op, v)
        }
        "weight" => {
            i = 1;
            let a = take_name(&parts, &mut i, span)?;
            let op = take_cmp(&parts, &mut i, span)?;
            let (v, _) = take_num(&parts, &mut i, span, &[Unit::Mass, Unit::None], "a weight (e.g. 400g or 1kg)")?;
            Check::Weight(a, op, v)
        }
        "holds" => {
            i = 1;
            let a = take_name(&parts, &mut i, span)?;
            let op = take_cmp(&parts, &mut i, span)?;
            let (v, _) = take_num(&parts, &mut i, span, &[Unit::Volume, Unit::None], "a volume (e.g. 250ml or 1l)")?;
            Check::Holds(a, op, v)
        }
        "see" => {
            i = 1;
            let a = take_name(&parts, &mut i, span)?;
            let op = take_cmp(&parts, &mut i, span)?;
            let (v, u) = take_num(&parts, &mut i, span, &[Unit::Percent, Unit::None], "a share (e.g. 20%)")?;
            let share = if u == Unit::Percent { v } else if v > 1.0 { v * 0.01 } else { v };
            Check::See(a, op, share)
        }
        _ => {
            let a = take_name(&parts, &mut i, span)?;
            let Some(Part::Word(rel, s_rel)) = parts.get(i).cloned() else {
                return err(parts.get(i).map_or(span, Part::span), USAGE);
            };
            i += 1;
            let b = take_name(&parts, &mut i, s_rel)?;
            match rel.as_str() {
                "on" => Check::On(a, b),
                "in" => Check::In(a, b),
                "touch" | "touches" => Check::Touch(a, b),
                _ => return err(s_rel, USAGE),
            }
        }
    };
    if i != parts.len() {
        return err(parts[i].span(), format!("unexpected word in must; {USAGE}"));
    }
    let text = format_rule(&check, at);
    Ok(Rule { check, at, film_wide, span, text })
}

trait SpanOr {
    fn max_or(self, fallback: Span) -> Span;
}

impl SpanOr for Span {
    fn max_or(self, fallback: Span) -> Span {
        if self.line > 0 { self } else { fallback }
    }
}

fn format_rule(check: &Check, at: Option<f32>) -> String {
    let mut s = match check {
        Check::On(a, b) => format!("must {a} on {b}"),
        Check::In(a, b) => format!("must {a} in {b}"),
        Check::Touch(a, b) => format!("must {a} touch {b}"),
        Check::Gap(a, b, op, v) => format!("must gap {a} {b} {} {}", op.sign(), fmt_len(*v)),
        Check::Size(a, op, v) => format!("must size {a} {} {}", op.sign(), fmt_len(*v)),
        Check::Weight(a, op, v) => format!("must weight {a} {} {}", op.sign(), fmt_mass(*v)),
        Check::Holds(a, op, v) => format!("must holds {a} {} {}", op.sign(), fmt_vol(*v)),
        Check::See(a, op, v) => format!("must see {a} {} {:.0}%", op.sign(), v * 100.0),
    };
    if let Some(t) = at {
        s.push_str(&format!(" at {}s", fmt_num(t)));
    }
    s
}

/// Snapshot of one instant against which rules can be checked.
pub(crate) struct MomentView<'a> {
    pub names: &'a Names,
    /// Objects at this exact instant (with dropped bodies at their current pose).
    pub things: &'a [Listed],
    pub place: Option<&'a Surroundings>,
    pub picture: &'a Picture<'a>,
    pub sights: &'a [Sight],
}

/// Evaluate one rule at one instant. Returns `Ok(())` if kept, or `Err(reason)` explaining
/// what is actually the case instead.
pub(crate) fn evaluate(rule: &Rule, view: &MomentView<'_>) -> std::result::Result<(), String> {
    match &rule.check {
        Check::On(a, b) => check_on(a, b, view),
        Check::In(a, b) => check_in(a, b, view),
        Check::Touch(a, b) => check_touch(a, b, view),
        Check::Gap(a, b, op, want) => check_gap(a, b, *op, *want, view),
        Check::Size(a, op, want) => check_size(a, *op, *want, view),
        Check::Weight(a, op, want) => check_weight(a, *op, *want, view),
        Check::Holds(a, op, want) => check_holds(a, *op, *want, view),
        Check::See(a, op, want) => check_see(a, *op, *want, view),
    }
}

/// Resolve an object name to its solid at the current instant.
fn find_solid(name: &str, view: &MomentView<'_>) -> std::result::Result<Rc<Solid>, String> {
    let drop_name = format!("drop of {name}");
    if let Some(l) = view.things.iter().find(|l| l.name == name) {
        return Ok(l.it.solid.clone());
    }
    if let Some(l) = view.things.iter().find(|l| l.name == drop_name) {
        return Ok(l.it.solid.clone());
    }
    if let Some(n) = view.names.get(name) {
        return Ok(n.solid.clone());
    }
    // Fall back to the place's built-in table or floor when the film brought none of its own.
    if let Some(p) = view.place {
        if name == "table" && !p.stand.group.is_empty() {
            return Ok(p.stand.clone());
        }
        if name == "floor" {
            let mut pieces = p.near.pieces.clone();
            pieces.extend(p.walls.group.pieces.iter().cloned());
            if !pieces.is_empty() {
                return Ok(Solid::new(Group { pieces, ..Group::default() }));
            }
        }
    }
    Err(format!("there is no {name}"))
}

fn find_listed<'a>(name: &str, view: &'a MomentView<'a>) -> Option<&'a Listed> {
    let drop_name = format!("drop of {name}");
    view.things.iter().find(|l| l.name == name).or_else(|| view.things.iter().find(|l| l.name == drop_name))
}

fn check_on(a: &str, b: &str, view: &MomentView<'_>) -> std::result::Result<(), String> {
    let (sa, sb) = (find_solid(a, view)?, find_solid(b, view)?);
    if sa.group.is_empty() {
        return Err(format!("{a} is not there"));
    }
    if sb.group.is_empty() {
        return Err(format!("{b} is not there"));
    }
    if !above(&sa.bounds, &sb.bounds) {
        let d = xz_gap(&sa.bounds, &sb.bounds);
        return Err(format!("{a} is not over {b} ({} away)", fmt_len(d)));
    }
    let up = lift(&sa, &sb, f32::NEG_INFINITY).or_else(|| contact(&sa, &sb, 0.0, 0.0, f32::NEG_INFINITY));
    let near = (0.02 * sa.bounds.size().max_comp() + 0.05).max(0.15);
    match up {
        Some(u) if u.abs() <= near => Ok(()),
        Some(u) if u < -near => Err(format!("{a} is {} above {b}", fmt_len(-u))),
        Some(u) => {
            if sa.bounds.hi.y < sb.bounds.lo.y + near {
                Err(format!("{a} is below {b}"))
            } else {
                Err(format!("{a} is {} deep in {b}", fmt_len(u)))
            }
        }
        None if sa.bounds.hi.y <= sb.bounds.lo.y + near => Err(format!("{a} is below {b}")),
        None => Err(format!("{a} is not over {b}")),
    }
}

fn check_in(a: &str, b: &str, view: &MomentView<'_>) -> std::result::Result<(), String> {
    let (sa, sb) = (find_solid(a, view)?, find_solid(b, view)?);
    if sa.group.is_empty() {
        return Err(format!("{a} is not there"));
    }
    if sb.group.is_empty() {
        return Err(format!("{b} is not there"));
    }
    let (ab, bb) = (sa.bounds, sb.bounds);
    let c = ab.center();
    if let Some(v) = vessel_of(&sb) {
        let dy = c.y - v.foot.y;
        let (dx, dz) = (c.x - v.foot.x, c.z - v.foot.z);
        let r = dx.hypot(dz);
        let ang = dz.atan2(dx).rem_euclid(TAU);
        let wall_r = v.wall(dy.clamp(0.0, v.deep), ang);
        if dy >= -0.2 && dy <= v.deep + 0.15 * ab.size().y && sa.lowest() >= v.foot.y - 0.5 && r <= wall_r + 0.15 {
            return Ok(());
        }
        if r > wall_r + 0.15 {
            return Err(format!("{a} is {} outside {b}", fmt_len(r - wall_r)));
        }
        if dy > v.deep + 0.15 * ab.size().y {
            return Err(format!("{a} is {} above {b}", fmt_len(dy - v.deep)));
        }
        return Err(format!("{a} is below {b}"));
    }
    if within(&sb, c) {
        return Ok(());
    }
    // An open-sided enclosure (like a shelf cubby or open-front box) encloses `c`
    // inside its bounding box on at least four cardinal directions.
    let inside_box = c.x >= bb.lo.x && c.x <= bb.hi.x && c.y >= bb.lo.y && c.y <= bb.hi.y && c.z >= bb.lo.z && c.z <= bb.hi.z;
    if inside_box {
        let dirs = [V3::X, -V3::X, V3::Y, -V3::Y, V3::Z, -V3::Z];
        let enclosed = dirs.into_iter().filter(|&d| sb.cast(c, d).is_some()).count();
        if enclosed >= 4 {
            return Ok(());
        }
    }
    if ab.lo.y >= bb.hi.y - 0.2 {
        Err(format!("{a} is above {b}, not in it"))
    } else {
        let d = point_to_aabb(c, &bb);
        if d > 0.05 {
            Err(format!("{a} is {} outside {b}", fmt_len(d)))
        } else {
            Err(format!("{a} is not in {b}"))
        }
    }
}

fn check_touch(a: &str, b: &str, view: &MomentView<'_>) -> std::result::Result<(), String> {
    let (sa, sb) = (find_solid(a, view)?, find_solid(b, view)?);
    if sa.group.is_empty() {
        return Err(format!("{a} is not there"));
    }
    if sb.group.is_empty() {
        return Err(format!("{b} is not there"));
    }
    let scale = sa.bounds.size().max_comp().min(sb.bounds.size().max_comp());
    let near = (0.02 * scale + 0.05).max(0.15);
    if touch(&sa, &sb, near) {
        return Ok(());
    }
    let d = surface_gap(&sa, &sb);
    if d <= near {
        Ok(())
    } else {
        Err(format!("{a} and {b} are {} apart", fmt_len(d)))
    }
}

fn check_gap(a: &str, b: &str, op: Cmp, want: f32, view: &MomentView<'_>) -> std::result::Result<(), String> {
    let (sa, sb) = (find_solid(a, view)?, find_solid(b, view)?);
    if sa.group.is_empty() {
        return Err(format!("{a} is not there"));
    }
    if sb.group.is_empty() {
        return Err(format!("{b} is not there"));
    }
    let actual = surface_gap(&sa, &sb);
    if op.holds(actual, want, 0.05) {
        Ok(())
    } else {
        Err(format!("gap is {}", fmt_len(actual)))
    }
}

fn check_size(a: &str, op: Cmp, want: f32, view: &MomentView<'_>) -> std::result::Result<(), String> {
    let sa = find_solid(a, view)?;
    if sa.group.is_empty() {
        return Err(format!("{a} is not there"));
    }
    let sz = sa.bounds.size();
    let actual = sz.max_comp();
    if op.holds(actual, want, 0.05) {
        Ok(())
    } else {
        Err(format!("{a} is {} ({}x{}x{} cm)", fmt_len(actual), told(sz.x), told(sz.y), told(sz.z)))
    }
}

fn check_weight(a: &str, op: Cmp, want: f32, view: &MomentView<'_>) -> std::result::Result<(), String> {
    let sa = find_solid(a, view)?;
    if sa.group.is_empty() {
        return Err(format!("{a} is not there"));
    }
    let grams = solid_weight_grams(&sa);
    if op.holds(grams, want, 0.5) {
        Ok(())
    } else {
        Err(format!("{a} weighs {}", fmt_mass(grams)))
    }
}

fn check_holds(a: &str, op: Cmp, want: f32, view: &MomentView<'_>) -> std::result::Result<(), String> {
    let sa = find_solid(a, view)?;
    if sa.group.is_empty() {
        return Err(format!("{a} is not there"));
    }
    let ml = vessel_of(&sa).map_or(0.0, |v| v.whole());
    if op.holds(ml, want, 0.5) {
        Ok(())
    } else if ml <= 0.0 {
        Err(format!("{a} holds 0 ml (not a vessel)"))
    } else {
        Err(format!("{a} holds {}", fmt_vol(ml)))
    }
}

fn check_see(a: &str, op: Cmp, want: f32, view: &MomentView<'_>) -> std::result::Result<(), String> {
    let drop_name = format!("drop of {a}");
    let listed = find_listed(a, view);
    if listed.is_none() && view.names.get(a).is_none() {
        return Err(format!("there is no {a}"));
    }
    let found = view.sights.iter().find(|s| s.name == a || s.name == drop_name).cloned().or_else(|| {
        let l = listed?;
        view.picture.sights_of(vec![l]).into_iter().next()
    });
    let seen = match &found {
        Some(s) if s.shows() => ((1.0 - s.hidden) * (1.0 - s.outside)).clamp(0.0, 1.0),
        _ => 0.0,
    };
    if op.holds(seen, want, 0.005) {
        return Ok(());
    }
    let pct = (seen * 100.0).round();
    match &found {
        None => Err(format!("{a} is not in the picture (0%)")),
        Some(s) if !s.shows() => Err(format!("{a} is 0% seen (hidden)")),
        Some(s) if s.hidden > 0.1 && s.outside > 0.1 => {
            Err(format!("{a} is {pct:.0}% seen ({:.0}% hidden, {:.0}% cut off)", s.hidden * 100.0, s.outside * 100.0))
        }
        Some(s) if s.hidden > 0.1 => Err(format!("{a} is {pct:.0}% seen ({:.0}% hidden)", s.hidden * 100.0)),
        Some(s) if s.outside > 0.1 => Err(format!("{a} is {pct:.0}% seen ({:.0}% cut off)", s.outside * 100.0)),
        Some(_) => Err(format!("{a} is {pct:.0}% seen")),
    }
}

/// Inner cavity of a solid (stripping any liquid already standing in it).
/// Tries both the object's origin and its bounding-box centre so vessels with
/// long handles (mugs, pans, jugs) find their true cavity.
pub(crate) fn vessel_of(solid: &Solid) -> Option<Vessel> {
    let has_liquid = solid.group.pieces.iter().any(|p| p.mats.iter().any(|m| m.visc.is_some()));
    let stripped;
    let shell: &Solid = if has_liquid {
        let pieces: Vec<Piece> = solid.group.pieces.iter().filter(|p| !p.mats.iter().any(|m| m.visc.is_some())).cloned().collect();
        if pieces.is_empty() {
            return None;
        }
        stripped = Solid::new(Group { pieces, ..Group::default() });
        &stripped
    } else {
        solid
    };
    let top = shell.bounds.hi.y + 1.0;
    let mid = shell.bounds.center();
    let axes = [v3(solid.origin.x, top, solid.origin.z), v3(mid.x, top, mid.z)];
    let mut best: Option<Vessel> = None;
    for (k, axis) in axes.into_iter().enumerate() {
        if k == 1 && (axis.x - axes[0].x).hypot(axis.z - axes[0].z) < 0.05 {
            continue;
        }
        let found = Vessel::filled(axis, |o, d| shell.touch(o, d));
        if found.as_ref().map(Vessel::whole) > best.as_ref().map(Vessel::whole) {
            best = found;
        }
    }
    best
}

/// Physical mass of a solid in grams, from signed closed-mesh volume (cm^3) and
/// each material's density (g/cm^3), falling back to fabric weight (g/m^2) for thin cloth.
pub(crate) fn solid_weight_grams(solid: &Solid) -> f32 {
    let mut grams = 0.0f64;
    for (piece, xf) in solid.group.solids() {
        if piece.off_camera {
            continue;
        }
        let mesh = &piece.shape.mesh;
        if mesh.tri.is_empty() || mesh.p.is_empty() {
            continue;
        }
        let p0 = xf.point(mesh.p[0]);
        let mut vol6 = 0.0f64;
        let mut total_area = 0.0f64;
        let mut weighted_dens = 0.0f64;
        let single_dens = if piece.mats.len() <= 1 {
            Some(piece.mats.first().map_or(0.9, |m| m.stock.density) as f64)
        } else {
            None
        };
        for (ti, t) in mesh.tri.iter().enumerate() {
            let a = xf.point(mesh.p[t[0] as usize]) - p0;
            let b = xf.point(mesh.p[t[1] as usize]) - p0;
            let c = xf.point(mesh.p[t[2] as usize]) - p0;
            vol6 += a.dot(b.cross(c)) as f64;
            let area = 0.5 * (b - a).cross(c - a).len() as f64;
            total_area += area;
            if single_dens.is_none() {
                let slot = mesh.slot.get(ti).copied().unwrap_or(0) as usize;
                let d = piece.mats.get(slot).or(piece.mats.first()).map_or(0.9, |m| m.stock.density) as f64;
                weighted_dens += area * d;
            }
        }
        if xf.x.cross(xf.y).dot(xf.z) < 0.0 {
            vol6 = -vol6;
        }
        let vol_cm3 = (vol6 / 6.0).max(0.0);
        let dens = single_dens.unwrap_or_else(|| if total_area > 0.0 { weighted_dens / total_area } else { 0.9 });
        if vol_cm3 > 1e-4 {
            grams += vol_cm3 * dens;
        } else if let Some(m) = piece.mats.first().filter(|m| m.fabric[0] > 0.0) {
            grams += total_area * 1e-4 * m.fabric[0] as f64;
        }
    }
    grams as f32
}

/// Shortest Euclidean distance in cm between the surfaces of `a` and `b` (0 if touching or overlapping).
pub(crate) fn surface_gap(a: &Solid, b: &Solid) -> f32 {
    if aabb_gap(&a.bounds, &b.bounds) <= 0.0 {
        if touch(a, b, 0.02) || within(b, a.bounds.center()) || within(a, b.bounds.center()) {
            return 0.0;
        }
    }
    const MAX_PTS: usize = 384;
    let pts_a = sample_points(a, MAX_PTS);
    let pts_b = sample_points(b, MAX_PTS);
    if pts_a.is_empty() || pts_b.is_empty() {
        return aabb_gap(&a.bounds, &b.bounds);
    }
    let mut best_sq = f32::INFINITY;
    for &pa in &pts_a {
        let d_box = point_to_aabb(pa, &b.bounds);
        if d_box * d_box >= best_sq {
            continue;
        }
        for &pb in &pts_b {
            let d = pa - pb;
            best_sq = best_sq.min(d.dot(d));
        }
    }
    // Refine against exact triangle faces so large flat faces (boxes, tables, walls)
    // measure true surface distance even when closest points sit inside a triangle.
    refine_against_tris(&pts_a, &a.bounds, b, &mut best_sq);
    refine_against_tris(&pts_b, &b.bounds, a, &mut best_sq);
    best_sq.sqrt()
}

fn sample_points(solid: &Solid, cap: usize) -> Vec<V3> {
    let mut total_v = 0usize;
    let mut total_t = 0usize;
    for (p, _) in solid.group.solids() {
        if !p.off_camera {
            total_v += p.shape.mesh.p.len();
            total_t += p.shape.mesh.tri.len();
        }
    }
    let mut pts = Vec::with_capacity(cap.min(total_v + total_t));
    if total_v == 0 {
        return pts;
    }
    let stride = total_v.div_ceil(cap).max(1);
    let mut skip = 0usize;
    for (piece, xf) in solid.group.solids() {
        if piece.off_camera {
            continue;
        }
        let mesh = &piece.shape.mesh;
        let len = mesh.p.len();
        if skip < len {
            let mut k = skip;
            while k < len {
                pts.push(xf.point(mesh.p[k]));
                k += stride;
            }
            skip = k - len;
        } else {
            skip -= len;
        }
        // Coarse meshes (such as a 12-triangle box) also include edge midpoints and face centres.
        if total_t <= 64 {
            for t in &mesh.tri {
                let [va, vb, vc] = t.map(|i| xf.point(mesh.p[i as usize]));
                pts.push((va + vb) * 0.5);
                pts.push((vb + vc) * 0.5);
                pts.push((vc + va) * 0.5);
                pts.push((va + vb + vc) / 3.0);
            }
        }
    }
    pts
}

fn refine_against_tris(pts: &[V3], pts_box: &Aabb, target: &Solid, best_sq: &mut f32) {
    let mut total_tris = 0usize;
    for (p, _) in target.group.solids() {
        if !p.off_camera {
            total_tris += p.shape.mesh.tri.len();
        }
    }
    const TRI_CAP: usize = 4096;
    let stride = total_tris.div_ceil(TRI_CAP).max(1);
    for (piece, xf) in target.group.solids() {
        if piece.off_camera {
            continue;
        }
        let p_box = piece.shape.bounds().transformed(&xf);
        let d_p = aabb_gap(pts_box, &p_box);
        if d_p * d_p >= *best_sq {
            continue;
        }
        let mesh = &piece.shape.mesh;
        for ti in (0..mesh.tri.len()).step_by(stride) {
            let [a, b, c] = mesh.tri[ti].map(|i| xf.point(mesh.p[i as usize]));
            let t_box = Aabb::new(a.min(b).min(c), a.max(b).max(c));
            let d_t = aabb_gap(pts_box, &t_box);
            if d_t * d_t >= *best_sq {
                continue;
            }
            for &p in pts {
                let dp = point_to_aabb(p, &t_box);
                if dp * dp < *best_sq {
                    *best_sq = best_sq.min(point_to_tri_sq(p, a, b, c));
                }
            }
        }
    }
}

/// Exact squared distance from point `p` to triangle `(a, b, c)` (Ericson §5.1.5).
fn point_to_tri_sq(p: V3, a: V3, b: V3, c: V3) -> f32 {
    let sq = |v: V3| v.dot(v);
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return sq(ap);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return sq(bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return sq(p - (a + ab * v));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return sq(cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return sq(p - (a + ac * w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return sq(p - (b + (c - b) * w));
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    sq(p - (a + ab * v + ac * w))
}

fn aabb_gap(a: &Aabb, b: &Aabb) -> f32 {
    let dx = (a.lo.x - b.hi.x).max(b.lo.x - a.hi.x).max(0.0);
    let dy = (a.lo.y - b.hi.y).max(b.lo.y - a.hi.y).max(0.0);
    let dz = (a.lo.z - b.hi.z).max(b.lo.z - a.hi.z).max(0.0);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn xz_gap(a: &Aabb, b: &Aabb) -> f32 {
    let dx = (a.lo.x - b.hi.x).max(b.lo.x - a.hi.x).max(0.0);
    let dz = (a.lo.z - b.hi.z).max(b.lo.z - a.hi.z).max(0.0);
    dx.hypot(dz)
}

fn point_to_aabb(p: V3, b: &Aabb) -> f32 {
    let dx = (b.lo.x - p.x).max(p.x - b.hi.x).max(0.0);
    let dy = (b.lo.y - p.y).max(p.y - b.hi.y).max(0.0);
    let dz = (b.lo.z - p.z).max(p.z - b.hi.z).max(0.0);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn fmt_num(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn fmt_len(cm: f32) -> String {
    if cm.abs() < 1.0 && cm.abs() >= 0.01 {
        format!("{} mm", fmt_num(cm * 10.0))
    } else if cm.abs() >= 100.0 {
        format!("{} m", fmt_num(cm * 0.01))
    } else {
        format!("{} cm", fmt_num(cm))
    }
}

fn fmt_mass(g: f32) -> String {
    if g >= 1000.0 {
        format!("{} kg", fmt_num(g * 0.001))
    } else {
        format!("{} g", fmt_num(g))
    }
}

fn fmt_vol(ml: f32) -> String {
    if ml >= 1000.0 {
        format!("{} l", fmt_num(ml * 0.001))
    } else {
        format!("{} ml", fmt_num(ml))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};

    fn check(src: &str) -> (usize, Vec<String>) {
        let f = Film::compile(src).unwrap();
        let mut s = f.stage(0, Cache::default()).unwrap();
        let v = s.survey().unwrap();
        (v.rules_kept, v.rules_broken)
    }

    #[test]
    fn stands_on_and_touches_and_gap() {
        let ok = check("table walnut\n  mug at -10,0\n  vase at 10,0\nmust mug on table\nmust gap mug vase > 5cm\nshot 1s");
        assert_eq!(ok, (2, vec![]));

        // Default room table (no explicit `table` line): `must mug on table` neither creates a table nor fails.
        let room_ok = check("mug red\nmust mug on table\nshot 1s");
        assert_eq!(room_ok, (1, vec![]));

        let bad_on = check("table walnut\nmug at 0,90,0\nmust mug on table\nshot 1s");
        assert_eq!(bad_on.0, 0);
        assert!(bad_on.1[0].contains("above table"), "{bad_on:?}");

        let ok_touch = check("void\na = box 10 at -5,0,0\nb = box 10 at 5,0,0\nmust a touch b\nmust gap a b == 0cm\nshot 1s");
        assert_eq!(ok_touch, (2, vec![]));

        let bad_touch = check("void\na = box 10 at -8,0,0\nb = box 10 at 8,0,0\nmust a touch b\nmust gap a b < 2cm\nshot 1s");
        assert_eq!(bad_touch.0, 0);
        assert!(bad_touch.1[0].contains("6 cm apart"), "{bad_touch:?}");
        assert!(bad_touch.1[1].contains("gap is 6 cm"), "{bad_touch:?}");
    }

    #[test]
    fn in_vessel_static_and_dropped_at_time() {
        let ok = check("studio\ncup = mug at 0,0\nball 2 red at 0,2,0\nmust ball in cup\nshot 1s");
        assert_eq!(ok, (1, vec![]));

        let bad = check("studio\ncup = mug at 0,0\nball 2 red at 15,0,0\nmust ball in cup\nshot 1s");
        assert_eq!(bad.0, 0);
        assert!(bad.1[0].contains("outside cup"), "{bad:?}");

        // Dropped ball is above cup at 0s, and lands inside cup well before 3s.
        let src = "studio\ncup = mug at 0,0\ndrop ball 1.5 red on cup from 20\nmust ball in cup at 3s\nmust ball in cup at 0s\nshot 3.5s";
        let (kept, broken) = check(src);
        assert_eq!(kept, 1, "broken: {broken:?}");
        assert_eq!(broken.len(), 1, "{broken:?}");
        assert!(broken[0].contains("at 0s"), "{broken:?}");

        // Glass tumbler with thick base also detects a dropped ball inside.
        let glass = check("studio\ncup = tumbler glass at 0,0\nball = drop ball 1.5 red on cup from 20\nmust ball in cup at 1s\nshot 2s high on cup");
        assert_eq!(glass, (1, vec![]));
    }

    #[test]
    fn size_weight_holds_and_see() {
        // 10cm cube of oak (density ~0.7 g/cm^3 -> ~700g), mug holds ~250-350ml and weighs ~200-450g.
        let src = "\
studio
shelf = box 60,3,25 oak at 0,0,-20
cube = box 10 oak at -20,0,0
cup = mug at 0,0,0
must size shelf < 80cm
must size shelf > 50cm
must weight cube > 400g
must weight cube < 1kg
must holds cup > 100ml
must holds cup < 1l
must see cup > 20%
shot 1s 50mm on cup";
        let (kept, broken) = check(src);
        assert_eq!((kept, broken), (7, vec![]));

        // Break each one and check the reported actual values.
        let src_bad = "\
studio
shelf = box 90,3,25 oak at 0,0,-20
cube = box 10 oak at -20,0,0
cup = mug at 0,0,0
wall = box 30,30,4 at 0,0,15
must size shelf < 80cm
must weight cube < 100g
must holds cup > 2l
must see cup > 20%
shot 1s 50mm level front on wall";
        let (kept, broken) = check(src_bad);
        assert_eq!(kept, 0, "{broken:?}");
        assert_eq!(broken.len(), 4, "{broken:?}");
        assert!(broken[0].contains("90 cm"), "{broken:?}");
        assert!(broken[1].contains("weighs"), "{broken:?}");
        assert!(broken[2].contains("holds"), "{broken:?}");
        assert!(broken[3].contains("hidden") || broken[3].contains("0%"), "{broken:?}");
    }

    #[test]
    fn all_the_time_catches_mid_shot_break() {
        let src = "void\na = box 10 at 0,0,0\nb = box 10 at 15-t*5,0,0\nmust gap a b > 2cm\nshot 2s";
        let (kept, broken) = check(src);
        assert_eq!(kept, 0);
        assert_eq!(broken.len(), 1);
        assert!(broken[0].contains("at "), "{broken:?}");
    }

    #[test]
    fn rules_change_nothing_in_the_scene() {
        let base = "table walnut\n  mug red at -10,0\n  vase blue at 10,0\nshot 1s 50mm on mug";
        let with_rules = format!("must mug on table\n{base}\n  must see mug > 20%\nmust gap mug vase > 2cm\n");
        let scene_of = |src: &str| Film::compile(src).unwrap().stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let (a, b) = (scene_of(base), scene_of(&with_rules));
        assert_eq!(a.camera, b.camera);
        assert_eq!(a.items.len(), b.items.len());
        for (x, y) in a.items.iter().zip(&b.items) {
            assert_eq!((x.id, x.xf), (y.id, y.xf));
            assert_eq!(x.shape.mesh.p, y.shape.mesh.p);
            assert_eq!(x.shape.mesh.tri, y.shape.mesh.tri);
        }
    }
}
