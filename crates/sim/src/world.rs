//! Bodies and pools of one scene, which may meet at any time.

use crate::bake::{Bake, Process};
use crate::pool::{self, Drawn, Pool, Sight};
use crate::rigid::{Body, Rigid, LOOKS};
use crate::Quat;
use em_base::V3;

pub struct World {
    bodies: Option<Rigid>,
    pools: Vec<Pool>,
}

/// Everything at the end of a tick.
pub struct Moment {
    /// Centre and turn of every body.
    pub bodies: Vec<(V3, Quat)>,
    pub pools: Vec<pool::State>,
}

impl World {
    pub fn new(bodies: Option<Rigid>, pools: Vec<Pool>) -> World {
        World { bodies, pools }
    }

    pub fn bodies(&self) -> Option<&Rigid> {
        self.bodies.as_ref()
    }

    pub fn pools(&self) -> &[Pool] {
        &self.pools
    }

    /// Pool number `k` while the shutter is open.
    pub fn exposed(bake: &mut Bake<World>, k: usize, open: f32, close: f32, opaque: bool) -> Drawn {
        bake.run(close);
        let world = bake.process();
        let at = |t: f32| {
            let (a, b, f) = bake.get(t);
            let pose = |i: usize| (a.bodies[i].0.mix(b.bodies[i].0, f), a.bodies[i].1.mix(b.bodies[i].1, f));
            let bodies = world.bodies.iter().flat_map(|r| (0..a.bodies.len()).map(move |i| (r.form(i), pose(i))));
            Sight { states: (&a.pools[k], &b.pools[k], f), bodies: bodies.collect() }
        };
        world.pools[k].exposed(&at(open), &at(close), opaque)
    }
}

/// One step of all pools with the bodies in them.
fn meet(pools: &mut [Pool], bodies: &mut [Body]) {
    for (k, b) in bodies.iter_mut().enumerate() {
        let Some(s) = b.swimmer() else { continue };
        let stirred = pools.iter().any(|p| p.stirs(k, &s));
        if b.asleep() && !stirred {
            continue;
        }
        let held = pools.iter_mut().filter_map(|p| p.meet(k, &s)).last();
        if stirred {
            // Not even for a moment does it lie still.
            b.wake();
        }
        b.hold(held);
    }
    let all: Vec<_> = bodies.iter().enumerate().filter_map(|(k, b)| Some((k, b.swimmer()?))).collect();
    pools.iter_mut().for_each(|p| p.step(&all));
}

impl Process for World {
    type State = Moment;

    fn state(&self) -> Moment {
        Moment { bodies: self.bodies.as_ref().map_or(vec![], Rigid::poses), pools: self.pools.iter().map(Pool::state).collect() }
    }

    fn tick(&mut self) {
        let World { bodies, pools } = self;
        match bodies {
            Some(all) => all.advance(|look, bodies| {
                if look % (LOOKS / pool::STEPS) == 0 {
                    meet(pools, bodies);
                }
            }),
            None => (0..pool::STEPS).for_each(|_| meet(pools, &mut [])),
        }
        pools.iter_mut().for_each(Pool::mingle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::Form;
    use crate::liquid::Liquid;
    use crate::rigid::{Start, Touch};
    use crate::stream::Spout;
    use crate::vessel::Vessel;
    use crate::Obstacle;
    use em_base::{v3, Aabb, Xf};
    use em_geo::{shapes, Shape};
    use std::sync::Arc;

    /// Water in a basin with a radius of 7 cm, its floor on the ground.
    fn water(volume: f32, spouts: Vec<Spout>) -> Pool {
        let cast = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 9.0).then(|| 7.0 - o.x.hypot(o.z)) };
        let vessel = Vessel::find(v3(0.0, 10.0, 0.0), cast).unwrap();
        Pool::new(Arc::new(vessel), Liquid::kitchen(0.001), volume, spouts, false)
    }

