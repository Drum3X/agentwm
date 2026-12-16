//! A glass action button's motion and gooey droplet physics, ported 1:1 from `GlassLayer`
//! (`src/components/liquid-glass/glass-layer.tsx` lines 214–240, 544–557, 630–754, 850–975,
//! 1202–1253) and `engine.ts` of github.com/bilalgursen/liquid-glass at ce60ac1, MIT.

use super::{
    button::{
        Button, Flash, HOVER_GROW, HOVER_SCALE, MAX_GROW_PX, PRESS_SCALE, Pointer, Puller, lerp,
        smooth, step_press_light,
    },
    lens::{Lens, Rgb, cohesion_softness},
    tokens::{DESIGN_HEIGHT, Spring, springs},
};

pub const DROPLET_GAP: f32 = 0.25;
pub const PULSE: f32 = 0.16;
pub const NOD_AT: f32 = 0.15;
pub const PULSE_KICK: (f32, f32) = (24.0, 20.0);

pub mod pulse_bend {
    pub const AMOUNT: f32 = 0.5;
    pub const IN_RATE: f32 = 30.0;
    pub const OUT_RATE: f32 = 5.0;
    pub const EVEN: f32 = 4.0;
    pub const BACK: f32 = 12.0;
}

const CLOSING_RATE: f32 = 12.0;

/// Whether the action button's droplet is separated (`Idle`) or merged (`Pending`/`Success`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DropletMode {
    #[default]
    Apart,
    Merged,
}

/// Pure physics state of a `GlassActionButton` (`GlassLayer` with `droplet = "apart" | "merged"`).
#[derive(Debug, Clone, PartialEq)]
pub struct ActionButton {
    press: Spring,
    grow_x: Spring,
    grow_y: Spring,
    scale: Spring,
    drop: Spring,
    light: Spring,
    light_at: [f32; 2],
    flash: Flash,
    puller: Puller,
    closing: f32,
    settle: f32,
    nod: f32,
    nod_due: bool,
    bend: f32,
    bend_from: f32,
    droplet_mode: DropletMode,
    hovered: bool,
    pressed: bool,
    disabled: bool,
    pub pull: bool,
    was_down: bool,
}

impl Default for ActionButton {
    fn default() -> Self {
        Self::new(DropletMode::Apart)
    }
}

impl ActionButton {
    pub fn new(mode: DropletMode) -> Self {
        let initial_drop = match mode {
            DropletMode::Apart => 1.0,
            DropletMode::Merged => 0.0,
        };
        let initial_closing = match mode {
            DropletMode::Apart => 0.0,
            DropletMode::Merged => 1.0,
        };
        Self {
            press: Spring::default(),
            grow_x: Spring::default(),
            grow_y: Spring::default(),
            scale: Spring::at(1.0),
            drop: Spring::at(initial_drop),
            light: Spring::default(),
            light_at: [0.0; 2],
            flash: Flash::default(),
            puller: Puller::default(),
            closing: initial_closing,
            settle: 0.0,
            nod: 0.0,
            nod_due: false,
            bend: 0.0,
            bend_from: 0.0,
            droplet_mode: mode,
            hovered: false,
            pressed: false,
            disabled: false,
            pull: true,
            was_down: false,
        }
    }

    pub fn droplet_mode(&self) -> DropletMode {
        self.droplet_mode
    }

    pub fn drop_x(&self) -> f32 {
        self.drop.x
    }

    pub fn closing(&self) -> f32 {
        self.closing
    }

    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Switches `droplet_mode` and queues/plays the `nod` swell (`glass-layer.tsx:547-551, 1210-1215`).
    pub fn set_droplet_mode(&mut self, mode: DropletMode) {
        if self.droplet_mode != mode {
            self.droplet_mode = mode;
            self.nod();
        }
    }

