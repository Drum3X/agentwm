//! The sliding glass lens of a segmented control / tab bar (`GlassLens` in `glass-lens.tsx` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT). Lengths are logical pixels.

use super::{
    button::Pointer,
    lens::{Kind, Lens, Refraction, Rgb, Tune},
    tokens::{Motion, Spring, springs},
};

const OPTION_UNITS: f32 = 80.0;
const OPTICS: f32 = (OPTION_UNITS * 1.35) / 120.0;
const TRAVEL_W: f32 = 0.12;
const TRAVEL_H: f32 = 0.35;
const HOLD: f32 = 0.10;
const GRACE: f32 = 0.08;
const DRAG_THRESHOLD: f32 = 4.0;
const FADE_DURATION: f32 = 0.14;
const HOVER_DURATION: f32 = 0.20;

const LIGHT_RISE: f32 = 0.24;
const LIGHT_RISE_BOUNCE: f32 = 0.2;
const LIGHT_FADE: f32 = 0.42;

/// GLOW_BRIEF + GLOW.select for a surface landing on its option (`engine.ts`).
mod brief_glow {
    pub const AMOUNT: f32 = 3.55;
    pub const SELECT: f32 = 0.45;
    pub const REACH: f32 = 1.6;
    pub const SPREAD: f32 = 1.2;
    pub const HOLD: f32 = 0.05;
    pub const RISE_SPEED: f32 = 90.0;
    pub const FADE_SPEED: f32 = 11.0;
    pub const SPREAD_SPEED: f32 = 10.0;
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn luminance(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// CSS `ease-out` (cubic-bezier(0, 0, 0.58, 1)) approximated cleanly.
fn ease_out(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// CSS `ease` (cubic-bezier(0.25, 0.1, 0.25, 1)) for 200 ms tab hover tint.
fn css_ease(x: f32) -> f32 {
    let x = clamp01(x);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    let mut t = x;
    for _ in 0..4 {
        let u = 1.0 - t;
        let bx = 3.0 * u * u * t * 0.25 + 3.0 * u * t * t * 0.25 + t * t * t;
        let dx = 3.0 * u * u * 0.25 + 6.0 * u * t * 0.0 + 3.0 * t * t * 0.75;
        t = (t - (bx - x) / dx.max(1e-4)).clamp(0.0, 1.0);
    }
    let u = 1.0 - t;
    3.0 * u * u * t * 0.1 + 3.0 * u * t * t * 1.0 + t * t * t
}

/// One option's centre and size in track-local coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
struct OptBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl OptBox {
    fn from_rect(r: [f32; 4], track: [f32; 4]) -> OptBox {
        OptBox {
            x: r[0] - track[0] + r[2] / 2.0,
            y: r[1] - track[1] + r[3] / 2.0,
            w: r[2],
            h: r[3],
        }
    }
}

/// State of one `GlassTabs` segmented control.
#[derive(Debug, Clone, PartialEq)]
pub struct Tabs {
    pub selected: usize,
    active: bool,
    pressed: bool,
    moved: bool,
    was_down: bool,
    down_at: [f32; 2],
    drag_x: Option<f32>,
    /// Glass that appeared under a held press on another option, apart from the selection.
    apart: bool,
    /// That glass shrinking back out when the press chose nothing.
    leaving: bool,
    hold_timer: Option<f32>,
    grace_timer: Option<f32>,
    /// Flat highlight opacity (0..1) while fading out/in for `apart`.
    highlight_fade: f32,
    mx: Spring,
    my: Spring,
    mw: Spring,
    mh: Spring,
    press: Spring,
    bud: Spring,
    was_traveling: bool,
    /// Pointer press light (`LIGHT`).
    light: Spring,
    light_at: [f32; 2],
    /// Brief landing glow (`GLOW_BRIEF` + `GLOW.select`).
    glow: Spring,
    glow_spread: Spring,
    glow_hold: f32,
    /// Per-option hover progress (0..1 linear over 200 ms).
    hovers: Vec<f32>,
}

impl Tabs {
    pub fn new(selected: usize, count: usize) -> Tabs {
        Tabs {
            selected,
            active: false,
            pressed: false,
            moved: false,
            was_down: false,
            down_at: [0.0; 2],
            drag_x: None,
            apart: false,
            leaving: false,
            hold_timer: None,
            grace_timer: None,
            highlight_fade: 1.0,
            mx: Spring::default(),
            my: Spring::default(),
            mw: Spring::default(),
            mh: Spring::default(),
            press: Spring::default(),
            bud: Spring::at(1.0),
            was_traveling: false,
            light: Spring::default(),
            light_at: [0.0; 2],
            glow: Spring::default(),
            glow_spread: Spring::default(),
            glow_hold: 0.0,
            hovers: vec![0.0; count],
        }
    }

    fn place(&mut self, b: OptBox) {
        self.mx = Spring::at(b.x);
        self.my = Spring::at(b.y);
        self.mw = Spring::at(b.w);
        self.mh = Spring::at(b.h);
    }

    fn stop(&mut self, target: OptBox) {
        self.active = false;
        self.press = Spring::default();
        self.apart = false;
        self.leaving = false;
        self.bud = Spring::at(1.0);
        self.highlight_fade = 1.0;
        self.hold_timer = None;
        self.grace_timer = None;
        self.was_traveling = false;
        self.place(target);
    }

    fn nearest(x: f32, boxes: &[OptBox]) -> usize {
        boxes
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
            .map_or(0, |(i, _)| i)
    }

    fn clamp_goal(x: f32, boxes: &[OptBox]) -> OptBox {
        let near = boxes[Self::nearest(x, boxes)];
        let min_x = boxes.iter().map(|b| b.x).fold(f32::INFINITY, f32::min);
        let max_x = boxes.iter().map(|b| b.x).fold(f32::NEG_INFINITY, f32::max);
        OptBox {
            x: x.clamp(min_x, max_x),
            y: near.y,
            w: near.w,
            h: near.h,
        }
    }

    fn appear(&mut self, x: f32, boxes: &[OptBox]) {
        self.hold_timer = None;
        if !self.pressed || self.active || boxes.is_empty() {
            return;
        }
        let g = Self::clamp_goal(x, boxes);
        self.place(g);
        self.bud = Spring::default();
        self.press = Spring::at(1.0);
        self.apart = true;
        self.active = true;
        self.drag_x = Some(x);
    }

    fn trigger_brief_glow(&mut self) {
        if self.glow.x < 0.08 {
            self.glow_spread = Spring::default();
        }
        self.glow_hold = brief_glow::HOLD;
    }

    fn select(&mut self, index: usize, boxes: &[OptBox]) {
        if index >= boxes.len() {
            return;
        }
        if self.apart {
            self.apart = false;
            self.leaving = false;
            self.grace_timer = None;
            self.highlight_fade = 1.0;
        }
        if index != self.selected {
            if !self.active
                && let Some(&old) = boxes.get(self.selected)
            {
                self.place(old);
                self.active = true;
            }
            self.selected = index;
        }
    }

    /// Selects option `index` from the keyboard (the kit's arrow keys on a focused GlassTabs):
    /// the lens travels there as after a quick click.
    pub fn choose(&mut self, index: usize, track: [f32; 4], option_rects: &[[f32; 4]]) {
        let boxes: Vec<OptBox> = option_rects
            .iter()
            .map(|r| OptBox::from_rect(*r, track))
            .collect();
        self.select(index, &boxes);
    }

    /// Steps pointer interaction, timers, springs, hover tints, and landing glow by `dt` seconds.
    /// Returns `true` while anything is still moving.
    pub fn step(
        &mut self,
        track: [f32; 4],
        option_rects: &[[f32; 4]],
        pointer: Pointer,
        dt: f32,
    ) -> bool {
        if option_rects.is_empty() {
            return false;
        }
        if self.hovers.len() != option_rects.len() {
            self.hovers.resize(option_rects.len(), 0.0);
        }
        let boxes: Vec<OptBox> = option_rects
            .iter()
            .map(|r| OptBox::from_rect(*r, track))
            .collect();
        self.selected = self.selected.min(boxes.len() - 1);

        let began = pointer.down && !self.was_down;
        let ended = !pointer.down && self.was_down;
        self.was_down = pointer.down;

        let over_opt = pointer.at.and_then(|[px, py]| {
            option_rects
                .iter()
                .position(|r| px >= r[0] && py >= r[1] && px < r[0] + r[2] && py < r[1] + r[3])
        });

        if began && let Some(opt) = over_opt {
            let at = pointer.at.expect("over option");
            self.hold_timer = None;
            self.grace_timer = None;
            if self.leaving {
                self.stop(boxes[self.selected]);
            }
            self.pressed = true;
            self.moved = false;
            self.down_at = [at[0] - track[0], at[1] - track[1]];
            let other = !self.active && opt != self.selected;
            if other {
                self.hold_timer = Some(HOLD);
            } else if !self.active {
                self.place(boxes[self.selected]);
                self.active = true;
            }
            self.light_at = [self.down_at[0] - self.mx.x, self.down_at[1] - self.my.x];
        }

        if self.pressed
            && let Some([px, _]) = pointer.at
        {
            let lx = px - track[0];
            if !self.moved && (lx - self.down_at[0]).abs() >= DRAG_THRESHOLD {
                self.moved = true;
            }
            if self.moved {
                self.drag_x = Some(lx);
                if self.hold_timer.is_some() {
                    self.appear(lx, &boxes);
                }
            }
        }

        if ended && self.pressed {
            self.hold_timer = None;
            self.pressed = false;
            if self.moved {
                let x = self.drag_x.unwrap_or(self.mx.x);
                let near = Self::nearest(x, &boxes);
                if near != self.selected {
                    self.select(near, &boxes);
                } else {
                    self.apart = false;
                }
            } else if let Some(opt) = over_opt {
                // Quick click on an option selects it immediately.
                self.select(opt, &boxes);
            } else if self.apart {
                self.grace_timer = Some(GRACE);
            }
            self.drag_x = None;
        }

        // Advance hold and grace timers.
        let mut timer_active = false;
        if let Some(t) = self.hold_timer.as_mut() {
            *t -= dt;
            if *t <= 0.0 {
                let x = self.drag_x.unwrap_or(self.down_at[0]);
                self.appear(x, &boxes);
            } else {
                timer_active = true;
            }
        }
        if let Some(t) = self.grace_timer.as_mut() {
            *t -= dt;
            if *t <= 0.0 {
                self.grace_timer = None;
                if self.apart && !self.pressed {
                    self.leaving = true;
                }
            } else {
                timer_active = true;
            }
        }

        // Advance hover tints (200 ms CSS ease; frozen while glass is moving).
        let mut hover_moving = false;
        let hover_step = dt / HOVER_DURATION;
        for (i, h) in self.hovers.iter_mut().enumerate() {
            let target = if !self.active && over_opt == Some(i) && i != self.selected {
                1.0
            } else {
                0.0
            };
            if (*h - target).abs() <= hover_step {
                *h = target;
            } else {
                *h = (*h + hover_step * (target - *h).signum()).clamp(0.0, 1.0);
                hover_moving = true;
            }
        }

        // Highlight fade while glass is `apart`.
        let fade_target = if self.apart && !self.leaving {
            0.0
        } else {
            1.0
        };
        let fade_step = dt / FADE_DURATION;
        let mut fade_moving = false;
        if (self.highlight_fade - fade_target).abs() <= fade_step {
            self.highlight_fade = fade_target;
        } else {
            self.highlight_fade = (self.highlight_fade
                + fade_step * (fade_target - self.highlight_fade).signum())
            .clamp(0.0, 1.0);
            fade_moving = true;
        }

        // Step brief landing glow and pointer press light.
        let glow_on = self.glow_hold > 0.0;
        let holding_glow = self.glow_hold > 0.0;
        self.glow_hold = (self.glow_hold - dt).max(0.0);
        let ga = self.glow.step(
            if glow_on { brief_glow::SELECT } else { 0.0 },
            Motion {
                omega: if glow_on {
                    brief_glow::RISE_SPEED
                } else {
                    brief_glow::FADE_SPEED
                },
                zeta: 1.0,
            },
            dt,
        );
        let gb = self.glow_spread.step(
            if glow_on || self.glow.x > 0.004 {
                1.0
            } else {
                0.0
            },
            Motion {
                omega: brief_glow::SPREAD_SPEED,
                zeta: 1.0,
            },
            dt,
        );
        let glow_moving = holding_glow || ga || (gb && self.glow.x > 0.004);
        let lit = self.glow.x > 0.004 || self.glow_hold > 0.0;

        let light_motion = if self.pressed {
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
        let light_moving = self
            .light
            .step(if self.pressed { 1.0 } else { 0.0 }, light_motion, dt);

        if !self.active {
            self.place(boxes[self.selected]);
            return timer_active || hover_moving || fade_moving || glow_moving || light_moving;
        }

        let target = boxes[self.selected];
        let dragging = self.drag_x.is_some();
        let goal = if let Some(x) = self.drag_x {
            Self::clamp_goal(x, &boxes)
        } else if self.apart {
            OptBox {
                x: self.mx.x,
                y: self.my.x,
                w: self.mw.x,
                h: self.mh.x,
            }
        } else {
            target
        };
        let spring = if dragging {
            springs::DRAG
        } else {
            springs::SLIDE
        };
        let a = self.mx.step(goal.x, spring, dt);
        let b = self.my.step(goal.y, spring, dt);
        let c = self.mw.step(goal.w, spring, dt);
        let d = self.mh.step(goal.h, spring, dt);
        let traveling =
            !dragging && (self.mx.x - goal.x).hypot(self.my.x - goal.y) > target.w * 0.06;
        if self.was_traveling && !traveling && !self.pressed && !self.apart && !self.leaving {
            self.trigger_brief_glow();
        }
        self.was_traveling = traveling;
        let open = self.pressed || traveling || self.apart;
        let e = self
            .press
            .step(if open { 1.0 } else { 0.0 }, springs::PRESS, dt);
        let g = self
            .bud
            .step(if self.leaving { 0.0 } else { 1.0 }, springs::PRESS, dt);
        if self.leaving && self.bud.x < 0.02 {
            self.stop(target);
            return hover_moving || fade_moving;
        }
        let moving = a || b || c || d || e || g;
        if !moving && !self.pressed && !self.apart && !lit && self.light.x < 0.004 {
            self.stop(target);
        }
        moving || timer_active || hover_moving || fade_moving || glow_moving || light_moving
    }

    /// True while the glass lens is out over the track.
    pub fn is_moving(&self) -> bool {
        self.active
    }

    /// True while the lens is clear and traveling (selected label shows as unselected beneath).
    pub fn is_traveling(&self) -> bool {
        self.active && !self.leaving && self.press.x > 0.2
    }

    /// Flat highlight opacity (0 while the glass lens covers the selection, fading when `apart`).
    pub fn highlight_opacity(&self) -> f32 {
        if self.active && !self.apart {
            0.0
        } else {
            ease_out(self.highlight_fade)
        }
    }

    /// Eased hover progress (0..1) for option `index`.
    pub fn hover_amount(&self, index: usize) -> f32 {
        self.hovers.get(index).copied().map_or(0.0, css_ease)
    }

    /// Front-layer frost opacity (0..1) and lens pill rect `[x, y, w, h]` in screen/surface coords
    /// when the frosted lens needs the crisp selected label drawn above it.
    pub fn front_layer(&self, track: [f32; 4]) -> Option<(f32, [f32; 4])> {
        if !self.active {
            return None;
        }
        let s = self.bud.x.clamp(0.0, 1.15);
        if s < 0.02 {
            return None;
        }
        let p = self.press.x.clamp(-0.12, 1.15);
        let pc = clamp01(self.press.x);
        let frost = 1.0 - pc;
        if frost <= 0.01 {
            return None;
        }
        let hx = (self.mw.x / 2.0) * (1.0 + TRAVEL_W * p) * s;
        let hy = (self.mh.x / 2.0) * (1.0 + TRAVEL_H * p) * s;
        let cx = track[0] + self.mx.x;
        let cy = track[1] + self.my.x;
        Some((frost, [cx - hx, cy - hy, 2.0 * hx, 2.0 * hy]))
    }

    /// The sliding glass lens (`over: true`, `Kind::Surface`), or `None` while resting.
    pub fn lens(&self, track: [f32; 4], surface: Rgb) -> Option<Lens> {
        if !self.active {
            return None;
        }
        let s = self.bud.x.clamp(0.0, 1.15);
        if s < 0.02 {
            return None;
        }
        let p = self.press.x.clamp(-0.12, 1.15);
        let pc = clamp01(self.press.x);
        let frost = 1.0 - pc;
        let pad_x = 16.0;
        let tall = self.mh.x.max(track[3] - 8.0);
        let pad_top = (tall * 0.3 + 6.0).round();
        let pad_bottom = (tall * 1.1 + 8.0).round();
        let unit = (self.mh.x / OPTION_UNITS) * s;
        let hx = (self.mw.x / 2.0) * (1.0 + TRAVEL_W * p) * s;
        let hy = (self.mh.x / 2.0) * (1.0 + TRAVEL_H * p) * s;
        let bevel = lerp(OPTION_UNITS * 0.42, 62.0 * OPTICS, pc);
        let light_page = luminance(surface) > 0.5;
        let color = if light_page {
            [1.0; 3]
        } else {
            [64.0 / 255.0; 3]
        };

        let mut lens = Lens::button(track[0], track[1], track[2], track[3], None, surface);
        lens.kind = Kind::Surface;
        lens.tabs_lens = true;
        lens.over = true;
        lens.left = track[0] - pad_x;
        lens.top = track[1] - pad_top;
        lens.width = track[2] + 2.0 * pad_x;
        lens.height = track[3] + pad_top + pad_bottom;
        lens.unit = unit.max(1e-3);
        lens.cx = pad_x + self.mx.x;
        lens.cy = pad_top + self.my.x;
        lens.hx = hx;
        lens.hy = hy;
        lens.radius = 999.0;
        lens.bevel = bevel;
        lens.band = None;
        lens.shadow = 0.12 * lerp(0.55, 1.0, pc);
        lens.shadow_softness = 34.0 * OPTICS * lerp(0.6, 1.0, pc);
        lens.shadow_offset = 22.0 * OPTICS * lerp(0.5, 1.0, pc);
        lens.strength = pc;
        lens.color = color;
        lens.surface = surface;
        lens.edge_clear = 0.0;
        lens.cursor_light = true;
        lens.reflection = Some(tall);
        lens.tune = Tune::default();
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
        let shine = clamp01(self.light.x);
        if shine > 0.0 {
            lens.light = Some(lens.press_light(self.light_at[0], self.light_at[1], shine));
        }
        if self.glow.x > 0.004 {
            let far = clamp01(self.glow_spread.x);
            let reach = self.mh.x * (brief_glow::REACH + brief_glow::SPREAD * far);
            lens.glow = Some([0.0, 0.0, reach, self.glow.x.max(0.0) * brief_glow::AMOUNT]);
        }
        Some(lens)
    }
}

/// How far the selection's rim pulls what is under it in (design units): gentle, so an icon
/// under it bends a little at the rim instead of being drawn out into spikes there.
pub const SELECTION_REFRACT: f32 = 4.0;

/// The Tabs lens fully pressed (clear: no frost, bending and magnifying what is under it) as a
/// selection that keeps one size: its body is `rect` with corners of `corner`, without the
/// travel stretch, the press light or the landing glow. For a selection that only slides.
pub fn selection_lens(rect: [f32; 4], corner: f32, surface: Rgb) -> Lens {
    let [x, y, w, h] = rect;
    let pad = 16.0;
    let unit = h / OPTION_UNITS;
    let mut lens = Lens::button(x, y, w, h, Some(corner), surface);
    lens.kind = Kind::Surface;
    lens.tabs_lens = true;
    lens.over = true;
    lens.left = x - pad;
    lens.top = y - pad;
    lens.width = w + 2.0 * pad;
    lens.height = h + 2.0 * pad;
    lens.unit = unit.max(1e-3);
    lens.cx = pad + w / 2.0;
    lens.cy = pad + h / 2.0;
    lens.hx = w / 2.0;
    lens.hy = h / 2.0;
    lens.radius = corner;
    lens.bevel = OPTION_UNITS * 0.42;
    lens.band = None;
    lens.shadow = 0.0;
    lens.shadow_softness = 34.0 * OPTICS;
    lens.shadow_offset = 22.0 * OPTICS;
    lens.strength = 1.0;
    lens.color = if luminance(surface) > 0.5 {
        [1.0; 3]
    } else {
        [64.0 / 255.0; 3]
    };
    lens.surface = surface;
    lens.edge_clear = 0.0;
    lens.cursor_light = false;
    lens.reflection = Some(h);
    lens.tune = Tune::default();
    lens.refraction = Some(Refraction {
        refract: SELECTION_REFRACT,
        magnify: 0.03,
        dispersion: 0.0,
        blur_center: 0.35,
        blur_edge: 2.2,
        frost: 0.0,
        blur: 0.0,
        blur_mix: 1.0,
        radial: 0.0,
    });
    lens
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: [f32; 4] = [100.0, 100.0, 292.0, 48.0];
    const OPTS: [[f32; 4]; 4] = [
        [104.0, 104.0, 62.0, 40.0],
        [170.0, 104.0, 72.0, 40.0],
        [246.0, 104.0, 78.0, 40.0],
        [328.0, 104.0, 60.0, 40.0],
    ];

    #[test]
    fn choosing_from_the_keyboard_slides_the_lens_as_a_click_does() {
        let mut tabs = Tabs::new(0, 4);
        tabs.step(TRACK, &OPTS, Pointer::default(), 1.0 / 144.0);
        tabs.choose(3, TRACK, &OPTS);
        assert_eq!(tabs.selected, 3);
        let mut lens_at = Vec::new();
        for _ in 0..600 {
            let moving = tabs.step(TRACK, &OPTS, Pointer::default(), 1.0 / 144.0);
            if let Some(l) = tabs.lens(TRACK, [1.0; 3]) {
                lens_at.push(l.left + l.cx);
            }
            if !moving {
                break;
            }
        }
        assert!(lens_at.len() > 10, "the lens travels");
        assert!(lens_at.first().unwrap() < lens_at.last().unwrap());
        assert!(tabs.lens(TRACK, [1.0; 3]).is_none(), "and settles");
        assert_eq!(tabs.highlight_opacity(), 1.0);
        tabs.choose(9, TRACK, &OPTS);
        assert_eq!(tabs.selected, 3, "no such option");
    }

    #[test]
    fn quick_click_slides_lens_lights_briefly_on_landing_and_settles_at_144hz() {
        let mut tabs = Tabs::new(1, 4);
        assert!(tabs.lens(TRACK, [1.0; 3]).is_none(), "rests without glass");
        let pt = Pointer {
            at: Some([285.0, 124.0]),
            down: true,
        };
        tabs.step(TRACK, &OPTS, pt, 1.0 / 144.0);
        tabs.step(TRACK, &OPTS, Pointer { down: false, ..pt }, 1.0 / 144.0);
        assert_eq!(tabs.selected, 2);
        assert!(tabs.is_moving());
        let mut saw_clear = false;
        let mut saw_front = false;
        let mut saw_glow = false;
        for _ in 0..400 {
            let moving = tabs.step(TRACK, &OPTS, Pointer::default(), 1.0 / 144.0);
            if let Some(l) = tabs.lens(TRACK, [1.0; 3]) {
                assert!(l.over);
                assert_eq!(l.kind, Kind::Surface);
                if l.refraction.unwrap().frost < 0.2 {
                    saw_clear = true;
                }
                if l.glow.is_some() {
                    saw_glow = true;
                }
            }
            if tabs.front_layer(TRACK).is_some() {
                saw_front = true;
            }
            if !moving {
                break;
            }
        }
        assert!(saw_clear, "lens cleared while traveling");
        assert!(saw_front, "front layer faded in as lens frosted");
        assert!(saw_glow, "brief glow lit on landing");
        assert!(!tabs.is_moving(), "settled back to flat highlight");
    }

    #[test]
    fn hold_and_drag_follows_pointer_and_selects_option_under_release() {
        let mut tabs = Tabs::new(0, 4);
        // Press on selected option 0 -> opens lens immediately.
        let p0 = Pointer {
            at: Some([135.0, 124.0]),
            down: true,
        };
        tabs.step(TRACK, &OPTS, p0, 1.0 / 144.0);
        assert!(tabs.is_moving());
        // Drag smoothly to option 3 at 144 Hz.
        for i in 1..=30 {
            let x = 135.0 + (358.0 - 135.0) * (i as f32 / 30.0);
            tabs.step(
                TRACK,
                &OPTS,
                Pointer {
                    at: Some([x, 124.0]),
                    down: true,
                },
                1.0 / 144.0,
            );
        }
        // Release over option 3 -> selects 3.
        tabs.step(
            TRACK,
            &OPTS,
            Pointer {
                at: Some([358.0, 124.0]),
                down: false,
            },
            1.0 / 144.0,
        );
        assert_eq!(tabs.selected, 3);
    }

    #[test]
    fn hold_on_other_option_appears_after_100ms_and_leaves_if_released_outside() {
        let mut tabs = Tabs::new(0, 4);
        let p2 = Pointer {
            at: Some([285.0, 124.0]),
            down: true,
        };
        for _ in 0..20 {
            tabs.step(TRACK, &OPTS, p2, 1.0 / 144.0);
        }
        assert!(tabs.is_moving(), "glass appeared after 100 ms hold");
        assert!(tabs.apart);
        // Release outside -> grace timer -> leaves -> back to selected 0.
        tabs.step(
            TRACK,
            &OPTS,
            Pointer {
                at: Some([10.0, 10.0]),
                down: false,
            },
            1.0 / 144.0,
        );
        for _ in 0..300 {
            tabs.step(TRACK, &OPTS, Pointer::default(), 1.0 / 144.0);
        }
        assert_eq!(tabs.selected, 0);
        assert!(!tabs.is_moving());
    }
}
