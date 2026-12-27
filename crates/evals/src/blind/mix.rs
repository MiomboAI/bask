//! Renders and photographs side by side, so that nothing but the picture says
//! which is which: neutral names in an order left to chance, one size and
//! shape, one encoder, and files with the same header and of the same length.

use super::key::{Key, Kind, Picture};
use crate::args::Args;
use em_base::hash::Rng;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Files that are taken for photographs.
const ENDINGS: &[&str] = &["jpg", "jpeg", "png", "webp", "tif", "tiff"];
/// 1280x720: scaled until it fills that, the rest cut off. A picture out of a
/// camera also says how wide its pixels are, which way up it was held and what
/// its colours mean; one that was rendered does not, so all that goes.
const FIT: &str = "scale=1280:720:force_original_aspect_ratio=increase:flags=lanczos,crop=1280:720,setsar=1,sidedata=mode=delete";
/// Photographs are rougher and take more bytes: every file is filled up to the
/// next multiple of this above the longest.
const ROUND: u64 = 1 << 16;

pub fn mix(args: &Args) -> Result<(), String> {
    let (out, key) = (Path::new(args.get("out")), Path::new(args.get("key")));
    let count = args.number("photos-count", args.files.len())?;
    let seed = args.number("seed", 1)?;
    let photos = photographs(Path::new(args.get("photos")))?;
    if photos.len() < count {
        return Err(format!("{}: only {} photographs, not {count}", args.get("photos"), photos.len()));
    }
    prepare(out, key)?;
    let pictures = dealt(photos, &args.files, count, seed as u32);
    for p in &pictures {
        encode(&p.path, &out.join(&p.name))?;
    }
    even(out, &pictures)?;
    let n = pictures.len();
    fs::write(key, Key(pictures).write()).map_err(|e| format!("{}: {e}", key.display()))?;
    say!("{n} pictures in {}; the key is {}, which no judge may see", out.display(), key.display());
    Ok(())
}

/// The pictures in a folder, by name.
fn photographs(dir: &Path) -> Result<Vec<String>, String> {
    let fail = |e| format!("{}: {e}", dir.display());
    let files = fs::read_dir(dir).map_err(fail)?.map(|f| f.map(|f| f.path())).collect::<Result<Vec<PathBuf>, _>>().map_err(fail)?;
    let ending = |p: &PathBuf| p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut all: Vec<String> = files.iter().filter(|p| ENDINGS.contains(&ending(p).as_str())).map(|p| p.display().to_string()).collect();
    all.sort();
    Ok(all)
}

/// Make the folder. It has to be empty, and the key somewhere else.
fn prepare(out: &Path, key: &Path) -> Result<(), String> {
    let fail = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    fs::create_dir_all(out).map_err(|e| fail(out, e))?;
    if fs::read_dir(out).map_err(|e| fail(out, e))?.next().is_some() {
        return Err(format!("{} is not empty", out.display()));
    }
    let around = key.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let real = |p: &Path| p.canonicalize().map_err(|e| fail(p, e));
    if real(around)?.starts_with(real(out)?) {
        return Err("the key must not lie beside the pictures".into());
    }
    Ok(())
}

/// `count` of the photographs and all renders, in an order that depends on the
/// seed alone.
fn dealt(mut photos: Vec<String>, renders: &[String], count: usize, seed: u32) -> Vec<Picture> {
    let mut chance = Rng::new(seed);
    shuffle(&mut photos, &mut chance);
    let photos = photos.into_iter().take(count).map(|p| (Kind::Photo, p));
    let mut all: Vec<_> = photos.chain(renders.iter().map(|r| (Kind::Render, r.clone()))).collect();
    shuffle(&mut all, &mut chance);
    let digits = all.len().to_string().len().max(2);
    let named = |(i, (kind, path))| Picture { name: format!("p{:0digits$}.jpg", i + 1), kind, path };
    all.into_iter().enumerate().map(named).collect()
}

fn shuffle<T>(all: &mut [T], chance: &mut Rng) {
    for i in (1..all.len()).rev() {
        all.swap(i, chance.u32() as usize % (i + 1));
    }
}

