//! Rigid bodies that fall, bounce, tumble and settle.
//!
//! Touching is found by testing points on one surface against the distance to
//! the other. The contacts of a short interval are then solved together with
//! motion in even shorter steps: each contact is a stiff, heavily damped
//! spring that remembers how hard it had to push before, which is what lets
//! stacks stand still ("soft step", E. Catto, Solver2D 2024).

use crate::bake::{Process, RATE};
use crate::form::Form;
use crate::grid::Grid;
use crate::quat::Quat;
use crate::sdf::distance;
use crate::swim::{Hold, Swimmer};
use crate::{Obstacle, GRAVITY};
use em_base::{par, Aabb, Xf, V3};
use em_geo::Mesh;
use std::sync::Arc;

/// Searches for contacts per tick, and steps of motion per search.
pub const LOOKS: usize = 8;
const STEPS: usize = 2;
const LOOK: f32 = 1.0 / (RATE * LOOKS as f32);
const DT: f32 = LOOK / STEPS as f32;
/// What gets no farther than this share of its radius, and this many cm, within
/// `DOZE` ticks lies still, even if it trembles: in a stack that was struck every
/// piece goes on finding its place.
const NEAR: (f32, f32) = (0.1, 0.15);
const DOZE: u32 = 18;
/// Speed (cm/s) from which something wakes what it touches.
const QUICK: f32 = 1.8;
/// A blow goes through a whole stack at once. Where it would carry something
/// farther than this share of its thickness before one looks again, what lies
/// behind has to be known, and awake, beforehand.
const SHOVE: f32 = 0.15;

/// Contact spring: undamped frequency in radians per second and damping
/// ratio. A body at rest sinks in by `GRAVITY / STIFF^2`, some 20 um.
const STIFF: f32 = 750.0;
const DAMP: f32 = 10.0;
/// Fastest speed (cm/s) at which bodies that overlap are pushed apart.
const PUSH_OUT: f32 = 60.0;
/// Slowest meeting (cm/s) from which something bounces: a little more than what
/// lies still picks up between two looks.
const LIVELY: f32 = 3.0 * GRAVITY * LOOK;
/// Rounds in which contacts hit at the same time agree on what each gives back.
const ROUNDS: usize = 6;
/// A blow has to get through all that lies between it and the ground at once, or
/// what is thin is pressed into its neighbour: contacts go on correcting each
/// other until none changes a speed (cm/s) by more than this, for so many
/// rounds at most.
const AGREED: f32 = 1.0;
const TALKS: usize = 60;
/// Slowest meeting (cm/s) that counts as a knock, and the time in which one
/// pair makes a single one, in seconds.
const FAINT: f32 = 4.0;
const ONCE: f32 = 0.012;

/// How a body begins.
#[derive(Clone)]
pub struct Start {
    pub form: Arc<Form>,
    /// Weight in g.
    pub mass: f32,
    pub at: Xf,
    /// Velocity in cm/s and spin in radians per second.
    pub speed: V3,
    pub spin: V3,
    /// Seconds before it is let go, and whether it is in the way until then.
    pub wait: f32,
    pub hidden: bool,
    pub touch: Touch,
}

/// How a body's surface behaves where it touches something.
#[derive(Copy, Clone, Debug)]
pub struct Touch {
    pub friction: f32,
    /// Share of the speed kept in a bounce.
    pub bounce: f32,
    /// Resistance to rolling, as a share of the load.
    pub roll: f32,
}

impl Default for Touch {
    fn default() -> Self {
        Touch { friction: 0.45, bounce: 0.25, roll: 0.035 }
    }
}

pub struct Body {
    form: Arc<Form>,
    touch: Touch,
    inv_mass: f32,
    x: V3,
    q: Quat,
    v: V3,
    w: V3,
    /// Ticks until it is let go; nothing meets a hidden body before that.
    wait: u32,
    hidden: bool,
    /// Where it has been for `calm` ticks now; asleep from `DOZE` on.
    spot: (V3, Quat),
    calm: u32,
    /// Speed (cm/s) that what strikes it, or strikes something it leans on, may
    /// give it before one looks again.
    blow: f32,
    /// The liquid it is in, if it is in one.
    held: Option<Hold>,
}

impl Body {
    /// As a liquid sees it, once it has been let go.
    pub fn swimmer(&self) -> Option<Swimmer<'_>> {
        let Body { ref form, x, q, v, w, .. } = *self;
        (self.wait == 0).then(|| Swimmer { form, mass: 1.0 / self.inv_mass, x, q, v, w })
    }
    pub fn asleep(&self) -> bool {
        self.calm >= DOZE || self.wait > 0
    }
    pub fn wake(&mut self) {
        self.calm = 0;
    }
    /// A liquid takes hold of it or lets it go. What has to move along with it
    /// from now on takes its share of the momentum.
    pub fn hold(&mut self, by: Option<Hold>) {
        let mass = |h: &Option<Hold>| 1.0 / self.inv_mass + h.map_or(0.0, |h| h.along);
        let share = mass(&self.held) / mass(&by);
        if let Some(h) = by.filter(|_| share < 1.0) {
            self.v = h.flow + (self.v - h.flow) * share;
        }
        self.held = by;
    }
    fn absent(&self) -> bool {
        self.hidden && self.wait > 0
    }
    /// Does it move enough to disturb what lies still? What only trembles does
    /// not, or the pieces of a stack would keep each other awake.
    fn quick(&self) -> bool {
        self.wait == 0 && self.calm < DOZE / 3 && self.v.len() + self.w.len() * self.form.radius > QUICK
    }
    fn world(&self, p: V3) -> V3 {
        self.x + self.q.turn(p)
    }
    fn local(&self, p: V3) -> V3 {
        self.q.back().turn(p - self.x)
    }
    /// Change of spin caused by a turning impulse.
    fn yields(&self, turn: V3) -> V3 {
        self.q.turn(self.form.inverse.vector(self.q.back().turn(turn))) * self.inv_mass
    }
    /// How readily the point at offset `r` gives way along `n`.
    fn softness(&self, r: V3, n: V3) -> f32 {
        if self.asleep() {
            return 0.0;
        }
        let c = r.cross(n);
        self.inv_mass + self.yields(c).dot(c)
    }
    fn kick(&mut self, r: V3, p: V3) {
        if !self.asleep() {
            self.v += p * self.inv_mass;
            self.w += self.yields(r.cross(p));
        }
    }
    fn speed_at(&self, r: V3) -> V3 {
        if self.asleep() { V3::ZERO } else { self.v + self.w.cross(r) }
    }
    /// How far ahead to look for contacts at a relative speed of `v`.
    fn margin(&self, v: f32) -> f32 {
        0.01 * self.form.radius + v.max(self.blow) * LOOK
    }
    /// Slow its spin as rolling on a circle of radius `r` under an impulse of
    /// `load` would.
    fn brake(&mut self, load: f32, r: f32) {
        let turning = self.form.inertia.vector(self.q.back().turn(self.w)).len() / self.inv_mass;
        if !self.asleep() {
            self.w *= 1.0 - (self.touch.roll * load * r / turning.max(1e-20)).min(1.0);
        }
    }
}

