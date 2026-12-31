//! What a source makes, and how large it is.

use em_geo::Mesh;
use em_lang::{Cache, Film};
use em_scene::Item;

/// The items a source makes, with nothing around them.
pub fn items(src: &str) -> Vec<Item> {
    let film = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{e:?}"));
    stage.scene(0).unwrap_or_else(|e| panic!("{e:?}")).items
}

/// All that a source makes, as one mesh in its place.
pub fn whole(src: &str) -> Mesh {
    let mut all = Mesh::default();
    for i in items(src) {
        let mut m = i.shape.mesh.clone();
        m.transform(&i.xf[0]);
        all.append(&m);
    }
    all
}

/// How much a closed mesh holds.
pub fn volume(m: &Mesh) -> f32 {
    let one = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| m.p[i as usize]);
        a.dot(b.cross(c)) / 6.0
    };
    m.tri.iter().map(one).sum()
}

/// Is every edge shared by two triangles that run along it in opposite ways?
pub fn closed(m: &Mesh) -> bool {
    let key = |i: u32| m.p[i as usize].map(|v| (v * 1e3).round()).map(|v| if v == 0.0 { 0.0 } else { v });
    let key = |i: u32| [key(i).x.to_bits(), key(i).y.to_bits(), key(i).z.to_bits()];
    let mut edges = std::collections::HashMap::new();
    for t in &m.tri {
        for (a, b) in [(0, 1), (1, 2), (2, 0)].map(|(a, b)| (key(t[a]), key(t[b]))).into_iter().filter(|(a, b)| a != b) {
            *edges.entry(if a < b { (a, b) } else { (b, a) }).or_insert(0) += if a < b { 1 } else { -1 };
        }
    }
    edges.values().all(|n| *n == 0)
}
