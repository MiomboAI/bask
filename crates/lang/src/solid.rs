//! Bodies given by formulas: the functions of a `solid`, taken apart into surfaces
//! without edges, as the net that goes over them asks for them.

use crate::sizes::told;
use em_base::{v3, Aabb, Fx8, V3x8, V3};
use em_field::{Bin, Bounder, Bounds, Graph, Input, Machine, Made, Program, N};
use em_geo::nets::{self, Asked, Body, GROUPS};
use em_geo::{shapes, Mesh};

/// Most surfaces that a net tells apart; six are the sides that a body is cut off
/// at where it leaves its size.
const MOST: usize = 64;

/// What a body lies within, and what is cut out of it where it is more than
/// nothing, all in one graph.
#[derive(Clone)]
pub struct Functions {
    graph: Graph,
    lists: Vec<Vec<N>>,
}

impl Functions {
    pub fn new(graph: Graph, lists: Vec<Vec<N>>) -> Functions {
        Functions { graph, lists }
    }

    /// How many there are.
    pub fn count(&self) -> usize {
        self.lists.iter().map(Vec::len).sum()
    }

    /// Nanoseconds that they take at one point, if there is a pattern in them: then a net
    /// asks all through the body, and not only where its surface bends.
    pub fn time(&self) -> f32 {
        let all = self.lists.concat();
        if all.iter().any(|n| self.graph.patterned(*n)) { self.graph.compile(&all).cost() } else { 0.0 }
    }

    /// The same for the same functions.
    pub fn key(&self) -> u64 {
        let counts: Vec<usize> = self.lists.iter().map(Vec::len).collect();
        em_base::hash::combine64(self.graph.compile(&self.lists.concat()).key(), em_base::hash::bytes64(format!("{counts:?}").as_bytes()))
    }

    /// The body of this size, which stands on y = 0, with a net of cells of size
    /// `res` where nothing else is known. With `leeway` it is made for a single
    /// look. Faces where something is cut away are in slot 1.
    pub fn solid(&self, size: V3, res: f32, leeway: f32) -> Result<Mesh, String> {
        let count = self.count();
        if self.lists[0].is_empty() {
            return Err("solid needs an expression over p that is negative inside".into());
        }
        if count > MOST / 2 {
            return Err(format!("solid takes {} expressions, not {count}: max(a,b) is where both are, min(a,b) where one of them is", MOST / 2));
        }
        let half = v3(size.x * 0.5, 0.0, size.z * 0.5);
        let b = Aabb::new(-half, half + v3(0.0, size.y, 0.0));
        let body = Formula::new(self, b);
        let m = if leeway > 0.0 { nets::glanced(b, res, leeway, &body) } else { nets::surface(b, res, &body) };
        if m.is_full() {
            return Err(format!("it takes too long, or comes to more than {} triangles: res {} is coarser than now, or let less happen in it", Mesh::MOST, told(2.0 * res)));
        }
        if m.tri.is_empty() {
            return Err("solid is empty: the expression is never negative within its size".into());
        }
        Ok(m)
    }

    /// Cheap non-emptiness check for proofreading: if any sample point inside
    /// `size` lies strictly inside all expressions, return a placeholder box;
    /// otherwise `Ok(None)` so the caller falls back to full meshing.
    pub fn probe(&self, size: V3) -> Result<Option<Mesh>, String> {
        let count = self.count();
        if self.lists[0].is_empty() {
            return Err("solid needs an expression over p that is negative inside".into());
        }
        if count > MOST / 2 {
            return Err(format!("solid takes {} expressions, not {count}: max(a,b) is where both are, min(a,b) where one of them is", MOST / 2));
        }
        let prog = self.graph.compile(&self.lists.concat());
        const N: usize = 12;
        let mut pts = Vec::with_capacity(N * N);
        for iy in 0..N {
            let y = size.y * (iy as f32 + 0.5) / N as f32;
            pts.clear();
            for iz in 0..N {
                let z = size.z * ((iz as f32 + 0.5) / N as f32 - 0.5);
                for ix in 0..N {
                    let x = size.x * ((ix as f32 + 0.5) / N as f32 - 0.5);
                    pts.push(v3(x, y, z));
                }
            }
            let vals = prog.eval_points_all(&pts, 0.0);
            if (0..pts.len()).any(|k| vals.iter().all(|v| v[k] < 0.0)) {
                return Ok(Some(shapes::rounded_box(size, 0.0, 1)));
            }
        }
        Ok(None)
    }
}

