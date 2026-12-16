//! What the user's pointer did while they spoke to the agent: a screenshot of the
//! monitor they pressed on, the pointer's path, and a short note naming the files,
//! so the agent decides itself whether to look.

use neatsay_models::ScreenShot;
use std::path::{Path, PathBuf};

/// Longest side of the saved screenshot; models scale larger ones down anyway.
pub const MAX_SIDE: u32 = 1920;
/// Capture folders older than this are removed on the next capture.
pub const KEEP_MS: u64 = 3_600_000;
/// The bubble's thumbnail: this tall (2x the 40 CSS px it is shown at), at most this wide.
pub const THUMB_H: u32 = 80;
pub const THUMB_MAX_W: u32 = 192;
/// The path counts as movement once it spans this many image pixels.
const MOVED_PX: f64 = 24.0;
const ACCENT: [f64; 3] = [255.0, 106.0, 43.0];

/// Where the pointer was (screen pixels), `t_ms` after the press.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub t_ms: u32,
    pub x: i32,
    pub y: i32,
}

/// RGBA, row by row.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// What the path amounts to, in image pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub moved: bool,
    /// left, top, right, bottom
    pub bbox: (i32, i32, i32, i32),
    /// Where it stayed longest.
    pub dwell: (i32, i32),
    pub place: &'static str,
}

/// The screenshot as RGBA, its longest side at most `max_side`; and the scale used.
pub fn downscale(shot: &ScreenShot, max_side: u32) -> (Image, f64) {
    let (w, h) = (shot.width, shot.height);
    let scale = if w.max(h) <= max_side { 1.0 } else { max_side as f64 / w.max(h) as f64 };
    let ow = ((w as f64 * scale).round() as u32).max(1);
    let oh = ((h as f64 * scale).round() as u32).max(1);
    let mut rgba = vec![0u8; (ow * oh * 4) as usize];
    for oy in 0..oh {
        let y0 = (oy * h / oh) as usize;
        let y1 = (((oy + 1) * h / oh) as usize).max(y0 + 1);
        for ox in 0..ow {
            let x0 = (ox * w / ow) as usize;
            let x1 = (((ox + 1) * w / ow) as usize).max(x0 + 1);
            let mut acc = [0u32; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w as usize + x) * 4;
                    acc[0] += shot.bgra[i + 2] as u32;
                    acc[1] += shot.bgra[i + 1] as u32;
                    acc[2] += shot.bgra[i] as u32;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = ((oy * ow + ox) * 4) as usize;
            rgba[o] = (acc[0] / n) as u8;
            rgba[o + 1] = (acc[1] / n) as u8;
            rgba[o + 2] = (acc[2] / n) as u8;
            rgba[o + 3] = 255;
        }
    }
    (Image { w: ow, h: oh, rgba }, scale)
}

/// Samples in the downscaled screenshot's pixels: (x, y, t_ms).
pub fn to_image(samples: &[Sample], shot: &ScreenShot, scale: f64) -> Vec<(f64, f64, u32)> {
    samples
        .iter()
        .map(|s| ((s.x - shot.left) as f64 * scale, (s.y - shot.top) as f64 * scale, s.t_ms))
        .collect()
}

/// Which ninth of a `w`×`h` image a point is in.
pub fn place_of(x: f64, y: f64, w: u32, h: u32) -> &'static str {
    const NAMES: [[&str; 3]; 3] = [["左上", "上方", "右上"], ["左侧", "中央", "右侧"], ["左下", "下方", "右下"]];
    let col = ((x / w as f64 * 3.0).floor() as i64).clamp(0, 2) as usize;
    let row = ((y / h as f64 * 3.0).floor() as i64).clamp(0, 2) as usize;
    NAMES[row][col]
}

