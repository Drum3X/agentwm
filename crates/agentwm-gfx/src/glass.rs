//! How glass looks, set side by side with Apple's: the WWDC26 keynote's slider, switch and tab
//! bar (6:56-7:08) and the Materials images of the Human Interface Guidelines, drawn over the
//! same backgrounds. What is behind a thin rim is seen from further inside, a lot at the very
//! edge, so lines behind the glass bend along its outline; the middle shows what is behind it as
//! it is, blurred more the bigger the glass. It does not fade in and out: it appears by its
//! lensing growing.
//!
//! Measured there, as shares of the shorter side: the edge looks 0.3 to 0.42 further in, and the
//! bend is gone 0.06 to 0.085 in. (WWDC25's pill over a horizon bent over a rim four times as
//! wide; nothing Apple has shown since does.)

use crate::sdf::Group;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    /// How far inward, in logical pixels, the very edge shows what is behind it from.
    pub thickness: f32,
    /// How wide the bending rim is; inside it the glass is flat.
    pub bezel: f32,
    /// How fast the rim widens with the glass's size: 1 in step with it, more for faster.
    pub bezel_power: f32,
    /// How fast the bending falls off inward: (1 - depth / bezel)^curve.
    pub curve: f32,
    /// Just inside the rim a lens bends the other way, outward, by up to this much: what is
    /// beyond its edge shows inside it, as a band with pointed ends. 0 for flat glass.
    pub lobe: f32,
    /// How wide that outward bend is, from 0.6 of `bezel` inward.
    pub lobe_width: f32,
    /// How far apart red and blue bend, as a share of the bend.
    pub dispersion: f32,
    /// Blur radius of what is seen through the glass, in logical pixels.
    pub frost: f32,
    /// More than 1 makes what is seen through it more colourful.
    pub saturation: f32,
    /// Colour laid over it, premultiplied; its alpha says how much. Unless `fixed_tint`, it is
    /// the colour over light things, and a dark one is used over dark things.
    pub tint: [f32; 4],
    pub fixed_tint: bool,
    /// How bright the line of light along the edge is, 0 to 1.
    pub highlight: f32,
    /// How much lighter (or, below 0, darker) its top is than its bottom, 0 to 1.
    pub sheen: f32,
    /// How wide the band of light inside the edge is, in logical pixels: light on its lower
    /// side, a little shade on its upper side, which gives a lens its volume. 0 for none.
    pub rim: f32,
    /// Where the light comes from, in degrees (0 from the right, -90 from above).
    pub light_angle: f32,
    /// How dark the shadow under it is, 0 to 1, and how soft, in logical pixels.
    pub shadow: f32,
    pub shadow_radius: f32,
}

/// The measured shape of the bend, as shares of the glass's shorter side.
const THICKNESS: f32 = 0.3;
const BEZEL: f32 = 0.06;
/// (40 / 330)^0.9: a lens's rim at 40 pixels, from 0.085 of its side at 330.
const LENS_RIM_AT_40: f32 = 0.149_69;

impl Default for Glass {
    /// Glass as on a shape whose shorter side is 40 logical pixels; [`Glass::sized`] fits it
    /// to another size.
    fn default() -> Glass {
        Glass {
            thickness: THICKNESS * 40.0,
            bezel: BEZEL * 40.0,
            bezel_power: 1.0,
            curve: 1.5,
            lobe: 0.0,
            lobe_width: 0.0,
            dispersion: 0.005,
            frost: 5.0,
            saturation: 1.15,
            tint: [0.45, 0.45, 0.45, 0.45],
            fixed_tint: false,
            highlight: 0.55,
            sheen: 0.04,
            rim: 0.0,
            light_angle: -45.0,
            shadow: 0.06,
            shadow_radius: 20.0,
        }
    }
}

impl Glass {
    /// No glass at all: what is behind shows through unchanged (Apple's `identity`).
    pub const IDENTITY: Glass = Glass {
        thickness: 0.0,
        bezel: 1.0,
        bezel_power: 1.0,
        curve: 1.6,
        lobe: 0.0,
        lobe_width: 0.0,
        dispersion: 0.0,
        frost: 0.0,
        saturation: 1.0,
        tint: [0.0; 4],
        fixed_tint: false,
        highlight: 0.0,
        sheen: 0.0,
        rim: 0.0,
        light_angle: -125.0,
        shadow: 0.0,
        shadow_radius: 0.0,
    };

