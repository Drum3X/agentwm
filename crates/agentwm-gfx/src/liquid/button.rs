//! A glass button's motion under the pointer, as Liquid Glass UI moves it
//! (github.com/bilalgursen/liquid-glass at ce60ac1, MIT): the hover swell and the press from
//! `GlassLayer` (glass-layer.tsx), and from engine.ts the light of a press (LIGHT, `stepLight`),
//! the flash a press sets off (GLOW, `flash`, `stepFlash`, `flashOf`) and the pull of a held
//! pointer (PULL, `stepPull`; its motion and numbers are Glass HQ's liquid-glass 0.0.2, MIT).
//! Lengths are logical pixels; places are on the screen unless said otherwise.

use super::{
    lens::{Lens, Rgb},
    tokens::{DESIGN_HEIGHT, Motion, Spring, springs},
};

const PRESS_SCALE: f32 = 1.08;
const HOVER_SCALE: f32 = 1.04;
const HOVER_GROW: f32 = 0.08;
const MAX_GROW_PX: f32 = 6.0;

/// LIGHT: how the light of a press comes up and fades.
const LIGHT_RISE: f32 = 0.24;
const LIGHT_RISE_BOUNCE: f32 = 0.2;
const LIGHT_FADE: f32 = 0.42;

/// GLOW, and GLOW_SMALL for glass not much wider than tall.
#[derive(Clone, Copy)]
struct Glow {
    amount: f32,
    stack: f32,
    reach: f32,
    spread: f32,
    hold: f32,
    rise_speed: f32,
    fade_speed: f32,
    spread_speed: f32,
}
const GLOW: Glow = Glow {
    amount: 3.55,
    stack: 3.0,
    reach: 1.65,
    spread: 3.0,
    hold: 0.2,
    rise_speed: 60.0,
    fade_speed: 5.5,
    spread_speed: 5.0,
};
const GLOW_SMALL: Glow = Glow {
    reach: 0.7,
    spread: 0.7,
    rise_speed: 24.0,
    ..GLOW
};

/// PULL.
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

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `rubberBand`: an offset that gives less and less the further it goes, never past `limit`.
pub fn rubber_band(offset: f32, limit: f32, resistance: f32) -> f32 {
    if limit <= 0.0 {
        return 0.0;
    }
    offset.signum() * limit * (1.0 - 1.0 / ((offset.abs() * resistance) / limit + 1.0))
}

/// What the pointer does to a button this frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pointer {
    /// Where it is, if on this screen.
    pub at: Option<[f32; 2]>,
    /// Whether its button is held.
    pub down: bool,
}

/// A pull: where the press began, where the glass rested then, and where the pointer is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    from: [f32; 2],
    rest: [f32; 2],
    now: [f32; 2],
}

/// One glass button's springs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Button {
    press: Spring,
    grow_x: Spring,
    grow_y: Spring,
    scale: Spring,
    /// The light of a press, and where it landed from the button's centre.
    light: Spring,
    light_at: [f32; 2],
    /// The flash of a press: how bright, how far spread, where, how long it holds, how many
    /// presses' worth, and whether a press still holds it.
    flash: Spring,
    spread: Spring,
    flash_at: [f32; 2],
    hold: f32,
    level: f32,
    lit: bool,
    pull_x: Spring,
    pull_y: Spring,
    held: Option<Held>,
    hovered: bool,
    pressed: bool,
    /// Whether the pointer's button was down at the last step: a press begins only as it goes
    /// down, so glass a held press is dragged over is not pressed too.
    was_down: bool,
    /// GlassPopup: how far open the surface this press opened is; while it is, the flash holds
    /// until the surface is COVER_UNTIL open and then fades fast (`coverUntil`, `coverFadeSpeed`).
    cover: Option<f32>,
}

/// GLOW.coverUntil and GLOW.coverFadeSpeed.
const COVER_UNTIL: f32 = 0.1;
const COVER_FADE_SPEED: f32 = 10.0;

impl Button {
    pub fn new() -> Button {
        Button {
            scale: Spring::at(1.0),
            ..Button::default()
        }
    }

    /// Whether `at` is on the button's body `[x, y, w, h]` with `radius` corners.
    pub fn over(body: [f32; 4], radius: f32, at: [f32; 2]) -> bool {
        let [x, y, w, h] = body;
        let r = radius.min(w / 2.0).min(h / 2.0);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let qx = (at[0] - cx).abs() - (w / 2.0 - r);
        let qy = (at[1] - cy).abs() - (h / 2.0 - r);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r <= 0.0
    }

