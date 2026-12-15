//! Pure physics and state machines for L5 Group 6: `GlassActionButton`,
//! `GlassSlideToConfirm`, and `GlassDateReel`.
//!
//! Ported 1:1 from `github.com/bilalgursen/liquid-glass` at `ce60ac1` (MIT):
//! - `src/components/liquid-glass/glass-action-button.tsx`
//! - `src/components/liquid-glass/glass-slide-to-confirm.tsx`
//! - `src/components/liquid-glass/glass-date-reel.tsx`

use super::button::{Button, MAX_GROW_PX, PRESS_SCALE, Pointer, rubber_band};
use super::lens::{Kind, Lens, Refraction, Rgb};
use super::tokens::{Motion, Spring, springs};

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = clamp01((v - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

fn cubic_bezier(p: [f32; 4], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    let [x1, y1, x2, y2] = p;
    let mut t = x;
    for _ in 0..6 {
        let u = 1.0 - t;
        let bx = 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t;
        let dx = 3.0 * u * u * x1 + 6.0 * u * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2);
        if dx.abs() < 1e-6 {
            break;
        }
        t = (t - (bx - x) / dx).clamp(0.0, 1.0);
    }
    let u = 1.0 - t;
    3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t
}

// ---------------------------------------------------------------------------
// GlassActionButton (`glass-action-button.tsx`)
// ---------------------------------------------------------------------------

pub mod action_tune {
    use super::Motion;

    /// `dropletOut` / `dropletIn` springs (`engine.ts:524-526`).
    pub const DROPLET_OUT: Motion = Motion {
        omega: 5.0,
        zeta: 0.72,
    };
    pub const DROPLET_IN: Motion = Motion {
        omega: 13.0,
        zeta: 0.7,
    };
    /// Width / spacer transition: `0.3s cubic-bezier(0.2, 0.8, 0.2, 1)`.
    pub const WIDTH_TIME: f32 = 0.30;
    pub const WIDTH_BEZIER: [f32; 4] = [0.2, 0.8, 0.2, 1.0];
    /// Letter-by-letter entrance (`LETTER = { duration: 0.25, gap: 0.01 }`).
    pub const LETTER_DURATION: f32 = 0.25;
    pub const LETTER_GAP: f32 = 0.01;
    /// Check stroke draw (`glass-layer.tsx:307`: `0.12s` delay, `0.42s` duration, `0.54s` total).
    pub const CHECK_DELAY: f32 = 0.12;
    pub const CHECK_DURATION: f32 = 0.42;
    pub const CHECK_DRAW: f32 = CHECK_DELAY + CHECK_DURATION;
    pub const CHECK_BEZIER: [f32; 4] = [0.65, 0.0, 0.35, 1.0];
    /// Extra hold after label & check finish before releasing success swell (`SUCCESS_WAIT = 0.6`).
    pub const SUCCESS_WAIT: f32 = 0.60;
    /// Icon inward shift when merged (`MERGED_SHIFT = 3`).
    pub const MERGED_SHIFT: f32 = 3.0;
    /// Gap between body and droplet when apart (`glass-layer.tsx:219`: `DROPLET_GAP = 0.25`).
    pub const DROPLET_GAP_RATIO: f32 = 0.25;
    /// Spinner angular speed (`glass-layer.tsx:309`: 1 turn / 0.8 s).
    pub const SPIN_RAD_PER_SEC: f32 = std::f32::consts::TAU / 0.8;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActionState {
    #[default]
    Idle,
    Pending,
    Success,
}

#[derive(Debug, Clone)]
pub struct ActionButtonMotion {
    pub button: Button,
    state: ActionState,
    /// Droplet separation spring: 1.0 when apart (Idle), 0.0 when merged (Pending/Success/pressed).
    droplet: Spring,
    /// Smoothly eased closing blend (`glass-layer.tsx:741`, 0 = opening, 1 = closing).
    closing: f32,
    /// Current animated total width (logical px), eased over `0.3s cubic-bezier(.2,.8,.2,1)`.
    width_from: f32,
    width_to: f32,
    width_t: f32,
    width_init: bool,
    /// Elapsed time since last state transition (drives letter-by-letter swap and check draw).
    state_t: f32,
    /// Whether any press has occurred (swaps animate only after first press).
    touched: bool,
    /// Spinner rotation angle (radians) while Pending.
    spin_angle: f32,
    /// Remaining seconds to hold the success pulse swell (`pulseHold = swollen`).
    pulse_hold: f32,
    /// Success pulse swell spring (0 -> 1 -> 0).
    pulse: Spring,
    /// Remaining simulated pending duration (if `start_timed` was used).
    pending_rem: f32,
    /// Remaining auto-reset countdown after Success (0 = stay merged).
    reset_rem: f32,
    reset_after: f32,
}

impl Default for ActionButtonMotion {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl ActionButtonMotion {
    pub fn new(reset_after_secs: f32) -> Self {
        Self {
            button: Button::new(),
            state: ActionState::Idle,
            droplet: Spring::at(1.0),
            closing: 0.0,
            width_from: 0.0,
            width_to: 0.0,
            width_t: 1.0,
            width_init: false,
            state_t: 1.0,
            touched: false,
            spin_angle: 0.0,
            pulse_hold: 0.0,
            pulse: Spring::at(0.0),
            pending_rem: 0.0,
            reset_rem: 0.0,
            reset_after: reset_after_secs.max(0.0),
        }
    }

    pub fn state(&self) -> ActionState {
        self.state
    }

    pub fn touched(&self) -> bool {
        self.touched
    }

    pub fn state_elapsed(&self) -> f32 {
        self.state_t
    }

    pub fn spin_angle(&self) -> f32 {
        self.spin_angle
    }

    pub fn droplet_apart(&self) -> f32 {
        self.droplet.x.clamp(0.0, 1.06)
    }

    /// Progress (0..=1) of the checkmark stroke draw in `Success` state (`0.12s` delay, `0.42s` draw).
    pub fn check_progress(&self) -> f32 {
        if self.state != ActionState::Success {
            return 0.0;
        }
        if !self.touched {
            return 1.0;
        }
        let p = ((self.state_t - action_tune::CHECK_DELAY) / action_tune::CHECK_DURATION)
            .clamp(0.0, 1.0);
        cubic_bezier(action_tune::CHECK_BEZIER, p)
    }

    /// Opacity (0..=1) of character `index` during a letter-by-letter label swap.
    pub fn letter_alpha(&self, index: usize) -> f32 {
        if !self.touched {
            return 1.0;
        }
        let delay = index as f32 * action_tune::LETTER_GAP;
        let t = ((self.state_t - delay) / action_tune::LETTER_DURATION).clamp(0.0, 1.0);
        // Strong ease-out (`cubic-bezier(0.22, 1, 0.36, 1)`).
        cubic_bezier([0.22, 1.0, 0.36, 1.0], t)
    }

    /// Current animated total width of the button + droplet slot.
    pub fn current_width(&self, target_width: f32) -> f32 {
        if !self.width_init {
            return target_width;
        }
        let p = cubic_bezier(
            action_tune::WIDTH_BEZIER,
            (self.width_t / action_tune::WIDTH_TIME).clamp(0.0, 1.0),
        );
        lerp(self.width_from, self.width_to, p)
    }

    /// Starts the action (Idle -> Pending) for `pending_secs` (or indefinitely if `<= 0`).
    pub fn trigger(&mut self, pending_secs: f32) {
        if self.state != ActionState::Idle {
            return;
        }
        self.touched = true;
        self.state = ActionState::Pending;
        self.state_t = 0.0;
        self.spin_angle = 0.0;
        self.pending_rem = pending_secs.max(0.0);
        self.reset_rem = 0.0;
    }

    /// Completes a Pending action (Pending -> Success), swelling the glass for `swollen` seconds.
    pub fn succeed(&mut self, success_label_chars: usize) {
        if self.state != ActionState::Pending {
            return;
        }
        self.state = ActionState::Success;
        self.state_t = 0.0;
        self.pending_rem = 0.0;
        let entrance = if self.touched {
            action_tune::LETTER_DURATION
                + action_tune::LETTER_GAP * success_label_chars.saturating_sub(1) as f32
        } else {
            0.0
        };
        self.pulse_hold = entrance.max(if self.touched {
            action_tune::CHECK_DRAW
        } else {
            0.0
        }) + action_tune::SUCCESS_WAIT;
        if self.reset_after > 0.0 {
            self.reset_rem = self.reset_after;
        }
    }

    /// Resets back to Idle (`resetKey` change): droplet springs out and label morphs back.
    pub fn reset(&mut self) {
        if self.state == ActionState::Idle {
            return;
        }
        self.touched = true;
        self.state = ActionState::Idle;
        self.state_t = 0.0;
        self.pending_rem = 0.0;
        self.reset_rem = 0.0;
        self.pulse_hold = 0.0;
    }

    /// Returns the success pulse bend scale (`--glass-bend`) applied to both glass and content.
    pub fn bend_scale(&self, width: f32) -> f32 {
        let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / width.max(1.0);
        let peak = PRESS_SCALE.min(max_scale);
        lerp(1.0, peak, self.pulse.x.clamp(-0.05, 1.15))
    }

    /// Advances springs, timers, and width transition by `dt` seconds.
    pub fn step(
        &mut self,
        body: [f32; 4],
        target_width: f32,
        success_label_chars: usize,
        pointer: Pointer,
        dt: f32,
    ) -> bool {
        let mut moving = false;
        if !self.width_init {
            self.width_from = target_width;
            self.width_to = target_width;
            self.width_t = action_tune::WIDTH_TIME;
            self.width_init = true;
        } else if (self.width_to - target_width).abs() > 0.5 {
            self.width_from = self.current_width(target_width);
            self.width_to = target_width;
            self.width_t = 0.0;
            moving = true;
        }
        if self.width_t < action_tune::WIDTH_TIME {
            self.width_t = (self.width_t + dt).min(action_tune::WIDTH_TIME);
            moving = true;
        }

        // Only interactive while Idle (`aria-disabled` while Pending/Success).
        let btn_ptr = if self.state == ActionState::Idle {
            pointer
        } else {
            Pointer::default()
        };
        moving |= self.button.step(body, body[3] / 2.0, btn_ptr, dt);

        if self.touched && self.state_t < 2.0 {
            self.state_t += dt;
            moving = true;
        }
        if self.state == ActionState::Pending {
            self.spin_angle = (self.spin_angle + dt * action_tune::SPIN_RAD_PER_SEC)
                .rem_euclid(std::f32::consts::TAU);
            if self.pending_rem > 0.0 {
                self.pending_rem = (self.pending_rem - dt).max(0.0);
                if self.pending_rem <= 0.0 {
                    self.succeed(success_label_chars);
                }
            }
            moving = true;
        } else if self.state == ActionState::Success && self.reset_rem > 0.0 {
            self.reset_rem = (self.reset_rem - dt).max(0.0);
            if self.reset_rem <= 0.0 {
                self.reset();
            }
            moving = true;
        }

        if self.pulse_hold > 0.0 {
            self.pulse_hold = (self.pulse_hold - dt).max(0.0);
            moving = true;
        }
        let pulse_goal = if self.pulse_hold > 0.0 { 1.0 } else { 0.0 };
        let pulse_motion = if pulse_goal > 0.5 {
            springs::PRESS
        } else {
            springs::HOVER_X
        };
        moving |= self.pulse.step(pulse_goal, pulse_motion, dt);

        let pressed = self.state == ActionState::Idle
            && pointer.down
            && Button::over(body, body[3] / 2.0, pointer.at.unwrap_or([-1e9, -1e9]));
        let drop_goal = if self.state == ActionState::Idle && !pressed {
            1.0
        } else {
            0.0
        };
        let drop_motion = if drop_goal > 0.5 {
            action_tune::DROPLET_OUT
        } else {
            action_tune::DROPLET_IN
        };
        moving |= self.droplet.step(drop_goal, drop_motion, dt);
        let closing_goal = if drop_goal < 0.5 { 1.0 } else { 0.0 };
        if (self.closing - closing_goal).abs() > 1e-4 {
            let step = (dt * 12.0).min(1.0);
            self.closing = if self.closing < closing_goal {
                (self.closing + step).min(closing_goal)
            } else {
                (self.closing - step).max(closing_goal)
            };
            moving = true;
        }

        moving
    }

    /// Produces the button's `Lens` with its merging/splitting droplet and success swell.
    pub fn lens(&self, body: [f32; 4], tinted: Option<Rgb>, surface: Rgb) -> Lens {
        let [_, _, w, h] = body;
        let mut lens = self.button.lens(body, None, surface);
        if let Some(fill) = tinted {
            lens.kind = Kind::Tinted;
            lens.refraction = None;
            lens.reflection = None;
            lens.color = fill;
        }
        // Apply success pulse swell (`pulse` / `--glass-bend`) and centre light flash.
        let bend = self.bend_scale(w);
        if (bend - 1.0).abs() > 1e-4 {
            lens.hx *= bend;
            lens.hy *= bend;
        }
        let pulse = self.pulse.x.clamp(0.0, 1.0);
        if pulse > 0.01 && lens.light.is_none() {
            lens.light = Some([0.0, 0.0, (w.max(h) * 0.55).max(32.0), pulse * 0.45]);
        }
        // Droplet pinching off the right end (`glass-layer.tsx:855-970`).
        let t = self.droplet.x.clamp(0.0, 1.06);
        let (k, grow, grow_x, grow_y, sx, sy) = self.button.swell_state(w, h);
        if t > 0.001 {
            let hy = (h / 2.0) * k + grow * grow_y;
            let pull = h * (1.0 + action_tune::DROPLET_GAP_RATIO) * t;
            let drop_x = (w / 2.0 - h / 2.0) * k
                + grow * lerp(grow_x - grow_y, grow_x * 0.5, smooth(0.0, 0.15, t));
            lens.body_x = (-pull / 2.0) * k * sx * bend;
            lens.hx = (((w / 2.0 - pull / 2.0) * k + grow * grow_x) * sx * bend).max(lens.hy);
            let droplet_x = drop_x * sx * bend;
            let droplet_r = hy * sy * bend;
            let bridge = h * 0.34 * sy * smooth(0.0, 0.15, t) * (1.0 - smooth(0.8, 1.0, t));
            let dip = (hy * sy).hypot((pull * k * sx) / 2.0) - hy * sy;
            lens.droplet = Some([
                droplet_x,
                droplet_r,
                lerp(bridge, bridge.min(4.0 * dip), self.closing),
            ]);
            // Ensure canvas has enough horizontal room so neither body nor droplet clips on hover/swell.
            let right_need = (droplet_x + droplet_r + 2.0) - (lens.width - lens.cx);
            let left_need = (lens.hx - lens.body_x + 2.0) - lens.cx;
            let ex = right_need.max(left_need).max(0.0).ceil();
            if ex > 0.0 {
                lens.left -= ex;
                lens.width += 2.0 * ex;
                lens.cx += ex;
            }
        }
        lens
    }
}

// ---------------------------------------------------------------------------
// GlassSlideToConfirm (`glass-slide-to-confirm.tsx`)
// ---------------------------------------------------------------------------

pub mod slide_tune {
    use super::Motion;

    pub const OPTION_UNITS: f32 = 80.0;
    pub const OPTICS: f32 = (OPTION_UNITS * 1.35) / 120.0;
    pub const SWELL: f32 = 0.12;
    pub const STRETCH_W: f32 = 0.2;
    pub const STRETCH_H: f32 = 0.12;
    pub const TAIL: Motion = Motion {
        omega: 17.0,
        zeta: 0.8,
    };
    pub const NECK_SLOPE: f32 = 0.2;
    pub const NECK_PINCH: f32 = 0.74;
    pub const BULGE: f32 = 0.043;
    pub const BULGE_REACH: f32 = 1.35;
    pub const BULGE_SPEED: f32 = 0.8;
    pub const MEMBRANE: Motion = Motion {
        omega: 24.0,
        zeta: 0.32,
    };
    pub const RUBBER_TRACK: f32 = 0.78;
    pub const OVERFLOW: f32 = 16.0;
    pub const WALL_GIVE: f32 = 0.75;
    pub const SQUASH_RATE: f32 = 1.15;
    pub const SQUASH: f32 = 0.2;
    pub const SQUASH_TALL: f32 = 0.6;
    pub const FILL_BULGE: f32 = 0.8;
    pub const FILL_SHOWN: f32 = 6.0;
    pub const FLICK_SPEED: f32 = 600.0; // 0.6 px/ms
    pub const FLICK_FROM: f32 = 0.5;
    pub const FLICK_WINDOW: f32 = 0.08;
    pub const THRESHOLD: f32 = 0.9;
    pub const HINT_EVERY: f32 = 4.2;
    pub const SHIMMER_SECS: f32 = 2.0;
    pub const SPIN_AT: f32 = 0.6;
    pub const SPIN: Motion = Motion {
        omega: 18.0,
        zeta: 1.0,
    };
    pub const DISSOLVE: Motion = Motion {
        omega: 40.0,
        zeta: 1.0,
    };
    pub const MORPH: Motion = Motion {
        omega: 20.0,
        zeta: 1.0,
    };
    pub const REFORM: f32 = 0.75;
    pub const REOPEN: f32 = 0.09;
    pub const POP: f32 = 0.12;
    pub const POP_KICK_X: f32 = 29.0;
    pub const POP_KICK_Y: f32 = 18.7;
    pub const DRAWN: f32 = 0.99;
    pub const DRAW: Motion = Motion {
        omega: 13.4,
        zeta: 1.0,
    };
    pub const HOME: Motion = Motion {
        omega: 22.0,
        zeta: 0.75,
    };
    /// Three-point stroke morphing chevron (0) -> check (1) in a 24×24 viewBox.
    pub const CHEVRON: [f32; 6] = [9.5, 5.5, 16.0, 12.0, 9.5, 18.5];
    pub const CHECK: [f32; 6] = [4.5, 12.75, 10.5, 18.75, 19.5, 5.25];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlideState {
    #[default]
    Idle,
    Pending,
    Success,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideFrame {
    /// Thumb X offset from its resting left pad (logical px).
    pub thumb_x: f32,
    /// Track left inset (increases as track collapses into thumb; negative when wall gives).
    pub track_left: f32,
    /// Track right overhang (positive when stretched past end).
    pub track_right: f32,
    /// Fill left edge relative to track origin, and fill width.
    pub fill_x: f32,
    pub fill_w: f32,
    pub fill_opacity: f32,
    /// Membrane bulge amplitude around thumb (logical px) and Gaussian reach (logical px).
    pub bulge_amp: f32,
    pub bulge_reach: f32,
    /// Label horizontal shift (0..12 px) and opacity (fades as thumb moves / track collapses).
    pub label_shift: f32,
    pub label_opacity: f32,
    /// Status text opacity (`pendingLabel` / `successLabel` beside collapsed thumb).
    pub status_opacity: f32,
    /// Thumb icon alphas & morph parameter (`0 = chevron`, `1 = check`).
    pub mark_opacity: f32,
    pub spinner_opacity: f32,
    pub check_opacity: f32,
    pub morph_k: f32,
    /// Dissolve progress (0 = white glass, 1 = fill colour).
    pub dissolve: f32,
    /// Whether thumb lens is currently clear (icon uses fill ink).
    pub traveling: bool,
    /// Shimmer phase (0..1, repeats every 2 s).
    pub shimmer_phase: f32,
    /// Spinner angle (radians).
    pub spin_angle: f32,
}

#[derive(Debug, Clone)]
pub struct SlideToConfirmMotion {
    state: SlideState,
    locked: bool,
    arrived: bool,
    reopening: bool,
    homing: bool,
    dragging: bool,
    drag_goal: f32,
    grab: f32,
    trail: Vec<(f32, f32)>,
    clock: f32,
    nudged: bool,
    hint_timer: f32,
    x: Spring,
    tail: Spring,
    press: Spring,
    swell: Spring,
    collapse: Spring,
    spin: Spring,
    dissolve: Spring,
    morph: Spring,
    pop_x: Spring,
    pop_y: Spring,
    greeted: bool,
    spin_angle: f32,
    pending_rem: f32,
    pending_duration: f32,
    reset_rem: f32,
    reset_after: f32,
    pub fill_color: Rgb,
    pub show_fill: bool,
    pub mirror: bool,
    pub hint: bool,
}

impl Default for SlideToConfirmMotion {
    fn default() -> Self {
        Self::new([50.0 / 255.0, 145.0 / 255.0, 1.0], 1.1, 2.2)
    }
}

impl SlideToConfirmMotion {
    pub fn new(fill_color: Rgb, pending_secs: f32, reset_after_secs: f32) -> Self {
        Self {
            state: SlideState::Idle,
            locked: false,
            arrived: false,
            reopening: false,
            homing: false,
            dragging: false,
            drag_goal: 0.0,
            grab: 0.0,
            trail: Vec::with_capacity(16),
            clock: 0.0,
            nudged: false,
            hint_timer: 0.0,
            x: Spring::at(0.0),
            tail: Spring::at(0.0),
            press: Spring::at(0.0),
            swell: Spring::at(0.0),
            collapse: Spring::at(0.0),
            spin: Spring::at(0.0),
            dissolve: Spring::at(0.0),
            morph: Spring::at(0.0),
            pop_x: Spring::at(0.0),
            pop_y: Spring::at(0.0),
            greeted: false,
            spin_angle: 0.0,
            pending_rem: 0.0,
            pending_duration: pending_secs.max(0.0),
            reset_rem: 0.0,
            reset_after: reset_after_secs.max(0.0),
            fill_color,
            show_fill: true,
            mirror: false,
            hint: true,
        }
    }

    pub fn state(&self) -> SlideState {
        self.state
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn usable(&self) -> bool {
        !self.locked && self.state == SlideState::Idle
    }

    /// Starts dragging if `local_x` lands within ±10 px of the thumb.
    pub fn begin_drag(&mut self, local_x: f32, h: f32) -> bool {
        if !self.usable() || self.dragging {
            return false;
        }
        let d = (h - 8.0).max(16.0);
        let pad = (h - d) / 2.0;
        let left = pad + self.x.x;
        if local_x < left - 10.0 || local_x > left + d + 10.0 {
            return false;
        }
        self.nudged = true;
        self.dragging = true;
        self.grab = local_x - self.x.x;
        self.drag_goal = self.x.x;
        self.trail.clear();
        self.trail.push((self.x.x, self.clock));
        true
    }

    /// Updates drag target; auto-commits as soon as the thumb reaches `travel`.
    pub fn update_drag(&mut self, local_x: f32, w: f32, h: f32) {
        if !self.dragging {
            return;
        }
        let travel = (w - h).max(1.0);
        self.drag_goal = local_x - self.grab;
        self.trail.push((self.drag_goal, self.clock));
        while self.trail.len() > 2 && self.clock - self.trail[0].1 > slide_tune::FLICK_WINDOW {
            self.trail.remove(0);
        }
        if self.drag_goal >= travel {
            self.commit();
        }
    }

    /// Ends drag: commits if past `THRESHOLD` or flicked forward past `FLICK_FROM`.
    pub fn end_drag(&mut self, w: f32, h: f32) {
        if !self.dragging {
            return;
        }
        let travel = (w - h).max(1.0);
        let way = self.drag_goal.clamp(0.0, travel) / travel;
        let speed = self.trail.first().map_or(0.0, |&(x0, t0)| {
            let dt = self.clock - t0;
            if dt > 1e-4 && dt <= slide_tune::FLICK_WINDOW * 2.0 {
                (self.drag_goal - x0) / dt
            } else {
                0.0
            }
        });
        self.trail.clear();
        if way >= slide_tune::THRESHOLD
            || (way >= slide_tune::FLICK_FROM && speed >= slide_tune::FLICK_SPEED)
        {
            self.commit();
        } else {
            self.dragging = false;
        }
    }

    fn commit(&mut self) {
        self.locked = true;
        self.dragging = false;
    }

    /// Nudges the thumb by `delta_frac` (e.g. `+0.1` / `-0.1` for keyboard arrow keys) when idle.
    pub fn nudge_fraction(&mut self, delta_frac: f32, w: f32, h: f32) {
        if !self.usable() {
            return;
        }
        let travel = (w - h).max(1.0);
        self.nudged = true;
        let next = (self.x.x / travel + delta_frac).clamp(0.0, 1.0);
        self.x.x = next * travel;
        self.x.v = 0.0;
        if next >= slide_tune::THRESHOLD {
            self.commit();
        }
    }

    /// Sets the thumb to `0` (`Home`) or commits it (`End`/`Enter`) when idle.
    pub fn set_fraction(&mut self, frac: f32, w: f32, h: f32) {
        if !self.usable() {
            return;
        }
        let travel = (w - h).max(1.0);
        self.nudged = true;
        if frac >= slide_tune::THRESHOLD {
            self.drag_goal = travel;
            self.commit();
        } else {
            self.x.x = frac.clamp(0.0, 1.0) * travel;
            self.x.v = 0.0;
        }
    }

    /// Unlocks from Success/Pending so the track reopens first and the thumb flies home.
    pub fn unlock(&mut self) {
        if !self.locked {
            return;
        }
        self.state = SlideState::Idle;
        self.arrived = false;
        self.reopening = true;
        self.dragging = false;
        self.pending_rem = 0.0;
        self.reset_rem = 0.0;
    }

    /// Completes Pending -> Success immediately (useful for external async callbacks / tests).
    pub fn succeed(&mut self) {
        if self.state == SlideState::Pending {
            self.state = SlideState::Success;
            self.pending_rem = 0.0;
            if self.reset_after > 0.0 {
                self.reset_rem = self.reset_after;
            }
        }
    }

    pub fn step(&mut self, w: f32, h: f32, dt: f32) -> bool {
        self.clock += dt;
        let d = (h - 8.0).max(16.0);
        let pad = (h - d) / 2.0;
        let travel = (w - h).max(1.0);

        // Idle nudge every 4.2 s until touched.
        if !self.nudged && self.hint && self.usable() && !self.dragging {
            self.hint_timer += dt;
            if self.hint_timer >= slide_tune::HINT_EVERY {
                self.hint_timer = 0.0;
                self.x.v = 8.0 * d;
            }
        }

        let goal = if self.dragging {
            if self.drag_goal < 0.0 {
                (pad * self.drag_goal) / (d / 2.0 - self.drag_goal)
            } else {
                self.drag_goal.min(travel)
            }
        } else if self.locked {
            travel
        } else {
            0.0
        };

        if self.dragging {
            self.homing = false;
        }
        let x_motion = if self.dragging {
            springs::DRAG
        } else if self.homing {
            slide_tune::HOME
        } else {
            springs::SLIDE
        };
        let a = self.x.step(goal, x_motion, dt);
        if !a {
            self.homing = false;
        }
        let open = self.dragging || (self.x.x - goal).abs() > d * 0.06;
        let b = self
            .press
            .step(if open { 1.0 } else { 0.0 }, springs::PRESS, dt);
        let c = self.tail.step(self.x.x, slide_tune::TAIL, dt);
        let e = self.swell.step(
            if self.dragging { 1.0 } else { 0.0 },
            slide_tune::MEMBRANE,
            dt,
        );
        let mut moving = a || b || c || e;

        // Reached end -> start pending action and collapse track around thumb.
        if self.locked && !self.arrived && !self.reopening && (self.x.x - travel).abs() <= d * 0.06
        {
            self.arrived = true;
            self.nudged = true;
            self.state = SlideState::Pending;
            self.pending_rem = self.pending_duration;
            if self.pending_rem <= 0.0 {
                self.succeed();
            }
            moving = true;
        }

        if self.state == SlideState::Pending {
            self.spin_angle = (self.spin_angle + dt * action_tune::SPIN_RAD_PER_SEC)
                .rem_euclid(std::f32::consts::TAU);
            if self.pending_rem > 0.0 {
                self.pending_rem = (self.pending_rem - dt).max(0.0);
                if self.pending_rem <= 0.0 {
                    self.succeed();
                }
            }
            moving = true;
        } else if self.state == SlideState::Success && self.reset_rem > 0.0 {
            self.reset_rem = (self.reset_rem - dt).max(0.0);
            if self.reset_rem <= 0.0 {
                self.unlock();
            }
            moving = true;
        }

        let target = if self.arrived { 1.0 } else { 0.0 };
        let closing = self.collapse.step(target, slide_tune::DRAW, dt);
        let mut freed = false;
        if self.reopening && self.collapse.x <= slide_tune::REOPEN {
            self.reopening = false;
            self.locked = false;
            self.homing = true;
            freed = true;
        }

        let confirmed = self.state == SlideState::Success
            && !self.dragging
            && self.collapse.x > slide_tune::DRAWN;
        if confirmed && !self.greeted {
            self.pop_x.v += slide_tune::POP_KICK_X;
            self.pop_y.v += slide_tune::POP_KICK_Y;
        }
        self.greeted = confirmed;

        let spin_goal =
            if self.state == SlideState::Pending && self.collapse.x > slide_tune::SPIN_AT {
                1.0
            } else {
                0.0
            };
        let dissolve_goal = if confirmed
            || (self.state != SlideState::Success
                && self.dissolve.x > 0.5
                && self.collapse.x > slide_tune::REFORM)
        {
            1.0
        } else {
            0.0
        };
        let morph_goal = if confirmed { 1.0 } else { 0.0 };

        let ma = self.spin.step(
            spin_goal,
            if spin_goal > 0.5 {
                slide_tune::SPIN
            } else {
                slide_tune::DISSOLVE
            },
            dt,
        );
        let mb = self.dissolve.step(dissolve_goal, slide_tune::DISSOLVE, dt);
        let mc = self.morph.step(morph_goal, slide_tune::MORPH, dt);
        let md = self.pop_x.step(0.0, springs::HOVER_X, dt);
        let me = self.pop_y.step(0.0, springs::HOVER_Y, dt);
        let marking = ma || mb || mc || md || me;

        // Idle shimmer keeps running smoothly while label is visible.
        let shimmering = self.state == SlideState::Idle && !self.arrived;
        moving || closing || marking || freed || shimmering
    }

    pub fn frame(&self, w: f32, h: f32) -> SlideFrame {
        let d = (h - 8.0).max(16.0);
        let pad = (h - d) / 2.0;
        let r = d / 2.0;
        let travel = (w - h).max(1.0);
        let p = clamp01(self.x.x / travel);
        let c = clamp01(self.collapse.x);
        let off = c * travel;
        let push = if self.dragging {
            0.0
        } else {
            (-self.x.x).max(0.0)
        };
        let squash = (slide_tune::SQUASH_RATE * push / d).min(slide_tune::SQUASH);
        let shown = self.x.x.max(-(pad + r * squash));
        let back = (shown + r * squash).min(0.0);
        let tail_at = (self.tail.x - off - back).max(0.0);
        let head_at = (shown - off - back).max(0.0);
        let speed = clamp01(self.x.v.abs() / (22.0 * d));
        let lead = (slide_tune::WALL_GIVE * (-shown).max(0.0).min(pad)).min(slide_tune::OVERFLOW);
        let stretch =
            (slide_tune::RUBBER_TRACK * (shown - travel).max(0.0)).min(slide_tune::OVERFLOW);
        let amp =
            self.swell.x.max(0.0) * slide_tune::BULGE * h * (1.0 + slide_tune::BULGE_SPEED * speed);
        let reach = (slide_tune::BULGE_REACH * d) / 2.0;
        let out = tail_at.max(head_at) - 0.5;
        let fill_op = if self.show_fill {
            lerp(
                clamp01(self.press.x),
                1.0,
                clamp01(out / slide_tune::FILL_SHOWN),
            )
        } else {
            0.0
        };
        let label_op = (1.0 - 0.7 * p) * (1.0 - smooth(0.0, 1.0 / 3.0, c));
        let status_op = smooth(0.5, 1.0, c);
        let s = clamp01(self.spin.x);
        let u = clamp01(self.dissolve.x);
        let k = clamp01(self.morph.x);
        let open =
            self.dragging || (self.x.x - if self.locked { travel } else { 0.0 }).abs() > d * 0.06;
        let landing = self.locked && !self.dragging && !self.show_fill && self.press.x > 0.5;
        SlideFrame {
            thumb_x: shown,
            track_left: off - lead,
            track_right: stretch,
            fill_x: pad + off + back,
            fill_w: tail_at.max(head_at) + d,
            fill_opacity: fill_op,
            bulge_amp: amp,
            bulge_reach: reach,
            label_shift: 12.0 * p,
            label_opacity: label_op,
            status_opacity: status_op,
            mark_opacity: (1.0 - s) * (1.0 - u),
            spinner_opacity: s,
            check_opacity: (1.0 - s) * u,
            morph_k: k,
            dissolve: u,
            traveling: open || landing || self.press.x > 0.05,
            shimmer_phase: (self.clock / slide_tune::SHIMMER_SECS).fract(),
            spin_angle: self.spin_angle,
        }
    }

    /// Produces the thumb's `over: true` liquid glass `Lens` (`glass-slide-to-confirm.tsx:778-841`).
    pub fn lens(&self, rect: [f32; 4], surface: Rgb) -> Lens {
        let [x, y, _w, h] = rect;
        let d = (h - 8.0).max(16.0);
        let pad = (h - d) / 2.0;
        let r = d / 2.0;
        let push = if self.dragging {
            0.0
        } else {
            (-self.x.x).max(0.0)
        };
        let squash = (slide_tune::SQUASH_RATE * push / d).min(slide_tune::SQUASH);
        let shown = self.x.x.max(-(pad + r * squash));
        let speed = clamp01(self.x.v.abs() / (22.0 * d));
        let stretch_x = (1.0 + slide_tune::STRETCH_W * speed)
            * (1.0 - squash)
            * (1.0 + slide_tune::POP * self.pop_x.x);
        let stretch_y = (1.0 - slide_tune::STRETCH_H * speed)
            * (1.0 + slide_tune::SQUASH_TALL * squash)
            * (1.0 + slide_tune::POP * self.pop_y.x);
        let p = self.press.x.clamp(-0.12, 1.15);
        let pc = clamp01(self.press.x);
        let frost = 1.0 - pc;
        let cx = x + pad + shown + d / 2.0;
        let cy = y + h / 2.0;
        let hx = (d / 2.0) * (1.0 + slide_tune::SWELL * p) * stretch_x;
        let hy = (d / 2.0) * (1.0 + slide_tune::SWELL * p) * stretch_y;

        let mut lens = Lens::button(cx - hx, cy - hy, hx * 2.0, hy * 2.0, Some(999.0), surface);
        lens.kind = Kind::Surface;
        lens.over = true;
        lens.unit = d / slide_tune::OPTION_UNITS;
        lens.bevel = lerp(
            slide_tune::OPTION_UNITS * 0.42,
            62.0 * slide_tune::OPTICS,
            pc,
        );
        lens.shadow = 0.12 * lerp(0.55, 1.0, pc);
        lens.shadow_softness = 34.0 * slide_tune::OPTICS * lerp(0.6, 1.0, pc);
        lens.shadow_offset = 22.0 * slide_tune::OPTICS * lerp(0.5, 1.0, pc);
        lens.strength = 1.0;
        lens.color = mix_rgb([1.0, 1.0, 1.0], self.fill_color, clamp01(self.dissolve.x));
        lens.edge_clear = 0.0;
        lens.cursor_light = true;
        lens.reflection = self.mirror.then_some(d);
        lens.refraction = Some(Refraction {
            refract: lerp(6.0, 37.0, pc) * slide_tune::OPTICS * lerp(0.06, 1.0, pc),
            magnify: 0.12 * pc,
            dispersion: 0.12 * pc,
            blur_center: lerp(0.35, 4.0, frost),
            blur_edge: lerp(2.2, 4.0, frost),
            frost,
            blur: 0.0,
            blur_mix: 1.0,
            radial: 0.0,
        });
        lens
    }
}

// ---------------------------------------------------------------------------
// GlassDateReel (`glass-date-reel.tsx`)
// ---------------------------------------------------------------------------

pub mod date_reel_tune {
    use super::Motion;

    pub const ROW: f32 = 36.0;
    pub const ANGLE: f32 = 20.0 * std::f32::consts::PI / 180.0;
    pub const RADIUS: f32 = 3.36;
    pub const DEPTH: f32 = 4.0;
    pub const FADE: f32 = 1.5;
    pub const DRAG: f32 = 42.0;
    pub const FRICTION: f32 = 3.0;
    pub const SPRING: Motion = Motion {
        omega: 17.5,
        zeta: 1.04,
    };
    pub const SET: Motion = Motion {
        omega: 12.75,
        zeta: 1.04,
    };
    pub const STRETCH_LIMIT: f32 = 3.0;
    pub const STRETCH_RESISTANCE: f32 = 0.5;
    pub const WHEEL: f32 = 60.0;
    pub const WHEEL_SPRING: Motion = Motion {
        omega: 52.5,
        zeta: 1.18,
    };
    pub const STAGGER: f32 = 0.07;
    pub const INTRO: f32 = 6.0;
    pub const REVEAL_DURATION: f32 = 0.36;
    pub const REVEAL_TURN: f32 = 0.12;
    pub const SIDE: i32 = 5;
    /// Total height of the drum (`2 * RADIUS * ROW` = 241.92 px).
    pub const HEIGHT: f32 = 2.0 * RADIUS * ROW;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReelColumnSpec {
    pub labels: Vec<String>,
    pub cyclic: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReelMotionKind {
    Rest,
    Drag,
    Glide,
    Spring,
    Wheel,
}

#[derive(Debug, Clone)]
struct ReelDrag {
    y0: f32,
    pos0: f32,
    samples: Vec<(f32, f32)>,
    moved: f32,
}

#[derive(Debug, Clone)]
struct ReelColumnState {
    spec: ReelColumnSpec,
    pos: f32,
    target: i32,
    motion: ReelMotionKind,
    spring: Spring,
    pace: Motion,
    rate: f32,
    wait: f32,
    wheel_target: f32,
    wheel_idle: f32,
    drag: Option<ReelDrag>,
}

/// One projected row on a reel drum (`glass-date-reel.tsx:310-335`).
#[derive(Debug, Clone, PartialEq)]
pub struct ReelRowDraw {
    pub index: usize,
    pub label: String,
    /// Vertical offset from drum centre (logical px).
    pub y_offset: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    /// Drum opacity (`cos(theta)^1.5`, outside the central band).
    pub drum_opacity: f32,
}

fn mod_i32(a: i32, n: i32) -> i32 {
    if n <= 0 { 0 } else { ((a % n) + n) % n }
}

#[derive(Debug, Clone)]
pub struct DateReelMotion {
    columns: Vec<ReelColumnState>,
    clock: f32,
    intro_t: f32,
    intro_playing: bool,
    active_drag: Option<usize>,
}

impl DateReelMotion {
    pub fn new(specs: Vec<ReelColumnSpec>, initial: &[usize], intro: bool) -> Self {
        let mut columns = Vec::with_capacity(specs.len());
        for (order, spec) in specs.into_iter().enumerate() {
            let count = spec.labels.len().max(1) as i32;
            let raw = initial.get(order).copied().unwrap_or(0) as i32;
            let target = if spec.cyclic {
                mod_i32(raw, count)
            } else {
                raw.clamp(0, count - 1)
            };
            let (pos, motion, wait) = if intro {
                let mut from = target as f32 - date_reel_tune::INTRO - order as f32;
                if !spec.cyclic && from < 0.0 {
                    let alt = target as f32 + date_reel_tune::INTRO + order as f32;
                    from = if alt < count as f32 {
                        alt
                    } else if target == 0 {
                        (count - 1).min(1) as f32
                    } else {
                        0.0
                    };
                }
                (
                    from,
                    ReelMotionKind::Glide,
                    order as f32 * date_reel_tune::STAGGER + date_reel_tune::REVEAL_TURN,
                )
            } else {
                (target as f32, ReelMotionKind::Rest, 0.0)
            };
            columns.push(ReelColumnState {
                spec,
                pos,
                target,
                motion,
                spring: Spring::at(pos),
                pace: date_reel_tune::SPRING,
                rate: date_reel_tune::FRICTION,
                wait,
                wheel_target: pos,
                wheel_idle: 0.0,
                drag: None,
            });
        }
        Self {
            columns,
            clock: 0.0,
            intro_t: if intro { 0.0 } else { 10.0 },
            intro_playing: intro,
            active_drag: None,
        }
    }

    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    pub fn active_drag(&self) -> Option<usize> {
        self.active_drag
    }

    /// Current selected entry index for each column.
    pub fn selected(&self) -> Vec<usize> {
        self.columns
            .iter()
            .map(|c| {
                let n = c.spec.labels.len().max(1) as i32;
                let idx = if c.spec.cyclic {
                    mod_i32(c.target, n)
                } else {
                    c.target.clamp(0, n - 1)
                };
                idx as usize
            })
            .collect()
    }

    /// Intro reveal opacity (0..=1) for column `order`.
    pub fn column_opacity(&self, order: usize) -> f32 {
        if !self.intro_playing {
            return 1.0;
        }
        let delay = order as f32 * date_reel_tune::STAGGER;
        let t = ((self.intro_t - delay) / date_reel_tune::REVEAL_DURATION).clamp(0.0, 1.0);
        cubic_bezier([0.22, 1.0, 0.36, 1.0], t)
    }

    /// Externally sets all columns (e.g., preset buttons), spinning them on `DATE_REEL.set` with
    /// `0.07 s` stagger and taking the shortest path on cyclic reels.
    pub fn set_values(&mut self, values: &[usize]) {
        let mut order = 0usize;
        for (col, &want_u) in self.columns.iter_mut().zip(values.iter()) {
            let n = col.spec.labels.len().max(1) as i32;
            let want = if col.spec.cyclic {
                mod_i32(want_u as i32, n)
            } else {
                (want_u as i32).clamp(0, n - 1)
            };
            let cur = if col.spec.cyclic {
                mod_i32(col.target, n)
            } else {
                col.target
            };
            if want == cur || col.motion == ReelMotionKind::Drag {
                continue;
            }
            let to = if col.spec.cyclic {
                let mut d = mod_i32(want - cur, n);
                if d > n / 2 {
                    d -= n;
                }
                col.target + d
            } else {
                want
            };
            col.target = to;
            col.pace = date_reel_tune::SET;
            col.wait = order as f32 * date_reel_tune::STAGGER;
            col.motion = ReelMotionKind::Spring;
            col.spring.x = col.pos;
            order += 1;
        }
    }

    /// Steps one column by `delta` entries (keyboard Up/Down/PageUp/PageDown).
    pub fn nudge_column(&mut self, col_idx: usize, delta: i32) {
        let Some(col) = self.columns.get_mut(col_idx) else {
            return;
        };
        let n = col.spec.labels.len().max(1) as i32;
        let next = if col.spec.cyclic {
            col.target + delta
        } else {
            (col.target + delta).clamp(0, n - 1)
        };
        col.target = next;
        col.pace = date_reel_tune::SPRING;
        col.wait = 0.0;
        col.motion = ReelMotionKind::Spring;
        col.spring.x = col.pos;
    }

    pub fn begin_drag(&mut self, col_idx: usize, y: f32) {
        let Some(col) = self.columns.get_mut(col_idx) else {
            return;
        };
        col.motion = ReelMotionKind::Drag;
        col.wait = 0.0;
        col.drag = Some(ReelDrag {
            y0: y,
            pos0: col.pos,
            samples: vec![(self.clock, y)],
            moved: 0.0,
        });
        self.active_drag = Some(col_idx);
    }

    pub fn update_drag(&mut self, y: f32) {
        let Some(col_idx) = self.active_drag else {
            return;
        };
        let Some(col) = self.columns.get_mut(col_idx) else {
            return;
        };
        let Some(drag) = col.drag.as_mut() else {
            return;
        };
        drag.moved = drag.moved.max((y - drag.y0).abs());
        drag.samples.push((self.clock, y));
        if drag.samples.len() > 8 {
            drag.samples.remove(0);
        }
        let raw = drag.pos0 - (y - drag.y0) / date_reel_tune::DRAG;
        let last = (col.spec.labels.len().saturating_sub(1)) as f32;
        col.pos = if col.spec.cyclic {
            raw
        } else if raw < 0.0 {
            -rubber_band(
                -raw,
                date_reel_tune::STRETCH_LIMIT,
                date_reel_tune::STRETCH_RESISTANCE,
            )
        } else if raw > last {
            last + rubber_band(
                raw - last,
                date_reel_tune::STRETCH_LIMIT,
                date_reel_tune::STRETCH_RESISTANCE,
            )
        } else {
            raw
        };
    }

    /// Releases the active drag; `col_mid_y` is the vertical centre of the reel in logical px
    /// (used for tap-off-band row selection when `moved < 4`).
    pub fn end_drag(&mut self, y: f32, col_mid_y: f32) {
        let Some(col_idx) = self.active_drag.take() else {
            return;
        };
        let Some(col) = self.columns.get_mut(col_idx) else {
            return;
        };
        let Some(mut drag) = col.drag.take() else {
            return;
        };
        drag.moved = drag.moved.max((y - drag.y0).abs());
        drag.samples.push((self.clock, y));
        let count = col.spec.labels.len().max(1) as i32;
        let land = |at: f32| -> i32 {
            let i = at.round() as i32;
            if col.spec.cyclic {
                i
            } else {
                i.clamp(0, count - 1)
            }
        };

        if drag.moved < 4.0 {
            let r = date_reel_tune::RADIUS * date_reel_tune::ROW;
            let norm = ((y - col_mid_y) / r).clamp(-1.0, 1.0);
            let rows = norm.asin() / date_reel_tune::ANGLE;
            col.target = land(col.pos + rows);
            col.pace = date_reel_tune::SPRING;
            col.wait = 0.0;
            col.motion = ReelMotionKind::Spring;
            col.spring.x = col.pos;
            return;
        }

        let recent: Vec<(f32, f32)> = drag
            .samples
            .iter()
            .copied()
            .filter(|&(t, _)| self.clock - t < 0.06)
            .collect();
        let v = if let (Some(&(t0, y0)), Some(&(t1, y1))) = (recent.first(), recent.last()) {
            let span = t1 - t0;
            if span > 0.004 {
                -((y1 - y0) / date_reel_tune::DRAG) / span
            } else {
                0.0
            }
        } else {
            0.0
        };
        col.spring.v = v;
        let past = !col.spec.cyclic && (col.pos < 0.0 || col.pos > (count - 1) as f32);
        if !past && v.abs() > 0.5 {
            let target = land(col.pos + v / date_reel_tune::FRICTION);
            let dist = target as f32 - col.pos;
            let rate = if dist.abs() > 1e-4 { v / dist } else { 0.0 };
            if rate > 1.0 && rate < 8.0 {
                col.target = target;
                col.rate = rate;
                col.motion = ReelMotionKind::Glide;
                col.wait = 0.0;
                return;
            }
            col.target = target;
            col.pace = date_reel_tune::SPRING;
            col.wait = 0.0;
            col.motion = ReelMotionKind::Spring;
            col.spring.x = col.pos;
            col.spring.v = v;
            return;
        }
        col.target = land(col.pos);
        col.pace = date_reel_tune::SPRING;
        col.wait = 0.0;
        col.motion = ReelMotionKind::Spring;
        col.spring.x = col.pos;
    }

    pub fn wheel(&mut self, col_idx: usize, delta_y: f32) {
        let Some(col) = self.columns.get_mut(col_idx) else {
            return;
        };
        if col.motion != ReelMotionKind::Wheel {
            col.wheel_target = if col.motion == ReelMotionKind::Rest {
                col.target as f32
            } else {
                col.pos
            };
            col.spring.x = col.pos;
        }
        col.motion = ReelMotionKind::Wheel;
        col.wait = 0.0;
        col.wheel_idle = 0.0;
        col.wheel_target += delta_y / date_reel_tune::WHEEL;
        if !col.spec.cyclic {
            let max_i = col.spec.labels.len().saturating_sub(1) as f32;
            col.wheel_target = col.wheel_target.clamp(0.0, max_i);
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.clock += dt;
        let mut moving = false;
        if self.intro_playing {
            self.intro_t += dt;
            let max_reveal = (self.columns.len().saturating_sub(1) as f32)
                * date_reel_tune::STAGGER
                + date_reel_tune::REVEAL_DURATION;
            if self.intro_t < max_reveal {
                moving = true;
            } else {
                self.intro_playing = false;
            }
        }

        for col in &mut self.columns {
            match col.motion {
                ReelMotionKind::Rest | ReelMotionKind::Drag => {}
                ReelMotionKind::Glide => {
                    if col.wait > 0.0 {
                        col.wait -= dt;
                        moving = true;
                        continue;
                    }
                    let left = (col.target as f32 - col.pos) * (-col.rate * dt).exp();
                    col.pos = col.target as f32 - left;
                    col.spring.v = col.rate * left;
                    if left.abs() < 0.002 {
                        col.pos = col.target as f32;
                        rest_column(col);
                    } else {
                        moving = true;
                    }
                }
                ReelMotionKind::Wheel => {
                    col.wheel_idle += dt;
                    let count = col.spec.labels.len().max(1) as i32;
                    if col.wheel_idle > 0.15 {
                        let i = col.wheel_target.round() as i32;
                        col.wheel_target = if col.spec.cyclic {
                            i as f32
                        } else {
                            i.clamp(0, count - 1) as f32
                        };
                    }
                    let m = col
                        .spring
                        .step(col.wheel_target, date_reel_tune::WHEEL_SPRING, dt);
                    col.pos = col.spring.x;
                    if !m && col.wheel_idle > 0.15 {
                        col.target = col.wheel_target.round() as i32;
                        rest_column(col);
                    } else {
                        moving = true;
                    }
                }
                ReelMotionKind::Spring => {
                    if col.wait > 0.0 {
                        col.wait -= dt;
                        moving = true;
                        continue;
                    }
                    let m = col.spring.step(col.target as f32, col.pace, dt);
                    col.pos = col.spring.x;
                    if m {
                        moving = true;
                    } else {
                        rest_column(col);
                    }
                }
            }
        }
        moving
    }

    /// Projected visible rows for column `col_idx` (`glass-date-reel.tsx:305-336`).
    pub fn rows(&self, col_idx: usize) -> Vec<ReelRowDraw> {
        let Some(col) = self.columns.get(col_idx) else {
            return Vec::new();
        };
        let n = col.spec.labels.len() as i32;
        if n == 0 {
            return Vec::new();
        }
        let r = date_reel_tune::RADIUS * date_reel_tune::ROW;
        let d = date_reel_tune::DEPTH * r;
        let base = col.pos.round() as i32;
        let mut out = Vec::with_capacity((date_reel_tune::SIDE * 2 + 1) as usize);
        for k in -date_reel_tune::SIDE..=date_reel_tune::SIDE {
            let i = base + k;
            if !col.spec.cyclic && (i < 0 || i >= n) {
                continue;
            }
            let off = i as f32 - col.pos;
            let theta = off * date_reel_tune::ANGLE;
            if theta.abs() >= std::f32::consts::FRAC_PI_2 - 1e-3 {
                continue;
            }
            let cos = theta.cos();
            let p = d / (d + r * (1.0 - cos));
            let idx = mod_i32(i, n) as usize;
            out.push(ReelRowDraw {
                index: idx,
                label: col.spec.labels[idx].clone(),
                y_offset: r * theta.sin(),
                scale_x: p,
                scale_y: p * cos,
                drum_opacity: cos.max(0.0).powf(date_reel_tune::FADE),
            });
        }
        out
    }
}

fn rest_column(col: &mut ReelColumnState) {
    col.motion = ReelMotionKind::Rest;
    col.spring.v = 0.0;
    if col.spec.cyclic {
        let n = col.spec.labels.len().max(1) as i32;
        let wrapped = mod_i32(col.target, n);
        col.pos += (wrapped - col.target) as f32;
        col.target = wrapped;
    }
    col.spring.x = col.pos;
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 144.0;

    #[test]
    fn action_button_merges_droplet_swells_on_success_and_resets() {
        let mut m = ActionButtonMotion::new(1.0);
        let body = [40.0, 40.0, 220.0, 48.0];
        assert_eq!(m.state(), ActionState::Idle);
        assert!((m.droplet_apart() - 1.0).abs() < 1e-4);

        m.trigger(0.4);
        assert_eq!(m.state(), ActionState::Pending);
        for _ in 0..80 {
            m.step(body, 170.0, 8, Pointer::default(), DT);
        }
        assert_eq!(m.state(), ActionState::Success);
        assert!(
            m.droplet_apart() < 0.05,
            "droplet should stay merged in Pending/Success"
        );
        // Success swell should raise bend_scale > 1.0 while pulse_hold is active.
        for _ in 0..10 {
            m.step(body, 170.0, 8, Pointer::default(), DT);
        }
        assert!(m.bend_scale(170.0) > 1.02);
        // Auto-reset splits droplet back apart after 1.0 s.
        for _ in 0..220 {
            m.step(body, 220.0, 8, Pointer::default(), DT);
        }
        assert_eq!(m.state(), ActionState::Idle);
        assert!(m.droplet_apart() > 0.9);
    }

    #[test]
    fn action_button_hover_does_not_spread_or_clip_droplet() {
        let mut m = ActionButtonMotion::new(0.0);
        let body = [40.0, 40.0, 260.0, 48.0];
        let rest_lens = m.lens(body, None, [0.9; 3]);
        let rest_dx = rest_lens.droplet.expect("droplet at rest")[0];
        let hover = Pointer {
            at: Some([body[0] + 100.0, body[1] + 24.0]),
            down: false,
        };
        for _ in 0..30 {
            m.step(body, body[2], 8, hover, DT);
            let l = m.lens(body, None, [0.9; 3]);
            let [dx, dr, _] = l.droplet.expect("droplet on hover");
            assert!(
                (dx - rest_dx).abs() < 3.5,
                "hover shifted droplet too far: rest={rest_dx}, hover={dx}"
            );
            assert!(
                l.cx + dx + dr <= l.width - 1.0,
                "droplet right edge clipped: cx+dx+dr={} > width={}",
                l.cx + dx + dr,
                l.width
            );
            assert!(
                l.cx + l.body_x - l.hx >= 1.0,
                "body left edge clipped: cx+body_x-hx={}",
                l.cx + l.body_x - l.hx
            );
        }
    }

    #[test]
    fn slide_to_confirm_drags_commits_collapses_and_reopens() {
        let mut s = SlideToConfirmMotion::new([0.2, 0.57, 1.0], 0.25, 2.0);
        let (w, h) = (320.0, 48.0);
        assert!(s.begin_drag(24.0, h));
        // Drag past end -> commits immediately.
        s.update_drag(310.0, w, h);
        for _ in 0..120 {
            s.step(w, h, DT);
            if s.state() == SlideState::Success {
                break;
            }
        }
        assert_eq!(s.state(), SlideState::Success);
        for _ in 0..70 {
            s.step(w, h, DT);
        }
        let f = s.frame(w, h);
        assert!(f.track_left > 240.0, "track should collapse into thumb");
        assert!(
            f.morph_k > 0.9,
            "chevron should morph into check, got {}",
            f.morph_k
        );
        assert!(
            f.dissolve > 0.9,
            "disc should dissolve into fill colour, got {}",
            f.dissolve
        );
        // Auto-reset reopens track and returns thumb home.
        for _ in 0..360 {
            s.step(w, h, DT);
        }
        assert_eq!(s.state(), SlideState::Idle);
        assert!(s.frame(w, h).thumb_x.abs() < 2.0);
    }

    #[test]
    fn date_reel_intro_flick_stretch_and_external_set() {
        let specs = vec![
            ReelColumnSpec {
                labels: (1..=12).map(|m| format!("M{m}")).collect(),
                cyclic: true,
            },
            ReelColumnSpec {
                labels: (2024..=2028).map(|y| y.to_string()).collect(),
                cyclic: false,
            },
        ];
        let mut r = DateReelMotion::new(specs, &[5, 2], true);
        for _ in 0..400 {
            r.step(DT);
        }
        assert_eq!(r.selected(), vec![5, 2]);

        // Drag non-cyclic year reel past its end -> rubber-band stretches but settles back inside bounds.
        r.begin_drag(1, 100.0);
        r.update_drag(-500.0);
        r.end_drag(-500.0, 120.0);
        for _ in 0..300 {
            r.step(DT);
        }
        assert_eq!(r.selected()[1], 4);

        // External set_values turns cyclic month reel the shortest way round.
        r.set_values(&[11, 0]);
        for _ in 0..300 {
            r.step(DT);
        }
        assert_eq!(r.selected(), vec![11, 0]);
    }
}
