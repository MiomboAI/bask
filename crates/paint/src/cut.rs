//! Things cut in two: what is left of a surface when everything on one side of a plane is taken away, and the face that a body has
//! there.

use em_base::V3;
use em_geo::Mesh;
use std::f32::consts::PI;

/// Where a surface meets the plane: from one point in it to another, with the inside of the body on the left, and the part of the
/// surface it belongs to.
struct Edge {
    from: [f32; 2],
    to: [f32; 2],
    slot: u8,
}

impl Edge {
    fn low(&self) -> f32 {
        self.from[1].min(self.to[1])
    }
    fn high(&self) -> f32 {
        self.from[1].max(self.to[1])
    }
    /// How far it goes to the right and up.
    fn goes(&self) -> [f32; 2] {
        [self.to[0] - self.from[0], self.to[1] - self.from[1]]
    }
    fn length(&self) -> f32 {
        let [x, y] = self.goes();
        x.hypot(y)
    }
    /// How far to the right it is at a height that it reaches.
    fn at(&self, y: f32) -> f32 {
        let share = (y - self.from[1]) / (self.to[1] - self.from[1]);
        self.from[0] + (self.to[0] - self.from[0]) * share.clamp(0.0, 1.0)
    }
}

/// What of `mesh` is not beyond `at` in the direction `way`, and what fills it there. Only of a surface that is that of a whole body
/// does the second mean anything.
pub fn cut(mesh: &Mesh, way: V3, at: f32) -> (Mesh, Mesh) {
    let mut beyond: Vec<f32> = mesh.p.iter().map(|p| way.dot(*p) - at).collect();
    // Corners at the same place may be a little apart, as places are rounded. Those in the plane are to be on the same side of it.
    let same = 4e-6 * mesh.p.iter().fold(0.0f32, |far, p| far.max(p.x.abs()).max(p.y.abs()).max(p.z.abs()));
    let flat = 0.25 * same * way.len();
    beyond.iter_mut().filter(|b| b.abs() < flat).for_each(|b| *b = 0.0);
    let mut rest = Mesh { p: mesh.p.clone(), n: mesh.n.clone(), ..Mesh::default() };
    // Seen from where all was taken away the first of these lies to the right, the second up.
    let front = way.norm();
    let right = (if front.x.abs() < 0.7 { V3::X } else { V3::Y }).cross(front).norm();
    let up = front.cross(right);
    let mut edges = vec![];
    for (t, tri) in mesh.tri.iter().enumerate() {
        let slot = mesh.slot_of(t);
        let gone = tri.map(|k| beyond[k as usize] > 0.0);
        if gone == [true; 3] {
            continue;
        }
        if gone == [false; 3] {
            rest.tri.push(*tri);
            rest.slot.push(slot);
            continue;
        }
        let (mut kept, mut ends) = (vec![], [[0.0; 2]; 2]);
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            if !gone[k] {
                kept.push(a);
            }
            if gone[k] != gone[(k + 1) % 3] {
                // The same side of two triangles is cut at the very same place.
                let place = |k: u32| mesh.p[k as usize].to_array();
                let (a, b) = if place(a) < place(b) { (a as usize, b as usize) } else { (b as usize, a as usize) };
                let share = beyond[a] / (beyond[a] - beyond[b]);
                let p = mesh.p[a].mix(mesh.p[b], share);
                ends[!gone[k] as usize] = [right.dot(p), up.dot(p)];
                kept.push(rest.p.len() as u32);
                rest.p.push(p);
                rest.n.push(mesh.n[a].mix(mesh.n[b], share).norm());
            }
        }
        for k in 2..kept.len() {
            rest.tri.push([kept[0], kept[k - 1], kept[k]]);
            rest.slot.push(slot);
        }
        let edge = Edge { from: ends[0], to: ends[1], slot };
        // Where no more than a corner reaches the plane it goes nowhere.
        if edge.length() > same {
            edges.push(edge);
        }
    }
    let mut face = Mesh::default();
    fill(&edges, same, |slot, corners| {
        let first = face.p.len() as u32;
        face.p.extend(corners.map(|[x, y]| front * (at / way.len()) + right * x + up * y));
        face.n.extend([front; 4]);
        face.quad(first, first + 1, first + 2, first + 3);
        face.slot.extend([slot; 2]);
    });
    (rest, face)
}