/// An obstacle that moves along a given path.
struct Mover {
    skin: Grid,
    path: Obstacle,
    now: Xf,
    /// Where it will be at the next look.
    next: Xf,
}

/// What a body touches: something of what stands still, the obstacle that
/// comes so many places after the first one that moves, or another body.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Other {
    Still,
    Mover(usize),
    Body(usize),
}

/// One body meeting something with a speed that can be heard.
#[derive(Copy, Clone, Debug)]
pub struct Knock {
    /// Seconds since the beginning.
    pub time: f32,
    pub place: V3,
    /// Direction out of what was hit.
    pub n: V3,
    pub body: usize,
    pub other: Other,
    /// Speed at which the two met in cm/s, and the mass behind it in g.
    pub speed: f32,
    pub mass: f32,
}

impl Knock {
    /// In erg.
    pub fn energy(&self) -> f32 {
        0.5 * self.mass * self.speed * self.speed
    }
}

/// Two surfaces touching, or about to. Levers and direction stay as they were
/// found until the next look, so that round things roll without wobbling.
struct Contact {
    a: usize,
    b: Other,
    /// The touching point in coordinates of `a`, to recognise it later.
    mark: V3,
    /// From the centres of `a` and `b` to the touching point.
    ra: V3,
    rb: V3,
    /// On what circles they roll there.
    rolls: [f32; 2],
    /// Unit direction out of `b`.
    n: V3,
    gap: f32,
    /// Velocity of an obstacle there.
    drift: V3,
    /// Impulses found so far, along `n` and across it, and the hardest push
    /// since it was found: the corner that lands first is free again before
    /// the look is over.
    push: f32,
    hold: V3,
    most: f32,
    /// Speed of separation when the contact was found.
    approach: f32,
}

pub struct Rigid {
    bodies: Vec<Body>,
    still: Grid,
    movers: Vec<Mover>,
    contacts: Vec<Contact>,
    /// Every impact so far, in the order they happened.
    knocks: Vec<Knock>,
    /// Seconds since the beginning.
    time: f32,
    floor: f32,
}

/// Nodes the lattice of the scene may have in a level plane.
const NODES: f32 = 4e5;

/// How thick a hollow thing is, on average; nothing for open surfaces.
fn wall(m: &Mesh, xf: &Xf) -> Option<f32> {
    let (volume, area) = m.measure(xf);
    let size = m.bounds().transformed(xf).size();
    (volume > 1e-3 * area * size.x.min(size.y).min(size.z)).then(|| 2.0 * volume / area)
}

impl Rigid {
    /// Bodies that move among `obstacles` within `room`; whatever leaves it
    /// is no longer supported by anything.
    pub fn new(obstacles: &[Obstacle], starts: Vec<Start>, room: Aabb) -> Rigid {
        let smallest = starts.iter().map(|s| s.form.radius).fold(f32::INFINITY, f32::min);
        let parts: Vec<(&Mesh, Xf)> =
            obstacles.iter().filter(|o| !o.moves()).map(|o| (&o.shape.mesh, o.path[0])).collect();
        let size = room.size();
        let h = (smallest / 6.0).max(size.max_comp() / 1500.0);
        // What is thinner than the lattice is not there for it, and apples
        // would fall through the wall of their bowl.
        let wall = parts.iter().filter_map(|(m, xf)| wall(m, xf)).fold(f32::INFINITY, f32::min);
        let fine = h.min(0.7 * wall).max((size.x * size.z / NODES).sqrt()).min(h);
        let still = distance(&parts, room, fine, h * 4.0);
        let movers = obstacles.iter().filter(|o| o.moves()).map(|o| {
            let b = o.shape.bounds();
            let h = (b.size().max_comp() / 60.0).max(h * 0.5);
            let pad = V3::splat(3.0 * h);
            let skin = distance(&[(&o.shape.mesh, Xf::ID)], Aabb::new(b.lo - pad, b.hi + pad), h, h * 8.0);
            Mover { skin, path: o.clone(), now: o.path[0], next: o.path[0] }
        });
        let movers = movers.collect();
        let place = |s: &Start| (s.at.point(s.form.center), Quat::of(&s.at));
        let bodies = starts.into_iter().map(|s| Body {
            inv_mass: 1.0 / s.mass.max(1e-6),
            x: place(&s).0,
            q: place(&s).1,
            spot: place(&s),
            v: s.speed,
            w: s.spin,
            wait: (s.wait * RATE).round().max(0.0) as u32,
            hidden: s.hidden,
            touch: s.touch,
            calm: 0,
            blow: 0.0,
            held: None,
            form: s.form,
        });
        let floor = room.lo.y - 100.0;
        let mut all = Rigid { bodies: bodies.collect(), still, movers, contacts: vec![], knocks: vec![], time: 0.0, floor };
        // What stands when it all begins goes on standing until it is hit; it
        // would else shift a little as it finds its place.
        let stands: Vec<usize> = (0..all.bodies.len()).filter(|&i| all.stands(i)).collect();
        stands.into_iter().for_each(|i| all.bodies[i].calm = DOZE);
        all
    }

