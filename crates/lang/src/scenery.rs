//! Places: the set around a film's own things.
//!
//! A set is modelled standing on a floor at y = 0 around an empty middle. It
//! is built once per shot and then divided. What is close to the subject, or
//! sharp in the picture, stays real geometry; the rest becomes a backdrop,
//! which costs nothing per frame. Only what shades the subject may move.

use crate::ast::{Cmd, Span, Stmt, StmtKind};
use crate::build::{Builder, Names, Within};
use crate::error::{err, Result};
use crate::grain::Grain;
use crate::group::{box_span, Group, Piece, Solid};
use em_base::{v3, Aabb, Xf, V3};
use em_scene::{Backdrop, Camera, Env, Haze, LightShape, Scene};
use std::cell::OnceCell;
use std::f32::consts::PI;
use std::rc::Rc;
use std::sync::Arc;

/// Where a film takes place that names no place: a room by the window, and,
/// if the film sets up lights of its own, a dim one that leaves them the work.
const BY_DAY: &str = "room";
const LAMPLIT: &str = "den";

/// The object of this name in a set is furniture for small things to stand
/// on. It is left out when the film brings its own.
const STAND: &str = "stand";

/// The object of this name in a set is in the way of the light, out of the
/// picture: a branch that stirs, a blind. The camera never sees it. All that
/// shows is how its shade moves, so it is built anew for every instant.
const SHADE: &str = "shade";

/// Things up to this size belong on furniture, not on the floor. If they take more room
/// than this but are no higher, it has to be large enough for them.
pub(crate) const HANDY: V3 = v3(110.0, 50.0, 90.0);
/// Things beyond this size do not fit into an ordinary room.
const ROOMY: f32 = 360.0;
/// Texels of a backdrop around the horizon.
const DETAIL: usize = 512;

/// A set lies this much lower than the film, whose own ground, a sheet of
/// cloth or paper, would share a plane with the floor.
const HAIR: f32 = 0.005;

/// A set as built, before it is divided.
pub(crate) struct Set {
    name: String,
    group: Group,
    /// Cached walls so inside, lights and surroundings share one index.
    walls: OnceCell<Rc<Solid>>,
    /// Furniture under the film's own things, its top at y = 0.
    stand: Group,
    /// Whether there is some, but too small for them.
    narrow: bool,
    shades: Vec<Shade>,
    outside: Option<Env>,
    haze: Option<Haze>,
    pub lux: Option<f32>,
}

/// A set that has something in the way of its light, and how it stands around
/// the film.
pub(crate) struct Shade {
    set: Cmd,
    at: Span,
    pose: Xf,
}

/// How far curtains and the like reach into the room from their wall.
const HANGINGS: f32 = 25.0;

/// Way to the wall where there is none.
const OPEN: f32 = 1e7;

/// Pieces with no more triangles than this are tested triangle by triangle in `Set::inside`
/// instead of building a ray index for six rays.
const DIRECT_TRIS: usize = 256;

impl Set {
    /// The space between its walls.
    pub fn inside(&self) -> Aabb {
        let (walls, middle) = (self.walls(), v3(0.0, 40.0, 0.0));
        let large: Vec<(&Piece, Aabb)> = walls.group.pieces.iter().map(|p| (p, bounds(p))).collect();
        let way = |d: V3| {
            let mut near: Vec<(f32, &Piece)> = large
                .iter()
                .filter_map(|(p, b)| Some((box_span(b, middle, d)?.0, *p)))
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut best = OPEN;
            for (t_near, p) in near {
                if t_near >= best {
                    break;
                }
                if let Some(t) = piece_cast(p, middle, d, best) {
                    best = best.min(t);
                }
            }
            best
        };
        let lo = v3(way(-V3::X), way(-V3::Y), way(-V3::Z));
        let hi = v3(way(V3::X), way(V3::Y), way(V3::Z));
        Aabb::new(middle - lo, middle + hi)
    }

