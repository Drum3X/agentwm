//! Text for agentwm's shell and its own interface: finding fonts (the kit's Geist first, then
//! the system's sans-serif, then any face that has a missing character), shaping with
//! rustybuzz, breaking lines, and drawing the glyphs into a premultiplied RGBA layer with a
//! cache of their coverage. Lengths are logical pixels unless said otherwise.

use std::{collections::HashMap, sync::Arc};

use ab_glyph::{Font, FontArc, FontVec, PxScale, point};

/// The family the kit's components use (Liquid Glass UI sets its pages in Geist).
pub const FAMILY: &str = "Geist";

/// How text is set: its size (the em, as CSS's font-size), its weight and the families to try.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub size: f32,
    pub weight: u16,
    pub families: Vec<String>,
    /// Room added after each letter, in ems (CSS's letter-spacing).
    pub tracking: f32,
    /// Use OpenType `tnum` (tabular figures) so all digits share the same advance width.
    pub tabular_nums: bool,
}

impl Style {
    pub fn new(size: f32, weight: u16) -> Style {
        Style {
            size,
            weight,
            families: vec![FAMILY.into()],
            tracking: 0.0,
            tabular_nums: false,
        }
    }
}

/// A face loaded from the font database.
#[derive(Clone)]
struct Face {
    data: Arc<Vec<u8>>,
    index: u32,
    font: FontArc,
    family: String,
}

/// One glyph of a run: its face, its id in that face, and where its origin lies from the start
/// of the run on the baseline (y grows down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    pub face: fontdb::ID,
    pub id: u16,
    pub x: f32,
    pub y: f32,
}

/// A line of shaped text: its glyphs, how wide it is, and its first face's ascent and descent
/// (descent negative) at its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub glyphs: Vec<Glyph>,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub size: f32,
}

impl Run {
    /// The height of a line of it, as the face sets it.
    pub fn height(&self) -> f32 {
        self.ascent - self.descent
    }
}

/// A glyph's coverage, drawn once at a size and a quarter-pixel offset.
#[derive(Debug, Clone)]
struct Bitmap {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    coverage: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    face: fontdb::ID,
    id: u16,
    size: u32,
    quarter: u8,
}

/// The fonts there are, the faces read so far and the glyphs drawn so far.
pub struct Fonts {
    db: fontdb::Database,
    faces: HashMap<fontdb::ID, Option<Face>>,
    chosen: HashMap<(Vec<String>, u16), Option<fontdb::ID>>,
    fallback: HashMap<char, Option<fontdb::ID>>,
    glyphs: HashMap<GlyphKey, Option<Bitmap>>,
    /// Runs shaped so far: a frame lays out the same words again and again.
    shaped: HashMap<ShapeKey, Run>,
}

/// Everything a run's shaping depends on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ShapeKey {
    text: String,
    size: u32,
    weight: u16,
    families: Vec<String>,
    tracking: u32,
    tabular_nums: bool,
}

impl ShapeKey {
    fn of(text: &str, style: &Style) -> ShapeKey {
        ShapeKey {
            text: text.into(),
            size: style.size.to_bits(),
            weight: style.weight,
            families: style.families.clone(),
            tracking: style.tracking.to_bits(),
            tabular_nums: style.tabular_nums,
        }
    }
}

/// Past this many runs the cache starts over (typing can make endless new ones).
const SHAPED_MAX: usize = 4096;

impl Fonts {
    /// The system's fonts and those in $AGENTWM_FONT_DIRS (colon separated).
    pub fn system() -> Fonts {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Fonts::with(db, true)
    }

    /// Only the fonts in $AGENTWM_FONT_DIRS, as the tests read them.
    pub fn from_env_dirs() -> Fonts {
        Fonts::with(fontdb::Database::new(), true)
    }

    fn with(mut db: fontdb::Database, env: bool) -> Fonts {
        if env && let Ok(dirs) = std::env::var("AGENTWM_FONT_DIRS") {
            for dir in dirs.split(':').filter(|d| !d.is_empty()) {
                db.load_fonts_dir(dir);
            }
        }
        db.set_sans_serif_family("DejaVu Sans");
        Fonts {
            db,
            faces: HashMap::new(),
            chosen: HashMap::new(),
            fallback: HashMap::new(),
            glyphs: HashMap::new(),
            shaped: HashMap::new(),
        }
    }

