//! `GlassDateReel` layout, column width measurement, drum/window painting, and focus ring,
//! ported 1:1 from `src/components/liquid-glass/glass-date-reel.tsx` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT.

use std::collections::HashMap;

use agentwm_gfx::liquid::date_reel::{
    DateReel, DateReelConfig, DateReelLocale, DateReelMode, HourCycle, MinuteStep, params,
};
use agentwm_text::{Fonts, Run, Style};

use crate::{
    Colour, Node, Rgb, action_button::paint_focus_ring_rounded, blit_transformed_clipped,
    fill_alpha,
};

const COL_PAD_X: f32 = 8.0; // px-2 -> 8px each side
const FONT_SIZE: f32 = 18.0; // text-lg
const FOCUS_RADIUS: f32 = 12.0; // rounded-xl

/// Convenience constructor for the kit's `GlassDateReel`.
#[allow(clippy::too_many_arguments)]
pub fn date_reel(
    id: u32,
    mode: DateReelMode,
    default_value: Option<&str>,
    min: Option<&str>,
    max: Option<&str>,
    hour_cycle: Option<HourCycle>,
    locale: DateReelLocale,
    minute_step: MinuteStep,
    unavailable: Vec<String>,
    intro: bool,
    disabled: bool,
    read_only: bool,
) -> Node {
    Node::DateReel {
        id,
        mode,
        default_value: default_value.map(Into::into),
        min: min.map(Into::into),
        max: max.map(Into::into),
        hour_cycle,
        locale,
        minute_step,
        unavailable,
        intro,
        disabled,
        read_only,
    }
}

fn reel_style(weight: u16) -> Style {
    let mut s = Style::new(FONT_SIZE, weight);
    s.tabular_nums = true;
    s
}

pub(crate) struct DateReelState {
    pub reel: DateReel,
    pub col_widths: Vec<f32>,
    pub pressed: bool,
    pub focused_col: Option<usize>,
    pub dragging_col: Option<usize>,
    runs: HashMap<(String, u16), Run>,
    /// Rows drawn off-screen before they are moved and squashed into place, by text, weight,
    /// colour and box size.
    pictures: HashMap<PictureKey, Vec<[f32; 4]>>,
}

type PictureKey = (String, u16, [u32; 6]);

impl DateReelState {
    pub fn new(fonts: &mut Fonts, config: DateReelConfig) -> Self {
        let reel = DateReel::new(config);
        let col_widths = measure_columns(fonts, &reel);
        Self {
            reel,
            col_widths,
            pressed: false,
            focused_col: None,
            dragging_col: None,
            runs: HashMap::new(),
            pictures: HashMap::new(),
        }
    }

    pub fn sync_config(&mut self, fonts: &mut Fonts, config: DateReelConfig) {
        if self.reel.config() != &config {
            self.reel = DateReel::new(config);
            self.col_widths = measure_columns(fonts, &self.reel);
            self.focused_col = None;
            self.dragging_col = None;
            self.pressed = false;
        }
    }

    #[cfg(test)]
    pub(crate) fn forget_pictures(&mut self) {
        self.pictures.clear();
    }

    pub fn total_width(&self) -> f32 {
        self.col_widths.iter().sum()
    }

    pub fn column_at(&self, rect: [f32; 4], px: f32, py: f32) -> Option<usize> {
        if py < rect[1] || py > rect[1] + rect[3] || px < rect[0] || px > rect[0] + rect[2] {
            return None;
        }
        let mut cx = rect[0];
        for (idx, &w) in self.col_widths.iter().enumerate() {
            if px >= cx && px <= cx + w {
                return Some(idx);
            }
            cx += w;
        }
        None
    }

    pub fn blur(&mut self) -> bool {
        let changed = self.pressed || self.focused_col.is_some();
        self.pressed = false;
        self.focused_col = None;
        changed | self.reel.snap_minute_on_blur()
    }

