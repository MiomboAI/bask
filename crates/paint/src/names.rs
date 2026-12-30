//! What things are called, written where each of them shows.

use crate::marks::{text, Lines, Mark};
use crate::raster::Raster;
use crate::shown::{shown, Shown};
use crate::sides::letters;
use crate::view::{Plate, View};
use crate::{Painter, Style};
use em_base::Aabb;
use em_scene::Scene;

/// Where things show is found out in a picture that is no wider than this.
const SMALL: usize = 320;
/// The room that a name has on each side, in heights of its capital letters; so many of them a thing has to be high to be seen when
/// its name is written on it; and how much farther a name can be moved from a place that has no room for it.
const ROOM: f32 = 0.5;
const COVERED: f32 = 3.0;
const FAR: f32 = 2.2;
/// How much farther from the edge of a thing a place has to be to be as good as one that is a pixel nearer to its middle.
const ASIDE: f32 = 0.2;
/// A name does not seem to belong to another thing if no more than this share of it lies on that, or if the other one takes this
/// share of the picture, as a floor does.
const TOUCHES: f32 = 0.35;
const GROUND: f32 = 0.25;

/// Where a name is written: where its line begins, and the box it takes with the room around it.
struct Label {
    from: [f32; 2],
    around: [f32; 4],
}

impl Painter {
    /// Write the names of `things` over the picture of `scene` from `view`, each given with the box that it is in: on what is large
    /// and beside what is small. Where there is no room for one it is left out.
    pub fn name(&mut self, things: &[(String, Aabb)], scene: &Scene, view: View, style: &Style) {
        let (w, h) = (self.w, self.h);
        let less = w.div_ceil(SMALL).max(1);
        let (wide, deep) = (w / less, h / less);
        let mut there = vec![vec![]; things.len()];
        let layers = whose(things, scene, view, style, wide, deep);
        for numbers in &layers {
            let inside = inside(numbers, wide);
            for (at, n) in numbers.iter().enumerate().filter(|n| *n.1 > 0) {
                there[*n as usize - 1].push(Spot { at: [at % wide, at / wide].map(|v| (v as f32 + 0.5) * less as f32), inside: inside[at] * less as f32 });
            }
        }
        let mut order: Vec<usize> = (0..things.len()).filter(|&k| !there[k].is_empty()).collect();
        order.sort_by_key(|&k| (there[k].len(), k));
        let high = letters(h);
        let mut taken: Vec<Label> = vec![];
        for k in order {
            let long = text([0.0; 2], high, &things[k].0).1;
            // With its middle so far from a place.
            let label = |at: [f32; 2], off: [f32; 2]| {
                let from = [(at[0] + off[0] - 0.5 * long).min(w as f32 - long - high).max(high), at[1] + off[1] + 0.5 * high];
                Label { from, around: [from[0] - ROOM * high, from[1] - (1.0 + ROOM) * high, from[0] + long + ROOM * high, from[1] + ROOM * high] }
            };
            let free = |l: &Label| {
                let b = l.around;
                let apart = |t: &Label| b[2] < t.around[0] || t.around[2] < b[0] || b[3] < t.around[1] || t.around[3] < b[1];
                b[1] > 0.0 && b[3] < h as f32 && taken.iter().all(apart)
            };
            // Which share of it lies on other things.
            let astray = |l: &Label| {
                let [x, y] = [0, 1].map(|a| (l.around[a].max(0.0) as usize / less)..(l.around[a + 2] as usize / less).min([wide, deep][a]));
                let other = |n: u32| n > 0 && n as usize != k + 1 && (there[n as usize - 1].len() as f32) < GROUND * (wide * deep) as f32;
                let on = y.clone().flat_map(|y| x.clone().map(move |x| y * wide + x)).filter(|at| other(layers[0][*at])).count();
                on as f32 / (x.len() * y.len()).max(1) as f32
            };
            let spots = &there[k];
            let middle = [0, 1].map(|a| spots.iter().map(|s| s.at[a]).sum::<f32>() / spots.len() as f32);
            let good = |s: &Spot| s.inside.min(0.5 * long + high) - ASIDE * (s.at[0] - middle[0]).hypot(s.at[1] - middle[1]);
            let best = |of: &mut dyn Iterator<Item = &Spot>| of.max_by(|a, b| good(a).total_cmp(&good(b))).copied();
            let on = best(&mut spots.iter().filter(|s| s.inside * 2.0 > COVERED * high && free(&label(s.at, [0.0; 2])))).map(|s| (s, label(s.at, [0.0; 2])));
            let spot = best(&mut spots.iter()).expect("it shows");
            let (aside, above) = (spot.inside + 0.5 * long + high, spot.inside + 1.2 * high);
            let around = [[aside, 0.0], [-aside, 0.0], [0.0, above], [0.0, -above], [0.0, above + FAR * high], [0.0, -above - FAR * high]];
            let beside = || {
                let mut all = around.iter().map(|off| label(spot.at, *off)).filter(free).map(|l| (astray(&l), l)).collect::<Vec<_>>();
                let best = all.iter().position(|l| l.0 <= TOUCHES).or_else(|| (0..all.len()).min_by(|a, b| all[*a].0.total_cmp(&all[*b].0)))?;
                Some((spot, all.swap_remove(best).1))
            };
            let Some((spot, label)) = on.or_else(beside) else { continue };
            let mut lines: Lines = text(label.from, high, &things[k].0).0;
            // From one that is not next to it a line leads there.
            let gap = (label.around[1] - spot.at[1]).max(spot.at[1] - label.around[3]) - spot.inside;
            if gap > high {
                let end = if label.from[1] > spot.at[1] { label.around[1] } else { label.around[3] };
                lines.push(vec![[spot.at[0].clamp(label.from[0], label.from[0] + long), end], spot.at]);
            }
            self.write(Mark::new(&lines, high, w, h));
            taken.push(label);
        }
    }
}