/// Give a picture the common size and form. With fixed tables of codes and no
/// name of the encoder all files begin with the same bytes.
fn encode(from: &str, to: &Path) -> Result<(), String> {
    let file = File::open(from).map_err(|e| format!("{from}: {e}"))?;
    let done = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i", "-", "-vf", FIT, "-map_metadata", "-1", "-frames:v", "1"])
        .args(["-pix_fmt", "yuvj420p", "-c:v", "mjpeg", "-q:v", "3", "-huffman", "default", "-flags:v", "+bitexact", "-threads", "1"])
        .args(["-f", "mjpeg", &format!("file:{}", to.display())])
        .stdin(Stdio::from(file))
        .output()
        .map_err(|e| format!("cannot start ffmpeg: {e}"))?;
    let made = fs::metadata(to).is_ok_and(|m| m.len() > 0);
    if done.status.success() && made {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&done.stderr);
    Err(format!("{from}: ffmpeg cannot read it: {}", said.lines().last().unwrap_or("nothing came out")))
}

/// Fill all files up to one length with zeros: what follows the end of a JPEG
/// is not looked at. They are written out, as a hole would still show on the
/// disk.
fn even(out: &Path, pictures: &[Picture]) -> Result<(), String> {
    let fill = || -> std::io::Result<()> {
        let files = pictures.iter().map(|p| {
            let f = OpenOptions::new().append(true).open(out.join(&p.name))?;
            Ok((f.metadata()?.len(), f))
        });
        let files = files.collect::<std::io::Result<Vec<_>>>()?;
        let long = files.iter().map(|f| f.0 + 1).max().unwrap_or(0).next_multiple_of(ROUND);
        files.into_iter().try_for_each(|(n, mut f)| f.write_all(&vec![0; (long - n) as usize]))
    };
    fill().map_err(|e| format!("{}: {e}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::img::write_png;

    /// A folder that is gone after the test.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("evals-{}-{name}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
        fn file(&self, name: &str) -> String {
            self.0.join(name).display().to_string()
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A picture `w` by `h` with stripes, and noise so far as it is `rough`.
    fn png(path: &str, w: usize, h: usize, rough: f32) {
        let mut chance = Rng::new(w as u32);
        let px: Vec<u8> = (0..w * h * 3).map(|i| ((i / 97 % 180) as f32 + chance.range(0.0, 70.0) * rough) as u8).collect();
        write_png(&mut File::create(path).unwrap(), w, h, &px).unwrap();
    }

    /// The same as a JPEG with all that a camera and an archive write into it.
    fn jpeg(from: &str, to: &str) {
        let made = Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-i", from, "-pix_fmt", "yuvj444p", "-q:v", "2", "-f", "mjpeg", to]).status();
        assert!(made.unwrap().success());
        let plain = fs::read(to).unwrap();
        let segment = |kind: u8, data: &[u8]| [&[0xff, kind], &(data.len() as u16 + 2).to_be_bytes()[..], data].concat();
        // Held upright: one entry, "orientation", with the value 6.
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let more = [segment(0xe1, exif), segment(0xe2, b"ICC_PROFILE\0\x01\x01of no use"), segment(0xfe, b"(c) somebody")].concat();
        fs::write(to, [&plain[..2], &more, &plain[2..]].concat()).unwrap();
    }

    fn args(line: &[&str]) -> Args {
        Args::read(&crate::COMMANDS[0], line.iter().map(|w| w.to_string())).unwrap()
    }

    /// Everything before the picture itself: size, tables, and what else is said.
    fn header(jpeg: &[u8]) -> &[u8] {
        let mut at = 2;
        loop {
            let n = u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]) as usize;
            let kind = jpeg[at + 1];
            at += 2 + n;
            if kind == 0xda {
                return &jpeg[..at];
            }
        }
    }

    #[test]
    fn mixed_files_do_not_say_what_they_are() {
        let s = Scratch::new("mix");
        fs::create_dir(s.file("photos")).unwrap();
        let renders = [s.file("a.png"), s.file("b.png")];
        png(&renders[0], 1920, 1080, 0.0);
        png(&renders[1], 1280, 720, 0.1);
        png(&s.file("photos/wide.png"), 1500, 500, 1.0);
        jpeg(&s.file("photos/wide.png"), &s.file("photos/tea.JPG"));
        fs::write(s.file("photos/list.txt"), "not a picture").unwrap();
        let line = ["--photos", &s.file("photos"), "--key", &s.file("key.json"), "--out", &s.file("set"), &renders[0], &renders[1]];
        mix(&args(&line)).unwrap();

        let key = Key::read(&crate::json::Json::read(&fs::read_to_string(s.file("key.json")).unwrap()).unwrap()).unwrap().0;
        assert_eq!(key.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["p01.jpg", "p02.jpg", "p03.jpg", "p04.jpg"]);
        let mut paths: Vec<&str> = key.iter().map(|p| p.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, [&renders[0], &renders[1], &s.file("photos/tea.JPG"), &s.file("photos/wide.png")]);
        assert_eq!(key.iter().filter(|p| p.kind == Kind::Photo && p.path.contains("photos")).count(), 2);

        let files: Vec<Vec<u8>> = key.iter().map(|p| fs::read(s.0.join("set").join(&p.name)).unwrap()).collect();
        for f in &files {
            assert_eq!((header(f), f.len()), (header(&files[0]), files[0].len()));
        }
        // 720 lines of 1280 pixels, and nothing about them but their density.
        let h = header(&files[0]);
        assert!(h.windows(5).any(|w| w == [8, 2, 208, 5, 0]));
        assert!(![&b"Exif"[..], b"ICC", b"Lav", b"(c)"].iter().any(|w| h.windows(w.len()).any(|x| x == *w)));
        assert_eq!(fs::read_dir(s.file("set")).unwrap().count(), 4);
    }

    #[test]
    fn the_order_depends_on_the_seed() {
        let photos = || (0..30).map(|i| format!("photo {i}")).collect::<Vec<_>>();
        let renders: Vec<String> = (0..12).map(|i| format!("render {i}")).collect();
        let order = |seed| dealt(photos(), &renders, 9, seed);
        assert_eq!(order(5), order(5));
        assert_ne!(order(5), order(6));
        assert_eq!((order(5).len(), order(5)[20].name.as_str()), (21, "p21.jpg"));
        assert_eq!(dealt(photos(), &vec!["a".into(); 90], 30, 1)[7].name, "p008.jpg");
        // In every place there is a render as often as anywhere, and no
        // photograph is left out for good.
        let all: Vec<Vec<Picture>> = (0..400).map(order).collect();
        for at in 0..21 {
            let share = all.iter().filter(|o| o[at].kind == Kind::Render).count() as f32 / 400.0;
            assert!((share - 12.0 / 21.0).abs() < 0.1, "place {at}: {share}");
        }
        let chosen: std::collections::HashSet<&str> = all.iter().flatten().map(|p| p.path.as_str()).collect();
        assert_eq!(chosen.len(), 42);
    }

    #[test]
    fn a_key_beside_the_pictures_and_other_faults_are_refused() {
        let s = Scratch::new("refused");
        fs::create_dir_all(s.file("photos")).unwrap();
        png(&s.file("photos/a.png"), 64, 36, 1.0);
        fs::write(s.file("photos/b.png"), "no picture").unwrap();
        let mixed = |photos: &str, key: &str, out: &str, more: &[&str]| {
            let line = ["--photos", &s.file(photos), "--key", &s.file(key), "--out", &s.file(out), &s.file("photos/a.png")];
            mix(&args(&[&line[..], more].concat())).unwrap_err()
        };
        assert_eq!(mixed("photos", "set/key.json", "set", &[]), "the key must not lie beside the pictures");
        fs::create_dir_all(s.file("set/in")).unwrap();
        assert!(mixed("photos", "key.json", "set", &[]).ends_with("set is not empty"));
        assert!(mixed("photos", "key.json", "new", &["--photos-count", "3"]).ends_with("only 2 photographs, not 3"));
        assert!(mixed("nowhere", "key.json", "new", &[]).contains("nowhere: "));
        assert!(mixed("photos", "key.json", "new", &["--photos-count", "2"]).contains("b.png: ffmpeg cannot read it"));
    }
}
