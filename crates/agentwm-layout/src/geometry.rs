/// A rectangle in logical pixels. `x` and `y` are the top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub fn contains_rect(&self, other: &Rect, eps: f64) -> bool {
        other.x >= self.x - eps
            && other.y >= self.y - eps
            && other.right() <= self.right() + eps
            && other.bottom() <= self.bottom() + eps
    }

    pub fn shrink(&self, by: f64) -> Rect {
        Rect::new(
            self.x + by,
            self.y + by,
            (self.w - 2.0 * by).max(0.0),
            (self.h - 2.0 * by).max(0.0),
        )
    }
}

/// Width of a column or window: a share of the working area, or a fixed size in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Width {
    Proportion(f64),
    Fixed(f64),
}

/// Lengths for parts that want `want` out of `avail`, each at least its `min` (and at least one
/// pixel). A part raised to its minimum takes the room from the others in proportion to what
/// they want. When the minimums do not fit together, every part gets the same share of its
/// minimum, so the parts still fill `avail` exactly and never overlap; the compositor then cuts
/// each window to its place.
pub(crate) fn fit(want: &[f64], min: &[f64], avail: f64) -> Vec<f64> {
    let n = want.len();
    let min: Vec<f64> = min.iter().map(|m| m.max(1.0)).collect();
    let total_min: f64 = min.iter().sum();
    if total_min >= avail {
        if avail <= 0.0 {
            return vec![0.0; n];
        }
        return min.iter().map(|m| m / total_min * avail).collect();
    }
    let mut fixed = vec![false; n];
    let mut out = vec![0.0; n];
    loop {
        let fixed_len: f64 = (0..n).filter(|i| fixed[*i]).map(|i| min[i]).sum();
        let free: Vec<usize> = (0..n).filter(|i| !fixed[*i]).collect();
        let free_want: f64 = free.iter().map(|i| want[*i].max(0.0)).sum();
        let room = avail - fixed_len;
        let mut again = false;
        for &i in &free {
            out[i] = if free_want > 0.0 {
                want[i].max(0.0) / free_want * room
            } else {
                room / free.len() as f64
            };
            if out[i] < min[i] - 1e-9 {
                fixed[i] = true;
                again = true;
            }
        }
        for i in (0..n).filter(|i| fixed[*i]) {
            out[i] = min[i];
        }
        if !again {
            return out;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fit;
    use proptest::prelude::*;

    #[test]
    fn small_parts_are_raised_to_their_minimum() {
        assert_eq!(fit(&[100.0, 100.0], &[0.0, 0.0], 200.0), vec![100.0, 100.0]);
        assert_eq!(
            fit(&[100.0, 100.0], &[150.0, 0.0], 200.0),
            vec![150.0, 50.0]
        );
        let r = fit(&[100.0, 100.0, 100.0], &[0.0, 200.0, 0.0], 300.0);
        assert_eq!(r, vec![50.0, 200.0, 50.0]);
        // Minimums that do not fit share the room by their size.
        assert_eq!(fit(&[50.0, 50.0], &[100.0, 300.0], 100.0), vec![25.0, 75.0]);
    }

    proptest! {
        #[test]
        fn parts_fill_the_room_and_keep_their_minimum(
            parts in prop::collection::vec((0.0f64..500.0, 0.0f64..400.0), 1..12),
            avail in 0.0f64..3000.0,
        ) {
            let want: Vec<f64> = parts.iter().map(|p| p.0).collect();
            let min: Vec<f64> = parts.iter().map(|p| p.1).collect();
            let out = fit(&want, &min, avail);
            let sum: f64 = out.iter().sum();
            prop_assert!((sum - avail).abs() < 1e-6, "{out:?} sums to {sum}, not {avail}");
            let total_min: f64 = min.iter().map(|m| m.max(1.0)).sum();
            for (o, m) in out.iter().zip(&min) {
                prop_assert!(*o >= 0.0);
                if total_min < avail {
                    prop_assert!(*o >= m.max(1.0) - 1e-6);
                }
            }
        }
    }
}