/// A place where a thing shows, and how far it is from there to its edge.
#[derive(Copy, Clone)]
struct Spot {
    at: [f32; 2],
    inside: f32,
}

/// Which of `things` every pixel of a small picture shows, counted from 1; 0 if it is none of them. One picture tells that of what
/// is solid, and others of what one sees through.
fn whose(things: &[(String, Aabb)], scene: &Scene, view: View, style: &Style, w: usize, h: usize) -> Vec<Vec<u32>> {
    let (plate, mut layers) = (Plate::new(view, w, h), vec![]);
    // Something belongs to the smallest thing that has all of it.
    let owner = |s: &Shown| {
        let b = s.item.shape.bounds().transformed(&s.item.xf[0]);
        let near = 1e-3 * (1.0 + b.size().max_comp());
        let holds = |a: &Aabb| (a.lo - b.lo).max_comp() < near && (b.hi - a.hi).max_comp() < near;
        let large = |k: usize| things[k].1.size().len();
        (0..things.len()).filter(|&k| holds(&things[k].1)).min_by(|a, b| large(*a).total_cmp(&large(*b)))
    };
    for s in &shown(scene, &[], &view, style.cut, w, h) {
        // What belongs to none of them only hides the others, as if nothing were there.
        let number = owner(s).map_or(0, |k| k as u32 + 1);
        let last = s.layers().max().unwrap_or(0);
        layers.resize_with(layers.len().max(last + 1), || Raster::new(w, h));
        for layer in s.layers() {
            let mesh = s.surface();
            plate.take(mesh, &s.item.xf[0], |t| (s.layer(s.slot(mesh, t)) == Some(layer)).then_some(number), s.both, &mut layers[layer]);
        }
        if let Some((_, face)) = &s.cut {
            plate.take(face, &s.item.xf[0], |_| Some(number), true, &mut layers[0]);
        }
    }
    layers.iter_mut().map(|raster| {
        let mut numbers = Vec::with_capacity(w * h);
        while let Some(rows) = raster.band() {
            for row in rows {
                let place = raster.row(row);
                (0..raster.blocks()).for_each(|k| numbers.extend(raster.samples(place, k).what[0].shr::<16>().to_array().map(|n| n as u32)));
                numbers.truncate((row + 1) * w);
            }
        }
        numbers
    }).collect()
}

