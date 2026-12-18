//! A canvas kept from one frame to the next, so a frame neither allocates a new one nor clears
//! or converts more of it than holds paint.

use agentwm_gfx::liquid::controls::Layer as Canvas;

/// Columns `x0..x1` and rows `y0..y1`, in device pixels.
pub(crate) type Area = [usize; 4];

pub(crate) struct Kept {
    pub(crate) canvas: Canvas,
    /// Where the canvas has paint (every pixel outside is all zero bits).
    inked: Option<Area>,
    /// Where the buffer last sent had paint, or the whole surface when nothing was sent yet.
    sent: Option<Area>,
}

impl Kept {
    pub(crate) fn new() -> Kept {
        Kept {
            canvas: Canvas::new(0, 0, 1.0),
            inked: None,
            sent: None,
        }
    }

    /// The canvas, cleared, for a frame `w` by `h` device pixels at `scale`.
    pub(crate) fn begin(&mut self, w: usize, h: usize, scale: f32) -> &mut Canvas {
        let c = &mut self.canvas;
        if c.width != w || c.height != h || c.scale != scale {
            *c = Canvas::new(w, h, scale);
            self.inked = None;
            self.sent = Some([0, 0, w, h]);
        } else if let Some([x0, y0, x1, y1]) = self.inked.take() {
            for y in y0..y1 {
                c.pixels[y * w + x0..y * w + x1].fill([0.0; 4]);
            }
        }
        &mut self.canvas
    }

    /// Writes the canvas into `out` (ARGB8888, little endian) and returns the area that changed
    /// since the buffer before: where this one or the last one had paint.
    pub(crate) fn write(&mut self, out: &mut [u8]) -> Option<Area> {
        let w = self.canvas.width;
        let mut inked: Option<Area> = None;
        for (y, (row, out)) in self
            .canvas
            .pixels
            .chunks_exact(w.max(1))
            .zip(out.chunks_exact_mut(w.max(1) * 4))
            .enumerate()
        {
            let blank = |p: &[f32; 4]| p.iter().all(|c| c.to_bits() == 0);
            let Some(first) = row.iter().position(|p| !blank(p)) else {
                out.fill(0);
                continue;
            };
            let last = row
                .iter()
                .rposition(|p| !blank(p))
                .expect("one is not blank");
            out[..first * 4].fill(0);
            out[(last + 1) * 4..].fill(0);
            for (o, p) in out[first * 4..(last + 1) * 4]
                .chunks_exact_mut(4)
                .zip(&row[first..=last])
            {
                let [r, g, b, a] = p.map(byte);
                o.copy_from_slice(&[b, g, r, a]);
            }
            inked = Some(match inked {
                None => [first, y, last + 1, y + 1],
                Some([x0, y0, x1, _]) => [x0.min(first), y0, x1.max(last + 1), y + 1],
            });
        }
        self.inked = inked;
        let changed = union(self.sent, inked);
        self.sent = inked;
        changed
    }

    /// The canvas was left blank this frame and nothing of it is sent.
    pub(crate) fn blank(&mut self) {
        self.sent = None;
    }
}

/// `(c.clamp(0.0, 1.0) * 255.0).round() as u8`, without the call `round` costs where the CPU
/// has no instruction for it.
fn byte(c: f32) -> u8 {
    let v = c.clamp(0.0, 1.0) * 255.0;
    let whole = v as u8;
    whole + u8::from(v - whole as f32 >= 0.5)
}

fn union(a: Option<Area>, b: Option<Area>) -> Option<Area> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, None) => a,
        (None, b) => b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converted(canvas: &Canvas) -> Vec<u8> {
        canvas
            .pixels
            .iter()
            .flat_map(|p| {
                let [r, g, b, a] = p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                [b, g, r, a]
            })
            .collect()
    }

    fn dab(c: &mut Canvas, x: usize, y: usize, v: [f32; 4]) {
        let w = c.width;
        c.pixels[y * w + x] = v;
    }

    #[test]
    fn bytes_round_as_round_does() {
        let round = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        // Every 61st float from 0 to past 1, and each float around every half step.
        for bits in (0..=1.01f32.to_bits()).step_by(61) {
            let c = f32::from_bits(bits);
            assert_eq!(byte(c), round(c), "{c}");
        }
        for k in 0..=255 {
            let half = (k as f32 + 0.5) / 255.0;
            for d in -8i32..=8 {
                let c = f32::from_bits(half.to_bits().wrapping_add_signed(d));
                assert_eq!(byte(c), round(c), "{c}");
            }
        }
        for c in [f32::NAN, -0.0, -1.0, 2.0, f32::INFINITY] {
            assert_eq!(byte(c), round(c), "{c}");
        }
    }

    #[test]
    fn frames_come_out_as_a_fresh_canvas_would_and_damage_covers_every_change() {
        let (w, h) = (17, 11);
        let mut kept = Kept::new();
        let mut out = vec![0xAAu8; w * h * 4];
        let mut before = vec![0u8; w * h * 4];
        let frames: Vec<Vec<(usize, usize, [f32; 4])>> = vec![
            vec![(3, 2, [0.5, 0.25, 1.0, 1.0]), (9, 7, [0.1, 0.2, 0.3, 0.4])],
            vec![(16, 10, [1.2, -0.1, 0.5, 0.9])],
            vec![],
            vec![
                (0, 0, [0.0, 0.0, 0.0, 0.002]),
                (5, 5, [-0.0, 0.0, 0.0, 0.0]),
            ],
            vec![(8, 3, [0.3, 0.3, 0.3, 0.3])],
        ];
        for (i, dabs) in frames.iter().enumerate() {
            let mut fresh = Canvas::new(w, h, 1.0);
            let canvas = kept.begin(w, h, 1.0);
            for &(x, y, v) in dabs {
                dab(canvas, x, y, v);
                dab(&mut fresh, x, y, v);
            }
            assert_eq!(kept.canvas.pixels, fresh.pixels, "frame {i} starts clean");
            let damage = kept.write(&mut out);
            assert_eq!(out, converted(&fresh), "frame {i}");
            for y in 0..h {
                for x in 0..w {
                    let at = (y * w + x) * 4;
                    if out[at..at + 4] != before[at..at + 4] {
                        let [x0, y0, x1, y1] = damage.expect("a change is damaged");
                        assert!((x0..x1).contains(&x) && (y0..y1).contains(&y), "frame {i}");
                    }
                }
            }
            if i == 0 {
                assert_eq!(damage, Some([0, 0, w, h]), "the first frame is whole");
            }
            before.clone_from(&out);
        }
        // A new size starts over.
        let canvas = kept.begin(4, 4, 2.0);
        assert!(canvas.pixels.iter().all(|p| *p == [0.0; 4]));
        let mut out = vec![1u8; 64];
        assert_eq!(kept.write(&mut out), Some([0, 0, 4, 4]));
        assert!(out.iter().all(|b| *b == 0));
        assert_eq!(
            kept.write(&mut out),
            None,
            "nothing changes on a blank frame"
        );
    }
}