    /// Whether a body is at rest on others or on what stands still, with its
    /// weight between the places that carry it. What begins inside of something
    /// is not: it has to get out first.
    fn stands(&self, i: usize) -> bool {
        let b = &self.bodies[i];
        if b.wait > 0 || b.v != V3::ZERO || b.w != V3::ZERO {
            return false;
        }
        let others = (0..self.bodies.len()).filter(|&j| j != i && !self.bodies[j].absent());
        let touching: Vec<Contact> = others.flat_map(|j| self.between((i, j))).chain(self.surroundings(i)).collect();
        let slack = 0.03 * b.form.radius;
        if touching.iter().any(|c| c.gap < -slack) {
            return false;
        }
        let feet: Vec<V3> = touching.iter().filter(|c| c.n.y > 0.5).map(|c| c.ra).collect();
        let held = |k: usize| {
            let a = k as f32 / 16.0 * std::f32::consts::TAU;
            feet.iter().any(|f| f.x * a.cos() + f.z * a.sin() > -slack)
        };
        (0..16).all(held)
    }

    /// Every impact up to now, in the order they happened.
    pub fn knocks(&self) -> &[Knock] {
        &self.knocks
    }

    /// Nothing moves any more and nothing is about to.
    pub fn settled(&self) -> bool {
        self.bodies.iter().all(|b| b.wait == 0 && b.calm >= DOZE)
    }

    /// Go on until everything lies still, for at most `limit` seconds.
    pub fn settle(&mut self, limit: f32) {
        while self.time < limit && !self.settled() {
            self.tick();
        }
    }

    /// Transform of the mesh of body `i` for a remembered state.
    pub fn pose(&self, i: usize, (x, q): (V3, Quat)) -> Xf {
        let m = q.matrix();
        Xf { o: x - m.vector(self.bodies[i].form.center), ..m }
    }

    /// Find all contacts anew. Each of the old ones hands its load to the
    /// nearest new one: what a body weighs on does not change that quickly.
    fn look(&mut self, pairs: &mut Vec<(usize, usize)>) {
        for m in &mut self.movers {
            (m.now, m.next) = (m.path.at(self.time), m.path.at(self.time + LOOK));
        }
        self.bodies.iter_mut().for_each(|b| b.blow = 0.0);
        let awake: Vec<usize> = (0..self.bodies.len()).filter(|&i| !self.bodies[i].asleep()).collect();
        let mut new = self.contacts_of(&awake, pairs);
        loop {
            let struck = self.pass_on(&new);
            if struck.is_empty() {
                break;
            }
            // They may get to what was out of reach.
            *pairs = self.pairs();
            let is = |i: usize| struck.binary_search(&i).is_ok();
            new.retain(|c| !is(c.a) && !matches!(c.b, Other::Body(j) if is(j)));
            let near: Vec<_> = pairs.iter().copied().filter(|&(i, j)| is(i) || is(j)).collect();
            new.extend(self.contacts_of(&struck, &near));
        }
        new.sort_by_key(|c| (c.a, c.b));
        for same in new.chunk_by_mut(|x, y| (x.a, x.b) == (y.a, y.b)) {
            let pair = (same[0].a, same[0].b);
            let from = self.contacts.partition_point(|o| (o.a, o.b) < pair);
            for o in self.contacts[from..].iter().take_while(|o| (o.a, o.b) == pair) {
                let alike = same.iter_mut().filter(|c| c.n.dot(o.n) > 0.7);
                let near = |c: &&mut Contact| (c.mark - o.mark).len2();
                if let Some(c) = alike.min_by(|x, y| near(x).total_cmp(&near(y))) {
                    c.push += o.push;
                    c.hold += o.hold - c.n * o.hold.dot(c.n);
                }
            }
        }
        self.contacts = new;
    }

    /// Contacts of some bodies with what surrounds them, and of some pairs.
    fn contacts_of(&self, some: &[usize], pairs: &[(usize, usize)]) -> Vec<Contact> {
        // Work is dealt out in lots; a thread is not worth starting for less.
        const LOT: usize = 24;
        let n = some.len() + pairs.len();
        let found = |i: usize| match some.get(i) {
            Some(&b) => self.surroundings(b),
            None => self.between(pairs[i - some.len()]),
        };
        let lots = par::map(n.div_ceil(LOT), |l| (l * LOT..((l + 1) * LOT).min(n)).flat_map(found).collect::<Vec<_>>());
        lots.into_iter().flatten().collect()
    }

    /// Let everything know of the blows that will reach it. That wakes it, and
    /// so does the touch of something quick. Gives the numbers of those that
    /// did not know or were asleep, in order.
    fn pass_on(&mut self, contacts: &[Contact]) -> Vec<usize> {
        let mut struck = vec![];
        for c in contacts {
            let Other::Body(b) = c.b else { continue };
            let blow = (-c.approach).max(self.bodies[c.a].blow).max(self.bodies[b].blow);
            for (i, by) in [(c.a, b), (b, c.a)] {
                let touched = self.bodies[i].asleep() && self.bodies[by].quick();
                let it = &mut self.bodies[i];
                let shoved = blow * LOOK > SHOVE * it.form.thin && blow > 1.01 * it.blow;
                if it.wait == 0 && (touched || shoved) {
                    it.blow = if shoved { blow } else { it.blow };
                    it.wake();
                    struck.push(i);
                }
            }
        }
        struck.sort_unstable();
        struck.dedup();
        struck
    }