pub fn summarize(pts: &[(f64, f64, u32)], w: u32, h: u32) -> Summary {
    if pts.is_empty() {
        let c = ((w / 2) as i32, (h / 2) as i32);
        return Summary { moved: false, bbox: (c.0, c.1, c.0, c.1), dwell: c, place: "中央" };
    }
    let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y, _) in pts {
        l = l.min(x);
        t = t.min(y);
        r = r.max(x);
        b = b.max(y);
    }
    // Time spent per 48 px cell; the longest one is where it dwelt.
    const CELL: f64 = 48.0;
    let mut cells: std::collections::HashMap<(i64, i64), (u64, f64, f64, u32)> = Default::default();
    for (i, &(x, y, ts)) in pts.iter().enumerate() {
        let dt = pts.get(i + 1).map(|n| n.2.saturating_sub(ts)).unwrap_or(16) as u64;
        let e = cells.entry(((x / CELL).floor() as i64, (y / CELL).floor() as i64)).or_insert((0, 0.0, 0.0, 0));
        e.0 += dt;
        e.1 += x;
        e.2 += y;
        e.3 += 1;
    }
    let (_, (_, sx, sy, n)) = cells.iter().max_by_key(|(k, v)| (v.0, std::cmp::Reverse(**k))).unwrap();
    let (mx, my) = (sx / *n as f64, sy / *n as f64);
    // The sample nearest that cell's centre of mass, so the point is one it really visited.
    let near = pts
        .iter()
        .min_by(|a, b| {
            let da = (a.0 - mx).powi(2) + (a.1 - my).powi(2);
            let db = (b.0 - mx).powi(2) + (b.1 - my).powi(2);
            da.partial_cmp(&db).unwrap()
        })
        .unwrap();
    let moved = (r - l).max(b - t) >= MOVED_PX;
    Summary {
        moved,
        bbox: (l.round() as i32, t.round() as i32, r.round() as i32, b.round() as i32),
        dwell: (near.0.round() as i32, near.1.round() as i32),
        place: place_of((l + r) / 2.0, (t + b) / 2.0, w, h),
    }
}

/// How much of each pixel a stroke covers (0..1 times its opacity), for a rect of pixels.
struct Cover {
    left: i64,
    top: i64,
    w: i64,
    h: i64,
    a: Vec<f32>,
}

impl Cover {
    fn new(left: i64, top: i64, w: i64, h: i64) -> Self {
        Cover { left, top, w, h, a: vec![0.0; (w.max(0) * h.max(0)) as usize] }
    }

    fn put(&mut self, x: i64, y: i64, v: f64) {
        let (cx, cy) = (x - self.left, y - self.top);
        if cx >= 0 && cy >= 0 && cx < self.w && cy < self.h {
            let e = &mut self.a[(cy * self.w + cx) as usize];
            if v as f32 > *e {
                *e = v as f32;
            }
        }
    }

    /// A round-capped segment `r` px wide on each side; opacity runs from a.2 to b.2.
    fn segment(&mut self, a: (f64, f64, f64), b: (f64, f64, f64), r: f64) {
        let x0 = ((a.0.min(b.0) - r - 1.0).floor() as i64).max(self.left);
        let x1 = ((a.0.max(b.0) + r + 1.0).ceil() as i64).min(self.left + self.w - 1);
        let y0 = ((a.1.min(b.1) - r - 1.0).floor() as i64).max(self.top);
        let y1 = ((a.1.max(b.1) + r + 1.0).ceil() as i64).min(self.top + self.h - 1);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (fx, fy) = (px as f64, py as f64);
                let u = if len2 == 0.0 { 0.0 } else { (((fx - a.0) * dx + (fy - a.1) * dy) / len2).clamp(0.0, 1.0) };
                let d = ((fx - a.0 - u * dx).powi(2) + (fy - a.1 - u * dy).powi(2)).sqrt();
                let c = (r + 0.5 - d).clamp(0.0, 1.0);
                if c > 0.0 {
                    self.put(px, py, c * (a.2 + u * (b.2 - a.2)));
                }
            }
        }
    }

    /// The outline of a rounded rect (left, top, right, bottom), `half` px each side of it.
    fn ring(&mut self, rect: (f64, f64, f64, f64), radius: f64, half: f64, alpha: f64) {
        let (cx, cy) = ((rect.0 + rect.2) / 2.0, (rect.1 + rect.3) / 2.0);
        let (hw, hh) = ((rect.2 - rect.0) / 2.0, (rect.3 - rect.1) / 2.0);
        let rad = radius.min(hw).min(hh).max(0.0);
        let m = half + 1.5;
        let x0 = ((rect.0 - m).floor() as i64).max(self.left);
        let x1 = ((rect.2 + m).ceil() as i64).min(self.left + self.w - 1);
        let y0 = ((rect.1 - m).floor() as i64).max(self.top);
        let y1 = ((rect.3 + m).ceil() as i64).min(self.top + self.h - 1);
        let band = rad + m;
        for py in y0..=y1 {
            let fy = py as f64;
            let edge_row = fy < rect.1 + band || fy > rect.3 - band;
            for px in x0..=x1 {
                let fx = px as f64;
                // Deep inside: far from every edge.
                if !edge_row && fx > rect.0 + band && fx < rect.2 - band {
                    continue;
                }
                let qx = (fx - cx).abs() - (hw - rad);
                let qy = (fy - cy).abs() - (hh - rad);
                let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad;
                let c = (half + 0.5 - d.abs()).clamp(0.0, 1.0);
                if c > 0.0 {
                    self.put(px, py, c * alpha);
                }
            }
        }
    }
}