    /// The large things in it, which no light can stand behind.
    pub fn walls(&self) -> Rc<Solid> {
        self.walls
            .get_or_init(|| {
                let large = self.group.pieces.iter().filter(|p| is_wall(&bounds(p)));
                let pieces = large.map(|p| Piece { light: None, ..p.clone() }).collect();
                Solid::new(Group { pieces, ..Group::default() })
            })
            .clone()
    }
}

/// First distance along `d` from `o` to `p` nearer than `best`.
fn piece_cast(p: &Piece, o: V3, d: V3, best: f32) -> Option<f32> {
    let mesh = &p.shape.mesh;
    if mesh.tri.len() > DIRECT_TRIS {
        return Solid::new(Group { pieces: vec![p.clone()], ..Group::default() }).cast(o, d).filter(|&t| t < best);
    }
    let inv = p.xf.inverse();
    let (lo, ld) = (inv.point(o), inv.vector(d));
    let mut hit = best;
    for &[i0, i1, i2] in &mesh.tri {
        let (v0, v1, v2) = (mesh.p[i0 as usize], mesh.p[i1 as usize], mesh.p[i2 as usize]);
        let (e1, e2) = (v1 - v0, v2 - v0);
        let h = ld.cross(e2);
        let a = e1.dot(h);
        if a.abs() < 1e-12 {
            continue;
        }
        let f = 1.0 / a;
        let s = lo - v0;
        let u = f * s.dot(h);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = f * ld.dot(q);
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = f * e2.dot(q);
        if t >= 0.0 && t < hit {
            hit = t;
        }
    }
    (hit < best).then_some(hit)
}

/// A set divided for one shot.
pub(crate) struct Surroundings {
    pub name: String,
    /// Whether it is a room: something closes it above.
    pub roofed: bool,
    /// Whether it has lamps of its own.
    pub lamps: bool,
    pub walls: Rc<Solid>,
    /// The furniture under the film's own things, if they are on any.
    pub stand: Rc<Solid>,
    /// They would have been on it, had it been large enough.
    pub narrow: bool,
    /// Parts that stay real.
    pub near: Group,
    pub shades: Vec<Shade>,
    pub env: Env,
    pub haze: Option<Haze>,
}

/// The place that suits a film which names none. Out of doors, and around
/// things that no room holds, there is none.
pub(crate) fn usual(outdoors: bool, lamps: bool, things: &Aabb) -> Option<Cmd> {
    let size = things.size();
    if outdoors || size.x.max(size.y).max(size.z) > ROOMY {
        return None;
    }
    let head = if lamps { LAMPLIT } else { BY_DAY };
    Some(Cmd { head: head.into(), args: vec![], body: vec![], bind: None })
}

