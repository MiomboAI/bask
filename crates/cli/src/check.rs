//! `em check`: what a film contains and how each shot frames it, as text, so
//! that most mistakes are found without looking at a picture.

use crate::args::Args;
use crate::film::report;
use em_lang::{Cache, Film};

pub fn check(args: &Args) -> Result<(), String> {
    let film = Film::compile(&args.source()?).map_err(|e| report(&args.file, e))?;
    let mut cache = Cache::default();
    for s in 0..film.shots.len() {
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| report(&args.file, e))?;
        let scene = stage.scene(0).map_err(|e| report(&args.file, e))?;
        let tris: usize = scene.items.iter().map(|i| i.shape.mesh.tri.len()).sum();
        let c = &scene.camera;
        println!(
            "shot {}: {} frames, {} objects, {} triangles, {} lights; {}mm f{} focus {:.0} cm",
            s + 1,
            film.frames(s),
            scene.items.len(),
            tris,
            scene.lights.len(),
            c.focal,
            c.fstop,
            c.focus[0]
        );
        cache = std::mem::take(&mut stage.cache);
    }
    Ok(())
}

pub fn words() -> Result<(), String> {
    let film = Film::compile("").map_err(|e| report("std", e))?;
    let [objects, materials, treatments] = film.vocabulary();
    println!("objects: {}\nmaterials: {}\ntreatments: {}", objects.join(" "), materials.join(" "), treatments.join(" "));
    Ok(())
}
