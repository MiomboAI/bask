//! What there is at one instant, for who wants to see its shapes and not its light.

use super::*;
use crate::grain::Grain;
use crate::sims::Order;

impl Film {
    /// Everything `t` seconds into a shot, and the camera where it is then. Nothing moves in it. After a first look at what there
    /// is, `sees` tells how far the surface of something in a box could be from its place before anybody saw it: no more time
    /// than that takes is spent on it.
    pub fn shapes<S: Fn(&Aabb) -> f32>(&self, shot: usize, t: f32, cache: &mut Cache, sees: impl Fn(&Scene) -> S) -> Fallible<Scene> {
        self.coarsely(shot, cache, sees, |physics, cache| {
            let mut stage = self.set_up(shot, std::mem::take(physics), std::mem::take(cache))?;
            let scene = stage.shapes(t)?;
            (*physics, *cache) = (stage.physics, stage.cache);
            Ok(scene)
        })
    }

    /// What `make` makes of a shot, twice if need be: at first only to know what there is.
    fn coarsely<S: Fn(&Aabb) -> f32>(
        &self,
        shot: usize,
        cache: &mut Cache,
        sees: impl Fn(&Scene) -> S,
        make: impl Fn(&mut Physics, &mut Cache) -> Fallible<Scene>,
    ) -> Fallible<Scene> {
        cache.new_shot();
        cache.grain = Grain::rough();
        let (mut b, m) = lay_out(self, shot, cache, self.shots[shot].start);
        checked(&mut b)?;
        let mut physics = Physics::default();
        if !m.all.sims.iter().all(Order::rests) {
            // Things come to lie where the film has them only if all of them are as fine as there.
            let rough = std::mem::take(&mut cache.grain);
            cache.new_shot();
            physics = rehearse(self, shot, cache)?;
            cache.new_shot();
            cache.grain = rough;
        }
        let mut scene = make(&mut physics, cache)?;
        if cache.grain.suit(sees(&scene)) {
            cache.new_shot();
            scene = make(&mut physics, cache)?;
        }
        cache.grain = Grain::default();
        Ok(scene)
    }
}

impl Stage<'_> {
    /// Everything `t` seconds into the shot, and the camera where it is then. Nothing moves in it.
    fn shapes(&mut self, t: f32) -> Fallible<Scene> {
        // Water has a shape only while a shutter is open, be it for no time at all.
        let Instant { mut scene, names, rig, .. } = self.instant(t, Some(0.0))?;
        scene.camera = rig.camera(t, &rig, t, [rig.drift(&names, &self.first); 2]);
        Ok(scene)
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
        let plain = plain.unwrap();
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
}