impl Builder<'_> {
    /// Build a set around `things`, its floor or furniture under their feet.
    /// A set may build on another one, named inside it.
    pub(crate) fn raise(&mut self, c: &Cmd, at: Span, things: &Aabb) -> Result<Set> {
        if self.depth > 8 {
            return err(at, format!("{} is nested too deeply (does it contain itself?)", c.head));
        }
        let def = self.lib.sets[&c.head].clone();
        let mut bound = self.bind(&def, &c.args, at, &Names::new())?;
        let place = std::mem::take(&mut bound.place);
        if let Some(s) = bound.said.first() {
            return err(s.at, format!("{} is a place, with things of many kinds in it: say '{}' of one of them, as in: table walnut", c.head, s.text));
        }
        let size = things.size();
        let low = size.y < HANDY.y;
        let small = low && size.x < HANDY.x && size.z < HANDY.z;
        let (stand, rest) = named(STAND, &def.body);
        let (shade, rest) = named(SHADE, &rest);
        let before = self.cache.grain.lots();
        let Within { made: mut set, .. } = self.within(&def, bound, at, |b| {
            let mut names = Names::new();
            let coarse = b.cache.check && !b.cache.grain.is_active();
            let outer_grain = coarse.then(|| std::mem::replace(&mut b.cache.grain, Grain::rough()));
            b.scenery = true;
            let mut group = b.block(&rest, None, &mut names);
            b.scenery = false;
            group.set = true;
            if let Some(g) = outer_grain {
                b.cache.grain = g;
            }
            let mut stand = if low { b.block(&stand, None, &mut names) } else { Group::default() };
            let top = stand.bounds();
            let narrow = !stand.is_empty() && !small && (things.lo.x < top.lo.x || things.lo.z < top.lo.z || things.hi.x > top.hi.x || things.hi.z > top.hi.z);
            if narrow {
                stand = Group::default();
            }
            // What is wrong with it is said now.
            let outer_grain = coarse.then(|| std::mem::replace(&mut b.cache.grain, Grain::rough()));
            b.block(&shade, None, &mut names);
            if let Some(g) = outer_grain {
                b.cache.grain = g;
            }
            let shades = if shade.is_empty() { vec![] } else { vec![Shade { set: c.clone(), at, pose: Xf::ID }] };
            let (sets, air): (Vec<_>, Vec<_>) = std::mem::take(&mut b.deferred).into_iter().partition(|(c, _)| b.is_set(&c.head));
            let (outside, haze) = b.air(&air, false)?;
            let lux = b.env.own("lux").and_then(|v| v.val.num());
            let mut set = Set { name: c.head.clone(), group, walls: OnceCell::new(), stand, narrow, shades, outside, haze, lux };
            for (i, (c, at)) in sets.iter().enumerate() {
                let base = b.raise(c, *at, things)?;
                set.group.append(&base.group, 0x7365_74 + i as u64);
                set.shades.extend(base.shades);
                set.outside = set.outside.or(base.outside);
                set.haze = set.haze.or(base.haze);
                set.lux = set.lux.or(base.lux);
                if set.stand.is_empty() {
                    set.stand = base.stand;
                    set.narrow |= base.narrow;
                }
            }
            Ok(set)
        })?;
        // The film is laid out on y = 0: that is where the surface goes.
        let top = Solid::new(set.stand.clone()).top_at(0.0, 0.0).unwrap_or(0.0);
        let pose = Xf::translate(v3(0.0, -top - HAIR, 0.0)) * place.pose(&set.group.bounds());
        set.group.transform(&pose);
        set.stand.transform(&pose);
        set.shades.iter_mut().for_each(|s| s.pose = pose * s.pose);
        self.cache.grain.moved(before, &pose);
        Ok(set)
    }

    /// What is in the way of the light at the builder's time.
    pub(crate) fn shade(&mut self, s: &Shade) -> Result<Group> {
        let def = self.lib.sets[&s.set.head].clone();
        let bound = self.bind(&def, &s.set.args, s.at, &Names::new())?;
        // The same branch at every instant.
        self.env.seed = 4;
        let Within { made: mut g, .. } = self.within(&def, bound, s.at, |b| {
            b.scenery = true;
            let g = b.block(&named(SHADE, &def.body).0, None, &mut Names::new());
            b.scenery = false;
            Ok(g)
        })?;
        g.transform(&s.pose);
        g.pieces.iter_mut().for_each(|p| p.off_camera = true);
        Ok(g)
    }
}

/// The statements that make the object `name`, and all others.
fn named(name: &str, body: &[Stmt]) -> (Vec<Stmt>, Vec<Stmt>) {
    body.iter().cloned().partition(|s| matches!(&s.kind, StmtKind::Cmd(c) if c.bind.as_deref() == Some(name)))
}

/// Decides what the renderer may reduce to a picture taken from `center`.
pub(crate) struct Vantage {
    pub center: V3,
    /// The space between the walls of the set.
    pub room: Aabb,
    /// Size of what is being filmed.
    pub reach: f32,
    /// The camera at several moments of the shot.
    pub views: Vec<Camera>,
    /// Nothing is to become a picture. A sketch asks for little light, and for a
    /// picture all of it would have to be followed first.
    pub real: bool,
    /// Only surveying the shot in words, so no backdrop scene needs to be assembled.
    pub check: bool,
}

