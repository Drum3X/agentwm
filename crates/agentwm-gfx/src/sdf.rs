//! Signed distances to rounded rectangles and their smooth union. Negative inside, positive
//! outside, in the same units as the rectangles (logical pixels).

/// How many shapes one group may hold: the shader has a uniform for each.
pub const MAX_SHAPES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// The smallest rectangle holding both.
    pub fn union(self, other: Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (self.x + self.w).max(other.x + other.w);
        let bottom = (self.y + self.h).max(other.y + other.h);
        Rect::new(x, y, right - x, bottom - y)
    }

    pub fn grown(self, by: f32) -> Rect {
        Rect::new(
            self.x - by,
            self.y - by,
            self.w + 2.0 * by,
            self.h + 2.0 * by,
        )
    }
}

/// A rectangle with its corners rounded by `radius` (at most half its shorter side).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

impl Shape {
    pub fn new(rect: Rect, radius: f32) -> Shape {
        Shape { rect, radius }
    }

    pub fn distance(&self, x: f32, y: f32) -> f32 {
        round_rect(x, y, self.rect, self.radius)
    }
}

/// Shapes that melt into one another when closer than half of `blend`; a single body of glass.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Group {
    pub shapes: Vec<Shape>,
    /// How far apart shapes start to reach for each other, in the shapes' units. 0 keeps them
    /// apart, with sharp joins where they overlap.
    pub blend: f32,
}

impl Group {
    pub fn distance(&self, x: f32, y: f32) -> f32 {
        self.shapes
            .iter()
            .take(MAX_SHAPES)
            .map(|s| s.distance(x, y))
            .reduce(|a, b| smooth_min(a, b, self.blend))
            .unwrap_or(f32::INFINITY)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.distance(x, y) <= 0.0
    }

    /// Where the group can draw: its shapes, grown by what blending can add between them.
    pub fn bounds(&self) -> Option<Rect> {
        self.shapes
            .iter()
            .take(MAX_SHAPES)
            .map(|s| s.rect)
            .reduce(Rect::union)
            .map(|r| r.grown(self.blend / 4.0 + 1.0))
    }

    /// The direction away from the shape at a point: the gradient of the distance.
    pub fn normal(&self, x: f32, y: f32) -> (f32, f32) {
        let e = 0.5;
        let dx = self.distance(x + e, y) - self.distance(x - e, y);
        let dy = self.distance(x, y + e) - self.distance(x, y - e);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            (0.0, 0.0)
        } else {
            (dx / len, dy / len)
        }
    }
}

