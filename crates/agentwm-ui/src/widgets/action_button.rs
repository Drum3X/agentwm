//! `GlassActionButton` state, layout, animations, analytic icons, and painting, ported 1:1 from
//! `src/components/liquid-glass/glass-action-button.tsx` and `glass-layer.tsx` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT.

use crate::ts;
pub(crate) use agentwm_gfx::liquid::tokens::cubic_bezier;
use agentwm_gfx::liquid::{ActionButton, Button, DropletMode, Pointer};
use agentwm_text::{Fonts, Run, Style};

use crate::{
    Colour, Icon, Icons, Item, Material, Node, Rgb, Size, Ui, blit_transformed, point_in,
    text_style,
};

const MERGED_SHIFT: f32 = 3.0;
const TWEEN_SECS: f32 = 0.3;
const LETTER_DURATION: f32 = 0.25;
const LETTER_GAP: f32 = 0.01;
const SWAP_DURATION: f32 = 0.25;
const CHECK_DELAY: f32 = 0.12;
const CHECK_DURATION: f32 = 0.42;
const CHECK_DASH: f32 = 25.0;
const SUCCESS_WAIT: f32 = 0.6;
const SPIN_PERIOD: f32 = 0.8;
const LABEL_PAD: f32 = 16.0;
const LABEL_MASK_EDGE: f32 = 8.0;
const FOCUS_RING_COLOUR: Rgb = [0x32 as f32 / 255.0, 0x91 as f32 / 255.0, 1.0];

/// Async lifecycle state of a [`Node::ActionButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActionState {
    #[default]
    Idle,
    Pending,
    Success,
}

