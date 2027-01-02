//! Video files: frames are piped to ffmpeg, which only encodes.

use crate::answer::Answer;
use em_base::V3;
use em_post::{to_bytes, to_words};
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;

/// How a film is stored, chosen by the ending of the file's name.
pub struct Format {
    pub ending: &'static str,
    /// What of ffmpeg makes it. Not every build has all.
    needs: [&'static str; 2],
    /// More than eight bits: no dither, sixteen are handed over.
    pub deep: bool,
    picture: &'static [&'static str],
    pub sound: &'static [&'static str],
}

const FORMATS: [Format; 3] = [
    // Plays everywhere. Fine enough to keep the grain, which is also what
    // keeps gradients from breaking into bands.
    Format {
        ending: "mp4",
        needs: ["libx264", "aac"],
        deep: false,
        picture: &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "slow", "-crf", "15", "-tune", "film", "-movflags", "+faststart"],
        sound: &["-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"],
    },
    // Small. The grain is taken out, described by a few numbers and grown
    // again by the player; what is left packs well.
    Format {
        ending: "webm",
        needs: ["libsvtav1", "libopus"],
        deep: true,
        picture: &["-pix_fmt", "yuv420p10le", "-c:v", "libsvtav1", "-preset", "6", "-crf", "30", "-svtav1-params", "tune=0:film-grain=6:film-grain-denoise=1"],
        sound: &["-c:a", "libopus", "-b:a", "160k"],
    },
    // The master, for cutting and grading.
    Format {
        ending: "mov",
        needs: ["prores_ks", "pcm_s24le"],
        deep: true,
        picture: &["-pix_fmt", "yuv422p10le", "-c:v", "prores_ks", "-profile:v", "hq", "-vendor", "apl0"],
        sound: &["-c:a", "pcm_s24le"],
    },
];

impl Format {
    pub fn of(path: &str) -> Result<&'static Format, String> {
        let ending = path.rsplit_once('.').map_or("", |p| p.1);
        FORMATS.iter().find(|f| f.ending == ending).ok_or_else(|| format!("{path}: films are .mp4, .webm (small) or .mov (master)"))
    }

    /// Whether ffmpeg is there and can write it: asked before the first picture
    /// is made, not after.
    pub fn ready(&self) -> Result<(), String> {
        let said = Command::new("ffmpeg").args(["-hide_banner", "-encoders"]).stdin(Stdio::null()).output();
        let said = said.map_err(|_| {
            let get = if cfg!(windows) { "winget install ffmpeg" } else if cfg!(target_os = "macos") { "brew install ffmpeg" } else { "sudo apt install ffmpeg" };
            format!("a film needs ffmpeg, which is not here: {get}; em look and em hear do without")
        })?;
        let said = String::from_utf8_lossy(&said.stdout);
        let has = |f: &Format| f.needs.iter().all(|n| said.split_whitespace().any(|w| w == *n));
        if has(self) {
            return Ok(());
        }
        let others: Vec<_> = FORMATS.iter().filter(|f| has(f)).map(|f| format!(".{}", f.ending)).collect();
        let rather = if others.is_empty() { "another ffmpeg is needed".into() } else { format!("it can write {}", others.join(" and ")) };
        Err(format!("this ffmpeg lacks {} for .{}: {rather}", self.needs.join(" or "), self.ending))
    }
}

/// ffmpeg at work.
pub struct Ffmpeg {
    child: Child,
    /// Collects what it complains of, beside all else: if nobody took that, it would wait.
    says: Option<JoinHandle<Vec<u8>>>,
}

impl Ffmpeg {
    pub fn start(command: &mut Command) -> Result<Ffmpeg, String> {
        let mut child = command.stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("cannot start ffmpeg: {e}"))?;
        let mut from = child.stderr.take().expect("piped");
        let says = std::thread::spawn(move || {
            let mut all = vec![];
            // What came before it broke off is worth telling.
            let _ = from.read_to_end(&mut all);
            all
        });
        Ok(Ffmpeg { child, says: Some(says) })
    }

    pub fn give(&mut self, bytes: &[u8], answer: &Answer) -> Result<(), String> {
        let given = self.child.stdin.as_mut().expect("piped").write_all(bytes);
        given.map_err(|e| {
            self.end(answer);
            format!("ffmpeg stopped: {e}")
        })
    }

    /// Let it finish, tell what it had to say, and give back whether all went well.
    pub fn end(&mut self, answer: &Answer) -> bool {
        drop(self.child.stdin.take());
        let said = self.says.take().and_then(|s| s.join().ok()).unwrap_or_default();
        let said = String::from_utf8_lossy(&said);
        if !said.is_empty() {
            answer.remark(said.strip_suffix('\n').unwrap_or(&said));
        }
        self.child.wait().is_ok_and(|s| s.success())
    }
}

pub struct Encoder {
    ffmpeg: Ffmpeg,
    deep: bool,
}

impl Encoder {
    pub fn new(path: &str, format: &Format, w: usize, h: usize, fps: f32) -> Result<Encoder, String> {
        // Tags have to go through the filters: as options of the encoder they
        // are silently dropped. The values really are sRGB, so say so.
        let filters = "scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int+full_chroma_inp+bicubic,\
             setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=iec61966-2-1";
        let mut command = Command::new("ffmpeg");
        command
            .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", if format.deep { "rgb48le" } else { "rgb24" }])
            .args(["-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-", "-vf", filters])
            .args(format.picture)
            .arg(path)
            .env("SVT_LOG", "1");
        Ok(Encoder { ffmpeg: Ffmpeg::start(&mut command)?, deep: format.deep })
    }

    /// Add the picture `px` of sRGB code values, the `n`th of its shot.
    pub fn frame(&mut self, px: &[V3], n: u32, answer: &Answer) -> Result<(), String> {
        let raw = if self.deep { to_words(px) } else { to_bytes(px, n) };
        self.ffmpeg.give(&raw, answer)
    }

    /// Add raw bytes already packed as `rgb24` or `rgb48le`.
    pub fn raw(&mut self, bytes: &[u8], answer: &Answer) -> Result<(), String> {
        self.ffmpeg.give(bytes, answer)
    }

    pub fn finish(mut self, answer: &Answer) -> Result<(), String> {
        if self.ffmpeg.end(answer) { Ok(()) } else { Err("ffmpeg failed".into()) }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::answer::Told;
    use std::sync::Mutex;

    /// Another program in its place.
    fn ends(script: &str) -> (bool, Vec<String>) {
        let heard = Mutex::new(vec![]);
        let hears = |told: Told| heard.lock().unwrap().push(format!("{told:?}"));
        let mut ffmpeg = Ffmpeg::start(Command::new("sh").args(["-c", script])).unwrap();
        let well = ffmpeg.end(&Answer::to(&hears));
        (well, heard.into_inner().unwrap())
    }

    #[test]
    fn what_ffmpeg_complains_of_is_told() {
        assert_eq!(ends("cat"), (true, vec![]));
        assert_eq!(ends("echo no room >&2; echo at all >&2; exit 1"), (false, vec!["Remark(\"no room\\nat all\")".to_string()]));
        // More than a pipe holds.
        let (well, heard) = ends("head -c 300000 /dev/zero | tr '\\0' x >&2");
        assert!(well && heard[0].len() > 300_000);
    }
}
