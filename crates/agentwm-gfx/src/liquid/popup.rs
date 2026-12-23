//! Popups in liquid glass: stretching (`Opening::Stretch` for Select and Dropdown Menu),
//! morphing (`Opening::Morph` for Popover), and growing (`Opening::Grow` for Menu). Ported from
//! `glass-popup.tsx` and `GOOEY`/`MORPH`/`MENU`/`GLOW` in `engine.ts` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT. Lengths are logical pixels.

use super::{
    button::{Pointer, rubber_band},
    lens::{Blob, BlobMaterial, Kind, Lens, Refraction, Rgb, Tune, cohesion_softness},
    tokens::{DESIGN_HEIGHT, Motion, Spring, springs},
};

/// How the popup surface opens out of its control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Opening {
    /// Stretches out of the control with a gooey neck that snaps (Select, Dropdown Menu).
    #[default]
    Stretch,
    /// The control morphs into the surface over itself (Popover).
    /// `from_bottom: true` means `way = -1` (control thrown up, popover comes up from below).
    Morph { from_bottom: bool },
    /// One shape: the control's outline is thrown toward the surface and swells into it (Menu).
    Grow,
}

/// Panel content transform and clip on the current frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContentView {
    /// Overall opacity of the panel content (0..1).
    pub opacity: f32,
    /// Translation of the panel content from its resting box (logical px).
    pub offset: [f32; 2],
    /// Scale `[sx, sy]` of the panel content around its resting centre.
    pub scale: [f32; 2],
    /// Rounded clip rectangle `(rect, radius)` in window coordinates while the glass is
    /// smaller than the content, or `None` once settled.
    pub clip: Option<([f32; 4], f32)>,
}

/// GOOEY constants from `engine.ts`.
pub mod gooey {
    pub const WEIGHT: f32 = 6.0;
    pub const OPEN_SPEED: f32 = 11.0;
    pub const OPEN_DAMPING: f32 = 1.0;
    pub const CLOSE_SPEED: f32 = 26.0;
    pub const DETACH_AT: f32 = 0.1;
    pub const SNAP_SPEED: f32 = 5.6;
    pub const NECK_SOFTNESS: f32 = 50.0;
    pub const NECK_PULL: f32 = 11.0;
    pub const KICK: f32 = 6.0;
    pub const RECOIL_SPEED: f32 = 4.0;
    pub const RECOIL_DAMPING: f32 = 1.0;
    pub const TRIGGER_JOLT: f32 = 0.0;
    pub const PANEL_JOLT: f32 = 0.0;
    pub const TRIGGER_SAG: f32 = 6.0;
    pub const ITEMS_AT: f32 = 0.85;
    pub const ITEMS_GAP: f32 = 0.06;
    pub const ITEMS_FADE: f32 = 0.22;
    pub const SMALL_NECK_SOFTNESS: f32 = 14.0;
    pub const SMALL_EDGE_FADE: f32 = 1.0;
    pub const SMALL_EDGE_REACH: f32 = 0.5;
    pub const SMALL_NECK: f32 = 0.6;
    pub const SMALL_NECK_WIDE: f32 = 1.2;
}

/// MORPH constants from `engine.ts` (Popover).
pub mod morph {
    pub const OPEN_SPEED: f32 = 30.0;
    pub const OPEN_DAMPING: f32 = 1.0;
    pub const CROSS_SPEED: f32 = 16.0;
    pub const CROSS_DAMPING: f32 = 0.58;
    pub const PINCH: f32 = 0.0;
    pub const CALM_SPEED: f32 = 12.0;
    pub const CLOSE_PACE: f32 = 1.7;
    pub const LABEL_OUT: f32 = 0.02;
    pub const CONTENT_FADE: f32 = 0.75;
    pub const ZOOM: f32 = 1.0;
    pub const GOOEY: f32 = 0.0;
    pub const SOFTNESS: f32 = 40.0;
    pub const SEED: f32 = 1.0;
    pub const CORNERS_FROM: f32 = 0.3;
    pub const WEIGHT: f32 = 8.0;
    pub const KICK: f32 = 8.0;
    pub const SWING_SPEED: f32 = 17.5;
    pub const SWING_DAMPING: f32 = 0.6;
    pub const THROW: f32 = 80.0;
    pub const OPEN_DELAY: f32 = 0.1;
    pub const DROP: f32 = 60.0;
    pub const DROP_DELAY: f32 = 0.2;
    pub const DROP_SPEED: f32 = 9.0;
    pub const DROP_DAMPING: f32 = 1.0;
    pub const CLOSE_DELAY: f32 = 0.0;
    pub const CLOSE_SOFT: bool = true;
    pub const CLOSE_SPEED: f32 = 14.0;
    pub const CLOSE_FADE: f32 = 0.12;
    pub const CLOSE_GLOW_REACH: f32 = 1.0;
    pub const FROST_FROM: f32 = 0.0;
    pub const FROST_TO: f32 = 0.05;
}

/// MENU constants from `engine.ts` (`opening: 'grow'`).
pub mod menu {
    pub const OPEN: f32 = 0.94;
    pub const OPEN_BOUNCE: f32 = 0.18;
    pub const CLOSE: f32 = 0.56;
    pub const CLOSE_BOUNCE: f32 = 0.1;
    pub const REACH: f32 = 0.43;
    pub const REACH_BOUNCE: f32 = 0.47;
    pub const SIZE: f32 = 0.33;
    pub const SIZE_BOUNCE: f32 = 0.0;
    pub const REACH_ACROSS: f32 = 0.54;
    pub const REACH_ACROSS_BOUNCE: f32 = 0.28;
    pub const SIZE_ACROSS: f32 = 0.58;
    pub const SIZE_ACROSS_BOUNCE: f32 = 0.2;
    pub const ROUND: f32 = 0.5;
    pub const ROUND_FROM: f32 = 0.55;
    pub const ROUND_UNTIL: f32 = 0.85;
    pub const LABEL_FROM: f32 = 0.01;
    pub const LABEL_TO: f32 = 0.12;
    pub const CONTENT_FROM: f32 = 0.3;
    pub const CONTENT_TO: f32 = 0.7;
    pub const CLOSE_FADE: f32 = 0.12;
    pub const CONTENT_ZOOM: f32 = 0.22;
    pub const CONTENT_ZOOM_FROM: f32 = 0.45;
    pub const FROST_FROM: f32 = 0.0;
    pub const FROST_TO: f32 = 0.3;
}

/// CARD and LINE constants from `glass-popup.tsx`.
pub mod surface_style {
    pub const TINT: f32 = 0.6;
    pub const BLUR: f32 = 10.25;
    pub const FROST_MIX: f32 = 0.89;
    pub const FROST_EDGE: f32 = 1.15;
    pub const SATURATION: f32 = 1.5;
    pub const BEND_CURVE: f32 = 12.0;
    pub const BEND_DEPTH: f32 = 0.7;
    pub const LINE_ALPHA_LIGHT: f32 = 0.08;
    pub const LINE_ALPHA_DARK: f32 = 0.79;
    pub const LINE_WIDTH: f32 = 0.3;
}

const ATTACH: Motion = Motion {
    omega: 28.0,
    zeta: 1.0,
};
const LET_GO: Motion = Motion {
    omega: 16.0,
    zeta: 1.0,
};
const NEAR_EDGE: f32 = 0.3;
const LIST_OUT: f32 = 0.07;
const SETTLE: f32 = 0.16;

const PRESS_SCALE: f32 = 1.08;
const HOVER_SCALE: f32 = 1.04;
const HOVER_GROW: f32 = 0.08;
const MAX_GROW_PX: f32 = 6.0;

const LIGHT_RISE: f32 = 0.24;
const LIGHT_RISE_BOUNCE: f32 = 0.2;
const LIGHT_FADE: f32 = 0.42;

const PAD: f32 = 28.0;
const PAD_BOTTOM: f32 = 56.0;

mod pull {
    pub const SMALL_UNTIL: f32 = 72.0;
    pub const SMALL_REACH: f32 = 4.0;
    pub const SMALL_REACH_PER_PX: f32 = 0.15;
    pub const REACH: f32 = 3.0;
    pub const REACH_PER_PX: f32 = 0.04;
    pub const REACH_MAX: f32 = 10.0;
    pub const RESISTANCE: f32 = 0.55;
    pub const FOLLOW: f32 = 0.18;
    pub const FOLLOW_PER_PX: f32 = 5e-4;
    pub const RELEASE: f32 = 0.5;
    pub const RELEASE_BOUNCE: f32 = 0.42;
    pub const STRETCH: f32 = 0.5;
    pub const STRETCH_PER_SPEED: f32 = 7e-5;
    pub const SMALL_STRETCH_MAX: f32 = 0.2;
    pub const STRETCH_MAX: f32 = 0.12;
}

#[derive(Clone, Copy)]
struct GlowTune {
    amount: f32,
    stack: f32,
    select: f32,
    select_reach: f32,
    select_spread: f32,
    select_leave: f32,
    reach: f32,
    spread: f32,
    hold: f32,
    rise_speed: f32,
    fade_speed: f32,
    spread_speed: f32,
    cover: f32,
    cover_until: f32,
    cover_fade_speed: f32,
    halo: f32,
}

const GLOW: GlowTune = GlowTune {
    amount: 3.55,
    stack: 3.0,
    select: 0.45,
    select_reach: 1.6,
    select_spread: 1.2,
    select_leave: 0.5,
    reach: 1.65,
    spread: 3.0,
    hold: 0.2,
    rise_speed: 60.0,
    fade_speed: 5.5,
    spread_speed: 5.0,
    cover: 0.9,
    cover_until: 0.1,
    cover_fade_speed: 10.0,
    halo: 0.35,
};

const MAX_STRETCH: f32 = 1.06;

const GLOW_SMALL: GlowTune = GlowTune {
    reach: 0.7,
    spread: 0.7,
    rise_speed: 24.0,
    cover_until: 0.5,
    ..GLOW
};

const MORPH_GLOW: GlowTune = GlowTune {
    stack: 3.5,
    hold: 0.5,
    ..GLOW
};

const MORPH_GLOW_SMALL: GlowTune = GlowTune {
    stack: 3.5,
    hold: 0.5,
    ..GLOW_SMALL
};

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smallness(w: f32, h: f32) -> f32 {
    1.0 - smooth(2.0, 2.4, w / h.max(1.0))
}

fn glow_tune(opening: Opening, small: f32) -> GlowTune {
    let (wide, narrow) = if matches!(opening, Opening::Morph { .. }) {
        (MORPH_GLOW, MORPH_GLOW_SMALL)
    } else {
        (GLOW, GLOW_SMALL)
    };
    let mix = |a: f32, b: f32| lerp(a, b, small);
    GlowTune {
        amount: mix(wide.amount, narrow.amount),
        stack: mix(wide.stack, narrow.stack),
        select: mix(wide.select, narrow.select),
        select_reach: mix(wide.select_reach, narrow.select_reach),
        select_spread: mix(wide.select_spread, narrow.select_spread),
        select_leave: mix(wide.select_leave, narrow.select_leave),
        reach: mix(wide.reach, narrow.reach),
        spread: mix(wide.spread, narrow.spread),
        hold: mix(wide.hold, narrow.hold),
        rise_speed: mix(wide.rise_speed, narrow.rise_speed),
        fade_speed: mix(wide.fade_speed, narrow.fade_speed),
        spread_speed: mix(wide.spread_speed, narrow.spread_speed),
        cover: mix(wide.cover, narrow.cover),
        cover_until: mix(wide.cover_until, narrow.cover_until),
        cover_fade_speed: mix(wide.cover_fade_speed, narrow.cover_fade_speed),
        halo: mix(wide.halo, narrow.halo),
    }
}

