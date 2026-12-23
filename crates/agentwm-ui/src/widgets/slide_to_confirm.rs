//! `GlassSlideToConfirm` state, geometry, shimmer, membrane/neck fill, and front-layer thumb
//! mark painting, ported 1:1 from `src/components/liquid-glass/glass-slide-to-confirm.tsx` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT.

use crate::ts;
pub use agentwm_gfx::liquid::SlideState;
use agentwm_gfx::liquid::{
    Pointer, SlideKey, SlideLayout, SlideToConfirm,
    slide::{
        FILL_BULGE, NECK_PINCH, NECK_SLOPE, SHIMMER_SECONDS, SHIMMER_SPREAD, SWAP_BLUR, SWAP_SCALE,
    },
};
use agentwm_text::{Fonts, Style};

pub type SlideWork = ActionWork;

use crate::{
    ActionWork, Colour, Icon, Icons, Item, Rgb, Ui,
    action_button::{
        blend_buffer, cubic_bezier, gaussian_blur, paint_focus_ring, paint_spinner, seg_dist,
    },
    blit_transformed,
};

const STATUS_IN_DURATION: f32 = 0.38;
const COLOR_TRANSITION: f32 = 0.15;
const GLOW_TRANSITION: f32 = 0.20;
const SPIN_PERIOD: f32 = 0.8;

const CHEVRON: [f32; 6] = [9.5, 5.5, 16.0, 12.0, 9.5, 18.5];
const CHECK: [f32; 6] = [4.5, 12.75, 10.5, 18.75, 19.5, 5.25];

/// Size variants for [`crate::Node::SlideToConfirm`] (`sm`, `md`, `lg`, `xl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlideSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

/// Thumb icon variants for [`crate::Node::SlideToConfirm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlideIcon {
    #[default]
    Chevron,
    Icon(Icon),
    RoundedSquare,
}