    fn surroundings(&self, i: usize) -> Vec<Contact> {
        let b = &self.bodies[i];
        let mut out = vec![];
        let margin = b.margin(b.v.len()).min(0.75 * self.still.far);
        if self.still.sample(b.x).0 < b.form.radius + margin {
            let hits = entering(b, &self.still, margin, &|p| p, &|n| n);
            out.extend(manifold(hits).iter().map(|h| self.contact(i, Other::Still, h)));
        }
        for (k, m) in self.movers.iter().enumerate() {
            let inv = m.now.inverse();
            let margin = b.margin((b.v - (m.next.o - m.now.o) / LOOK).len()).min(0.75 * m.skin.far);
            if m.skin.sample(inv.point(b.x)).0 < b.form.radius + margin {
                let hits = entering(b, &m.skin, margin, &|p| inv.point(p), &|n| m.now.vector(n));
                out.extend(manifold(hits).iter().map(|h| self.contact(i, Other::Mover(k), h)));
            }
        }
        out
    }

    fn between(&self, (i, j): (usize, usize)) -> Vec<Contact> {
        let (a, b) = (&self.bodies[i], &self.bodies[j]);
        let margin = a.margin((a.v - b.v).len().max(b.blow));
        let reach = a.form.radius + b.form.radius + margin;
        if (a.asleep() && b.asleep()) || (a.x - b.x).len2() > reach * reach {
            return vec![];
        }
        let mut hits = entering(a, &b.form.skin, margin, &|p| b.local(p), &|n| b.q.turn(n));
        let back = entering(b, &a.form.skin, margin, &|p| a.local(p), &|n| a.q.turn(n));
        hits.extend(back.into_iter().map(|h| Hit { p: h.p - h.n * h.gap, n: -h.n, ..h }));
        manifold(hits).iter().map(|h| self.contact(i, Other::Body(j), h)).collect()
    }

    fn contact(&self, a: usize, b: Other, h: &Hit) -> Contact {
        let q = h.p - h.n * h.gap;
        let (rb, drift) = match b {
            Other::Still => (V3::ZERO, V3::ZERO),
            Other::Mover(k) => {
                let m = &self.movers[k];
                (V3::ZERO, (m.next.point(m.now.inverse().point(q)) - q) / LOOK)
            }
            Other::Body(j) => (q - self.bodies[j].x, V3::ZERO),
        };
        let (mark, ra) = (self.bodies[a].local(h.p), h.p - self.bodies[a].x);
        let other = if let Other::Body(j) = b { self.bodies[j].form.rolls(self.bodies[j].local(q)) } else { 0.0 };
        let rolls = [self.bodies[a].form.rolls(mark), other];
        let c = Contact { a, b, mark, ra, rb, rolls, n: h.n, gap: h.gap, drift, push: 0.0, hold: V3::ZERO, most: 0.0, approach: 0.0 };
        Contact { approach: self.slip(&c).dot(h.n), ..c }
    }

    fn step(&mut self) {
        let mut contacts = std::mem::take(&mut self.contacts);
        self.time += DT;
        for b in self.bodies.iter_mut().filter(|b| !b.asleep()) {
            b.v.y -= GRAVITY * DT;
            // A spinning body turns about a changing axis unless it is round.
            let l = b.q.back().turn(b.w);
            let gyro = l.cross(b.form.inertia.vector(l));
            b.w = b.w - b.q.turn(b.form.inverse.vector(gyro)) * DT;
            if let Some((h, s)) = b.held.zip(b.swimmer()) {
                let turning = (b.form.inertia.x.x + b.form.inertia.y.y + b.form.inertia.z.z) / 3.0;
                (b.v, b.w) = h.act(&s, turning * s.mass, DT);
            }
        }
        contacts.iter().for_each(|c| self.act(c, c.n * c.push + c.hold));
        self.settle_on(&mut contacts, true);
        for b in self.bodies.iter_mut().filter(|b| !b.asleep()) {
            b.x += b.v * DT;
            b.q = b.q.nudged(b.w * DT);
        }
        contacts.iter_mut().for_each(|c| c.gap += self.slip(c).dot(c.n) * DT);
        // Once more without the springs, which would leave speed behind.
        self.settle_on(&mut contacts, false);
        for c in &contacts {
            self.bodies[c.a].brake(c.push, c.rolls[0]);
            if let Other::Body(j) = c.b {
                self.bodies[j].brake(c.push, c.rolls[1]);
            }
        }
        self.contacts = contacts;
    }

    /// Find the impulses with which all contacts are content.
    fn settle_on(&mut self, contacts: &mut [Contact], spring: bool) {
        for round in 0..TALKS {
            let mut most = 0.0f32;
            let mut correct = |c: &mut Contact| most = most.max(self.press(c, spring));
            // From the top down and from the ground up in turn.
            match round % 2 {
                0 => contacts.iter_mut().for_each(&mut correct),
                _ => contacts.iter_mut().rev().for_each(&mut correct),
            }
            if most < AGREED {
                break;
            }
        }
    }

    /// Velocity of the first body relative to the second where they touch.
    fn slip(&self, c: &Contact) -> V3 {
        let other = match c.b {
            Other::Body(j) => self.bodies[j].speed_at(c.rb),
            _ => c.drift,
        };
        self.bodies[c.a].speed_at(c.ra) - other
    }