    /// Apple's clear variant: highly see-through, for glass over photos and video; bends and
    /// blurs a little, with hardly any tint.
    pub fn clear() -> Glass {
        Glass {
            thickness: 0.2 * 40.0,
            frost: 2.5,
            rim: 0.02 * 40.0,
            tint: [0.06; 4],
            sheen: 0.02,
            ..Glass::default()
        }
    }

    /// Glass a control turns into while it is touched, as Apple's slider and switch knobs and
    /// the tab under a finger in the WWDC26 keynote: a lens bending strongly in a thin rim and a
    /// little the other way just inside it, clear and sharp in the middle. Measured there, as
    /// shares of the shorter side: 0.42 at the edge, gone by 0.085, then outward by 0.04 over 0.2.
    pub fn lens() -> Glass {
        Glass {
            thickness: 0.55 * 40.0,
            // 0.085 of the shorter side at 330, widening faster than the lens grows: the tab's
            // (268) measured 0.065, the slider knob's (280) 0.06 to 0.07, the switch's (425) 0.1.
            bezel: 0.085 * 40.0 * LENS_RIM_AT_40,
            bezel_power: 1.9,
            curve: 1.5,
            lobe: 0.04 * 40.0,
            lobe_width: 0.2 * 40.0,
            frost: 0.0,
            saturation: 1.05,
            tint: [0.1; 4],
            highlight: 0.8,
            sheen: -0.03,
            rim: 0.05 * 40.0,
            ..Glass::default()
        }
    }

    /// How far inward light comes from at `distance` from the edge (negative inside): all of
    /// `thickness` at the edge, none from `bezel` inward; a lens then looks a little outward.
    pub fn shift(&self, distance: f32) -> f32 {
        self.shift_facing(distance, -1.0)
    }

    /// [`Glass::shift`] at an edge whose outward normal points `ny` down (-1 up, 1 down): seen
    /// from a little above, the glass bends less along its lower edge, and a lens bends back
    /// only along its upper and lower sides.
    pub fn shift_facing(&self, distance: f32, ny: f32) -> f32 {
        let depth = -distance;
        if depth < 0.0 {
            return 0.0;
        }
        let x = depth / self.bezel.max(1e-3);
        let mut s = if x < 1.0 {
            (1.0 - 0.6 * ny.max(0.0)) * self.thickness * (1.0 - x).powf(self.curve)
        } else {
            0.0
        };
        if self.lobe > 0.0 && self.lobe_width > 0.0 {
            let u = (depth - 0.6 * self.bezel) / self.lobe_width;
            if u > 0.0 && u < 1.0 {
                s -= self.lobe * ny * ny * (std::f32::consts::PI * u).sin();
            }
        }
        s
    }

    /// Where the glass at (x, y) shows what is behind it from.
    pub fn source(&self, group: &Group, x: f32, y: f32) -> (f32, f32) {
        let d = group.distance(x, y);
        let (nx, ny) = group.normal(x, y);
        let s = self.shift_facing(d, ny);
        (x - nx * s, y - ny * s)
    }

    /// This glass on a shape whose shorter side is `size`, bent as much for its size as the
    /// measured pill; its shadow grows softer with it.
    pub fn sized(&self, size: f32) -> Glass {
        if size <= 0.0 {
            return *self;
        }
        let grow = size / 40.0;
        Glass {
            thickness: self.thickness * grow,
            bezel: (self.bezel * grow.powf(self.bezel_power)).min(size / 2.0),
            lobe: self.lobe * grow,
            lobe_width: self.lobe_width * grow,
            rim: self.rim * grow,
            shadow_radius: self.shadow_radius * grow.sqrt(),
            frost: self.frost * grow.sqrt(),
            ..*self
        }
    }

