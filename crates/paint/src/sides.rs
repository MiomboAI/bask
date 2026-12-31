//! Things seen from their sides, as in a drawing: the lines of sight run side by side, so that what is as long as something else
//! is so in the picture too, however far away it is.

use crate::clouds::flames;
use crate::marks::{text, Mark};
use crate::view::{Lines, View};
use crate::{Painter, Style};
use em_base::{v3, Aabb, Xf, LANES, V3, V3x8};
use em_scene::Scene;
use std::array::from_fn;

/// From where one looks.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Side {
    Front,
    Right,
    Back,
    Left,
    Top,
    Bottom,
    /// From in front, a little to the right and above.
    Corner,
}

impl Side {
    pub const ALL: [(&str, Side); 7] = [
        ("front", Side::Front),
        ("right", Side::Right),
        ("back", Side::Back),
        ("left", Side::Left),
        ("top", Side::Top),
        ("bottom", Side::Bottom),
        ("corner", Side::Corner),
    ];

    pub fn named(name: &str) -> Option<Side> {
        Side::ALL.iter().find(|s| s.0 == name).map(|s| s.1)
    }

    pub fn name(self) -> &'static str {
        Side::ALL.iter().find(|s| s.1 == self).expect("every side has a name").0
    }

    /// What of the world lies to the right in the picture, what is up in it, and what comes towards whoever looks.
    fn axes(self) -> [V3; 3] {
        let (x, y, z) = (V3::X, V3::Y, V3::Z);
        match self {
            Side::Front => [x, y, z],
            Side::Right => [-z, y, x],
            Side::Back => [-x, y, -z],
            Side::Left => [z, y, -x],
            Side::Top => [x, -z, y],
            Side::Bottom => [x, z, -y],
            Side::Corner => {
                // Not from where the three sides of a box look alike, and its far corner hides behind the near one.
                let (across, up) = (0.56f32.sin_cos(), 0.46f32.sin_cos());
                let to = v3(across.0 * up.1, up.0, across.1 * up.1);
                let right = v3(across.1, 0.0, -across.0);
                [right, to.cross(right), to]
            }
        }
    }

    /// From the world to that of an eye, with its place yet to be found.
    fn turn(self) -> Xf {
        let [r, u, t] = self.axes();
        Xf { x: v3(r.x, u.x, t.x), y: v3(r.y, u.y, t.y), z: v3(r.z, u.z, t.z), o: V3::ZERO }
    }
}

/// How far what is in a scene reaches along the axes that `to` puts it to.
pub fn extent(scene: &Scene, to: &Xf) -> Aabb {
    let there = scene.items.iter().filter(|i| !i.off_camera && !i.shape.mesh.p.is_empty());
    there.fold(Aabb::EMPTY, |all, i| {
        let m = *to * i.xf[0];
        let around = i.shape.bounds().transformed(&m);
        if all.union(&around) == all {
            return all;
        }
        let (p, axes) = (&i.shape.mesh.p, [m.x, m.y, m.z, m.o].map(V3x8::splat));
        let (mut lo, mut hi) = (V3x8::splat(all.lo), V3x8::splat(all.hi));
        for first in (0..p.len()).step_by(LANES) {
            let q = V3x8::load_at(p, &from_fn(|l| (first + l).min(p.len() - 1) as u32));
            let q = axes[0] * q.x + axes[1] * q.y + axes[2] * q.z + axes[3];
            (lo, hi) = (lo.min(q), hi.max(q));
        }
        let (lo, hi) = (lo.to_lanes(), hi.to_lanes());
        Aabb { lo: lo.into_iter().fold(all.lo, V3::min), hi: hi.into_iter().fold(all.hi, V3::max) }
    })
}

/// Pictures of the same things from several sides, each as large as it can be.
pub struct Sides {
    views: Vec<(Side, View)>,
    /// What holds all of it.
    pub all: Aabb,
    w: usize,
    h: usize,
}

/// How high capitals are in a picture so many pixels high.
pub fn letters(h: usize) -> f32 {
    (h as f32 / 36.0).clamp(8.0, 20.0)
}

