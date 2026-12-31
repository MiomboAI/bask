//! Plain pictures: the shapes of a scene at a glance, without its light.
//!
//! Every thing has one even colour, shaded by the direction its surface faces, and ink runs along every edge:
//! where one thing ends and another begins, where a surface bends, and where a part of it lies behind another.
//! That says nothing about how a film will look and takes a thousandth of the time.

mod clip;
mod clouds;
mod cut;
mod ink;
mod lowest;
mod marks;
mod names;
mod numbers;
mod piece;
mod raster;
mod shadow;
mod shown;
mod sides;
mod tones;
mod view;

pub use raster::ROWS;
pub use sides::{extent, Side, Sides};
pub use view::{Lines, View};

use em_base::{Fx8, LANES, V3};
use em_geo::Mesh;
use em_scene::Scene;
use clouds::clouds;
use ink::{dim, strength, Paints, BYTES};
use marks::Mark;
use numbers::numbers;
use raster::{bytes, Raster, Row};
use shadow::Shadow;
use shown::{shown, there, DEEP};
use std::array::from_fn;
use std::ops::Range;
use tones::{Look, NOWHERE};
use view::Plate;

/// By which share of the way from the eye the face of a cut is nearer than the next larger one: more than places are rounded by.
const NEARER: f32 = 1e-3;

/// What else is done with what is in a scene before it is painted.
#[derive(Copy, Clone, Debug, Default)]
pub struct Style {
    /// Everything on one side of a plane is taken away, the side of whoever looks: a direction, and how far from the origin the plane
    /// lies in it.
    pub cut: Option<(V3, f32)>,
    /// Every triangle has lines around it.
    pub wires: bool,
    /// Where nothing is the picture is clear, so that it can be laid on another.
    pub clear: bool,
}

/// A picture that is painted from the top down.
pub struct Painter {
    w: usize,
    h: usize,
    clear: bool,
    /// What hides everything behind it, and what one sees through: things that are in the same part of the picture are in different ones.
    layers: Vec<Raster>,
    /// What the ground has of the things on it.
    shadow: Option<Shadow>,
    paints: Paints,
    /// What is written over it.
    marks: Vec<Mark>,
    /// The rows that are painted together, in whole blocks.
    band: Vec<u8>,
    /// Which share of the samples of each block has ink on it, all rows of a band taken together, in the last one and in this. There
    /// is one more on either side.
    inked: [Vec<f32>; 2],
}

impl Painter {
    /// How much memory the things of `scene` take in such a picture, in bytes. A film has a tree once, however many stand in it;
    /// here each has corners of its own.
    pub fn weight(scene: &Scene, view: View, w: usize, h: usize) -> usize {
        let plate = Plate::new(view, w, h);
        let seen = there(scene).filter(|i| plate.sees(&i.shape.bounds().transformed(&i.xf[0])).is_some());
        seen.map(|i| bytes(i.shape.mesh.p.len(), i.shape.mesh.tri.len() / 2)).sum()
    }

