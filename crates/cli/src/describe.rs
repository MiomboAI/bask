//! A single rendered picture told in words and structured data, from its
//! computed pixels and the renderer's own first-hit item map, without tracing
//! any further rays.

use crate::answer::Answer;
use crate::json::{object, rounded, Json};
use em_base::{color, v3, Aabb, V3};
use em_lang::{Cast, CastThing};
use em_post::photo::{place_name, Whole};
use em_scene::Camera;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Seen things listed one by one; the rest are counted.
pub const MAX_SEEN: usize = 8;
/// Unseen named things listed one by one; the rest are counted.
const MAX_UNSEEN: usize = 8;
/// Noise standard deviation (of 255) above which a picture is noisier than
/// ordinary film grain.
pub const NOISE_LIMIT: f32 = 5.5;
/// Blur diameter in thousandths of the picture's width above which a thing
/// looks out of focus.
const BLUR_THOUSANDTHS: f32 = 3.5;
/// Minimum blur disc radius in pixels so small thumbnails are not called blurred.
const BLUR_PIXELS: f32 = 1.2;

/// Plain everyday colour names, indexed by the Oklab lookup table.
const PALETTE: [&str; 17] = [
    "white", "black", "grey", "cream", "beige", "tan", "brown",
    "red", "orange", "yellow", "olive", "green", "teal", "blue",
    "navy", "purple", "pink",
];

const WHITE_IDX: usize = 0;
const BLACK_IDX: usize = 1;
const GREY_IDX: usize = 2;
const CREAM_IDX: usize = 3;
const BEIGE_IDX: usize = 4;
const TAN_IDX: usize = 5;
const BROWN_IDX: usize = 6;
const RED_IDX: usize = 7;
const ORANGE_IDX: usize = 8;
const YELLOW_IDX: usize = 9;
const OLIVE_IDX: usize = 10;
const GREEN_IDX: usize = 11;
const TEAL_IDX: usize = 12;
const BLUE_IDX: usize = 13;
const NAVY_IDX: usize = 14;
const PURPLE_IDX: usize = 15;
const PINK_IDX: usize = 16;

/// Classify an Oklab colour `(L, a, b)` into one of `PALETTE`.
fn classify_oklab(lab: V3) -> usize {
    let (l, c) = (lab.x, lab.y.hypot(lab.z));
    if l < 0.14 || (l < 0.22 && c < 0.052) {
        return BLACK_IDX;
    }
    if c < 0.024 {
        return if l < 0.26 {
            BLACK_IDX
        } else if l > 0.80 {
            WHITE_IDX
        } else {
            GREY_IDX
        };
    }
    let h = lab.z.atan2(lab.y).to_degrees().rem_euclid(360.0);
    // Low-chroma warm tones: cream, beige, tan and brown.
    if c < 0.068 && (32.0..=108.0).contains(&h) {
        return if l > 0.95 && c < 0.028 {
            WHITE_IDX
        } else if l > 0.85 {
            CREAM_IDX
        } else if l > 0.72 {
            BEIGE_IDX
        } else if l > 0.56 {
            TAN_IDX
        } else if l >= 0.24 {
            BROWN_IDX
        } else {
            BLACK_IDX
        };
    }
    if !(32.0..338.0).contains(&h) {
        if l > 0.70 && (c < 0.17 || h >= 345.0) {
            PINK_IDX
        } else if h > 18.0 && h < 32.0 && l < 0.55 && c < 0.10 {
            BROWN_IDX
        } else {
            RED_IDX
        }
    } else if h < 72.0 {
        if l < 0.48 {
            BROWN_IDX
        } else if c < 0.095 {
            if l > 0.72 { BEIGE_IDX } else { TAN_IDX }
        } else {
            ORANGE_IDX
        }
    } else if h < 112.0 {
        if l < 0.54 {
            OLIVE_IDX
        } else if c < 0.08 && l > 0.84 {
            CREAM_IDX
        } else if c < 0.08 && l > 0.68 {
            BEIGE_IDX
        } else {
            YELLOW_IDX
        }
    } else if h < 168.0 {
        if h < 128.0 && l < 0.52 && c < 0.09 { OLIVE_IDX } else { GREEN_IDX }
    } else if h < 216.0 {
        if c < 0.045 { GREY_IDX } else { TEAL_IDX }
    } else if h < 276.0 {
        if c < 0.045 {
            if l < 0.28 { BLACK_IDX } else { GREY_IDX }
        } else if l < 0.38 {
            NAVY_IDX
        } else {
            BLUE_IDX
        }
    } else if c < 0.055 {
        if l < 0.28 { BLACK_IDX } else { GREY_IDX }
    } else if l > 0.70 && h > 312.0 {
        PINK_IDX
    } else {
        PURPLE_IDX
    }
}