/// How an activated [`Node::ActionButton`] resolves.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ActionWork {
    /// Caller resolves via [`crate::Ui::complete_action`] or [`crate::Ui::fail_action`].
    #[default]
    Manual,
    /// Automatically succeeds after `f32` seconds (used by timed demos).
    SucceedAfter(f32),
    /// Automatically fails after `f32` seconds (used by timed demos).
    FailAfter(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ActionMetrics {
    pub h: f32,
    pub pl: f32,
    pub font: f32,
    pub drop: f32,
    pub icon: f32,
    pub apart: f32,
    pub merged: f32,
    pub spacer: f32,
}

pub(crate) fn action_metrics(size: Size) -> ActionMetrics {
    match size {
        Size::Small => ActionMetrics {
            h: 32.0,
            pl: 16.0,
            font: ts::CALLOUT.size,
            drop: 32.0,
            icon: 14.0,
            apart: 52.0,
            merged: 30.0,
            spacer: 22.0,
        },
        Size::Medium => ActionMetrics {
            h: 40.0,
            pl: 20.0,
            font: ts::BODY.size,
            drop: 40.0,
            icon: 16.0,
            apart: 65.0,
            merged: 36.0,
            spacer: 29.0,
        },
        Size::Large => ActionMetrics {
            h: 48.0,
            pl: 24.0,
            font: ts::TITLE3.size,
            drop: 48.0,
            icon: 18.0,
            apart: 78.0,
            merged: 42.0,
            spacer: 36.0,
        },
        Size::ExtraLarge => ActionMetrics {
            h: 64.0,
            pl: 32.0,
            font: ts::TITLE2.size,
            drop: 64.0,
            icon: 24.0,
            apart: 104.0,
            merged: 54.0,
            spacer: 50.0,
        },
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ActionButtonSpec {
    pub label: String,
    pub pending_label: Option<String>,
    pub success_label: Option<String>,
    pub error_label: Option<String>,
    pub icon: Option<Icon>,
    pub size: Size,
    pub material: Material,
    pub text: Colour,
    pub reset_after: Option<f32>,
    pub disabled: bool,
    pub work: ActionWork,
}

/// Convenience constructor for the kit's `GlassActionButton`.
#[allow(clippy::too_many_arguments)]
pub fn action_button(
    id: u32,
    label: &str,
    pending_label: Option<&str>,
    success_label: Option<&str>,
    error_label: Option<&str>,
    icon: Option<Icon>,
    size: Size,
    material: Material,
    text: Colour,
    reset_after: Option<f32>,
    disabled: bool,
    work: ActionWork,
) -> Node {
    Node::ActionButton {
        id,
        label: label.into(),
        pending_label: pending_label.map(Into::into),
        success_label: success_label.map(Into::into),
        error_label: error_label.map(Into::into),
        icon,
        size,
        material,
        text,
        reset_after,
        disabled,
        work,
    }
}

/// Plain reset trigger ("Start over" in `glass-action-button-basic.tsx`) that resets `target`.
pub fn action_reset(id: u32, target: u32, label: &str) -> Node {
    Node::ActionReset {
        id,
        target,
        label: label.into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CssTween {
    from: f32,
    to: f32,
    elapsed: f32,
    duration: f32,
}

impl CssTween {
    fn at(v: f32) -> Self {
        Self {
            from: v,
            to: v,
            elapsed: TWEEN_SECS,
            duration: TWEEN_SECS,
        }
    }

    fn set_target(&mut self, target: f32) {
        if (self.to - target).abs() > 1e-4 {
            self.from = self.value();
            self.to = target;
            self.elapsed = 0.0;
        }
    }

    fn step(&mut self, dt: f32) -> bool {
        if self.elapsed < self.duration {
            self.elapsed = (self.elapsed + dt).min(self.duration);
            true
        } else {
            false
        }
    }

    fn value(&self) -> f32 {
        if self.elapsed >= self.duration {
            self.to
        } else {
            let p = cubic_bezier(0.2, 0.8, 0.2, 1.0, self.elapsed / self.duration);
            self.from + (self.to - self.from) * p
        }
    }
}

pub(crate) struct ActionButtonState {
    pub motion: ActionButton,
    pub state: ActionState,
    pub failed: bool,
    pub touched: bool,
    pub run_id: u64,
    pub reset_timer: Option<f32>,
    pub action_timer: Option<f32>,
    pub state_elapsed: f32,
    pub spin_elapsed: f32,
    pub pressed: bool,
    pub keyboard_focused: bool,
    label_width: CssTween,
    spacer_width: CssTween,
    icon_shift: CssTween,
    last_rect: [f32; 4],
    spec: ActionButtonSpec,
}

impl ActionButtonState {
    pub fn new(fonts: &mut Fonts, spec: ActionButtonSpec) -> Self {
        let m = action_metrics(spec.size);
        let init_w = fonts.shape(&spec.label, &Style::new(m.font, 600)).width;
        Self {
            motion: ActionButton::new(DropletMode::Apart),
            state: ActionState::Idle,
            failed: false,
            touched: false,
            run_id: 0,
            reset_timer: None,
            action_timer: None,
            state_elapsed: 0.0,
            spin_elapsed: 0.0,
            pressed: false,
            keyboard_focused: false,
            label_width: CssTween::at(init_w),
            spacer_width: CssTween::at(m.spacer),
            icon_shift: CssTween::at(0.0),
            last_rect: [0.0, 0.0, m.pl + init_w + m.apart, m.h],
            spec,
        }
    }

    pub fn droplet_mode(&self) -> DropletMode {
        match self.state {
            ActionState::Idle => DropletMode::Apart,
            ActionState::Pending | ActionState::Success => DropletMode::Merged,
        }
    }

    pub fn current_size(&self) -> [f32; 2] {
        let m = action_metrics(self.spec.size);
        [
            m.pl + self.label_width.value() + self.spacer_width.value() + m.merged,
            m.h,
        ]
    }

    pub fn displayed_label<'a>(&self, spec: &'a ActionButtonSpec) -> &'a str {
        match self.state {
            ActionState::Pending => spec.pending_label.as_deref().unwrap_or(&spec.label),
            ActionState::Success => spec.success_label.as_deref().unwrap_or(&spec.label),
            ActionState::Idle if self.failed => spec.error_label.as_deref().unwrap_or(&spec.label),
            ActionState::Idle => &spec.label,
        }
    }

    pub fn pulse_hold(spec: &ActionButtonSpec) -> f32 {
        let s_label = spec.success_label.as_deref().unwrap_or(&spec.label);
        let char_count = s_label.chars().count();
        (LETTER_DURATION + LETTER_GAP * char_count.saturating_sub(1) as f32).max(0.54)
            + SUCCESS_WAIT
    }

    fn entrance_end(&self, spec: &ActionButtonSpec) -> f32 {
        let char_count = self.displayed_label(spec).chars().count();
        let letters = LETTER_DURATION + LETTER_GAP * char_count.saturating_sub(1) as f32;
        let check = if self.state == ActionState::Success {
            CHECK_DELAY + CHECK_DURATION
        } else {
            0.0
        };
        letters.max(SWAP_DURATION).max(check)
    }

    pub fn sync_spec(&mut self, fonts: &mut Fonts, spec: ActionButtonSpec) {
        self.spec = spec;
        let m = action_metrics(self.spec.size);
        let label = self.displayed_label(&self.spec).to_string();
        let target_w = fonts.shape(&label, &Style::new(m.font, 600)).width;
        let target_spacer = if self.state == ActionState::Idle {
            m.spacer
        } else {
            0.0
        };
        let target_shift = if self.state == ActionState::Idle {
            0.0
        } else {
            -MERGED_SHIFT
        };
        self.label_width.set_target(target_w);
        self.spacer_width.set_target(target_spacer);
        self.icon_shift.set_target(target_shift);
    }

    pub fn activate(&mut self, fonts: &mut Fonts) -> bool {
        if self.state != ActionState::Idle || self.spec.disabled {
            return false;
        }
        self.touched = true;
        self.failed = false;
        self.state = ActionState::Pending;
        self.run_id += 1;
        self.state_elapsed = 0.0;
        self.spin_elapsed = 0.0;
        self.reset_timer = None;
        self.action_timer = match self.spec.work {
            ActionWork::SucceedAfter(d) | ActionWork::FailAfter(d) => Some(d.max(0.0)),
            ActionWork::Manual => None,
        };
        self.motion.set_droplet_mode(DropletMode::Merged);
        let spec = self.spec.clone();
        self.sync_spec(fonts, spec);
        true
    }

    pub fn succeed(&mut self, fonts: &mut Fonts, run_id: u64) -> bool {
        if self.state != ActionState::Pending || self.run_id != run_id {
            return false;
        }
        self.state = ActionState::Success;
        self.state_elapsed = 0.0;
        self.action_timer = None;
        self.reset_timer = self.spec.reset_after.filter(|&r| r > 0.0);
        let hold = Self::pulse_hold(&self.spec);
        self.motion.pulse(hold, self.last_rect);
        let spec = self.spec.clone();
        self.sync_spec(fonts, spec);
        true
    }

    pub fn fail(&mut self, fonts: &mut Fonts, run_id: u64) -> bool {
        if self.state != ActionState::Pending || self.run_id != run_id {
            return false;
        }
        self.state = ActionState::Idle;
        self.failed = true;
        self.state_elapsed = 0.0;
        self.action_timer = None;
        self.reset_timer = None;
        self.motion.set_droplet_mode(DropletMode::Apart);
        let spec = self.spec.clone();
        self.sync_spec(fonts, spec);
        true
    }

    pub fn reset(&mut self, fonts: &mut Fonts) -> bool {
        self.run_id += 1;
        let changed = self.state != ActionState::Idle || self.failed;
        self.state = ActionState::Idle;
        self.failed = false;
        self.action_timer = None;
        self.reset_timer = None;
        if changed {
            self.state_elapsed = 0.0;
        }
        self.motion.set_droplet_mode(DropletMode::Apart);
        let spec = self.spec.clone();
        self.sync_spec(fonts, spec);
        changed
    }

    fn timeout_reset(&mut self, fonts: &mut Fonts) {
        self.state = ActionState::Idle;
        self.state_elapsed = 0.0;
        self.reset_timer = None;
        self.motion.set_droplet_mode(DropletMode::Apart);
        let spec = self.spec.clone();
        self.sync_spec(fonts, spec);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        fonts: &mut Fonts,
        rect: [f32; 4],
        spec: &ActionButtonSpec,
        pointer: Pointer,
        was_down: bool,
        dt: f32,
    ) -> (bool, bool) {
        self.last_rect = rect;
        self.spec = spec.clone();
        let began = pointer.down && !was_down;
        let over_now = !spec.disabled
            && self.state == ActionState::Idle
            && pointer
                .at
                .is_some_and(|at| Button::over(rect, rect[3] / 2.0, at));

        let mut moving = self.motion.step(
            rect,
            rect[3] / 2.0,
            pointer,
            self.droplet_mode(),
            self.state != ActionState::Idle,
            spec.disabled,
            dt,
        );

        let mut clicked_focus = false;
        if spec.disabled || self.state != ActionState::Idle {
            self.pressed = false;
        } else {
            if began && over_now {
                self.pressed = true;
                clicked_focus = true;
                self.keyboard_focused = false;
            }
            if !pointer.down && self.pressed {
                self.pressed = false;
                if over_now && self.activate(fonts) {
                    moving = true;
                }
            }
        }

        if self.state == ActionState::Pending {
            self.spin_elapsed += dt;
            if let Some(t) = self.action_timer.as_mut() {
                *t -= dt;
                if *t <= 0.0 {
                    let id = self.run_id;
                    match spec.work {
                        ActionWork::SucceedAfter(_) => {
                            moving |= self.succeed(fonts, id);
                        }
                        ActionWork::FailAfter(_) => {
                            moving |= self.fail(fonts, id);
                        }
                        ActionWork::Manual => {}
                    }
                }
            }
        } else if self.state == ActionState::Success
            && let Some(t) = self.reset_timer.as_mut()
        {
            *t -= dt;
            if *t <= 0.0 {
                self.timeout_reset(fonts);
                moving = true;
            }
        }

        if self.touched {
            self.state_elapsed += dt;
        }

        let spec_now = self.spec.clone();
        self.sync_spec(fonts, spec_now);
        moving |= self.label_width.step(dt);
        moving |= self.spacer_width.step(dt);
        moving |= self.icon_shift.step(dt);

        let animating = self.state == ActionState::Pending
            || self.reset_timer.is_some()
            || (self.touched && self.state_elapsed < self.entrance_end(spec));
        (moving || animating, clicked_focus)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        fonts: &mut Fonts,
        icons: &mut Icons,
        rect: [f32; 4],
        text_colour: Rgb,
        dark: f32,
        focused: bool,
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let m = action_metrics(self.spec.size);
        let [bx, by, bw, bh] = rect;
        let opacity = if self.spec.disabled { 0.4 } else { 1.0 };

        let label_text = self.displayed_label(&self.spec);
        let style = Style::new(m.font, 600);
        let run = fonts.shape(label_text, &style);
        let text_h = run.height().max(m.font);
        let cur_label_w = self.label_width.value();
        let cur_icon_shift = self.icon_shift.value();
        let bend = self.motion.bend_scale(rect);
        let bending = (bend[0] - 1.0).abs() > 1e-4 || (bend[1] - 1.0).abs() > 1e-4;
        let ([ox, oy], [sx, sy]) = self.motion.transform(rect);
        let host_moving = ox.abs() > 0.01
            || oy.abs() > 0.01
            || (sx - 1.0).abs() > 1e-4
            || (sy - 1.0).abs() > 1e-4;

        let paint_inner = |fonts: &mut Fonts,
                           icons: &mut Icons,
                           origin_x: f32,
                           origin_y: f32,
                           dst: &mut [[f32; 4]],
                           dst_w: usize| {
            if focused && self.keyboard_focused {
                paint_focus_ring([origin_x, origin_y, bw, bh], scale, dst, dst_w);
            }
            let label_x = origin_x + m.pl;
            let label_y = origin_y + (bh - text_h) / 2.0;
            paint_action_label(
                fonts,
                &run,
                label_x,
                label_y,
                cur_label_w,
                text_h,
                text_colour,
                opacity,
                self.touched,
                self.state_elapsed,
                bend,
                bending,
                scale,
                dst,
                dst_w,
            );

            let icon_cx = origin_x + bw - m.drop / 2.0 + cur_icon_shift;
            let icon_cy = origin_y + bh / 2.0;
            paint_action_icon(
                icons,
                self.state,
                self.spec.icon,
                [icon_cx, icon_cy],
                m.icon,
                text_colour,
                opacity,
                self.touched,
                self.state_elapsed,
                self.spin_elapsed,
                bend,
                bending,
                scale,
                dst,
                dst_w,
            );
        };

        let _ = dark;
        if host_moving {
            let pad = LABEL_PAD;
            let lw = ((bw + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let lh = ((bh + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let mut local = vec![[0.0f32; 4]; lw * lh];
            paint_inner(fonts, icons, pad, pad, &mut local, lw);
            blit_transformed(
                &local,
                lw,
                lh,
                pad,
                rect,
                [ox, oy],
                [sx, sy],
                scale,
                layer,
                width,
            );
        } else {
            paint_inner(fonts, icons, bx, by, layer, width);
        }
    }
}

pub(crate) struct ActionResetState {
    pub hovered: bool,
    pub pressed: bool,
}

impl ActionResetState {
    pub fn new() -> Self {
        Self {
            hovered: false,
            pressed: false,
        }
    }

    pub fn step(&mut self, rect: [f32; 4], pointer: Pointer, was_down: bool) -> (bool, bool) {
        let began = pointer.down && !was_down;
        let over = point_in(pointer.at, rect);
        let prev_hov = self.hovered;
        self.hovered = over && (!pointer.down || self.pressed);
        let mut triggered = false;
        if began && over {
            self.pressed = true;
        } else if !pointer.down && self.pressed {
            self.pressed = false;
            if over {
                triggered = true;
            }
        }
        (self.hovered != prev_hov || triggered, triggered)
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_action_label(
    fonts: &mut Fonts,
    run: &Run,
    label_x: f32,
    label_y: f32,
    cur_label_w: f32,
    text_h: f32,
    colour: Rgb,
    opacity: f32,
    touched: bool,
    state_elapsed: f32,
    bend: [f32; 2],
    bending: bool,
    scale: f32,
    dst: &mut [[f32; 4]],
    dst_w: usize,
) {
    let char_count = run.text.chars().count();
    let all_settled = !touched
        || state_elapsed >= LETTER_DURATION + LETTER_GAP * char_count.saturating_sub(1) as f32;
    if all_settled && (cur_label_w - run.width).abs() < 0.25 && !bending {
        fonts.paint(
            run,
            label_x,
            label_y + run.ascent,
            scale,
            colour,
            opacity,
            dst,
            dst_w,
        );
        return;
    }

    // 16 px padded box around `(cur_label_w, text_h)` with 8 px edge fade (`LABEL_MASK`).
    let box_w = (cur_label_w + 2.0 * LABEL_PAD).max(2.0 * LABEL_PAD);
    let box_h = text_h + 2.0 * LABEL_PAD;
    let bw = (box_w * scale).ceil().max(1.0) as usize;
    let bh = (box_h * scale).ceil().max(1.0) as usize;
    let mut box_buf = vec![[0.0f32; 4]; bw * bh];

    if all_settled {
        fonts.paint(
            run,
            LABEL_PAD,
            LABEL_PAD + run.ascent,
            scale,
            colour,
            opacity,
            &mut box_buf,
            bw,
        );
    } else {
        let g_count = run.glyphs.len().max(1);
        for (gi, &g) in run.glyphs.iter().enumerate() {
            let ci = if run.glyphs.len() == char_count {
                gi
            } else {
                (gi * char_count) / g_count
            };
            let delay = ci as f32 * LETTER_GAP;
            let raw_u = ((state_elapsed - delay) / LETTER_DURATION).clamp(0.0, 1.0);
            if raw_u <= 0.0 {
                continue;
            }
            let u = cubic_bezier(0.23, 1.0, 0.32, 1.0, raw_u);
            let alpha = u * opacity;
            if alpha <= 0.002 {
                continue;
            }
            let lit_col = [colour[0] * u, colour[1] * u, colour[2] * u];
            let blur_px = 10.0 * (1.0 - u);
            if blur_px <= 0.1 {
                let single = Run {
                    text: String::new(),
                    glyphs: vec![g],
                    width: run.width,
                    ascent: run.ascent,
                    descent: run.descent,
                    size: run.size,
                };
                fonts.paint(
                    &single,
                    LABEL_PAD,
                    LABEL_PAD + run.ascent,
                    scale,
                    lit_col,
                    alpha,
                    &mut box_buf,
                    bw,
                );
            } else {
                let gx_floor = g.x.floor();
                let frac_x = g.x - gx_floor;
                let g_pad = (3.0 * blur_px).ceil().max(16.0);
                let cell_w = ((run.size * 1.4 + 2.0 * g_pad) * scale).ceil() as usize;
                let cell_h = ((text_h + 2.0 * g_pad) * scale).ceil() as usize;
                let mut gbuf = vec![[0.0f32; 4]; cell_w * cell_h];
                let mut shifted = g;
                shifted.x = frac_x;
                let single = Run {
                    text: String::new(),
                    glyphs: vec![shifted],
                    width: run.size,
                    ascent: run.ascent,
                    descent: run.descent,
                    size: run.size,
                };
                fonts.paint(
                    &single,
                    g_pad,
                    g_pad + run.ascent,
                    scale,
                    lit_col,
                    alpha,
                    &mut gbuf,
                    cell_w,
                );
                gaussian_blur(&mut gbuf, cell_w, cell_h, blur_px * scale);
                let ox = ((LABEL_PAD + gx_floor - g_pad) * scale).round() as i32;
                let oy = ((LABEL_PAD - g_pad) * scale).round() as i32;
                blend_buffer(&gbuf, cell_w, cell_h, ox, oy, &mut box_buf, bw, bh);
            }
        }
    }

    // Apply `LABEL_MASK`: 8 px linear edge fade on all 4 edges (`maskComposite: intersect`).
    for py in 0..bh {
        let ly = (py as f32 + 0.5) / scale;
        let my = (ly / LABEL_MASK_EDGE).clamp(0.0, 1.0)
            * ((box_h - ly) / LABEL_MASK_EDGE).clamp(0.0, 1.0);
        for px in 0..bw {
            let lx = (px as f32 + 0.5) / scale;
            let mx = (lx / LABEL_MASK_EDGE).clamp(0.0, 1.0)
                * ((box_w - lx) / LABEL_MASK_EDGE).clamp(0.0, 1.0);
            let m = mx * my;
            if m < 1.0 {
                let p = &mut box_buf[py * bw + px];
                for c in p.iter_mut() {
                    *c *= m;
                }
            }
        }
    }

    if bending {
        let label_rect = [label_x, label_y, cur_label_w, text_h];
        blit_transformed(
            &box_buf,
            bw,
            bh,
            LABEL_PAD,
            label_rect,
            [0.0, 0.0],
            bend,
            scale,
            dst,
            dst_w,
        );
    } else {
        let dst_h = dst.len() / dst_w.max(1);
        let ox = ((label_x - LABEL_PAD) * scale).round() as i32;
        let oy = ((label_y - LABEL_PAD) * scale).round() as i32;
        blend_buffer(&box_buf, bw, bh, ox, oy, dst, dst_w, dst_h);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_action_icon(
    icons: &mut Icons,
    state: ActionState,
    custom_icon: Option<Icon>,
    center: [f32; 2],
    icon_size: f32,
    colour: Rgb,
    opacity: f32,
    touched: bool,
    state_elapsed: f32,
    spin_elapsed: f32,
    bend: [f32; 2],
    bending: bool,
    scale: f32,
    dst: &mut [[f32; 4]],
    dst_w: usize,
) {
    let swap_u = if touched && state_elapsed < SWAP_DURATION {
        cubic_bezier(
            0.23,
            1.0,
            0.32,
            1.0,
            (state_elapsed / SWAP_DURATION).clamp(0.0, 1.0),
        )
    } else {
        1.0
    };
    let alpha = swap_u * opacity;
    if alpha <= 0.002 {
        return;
    }
    let dy = 4.0 * (1.0 - swap_u);
    let blur_px = 3.0 * (1.0 - swap_u);
    let ix = center[0] - icon_size / 2.0;
    let iy = center[1] - icon_size / 2.0 + dy;

    let draw_into =
        |icons: &mut Icons, x: f32, y: f32, op: f32, buf: &mut [[f32; 4]], w: usize| match state {
            ActionState::Idle => {
                if let Some(ic) = custom_icon {
                    icons.paint_alpha(ic, x, y, icon_size, colour, op, false, scale, buf, w);
                } else {
                    paint_arrow(x, y, icon_size, colour, op, scale, buf, w);
                }
            }
            ActionState::Pending => {
                let angle = 2.0 * std::f32::consts::PI * (spin_elapsed / SPIN_PERIOD);
                paint_spinner(x, y, icon_size, angle, colour, op, scale, buf, w);
            }
            ActionState::Success => {
                let progress = if !touched {
                    1.0
                } else if state_elapsed <= CHECK_DELAY {
                    0.0
                } else {
                    cubic_bezier(
                        0.65,
                        0.0,
                        0.35,
                        1.0,
                        ((state_elapsed - CHECK_DELAY) / CHECK_DURATION).clamp(0.0, 1.0),
                    )
                };
                paint_check(x, y, icon_size, progress, colour, op, scale, buf, w);
            }
        };

    if blur_px <= 0.05 && !bending {
        draw_into(icons, ix, iy, alpha, dst, dst_w);
        return;
    }

    let pad = 10.0;
    let lw = ((icon_size + 2.0 * pad) * scale).ceil().max(1.0) as usize;
    let lh = lw;
    let mut local = vec![[0.0f32; 4]; lw * lh];
    draw_into(icons, pad, pad, alpha, &mut local, lw);
    if blur_px > 0.05 {
        gaussian_blur(&mut local, lw, lh, blur_px * scale);
    }
    if bending {
        let icon_rect = [ix, iy, icon_size, icon_size];
        blit_transformed(
            &local,
            lw,
            lh,
            pad,
            icon_rect,
            [0.0, 0.0],
            bend,
            scale,
            dst,
            dst_w,
        );
    } else {
        let dst_h = dst.len() / dst_w.max(1);
        let ox = ((ix - pad) * scale).round() as i32;
        let oy = ((iy - pad) * scale).round() as i32;
        blend_buffer(&local, lw, lh, ox, oy, dst, dst_w, dst_h);
    }
}

pub(crate) fn seg_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let vx = b[0] - a[0];
    let vy = b[1] - a[1];
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 1e-6 {
        (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - (a[0] + vx * t)).hypot(p[1] - (a[1] + vy * t))
}

#[allow(clippy::too_many_arguments)]
fn paint_arrow(
    x: f32,
    y: f32,
    size: f32,
    colour: Rgb,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let height = layer.len() / width.max(1);
    let k = size / 24.0;
    let pt = |vx: f32, vy: f32| [x + vx * k, y + vy * k];
    let a0 = pt(4.0, 12.0);
    let a1 = pt(18.0, 12.0);
    let h0 = pt(11.0, 5.0);
    let h2 = pt(11.0, 19.0);
    let half_w = 1.0 * k; // strokeWidth = 2

    let x0 = ((x - 1.0) * scale).floor().max(0.0) as usize;
    let y0 = ((y - 1.0) * scale).floor().max(0.0) as usize;
    let x1 = (((x + size + 1.0) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + size + 1.0) * scale).ceil().max(0.0) as usize).min(height);
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let p = [lx, ly];
            let d = (seg_dist(p, a0, a1)
                .min(seg_dist(p, h0, a1))
                .min(seg_dist(p, a1, h2))
                - half_w)
                * scale;
            let cov = (0.5 - d).clamp(0.0, 1.0) * alpha;
            if cov <= 0.0 {
                continue;
            }
            let out = &mut layer[py * width + px];
            let inv = 1.0 - cov;
            for c in 0..3 {
                out[c] = colour[c] * cov + out[c] * inv;
            }
            out[3] = cov + out[3] * inv;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_spinner(
    x: f32,
    y: f32,
    size: f32,
    angle: f32,
    colour: Rgb,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let height = layer.len() / width.max(1);
    let k = size / 24.0;
    let cx = x + 12.0 * k;
    let cy = y + 12.0 * k;
    let r = 9.0 * k;
    let half_w = 1.25 * k; // strokeWidth = 2.5
    // `M21 12a9 9 0 1 1-6.22-8.56`: clockwise arc from 0 to (2π - atan2(8.56, 2.78)).
    let span = std::f32::consts::TAU - 8.56f32.atan2(2.78);
    let start = angle.rem_euclid(std::f32::consts::TAU);
    let (s_sin, s_cos) = start.sin_cos();
    let (e_sin, e_cos) = (start + span).sin_cos();
    let p_start = [cx + r * s_cos, cy + r * s_sin];
    let p_end = [cx + r * e_cos, cy + r * e_sin];

    let x0 = ((x - 1.0) * scale).floor().max(0.0) as usize;
    let y0 = ((y - 1.0) * scale).floor().max(0.0) as usize;
    let x1 = (((x + size + 1.0) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + size + 1.0) * scale).ceil().max(0.0) as usize).min(height);
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let dx = lx - cx;
            let dy = ly - cy;
            let theta = (dy.atan2(dx) - start).rem_euclid(std::f32::consts::TAU);
            let dist = if theta <= span {
                (dx.hypot(dy) - r).abs()
            } else {
                (lx - p_start[0])
                    .hypot(ly - p_start[1])
                    .min((lx - p_end[0]).hypot(ly - p_end[1]))
            };
            let cov = (0.5 - (dist - half_w) * scale).clamp(0.0, 1.0) * alpha;
            if cov <= 0.0 {
                continue;
            }
            let out = &mut layer[py * width + px];
            let inv = 1.0 - cov;
            for c in 0..3 {
                out[c] = colour[c] * cov + out[c] * inv;
            }
            out[3] = cov + out[3] * inv;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_check(
    x: f32,
    y: f32,
    size: f32,
    progress: f32,
    colour: Rgb,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let drawn = (CHECK_DASH * progress.clamp(0.0, 1.0)).min(24.710_26);
    if drawn <= 0.01 {
        return;
    }
    let height = layer.len() / width.max(1);
    let k = size / 24.0;
    let a = [x + 4.5 * k, y + 12.75 * k];
    let b = [x + 10.5 * k, y + 18.75 * k];
    let c = [x + 19.5 * k, y + 5.25 * k];
    let len_ab = 6.0f32.hypot(6.0);
    let len_bc = 9.0f32.hypot(13.5);
    let half_w = 1.25 * k; // strokeWidth = 2.5

    let (mid_end, second_seg) = if drawn <= len_ab {
        let t = drawn / len_ab;
        ([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], None)
    } else {
        let t = ((drawn - len_ab) / len_bc).clamp(0.0, 1.0);
        (
            b,
            Some([b[0] + (c[0] - b[0]) * t, b[1] + (c[1] - b[1]) * t]),
        )
    };

    let x0 = ((x - 1.0) * scale).floor().max(0.0) as usize;
    let y0 = ((y - 1.0) * scale).floor().max(0.0) as usize;
    let x1 = (((x + size + 1.0) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + size + 1.0) * scale).ceil().max(0.0) as usize).min(height);
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let p = [lx, ly];
            let mut dist = seg_dist(p, a, mid_end);
            if let Some(c_end) = second_seg {
                dist = dist.min(seg_dist(p, b, c_end));
            }
            let cov = (0.5 - (dist - half_w) * scale).clamp(0.0, 1.0) * alpha;
            if cov <= 0.0 {
                continue;
            }
            let out = &mut layer[py * width + px];
            let inv = 1.0 - cov;
            for ch in 0..3 {
                out[ch] = colour[ch] * cov + out[ch] * inv;
            }
            out[3] = cov + out[3] * inv;
        }
    }
}

pub(crate) fn paint_focus_ring(rect: [f32; 4], scale: f32, layer: &mut [[f32; 4]], width: usize) {
    paint_focus_ring_rounded(rect, (rect[3] + 6.0) / 2.0, 2.0, scale, layer, width);
}

pub(crate) fn paint_focus_ring_rounded(
    rect: [f32; 4],
    radius: f32,
    offset: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [x, y, w, h] = rect;
    let height = layer.len() / width.max(1);
    let stroke = 2.0;
    let rx = x - offset - stroke * 0.5;
    let ry = y - offset - stroke * 0.5;
    let rw = w + 2.0 * offset + stroke;
    let rh = h + 2.0 * offset + stroke;
    let rad = radius.min(rw / 2.0).min(rh / 2.0);
    let half_s = stroke * 0.5;

    let x0 = ((rx - 2.0) * scale).floor().max(0.0) as usize;
    let y0 = ((ry - 2.0) * scale).floor().max(0.0) as usize;
    let x1 = (((rx + rw + 2.0) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((ry + rh + 2.0) * scale).ceil().max(0.0) as usize).min(height);
    let (cx, cy) = (rx + rw / 2.0, ry + rh / 2.0);
    let (in_x, in_y) = (rw / 2.0 - rad, rh / 2.0 - rad);
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        let qy = (ly - cy).abs() - in_y;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let qx = (lx - cx).abs() - in_x;
            let sd = crate::paint::corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - rad;
            let cov = (0.5 - (sd.abs() - half_s) * scale).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let out = &mut layer[py * width + px];
            let inv = 1.0 - cov;
            for c in 0..3 {
                out[c] = FOCUS_RING_COLOUR[c] * cov + out[c] * inv;
            }
            out[3] = cov + out[3] * inv;
        }
    }
}

pub(crate) fn gaussian_blur(buf: &mut [[f32; 4]], w: usize, h: usize, sigma: f32) {
    if sigma <= 0.05 || w == 0 || h == 0 {
        return;
    }
    let rad = (3.0 * sigma).ceil() as usize;
    let mut kernel = Vec::with_capacity(2 * rad + 1);
    let mut sum = 0.0f32;
    for i in -(rad as isize)..=(rad as isize) {
        let x = i as f32;
        let v = (-0.5 * (x * x) / (sigma * sigma)).exp();
        kernel.push(v);
        sum += v;
    }
    for v in &mut kernel {
        *v /= sum;
    }

    let mut tmp = vec![[0.0f32; 4]; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            for (ki, &kv) in kernel.iter().enumerate() {
                let sx = x as isize + ki as isize - rad as isize;
                if sx >= 0 && (sx as usize) < w {
                    let p = buf[row + sx as usize];
                    for c in 0..4 {
                        acc[c] += p[c] * kv;
                    }
                }
            }
            tmp[row + x] = acc;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            for (ki, &kv) in kernel.iter().enumerate() {
                let sy = y as isize + ki as isize - rad as isize;
                if sy >= 0 && (sy as usize) < h {
                    let p = tmp[sy as usize * w + x];
                    for c in 0..4 {
                        acc[c] += p[c] * kv;
                    }
                }
            }
            buf[y * w + x] = acc;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn blend_buffer(
    src: &[[f32; 4]],
    sw: usize,
    sh: usize,
    ox: i32,
    oy: i32,
    dst: &mut [[f32; 4]],
    dw: usize,
    dh: usize,
) {
    for sy in 0..sh {
        let ty = oy + sy as i32;
        if ty < 0 || ty >= dh as i32 {
            continue;
        }
        for sx in 0..sw {
            let tx = ox + sx as i32;
            if tx < 0 || tx >= dw as i32 {
                continue;
            }
            let s = src[sy * sw + sx];
            if s[3] <= 0.0 {
                continue;
            }
            let p = &mut dst[ty as usize * dw + tx as usize];
            let inv = 1.0 - s[3];
            for c in 0..4 {
                p[c] = s[c] + p[c] * inv;
            }
        }
    }
}

impl Ui {
    pub(crate) fn paint_action_reset(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::ActionReset {
            id,
            rect,
            label,
            dark,
            ..
        } = item
        else {
            return;
        };
        let hovered = self.action_resets.get(id).is_some_and(|s| s.hovered);
        let t = dark.clamp(0.0, 1.0);
        let col = if hovered {
            Colour::TEXT
        } else {
            Colour::SECONDARY
        }
        .pick(t);
        let sx = rect[0] - shift[0];
        let sy = rect[1] - shift[1];
        self.icons.paint(
            Icon::RotateCcw,
            sx,
            sy + (rect[3] - 14.0) / 2.0,
            14.0,
            col,
            false,
            scale,
            layer,
            width,
        );
        let run = self.fonts.shape(label, &text_style(ts::BODY, 400));
        self.fonts.paint(
            &run,
            sx + 14.0 + 6.0,
            sy + (rect[3] - run.height()) / 2.0 + run.ascent,
            scale,
            col,
            1.0,
            layer,
            width,
        );
    }
}