    /// Get ready to paint what `scene` has in it, seen from `view`, `w` by `h` pixels large.
    pub fn new(scene: &Scene, view: View, style: &Style, w: usize, h: usize) -> Painter {
        let mut faces = vec![];
        let clouds = clouds(scene, &view, w, h);
        let shown = shown(scene, &clouds, &view, style.cut, w, h);
        let mut layers: Vec<Raster> = (0..=shown.iter().flat_map(|s| s.layers().max()).max().unwrap_or(0)).map(|_| Raster::new(w, h)).collect();
        // Mostly two triangles are one piece.
        let sum = |count: fn(&Mesh) -> usize| shown.iter().map(|s| count(&s.item.shape.mesh)).sum::<usize>();
        layers[0].expect(sum(|m| m.p.len() + LANES), sum(|m| m.tri.len() / 2));
        let (numbers, mut looks) = numbers(&shown, style.wires);
        let plate = Plate::new(view, w, h);
        for (s, own) in shown.iter().zip(&numbers) {
            let mesh = s.surface();
            for layer in s.layers() {
                let number = |t: usize| {
                    let slot = s.slot(mesh, t);
                    (s.layer(slot) == Some(layer)).then(|| own.of(t, slot))
                };
                plate.take(mesh, &s.item.xf[0], number, s.both, &mut layers[layer]);
            }
            if let Some((_, face)) = s.cut.as_ref().filter(|c| !c.1.tri.is_empty()) {
                faces.push((s, face, face.measure(&s.item.xf[0]).1));
            }
        }
        // Where bodies were cut their numbers are higher than all others. All those faces lie in one plane: where a body is in another
        // the smaller one is what one wants to see, so each is a little nearer than all that are larger.
        let cuts = looks.len() as u32;
        faces.sort_by(|a, b| b.2.total_cmp(&a.2));
        let step = NEARER.min(0.5 / faces.len().max(1) as f32);
        for (k, (s, face, _)) in faces.iter().enumerate() {
            let first = looks.len() as u32;
            looks.extend(s.looks.iter().map(|l| Look { tone: tones::filled(&l.tone), hides: 1.0 }));
            let place = view.nearer(k as f32 * step) * s.item.xf[0];
            plate.take(face, &place, |t| Some((first + s.slot(face, t) as u32).min(u16::MAX as u32)), true, &mut layers[0]);
        }
        let blocks = layers[0].blocks();
        Painter { w, h, clear: style.clear, layers, shadow: None, paints: Paints::new(&looks, cuts, view.depth(w)), marks: vec![], band: vec![0; ROWS * blocks * BYTES], inked: [vec![0.0; blocks + 2], vec![0.0; blocks + 2]] }
    }

    /// Have a soft shadow below what stands on the ground or hangs over it.
    fn ground(&mut self, scene: &Scene, view: &View) {
        self.shadow = Shadow::new(scene, view, self.w, self.h);
    }

    /// Have something written over the picture.
    fn write(&mut self, mark: Mark) {
        self.marks.push(mark);
    }

    /// Bytes of a pixel: red, green and blue, and how much it covers if where nothing is shall be clear.
    pub fn bytes(&self) -> usize {
        if self.clear { 4 } else { 3 }
    }

    /// Paint the next `ROWS` rows, or as many as there still are, into `out`, where one begins every `stride` bytes. After the last ones it
    /// lets go of all that it was painted from.
    pub fn paint(&mut self, out: &mut [u8], stride: usize) {
        let mut rows = None;
        self.layers.iter_mut().for_each(|l| rows = l.band());
        let Some(rows) = rows else { return };
        self.inked.swap(0, 1);
        self.inked[1].fill(0.0);
        // What shows of black and of white behind it tells how much a pixel covers.
        let grounds = [[0.0, 0.0, 0.0, 1.0], [1.0; 4]];
        for (k, ground) in if self.clear { &grounds[..] } else { &[NOWHERE] }.iter().enumerate() {
            self.paints.lay_on(*ground);
            self.strip(&rows, k == 0);
            let wide = self.layers[0].blocks() * BYTES;
            for (row, out) in rows.clone().zip(out.chunks_mut(stride)) {
                let own = &mut self.band[row % ROWS * wide..][..self.w * 3];
                self.marks.iter().for_each(|m| m.lay(row, own));
                if self.clear {
                    out.chunks_exact_mut(4).zip(own.chunks_exact(3)).for_each(|(px, c)| if k == 0 { px[..3].copy_from_slice(c) } else { uncover(px, c) });
                } else {
                    out[..self.w * 3].copy_from_slice(own);
                }
            }
        }
        if rows.end == self.h {
            self.layers.clear();
        }
    }

    /// Paint these rows side by side. If they are painted for the `first` time it is found out how much ink there is on them.
    fn strip(&mut self, rows: &Range<usize>, first: bool) {
        let blocks = self.layers[0].blocks();
        let share = if first { 1.0 / rows.len() as f32 } else { 0.0 };
        for row in rows.clone() {
            self.row(row, 0..blocks, Fx8::one(), share);
        }
        // Beyond the edges of the picture it goes on like that.
        let [above, own] = &mut self.inked;
        (own[0], own[blocks + 1]) = (own[1], own[blocks]);
        if rows.start == 0 {
            above.copy_from_slice(own);
        }
        for k in 0..blocks {
            let near = [0, 1].map(|b| from_fn(|l| self.inked[b][k + l]));
            if strength(near, 0).min(strength(near, ROWS - 1)).least() < 1.0 {
                rows.clone().for_each(|row| self.row(row, k..k + 1, strength(near, row % ROWS), 0.0));
            }
        }
    }