/// 256-entry sRGB-to-linear table so colour naming has no startup cost and full 8-bit precision.
fn srgb_table() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| color::srgb_to_linear(i as f32 / 255.0)))
}

/// Classify an 8-bit sRGB pixel into one of `PALETTE`.
fn classify_rgb(rgb: [u8; 3]) -> usize {
    let [r, g, b] = rgb;
    if r.max(g).max(b) <= 10 {
        return BLACK_IDX;
    }
    if r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2 && r.abs_diff(b) <= 2 {
        let m = (r as u16 + g as u16 + b as u16) / 3;
        return if m <= 36 { BLACK_IDX } else if m >= 189 { WHITE_IDX } else { GREY_IDX };
    }
    let t = srgb_table();
    classify_oklab(color::lab(v3(t[r as usize], t[g as usize], t[b as usize])))
}

/// Plain colour word for a single sRGB pixel as rendered.
#[cfg(test)]
pub fn colour_word(rgb: [u8; 3]) -> &'static str {
    PALETTE[classify_rgb(rgb)]
}

/// Whole-picture summary from the computed pixels.
#[derive(Clone, Debug)]
pub struct WholeView {
    pub middle: f32,
    pub black: f32,
    pub burnt: f32,
    pub burnt_at: Option<&'static str>,
    pub noise: f32,
    pub focus_blurred: bool,
    pub notes: Vec<String>,
}

/// One named thing visible in the rendered picture.
#[derive(Clone, Debug)]
pub struct SeenThing {
    pub name: String,
    pub place: &'static str,
    /// Visible height in the picture, in percent (0..100).
    pub high: f32,
    pub px: usize,
    /// Share hidden behind other things, in percent (0..100).
    pub hidden: f32,
    /// Share extending outside the picture edges, in percent (0..100).
    pub cut: f32,
    /// Main colour as it looks in the rendered pixels.
    pub colour: &'static str,
    pub dark: bool,
    pub burnt: bool,
    pub blurred: bool,
}

/// One named thing that has no visible pixels in the picture.
#[derive(Clone, Debug)]
pub struct UnseenThing {
    pub name: String,
    pub why: String,
    /// The clear thing in front, if that is all that keeps it from being met first.
    pub through: Option<String>,
}

/// Complete description of a single rendered picture.
#[derive(Clone, Debug)]
pub struct Picture {
    pub whole: WholeView,
    pub seen: Vec<SeenThing>,
    pub more: usize,
    pub unseen: Vec<UnseenThing>,
}

/// Blur radius histogram (half-pixel bins up to 31.5 px) so a broad surface
/// crossing the plane of focus is judged by its sharpest fifth rather than its far edge.
const BLUR_BINS: usize = 64;

fn blur_p20(bins: &[u32; BLUR_BINS], total: usize) -> f32 {
    if total == 0 {
        return 0.0;
    }
    let want = (total / 5).max(1) as u32;
    let mut seen = 0u32;
    for (k, &c) in bins.iter().enumerate() {
        seen += c;
        if seen >= want {
            return k as f32 * 0.5;
        }
    }
    (BLUR_BINS - 1) as f32 * 0.5
}

/// Per-thing accumulators during the single pass over the picture's pixels.
#[derive(Clone)]
struct Acc {
    px: usize,
    min_x: usize,
    max_x: usize,
    min_y: usize,
    max_y: usize,
    sum_x: u64,
    sum_y: u64,
    sum_r: u64,
    sum_g: u64,
    sum_b: u64,
    sum_luma: u64,
    burnt_px: usize,
    blur_bins: [u32; BLUR_BINS],
    blur_n: usize,
    bins: [u32; PALETTE.len()],
    colour_n: usize,
}

impl Default for Acc {
    fn default() -> Acc {
        Acc {
            px: 0,
            min_x: usize::MAX,
            max_x: 0,
            min_y: usize::MAX,
            max_y: 0,
            sum_x: 0,
            sum_y: 0,
            sum_r: 0,
            sum_g: 0,
            sum_b: 0,
            sum_luma: 0,
            burnt_px: 0,
            blur_bins: [0; BLUR_BINS],
            blur_n: 0,
            bins: [0; PALETTE.len()],
            colour_n: 0,
        }
    }
}

/// Mid-shutter camera basis for projecting surface samples without tracing rays.
struct Proj {
    o: V3,
    x: V3,
    y: V3,
    z: V3,
    half: f32,
    aspect: f32,
    w: usize,
    h: usize,
    panorama: bool,
}

impl Proj {
    fn new(cam: &Camera, w: usize, h: usize) -> Proj {
        let o = cam.xf[0].o.mix(cam.xf[1].o, 0.5);
        let x = cam.xf[0].x.mix(cam.xf[1].x, 0.5).norm();
        let y = cam.xf[0].y.mix(cam.xf[1].y, 0.5).norm();
        let z = cam.xf[0].z.mix(cam.xf[1].z, 0.5).norm();
        Proj { o, x, y, z, half: cam.half_width(), aspect: w as f32 / h.max(1) as f32, w, h, panorama: cam.panorama }
    }