    /// Apply impulse `p` to the first body and its opposite to the second.
    fn act(&mut self, c: &Contact, p: V3) {
        self.bodies[c.a].kick(c.ra, p);
        if let Other::Body(j) = c.b {
            self.bodies[j].kick(c.rb, -p);
        }
    }

    /// A property of the two surfaces together.
    fn both(&self, c: &Contact, f: impl Fn(&Touch) -> f32) -> f32 {
        let a = f(&self.bodies[c.a].touch);
        match c.b {
            Other::Body(j) => 0.5 * (a + f(&self.bodies[j].touch)),
            _ => a,
        }
    }

    /// How readily the two give way to each other along `n`.
    fn softness(&self, c: &Contact, n: V3) -> f32 {
        let other = match c.b {
            Other::Body(j) => self.bodies[j].softness(c.rb, n),
            _ => 0.0,
        };
        (self.bodies[c.a].softness(c.ra, n) + other).max(1e-20)
    }

    /// Friction against sliding, as much as `load` allows.
    fn rub(&mut self, c: &mut Contact, load: f32) {
        let v = self.slip(c);
        let across = v - c.n * v.dot(c.n);
        let l = across.len();
        if l > 1e-6 {
            let want = c.hold - across / self.softness(c, across / l);
            let hold = want * (self.both(c, |t| t.friction) * load / want.len().max(1e-20)).min(1.0);
            self.act(c, hold - c.hold);
            c.hold = hold;
        }
    }

    /// Correct the impulses of one contact: friction, then the push that keeps
    /// the bodies apart. Gives the speed that this changed.
    fn press(&mut self, c: &mut Contact, spring: bool) -> f32 {
        self.rub(c, c.push);
        let (a1, w) = (2.0 * DAMP + DT * STIFF, DT * STIFF);
        let (bias, scale, leak) = if c.gap > 0.0 {
            // Not there yet: take away only the speed that would overshoot.
            (c.gap / DT, 1.0, 0.0)
        } else if spring {
            ((c.gap * STIFF / a1).max(-PUSH_OUT), w * a1 / (1.0 + w * a1), 1.0 / (1.0 + w * a1))
        } else {
            (0.0, 1.0, 0.0)
        };
        let soft = self.softness(c, c.n);
        let change = -(self.slip(c).dot(c.n) + bias) * scale / soft - leak * c.push;
        let push = (c.push + change).max(0.0);
        let more = push - c.push;
        self.act(c, c.n * more);
        c.push = push;
        c.most = c.most.max(push);
        more.abs() * soft
    }

    /// Remember the impacts among the contacts.
    fn listen(&mut self) {
        let contacts = std::mem::take(&mut self.contacts);
        for c in contacts.iter().filter(|c| c.most > 0.0 && c.approach < -FAINT) {
            let place = self.bodies[c.a].x + c.ra;
            let mass = 1.0 / self.softness(c, c.n);
            let new = Knock { time: self.time, place, n: c.n, body: c.a, other: c.b, speed: -c.approach, mass };
            // A flat side lands on several points at once.
            let mut recent = self.knocks.iter_mut().rev().take_while(|k| new.time - k.time < ONCE);
            match recent.find(|k| (k.body, k.other) == (new.body, new.other)) {
                Some(k) if new.energy() > k.energy() => *k = Knock { time: k.time, ..new },
                Some(_) => {}
                None => self.knocks.push(new),
            }
        }
        self.contacts = contacts;
    }

    /// Give back a share of the speed of every impact, and rub while doing so.
    /// Where a flat side lands, all its corners take part.
    fn rebound(&mut self) {
        let mut contacts = std::mem::take(&mut self.contacts);
        let mut hit: Vec<(&mut Contact, f32, f32)> =
            contacts.iter_mut().filter(|c| c.most > 0.0 && c.approach < -LIVELY).map(|c| (c, 0.0, 0.0)).collect();
        for (c, speed, _) in &mut hit {
            *speed = -self.both(c, |t| t.bounce) * c.approach;
        }
        for _ in 0..ROUNDS {
            for (c, speed, given) in &mut hit {
                let more = (*speed - self.slip(c).dot(c.n)) / self.softness(c, c.n);
                let all = (*given + more).max(0.0);
                self.act(c, c.n * (all - *given));
                *given = all;
                self.rub(c, c.most + all);
            }
        }
        // They part, and carry no load into the next look.
        hit.into_iter().for_each(|(c, ..)| (c.push, c.hold) = (0.0, V3::ZERO));
        self.contacts = contacts;
    }

    /// Wake what lies on or next to an obstacle that is about to move.
    fn rouse(&mut self) {
        for m in &self.movers {
            let (now, next) = (m.path.at(self.time), m.path.at(self.time + 1.0 / RATE));
            if now == next {
                continue;
            }
            let inv = now.inverse();
            for b in self.bodies.iter_mut().filter(|b| b.asleep()) {
                if m.skin.sample(inv.point(b.x)).0 < b.form.radius + m.skin.h {
                    b.wake();
                }
            }
        }
    }

    /// Pairs close enough to meet during the coming tick.
    fn pairs(&self) -> Vec<(usize, usize)> {
        let mut order: Vec<usize> = (0..self.bodies.len()).filter(|&i| !self.bodies[i].absent()).collect();
        let r = |b: &Body| b.form.radius * 1.05 + if b.asleep() { 0.0 } else { 1.5 * b.v.len().max(b.blow) / RATE };
        let low = |i: usize| self.bodies[i].x.x - r(&self.bodies[i]);
        order.sort_by(|&a, &b| low(a).total_cmp(&low(b)).then(a.cmp(&b)));
        let mut out = vec![];
        for (k, &i) in order.iter().enumerate() {
            let a = &self.bodies[i];
            for &j in &order[k + 1..] {
                if low(j) > a.x.x + r(a) {
                    break;
                }
                let b = &self.bodies[j];
                let l = r(a) + r(b);
                if !(a.asleep() && b.asleep()) && (a.x - b.x).len2() < l * l {
                    out.push((i.min(j), i.max(j)));
                }
            }
        }
        out.sort_unstable();
        out
    }
}