impl Vantage {
    /// Divide a set. `sky` is the film's own idea of what is outside, `lamps`
    /// are the lights it has set up.
    pub fn divide(&self, set: Set, sky: Option<Env>, lamps: &Group) -> Surroundings {
        let (walls, lamps_on) = (set.walls(), !set.group.shining().is_empty());
        // Nothing at all outside is an even, dim, warm glow.
        let env = sky.or(set.outside).unwrap_or(Env::Uniform(v3(1.12, 0.98, 0.82) * 22.0));
        let (name, haze, shades, narrow) = (set.name, set.haze, set.shades, set.narrow);
        let (stand, roofed) = (Solid::new(set.stand.clone()), self.room.hi.y < OPEN);
        // Under a roof, light goes from wall to wall and out at the window. A
        // picture of some of the walls keeps sending what would have been
        // lost, so either all of them are real or none.
        let whole = roofed && set.group.pieces.iter().map(bounds).any(|b| is_wall(&b) && !self.is_far(&b));
        // And real walls hide what stands in a picture behind them: a lamp in
        // the room would light nothing then, so all that is in it is real too.
        let within = |b: &Aabb| (0..3).all(|k| b.hi[k] > self.room.lo[k] && b.lo[k] < self.room.hi[k]);
        let (mut near, mut far) = set.group.split(|p| {
            let b = bounds(p);
            !self.is_far(&b) || whole && (is_wall(&b) || within(&b))
        });
        for p in &mut near.pieces {
            p.off_camera |= self.in_the_way(p);
        }
        // What the subject stands on stays, however near it comes to the lens.
        near.append(&set.stand, 0x73_7461_6e64);
        if far.pieces.is_empty() {
            near.append(&far, 0);
            return Surroundings { name, roofed, lamps: lamps_on, walls, stand, narrow, near, shades, env, haze };
        }
        if self.check {
            self.lend_lamps(&mut far, &mut near);
            return Surroundings { name, roofed, lamps: lamps_on, walls, stand, narrow, near, shades, env, haze };
        }
        // What stays real is not in the picture, and yet it shades and lights
        // the rest: without the roof, a far wall would stand in the sun. The
        // same goes for the lights of the film itself.
        let mut unseen = Group { pieces: near.pieces.clone(), lights: near.lights.clone(), ..Group::default() };
        unseen.append(lamps, 0x6c61_6d70);
        // Of flames only the light stays, and crumbs shade nothing over there.
        unseen.lights = unseen.shining();
        unseen.volumes.clear();
        unseen.pieces.retain(|p| !p.slight);
        unseen.pieces.iter_mut().for_each(|p| p.off_camera = true);
        self.lend_lamps(&mut far, &mut near);
        far.append(&unseen, 0x6e65_6172);
        let scene = far.into_scene(Scene { env, ..Scene::default() });
        let env = Env::Backdrop(Arc::new(Backdrop { scene, center: self.center, width: DETAIL }));
        Surroundings { name, roofed, lamps: lamps_on, walls, stand, narrow, near, shades, env, haze }
    }

    /// Small enough in angle, and blurred enough, for a panorama.
    fn is_far(&self, b: &Aabb) -> bool {
        if self.real {
            return false;
        }
        let gap = (b.lo - self.center).max(self.center - b.hi).max(V3::ZERO).len();
        let texel = 2.0 * PI / DETAIL as f32;
        gap > 3.0 * self.reach && self.views.iter().all(|v| blur_over(v, b, 1.2 * texel))
    }