    /// Project a world point to pixel coordinates `(fx, fy)` and forward depth.
    /// Returns `None` if behind the camera.
    fn point(&self, p: V3) -> Option<(f32, f32, f32)> {
        let d = p - self.o;
        let far = -d.dot(self.z);
        if self.panorama {
            let len = d.len();
            if len < 1e-4 {
                return None;
            }
            let dir = d / len;
            let u = 0.5 + dir.dot(self.x).atan2(-dir.dot(self.z)) / std::f32::consts::TAU;
            let v = 0.5 - dir.dot(self.y).clamp(-1.0, 1.0).asin() / std::f32::consts::PI;
            return Some((u * self.w as f32, v * self.h as f32, len));
        }
        if far <= 1e-3 {
            return None;
        }
        let nx = d.dot(self.x) / (self.half * far);
        let ny = d.dot(self.y) / (self.half * far) * self.aspect;
        let u = (nx + 1.0) * 0.5;
        let v = (1.0 - ny) * 0.5;
        Some((u * self.w as f32, v * self.h as f32, far))
    }

    /// Nearest forward distance of any corner of `bounds` from the camera.
    fn min_depth(&self, bounds: &Aabb) -> f32 {
        let mut near = f32::INFINITY;
        for c in corners(bounds) {
            near = near.min(-(c - self.o).dot(self.z));
        }
        near
    }

    /// Farthest forward distance of any corner of `bounds` from the camera.
    fn max_depth(&self, bounds: &Aabb) -> f32 {
        let mut far = f32::NEG_INFINITY;
        for c in corners(bounds) {
            far = far.max(-(c - self.o).dot(self.z));
        }
        far
    }
}

fn corners(b: &Aabb) -> [V3; 8] {
    [
        v3(b.lo.x, b.lo.y, b.lo.z),
        v3(b.hi.x, b.lo.y, b.lo.z),
        v3(b.lo.x, b.hi.y, b.lo.z),
        v3(b.hi.x, b.hi.y, b.lo.z),
        v3(b.lo.x, b.lo.y, b.hi.z),
        v3(b.hi.x, b.lo.y, b.hi.z),
        v3(b.lo.x, b.hi.y, b.hi.z),
        v3(b.hi.x, b.hi.y, b.hi.z),
    ]
}