/// A point of one surface found inside or just outside another.
#[derive(Copy, Clone)]
struct Hit {
    p: V3,
    /// Direction out of the other surface, and distance to it along that.
    n: V3,
    gap: f32,
}

/// Points of `b` closer to a surface than `margin`. `into` and `out` convert
/// points to, and directions from, the surface's own coordinates.
fn entering(b: &Body, skin: &Grid, margin: f32, into: &impl Fn(V3) -> V3, out: &impl Fn(V3) -> V3) -> Vec<Hit> {
    let f = &b.form;
    // Between two sample points a round body bulges out by about this much.
    let bulge = f.spacing * f.spacing / (4.0 * f.radius);
    let look = |p: V3| {
        let w = b.world(p);
        let (gap, g) = skin.sample(into(w));
        (g != V3::ZERO).then(|| Hit { p: w, n: out(g).norm(), gap })
    };
    let mut hits: Vec<Hit> = vec![];
    for &p in &f.points {
        let Some(mut best) = look(p).filter(|h| h.gap < margin + bulge) else { continue };
        // Where the body is smooth, slide to the point that faces the surface
        // squarely; corners and edges are sample points already.
        let (mut at, mut stride) = (p, f.radius);
        for _ in 0..4 {
            let to = -b.q.back().turn(best.n);
            let m = f.skin.smooth(at).1.norm();
            let side = (to - m * m.dot(to)) * stride;
            if m.dot(to) < 0.93 || side.len() < 0.002 * f.spacing {
                break;
            }
            let q = at + side * (f.spacing / side.len().max(f.spacing));
            let (e, m) = f.skin.smooth(q);
            let q = q - m.norm() * e;
            // From a thin body a long step can lead to where its skin is not
            // known, and no way back from there.
            let on = || f.skin.smooth(q).0.abs() < 0.1 * f.skin.h;
            // Not strictly lower, or points would lag behind a rolling body.
            match look(q).filter(|h| h.gap < best.gap + 0.003 * f.spacing && on()) {
                Some(h) => (best, at) = (h, q),
                None => stride *= 0.4,
            }
        }
        // Most points of a round body end up in the same place.
        let same = |h: &&mut Hit| (h.p - best.p).len2() < 0.1 * f.spacing * f.spacing;
        match hits.iter_mut().find(same) {
            Some(h) if best.gap < h.gap => *h = best,
            None if best.gap < margin => hits.push(best),
            _ => {}
        }
    }
    hits
}

/// Boil many hits down to the few that carry the load: hits that push the
/// same way share one direction, and of each such group those remain that lie
/// far out and deep. Near edges the direction found is unreliable, so the
/// group goes with the one most of its hits agree on.
fn manifold(mut hits: Vec<Hit>) -> Vec<Hit> {
    hits.sort_by(|a, b| a.gap.total_cmp(&b.gap));
    let mut groups: Vec<Vec<Hit>> = vec![];
    for h in hits {
        match groups.iter_mut().find(|g| g[0].n.dot(h.n) > 0.5) {
            Some(g) => g.push(h),
            None => groups.push(vec![h]),
        }
    }
    let mut out = vec![];
    for g in groups {
        let agree = |h: &Hit| g.iter().filter(|o| o.n.dot(h.n) > 0.98).fold(V3::ZERO, |s, o| s + o.n);
        let n = g.iter().map(agree).max_by(|a, b| a.len2().total_cmp(&b.len2())).unwrap_or(V3::Y).norm();
        let (u, v) = n.basis();
        let mut pick = vec![];
        for d in [u + v, u - v, -u - v, v - u] {
            let worth = |i: usize| g[i].p.dot(d) - 30.0 * g[i].gap;
            let best = (0..g.len()).max_by(|&a, &b| worth(a).total_cmp(&worth(b))).unwrap_or(0);
            if !pick.contains(&best) {
                pick.push(best);
            }
        }
        out.extend(pick.into_iter().map(|i| Hit { n, ..g[i] }));
    }
    out
}

impl Rigid {
    pub fn poses(&self) -> Vec<(V3, Quat)> {
        self.bodies.iter().map(|b| (b.x, b.q)).collect()
    }

    pub fn form(&self, i: usize) -> &Form {
        &self.bodies[i].form
    }

    /// One tick. Before every one of its `LOOKS`, given with its number,
    /// whatever else acts on the bodies has its say.
    pub fn advance(&mut self, mut among: impl FnMut(usize, &mut [Body])) {
        let mut pairs = self.pairs();
        self.rouse();
        for k in 0..LOOKS {
            among(k, &mut self.bodies);
            self.look(&mut pairs);
            (0..STEPS).for_each(|_| self.step());
            self.listen();
            self.rebound();
        }
        for b in &mut self.bodies {
            b.wait = b.wait.saturating_sub(1);
            let (x, q) = b.spot;
            let gone = (b.x - x).len().max(b.q.since(q).len() * b.form.radius);
            if b.wait > 0 || gone > (NEAR.0 * b.form.radius).min(NEAR.1) {
                (b.spot, b.calm) = ((b.x, b.q), 0);
            } else {
                b.calm += 1;
            }
            if b.calm >= DOZE {
                (b.v, b.w) = (V3::ZERO, V3::ZERO);
            }
            if b.x.y < self.floor {
                b.calm = u32::MAX / 2;
            }
        }
    }
}

