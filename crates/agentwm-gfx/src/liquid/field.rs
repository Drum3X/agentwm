//! Liquid glass fields with budding droplets: `GlassInput` (a single clear-button droplet that
//! pinches off the right end when text is present and melts back in when cleared) and
//! `GlassSearch` (a chain of up to 4 layer droplets budding off the right end via `BUD` springs,
//! plus a weighted height spring when opening into results).
//! Ported from `glass-layer.tsx`, `glass-input.tsx`, `glass-search.tsx`, and `BUD`/`SPRINGS` in
//! `engine.ts` of github.com/bilalgursen/liquid-glass at ce60ac1, MIT. Lengths are logical pixels.

use super::{
    lens::{Kind, Lens, Refraction, Rgb, Tune},
    tokens::{DESIGN_HEIGHT, Motion, Spring, springs},
};

/// `BUD` constants from `engine.ts` (GlassSearch's chain of up to 4 layer droplets).
pub mod bud {
    pub const WAIT: f32 = 0.117;
    pub const LEAD: f32 = 0.05;
    pub const STAGGER: f32 = 0.02;
    pub const FROM: f32 = 0.5;
    pub const SEED: f32 = 0.35;
    pub const GROWN: f32 = 0.55;
    pub const GROWN_STEP: f32 = 0.05;
    pub const OVERSHOOT: f32 = 0.06;
    pub const SOFTNESS: f32 = 0.26;
}

/// `SEARCH` timing and geometry constants from `glass-search.tsx`.
pub mod search_tune {
    use super::Motion;

    pub const HEIGHT: f32 = 48.0;
    pub const GAP: f32 = 8.0;
    pub const BODY_MIN: f32 = 120.0;
    pub const MELT_SECS: f32 = 0.091;
    pub const LAYERS_AFTER_SECS: f32 = 2.0;
    pub const ICON_FROM: f32 = 0.7;
    pub const ICON_TO: f32 = 0.99;
    pub const ICON_SCALE: f32 = 0.4;

    /// `opening: { mass: 7, stiffness: 586, damping: 132 }`:
    /// `omega = sqrt(586 / 7) = 9.14955`, `zeta = 132 / (2 * sqrt(586 * 7)) = 1.0304`.
    pub const OPENING: Motion = Motion {
        omega: 9.149_55,
        zeta: 1.0,
    };
    /// `closing: { mass: 4, stiffness: 307, damping: 132 }`:
    /// `omega = sqrt(307 / 4) = 8.7607`, `zeta = 132 / (2 * sqrt(307 * 4)) = 1.8834`.
    pub const CLOSING: Motion = Motion {
        omega: 8.760_7,
        zeta: 1.0,
    };
}

/// `DROPLET_GAP` from `glass-layer.tsx` (0.25 × field height).
pub const DROPLET_GAP: f32 = 0.25;

/// `FIELD_OPTICS` shared by `glass-input.tsx` and `glass-search.tsx`: frosted face taking a
/// quarter of Button's light, dark hairline outline, vivid saturation, and Card's flush shadow.
pub mod field_optics {
    pub const TINT: f32 = 0.74;
    pub const BLUR: f32 = 3.5;
    pub const OUTLINE_ALPHA: f32 = 0.13;
    pub const OUTLINE_WIDTH: f32 = 0.85;
    pub const INNER: f32 = 0.25;
    pub const REFLECTION: f32 = 0.25;
    pub const CAUSTIC: f32 = 0.25;
    pub const RIM: f32 = 0.75;
    pub const MIRROR: f32 = 0.25;
    pub const SATURATION: f32 = 2.0;
    pub const SHADOW: f32 = 1.74;
    pub const SHADOW_SOFTNESS: f32 = 4.17;
    pub const SHADOW_OFFSET: f32 = 1.82;
}

const LIGHT_RISE: f32 = 0.24;
const LIGHT_RISE_BOUNCE: f32 = 0.2;
const LIGHT_FADE: f32 = 0.42;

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

/// Current visual placement of one budding droplet (`i` in 0..4) for painting its icon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BudPlacement {
    /// Centre `[x, y]` in surface coordinates (logical px).
    pub center: [f32; 2],
    /// Radius (logical px).
    pub radius: f32,
    /// Icon opacity (0..1), fading in over `iconFrom..iconTo`.
    pub icon_opacity: f32,
    /// Icon scale (`iconScale..1.0`).
    pub icon_scale: f32,
}

