//! What there is at one instant, for who wants to see its shapes and not its light.

use super::*;
use crate::grain::Grain;
use crate::sims::Order;
use em_scene::Item;
use em_sim::plume::Care;

/// A board so many times as wide as it is thick, wider than this in cm, and so many times as wide as all that is no such board
/// together, is ground or a wall.
const THIN: f32 = 8.0;
const VAST: f32 = 200.0;
const LARGER: f32 = 4.0;

/// What the camera is focused on may be this share of the distance away from there.
const SHARP: f32 = 0.02;

/// Nothing is wanted of land and water that is smaller than so many times what a surface may be off its place, as is told for a place
/// so many cm before the lens.
const TOLD: f32 = 6.0;
const AHEAD: f32 = 100.0;

/// What there is at one instant.
pub struct Shapes {
    pub scene: Scene,
    names: Names,
}

impl Shapes {
    /// Where each of the things is that the film has made, by the name that a survey has for it: its own body, without what stands
    /// on it.
    pub fn things(&self) -> Vec<(String, Aabb)> {
        listed::gathered(&listed::shown(&self.names)).into_iter().map(|l| (l.name, l.it.solid.bounds)).collect()
    }

    /// The middle of the thing that the camera has in focus: the smallest of those that are there, or as near as any other.
    pub fn subject(&self) -> V3 {
        let camera = &self.scene.camera;
        let at = camera.xf[0].o - camera.xf[0].z * camera.focus[0];
        let far = |b: &Aabb| (at.max(b.lo).min(b.hi) - at).len();
        let things = self.things();
        let near = things.iter().map(|t| far(&t.1)).fold(f32::INFINITY, f32::min) + SHARP * camera.focus[0];
        let there = things.iter().filter(|t| far(&t.1) <= near).map(|t| &t.1);
        there.min_by(|a, b| a.size().len().total_cmp(&b.size().len())).map_or(at, Aabb::center)
    }
}

impl Film {
    /// Everything `t` seconds into a shot, and the camera where it is then. Nothing moves in it. After a first look at what there
    /// is, `sees` tells how far the surface of something in a box could be from its place before anybody saw it: no more time
    /// than that takes is spent on it.
    pub fn shapes<S: Fn(&Aabb) -> f32>(&self, shot: usize, t: f32, cache: &mut Cache, sees: impl Fn(&Scene) -> S) -> Fallible<Shapes> {
        self.coarsely(shot, cache, sees, |physics, cache| {
            let mut stage = self.set_up(shot, std::mem::take(physics), std::mem::take(cache), None)?;
            let shapes = stage.shapes(t)?;
            (*physics, *cache) = (stage.physics, stage.cache);
            Ok(shapes)
        })
    }

    /// The same without the place, its lamps and a camera: only the things that the film itself has made, and no floor or wall
    /// that they stand before.
    pub fn bare<S: Fn(&Aabb) -> f32>(&self, shot: usize, t: f32, cache: &mut Cache, sees: impl Fn(&Scene) -> S) -> Fallible<Shapes> {
        let now = self.shots[shot].start + t;
        self.coarsely(shot, cache, sees, |physics, cache| {
            let (mut b, mut m) = lay_out(self, shot, cache, now);
            checked(&mut b)?;
            physics.perform(now, Some(0.0), &mut m.all, &mut m.names);
            let mut scene = m.all.into_scene(Scene::default());
            leave_grounds(&mut scene.items);
            Ok(Shapes { scene, names: m.names })
        })
    }