    /// Bare lamps are lights in their own right: they glint and cast shadows
    /// from where they really are. The far scenery keeps a hidden copy.
    fn lend_lamps(&self, far: &mut Group, near: &mut Group) {
        let has_sphere = far.pieces.iter().any(|p| p.light.is_some_and(|l| matches!(far.lights[l].shape, LightShape::Sphere { .. })));
        if !has_sphere {
            return;
        }
        let solid = Solid::new(far.clone());
        for i in 0..far.pieces.len() {
            let Some(l) = far.pieces[i].light else { continue };
            let LightShape::Sphere { c, r } = far.lights[l].shape else { continue };
            let d = c - self.center;
            if solid.cast(self.center, d.norm()).is_some_and(|t| t > d.len() - r * 1.01) {
                let lamp = Piece { light: Some(0), ..far.pieces[i].clone() };
                near.append(&Group { pieces: vec![lamp], lights: vec![far.lights[l].clone()], ..Group::default() }, 0);
                far.pieces[i].off_camera = true;
            }
        }
    }

    /// Film sets have walls that can be taken out. So do ours: behind the lens
    /// everything goes that belongs to the wall it looks through, and so does
    /// whatever stands between the lens and the subject.
    fn in_the_way(&self, p: &Piece) -> bool {
        let (b, room) = (bounds(p), &self.room);
        let behind = |o: V3| {
            let past = |k: usize| o[k] > room.hi[k] && b.lo[k] > room.hi[k] - HANGINGS;
            let short = |k: usize| o[k] < room.lo[k] && b.hi[k] < room.lo[k] + HANGINGS;
            (0..3).any(|k| past(k) || short(k))
        };
        if self.views.iter().any(|v| behind(v.xf[0].o)) {
            return true;
        }
        // Seen from inside, the room is never in the way.
        if is_wall(&b) {
            return false;
        }
        let ray_near_box = self.views.iter().any(|v| {
            let m = &v.xf[0];
            let half = v.half_width();
            (0..25).any(|i| {
                let (x, y) = ((i % 5) as f32 * 0.5 - 1.0, (i / 5) as f32 * 0.5 - 1.0);
                let d = m.vector(v3(x * half, y * half * 0.6, -1.0));
                box_span(&b, m.o, d).is_some_and(|(t0, _)| t0 < v.focus[0] * 0.5)
            })
        });
        if !ray_near_box {
            return false;
        }
        let one = Solid::new(Group { pieces: vec![p.clone()], ..Group::default() });
        self.views.iter().any(|v| {
            let m = &v.xf[0];
            let half = v.half_width();
            (0..25).any(|i| {
                let (x, y) = ((i % 5) as f32 * 0.5 - 1.0, (i / 5) as f32 * 0.5 - 1.0);
                let d = m.vector(v3(x * half, y * half * 0.6, -1.0));
                one.cast(m.o, d).is_some_and(|t| t < v.focus[0] * 0.5)
            })
        })
    }
}

/// Walls, floor and ceiling are what is larger than any furniture.
fn is_wall(b: &Aabb) -> bool {
    b.size().max_comp() > 200.0
}

fn bounds(p: &Piece) -> Aabb {
    p.shape.bounds().transformed(&p.xf)
}

/// Whether every visible point of `b` is spread over more than `limit` radians.
fn blur_over(cam: &Camera, b: &Aabb, limit: f32) -> bool {
    let inv = cam.xf[0].inverse();
    let half = cam.half_width() * 1.3;
    let (mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut out_pos_x, mut out_neg_x, mut out_pos_y, mut out_neg_y) = (true, true, true, true);
    for c in b.corners() {
        let q = inv.point(c);
        let z = -q.z;
        min_z = min_z.min(z);
        max_z = max_z.max(z);
        let lim = half * z;
        out_pos_x &= q.x >= lim;
        out_neg_x &= q.x <= -lim;
        out_pos_y &= q.y >= lim;
        out_neg_y &= q.y <= -lim;
    }
    if max_z <= 1.0 || out_pos_x || out_neg_x || out_pos_y || out_neg_y {
        return true;
    }
    let z_lo = min_z.max(1.0);
    let focus = cam.focus[0];
    let min_blur = if z_lo > focus {
        2.0 * cam.pupil() * (1.0 / focus - 1.0 / z_lo)
    } else if max_z < focus {
        2.0 * cam.pupil() * (1.0 / max_z - 1.0 / focus)
    } else {
        0.0
    };
    if min_blur > limit {
        return true;
    }
    blur(cam, b) > limit
}