    fn face(&mut self, id: fontdb::ID) -> Option<&Face> {
        if !self.faces.contains_key(&id) {
            let family = self
                .db
                .face(id)
                .and_then(|f| f.families.first().map(|(n, _)| n.clone()))
                .unwrap_or_default();
            let face = self
                .db
                .with_face_data(id, |data, index| (data.to_vec(), index))
                .and_then(|(data, index)| {
                    let font = FontVec::try_from_vec_and_index(data.clone(), index).ok()?;
                    Some(Face {
                        data: Arc::new(data),
                        index,
                        font: FontArc::new(font),
                        family,
                    })
                });
            self.faces.insert(id, face);
        }
        self.faces.get(&id).and_then(Option::as_ref)
    }

    /// The face `style` asks for: the first of its families there is, then sans-serif.
    fn primary(&mut self, style: &Style) -> Option<fontdb::ID> {
        let key = (style.families.clone(), style.weight);
        if let Some(id) = self.chosen.get(&key) {
            return *id;
        }
        let mut families: Vec<fontdb::Family> = style
            .families
            .iter()
            .map(|f| fontdb::Family::Name(f))
            .collect();
        families.push(fontdb::Family::SansSerif);
        let query = fontdb::Query {
            families: &families,
            weight: fontdb::Weight(style.weight),
            ..Default::default()
        };
        let id = self
            .db
            .query(&query)
            .or_else(|| self.db.faces().next().map(|f| f.id));
        self.chosen.insert(key, id);
        id
    }

    /// The name of the family `style` is set in, as found.
    pub fn family_of(&mut self, style: &Style) -> Option<String> {
        let id = self.primary(style)?;
        self.face(id).map(|f| f.family.clone())
    }

    fn has(&mut self, id: fontdb::ID, c: char) -> bool {
        self.face(id).is_some_and(|f| f.font.glyph_id(c).0 != 0)
    }

    /// A face for `c` when the one asked for has none: the first face of the database that does.
    fn fallback_for(&mut self, c: char) -> Option<fontdb::ID> {
        if let Some(id) = self.fallback.get(&c) {
            return *id;
        }
        let ids: Vec<fontdb::ID> = self.db.faces().map(|f| f.id).collect();
        let found = ids.into_iter().find(|id| self.has(*id, c));
        self.fallback.insert(c, found);
        found
    }

    /// `text` on one line in `style`.
    pub fn shape(&mut self, text: &str, style: &Style) -> Run {
        let key = ShapeKey::of(text, style);
        if let Some(run) = self.shaped.get(&key) {
            return run.clone();
        }
        let run = self.shape_uncached(text, style);
        if self.shaped.len() >= SHAPED_MAX {
            self.shaped.clear();
        }
        self.shaped.insert(key, run.clone());
        run
    }