/// Pure physics state of a liquid glass text field (`GlassInput` or `GlassSearch`).
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// Number of droplets in a chain (`0` = single clear droplet as in `GlassInput`; `1..=4` =
    /// row of budding layer droplets as in `GlassSearch`).
    pub bud_count: usize,
    /// Single-droplet or body-pullback spring (0 = joined, 1 = apart).
    drop: Spring,
    /// Per-droplet springs for a bud chain (up to 4).
    buds: Vec<Spring>,
    /// Seconds since droplets were let out (`budClock`).
    bud_clock: f32,
    /// Current animated height (for `GlassSearch` growing into results; equals base height for
    /// `GlassInput`).
    height: Spring,
    /// Press light (`LIGHT`) on the field surface.
    light: Spring,
    light_at: [f32; 2],
    lit: bool,
}

impl Field {
    /// Creates a `GlassInput` field (single clear-button droplet).
    pub fn input(base_height: f32) -> Field {
        Field {
            bud_count: 0,
            drop: Spring::default(),
            buds: Vec::new(),
            bud_clock: 0.0,
            height: Spring::at(base_height),
            light: Spring::default(),
            light_at: [0.0; 2],
            lit: false,
        }
    }

    /// Creates a `GlassSearch` field with `bud_count` (clamped to `1..=4`) layer droplets.
    pub fn search(bud_count: usize) -> Field {
        let count = bud_count.clamp(1, 4);
        Field {
            bud_count: count,
            drop: Spring::default(),
            buds: vec![Spring::default(); count],
            bud_clock: 0.0,
            height: Spring::at(search_tune::HEIGHT),
            light: Spring::default(),
            light_at: [0.0; 2],
            lit: false,
        }
    }

    /// Current animated height of the field (logical px).
    pub fn current_height(&self) -> f32 {
        self.height.x
    }

    /// How far apart the droplet(s) are (0..1).
    pub fn apart_amount(&self) -> f32 {
        clamp01(self.drop.x)
    }

    /// Triggers press light at `at` (relative to the field's centre, logical px) while held.
    /// Per `engine.ts` lines 490–516, `light_at` is pinned where the press landed and never
    /// follows the pointer while held.
    pub fn set_press_light(&mut self, held_at: Option<[f32; 2]>) {
        if let Some(p) = held_at {
            if !self.lit {
                self.light_at = p;
            }
            self.lit = true;
        } else {
            self.lit = false;
        }
    }

    /// Advances all droplet, height, and press-light springs by `dt` seconds.
    /// Returns `true` while any spring is still moving.
    pub fn step(&mut self, apart: bool, target_height: f32, dt: f32) -> bool {
        let row = self.bud_count > 0;
        let goal = if apart { 1.0 } else { 0.0 };
        let body_motion = if row {
            if apart {
                springs::BUD_BODY
            } else {
                springs::BUD_IN
            }
        } else if apart {
            springs::DROPLET_OUT
        } else {
            springs::DROPLET_IN
        };
        let mut moving = self.drop.step(goal, body_motion, dt);

        if row {
            self.bud_clock = if apart { self.bud_clock + dt } else { 0.0 };
            for (i, sp) in self.buds.iter_mut().enumerate() {
                let delay = bud::WAIT
                    + if i > 0 {
                        bud::LEAD + (i - 1) as f32 * bud::STAGGER
                    } else {
                        0.0
                    };
                let out = apart && self.bud_clock >= delay;
                let motion = if out {
                    springs::BUD_OUT
                } else {
                    springs::BUD_IN
                };
                if sp.step(if out { 1.0 } else { 0.0 }, motion, dt) || (apart && !out) {
                    moving = true;
                }
            }
        }

        let h_motion = if target_height >= self.height.x {
            search_tune::OPENING
        } else {
            search_tune::CLOSING
        };
        moving |= self.height.step(target_height, h_motion, dt);

        let light_motion = if self.lit {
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
        moving |= self.light.step(self.lit as u8 as f32, light_motion, dt);
        moving
    }

    /// Resting droplet centres `(x_from_field_center, y_from_field_center, radius)` for a bud
    /// chain inside a field of width `w` and row height `row_h`.
    fn bud_targets(&self, w: f32, row_h: f32) -> (Vec<(f32, f32, f32)>, f32) {
        if self.bud_count == 0 {
            return (Vec::new(), 0.0);
        }
        let r = row_h / 2.0;
        let gap = search_tune::GAP;
        let step = row_h + gap;
        // How many droplets fit while leaving at least `BODY_MIN` for the field (`glass-search.tsx:370`:
        // suppress droplets unless at least 2 fit).
        let max_fit = ((w - search_tune::BODY_MIN) / step).floor().max(0.0) as usize;
        let n = self.bud_count.min(max_fit);
        if n < 2 {
            return (Vec::new(), 0.0);
        }
        // Nearest droplet first (left-to-right from the retracted field's right edge).
        let total = n as f32 * row_h + n as f32 * gap;
        let first_x = w / 2.0 - total + gap + r;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            out.push((first_x + i as f32 * step, 0.0, r));
        }
        (out, total)
    }