/// Smallest angle over which the lens spreads a point of `b` that it sees,
/// radians; infinite when the box is out of the picture.
fn blur(cam: &Camera, b: &Aabb) -> f32 {
    const N: usize = 9;
    let inv = cam.xf[0].inverse();
    // A margin, since the box is only probed at some points.
    let half = cam.half_width() * 1.3;
    let mut least = f32::INFINITY;
    for i in 0..N * N * N {
        let f = |k: usize| k as f32 / (N - 1) as f32;
        let p = b.lo + b.size() * v3(f(i % N), f(i / N % N), f(i / (N * N)));
        let q = inv.point(p);
        let z = -q.z;
        if z > 1.0 && q.x.abs().max(q.y.abs()) < half * z {
            least = least.min(2.0 * cam.pupil() * (1.0 / cam.focus[0] - 1.0 / z).abs());
        }
    }
    least
}

#[cfg(test)]
mod tests {
    use crate::build::Cache;
    use crate::film::Film;
    use em_scene::{Env, Scene};

    fn first(src: &str) -> Scene {
        let film = Film::compile(src).unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        stage.scene(0).unwrap()
    }

    #[test]
    fn a_film_without_a_place_gets_a_room_and_a_table() {
        let s = first("mug");
        let Env::Backdrop(b) = &s.env else { panic!("no room") };
        assert!(b.scene.items.len() > 10 && !b.scene.lights.is_empty(), "an empty room");
        let tops: Vec<f32> = s.items.iter().map(|i| i.shape.bounds().transformed(&i.xf[0]).hi.y).collect();
        assert!(tops.iter().any(|y| y.abs() < 0.01), "nothing to stand on at y = 0: {tops:?}");
    }

    /// The worktop is two metres long. A row of things that fits on it is not put on the
    /// floor for being longer than an arm.
    #[test]
    fn what_fits_on_the_furniture_stands_on_it() {
        let set = "set nook\n  stand = box 200,88,86 round 0\n  box 900,4,900 round 0 at 0,-4,0\nnook\n";
        let narrow = |half: f32| {
            let film = Film::compile(&format!("{set}mug at {},0\nmug at {half},0", -half)).unwrap();
            let mut stage = film.stage(0, Cache::default()).unwrap();
            let s = stage.scene(0).unwrap();
            let floor = s.items.iter().map(|i| i.shape.bounds().transformed(&i.xf[0]).hi.y).fold(f32::MAX, f32::min);
            let place = stage.survey().unwrap().lighting.place.unwrap();
            assert_eq!(floor > -1.0, place.narrow, "{half}: the floor is at {floor}");
            place.narrow
        };
        assert_eq!([30.0, 70.0, 90.0, 120.0].map(narrow), [false, false, false, true]);
    }

    #[test]
    fn a_sheet_on_the_floor_of_a_set_hides_it() {
        let s = first("set hall\n  box 900,4,900 round 0 at 0,-4,0\nhall\nsheet 200,200 linen");
        let tops: Vec<f32> = s.items.iter().map(|i| i.shape.bounds().transformed(&i.xf[0]).hi.y).collect();
        let [sheet, below] = tops[..] else { panic!("{tops:?}") };
        assert!(sheet.abs() < 1e-4 && below < -1e-3 && below > -0.01, "{tops:?}");
    }

