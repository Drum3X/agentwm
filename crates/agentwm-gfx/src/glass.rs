//! How glass looks. The model follows Apple's Liquid Glass as described in "Meet Liquid Glass"
//! (WWDC25) and the refraction write-up at kube.io/blog/liquid-glass-css-svg: the glass is a
//! slab whose rim curves down like a squircle; light coming straight through bends at that
//! curve by Snell's law, so what is behind the rim is seen from further inside, while the flat
//! middle shows it as it is. It does not fade in and out: it appears by its lensing growing.

use crate::sdf::Group;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    /// How high the glass stands, in logical pixels: the deeper, the more the rim bends.
    pub thickness: f32,
    /// How wide the curved rim is; inside it the glass is flat.
    pub bezel: f32,
    /// Refractive index; 1.5 is glass. Red and blue bend a little less and more.
    pub ior: f32,
    /// How far apart the colours split at the rim, as a change of the index.
    pub dispersion: f32,
    /// Blur radius of what is seen through the glass, in logical pixels.
    pub frost: f32,
    /// More than 1 makes what is seen through it more colourful.
    pub saturation: f32,
    /// Colour laid over it, premultiplied; its alpha says how much.
    pub tint: [f32; 4],
    /// How bright the light on the rim is, 0 to 1.
    pub highlight: f32,
    /// Where the light comes from, in degrees (0 from the right, -90 from above).
    pub light_angle: f32,
    /// How dark the shadow under it is, 0 to 1, and how soft, in logical pixels.
    pub shadow: f32,
    pub shadow_radius: f32,
}

impl Default for Glass {
    fn default() -> Glass {
        Glass {
            thickness: 14.0,
            bezel: 14.0,
            ior: 1.5,
            dispersion: 0.025,
            frost: 1.5,
            saturation: 1.25,
            tint: [1.0 * 0.06, 1.0 * 0.06, 1.0 * 0.07, 0.06],
            highlight: 0.75,
            light_angle: -60.0,
            shadow: 0.22,
            shadow_radius: 14.0,
        }
    }
}

/// The rim's profile from its outer edge (0) to where the flat middle starts (1): a squircle,
/// which bends light more gently at the very edge than a circle does.
pub fn rim_height(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    (1.0 - (1.0 - x).powi(4)).max(0.0).powf(0.25)
}

impl Glass {
    /// Clear glass that changes nothing: what is behind shows through unchanged.
    pub const CLEAR: Glass = Glass {
        thickness: 0.0,
        bezel: 1.0,
        ior: 1.5,
        dispersion: 0.0,
        frost: 0.0,
        saturation: 1.0,
        tint: [0.0; 4],
        highlight: 0.0,
        light_angle: -60.0,
        shadow: 0.0,
        shadow_radius: 0.0,
    };

    /// How far inward light under the rim comes from, `distance` from the edge (negative
    /// inside), for refractive index `ior`. Zero at the edge itself and in the flat middle,
    /// largest partway along the rim.
    pub fn shift(&self, distance: f32, ior: f32) -> f32 {
        let bezel = self.bezel.max(1e-3);
        let x = -distance / bezel;
        if x <= 0.0 || x >= 1.0 || self.thickness <= 0.0 {
            return 0.0;
        }
        let e = 1e-3;
        let slope = self.thickness * (rim_height(x + e) - rim_height(x - e)) / (2.0 * e) / bezel;
        let incidence = slope.atan();
        let refracted = (incidence.sin() / ior).asin();
        self.thickness * rim_height(x) * (incidence - refracted).tan()
    }

    /// Where the glass at (x, y) shows what is behind it from.
    pub fn source(&self, group: &Group, x: f32, y: f32) -> (f32, f32) {
        let d = group.distance(x, y);
        let (nx, ny) = group.normal(x, y);
        let s = self.shift(d, self.ior);
        (x - nx * s, y - ny * s)
    }

    /// This glass on a shape whose shorter side is `size`: bigger glass is thicker and bends
    /// more, as Apple's does; the rim never takes more than half of the shape.
    pub fn sized(&self, size: f32) -> Glass {
        if size <= 0.0 {
            return *self;
        }
        let grow = (size / 40.0).clamp(0.8, 2.5);
        Glass {
            thickness: self.thickness * grow,
            bezel: (self.bezel * grow.sqrt()).min(size / 2.0),
            shadow_radius: self.shadow_radius * grow.sqrt(),
            ..*self
        }
    }

    /// This glass `presence` of the way to being there (0 to 1): it appears by its lensing,
    /// tint, light and shadow growing, not by fading in.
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

    fn island() -> Group {
        Group {
            shapes: vec![Shape::new(Rect::new(0.0, 0.0, 200.0, 80.0), 40.0)],
            blend: 0.0,
        }
    }

    #[test]
    fn the_rim_is_a_squircle() {
        assert_eq!(rim_height(0.0), 0.0);
        assert_eq!(rim_height(1.0), 1.0);
        assert!(
            rim_height(0.2) > 0.75,
            "a squircle rises fast: {}",
            rim_height(0.2)
        );
        let mut last = 0.0;
        for i in 0..=100 {
            let h = rim_height(i as f32 / 100.0);
            assert!(h >= last);
            last = h;
        }
    }

    #[test]
    fn light_bends_inward_along_the_rim_only() {
        let glass = Glass::default();
        let g = island();
        let (x, y) = glass.source(&g, 100.0, 40.0);
        assert!(
            (x - 100.0).abs() < 1e-3 && (y - 40.0).abs() < 1e-3,
            "the middle moved"
        );
        let shifts: Vec<f32> = (0..=14).map(|i| glass.shift(-(i as f32), 1.5)).collect();
        assert_eq!(shifts[0], 0.0, "the very edge");
        assert_eq!(shifts[14], 0.0, "where the flat middle starts");
        let peak = shifts.iter().cloned().fold(0.0, f32::max);
        assert!(peak > 4.0, "the rim hardly bends: {shifts:?}");
        // Just inside the top edge the background comes from further down, inside.
        let (_, y) = glass.source(&g, 100.0, 3.0);
        assert!(y > 3.0 + 2.0, "pulled only to {y}");
    }

    #[test]
    fn a_higher_index_bends_more_and_thicker_glass_more_still() {
        let glass = Glass::default();
        let d = -4.0;
        assert!(glass.shift(d, 1.55) > glass.shift(d, 1.5));
        let thick = Glass {
            thickness: 28.0,
            ..glass
        };
        assert!(thick.shift(d, 1.5) > glass.shift(d, 1.5));
    }

    #[test]
    fn clear_and_absent_glass_change_nothing() {
        let g = island();
        for (x, y) in [(1.0, 40.0), (100.0, 1.0), (30.0, 30.0)] {
            assert_eq!(Glass::CLEAR.source(&g, x, y), (x, y));
            assert_eq!(Glass::default().at(0.0).source(&g, x, y), (x, y));
        }
        let half = Glass::default().at(0.5);
        assert!(half.shift(-4.0, 1.5) < Glass::default().shift(-4.0, 1.5));
    }
}