/// A closed line in the plane: all around a body, or around a hole in one.
struct Outline {
    /// The part of the surface that most of it belongs to. A cake has icing on it and is cake within.
    slot: u8,
    /// How large what it encloses is, without end if it is not closed.
    area: f32,
}

/// Hand on what lies inside of the edges in pieces that are level above and below, each with the part that the body there has. Where one
/// is in another, or both run through each other, that is the smaller one. Corners no farther apart than `same` are one.
fn fill(edges: &[Edge], same: f32, mut to: impl FnMut(u8, [[f32; 2]; 4])) {
    let (own, outlines) = outlines(edges, same);
    // One that is level is a side of nothing.
    let mut sides: Vec<(&Edge, usize)> = edges.iter().zip(own).filter(|(e, _)| e.from[1] != e.to[1]).collect();
    sides.sort_by(|a, b| a.0.low().total_cmp(&b.0.low()));
    let mut heights: Vec<f32> = sides.iter().flat_map(|(e, _)| [e.low(), e.high()]).collect();
    heights.sort_unstable_by(f32::total_cmp);
    heights.dedup();
    let (mut coming, mut here) = (sides.iter().peekable(), Vec::<(f32, &Edge, usize)>::new());
    // The outlines around a place, and how often each is: a hole is around it less than never.
    let mut around: Vec<(usize, i32)> = vec![];
    for level in heights.windows(2) {
        let [low, high] = [level[0], level[1]];
        here.retain(|e| e.1.high() > low);
        while let Some((e, own)) = coming.next_if(|e| e.0.low() <= low) {
            here.push((0.0, e, *own));
        }
        here.iter_mut().for_each(|e| e.0 = e.1.at(0.5 * (low + high)));
        here.sort_by(|a, b| a.0.total_cmp(&b.0));
        around.clear();
        for pair in here.windows(2) {
            let ([left, right], own) = ([pair[0].1, pair[1].1], pair[0].2);
            let before = around.iter().position(|a| a.0 == own).map_or(0, |k| around.swap_remove(k).1);
            let now = before + if left.to[1] < left.from[1] { 1 } else { -1 };
            if now != 0 {
                around.push((own, now));
            }
            // Bodies may lie in one another, and holes in them: one is inside as long as more has begun than ended.
            let inside: i32 = around.iter().map(|a| a.1).sum();
            let there = around.iter().filter(|a| a.1 * inside > 0).map(|a| &outlines[a.0]);
            if let Some(body) = there.min_by(|a, b| a.area.total_cmp(&b.area)) {
                to(body.slot, [[left.at(low), low], [right.at(low), low], [right.at(high), high], [left.at(high), high]]);
            }
        }
    }
}