impl Picture {
    /// Describe one rendered picture from its developed 8-bit `rgb`, the
    /// renderer's first-hit `item` map (strided by `item_step`), optional
    /// per-pixel `blur` disc radii, `whole` tone/noise metrics, and the frame's
    /// `cast` of named things.
    #[allow(clippy::too_many_arguments)]
    pub fn of(rgb: &[u8], w: usize, h: usize, cam: &Camera, cast: &Cast, item: &[u32], item_step: usize, blur: &[f32], whole: &Whole) -> Picture {
        let n = w * h;
        let item_step = item_step.max(1);
        let (iw, ih) = (w.div_ceil(item_step), h.div_ceil(item_step));
        let has_item = item.len() == iw * ih;
        let has_blur = blur.len() == n;
        let scan = item_step.max(if n > 100_000 { 2 } else { 1 });
        let mut accs = vec![Acc::default(); cast.things.len()];

        // Central 20% box to find what the camera is pointed at.
        let (cx0, cx1) = (w * 2 / 5, (w * 3 / 5).max(w * 2 / 5 + 1));
        let (cy0, cy1) = (h * 2 / 5, (h * 3 / 5).max(h * 2 / 5 + 1));
        let mut centre_counts = vec![0usize; cast.things.len()];
        let (mut centre_blur_bins, mut centre_blur_n) = ([0u32; BLUR_BINS], 0usize);

        if rgb.len() >= n * 3 && (has_item || has_blur) {
            for y in (0..h).step_by(scan) {
                let in_cy = y >= cy0 && y < cy1;
                let row = y * w;
                let irow = (y / item_step) * iw;
                for x in (0..w).step_by(scan) {
                    let i = row + x;
                    let in_c = in_cy && x >= cx0 && x < cx1;
                    let b = if has_blur {
                        let r = blur[i];
                        if r.is_finite() { Some(r.abs()) } else { None }
                    } else {
                        None
                    };
                    if in_c && has_blur {
                        if let Some(r) = b {
                            centre_blur_bins[(r * 2.0).min((BLUR_BINS - 1) as f32) as usize] += 1;
                            centre_blur_n += 1;
                        }
                    }
                    if !has_item {
                        continue;
                    }
                    let raw = item[irow + x / item_step];
                    if raw == u32::MAX {
                        continue;
                    }
                    let Some(Some(ti)) = cast.owner.get(raw as usize) else { continue };
                    let t = *ti as usize;
                    if in_c {
                        centre_counts[t] += 1;
                    }
                    let k = i * 3;
                    let (r, g, bl) = (rgb[k], rgb[k + 1], rgb[k + 2]);
                    let luma = (54 * r as u32 + 183 * g as u32 + 19 * bl as u32) >> 8;
                    let a = &mut accs[t];
                    a.px += 1;
                    a.min_x = a.min_x.min(x);
                    a.max_x = a.max_x.max(x);
                    a.min_y = a.min_y.min(y);
                    a.max_y = a.max_y.max(y);
                    a.sum_x += x as u64;
                    a.sum_y += y as u64;
                    a.sum_r += r as u64;
                    a.sum_g += g as u64;
                    a.sum_b += bl as u64;
                    a.sum_luma += luma as u64;
                    if luma >= 240 {
                        a.burnt_px += 1;
                    }
                    if has_blur {
                        if let Some(br) = b {
                            a.blur_bins[(br * 2.0).min((BLUR_BINS - 1) as f32) as usize] += 1;
                            a.blur_n += 1;
                        }
                    }
                    // Every sample of small objects is classified; large ones stride for speed.
                    if a.px <= 32 || (a.px & 15) == 0 {
                        a.bins[classify_rgb([r, g, bl])] += 1;
                        a.colour_n += 1;
                    }
                }
            }
        }

        let proj = Proj::new(cam, w, h);
        let wf = w.max(1) as f32;
        let hf = h.max(1) as f32;
        let is_blurred = |r: f32| r > BLUR_PIXELS && (2.0 * r / wf * 1000.0) > BLUR_THOUSANDTHS;

        let mut all_seen = vec![];
        let mut unseen = vec![];
        let mut blur_by_thing = vec![0.0f32; cast.things.len()];
        let mut is_backdrop = vec![false; cast.things.len()];

        for (t, (thing, acc)) in cast.things.iter().zip(&accs).enumerate() {
            if acc.px > 0 {
                let cx = (acc.sum_x as f64 / acc.px as f64 + 0.5) as f32 / wf;
                let cy = (acc.sum_y as f64 / acc.px as f64 + 0.5) as f32 / hf;
                let high = (acc.max_y - acc.min_y + scan) as f32 / hf * 100.0;
                let mean_luma = (acc.sum_luma as f64 / acc.px as f64) as f32;
                let sharp_blur = blur_p20(&acc.blur_bins, acc.blur_n);
                blur_by_thing[t] = sharp_blur;
                let (hidden, cut) = seen_visibility(t as u32, thing, &proj, item, iw, ih, item_step, cast);
                is_backdrop[t] = high >= 70.0 && cut >= 50.0;
                let mean_rgb = [
                    (acc.sum_r as f64 / acc.px as f64).round().clamp(0.0, 255.0) as u8,
                    (acc.sum_g as f64 / acc.px as f64).round().clamp(0.0, 255.0) as u8,
                    (acc.sum_b as f64 / acc.px as f64).round().clamp(0.0, 255.0) as u8,
                ];
                let colour = main_colour(&acc.bins, acc.colour_n, mean_luma, mean_rgb, whole.noise > NOISE_LIMIT);
                let dark = mean_luma < 24.0;
                let burnt = acc.burnt_px as f32 / acc.px as f32 >= 0.15 || mean_luma >= 238.0;
                all_seen.push(SeenThing {
                    name: thing.name.clone(),
                    place: place_name(cx, cy),
                    high: high.min(100.0),
                    px: acc.px * scan * scan,
                    hidden,
                    cut,
                    colour,
                    dark,
                    burnt,
                    blurred: is_blurred(sharp_blur),
                });
            } else {
                let (why, front) = unseen_reason(t, thing, &proj, item, iw, ih, item_step, cast);
                let through = front.map(|f| &cast.things[f]).filter(|f| f.clear).map(|f| f.name.clone());
                unseen.push(UnseenThing { name: thing.name.clone(), why, through });
            }
        }

        // Focus sharpness on what the camera is pointed at: prefer a foreground
        // subject in the centre over a broad cut-off table/floor behind it.
        let fg_aimed = centre_counts
            .iter()
            .enumerate()
            .filter(|&(t, &c)| c > 0 && !is_backdrop[t])
            .max_by_key(|(_, &c)| c)
            .map(|(t, _)| t);
        let any_fg_sharp = all_seen.iter().any(|s| !(s.high >= 70.0 && s.cut >= 50.0) && !s.blurred);
        let (focus_on, focus_blurred) = match fg_aimed {
            Some(t) => (Some(cast.things[t].name.clone()), is_blurred(blur_by_thing[t])),
            None if any_fg_sharp => (None, false),
            None => {
                let any_aimed = centre_counts.iter().enumerate().filter(|(_, &c)| c > 0).max_by_key(|(_, &c)| c).map(|(t, _)| t);
                match any_aimed {
                    Some(t) => (Some(cast.things[t].name.clone()), is_blurred(blur_by_thing[t])),
                    None => (None, is_blurred(blur_p20(&centre_blur_bins, centre_blur_n))),
                }
            }
        };

        all_seen.sort_by(|a, b| b.px.cmp(&a.px).then(a.name.cmp(&b.name)));
        let more = all_seen.len().saturating_sub(MAX_SEEN);
        let seen: Vec<SeenThing> = all_seen.into_iter().take(MAX_SEEN).collect();

        let notes = whole_notes(whole, focus_blurred, focus_on.as_deref());
        let whole_view = WholeView {
            middle: whole.middle,
            black: whole.black,
            burnt: whole.burnt,
            burnt_at: whole.burnt_at,
            noise: whole.noise,
            focus_blurred,
            notes,
        };
        Picture { whole: whole_view, seen, more, unseen }
    }