/// A body as programs that tell of all its surfaces at once.
struct Formula {
    values: Program,
    /// The value of each surface and its slopes along the axes.
    slopes: Program,
    made: Made,
    slots: Vec<u8>,
    rough: u64,
}

impl Formula {
    fn new(f: &Functions, b: Aabb) -> Formula {
        let mut g = f.graph.clone();
        let (mut parts, mut all, mut slots) = (vec![], vec![], vec![]);
        for (list, slot) in f.lists.iter().zip(0..) {
            for &n in list {
                all.push(g.apart(n, &mut parts, MOST - 6));
                slots.resize(parts.len(), slot);
            }
        }
        for (axis, i) in [Input::X, Input::Y, Input::Z].into_iter().enumerate() {
            let (p, lo, hi) = (g.input(i), g.k(b.lo[axis]), g.k(b.hi[axis]));
            for n in [g.bin(Bin::Sub, p, hi), g.bin(Bin::Sub, lo, p)] {
                all.push(g.apart(n, &mut parts, MOST));
            }
        }
        slots.resize(parts.len(), 0);
        let slopes: Vec<N> = parts.iter().flat_map(|&n| [n, g.deriv(n, 0), g.deriv(n, 1), g.deriv(n, 2)]).collect();
        let rough = parts.iter().enumerate().filter(|(_, n)| g.patterned(**n)).fold(0, |m, (k, _)| m | 1u64 << k);
        Formula { values: g.compile(&parts), slopes: g.compile(&slopes), made: Made::all(all), slots, rough }
    }

    fn program(&self, asked: Asked) -> &Program {
        if asked == Asked::Values { &self.values } else { &self.slopes }
    }
}

#[derive(Default)]
struct Memory {
    points: Machine,
    boxes: Bounder,
    few: Option<Few>,
}

/// As much of one of the two programs as some of the parts take.
struct Few {
    asked: Asked,
    parts: u64,
    program: Program,
    /// The numbers of its outputs among all that there are.
    outputs: Vec<usize>,
}

impl Body for Formula {
    type Memory = Memory;

    fn parts(&self) -> usize {
        self.slots.len()
    }
    fn rough(&self) -> u64 {
        self.rough
    }
    fn time(&self) -> f32 {
        self.values.cost()
    }
    fn slot(&self, part: usize) -> u8 {
        self.slots[part]
    }
    fn known(&self, inside: u64, maybe: u64) -> (bool, u64) {
        self.made.known(inside, maybe)
    }
    fn only(&self, m: &mut Memory, asked: Asked, parts: u64) {
        let all = self.program(asked);
        // To leave out a few parts, or some of what is short, takes longer than it saves.
        if parts.count_ones() as usize * 3 > self.slots.len() * 2 || all.len() < 64 {
            m.few = None;
        } else if m.few.as_ref().is_none_or(|few| few.asked != asked || few.parts != parts) {
            let each = all.outputs() / self.slots.len();
            let outputs: Vec<usize> = (0..all.outputs()).filter(|k| parts >> (k / each) & 1 == 1).collect();
            m.few = Some(Few { asked, parts, program: all.only(&outputs), outputs });
        }
    }
    fn at(&self, m: &mut Memory, asked: Asked, p: &[V3x8], out: &mut [Fx8]) {
        let input = |i, g: usize| along(i, p[g]);
        match &m.few {
            Some(few) if few.asked == asked => few.program.run(&mut m.points, p.len(), input, |k, g, v| out[few.outputs[k] * GROUPS + g] = v),
            _ => self.program(asked).run(&mut m.points, p.len(), input, |k, g, v| out[k * GROUPS + g] = v),
        }
    }
    fn within(&self, m: &mut Memory, asked: Asked, case: usize, b: &[[V3x8; 2]], out: &mut [[Fx8; 2]]) -> usize {
        let input = |i, g: usize| Bounds::new(along(i, b[g][0]), along(i, b[g][1]));
        match &m.few {
            Some(few) if few.asked == asked => few.program.bounds(&mut m.boxes, b.len(), case, input, |k, g, v| out[few.outputs[k] * GROUPS + g] = [v.lo, v.hi]),
            _ => self.program(asked).bounds(&mut m.boxes, b.len(), case, input, |k, g, v| out[k * GROUPS + g] = [v.lo, v.hi]),
        }
    }
}

