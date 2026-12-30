//! Plain pictures: the shapes of a scene at a glance, without its light.
//!
//! Every thing has one even colour, shaded by the direction its surface faces, and ink runs along every edge:
//! where one thing ends and another begins, where a surface bends, and where a part of it lies behind another.
//! That says nothing about how a film will look and takes a thousandth of the time.

mod clip;
mod ink;
mod piece;
mod raster;
mod tones;
mod view;

pub use raster::ROWS;
pub use view::{Lines, View};

use em_base::LANES;
use em_geo::Mesh;
use em_scene::{Env, Scene};
use ink::{Paints, BYTES};
use raster::Raster;
use tones::{tone, NOWHERE};
use view::Plate;

/// A picture that is painted from the top down.
pub struct Painter {
    w: usize,
    raster: Raster,
    paints: Paints,
    /// Room for a row of whole blocks.
    row: Vec<u8>,
}

impl Painter {
    /// Get ready to paint what `scene` has in it, seen from `view`, `w` by `h` pixels large.
    pub fn new(scene: &Scene, view: View, w: usize, h: usize) -> Painter {
        let plate = Plate::new(view, w, h);
        // What a film only has as a picture around it is there like everything else.
        let around = match &scene.env {
            Env::Backdrop(b) => &b.scene.items[..],
            _ => &[],
        };
        let mut seen: Vec<_> = scene.items.iter().chain(around).filter(|i| !i.off_camera && !i.shape.mesh.p.is_empty()).filter_map(|i| Some((plate.sees(&i.shape.bounds().transformed(&i.xf[0]))?, i))).collect();
        // What is added last is painted first, and hides the rest before that costs anything.
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut raster = Raster::new(w, h);
        // Mostly two triangles are one piece.
        let sum = |count: fn(&Mesh) -> usize| seen.iter().map(|s| count(&s.1.shape.mesh)).sum::<usize>();
        raster.expect(sum(|m| m.p.len() + LANES), sum(|m| m.tri.len() / 2));
        let mut tones = vec![NOWHERE];
        for (_, item) in seen {
            let (first, bounds) = (tones.len() as u32, item.shape.bounds());
            tones.extend(item.materials.iter().map(|m| tone(m, &bounds)));
            let slots = item.materials.len() as u32;
            // Whoever is outside of a body does not see it from within.
            let both = plate.is_in(&bounds, &item.xf[0]) || !item.shape.is_whole();
            plate.take(&item.shape.mesh, &item.xf[0], |s| Some(first + (s as u32).min(slots - 1)), both, &mut raster);
        }
        Painter { w, raster, paints: Paints::new(tones, view.depth(w)), row: vec![0; w.next_multiple_of(LANES) * 3] }
    }

