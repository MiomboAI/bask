//! Persistent piece folder (`film.mp4.parts/`) with a manifest note so interrupted renders
//! resume cleanly and mismatched film/size/paths/version runs begin anew.

use super::pack::{self, Header};
use super::plan::Piece;
use crate::json::{object, Json};
use crate::reader;
use em_base::hash::{bytes64, Mixer};
use std::hash::Hasher as _;
use std::path::{Path, PathBuf};

const NOTE: &str = "note.json";
const FILM: &str = "film.em";

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text_hash: String,
    pub w: usize,
    pub h: usize,
    pub deep: bool,
    pub paths: String,
    pub version: String,
    pub shots: Vec<usize>,
    pub frames: String,
    pub pieces: Vec<(usize, usize, usize)>,
    pub shot_spp: Vec<(usize, String)>,
}

impl Note {
    pub fn hash_text(text: &str) -> String {
        let a = bytes64(text.as_bytes());
        let mut m = Mixer::default();
        m.write_usize(text.len());
        m.write(text.as_bytes());
        format!("{a:016x}{:016x}", m.finish())
    }

    fn same_job(&self, other: &Note) -> bool {
        self.text_hash == other.text_hash
            && self.w == other.w
            && self.h == other.h
            && self.deep == other.deep
            && self.paths == other.paths
            && self.version == other.version
            && self.shots == other.shots
            && self.frames == other.frames
            && self.pieces == other.pieces
    }

    fn to_json(&self) -> Json {
        let shots: Json = self.shots.iter().copied().collect();
        let pieces: Json = self.pieces.iter().map(|&(s, a, b)| Json::List(vec![s.into(), a.into(), b.into()])).collect();
        let shot_spp: Json = self.shot_spp.iter().map(|(s, v)| object([("shot", (*s).into()), ("spp", v.as_str().into())])).collect();
        Json::Object(vec![
            ("text".into(), self.text_hash.as_str().into()),
            ("width".into(), self.w.into()),
            ("height".into(), self.h.into()),
            ("depth".into(), (if self.deep { 16usize } else { 8usize }).into()),
            ("paths".into(), self.paths.as_str().into()),
            ("version".into(), self.version.as_str().into()),
            ("shots".into(), shots),
            ("frames".into(), self.frames.as_str().into()),
            ("pieces".into(), pieces),
            ("shot_spp".into(), shot_spp),
        ])
    }

    fn from_json(text: &str) -> Option<Note> {
        let j = reader::parse(text).ok()?;
        let num = |v: &Json| match v {
            Json::Number(n) if *n >= 0.0 && n.fract() == 0.0 => Some(*n as usize),
            _ => None,
        };
        let list = |name: &str| match j.get(name)? {
            Json::List(v) => Some(v),
            _ => None,
        };
        let text_hash = j.get("text")?.text()?.to_string();
        let w = num(j.get("width")?)?;
        let h = num(j.get("height")?)?;
        let deep = match num(j.get("depth")?)? {
            8 => false,
            16 => true,
            _ => return None,
        };
        let paths = j.get("paths")?.text()?.to_string();
        let version = j.get("version")?.text()?.to_string();
        if !version.starts_with("em ") {
            return None;
        }
        let shots: Option<Vec<usize>> = list("shots")?.iter().map(num).collect();
        let frames = j.get("frames")?.text()?.to_string();
        let pieces: Option<Vec<(usize, usize, usize)>> = list("pieces")?
            .iter()
            .map(|p| match p {
                Json::List(t) if t.len() == 3 => Some((num(&t[0])?, num(&t[1])?, num(&t[2])?)),
                _ => None,
            })
            .collect();
        let shot_spp: Vec<(usize, String)> = match j.get("shot_spp") {
            Some(Json::List(items)) => items
                .iter()
                .filter_map(|it| Some((num(it.get("shot")?)?, it.get("spp")?.text()?.to_string())))
                .collect(),
            _ => vec![],
        };
        Some(Note { text_hash, w, h, deep, paths, version, shots: shots?, frames, pieces: pieces?, shot_spp })
    }
}