    fn shape_uncached(&mut self, text: &str, style: &Style) -> Run {
        let Some(primary) = self.primary(style) else {
            return Run {
                text: text.into(),
                glyphs: Vec::new(),
                width: 0.0,
                ascent: style.size,
                descent: 0.0,
                size: style.size,
            };
        };
        // Characters go to the first face that has them, in runs of one face each.
        let mut parts: Vec<(fontdb::ID, String)> = Vec::new();
        for c in text.chars() {
            let id = if c.is_whitespace() || c.is_control() || self.has(primary, c) {
                primary
            } else {
                self.fallback_for(c).unwrap_or(primary)
            };
            match parts.last_mut() {
                Some((last, part)) if *last == id => part.push(c),
                _ => parts.push((id, c.to_string())),
            }
        }
        let mut glyphs = Vec::new();
        let mut pen = 0.0;
        for (id, part) in parts {
            let Some(face) = self.face(id).cloned() else {
                continue;
            };
            let Some(rb) = rustybuzz::Face::from_slice(&face.data, face.index) else {
                continue;
            };
            let per_unit = style.size / rb.units_per_em() as f32;
            let mut buffer = rustybuzz::UnicodeBuffer::new();
            buffer.push_str(&part);
            buffer.guess_segment_properties();
            let features = if style.tabular_nums {
                vec![rustybuzz::Feature::new(
                    rustybuzz::ttf_parser::Tag::from_bytes(b"tnum"),
                    1,
                    ..,
                )]
            } else {
                Vec::new()
            };
            let shaped = rustybuzz::shape(&rb, &features, buffer);
            for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                glyphs.push(Glyph {
                    face: id,
                    id: info.glyph_id as u16,
                    x: pen + pos.x_offset as f32 * per_unit,
                    y: -(pos.y_offset as f32) * per_unit,
                });
                pen += pos.x_advance as f32 * per_unit + style.tracking * style.size;
            }
        }
        let (ascent, descent) = self
            .face(primary)
            .map(|f| {
                let per_unit = style.size / f.font.units_per_em().unwrap_or(1000.0);
                (
                    f.font.ascent_unscaled() * per_unit,
                    f.font.descent_unscaled() * per_unit,
                )
            })
            .unwrap_or((style.size, 0.0));
        Run {
            text: text.into(),
            glyphs,
            width: pen,
            ascent,
            descent,
            size: style.size,
        }
    }

    /// `text` broken into lines no wider than `max`: at spaces where it can, inside a word only
    /// when the word alone is wider; at each newline too.
    pub fn wrap(&mut self, text: &str, style: &Style, max: f32) -> Vec<Run> {
        let mut lines = Vec::new();
        for paragraph in text.lines() {
            let mut line = String::new();
            for word in paragraph.split_inclusive(' ') {
                let tried = format!("{line}{word}");
                if line.is_empty() || self.shape(tried.trim_end(), style).width <= max {
                    line = tried;
                } else {
                    lines.push(self.shape(line.trim_end(), style));
                    line = word.to_string();
                }
                // A word wider than a whole line is cut where it no longer fits.
                while self.shape(line.trim_end(), style).width > max && line.chars().count() > 1 {
                    let mut cut = String::new();
                    for c in line.chars() {
                        cut.push(c);
                        if self.shape(&cut, style).width > max && cut.chars().count() > 1 {
                            cut.pop();
                            break;
                        }
                    }
                    line = line[cut.len()..].to_string();
                    lines.push(self.shape(&cut, style));
                }
            }
            lines.push(self.shape(line.trim_end(), style));
        }
        lines
    }

    fn bitmap(&mut self, key: GlyphKey) -> Option<&Bitmap> {
        if !self.glyphs.contains_key(&key) {
            let size = f32::from_bits(key.size);
            let drawn = self.face(key.face).and_then(|face| {
                let font = &face.font;
                let height = font.height_unscaled();
                let per_em = font.units_per_em().unwrap_or(1000.0);
                let scale = PxScale::from(size * height / per_em);
                let glyph = ab_glyph::GlyphId(key.id)
                    .with_scale_and_position(scale, point(key.quarter as f32 / 4.0, 0.0));
                let outlined = font.outline_glyph(glyph)?;
                let bounds = outlined.px_bounds();
                let (width, height) = (bounds.width() as usize, bounds.height() as usize);
                let mut coverage = vec![0.0; width * height];
                outlined.draw(|x, y, c| {
                    if let Some(v) = coverage.get_mut(y as usize * width + x as usize) {
                        *v = c;
                    }
                });
                Some(Bitmap {
                    left: bounds.min.x.floor() as i32,
                    top: bounds.min.y.floor() as i32,
                    width,
                    height,
                    coverage,
                })
            });
            self.glyphs.insert(key, drawn);
        }
        self.glyphs.get(&key).and_then(Option::as_ref)
    }

    /// Draws `run` with its start at (`x`, `baseline`) into `layer` (premultiplied RGBA, `width`
    /// device pixels a row, top row first) at `scale` device pixels per logical one.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        run: &Run,
        x: f32,
        baseline: f32,
        scale: f32,
        colour: [f32; 3],
        alpha: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let height = layer.len() / width.max(1);
        let clip = [0.0, 0.0, width as f32 / scale, height as f32 / scale];
        self.paint_clipped(run, x, baseline, clip, scale, colour, alpha, layer, width);
    }

    /// As [`Self::paint`], clipped to the logical rectangle `clip = [cx, cy, cw, ch]`.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_clipped(
        &mut self,
        run: &Run,
        x: f32,
        baseline: f32,
        clip: [f32; 4],
        scale: f32,
        colour: [f32; 3],
        alpha: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        if width == 0 || clip[2] <= 0.0 || clip[3] <= 0.0 || alpha <= 0.0 {
            return;
        }
        let height = layer.len() / width;
        let cx0 = (clip[0] * scale).floor().max(0.0) as i32;
        let cy0 = (clip[1] * scale).floor().max(0.0) as i32;
        let cx1 = ((clip[0] + clip[2]) * scale).ceil().min(width as f32) as i32;
        let cy1 = ((clip[1] + clip[3]) * scale).ceil().min(height as f32) as i32;
        if cx0 >= cx1 || cy0 >= cy1 {
            return;
        }
        let size = run.size * scale;
        for g in &run.glyphs {
            let px = (x + g.x) * scale;
            let py = ((baseline + g.y) * scale).round();
            let whole = px.floor();
            let quarter = ((px - whole) * 4.0).round() as u8;
            let (whole, quarter) = if quarter == 4 {
                (whole + 1.0, 0)
            } else {
                (whole, quarter)
            };
            let key = GlyphKey {
                face: g.face,
                id: g.id,
                size: size.to_bits(),
                quarter,
            };
            let Some(b) = self.bitmap(key) else {
                continue;
            };
            let (ox, oy) = (whole as i32 + b.left, py as i32 + b.top);
            for row in 0..b.height {
                let ty = oy + row as i32;
                if ty < cy0 || ty >= cy1 {
                    continue;
                }
                for col in 0..b.width {
                    let tx = ox + col as i32;
                    if tx < cx0 || tx >= cx1 {
                        continue;
                    }
                    let a = b.coverage[row * b.width + col].clamp(0.0, 1.0) * alpha;
                    if a <= 0.0 {
                        continue;
                    }
                    let p = &mut layer[ty as usize * width + tx as usize];
                    for i in 0..3 {
                        p[i] = colour[i] * a + p[i] * (1.0 - a);
                    }
                    p[3] = a + p[3] * (1.0 - a);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts() -> Fonts {
        assert!(
            std::env::var("AGENTWM_FONT_DIRS").is_ok(),
            "run the tests in the dev shell: it gives them their fonts"
        );
        Fonts::from_env_dirs()
    }

    #[test]
    fn a_cached_run_is_the_run_shaped_afresh_for_each_style() {
        let mut f = fonts();
        let base = Style::new(14.0, 400);
        let mut variants = vec![base.clone()];
        variants.push(Style::new(15.0, 400));
        variants.push(Style::new(14.0, 700));
        variants.push(Style {
            tracking: 0.05,
            ..base.clone()
        });
        variants.push(Style {
            tabular_nums: true,
            ..base.clone()
        });
        variants.push(Style {
            families: vec!["DejaVu Sans".into()],
            ..base.clone()
        });
        for text in ["1.11", "Week", "ığüş", ""] {
            for style in &variants {
                let first = f.shape(text, style);
                assert_eq!(first, f.shape_uncached(text, style), "{text} {style:?}");
                assert_eq!(f.shape(text, style), first, "{text} {style:?}");
            }
        }
        for i in 0..SHAPED_MAX + 10 {
            f.shape(&i.to_string(), &base);
        }
        assert!(f.shaped.len() <= SHAPED_MAX);
        assert_eq!(f.shape("Week", &base), f.shape_uncached("Week", &base));
    }

    #[test]
    fn text_is_set_in_geist_at_the_weight_asked_for() {
        let mut f = fonts();
        assert_eq!(
            f.family_of(&Style::new(14.0, 400)).as_deref(),
            Some("Geist")
        );
        let regular = f.shape("Bildirimler", &Style::new(14.0, 400)).width;
        let bold = f.shape("Bildirimler", &Style::new(14.0, 700)).width;
        assert!(bold > regular, "bold is wider: {regular} {bold}");
    }

    #[test]
    fn turkish_letters_all_have_glyphs_and_pairs_are_kerned() {
        let mut f = fonts();
        let s = Style::new(14.0, 400);
        let run = f.shape("Türkçe: ığüşöç İĞÜŞÖÇ", &s);
        assert!(run.glyphs.iter().all(|g| g.id != 0), "{:?}", run.glyphs);
        let pair = f.shape("AV", &s).width;
        let apart = f.shape("A", &s).width + f.shape("V", &s).width;
        assert!(pair < apart, "AV is kerned: {pair} < {apart}");
    }

    #[test]
    fn a_character_geist_lacks_comes_from_another_face() {
        let mut f = fonts();
        let s = Style::new(14.0, 400);
        let run = f.shape("a∰b", &s);
        assert_eq!(run.glyphs.len(), 3);
        assert_ne!(run.glyphs[1].face, run.glyphs[0].face);
        assert!(run.glyphs.iter().all(|g| g.id != 0));
        assert!(run.glyphs[1].x > run.glyphs[0].x && run.glyphs[2].x > run.glyphs[1].x);
    }

    #[test]
    fn lines_break_at_spaces_and_a_long_word_where_it_must() {
        let mut f = fonts();
        let s = Style::new(14.0, 400);
        let lines = f.wrap("Banners and sounds for every app\nyes", &s, 90.0);
        assert!(
            lines.len() >= 3,
            "{:?}",
            lines.iter().map(|l| &l.text).collect::<Vec<_>>()
        );
        assert!(lines.iter().all(|l| l.width <= 90.0));
        assert_eq!(lines.last().unwrap().text, "yes");
        assert!(!lines[0].text.ends_with(' '));
        // Spaces at the end of a line hang over instead of starting the next one, and a last
        // newline adds no line.
        let full = f.shape("one two", &s).width;
        let lines = f.wrap("one two   three\n", &s, full);
        let words: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(words, ["one two", "three"]);
        assert!(f.wrap("", &s, full).is_empty());
        let cut = f.wrap("Çokuzunbirkelimeburadabitmiyor", &s, 60.0);
        assert!(cut.len() > 2 && cut.iter().all(|l| l.width <= 60.0));
        assert_eq!(
            cut.iter().map(|l| l.text.as_str()).collect::<String>(),
            "Çokuzunbirkelimeburadabitmiyor"
        );
    }

    #[test]
    fn glyphs_are_drawn_in_their_colour_between_the_line_and_its_baseline() {
        let mut f = fonts();
        let run = f.shape("Hİ", &Style::new(20.0, 600));
        let (w, h) = (120usize, 60usize);
        let mut layer = vec![[0.0f32; 4]; w * h];
        f.paint(&run, 10.0, 25.0, 2.0, [1.0, 0.0, 0.0], 1.0, &mut layer, w);
        let inked: Vec<(usize, usize)> = (0..w * h)
            .filter(|i| layer[*i][3] > 0.5)
            .map(|i| (i % w, i / w))
            .collect();
        assert!(inked.len() > 100, "{}", inked.len());
        // All of it red, right of x = 10, above the baseline (y = 50 device px), and the H's
        // stem reaches up near the cap height.
        assert!(inked.iter().all(|&(x, y)| x >= 20 && y <= 50));
        assert!(inked.iter().any(|&(_, y)| y < 30));
        assert!(layer.iter().all(|p| p[1] == 0.0 && p[2] == 0.0));
    }

    #[test]
    fn tabular_nums_gives_equal_advance_widths_for_all_digits() {
        let mut f = fonts();
        let mut s = Style::new(18.0, 500);
        s.tabular_nums = true;
        let w11 = f.shape("11", &s).width;
        let w88 = f.shape("88", &s).width;
        assert!((w11 - w88).abs() < 1e-4, "11 ({w11}) != 88 ({w88})");
        let w00 = f.shape("00", &s).width;
        for d in 0..=9 {
            let pair = format!("{d}{d}");
            let w = f.shape(&pair, &s).width;
            assert!((w - w00).abs() < 1e-4, "{pair} ({w}) != 00 ({w00})");
        }
    }
}

/// Draws the Switch page's label as the site sets it, into the PNG at $AGENTWM_TEXT_OUT
/// (140x50 logical, at $AGENTWM_TEXT_SCALE), for setting it beside the site's.
#[cfg(test)]
#[test]
#[ignore]
fn label_sample() {
    let scale: f32 = std::env::var("AGENTWM_TEXT_SCALE").map_or(1.0, |s| s.parse().unwrap());
    let (w, h) = ((140.0 * scale) as usize, (50.0 * scale) as usize);
    let page = [236.0 / 255.0, 236.0 / 255.0, 238.0 / 255.0];
    let mut layer = vec![[page[0], page[1], page[2], 1.0]; w * h];
    let mut f = Fonts::from_env_dirs();
    // A CSS line box: the glyphs' ascent and descent centred in it, half the leading above.
    let mut line = |text: &str, size: f32, weight: u16, colour: u32, top: f32, height: f32| {
        let run = f.shape(text, &Style::new(size, weight));
        eprintln!("{text}: {:.2} wide", run.width);
        let baseline = top + (height - run.height()) / 2.0 + run.ascent;
        let c = [
            (colour >> 16) as f32 / 255.0,
            ((colour >> 8) & 255) as f32 / 255.0,
            (colour & 255) as f32 / 255.0,
        ];
        f.paint(&run, 10.2, baseline, scale, c, 1.0, &mut layer, w);
    };
    line("Notifications", 13.0, 500, 0x171717, 9.44, 19.5);
    line("Banners and sounds", 12.0, 400, 0x737373, 28.94, 18.0);
    let bytes: Vec<u8> = layer
        .iter()
        .flat_map(|p| p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8))
        .collect();
    let file = std::fs::File::create(std::env::var("AGENTWM_TEXT_OUT").unwrap()).unwrap();
    let mut encoder = png::Encoder::new(file, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&bytes)
        .unwrap();
}