    fn run_for(&mut self, fonts: &mut Fonts, text: &str, weight: u16) -> Run {
        let key = (text.to_string(), weight);
        if let Some(r) = self.runs.get(&key) {
            return r.clone();
        }
        let r = fonts.shape(text, &reel_style(weight));
        self.runs.insert(key, r.clone());
        r
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        fonts: &mut Fonts,
        rect: [f32; 4],
        dark: f32,
        focused: bool,
        disabled: bool,
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let [x, y, total_w, total_h] = rect;
        let band_y = y + params::BAND_TOP;
        let dark = dark.clamp(0.0, 1.0);
        let disabled_alpha = if disabled { 0.5 } else { 1.0 };

        let band_alpha = 0.05 + 0.05 * dark;
        let band_lum = (0.10 * dark) / band_alpha;
        let drum_col = Colour::OnGlass {
            light: [115.0 / 255.0; 3],
            dark: [161.0 / 255.0; 3],
        }
        .pick(dark);
        let invalid = self.reel.is_invalid();
        let lens_col = if invalid {
            Colour::OnGlass {
                light: [1.0, 59.0 / 255.0, 48.0 / 255.0],
                dark: [1.0, 69.0 / 255.0, 58.0 / 255.0],
            }
        } else {
            Colour::TEXT
        }
        .pick(dark);

        let col_cy = y + total_h / 2.0;
        let pad = 4.0;
        let mut pictures = std::mem::take(&mut self.pictures);
        if pictures.len() > 512 {
            pictures.clear();
        }
        let col_count = self.col_widths.len().min(self.reel.column_count());
        let rows_by_col: Vec<_> = (0..col_count)
            .map(|col_idx| self.reel.visible_rows(col_idx))
            .collect();

        // 1. Dimmed drum layer (`text-neutral-500 dark:text-neutral-400`, weight 400), clipped
        // outside the center band so weight-400 glyphs never ghost behind the sharp window layer.
        let mut col_x = x;
        for (col_idx, rows) in rows_by_col.iter().enumerate() {
            let col_w = self.col_widths[col_idx];
            let inner_w = (col_w - 2.0 * COL_PAD_X).max(1.0);
            let intro_a = self.reel.intro_alpha(col_idx) * disabled_alpha;
            if intro_a > 0.001 {
                let top_clip = [col_x, y, col_w, params::BAND_TOP];
                let bot_clip = [
                    col_x,
                    band_y + params::ROW,
                    col_w,
                    (total_h - params::BAND_TOP - params::ROW).max(0.0),
                ];
                let body = [
                    col_x + COL_PAD_X,
                    col_cy - params::ROW / 2.0,
                    inner_w,
                    params::ROW,
                ];
                for row in rows {
                    let alpha = row.drum_alpha * intro_a;
                    if alpha <= 0.001 {
                        continue;
                    }
                    let row_cy = col_cy + row.dy;
                    let half_h = (params::ROW / 2.0) * row.scale_y;
                    let row_top = row_cy - half_h;
                    let row_bot = row_cy + half_h;
                    let run = self.run_for(fonts, &row.text, 400);
                    let picture = (row.text.as_str(), 400);
                    if row_top < band_y {
                        paint_projected_row(
                            fonts,
                            &run,
                            body,
                            [0.0, row.dy],
                            [row.scale_x, row.scale_y],
                            drum_col,
                            alpha,
                            top_clip,
                            pad,
                            scale,
                            &mut pictures,
                            picture,
                            layer,
                            width,
                        );
                    }
                    if row_bot > band_y + params::ROW {
                        paint_projected_row(
                            fonts,
                            &run,
                            body,
                            [0.0, row.dy],
                            [row.scale_x, row.scale_y],
                            drum_col,
                            alpha,
                            bot_clip,
                            pad,
                            scale,
                            &mut pictures,
                            picture,
                            layer,
                            width,
                        );
                    }
                }
            }
            col_x += col_w;
        }

        // 2. Flat selection band (`bg-black/[0.05] dark:bg-white/[0.1]`, rounded-xl).
        fill_alpha(
            [x, band_y, total_w, params::ROW],
            FOCUS_RADIUS,
            [band_lum, band_lum, band_lum],
            band_alpha,
            scale,
            layer,
            width,
        );

        // 3. Sharp window layer (`font-medium text-neutral-900 dark:text-white`, weight 500)
        //    and 4. Keyboard focus ring (`ring-2 ring-[#3291FF] rounded-xl`).
        let mut col_x = x;
        for (col_idx, rows) in rows_by_col.iter().enumerate() {
            let col_w = self.col_widths[col_idx];
            let inner_w = (col_w - 2.0 * COL_PAD_X).max(1.0);
            let intro_a = self.reel.intro_alpha(col_idx) * disabled_alpha;
            if intro_a > 0.001 {
                let lens_clip = [col_x + COL_PAD_X, band_y, inner_w, params::ROW];
                let body = [
                    col_x + COL_PAD_X,
                    col_cy - params::ROW / 2.0,
                    inner_w,
                    params::ROW,
                ];
                for row in rows {
                    let alpha = row.lens_alpha * intro_a;
                    if alpha <= 0.001 {
                        continue;
                    }
                    let run = self.run_for(fonts, &row.text, 500);
                    let picture = (row.text.as_str(), 500);
                    paint_projected_row(
                        fonts,
                        &run,
                        body,
                        [0.0, row.dy],
                        [row.scale_x, row.scale_y],
                        lens_col,
                        alpha,
                        lens_clip,
                        pad,
                        scale,
                        &mut pictures,
                        picture,
                        layer,
                        width,
                    );
                }
            }

            if focused && !disabled && !self.pressed && self.focused_col == Some(col_idx) {
                paint_focus_ring_rounded(
                    [col_x, y, col_w, total_h],
                    FOCUS_RADIUS,
                    0.0,
                    scale,
                    layer,
                    width,
                );
            }

            col_x += col_w;
        }
        self.pictures = pictures;
    }
}