/// All outlines, and which of them each edge is in. Corners that are no farther apart than `same` are one.
fn outlines(edges: &[Edge], same: f32) -> (Vec<usize>, Vec<Outline>) {
    const NONE: usize = usize::MAX;
    let mut begins: Vec<usize> = (0..edges.len()).collect();
    begins.sort_by(|a, b| edges[*a].from[0].total_cmp(&edges[*b].from[0]));
    // The edge that goes on where one ends. If there are more, bodies touch there: one of the same part goes first, and then the one that
    // turns to the left the most, as it stays with its own.
    let next = |e: &Edge| {
        let first = begins.partition_point(|k| edges[*k].from[0] < e.to[0] - same);
        let there = begins[first..].iter().copied().take_while(|k| edges[*k].from[0] <= e.to[0] + same);
        let turns = there.filter(|k| (edges[*k].from[1] - e.to[1]).abs() <= same).map(|k| {
            let ([ax, ay], [bx, by]) = (e.goes(), edges[k].goes());
            let turn = (ax * by - ay * bx).atan2(ax * bx + ay * by);
            // Straight back runs the side of a neighbour.
            (k, edges[k].slot == e.slot, if turn > PI - 1e-3 { -PI } else { turn })
        });
        turns.max_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2))).map(|n| n.0)
    };
    let (mut own, mut all) = (vec![NONE; edges.len()], vec![]);
    for k in 0..edges.len() {
        if own[k] != NONE {
            continue;
        }
        let (start, mut area, mut long) = (edges[k].from, 0.0, vec![]);
        let mut along = Some(k);
        while let Some(at) = along.filter(|at| own[*at] == NONE) {
            let e = &edges[at];
            own[at] = all.len();
            let [x, y] = e.goes();
            area += 0.5 * ((e.from[0] - start[0]) * y - (e.from[1] - start[1]) * x);
            match long.iter_mut().find(|l: &&mut (u8, f32)| l.0 == e.slot) {
                Some(l) => l.1 += e.length(),
                None => long.push((e.slot, e.length())),
            }
            along = next(e);
        }
        let slot = long.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |l| l.0);
        all.push(Outline { slot, area: if along == Some(k) { area.abs() } else { f32::INFINITY } });
    }
    (own, all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Xf};
    use em_geo::shapes;
    use std::f32::consts::PI;

    /// How large the face is that a body gets, and the volume of what is left of it.
    fn half(mesh: &Mesh, way: V3, at: f32) -> (f32, f32) {
        let (rest, face) = cut(mesh, way, at);
        assert!(rest.tri.iter().flatten().all(|k| way.dot(rest.p[*k as usize]) <= at + 1e-3), "nothing is left beyond the plane");
        assert!(rest.n.iter().all(|n| (n.len() - 1.0).abs() < 1e-3) && rest.slot.len() == rest.tri.len());
        assert!(face.p.iter().all(|p| (way.dot(*p) - at).abs() < 1e-3));
        let area = (0..face.tri.len()).map(|t| face.face_normal(t, 0.0).dot(way) * 0.5).sum();
        (area, signed(&rest) + signed(&face))
    }

    /// The face of a cut, once it is clear that both halves make up the whole and have the same face.
    fn face(mesh: &Mesh, way: V3, at: f32) -> f32 {
        let (one, other) = (half(mesh, way, at), half(mesh, -way, -at));
        let all = signed(mesh);
        assert!((one.1 + other.1 - all).abs() < 1e-3 * all, "{one:?} and {other:?} of {all}");
        assert!((one.0 - other.0).abs() < 1e-2, "{one:?} {other:?}");
        one.0
    }

    /// What a surface adds to the volume of the body it belongs to.
    fn signed(m: &Mesh) -> f32 {
        let corner = |k: u32| m.p[k as usize];
        m.tri.iter().map(|t| corner(t[0]).dot(corner(t[1]).cross(corner(t[2]))) / 6.0).sum()
    }

    #[test]
    fn a_body_is_filled_where_it_is_cut() {
        let block = shapes::rounded_box(v3(6.0, 4.0, 5.0), 0.0, 1);
        assert!((face(&block, V3::Y, 1.0) - 30.0).abs() < 1e-3);
        assert!((face(&block, -V3::X, 2.0) - 20.0).abs() < 1e-3);
        // Aslant, through the edges at two sides.
        let aslant = v3(1.0, 0.0, 1.0).norm();
        assert!((face(&block, aslant, 0.0) - 4.0 * 5.0 * 2f32.sqrt()).abs() < 1e-2);
        // As long as the plane passes it by, nothing happens to it.
        assert_eq!((face(&block, V3::Y, 5.0), face(&block, V3::Y, -1.0)), (0.0, 0.0));
        assert_eq!(cut(&block, V3::Y, 5.0).0.tri, block.tri);
        assert!(cut(&block, V3::Y, -1.0).0.tri.is_empty());
    }

    #[test]
    fn holes_stay_open_and_what_overlaps_is_filled_once() {
        let pipe = shapes::extrude(&[(-3.0, -3.0), (3.0, -3.0), (3.0, 3.0), (-3.0, 3.0)], &[vec![(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]], 8.0, 0.0);
        // Across the pipe, and along it: two walls 2 cm thick.
        assert!((face(&pipe, V3::Y, 3.0) - 32.0).abs() < 1e-2 && (face(&pipe, V3::Z, 0.5) - 32.0).abs() < 1e-2);
        let ball = shapes::sphere(4.0, 96);
        let area = |far: f32| PI * (16.0 - far * far);
        for far in [0.0, 1.0, 3.9] {
            let own = face(&ball, V3::Y, far);
            assert!((own / area(far) - 1.0).abs() < 0.03, "{far}: {own}");
        }
        // Two balls in one, a little apart.
        let mut two = ball.clone();
        let mut other = ball.clone();
        other.transform(&Xf::translate(v3(3.0, 0.0, 0.0)));
        two.append(&other);
        let common = 2.0 * 16.0 * (3.0f32 / 8.0).acos() - 1.5 * (4.0f32 * 16.0 - 9.0).sqrt();
        let own = half(&two, V3::Y, 0.0).0;
        assert!((own / (2.0 * area(0.0) - common) - 1.0).abs() < 0.02, "{own}");
    }

    /// What is in another body, or stands beside it, has its own part, and so has the rest of that all around it.
    #[test]
    fn every_body_is_filled_with_what_it_is_made_of() {
        let of = |mesh: Mesh, slot: u8, x: f32, y: f32| {
            let mut mesh = mesh;
            mesh.transform(&Xf::translate(v3(x, y, 0.0)));
            mesh.slot = vec![slot; mesh.tri.len()];
            mesh
        };
        // How much of the face each part has.
        let shares = |bodies: &[Mesh], way: V3, at: f32| -> [f32; 3] {
            let mut all = Mesh::default();
            bodies.iter().for_each(|b| all.append(b));
            let face = cut(&all, way, at).1;
            std::array::from_fn(|s| (0..face.tri.len()).filter(|t| face.slot_of(*t) == s as u8).map(|t| face.face_normal(t, 0.0).len() * 0.5).sum())
        };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 0.02);
        let block = |x: f32, y: f32, z: f32| shapes::rounded_box(v3(x, y, z), 0.0, 1);
        // Within, beside and on top of a block, where sides and corners are the same.
        let (large, small) = (of(block(6.0, 6.0, 6.0), 0, 0.0, 0.0), of(block(2.0, 2.0, 2.0), 1, -1.0, 2.0));
        let (beside, above) = (of(block(6.0, 6.0, 6.0), 2, 6.0, 0.0), of(block(6.0, 6.0, 6.0), 2, 0.0, 6.0));
        for way in [V3::Z, -V3::Z, V3::Y, -V3::Y] {
            let at = if way.y != 0.0 { way.y * 3.0 } else { 0.0 };
            for bodies in [[&large, &small], [&small, &large]] {
                let own = shares(&bodies.map(|b| b.clone()), way, at);
                assert!(near(own, [32.0, 4.0, 0.0]), "{own:?}");
            }
            for (other, there) in [(&beside, true), (&above, way.y == 0.0)] {
                let own = shares(&[large.clone(), other.clone()], way, at);
                assert!(near(own, [36.0, 0.0, if there { 36.0 } else { 0.0 }]), "{own:?}");
            }
        }
        // One that sticks out of the other.
        let can = of(shapes::lathe(&[(0.0, 0.0), (3.0, 0.0), (3.0, 4.0), (0.0, 4.0)], 24), 0, 0.0, 0.0);
        let own = shares(&[can, of(block(1.0, 4.5, 1.0), 1, -1.0, 0.0)], V3::Z, 0.0);
        assert!(near(own, [20.0, 4.5, 0.0]), "{own:?}");
        // A ball halfway in it, whose corners are not quite the same where its triangles meet.
        let mut ball = of(shapes::sphere(1.5, 24), 1, 1.5, 6.0);
        ball.tri = (0..ball.tri.len() as u32).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect();
        let apart = |k: usize| v3(7e-7, -7e-7, 7e-7) * (k * 7 % 5) as f32;
        (ball.p, ball.n) = shapes::sphere(1.5, 24).tri.iter().flatten().enumerate().map(|(k, c)| (ball.p[*c as usize] + apart(k), ball.n[*c as usize])).unzip();
        for at in [0.0, 0.1] {
            let own = shares(&[large.clone(), ball.clone()], V3::Z, at);
            assert!((6.8..7.1).contains(&own[1]) && near(own, [36.0 - 0.5 * own[1], own[1], 0.0]), "{own:?}");
        }
        // The walls beside a hole and what is below it have the part that most of the outline has.
        let mut pipe = shapes::extrude(&[(-3.0, -3.0), (3.0, -3.0), (3.0, 3.0), (-3.0, 3.0)], &[vec![(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]], 8.0, 0.0);
        pipe.slot = (0..pipe.tri.len()).map(|t| pipe.tri[t].iter().all(|k| { let p = pipe.p[*k as usize]; p.x.abs().max(p.z.abs()) < 1.5 }) as u8).collect();
        assert!(pipe.slot.contains(&1));
        let own = shares(&[pipe], V3::Y, 3.0);
        assert!(near(own, [32.0, 0.0, 0.0]), "{own:?}");
    }
}