/// The distance from (x, y) to `rect` with corners rounded by `radius`.
pub fn round_rect(x: f32, y: f32, rect: Rect, radius: f32) -> f32 {
    let hw = rect.w / 2.0;
    let hh = rect.h / 2.0;
    let r = radius.clamp(0.0, hw.min(hh));
    let qx = (x - (rect.x + hw)).abs() - hw + r;
    let qy = (y - (rect.y + hh)).abs() - hh + r;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// How much of `blend` applies while shapes are still `remaining` pixels from where they are
/// going: all of it on the way, fading out over the last `reach` pixels, none at rest. Shapes at
/// rest keep their own outlines; only moving ones reach for each other and grow a neck.
pub fn settling_blend(blend: f32, remaining: f32, reach: f32) -> f32 {
    let t = (remaining / reach.max(1e-3)).clamp(0.0, 1.0);
    blend * t * t * (3.0 - 2.0 * t)
}

/// The smaller of two distances, rounded off where they are within `k` of each other: two
/// shapes joined this way grow a neck between them as they come close.
pub fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pill(x: f32) -> Shape {
        Shape::new(Rect::new(x, 0.0, 100.0, 40.0), 20.0)
    }

    #[test]
    fn distances_to_a_rounded_rectangle() {
        let s = Shape::new(Rect::new(0.0, 0.0, 100.0, 40.0), 10.0);
        assert!((s.distance(50.0, 20.0) + 20.0).abs() < 1e-4, "middle");
        assert!(s.distance(50.0, 0.0).abs() < 1e-4, "top edge");
        assert!((s.distance(50.0, -5.0) - 5.0).abs() < 1e-4, "above");
        // The corner is cut: the corner point itself lies outside by r(√2 − 1).
        let corner = s.distance(0.0, 0.0);
        assert!(
            (corner - 10.0 * (2f32.sqrt() - 1.0)).abs() < 1e-3,
            "{corner}"
        );
        // A radius larger than the shape allows becomes a pill.
        let p = Shape::new(Rect::new(0.0, 0.0, 100.0, 40.0), 500.0);
        assert!(p.distance(0.0, 20.0).abs() < 1e-4);
    }

    #[test]
    fn shapes_far_apart_stay_apart_and_close_ones_grow_a_neck() {
        let blend = 40.0;
        let gap = |g: f32| Group {
            shapes: vec![pill(0.0), pill(100.0 + g)],
            blend,
        };
        // Halfway between the two, on their middle line.
        let mid = |g: f32| gap(g).distance(100.0 + g / 2.0, 20.0);
        assert!(mid(60.0) > 0.0, "far apart: no glass between them");
        assert!(mid(15.0) < 0.0, "within half the blend: a neck joins them");
        // The neck is thinner than the shapes: above its middle there is no glass yet.
        let g = gap(15.0);
        assert!(!g.contains(107.5, 4.0));
        assert!(g.contains(107.5, 20.0));
        // Without blending the shapes never join across a gap.
        let sharp = Group {
            shapes: vec![pill(0.0), pill(105.0)],
            blend: 0.0,
        };
        assert!(sharp.distance(102.5, 20.0) > 0.0);
    }

    #[test]
    fn the_join_widens_smoothly_as_shapes_come_closer() {
        let mut last = f32::INFINITY;
        for g in (0..=40).rev().map(|g| g as f32) {
            let group = Group {
                shapes: vec![pill(0.0), pill(100.0 + g)],
                blend: 40.0,
            };
            let d = group.distance(100.0 + g / 2.0, 20.0);
            assert!(d <= last + 1e-4, "the neck shrank at gap {g}");
            last = d;
        }
    }

    #[test]
    fn shapes_blend_only_while_they_move() {
        assert_eq!(settling_blend(60.0, 0.0, 40.0), 0.0);
        assert_eq!(settling_blend(60.0, 200.0, 40.0), 60.0);
        let mut last = 0.0;
        for r in 0..=40 {
            let b = settling_blend(60.0, r as f32, 40.0);
            assert!(b >= last, "the blend should grow with what is left to move");
            last = b;
        }
        // At rest, a shape hidden inside another leaves the outer one as it is.
        let rest = Group {
            shapes: vec![
                pill(0.0),
                Shape::new(Rect::new(30.0, 5.0, 40.0, 30.0), 15.0),
            ],
            blend: settling_blend(60.0, 0.0, 40.0),
        };
        let alone = Group {
            shapes: vec![pill(0.0)],
            blend: 0.0,
        };
        for (x, y) in [(50.0, -1.0), (50.0, 41.0), (-1.0, 20.0), (101.0, 20.0)] {
            assert_eq!(rest.contains(x, y), alone.contains(x, y), "({x}, {y})");
        }
    }

    #[test]
    fn bounds_hold_everything_the_group_draws() {
        let group = Group {
            shapes: vec![pill(0.0), pill(110.0)],
            blend: 40.0,
        };
        let b = group.bounds().unwrap();
        for y in -20..60 {
            for x in -20..240 {
                let (x, y) = (x as f32, y as f32);
                if group.contains(x, y) {
                    assert!(
                        x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h,
                        "({x}, {y}) is drawn outside {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn normals_point_away_from_the_glass() {
        let group = Group {
            shapes: vec![pill(0.0)],
            blend: 0.0,
        };
        let (nx, ny) = group.normal(50.0, 1.0);
        assert!(ny < -0.99 && nx.abs() < 0.01, "top edge: up, got {nx},{ny}");
        let (nx, _) = group.normal(99.0, 20.0);
        assert!(nx > 0.99, "right end: right");
    }
}
