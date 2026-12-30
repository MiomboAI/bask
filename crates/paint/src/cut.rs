//! Things cut in two: what is left of a surface when everything on one side of a plane is taken away, and the face that a body has
//! there.

use em_base::V3;
use em_geo::Mesh;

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
    /// How far to the right it is at a height that it reaches.
    fn at(&self, y: f32) -> f32 {
        let share = (y - self.from[1]) / (self.to[1] - self.from[1]);
        self.from[0] + (self.to[0] - self.from[0]) * share.clamp(0.0, 1.0)
    }
}

/// What of `mesh` is not beyond `at` in the direction `way`, and what fills it there. Only of a surface that is that of a whole body
/// does the second mean anything.
pub fn cut(mesh: &Mesh, way: V3, at: f32) -> (Mesh, Mesh) {
    let beyond: Vec<f32> = mesh.p.iter().map(|p| way.dot(*p) - at).collect();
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
        edges.push(Edge { from: ends[0], to: ends[1], slot });
    }
    let mut face = Mesh::default();
    fill(edges, |slot, corners| {
        let first = face.p.len() as u32;
        face.p.extend(corners.map(|[x, y]| front * (at / way.len()) + right * x + up * y));
        face.n.extend([front; 4]);
        face.quad(first, first + 1, first + 2, first + 3);
        face.slot.extend([slot; 2]);
    });
    (rest, face)
}

/// Hand on what lies inside of the edges in pieces that are level above and below, each with the part that its left side belongs to.
fn fill(mut edges: Vec<Edge>, mut to: impl FnMut(u8, [[f32; 2]; 4])) {
    // One that is level is a side of nothing.
    edges.retain(|e| e.from[1] != e.to[1]);
    edges.sort_by(|a, b| a.low().total_cmp(&b.low()));
    let mut heights: Vec<f32> = edges.iter().flat_map(|e| [e.low(), e.high()]).collect();
    heights.sort_unstable_by(f32::total_cmp);
    heights.dedup();
    let (mut coming, mut here) = (edges.iter().peekable(), Vec::<(f32, &Edge)>::new());
    for level in heights.windows(2) {
        let [low, high] = [level[0], level[1]];
        here.retain(|e| e.1.high() > low);
        while let Some(e) = coming.next_if(|e| e.low() <= low) {
            here.push((0.0, e));
        }
        here.iter_mut().for_each(|e| e.0 = e.1.at(0.5 * (low + high)));
        here.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Bodies may lie in one another, and holes in them: one is inside as long as more has begun than ended.
        let mut inside = 0;
        for pair in here.windows(2) {
            let [left, right] = [pair[0].1, pair[1].1];
            inside += if left.to[1] < left.from[1] { 1 } else { -1 };
            if inside != 0 {
                to(left.slot, [[left.at(low), low], [right.at(low), low], [right.at(high), high], [left.at(high), high]]);
            }
        }
    }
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
}