    /// Plain-language lines to print under `em look`'s summary line.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![];
        if !self.whole.notes.is_empty() {
            out.push(format!("whole: {}", self.whole.notes.join(", ")));
        }
        for s in &self.seen {
            out.push(format!("  {}", seen_line(s)));
        }
        if self.more > 0 {
            out.push(format!("  and {} more", self.more));
        }
        let (behind, unseen): (Vec<_>, Vec<_>) = self.unseen.iter().partition(|u| u.through.is_some());
        let listed = |all: &[&UnseenThing], one: &dyn Fn(&UnseenThing) -> String| {
            let mut parts: Vec<String> = all.iter().take(MAX_UNSEEN).map(|u| one(u)).collect();
            if all.len() > MAX_UNSEEN {
                parts.push(format!("and {} more", all.len() - MAX_UNSEEN));
            }
            parts.join(", ")
        };
        if !behind.is_empty() {
            out.push(format!("through clear things: {}", listed(&behind, &|u| format!("{} ({})", u.name, u.why))));
        }
        if !unseen.is_empty() {
            out.push(format!("not seen: {}", listed(&unseen, &|u| format!("{} ({})", u.name, u.why))));
        }
        out
    }

    /// Emit structured facts and items for `--json` and `em mcp`.
    pub fn emit_data(&self, answer: &Answer) {
        let whole = object([
            ("middle", rounded(self.whole.middle.round())),
            ("black", rounded(self.whole.black.round())),
            ("burnt", rounded(self.whole.burnt.round())),
            ("where", self.whole.burnt_at.filter(|_| self.whole.burnt >= 1.5).unwrap_or("").into()),
            ("noise", if self.whole.noise > NOISE_LIMIT { rounded(self.whole.noise.round()) } else { Json::Text(String::new()) }),
            ("focus", if self.whole.focus_blurred { "blurred" } else { "sharp" }.into()),
            ("note", self.whole.notes.join(", ").into()),
        ]);
        answer.fact("whole", whole);
        for s in &self.seen {
            let mut flags = vec![];
            if s.dark {
                flags.push("dark");
            }
            if s.burnt {
                flags.push("burnt");
            }
            if s.blurred {
                flags.push("blurred");
            }
            let mut fields = vec![
                ("name", Json::from(s.name.clone())),
                ("place", Json::from(s.place)),
                ("high", rounded(s.high.round().max(1.0))),
            ];
            if s.hidden > 10.5 {
                fields.push(("hidden", rounded(s.hidden.round())));
            }
            if s.cut > 10.5 {
                fields.push(("cut", rounded(s.cut.round())));
            }
            fields.push(("colour", Json::from(s.colour)));
            if !flags.is_empty() {
                fields.push(("note", Json::from(flags.join(" "))));
            }
            answer.item("seen", Json::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect()));
        }
        if self.more > 0 {
            answer.fact("more", self.more);
        }
        for u in self.unseen.iter().take(MAX_UNSEEN) {
            answer.item(if u.through.is_some() { "through" } else { "unseen" }, object([("name", u.name.clone().into()), ("why", u.why.clone().into())]));
        }
    }
}

/// Format one seen thing compactly: `mug centre 48%h 22% hidden red blurred`.
fn seen_line(s: &SeenThing) -> String {
    let high = if s.high < 0.5 { "<1%h".into() } else { format!("{:.0}%h", s.high) };
    let mut parts = vec![s.name.clone(), s.place.into(), high];
    if s.hidden > 10.5 {
        parts.push(format!("{:.0}% hidden", s.hidden));
    }
    if s.cut > 10.5 {
        parts.push(format!("{:.0}% cut", s.cut));
    }
    parts.push(s.colour.into());
    if s.dark {
        parts.push("dark".into());
    }
    if s.burnt {
        parts.push("burnt".into());
    }
    if s.blurred {
        parts.push("blurred".into());
    }
    parts.join(" ")
}