impl Process for Rigid {
    type State = Vec<(V3, Quat)>;

    fn state(&self) -> Self::State {
        self.poses()
    }

    fn tick(&mut self) {
        self.advance(|_, _| {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bake;
    use em_base::v3;
    use em_geo::{shapes, Shape};

    fn floor() -> Obstacle {
        Obstacle::still(Arc::new(Shape::new(shapes::plane(200.0, 200.0))), Xf::ID)
    }
    fn room() -> Aabb {
        Aabb::new(v3(-60.0, -5.0, -60.0), v3(60.0, 60.0, 60.0))
    }
    fn start(form: &Arc<Form>, at: Xf) -> Start {
        let touch = Touch::default();
        Start { form: form.clone(), mass: form.volume, at, speed: V3::ZERO, spin: V3::ZERO, wait: 0.0, hidden: false, touch }
    }

    #[test]
    fn a_ball_falls_like_one_bounces_and_comes_to_rest() {
        let form = Arc::new(Form::new(&shapes::sphere(2.0, 48)));
        let touch = Touch { bounce: 0.5, ..Touch::default() };
        let s = Start { touch, ..start(&form, Xf::translate(v3(0.0, 22.0, 0.0))) };
        let mut b = Bake::new(Rigid::new(&[floor()], vec![s], room()));
        let y = |b: &mut Bake<Rigid>, t: f32| b.at(t).0[0].0.y;
        assert!((y(&mut b, 0.15) - (22.0 - 0.5 * GRAVITY * 0.15 * 0.15)).abs() < 0.2);
        // Falls 20 cm in 0.202 s, then rises to about a quarter of that.
        let top = (13..40).map(|k| y(&mut b, k as f32 / 60.0)).fold(0.0, f32::max) - 2.0;
        assert!((top - 5.0).abs() < 1.0, "bounced to {top}");
        assert!((y(&mut b, 4.0) - 2.0).abs() < 0.02, "rests at {}", y(&mut b, 4.0));
        assert!(b.process().settled());
    }

    /// Energy per gram of the first body in cm^2/s^2, counted from the floor.
    fn energy(r: &Rigid) -> f32 {
        let b = &r.bodies[0];
        let l = b.q.back().turn(b.w);
        0.5 * b.v.len2() + 0.5 * l.dot(b.form.inertia.vector(l)) + GRAVITY * b.x.y
    }

    #[test]
    fn a_die_that_loses_nothing_goes_on_forever() {
        let cube = Arc::new(Form::new(&shapes::rounded_box(v3(1.6, 1.6, 1.6), 0.07, 2)));
        let touch = Touch { friction: 0.0, bounce: 1.0, roll: 0.0 };
        for k in 0..4 {
            let at = Xf::translate(v3(0.0, 16.0, 0.0)) * Xf::rotate(v3(0.6, 0.0, 0.8), 0.4 * k as f32);
            let s = Start { touch, speed: v3(20.0, 0.0, 0.0), spin: v3(3.0, 5.0, 9.0), ..start(&cube, at) };
            let mut r = Rigid::new(&[floor()], vec![s], room());
            let first = energy(&r);
            for t in 0..120 {
                r.tick();
                assert!((0.88..1.03).contains(&(energy(&r) / first)), "{k}: {} left at tick {t}", energy(&r) / first);
            }
        }
    }

    #[test]
    fn a_pushed_ball_rolls_without_slipping() {
        let form = Arc::new(Form::new(&shapes::sphere(2.0, 48)));
        let touch = Touch { roll: 0.0, ..Touch::default() };
        let s = Start { speed: v3(40.0, 0.0, 0.0), touch, ..start(&form, Xf::translate(v3(-20.0, 2.0, 0.0))) };
        let mut b = Bake::new(Rigid::new(&[floor()], vec![s], room()));
        let (p, q, _) = b.at(0.5);
        let v = (q[0].0 - p[0].0).x * RATE;
        let w = q[0].1.since(p[0].1).z * RATE;
        // Sliding turns into rolling at five sevenths of the speed.
        assert!((v - 40.0 * 5.0 / 7.0).abs() < 2.0, "{v}");
        assert!((w * 2.0 + v).abs() < 1.5, "spin {w} at {v}");
        let high = (0..60).map(|k| b.at(k as f32 / 60.0).0[0].0.y).fold(0.0, f32::max);
        assert!(high < 2.03, "hops to {high}");
    }

    #[test]
    fn every_bounce_is_one_knock_at_its_time_and_speed() {
        let form = Arc::new(Form::new(&shapes::sphere(2.0, 48)));
        let touch = Touch { bounce: 0.5, ..Touch::default() };
        let s = Start { mass: 90.0, touch, ..start(&form, Xf::translate(v3(3.0, 22.0, 0.0))) };
        let mut b = Bake::new(Rigid::new(&[floor()], vec![s], room()));
        b.run(4.0);
        let k = b.process().knocks();
        // Down in 0.202 s at 198 cm/s, up and down again in as much time at
        // half the speed, and so on.
        for (k, (time, speed)) in k.iter().zip([(0.202, 198.0), (0.404, 99.0), (0.505, 49.5)]) {
            assert!((k.time - time).abs() < 0.012 && (k.speed / speed - 1.0).abs() < 0.08, "{k:?}, not at {time} with {speed}");
            assert!((k.mass - 90.0).abs() < 1.0 && (k.place - v3(3.0, 0.0, 0.0)).len() < 0.2 && k.n.y > 0.99);
            assert_eq!((k.body, k.other), (0, Other::Still));
        }
        assert!(k.len() < 12, "goes on rattling: {} knocks", k.len());
    }

    #[test]
    fn the_heavier_one_goes_on_and_the_lighter_one_flies() {
        let form = Arc::new(Form::new(&shapes::sphere(2.0, 48)));
        let speeds = |mass: f32| {
            let one = Start { mass, speed: v3(60.0, 0.0, 0.0), ..start(&form, Xf::translate(v3(-6.0, 2.0, 0.0))) };
            let mut b = Bake::new(Rigid::new(&[floor()], vec![one, start(&form, Xf::translate(v3(0.0, 2.0, 0.0)))], room()));
            let (p, q, _) = b.at(0.12);
            [0, 1].map(|i| (q[i].0 - p[i].0).x * RATE)
        };
        let ([heavy, hit], [light, _]) = (speeds(form.volume * 10.0), speeds(form.volume * 0.1));
        assert!(heavy > 28.0 && hit > heavy, "{heavy} {hit}");
        assert!(light < 5.0, "a light ball is stopped: {light}");
    }

    #[test]
    fn what_lies_on_a_board_goes_with_it_and_falls_when_it_is_gone() {
        let form = Arc::new(Form::new(&shapes::sphere(1.0, 32)));
        // The board lies still for two seconds, goes sideways for one at
        // 10 cm/s and is then pulled down.
        let at = |k: usize| {
            let t = k as f32 / RATE;
            Xf::translate(v3(10.0 * (t - 2.0).clamp(0.0, 1.0), 20.0 - 900.0 * (t - 3.0).max(0.0), 0.0))
        };
        let board = Obstacle { shape: Arc::new(Shape::new(shapes::rounded_box(v3(20.0, 1.0, 10.0), 0.1, 2))), path: (0..240).map(at).collect(), soaks: 0.0 };
        let touch = Touch { roll: 0.2, ..Touch::default() };
        let one = Start { touch, ..start(&form, Xf::translate(v3(0.0, 22.05, 0.0))) };
        let mut b = Bake::new(Rigid::new(&[floor(), board], vec![one], room()));
        let p = b.at(1.9).0[0].0;
        assert!((p - v3(0.0, 22.0, 0.0)).len() < 0.05, "{p:?}");
        let p = b.at(2.95).0[0].0;
        assert!(p.x > 1.0 && p.x < 10.0 && (p.y - 22.0).abs() < 0.05, "{p:?}");
        assert!((b.at(6.0).0[0].0.y - 1.0).abs() < 0.05);
    }

    #[test]
    fn a_row_of_dominoes_falls_as_fast_as_real_ones() {
        // Measured by Larham (arXiv 0803.2898) and by Stronge and Shu (1988):
        // 1.4 to 1.5 times the root of g and their height for a gap of .4 of
        // that; McLachlan and others (1983) found 1.17.
        let (tall, thick, pitch) = (4.8f32, 0.8f32, 0.8 + 0.4 * 4.8);
        let form = Arc::new(Form::new(&shapes::rounded_box(v3(thick, tall, 2.4), 0.04, 2)));
        let touch = Touch { friction: 0.2, ..Touch::default() };
        // The first one leans over its edge, beyond where it would stay.
        let edge = v3(0.5 * thick, 0.0, 0.0);
        let lean = Xf::translate(edge) * Xf::rotate(V3::Z, -0.23) * Xf::translate(-edge);
        let place = |k: usize| if k == 0 { lean } else { Xf::translate(v3(k as f32 * pitch, 0.0, 0.0)) };
        let row = (0..14).map(|k| Start { mass: 6.5, touch, ..start(&form, place(k)) }).collect();
        let room = Aabb::new(v3(-6.0, -2.0, -6.0), v3(14.0 * pitch + 8.0, 10.0, 6.0));
        let mut r = Rigid::new(&[floor()], row, room);
        // When each has leaned over by ten degrees.
        let mut when = [0.0f32; 14];
        for _ in 0..60 {
            r.tick();
            for (when, b) in when.iter_mut().zip(&r.bodies).filter(|w| *w.0 == 0.0) {
                *when = if b.q.turn(V3::Y).y < 0.985 { r.time } else { 0.0 };
            }
        }
        let speed = 7.0 * pitch / (when[12] - when[5]) / (GRAVITY * tall).sqrt();
        assert!(when[12] > 0.0 && speed > 1.15 && speed < 1.55, "{speed}: {when:.2?}");
    }

    #[test]
    fn a_stack_stands_and_a_heap_does_not_sink_in() {
        let cube = Arc::new(Form::new(&shapes::rounded_box(v3(2.0, 2.0, 2.0), 0.05, 2)));
        let up = |i: usize| Xf::translate(v3(0.06 * (i % 2) as f32, 2.02 * i as f32, 0.0));
        let stack = (0..5).map(|i| start(&cube, up(i))).collect();
        let mut b = Bake::new(Rigid::new(&[floor()], stack, room()));
        b.at(2.5);
        assert!(b.process().settled());
        let top = b.at(2.5).0[4].0;
        assert!((top.y - 9.0).abs() < 0.1 && top.x.abs() < 0.3, "{top:?}");

        let ball = Arc::new(Form::new(&shapes::sphere(1.0, 32)));
        let heap = (0..14).map(|i| {
            let a = i as f32 * 2.4;
            Start { wait: 0.05 * i as f32, ..start(&ball, Xf::translate(v3(a.cos(), 6.0 + (i % 3) as f32 * 2.2, a.sin()))) }
        });
        let mut b = Bake::new(Rigid::new(&[floor()], heap.collect(), room()));
        let end: Vec<V3> = b.at(4.0).0.iter().map(|s| s.0).collect();
        for i in 0..14 {
            assert!(end[i].y > 0.97, "ball {i} sank to {}", end[i].y);
            for j in 0..i {
                assert!((end[i] - end[j]).len() > 1.95, "{i} and {j}: {}", (end[i] - end[j]).len());
            }
        }
    }
}