pub(crate) fn measure_columns(fonts: &mut Fonts, reel: &DateReel) -> Vec<f32> {
    let style = reel_style(500);
    (0..reel.column_count())
        .map(|col| {
            let max_w = reel
                .measure_labels(col)
                .into_iter()
                .map(|l| fonts.shape(&l, &style).width)
                .fold(0.0f32, f32::max);
            max_w + 2.0 * COL_PAD_X
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn paint_projected_row(
    fonts: &mut Fonts,
    run: &Run,
    body: [f32; 4],
    offset: [f32; 2],
    stretch: [f32; 2],
    colour: Rgb,
    alpha: f32,
    clip: [f32; 4],
    pad: f32,
    scale: f32,
    pictures: &mut HashMap<PictureKey, Vec<[f32; 4]>>,
    (text, weight): (&str, u16),
    layer: &mut [[f32; 4]],
    width: usize,
) {
    if stretch[0] < 0.01 || stretch[1] < 0.01 || alpha <= 0.001 {
        return;
    }
    let tx_rel = (body[2] - run.width) / 2.0;
    let baseline_rel = (body[3] - run.height()) / 2.0 + run.ascent;

    if offset[0].abs() < 0.01
        && offset[1].abs() < 0.01
        && (stretch[0] - 1.0).abs() < 1e-3
        && (stretch[1] - 1.0).abs() < 1e-3
    {
        fonts.paint_clipped(
            run,
            body[0] + tx_rel,
            body[1] + baseline_rel,
            clip,
            scale,
            colour,
            alpha,
            layer,
            width,
        );
        return;
    }

    let lw = ((body[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
    let lh = ((body[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
    let key = (
        text.to_string(),
        weight,
        [
            colour[0].to_bits(),
            colour[1].to_bits(),
            colour[2].to_bits(),
            body[2].to_bits(),
            body[3].to_bits(),
            scale.to_bits(),
        ],
    );
    let picture = pictures.entry(key).or_insert_with(|| {
        let mut picture = vec![[0.0; 4]; lw * lh];
        fonts.paint(
            run,
            pad + tx_rel,
            pad + baseline_rel,
            scale,
            colour,
            1.0,
            &mut picture,
            lw,
        );
        picture
    });
    blit_transformed_clipped(
        picture,
        lw,
        lh,
        pad,
        body,
        offset,
        stretch,
        alpha,
        Some((clip, 0.0)),
        scale,
        layer,
        width,
    );
}