/// What stands out about the picture as a whole, against the 48-photograph norms.
fn whole_notes(w: &Whole, focus_blurred: bool, focus_on: Option<&str>) -> Vec<String> {
    let mut notes = vec![];
    let nearly_black = w.mean < 5.0 || w.black >= 95.0;
    let nearly_white = w.mean > 245.0 || w.burnt >= 95.0;
    if nearly_black {
        if w.mean < 1.0 && w.burnt < 0.5 {
            notes.push("all black".into());
        } else {
            notes.push(format!("nearly all black ({:.0}% black)", w.black));
        }
    } else if nearly_white {
        notes.push(format!("nearly all white ({:.0}% burnt)", w.burnt));
    } else {
        if w.mean < 40.0 || w.middle < 32.0 {
            notes.push(format!("dark (middle {:.0})", w.middle));
        } else if w.mean > 185.0 || w.middle > 205.0 {
            notes.push(format!("bright (middle {:.0})", w.middle));
        }
        if w.black >= 35.0 {
            notes.push(format!("{:.0}% black", w.black));
        }
    }
    if !nearly_white && w.burnt >= 1.5 {
        match w.burnt_at {
            Some(at) => notes.push(format!("{:.0}% burnt at {at}", w.burnt)),
            None => notes.push(format!("{:.0}% burnt", w.burnt)),
        }
    }
    if w.noise > NOISE_LIMIT {
        notes.push(format!("noisy ({:.0})", w.noise));
    }
    if focus_blurred && !nearly_black && !nearly_white {
        match focus_on {
            Some(name) => notes.push(format!("out of focus on {name}")),
            None => notes.push("out of focus".into()),
        }
    }
    notes
}

/// Dominant perceived colour of a thing from its rendered pixels.
fn main_colour(bins: &[u32; PALETTE.len()], total: usize, mean_luma: f32, mean_rgb: [u8; 3], noisy: bool) -> &'static str {
    if total == 0 {
        return "grey";
    }
    let black_share = bins[BLACK_IDX] as f32 / total as f32;
    // In a noisy raw trace, per-pixel colours scatter wildly; the pixel mean cancels zero-mean noise.
    if noisy && black_share < 0.65 {
        return PALETTE[classify_rgb(mean_rgb)];
    }
    // When pale neutral pixels split across white/grey/cream/beige/tan so a minority dark-shadow
    // bin would otherwise win by plurality, classify the object's mean colour instead.
    let pale_neutral = (bins[WHITE_IDX] + bins[GREY_IDX] + bins[CREAM_IDX] + bins[BEIGE_IDX] + bins[TAN_IDX]) as f32 / total as f32;
    if pale_neutral >= 0.50 && black_share < 0.35 {
        return PALETTE[classify_rgb(mean_rgb)];
    }
    let chroma_count: u32 = bins.iter().enumerate().filter(|&(i, _)| i != WHITE_IDX && i != BLACK_IDX && i != GREY_IDX).map(|(_, &c)| c).sum();
    // On a side-lit coloured object, shadow pixels should not drown out its colour
    // unless the object as a whole looks dark.
    let skip_black = mean_luma >= 18.0 && black_share < 0.70 && chroma_count as f32 >= 0.30 * total as f32;
    let best = bins
        .iter()
        .enumerate()
        .filter(|&(i, _)| !(skip_black && i == BLACK_IDX))
        .max_by_key(|(_, &c)| c)
        .map_or(GREY_IDX, |(i, _)| i);
    PALETTE[best]
}

/// Hidden and cut-off shares (0..100%) of a seen thing, tested by projecting its
/// sampled surface points into the already-computed `item` map.
#[allow(clippy::too_many_arguments)]
fn seen_visibility(thing_idx: u32, thing: &CastThing, proj: &Proj, item: &[u32], iw: usize, ih: usize, item_step: usize, cast: &Cast) -> (f32, f32) {
    if thing.samples.is_empty() || item.len() != iw * ih || iw == 0 || ih == 0 {
        return (0.0, 0.0);
    }
    let front_n = thing.samples.iter().filter(|(p, n)| (proj.o - *p).dot(*n) > 0.0).count();
    let use_front = front_n >= 8;
    let (mut total, mut outside, mut in_frame, mut blocked) = (0usize, 0usize, 0usize, 0usize);
    for (p, n) in &thing.samples {
        if use_front && (proj.o - *p).dot(*n) <= 0.0 {
            continue;
        }
        total += 1;
        let Some((fx, fy, _)) = proj.point(*p) else {
            outside += 1;
            continue;
        };
        if fx < 0.0 || fx >= proj.w as f32 || fy < 0.0 || fy >= proj.h as f32 {
            outside += 1;
            continue;
        }
        in_frame += 1;
        let sx = (fx as usize / item_step).min(iw - 1);
        let sy = (fy as usize / item_step).min(ih - 1);
        if seen_near(thing_idx, sx, sy, iw, ih, item, cast) {
            continue;
        }
        // Sky at the projected point means a grazing sample, not an occluder in front.
        if item[sy * iw + sx] == u32::MAX {
            continue;
        }
        blocked += 1;
    }
    let cut = 100.0 * outside as f32 / total.max(1) as f32;
    let hidden = if in_frame > 0 { 100.0 * blocked as f32 / in_frame as f32 } else { 0.0 };
    (hidden, cut)
}