    /// Triggers the droplet split/merge nod; checks `!disabled` (not `busy`).
    pub fn nod(&mut self) {
        if self.disabled {
            return;
        }
        if self.droplet_mode == DropletMode::Merged && self.drop.x >= NOD_AT {
            self.nod_due = true;
        } else {
            self.play_nod();
        }
    }

    fn play_nod(&mut self) {
        self.nod_due = false;
        if self.hovered {
            self.grow_x.v += PULSE_KICK.0;
            self.grow_y.v += PULSE_KICK.1;
        } else {
            self.nod = PULSE;
        }
    }

    /// Triggers the success pulse (`pulseHold`) and center flash; checks `!disabled` (not `busy`).
    pub fn pulse(&mut self, pulse_hold: f32, body: [f32; 4]) {
        if self.disabled {
            return;
        }
        if self.hovered {
            self.grow_x.v += PULSE_KICK.0;
            self.grow_y.v += PULSE_KICK.1;
        }
        self.settle = pulse_hold.max(0.0);
        self.flash.start([0.0, 0.0], false, body[2], body[3]);
    }

    /// Triggers a brief center flash on keyboard activation (Space / Enter).
    pub fn flash_center(&mut self, body: [f32; 4]) {
        if self.disabled {
            return;
        }
        self.flash.start([0.0, 0.0], false, body[2], body[3]);
    }