    /// A stage for a quick sketch, keeping shapes only as fine as the sketch can show.
    /// After a first coarse layout tells where the camera stands, only what lies close
    /// enough to need finer geometry is built again.
    pub fn stage_for_sketch<S: Fn(&Aabb) -> f32>(
        &self,
        shot: usize,
        mut cache: Cache,
        sees: impl Fn(&[Camera]) -> S,
    ) -> Fallible<Stage<'_>> {
        cache.new_shot();
        cache.grain = Grain::rough_for_sketch();
        let (mut b, m) = lay_out(self, shot, &mut cache, self.shots[shot].start);
        checked(&mut b)?;
        let (physics, laid) = if m.all.sims.iter().all(Order::rests) {
            let laid = Laid {
                moment: m,
                env: std::mem::take(&mut b.env),
                standing: std::mem::take(&mut b.standing),
                things: b.things,
                rounds: b.rounds,
                refused: b.refused,
                busy: std::mem::take(&mut b.busy),
                flies: b.flies,
            };
            (Physics::default(), Some(laid))
        } else {
            let risen = m.all.sims.iter().all(|o| o.rests() || o.rises());
            let first = std::mem::replace(&mut cache.grain, if risen { Grain::rough_for_sketch() } else { Grain::default() });
            cache.new_shot();
            cache.bakes.care = Care::Glance;
            let played = rehearse(self, shot, &mut cache);
            cache.bakes.care = Care::Film;
            let (physics, laid) = played?;
            cache.grain = first;
            if risen {
                (physics, Some(laid))
            } else {
                cache.new_shot();
                (physics, None)
            }
        };
        let mut stage = self.set_up(shot, physics, cache, laid)?;
        let sees = sees(&stage.views);
        if let Some(cam) = stage.views.first() {
            let ahead = cam.xf[0].o - cam.xf[0].z * AHEAD;
            stage.cache.grain.point = TOLD * sees(&Aabb::new(ahead, ahead)) / AHEAD;
        }
        if stage.cache.grain.suit(sees) {
            stage.cache.new_shot();
            stage = self.set_up(shot, stage.physics, stage.cache, None)?;
        }
        Ok(stage)
    }

    /// What `make` makes of a shot, twice if need be: at first only to know what there is.
    fn coarsely<S: Fn(&Aabb) -> f32>(
        &self,
        shot: usize,
        cache: &mut Cache,
        sees: impl Fn(&Scene) -> S,
        make: impl Fn(&mut Physics, &mut Cache) -> Fallible<Shapes>,
    ) -> Fallible<Shapes> {
        cache.new_shot();
        cache.grain = Grain::rough();
        let (mut b, m) = lay_out(self, shot, cache, self.shots[shot].start);
        checked(&mut b)?;
        let mut physics = Physics::default();
        if !m.all.sims.iter().all(Order::rests) {
            // Things come to lie where the film has them only if all of them are as fine as there. How steam curls would take longer
            // to find out than all the rest, and nothing depends on it.
            let risen = m.all.sims.iter().all(|o| o.rests() || o.rises());
            let first = std::mem::replace(&mut cache.grain, if risen { Grain::rough() } else { Grain::default() });
            cache.new_shot();
            cache.bakes.care = Care::Glance;
            let played = rehearse(self, shot, cache).map(|(p, _)| p);
            cache.bakes.care = Care::Film;
            physics = played?;
            cache.new_shot();
            cache.grain = first;
        }
        let mut shapes = make(&mut physics, cache)?;
        let (sees, lens) = (sees(&shapes.scene), &shapes.scene.camera.xf[0]);
        let ahead = lens.o - lens.z * AHEAD;
        cache.grain.point = TOLD * sees(&Aabb::new(ahead, ahead)) / AHEAD;
        if cache.grain.suit(sees) {
            cache.new_shot();
            shapes = make(&mut physics, cache)?;
        }
        cache.grain = Grain::default();
        Ok(shapes)
    }
}

/// Take out what is part of a place, though the film has made it as a thing.
fn leave_grounds(items: &mut Vec<Item>) {
    let board = |i: &Item| {
        let (size, m) = (i.shape.bounds().size(), &i.xf[0]);
        let s = v3(size.x * m.x.len(), size.y * m.y.len(), size.z * m.z.len());
        let (thin, wide) = (s.x.min(s.y).min(s.z), s.max_comp());
        (wide > VAST && wide > THIN * thin).then_some(wide)
    };
    let others = items.iter().filter(|i| !i.off_camera && board(i).is_none()).fold(Aabb::EMPTY, |all, i| all.union(&i.shape.bounds().transformed(&i.xf[0])));
    if !others.is_empty() {
        items.retain(|i| board(i).is_none_or(|wide| wide < LARGER * others.size().max_comp()));
    }
}