impl Sides {
    /// All that is in `scene`, in a picture `w` by `h` pixels large for each of `sides`; or if `part` is not empty that part of
    /// it: how much larger, and how far to the right and above of the middle, in halves of the picture.
    pub fn new(sides: &[Side], scene: &Scene, part: &[f32], w: usize, h: usize) -> Sides {
        let at = |k: usize, or: f32| part.get(k).copied().unwrap_or(or);
        let (times, aside, above) = (at(0, 1.0), at(1, 0.0), at(2, 0.0));
        // Room around it, and below it for what is written there.
        let edge = 0.8 * letters(h);
        let (wide, high, below) = (w as f32 - 2.0 * edge, h as f32 - 4.0 * edge, 3.0 * edge);
        // A flame belongs to what burns. Smoke goes out of the picture, or the rest would be small below it.
        let flames = flames(scene);
        let reach = |to: Xf| flames.iter().fold(extent(scene, &to), |all, (b, place)| all.union(&b.transformed(&(to * *place))));
        let seen: Vec<(Side, Aabb)> = sides.iter().map(|s| (*s, reach(s.turn()))).collect();
        // How many cm of it are a pixel.
        let fits = |b: &Aabb| (b.size().x / wide).max(b.size().y / high).max(1e-6);
        let widest = seen.iter().filter(|s| s.0 != Side::Corner).map(|s| fits(&s.1)).fold(0.0, f32::max);
        let view = |side: Side, b: Aabb| {
            // As large from one side as from the other, so that one can compare them, unless there would be little to see.
            let own = fits(&b);
            let pixel = if side != Side::Corner && own * 3.0 > widest { widest } else { own };
            let (middle, deep) = (b.center(), b.size().z);
            let (half, up) = (V3::new(w as f32, h as f32, 0.0) * 0.5 * pixel, 0.5 * (below - edge) * pixel);
            let to = v3(-middle.x - aside * half.x, up - middle.y - above * half.y, -b.hi.z);
            (side, View { eye: Xf::translate(to) * side.turn(), lines: Lines::Parallel(half.x / times, deep + pixel) })
        };
        Sides { all: extent(scene, &Xf::ID), views: seen.into_iter().map(|(s, b)| view(s, b)).collect(), w, h }
    }

    /// How far the surface of something in a box may be from its place before anybody sees it from any side.
    pub fn leeway(&self, b: &Aabb) -> f32 {
        self.views.iter().map(|v| v.1.leeway(b, self.w, self.h)).fold(f32::INFINITY, f32::min)
    }

    /// How much memory the things of `scene` take in all these pictures, in bytes.
    pub fn weight(&self, scene: &Scene) -> usize {
        self.views.iter().map(|v| Painter::weight(scene, v.1, self.w, self.h)).sum()
    }

    /// The pictures, in the order in which the sides were given, each with its name and a scale below it, and with those of `things`.
    pub fn painters(&self, scene: &Scene, style: &Style, things: &[(String, Aabb)]) -> Vec<Painter> {
        self.views.iter().map(|(side, view)| {
            let mut painter = Painter::new(scene, *view, style, self.w, self.h);
            // What is cut open does not cast that of the whole, and a clear ground has none.
            if *side == Side::Corner && style.cut.is_none() && !style.clear {
                painter.ground(scene, view);
            }
            if !things.is_empty() {
                painter.name(things, scene, *view, style);
            }
            let high = letters(self.h);
            let (edge, line) = (0.8 * high, self.h as f32 - 0.9 * high);
            let (mut lines, _) = text([edge, line], high, side.name());
            if *side != Side::Corner {
                // Seen from a corner nothing is as long as it is.
                let end = self.w as f32 - edge;
                let pixel = 2.0 * view.half() / self.w as f32;
                let (long, told) = round(0.4 * self.w as f32 * pixel);
                let from = end - long / pixel;
                let (own, wide) = text([0.0, line], high, &told);
                let level = line - 0.5 * high;
                let tick = |x: f32| vec![[x, level - 0.4 * high], [x, level + 0.4 * high]];
                lines.extend(own.into_iter().map(|l| l.into_iter().map(|p| [p[0] + from - 0.7 * high - wide, p[1]]).collect()));
                lines.extend([vec![[from, level], [end, level]], tick(from), tick(end)]);
            }
            painter.write(Mark::new(&lines, high, self.w, self.h));
            painter
        }).collect()
    }
}

