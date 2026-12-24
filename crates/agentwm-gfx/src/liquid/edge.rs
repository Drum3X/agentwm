//! The edge of every frosted panel (docs/TASARIM.md §5): a quiet, even line at rest, a glint in it
//! that follows the user's pointer, and a close shadow outside. All of its numbers are here; the
//! shader gets them from [`numbers`]. Lengths are logical pixels.

use super::{
    lens::Lens,
    tokens::{Motion, Spring},
};

/// How white the line on the outermost pixel is at rest, and at most where the glint is.
pub const LINE: f32 = 0.15;
pub const PEAK: f32 = 0.34;
/// How far along the edge the glint fades (it is gone at [`END`] times this), and how near the
/// edge the pointer has to be to light it at all.
pub const SPREAD: f32 = 110.0;
pub const NEAR: f32 = 110.0;
const END: f32 = 2.0;
/// The glint's soft inner side: its strength (of `PEAK`), how fast it fades and where it ends.
pub const SOFT: f32 = 0.30;
const SOFT_FADE: f32 = 6.0;
const SOFT_END: f32 = 20.0;
/// The close shadow: how dark at the outline, and where it is gone.
pub const SHADOW: f32 = 0.20;
pub const SHADOW_END: f32 = 8.0;
/// The wide shadow of a panel that casts it itself (the island; a menu's is painted): how far its
/// darker part reaches (the paler one half as far again), and how far down it lies. Whole from the
/// outline on, and all of it in the canvas, so that the page only gets lighter away from the panel.
pub const WIDE_SOFT: f32 = 28.0;
pub const WIDE_DOWN: f32 = 10.0;
/// How it comes and goes, as long as the light of a press on a button (without its bounce).
const RISE: Motion = Motion {
    omega: 2.0 * std::f32::consts::PI / 0.24,
    zeta: 1.0,
};
const FADE: Motion = Motion {
    omega: 2.0 * std::f32::consts::PI / 0.42,
    zeta: 1.0,
};
/// The longest step it takes at once: at rest no frames come, so the first one's is long.
const LONGEST_STEP: f32 = 1.0 / 30.0;

/// The numbers as constants of the shader.
pub(super) fn numbers() -> String {
    format!(
        "const float EDGE_LINE = {LINE:?}, EDGE_PEAK = {PEAK:?}, EDGE_SPREAD = {SPREAD:?}, \
         EDGE_END = {END:?}, EDGE_SOFT = {SOFT:?}, EDGE_SOFT_FADE = {SOFT_FADE:?}, \
         EDGE_SOFT_END = {SOFT_END:?}, EDGE_SHADOW = {SHADOW:?}, EDGE_SHADOW_END = {SHADOW_END:?};"
    )
}

/// How strong a pointer `far` from the outline makes the glint, 0 to 1.
pub fn near(far: f32) -> f32 {
    let t = (1.0 - far.abs() / NEAR).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of the glint is left at a point `from` away from the pointer, itself `far` from the
/// outline: 1 at the outline's nearest point, 0 from `END * SPREAD` along the edge on. (Taken from
/// the distances, not the nearest point, so nothing jumps where two edges are as near.)
pub fn along(from: f32, far: f32) -> f32 {
    let x = (from * from - far * far).max(0.0) / (SPREAD * SPREAD);
    let end = (-END * END).exp();
    (((-x).exp() - end) / (1.0 - end)).max(0.0)
}

/// The glint of one panel: where the pointer is from the lens's centre, how far that is from the
/// outline, and how strong it is now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Glint {
    pub at: [f32; 2],
    pub far: f32,
    strength: Spring,
}

impl Glint {
    pub fn strength(&self) -> f32 {
        self.strength.x.clamp(0.0, 1.0)
    }

    /// Moves it `dt` seconds on (None: at once) with the user's pointer at `pointer`, from the
    /// screen's corner as `lens` is; whether it still moves. It goes out where it last was.
    pub fn step(&mut self, lens: &Lens, pointer: Option<[f32; 2]>, dt: Option<f32>) -> bool {
        let at = pointer.map(|[x, y]| [x - lens.left - lens.cx, y - lens.top - lens.cy]);
        let place = at.map(|p| (p, lens.edge_distance(p).abs()));
        let target = place.map_or(0.0, |(_, far)| near(far));
        if let Some((at, far)) = place.filter(|_| target > 0.0) {
            (self.at, self.far) = (at, far);
        }
        let Some(dt) = dt else {
            self.strength = Spring::at(target);
            return false;
        };
        let motion = if target > self.strength.x { RISE } else { FADE };
        self.strength.step(target, motion, dt.min(LONGEST_STEP))
    }