/// Draws the path in the accent colour, `radius` px wide on each side, later parts
/// more opaque, with a dot where it ended.
pub fn draw_trail(img: &mut Image, pts: &[(f64, f64, u32)], radius: f64) {
    if pts.is_empty() {
        return;
    }
    let t0 = pts[0].2 as f64;
    let span = (pts[pts.len() - 1].2 as f64 - t0).max(1.0);
    let alpha_at = |t: u32| 0.35 + 0.5 * ((t as f64 - t0) / span).clamp(0.0, 1.0);
    let mut cover = Cover::new(0, 0, img.w as i64, img.h as i64);
    for pair in pts.windows(2) {
        cover.segment((pair[0].0, pair[0].1, alpha_at(pair[0].2)), (pair[1].0, pair[1].1, alpha_at(pair[1].2)), radius);
    }
    let last = pts[pts.len() - 1];
    cover.segment((last.0, last.1, 0.95), (last.0, last.1, 0.95), radius * 2.0);
    for (i, a) in cover.a.iter().enumerate() {
        if *a > 0.0 {
            let a = *a as f64;
            for k in 0..3 {
                let bg = img.rgba[i * 4 + k] as f64;
                img.rgba[i * 4 + k] = (ACCENT[k] * a + bg * (1.0 - a)).round() as u8;
            }
        }
    }
}

/// How long the live tail lasts behind the pointer, and how opaque its newest part is.
pub const TAIL_MS: u32 = 450;
pub const TAIL_ALPHA: f64 = 0.55;
/// The glow over the area covered, on release.
pub const GLOW_MS: u32 = 520;
const GLOW_ALPHA: f64 = 0.45;
/// Screen px the path must span before the release glows.
const GLOW_MIN_PX: i32 = 30;

/// The live tail at `now_ms`: the last `TAIL_MS` of the path (screen px), oldest first,
/// with each point's opacity. Empty once the pointer has rested that long.
pub fn tail(samples: &[Sample], now_ms: u32) -> Vec<(f64, f64, f64)> {
    let from = now_ms.saturating_sub(TAIL_MS);
    let Some(first) = samples.iter().position(|s| s.t_ms >= from) else { return Vec::new() };
    let start = first.saturating_sub(1);
    let pts: Vec<(f64, f64, f64)> = samples[start..]
        .iter()
        .map(|s| {
            let age = now_ms.saturating_sub(s.t_ms).min(TAIL_MS) as f64 / TAIL_MS as f64;
            (s.x as f64, s.y as f64, TAIL_ALPHA * (1.0 - age).powf(1.5))
        })
        .collect();
    if pts.len() < 2 {
        return Vec::new();
    }
    pts
}

/// The glow `since_ms` after release: the covered area (screen px) and its opacity.
pub fn glow(samples: &[Sample], since_ms: u32) -> Option<((i32, i32, i32, i32), f64)> {
    let p = since_ms as f64 / GLOW_MS as f64;
    if p >= 1.0 || samples.is_empty() {
        return None;
    }
    let l = samples.iter().map(|s| s.x).min()?;
    let r = samples.iter().map(|s| s.x).max()?;
    let t = samples.iter().map(|s| s.y).min()?;
    let b = samples.iter().map(|s| s.y).max()?;
    if (r - l).max(b - t) < GLOW_MIN_PX {
        return None;
    }
    let pad = (14.0 - 6.0 * p).round() as i32;
    Some(((l - pad, t - pad, r + pad, b + pad), GLOW_ALPHA * (1.0 - p).powi(2)))
}

pub use neatsay_models::TrailLayer as Layer;

