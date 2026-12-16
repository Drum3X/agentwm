//! `GlassSlideToConfirm` physics, membrane/neck geometry, and thumb lens construction, ported 1:1
//! from `src/components/liquid-glass/glass-slide-to-confirm.tsx` and `engine.ts` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT.

use super::{
    button::{Pointer, lerp, smooth, step_press_light},
    lens::{Kind, Lens, Refraction, Rgb},
    tokens::{Motion, Spring, springs},
};

pub const OPTION_UNITS: f32 = 80.0;
pub const OPTICS: f32 = (OPTION_UNITS * 1.35) / 120.0;
pub const FLICK_SPEED: f32 = 600.0;
pub const FLICK_FROM: f32 = 0.5;
pub const FLICK_WINDOW: f32 = 0.080;
pub const SWELL: f32 = 0.12;
pub const STRETCH_W: f32 = 0.20;
pub const STRETCH_H: f32 = 0.12;
pub const TAIL: Motion = Motion {
    omega: 17.0,
    zeta: 0.8,
};
pub const NECK_SLOPE: f32 = 0.20;
pub const NECK_PINCH: f32 = 0.74;
pub const BULGE: f32 = 0.043;
pub const BULGE_REACH: f32 = 1.35;
pub const BULGE_SPEED: f32 = 0.80;
pub const MEMBRANE: Motion = Motion {
    omega: 24.0,
    zeta: 0.32,
};
pub const RUBBER_TRACK: f32 = 0.78;
pub const OVERFLOW: f32 = 16.0;
pub const WALL_GIVE: f32 = 0.75;
pub const SQUASH_RATE: f32 = 1.15;
pub const SQUASH: f32 = 0.20;
pub const SQUASH_TALL: f32 = 0.60;
pub const FILL_BULGE: f32 = 0.80;
pub const FILL_SHOWN: f32 = 6.0;
pub const HOLD_SECONDS: f32 = 0.9;
pub const HINT_EVERY: f32 = 4.2;
pub const SHIMMER_SECONDS: f32 = 2.0;
pub const SHIMMER_SPREAD: f32 = 2.0;
pub const SHIMMER_REACH: f32 = 0.75;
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
pub const SWAP: Motion = Motion {
    omega: 30.0,
    zeta: 1.0,
};
pub const SWAP_SCALE: f32 = 0.25;
pub const SWAP_BLUR: f32 = 4.0;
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

const GLOW_SMALL_AMOUNT: f32 = 3.55;
const GLOW_SMALL_STACK: f32 = 3.0;
const GLOW_SMALL_REACH: f32 = 0.7;
const GLOW_SMALL_SPREAD: f32 = 0.7;
const GLOW_HALO: f32 = 0.35;
const GLOW_BRIEF_HOLD: f32 = 0.05;
const GLOW_BRIEF_RISE: f32 = 90.0;
const GLOW_BRIEF_FADE: f32 = 11.0;
const GLOW_BRIEF_SPREAD: f32 = 10.0;

/// Lifecycle state of a `GlassSlideToConfirm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlideState {
    #[default]
    Idle,
    Pending,
    Success,
}

/// Active input driving the slide thumb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlideInput {
    #[default]
    None,
    Drag,
    Hold,
    Keys,
}

/// Keyboard commands accepted by `SlideToConfirm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideKey {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Hold,
}

/// Result of stepping [`SlideToConfirm`] by one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SlideStep {
    pub moving: bool,
    pub confirmed: bool,
}

/// Derived frame geometry and spring progress for painting and lens emission.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideLayout {
    pub d: f32,
    pub pad: f32,
    pub travel: f32,
    pub p: f32,
    pub c: f32,
    pub off: f32,
    pub squash: f32,
    pub shown: f32,
    pub back: f32,
    pub tail_at: f32,
    pub head_at: f32,
    pub gap: f32,
    pub shift: f32,
    pub lead: f32,
    pub stretch: f32,
    pub stretch_x: f32,
    pub stretch_y: f32,
    pub label_opacity: f32,
    pub amp: f32,
    pub reach: f32,
    pub track_left: f32,
    pub track_width: f32,
    pub fill_left: f32,
    pub fill_width: f32,
    pub fill_opacity: f32,
    pub status_opacity: f32,
    pub spin: f32,
    pub dissolve: f32,
    pub morph: f32,
    pub swap: f32,
    pub traveling: bool,
}

