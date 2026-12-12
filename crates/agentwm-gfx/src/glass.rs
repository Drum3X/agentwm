//! How glass looks, set side by side with frames of Apple's "Meet Liquid Glass" (WWDC25): what
//! is behind the rim is seen from further inside, a lot at the very edge and less and less
//! inward, so lines behind the glass bend along its outline; the middle shows what is behind
//! it as it is. Light catches only a thin line along the edge. It does not fade in and out: it
//! appears by its lensing growing.
//!
//! The curve was measured on the session's pill over a horizon (2:35): at the edge the light
//! comes from 0.42 of the pill's height further in, falling to nothing 0.26 of its height in,
//! as (1 - depth / rim)^1.6.

use crate::sdf::Group;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    /// How far inward, in logical pixels, the very edge shows what is behind it from.
    pub thickness: f32,
    /// How wide the bending rim is; inside it the glass is flat.
    pub bezel: f32,
    /// How fast the bending falls off inward: (1 - depth / bezel)^curve.
    pub curve: f32,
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
    /// Where the light comes from, in degrees (0 from the right, -90 from above).
    pub light_angle: f32,
    /// How dark the shadow under it is, 0 to 1, and how soft, in logical pixels.
    pub shadow: f32,
    pub shadow_radius: f32,
}

/// The measured shape of the bend, as shares of the glass's shorter side.
const THICKNESS: f32 = 0.45;
const BEZEL: f32 = 0.26;

impl Default for Glass {
    /// Glass as on a shape whose shorter side is 40 logical pixels; [`Glass::sized`] fits it
    /// to another size.
    fn default() -> Glass {
        Glass {
            thickness: THICKNESS * 40.0,
            bezel: BEZEL * 40.0,
            curve: 1.6,
            dispersion: 0.005,
            frost: 4.0,
            saturation: 1.15,
            tint: [0.45, 0.45, 0.45, 0.45],
            fixed_tint: false,
            highlight: 0.55,
            light_angle: -45.0,
            shadow: 0.16,
            shadow_radius: 16.0,
        }
    }
}

impl Glass {
    /// Clear glass that changes nothing: what is behind shows through unchanged.
    pub const CLEAR: Glass = Glass {
        thickness: 0.0,
        bezel: 1.0,
        curve: 1.6,
        dispersion: 0.0,
        frost: 0.0,
        saturation: 1.0,
        tint: [0.0; 4],
        fixed_tint: false,
        highlight: 0.0,
        light_angle: -125.0,
        shadow: 0.0,
        shadow_radius: 0.0,
    };

    /// How far inward light comes from at `distance` from the edge (negative inside): all of
    /// `thickness` at the edge, none from `bezel` inward.
    pub fn shift(&self, distance: f32) -> f32 {
        let x = -distance / self.bezel.max(1e-3);
        if !(0.0..1.0).contains(&x) {
            return 0.0;
        }
        self.thickness * (1.0 - x).powf(self.curve)
    }

    /// Where the glass at (x, y) shows what is behind it from.
    pub fn source(&self, group: &Group, x: f32, y: f32) -> (f32, f32) {
        let d = group.distance(x, y);
        let (nx, ny) = group.normal(x, y);
        let s = self.shift(d);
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
            bezel: (self.bezel * grow).min(size / 2.0),
            shadow_radius: self.shadow_radius * grow.sqrt(),
            ..*self
        }
    }

    /// This glass `presence` of the way to being there (0 to 1): it appears by its lensing,
    /// light and shadow growing, not by fading in.
    pub fn at(&self, presence: f32) -> Glass {
        let p = presence.clamp(0.0, 1.0);
        Glass {
            thickness: self.thickness * p,
            tint: self.tint.map(|c| c * p),
            highlight: self.highlight * p,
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
    fn the_bend_follows_the_curve_measured_on_apples_pill() {
        // The session's pill is 215 high: at the top edge the dark below the horizon, 87
        // pixels further in, shows in a band a few pixels wide; 38 pixels in it bends ~10.
        let glass = Glass::default().sized(215.0);
        assert!(glass.shift(0.0) >= 87.0, "{}", glass.shift(0.0));
        assert!(glass.shift(-7.0) < 87.0 - 7.0, "{}", glass.shift(-7.0));
        assert!(
            (glass.shift(-38.0) - 12.0).abs() < 5.0,
            "{}",
            glass.shift(-38.0)
        );
        assert_eq!(glass.shift(-56.0), 0.0);
        let mut last = f32::INFINITY;
        for d in 0..56 {
            let s = glass.shift(-(d as f32));
            assert!(s <= last, "the bend grows inward at {d}");
            last = s;
        }
    }

    #[test]
    fn the_middle_shows_what_is_behind_as_it_is_and_the_rim_looks_inward() {
        let glass = Glass::default().sized(215.0);
        let g = pill();
        let (x, y) = glass.source(&g, 186.0, 107.0);
        assert!((x - 186.0).abs() < 1e-3 && (y - 107.0).abs() < 1e-3);
        let (_, y) = glass.source(&g, 186.0, 1.0);
        assert!(y > 80.0, "the top edge looks only to {y}");
    }

    #[test]
    fn clear_and_absent_glass_change_nothing() {
        let g = pill();
        for (x, y) in [(1.0, 100.0), (186.0, 1.0), (30.0, 30.0)] {
            assert_eq!(Glass::CLEAR.source(&g, x, y), (x, y));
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
