//! The falling thread as something to look at.

use crate::stream::waver;
use crate::thread::Bead;
use em_base::{v3, V3};
use em_geo::Mesh;
use std::f32::consts::{PI, TAU};

/// A thread at the end of a tick.
#[derive(Clone, Debug, Default)]
pub struct Strand {
    /// From the lowest bead up, and the radius around each.
    pub beads: Vec<Bead>,
    pub radius: Vec<f32>,
    /// Liquid in the drop that leads it, until that has landed.
    pub head: f32,
    /// Whether it still hangs from the spout.
    pub held: bool,
}

/// A point on the axis with the section around it.
#[derive(Copy, Clone, Debug)]
pub struct Knot {
    pub p: V3,
    pub r: f32,
    /// How far the section is from round: longer one way, shorter across, and
    /// with three lobes; and how far all that has turned.
    pub flat: [f32; 2],
    pub turned: f32,
    /// When what is there left the lip, and how far waists in it have grown.
    pub born: f32,
    pub grown: f32,
}

impl Knot {
    /// With the bulges and waists that run down with the liquid.
    fn waisted(self) -> Knot {
        let deep = (SEED * self.grown.exp()).min(DEEPEST);
        let wave = waver(PACE * self.born, 21.0) + 0.6 * waver(1.8 * PACE * self.born, 27.0);
        Knot { r: self.r * (1.0 + deep * wave), ..self }
    }
}

/// How uneven a lip lets the liquid go, and how uneven a thread gets before it
/// falls apart, as shares of its radius.
const SEED: f32 = 0.015;
const DEEPEST: f32 = 0.2;
/// Waists that leave the lip per second, about. On a thread some millimetres
/// wide shorter ones grow faster still, but they are gone past while a shutter
/// is open: what a film shows of a pour are the long ones.
const PACE: f32 = 40.0;
/// Lobes of a section that is otherwise round, as a share of its radius.
const UNEVEN: f32 = 0.03;

/// Rings around, and knots along, the thread.
const SIDES: usize = 32;
const KNOTS: usize = 160;

/// The thread between two ticks as evenly numbered knots, dense at the foot.
pub fn between(a: &Strand, b: &Strand, f: f32) -> Vec<Knot> {
    match (knots(a), knots(b)) {
        (Some(a), Some(b)) => a.iter().zip(&b).map(|(a, b)| {
            let m = |a: f32, b: f32| a + (b - a) * f;
            let flat = std::array::from_fn(|k| m(a.flat[k], b.flat[k]));
            Knot { p: a.p.mix(b.p, f), r: m(a.r, b.r), flat, turned: m(a.turned, b.turned), born: m(a.born, b.born), grown: m(a.grown, b.grown) }.waisted()
        }).collect(),
        (Some(k), _) if f < 0.5 => k.into_iter().map(Knot::waisted).collect(),
        (_, Some(k)) if f >= 0.5 => k.into_iter().map(Knot::waisted).collect(),
        _ => vec![],
    }
}