    /// This glass `presence` of the way to being there (0 to 1): it appears by its lensing,
    /// light and shadow growing, not by fading in.
    pub fn at(&self, presence: f32) -> Glass {
        let p = presence.clamp(0.0, 1.0);
        Glass {
            thickness: self.thickness * p,
            lobe: self.lobe * p,
            tint: self.tint.map(|c| c * p),
            highlight: self.highlight * p,
            sheen: self.sheen * p,
            shadow: self.shadow * p,
            saturation: 1.0 + (self.saturation - 1.0) * p,
            frost: self.frost * p,
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdf::{Rect, Shape};

    fn pill() -> Group {
        Group {
            shapes: vec![Shape::new(Rect::new(0.0, 0.0, 372.0, 215.0), 107.0)],
            blend: 0.0,
        }
    }

    #[test]
    fn the_rim_is_thin_as_on_apples_slider_knob() {
        // The WWDC26 keynote's knob is 280 high: its top edge shows the track 112 below as a
        // thin line, and 15 to 20 pixels in nothing bends any more.
        let glass = Glass::default().sized(280.0);
        assert!(glass.shift(0.0) >= 80.0, "{}", glass.shift(0.0));
        assert!(glass.shift(-3.0) < 112.0 - 3.0, "{}", glass.shift(-3.0));
        assert_eq!(glass.shift(-17.0), 0.0);
        let mut last = f32::INFINITY;
        for d in 0..20 {
            let s = glass.shift(-(d as f32));
            assert!(s <= last, "the bend grows inward at {d}");
            last = s;
        }
    }

    #[test]
    fn a_lens_bends_back_just_inside_its_rim_as_apples_selected_tab() {
        // The keynote's tab lens is 268 high and stands 23 above the bar under it: next to its
        // rim it shows the bar, then from about 8 to 33 in the grey beyond the bar's edge.
        let lens = Glass::lens().sized(268.0);
        let shows_bar = |depth: f32| depth + lens.shift(-depth) >= 23.0;
        assert!(shows_bar(2.0));
        for d in [16.0, 22.0, 26.0, 30.0] {
            assert!(!shows_bar(d), "no grey band at {d}");
        }
        assert!(shows_bar(40.0));
        assert!(lens.shift(-30.0) < -4.0, "{}", lens.shift(-30.0));
        assert_eq!(lens.shift(-100.0), 0.0);
    }

    #[test]
    fn a_lens_rim_widens_with_its_size_as_measured_on_apples_controls() {
        for (side, measured) in [(268.0, 0.065), (280.0, 0.065), (425.0, 0.1)] {
            let share = Glass::lens().sized(side).bezel / side;
            assert!((share - measured).abs() < 0.012, "{side}: {share}");
        }
    }

    #[test]
    fn a_lens_bends_less_along_its_lower_edge_and_back_only_on_its_long_sides() {
        let lens = Glass::lens().sized(280.0);
        assert!(lens.shift_facing(0.0, 1.0) < 0.5 * lens.shift_facing(0.0, -1.0));
        let back = |ny: f32| lens.shift_facing(-30.0, ny);
        assert!(back(-1.0) < -4.0, "{}", back(-1.0));
        assert!(back(0.0) > -0.5, "the ends bend back: {}", back(0.0));
    }

    #[test]
    fn the_middle_shows_what_is_behind_as_it_is_and_the_rim_looks_inward() {
        let glass = Glass::default().sized(215.0);
        let g = pill();
        let (x, y) = glass.source(&g, 186.0, 107.0);
        assert!((x - 186.0).abs() < 1e-3 && (y - 107.0).abs() < 1e-3);
        let (_, y) = glass.source(&g, 186.0, 1.0);
        assert!(y > 50.0, "the top edge looks only to {y}");
    }

    #[test]
    fn clear_and_absent_glass_change_nothing() {
        let g = pill();
        for (x, y) in [(1.0, 100.0), (186.0, 1.0), (30.0, 30.0)] {
            assert_eq!(Glass::IDENTITY.source(&g, x, y), (x, y));
            assert_eq!(Glass::default().at(0.0).source(&g, x, y), (x, y));
        }
        let half = Glass::default().at(0.5);
        assert!(half.shift(-2.0) < Glass::default().shift(-2.0));
    }

    #[test]
    fn a_small_rim_never_crosses_the_middle() {
        let g = Glass::default().sized(20.0);
        assert!(g.bezel <= 10.0);
    }
}
