//! A banner at the top of the screen: config errors stay until the config is fixed, other
//! notices go away by themselves.

use std::time::{Duration, Instant};

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::Transform,
};

const PADDING: u32 = 12;
const FONT_PX: f32 = 15.0;
const MAX_LINES: usize = 12;
const INFO_FOR: Duration = Duration::from_millis(2500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Error,
    Info,
    /// An agent's question to the user; it stays until answered.
    Question,
    /// A window's title under its preview in the recent windows switcher.
    Title,
    /// The line naming the switcher's scope.
    Panel,
    /// The tag in a screen corner while a program shares the screen.
    Sharing,
    /// The small tag naming the agent on a window it works in.
    Agent,
}

pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
    shown_at: Instant,
    /// Drawn on first use for a given width and output scale.
    picture: Option<(u32, i32, MemoryRenderBuffer, (i32, i32))>,
    /// Drawn to lie on glass: its colour half see-through, its corners rounded as the glass.
    on_glass: bool,
}

impl Notice {
    pub fn new(kind: NoticeKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            shown_at: Instant::now(),
            picture: None,
            on_glass: false,
        }
    }

    /// How long until an info notice goes away; None for notices that stay.
    pub fn expires_in(&self) -> Option<Duration> {
        (self.kind == NoticeKind::Info).then(|| INFO_FOR.saturating_sub(self.shown_at.elapsed()))
    }

    pub fn expired(&self) -> bool {
        self.kind == NoticeKind::Info && self.shown_at.elapsed() > INFO_FOR
    }

    /// Whether it is drawn to lie on glass.
    pub fn set_glass(&mut self, on: bool) {
        if self.on_glass != on {
            self.on_glass = on;
            self.picture = None;
        }
    }

    /// The banner for an output `max_width` physical pixels wide, and its size.
    pub fn picture(
        &mut self,
        fonts: &mut Fonts,
        max_width: u32,
        scale: i32,
    ) -> (&MemoryRenderBuffer, (i32, i32)) {
        let stale = !matches!(&self.picture, Some((w, s, _, _)) if *w == max_width && *s == scale);
        if stale {
            let (w, h, pixels) = draw(
                fonts.get(),
                &self.text,
                self.kind,
                max_width,
                scale,
                self.on_glass,
            );
            let buffer = MemoryRenderBuffer::from_slice(
                &pixels,
                Fourcc::Argb8888,
                (w as i32, h as i32),
                1,
                Transform::Normal,
                None,
            );
            self.picture = Some((max_width, scale, buffer, (w as i32, h as i32)));
        }
        let (_, _, buffer, size) = self.picture.as_ref().expect("drawn above");
        (buffer, *size)
    }
}

/// A font for notices, looked up among the system fonts the first time one is needed.
#[derive(Default)]
pub struct Fonts {
    font: Option<Option<FontVec>>,
}

impl Fonts {
    fn get(&mut self) -> Option<&FontVec> {
        self.font.get_or_insert_with(load_font).as_ref()
    }
}

fn load_font() -> Option<FontVec> {
    use fontdb::Family::{Monospace, Name, SansSerif};
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let query = fontdb::Query {
        families: &[
            Name("Hack"),
            Name("DejaVu Sans Mono"),
            Name("Noto Sans Mono"),
            Name("Liberation Mono"),
            Monospace,
            Name("Noto Sans"),
            Name("DejaVu Sans"),
            SansSerif,
        ],
        ..Default::default()
    };
    let id = db
        .query(&query)
        .or_else(|| db.faces().next().map(|f| f.id))?;
    let font = db.with_face_data(id, |data, index| {
        FontVec::try_from_vec_and_index(data.to_vec(), index)
    });
    match font {
        Some(Ok(font)) => Some(font),
        _ => {
            tracing::warn!("no usable font for notices; they show without text");
            None
        }
    }
}