fn fit_in(hx: f32, hy: f32, radius: f32, ox: f32, oy: f32, w: f32, h: f32) -> f32 {
    let r = radius.min(hx).min(hy);
    let inside = |k: f32| {
        let dx = (ox * k).abs() + w * k;
        let dy = (oy * k).abs() + h * k;
        if dx > hx + 0.5 || dy > hy + 0.5 {
            return false;
        }
        let qx = dx - (hx - r);
        let qy = dy - (hy - r);
        qx <= 0.0 || qy <= 0.0 || qx * qx + qy * qy <= (r + 0.5) * (r + 0.5)
    };
    if inside(1.0) {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.2f32, 1.0f32);
    for _ in 0..12 {
        let mid = (lo + hi) * 0.5;
        if inside(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

fn menu_spring(period: f32, bounce: f32) -> Motion {
    Motion {
        omega: 2.0 * std::f32::consts::PI / period.max(0.05),
        zeta: 1.0 - bounce.clamp(0.0, 0.95),
    }
}

fn luminance(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct FrameRec {
    t: f32,
    open: f32,
    bridge: f32,
    rc: f32,
    reveal: f32,
    snapped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    from: [f32; 2],
    rest: [f32; 2],
    now: [f32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct MorphShape {
    cx: f32,
    cy: f32,
    hx: f32,
    hy: f32,
    r: f32,
    zoom_x: f32,
    zoom_y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct GrowShape {
    cx: f32,
    cy: f32,
    hx: f32,
    hy: f32,
    r: f32,
    along_y: bool,
    dir: f32,
}

/// Geometry of the popup on the current frame.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Measured {
    body_cx: f32,
    body_cy: f32,
    body_hx: f32,
    body_hy: f32,
    sc: f32,
    stretch: [f32; 2],
    sway_y: f32,
    sway_sx: f32,
    sway_sy: f32,
    blob: Option<Blob>,
    morph: Option<MorphShape>,
    grow: Option<GrowShape>,
    t: f32,
    card: f32,
    out: f32,
    joined: bool,
    parted: bool,
    ride_y: f32,
}

/// State of one liquid glass popup (Select, Dropdown Menu, Popover, or Menu).
#[derive(Debug, Clone, PartialEq)]
pub struct Popup {
    /// How this popup opens (`Stretch`, `Morph`, or `Grow`).
    pub opening: Opening,
    /// Logical open/closed target.
    pub goal: bool,
    open: Spring,
    bridge: Spring,
    recoil: Spring,
    /// `Opening::Morph` springs (`cross` = shorter side, `calm` = corners/frost/focus, `drop` = settle).
    cross: Spring,
    calm: Spring,
    drop: Spring,
    waited: f32,
    /// `Opening::Grow` shape springs (leading edge and size along and across the throw axis).
    edge_a: Spring,
    size_a: Spring,
    edge_x: Spring,
    size_x: Spring,
    /// Control swell under pointer while shut.
    sw_press: Spring,
    sw_x: Spring,
    sw_y: Spring,
    sw_scale: Spring,
    /// Press light (`LIGHT`) on the control.
    light: Spring,
    light_at: [f32; 2],
    /// Flash light (`GLOW`) for opening, closing, or picking a choice.
    glow: Spring,
    glow_spread: Spring,
    glow_at: [f32; 2],
    glow_hold: f32,
    glow_level: f32,
    glow_wide: bool,
    glow_list: bool,
    glow_small: f32,
    /// Pull of a held pointer while shut.
    pull_x: Spring,
    pull_y: Spring,
    held: Option<Held>,
    hovered: bool,
    pressed: bool,
    /// Pointer press on a shut control is gated: held pulls it, release on control opens it.
    waiting_open: bool,
    was_down: bool,
    /// Control nod when the popup returns.
    settle: f32,
    was_shut: bool,
    /// Bridge / snap tracking.
    joined: bool,
    was_joined: bool,
    pushed: bool,
    snapped: bool,
    /// Option stagger reveal timer (seconds) and list overall opacity (`out`, 0..1).
    reveal: f32,
    list_out: f32,
    /// Recorded opening frames for reverse playback on close.
    rec: Vec<FrameRec>,
    rec_t: f32,
    rewind: Option<f32>,
}

impl Default for Popup {
    fn default() -> Popup {
        Popup::new()
    }
}

impl Popup {
    pub fn new() -> Popup {
        Popup::with_opening(Opening::Stretch)
    }

    pub fn with_opening(opening: Opening) -> Popup {
        Popup {
            opening,
            goal: false,
            open: Spring::default(),
            bridge: Spring::default(),
            recoil: Spring::default(),
            cross: Spring::default(),
            calm: Spring::default(),
            drop: Spring::default(),
            waited: 0.0,
            edge_a: Spring::default(),
            size_a: Spring::default(),
            edge_x: Spring::default(),
            size_x: Spring::default(),
            sw_press: Spring::default(),
            sw_x: Spring::default(),
            sw_y: Spring::default(),
            sw_scale: Spring::at(1.0),
            light: Spring::default(),
            light_at: [0.0; 2],
            glow: Spring::default(),
            glow_spread: Spring::default(),
            glow_at: [0.0; 2],
            glow_hold: 0.0,
            glow_level: 0.0,
            glow_wide: false,
            glow_list: false,
            glow_small: 0.0,
            pull_x: Spring::default(),
            pull_y: Spring::default(),
            held: None,
            hovered: false,
            pressed: false,
            waiting_open: false,
            was_down: false,
            settle: 0.0,
            was_shut: true,
            joined: false,
            was_joined: false,
            pushed: false,
            snapped: false,
            reveal: 0.0,
            list_out: 0.0,
            rec: Vec::new(),
            rec_t: 0.0,
            rewind: None,
        }
    }

    /// True while the popup panel is visible (open, opening, or closing).
    pub fn visible(&self) -> bool {
        self.goal
            || self.open.x >= 0.004
            || self.cross.x >= 0.004
            || self.calm.x >= 0.004
            || self.rewind.is_some()
    }

    /// True while the popup is completely shut and settled.
    pub fn is_shut(&self) -> bool {
        !self.visible()
    }

    fn is_morph(&self) -> bool {
        matches!(self.opening, Opening::Morph { .. })
    }

    fn is_grow(&self) -> bool {
        matches!(self.opening, Opening::Grow)
    }

    fn morph_way(&self) -> f32 {
        match self.opening {
            Opening::Morph { from_bottom: true } => -1.0,
            _ => 1.0,
        }
    }

    /// Triggers a flash light on the control or at a chosen option in the list.
    pub fn trigger_light(
        &mut self,
        control: [f32; 4],
        at: Option<[f32; 2]>,
        in_list: bool,
        wide: bool,
    ) {
        if self.is_grow() && in_list {
            return;
        }
        let wide = if self.is_grow() { false } else { wide };
        let [x, y, w, h] = control;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        if self.glow.x < 0.08 {
            self.glow_spread = Spring::default();
        }
        self.glow_at = match at {
            Some([px, py]) if in_list => [px - cx, py - cy],
            Some([px, py]) => [
                (px - cx).clamp(-w / 2.0, w / 2.0),
                (py - cy).clamp(-h / 2.0, h / 2.0),
            ],
            None => [0.0, 0.0],
        };
        self.glow_small = smallness(w, h);
        let tune = glow_tune(self.opening, self.glow_small);
        self.glow_level =
            (self.glow.x.max(0.0) + if in_list { tune.select } else { 1.0 }).min(tune.stack);
        self.glow_wide = wide;
        self.glow_list = in_list;
        self.glow_hold = tune.hold;
    }

    /// Opens or closes the popup from a keyboard action (instant snap, as in `glass-popup.tsx`).
    pub fn set_open_instant(&mut self, open: bool) {
        self.goal = open;
        let g = if open { 1.0 } else { 0.0 };
        self.open = Spring::at(g);
        self.cross = Spring::at(g);
        self.calm = Spring::at(g);
        self.drop = Spring::at(g);
        self.edge_a = Spring::at(g);
        self.size_a = Spring::at(g);
        self.edge_x = Spring::at(g);
        self.size_x = Spring::at(g);
        self.waited = if open {
            morph::OPEN_DELAY.max(morph::DROP_DELAY)
        } else {
            0.0
        };
        self.bridge = Spring::default();
        self.recoil = Spring::default();
        self.reveal = if open { 99.0 } else { 0.0 };
        self.list_out = g;
        self.rec.clear();
        self.rewind = None;
        self.pushed = open;
        self.snapped = false;
        self.joined = false;
        self.was_joined = false;
        self.was_shut = !open;
    }

    /// Handles pointer events on the control and panel, returning `Some(chosen_index)` if an
    /// option in the list was clicked.
    ///
    /// Follows `glass-popup.tsx`:
    /// - Shut control: `pointerdown` presses, lights and pulls it; `pointerup` on the control
    ///   opens the list (releasing outside leaves it shut).
    /// - Open control: `pointerdown` closes the list immediately.
    /// - Open list: `pointerdown` on an option selects it, flashes the choice light and closes;
    ///   `pointerdown` outside both control and panel closes the list.
    pub fn handle_pointer(
        &mut self,
        control: [f32; 4],
        panel: [f32; 4],
        options: &[([f32; 4], bool)],
        pointer: Pointer,
    ) -> Option<usize> {
        let over_control = pointer
            .at
            .is_some_and(|at| super::button::Button::over(control, control[3] / 2.0, at));
        let over_panel = self.visible()
            && pointer.at.is_some_and(|[px, py]| {
                px >= panel[0]
                    && py >= panel[1]
                    && px < panel[0] + panel[2]
                    && py < panel[1] + panel[3]
            });
        let began = pointer.down && !self.was_down;
        let ended = !pointer.down && self.was_down;
        self.was_down = pointer.down;

        let mut picked = None;
        if began {
            if self.goal && over_panel {
                if let Some(p) = pointer.at {
                    for (i, (r, disabled)) in options.iter().enumerate() {
                        if !*disabled
                            && p[0] >= r[0]
                            && p[1] >= r[1]
                            && p[0] < r[0] + r[2]
                            && p[1] < r[1] + r[3]
                        {
                            picked = Some(i);
                            self.trigger_light(control, Some(p), true, false);
                            self.goal = false;
                            break;
                        }
                    }
                }
            } else if over_control {
                let at = pointer.at;
                self.pressed = true;
                if self.goal {
                    // Open control pressed: close immediately, light control alone.
                    self.goal = false;
                    self.waiting_open = false;
                    self.trigger_light(control, at, false, false);
                } else {
                    // Shut control pressed: gate opening until pointer release on control.
                    self.waiting_open = true;
                    let centre = [control[0] + control[2] / 2.0, control[1] + control[3] / 2.0];
                    if let Some(p) = at {
                        self.held = Some(Held {
                            from: p,
                            rest: centre,
                            now: p,
                        });
                        self.light_at = [p[0] - centre[0], p[1] - centre[1]];
                    }
                    self.trigger_light(control, at, false, true);
                }
            } else if self.goal {
                // Clicked outside both control and panel: close.
                self.goal = false;
            }
        }
        if ended {
            if self.waiting_open {
                self.waiting_open = false;
                if over_control && !self.goal {
                    self.goal = true;
                }
            }
            self.pressed = false;
            self.held = None;
        }
        if let (Some(held), Some(at)) = (self.held.as_mut(), pointer.at) {
            held.now = at;
        }
        self.hovered = over_control && (!pointer.down || self.pressed);
        picked
    }

    /// Advances all popup springs, recording/rewinding, option stagger, control swell, glow and
    /// pull by `dt` seconds. Returns `true` while anything is still moving.
    pub fn step(
        &mut self,
        control: [f32; 4],
        panel: [f32; 4],
        panel_radius: f32,
        item_count: usize,
        dt: f32,
    ) -> bool {
        let morphing = self.advance(control, panel, panel_radius, item_count, dt);
        let swelling = self.step_swell(control, dt);
        let pulling = self.step_pull(control[2], control[3], dt);
        // Update `joined` from the freshly stepped geometry so next frame's snap detection is exact.
        let m = self.measure(control, panel, panel_radius, [1.0; 3]);
        self.joined = m.joined;
        morphing || swelling || pulling
    }

    fn advance(
        &mut self,
        control: [f32; 4],
        panel: [f32; 4],
        panel_radius: f32,
        item_count: usize,
        dt: f32,
    ) -> bool {
        let goal = self.goal;
        let goal_f = if goal { 1.0 } else { 0.0 };
        let live = panel[2] > 2.0 && panel[3] > 2.0;

        if goal && self.open.x == 0.0 && !self.pushed {
            if !self.pressed && self.glow_hold <= 0.0 && self.glow.x < 0.08 {
                self.trigger_light(control, None, false, true);
            }
            self.rec.clear();
            self.rec_t = 0.0;
        }

        if self.is_grow() {
            self.pushed = goal;
            if goal && !live {
                return true;
            }
            let spring = if goal {
                menu_spring(menu::OPEN, menu::OPEN_BOUNCE)
            } else {
                menu_spring(menu::CLOSE, menu::CLOSE_BOUNCE)
            };
            let own = |period: f32, bounce: f32| {
                if goal {
                    menu_spring(period, bounce)
                } else {
                    spring
                }
            };
            let m0 = self.open.step(goal_f, spring, dt);
            let m1 = self
                .edge_a
                .step(goal_f, own(menu::REACH, menu::REACH_BOUNCE), dt);
            let m2 = self
                .size_a
                .step(goal_f, own(menu::SIZE, menu::SIZE_BOUNCE), dt);
            let m3 = self.edge_x.step(
                goal_f,
                own(menu::REACH_ACROSS, menu::REACH_ACROSS_BOUNCE),
                dt,
            );
            let m4 = self
                .size_x
                .step(goal_f, own(menu::SIZE_ACROSS, menu::SIZE_ACROSS_BOUNCE), dt);

            let follows = smooth(
                menu::CONTENT_FROM,
                menu::CONTENT_TO.max(menu::CONTENT_FROM + 0.01),
                clamp01(self.open.x),
            );
            self.list_out = if !goal {
                follows.min((self.list_out - dt / menu::CLOSE_FADE.max(0.01)).max(0.0))
            } else {
                follows
            };
            self.reveal = if self.list_out > 0.0 { 99.0 } else { 0.0 };

            if !goal && self.open.x <= 0.012 && self.open.v.abs() <= 0.15 {
                self.open = Spring::default();
                self.edge_a = Spring::default();
                self.size_a = Spring::default();
                self.edge_x = Spring::default();
                self.size_x = Spring::default();
                self.list_out = 0.0;
                self.reveal = 0.0;
                return false;
            }
            return m0 || m1 || m2 || m3 || m4;
        }

        if self.is_morph() {
            let back = Motion {
                omega: if morph::CLOSE_SOFT {
                    morph::CLOSE_SPEED
                } else {
                    morph::OPEN_SPEED * 1.5
                },
                zeta: 1.0,
            };
            let heavy = morph::WEIGHT.max(0.1);
            if goal && !self.pushed {
                self.pushed = true;
                if self.open.x > 0.02 {
                    self.waited = morph::OPEN_DELAY.max(morph::DROP_DELAY);
                } else {
                    self.waited = 0.0;
                    self.recoil.v += morph::KICK / heavy;
                }
            }
            if !goal {
                self.pushed = false;
            }
            let held = goal && self.waited < morph::OPEN_DELAY;
            if goal {
                self.waited += dt;
            }
            let m1 = held
                || self.open.step(
                    goal_f,
                    if goal {
                        Motion {
                            omega: morph::OPEN_SPEED,
                            zeta: morph::OPEN_DAMPING,
                        }
                    } else {
                        back
                    },
                    dt,
                );
            let m2 = held
                || self.cross.step(
                    goal_f,
                    if goal {
                        Motion {
                            omega: morph::CROSS_SPEED,
                            zeta: morph::CROSS_DAMPING,
                        }
                    } else {
                        back
                    },
                    dt,
                );
            let m3 = held
                || self.calm.step(
                    goal_f,
                    if goal {
                        Motion {
                            omega: morph::CALM_SPEED,
                            zeta: 1.0,
                        }
                    } else {
                        back
                    },
                    dt,
                );
            let falls = goal && self.waited >= morph::DROP_DELAY;
            let m5 = (goal && !falls)
                || self.drop.step(
                    if falls { 1.0 } else { goal_f },
                    if goal {
                        Motion {
                            omega: morph::DROP_SPEED,
                            zeta: morph::DROP_DAMPING.min(1.0),
                        }
                    } else {
                        back
                    },
                    dt,
                );
            let mut m4 = self.recoil.step(
                0.0,
                if goal {
                    Motion {
                        omega: morph::SWING_SPEED / heavy.sqrt(),
                        zeta: morph::SWING_DAMPING.min(0.999),
                    }
                } else {
                    back
                },
                dt,
            );
            if m4 && self.recoil.x.abs() < 0.006 && self.recoil.v.abs() < 0.02 {
                self.recoil = Spring::default();
                m4 = false;
            }

            let follows = smooth(0.0, morph::CONTENT_FADE.max(0.01), clamp01(self.calm.x));
            self.list_out = if !goal && morph::CLOSE_SOFT {
                follows.min((self.list_out - dt / morph::CLOSE_FADE.max(0.01)).max(0.0))
            } else {
                follows
            };
            self.reveal = if self.list_out > 0.0 { 99.0 } else { 0.0 };

            if !goal && self.open.x.max(self.cross.x).max(self.calm.x) < 0.004 {
                self.open = Spring::default();
                self.cross = Spring::default();
                self.calm = Spring::default();
                self.drop = Spring::default();
                if !m4 {
                    self.recoil = Spring::default();
                }
                self.list_out = 0.0;
                self.reveal = 0.0;
                return m4;
            }
            return m1 || m2 || m3 || m4 || m5;
        }

        // Start rewind when closing from a recorded opening.
        if !goal && self.rewind.is_none() && self.rec.len() > 1 && self.open.x > 0.004 {
            let shown = item_count as f32 * gooey::ITEMS_GAP + gooey::ITEMS_FADE;
            let mut i = self.rec.len() - 1;
            while i > 0 {
                let f = self.rec[i];
                let rested = f.open >= 0.995 && f.bridge <= 0.02 && f.reveal >= shown;
                if !rested {
                    break;
                }
                i -= 1;
            }
            self.rewind = Some(self.rec[(i + 1).min(self.rec.len() - 1)].t);
        }

        // Reopened mid-close: resume forward from the exact rewound frame (no early text pop!).
        if goal && let Some(at) = self.rewind.take() {
            self.rec.retain(|f| f.t <= at);
            self.rec_t = at;
            self.open.v = 0.0;
            self.bridge.v = 0.0;
            self.recoil.v = 0.0;
            self.pushed = self.open.x > 0.02;
        }

        if let Some(mut rw) = self.rewind {
            rw -= dt * (gooey::CLOSE_SPEED / gooey::OPEN_SPEED.max(0.1));
            if rw <= 0.0 {
                self.rewind = None;
                self.rec.clear();
                self.open = Spring::default();
                self.bridge = Spring::default();
                self.recoil = Spring::default();
                self.pushed = false;
                self.snapped = false;
                self.joined = false;
                self.was_joined = false;
                self.reveal = 0.0;
                self.list_out = 0.0;
                return false;
            }
            self.rewind = Some(rw);
            let mut j = self.rec.len().saturating_sub(2);
            while j > 0 && self.rec[j].t > rw {
                j -= 1;
            }
            let f0 = self.rec[j];
            let f1 = self.rec[(j + 1).min(self.rec.len() - 1)];
            let u = clamp01((rw - f0.t) / (f1.t - f0.t).max(1e-4));
            self.open.x = lerp(f0.open, f1.open, u);
            self.bridge.x = lerp(f0.bridge, f1.bridge, u);
            self.recoil.x = lerp(f0.rc, f1.rc, u);
            self.open.v = 0.0;
            self.bridge.v = 0.0;
            self.recoil.v = 0.0;
            self.snapped = f0.snapped;
            self.was_joined = self.joined;
            self.reveal = lerp(f0.reveal, f1.reveal, u);
            self.list_out = (self.list_out - dt / LIST_OUT).max(0.0);
            return true;
        }

        let weight = gooey::WEIGHT.max(0.1);
        let kick = gooey::KICK / weight;
        let m1 = self.open.step(
            goal_f,
            if goal {
                Motion {
                    omega: gooey::OPEN_SPEED,
                    zeta: gooey::OPEN_DAMPING,
                }
            } else {
                Motion {
                    omega: gooey::CLOSE_SPEED,
                    zeta: 0.7,
                }
            },
            dt,
        );
        let attached = live && (!goal || self.open.x < gooey::DETACH_AT);
        let bridge_motion = if attached || !goal {
            ATTACH
        } else if self.snapped {
            LET_GO
        } else {
            Motion {
                omega: gooey::SNAP_SPEED,
                zeta: 1.0,
            }
        };
        let m2 = self
            .bridge
            .step(if attached { 1.0 } else { 0.0 }, bridge_motion, dt);

        if goal && !self.pushed && self.open.x > 0.02 {
            self.pushed = true;
            self.recoil.v += kick * 0.5;
        }
        if !goal {
            self.pushed = false;
            self.snapped = false;
        }
        // Check snap using current geometry.
        let m_now = self.measure(control, panel, panel_radius, [1.0; 3]);
        self.joined = m_now.joined;
        if self.was_joined && !self.joined && goal && !self.snapped {
            self.snapped = true;
            self.recoil.v += kick;
        }
        if !self.was_joined && self.joined && !goal {
            self.recoil.v += kick * 0.5;
        }
        self.was_joined = self.joined;

        let mut m3 = self.recoil.step(
            0.0,
            Motion {
                omega: gooey::RECOIL_SPEED / weight.sqrt(),
                zeta: gooey::RECOIL_DAMPING.min(0.999),
            },
            dt,
        );
        if m3 && self.recoil.x.abs() < 0.006 && self.recoil.v.abs() < 0.02 {
            self.recoil = Spring::default();
            m3 = false;
        }

        // Step item reveal stagger.
        let m4 = if goal {
            self.list_out = 1.0;
            if self.open.x > gooey::ITEMS_AT {
                self.reveal = (self.reveal + dt).min(99.0);
            }
            self.reveal < item_count as f32 * gooey::ITEMS_GAP + gooey::ITEMS_FADE
        } else {
            self.list_out = (self.list_out - dt / LIST_OUT).max(0.0);
            if self.list_out <= 0.0 {
                self.reveal = 0.0;
            }
            self.list_out > 0.0
        };

        let moving = m1 || m2 || m3 || m4;
        if goal && moving && self.rec.len() < 1500 {
            self.rec_t += dt;
            self.rec.push(FrameRec {
                t: self.rec_t,
                open: self.open.x,
                bridge: self.bridge.x,
                rc: self.recoil.x,
                reveal: self.reveal,
                snapped: self.snapped,
            });
        }
        moving
    }

    fn step_swell(&mut self, control: [f32; 4], dt: f32) -> bool {
        let shut = self.is_shut();
        if shut && !self.was_shut && !(self.is_morph() && morph::CLOSE_SOFT) {
            self.settle = SETTLE;
        }
        self.was_shut = shut;
        let greeting = self.settle > 0.0;
        self.settle = (self.settle - dt).max(0.0);
        if !shut {
            self.held = None;
        }
        let hov = if (self.hovered || greeting) && shut {
            1.0
        } else {
            0.0
        };
        let down = (self.pressed || self.held.is_some()) && shut;
        let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / control[2].max(1.0);
        let target = if down {
            PRESS_SCALE.min(max_scale)
        } else if hov > 0.0 {
            HOVER_SCALE.min(max_scale)
        } else {
            1.0
        };
        let a = self
            .sw_press
            .step(if down { 1.0 } else { 0.0 }, springs::PRESS, dt);
        let b = self.sw_x.step(hov, springs::HOVER_X, dt);
        let c = self.sw_y.step(hov, springs::HOVER_Y, dt);
        let d = self.sw_scale.step(target, springs::PRESS, dt);
        let light_motion = if down {
            Motion {
                omega: 2.0 * std::f32::consts::PI / LIGHT_RISE,
                zeta: (1.0 - LIGHT_RISE_BOUNCE).clamp(0.05, 1.0),
            }
        } else {
            Motion {
                omega: 2.0 * std::f32::consts::PI / LIGHT_FADE,
                zeta: 1.0,
            }
        };
        let e = self
            .light
            .step(if down { 1.0 } else { 0.0 }, light_motion, dt);
        let f = self.step_glow(dt);
        a || b || c || d || e || f || greeting
    }

    fn step_glow(&mut self, dt: f32) -> bool {
        let opening = self.glow_wide && self.goal;
        let tune = glow_tune(self.opening, self.glow_small);
        let on = if opening {
            self.open.x < tune.cover_until
        } else {
            self.pressed || self.held.is_some() || self.glow_hold > 0.0
        };
        let holding = self.glow_hold > 0.0;
        self.glow_hold = (self.glow_hold - dt).max(0.0);
        let a = self.glow.step(
            if on { self.glow_level } else { 0.0 },
            Motion {
                omega: if on {
                    tune.rise_speed
                } else if opening {
                    tune.cover_fade_speed
                } else {
                    tune.fade_speed
                },
                zeta: 1.0,
            },
            dt,
        );
        let b = self.glow_spread.step(
            if on || self.glow.x > 0.004 { 1.0 } else { 0.0 },
            Motion {
                omega: tune.spread_speed,
                zeta: 1.0,
            },
            dt,
        );
        holding || a || (b && self.glow.x > 0.004)
    }

    fn step_pull(&mut self, w: f32, h: f32, dt: f32) -> bool {
        let size = w.max(h);
        let small = size <= pull::SMALL_UNTIL;
        let (mut tx, mut ty) = (0.0, 0.0);
        if let Some(held) = self.held {
            let at = held.rest;
            let (dx, dy) = if small {
                (held.now[0] - held.from[0], held.now[1] - held.from[1])
            } else {
                (
                    held.now[0] - held.now[0].clamp(at[0] - w / 2.0, at[0] + w / 2.0),
                    held.now[1] - held.now[1].clamp(at[1] - h / 2.0, at[1] + h / 2.0),
                )
            };
            let limit = if small {
                pull::SMALL_REACH + pull::SMALL_REACH_PER_PX * size
            } else {
                pull::REACH_MAX.min(pull::REACH + pull::REACH_PER_PX * size)
            };
            tx = rubber_band(dx, limit, pull::RESISTANCE);
            ty = rubber_band(dy, limit, pull::RESISTANCE);
        }
        let motion = if self.held.is_some() {
            Motion {
                omega: 2.0 * std::f32::consts::PI / (pull::FOLLOW + pull::FOLLOW_PER_PX * size),
                zeta: 1.0,
            }
        } else {
            Motion {
                omega: 2.0 * std::f32::consts::PI / pull::RELEASE,
                zeta: 1.0 - pull::RELEASE_BOUNCE,
            }
        };
        let a = self.pull_x.step(tx, motion, dt);
        let b = self.pull_y.step(ty, motion, dt);
        self.held.is_some() || a || b
    }

    fn pulled(&self, w: f32, h: f32) -> ([f32; 2], [f32; 2]) {
        let small = w.max(h) <= pull::SMALL_UNTIL;
        let most = if small {
            pull::SMALL_STRETCH_MAX
        } else {
            pull::STRETCH_MAX
        };
        let along = |s: Spring, length: f32| {
            most.min(pull::STRETCH * s.x.abs() / length + pull::STRETCH_PER_SPEED * s.v.abs())
        };
        let kx = along(self.pull_x, w);
        let ky = along(self.pull_y, h);
        (
            [self.pull_x.x, self.pull_y.x],
            [
                (1.0 + kx) / (1.0 + ky).sqrt(),
                (1.0 + ky) / (1.0 + kx).sqrt(),
            ],
        )
    }

    fn measure(
        &self,
        control: [f32; 4],
        panel: [f32; 4],
        panel_radius: f32,
        surface: Rgb,
    ) -> Measured {
        let [ax, ay, aw, ah] = control;
        let [cx, cy, cw, ch] = panel;
        let ([ox, oy], stretch) = self.pulled(aw, ah);
        let sc = self.sw_scale.x.max(0.5);
        let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / aw.max(1.0);
        let sk = lerp(
            1.0,
            PRESS_SCALE.min(max_scale),
            self.sw_press.x.clamp(-0.12, 1.15),
        );
        let grow = ah * HOVER_GROW;
        let b = self.bridge.x.clamp(0.0, 1.1);
        let thrown = (self.recoil.x * 128.0).round() / 128.0;
        let morphs = self.is_morph();
        let grows = self.is_grow();
        let rc = if morphs { 0.0 } else { thrown };
        let showing = self.visible() && cw > 2.0 && ch > 2.0;
        let dir = if cy < ay { -1.0 } else { 1.0 };
        let hold = if showing && !morphs && !grows {
            b * smooth(0.0, 0.6, clamp01(self.open.x))
        } else {
            0.0
        };
        let base_cx = ax + aw / 2.0 + ox;
        let base_cy = ay + ah / 2.0 + oy;
        let way = self.morph_way();
        let body_cx = base_cx;
        let body_cy = base_cy
            + dir * (gooey::TRIGGER_SAG * hold - gooey::TRIGGER_JOLT * rc)
            + if morphs {
                way * morph::THROW * thrown
            } else {
                0.0
            };
        let body_hx = ((aw / 2.0) * sk + grow * self.sw_x.x) * stretch[0] - 1.5 * hold + 3.2 * rc;
        let body_hy = ((ah / 2.0) * sk + grow * self.sw_y.x) * stretch[1] + hold - 2.0 * rc;

        let light_tone = luminance(surface) > 0.5;
        let surface_mat = BlobMaterial {
            frost: surface_style::TINT,
            blur: surface_style::BLUR,
            bend_curve: surface_style::BEND_CURVE,
            bend_depth: surface_style::BEND_DEPTH,
            border_alpha: if light_tone {
                surface_style::LINE_ALPHA_LIGHT
            } else {
                surface_style::LINE_ALPHA_DARK
            },
            border_width: surface_style::LINE_WIDTH,
            color: Some(if light_tone { [1.0; 3] } else { [0.0; 3] }),
            fixed_color: false,
            saturation: Some(surface_style::SATURATION),
            border_shade: if light_tone { 0.0 } else { 1.0 },
        };

        let mut blob = None;
        let mut morph_shape = None;
        let mut grow_shape = None;
        let mut out = 0.0;
        let mut joined = false;
        let t = clamp01(self.open.x);

        if showing && !morphs && !grows {
            let y = self.open.x.clamp(-0.04, 1.08);
            let edge = if dir < 0.0 { ay + oy } else { ay + oy + ah };
            let panel_near = if dir < 0.0 { cy + ch } else { cy };
            let panel_far = if dir < 0.0 { cy } else { cy + ch };
            let jolt = dir * gooey::PANEL_JOLT * rc * smooth(0.0, 0.35, t);
            let near = lerp(
                edge - dir * 6.0,
                panel_near - dir * gooey::NECK_PULL * b,
                smooth(0.0, NEAR_EDGE, t),
            ) + jolt;
            let far = lerp(edge - dir, panel_far, y) + jolt * 0.5;
            let hx = lerp(aw * 0.3, cw / 2.0, y) * (1.0 - 0.012 * rc);
            let hy = ((far - near).abs() / 2.0).max(0.5);
            out = smooth(0.0, 48.0, dir * (far - edge));
            let small = smallness(aw, ah);
            let k = (lerp(gooey::NECK_SOFTNESS, gooey::SMALL_NECK_SOFTNESS, small)
                * b
                * smooth(0.0, 90.0, dir * (far - edge)))
            .max(0.05);
            joined = k > 2.0 * (dir * (near - (body_cy + dir * body_hy))).max(0.0);
            let neck_w = (aw * lerp(0.2, 0.6, clamp01(b)))
                .max(small * ah * lerp(gooey::SMALL_NECK, gooey::SMALL_NECK_WIDE, clamp01(b)));
            blob = Some(Blob {
                x: lerp(body_cx, cx + cw / 2.0, t) - body_cx,
                y: (near + far) / 2.0 - body_cy,
                hx,
                hy,
                r: lerp(panel_radius, panel_radius * 1.8, b).min(hx).min(hy),
                k,
                neck: Some([0.0, neck_w]),
                fade: Some([
                    clamp01(gooey::SMALL_EDGE_FADE) * small,
                    gooey::SMALL_EDGE_REACH,
                ]),
                material: Some(surface_mat),
            });
        } else if showing && morphs {
            let tall = (ch - ah).abs() >= (cw - aw).abs();
            let lead = self.open.x;
            let follow = self.cross.x;
            let lean = (1.0 - morph::PINCH * (lead - follow)).clamp(0.5, 1.3);
            let seed_hx = lerp(body_hx.min(body_hy), body_hx, clamp01(morph::SEED));
            let hx = (lerp(seed_hx, cw / 2.0, if tall { follow } else { lead })
                * if tall { lean } else { 1.0 })
            .max(1.0);
            let hy = (lerp(body_hy, ch / 2.0, if tall { lead } else { follow })
                * if tall { 1.0 } else { lean })
            .max(1.0);
            let mcx = lerp(body_cx, cx + cw / 2.0, if tall { follow } else { lead });
            let lead_c = clamp01(lead);
            let mcy = lerp(body_cy, cy + ch / 2.0, if tall { lead } else { follow })
                - way * morph::DROP * (lead_c - self.drop.x.min(lead_c));
            let r = lerp(
                hx.min(hy),
                panel_radius,
                smooth(morph::CORNERS_FROM.min(0.99), 1.0, clamp01(self.calm.x)),
            )
            .min(hx)
            .min(hy);
            out = smooth(0.0, 48.0, 2.0 * (hx - body_hx).max(hy - body_hy));
            let k = if morph::GOOEY > 0.5 {
                morph::SOFTNESS.max(0.05)
            } else {
                0.05
            };
            blob = Some(Blob {
                x: mcx - body_cx,
                y: mcy - body_cy,
                hx,
                hy,
                r,
                k,
                neck: None,
                fade: None,
                material: Some(surface_mat),
            });
            let fx = hx / (cw / 2.0).max(1.0);
            let fy = hy / (ch / 2.0).max(1.0);
            let even = (fx * fy).max(1e-4).sqrt();
            let zoom_x = lerp(
                1.0,
                (even * (fx / even).clamp(1.0 / MAX_STRETCH, MAX_STRETCH)).clamp(0.1, 1.5),
                clamp01(morph::ZOOM),
            );
            let zoom_y = lerp(
                1.0,
                (even * (fy / even).clamp(1.0 / MAX_STRETCH, MAX_STRETCH)).clamp(0.1, 1.5),
                clamp01(morph::ZOOM),
            );
            morph_shape = Some(MorphShape {
                cx: mcx,
                cy: mcy,
                hx,
                hy,
                r,
                zoom_x,
                zoom_y,
            });
        } else if showing && grows {
            let apart_y = cy >= ay + ah - 0.5 || cy + ch <= ay + 0.5;
            let apart_x = cx >= ax + aw - 0.5 || cx + cw <= ax + 0.5;
            let off_x = ((cx + cw / 2.0) - body_cx).abs() / cw.max(1.0);
            let off_y = ((cy + ch / 2.0) - body_cy).abs() / ch.max(1.0);
            let along_y = if apart_y == apart_x {
                off_y >= off_x
            } else {
                apart_y
            };
            let axis = |c0: f32, h0: f32, c1: f32, h1: f32, e: f32, s: f32| {
                let dh = h1 - h0;
                let w = clamp01((c1 - c0).abs() / dh.abs().max(1.0));
                let q = lerp(e, s, w);
                let sign = if c1 > c0 {
                    1.0
                } else if c1 < c0 {
                    -1.0
                } else {
                    0.0
                };
                (
                    (h0 + dh * q).max(0.5),
                    c0 + (c1 - c0) * e + w * sign * dh * (e - q),
                )
            };
            let (hx, gcx) = axis(
                body_cx,
                body_hx,
                cx + cw / 2.0,
                cw / 2.0,
                if along_y {
                    self.edge_x.x
                } else {
                    self.edge_a.x
                },
                if along_y {
                    self.size_x.x
                } else {
                    self.size_a.x
                },
            );
            let (hy, gcy) = axis(
                body_cy,
                body_hy,
                cy + ch / 2.0,
                ch / 2.0,
                if along_y {
                    self.edge_a.x
                } else {
                    self.edge_x.x
                },
                if along_y {
                    self.size_a.x
                } else {
                    self.size_x.x
                },
            );
            let half = hx.min(hy);
            let own = lerp(body_hx.min(body_hy), panel_radius.min(half), t);
            let round = half.min(own.max(2.0 * menu::ROUND * half));
            let r = half.min(lerp(
                own,
                round,
                1.0 - smooth(
                    menu::ROUND_FROM,
                    menu::ROUND_UNTIL.max(menu::ROUND_FROM + 0.01),
                    t,
                ),
            ));
            out = smooth(0.0, 48.0, 2.0 * (hx - body_hx).max(hy - body_hy));
            blob = Some(Blob {
                x: gcx - body_cx,
                y: gcy - body_cy,
                hx,
                hy,
                r,
                k: 0.05,
                neck: None,
                fade: None,
                material: Some(surface_mat),
            });
            let gdir = if along_y {
                if cy + ch / 2.0 < body_cy { -1.0 } else { 1.0 }
            } else if cx + cw / 2.0 < body_cx {
                -1.0
            } else {
                1.0
            };
            grow_shape = Some(GrowShape {
                cx: gcx,
                cy: gcy,
                hx,
                hy,
                r,
                along_y,
                dir: gdir,
            });
        }

        let card = if !showing {
            0.0
        } else if grows {
            smooth(
                menu::FROST_FROM,
                menu::FROST_TO.max(menu::FROST_FROM + 0.01),
                t,
            )
        } else if morphs {
            smooth(
                morph::FROST_FROM,
                morph::FROST_TO.max(morph::FROST_FROM + 0.01),
                clamp01(self.calm.x),
            )
        } else {
            (1.0 - smooth(0.0, 0.35, clamp01(b))) * smooth(0.35, 0.8, t)
        };
        let parted = if grows {
            grow_shape.is_some() && card >= 0.999 && t >= menu::LABEL_TO
        } else if morphs {
            blob.is_some() && card >= 0.999
        } else {
            card > 0.0 && !joined
        };
        let sway_y = body_cy - (ay + ah / 2.0);
        let sway_sx = 1.0 + (3.2 * rc - 1.5 * hold) / (aw / 2.0).max(1.0);
        let sway_sy = 1.0 + (hold - 2.0 * rc) / (ah / 2.0).max(1.0);
        let ride_y = if showing && !morphs && !grows {
            0.75 * dir * gooey::PANEL_JOLT * rc * smooth(0.0, 0.35, t)
        } else {
            0.0
        };
        Measured {
            body_cx,
            body_cy,
            body_hx,
            body_hy,
            sc,
            stretch,
            sway_y,
            sway_sx,
            sway_sy,
            blob,
            morph: morph_shape,
            grow: grow_shape,
            t,
            card,
            out,
            joined,
            parted,
            ride_y,
        }
    }

    /// The control content's translation (`[ox, oy]`) and scale (`[sx, sy]`) around the control's
    /// centre, combining hover/press scale, pull offset/stretch, and bridge sag/recoil.
    pub fn control_transform(
        &self,
        control: [f32; 4],
        panel: [f32; 4],
        panel_radius: f32,
    ) -> ([f32; 2], [f32; 2]) {
        let m = self.measure(control, panel, panel_radius, [1.0; 3]);
        let ([ox, _], _) = self.pulled(control[2], control[3]);
        (
            [ox, m.sway_y],
            [
                m.sc * m.stretch[0] * m.sway_sx,
                m.sc * m.stretch[1] * m.sway_sy,
            ],
        )
    }

    /// Option `index`'s `(opacity, y_offset_px)` for staggered reveal and close fade-out.
    pub fn option_state(&self, index: usize) -> (f32, f32) {
        if self.list_out <= 0.0 {
            return (0.0, 6.0);
        }
        let fade = gooey::ITEMS_FADE.max(0.01);
        let glass_in = clamp01((self.reveal - index as f32 * gooey::ITEMS_GAP) / fade);
        (self.list_out * glass_in, (1.0 - glass_in) * 6.0)
    }

    /// Opacity (0..1) of the control's label. Always 1 for `Stretch`; fades out as the control
    /// morphs or grows into the surface.
    pub fn label_opacity(&self, control: [f32; 4], panel: [f32; 4], panel_radius: f32) -> f32 {
        let m = self.measure(control, panel, panel_radius, [1.0; 3]);
        match self.opening {
            Opening::Stretch => 1.0,
            Opening::Morph { .. } => {
                if m.morph.is_some() {
                    1.0 - smooth(0.0, morph::LABEL_OUT, m.t)
                } else {
                    1.0
                }
            }
            Opening::Grow => {
                if m.grow.is_some() {
                    1.0 - smooth(
                        menu::LABEL_FROM,
                        menu::LABEL_TO.max(menu::LABEL_FROM + 0.01),
                        m.t,
                    )
                } else {
                    1.0
                }
            }
        }
    }

    /// Opacity, transform and rounded clip for the panel content on the current frame.
    /// `content_inset` is the inner padding between the glass panel edge and its content box
    /// (for example `16.0` px for Popover's `p-4`), so `fit_in` checks the content box rather
    /// than the outer rounded corners of the card.
    pub fn content_view(
        &self,
        control: [f32; 4],
        panel: [f32; 4],
        panel_radius: f32,
        content_inset: f32,
    ) -> ContentView {
        let m = self.measure(control, panel, panel_radius, [1.0; 3]);
        let [px, py, pw, ph] = panel;
        match self.opening {
            Opening::Stretch => ContentView {
                opacity: self.list_out,
                offset: [0.0, m.ride_y],
                scale: [1.0, 1.0],
                clip: None,
            },
            Opening::Morph { .. } => {
                let settled = (self.open.x - 1.0).abs() < 1e-3
                    && (self.cross.x - 1.0).abs() < 1e-3
                    && self.calm.x > 0.999
                    && self.drop.x > 0.9995;
                let Some(ms) = m.morph else {
                    return ContentView {
                        opacity: 0.0,
                        offset: [0.0, 0.0],
                        scale: [1.0, 1.0],
                        clip: None,
                    };
                };
                if settled {
                    return ContentView {
                        opacity: self.list_out,
                        offset: [0.0, 0.0],
                        scale: [1.0, 1.0],
                        clip: None,
                    };
                }
                let inner_hx = (pw / 2.0 - content_inset).max(1.0);
                let inner_hy = (ph / 2.0 - content_inset).max(1.0);
                let fit = fit_in(
                    ms.hx,
                    ms.hy,
                    ms.r,
                    0.0,
                    0.0,
                    inner_hx * ms.zoom_x,
                    inner_hy * ms.zoom_y,
                );
                let kx = ms.zoom_x * fit;
                let ky = ms.zoom_y * fit;
                let needs_clip =
                    fit < 0.999 || inner_hx * kx > ms.hx - 0.5 || inner_hy * ky > ms.hy - 0.5;
                ContentView {
                    opacity: self.list_out,
                    offset: [ms.cx - (px + pw / 2.0), ms.cy - (py + ph / 2.0)],
                    scale: [kx, ky],
                    clip: needs_clip.then_some((
                        [ms.cx - ms.hx, ms.cy - ms.hy, 2.0 * ms.hx, 2.0 * ms.hy],
                        ms.r,
                    )),
                }
            }
            Opening::Grow => {
                let Some(gs) = m.grow else {
                    return ContentView {
                        opacity: 0.0,
                        offset: [0.0, 0.0],
                        scale: [1.0, 1.0],
                        clip: None,
                    };
                };
                let far = clamp01(
                    (m.t - menu::CONTENT_ZOOM_FROM) / (1.0 - menu::CONTENT_ZOOM_FROM).max(0.01),
                );
                let z = if self.list_out > 0.0 {
                    1.0 + menu::CONTENT_ZOOM * (1.0 - far).powf(1.5)
                } else {
                    1.0
                };
                let zoomed = (z - 1.0).abs() > 5e-4;
                let rx = if zoomed && !gs.along_y {
                    gs.dir * (z - 1.0) * pw / 2.0
                } else {
                    0.0
                };
                let ry = if zoomed && gs.along_y {
                    gs.dir * (z - 1.0) * ph / 2.0
                } else {
                    0.0
                };
                let lx = px + pw / 2.0;
                let ly = py + ph / 2.0;
                let insets = [
                    ph / 2.0 + (gs.cy - gs.hy - ry - ly) / z,
                    pw / 2.0 - (gs.cx + gs.hx - rx - lx) / z,
                    ph / 2.0 - (gs.cy + gs.hy - ry - ly) / z,
                    pw / 2.0 + (gs.cx - gs.hx - rx - lx) / z,
                ];
                let clip = if self.list_out > 0.0 && insets.iter().any(|&v| v > 0.5) {
                    Some((
                        [gs.cx - gs.hx, gs.cy - gs.hy, 2.0 * gs.hx, 2.0 * gs.hy],
                        gs.r,
                    ))
                } else {
                    None
                };
                ContentView {
                    opacity: self.list_out,
                    offset: [rx, ry],
                    scale: [z, z],
                    clip,
                }
            }
        }
    }

    /// Vertical jolt ride offset for the option list (logical px).
    pub fn list_ride_y(&self, control: [f32; 4], panel: [f32; 4], panel_radius: f32) -> f32 {
        self.measure(control, panel, panel_radius, [1.0; 3]).ride_y
    }

    /// Current panel shadow box `(rect, radius, opacity)` for painting the card drop shadow under
    /// the emerging or detached list; `None` while shut.
    pub fn panel_shadow(
        &self,
        control: [f32; 4],
        panel: [f32; 4],
        panel_radius: f32,
    ) -> Option<([f32; 4], f32, f32)> {
        let m = self.measure(control, panel, panel_radius, [1.0; 3]);
        let b = m.blob?;
        if m.out <= 0.001 {
            return None;
        }
        let bx = m.body_cx + b.x;
        let by = m.body_cy + b.y;
        Some(([bx - b.hx, by - b.hy, 2.0 * b.hx, 2.0 * b.hy], b.r, m.out))
    }

    /// The lens(es) for this popup on the current frame.
    /// - Shut: 1 lens (the control, `Kind::Button`).
    /// - Joined: 1 lens (control + melted card blob, `Kind::Button`).
    /// - Parted: 2 lenses (control `Kind::Button`, detached list `Kind::Surface` with
    ///   `tone_of: Some(control_index)` so its surface tone always matches the control).
    pub fn lenses(
        &self,
        control: [f32; 4],
        panel: [f32; 4],
        panel_radius: f32,
        surface: Rgb,
        control_index: usize,
    ) -> Vec<Lens> {
        let [ax, ay, aw, ah] = control;
        let [px, py, pw, ph] = panel;
        let m = self.measure(control, panel, panel_radius, surface);
        let unit = (ah * m.sc) / DESIGN_HEIGHT;
        let tune = glow_tune(self.opening, smallness(aw, ah));
        let wide = if self.glow_wide && m.blob.is_some() && tune.cover > 0.0 {
            smooth(0.0, 1.0, m.t)
        } else {
            0.0
        };
        let spreading = clamp01(self.glow_spread.x);
        let carried = self.is_morph() && self.glow_list && morph::CLOSE_SOFT && !self.goal;
        let home = if carried {
            1.0 - smooth(0.0, 1.0, m.t)
        } else {
            0.0
        };
        let reach = ah
            * m.sc
            * if self.glow_list {
                tune.select_reach + tune.select_spread * spreading
            } else {
                tune.reach + tune.spread * spreading
            };
        let lit = if self.glow.x > 0.004 {
            let (bx, by, bdiag) = m
                .blob
                .map_or((0.0, 0.0, 0.0), |b| (b.x, b.y, b.hx.hypot(b.hy)));
            let amount = self.glow.x.max(0.0)
                * tune.amount
                * if self.glow_list && !carried {
                    smooth(tune.select_leave.min(0.99), 1.0, m.t)
                } else {
                    1.0
                };
            let gx = lerp(lerp(self.glow_at[0], 0.0, home), bx, wide);
            let gy = lerp(lerp(self.glow_at[1] - m.sway_y, 0.0, home), by, wide);
            let gr = lerp(
                lerp(reach, reach.min(ah * m.sc * morph::CLOSE_GLOW_REACH), home),
                reach.max(2.0 * tune.cover * bdiag),
                wide,
            );
            Some((
                gx,
                gy,
                gr,
                amount,
                self.glow_wide || self.glow_list,
                tune.halo,
            ))
        } else {
            None
        };

        let light_tone = luminance(surface) > 0.5;
        let tint = if light_tone { [1.0; 3] } else { [0.0; 3] };

        // Case 1: Shut (no blob).
        let Some(blob) = m.blob else {
            let ([ox, oy], _) = self.pulled(aw, ah);
            let mut lens = Lens::button(ax, ay, aw, ah, None, surface);
            let melt = (cohesion_softness(ah) / 4.0).ceil() + 3.0;
            let rest_x = 8.0f32.max(melt);
            let rest_y = 10.0f32.max(melt);
            let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / aw.max(1.0);
            let sk = lerp(
                1.0,
                PRESS_SCALE.min(max_scale),
                self.sw_press.x.clamp(-0.12, 1.15),
            );
            let base_hx = (aw / 2.0) * sk + ah * HOVER_GROW * self.sw_x.x;
            let base_hy = (ah / 2.0) * sk + ah * HOVER_GROW * self.sw_y.x;
            let need_x = rest_x.max((m.body_hx - aw / 2.0 + ox.abs() + 2.0).ceil());
            let need_y = rest_y.max((m.body_hy - ah / 2.0 + oy.abs() + 2.0).ceil());
            let no_pull_x = rest_x.max((base_hx - aw / 2.0 + 2.0).ceil());
            let no_pull_y = rest_y.max((base_hy - ah / 2.0 + 2.0).ceil());
            let ex = (need_x - rest_x).max(0.0);
            let ey = (need_y - rest_y).max(0.0);
            lens.left -= ex;
            lens.top -= ey;
            lens.width += 2.0 * ex;
            lens.height += 2.0 * ey;
            lens.room = [(need_x - no_pull_x).max(0.0), (need_y - no_pull_y).max(0.0)];
            lens.cx = m.body_cx - lens.left;
            lens.cy = m.body_cy - lens.top;
            lens.hx = m.body_hx;
            lens.hy = m.body_hy;
            lens.unit = unit;
            let pc = clamp01(self.sw_press.x);
            lens.bevel = lerp(DESIGN_HEIGHT * 0.42, 62.0, pc);
            lens.shadow = 0.12 * lerp(0.55, 1.0, pc);
            lens.shadow_softness = 34.0 * lerp(0.6, 1.0, pc);
            lens.shadow_offset = 22.0 * lerp(0.5, 1.0, pc);
            if let Some(r) = lens.refraction.as_mut() {
                r.refract = lerp(44.0, 37.0, pc);
            }
            let shine = clamp01(self.light.x);
            if shine > 0.0 {
                lens.light = Some(lens.press_light(self.light_at[0], self.light_at[1], shine));
            }
            if let Some((gx, gy, gr, ga, _, _)) = lit {
                lens.glow = Some([gx, gy, gr, ga]);
                lens.glow_blob = 0.0;
            }
            return vec![lens];
        };

        // Case 2a: Opening::Grow — always a single lens morphing from control to card.
        if let Some(gs) = m.grow {
            let card = m.card;
            let left = (gs.cx - gs.hx).min(ax).floor() - PAD;
            let top = (gs.cy - gs.hy).min(ay).floor() - PAD;
            let right = (gs.cx + gs.hx).max(ax + aw).ceil() + PAD;
            let bottom = (gs.cy + gs.hy).max(ay + ah).ceil() + PAD_BOTTOM;
            let mut lens = Lens::button(
                gs.cx - gs.hx,
                gs.cy - gs.hy,
                2.0 * gs.hx,
                2.0 * gs.hy,
                Some(gs.r),
                surface,
            );
            lens.kind = if card >= 0.5 {
                Kind::Surface
            } else {
                Kind::Button
            };
            lens.popup_surface = card >= 0.5;
            lens.left = left;
            lens.top = top;
            lens.width = right - left;
            lens.height = bottom - top;
            lens.unit = unit;
            lens.cx = gs.cx - left;
            lens.cy = gs.cy - top;
            lens.hx = gs.hx;
            lens.hy = gs.hy;
            lens.radius = gs.r;
            lens.bevel = DESIGN_HEIGHT * 0.42;
            lens.band = None;
            lens.shadow = 0.12 * lerp(0.55, 1.0, m.t);
            lens.shadow_softness = 34.0 * lerp(0.6, 1.0, m.t);
            lens.shadow_offset = 22.0 * lerp(0.5, 1.0, m.t);
            lens.strength = 1.0 - card;
            lens.cursor_light = card < 0.5;
            lens.reflection = if m.parted { None } else { Some(ah) };
            lens.color = tint;
            if card > 0.0 {
                lens.border = Some(if light_tone { [0.0; 3] } else { [1.0; 3] });
                lens.border_alpha = card
                    * if light_tone {
                        surface_style::LINE_ALPHA_LIGHT
                    } else {
                        surface_style::LINE_ALPHA_DARK
                    };
                lens.border_width = surface_style::LINE_WIDTH;
            }
            lens.tune = Tune {
                bend_curve: lerp(1.6, surface_style::BEND_CURVE, card),
                bend_depth: lerp(1.0, surface_style::BEND_DEPTH, card),
                saturation: lerp(1.0, surface_style::SATURATION, card),
                frost_edge: surface_style::FROST_EDGE,
                fresnel: 1.0 - card,
                ..Tune::default()
            };
            lens.refraction = Some(Refraction {
                refract: 44.0,
                magnify: 0.0,
                dispersion: lerp(0.12, 0.0, card),
                blur_center: 0.35,
                blur_edge: 2.2,
                frost: surface_style::TINT,
                blur: surface_style::BLUR * card,
                blur_mix: surface_style::FROST_MIX,
                radial: 0.0,
            });
            if let Some((gx, gy, gr, ga, _, _)) = lit {
                lens.glow = Some([gx - blob.x, gy - blob.y, gr, ga]);
                lens.glow_blob = 0.0;
            }
            return vec![lens];
        }

        // Case 2b: Opening::Morph — single lens carrying the control and morphing surface over it.
        if let Some(ms) = m.morph {
            let carried_drop = self.morph_way() * morph::DROP;
            let left = ax.min(px).min(ms.cx - ms.hx).floor() - PAD;
            let top = ay.min(py).min(ms.cy - ms.hy).floor() - PAD - carried_drop.max(0.0);
            let right = (ax + aw).max(px + pw).max(ms.cx + ms.hx).ceil() + PAD;
            let bottom = (ay + ah).max(py + ph).max(ms.cy + ms.hy).ceil()
                + PAD_BOTTOM
                + (-carried_drop).max(0.0);
            let card = if m.parted { 1.0 } else { m.card };
            let mut lens = Lens::button(ax, ay, aw, ah, None, surface);
            lens.kind = if card >= 0.5 {
                Kind::Surface
            } else {
                Kind::Button
            };
            lens.popup_surface = card >= 0.5;
            lens.left = left;
            lens.top = top;
            lens.width = right - left;
            lens.height = bottom - top;
            lens.unit = unit;
            lens.bevel = DESIGN_HEIGHT * 0.42;
            lens.band = None;
            lens.shadow = if m.parted {
                0.0
            } else {
                0.12 * lerp(0.55, 1.0, m.t)
            };
            lens.shadow_softness = 34.0 * lerp(0.6, 1.0, m.t);
            lens.shadow_offset = 22.0 * lerp(0.5, 1.0, m.t);
            lens.strength = 1.0 - card;
            lens.cursor_light = card < 0.5;
            lens.reflection = if card < 0.5 { Some(ah) } else { None };
            lens.color = tint;
            if card > 0.0 {
                lens.border = Some(if light_tone { [0.0; 3] } else { [1.0; 3] });
                lens.border_alpha = card
                    * if light_tone {
                        surface_style::LINE_ALPHA_LIGHT
                    } else {
                        surface_style::LINE_ALPHA_DARK
                    };
                lens.border_width = surface_style::LINE_WIDTH;
            }
            lens.tune = Tune {
                bend_curve: lerp(1.6, surface_style::BEND_CURVE, card),
                bend_depth: lerp(1.0, surface_style::BEND_DEPTH, card),
                saturation: lerp(1.0, surface_style::SATURATION, card),
                frost_edge: surface_style::FROST_EDGE,
                fresnel: 1.0 - card,
                ..Tune::default()
            };
            lens.refraction = Some(Refraction {
                refract: 44.0,
                magnify: 0.0,
                dispersion: lerp(0.12, 0.0, card),
                blur_center: 0.35,
                blur_edge: 2.2,
                frost: surface_style::TINT,
                blur: surface_style::BLUR * card,
                blur_mix: surface_style::FROST_MIX,
                radial: 0.0,
            });
            if m.parted {
                lens.cx = ms.cx - left;
                lens.cy = ms.cy - top;
                lens.hx = ms.hx;
                lens.hy = ms.hy;
                lens.radius = ms.r;
                lens.blob = None;
                if let Some((gx, gy, gr, ga, on_blob, spill)) = lit
                    && on_blob
                {
                    lens.glow = Some([gx - blob.x, gy - blob.y, gr, ga]);
                    lens.glow_halo = Some([1.0, m.out * spill]);
                    lens.glow_blob = 1.0;
                }
            } else {
                lens.cx = m.body_cx - left;
                lens.cy = m.body_cy - top;
                lens.hx = m.body_hx;
                lens.hy = m.body_hy;
                lens.radius = 999.0;
                lens.blob = Some(blob);
                if let Some((gx, gy, gr, ga, on_blob, spill)) = lit {
                    lens.glow = Some([gx, gy, gr, ga]);
                    lens.glow_blob = if on_blob { 1.0 } else { 0.0 };
                    if on_blob {
                        lens.glow_halo = Some([2.0, m.out * spill]);
                    }
                }
            }
            return vec![lens];
        }

        // Case 2c: Joined (Stretch) — single lens with control body + melted card blob (no seam).
        if !m.parted {
            let left = ax.min(px).floor() - PAD;
            let top = ay.min(py).floor() - PAD;
            let right = (ax + aw).max(px + pw).ceil() + PAD;
            let bottom = (ay + ah).max(py + ph).ceil() + PAD_BOTTOM;
            let mut lens = Lens::button(ax, ay, aw, ah, None, surface);
            lens.left = left;
            lens.top = top;
            lens.width = right - left;
            lens.height = bottom - top;
            lens.unit = unit;
            lens.cx = m.body_cx - left;
            lens.cy = m.body_cy - top;
            lens.hx = m.body_hx;
            lens.hy = m.body_hy;
            lens.radius = 999.0;
            lens.blob = Some(blob);
            lens.bevel = DESIGN_HEIGHT * 0.42;
            lens.shadow = 0.12 * lerp(0.55, 1.0, m.t);
            lens.shadow_softness = 34.0 * lerp(0.6, 1.0, m.t);
            lens.shadow_offset = 22.0 * lerp(0.5, 1.0, m.t);
            lens.strength = 1.0;
            lens.tune = Tune {
                frost_edge: surface_style::FROST_EDGE,
                ..Tune::default()
            };
            lens.color = tint;
            lens.reflection = Some(ah);
            lens.cursor_light = true;
            lens.refraction = Some(Refraction {
                refract: 44.0,
                magnify: 0.0,
                dispersion: 0.12,
                blur_center: 0.35,
                blur_edge: 2.2,
                frost: surface_style::TINT,
                blur: 0.0,
                blur_mix: surface_style::FROST_MIX,
                radial: 0.0,
            });
            if let Some((gx, gy, gr, ga, on_blob, spill)) = lit {
                lens.glow = Some([gx, gy, gr, ga]);
                lens.glow_blob = if on_blob { 1.0 } else { 0.0 };
                if on_blob {
                    lens.glow_halo = Some([2.0, m.out * spill]);
                }
            }
            return vec![lens];
        }

        // Case 3: Parted — control lens (Kind::Button) + detached surface lens (Kind::Surface,
        // inheriting control's tone so it never flickers).
        let mut ctrl = Lens::button(ax, ay, aw, ah, None, surface);
        ctrl.cx = m.body_cx - ctrl.left;
        ctrl.cy = m.body_cy - ctrl.top;
        ctrl.hx = m.body_hx;
        ctrl.hy = m.body_hy;
        ctrl.unit = unit;
        ctrl.bevel = DESIGN_HEIGHT * 0.42;
        ctrl.shadow = 0.12 * lerp(0.55, 1.0, m.t);
        ctrl.shadow_softness = 34.0 * lerp(0.6, 1.0, m.t);
        ctrl.shadow_offset = 22.0 * lerp(0.5, 1.0, m.t);
        ctrl.reflection = Some(ah);
        ctrl.cursor_light = true;
        if let Some((gx, gy, gr, ga, on_blob, _)) = lit
            && !on_blob
        {
            ctrl.glow = Some([gx, gy, gr, ga]);
            ctrl.glow_blob = 0.0;
        }

        let bx = m.body_cx + blob.x;
        let by = m.body_cy + blob.y;
        let left = (bx - blob.hx).floor() - PAD;
        let top = (by - blob.hy).floor() - PAD;
        let width = (2.0 * blob.hx).ceil() + 2.0 * PAD;
        let height = (2.0 * blob.hy).ceil() + PAD + PAD_BOTTOM;
        let mut surf = Lens::button(
            bx - blob.hx,
            by - blob.hy,
            2.0 * blob.hx,
            2.0 * blob.hy,
            Some(blob.r),
            surface,
        );
        surf.kind = Kind::Surface;
        surf.popup_surface = true;
        surf.tone_of = Some(control_index);
        surf.left = left;
        surf.top = top;
        surf.width = width;
        surf.height = height;
        surf.unit = unit;
        surf.cx = bx - left;
        surf.cy = by - top;
        surf.hx = blob.hx;
        surf.hy = blob.hy;
        surf.radius = blob.r;
        surf.bevel = DESIGN_HEIGHT * 0.42;
        surf.band = None;
        surf.shadow = 0.0;
        surf.strength = 0.0;
        surf.cursor_light = false;
        surf.reflection = None;
        surf.color = tint;
        surf.border = Some(if light_tone { [0.0; 3] } else { [1.0; 3] });
        surf.border_alpha = if light_tone {
            surface_style::LINE_ALPHA_LIGHT
        } else {
            surface_style::LINE_ALPHA_DARK
        };
        surf.border_width = surface_style::LINE_WIDTH;
        surf.tune = Tune {
            bend_curve: surface_style::BEND_CURVE,
            bend_depth: surface_style::BEND_DEPTH,
            saturation: surface_style::SATURATION,
            frost_edge: surface_style::FROST_EDGE,
            fresnel: 0.0,
            ..Tune::default()
        };
        surf.refraction = Some(Refraction {
            refract: 44.0,
            magnify: 0.0,
            dispersion: 0.0,
            blur_center: 0.35,
            blur_edge: 2.2,
            frost: surface_style::TINT,
            blur: surface_style::BLUR,
            blur_mix: surface_style::FROST_MIX,
            radial: 0.0,
        });
        if let Some((gx, gy, gr, ga, on_blob, spill)) = lit
            && on_blob
        {
            surf.glow = Some([gx - blob.x, gy - blob.y, gr, ga]);
            surf.glow_halo = Some([1.0, m.out * spill]);
            surf.glow_blob = 1.0;
        }
        vec![ctrl, surf]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: [f32; 4] = [100.0, 100.0, 256.0, 48.0];
    const PANEL: [f32; 4] = [100.0, 160.0, 256.0, 212.0];
    const OPTS: [([f32; 4], bool); 5] = [
        ([106.0, 166.0, 244.0, 40.0], false),
        ([106.0, 206.0, 244.0, 40.0], false),
        ([106.0, 246.0, 244.0, 40.0], false),
        ([106.0, 286.0, 244.0, 40.0], false),
        ([106.0, 326.0, 244.0, 40.0], false),
    ];

    fn click_control(p: &mut Popup) {
        let on = Pointer {
            at: Some([180.0, 124.0]),
            down: true,
        };
        p.handle_pointer(CTRL, PANEL, &OPTS, on);
        p.step(CTRL, PANEL, 24.0, OPTS.len(), 1.0 / 144.0);
        p.handle_pointer(CTRL, PANEL, &OPTS, Pointer { down: false, ..on });
    }

    #[test]
    fn opens_on_release_detaches_into_surface_inheriting_tone_and_closes_cleanly_at_144hz() {
        for hz in [60.0f32, 120.0, 144.0, 165.0] {
            let dt = 1.0 / hz;
            let mut p = Popup::new();
            // Press held does not open yet.
            p.handle_pointer(
                CTRL,
                PANEL,
                &OPTS,
                Pointer {
                    at: Some([180.0, 124.0]),
                    down: true,
                },
            );
            assert!(!p.goal, "held press stays shut until release ({hz} Hz)");
            // Release on control opens it.
            p.handle_pointer(
                CTRL,
                PANEL,
                &OPTS,
                Pointer {
                    at: Some([180.0, 124.0]),
                    down: false,
                },
            );
            assert!(p.goal);

            let mut saw_joined = false;
            let mut saw_parted = false;
            for _ in 0..(hz * 2.0) as usize {
                let moving = p.step(CTRL, PANEL, 24.0, OPTS.len(), dt);
                let lenses = p.lenses(CTRL, PANEL, 24.0, [1.0; 3], 0);
                if lenses.len() == 1 && lenses[0].blob.is_some() {
                    saw_joined = true;
                }
                if lenses.len() == 2 {
                    saw_parted = true;
                    assert_eq!(lenses[1].kind, Kind::Surface);
                    assert_eq!(lenses[1].tone_of, Some(0));
                    assert_eq!(lenses[1].strength, 0.0);
                    assert!(!lenses[1].cursor_light);
                    assert!(lenses[1].reflection.is_none());
                }
                if !moving {
                    break;
                }
            }
            assert!(
                saw_joined,
                "should pass through joined blob phase ({hz} Hz)"
            );
            assert!(saw_parted, "should detach into surface lens ({hz} Hz)");
            assert!((p.option_state(4).0 - 1.0).abs() < 0.01);

            // Pick option 2 -> closes and rewinds cleanly to 1 lens with no blob.
            let picked = p.handle_pointer(
                CTRL,
                PANEL,
                &OPTS,
                Pointer {
                    at: Some([180.0, 260.0]),
                    down: true,
                },
            );
            assert_eq!(picked, Some(2));
            assert!(!p.goal);
            p.handle_pointer(
                CTRL,
                PANEL,
                &OPTS,
                Pointer {
                    at: Some([180.0, 260.0]),
                    down: false,
                },
            );
            let mut steps = 0;
            while p.step(CTRL, PANEL, 24.0, OPTS.len(), dt) {
                steps += 1;
                assert!(steps < (hz * 3.0) as usize, "close never settled ({hz} Hz)");
            }
            assert!(p.is_shut(), "cleanly shut at {hz} Hz");
            let lenses = p.lenses(CTRL, PANEL, 24.0, [1.0; 3], 0);
            assert_eq!(lenses.len(), 1);
            assert!(lenses[0].blob.is_none(), "no leftover blob at {hz} Hz");
            assert!(p.panel_shadow(CTRL, PANEL, 24.0).is_none());
            assert_eq!(p.option_state(0).0, 0.0);
        }
    }

    #[test]
    fn fast_reopen_during_close_does_not_show_options_before_glass() {
        let mut p = Popup::new();
        click_control(&mut p);
        // Open fully at jittered 144 Hz (6-7 ms steps).
        for i in 0..240 {
            let dt = if i % 2 == 0 { 0.0065 } else { 0.0073 };
            p.step(CTRL, PANEL, 24.0, OPTS.len(), dt);
        }
        assert!(p.option_state(0).0 > 0.99);
        // Start closing.
        p.handle_pointer(
            CTRL,
            PANEL,
            &OPTS,
            Pointer {
                at: Some([180.0, 124.0]),
                down: true,
            },
        );
        p.handle_pointer(
            CTRL,
            PANEL,
            &OPTS,
            Pointer {
                at: Some([180.0, 124.0]),
                down: false,
            },
        );
        // Rewind until glass is nearly closed (`open.x < 0.3`).
        for _ in 0..80 {
            p.step(CTRL, PANEL, 24.0, OPTS.len(), 1.0 / 144.0);
            if p.open.x < 0.3 {
                break;
            }
        }
        assert!(p.open.x < 0.3 && p.open.x > 0.02);
        // Reopen immediately while glass is small!
        click_control(&mut p);
        p.step(CTRL, PANEL, 24.0, OPTS.len(), 1.0 / 144.0);
        // Options MUST NOT be visible while glass is still below ITEMS_AT (0.85).
        assert_eq!(
            p.option_state(0).0,
            0.0,
            "options must not appear before glass opens (open.x={})",
            p.open.x
        );
    }

    #[test]
    fn releasing_press_outside_control_does_not_open() {
        let mut p = Popup::new();
        p.handle_pointer(
            CTRL,
            PANEL,
            &OPTS,
            Pointer {
                at: Some([180.0, 124.0]),
                down: true,
            },
        );
        for _ in 0..20 {
            p.step(CTRL, PANEL, 24.0, OPTS.len(), 1.0 / 144.0);
        }
        p.handle_pointer(
            CTRL,
            PANEL,
            &OPTS,
            Pointer {
                at: Some([500.0, 500.0]),
                down: false,
            },
        );
        assert!(!p.goal);
    }

    #[test]
    fn morph_popover_throws_opens_morphs_as_one_lens_and_soft_closes_at_144hz() {
        let ctrl = [150.0, 200.0, 156.0, 48.0];
        let panel = [84.0, 110.0, 288.0, 228.0];
        let close_btns = [
            ([100.0, 210.0, 256.0, 40.0], false),
            ([100.0, 256.0, 256.0, 40.0], false),
            ([100.0, 302.0, 256.0, 40.0], false),
        ];
        let dt = 1.0 / 144.0;
        let mut p = Popup::with_opening(Opening::Morph { from_bottom: true });
        let on = Pointer {
            at: Some([228.0, 224.0]),
            down: true,
        };
        p.handle_pointer(ctrl, panel, &close_btns, on);
        p.step(ctrl, panel, 26.0, 0, dt);
        p.handle_pointer(ctrl, panel, &close_btns, Pointer { down: false, ..on });
        assert!(p.goal);

        let mut saw_thrown_up = false;
        let mut saw_zoomed = false;
        let mut prev_scale = [1.0f32; 2];
        let mut max_step_jump = 0.0f32;
        for _ in 0..360 {
            let moving = p.step(ctrl, panel, 26.0, 0, dt);
            let lenses = p.lenses(ctrl, panel, 26.0, [1.0; 3], 0);
            assert_eq!(lenses.len(), 1, "morph always emits a single lens");
            let (_, sway) = p.control_transform(ctrl, panel, 26.0);
            let _ = sway;
            if p.recoil.x > 0.01 {
                saw_thrown_up = true;
            }
            let cv = p.content_view(ctrl, panel, 26.0, 16.0);
            if cv.opacity > 0.1 && cv.scale[0] < 0.95 {
                saw_zoomed = true;
            }
            if cv.opacity > 0.95 {
                max_step_jump = max_step_jump
                    .max((cv.scale[0] - prev_scale[0]).abs())
                    .max((cv.scale[1] - prev_scale[1]).abs());
            }
            prev_scale = cv.scale;
            if !moving {
                break;
            }
        }
        assert!(saw_thrown_up, "control should be thrown before morphing");
        assert!(saw_zoomed, "content should zoom in with the morphing glass");
        assert!(
            max_step_jump < 0.02,
            "content scale must settle smoothly without jumping (max jump {max_step_jump:.4})"
        );
        let cv = p.content_view(ctrl, panel, 26.0, 16.0);
        assert!((cv.opacity - 1.0).abs() < 0.01);
        assert!(cv.clip.is_none(), "settled popover needs no clip");
        assert!(p.label_opacity(ctrl, panel, 26.0) < 0.01);

        // Pick option 1 -> soft close settles back to shut control.
        let picked = p.handle_pointer(
            ctrl,
            panel,
            &close_btns,
            Pointer {
                at: Some([200.0, 276.0]),
                down: true,
            },
        );
        assert_eq!(picked, Some(1));
        p.handle_pointer(
            ctrl,
            panel,
            &close_btns,
            Pointer {
                at: Some([200.0, 276.0]),
                down: false,
            },
        );
        let mut steps = 0;
        while p.step(ctrl, panel, 26.0, 0, dt) {
            steps += 1;
            assert!(steps < 500, "morph close never settled");
        }
        assert!(p.is_shut());
        assert!((p.label_opacity(ctrl, panel, 26.0) - 1.0).abs() < 0.01);
    }

    #[test]
    fn grow_menu_swells_from_round_button_as_one_lens_and_closes_cleanly_at_144hz() {
        let ctrl = [180.0, 40.0, 48.0, 48.0];
        let panel = [116.0, 96.0, 176.0, 200.0];
        let items = [
            ([122.0, 102.0, 164.0, 36.0], false),
            ([122.0, 138.0, 164.0, 36.0], false),
            ([122.0, 174.0, 164.0, 36.0], false),
        ];
        let dt = 1.0 / 144.0;
        let mut p = Popup::with_opening(Opening::Grow);
        let on = Pointer {
            at: Some([204.0, 64.0]),
            down: true,
        };
        p.handle_pointer(ctrl, panel, &items, on);
        p.step(ctrl, panel, 24.0, items.len(), dt);
        p.handle_pointer(ctrl, panel, &items, Pointer { down: false, ..on });
        assert!(p.goal);

        let mut saw_content_zoom = false;
        for _ in 0..360 {
            let moving = p.step(ctrl, panel, 24.0, items.len(), dt);
            let lenses = p.lenses(ctrl, panel, 24.0, [1.0; 3], 0);
            assert_eq!(lenses.len(), 1, "grow always emits a single lens");
            assert!(
                lenses[0].blob.is_none(),
                "grow uses a single shape, no blob"
            );
            assert!(lenses[0].glow_halo.is_none(), "grow has no halo");
            let cv = p.content_view(ctrl, panel, 24.0, 0.0);
            if cv.opacity > 0.1 && cv.scale[0] > 1.01 {
                saw_content_zoom = true;
            }
            if !moving {
                break;
            }
        }
        assert!(
            saw_content_zoom,
            "grow content starts slightly larger and settles"
        );
        let cv = p.content_view(ctrl, panel, 24.0, 0.0);
        assert!((cv.opacity - 1.0).abs() < 0.01);
        assert!((cv.scale[0] - 1.0).abs() < 0.01);
        assert!(p.label_opacity(ctrl, panel, 24.0) < 0.01);

        // Close by clicking outside.
        p.handle_pointer(
            ctrl,
            panel,
            &items,
            Pointer {
                at: Some([10.0, 10.0]),
                down: true,
            },
        );
        p.handle_pointer(
            ctrl,
            panel,
            &items,
            Pointer {
                at: Some([10.0, 10.0]),
                down: false,
            },
        );
        let mut steps = 0;
        while p.step(ctrl, panel, 24.0, items.len(), dt) {
            steps += 1;
            assert!(steps < 500, "grow close never settled");
        }
        assert!(p.is_shut());
        assert!((p.label_opacity(ctrl, panel, 24.0) - 1.0).abs() < 0.01);
    }
}
