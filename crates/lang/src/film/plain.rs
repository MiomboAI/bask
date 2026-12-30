//! What there is at one instant, for who wants to see its shapes and not its light.

use super::*;

impl Stage<'_> {
    /// Everything `t` seconds into the shot, and the camera where it is then. Nothing moves in it.
    pub fn shapes(&mut self, t: f32) -> Fallible<Scene> {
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
        let film = Film::compile("box 20,1,20\nball 5 at 0,10+t*3\nshot 1s on ball push 2\n").unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let (plain, lit) = (stage.shapes(0.5).unwrap(), stage.scene(12).unwrap());
        assert_eq!(plain.items.len(), lit.items.len());
        for (a, b) in plain.items.iter().zip(&lit.items) {
            assert!(a.id == b.id && a.xf[0] == b.xf[0] && a.shape.mesh.p == b.shape.mesh.p, "{:?} {:?}", a.shape.bounds(), b.shape.bounds());
            assert_eq!(a.xf[0], a.xf[1], "nothing moves");
        }
        assert_eq!(plain.camera.xf[0], lit.camera.xf[0]);
    }
}