    #[test]
    fn the_camera_shows_the_room_and_nothing_outside_of_it() {
        let set = "set cell\n  box 400,4,400 at 0,-4,0\n  box 400,4,400 at 0,260,0\n  box 4,260,400 at -202,0,0\n  box 4,260,400 at 202,0,0\n  box 400,260,4 at 0,0,-202\n  box 400,260,4 at 0,0,202\n  box 60,9,4 at 0,100,196\n";
        let shot = |line: &str| first(&format!("{set}cell\nbox 150,75,90\nshot 2s {line}"));
        // Too far back for a room of 4 m: it comes closer, and the wall and
        // what hangs on it are out of the picture.
        let s = shot("35mm on box wide level");
        let eye = s.camera.xf[0].o;
        assert!(eye.z > 202.0 && eye.z < 420.0, "{eye:?}");
        let there: Vec<_> = s.items.iter().filter(|i| !i.off_camera).map(|i| i.shape.bounds().transformed(&i.xf[0])).collect();
        assert!(there.iter().all(|b| b.lo.z < 190.0), "{there:?}");
        // Side walls stay, however close to the lens.
        assert_eq!(there.iter().filter(|b| b.size().x < 5.0).count(), 2);
        // Within the room nothing is changed.
        let eye = shot("35mm on box medium level").camera.xf[0].o;
        assert!(eye.z < 200.0 || eye.z > 202.0, "{eye:?}");
    }

    /// A mug on the ground between four walls: how many large things are real,
    /// and how many are baked and seen or unseen there.
    fn walls_around_a_mug(more: &str, camera: &str) -> [usize; 3] {
        let walls = "  box 600,4,600 at 0,-4,0\n  box 600,260,4 at 0,0,-302\n  box 600,260,4 at 0,0,302\n  box 4,260,600 at 302,0,0\n  box 4,260,600 at -302,0,0\n";
        let s = first(&format!("set court\n  sun 45 45\n{walls}{more}court\nmug\nshot 1s {camera} on mug"));
        let large = |i: &&em_scene::Item| i.shape.bounds().size().max_comp() > 200.0;
        let baked = |unseen: bool| match &s.env {
            Env::Backdrop(b) => b.scene.items.iter().filter(large).filter(|i| i.off_camera == unseen).count(),
            _ => 0,
        };
        [s.items.iter().filter(large).count(), baked(false), baked(true)]
    }

    /// A wall that is baked must not be baked as if it stood alone in the sun.
    #[test]
    fn what_stays_real_still_shades_the_rest() {
        let [real, baked, unseen] = walls_around_a_mug("", "24mm f8 at 200,150,200");
        assert!(real > 0 && baked > 0, "{real} real, {baked} baked");
        assert_eq!(unseen, real);
    }

    #[test]
    fn a_room_is_real_or_it_is_not() {
        let roof = "  box 600,4,600 at 0,260,0\n";
        assert_eq!(walls_around_a_mug(roof, "24mm f8 at 200,150,200"), [6, 0, 0]);
        // On a table, and close to a fast lens, all of them are far.
        let table = format!("{roof}  stand = box 60,75,60\n");
        assert_eq!(walls_around_a_mug(&table, "85mm f1.4 at 40,30,40"), [0, 6, 0]);
    }

    /// Stopped down, a lens shows the walls of a studio sharply, and they are
    /// real. The lamps between them must be real too, seen or not: from a picture
    /// behind the walls no light would come.
    #[test]
    fn the_lamps_of_a_room_are_on_this_side_of_its_walls() {
        let lamps = |stop: &str| {
            let s = first(&format!("studio\nball 3\nshot 1s 50mm f{stop} from 0,15,40 on ball"));
            let walls = s.items.iter().filter(|i| i.shape.bounds().size().max_comp() > 800.0).count();
            (walls, s.lights.len())
        };
        let ((far, _), (real, lit)) = (lamps("2.8"), lamps("16"));
        assert!(far == 0 && real > 4, "{far} walls at f/2.8, {real} at f/16");
        assert!(lit > 2, "{lit} lamps");
    }