impl Stage<'_> {
    /// Everything `t` seconds into the shot, and the camera where it is then. Nothing moves in it.
    fn shapes(&mut self, t: f32) -> Fallible<Shapes> {
        // Water has a shape only while a shutter is open, be it for no time at all.
        let Instant { mut scene, names, rig, .. } = self.instant(t, Some(0.0))?;
        scene.camera = rig.camera(t, &rig, t, [rig.drift(&names, &self.first); 2]);
        Ok(Shapes { scene, names })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_where_the_film_has_them() {
        let film = Film::compile("void\nbox 20,1,20\nball 5 at 0,10+t*3\ncyl 1,3 at 15,0\nshot 1s on ball push 2\n").unwrap();
        let lit = film.stage(0, Cache::default()).unwrap().scene(12).unwrap();
        let mut cache = Cache::default();
        // Whoever looks at the ball closely has the rest no finer than anybody could tell.
        let near = |b: &Aabb| b.center().z > 5.0;
        let plain = film.shapes(0, 0.5, &mut cache, |scene| {
            assert_eq!(scene.items.len(), lit.items.len());
            |b| if near(b) { 0.001 } else { f32::INFINITY }
        });
        let plain = plain.unwrap().scene;
        assert_eq!(plain.items.len(), lit.items.len());
        for (a, b) in plain.items.iter().zip(&lit.items) {
            let (seen, all) = (a.shape.bounds(), b.shape.bounds());
            assert!(a.id == b.id && a.xf[0] == b.xf[0], "{:?} {:?}", a.xf[0], b.xf[0]);
            assert!((seen.lo - all.lo).len() < 0.01 && (seen.hi - all.hi).len() < 0.01, "{seen:?} {all:?}");
            assert_eq!(a.xf[0], a.xf[1], "nothing moves");
            let share = a.shape.mesh.tri.len() as f32 / b.shape.mesh.tri.len() as f32;
            let flat = b.shape.mesh.tri.len() < 100;
            assert!(if flat { share == 1.0 } else if near(&seen.transformed(&a.xf[0])) { share > 0.5 } else { share < 0.2 }, "{share} of {all:?}");
        }
        assert_eq!(plain.camera.xf[0], lit.camera.xf[0]);
        // What is made with the same memory later is as fine as ever.
        let after = film.stage(0, cache).unwrap().scene(12).unwrap();
        assert!(after.items.iter().zip(&lit.items).all(|(a, b)| a.shape.mesh.p == b.shape.mesh.p));
    }

    /// A film has nets for a lens and for light. A picture of shapes has coarser ones of the same hills.
    #[test]
    fn land_and_water_are_as_fine_as_they_are_seen() {
        let film = Film::compile("land 3000*sfbm(p*.00005,2) at 0,-200,0\nsea\nshot 1s 35mm from 0,300,0 on 0,0,-2000").unwrap();
        // A picture 640 points wide in which a surface may be a quarter of one off its place.
        let sees = |scene: &Scene| {
            let (eye, half) = (scene.camera.xf[0].o, scene.camera.half_width());
            move |b: &Aabb| 0.5 * half / 640.0 * (b.center() - eye).len()
        };
        let plain = film.shapes(0, 0.5, &mut Cache::default(), sees).unwrap().scene;
        let lit = film.stage(0, Cache::default()).unwrap().scene(12).unwrap();
        assert!(plain.items.len() == 2 && lit.items.len() == 2);
        let [land, sea] = [0, 1].map(|k| (&plain.items[k].shape.mesh, &lit.items[k].shape.mesh));
        for ((a, b), most) in [(land, 0.85), (sea, 0.25)] {
            assert!((a.tri.len() as f32) < most * b.tri.len() as f32, "{} of {}", a.tri.len(), b.tri.len());
        }
        let height = |m: &em_geo::Mesh, x: f32, z: f32| {
            m.tri.iter().find_map(|t| {
                let [a, b, c] = t.map(|i| m.p[i as usize] - v3(x, 0.0, z));
                let area = |p: V3, q: V3| p.z * q.x - p.x * q.z;
                let (u, v, w) = (area(b, c), area(c, a), area(a, b));
                (u.min(v).min(w) >= 0.0).then(|| (a.y * u + b.y * v + c.y * w) / (u + v + w))
            })
        };
        for (x, z) in [(0.0, -900.0), (200.0, -1500.0), (-700.0, -2500.0), (900.0, -6000.0)] {
            let off = height(land.0, x, z).unwrap() - height(land.1, x, z).unwrap();
            assert!(off.abs() < 0.003 * -z, "{off} cm at {x}, {z}");
        }
    }

    /// They stay where they are, and the smaller they are in the picture the fewer corners they have.
    #[test]
    fn drops_on_a_pane_are_as_fine_as_they_are_seen() {
        let film = Film::compile("void\nrainpane 12 8 big .05\nshot 1s").unwrap();
        let mut cache = Cache::default();
        let mut drops = |leeway: f32| {
            let scene = film.shapes(0, 0.0, &mut cache, |_| move |_: &Aabb| leeway).unwrap().scene;
            let count = |i: &Item| i.shape.mesh.tri.len();
            scene.items.iter().max_by_key(|i| count(i)).map(|i| (count(i), i.shape.bounds())).unwrap()
        };
        let (near, far) = (drops(0.001), drops(0.02));
        assert!(far.0 * 3 < near.0 && (far.1.lo - near.1.lo).len() < 0.02 && (far.1.hi - near.1.hi).len() < 0.02, "{far:?} {near:?}");
    }

    /// A room has walls and a table, and by themselves things are where they stand on it.
    #[test]
    fn things_can_be_had_without_their_place() {
        let film = Film::compile("cyl 3,10 at 5,0\nbox 4 on cyl\nlight softbox\nshot 1s on box\n").unwrap();
        let mut cache = Cache::default();
        let all = film.shapes(0, 0.0, &mut cache, |_| |_: &Aabb| 1.0).unwrap();
        let bare = film.bare(0, 0.0, &mut cache, |_| |_: &Aabb| 1.0).unwrap();
        let things = all.things();
        let names: Vec<&str> = things.iter().map(|t| t.0.as_str()).collect();
        assert!(names == ["cyl", "box"] && (things[1].1.lo.y - things[0].1.hi.y).abs() < 0.02, "{things:?}");
        // The camera is on the box, and focused on its front.
        assert!((all.subject() - things[1].1.center()).len() < 0.1, "{:?}", all.subject());
        let (all, bare) = (all.scene, bare.scene);
        assert!(bare.items.len() == 2 && all.items.len() > 2, "{} of {}", bare.items.len(), all.items.len());
        for i in &bare.items {
            assert!(all.items.iter().any(|a| a.id == i.id && a.xf[0] == i.xf[0]), "{:?}", i.xf[0]);
        }
    }

    #[test]
    fn a_floor_is_no_thing_as_long_as_there_are_others() {
        let count = |text: &str| {
            let film = Film::compile(&format!("void\n{text}\nshot 1s\n")).unwrap();
            film.bare(0, 0.0, &mut Cache::default(), |_| |_: &Aabb| 1.0).unwrap().scene.items.len()
        };
        let (floor, wall) = ("box 900,6,700", "box 900,300,6 at 0,-300");
        assert_eq!((count(floor), count(&format!("{floor}\n{wall}"))), (1, 2));
        assert_eq!(count(&format!("{floor}\n{wall}\nball 20")), 1);
        // A lamp that nobody sees is none of them.
        assert_eq!(count(&format!("{floor}\npanel 60,40 nits 900 hidden at 0,250,300\nball 20")), 2);
        // Not so what is no wider than a table, or what has hardly room for the rest.
        assert_eq!((count("box 150,4,90\nball 2 on box"), count(&format!("{floor}\nbox 400,90,50 on box"))), (2, 2));
    }

    /// A sketch stage keeps close things fine and leaves distant ones coarse, without
    /// changing what the camera sees.
    #[test]
    fn sketch_stage_keeps_foreground_fine_and_coarsens_far() {
        let film = Film::compile("void\nball 20 at 0,0,0\nball 20 at 0,0,-600\nshot 1s 50mm still from 0,30,100 to 0,20,0\n").unwrap();
        let full = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let mut cache = Cache::default();
        cache.coarse = true;
        let mut stage = film
            .stage_for_sketch(0, cache, |cams| {
                let cam = cams[0].clone();
                let half = cam.half_width();
                let eye = cam.xf[0].o;
                move |b: &Aabb| {
                    let far = (b.center() - eye).len().max(1.0);
                    0.25 * 2.0 * half / 640.0 * far
                }
            })
            .unwrap();
        let sketch = stage.scene(0).unwrap();
        assert_eq!(sketch.items.len(), full.items.len());
        let tris: Vec<usize> = sketch.items.iter().map(|i| i.shape.mesh.tri.len()).collect();
        let full_tris: Vec<usize> = full.items.iter().map(|i| i.shape.mesh.tri.len()).collect();
        // Close ball stays much finer than the far one, and both are coarser than movie quality.
        assert!(tris[0] > tris[1] * 2 && tris[0] < full_tris[0], "{tris:?} vs {full_tris:?}");
    }
}