/// Draws the tail and the glow into a layer just big enough for them.
pub fn render_layer(tail: &[(f64, f64, f64)], glow: Option<((i32, i32, i32, i32), f64)>, radius: f64) -> Option<Layer> {
    const RING_HALF: f64 = 0.9;
    let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut grow = |x0: f64, y0: f64, x1: f64, y1: f64| {
        l = l.min(x0);
        t = t.min(y0);
        r = r.max(x1);
        b = b.max(y1);
    };
    for &(x, y, _) in tail {
        grow(x - radius - 2.0, y - radius - 2.0, x + radius + 2.0, y + radius + 2.0);
    }
    if let Some(((gl, gt, gr, gb), _)) = glow {
        let m = RING_HALF + 2.0;
        grow(gl as f64 - m, gt as f64 - m, gr as f64 + m, gb as f64 + m);
    }
    if l > r {
        return None;
    }
    let (left, top) = (l.floor() as i64, t.floor() as i64);
    let (w, h) = ((r.ceil() as i64 - left).max(1), (b.ceil() as i64 - top).max(1));
    let mut cover = Cover::new(left, top, w, h);
    for pair in tail.windows(2) {
        cover.segment(pair[0], pair[1], radius);
    }
    if let Some(((gl, gt, gr, gb), a)) = glow {
        cover.ring((gl as f64, gt as f64, gr as f64, gb as f64), 10.0, RING_HALF, a);
    }
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for (i, a) in cover.a.iter().enumerate() {
        if *a > 0.0 {
            let a = *a as f64;
            bgra[i * 4] = (ACCENT[2] * a).round() as u8;
            bgra[i * 4 + 1] = (ACCENT[1] * a).round() as u8;
            bgra[i * 4 + 2] = (ACCENT[0] * a).round() as u8;
            bgra[i * 4 + 3] = (255.0 * a).round() as u8;
        }
    }
    Some(Layer { left: left as i32, top: top as i32, w: w as u32, h: h as u32, bgra })
}

/// A crop around `bbox`, padded, at a pleasant aspect, scaled to `THUMB_H` tall.
pub fn thumbnail(img: &Image, bbox: (i32, i32, i32, i32)) -> Image {
    const PAD: f64 = 24.0;
    let (iw, ih) = (img.w as f64, img.h as f64);
    let (mut l, mut t) = (bbox.0 as f64 - PAD, bbox.1 as f64 - PAD);
    let (mut r, mut b) = (bbox.2 as f64 + PAD, bbox.3 as f64 + PAD);
    let max_aspect = THUMB_MAX_W as f64 / THUMB_H as f64;
    let (cw, ch) = (r - l, b - t);
    if cw < ch {
        let grow = (ch - cw) / 2.0;
        l -= grow;
        r += grow;
    } else if cw > ch * max_aspect {
        let grow = (cw / max_aspect - ch) / 2.0;
        t -= grow;
        b += grow;
    }
    // Keep it on the image, shifting before shrinking.
    let fit = |lo: &mut f64, hi: &mut f64, max: f64| {
        if *hi - *lo > max {
            *lo = 0.0;
            *hi = max;
        } else if *lo < 0.0 {
            *hi -= *lo;
            *lo = 0.0;
        } else if *hi > max {
            *lo -= *hi - max;
            *hi = max;
        }
    };
    fit(&mut l, &mut r, iw);
    fit(&mut t, &mut b, ih);
    let (cw, ch) = ((r - l).max(1.0), (b - t).max(1.0));
    let oh = THUMB_H;
    let ow = ((cw * oh as f64 / ch).round() as u32).clamp(1, THUMB_MAX_W);
    let mut rgba = vec![0u8; (ow * oh * 4) as usize];
    for oy in 0..oh {
        let sy = ((t + (oy as f64 + 0.5) * ch / oh as f64) as u32).min(img.h - 1);
        for ox in 0..ow {
            let sx = ((l + (ox as f64 + 0.5) * cw / ow as f64) as u32).min(img.w - 1);
            let si = ((sy * img.w + sx) * 4) as usize;
            let o = ((oy * ow + ox) * 4) as usize;
            rgba[o..o + 4].copy_from_slice(&img.rgba[si..si + 4]);
        }
    }
    Image { w: ow, h: oh, rgba }
}