    /// Returns the live width of the text-input body (shrinking as droplets bud off).
    pub fn body_width(&self, full_width: f32, row_height: f32) -> f32 {
        let t = clamp01(self.drop.x);
        if self.bud_count > 0 {
            let (_, pull) = self.bud_targets(full_width, row_height);
            (full_width - pull * t).max(row_height)
        } else {
            (full_width - row_height * (1.0 + DROPLET_GAP) * t).max(row_height)
        }
    }

    /// Returns the live placements of the clear droplet (for `GlassInput`, 0 or 1 entry) or layer
    /// droplets (for `GlassSearch`, up to 4 entries) in surface coordinates.
    pub fn droplet_placements(&self, rect: [f32; 4], row_height: f32) -> Vec<BudPlacement> {
        let [x, y, w, _] = rect;
        let cx = x + w / 2.0;
        let cy = y + row_height / 2.0;
        if self.bud_count == 0 {
            let t = clamp01(self.drop.x);
            if t <= 0.004 {
                return Vec::new();
            }
            let r = row_height / 2.0;
            let drop_x = w / 2.0 - r;
            return vec![BudPlacement {
                center: [cx + drop_x, cy],
                radius: r,
                icon_opacity: smooth(0.35, 0.85, t),
                icon_scale: lerp(0.5, 1.0, smooth(0.25, 0.9, t)),
            }];
        }
        let (targets, _) = self.bud_targets(w, row_height);
        if targets.is_empty() {
            return Vec::new();
        }
        let first_x = targets[0].0;
        targets
            .iter()
            .enumerate()
            .filter_map(|(i, &(bx, by, br))| {
                let d = self
                    .buds
                    .get(i)
                    .map_or(0.0, |s| s.x)
                    .min(1.0 + bud::OVERSHOOT);
                if d <= 0.001 {
                    return None;
                }
                let size = lerp(
                    bud::SEED,
                    1.0,
                    smooth(0.0, (bud::GROWN + i as f32 * bud::GROWN_STEP).min(1.0), d),
                );
                let px = lerp(lerp(first_x, bx, clamp01(bud::FROM)), bx, d);
                let icon_p = smooth(search_tune::ICON_FROM, search_tune::ICON_TO, clamp01(d));
                Some(BudPlacement {
                    center: [cx + px, cy + by],
                    radius: br * size,
                    icon_opacity: icon_p,
                    icon_scale: lerp(search_tune::ICON_SCALE, 1.0, icon_p),
                })
            })
            .collect()
    }

    /// The corner of a field `row_h` tall now `h` tall: a capsule while closed; grown open (a
    /// search with its results) concentric with its list rows, LIST_INSET in.
    pub fn corner(row_h: f32, h: f32) -> f32 {
        let open = crate::design::LIST_RADIUS.min(h / 2.0);
        let t = clamp01((h - row_h) / row_h.max(1.0));
        row_h / 2.0 + (open - row_h / 2.0) * t
    }