/// Pure physics and optics state for `GlassSlideToConfirm`.
#[derive(Debug, Clone, PartialEq)]
pub struct SlideToConfirm {
    input: SlideInput,
    locked: bool,
    arrived: bool,
    reopening: bool,
    homing: bool,
    drag_goal: f32,
    grab: f32,
    trail: Vec<(f32, f32)>,
    hold: f32,
    key_value: f32,
    nudged: bool,
    hint_timer: f32,
    clock: f32,
    was_down: bool,
    pointer_held: bool,
    x: Spring,
    tail: Spring,
    press: Spring,
    swell: Spring,
    collapse: Spring,
    spin: Spring,
    dissolve: Spring,
    morph: Spring,
    swap: Spring,
    pop_x: Spring,
    pop_y: Spring,
    light: Spring,
    light_at: [f32; 2],
    glow: Spring,
    glow_spread: Spring,
    glow_hold: f32,
    glow_level: f32,
    greeted: bool,
    traveling: bool,
    shown: f32,
}

impl Default for SlideToConfirm {
    fn default() -> Self {
        Self::new()
    }
}

impl SlideToConfirm {
    pub fn new() -> Self {
        Self {
            input: SlideInput::None,
            locked: false,
            arrived: false,
            reopening: false,
            homing: false,
            drag_goal: 0.0,
            grab: 0.0,
            trail: Vec::new(),
            hold: 0.0,
            key_value: 0.0,
            nudged: false,
            hint_timer: 0.0,
            clock: 0.0,
            was_down: false,
            pointer_held: false,
            x: Spring::default(),
            tail: Spring::default(),
            press: Spring::default(),
            swell: Spring::default(),
            collapse: Spring::default(),
            spin: Spring::default(),
            dissolve: Spring::default(),
            morph: Spring::default(),
            swap: Spring::default(),
            pop_x: Spring::default(),
            pop_y: Spring::default(),
            light: Spring::default(),
            light_at: [0.0; 2],
            glow: Spring::default(),
            glow_spread: Spring::default(),
            glow_hold: 0.0,
            glow_level: 0.0,
            greeted: false,
            traveling: false,
            shown: 0.0,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.input == SlideInput::Drag
    }

    pub fn is_traveling(&self) -> bool {
        self.traveling
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn is_reopening(&self) -> bool {
        self.reopening
    }

    pub fn is_homing(&self) -> bool {
        self.homing
    }

    pub fn nudged(&self) -> bool {
        self.nudged
    }

    pub fn thumb_x(&self) -> f32 {
        self.x.x
    }

    pub fn collapse_x(&self) -> f32 {
        self.collapse.x
    }

    pub fn dissolve_x(&self) -> f32 {
        self.dissolve.x
    }

    pub fn pop_velocity(&self) -> [f32; 2] {
        [self.pop_x.v, self.pop_y.v]
    }

    pub fn has_glow(&self) -> bool {
        self.glow.x > 0.004
    }

    pub fn light_x(&self) -> f32 {
        self.light.x
    }

    fn metrics(rect: [f32; 4]) -> (f32, f32, f32) {
        let [_, _, w, h] = rect;
        let d = (h - 8.0).max(1.0);
        let pad = (h - d) / 2.0;
        let travel = (w - h).max(1.0);
        (d, pad, travel)
    }

    fn commit(&mut self) {
        self.locked = true;
        self.input = SlideInput::None;
    }

    /// Reopens a confirmed track and returns the thumb home once `collapse.x <= REOPEN`.
    pub fn unlock(&mut self) {
        if !self.locked {
            return;
        }
        self.arrived = false;
        self.reopening = true;
        self.input = SlideInput::None;
    }

    /// Handles a key-down command when this slider has focus.
    pub fn key_down(
        &mut self,
        rect: [f32; 4],
        key: SlideKey,
        state: SlideState,
        disabled: bool,
    ) -> bool {
        if self.locked || disabled || state != SlideState::Idle {
            return false;
        }
        if self.input == SlideInput::Drag {
            return false;
        }
        let (_, _, travel) = Self::metrics(rect);
        if key == SlideKey::Hold {
            if self.input == SlideInput::Hold {
                return false;
            }
            self.nudged = true;
            self.input = SlideInput::Hold;
            self.hold = (self.x.x / travel).clamp(0.0, 1.0);
            self.light_at = [0.0, 0.0];
            return true;
        }

        let delta = match key {
            SlideKey::Right | SlideKey::Up => Some(0.1),
            SlideKey::Left | SlideKey::Down => Some(-0.1),
            SlideKey::PageUp => Some(0.25),
            SlideKey::PageDown => Some(-0.25),
            SlideKey::Home | SlideKey::End => None,
            SlideKey::Hold => unreachable!(),
        };

        self.nudged = true;
        self.key_value = match key {
            SlideKey::Home => 0.0,
            SlideKey::End => 1.0,
            _ => {
                let base = if self.input == SlideInput::Keys {
                    self.key_value
                } else {
                    0.0
                };
                (base + delta.unwrap_or(0.0)).clamp(0.0, 1.0)
            }
        };
        self.input = SlideInput::Keys;
        if self.key_value >= 0.999 {
            self.commit();
        } else if self.key_value <= 0.001 {
            self.input = SlideInput::None;
        }
        true
    }

    /// Cancels `Space` / `Enter` hold glide on key release.
    pub fn key_up(&mut self, key: SlideKey) -> bool {
        if self.input == SlideInput::Hold && key == SlideKey::Hold {
            self.input = SlideInput::None;
            true
        } else {
            false
        }
    }

    /// Cancels active keyboard hold/step input on focus loss.
    pub fn blur(&mut self) -> bool {
        if matches!(self.input, SlideInput::Hold | SlideInput::Keys) {
            self.input = SlideInput::None;
            true
        } else {
            false
        }
    }

    /// Steps pointer interaction, idle nudge, springs, and lifecycle by `dt` seconds.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        rect: [f32; 4],
        pointer: Pointer,
        state: SlideState,
        threshold: f32,
        hint: bool,
        fill: bool,
        has_custom_icon: bool,
        disabled: bool,
        dt: f32,
    ) -> SlideStep {
        let [rx, ry, _, h] = rect;
        let (d, pad, travel) = Self::metrics(rect);
        self.clock += dt;

        let usable = !self.locked && !disabled && state == SlideState::Idle;
        let began = pointer.down && !self.was_down;
        self.was_down = pointer.down;
        if !pointer.down {
            self.pointer_held = false;
        }

        if began
            && self.input != SlideInput::Drag
            && usable
            && let Some([px, py]) = pointer.at
            && py >= ry
            && py <= ry + h
        {
            let at = px - rx;
            let left = pad + self.x.x;
            if at >= left - 10.0 && at <= left + d + 10.0 {
                self.nudged = true;
                self.input = SlideInput::Drag;
                self.pointer_held = true;
                self.grab = at - self.x.x;
                self.drag_goal = self.x.x;
                self.trail.clear();
                self.trail.push((self.x.x, self.clock));
                let cx = rx + pad + self.shown + d / 2.0;
                let cy = ry + h / 2.0;
                self.light_at = [px - cx, py - cy];
            }
        }

        if self.input == SlideInput::Drag {
            if pointer.down {
                if disabled || state != SlideState::Idle {
                    self.input = SlideInput::None;
                    self.trail.clear();
                } else if let Some([px, _]) = pointer.at {
                    let next_goal = (px - rx) - self.grab;
                    if (next_goal - self.drag_goal).abs() > 1e-4 {
                        self.drag_goal = next_goal;
                        self.trail.push((self.drag_goal, self.clock));
                        while self.trail.len() > 2 && self.clock - self.trail[0].1 > FLICK_WINDOW {
                            self.trail.remove(0);
                        }
                        if self.drag_goal >= travel {
                            self.commit();
                        }
                    }
                }
            } else {
                if let Some([px, _]) = pointer.at {
                    let next_goal = (px - rx) - self.grab;
                    if (next_goal - self.drag_goal).abs() > 1e-4 {
                        self.drag_goal = next_goal;
                    }
                }
                let way = self.drag_goal.clamp(0.0, travel) / travel;
                let speed = if let Some(&(fx, ft)) = self.trail.first() {
                    let dt_t = self.clock - ft;
                    if dt_t > 0.0 && dt_t <= FLICK_WINDOW * 2.0 {
                        (self.drag_goal - fx) / dt_t
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                self.trail.clear();
                if pointer.at.is_some()
                    && (way >= threshold || (way >= FLICK_FROM && speed >= FLICK_SPEED))
                {
                    self.commit();
                } else {
                    self.input = SlideInput::None;
                }
            }
        }

        let mut goal = if self.locked { travel } else { 0.0 };
        match self.input {
            SlideInput::Drag => {
                goal = if self.drag_goal < 0.0 {
                    (pad * self.drag_goal) / (d / 2.0 - self.drag_goal)
                } else {
                    self.drag_goal.min(travel)
                };
            }
            SlideInput::Keys => {
                goal = self.key_value * travel;
            }
            SlideInput::Hold => {
                self.hold = (self.hold + dt / HOLD_SECONDS).min(1.0);
                goal = self.hold * travel;
                if self.hold >= 1.0 {
                    self.commit();
                }
            }
            SlideInput::None => {}
        }

        let hint_active = !self.nudged
            && hint
            && !self.locked
            && !disabled
            && state == SlideState::Idle
            && self.input == SlideInput::None;
        if hint_active {
            self.hint_timer += dt;
            if self.hint_timer >= HINT_EVERY {
                self.hint_timer -= HINT_EVERY;
                self.x.v = 8.0 * d;
            }
        } else {
            self.hint_timer = 0.0;
        }

        let following = matches!(self.input, SlideInput::Drag | SlideInput::Hold);
        if self.input != SlideInput::None {
            self.homing = false;
        }
        let thumb_motion = if following {
            springs::DRAG
        } else if self.homing {
            HOME
        } else {
            springs::SLIDE
        };
        let a = self.x.step(goal, thumb_motion, dt);
        if !a {
            self.homing = false;
        }
        let open = following || (self.x.x - goal).abs() > d * 0.06;
        let b = self
            .press
            .step(if open { 1.0 } else { 0.0 }, springs::PRESS, dt);
        let landing = self.locked && self.input == SlideInput::None && !fill && self.press.x > 0.5;
        self.traveling = open || landing;
        let c = self.tail.step(self.x.x, TAIL, dt);
        let e = self
            .swell
            .step(if following { 1.0 } else { 0.0 }, MEMBRANE, dt);
        let moving = a || b || c || e;

        let push = if self.input == SlideInput::Drag {
            0.0
        } else {
            (-self.x.x).max(0.0)
        };
        let squash = (SQUASH_RATE * push / d).min(SQUASH);
        self.shown = self.x.x.max(-(pad + (d / 2.0) * squash));

        let mut confirmed_now = false;
        if self.locked && !self.arrived && !self.reopening && (self.x.x - travel).abs() <= d * 0.06
        {
            self.arrived = true;
            self.nudged = true;
            confirmed_now = true;
        }

        let target = if self.arrived { 1.0 } else { 0.0 };
        let closing = self.collapse.step(target, DRAW, dt);

        let mut freed = false;
        if self.reopening && self.collapse.x <= REOPEN {
            self.reopening = false;
            self.locked = false;
            freed = true;
            self.homing = true;
        }

        let confirmed = state == SlideState::Success
            && self.input == SlideInput::None
            && self.collapse.x > DRAWN;
        if confirmed && !self.greeted {
            self.pop_x.v += POP_KICK_X;
            self.pop_y.v += POP_KICK_Y;
            if self.glow.x < 0.08 {
                self.glow_spread = Spring::default();
            }
            self.glow_level = (self.glow.x.max(0.0) + 1.0).min(GLOW_SMALL_STACK);
            self.glow_hold = GLOW_BRIEF_HOLD;
        }
        self.greeted = confirmed;

        let spin_goal = if state == SlideState::Pending && self.collapse.x > SPIN_AT {
            1.0
        } else {
            0.0
        };
        let dissolve_goal = if confirmed
            || (state != SlideState::Success && self.dissolve.x > 0.5 && self.collapse.x > REFORM)
        {
            1.0
        } else {
            0.0
        };
        let morph_goal = if confirmed { 1.0 } else { 0.0 };

        let sa = self
            .spin
            .step(spin_goal, if spin_goal > 0.5 { SPIN } else { DISSOLVE }, dt);
        let sb = self.dissolve.step(dissolve_goal, DISSOLVE, dt);
        let sc = self.morph.step(morph_goal, MORPH, dt);
        let se = self.swap.step(
            dissolve_goal,
            if has_custom_icon { SWAP } else { DISSOLVE },
            dt,
        );
        let sf = self.pop_x.step(0.0, springs::HOVER_X, dt);
        let sg = self.pop_y.step(0.0, springs::HOVER_Y, dt);
        let marking = sa || sb || sc || se || sf || sg;

        let lit_down = self.pointer_held || self.input == SlideInput::Hold;
        let light_moving = step_press_light(&mut self.light, lit_down, dt);

        let glow_lit = self.glow_hold > 0.0;
        let holding_glow = self.glow_hold > 0.0;
        self.glow_hold = (self.glow_hold - dt).max(0.0);
        let ga = self.glow.step(
            if glow_lit { self.glow_level } else { 0.0 },
            Motion {
                omega: if glow_lit {
                    GLOW_BRIEF_RISE
                } else {
                    GLOW_BRIEF_FADE
                },
                zeta: 1.0,
            },
            dt,
        );
        let gb = self.glow_spread.step(
            if glow_lit || self.glow.x > 0.004 {
                1.0
            } else {
                0.0
            },
            Motion {
                omega: GLOW_BRIEF_SPREAD,
                zeta: 1.0,
            },
            dt,
        );
        let glow_moving = holding_glow || ga || (gb && self.glow.x > 0.004);

        SlideStep {
            moving: moving
                || closing
                || marking
                || freed
                || light_moving
                || glow_moving
                || hint_active
                || self.input == SlideInput::Hold,
            confirmed: confirmed_now,
        }
    }

    /// Computes exact frame layout parameters for `rect` (`[x, y, w, h]`).
    pub fn geometry(&self, rect: [f32; 4], fill_enabled: bool, lens_on: bool) -> SlideLayout {
        let [rx, _, w, h] = rect;
        let (d, pad, travel) = Self::metrics(rect);
        let r = d / 2.0;
        let p = (self.x.x / travel).clamp(0.0, 1.0);
        let c = self.collapse.x.clamp(0.0, 1.0);
        let off = c * travel;

        let push = if self.input == SlideInput::Drag {
            0.0
        } else {
            (-self.x.x).max(0.0)
        };
        let squash = (SQUASH_RATE * push / d).min(SQUASH);
        let shown = self.x.x.max(-(pad + r * squash));
        let back = (shown + r * squash).min(0.0);
        let tail_at = (self.tail.x - off - back).max(0.0);
        let head_at = (shown - off - back).max(0.0);
        let gap = head_at - tail_at;
        let shift = 12.0 * p;
        let speed = (self.x.v.abs() / (22.0 * d)).clamp(0.0, 1.0);
        let lead = (WALL_GIVE * pad.min((-shown).max(0.0))).min(OVERFLOW);
        let stretch = (RUBBER_TRACK * (shown - travel).max(0.0)).min(OVERFLOW);
        let stretch_x = (1.0 + STRETCH_W * speed) * (1.0 - squash) * (1.0 + POP * self.pop_x.x);
        let stretch_y =
            (1.0 - STRETCH_H * speed) * (1.0 + SQUASH_TALL * squash) * (1.0 + POP * self.pop_y.x);
        let label_opacity = (1.0 - 0.7 * p) * (1.0 - smooth(0.0, 1.0 / 3.0, c));
        let amp = self.swell.x.max(0.0) * BULGE * h * (1.0 + BULGE_SPEED * speed);
        let reach = (BULGE_REACH * d) / 2.0;

        let out = tail_at.max(head_at) - 0.5;
        let fill_opacity = if fill_enabled {
            lerp(
                if lens_on {
                    self.press.x.clamp(0.0, 1.0)
                } else {
                    0.0
                },
                1.0,
                (out / FILL_SHOWN).clamp(0.0, 1.0),
            )
        } else {
            0.0
        };

        SlideLayout {
            d,
            pad,
            travel,
            p,
            c,
            off,
            squash,
            shown,
            back,
            tail_at,
            head_at,
            gap,
            shift,
            lead,
            stretch,
            stretch_x,
            stretch_y,
            label_opacity,
            amp,
            reach,
            track_left: rx + off - lead,
            track_width: w - off + lead + stretch,
            fill_left: rx + pad + off + back,
            fill_width: tail_at.max(head_at) + d,
            fill_opacity,
            status_opacity: smooth(0.5, 1.0, c),
            spin: self.spin.x.clamp(0.0, 1.0),
            dissolve: self.dissolve.x.clamp(0.0, 1.0),
            morph: self.morph.x.clamp(0.0, 1.0),
            swap: self.swap.x.clamp(0.0, 1.0),
            traveling: self.traveling,
        }
    }

    /// Builds the `over: true`, `fixed_color: true`, `Kind::Surface` glass thumb lens.
    pub fn lens(
        &self,
        rect: [f32; 4],
        surface: Rgb,
        fill_bg: Rgb,
        state: SlideState,
        mirror: bool,
    ) -> Lens {
        let [rx, ry, w, h] = rect;
        let g = self.geometry(rect, true, true);
        let p = self.press.x.clamp(-0.12, 1.15);
        let pc = self.press.x.clamp(0.0, 1.0);
        let frost = 1.0 - pc;
        let spill = if state != SlideState::Idle { 72.0 } else { 0.0 };
        let pad_x = (g.d * 0.75 + 12.0).round() + OVERFLOW + spill;
        let pad_top = (g.d * 0.3 + 6.0).round() + spill;
        let pad_bottom = (g.d * 1.1 + 8.0).round() + spill;
        let cx = g.pad + g.shown + g.d / 2.0;

        let mut lens = Lens::button(rx, ry, w, h, None, surface);
        lens.kind = Kind::Surface;
        lens.fixed_color = true;
        lens.over = true;
        lens.left = rx - pad_x;
        lens.top = ry - pad_top;
        lens.width = w + 2.0 * pad_x;
        lens.height = h + pad_top + pad_bottom;
        lens.unit = g.d / OPTION_UNITS;
        lens.cx = pad_x + cx;
        lens.cy = pad_top + h / 2.0;
        lens.hx = (g.d / 2.0) * (1.0 + SWELL * p) * g.stretch_x;
        lens.hy = (g.d / 2.0) * (1.0 + SWELL * p) * g.stretch_y;
        lens.radius = 999.0;
        lens.body_x = 0.0;
        lens.bevel = lerp(OPTION_UNITS * 0.42, 62.0 * OPTICS, pc);
        lens.band = None;
        lens.shadow = 0.12 * lerp(0.55, 1.0, pc);
        lens.shadow_softness = 34.0 * OPTICS * lerp(0.6, 1.0, pc);
        lens.shadow_offset = 22.0 * OPTICS * lerp(0.5, 1.0, pc);
        lens.strength = 1.0;
        lens.color = [0, 1, 2].map(|i| lerp(1.0, fill_bg[i], g.dissolve));
        lens.surface = surface;
        lens.edge_clear = 0.0;
        lens.refraction = Some(Refraction {
            refract: lerp(6.0, 37.0, pc) * OPTICS * lerp(0.06, 1.0, pc),
            magnify: 0.12 * pc,
            dispersion: 0.12 * pc,
            blur_center: lerp(0.35, 4.0, frost),
            blur_edge: lerp(2.2, 4.0, frost),
            frost,
            blur: 0.0,
            blur_mix: 1.0,
            radial: 0.0,
        });
        lens.cursor_light = true;
        lens.reflection = mirror.then_some(g.d);
        let shine = self.light.x.clamp(0.0, 1.0);
        if shine > 0.0 {
            lens.light = Some(lens.press_light(self.light_at[0], self.light_at[1], shine));
        }
        if self.glow.x > 0.004 {
            let far = self.glow_spread.x.clamp(0.0, 1.0);
            let reach = g.d * (GLOW_SMALL_REACH + GLOW_SMALL_SPREAD * far);
            lens.glow = Some([0.0, 0.0, reach, self.glow.x.max(0.0) * GLOW_SMALL_AMOUNT]);
            lens.glow_halo = Some([1.0, GLOW_HALO]);
        }
        lens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: [f32; 4] = [40.0, 20.0, 256.0, 96.0];

    #[test]
    fn hit_test_gates_to_thumb_vertical_and_horizontal_tolerance() {
        let mut s = SlideToConfirm::new();
        // Press far to the right on the track -> ignored.
        s.step(
            RECT,
            Pointer {
                at: Some([220.0, 68.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        assert!(!s.is_dragging());

        // Release, then press outside vertically -> ignored.
        s.step(
            RECT,
            Pointer {
                at: Some([60.0, 15.0]),
                down: false,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        s.step(
            RECT,
            Pointer {
                at: Some([60.0, 15.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        assert!(!s.is_dragging());

        // Release, then press on thumb (+10 px tolerance) -> starts drag.
        s.step(
            RECT,
            Pointer {
                at: Some([138.0, 68.0]),
                down: false,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        s.step(
            RECT,
            Pointer {
                at: Some([138.0, 68.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        assert!(s.is_dragging());
    }

    #[test]
    fn early_release_springs_back_home_and_full_drag_commits_immediately() {
        let mut s = SlideToConfirm::new();
        // Start drag at thumb centre (40 + 4 + 44 = 88).
        s.step(
            RECT,
            Pointer {
                at: Some([88.0, 68.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        assert!(s.is_dragging());
        // Drag 40 px (< 0.5 travel) slowly and release.
        for i in 1..=10 {
            s.step(
                RECT,
                Pointer {
                    at: Some([88.0 + i as f32 * 4.0, 68.0]),
                    down: true,
                },
                SlideState::Idle,
                0.9,
                false,
                true,
                false,
                false,
                0.02,
            );
        }
        let rel = s.step(
            RECT,
            Pointer {
                at: Some([128.0, 68.0]),
                down: false,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            0.02,
        );
        assert!(!rel.confirmed);
        assert!(!s.is_locked());
        assert!(!s.is_dragging());

        // Settle back to 0.
        for _ in 0..90 {
            s.step(
                RECT,
                Pointer::default(),
                SlideState::Idle,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
        }
        assert!(s.thumb_x().abs() < 0.5);

        // Now drag all the way to travel (160 px) while pointer stays down -> immediate commit!
        s.step(
            RECT,
            Pointer {
                at: Some([88.0, 68.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        let mut confirmed = false;
        for i in 1..=25 {
            let x_pos = (88.0 + i as f32 * 16.0).min(88.0 + 170.0);
            let st = s.step(
                RECT,
                Pointer {
                    at: Some([x_pos, 68.0]),
                    down: true,
                },
                SlideState::Idle,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
            confirmed |= st.confirmed;
        }
        assert!(s.is_locked(), "full drag commits while pointer still down");
        assert!(confirmed, "arrival triggers confirm");
        assert!(
            s.light_x() > 0.5,
            "press light stays active after commit while pointer is still held: {}",
            s.light_x()
        );
        // Releasing pointer lets press light fade out.
        for _ in 0..40 {
            s.step(
                RECT,
                Pointer {
                    at: Some([258.0, 68.0]),
                    down: false,
                },
                SlideState::Pending,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
        }
        assert!(s.light_x() < 0.05, "press light fades after pointer up");
    }

    #[test]
    fn flick_past_half_at_high_speed_commits_on_release() {
        let mut s = SlideToConfirm::new();
        // Start drag at 88.0.
        s.step(
            RECT,
            Pointer {
                at: Some([88.0, 68.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        // Move quickly: 95 px in 48 ms (~1980 px/s >= 600 px/s), past 0.5 * 160 = 80 px.
        s.step(
            RECT,
            Pointer {
                at: Some([88.0 + 45.0, 68.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            0.024,
        );
        s.step(
            RECT,
            Pointer {
                at: Some([88.0 + 95.0, 68.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            0.024,
        );
        // Release before threshold (95/160 = 0.59 < 0.9), but speed > 600 px/s -> commits!
        s.step(
            RECT,
            Pointer {
                at: Some([88.0 + 95.0, 68.0]),
                down: false,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            0.016,
        );
        assert!(s.is_locked(), "flick should lock and commit");
    }

    #[test]
    fn membrane_bulge_and_neck_pinch_geometry_respond_to_drag() {
        let mut s = SlideToConfirm::new();
        s.step(
            RECT,
            Pointer {
                at: Some([88.0, 68.0]),
                down: true,
            },
            SlideState::Idle,
            0.9,
            false,
            true,
            false,
            false,
            1.0 / 60.0,
        );
        for i in 1..=6 {
            s.step(
                RECT,
                Pointer {
                    at: Some([88.0 + i as f32 * 18.0, 68.0]),
                    down: true,
                },
                SlideState::Idle,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
        }
        let g = s.geometry(RECT, true, true);
        assert!(
            g.amp > 1.0,
            "membrane should bulge while dragged: {}",
            g.amp
        );
        assert!(g.gap > 0.5, "thumb should pull ahead of tail: {}", g.gap);
        assert!(
            g.fill_opacity > 0.5,
            "fill should be visible: {}",
            g.fill_opacity
        );
    }

    #[test]
    fn confirm_lifecycle_pop_glow_halo_reopen_and_landing_squash() {
        let mut s = SlideToConfirm::new();
        assert!(s.key_down(RECT, SlideKey::End, SlideState::Idle, false));
        let mut state = SlideState::Idle;
        for _ in 0..40 {
            let st = s.step(
                RECT,
                Pointer::default(),
                state,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
            if st.confirmed {
                state = SlideState::Pending;
            }
        }
        assert_eq!(state, SlideState::Pending);
        // Step collapse until > 0.6 -> spinner appears.
        for _ in 0..20 {
            s.step(
                RECT,
                Pointer::default(),
                state,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
        }
        let g_pend = s.geometry(RECT, true, true);
        assert!(g_pend.spin > 0.1, "spinner should appear while pending");

        // Resolve to Success and let collapse pass DRAWN (0.99).
        state = SlideState::Success;
        let mut saw_glow = false;
        let mut saw_pop = false;
        for _ in 0..45 {
            s.step(
                RECT,
                Pointer::default(),
                state,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
            if s.has_glow() {
                saw_glow = true;
            }
            let g = s.geometry(RECT, true, true);
            if g.stretch_x > 1.01 {
                saw_pop = true;
            }
        }
        assert!(saw_glow, "success should trigger GLOW_SMALL/GLOW_BRIEF");
        assert!(saw_pop, "success should kick pop_x/pop_y");
        let lens = s.lens(RECT, [0.1; 3], [0.2, 0.57, 1.0], state, true);
        assert!(lens.over);
        assert!(lens.fixed_color);
        assert_eq!(lens.kind, Kind::Surface);
        assert_eq!(lens.reflection, Some(88.0));
        if lens.glow.is_some() {
            assert_eq!(lens.glow_halo, Some([1.0, 0.35]));
        }

        // Unlock: track opens first, then thumb flies home and squashes into start wall.
        s.unlock();
        state = SlideState::Idle;
        assert!(s.is_reopening());
        let mut saw_homing = false;
        let mut saw_squash = false;
        for _ in 0..120 {
            s.step(
                RECT,
                Pointer::default(),
                state,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
            if s.is_homing() {
                saw_homing = true;
            }
            let g = s.geometry(RECT, true, true);
            if g.squash > 0.005 {
                saw_squash = true;
            }
        }
        assert!(saw_homing, "thumb should home once collapse <= REOPEN");
        assert!(saw_squash, "landing against start should squash thumb");
    }

    #[test]
    fn hint_nudges_periodically_and_keyboard_step_and_hold_work() {
        let mut s = SlideToConfirm::new();
        for _ in 0..255 {
            s.step(
                RECT,
                Pointer::default(),
                SlideState::Idle,
                0.9,
                true,
                true,
                false,
                false,
                1.0 / 60.0,
            );
        }
        assert!(s.thumb_x() > 1.0, "idle hint should nudge thumb after 4.2s");

        // Step keys: +0.25 (PageUp) and +0.1 (Right).
        let mut s2 = SlideToConfirm::new();
        assert!(s2.key_down(RECT, SlideKey::PageUp, SlideState::Idle, false));
        for _ in 0..40 {
            s2.step(
                RECT,
                Pointer::default(),
                SlideState::Idle,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
        }
        assert!((s2.thumb_x() - 40.0).abs() < 2.0, "0.25 * 160 = 40 px");

        // Hold Space/Enter for 0.9s -> commits; releasing early cancels.
        let mut s3 = SlideToConfirm::new();
        assert!(s3.key_down(RECT, SlideKey::Hold, SlideState::Idle, false));
        for _ in 0..20 {
            s3.step(
                RECT,
                Pointer::default(),
                SlideState::Idle,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
        }
        assert!(!s3.is_locked());
        assert!(s3.key_up(SlideKey::Hold));
        // Re-hold until completion.
        assert!(s3.key_down(RECT, SlideKey::Hold, SlideState::Idle, false));
        for _ in 0..70 {
            s3.step(
                RECT,
                Pointer::default(),
                SlideState::Idle,
                0.9,
                false,
                true,
                false,
                false,
                1.0 / 60.0,
            );
        }
        assert!(s3.is_locked());
    }
}