    /// Moves it `dt` seconds on, for the pointer as it is now over a button whose body at rest is
    /// `body` (`[x, y, w, h]`) with corners of `radius`; false once nothing moves.
    pub fn step(&mut self, body: [f32; 4], radius: f32, pointer: Pointer, dt: f32) -> bool {
        let [x, y, w, h] = body;
        let centre = [x + w / 2.0, y + h / 2.0];
        // While a press holds other glass, the pointer belongs to that glass (as the kit's pointer
        // capture has it): this one is not hovered.
        let over = pointer.at.is_some_and(|at| Button::over(body, radius, at))
            && (!pointer.down || self.pressed || !self.was_down);
        // A press begins on the glass; the glass stays held, pulled after the pointer, until it
        // lets go.
        let began = pointer.down && !self.was_down;
        self.was_down = pointer.down;
        if began && !self.pressed && over {
            let at = pointer.at.expect("over the glass");
            self.pressed = true;
            self.held = Some(Held {
                from: at,
                rest: centre,
                now: at,
            });
            self.light_at = [at[0] - centre[0], at[1] - centre[1]];
            self.start_flash(
                [
                    (at[0] - centre[0]).clamp(-w / 2.0, w / 2.0),
                    (at[1] - centre[1]).clamp(-h / 2.0, h / 2.0),
                ],
                w,
                h,
            );
        }
        if !pointer.down && self.pressed {
            self.pressed = false;
            self.held = None;
            self.lit = false;
        }
        if let (Some(held), Some(at)) = (self.held.as_mut(), pointer.at) {
            held.now = at;
        }
        self.hovered = over;
        let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / w.max(1.0);
        let down = self.pressed;
        let hov = if over || down { 1.0 } else { 0.0 };
        let target = if down {
            PRESS_SCALE.min(max_scale)
        } else if hov > 0.0 {
            HOVER_SCALE.min(max_scale)
        } else {
            1.0
        };
        let mut moving = self
            .press
            .step(if down { 1.0 } else { 0.0 }, springs::PRESS, dt);
        moving |= self.grow_x.step(hov, springs::HOVER_X, dt);
        moving |= self.grow_y.step(hov, springs::HOVER_Y, dt);
        moving |= self.scale.step(target, springs::PRESS, dt);
        let light_to = if down { 1.0 } else { 0.0 };
        let motion = if down {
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
        moving |= self.light.step(light_to, motion, dt);
        moving |= self.step_flash(w, h, dt);
        moving |= self.step_pull(w, h, dt);
        moving
    }

    fn tune(w: f32, h: f32) -> Glow {
        let small = 1.0 - smooth(2.0, 2.4, w / h.max(1.0));
        let mix = |a: f32, b: f32| lerp(a, b, small);
        Glow {
            amount: mix(GLOW.amount, GLOW_SMALL.amount),
            stack: mix(GLOW.stack, GLOW_SMALL.stack),
            reach: mix(GLOW.reach, GLOW_SMALL.reach),
            spread: mix(GLOW.spread, GLOW_SMALL.spread),
            hold: mix(GLOW.hold, GLOW_SMALL.hold),
            rise_speed: mix(GLOW.rise_speed, GLOW_SMALL.rise_speed),
            fade_speed: mix(GLOW.fade_speed, GLOW_SMALL.fade_speed),
            spread_speed: mix(GLOW.spread_speed, GLOW_SMALL.spread_speed),
        }
    }

    /// Its glass now: centre and half size, for a body `[x, y, w, h]` at rest (swollen, pressed
    /// and pulled, as [`Button::lens`] draws it).
    pub fn shape(&self, body: [f32; 4]) -> [f32; 4] {
        let [x, y, w, h] = body;
        let p = self.press.x.clamp(-0.12, 1.15);
        let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / w.max(1.0);
        let k = lerp(1.0, PRESS_SCALE.min(max_scale), p);
        let grow = h * HOVER_GROW;
        let ([ox, oy], [sx, sy]) = self.pulled(w, h);
        [
            x + w / 2.0 + ox,
            y + h / 2.0 + oy,
            ((w / 2.0) * k + grow * self.grow_x.x) * sx,
            ((h / 2.0) * k + grow * self.grow_y.x) * sy,
        ]
    }

    /// How much its host (and the content on it) is scaled: the swell and the press.
    pub fn grown(&self) -> f32 {
        self.scale.x.max(0.5)
    }

    /// Lights it as a press would at `at` (from its centre), without pressing it: GlassPopup's
    /// `light`, for a press on a control whose surface is out. `gain` of a press's worth adds to
    /// what is still lit; `anywhere` leaves the point where it is (a choice in the list), where a
    /// press on the control is held to its box.
    pub fn light_up(&mut self, at: [f32; 2], w: f32, h: f32, gain: f32, anywhere: bool) {
        let at = if anywhere {
            at
        } else {
            [
                at[0].clamp(-w / 2.0, w / 2.0),
                at[1].clamp(-h / 2.0, h / 2.0),
            ]
        };
        self.start_flash(at, w, h);
        let tune = Button::tune(w, h);
        self.level = (self.flash.x.max(0.0) + gain).min(tune.stack);
        self.lit = false;
    }

    /// The flash now: where it is from the centre, how far it reaches, how bright, and how far
    /// it has spread (0 to 1).
    pub fn flash(&self, body: [f32; 4]) -> Option<[f32; 5]> {
        let [_, _, w, h] = body;
        if self.flash.x <= 0.004 {
            return None;
        }
        let tune = Button::tune(w, h);
        let spread = self.spread.x.clamp(0.0, 1.0);
        let reach = tune.reach + tune.spread * spread;
        Some([
            self.flash_at[0],
            self.flash_at[1],
            h * reach * self.grown(),
            self.flash.x.max(0.0) * tune.amount,
            spread,
        ])
    }

    /// GlassPopup: the press that lit it is opening a surface, now `open` (0 to 1) of the way;
    /// None once it is not.
    pub fn set_cover(&mut self, open: Option<f32>) {
        self.cover = open;
    }

    fn start_flash(&mut self, at: [f32; 2], w: f32, h: f32) {
        let tune = Button::tune(w, h);
        if self.flash.x < 0.08 {
            self.spread = Spring::default();
        }
        self.flash_at = at;
        self.level = (self.flash.x.max(0.0) + 1.0).min(tune.stack);
        self.hold = tune.hold;
        self.lit = true;
    }

    fn step_flash(&mut self, w: f32, h: f32, dt: f32) -> bool {
        let tune = Button::tune(w, h);
        let covering = self.cover.map(|open| open < COVER_UNTIL);
        let lit = covering.unwrap_or(self.lit || self.hold > 0.0);
        let holding = covering.is_none() && self.hold > 0.0;
        self.hold = (self.hold - dt).max(0.0);
        let a = self.flash.step(
            if lit { self.level } else { 0.0 },
            Motion {
                omega: if lit {
                    tune.rise_speed
                } else if covering.is_some() {
                    COVER_FADE_SPEED
                } else {
                    tune.fade_speed
                },
                zeta: 1.0,
            },
            dt,
        );
        let b = self.spread.step(
            if lit || self.flash.x > 0.004 {
                1.0
            } else {
                0.0
            },
            Motion {
                omega: tune.spread_speed,
                zeta: 1.0,
            },
            dt,
        );
        holding || a || (b && self.flash.x > 0.004)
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

    /// The pull's offset and its stretch along each axis (`sx`, `sy`).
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

    /// The glass of this button with body `[x, y, w, h]` at rest, as it is now: swollen, pressed,
    /// pulled and lit. `corner`: None for a pill.
    pub fn lens(&self, body: [f32; 4], corner: Option<f32>, surface: Rgb) -> Lens {
        let [x, y, w, h] = body;
        let mut lens = Lens::button(x, y, w, h, corner, surface);
        let p = self.press.x.clamp(-0.12, 1.15);
        let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / w.max(1.0);
        let k = lerp(1.0, PRESS_SCALE.min(max_scale), p);
        let grow = h * HOVER_GROW;
        let ([ox, oy], [sx, sy]) = self.pulled(w, h);
        let hy = (h / 2.0) * k + grow * self.grow_y.x;
        let hx = ((w / 2.0) * k + grow * self.grow_x.x) * sx;
        // The host is scaled as the glass swells, and the shading with it.
        let s = self.scale.x.max(0.5);
        let pc = self.press.x.clamp(0.0, 1.0);
        let unit = h / DESIGN_HEIGHT * s;
        let bevel = lerp(DESIGN_HEIGHT * 0.42, 62.0, pc);
        let radius = corner.map_or(999.0, |c| c * hy / (h / 2.0));
        // Room on the canvas for the swell and the pull.
        let ex = (hx - w / 2.0).max(0.0).ceil() + ox.abs().ceil() + 2.0;
        let ey = (hy * sy - h / 2.0).max(0.0).ceil() + oy.abs().ceil() + 2.0;
        lens.left -= ex;
        lens.top -= ey;
        lens.width += 2.0 * ex;
        lens.height += 2.0 * ey;
        lens.cx += ex + ox;
        lens.cy += ey + oy;
        lens.hx = hx;
        lens.hy = hy * sy;
        lens.radius = radius;
        lens.unit = unit;
        lens.bevel = if corner.is_some() {
            bevel.min(radius / unit * 1.2)
        } else {
            bevel
        };
        lens.band = corner.map(|_| bevel * 0.35);
        lens.shadow = 0.12 * lerp(0.55, 1.0, pc);
        lens.shadow_softness = 34.0 * lerp(0.6, 1.0, pc);
        lens.shadow_offset = 22.0 * lerp(0.5, 1.0, pc);
        if let Some(r) = lens.refraction.as_mut() {
            r.refract = lerp(44.0, 37.0, pc);
        }
        // The light of a press stays where the press began (`shineOf`).
        let shine = self.light.x.clamp(0.0, 1.0);
        if shine > 0.0 {
            lens.light = Some(lens.press_light(self.light_at[0], self.light_at[1], shine));
        }
        // The flash (`flashOf`).
        if self.flash.x > 0.004 {
            let tune = Button::tune(w, h);
            let reach = tune.reach + tune.spread * self.spread.x.clamp(0.0, 1.0);
            lens.glow = Some([
                self.flash_at[0],
                self.flash_at[1],
                h * reach * s,
                self.flash.x.max(0.0) * tune.amount,
            ]);
        }
        lens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: [f32; 4] = [100.0, 100.0, 160.0, 48.0];

    fn run(b: &mut Button, pointer: Pointer, seconds: f32) {
        for _ in 0..(seconds * 120.0) as usize {
            b.step(BODY, 24.0, pointer, 1.0 / 120.0);
        }
    }

    #[test]
    fn hovering_swells_it_and_pressing_grows_it_then_it_settles_back() {
        let mut b = Button::new();
        let rest = b.lens(BODY, None, [1.0; 3]);
        let on = Pointer {
            at: Some([180.0, 124.0]),
            down: false,
        };
        run(&mut b, on, 1.0);
        let hovered = b.lens(BODY, None, [1.0; 3]);
        // Swollen by 8 % of its height each way.
        assert!(
            (hovered.hx - rest.hx - 48.0 * 0.08).abs() < 0.1,
            "{}",
            hovered.hx
        );
        assert!(
            (hovered.hy - rest.hy - 48.0 * 0.08).abs() < 0.1,
            "{}",
            hovered.hy
        );
        run(&mut b, Pointer { down: true, ..on }, 1.0);
        let pressed = b.lens(BODY, None, [1.0; 3]);
        assert!(
            pressed.hx > hovered.hx + 5.0,
            "pressing grows it: {}",
            pressed.hx
        );
        assert!(pressed.light.is_some(), "the light of the press is on");
        assert!(pressed.shadow > hovered.shadow);
        run(
            &mut b,
            Pointer {
                at: Some([10.0, 10.0]),
                down: false,
            },
            3.0,
        );
        assert_eq!(b.lens(BODY, None, [1.0; 3]), rest, "all of it settles back");
    }

    #[test]
    fn a_press_held_from_elsewhere_and_dragged_over_it_neither_presses_nor_swells_it() {
        let mut b = Button::new();
        let rest = b.lens(BODY, None, [1.0; 3]);
        run(
            &mut b,
            Pointer {
                at: Some([10.0, 10.0]),
                down: true,
            },
            0.2,
        );
        run(
            &mut b,
            Pointer {
                at: Some([180.0, 124.0]),
                down: true,
            },
            1.0,
        );
        assert_eq!(b.lens(BODY, None, [1.0; 3]), rest);
        assert!(!b.pressed);
    }

    #[test]
    fn a_press_flashes_where_it_lands_and_the_flash_fades() {
        let mut b = Button::new();
        let at = Pointer {
            at: Some([120.0, 124.0]),
            down: true,
        };
        run(&mut b, at, 0.1);
        let glow = b.lens(BODY, None, [1.0; 3]).glow.expect("a flash");
        assert!(glow[0] < -50.0, "on the left, where it landed: {glow:?}");
        assert!(glow[3] > 1.0);
        run(&mut b, Pointer { down: false, ..at }, 2.0);
        assert!(b.lens(BODY, None, [1.0; 3]).glow.is_none(), "faded");
    }

    #[test]
    fn a_held_pointer_pulls_the_glass_a_little_way_and_it_swings_back() {
        let mut b = Button::new();
        run(
            &mut b,
            Pointer {
                at: Some([180.0, 124.0]),
                down: true,
            },
            0.2,
        );
        // Dragged far off to the right: past its edge, the glass follows a few pixels at most.
        run(
            &mut b,
            Pointer {
                at: Some([600.0, 124.0]),
                down: true,
            },
            1.0,
        );
        let pulled = b.lens(BODY, None, [1.0; 3]);
        let shift = pulled.left + pulled.cx - 180.0;
        assert!(shift > 4.0 && shift <= 10.0, "it followed {shift} px");
        run(
            &mut b,
            Pointer {
                at: Some([600.0, 124.0]),
                down: false,
            },
            3.0,
        );
        let back = b.lens(BODY, None, [1.0; 3]);
        assert!((back.left + back.cx - 180.0).abs() < 0.01);
        assert!(rubber_band(1000.0, 10.0, 0.55) < 10.0);
    }
}