    /// Paint these blocks of a row with ink that is so strong, and keep in mind how much of it there was: the row has that `share` of
    /// all that are counted together.
    #[inline(always)]
    fn row(&mut self, row: usize, of: Range<usize>, strong: Fx8, share: f32) {
        self.paints.begin(row);
        let place = self.layers[0].row(row);
        let mut k = of.start;
        while k < of.end {
            let (count, inked) = self.solid(row, place, k..of.end, strong);
            self.inked[1][k + 1] += inked * share;
            k += count;
        }
        if self.shadow.is_some() {
            self.darken(row, place, of.clone());
        }
        self.veils(row, place, of, strong, share);
    }

    /// Paint the first of these blocks of a row, or as many as show the same piece and nothing else. Tells how many those are, and
    /// which share of the samples has ink on it.
    #[inline(always)]
    fn solid(&mut self, row: usize, place: Row, of: Range<usize>, strong: Fx8) -> (usize, f32) {
        let raster = &mut self.layers[0];
        let (k, first) = (of.start, (row % ROWS * raster.blocks() + of.start) * BYTES);
        let (count, piece) = raster.run(place, k, self.paints.depth);
        let count = count.min(of.len());
        let to = &mut self.band[first..first + count.max(1) * BYTES];
        if count == 0 {
            return (1, self.paints.edged(&raster.around(place, k), strong, to));
        }
        if piece.flat && !self.paints.is_cut(piece.what) {
            self.paints.run(piece.what, to);
        } else {
            to.chunks_exact_mut(BYTES).zip(k..).for_each(|(to, k)| self.paints.even(piece.pixels((k * LANES) as f32, row as f32), to));
        }
        (count, 0.0)
    }

    /// Lay the shadow on the ground over what these blocks have of it.
    fn darken(&mut self, row: usize, place: Row, of: Range<usize>) {
        let (raster, Some(shadow)) = (&self.layers[0], &self.shadow) else { return };
        for k in of {
            let bare = raster.bare(place, k);
            if let Some(dark) = Fx8::zero().lt(bare).any().then(|| shadow.at(k * LANES, row)).flatten() {
                let first = (row % ROWS * raster.blocks() + k) * BYTES;
                dim(&mut self.band[first..first + BYTES], dark * bare);
            }
        }
    }

    /// Lay what one sees through over these blocks, in each of them what is farthest away first.
    #[inline(always)]
    fn veils(&mut self, row: usize, place: Row, of: Range<usize>, strong: Fx8, share: f32) {
        let (solid, clear) = self.layers.split_at_mut(1);
        // Up to which block each layer has nothing.
        let mut bare = [of.start; DEEP];
        let mut k = of.start;
        while k < of.end {
            let (mut there, mut count) = ([(0.0, 0); DEEP], 0);
            for (layer, bare) in bare.iter_mut().enumerate().take(clear.len()).filter(|b| *b.1 <= k) {
                let (blocks, piece) = clear[layer].run(place, k, self.paints.depth);
                if blocks > 0 && piece.what == 0 {
                    *bare = k + blocks;
                } else {
                    there[count] = (clear[layer].samples(place, k).nearest(), layer);
                    count += 1;
                }
            }
            if count == 0 {
                k = bare[..clear.len()].iter().fold(of.end, |k, b| k.min(*b));
                continue;
            }
            there[..count].sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let first = (row % ROWS * solid[0].blocks() + k) * BYTES;
            for (_, layer) in &there[..count] {
                let near = &solid[0].samples(place, k).near;
                let inked = self.paints.over(&clear[*layer].around(place, k), near, strong, &mut self.band[first..first + BYTES]);
                self.inked[1][k + 1] += inked * share;
            }
            k += 1;
        }
    }
}