    /// The parts of `lens`'s canvas it shows in, `[x, y, w, h]` from the canvas's corner: the strips
    /// along the outline near the pointer.
    pub fn places(&self, lens: &Lens) -> Vec<[f32; 4]> {
        if self.strength() <= 0.0 {
            return Vec::new();
        }
        let (cx, cy) = (lens.cx + self.at[0], lens.cy + self.at[1]);
        let reach = (END * SPREAD).hypot(self.far) + 1.0;
        let disc = [cx - reach, cy - reach, cx + reach, cy + reach];
        let canvas = [0.0, 0.0, lens.width, lens.height];
        let cut = |a: [f32; 4], b: [f32; 4]| {
            let r = [
                a[0].max(b[0]),
                a[1].max(b[1]),
                a[2].min(b[2]),
                a[3].min(b[3]),
            ];
            (r[2] > r[0] && r[3] > r[1]).then_some(r)
        };
        let Some(lit) = cut(disc, canvas) else {
            return Vec::new();
        };
        let rect = |[a, b, c, d]: [f32; 4]| [a, b, c - a, d - b];
        if lens.blob.is_some() || lens.droplet.is_some() || !lens.droplets.is_empty() {
            return vec![rect(lit)];
        }
        // A corner's arc is nowhere deeper in the box than this share of its radius.
        let round = lens
            .corners
            .map_or(lens.radius, |c| c.into_iter().fold(0.0, f32::max))
            .min(lens.hx.min(lens.hy));
        let t = round * (1.0 - std::f32::consts::FRAC_1_SQRT_2) + SOFT_END;
        let (mx, my) = (lens.cx + lens.body_x, lens.cy);
        let (l, r) = (mx - lens.hx - 2.0, mx + lens.hx + 2.0);
        let (u, d) = (my - lens.hy - 2.0, my + lens.hy + 2.0);
        if 2.0 * t >= (r - l).min(d - u) {
            return cut(lit, [l, u, r, d]).map(rect).into_iter().collect();
        }
        [
            [l, u, r, u + t],
            [l, d - t, r, d],
            [l, u + t, l + t, d - t],
            [r - t, u + t, r, d - t],
        ]
        .into_iter()
        .filter_map(|s| cut(lit, s))
        .map(rect)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Lens {
        Lens::surface_pane(100.0, 100.0, 600.0, 400.0, 26.0, [0.1; 3])
    }

    #[test]
    fn the_glint_fades_along_the_edge_and_is_gone_beyond_its_reach() {
        assert_eq!(along(0.0, 0.0), 1.0);
        assert!((along(SPREAD, 0.0) - 0.355).abs() < 0.01);
        let mut last = 1.0;
        for i in 1..=30 {
            let now = along(i as f32 * 10.0, 0.0);
            assert!(now <= last);
            last = now;
        }
        assert_eq!(along(END * SPREAD, 0.0), 0.0);
        assert_eq!(along(400.0, 0.0), 0.0);
        // As strong at the nearest point however far the pointer is; `near` weakens it.
        assert_eq!(along(40.0, 40.0), 1.0);
        assert_eq!(near(0.0), 1.0);
        assert!(near(50.0) < near(20.0) && near(-20.0) == near(20.0));
        assert_eq!(near(NEAR), 0.0);
    }

    #[test]
    fn the_glint_eases_in_near_the_edge_and_out_where_it_was() {
        let lens = panel();
        let mut g = Glint::default();
        // The middle, far from every edge, and no pointer: nothing, and nothing to wait for.
        for p in [Some([400.0, 300.0]), None] {
            assert!(!g.step(&lens, p, Some(1.0)));
            assert_eq!(g.strength(), 0.0);
            assert!(g.places(&lens).is_empty());
        }
        let edge = Some([700.0, 300.0]);
        assert!(g.step(&lens, edge, Some(5.0)), "a long pause does not jump");
        let mut last = g.strength();
        assert!(last > 0.0 && last < 0.6, "{last}");
        while g.step(&lens, edge, Some(1.0 / 144.0)) {
            assert!(g.strength() >= last);
            last = g.strength();
        }
        assert_eq!(g.strength(), 1.0);
        let at = g.at;
        assert!(g.step(&lens, None, Some(1.0 / 144.0)));
        assert!(g.strength() < 1.0 && g.strength() > 0.9);
        assert_eq!(g.at, at);
        while g.step(&lens, Some([400.0, 300.0]), Some(1.0 / 144.0)) {}
        assert_eq!(g.strength(), 0.0);
        // Without animations it is there at once.
        assert!(!g.step(&lens, edge, None));
        assert_eq!(g.strength(), 1.0);
    }

    /// Every point of the outline the glint reaches lies in the places it asks to draw, and they
    /// leave the middle alone.
    #[test]
    fn only_the_strips_along_the_edge_are_drawn() {
        let lens = panel();
        for pointer in [[700.0, 300.0], [690.0, 110.0], [400.0, 520.0], [90.0, 95.0]] {
            let mut g = Glint::default();
            g.step(&lens, Some(pointer), None);
            let places = g.places(&lens);
            let held = |x: f32, y: f32| {
                places
                    .iter()
                    .any(|r| x >= r[0] && y >= r[1] && x <= r[0] + r[2] && y <= r[1] + r[3])
            };
            for y in 0..lens.height as i32 {
                for x in 0..lens.width as i32 {
                    let p = [x as f32 + 0.5 - lens.cx, y as f32 + 0.5 - lens.cy];
                    let d = lens.edge_distance(p);
                    let left = along((p[0] - g.at[0]).hypot(p[1] - g.at[1]), g.far);
                    if (-SOFT_END..=1.0).contains(&d) && left > 0.0 {
                        assert!(held(x as f32 + 0.5, y as f32 + 0.5), "{x} {y} {pointer:?}");
                    }
                }
            }
            assert!(!held(lens.cx, lens.cy));
            let drawn: f32 = places.iter().map(|r| r[2] * r[3]).sum();
            assert!(drawn < 0.12 * lens.width * lens.height, "{drawn}");
        }
    }

    #[test]
    fn a_panel_has_the_quiet_edge_and_glass_that_keeps_its_light_does_not() {
        let lens = panel();
        assert_eq!(lens.quiet_edge(), [1.0, 1.0]);
        let button = Lens::button(0.0, 0.0, 160.0, 40.0, None, [0.1; 3]);
        assert_eq!(button.quiet_edge(), [0.0, 0.0]);
        let half = button.as_panel(0.5);
        assert_eq!(half.quiet_edge(), [0.5, 0.5]);
        assert_eq!(half.keeping_its_light().quiet_edge(), [0.0, 0.0]);
        let faded = lens.with_opacity(0.5);
        assert_eq!(faded.quiet_edge(), [0.5, 0.5]);
    }
}