pub struct Parts {
    pub dir: PathBuf,
    pub note: Note,
}

pub fn peek_note(out: &str) -> Option<Note> {
    let dir = Parts::dir_for(out);
    std::fs::read_to_string(dir.join(NOTE)).ok().and_then(|s| Note::from_json(&s))
}

impl Parts {
    pub fn dir_for(out: &str) -> PathBuf {
        PathBuf::from(format!("{out}.parts"))
    }

    /// Open `{out}.parts/`, reusing intact pieces if `note.json` matches this job, or clearing only
    /// our own files if our note belongs to another job. Refuses any non-empty folder without a
    /// readable `note.json` from `em`, and never deletes files that are not ours.
    pub fn open(out: &str, mut note: Note, pieces: &[Piece], film_text: &str) -> Result<(Parts, Vec<bool>), String> {
        let dir = Parts::dir_for(out);
        let mut done = vec![false; pieces.len()];
        let not_ours = || format!("{} is not from em; move it away or give another -o", dir.display());

        if let Ok(meta) = std::fs::symlink_metadata(&dir) {
            if !meta.is_dir() {
                return Err(not_ours());
            }
            let existing = std::fs::read_to_string(dir.join(NOTE)).ok().and_then(|s| Note::from_json(&s));
            match existing {
                Some(old) if old.same_job(&note) => {
                    if note.shot_spp.is_empty() && !old.shot_spp.is_empty() {
                        note.shot_spp = old.shot_spp;
                    }
                    remove_temps(&dir);
                    for (i, p) in pieces.iter().enumerate() {
                        let path = dir.join(p.file_name(note.deep));
                        let hdr = Header { w: note.w, h: note.h, deep: note.deep, count: p.len() };
                        if path.exists() && pack::verify_file(&path, hdr).is_ok() {
                            done[i] = true;
                        }
                    }
                }
                Some(_) => {
                    remove_own_files(&dir)?;
                    write_note(&dir, &note)?;
                }
                None => {
                    let has_any = std::fs::read_dir(&dir)
                        .map_err(|e| format!("{}: {e}", dir.display()))?
                        .next()
                        .is_some();
                    if has_any {
                        return Err(not_ours());
                    }
                    write_note(&dir, &note)?;
                }
            }
        } else {
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            write_note(&dir, &note)?;
        }
        write_film(&dir, film_text)?;
        Ok((Parts { dir, note }, done))
    }

    pub fn film_path(&self) -> PathBuf {
        self.dir.join(FILM)
    }

    pub fn save_note(&self) -> Result<(), String> {
        write_note(&self.dir, &self.note)
    }

    pub fn piece_path(&self, piece: &Piece) -> PathBuf {
        self.dir.join(piece.file_name(self.note.deep))
    }

    pub fn temp_path(&self, run_id: usize, piece: &Piece) -> PathBuf {
        let ext = if self.note.deep { "em16" } else { "em8" };
        self.dir.join(format!(".tmp_{run_id}_{}.{ext}", piece.index))
    }

    pub fn commit(&self, tmp: &Path, piece: &Piece) -> Result<(), String> {
        let dst = self.piece_path(piece);
        std::fs::rename(tmp, &dst).map_err(|e| format!("{}: {e}", dst.display()))
    }