pub fn encode_png(img: &Image) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.w, img.h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&img.rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// The text block the agent gets: where the files are and what the pointer did.
pub fn note_text(dir: &Path, s: &Summary, size: (u32, u32)) -> String {
    let screen = dir.join("screen.png");
    if s.moved {
        format!(
            "屏幕：用户说话时的截图 {}，画上鼠标轨迹的 {}，轨迹数据 {}，需要时再看。截图 {}×{}，鼠标在屏幕{}一带移动，范围 x {}–{}、y {}–{}，停留最久处约 ({}, {})。",
            screen.display(),
            dir.join("trail.png").display(),
            dir.join("trail.json").display(),
            size.0,
            size.1,
            s.place,
            s.bbox.0,
            s.bbox.2,
            s.bbox.1,
            s.bbox.3,
            s.dwell.0,
            s.dwell.1,
        )
    } else {
        format!(
            "屏幕：用户说话时的截图 {}，需要时再看。截图 {}×{}，鼠标基本没动，停在 ({}, {})。",
            screen.display(),
            size.0,
            size.1,
            s.dwell.0,
            s.dwell.1,
        )
    }
}

/// Of the capture folders (path, created ms), those `keep_ms` old or older.
pub fn stale_dirs(dirs: &[(PathBuf, u64)], now_ms: u64, keep_ms: u64) -> Vec<PathBuf> {
    dirs.iter().filter(|(_, at)| now_ms.saturating_sub(*at) >= keep_ms).map(|(p, _)| p.clone()).collect()
}

/// Where captures go: `%TEMP%\NeatSay\attention`.
pub fn root() -> PathBuf {
    std::env::temp_dir().join("NeatSay").join("attention")
}

/// A press's capture as it fills in: the screenshot, then the pointer while recording.
#[derive(Default)]
pub struct Capture {
    pub shot: Option<ScreenShot>,
    pub samples: Vec<Sample>,
}

impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Capture({} samples, shot: {})", self.samples.len(), self.shot.is_some())
    }
}

pub type SharedCapture = std::sync::Arc<std::sync::Mutex<Capture>>;

/// What a capture gives the task.
pub struct Written {
    pub note: String,
    /// The bubble's thumbnail (PNG, base64), when the pointer moved.
    pub thumb: Option<String>,
}