/// The longest round length up to `most` cm, and how it is written.
fn round(most: f32) -> (f32, String) {
    let ten = 10f32.powf(most.log10().floor());
    let long = [5.0, 2.0, 1.0].map(|k| k * ten).into_iter().find(|l| *l <= most).unwrap_or(ten);
    let (unit, size) = if long > 99.0 { ("m", 100.0) } else if long > 0.99 { ("cm", 1.0) } else { ("mm", 0.1) };
    // In a unit that suits it, a round length has at most one digit that is not nothing.
    let count = long / size;
    let digits = (-count.log10().floor()).max(0.0) as usize;
    (long, format!("{count:.digits$} {unit}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clouds::tests::balls;
    use crate::tests::thing;
    use em_geo::shapes;

    const W: usize = 120;
    const H: usize = 100;

    /// A plate 8 cm wide, 1 cm high and 4 cm deep with a knob on its upper side, at the right and in front.
    fn plate() -> Scene {
        let block = |size: V3, x: f32, y: f32, z: f32| thing(shapes::rounded_box(size, 0.0, 1), Xf::translate(v3(x, y, z)), [0.6, 0.02, 0.02]);
        Scene { items: vec![block(v3(8.0, 1.0, 4.0), 20.0, 5.0, 7.0), block(v3(1.0, 1.0, 1.0), 23.5, 6.0, 8.5)], ..Scene::default() }
    }

    #[test]
    fn right_and_up_are_where_one_expects_them() {
        for (name, side) in Side::ALL {
            let [right, up, to] = side.axes();
            assert!((right.cross(up) - to).len() < 1e-5 && (right.len() - 1.0).abs() < 1e-5 && (to.len() - 1.0).abs() < 1e-5, "{name}");
            assert!(up.y > 0.8 || side == Side::Top || side == Side::Bottom, "{name}: {up:?}");
        }
        // Who looks at the right side has what is in front to the left.
        assert_eq!((Side::Right.axes()[0], Side::Top.axes()[1]), (-V3::Z, -V3::Z));
    }

    #[test]
    fn every_side_fills_its_picture_and_they_are_equally_large() {
        let sides = [Side::Front, Side::Right, Side::Top, Side::Corner];
        let of = Sides::new(&sides, &plate(), &[], W, H);
        assert!((of.all.size() - v3(8.0, 2.0, 4.0)).len() < 1e-4 && (of.all.center() - v3(20.0, 6.0, 7.0)).len() < 1e-4, "{:?}", of.all);
        for (side, view) in &of.views {
            let b = extent(&plate(), &view.eye);
            let pixel = 2.0 * view.half() / W as f32;
            let (x, y) = (b.size().x / pixel, b.size().y / pixel);
            assert!(b.lo.x >= -view.half() && b.hi.x <= view.half(), "{side:?}: {b:?}");
            assert!((b.center().x).abs() < 1e-4 && b.center().y > 0.0, "{side:?}: {b:?}");
            // The plate is 107.2 pixels wide, and that from all sides but the right one, from where it is half as deep.
            let wide = if *side == Side::Right { 53.6 } else { 107.2 };
            assert!((x - wide).abs() < 0.1 && y < H as f32 - 20.0, "{side:?}: {x} by {y}");
        }
        // What would be next to nothing at the same size is larger.
        let mut rod = plate();
        rod.items.truncate(1);
        rod.items[0].xf = [Xf::scale(v3(10.0, 1.0, 1.0)); 2];
        let of = Sides::new(&sides, &rod, &[], W, H);
        assert!(of.views[1].1.half() < 0.2 * of.views[0].1.half() && of.views[2].1.half() == of.views[0].1.half());
        // A part of it, twice as large: the right edge of what was seen is the right edge again.
        let near = |part: &[f32]| Sides::new(&[Side::Front], &plate(), part, W, H).views[0].1;
        let (all, part) = (near(&[]), near(&[2.0, 0.5, 0.0]));
        assert!((part.half() * 2.0 - all.half()).abs() < 1e-4 && (all.eye.o.x - all.half() - part.eye.o.x + part.half()).abs() < 1e-4);
    }

    /// A flame 12 cm large around 20, 5, 0, and smoke in the same place.
    #[test]
    fn a_flame_has_room_in_the_picture_and_smoke_goes_out_of_it() {
        let reaches = |emit: V3| {
            let of = Sides::new(&[Side::Front], &Scene { volumes: balls(emit).to_vec(), ..plate() }, &[], W, H);
            assert!((of.all.size() - v3(8.0, 2.0, 4.0)).len() < 1e-4, "the plate is as large as before");
            let view = &of.views[0].1;
            let [bottom, top] = [-6.0, 6.0].map(|y| view.eye.point(v3(20.0, 5.0 + y, 0.0)).y * W as f32 / H as f32);
            [bottom, top].map(|y| y.abs() < view.half())
        };
        assert_eq!((reaches(V3::ONE), reaches(V3::ZERO)), ([true; 2], [false; 2]));
    }

    /// It falls on the ground, and only seen from above that is not a line: beside the plate the picture is darker there.
    #[test]
    fn what_is_on_the_ground_has_a_soft_shadow_seen_from_a_corner() {
        let mut scene = plate();
        scene.items.iter_mut().for_each(|i| i.xf = i.xf.map(|x| Xf::translate(v3(0.0, -5.0, 0.0)) * x));
        // How many shades of the ground there are above what is written below the picture.
        let shades = |side: Side, style: &Style| {
            let mut painter = Sides::new(&[side], &scene, &[], W, H).painters(&scene, style, &[]).remove(0);
            let bytes = painter.bytes();
            let mut all = vec![0; W * H * bytes];
            all.chunks_mut(crate::ROWS * W * bytes).for_each(|band| painter.paint(band, W * bytes));
            let ground = all[..bytes].to_vec();
            let pale = |c: &[u8]| c[0] < ground[0] && c[0] > ground[0] - 60 && (0..3).all(|k| (c[k] as i32 * ground[0] as i32 / c[0] as i32 - ground[k] as i32).abs() < 3);
            all[..W * (H - 20) * bytes].chunks(bytes).filter(|c| pale(c)).count()
        };
        let (whole, open) = (Style::default(), Style { cut: Some((V3::X, 20.0)), ..Style::default() });
        let counts = [(Side::Corner, &whole), (Side::Front, &whole), (Side::Top, &whole), (Side::Corner, &open)].map(|(side, style)| shades(side, style));
        assert!(counts[0] > 200 && counts[1..].iter().all(|n| *n < 40), "{counts:?}");
    }

    #[test]
    fn a_picture_tells_its_side_and_its_scale() {
        for (most, long, told) in [(3.7, 2.0, "2 cm"), (0.06, 0.05, "0.5 mm"), (1.0, 1.0, "1 cm"), (740.0, 500.0, "5 m"), (0.99, 0.5, "5 mm"), (2.4e4, 2e4, "200 m"), (99.0, 50.0, "50 cm")] {
            let (l, t) = round(most);
            assert!((l - long).abs() < 1e-3 * long && t == told, "{most}: {l} {t}");
        }
        let scene = plate();
        let mut painters = Sides::new(&[Side::Front], &scene, &[], W, H).painters(&scene, &Style::default(), &[]);
        let mut all = vec![0; W * H * 3];
        all.chunks_mut(crate::ROWS * W * 3).for_each(|band| painters[0].paint(band, W * 3));
        let dark = |x: usize, y: usize| all[(y * W + x) * 3] < 90;
        // A pixel is 8 / 107.2 cm; the longest round length that is no more than 48 of them is 2 cm, 26.8 pixels.
        let bar: Vec<usize> = (0..W).filter(|x| dark(*x, 88)).collect();
        let last = *bar.last().unwrap();
        let first = *bar.iter().rev().zip(1..).take_while(|(x, k)| **x + k == last + 1).last().unwrap().0;
        assert!(last.abs_diff(113) < 2 && (last - first).abs_diff(27) < 3, "{first} to {last}: {bar:?}");
        assert!((6..34).any(|x| dark(x, 90)), "it has a name");
    }
}