/// Splits `text` into lines no wider than `max` pixels, breaking at spaces where it can.
fn wrap<F: Font>(font: &impl ScaleFont<F>, text: &str, max: f32) -> Vec<String> {
    let width = |s: &str| {
        s.chars()
            .map(|c| font.h_advance(font.glyph_id(c)))
            .sum::<f32>()
    };
    let mut lines = Vec::new();
    for para in text.lines() {
        let mut line = String::new();
        for word in para.split_inclusive(' ') {
            if !line.is_empty() && width(&line) + width(word.trim_end()) > max {
                lines.push(std::mem::take(&mut line));
            }
            for c in word.chars() {
                if width(&line) + font.h_advance(font.glyph_id(c)) > max && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line.trim_end().to_string());
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        lines.push("…".into());
    }
    lines
}

/// Premultiplied ARGB8888 pixels of the banner (bytes B, G, R, A).
fn draw(
    font: Option<&FontVec>,
    text: &str,
    kind: NoticeKind,
    max_width: u32,
    scale: i32,
    on_glass: bool,
) -> (u32, u32, Vec<u8>) {
    let scale = scale.max(1) as f32;
    let pad = (PADDING as f32 * scale) as u32;
    let background: [f32; 4] = match kind {
        NoticeKind::Error => [0.62, 0.11, 0.13, 0.94],
        NoticeKind::Info => [0.12, 0.45, 0.24, 0.94],
        NoticeKind::Question => [0.13, 0.27, 0.55, 0.97],
        NoticeKind::Agent => [0.95, 0.55, 0.1, 1.0],
        NoticeKind::Sharing => [0.75, 0.1, 0.12, 0.96],
        NoticeKind::Title => [0.0, 0.0, 0.0, 0.0],
        NoticeKind::Panel => [0.16, 0.16, 0.18, 0.92],
    };
    let background = if on_glass {
        let [r, g, b, a] = background;
        [
            r,
            g,
            b,
            a * if kind == NoticeKind::Panel { 0.0 } else { 0.75 },
        ]
    } else {
        background
    };
    let Some(font) = font else {
        let (w, h) = (max_width.min(400), 2 * pad);
        return (w, h, fill(w, h, background));
    };
    let scaled = font.as_scaled(PxScale::from(FONT_PX * scale));
    let line_h = (scaled.height() + scaled.line_gap()).ceil();
    let max_text = (max_width.saturating_sub(2 * pad)).max(1) as f32;
    let lines = wrap(&scaled, text, max_text);
    let text_w = lines
        .iter()
        .map(|l| {
            l.chars()
                .map(|c| scaled.h_advance(scaled.glyph_id(c)))
                .sum::<f32>()
        })
        .fold(0.0f32, f32::max);
    let w = (text_w.ceil() as u32 + 2 * pad).min(max_width.max(1));
    let h = (line_h * lines.len() as f32).ceil() as u32 + 2 * pad;
    let mut pixels = fill(w, h, background);
    for (i, line) in lines.iter().enumerate() {
        let mut x = pad as f32;
        let baseline = pad as f32 + i as f32 * line_h + scaled.ascent();
        for c in line.chars() {
            let id = scaled.glyph_id(c);
            let glyph = id.with_scale_and_position(scaled.scale(), ab_glyph::point(x, baseline));
            x += scaled.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                    return;
                }
                let i = (py as usize * w as usize + px as usize) * 4;
                let a = coverage.clamp(0.0, 1.0);
                for ch in 0..4 {
                    let under = pixels[i + ch] as f32;
                    pixels[i + ch] = (under + (255.0 - under) * a).round() as u8;
                }
            });
        }
    }
    if on_glass {
        round_corners(&mut pixels, w, h, glass_radius(h as f32, scale));
    }
    (w, h, pixels)
}

/// The corner radius of the glass a notice `h` physical pixels high lies on.
pub fn glass_radius(h: f32, scale: f32) -> f32 {
    (h / 2.0).min(18.0 * scale)
}

/// Clears what lies outside a rounded rectangle of radius `r`, anti-aliased.
fn round_corners(pixels: &mut [u8], w: u32, h: u32, r: f32) {
    let (fw, fh) = (w as f32, h as f32);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = px.clamp(r, fw - r);
            let cy = py.clamp(r, fh - r);
            let out = ((px - cx).hypot(py - cy) - r + 0.5).clamp(0.0, 1.0);
            if out > 0.0 {
                let i = ((y * w + x) * 4) as usize;
                for c in &mut pixels[i..i + 4] {
                    *c = (*c as f32 * (1.0 - out)).round() as u8;
                }
            }
        }
    }
}

fn fill(w: u32, h: u32, [r, g, b, a]: [f32; 4]) -> Vec<u8> {
    let px = [b * a, g * a, r * a, a].map(|v| (v * 255.0).round() as u8);
    px.iter()
        .copied()
        .cycle()
        .take((w * h * 4) as usize)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banners_draw_with_or_without_a_font() {
        let mut fonts = Fonts::default();
        let font = fonts.get();
        let long = "config.toml: TOML parse error at line 3, column 7\n  |\n3 | gap = \"wide\"\n  |       ^^^^^^\ninvalid type: string \"wide\", expected f64";
        let (w, h, px) = draw(font, long, NoticeKind::Error, 300, 1, false);
        assert!(w <= 300 && h > 0);
        assert_eq!(px.len(), (w * h * 4) as usize);
        let (w2, h2, _) = draw(None, long, NoticeKind::Info, 800, 2, false);
        assert_eq!((w2, h2), (400, 48));
    }
}