/// Saves the capture in a new folder under `root()` and clears old ones.
pub fn write_files(shot: &ScreenShot, samples: &[Sample], now_ms: u64) -> Result<Written, String> {
    use base64::Engine;
    let root = root();
    if let Ok(rd) = std::fs::read_dir(&root) {
        let dirs: Vec<(PathBuf, u64)> = rd
            .flatten()
            .filter_map(|e| Some((e.path(), e.file_name().to_str()?.parse::<u64>().ok()?)))
            .collect();
        for d in stale_dirs(&dirs, now_ms, KEEP_MS) {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    let dir = root.join(now_ms.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (img, scale) = downscale(shot, MAX_SIDE);
    std::fs::write(dir.join("screen.png"), encode_png(&img)?).map_err(|e| e.to_string())?;
    let pts = to_image(samples, shot, scale);
    let summary = summarize(&pts, img.w, img.h);
    let mut thumb = None;
    if summary.moved {
        let mut trail = img.clone();
        draw_trail(&mut trail, &pts, 2.5);
        std::fs::write(dir.join("trail.png"), encode_png(&trail)?).map_err(|e| e.to_string())?;
        let json = serde_json::json!({
            "image": {"width": img.w, "height": img.h},
            "screen": {"left": shot.left, "top": shot.top, "width": shot.width, "height": shot.height, "scale": scale},
            "samples": pts.iter().map(|p| [p.2 as f64, (p.0 * 10.0).round() / 10.0, (p.1 * 10.0).round() / 10.0]).collect::<Vec<_>>(),
        });
        std::fs::write(dir.join("trail.json"), json.to_string()).map_err(|e| e.to_string())?;
        let t = thumbnail(&trail, summary.bbox);
        thumb = Some(base64::engine::general_purpose::STANDARD.encode(encode_png(&t)?));
    }
    Ok(Written { note: note_text(&dir, &summary, (img.w, img.h)), thumb })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(w: u32, h: u32, left: i32, top: i32) -> ScreenShot {
        ScreenShot { left, top, width: w, height: h, bgra: vec![255; (w * h * 4) as usize] }
    }

    #[test]
    fn downscale_averages_and_swaps_to_rgba() {
        // 4x2 BGRA: left half blue-ish (B=200,G=0,R=0), right half red-ish (B=0,G=0,R=100).
        let mut s = shot(4, 2, 0, 0);
        for y in 0..2 {
            for x in 0..4 {
                let i = ((y * 4 + x) * 4) as usize;
                s.bgra[i..i + 4].copy_from_slice(if x < 2 { &[200, 0, 0, 255] } else { &[0, 0, 100, 255] });
            }
        }
        let (img, scale) = downscale(&s, 2);
        assert_eq!((img.w, img.h), (2, 1));
        assert!((scale - 0.5).abs() < 1e-9);
        assert_eq!(&img.rgba[0..4], &[0, 0, 200, 255]);
        assert_eq!(&img.rgba[4..8], &[100, 0, 0, 255]);
        // Small enough already: kept as is.
        let (img, scale) = downscale(&shot(3, 3, 0, 0), 1920);
        assert_eq!((img.w, img.h, scale), (3, 3, 1.0));
    }

    #[test]
    fn samples_map_onto_the_image() {
        let s = shot(2000, 1000, -2000, 100);
        let pts = to_image(&[Sample { t_ms: 5, x: -1000, y: 600 }], &s, 0.5);
        assert_eq!(pts, vec![(500.0, 250.0, 5)]);
    }

    #[test]
    fn a_still_pointer_is_not_movement() {
        let pts: Vec<(f64, f64, u32)> = (0..30).map(|i| (400.0 + (i % 2) as f64, 300.0, i * 16)).collect();
        let s = summarize(&pts, 1600, 900);
        assert!(!s.moved);
        assert_eq!(s.dwell, (400, 300));
    }

    #[test]
    fn a_loop_top_left_is_movement_there() {
        let pts: Vec<(f64, f64, u32)> = (0..60)
            .map(|i| {
                let a = i as f64 / 60.0 * std::f64::consts::TAU;
                (200.0 + 80.0 * a.cos(), 150.0 + 60.0 * a.sin(), i * 16)
            })
            .collect();
        let s = summarize(&pts, 1600, 900);
        assert!(s.moved);
        assert_eq!(s.place, "左上");
        assert_eq!(s.bbox, (120, 90, 280, 210));
    }

    #[test]
    fn places_cover_the_nine_parts() {
        assert_eq!(place_of(800.0, 450.0, 1600, 900), "中央");
        assert_eq!(place_of(1500.0, 850.0, 1600, 900), "右下");
        assert_eq!(place_of(800.0, 50.0, 1600, 900), "上方");
        assert_eq!(place_of(50.0, 450.0, 1600, 900), "左侧");
    }

    #[test]
    fn the_trail_is_drawn_anti_aliased_and_only_near_the_path() {
        let mut img = Image { w: 40, h: 11, rgba: vec![255; 40 * 11 * 4] };
        draw_trail(&mut img, &[(5.0, 5.0, 0), (35.0, 5.0, 100)], 2.0);
        let px = |x: usize, y: usize| img.rgba[(y * 40 + x) * 4..(y * 40 + x) * 4 + 3].to_vec();
        // On the path late in time: clearly tinted toward the accent.
        let on = px(30, 5);
        assert!(on[2] < 200 && on[0] > on[2], "{on:?}");
        // Far from it: untouched.
        assert_eq!(px(30, 10), vec![255, 255, 255]);
        // At the stroke's edge: partly covered, between the two.
        let edge = px(30, 7);
        assert!(edge[2] > on[2] && edge[2] < 255, "{edge:?}");
    }

    #[test]
    fn the_thumbnail_is_a_small_crop_around_the_path() {
        let img = Image { w: 1600, h: 900, rgba: vec![200; 1600 * 900 * 4] };
        let t = thumbnail(&img, (120, 90, 280, 210));
        assert_eq!(t.h, THUMB_H);
        assert!(t.w <= THUMB_MAX_W && t.w >= THUMB_H);
        assert_eq!(t.rgba.len() as u32, t.w * t.h * 4);
    }

    #[test]
    fn the_note_names_the_files_and_where_the_pointer_was() {
        let dir = Path::new("C:\\T\\a");
        let moved = Summary { moved: true, bbox: (120, 90, 280, 210), dwell: (200, 150), place: "左上" };
        let n = note_text(dir, &moved, (1600, 900));
        assert!(n.starts_with("屏幕：") && !n.contains('（'), "{n}");
        let screen = dir.join("screen.png").display().to_string();
        let trail = dir.join("trail.png").display().to_string();
        let json = dir.join("trail.json").display().to_string();
        for part in [screen.as_str(), trail.as_str(), json.as_str(), "左上", "1600×900", "(200, 150)"] {
            assert!(n.contains(part), "{part} missing in {n}");
        }
        let still = Summary { moved: false, bbox: (400, 300, 400, 300), dwell: (400, 300), place: "中央" };
        let n = note_text(dir, &still, (1600, 900));
        assert!(n.contains("基本没动") && n.contains("(400, 300)") && n.contains("screen.png"));
        assert!(!n.contains("trail.png"));
    }

    #[test]
    fn only_old_capture_folders_are_cleared() {
        let dirs = vec![(PathBuf::from("a"), 1_000), (PathBuf::from("b"), 3_000_000), (PathBuf::from("c"), 3_590_000)];
        assert_eq!(stale_dirs(&dirs, 3_600_000 + 1_000, KEEP_MS), vec![PathBuf::from("a")]);
    }

    fn path(n: u32, every: u32) -> Vec<Sample> {
        (0..n).map(|i| Sample { t_ms: i * every, x: 100 + i as i32 * 4, y: 200 }).collect()
    }

    #[test]
    fn the_tail_is_the_last_moments_fading_with_age() {
        let s = path(60, 16); // 0..944 ms
        let t = tail(&s, 944);
        // Only what happened within TAIL_MS, plus the point it started from.
        assert!(t.len() >= 2 && t.len() <= (TAIL_MS / 16 + 2) as usize, "{}", t.len());
        assert!(t.windows(2).all(|w| w[0].2 <= w[1].2), "older parts are fainter");
        assert!((t.last().unwrap().2 - TAIL_ALPHA).abs() < 1e-9);
        // Idle for longer than the tail lasts: nothing left.
        assert!(tail(&s, 944 + TAIL_MS + 20).is_empty());
    }

    #[test]
    fn the_release_glow_fades_once_and_only_after_movement() {
        let moved = path(30, 16);
        let first = glow(&moved, 0).unwrap();
        let later = glow(&moved, GLOW_MS / 2).unwrap();
        assert!(later.1 < first.1);
        assert!(glow(&moved, GLOW_MS).is_none());
        let still = vec![Sample { t_ms: 0, x: 5, y: 5 }, Sample { t_ms: 16, x: 6, y: 5 }];
        assert!(glow(&still, 0).is_none());
    }

    #[test]
    fn the_layer_holds_just_what_it_draws_premultiplied() {
        let t = vec![(100.0, 50.0, 0.2), (140.0, 50.0, 0.5)];
        let l = render_layer(&t, None, 2.0).unwrap();
        assert!(l.left <= 98 && l.top <= 48 && l.left + l.w as i32 >= 142 && l.top + l.h as i32 >= 52);
        assert!(l.w < 80 && l.h < 40, "{}x{}", l.w, l.h);
        let px = |x: i32, y: i32| {
            let i = (((y - l.top) * l.w as i32 + (x - l.left)) * 4) as usize;
            [l.bgra[i], l.bgra[i + 1], l.bgra[i + 2], l.bgra[i + 3]]
        };
        let on = px(135, 50);
        assert!(on[3] > 0 && on[0] <= on[3] && on[1] <= on[3] && on[2] <= on[3], "{on:?}");
        assert_eq!(px(l.left, l.top), [0, 0, 0, 0]);
        // Nothing to draw: no layer.
        assert!(render_layer(&[], None, 2.0).is_none());
        // A glow alone draws a ring around its rect, empty inside.
        let g = render_layer(&[], Some(((200, 200, 400, 300), 0.5)), 2.0).unwrap();
        let gi = |x: i32, y: i32| g.bgra[(((y - g.top) * g.w as i32 + (x - g.left)) * 4 + 3) as usize];
        assert_eq!(gi(300, 250), 0);
        assert!(gi(300, 200) > 0);
    }

    #[test]
    fn png_round_trips_its_size() {
        let img = Image { w: 3, h: 2, rgba: vec![9; 24] };
        let bytes = encode_png(&img).unwrap();
        let dec = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        assert_eq!((dec.info().width, dec.info().height), (3, 2));
    }
}