/// The only inputs that the functions of a body have.
fn along(i: Input, p: V3x8) -> Fx8 {
    match i {
        Input::X => p.x,
        Input::Y => p.y,
        Input::Z => p.z,
        _ => unreachable!("a body has no surface yet, and is not anywhere"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prims::Args;
    use crate::value::Val;
    use crate::{Cache, Film};
    use em_field::{Pattern, Tex};
    use std::collections::HashMap;
    use std::f32::consts::PI;

    /// The body that `solid` makes of these words; it has no hole anywhere.
    fn solid(words: &str) -> Mesh {
        let film = Film::compile(&format!("solid {words}\nvoid")).unwrap_or_else(|e| panic!("{e:?}"));
        let scene = film.stage(0, Cache::default()).and_then(|mut s| s.scene(0)).unwrap_or_else(|e| panic!("{e:?}"));
        let m = scene.items[0].shape.mesh.clone();
        let key = |i: u32| [m.p[i as usize].x, m.p[i as usize].y, m.p[i as usize].z].map(|c| (c + 0.0).to_bits());
        let mut edges = HashMap::new();
        for t in &m.tri {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (a, b) = (key(a), key(b));
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
            }
        }
        assert!(edges.values().all(|n| *n == 0), "{words} is open");
        m
    }

    fn volume(m: &Mesh) -> f32 {
        let one = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| m.p[i as usize]);
            (a.dot(b.cross(c)) / 6.0) as f64
        };
        m.tri.iter().map(one).sum::<f64>() as f32
    }

    /// Whether all faces look to the light as they lie.
    fn faced(m: &Mesh) -> bool {
        m.tri.iter().all(|t| {
            let [a, b, c] = t.map(|i| m.p[i as usize]);
            let way = (b - a).cross(c - a);
            way.len() < 1e-9 || t.iter().all(|&i| m.n[i as usize].dot(way.norm()) > 0.999)
        })
    }

    #[test]
    fn a_few_parts_of_a_body_say_what_they_do_among_all() {
        let mut g = Graph::sharp();
        let (x, z, r) = (g.input(Input::X), g.input(Input::Z), g.k(0.3));
        let pins = (0..24).map(|k| {
            let at = g.k(k as f32);
            let x = g.sub(x, at);
            let (xx, zz) = (g.mul(x, x), g.mul(z, z));
            let sum = g.sum(xx, zz);
            let far = g.un(em_field::Un::Sqrt, sum);
            g.sub(far, r)
        });
        let pins: Vec<N> = pins.collect();
        let all = pins.into_iter().reduce(|a, b| g.bin(Bin::Min, a, b)).unwrap();
        let body = Formula::new(&Functions::new(g, vec![vec![all]]), Aabb::new(v3(-1.0, 0.0, -1.0), v3(24.0, 1.0, 1.0)));
        let p = [V3x8::from_lanes(|l| v3(l as f32 * 0.7, 0.5, 0.2))];
        for (asked, each) in [(Asked::Values, 1), (Asked::Slopes, 4)] {
            let (mut whole, mut few) = (Memory::default(), Memory::default());
            let [mut a, mut b] = [0, 1].map(|_| vec![Fx8::zero(); body.parts() * each * GROUPS]);
            body.only(&mut few, asked, 0b1010);
            assert!(few.few.as_ref().is_some_and(|few| few.program.len() * 3 < body.program(asked).len()));
            body.at(&mut whole, asked, &p, &mut a);
            body.at(&mut few, asked, &p, &mut b);
            for k in [1, 3].into_iter().flat_map(|part| part * each..(part + 1) * each) {
                assert!((0..8).all(|l| a[k * GROUPS].lane(l) == b[k * GROUPS].lane(l)), "{k}");
            }
        }
    }

    #[test]
    fn a_tray_keeps_its_walls_however_thin() {
        for wall in [0.04, 0.004] {
            let m = solid(&format!("6,2,4 max(abs(p.x)-3,abs(p.z)-2) cut min(3-{wall}-abs(p.x),2-{wall}-abs(p.z),p.y-{wall})"));
            let want = 6.0 * 2.0 * 4.0 - (6.0 - 2.0 * wall) * (2.0 - wall) * (4.0 - 2.0 * wall);
            assert!((volume(&m) / want - 1.0).abs() < 1e-3 && m.tri.len() < 40, "{}: {} of {want}", m.tri.len(), volume(&m));
        }
    }

    /// Of a body 6 long, down to a fifteen-hundredth of that: straight, a little aslant and much so.
    #[test]
    fn walls_slits_holes_and_pins_are_there_however_thin() {
        for lean in [0.0f32, 0.05, 0.4, 1.0] {
            let long = (1.0 + lean * lean).sqrt();
            for t in [0.004, 0.01, 0.02, 0.03, 0.05, 0.08] {
                let m = solid(&format!("6,2,4 min(p.y-.2,abs(p.x+{lean}*p.z-.011)/{long}-{})", 0.5 * t));
                let there = (volume(&m) - 24.0 * 0.2) / (t * 1.8 * 4.0 * long);
                assert!((there - 1.0).abs() < 0.01, "a wall of {t} at {lean}: {there} of it");
            }
        }
        for r in [0.004, 0.01, 0.02, 0.05] {
            for (what, words, none, want) in [
                ("slit", format!("max(p.y-1.5,{}-abs(p.x-.3*p.z)/1.044)", 0.5 * r), 36.0, -r * 1.5 * 4.0 * 1.044),
                ("hole", format!("max(p.y-1.5,{r}-len(p.x-.31,p.z+.713))"), 36.0, -PI * r * r * 1.5),
                ("pin", format!("min(p.y-.2,len(p.x-.31,p.z+.713)-{r})"), 4.8, PI * r * r * 1.8),
                ("ring", format!("len(len(p.x,p.z)-1.5,p.y-1)-{r}"), 0.0, 2.0 * PI * PI * 1.5 * r * r),
            ] {
                // What is round and so thin has few sides.
                let there = (volume(&solid(&format!("6,2,4 {words}"))) - none) / want;
                assert!((0.75..1.01).contains(&there), "a {what} of {r}: {there} of it");
            }
        }
    }

    /// How much an arc of radius `r` takes away around a rim `far` out, all the way round, or
    /// puts into the corner around a foot.
    fn ring(far: f32, r: f32, foot: bool) -> f32 {
        let out = if foot { -1.0 } else { 1.0 };
        2.0 * PI * ((far - out * r) * (1.0 - PI / 4.0) * r * r + out * r * r * r / 6.0)
    }

    #[test]
    fn edges_between_two_get_an_arc_of_the_radius_that_is_asked() {
        let (r, s) = (0.3, 2.0 * (1.0 - 0.3));
        for (words, want, most) in [
            ("6,4,6 rmax(len(p.x,p.z)-1,p.y-3,.3)", 3.0 * PI - ring(1.0, r, false), 3000),
            ("6,4,6 rmin(len(p.x,p.z)-1,p.y-1,.3)", 36.0 + 3.0 * PI + ring(1.0, r, true), 3000),
            // One upon another: all edges and corners of a cube.
            ("4,4,4 rmax(rmax(abs(p.x)-1,abs(p.z)-1,.3),abs(p.y-2)-1,.3)", s * s * s + 6.0 * s * s * r + 3.0 * PI * r * r * s + 4.0 / 3.0 * PI * r * r * r, 4000),
            // A hole with a round rim, and a pocket with a round bottom.
            ("6,2,6 rmax(1-len(p.x,p.z),p.y-1,.3)", 36.0 - PI - ring(1.0, r, true), 3000),
            ("6,2,6 p.y-1.5 cut rmin(1-len(p.x,p.z),p.y-.5,.3)", 54.0 - PI + ring(1.0, r, false), 3000),
            // The upright edges of the post stay sharp.
            ("6,4,6 rmin(max(abs(p.x)-1,abs(p.z)-1),p.y-1,.3)", 36.0 + 12.0 + (1.0 - PI / 4.0) * r * r * 8.0 + (10.0 / 3.0 - PI) * r * r * r * 2.0, 4000),
        ] {
            let m = solid(words);
            // Round sides have corners, and are flat between them.
            assert!((volume(&m) / want - 1.0).abs() < 3e-3 && m.tri.len() < most, "{words}: {} of {want}, {} triangles", volume(&m), m.tri.len());
        }
        let told = Film::compile("solid 6,4,6 rmax(abs(p.y-1)-.5,len(p.x,p.z)-2,.8)\nvoid").and_then(|f| f.stage(0, Cache::default()).map(|_| ())).unwrap_err();
        assert!(format!("{told:?}").contains("no room for an arc of that radius: it takes up to 0.5 here"), "{told:?}");
    }

    #[test]
    fn a_box_is_nothing_but_its_faces() {
        let m = solid("6,4,6 boxed(p-(0,1.5,0),(5,3,4))");
        assert!(m.tri.len() == 12 && (volume(&m) - 60.0).abs() < 1e-3, "{}", m.tri.len());
        // Its distance over an edge is right as far as anybody rounds it by.
        let m = solid("6,4,6 boxed(p-(0,1.5,0),(4,2,3))-.5");
        let want = 24.0 + (8.0 + 12.0 + 6.0) * 2.0 * 0.5 + PI * 0.25 * 9.0 + 4.0 / 3.0 * PI * 0.125;
        assert!((volume(&m) / want - 1.0).abs() < 1.5e-3, "{} of {want}", volume(&m));
    }

    #[test]
    fn stairs_have_level_treads_and_upright_risers() {
        let m = solid("8,6,4 p.y-floor(p.x+4)*.6-.6");
        assert!((volume(&m) - 86.4).abs() < 1e-3 && faced(&m), "{}", volume(&m));
        // Where the condition is no pattern of steps the jump is a face like any other.
        for merlons in ["2-.5*step(1,abs(p.x))", "if(abs(p.x)-1,2.5,2)", "2-.5*step(.5,abs(fract(p.x/4)-.5)*2)"] {
            let m = solid(&format!("8,3,1 p.y-{merlons}"));
            assert!(faced(&m) && m.tri.len() < 400, "{merlons}: {}", m.tri.len());
        }
        assert!((volume(&solid("8,3,1 p.y-2-.5*step(1,abs(p.x))")) - 19.0).abs() < 1e-3);
    }

    /// Where a step ends at a slope both its corners lie on that, above each other.
    #[test]
    fn stairs_that_a_slope_or_a_round_cuts_off_end_there() {
        let steep = |p: &V3| (p.y - 2.0 - 0.2 * (p.x * 2.0 + 1e-3).floor()).max(p.x + p.z - 1.0);
        let m = solid("4,4,4 max(p.x+p.z-1,p.y-floor(p.x*2)*.2-2)");
        assert!((volume(&m) - 20.075).abs() < 1e-3 && m.tri.len() < 600, "{}, {} triangles", volume(&m), m.tri.len());
        assert!(m.p.iter().all(|p| steep(p) < 2e-3), "{:?}", m.p.iter().find(|p| steep(p) >= 2e-3));
        // Slices of the round between one step and the next, each as high as its step.
        let slice = |x: f32| x * (3.24 - x * x).max(0.0).sqrt() + 3.24 * (x / 1.8).clamp(-1.0, 1.0).asin();
        let want: f32 = (-4..4).map(|k| (slice(0.5 * k as f32 + 0.5) - slice(0.5 * k as f32)) * (2.0 + 0.2 * k as f32)).sum();
        let m = solid("4,4,4 max(len(p.x,p.z)-1.8,p.y-floor(p.x*2)*.2-2)");
        assert!((volume(&m) / want - 1.0).abs() < 2e-3, "{} of {want}", volume(&m));
        let against = |t: &&[u32; 3]| {
            let [a, b, c] = t.map(|i| m.p[i as usize]);
            t.iter().any(|&i| m.n[i as usize].dot((b - a).cross(c - a)) < 0.0)
        };
        assert_eq!(m.tri.iter().filter(against).count(), 0);
        // Two boxes find the corner that lies between them, each with last digits of its own.
        for words in ["abs(p.x-.42*p.z)-1,p.y-floor(p.z*.7)*.5-2", ".28*p.y+.89*p.z-.36*p.x-1,p.y-floor(p.x*.7)*.46-2"] {
            assert!(faced(&solid(&format!("4,4,4 max({words})"))), "{words}");
        }
    }

    #[test]
    fn holes_in_a_row_by_fract_do_not_touch() {
        let m = solid("6,1,4 p.y-1 .3-len(fract(p.x)-.5,fract(p.z)-.5)");
        let want = 24.0 - 24.0 * PI * 0.09;
        assert!((volume(&m) / want - 1.0).abs() < 2e-3, "{} of {want}", volume(&m));
        // Half way between two of them there is nothing.
        let on = |p: &V3| p.y.abs() < 1e-4 || (p.y - 1.0).abs() < 1e-4 || p.x.abs() > 2.999 || p.z.abs() > 1.999;
        assert!(m.p.iter().all(|p| on(p) || (p.x - p.x.floor() - 0.5).hypot(p.z - p.z.floor() - 0.5) < 0.301));
    }

    #[test]
    fn a_rough_skin_is_as_fine_as_asked_and_no_finer() {
        let count = |res: f32| solid(&format!("4,4,4 len(p-(0,2,0))-1.5+.1*sfbm(p*3) res {res}")).tri.len() as f32;
        for res in [0.12, 0.06] {
            // Two triangles on each square of that size, and half as many more, for
            // a ball stands askew in most boxes.
            let (n, plain) = (count(res), 2.0 * 4.0 * PI * 2.25 / (res * res));
            assert!((1.0..2.2).contains(&(n / plain)), "{res}: {n} of {plain}");
        }
    }

    #[test]
    fn a_puddle_that_runs_out_to_nothing_is_whole() {
        let m = solid("6,1,6 p.y-.3*smooth(2.5,1.2,len(p.x,p.z))");
        assert!(m.bounds().size().y < 0.301 && (1.5..6.0).contains(&volume(&m)), "{}", volume(&m));
    }

    /// Cells a hair larger find other corners, and a tree in a film that nobody has touched is another one.
    #[test]
    fn a_body_has_the_cells_that_are_asked_for() {
        let mut g = Graph::sharp();
        let (at, level) = ([Input::X, Input::Y, Input::Z].map(|i| g.input(i)), g.k(5.0));
        let bumps = g.tex(Tex::Layers { pattern: Pattern::Fbm, octaves: 2, gain: 500 }, at);
        let bumps = g.out(bumps, 0);
        let ground = g.sub(at[1], level);
        let field = g.sum(ground, bumps);
        let body = Functions::new(g, vec![vec![field]]);
        let size = 13.0;
        // Those that dividing twice does not give back.
        let odd: Vec<f32> = (0..200).map(|k| 0.5 + 0.01 * k as f32).filter(|res| size / (size / res) != *res).collect();
        assert!(odd.len() > 3);
        for &res in odd.iter().take(4) {
            let vals = [("size", size), ("res", res)].map(|(name, v)| (name.to_string(), Val::k(v)));
            let args = Args { vals: vals.into(), functions: Some(body.clone()), ..Args::default() };
            let (made, coarse) = args.make(crate::prims::find("solid").unwrap()).unwrap();
            assert!(!coarse && made.p == body.solid(V3::splat(size), res, 0.0).unwrap().p, "{res}");
        }
    }
}