    /// Builds the single `Lens` for this field (`GlassInput` or `GlassSearch`) on `surface`.
    /// `rect` is `[x, y, full_width, row_height]`; the lens height uses `self.height.x`.
    pub fn lens(&self, rect: [f32; 4], surface: Rgb) -> Lens {
        let [x, y, w, row_h] = rect;
        let h = self.height.x.max(row_h);
        let t = clamp01(self.drop.x);
        let closing = if self.drop.v < -0.01 { 1.0 } else { 0.0 };
        let row = self.bud_count > 0;
        let (targets, bud_pull) = self.bud_targets(w, row_h);
        let pull = if row {
            bud_pull * t
        } else {
            row_h * (1.0 + DROPLET_GAP) * t
        };

        let unit = row_h / DESIGN_HEIGHT;
        let swing = if row && !targets.is_empty() {
            ((targets.last().unwrap().0 - (w / 2.0 - bud_pull)) * bud::OVERSHOOT).ceil() + 2.0
        } else {
            0.0
        };
        let pad_x = 12.0f32.max(swing);
        let pad_top = 12.0f32;
        let pad_bottom = 64.0f32;

        let radius = Self::corner(row_h, h);
        let mut lens = Lens::button(x, y, w, h, Some(radius), surface);
        lens.kind = Kind::Surface;
        lens.left = x - pad_x;
        lens.top = y - pad_top;
        lens.width = w + 2.0 * pad_x;
        lens.height = h + pad_top + pad_bottom;
        lens.unit = unit;
        lens.cx = pad_x + w / 2.0;
        lens.cy = pad_top + h / 2.0;
        lens.hx = (w / 2.0 - pull / 2.0).max(row_h / 2.0);
        lens.hy = h / 2.0;
        lens.radius = radius;
        lens.body_x = -pull / 2.0;
        lens.band = None;
        lens.bevel = DESIGN_HEIGHT * 0.42;
        lens.shadow = 0.12 * 0.55 * field_optics::SHADOW;
        lens.shadow_softness = 34.0 * 0.6 * field_optics::SHADOW_SOFTNESS;
        lens.shadow_offset = 22.0 * 0.5 * field_optics::SHADOW_OFFSET;
        lens.shadow_flush = true;
        lens.strength = 1.0;
        lens.cursor_light = true;
        lens.reflection = Some(row_h);
        lens.outline = Some((
            [0.0; 3],
            field_optics::OUTLINE_ALPHA,
            field_optics::OUTLINE_WIDTH,
        ));
        lens.tune = Tune {
            rim: field_optics::RIM,
            caustic: field_optics::CAUSTIC,
            inner: field_optics::INNER,
            reflection: field_optics::REFLECTION,
            mirror: field_optics::MIRROR,
            saturation: field_optics::SATURATION,
            ..Tune::default()
        };
        lens.refraction = Some(Refraction {
            refract: 44.0,
            magnify: 0.0,
            dispersion: 0.12,
            blur_center: 0.35,
            blur_edge: 2.2,
            frost: field_optics::TINT,
            blur: field_optics::BLUR,
            blur_mix: 1.0,
            radial: 0.0,
        });

        if row && !targets.is_empty() {
            let first_x = targets[0].0;
            // Droplets stay aligned to the top search row even if height is slightly larger.
            let row_dy = row_h / 2.0 - h / 2.0;
            lens.droplets = targets
                .iter()
                .enumerate()
                .filter_map(|(i, &(bx, by, br))| {
                    let d = self
                        .buds
                        .get(i)
                        .map_or(0.0, |s| s.x)
                        .min(1.0 + bud::OVERSHOOT);
                    if d <= 0.001 {
                        return None;
                    }
                    let size = lerp(
                        bud::SEED,
                        1.0,
                        smooth(0.0, (bud::GROWN + i as f32 * bud::GROWN_STEP).min(1.0), d),
                    );
                    let dx = lerp(lerp(first_x, bx, clamp01(bud::FROM)), bx, d);
                    let soft =
                        row_h * bud::SOFTNESS * smooth(0.0, 0.15, d) * (1.0 - smooth(0.8, 1.0, d));
                    Some([dx, by + row_dy, br * size, soft * (1.0 - 0.6 * closing)])
                })
                .collect();
        } else if !row && t > 0.001 {
            let hy = row_h / 2.0;
            let drop_x = w / 2.0 - hy;
            let bridge = row_h * 0.34 * smooth(0.0, 0.15, t) * (1.0 - smooth(0.8, 1.0, t));
            let dip = hy.hypot(pull / 2.0) - hy;
            lens.droplet = Some([drop_x, hy, lerp(bridge, bridge.min(4.0 * dip), closing)]);
        }

        let shine = clamp01(self.light.x);
        if shine > 0.004 {
            lens.light = Some(lens.press_light(self.light_at[0], self.light_at[1], shine));
        }
        lens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_field_is_a_capsule_and_an_open_search_is_concentric_with_its_rows() {
        assert_eq!(Field::corner(48.0, 48.0), 24.0);
        assert_eq!(Field::corner(36.0, 36.0), 18.0);
        assert_eq!(Field::corner(36.0, 300.0), crate::design::LIST_RADIUS);
        assert_eq!(Field::corner(48.0, 300.0), crate::design::LIST_RADIUS);
        let mut f = Field::search(1);
        f.height = Spring::at(320.0);
        let l = f.lens([0.0, 0.0, 400.0, search_tune::HEIGHT], [1.0; 3]);
        assert_eq!(l.radius, 24.0);
    }

    #[test]
    fn input_droplet_pinches_off_when_filled_and_melts_back_when_cleared_at_144hz() {
        let dt = 1.0 / 144.0;
        let rect = [40.0, 40.0, 320.0, 44.0];
        let mut f = Field::input(44.0);
        // Empty: no droplet, full width.
        let rest = f.lens(rect, [1.0; 3]);
        assert!(rest.droplet.is_none());
        assert_eq!(f.body_width(320.0, 44.0), 320.0);

        // Filled: droplet pinches off and body shrinks by 1.25 * height.
        let mut saw_bridge = false;
        for _ in 0..300 {
            let moving = f.step(true, 44.0, dt);
            let l = f.lens(rect, [1.0; 3]);
            if let Some([_, _, k]) = l.droplet
                && k > 1.0
            {
                saw_bridge = true;
            }
            if !moving {
                break;
            }
        }
        assert!(
            saw_bridge,
            "droplet should form a gooey bridge while leaving"
        );
        let open = f.lens(rect, [1.0; 3]);
        let [_, r, k] = open.droplet.expect("clear droplet present");
        assert!((r - 22.0).abs() < 0.1);
        assert!(k < 0.01, "bridge snaps cleanly once settled");
        assert!((f.body_width(320.0, 44.0) - (320.0 - 44.0 * 1.25)).abs() < 0.5);

        // Cleared: droplet melts back in cleanly.
        let mut steps = 0;
        while f.step(false, 44.0, dt) {
            steps += 1;
            assert!(steps < 400, "clear droplet melt never settled");
        }
        assert!(f.lens(rect, [1.0; 3]).droplet.is_none());
        assert_eq!(f.droplet_placements(rect, 44.0).len(), 0);
    }

    #[test]
    fn search_buds_four_layer_droplets_in_order_and_grows_height_into_results() {
        let dt = 1.0 / 144.0;
        let rect = [40.0, 40.0, 448.0, 48.0];
        let mut f = Field::search(4);
        for _ in 0..360 {
            if !f.step(true, 48.0, dt) {
                break;
            }
        }
        let l = f.lens(rect, [1.0; 3]);
        assert_eq!(l.droplets.len(), 4, "all 4 layer droplets should be out");
        let placed = f.droplet_placements(rect, 48.0);
        assert_eq!(placed.len(), 4);
        assert!(placed[3].icon_opacity > 0.99);

        // Typing melts droplets back in and expands height to 240 px.
        for _ in 0..400 {
            if !f.step(false, 240.0, dt) {
                break;
            }
        }
        let expanded = f.lens(rect, [1.0; 3]);
        assert!(expanded.droplets.is_empty(), "droplets melted back in");
        assert!((expanded.hy * 2.0 - 240.0).abs() < 0.5);
    }

    #[test]
    fn press_light_pins_on_first_touch_and_single_layer_does_not_bud() {
        let dt = 1.0 / 144.0;
        let rect = [40.0, 40.0, 320.0, 48.0];
        let mut f = Field::search(1);
        for _ in 0..200 {
            f.step(true, 48.0, dt);
        }
        assert!(
            f.droplet_placements(rect, 48.0).is_empty(),
            "n < 2 layers should not bud droplets"
        );
        f.set_press_light(Some([-40.0, 4.0]));
        f.set_press_light(Some([90.0, -10.0]));
        for _ in 0..40 {
            f.step(false, 48.0, dt);
        }
        let l = f.lens(rect, [1.0; 3]);
        let light = l.light.expect("press light should be active");
        assert!(
            light[0] < 0.0,
            "light should remain pinned to initial touch point, got {:?}",
            light
        );
    }
}
