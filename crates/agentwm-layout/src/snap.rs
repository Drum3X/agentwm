//! Where a floating window snaps when it is dragged against a screen edge, as in Windows and
//! KWin: a side takes that half of the working area, a corner a quarter, the top all of it.

use crate::{Rect, Settings};

/// How close to a screen edge the pointer has to be.
const EDGE: f64 = 4.0;
/// How far from a corner, along the edge, still counts as the corner.
const CORNER: f64 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Low,
    High,
    All,
}

/// The rectangle a floating window takes when dropped with the pointer at `(x, y)`, or None
/// away from the edges. `screen` is the whole screen, whose edges the pointer has to reach;
/// `area` is what panels leave of it, which the window fills with the layout's gaps.
pub fn snap_target(
    screen: Rect,
    area: Rect,
    (x, y): (f64, f64),
    settings: &Settings,
) -> Option<Rect> {
    let left = x <= screen.x + EDGE;
    let right = x >= screen.right() - EDGE;
    let top = y <= screen.y + EDGE;
    let bottom = y >= screen.bottom() - EDGE;
    let near_top = y <= screen.y + CORNER;
    let near_bottom = y >= screen.bottom() - CORNER;
    let near_left = x <= screen.x + CORNER;
    let near_right = x >= screen.right() - CORNER;
    let vertical = |near_low: bool, near_high: bool| match (near_low, near_high) {
        (true, false) => Part::Low,
        (false, true) => Part::High,
        _ => Part::All,
    };
    let (h, v) = if left {
        (Part::Low, vertical(near_top, near_bottom))
    } else if right {
        (Part::High, vertical(near_top, near_bottom))
    } else if top || bottom {
        let edge = if top { Part::Low } else { Part::High };
        match vertical(near_left, near_right) {
            Part::All if top => (Part::All, Part::All),
            Part::All => return None,
            h => (h, edge),
        }
    } else {
        return None;
    };
    let inner = area.shrink(settings.outer_gap);
    let gap = settings.gap;
    let split = |start: f64, len: f64, part: Part| match part {
        Part::All => (start, len),
        Part::Low => (start, (len - gap) / 2.0),
        Part::High => (start + (len + gap) / 2.0, (len - gap) / 2.0),
    };
    let (rx, rw) = split(inner.x, inner.w, h);
    let (ry, rh) = split(inner.y, inner.h, v);
    Some(Rect::new(rx, ry, rw, rh))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 1000.0,
        y: 0.0,
        w: 1280.0,
        h: 720.0,
    };

    fn snap(x: f64, y: f64) -> Option<Rect> {
        snap_target(SCREEN, SCREEN, (1000.0 + x, y), &Settings::default())
    }

    #[test]
    fn edges_take_halves_corners_quarters_and_the_top_everything() {
        let left = Rect::new(1008.0, 8.0, 628.0, 704.0);
        let right = Rect::new(1644.0, 8.0, 628.0, 704.0);
        assert_eq!(snap(0.0, 360.0), Some(left));
        assert_eq!(snap(1279.0, 360.0), Some(right));
        assert_eq!(
            snap(640.0, 0.0),
            Some(Rect::new(1008.0, 8.0, 1264.0, 704.0))
        );
        assert_eq!(snap(0.0, 10.0), Some(Rect::new(1008.0, 8.0, 628.0, 348.0)));
        assert_eq!(snap(10.0, 0.0), snap(0.0, 10.0));
        assert_eq!(
            snap(1279.0, 719.0),
            Some(Rect::new(1644.0, 364.0, 628.0, 348.0))
        );
        assert_eq!(snap(1270.0, 719.0), snap(1279.0, 719.0));
        assert_eq!(
            snap(640.0, 719.0),
            None,
            "the middle of the bottom edge does nothing"
        );
        assert_eq!(snap(640.0, 360.0), None);
        assert_eq!(snap(20.0, 360.0), None);
    }

    #[test]
    fn panels_and_gaps_shrink_the_target() {
        let area = Rect::new(1000.0, 30.0, 1280.0, 690.0);
        let settings = Settings {
            gap: 0.0,
            outer_gap: 0.0,
            ..Settings::default()
        };
        assert_eq!(
            snap_target(SCREEN, area, (1000.0, 300.0), &settings),
            Some(Rect::new(1000.0, 30.0, 640.0, 690.0))
        );
        assert_eq!(
            snap_target(SCREEN, area, (1500.0, 0.0), &settings),
            Some(area),
            "the pointer only reaches the screen edge, above the panel"
        );
    }

    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_target_always_lies_in_the_working_area(
            x in 990.0f64..2290.0,
            y in -10.0f64..730.0,
            top in 0.0f64..100.0,
            gap in 0.0f64..30.0,
        ) {
            let area = Rect::new(SCREEN.x, top, SCREEN.w, SCREEN.h - top);
            let settings = Settings { gap, outer_gap: gap, ..Settings::default() };
            if let Some(r) = snap_target(SCREEN, area, (x, y), &settings) {
                prop_assert!(area.contains_rect(&r, 1e-9), "{r:?} outside {area:?}");
                prop_assert!(r.w > 0.0 && r.h > 0.0);
            }
        }
    }
}