    /// Balls of radius 1 with some density in or over it.
    fn basin(pool: Pool, density: f32, balls: &[V3]) -> Bake<World> {
        let form = Arc::new(Form::new(&shapes::sphere(1.0, 48)));
        let start = |p: &V3| Start {
            mass: form.volume * density,
            form: form.clone(),
            at: Xf::translate(*p),
            speed: V3::ZERO,
            spin: V3::ZERO,
            wait: 0.0,
            hidden: false,
            touch: Touch::default(),
        };
        let floor = Obstacle::still(Arc::new(Shape::new(shapes::plane(40.0, 40.0))), Xf::ID);
        let room = Aabb::new(v3(-9.0, -2.0, -9.0), v3(9.0, 30.0, 9.0));
        Bake::new(World::new(Some(Rigid::new(&[floor], balls.iter().map(start).collect(), room)), vec![pool]))
    }

    fn high(p: &pool::State) -> f32 {
        p.swell.iter().fold(0.0f32, |m, h| m.max(h.abs()))
    }

    #[test]
    fn wood_floats_as_deep_as_it_weighs_and_steel_sinks() {
        for density in [0.3, 0.65, 0.9, 7.8] {
            let mut b = basin(water(770.0, vec![]), density, &[v3(1.5, 14.0, 0.0)]);
            let start = b.at(0.0).0.pools[0].level;
            // It goes in at about 150 cm/s and throws something up.
            assert!((6..20).any(|k| !b.at(k as f32 / 60.0).0.pools[0].spray.crowns.is_empty()));
            let busy = high(&b.at(0.3).0.pools[0]);
            let (end, ..) = b.at(6.0);
            let (y, level) = (end.bodies[0].0.y, end.pools[0].level);
            assert!(busy > 0.1 && high(&end.pools[0]) < 0.01, "waves {busy} and {}", high(&end.pools[0]));
            assert!(end.pools[0].spray.crowns.is_empty() && end.pools[0].spray.drops.is_empty());
            // Share of a ball under water, by the depth of its middle.
            let d = (level - y).clamp(-1.0, 1.0);
            let share = (2.0 + 3.0 * d - d.powi(3)) / 4.0;
            assert!((share - density.min(1.0)).abs() < 0.03, "{share} of {density} is under");
            assert!(density < 1.0 || (y - 1.0).abs() < 0.02, "steel at {y}");
            // The water it takes the place of is somewhere: a little spray may
            // have left.
            let rise = (level - start) * std::f32::consts::PI * 49.0;
            assert!((rise / (4.19 * share) - 1.0).abs() < 0.1, "{rise} cm^3 for {share}");
        }
    }

    #[test]
    fn what_floats_in_soda_never_lies_still() {
        let moves = |pool: Pool| {
            let mut b = basin(pool, 0.9, &[v3(1.5, 9.0, 0.0)]);
            // Eddies come and go: what it does within a second or two is chance.
            let high: Vec<f32> = (0..160).map(|k| b.at(6.0 + k as f32 / 20.0).0.bodies[0].0.y).collect();
            high.iter().copied().fold(f32::MIN, f32::max) - high.iter().copied().fold(f32::MAX, f32::min)
        };
        let (still, lively) = (moves(water(770.0, vec![])), moves(water(770.0, vec![]).sparkling(1.0, 5)));
        assert!(still < 0.005 && (0.02..0.4).contains(&lively), "{still} cm in water, {lively} in soda");
    }

    #[test]
    fn what_lies_on_the_floor_is_lifted_when_water_comes() {
        let spout = Spout { path: vec![v3(4.0, 14.0, 0.0)], rate: 150.0, from: 1.5, until: 6.0, ..Spout::default() };
        let mut b = basin(water(0.0, vec![spout]), 0.8, &[v3(-2.0, 1.2, 0.0), v3(-3.0, 1.2, 3.0), v3(1.0, 1.2, 2.0)]);
        assert!(b.at(1.4).0.bodies.iter().all(|b| (b.0.y - 1.0).abs() < 0.02));
        let (end, ..) = b.at(9.0);
        let level = end.pools[0].level;
        assert!(level > 3.5 && end.bodies.iter().all(|b| (level - b.0.y - 0.42).abs() < 0.1), "{level} {:?}", end.bodies);
    }
}