    #[test]
    fn a_table_of_ones_own_replaces_that_of_the_room() {
        let floor = |s: &Scene| {
            let baked = if let Env::Backdrop(b) = &s.env { &b.scene.items[..] } else { &[] };
            s.items.iter().chain(baked).map(|i| i.shape.bounds().transformed(&i.xf[0]).lo.y).fold(f32::INFINITY, f32::min)
        };
        // The mug is at y = 0 either way: on the table, or on the floor.
        let drop = floor(&first("table walnut\n  mug")) - floor(&first("mug"));
        assert!((60.0..90.0).contains(&drop), "table height {drop}");
    }

    #[test]
    fn a_branch_in_the_way_of_the_light_stirs_and_is_not_seen() {
        let yard = "set yard\n  sun 40 90\n  stand = box 60,75,60\n  shade = box 9,1,7 at 70,130,0 turn 40*t\n";
        let film = Film::compile(&format!("{yard}yard\nmug\nshot 1s")).unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let mut branch = |frame: usize| {
            let s = stage.scene(frame).unwrap();
            let i = s.items.iter().find(|i| i.off_camera && !i.no_shadow).expect("a branch");
            // It stands around the table, whose top is the film's ground.
            assert!((i.xf[0].o.y - 55.0).abs() < 0.1 && i.xf[0].x != i.xf[1].x, "{:?}", i.xf);
            i.xf[0].x
        };
        assert_ne!(branch(0), branch(12));
    }

    #[test]
    fn nobody_has_worn_the_scenery() {
        let wall = |finish: &str| {
            let s = first(&format!("set here\n  box 400,10,400 oak {finish} at 0,-10,0\nhere\nmug"));
            let floor = s.items.iter().find(|i| i.shape.bounds().size().x > 300.0).expect("a floor");
            format!("{:?}", floor.materials)
        };
        assert_eq!(wall(""), wall("clean"));
        assert_ne!(wall(""), wall("worn"));
    }

    #[test]
    fn inside_finds_the_walls_without_building_an_index() {
        let film = Film::compile("room\nmug").unwrap();
        let mut cache = Cache::default();
        let mut b = crate::build::Builder::new(film.library(), &mut cache);
        let set = b.raise(&crate::ast::Cmd { head: "room".into(), args: vec![], body: vec![], bind: None }, crate::ast::Span::default(), &em_base::Aabb::EMPTY).unwrap();
        let got = set.inside();
        assert!(!set.walls().has_world(), "box walls need no ray index for six rays");
        let (walls, middle) = (set.walls(), em_base::v3(0.0, 40.0, 0.0));
        let way = |d| walls.cast(middle, d).unwrap_or(super::OPEN);
        let want = em_base::Aabb::new(middle - em_base::v3(way(-em_base::V3::X), way(-em_base::V3::Y), way(-em_base::V3::Z)), middle + em_base::v3(way(em_base::V3::X), way(em_base::V3::Y), way(em_base::V3::Z)));
        assert!((got.lo - want.lo).len() < 1e-3 && (got.hi - want.hi).len() < 1e-3, "{got:?} vs {want:?}");
    }

    #[test]
    fn no_room_where_none_belongs() {
        assert!(matches!(first("mug\nvoid").env, Env::Uniform(_)));
        assert!(matches!(first("mug\nsun 17:30").env, Env::Sky(_)));
        assert!(!matches!(first("box 900,700,900").env, Env::Backdrop(_)));
    }

    #[test]
    fn check_mode_keeps_room_survey_without_building_backdrop() {
        let film = Film::compile("mug\nshot 2s 85mm f2.8 on mug medium").unwrap();
        let full = film.stage(0, Cache::default()).unwrap().survey().unwrap();
        let mut cache = Cache::default();
        cache.check = true;
        let check = film.stage(0, cache).unwrap().survey().unwrap();
        assert!(matches!(full.scene.env, Env::Backdrop(_)));
        assert!(matches!(check.scene.env, Env::Sky(_)));
        assert_eq!(check.lighting.place.as_ref().map(|p| (&p.name, p.window, p.narrow)), full.lighting.place.as_ref().map(|p| (&p.name, p.window, p.narrow)));
        assert_eq!(check.sights.len(), full.sights.len());
    }
}
