//! Video files: frames are piped to ffmpeg, which only encodes.

use std::io::Write;
use std::process::{Child, Command, Stdio};

pub struct Encoder {
    child: Child,
}

impl Encoder {
    pub fn new(path: &str, w: usize, h: usize, fps: f32) -> Result<Encoder, String> {
        let child = Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24"])
            .args(["-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-"])
            .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv"])
            .args(["-c:v", "libx264", "-preset", "slow", "-crf", "15", "-pix_fmt", "yuv420p", "-tune", "film"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "iec61966-2-1"])
            .args(["-movflags", "+faststart", path])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start ffmpeg: {e}"))?;
        Ok(Encoder { child })
    }
    pub fn frame(&mut self, rgb: &[u8]) -> Result<(), String> {
        self.child.stdin.as_mut().unwrap().write_all(rgb).map_err(|e| format!("ffmpeg stopped: {e}"))
    }
    pub fn finish(mut self) -> Result<(), String> {
        drop(self.child.stdin.take());
        match self.child.wait() {
            Ok(s) if s.success() => Ok(()),
            _ => Err("ffmpeg failed".into()),
        }
    }
}