    /// Paint the next `ROWS` rows, or as many as there still are, into `out`, where one begins every `stride` bytes.
    pub fn paint(&mut self, out: &mut [u8], stride: usize) {
        let Some(rows) = self.raster.band() else { return };
        let blocks = self.raster.blocks();
        for (row, out) in rows.zip(out.chunks_mut(stride)) {
            let mut k = 0;
            while k < blocks {
                let (count, piece) = self.raster.run(row, k, self.paints.depth);
                let to = &mut self.row[k * BYTES..(k + count.max(1)) * BYTES];
                if count == 0 {
                    let (lines, flat) = self.raster.lines(row, k);
                    self.paints.edged(&lines, flat, to);
                } else if piece.flat {
                    self.paints.run(piece.what, to);
                } else {
                    to.chunks_exact_mut(BYTES).zip(k..).for_each(|(to, k)| self.paints.even(piece.pixels((k * LANES) as f32, row as f32), to));
                }
                k += count.max(1);
            }
            out[..self.w * 3].copy_from_slice(&self.row[..self.w * 3]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Xf, V3};
    use em_field::Graph;
    use em_geo::{shapes, Shape};
    use em_scene::{Item, Material, Slot};
    use std::sync::Arc;

    /// Something of a colour, moved to its place.
    pub(crate) fn thing(mesh: Mesh, place: Xf, colour: [f32; 3]) -> Item {
        let mut g = Graph::default();
        let c = colour.map(|v| g.k(v));
        let made = Material { program: g.compile(&c), slots: vec![Slot::ColorR, Slot::ColorG, Slot::ColorB], ..Material::default() };
        Item { shape: Arc::new(Shape::new(mesh)), xf: [place; 2], materials: vec![Arc::new(made)], id: 1, light: None, no_shadow: false, off_camera: false }
    }

    fn cube(side: f32) -> Mesh {
        shapes::rounded_box(V3::splat(side), 0.0, 1)
    }

    /// From a place on the z axis, 90 degrees wide, looking along it.
    fn from(z: f32) -> View {
        View { eye: Xf::translate(v3(0.0, 0.0, -z)), lines: Lines::Meeting(1.0) }
    }

    const W: usize = 160;
    const H: usize = 90;

    /// The colours of a picture, row by row.
    fn painted(items: Vec<Item>, view: View) -> Vec<[u8; 3]> {
        let mut painter = Painter::new(&Scene { items, ..Scene::default() }, view, W, H);
        let mut all = vec![0; W * H * 3];
        all.chunks_mut(ROWS * W * 3).for_each(|band| painter.paint(band, W * 3));
        all.as_chunks().0.to_vec()
    }

    const RED: [f32; 3] = [0.6, 0.02, 0.02];
    const BLUE: [f32; 3] = [0.02, 0.02, 0.6];

    fn is_red(c: [u8; 3]) -> bool {
        c[0] > 90 && c[0] > 2 * c[2]
    }
    fn is_blue(c: [u8; 3]) -> bool {
        c[2] > 90 && c[2] > 2 * c[0]
    }
    fn is_ink(c: [u8; 3]) -> bool {
        c.iter().all(|v| *v < 90)
    }

    #[test]
    fn a_thing_is_seen_where_it_is_with_a_line_around_it() {
        // The front of it is 40 units away and reaches from -20 to 20: half the width of the picture.
        let all = painted(vec![thing(cube(40.0), Xf::translate(v3(0.0, -20.0, 0.0)), RED)], from(60.0));
        let row = |y: usize| &all[y * W..(y + 1) * W];
        for y in 8..82 {
            assert!(row(y)[42..118].iter().all(|c| is_red(*c)), "row {y}: {:?}", &row(y)[42..118]);
            assert!(is_ink(row(y)[40]) && is_ink(row(y)[120]), "row {y}: {:?} {:?}", row(y)[40], row(y)[120]);
            assert!(row(y)[..40].iter().chain(&row(y)[121..]).all(|c| *c == all[0]), "row {y} has something beside it");
        }
        assert!(row(5)[42..118].iter().all(|c| is_ink(*c)) && row(85)[42..118].iter().all(|c| is_ink(*c)), "{:?} {:?}", row(5), row(85));
        assert!(all[..4 * W].iter().chain(&all[86 * W..]).all(|c| *c == all[0]));
    }

    #[test]
    fn what_is_nearer_hides_the_rest_in_whatever_order_they_come() {
        let near = || thing(cube(10.0), Xf::translate(v3(0.0, -5.0, 30.0)), BLUE);
        let far = || thing(cube(40.0), Xf::translate(v3(0.0, -20.0, 0.0)), RED);
        let all = painted(vec![near(), far()], from(60.0));
        assert!(all == painted(vec![far(), near()], from(60.0)));
        let middle = H / 2 * W + W / 2;
        assert!(is_blue(all[middle]) && is_red(all[middle + 30]), "{:?} {:?}", all[middle], all[middle + 30]);
        // A surface that runs through another shows on the side where it is nearer.
        let turned = |a: f32| Xf::rotate(V3::Y, a) * Xf::translate(v3(0.0, -20.0, 0.0));
        let all = painted(vec![thing(cube(40.0), turned(0.0), RED), thing(cube(40.0), turned(0.4), BLUE)], from(80.0));
        let row = &all[H / 2 * W..(H / 2 + 1) * W];
        assert!(row.iter().filter(|c| is_red(**c)).count() > 20 && row.iter().filter(|c| is_blue(**c)).count() > 20, "{row:?}");
    }

    #[test]
    fn what_reaches_behind_the_eye_is_cut_there() {
        let floor = thing(shapes::plane(9000.0, 9000.0), Xf::translate(v3(0.0, -10.0, 0.0)), RED);
        let all = painted(vec![floor], from(0.0));
        // It meets the horizon halfway up, as far as it goes.
        assert!(all[(H / 2 + 2) * W..].iter().all(|c| is_red(*c)));
        assert!(all[..(H / 2 - 2) * W].iter().all(|c| *c == all[0]));
    }

    #[test]
    fn a_body_is_seen_from_within_too() {
        let all = painted(vec![thing(cube(100.0), Xf::translate(v3(0.0, -50.0, 0.0)), BLUE)], from(0.0));
        assert!(all.iter().all(|c| is_blue(*c) || is_ink(*c)));
        // One that is mirrored is no less a body.
        let mirror = Xf::scale(v3(-1.0, 1.0, 1.0));
        let place = Xf::translate(v3(7.0, -20.0, 0.0));
        assert!(painted(vec![thing(cube(40.0), place * mirror, RED)], from(60.0)) == painted(vec![thing(cube(40.0), place, RED)], from(60.0)));
    }

    #[test]
    fn it_does_not_matter_how_a_surface_is_divided() {
        let whole = cube(40.0);
        // The triangles in another order, so that no two in turn make up a side.
        let mut apart = whole.clone();
        apart.tri = whole.tri.iter().step_by(2).chain(whole.tri.iter().skip(1).step_by(2)).copied().collect();
        let place = Xf::rotate(V3::Y, 0.5) * Xf::translate(v3(0.0, -20.0, 0.0));
        let see = |m: Mesh| painted(vec![thing(m, place, RED)], from(80.0));
        assert!(see(whole) == see(apart));
    }
}