/// Does `thing_idx` appear within the 3x3 pixel neighbourhood of `(sx, sy)`?
fn seen_near(thing_idx: u32, sx: usize, sy: usize, w: usize, h: usize, item: &[u32], cast: &Cast) -> bool {
    let x0 = sx.saturating_sub(1);
    let x1 = (sx + 1).min(w - 1);
    let y0 = sy.saturating_sub(1);
    let y1 = (sy + 1).min(h - 1);
    for y in y0..=y1 {
        let row = y * w;
        for x in x0..=x1 {
            let raw = item[row + x];
            if raw != u32::MAX && cast.owner.get(raw as usize).copied().flatten() == Some(thing_idx) {
                return true;
            }
        }
    }
    false
}

/// Why a named thing has zero visible pixels: outside of the picture, too small,
/// or behind another object.
#[allow(clippy::too_many_arguments)]
fn unseen_reason(thing_idx: usize, thing: &CastThing, proj: &Proj, item: &[u32], iw: usize, ih: usize, item_step: usize, cast: &Cast) -> (String, Option<usize>) {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut in_frame = 0usize;
    let mut any_front = false;
    let mut blockers: HashMap<Option<u32>, usize> = HashMap::new();
    let has_item = item.len() == iw * ih && iw > 0 && ih > 0;

    let sample_pts = thing.samples.iter().map(|(p, _)| *p).chain(corners(&thing.bounds)).chain(std::iter::once(thing.bounds.center()));
    let own_far = proj.max_depth(&thing.bounds);

    for p in sample_pts {
        let Some((fx, fy, _)) = proj.point(p) else { continue };
        any_front = true;
        min_x = min_x.min(fx);
        max_x = max_x.max(fx);
        min_y = min_y.min(fy);
        max_y = max_y.max(fy);
        if fx >= 0.0 && fx < proj.w as f32 && fy >= 0.0 && fy < proj.h as f32 {
            in_frame += 1;
            if has_item {
                let sx = (fx as usize / item_step).min(iw - 1);
                let sy = (fy as usize / item_step).min(ih - 1);
                let raw = item[sy * iw + sx];
                if raw != u32::MAX {
                    let owner = cast.owner.get(raw as usize).copied().flatten();
                    // Ignore a named blocker that lies strictly behind this thing (e.g. a wall behind a sub-pixel speck).
                    let behind = owner.is_some_and(|o| o as usize != thing_idx && proj.min_depth(&cast.things[o as usize].bounds) > own_far + 0.1);
                    if !behind && owner != Some(thing_idx as u32) {
                        *blockers.entry(owner).or_default() += 1;
                    }
                }
            }
        }
    }

    let overlaps_frame = any_front && max_x >= 0.0 && min_x < proj.w as f32 && max_y >= 0.0 && min_y < proj.h as f32;
    if in_frame == 0 && !overlaps_frame {
        return ("outside of the picture".into(), None);
    }
    let proj_w = (max_x - min_x).max(0.0);
    let proj_h = (max_y - min_y).max(0.0);
    // Check whether a real named occluder stands in front, or whether the thing is simply too small to hit a pixel.
    let named_blocker = blockers
        .iter()
        .filter_map(|(&k, &v)| Some((k?, v)))
        .max_by_key(|&(_, v)| v);
    if proj_w.max(proj_h) < 3.5 && named_blocker.is_none() {
        return ("too small".into(), None);
    }
    if let Some((b_idx, _)) = named_blocker {
        // A sub-pixel speck sitting in front of a larger surface (like a table) shares depth with the table.
        if proj_w.max(proj_h) < 2.5 && proj.min_depth(&cast.things[b_idx as usize].bounds) >= proj.min_depth(&thing.bounds) - 0.5 {
            return ("too small".into(), None);
        }
        return (format!("behind {}", cast.things[b_idx as usize].name), Some(b_idx as usize));
    }
    if blockers.get(&None).copied().unwrap_or(0) > 0 {
        if proj_w.max(proj_h) < 3.0 {
            return ("too small".into(), None);
        }
        return (if cast.place.is_some() { "behind wall".into() } else { "hidden".into() }, None);
    }
    ("too small".into(), None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_lang::{Cache, Film};
    use em_post::photo::unlike_and_whole;
    use em_post::{develop, meter, to_bytes};
    use em_render::sketch::sketch;
    use em_render::{Settings, ShotCache};

    #[test]
    fn plain_colours_match_perceived_srgb() {
        let cases = [
            ([245, 245, 245], "white"),
            ([5, 5, 5], "black"),
            ([128, 128, 128], "grey"),
            ([195, 35, 30], "red"),
            ([220, 115, 25], "orange"),
            ([230, 195, 50], "yellow"),
            ([55, 130, 50], "green"),
            ([40, 90, 165], "blue"),
            ([105, 65, 42], "brown"),
            ([235, 225, 200], "cream"),
            ([215, 145, 165], "pink"),
            ([110, 60, 135], "purple"),
            ([95, 94, 104], "grey"),
            ([77, 68, 94], "grey"),
            ([25, 12, 7], "black"),
            ([11, 18, 49], "navy"),
            ([95, 0, 2], "red"),
            ([195, 179, 95], "yellow"),
        ];
        for (rgb, want) in cases {
            assert_eq!(colour_word(rgb), want, "{rgb:?}");
        }
    }

    fn sketch_describe(src: &str, w: usize, h: usize) -> Picture {
        let film = Film::compile(src).unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let (scene, cast) = stage.scene_with_cast(0).unwrap();
        let set = Settings { w, h, seed: 1, ..Settings::default() }.with_paths(1.0);
        let s = sketch(&scene, &mut ShotCache::default(), &set).unwrap();
        let exp = meter(std::slice::from_ref(&s.small), &scene.look);
        let px = develop(s.px, w, h, &exp, &scene.camera, &scene.look, 0);
        let rgb = to_bytes(&px, 0);
        let (_, whole) = unlike_and_whole(&rgb, w, h, true, &s.item, s.item_step);
        Picture::of(&rgb, w, h, &scene.camera, &cast, &s.item, s.item_step, &s.blur, &whole)
    }

    #[test]
    fn describes_seen_hidden_outside_and_stays_under_120_tokens() {
        let src = "\
studio
a = box 10 red at -15,0,0
b = ball 5 blue at 0,0,0
c = cyl 4,10 green at 15,0,0
d = box 8 yellow at -8,0,-12
e = ball 4 white at 8,0,-12
hidden_pea = ball 2 red at 0,2,-18
off_box = box 6 green at 250,0,0
shot 1s 50mm f8 still from 0,18,75 to 0,5,0";
        let pic = sketch_describe(src, 320, 180);
        let text = pic.lines().join("\n");
        // Under 120 tokens (~480 chars) for five seen things plus unseen notes.
        assert!(pic.seen.len() >= 5, "{text}");
        assert!(text.len() <= 480, "too long ({} chars):\n{text}", text.len());
        assert!(pic.unseen.iter().any(|u| u.name == "off_box" && u.why == "outside of the picture"), "{text}");
        assert!(pic.unseen.iter().any(|u| u.name == "hidden_pea" && u.why == "behind b"), "{text}");
    }

    /// Sunflowers behind a pane fill the picture, and nobody should be sent to look for them.
    #[test]
    fn what_stands_behind_clear_glass_is_not_called_unseen() {
        let src = "studio\npane = box 12,14,1 glass at 0,0,0\nball = ball 2 red at 0,4,-10\nbrick = box 20 grey at 60,0,0\npea = ball 2 blue at 75,4,-40\nshot 1s 35mm f8 still from 0,18,90 to 20,15,0";
        let pic = sketch_describe(src, 320, 180);
        let text = pic.lines().join("\n");
        assert!(text.contains("through clear things: ball (behind pane)") && !text.contains("not seen: ball"), "{text}");
    }

    #[test]
    fn black_room_and_out_of_focus_are_reported() {
        let dark = sketch_describe("sky night\nbox 200,150,200 grey hollow 5 at 0,0,0\nbox 10 white at 0,6,0\nshot 1s 50mm f8 still from 0,20,50 to 0,10,0", 160, 90);
        assert!(dark.whole.notes.iter().any(|n| n.contains("black")), "{:?}", dark.whole.notes);
        assert!(!dark.whole.notes.iter().any(|n| n.contains("night")), "{:?}", dark.whole.notes);

        let blurred = sketch_describe("studio\nmug = mug red at 0,0,0\nshot 1s 85mm f1.4 focus 20cm still from 0,10,80 to 0,5,0", 240, 135);
        assert!(blurred.whole.focus_blurred, "{:?}", blurred.whole);
        assert!(blurred.seen.iter().any(|s| s.name == "mug" && s.blurred), "{:?}", blurred.seen);
    }
}
