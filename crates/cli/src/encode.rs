//! Video files: frames are piped to ffmpeg, which only encodes.

use em_base::V3;
use em_post::{to_bytes, to_words};
use std::io::Write;
use std::process::{Child, Command, Stdio};

/// How a film is stored, chosen by the ending of the file's name.
pub struct Format {
    pub ending: &'static str,
    /// More than eight bits: no dither, sixteen are handed over.
    deep: bool,
    picture: &'static [&'static str],
    pub sound: &'static [&'static str],
}

const FORMATS: [Format; 3] = [
    // Plays everywhere. Fine enough to keep the grain, which is also what
    // keeps gradients from breaking into bands.
    Format {
        ending: "mp4",
        deep: false,
        picture: &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "slow", "-crf", "15", "-tune", "film", "-movflags", "+faststart"],
        sound: &["-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"],
    },
    // Small. The grain is taken out, described by a few numbers and grown
    // again by the player; what is left packs well.
    Format {
        ending: "webm",
        deep: true,
        picture: &["-pix_fmt", "yuv420p10le", "-c:v", "libsvtav1", "-preset", "6", "-crf", "30", "-svtav1-params", "tune=0:film-grain=6:film-grain-denoise=1"],
        sound: &["-c:a", "libopus", "-b:a", "160k"],
    },
    // The master, for cutting and grading.
    Format {
        ending: "mov",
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
}

pub struct Encoder {
    child: Child,
    deep: bool,
}

impl Encoder {
    pub fn new(path: &str, format: &Format, w: usize, h: usize, fps: f32) -> Result<Encoder, String> {
        // Tags have to go through the filters: as options of the encoder they
        // are silently dropped. The values really are sRGB, so say so.
        let filters = "scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int+full_chroma_inp+bicubic,\
             setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=iec61966-2-1";
        let child = Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", if format.deep { "rgb48le" } else { "rgb24" }])
            .args(["-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-", "-vf", filters])
            .args(format.picture)
            .arg(path)
            .env("SVT_LOG", "1")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start ffmpeg: {e}"))?;
        Ok(Encoder { child, deep: format.deep })
    }

    /// Add the picture `px` of sRGB code values, the `n`th of its shot.
    pub fn frame(&mut self, px: &[V3], n: u32) -> Result<(), String> {
        let raw = if self.deep { to_words(px) } else { to_bytes(px, n) };
        self.child.stdin.as_mut().unwrap().write_all(&raw).map_err(|e| format!("ffmpeg stopped: {e}"))
    }

    pub fn finish(mut self) -> Result<(), String> {
        drop(self.child.stdin.take());
        match self.child.wait() {
            Ok(s) if s.success() => Ok(()),
            _ => Err("ffmpeg failed".into()),
        }
    }
}