/// A pixel has the colour it had before black, and `white` is what it had before white: make it what it is by itself, and add how
/// much it covers.
fn uncover(px: &mut [u8], white: &[u8]) {
    let covers = 255 - white[1].saturating_sub(px[1]) as u32;
    px[..3].iter_mut().for_each(|v| *v = ((*v as u32 * 255 + covers / 2) / covers.max(1)).min(255) as u8);
    px[3] = covers as u8;
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Xf};
    use em_field::Graph;
    use em_geo::{shapes, Shape};
    use em_scene::{Item, Material, Slot};
    use std::sync::Arc;

    /// Something of a colour, moved to its place.
    pub(crate) fn thing(mesh: Mesh, place: Xf, colour: [f32; 3]) -> Item {
        holed(mesh, place, colour, 1.0)
    }

    /// The same if holes in it let something through.
    fn holed(mesh: Mesh, place: Xf, [r, g, b]: [f32; 3], opacity: f32) -> Item {
        let mut graph = Graph::default();
        let c = [r, g, b, opacity].map(|v| graph.k(v));
        let made = Material { program: graph.compile(&c), slots: vec![Slot::ColorR, Slot::ColorG, Slot::ColorB, Slot::Opacity], ..Material::default() };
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
        styled(items, view, &Style::default())
    }

    fn styled(items: Vec<Item>, view: View, style: &Style) -> Vec<[u8; 3]> {
        let mut painter = Painter::new(&Scene { items, ..Scene::default() }, view, style, W, H);
        let mut all = vec![0; W * H * 3];
        all.chunks_mut(ROWS * W * 3).for_each(|band| painter.paint(band, W * 3));
        all.as_chunks().0.to_vec()
    }

    const RED: [f32; 3] = [0.6, 0.02, 0.02];
    const BLUE: [f32; 3] = [0.02, 0.02, 0.6];

    fn is_red(c: [u8; 3]) -> bool {
        c[0] > 90 && c[0] > c[2].saturating_mul(2)
    }
    fn is_blue(c: [u8; 3]) -> bool {
        c[2] > 90 && c[2] > c[0].saturating_mul(2)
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
    fn only_what_is_in_the_picture_needs_memory() {
        let at = |z: f32| thing(cube(10.0), Xf::translate(V3::Z * z), RED);
        let of = |items: Vec<Item>| Painter::weight(&Scene { items, ..Scene::default() }, from(60.0), W, H);
        let one = of(vec![at(0.0)]);
        assert!(one > 0 && of(vec![at(0.0), at(-90.0)]) == 2 * one, "every copy has its own corners");
        assert_eq!(of(vec![at(0.0), at(200.0), Item { off_camera: true, ..at(0.0) }]), one, "one is behind the camera, and one it does not see");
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

    /// Where the surface of a body faces inwards, around a hollow in it or because it lies inside out, it is one all the same.
    #[test]
    fn a_cut_fills_whatever_encloses_something() {
        let mut inwards = cube(20.0);
        inwards.tri.iter_mut().for_each(|t| t.swap(0, 1));
        inwards.n.iter_mut().for_each(|n| *n = -*n);
        inwards.transform(&Xf::translate(v3(0.0, 10.0, 0.0)));
        // Where in the middle row one sees the pale face of a cut. There a pixel is .75 cm wide.
        let pale = |mesh: Mesh| -> Vec<bool> {
            let all = styled(vec![thing(mesh, Xf::translate(v3(0.0, -20.0, 0.0)), RED)], from(60.0), &Style { cut: Some((V3::Z, 0.0)), ..Style::default() });
            [44, 58, 72, 80, 88, 102, 116].map(|x| (0..3).any(|k| all[H / 2 * W + x + k][1] > 100 && all[H / 2 * W + x + k] != all[0])).to_vec()
        };
        assert_eq!(pale(inwards.clone()), [false, false, true, true, true, false, false]);
        let mut hollow = cube(40.0);
        hollow.append(&inwards);
        assert_eq!(pale(hollow), [false, true, false, false, false, true, false]);
        // What is open has no inside.
        assert_eq!(pale(cube(40.0).part(|t| t != 0)), [false; 7]);
    }

    /// Half a block with a hole in it, seen from in front.
    #[test]
    fn a_cut_takes_away_what_is_before_it_and_fills_the_rest() {
        let ring = |s: f32| vec![(-s, -s), (s, -s), (s, s), (-s, s)];
        let pipe = || shapes::extrude(&ring(20.0), &[ring(10.0)], 40.0, 0.0);
        let far = || thing(cube(8.0), Xf::translate(v3(0.0, -4.0, -40.0)), BLUE);
        let of = |cut: Option<(V3, f32)>| styled(vec![thing(pipe(), Xf::translate(v3(0.0, -20.0, 0.0)), RED), far()], from(60.0), &Style { cut, ..Style::default() });
        let (whole, half) = (of(None), of(Some((V3::Z, 0.0))));
        let row = |all: &[[u8; 3]]| all[H / 2 * W..(H / 2 + 1) * W].to_vec();
        // The front of the block is 40 away and 20 wide on either side, the cut 60 away: a pixel is a 80th of that.
        let (a, b) = (row(&whole), row(&half));
        assert!(a[45..115].iter().all(|c| is_red(*c)), "{a:?}");
        // The face of a wall is pale and hatched: every eighth pixel is darker.
        let wall = &b[56..64];
        let light = wall.iter().filter(|c| c[0] > 200 && c[1] > 100).count();
        assert!(light == 7 && wall.iter().any(|c| c[0] < 160), "{wall:?}");
        // Between two of them one sees the wall at the back from within, and nothing of what stands behind that.
        assert!(b[72..88].iter().all(|c| is_red(*c)) && !b.iter().any(|c| is_blue(*c)), "{b:?}");
        assert!(b[..50].iter().all(|c| *c == whole[0]));
        // From behind the other half is taken away, and a plane that passes by takes nothing.
        let behind = View { eye: Xf::translate(v3(0.0, 0.0, -60.0)) * Xf::rotate(V3::Y, std::f32::consts::PI), lines: Lines::Meeting(1.0) };
        let back = styled(vec![thing(pipe(), Xf::translate(v3(0.0, -20.0, 0.0)), RED)], behind, &Style { cut: Some((V3::Z, 0.0)), ..Style::default() });
        assert!(row(&back)[56..64].iter().filter(|c| c[0] > 200 && c[1] > 100).count() == 7);
        assert!(of(Some((V3::Z, 50.0))) == whole);
    }

    /// The faces of a cut all lie in one plane. Of a thing in another one that of the smaller is seen, from wherever one looks.
    #[test]
    fn what_is_in_something_shows_where_both_are_cut() {
        let large = || thing(cube(40.0), Xf::translate(v3(0.0, -20.0, 0.0)), RED);
        let small = || thing(cube(12.0), Xf::translate(v3(5.0, -9.0, 0.0)), BLUE);
        let aslant = Xf::translate(v3(0.0, 0.0, -80.0)) * Xf::rotate(V3::X, 0.4) * Xf::rotate(V3::Y, -0.6);
        for (eye, lines) in [(aslant, Lines::Meeting(0.6)), (aslant, Lines::Parallel(48.0, 160.0)), (Xf::translate(v3(0.0, 0.0, -80.0)), Lines::Parallel(48.0, 160.0))] {
            let see = |items: Vec<Item>| styled(items, View { eye, lines }, &Style { cut: Some((V3::Z, 0.0)), ..Style::default() });
            let (alone, both) = (see(vec![small()]), see(vec![large(), small()]));
            assert!(both == see(vec![small(), large()]));
            // Only the face is so pale, and at its edges it is mixed with what is beside it.
            let pale = |k: usize| alone[k][0] > 90 && alone[k][2] > alone[k][0].saturating_add(30);
            let face: Vec<usize> = (W..W * (H - 1)).filter(|k| [k - W, k - 1, *k, k + 1, k + W].iter().all(|k| pale(*k))).collect();
            let seen = face.iter().filter(|k| both[**k] == alone[**k]).count();
            assert!(face.len() > 100 && seen == face.len(), "{seen} of {} pixels of it are seen", face.len());
        }
    }

    #[test]
    fn wires_run_along_every_triangle() {
        let see = |wires: bool| styled(vec![thing(cube(40.0), Xf::translate(v3(0.0, -20.0, 0.0)), RED)], from(60.0), &Style { wires, ..Style::default() });
        let (plain, wired) = (see(false), see(true));
        // The front is two triangles: from corner to corner, 80 pixels wide and high, runs a line, and it is the only one.
        for y in 10..80 {
            let new: Vec<usize> = (45..115).filter(|x| plain[y * W + x] != wired[y * W + x]).collect();
            assert!((1..4).contains(&new.len()) && new.last().unwrap() - new[0] < 3, "row {y}: {new:?}");
        }
    }

    /// However many things there are, each keeps its colour, and lines run along its triangles if they are wanted.
    #[test]
    fn numbers_do_not_run_out() {
        let straw = Arc::new(Shape::new(cube(0.4)));
        let block = || thing(cube(40.0), Xf::translate(v3(0.0, -20.0, -20.0)), RED);
        let see = |count: usize, wires: bool| {
            let one = thing(cube(0.4), Xf::ID, BLUE);
            let heap = (0..count).map(|_| Item { shape: straw.clone(), xf: [Xf::translate(v3(-80.0, 40.0, -60.0)); 2], ..one.clone() });
            styled(heap.chain([block()]).collect(), from(60.0), &Style { wires, ..Style::default() })
        };
        let row = |all: &[[u8; 3]]| all[H / 2 * W + 60..H / 2 * W + 100].to_vec();
        assert!(row(&see(66_000, false)).iter().all(|c| is_red(*c)));
        let wired = row(&see(1, true));
        assert!(wired != row(&see(1, false)));
        assert_eq!(row(&see(9_000, true)), wired);
    }

    /// From pixel to pixel a thin pipe turns away as far as the two sides of a block, but it does so evenly.
    #[test]
    fn what_is_round_has_no_lines_on_it() {
        let see = |mesh: Mesh| {
            let all = painted(vec![thing(mesh, Xf::rotate(V3::Y, 0.6) * Xf::translate(v3(0.0, -20.0, 0.0)), RED)], from(60.0));
            all[H / 2 * W + W / 2 - 2..H / 2 * W + W / 2 + 2].to_vec()
        };
        let pipe = see(shapes::lathe(&[(0.0, 0.0), (2.3, 0.0), (2.3, 40.0), (0.0, 40.0)], 48));
        assert!(pipe.iter().all(|c| is_red(*c)), "{pipe:?}");
        let block = see(shapes::rounded_box(v3(3.6, 40.0, 3.6), 0.0, 1));
        assert!(block.iter().any(|c| is_ink(*c)), "{block:?}");
    }

    /// Something rough has as much ink on it where it runs out of the picture as anywhere.
    #[test]
    fn what_is_uneven_is_no_darker_at_the_edges() {
        // Its corners are a pixel apart from each other, and none of them lies as high as the next.
        let (wide, high) = (200i32, 120i32);
        let rise = |x: i32, y: i32| (em_base::hash::mix32((y * 1000 + x) as u32) & 1023) as f32 / 1023.0;
        let mut mesh = Mesh::default();
        for (y, x) in (0..high).flat_map(|y| (0..wide).map(move |x| (y, x))) {
            mesh.p.push(v3((x - wide / 2) as f32, (y - high / 2) as f32, rise(x, y)));
            mesh.n.push(v3(rise(x - 1, y) - rise(x + 1, y), rise(x, y - 1) - rise(x, y + 1), 2.0).norm());
            if x + 1 < wide && y + 1 < high {
                let a = (y * wide + x) as u32;
                let (b, c, d) = (a + 1, a + 1 + wide as u32, a + wide as u32);
                mesh.tri.extend([[a, b, c], [a, c, d]]);
            }
        }
        let all = painted(vec![thing(mesh, Xf::ID, RED)], from(80.0));
        let mean = |of: &dyn Fn(usize, usize) -> bool| {
            let some: Vec<f32> = (0..W * H).filter(|k| of(k % W, k / W)).map(|k| all[k][0] as f32).collect();
            some.iter().sum::<f32>() / some.len() as f32
        };
        let inside = mean(&|x, y| (10..W - 10).contains(&x) && (10..H - 10).contains(&y));
        for k in 0..3 {
            for (edge, name) in [(mean(&|_, y| y == k), "row"), (mean(&|x, _| x == k), "column")] {
                assert!((edge - inside).abs() < 0.05 * inside, "{edge} in {name} {k}, {inside} inside");
            }
        }
    }

    /// Threads side by side, each of them less than a pixel wide: one sees their colour and not only ink.
    #[test]
    fn lines_too_close_to_be_told_apart_fade() {
        let of = |step: f32| {
            let threads = (0..(40.0 / step) as usize).map(|k| thing(shapes::rounded_box(v3(0.7 * step, 40.0, 1.0), 0.0, 1), Xf::translate(v3((k as f32 + 0.5) * step - 20.0, -20.0, 0.0)), RED));
            painted(threads.collect(), from(60.0))
        };
        let mean = |all: &[[u8; 3]]| {
            let part = (20..70).flat_map(|y| all[y * W + 55..y * W + 105].iter());
            part.map(|c| c[0] as f32).sum::<f32>() / 2500.0
        };
        // A pixel is 0.75 cm there.
        let (wide, fine) = (mean(&of(8.0)), mean(&of(0.8)));
        assert!(fine > 0.75 * wide, "{fine} of {wide}");
        // Where they run out of the picture they are no darker.
        let threads = (0..200).map(|k| thing(shapes::rounded_box(v3(0.55, 200.0, 1.0), 0.0, 1), Xf::translate(v3((k as f32 - 100.0) * 0.8, -100.0, 0.0)), RED));
        let all = painted(threads.collect(), from(60.0));
        let (columns, rows) = (|x: usize| x % W, |y: usize| y / W);
        let mean = |of: &dyn Fn(usize) -> bool| {
            let some: Vec<f32> = (0..W * H).filter(|k| of(*k)).map(|k| all[k][0] as f32).collect();
            some.iter().sum::<f32>() / some.len() as f32
        };
        let inside = mean(&|k| (20..W - 20).contains(&columns(k)) && (20..H - 20).contains(&rows(k)));
        for (edge, name) in [(mean(&|k| rows(k) < 2), "above"), (mean(&|k| rows(k) >= H - 2), "below"), (mean(&|k| columns(k) < 4), "left"), (mean(&|k| columns(k) >= W - 4), "right")] {
            assert!((edge - inside).abs() < 0.12 * inside, "{edge} {name}, {inside} inside");
        }
    }

    /// Three boxes in one another, each of which hides four tenths of what is behind it, and something red in the middle.
    #[test]
    fn one_sees_through_what_is_clear() {
        let block = |side: f32, z: f32, hides: f32| holed(cube(side), Xf::translate(v3(0.0, -0.5 * side, z)), [0.6, 0.6, 0.6], hides);
        let red = || thing(cube(6.0), Xf::translate(v3(0.0, -3.0, 0.0)), RED);
        let of = |items: Vec<Item>| painted(items, from(60.0));
        let (bare, one) = (of(vec![red()]), of(vec![red(), block(20.0, 0.0, 0.4)]));
        let all = of(vec![red(), block(20.0, 0.0, 0.4), block(40.0, 0.0, 0.4), block(30.0, 0.0, 0.4)]);
        let hidden = of(vec![red(), block(20.0, 0.0, 1.0)]);
        let middle = H / 2 * W + W / 2;
        let grey = hidden[middle][1] as f32;
        for (veiled, times) in [(&one, 1), (&all, 3)] {
            let left = 0.6f32.powi(times);
            for k in 0..3 {
                let wanted = bare[middle][k] as f32 * left + grey * (1.0 - left);
                assert!((veiled[middle][k] as f32 - wanted).abs() < 6.0, "{:?} through {times}, {wanted} wanted", veiled[middle]);
            }
        }
        // Lines run along the edges of each of them, left and right: that of the outer one is 40 away from the middle.
        let line = |x: usize| (x - 1..=x + 1).any(|x| is_ink(all[H / 2 * W + x]));
        assert!(line(W / 2 - 40) && line(W / 2 + 40) && !line(W / 2 - 34), "{:?}", &all[H / 2 * W + 30..H / 2 * W + 60]);
        // What stands in front of it is not touched.
        let before = of(vec![thing(cube(6.0), Xf::translate(v3(0.0, -3.0, 30.0)), RED), block(20.0, 0.0, 0.4)]);
        assert!(is_red(before[middle]) && before[middle] == of(vec![thing(cube(6.0), Xf::translate(v3(0.0, -3.0, 30.0)), RED)])[middle]);
    }

    /// A pane does not take away what is clear behind it, and where two such things meet the nearer one is laid over the other.
    #[test]
    fn clear_things_show_behind_one_another() {
        let pane = |turned: f32, z: f32| holed(shapes::rounded_box(v3(70.0, 40.0, 1.0), 0.0, 1), Xf::translate(v3(0.0, -20.0, z)) * Xf::rotate(V3::Y, turned), BLUE, 0.5);
        let block = || holed(cube(16.0), Xf::translate(v3(0.0, -8.0, 0.0)), RED, 0.5);
        let middle = |items: Vec<Item>| painted(items, from(60.0))[H / 2 * W + W / 2].map(|v| v as i32);
        let (alone, behind, before) = (middle(vec![pane(0.0, 20.0)]), middle(vec![pane(0.0, 20.0), block()]), middle(vec![pane(0.0, -20.0), block()]));
        assert!(behind[0] < alone[0] - 10 && behind[2] < alone[2] - 30, "{behind:?} with a block behind the pane, {alone:?} without");
        assert!(before[0] > behind[0] + 25 && before[2] < behind[2] - 25, "{before:?} with the block in front, {behind:?} behind");
        // One end of this pane is nearer than all of the block, and what the block stands before is farther away.
        let askew = middle(vec![pane(0.9, -15.0), block()]);
        assert!((0..3).all(|k| (askew[k] - before[k]).abs() < 25), "{askew:?} where the pane is askew, {before:?} where it is not");
        // Of too many the last ones share a layer, and only the nearest of those is seen.
        let many = |count: usize| middle((0..count).map(|k| holed(cube(20.0), Xf::translate(v3(0.0, -10.0, -30.0 * k as f32)), [0.0; 3], 0.2)).collect())[1] as f32;
        let (ground, own) = (many(0), (many(1) - 0.8 * many(0)) / 0.2);
        for (count, seen) in [(3, 3), (DEEP, DEEP), (DEEP + 4, DEEP)] {
            let wanted = own + (ground - own) * 0.8f32.powi(seen as i32);
            assert!((many(count) - wanted).abs() < 6.0, "{} through {count}, {wanted} wanted", many(count));
        }
    }

    /// Laid on the ground that a picture has otherwise, one with a clear ground is the same.
    #[test]
    fn a_picture_can_have_a_clear_ground() {
        let items = || vec![thing(cube(20.0), Xf::translate(v3(-20.0, -10.0, 0.0)), RED), holed(cube(20.0), Xf::translate(v3(20.0, -10.0, 0.0)), [0.1, 0.5, 0.1], 0.4)];
        let scene = Scene { items: items(), ..Scene::default() };
        let mut painter = Painter::new(&scene, from(60.0), &Style { clear: true, ..Style::default() }, W, H);
        painter.write(Mark::new(&vec![vec![[10.0, 10.5], [60.0, 10.5]]], 10.0, W, H));
        let mut all = vec![0; W * H * 4];
        all.chunks_mut(ROWS * W * 4).for_each(|band| painter.paint(band, W * 4));
        let mut same = Painter::new(&scene, from(60.0), &Style::default(), W, H);
        same.write(Mark::new(&vec![vec![[10.0, 10.5], [60.0, 10.5]]], 10.0, W, H));
        let mut plain = vec![0; W * H * 3];
        plain.chunks_mut(ROWS * W * 3).for_each(|band| same.paint(band, W * 3));
        for (k, (px, c)) in all.chunks(4).zip(plain.chunks(3)).enumerate() {
            let covers = px[3] as f32 / 255.0;
            for l in 0..3 {
                let laid = px[l] as f32 * covers + 255.0 * NOWHERE[l] * (1.0 - covers);
                assert!((laid - c[l] as f32).abs() < 3.0, "{} {}: {px:?} for {c:?}", k % W, k / W);
            }
        }
        let covers = |x: usize, y: usize| all[(y * W + x) * 4 + 3];
        assert_eq!((covers(W - 1, H - 1), covers(W / 2 - 32, H / 2)), (0, 255));
        assert!(covers(W / 2 + 32, H / 2).abs_diff(102) < 2 && covers(30, 10) == 255);
    }

    /// Where dense lines beside it make a part of the picture be painted again it stays where it was.
    #[test]
    fn what_is_clear_stays_there_beside_dense_lines() {
        let pane = || holed(cube(40.0), Xf::translate(v3(10.0, -20.0, 0.0)), [0.6, 0.6, 0.6], 0.4);
        let threads = (0..50).map(|k| thing(shapes::rounded_box(v3(0.5, 40.0, 1.0), 0.0, 1), Xf::translate(v3(k as f32 * 0.8 - 52.0, -20.0, 20.0)), RED));
        let (alone, beside) = (painted(vec![pane()], from(60.0)), painted(threads.chain([pane()]).collect(), from(60.0)));
        for y in 0..H {
            assert_eq!(alone[y * W + 90..(y + 1) * W], beside[y * W + 90..(y + 1) * W], "row {y}");
        }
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