fn knots(s: &Strand) -> Option<Vec<Knot>> {
    let t = &s.beads;
    if t.len() < 3 {
        return None;
    }
    let landed = s.head == 0.0;
    let drop = (s.head * 0.75 / PI).cbrt();
    let (low, high) = (t[0].p.y, t[t.len() - 1].p.y);
    // A landed thread goes on for a bit below the surface.
    let sunk = if landed { 3.0 * s.radius[1] } else { drop };
    let mut k = 0;
    let knot = |i: usize| {
        let u = (i as f32 / (KNOTS - 1) as f32).powi(2);
        let y = low - sunk + (high - low + sunk) * u;
        while k + 2 < t.len() && t[k + 1].p.y < y {
            k += 1;
        }
        let (a, b) = (&t[k], &t[k + 1]);
        let f = ((y - a.p.y) / (b.p.y - a.p.y).max(1e-6)).clamp(0.0, 1.0);
        let m = |a: f32, b: f32| a + (b - a) * f;
        let mut r = m(s.radius[k.max(1)], s.radius[k + 1]);
        if !landed {
            // The drop is round; the thread leaves it with a soft neck.
            let ball = |e: f32| (drop * drop - (y - low).powi(2) + e).max(0.0).sqrt();
            r = if y < low { ball(0.0) } else { r.max(ball(0.0)) + 0.5 * r * (-((y - low) / drop - 1.0).powi(2) * 6.0).exp() };
        }
        if !s.held {
            // The end of the tail is drawn to a tip.
            r *= ((high - y) / 0.5).clamp(0.0, 1.0).sqrt();
        }
        let p = a.p.mix(b.p, f);
        let flat = std::array::from_fn(|k| m(a.flat[k].0, b.flat[k].0));
        Knot { p: v3(p.x, y, p.z), r, flat, turned: m(a.turned, b.turned), born: m(a.born, b.born), grown: m(a.grown, b.grown) }
    };
    Some((0..KNOTS).map(knot).collect())
}

/// Tube through the knots.
pub fn tube(open: &[Knot], close: &[Knot]) -> Mesh {
    let mut m = Mesh::default();
    if open.is_empty() {
        return m;
    }
    let ring = |t: &[Knot], i: usize| -> [V3; SIDES] {
        let k = &t[i];
        let along = (t[(i + 1).min(t.len() - 1)].p - t[i.saturating_sub(1)].p).norm();
        let u = (V3::X - along * along.x).norm();
        let v = u.cross(along);
        // The same amount goes through a flat section, and the hand turns it.
        let [oval, lobed] = k.flat;
        let even = (1.0 + 0.5 * (oval * oval + lobed * lobed)).sqrt().recip();
        let lies = k.turned + 0.9 * waver(1.7 * k.born, 33.0);
        std::array::from_fn(|j| {
            let a = j as f32 / SIDES as f32 * TAU;
            // An uneven section makes light run in lines along the thread.
            let r = 1.0 + oval * (2.0 * (a - lies)).cos() + (UNEVEN + lobed) * (3.0 * (a - lies)).cos();
            k.p + (u * a.cos() + v * a.sin()) * (k.r * even * r)
        })
    };
    let at = |t: &[Knot]| -> Vec<V3> { (0..t.len()).flat_map(|i| ring(t, i)).collect() };
    let p = at(open);
    let q = if close.is_empty() { p.clone() } else { at(close) };
    for i in 0..open.len() {
        let (lo, hi) = (i.saturating_sub(1), (i + 1).min(open.len() - 1));
        for j in 0..SIDES {
            let along = p[hi * SIDES + j] - p[lo * SIDES + j];
            let round = p[i * SIDES + (j + 1) % SIDES] - p[i * SIDES + (j + SIDES - 1) % SIDES];
            let n = along.cross(round);
            let n = if n.len2() > 1e-16 { n.norm() } else { v3(0.0, if i == 0 { -1.0 } else { 1.0 }, 0.0) };
            let here = p[i * SIDES + j];
            m.motion.push(q[i * SIDES + j] - here);
            m.push(here, n, [j as f32, here.y]);
            if i + 1 < open.len() {
                let (a, b) = ((i * SIDES + j) as u32, (i * SIDES + (j + 1) % SIDES) as u32);
                m.quad(a, a + SIDES as u32, b + SIDES as u32, b);
            }
        }
    }
    // Close both ends.
    for (k, up) in [(0, false), (open.len() - 1, true)] {
        let c = m.push(open[k].p, v3(0.0, if up { 1.0 } else { -1.0 }, 0.0), [0.0; 2]);
        m.motion.push(if close.is_empty() { V3::ZERO } else { close[k].p - open[k].p });
        for j in 0..SIDES {
            let (a, b) = ((k * SIDES + j) as u32, (k * SIDES + (j + 1) % SIDES) as u32);
            m.tri.push(if up { [c, b, a] } else { [c, a, b] });
        }
    }
    m
}