/// How far each pixel of a picture `w` wide is from the nearest that has another number, or from the edge.
fn inside(numbers: &[u32], w: usize) -> Vec<f32> {
    let look = |far: &[f32], at: usize, to: [usize; 4]| {
        // Two beside or above one another are 1 apart.
        let next = to.into_iter().zip([1.0, 1.4, 1.0, 1.4]).map(|(n, step)| if numbers[n] == numbers[at] { far[n] + step } else { 0.0 });
        next.fold(f32::MAX, f32::min)
    };
    let mut far = vec![0.0; numbers.len()];
    let within: Vec<usize> = (0..numbers.len()).filter(|k| *k >= w && k + w < numbers.len() && k % w > 0 && k % w + 1 < w).collect();
    for &k in &within {
        far[k] = look(&far, k, [k - 1, k - w - 1, k - w, k - w + 1]);
    }
    for &k in within.iter().rev() {
        far[k] = far[k].min(look(&far, k, [k + 1, k + w + 1, k + w, k + w - 1]));
    }
    far
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::thing;
    use em_base::{v3, Xf, V3};
    use em_geo::shapes;

    /// A block with its middle at the height of the eye.
    fn block(size: V3, x: f32, z: f32) -> em_scene::Item {
        thing(shapes::rounded_box(size, 0.0, 1), Xf::translate(v3(x, -0.5 * size.y, z)), [0.6, 0.02, 0.02])
    }

    /// Where the names of these stand in a picture 640 pixels wide, seen from 80 cm away, where a cm is 4 pixels.
    fn written(items: &[em_scene::Item], names: &[&str]) -> Vec<[usize; 4]> {
        let things: Vec<(String, Aabb)> = items.iter().zip(names).map(|(i, n)| (n.to_string(), i.shape.bounds().transformed(&i.xf[0]))).collect();
        let (scene, view) = (Scene { items: items.to_vec(), ..Scene::default() }, View { eye: Xf::translate(v3(0.0, 0.0, -80.0)), lines: crate::Lines::Meeting(1.0) });
        let mut painter = Painter::new(&scene, view, &Style::default(), 640, 360);
        painter.name(&things, &scene, view, &Style::default());
        painter.marks.iter().map(|m| m.around()).collect()
    }

    #[test]
    fn a_name_does_not_stand_on_what_is_called_otherwise() {
        // A post in the narrow gap between two blocks, all of them from 156 to 204 down: its name stands below them, with a line to it.
        let all = [block(v3(3.0, 12.0, 1.0), 0.0, 0.0), block(v3(30.0, 12.0, 1.0), -17.0, 0.0), block(v3(30.0, 12.0, 1.0), 17.0, 0.0)];
        let post = written(&all, &["post", "left", "right"])[0];
        assert!(post[0] < 320 && post[2] > 320 && post[2] - post[0] < 50 && post[1] < 190 && post[3] > 220, "{post:?}");
    }

    #[test]
    fn names_stand_where_things_show_and_not_over_one_another() {
        // A large one at the left with a small one before it, and one that is hidden behind it.
        let items = vec![block(v3(60.0, 60.0, 2.0), -30.0, 0.0), block(v3(4.0, 4.0, 2.0), -30.0, 20.0), block(v3(9.0, 9.0, 9.0), -30.0, -30.0)];
        let boxed = |k: usize| items[k].shape.bounds().transformed(&items[k].xf[0]);
        let mut things: Vec<(String, Aabb)> = (0..3).map(|k| (String::new(), boxed(k))).collect();
        // Something of which nothing is there.
        things.push((String::new(), Aabb::new(V3::ZERO, V3::ONE)));
        let scene = Scene { items: items.clone(), ..Scene::default() };
        let view = View { eye: Xf::translate(v3(0.0, 0.0, -80.0)), lines: crate::Lines::Meeting(1.0) };
        let numbers = whose(&things, &scene, view, &Style::default(), 320, 180).concat();
        let count = |n: u32| numbers.iter().filter(|k| **k == n).count();
        // The wall is 79 away: 121 pixels wide around a place 60 left of the middle, of which the nut takes 11.
        assert!(count(1).abs_diff(121 * 121 - 11 * 11) < 400 && count(2).abs_diff(11 * 11) < 50, "{} {}", count(1), count(2));
        assert_eq!((count(3), count(4)), (0, 0));
        let inside = inside(&numbers, 320);
        let within = [(80, 90), (300, 90), (80, 60)].map(|(x, y)| inside[y * 320 + x]);
        assert!((within[0] - 5.0).abs() < 1.1 && (within[1] - 19.0).abs() < 1.1 && (within[2] - 24.5).abs() < 1.1, "{within:?}");
        let boxes = written(&items, &["wall", "nut", "cat"]);
        assert_eq!(boxes.len(), 2);
        // The nut reaches from 146 to 168 across and from 169 to 191 down: its name is right of it. That of the wall lies on the wall.
        let [nut, wall] = [boxes[0], boxes[1]];
        assert!(nut[0] >= 168 && nut[0] < 185 && nut[1] > 160 && nut[3] < 200, "{nut:?}");
        assert!(wall[0] > 40 && wall[2] < 320 && (wall[3] <= nut[1] || wall[1] >= nut[3] || wall[0] >= nut[2] || wall[2] <= 146), "{wall:?}");
    }
}