    /// Advances all springs, closing ramp, nod, pulse, bend, light, flash, and pull by `dt` s.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        body: [f32; 4],
        radius: f32,
        pointer: Pointer,
        droplet_mode: DropletMode,
        busy: bool,
        disabled: bool,
        dt: f32,
    ) -> bool {
        self.disabled = disabled;
        self.set_droplet_mode(droplet_mode);

        let [x, y, w, h] = body;
        let centre = [x + w / 2.0, y + h / 2.0];
        let raw_over = pointer.at.is_some_and(|at| Button::over(body, radius, at));
        let over = raw_over && (!pointer.down || self.pressed || !self.was_down);
        let began = pointer.down && !self.was_down;
        self.was_down = pointer.down;

        if disabled {
            self.hovered = false;
            self.pressed = false;
            self.puller.release();
            self.flash.release();
        } else if busy {
            self.pressed = false;
            self.puller.release();
            self.flash.release();
            if !raw_over {
                self.hovered = false;
            }
        } else {
            if began && !self.pressed && over {
                let at = pointer.at.expect("over the glass");
                self.pressed = true;
                if self.pull {
                    self.puller.begin(at, centre);
                }
                self.light_at = [at[0] - centre[0], at[1] - centre[1]];
                self.flash.start(
                    [
                        (at[0] - centre[0]).clamp(-w / 2.0, w / 2.0),
                        (at[1] - centre[1]).clamp(-h / 2.0, h / 2.0),
                    ],
                    true,
                    w,
                    h,
                );
            }
            if !pointer.down && self.pressed {
                self.pressed = false;
                self.puller.release();
                self.flash.release();
            }
            if let Some(at) = pointer.at {
                self.puller.update(at);
            }
            self.hovered = over;
        }

        let greeting = self.settle > 0.0;
        self.settle = (self.settle - dt).max(0.0);
        let nodding = self.nod > 0.0;
        self.nod = (self.nod - dt).max(0.0);
        let hov = if self.hovered || greeting || nodding {
            1.0
        } else {
            0.0
        };
        let down = self.pressed || greeting;
        let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / w.max(1.0);
        let target = if down {
            PRESS_SCALE.min(max_scale)
        } else if hov > 0.0 {
            HOVER_SCALE.min(max_scale)
        } else {
            1.0
        };

        let a = self
            .press
            .step(if down { 1.0 } else { 0.0 }, springs::PRESS, dt);
        let b = self.grow_x.step(hov, springs::HOVER_X, dt);
        let c = self.grow_y.step(hov, springs::HOVER_Y, dt);
        let d = self.scale.step(target, springs::PRESS, dt);

        // Pointer-down immediately starts melting the droplet before pointer-up.
        let apart = self.droplet_mode == DropletMode::Apart && !self.pressed;
        let e = self.drop.step(
            if apart { 1.0 } else { 0.0 },
            if apart {
                springs::DROPLET_OUT
            } else {
                springs::DROPLET_IN
            },
            dt,
        );
        let old_closing = self.closing;
        self.closing =
            (self.closing + if apart { -1.0 } else { 1.0 } * dt * CLOSING_RATE).clamp(0.0, 1.0);
        let closing_moving = (self.closing - old_closing).abs() > 0.0;

        if self.nod_due && (apart || self.drop.x < NOD_AT) {
            self.play_nod();
        }

        let bend_rate = if greeting {
            pulse_bend::IN_RATE
        } else {
            pulse_bend::OUT_RATE
        };
        self.bend = (self.bend
            + (if greeting { 1.0 } else { 0.0 } - self.bend) * (dt * bend_rate).min(1.0))
        .clamp(0.0, 1.0);
        if !greeting && self.bend < 0.004 {
            self.bend = 0.0;
        }
        let from_rate = if hov > self.bend_from {
            pulse_bend::EVEN
        } else {
            pulse_bend::BACK
        };
        self.bend_from =
            (self.bend_from + (hov - self.bend_from) * (dt * from_rate).min(1.0)).clamp(0.0, 1.0);

        let light_moving = step_press_light(&mut self.light, self.pressed, dt);
        let flash_moving = self.flash.step(w, h, dt);
        let pull_moving = self.puller.step(w, h, dt);

        a || b
            || c
            || d
            || e
            || closing_moving
            || greeting
            || nodding
            || self.nod_due
            || self.bend > 0.0
            || light_moving
            || flash_moving
            || pull_moving
    }

    /// `--glass-bend` scale `[sx, sy]` applied to label and icon during success pulse.
    pub fn bend_scale(&self, rect: [f32; 4]) -> [f32; 2] {
        if self.bend <= 0.0 {
            return [1.0, 1.0];
        }
        let [_, _, w, h] = rect;
        let by = self.bend * pulse_bend::AMOUNT * 2.0 * HOVER_GROW;
        [
            1.0 + by * (self.grow_x.x - self.bend_from) * h / w.max(1.0),
            1.0 + by * (self.grow_y.x - self.bend_from),
        ]
    }

    /// Host CSS `translate` and `scale` around `body`'s centre.
    pub fn transform(&self, body: [f32; 4]) -> ([f32; 2], [f32; 2]) {
        let [_, _, w, h] = body;
        let ([ox, oy], [sx, sy]) = self.puller.pulled(w, h);
        let grow = self.scale.x.max(0.5);
        ([ox, oy], [grow * sx, grow * sy])
    }

    /// Canvas bounds `[left, top, width, height]` using `reach * px` so the separated droplet
    /// is never clipped on the right during hover, swell, or pull.
    pub fn bounds(&self, body: [f32; 4]) -> [f32; 4] {
        let l = self.lens(body, None, [1.0; 3]);
        [l.left, l.top, l.width, l.height]
    }

    /// Builds the `Lens` for this action button on `surface`.
    pub fn lens(&self, body: [f32; 4], corner: Option<f32>, surface: Rgb) -> Lens {
        let [x, y, w, h] = body;
        let mut lens = Lens::button(x, y, w, h, corner, surface);
        let p = self.press.x.clamp(-0.12, 1.15);
        let max_scale = 1.0 + (2.0 * MAX_GROW_PX) / w.max(1.0);
        let k = lerp(1.0, PRESS_SCALE.min(max_scale), p);
        let grow = h * HOVER_GROW;
        let s = self.scale.x.max(0.5);
        let ([ox, oy], [px, py]) = self.puller.pulled(w, h);

        let t = self.drop.x.clamp(0.0, 1.06);
        let pull = h * (1.0 + DROPLET_GAP) * t;
        let hy = (h / 2.0) * k + grow * self.grow_y.x;
        let drop_x = (w / 2.0 - h / 2.0) * k
            + grow
                * lerp(
                    self.grow_x.x - self.grow_y.x,
                    self.grow_x.x * 0.5,
                    smooth(0.0, 0.15, t),
                );
        let reach =
            ((w / 2.0) * k + grow * self.grow_x.x).max(if t > 0.001 { drop_x + hy } else { 0.0 });

        let pc = self.press.x.clamp(0.0, 1.0);
        let unit = h / DESIGN_HEIGHT * s;
        let bevel = lerp(DESIGN_HEIGHT * 0.42, 62.0, pc);
        let radius = corner.map_or(999.0, |c| c * hy / (h / 2.0));

        let melt = (cohesion_softness(h) / 4.0).ceil() + 3.0;
        let rest_x = 8.0f32.max(melt);
        let rest_y = 10.0f32.max(melt);
        let need_x = rest_x.max((reach * px - w / 2.0 + ox.abs() + 2.0).ceil());
        let need_y = rest_y.max((hy * py - h / 2.0 + oy.abs() + 2.0).ceil());
        let no_pull_x = rest_x.max((reach - w / 2.0 + 2.0).ceil());
        let no_pull_y = rest_y.max((hy - h / 2.0 + 2.0).ceil());
        let ex = (need_x - rest_x).max(0.0);
        let ey = (need_y - rest_y).max(0.0);

        lens.left -= ex;
        lens.top -= ey;
        lens.width += 2.0 * ex;
        lens.height += ey;
        lens.room = [(need_x - no_pull_x).max(0.0), (need_y - no_pull_y).max(0.0)];
        lens.cx += ex + ox;
        lens.cy += ey + oy;
        lens.hx = ((w / 2.0 - pull / 2.0) * k + grow * self.grow_x.x) * px;
        lens.hy = hy * py;
        lens.body_x = (-pull / 2.0) * k * px;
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

        if t > 0.001 {
            let bridge = h * s * 0.34 * py * smooth(0.0, 0.15, t) * (1.0 - smooth(0.8, 1.0, t));
            let dip = (hy * py).hypot((pull * k * px) / 2.0) - hy * py;
            let k_bridge = lerp(bridge, bridge.min(4.0 * dip), self.closing);
            lens.droplet = Some([drop_x * px, hy * py, k_bridge]);
        } else {
            lens.droplet = None;
        }

        let shine = self.light.x.clamp(0.0, 1.0);
        if shine > 0.0 {
            lens.light = Some(lens.press_light(self.light_at[0], self.light_at[1], shine));
        }
        lens.glow = self.flash.glow(w, h, s);
        lens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: [f32; 4] = [100.0, 100.0, 220.0, 48.0];

    fn step_for(
        btn: &mut ActionButton,
        pointer: Pointer,
        mode: DropletMode,
        busy: bool,
        disabled: bool,
        seconds: f32,
    ) {
        let steps = (seconds * 120.0).round() as usize;
        for _ in 0..steps {
            btn.step(BODY, 24.0, pointer, mode, busy, disabled, 1.0 / 120.0);
        }
    }

    #[test]
    fn idle_apart_rest_and_hover_swell_without_droplet_clipping() {
        let mut btn = ActionButton::new(DropletMode::Apart);
        let rest = btn.lens(BODY, None, [1.0; 3]);
        assert_eq!(btn.drop_x(), 1.0);
        assert_eq!(btn.closing(), 0.0);
        let [dx, dr, dk] = rest.droplet.expect("droplet starts separated");
        assert!((dx - (110.0 - 24.0)).abs() < 0.01);
        assert!((dr - 24.0).abs() < 0.01);
        assert!(dk < 0.01, "bridge is snapped when apart");
        assert!((rest.body_x - (-48.0 * 1.25 / 2.0)).abs() < 0.01);

        // Hover and kick: droplet right edge (cx + drop_x + dr) must remain inside canvas bounds.
        let on = Pointer {
            at: Some([210.0, 124.0]),
            down: false,
        };
        for _ in 0..40 {
            btn.step(
                BODY,
                24.0,
                on,
                DropletMode::Apart,
                false,
                false,
                1.0 / 120.0,
            );
            let l = btn.lens(BODY, None, [1.0; 3]);
            if let Some([lx, lr, _]) = l.droplet {
                assert!(
                    l.cx + lx + lr <= l.width - 1.5,
                    "droplet right edge clipped: cx={}, lx={lx}, lr={lr}, width={}",
                    l.cx,
                    l.width
                );
            }
        }
        let b = btn.bounds(BODY);
        let l = btn.lens(BODY, None, [1.0; 3]);
        assert_eq!(b, [l.left, l.top, l.width, l.height]);
    }

    #[test]
    fn pointer_down_melts_gooey_bridge_and_release_outside_bounces_back() {
        let mut btn = ActionButton::new(DropletMode::Apart);
        let down = Pointer {
            at: Some([200.0, 124.0]),
            down: true,
        };
        let mut max_bridge = 0.0f32;
        for _ in 0..30 {
            btn.step(
                BODY,
                24.0,
                down,
                DropletMode::Apart,
                false,
                false,
                1.0 / 120.0,
            );
            if let Some([_, _, k]) = btn.lens(BODY, None, [1.0; 3]).droplet {
                max_bridge = max_bridge.max(k);
            }
        }
        assert!(
            max_bridge > 2.0,
            "pointer-down should form a gooey bridge: {max_bridge}"
        );
        assert!(
            btn.drop_x() < 0.7,
            "pointer-down starts melting droplet immediately"
        );

        // Drag far right while held, then release outside while still Idle (Apart).
        step_for(
            &mut btn,
            Pointer {
                at: Some([500.0, 124.0]),
                down: true,
            },
            DropletMode::Apart,
            false,
            false,
            0.2,
        );
        let pulled = btn.lens(BODY, None, [1.0; 3]);
        if let Some([lx, lr, _]) = pulled.droplet {
            assert!(pulled.cx + lx + lr <= pulled.width - 1.5);
        }

        step_for(
            &mut btn,
            Pointer {
                at: Some([500.0, 124.0]),
                down: false,
            },
            DropletMode::Apart,
            false,
            false,
            1.8,
        );
        assert!(
            (btn.drop_x() - 1.0).abs() < 0.02,
            "droplet bounces back out"
        );
        assert_eq!(btn.closing(), 0.0);
    }

    #[test]
    fn nod_waits_for_nod_at_when_merging_and_fires_immediately_when_splitting() {
        let mut btn = ActionButton::new(DropletMode::Apart);
        assert_eq!(btn.drop_x(), 1.0);
        btn.set_droplet_mode(DropletMode::Merged);
        assert!(btn.nod_due, "drop.x >= 0.15 defers nod until drop.x < 0.15");

        let mut nod_triggered = false;
        for _ in 0..120 {
            btn.step(
                BODY,
                24.0,
                Pointer::default(),
                DropletMode::Merged,
                true,
                false,
                1.0 / 120.0,
            );
            if btn.drop_x() < NOD_AT && !btn.nod_due {
                nod_triggered = true;
                assert!(btn.nod > 0.0);
                break;
            }
        }
        assert!(
            nod_triggered,
            "nod should trigger once drop.x crosses below NOD_AT"
        );

        // Splitting back apart fires nod immediately without deferring.
        btn.set_droplet_mode(DropletMode::Apart);
        assert!(!btn.nod_due);
        assert!(btn.nod > 0.0);
    }

    #[test]
    fn busy_blocks_new_hover_preserves_active_hover_and_fires_pulse_with_kick() {
        let mut btn = ActionButton::new(DropletMode::Merged);
        let on = Pointer {
            at: Some([200.0, 124.0]),
            down: false,
        };
        // Fresh pointer over a busy button does not start hover or press.
        step_for(&mut btn, on, DropletMode::Merged, true, false, 0.3);
        assert!(!btn.is_hovered());
        assert!(!btn.is_pressed());
        assert_eq!(btn.bend_scale(BODY), [1.0, 1.0]);

        // Pulse fires even when busy is true (Success state), lighting center flash and --glass-bend.
        btn.pulse(1.14, BODY);
        let mut max_bend_x = 1.0f32;
        let mut max_bend_y = 1.0f32;
        let mut saw_center_glow = false;
        for _ in 0..60 {
            btn.step(
                BODY,
                24.0,
                Pointer::default(),
                DropletMode::Merged,
                true,
                false,
                1.0 / 120.0,
            );
            let [bx, by] = btn.bend_scale(BODY);
            max_bend_x = max_bend_x.max(bx);
            max_bend_y = max_bend_y.max(by);
            if let Some(g) = btn.lens(BODY, None, [1.0; 3]).glow {
                assert_eq!([g[0], g[1]], [0.0, 0.0], "pulse flash is centered");
                if g[3] > 1.0 {
                    saw_center_glow = true;
                }
            }
        }
        assert!(
            saw_center_glow,
            "pulse must light center flash in Success state"
        );
        assert!(
            max_bend_x > 1.001 && max_bend_y > 1.01,
            "bend_scale stretches content"
        );

        // Hovering and clicking into busy=true keeps hovered=true & hover swell while pointer
        // stays over body, applies PULSE_KICK on pulse(), and clears hovered on pointer leave.
        let mut clicked = ActionButton::new(DropletMode::Apart);
        step_for(&mut clicked, on, DropletMode::Apart, false, false, 0.4);
        assert!(clicked.is_hovered());
        step_for(
            &mut clicked,
            Pointer { down: true, ..on },
            DropletMode::Apart,
            false,
            false,
            0.05,
        );
        step_for(&mut clicked, on, DropletMode::Apart, false, false, 0.01);
        // Transition to busy (Pending) with pointer remaining over body.
        step_for(&mut clicked, on, DropletMode::Merged, true, false, 0.3);
        assert!(
            clicked.is_hovered(),
            "existing hover stays active while pointer stays over body during busy"
        );
        assert!(
            clicked.transform(BODY).1[0] > 1.01,
            "HOVER_SCALE remains active while hovered during busy"
        );
        let vx_before = clicked.grow_x.v;
        let vy_before = clicked.grow_y.v;
        clicked.pulse(1.14, BODY);
        assert!((clicked.grow_x.v - (vx_before + PULSE_KICK.0)).abs() < 1e-4);
        assert!((clicked.grow_y.v - (vy_before + PULSE_KICK.1)).abs() < 1e-4);
        // Moving pointer outside clears hovered, and returning while busy does not re-hover.
        step_for(
            &mut clicked,
            Pointer {
                at: Some([10.0, 10.0]),
                down: false,
            },
            DropletMode::Merged,
            true,
            false,
            0.05,
        );
        assert!(!clicked.is_hovered());
        step_for(&mut clicked, on, DropletMode::Merged, true, false, 0.05);
        assert!(!clicked.is_hovered());

        // Disabled clears hover and blocks pulse.
        let mut dis = ActionButton::new(DropletMode::Merged);
        dis.step(
            BODY,
            24.0,
            Pointer::default(),
            DropletMode::Merged,
            true,
            true,
            1.0 / 120.0,
        );
        dis.pulse(1.14, BODY);
        assert_eq!(dis.settle, 0.0);
        assert!(dis.lens(BODY, None, [1.0; 3]).glow.is_none());
    }
}
