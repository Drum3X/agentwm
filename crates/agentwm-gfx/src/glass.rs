//! How glass looks: how much it bends what is behind it near its rim, how frosted it is, its
//! tint and the light on its edge.

use crate::sdf::Group;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    /// How far, in logical pixels, the rim pulls what is behind it inward: the lens effect.
    pub refraction: f32,
    /// How wide the curved rim is; deeper inside the glass is flat and bends nothing.
    pub bezel: f32,
    /// Blur radius of what is seen through the glass, in logical pixels.
    pub frost: f32,
    /// Colour laid over it, premultiplied; its alpha says how much.
    pub tint: [f32; 4],
    /// How bright the light on the rim is, 0 to 1.
    pub highlight: f32,
}

impl Default for Glass {
    fn default() -> Glass {
        Glass {
            refraction: 18.0,
            bezel: 16.0,
            frost: 2.0,
            tint: [0.04, 0.04, 0.05, 0.12],
            highlight: 0.35,
        }
    }
}

impl Glass {
    /// Clear glass that changes nothing: what is behind shows through unchanged.
    pub const CLEAR: Glass = Glass {
        refraction: 0.0,
        bezel: 1.0,
        frost: 0.0,
        tint: [0.0; 4],
        highlight: 0.0,
    };

    /// How much of the full bend applies at `distance` from the edge (negative inside): all of
    /// it at the edge, none from `bezel` inward, curving like the side of a lens.
    pub fn rim(&self, distance: f32) -> f32 {
        let t = (1.0 + distance / self.bezel.max(1e-3)).clamp(0.0, 1.0);
        t * t
    }

    /// Where the glass at (x, y) shows what is behind it from: pulled toward the inside near
    /// the rim, so the background seems to bend around the edge.
    pub fn source(&self, group: &Group, x: f32, y: f32) -> (f32, f32) {
        let d = group.distance(x, y);
        let (nx, ny) = group.normal(x, y);
        let pull = self.refraction * self.rim(d);
        (x - nx * pull, y - ny * pull)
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
    fn the_middle_is_flat_and_the_rim_bends_inward() {
        let glass = Glass::default();
        let g = island();
        let (x, y) = glass.source(&g, 100.0, 40.0);
        assert!(
            (x - 100.0).abs() < 1e-3 && (y - 40.0).abs() < 1e-3,
            "middle moved"
        );
        // Just inside the top edge the background comes from further down, inside.
        let (_, y) = glass.source(&g, 100.0, 1.0);
        assert!(y > 1.0 + glass.refraction * 0.8, "rim pulled only to {y}");
        let (x, _) = glass.source(&g, 199.0, 40.0);
        assert!(
            x < 199.0 - glass.refraction * 0.8,
            "right rim pulled only to {x}"
        );
    }

    #[test]
    fn clear_glass_changes_nothing() {
        let g = island();
        for (x, y) in [(1.0, 40.0), (100.0, 1.0), (30.0, 30.0)] {
            assert_eq!(Glass::CLEAR.source(&g, x, y), (x, y));
        }
    }
}