    /// Remove only our own files, then the folder itself if nothing else sits in it.
    pub fn remove(self) {
        let _ = remove_own_files(&self.dir);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

fn is_own_file(name: &str) -> bool {
    if name == NOTE || name == FILM || name.starts_with(".tmp_") {
        return true;
    }
    let Some(stem) = name.strip_suffix(".em8").or_else(|| name.strip_suffix(".em16")) else {
        return false;
    };
    let Some(rest) = stem.strip_prefix('s') else {
        return false;
    };
    let mut parts = rest.split('_');
    let ok = |p: Option<&str>| p.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
    ok(parts.next()) && ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

fn remove_temps(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_file()) && entry.file_name().to_string_lossy().starts_with(".tmp_") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn remove_own_files(dir: &Path) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if entry.file_type().is_ok_and(|t| t.is_file()) && is_own_file(&name.to_string_lossy()) {
            std::fs::remove_file(entry.path()).map_err(|e| format!("{}: {e}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn write_note(dir: &Path, note: &Note) -> Result<(), String> {
    let tmp = dir.join(".tmp_note.json");
    let dst = dir.join(NOTE);
    std::fs::write(&tmp, note.to_json().to_string()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &dst).map_err(|e| format!("{}: {e}", dst.display()))
}

fn write_film(dir: &Path, text: &str) -> Result<(), String> {
    let tmp = dir.join(".tmp_film.em");
    let dst = dir.join(FILM);
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &dst).map_err(|e| format!("{}: {e}", dst.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::pack;

    #[test]
    fn matching_note_resumes_and_changed_note_starts_anew() {
        let dir = std::env::temp_dir().join(format!("em-parts-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("film.mp4");
        let out_str = out.to_string_lossy().to_string();
        let pieces = vec![
            Piece { index: 0, shot: 0, frames: 0..2 },
            Piece { index: 1, shot: 0, frames: 2..4 },
        ];
        let base = Note {
            text_hash: Note::hash_text("ball 3\nshot 1s"),
            w: 16,
            h: 16,
            deep: false,
            paths: "auto".into(),
            version: "em 0.3.1".into(),
            shots: vec![0],
            frames: String::new(),
            pieces: vec![(0, 0, 2), (0, 2, 4)],
            shot_spp: vec![(0, "2".into())],
        };

        let (parts, done) = Parts::open(&out_str, base.clone(), &pieces, "ball 3\nshot 1s").unwrap();
        assert_eq!(done, [false, false]);
        assert_eq!(std::fs::read_to_string(parts.film_path()).unwrap(), "ball 3\nshot 1s");
        // Write valid piece 0.
        let tmp = parts.temp_path(0, &pieces[0]);
        let mut w = pack::create_file(&tmp, Header { w: 16, h: 16, deep: false, count: 2 }).unwrap();
        w.push(&vec![7u8; 16 * 16 * 3]).unwrap();
        w.push(&vec![9u8; 16 * 16 * 3]).unwrap();
        w.finish().unwrap();
        parts.commit(&tmp, &pieces[0]).unwrap();

        // Same job resumes with piece 0 already done and restores shot_spp.
        let (parts2, done2) = Parts::open(&out_str, Note { shot_spp: vec![], ..base.clone() }, &pieces, "ball 3\nshot 1s").unwrap();
        assert_eq!(done2, [true, false]);
        assert_eq!(parts2.note.shot_spp, vec![(0, "2".into())]);

        // Changed text begins anew.
        let (parts3, done3) = Parts::open(&out_str, Note { text_hash: Note::hash_text("ball 4\nshot 1s"), ..base.clone() }, &pieces, "ball 4\nshot 1s").unwrap();
        assert_eq!(done3, [false, false]);
        assert!(!parts2.piece_path(&pieces[0]).exists());

        // Stranger's file inside our parts folder survives both job reset and final remove().
        let stranger = parts3.dir.join("keep_me.txt");
        std::fs::write(&stranger, "important").unwrap();
        let (parts4, _) = Parts::open(&out_str, Note { w: 32, ..base.clone() }, &pieces, "ball 3\nshot 1s").unwrap();
        assert_eq!(std::fs::read_to_string(&stranger).unwrap(), "important");
        parts4.remove();
        assert_eq!(std::fs::read_to_string(&stranger).unwrap(), "important");
        assert!(!dir.join("film.mp4.parts/note.json").exists());
        assert!(!dir.join("film.mp4.parts/film.em").exists());

        // Non-empty folder without a readable note of ours is refused and left untouched.
        let err = Parts::open(&out_str, base.clone(), &pieces, "ball 3\nshot 1s").err().unwrap();
        assert!(err.contains("is not from em; move it away or give another -o"), "{err}");
        assert_eq!(std::fs::read_to_string(&stranger).unwrap(), "important");

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