impl SlideIcon {
    pub fn is_custom(self) -> bool {
        !matches!(self, SlideIcon::Chevron)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SlideMetrics {
    pub h: f32,
    pub thumb: f32,
    pub font: f32,
    pub icon: f32,
}

pub(crate) fn slide_metrics(size: SlideSize) -> SlideMetrics {
    match size {
        SlideSize::Small => SlideMetrics {
            h: 40.0,
            thumb: 32.0,
            font: ts::CALLOUT.size,
            icon: 16.0,
        },
        SlideSize::Medium => SlideMetrics {
            h: 48.0,
            thumb: 40.0,
            font: ts::BODY.size,
            icon: 18.0,
        },
        SlideSize::Large => SlideMetrics {
            h: 56.0,
            thumb: 48.0,
            font: ts::TITLE3.size,
            icon: 20.0,
        },
        SlideSize::ExtraLarge => SlideMetrics {
            h: 96.0,
            thumb: 88.0,
            font: ts::TITLE1.size,
            icon: 32.0,
        },
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SlideSpec {
    pub label: String,
    pub pending_label: Option<String>,
    pub success_label: Option<String>,
    pub error_label: Option<String>,
    pub icon: SlideIcon,
    pub size: SlideSize,
    pub width: f32,
    pub fill: bool,
    pub mirror: bool,
    pub hint: bool,
    pub shimmer: bool,
    pub threshold: f32,
    pub reset_after: Option<f32>,
    pub fill_bg: Colour,
    pub fill_ink: Colour,
    pub disabled: bool,
    pub work: ActionWork,
}

/// Convenience constructor for the kit's `GlassSlideToConfirm`.
#[allow(clippy::too_many_arguments)]
pub fn slide_to_confirm(
    id: u32,
    label: &str,
    pending_label: Option<&str>,
    success_label: Option<&str>,
    error_label: Option<&str>,
    icon: SlideIcon,
    size: SlideSize,
    width: f32,
    fill: bool,
    mirror: bool,
    hint: bool,
    shimmer: bool,
    threshold: f32,
    reset_after: Option<f32>,
    fill_bg: Colour,
    fill_ink: Colour,
    disabled: bool,
    work: ActionWork,
) -> crate::Node {
    crate::Node::SlideToConfirm {
        id,
        label: label.into(),
        pending_label: pending_label.map(Into::into),
        success_label: success_label.map(Into::into),
        error_label: error_label.map(Into::into),
        icon,
        size,
        width,
        fill,
        mirror,
        hint,
        shimmer,
        threshold,
        reset_after,
        fill_bg,
        fill_ink,
        disabled,
        work,
    }
}

pub(crate) struct SlideToConfirmState {
    pub motion: SlideToConfirm,
    pub state: SlideState,
    pub failed: bool,
    pub touched: bool,
    pub run_id: u64,
    pub reset_timer: Option<f32>,
    pub action_timer: Option<f32>,
    pub shimmer_elapsed: f32,
    pub spin_elapsed: f32,
    pub last_status: String,
    pub status_elapsed: f32,
    pub travel_mix: f32,
    pub glow_mix: f32,
    pub keyboard_focused: bool,
    pub last_rect: [f32; 4],
    pub spec: SlideSpec,
}

impl SlideToConfirmState {
    pub fn new(spec: SlideSpec) -> Self {
        Self {
            motion: SlideToConfirm::new(),
            state: SlideState::Idle,
            failed: false,
            touched: false,
            run_id: 0,
            reset_timer: None,
            action_timer: None,
            shimmer_elapsed: 0.0,
            spin_elapsed: 0.0,
            last_status: String::new(),
            status_elapsed: STATUS_IN_DURATION,
            travel_mix: 0.0,
            glow_mix: 0.0,
            keyboard_focused: false,
            last_rect: [0.0, 0.0, spec.width, slide_metrics(spec.size).h],
            spec,
        }
    }

    pub fn sync_spec(&mut self, spec: SlideSpec) {
        self.spec = spec;
    }

    pub fn is_dragging(&self) -> bool {
        self.motion.is_dragging()
    }

    pub fn displayed_label<'a>(&self, spec: &'a SlideSpec) -> &'a str {
        if self.failed {
            spec.error_label.as_deref().unwrap_or(&spec.label)
        } else {
            &spec.label
        }
    }

    fn set_status(&mut self, text: Option<&str>) {
        if let Some(s) = text.filter(|s| !s.is_empty())
            && self.last_status != s
        {
            self.last_status = s.to_string();
            self.status_elapsed = 0.0;
        }
    }

    fn begin_confirm(&mut self) {
        self.touched = true;
        self.failed = false;
        self.state = SlideState::Pending;
        self.run_id += 1;
        self.spin_elapsed = 0.0;
        self.reset_timer = None;
        let pending = self.spec.pending_label.clone();
        self.set_status(pending.as_deref());
        self.action_timer = match self.spec.work {
            ActionWork::SucceedAfter(d) | ActionWork::FailAfter(d) => Some(d.max(0.0)),
            ActionWork::Manual => None,
        };
    }

    pub fn succeed(&mut self, run_id: u64) -> bool {
        if self.state != SlideState::Pending || self.run_id != run_id {
            return false;
        }
        self.state = SlideState::Success;
        self.action_timer = None;
        self.reset_timer = self.spec.reset_after.filter(|&r| r > 0.0);
        let success = self.spec.success_label.clone();
        self.set_status(success.as_deref());
        true
    }

    pub fn fail(&mut self, run_id: u64) -> bool {
        if self.state != SlideState::Pending || self.run_id != run_id {
            return false;
        }
        self.state = SlideState::Idle;
        self.failed = true;
        self.action_timer = None;
        self.reset_timer = None;
        self.motion.unlock();
        true
    }

    pub fn reset(&mut self) -> bool {
        self.run_id += 1;
        let changed = self.state != SlideState::Idle || self.failed || self.motion.is_locked();
        self.state = SlideState::Idle;
        self.failed = false;
        self.action_timer = None;
        self.reset_timer = None;
        self.motion.unlock();
        changed
    }

    pub fn key_down(&mut self, rect: [f32; 4], key: SlideKey) -> bool {
        self.motion
            .key_down(rect, key, self.state, self.spec.disabled)
    }

    pub fn key_up(&mut self, key: SlideKey) -> bool {
        self.motion.key_up(key)
    }

    pub fn blur(&mut self) -> bool {
        let was_kf = self.keyboard_focused;
        self.keyboard_focused = false;
        self.motion.blur() || was_kf
    }

    pub fn step(&mut self, rect: [f32; 4], spec: &SlideSpec, pointer: Pointer, dt: f32) -> bool {
        self.last_rect = rect;
        self.spec = spec.clone();

        let step = self.motion.step(
            rect,
            pointer,
            self.state,
            spec.threshold,
            spec.hint,
            spec.fill,
            spec.icon.is_custom(),
            spec.disabled,
            dt,
        );
        let mut moving = step.moving;

        if step.confirmed {
            self.begin_confirm();
            moving = true;
        }

        if self.state == SlideState::Pending {
            self.spin_elapsed += dt;
            if let Some(t) = self.action_timer.as_mut() {
                *t -= dt;
                if *t <= 0.0 {
                    let id = self.run_id;
                    match spec.work {
                        ActionWork::SucceedAfter(_) => moving |= self.succeed(id),
                        ActionWork::FailAfter(_) => moving |= self.fail(id),
                        ActionWork::Manual => {}
                    }
                }
            }
        } else if self.state == SlideState::Success
            && let Some(t) = self.reset_timer.as_mut()
        {
            *t -= dt;
            if *t <= 0.0 {
                self.state = SlideState::Idle;
                self.reset_timer = None;
                self.motion.unlock();
                moving = true;
            }
        }

        if self.touched && self.status_elapsed < STATUS_IN_DURATION {
            self.status_elapsed = (self.status_elapsed + dt).min(STATUS_IN_DURATION);
            moving = true;
        }

        let g = self.motion.geometry(rect, spec.fill, true);
        let shimmers = spec.shimmer && !self.failed && !spec.disabled && g.label_opacity >= 0.01;
        if shimmers {
            self.shimmer_elapsed = (self.shimmer_elapsed + dt) % SHIMMER_SECONDS;
        } else {
            self.shimmer_elapsed = 0.0;
        }

        let travel_target = if self.motion.is_traveling() { 1.0 } else { 0.0 };
        if (self.travel_mix - travel_target).abs() <= dt / COLOR_TRANSITION {
            self.travel_mix = travel_target;
        } else {
            self.travel_mix += (travel_target - self.travel_mix).signum() * (dt / COLOR_TRANSITION);
            moving = true;
        }

        let glow_step = dt / GLOW_TRANSITION;
        if (self.glow_mix - travel_target).abs() <= glow_step {
            self.glow_mix = travel_target;
        } else {
            self.glow_mix += (travel_target - self.glow_mix).signum() * glow_step;
            moving = true;
        }

        moving || shimmers || self.state == SlideState::Pending || self.reset_timer.is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        fonts: &mut Fonts,
        rect: [f32; 4],
        dark: f32,
        focused: bool,
        lens_on: bool,
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let m = slide_metrics(self.spec.size);
        let [rx, ry, w, h] = rect;
        let g = self.motion.geometry(rect, self.spec.fill, lens_on);
        let opacity = if self.spec.disabled { 0.4 } else { 1.0 };

        let fill_bg = self.spec.fill_bg.pick(dark);
        let fill_ink = self.spec.fill_ink.pick(dark);

        paint_bed(rect, &g, dark, opacity, scale, layer, width);

        let text = self.displayed_label(&self.spec);
        let run = fonts.shape(text, &Style::new(m.font, 500));

        if g.label_opacity > 0.01 {
            paint_label(
                fonts,
                &run,
                rect,
                &g,
                self.failed,
                self.spec.shimmer && !self.failed && !self.spec.disabled,
                self.spec.fill && g.fill_opacity > 0.01,
                self.shimmer_elapsed,
                dark,
                opacity,
                scale,
                layer,
                width,
            );
        }

        if self.spec.fill && g.fill_opacity > 0.01 {
            paint_fill_and_copy(
                fonts, &run, rect, &g, fill_bg, fill_ink, opacity, scale, layer, width,
            );
        }

        if !self.last_status.is_empty() && g.status_opacity > 0.002 {
            paint_status(
                fonts,
                &self.last_status,
                m.font,
                rect,
                &g,
                self.touched,
                self.status_elapsed,
                dark,
                opacity,
                scale,
                layer,
                width,
            );
        }

        if focused && self.keyboard_focused {
            paint_focus_ring([rx, ry, w, h], scale, layer, width);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_plain_thumb(
        &self,
        rect: [f32; 4],
        dark: f32,
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let [_, ry, _, h] = rect;
        let g = self.motion.geometry(rect, self.spec.fill, false);
        let opacity = if self.spec.disabled { 0.4 } else { 1.0 };
        let fill_bg = self.spec.fill_bg.pick(dark);

        let done_alpha = g.dissolve.sqrt() * opacity;
        if done_alpha > 0.002 {
            paint_pill_alpha(
                [g.track_left, ry, g.track_width, h],
                h / 2.0,
                fill_bg,
                done_alpha,
                scale,
                layer,
                width,
            );
        }

        let disc_alpha = (1.0 - g.dissolve) * opacity;
        if disc_alpha > 0.002 {
            let cx = rect[0] + g.pad + g.shown + g.d / 2.0;
            let cy = ry + h / 2.0;
            let rx_d = (g.d / 2.0) * g.stretch_x;
            let ry_d = (g.d / 2.0) * g.stretch_y;
            paint_disc_shadow(cx, cy, rx_d, ry_d, disc_alpha, scale, layer, width);
            paint_ellipse(
                cx, cy, rx_d, ry_d, [1.0; 3], disc_alpha, scale, layer, width,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_front(
        &self,
        icons: &mut Icons,
        rect: [f32; 4],
        dark: f32,
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) -> bool {
        let m = slide_metrics(self.spec.size);
        let [rx, ry, _, h] = rect;
        let g = self.motion.geometry(rect, self.spec.fill, true);
        let opacity = if self.spec.disabled { 0.4 } else { 1.0 };
        if opacity <= 0.002 {
            return false;
        }

        let fill_ink = self.spec.fill_ink.pick(dark);
        let rest_col = [23.0 / 255.0; 3];
        let travel_col = if self.spec.fill {
            fill_ink
        } else {
            lerp_rgb(rest_col, [1.0; 3], dark)
        };
        let thumb_col = lerp_rgb(rest_col, travel_col, self.travel_mix);

        let cx = rx + g.pad + g.shown + g.d / 2.0;
        let cy = ry + h / 2.0;
        let s = g.spin;
        let v = g.swap;
        let mark_alpha = (1.0 - s) * (1.0 - v) * opacity;
        let check_alpha = (1.0 - s) * v * opacity;
        let spin_alpha = s * opacity;
        let glow_alpha = if self.spec.mirror {
            0.35 * self.glow_mix
        } else {
            0.0
        };

        let mut drew = false;

        if mark_alpha > 0.002 {
            let leave = self.spec.icon.is_custom() && v > 0.0 && v < 1.0;
            let glyph_scale = if leave { lerp(1.0, SWAP_SCALE, v) } else { 1.0 };
            let glyph_blur = if leave { SWAP_BLUR * v } else { 0.0 };
            paint_thumb_glyph(
                icons,
                self.spec.icon,
                [cx, cy],
                m.icon,
                g.morph,
                thumb_col,
                mark_alpha,
                glyph_scale,
                glyph_blur,
                glow_alpha,
                scale,
                layer,
                width,
            );
            drew = true;
        }

        if check_alpha > 0.002 {
            let custom = self.spec.icon.is_custom();
            let leave = custom && v > 0.0 && v < 1.0;
            let check_scale = if leave { lerp(SWAP_SCALE, 1.0, v) } else { 1.0 };
            let check_blur = if leave { SWAP_BLUR * (1.0 - v) } else { 0.0 };
            let morph_k = if custom { 1.0 } else { g.morph };
            let stroke_w = if custom { 2.5 } else { 2.25 };
            paint_thumb_stroke(
                [cx, cy],
                m.icon,
                morph_k,
                stroke_w,
                fill_ink,
                check_alpha,
                check_scale,
                check_blur,
                0.0,
                scale,
                layer,
                width,
            );
            drew = true;
        }

        if spin_alpha > 0.002 {
            let angle = std::f32::consts::TAU * (self.spin_elapsed / SPIN_PERIOD);
            paint_spinner(
                cx - m.icon / 2.0,
                cy - m.icon / 2.0,
                m.icon,
                angle,
                thumb_col,
                spin_alpha,
                scale,
                layer,
                width,
            );
            drew = true;
        }

        drew
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn paint_bed(
    rect: [f32; 4],
    g: &SlideLayout,
    dark: f32,
    opacity: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let alpha_scale = (1.0 - g.dissolve) * opacity;
    if alpha_scale <= 0.002 || g.track_width <= 1.0 {
        return;
    }
    let [rx, ry, _, h] = rect;
    let t = dark.clamp(0.0, 1.0);
    // `bg-black/[0.06] dark:bg-white/[0.1]` premultiplied.
    let base_a = (0.06 + 0.04 * t) * alpha_scale;
    let rgb_p = 0.10 * t * alpha_scale;

    if g.amp <= 0.02 || g.track_width - h <= 1.0 {
        flat_bed(
            [g.track_left, ry, g.track_width, h],
            base_a,
            rgb_p,
            scale,
            layer,
            width,
        );
        return;
    }

    let height = layer.len() / width.max(1);
    let r = h / 2.0;
    let cy = ry + r;
    let centre = rx + g.pad + g.shown + g.d / 2.0 - g.track_left;
    let rise = |at: f32| g.amp * (-((at - centre) / g.reach).powi(2)).exp();
    let rise_left = rise(r);
    let rise_right = rise(g.track_width - r);
    let flat_end = g.track_width - r;

    let x0 = ((g.track_left - 1.0) * scale).floor().max(0.0) as usize;
    let y0 = ((ry - g.amp - 1.0) * scale).floor().max(0.0) as usize;
    let x1 = (((g.track_left + g.track_width + 1.0) * scale)
        .ceil()
        .max(0.0) as usize)
        .min(width);
    let y1 = (((ry + h + g.amp + 1.0) * scale).ceil().max(0.0) as usize).min(height);

    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        let dy = ly - cy;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let xr = lx - g.track_left;
            let sd = if xr < r {
                ellipse_sd(xr - r, dy, r, r + rise_left)
            } else if xr > flat_end {
                ellipse_sd(xr - flat_end, dy, r, r + rise_right)
            } else {
                let up = rise(xr);
                let d_up = -2.0 * up * (xr - centre) / (g.reach * g.reach);
                (dy.abs() - (r + up)) / (1.0 + d_up * d_up).sqrt()
            };
            let cov = (0.5 - sd * scale).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let a = base_a * cov;
            let inv = 1.0 - a;
            for ch in p.iter_mut().take(3) {
                *ch = rgb_p * cov + *ch * inv;
            }
            p[3] = a + p[3] * inv;
        }
    }
}

fn ellipse_sd(x: f32, y: f32, rx: f32, ry: f32) -> f32 {
    let ux = x / rx.max(1e-4);
    let uy = y / ry.max(1e-4);
    let f = ux * ux + uy * uy - 1.0;
    let gx = 2.0 * ux / rx.max(1e-4);
    let gy = 2.0 * uy / ry.max(1e-4);
    let g = gx.hypot(gy);
    if g > 1e-6 { f / g } else { -rx.min(ry) }
}

#[allow(clippy::too_many_arguments)]
fn paint_label(
    fonts: &mut Fonts,
    run: &agentwm_text::Run,
    rect: [f32; 4],
    g: &SlideLayout,
    failed: bool,
    shimmer: bool,
    clip_ahead_of_fill: bool,
    shimmer_elapsed: f32,
    dark: f32,
    opacity: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [rx, ry, w, h] = rect;
    let label_box = [rx + h + g.shift, ry, (w - h).max(0.0), h];
    let lx = label_box[0] + (label_box[2] - run.width) / 2.0;
    let baseline = ry + (h - run.height()) / 2.0 + run.ascent;
    let alpha = g.label_opacity * opacity;

    if failed {
        let col = lerp_rgb(
            [220.0 / 255.0, 38.0 / 255.0, 38.0 / 255.0],
            [248.0 / 255.0, 113.0 / 255.0, 113.0 / 255.0],
            dark,
        );
        fonts.paint_clipped(
            run, lx, baseline, label_box, scale, col, alpha, layer, width,
        );
        return;
    }

    if !shimmer {
        let col = lerp_rgb([82.0 / 255.0; 3], [212.0 / 255.0; 3], dark);
        fonts.paint_clipped(
            run, lx, baseline, label_box, scale, col, alpha, layer, width,
        );
        return;
    }

    let dim_col = lerp_rgb([163.0 / 255.0; 3], [115.0 / 255.0; 3], dark);
    fonts.paint_clipped(
        run, lx, baseline, label_box, scale, dim_col, alpha, layer, width,
    );

    if run.width <= 0.5 || alpha <= 0.002 {
        return;
    }

    let phase = (shimmer_elapsed / SHIMMER_SECONDS).rem_euclid(1.0);
    let mid = lx + run.width * (-0.25 + 1.5 * phase);
    let chars = run.text.chars().count().max(1);
    let half = (SHIMMER_SPREAD * chars as f32).max(1.0);
    let ahead = if clip_ahead_of_fill {
        (g.fill_left + g.fill_width).max(label_box[0])
    } else {
        label_box[0]
    };
    let band_min_x = (mid - half).max(label_box[0]).max(ahead);
    let band_max_x = (mid + half).min(label_box[0] + label_box[2]);
    if band_max_x <= band_min_x {
        return;
    }

    let bx0 = (band_min_x * scale).floor().max(0.0) as usize;
    let by0 = (label_box[1] * scale).floor().max(0.0) as usize;
    let bx1 = ((band_max_x * scale).ceil().max(0.0) as usize).min(width);
    let height = layer.len() / width.max(1);
    let by1 = (((label_box[1] + label_box[3]) * scale).ceil().max(0.0) as usize).min(height);
    if bx0 >= bx1 || by0 >= by1 {
        return;
    }

    let bw = bx1 - bx0;
    let bh = by1 - by0;
    let mut band_buf = vec![[0.0f32; 4]; bw * bh];
    let ox = bx0 as f32 / scale;
    let oy = by0 as f32 / scale;
    let lit_col = lerp_rgb([0.0; 3], [1.0; 3], dark);
    fonts.paint_clipped(
        run,
        lx - ox,
        baseline - oy,
        [0.0, 0.0, bw as f32 / scale, bh as f32 / scale],
        scale,
        lit_col,
        alpha,
        &mut band_buf,
        bw,
    );

    for py in 0..bh {
        for px in 0..bw {
            let world_x = ((bx0 + px) as f32 + 0.5) / scale;
            let m = (1.0 - (world_x - mid).abs() / half).clamp(0.0, 1.0);
            if m <= 0.0 {
                continue;
            }
            let s = band_buf[py * bw + px];
            if s[3] <= 0.0 {
                continue;
            }
            let p = &mut layer[(by0 + py) * width + (bx0 + px)];
            let sa = s[3] * m;
            let inv = 1.0 - sa;
            for c in 0..3 {
                p[c] = s[c] * m + p[c] * inv;
            }
            p[3] = sa + p[3] * inv;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_fill_and_copy(
    fonts: &mut Fonts,
    run: &agentwm_text::Run,
    rect: [f32; 4],
    g: &SlideLayout,
    fill_bg: Rgb,
    fill_ink: Rgb,
    opacity: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [rx, ry, w, h] = rect;
    let height = layer.len() / width.max(1);
    let r = g.d / 2.0;
    let cy = ry + h / 2.0;
    let lift = g.amp * FILL_BULGE;
    let a = g.tail_at + r;
    let b = g.head_at + r;
    let end = if g.gap > 0.5 { b } else { a };

    let fx0 = ((g.fill_left - 1.0) * scale).floor().max(0.0) as usize;
    let fy0 = ((ry + g.pad - lift - 1.0) * scale).floor().max(0.0) as usize;
    let fx1 = (((g.fill_left + g.fill_width + 1.0) * scale).ceil().max(0.0) as usize).min(width);
    let fy1 = (((ry + h - g.pad + lift + 1.0) * scale).ceil().max(0.0) as usize).min(height);
    if fx0 >= fx1 || fy0 >= fy1 {
        return;
    }

    let fw = fx1 - fx0;
    let fh = fy1 - fy0;
    let mut copy_buf = vec![[0.0f32; 4]; fw * fh];
    if g.label_opacity > 0.01 {
        let ox = fx0 as f32 / scale;
        let oy = fy0 as f32 / scale;
        let copy_box = [rx + h + g.shift - ox, ry - oy, (w - h).max(0.0), h];
        let cx_text = copy_box[0] + (copy_box[2] - run.width) / 2.0;
        let cy_base = ry - oy + (h - run.height()) / 2.0 + run.ascent;
        fonts.paint_clipped(
            run,
            cx_text,
            cy_base,
            copy_box,
            scale,
            fill_ink,
            g.label_opacity,
            &mut copy_buf,
            fw,
        );
    }

    let shaped = g.gap > 0.5 || lift > 0.02;
    let rise = |at: f32| lift * (-((at - b) / g.reach).powi(2)).exp();
    let rise_first = rise(r);
    let rise_last = rise(end);
    let waist = (NECK_SLOPE * g.gap).min(NECK_PINCH * r);
    let y_a = r + rise(a);
    let y_b = r + rise(b);
    let y_mid = r - waist;

    for py in fy0..fy1 {
        let ly = (py as f32 + 0.5) / scale;
        let dy = ly - cy;
        for px in fx0..fx1 {
            let lx = (px as f32 + 0.5) / scale;
            let xr = lx - g.fill_left;
            let sd = if !shaped {
                let cx_pill = g.fill_width / 2.0;
                let qx = (xr - cx_pill).abs() - (cx_pill - r);
                let qy = dy.abs() - 0.0;
                crate::paint::corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r
            } else if xr < r {
                ellipse_sd(xr - r, dy, r, r + rise_first)
            } else if xr > end {
                ellipse_sd(xr - end, dy, r, r + rise_last)
            } else if g.gap > 0.5 && xr > a && xr < b {
                let mut t = ((xr - a) / g.gap).clamp(0.0, 1.0);
                for _ in 0..6 {
                    let u = 1.0 - t;
                    let xt = a + g.gap * (1.5 * t * u + t * t * t);
                    let dx = g.gap * (1.5 - 3.0 * t + 3.0 * t * t);
                    t = (t - (xt - xr) / dx.max(1e-4)).clamp(0.0, 1.0);
                }
                let u = 1.0 - t;
                let y_half = u * u * u * y_a
                    + 3.0 * u * u * t * y_mid
                    + 3.0 * u * t * t * y_mid
                    + t * t * t * y_b;
                let dy_dt = 3.0 * (u * u * (y_mid - y_a) + t * t * (y_b - y_mid));
                let dx_dt = g.gap * (1.5 - 3.0 * t + 3.0 * t * t);
                let slope = dy_dt / dx_dt.max(1e-4);
                (dy.abs() - y_half) / (1.0 + slope * slope).sqrt()
            } else {
                let up = rise(xr);
                let d_up = -2.0 * up * (xr - b) / (g.reach * g.reach);
                (dy.abs() - (r + up)) / (1.0 + d_up * d_up).sqrt()
            };

            let cover = (0.5 - sd * scale).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let c_px = copy_buf[(py - fy0) * fw + (px - fx0)];
            let inv_c = 1.0 - c_px[3];
            let out_a = cover * g.fill_opacity * opacity;
            let inv_out = 1.0 - out_a;
            let p = &mut layer[py * width + px];
            for ch in 0..3 {
                let combined = c_px[ch] + fill_bg[ch] * inv_c;
                p[ch] = combined * out_a + p[ch] * inv_out;
            }
            p[3] = out_a + p[3] * inv_out;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_status(
    fonts: &mut Fonts,
    text: &str,
    font_size: f32,
    rect: [f32; 4],
    g: &SlideLayout,
    touched: bool,
    status_elapsed: f32,
    dark: f32,
    opacity: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [_, ry, _, h] = rect;
    let u = if touched && status_elapsed < STATUS_IN_DURATION {
        cubic_bezier(
            0.2,
            0.8,
            0.2,
            1.0,
            (status_elapsed / STATUS_IN_DURATION).clamp(0.0, 1.0),
        )
    } else {
        1.0
    };
    let alpha = g.status_opacity * u * opacity;
    if alpha <= 0.002 {
        return;
    }
    let dy = 4.0 * (1.0 - u);
    let blur_px = 3.0 * (1.0 - u);
    let run = fonts.shape(text, &Style::new(font_size, 500));
    let sx = g.track_left - 12.0 - run.width;
    let sy = ry + (h - run.height()) / 2.0 + dy;
    let col = lerp_rgb([23.0 / 255.0; 3], [1.0; 3], dark);

    if blur_px <= 0.05 {
        fonts.paint(&run, sx, sy + run.ascent, scale, col, alpha, layer, width);
        return;
    }

    let pad = 12.0;
    let bw = ((run.width + 2.0 * pad) * scale).ceil().max(1.0) as usize;
    let bh = ((run.height() + 2.0 * pad) * scale).ceil().max(1.0) as usize;
    let mut local = vec![[0.0f32; 4]; bw * bh];
    fonts.paint(
        &run,
        pad,
        pad + run.ascent,
        scale,
        col,
        alpha,
        &mut local,
        bw,
    );
    gaussian_blur(&mut local, bw, bh, blur_px * scale);
    let dst_h = layer.len() / width.max(1);
    let ox = ((sx - pad) * scale).round() as i32;
    let oy = ((sy - pad) * scale).round() as i32;
    blend_buffer(&local, bw, bh, ox, oy, layer, width, dst_h);
}

#[allow(clippy::too_many_arguments)]
fn paint_thumb_glyph(
    icons: &mut Icons,
    icon: SlideIcon,
    center: [f32; 2],
    icon_size: f32,
    morph_k: f32,
    colour: Rgb,
    alpha: f32,
    glyph_scale: f32,
    blur_px: f32,
    glow_alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    if let SlideIcon::Chevron = icon {
        paint_thumb_stroke(
            center,
            icon_size,
            morph_k,
            2.25,
            colour,
            alpha,
            glyph_scale,
            blur_px,
            glow_alpha,
            scale,
            layer,
            width,
        );
        return;
    }

    let pad = 14.0;
    let lw = ((icon_size + 2.0 * pad) * scale).ceil().max(1.0) as usize;
    let lh = lw;
    let mut local = vec![[0.0f32; 4]; lw * lh];
    match icon {
        SlideIcon::Chevron => unreachable!(),
        SlideIcon::Icon(ic) => {
            icons.paint_alpha(
                ic, pad, pad, icon_size, colour, alpha, false, scale, &mut local, lw,
            );
        }
        SlideIcon::RoundedSquare => {
            // `size-7 rounded-md` (28 px, 6 px radius) inside `xl` 32 px icon box.
            let sq = icon_size * 0.875;
            let rad = icon_size * 0.1875;
            let off = pad + (icon_size - sq) / 2.0;
            paint_pill_alpha(
                [off, off, sq, sq],
                rad,
                colour,
                alpha,
                scale,
                &mut local,
                lw,
            );
        }
    }

    finish_glyph_buffer(
        &mut local,
        lw,
        lh,
        pad,
        center,
        icon_size,
        glyph_scale,
        blur_px,
        glow_alpha,
        scale,
        layer,
        width,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_thumb_stroke(
    center: [f32; 2],
    icon_size: f32,
    morph_k: f32,
    stroke_w: f32,
    colour: Rgb,
    alpha: f32,
    glyph_scale: f32,
    blur_px: f32,
    glow_alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let pad = 14.0;
    let lw = ((icon_size + 2.0 * pad) * scale).ceil().max(1.0) as usize;
    let lh = lw;
    let mut local = vec![[0.0f32; 4]; lw * lh];
    let k = icon_size / 24.0;
    let pt = |i: usize| {
        [
            pad + lerp(CHEVRON[i * 2], CHECK[i * 2], morph_k) * k,
            pad + lerp(CHEVRON[i * 2 + 1], CHECK[i * 2 + 1], morph_k) * k,
        ]
    };
    let p0 = pt(0);
    let p1 = pt(1);
    let p2 = pt(2);
    let half_w = (stroke_w * 0.5) * k;

    for py in 0..lh {
        let ly = (py as f32 + 0.5) / scale;
        for px in 0..lw {
            let lx = (px as f32 + 0.5) / scale;
            let p = [lx, ly];
            let d = (seg_dist(p, p0, p1).min(seg_dist(p, p1, p2)) - half_w) * scale;
            let cov = (0.5 - d).clamp(0.0, 1.0) * alpha;
            if cov <= 0.0 {
                continue;
            }
            let out = &mut local[py * lw + px];
            for ch in 0..3 {
                out[ch] = colour[ch] * cov;
            }
            out[3] = cov;
        }
    }

    finish_glyph_buffer(
        &mut local,
        lw,
        lh,
        pad,
        center,
        icon_size,
        glyph_scale,
        blur_px,
        glow_alpha,
        scale,
        layer,
        width,
    );
}

#[allow(clippy::too_many_arguments)]
fn finish_glyph_buffer(
    local: &mut Vec<[f32; 4]>,
    lw: usize,
    lh: usize,
    pad: f32,
    center: [f32; 2],
    icon_size: f32,
    glyph_scale: f32,
    blur_px: f32,
    glow_alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    if blur_px > 0.05 {
        gaussian_blur(local, lw, lh, blur_px * scale);
    }

    if glow_alpha > 0.01 {
        let mut glow = vec![[0.0f32; 4]; lw * lh];
        for (dst, src) in glow.iter_mut().zip(local.iter()) {
            let a = src[3] * glow_alpha;
            *dst = [a, a, a, a];
        }
        // `drop-shadow(0 0 5px rgb(255 255 255 / 0.35))` -> CSS 5 px blur ≈ sigma 2.5 px.
        gaussian_blur(&mut glow, lw, lh, 2.5 * scale);
        for (g_px, s_px) in glow.iter_mut().zip(local.iter()) {
            let inv = 1.0 - s_px[3];
            *g_px = [
                s_px[0] + g_px[0] * inv,
                s_px[1] + g_px[1] * inv,
                s_px[2] + g_px[2] * inv,
                s_px[3] + g_px[3] * inv,
            ];
        }
        *local = glow;
    }

    let ix = center[0] - icon_size / 2.0;
    let iy = center[1] - icon_size / 2.0;
    if (glyph_scale - 1.0).abs() > 1e-3 {
        blit_transformed(
            local,
            lw,
            lh,
            pad,
            [ix, iy, icon_size, icon_size],
            [0.0, 0.0],
            [glyph_scale, glyph_scale],
            scale,
            layer,
            width,
        );
    } else {
        let dst_h = layer.len() / width.max(1);
        let ox = ((ix - pad) * scale).round() as i32;
        let oy = ((iy - pad) * scale).round() as i32;
        blend_buffer(local, lw, lh, ox, oy, layer, width, dst_h);
    }
}

fn paint_pill_alpha(
    rect: [f32; 4],
    radius: f32,
    colour: Rgb,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [x, y, w, h] = rect;
    let r = radius.min(w / 2.0).min(h / 2.0);
    let height = layer.len() / width.max(1);
    let x0 = (x * scale).floor().max(0.0) as usize;
    let y0 = (y * scale).floor().max(0.0) as usize;
    let x1 = (((x + w) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + h) * scale).ceil().max(0.0) as usize).min(height);
    let cx = x + w / 2.0;
    let cy = y + h / 2.0;
    let in_x = w / 2.0 - r;
    let in_y = h / 2.0 - r;
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        let qy = (ly - cy).abs() - in_y;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let qx = (lx - cx).abs() - in_x;
            let d = (crate::paint::corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r)
                * scale;
            let a = (0.5 - d).clamp(0.0, 1.0) * alpha;
            if a <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let inv = 1.0 - a;
            for c in 0..3 {
                p[c] = colour[c] * a + p[c] * inv;
            }
            p[3] = a + p[3] * inv;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_ellipse(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    colour: Rgb,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let height = layer.len() / width.max(1);
    let x0 = ((cx - rx - 1.0) * scale).floor().max(0.0) as usize;
    let y0 = ((cy - ry - 1.0) * scale).floor().max(0.0) as usize;
    let x1 = (((cx + rx + 1.0) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((cy + ry + 1.0) * scale).ceil().max(0.0) as usize).min(height);
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let d = ellipse_sd(lx - cx, ly - cy, rx, ry) * scale;
            let a = (0.5 - d).clamp(0.0, 1.0) * alpha;
            if a <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let inv = 1.0 - a;
            for c in 0..3 {
                p[c] = colour[c] * a + p[c] * inv;
            }
            p[3] = a + p[3] * inv;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_disc_shadow(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    // `shadow-[0_1px_2px_rgb(0_0_0/0.14),0_3px_8px_rgb(0_0_0/0.12)]`
    const LAYERS: [(f32, f32, f32); 2] = [(1.0, 2.0, 0.14), (3.0, 8.0, 0.12)];
    let height = layer.len() / width.max(1);
    let reach = 12.0;
    let x0 = ((cx - rx - reach) * scale).floor().max(0.0) as usize;
    let y0 = ((cy - ry - reach) * scale).floor().max(0.0) as usize;
    let x1 = (((cx + rx + reach) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((cy + ry + reach) * scale).ceil().max(0.0) as usize).min(height);
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let mut a = 0.0f32;
            for (dy, blur, op) in LAYERS {
                let sd = ellipse_sd(lx - cx, ly - (cy + dy), rx, ry);
                let sigma = blur * 0.5;
                let fall = if sd <= 0.0 {
                    1.0
                } else {
                    (-0.5 * (sd / sigma).powi(2)).exp()
                };
                a += op * fall * alpha;
            }
            let a = a.min(1.0);
            if a <= 0.001 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let inv = 1.0 - a;
            for ch in p.iter_mut().take(3) {
                *ch *= inv;
            }
            p[3] = a + p[3] * inv;
        }
    }
}

/// The bed at rest: a plain capsule over `track` (`base_a`, `rgb_p` premultiplied).
pub(crate) fn flat_bed(
    track: [f32; 4],
    base_a: f32,
    rgb_p: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [track_left, ry, track_width, h] = track;
    let height = layer.len() / width.max(1);
    let r = (h / 2.0).min(track_width / 2.0);
    let x0 = (track_left * scale).floor().max(0.0) as usize;
    let y0 = (ry * scale).floor().max(0.0) as usize;
    let x1 = (((track_left + track_width) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((ry + h) * scale).ceil().max(0.0) as usize).min(height);
    let cx = track_left + track_width / 2.0;
    let cy = ry + h / 2.0;
    let in_x = track_width / 2.0 - r;
    let in_y = h / 2.0 - r;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let qxs: Vec<f32> = (x0..x1)
        .map(|px| ((px as f32 + 0.5) / scale - cx).abs() - in_x)
        .collect();
    let mid = crate::paint::least(&qxs);
    let blend = |cov: f32, p: &mut [f32; 4]| {
        let a = base_a * cov;
        let inv = 1.0 - a;
        for ch in p.iter_mut().take(3) {
            *ch = rgb_p * cov + *ch * inv;
        }
        p[3] = a + p[3] * inv;
    };
    crate::par::rows(
        &mut layer[y0 * width..y1 * width],
        width,
        24,
        |first, band| {
            for (i, line) in band.chunks_exact_mut(width).enumerate() {
                let py = y0 + first + i;
                let ly = (py as f32 + 0.5) / scale;
                let qy = (ly - cy).abs() - in_y;
                let row = &mut line[x0..x1];
                let (i0, i1) = crate::paint::inner_run(&qxs, mid, qy);
                let edge = |qx: f32, p: &mut [f32; 4]| {
                    let d = (crate::paint::corner_len(qx.max(0.0), qy.max(0.0))
                        + qx.max(qy).min(0.0)
                        - r)
                        * scale;
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        blend(cov, p);
                    }
                };
                for (p, &qx) in row[..i0].iter_mut().zip(&qxs[..i0]) {
                    edge(qx, p);
                }
                for (p, &qx) in row[i1..].iter_mut().zip(&qxs[i1..]) {
                    edge(qx, p);
                }
                let d = (crate::paint::corner_len(0.0, qy.max(0.0)) + qy.min(0.0) - r) * scale;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let (a, rgb) = (base_a * cov, rgb_p * cov);
                    let inv = 1.0 - a;
                    for p in &mut row[i0..i1] {
                        *p = [
                            rgb + p[0] * inv,
                            rgb + p[1] * inv,
                            rgb + p[2] * inv,
                            a + p[3] * inv,
                        ];
                    }
                }
            }
        },
    );
}

impl Ui {
    /// Plain-mode fallback for [`Item::SlideToConfirm`]: draws the flat white thumb disc, soft
    /// drop shadow, success colour disc, and thumb icon directly onto the main `layer`.
    pub fn paint_slide_plain(
        &mut self,
        items: &[Item],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        for item in items {
            if let Item::SlideToConfirm { id, rect, dark, .. } = item
                && let Some(st) = self.slides.get(id)
            {
                st.paint_plain_thumb(*rect, *dark, scale, layer, width);
                st.paint_front(&mut self.icons, *rect, *dark, scale, layer, width);
            }
        }
    }
}
