//! A canvas kept from one frame to the next, so a frame neither allocates a new one nor clears
//! or converts more of it than holds paint, and rows painted the same as last frame are copied
//! from the bytes made then.

use agentwm_gfx::liquid::controls::Layer as Canvas;

/// Columns `x0..x1` and rows `y0..y1`, in device pixels.
pub(crate) type Area = [usize; 4];

pub(crate) struct Kept {
    pub(crate) canvas: Canvas,
    /// Where the canvas has paint (every pixel outside is all zero bits).
    inked: Option<Area>,
    /// Where the buffer last sent had paint, or the whole surface when nothing was sent yet.
    sent: Option<Area>,
    /// The canvas and the bytes of the last frame written, and each row's painted columns then;
    /// `None` until a frame was written that the next can build on.
    last: Option<Last>,
}

struct Last {
    pixels: Vec<[f32; 4]>,
    bytes: Vec<u8>,
    spans: Vec<Option<(usize, usize)>>,
}

impl Kept {
    pub(crate) fn new() -> Kept {
        Kept {
            canvas: Canvas::new(0, 0, 1.0),
            inked: None,
            sent: None,
            last: None,
        }
    }

    /// The canvas, cleared, for a frame `w` by `h` device pixels at `scale`.
    pub(crate) fn begin(&mut self, w: usize, h: usize, scale: f32) -> &mut Canvas {
        let c = &mut self.canvas;
        if c.width != w || c.height != h || c.scale != scale {
            *c = Canvas::new(w, h, scale);
            self.inked = None;
            self.sent = Some([0, 0, w, h]);
            self.last = None;
        } else if let Some([x0, y0, x1, y1]) = self.inked.take() {
            agentwm_ui::par::rows(&mut c.pixels[y0 * w..y1 * w], w, 64, |_, band| {
                for row in band.chunks_exact_mut(w) {
                    row[x0..x1].fill([0.0; 4]);
                }
            });
        }
        &mut self.canvas
    }

    /// Writes the canvas into `out` (ARGB8888, little endian) and returns the area that changed
    /// since the buffer before.
    pub(crate) fn write(&mut self, out: &mut [u8]) -> Option<Area> {
        let w = self.canvas.width.max(1);
        let h = self.canvas.height;
        let last = self.last.get_or_insert_with(|| Last {
            pixels: Vec::new(),
            bytes: Vec::new(),
            spans: Vec::new(),
        });
        let fresh = last.pixels.len() != self.canvas.pixels.len();
        if fresh {
            last.pixels = vec![[0.0; 4]; self.canvas.pixels.len()];
            last.bytes = vec![0; out.len()];
            last.spans = vec![None; h];
        }
        // Rows are independent, so bands of them are written at once on the shared workers.
        let bands = bands_for(w * h);
        let rows_per = h.div_ceil(bands).max(1);
        let jobs: Vec<Band> = self
            .canvas
            .pixels
            .chunks(rows_per * w)
            .zip(out.chunks_mut(rows_per * w * 4))
            .zip(last.pixels.chunks_mut(rows_per * w))
            .zip(last.bytes.chunks_mut(rows_per * w * 4))
            .zip(last.spans.chunks_mut(rows_per))
            .enumerate()
            .map(|(i, ((((px, out), old_px), old_bytes), spans))| Band {
                y0: i * rows_per,
                w,
                fresh,
                px,
                out,
                old_px,
                old_bytes,
                spans,
            })
            .collect();
        let results = agentwm_ui::par::each(jobs, Band::write);
        let (mut inked, mut changed) = (None, None);
        for (i, c) in results {
            inked = union(inked, i);
            changed = union(changed, c);
        }
        self.inked = inked;
        let sent = std::mem::replace(&mut self.sent, inked);
        if fresh { union(sent, inked) } else { changed }
    }

    /// The canvas was left blank this frame and nothing of it is sent.
    pub(crate) fn blank(&mut self) {
        self.sent = None;
        self.last = None;
    }
}

/// How many bands a canvas of `pixels` is written in: one for a small one, where sharing the
/// work out costs more than it saves.
fn bands_for(pixels: usize) -> usize {
    (pixels / 30_000).clamp(1, agentwm_ui::par::parts())
}

/// Rows `y0..` of a frame and of the frame before.
struct Band<'a> {
    y0: usize,
    w: usize,
    fresh: bool,
    px: &'a [[f32; 4]],
    out: &'a mut [u8],
    old_px: &'a mut [[f32; 4]],
    old_bytes: &'a mut [u8],
    spans: &'a mut [Option<(usize, usize)>],
}

impl Band<'_> {
    /// Writes the band's rows and returns where they have paint and where they changed.
    fn write(self) -> (Option<Area>, Option<Area>) {
        let w = self.w;
        let mut inked: Option<Area> = None;
        let mut changed: Option<Area> = None;
        for (i, (row, out)) in self
            .px
            .chunks_exact(w)
            .zip(self.out.chunks_exact_mut(w * 4))
            .enumerate()
        {
            let y = self.y0 + i;
            let old_row = &mut self.old_px[i * w..(i + 1) * w];
            let old_bytes = &mut self.old_bytes[i * w * 4..(i + 1) * w * 4];
            let span = painted(row);
            let same = !self.fresh
                && span == self.spans[i]
                && span.is_none_or(|(a, b)| same_bits(&row[a..b], &old_row[a..b]));
            if same {
                match span {
                    Some((a, b)) => {
                        out[..a * 4].fill(0);
                        out[a * 4..b * 4].copy_from_slice(&old_bytes[a * 4..b * 4]);
                        out[b * 4..].fill(0);
                    }
                    None => out.fill(0),
                }
            } else {
                convert_row(row, span, out);
                if let Some((a, b)) = span {
                    old_row[a..b].copy_from_slice(&row[a..b]);
                    old_bytes[a * 4..b * 4].copy_from_slice(&out[a * 4..b * 4]);
                }
                let old_span = std::mem::replace(&mut self.spans[i], span);
                for (x0, x1) in [old_span, span].into_iter().flatten() {
                    changed = union(changed, Some([x0, y, x1, y + 1]));
                }
            }
            if let Some((first, end)) = span {
                inked = union(inked, Some([first, y, end, y + 1]));
            }
        }
        (inked, changed)
    }
}

/// Whether two rows hold the very same bits.
fn same_bits(a: &[[f32; 4]], b: &[[f32; 4]]) -> bool {
    as_bytes(a) == as_bytes(b)
}

fn as_bytes(p: &[[f32; 4]]) -> &[u8] {
    // SAFETY: `[f32; 4]` has no padding and every byte of it is initialised; u8 has no alignment.
    unsafe { std::slice::from_raw_parts(p.as_ptr().cast::<u8>(), std::mem::size_of_val(p)) }
}

/// A row's painted columns `first..end`: every pixel outside is all zero bits.
fn painted(row: &[[f32; 4]]) -> Option<(usize, usize)> {
    let inked = |p: &[u8]| u128::from_ne_bytes(p.try_into().expect("16 bytes")) != 0;
    let bytes = as_bytes(row);
    let first = bytes.chunks_exact(16).position(inked)?;
    let last = bytes.chunks_exact(16).rposition(inked)?;
    Some((first, last + 1))
}

/// Converts one row whose painted columns are `span`; columns outside become zero.
fn convert_row(row: &[[f32; 4]], span: Option<(usize, usize)>, out: &mut [u8]) {
    let Some((first, end)) = span else {
        out.fill(0);
        return;
    };
    let last = end - 1;
    out[..first * 4].fill(0);
    out[(last + 1) * 4..].fill(0);
    convert_span(&row[first..=last], &mut out[first * 4..(last + 1) * 4]);
}

/// Converts `px` to BGRA bytes as [`byte`] does each channel, in straight-line lane arithmetic
/// the compiler turns into vector code.
fn convert_span(px: &[[f32; 4]], out: &mut [u8]) {
    for (o, p) in out.chunks_exact_mut(4).zip(px) {
        let mut b = [0u8; 4];
        for (k, c) in [p[2], p[1], p[0], p[3]].into_iter().enumerate() {
            // `max` drops NaN to 0 as `clamp` then `as u8` did, so `v` is always in 0..=255
            // (`clamp` would keep NaN).
            #[allow(clippy::manual_clamp)]
            let v = c.max(0.0).min(1.0) * 255.0;
            // SAFETY: `v` is finite and in 0..=255.
            let whole = unsafe { v.to_int_unchecked::<i32>() };
            b[k] = (whole + i32::from(v - whole as f32 >= 0.5)) as u8;
        }
        o.copy_from_slice(&b);
    }
}

/// `(c.clamp(0.0, 1.0) * 255.0).round() as u8`, one channel at a time: the reference
/// [`convert_span`] is checked against.
#[cfg(test)]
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
    fn span_conversion_matches_byte_for_byte() {
        let mut floats: Vec<f32> = (0..=1.01f32.to_bits())
            .step_by(61)
            .map(f32::from_bits)
            .collect();
        for k in 0..=255 {
            let half = (k as f32 + 0.5) / 255.0;
            floats
                .extend((-8i32..=8).map(|d| f32::from_bits(half.to_bits().wrapping_add_signed(d))));
        }
        floats.extend([
            f32::NAN,
            -0.0,
            -1.0,
            2.0,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -f32::NAN,
        ]);
        let px: Vec<[f32; 4]> = floats
            .chunks(3)
            .enumerate()
            .map(|(i, c)| {
                [
                    c[0],
                    c.get(1).copied().unwrap_or(0.5),
                    c.get(2).copied().unwrap_or(1.0),
                    floats[i % floats.len()],
                ]
            })
            .collect();
        let mut out = vec![0x77u8; px.len() * 4];
        convert_span(&px, &mut out);
        for (p, o) in px.iter().zip(out.chunks_exact(4)) {
            assert_eq!(o, [byte(p[2]), byte(p[1]), byte(p[0]), byte(p[3])], "{p:?}");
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
            vec![(8, 3, [0.3, 0.3, 0.3, 0.3])],
            vec![(8, 3, [0.3, 0.3, 0.3, 0.3]), (2, 3, [0.5, 0.5, 0.5, 0.5])],
            vec![(8, 3, [0.3, 0.3, 0.3, 0.3]), (2, 3, [0.5, 0.5, 0.5, 0.5])],
            vec![(8, 3, [0.3, 0.3, 0.3, 0.3]), (2, 3, [0.5, 0.5, 0.6, 0.5])],
            vec![(3, 2, [0.5, 0.25, 1.0, 1.0]), (9, 7, [0.1, 0.2, 0.3, 0.4])],
            vec![(3, 2, [0.5, 0.25, 1.0, 1.0]), (9, 7, [0.1, 0.2, 0.3, 0.4])],
        ];
        for (i, dabs) in frames.iter().enumerate() {
            let mut fresh = Canvas::new(w, h, 1.0);
            let canvas = kept.begin(w, h, 1.0);
            for &(x, y, v) in dabs {
                dab(canvas, x, y, v);
                dab(&mut fresh, x, y, v);
            }
            assert_eq!(kept.canvas.pixels, fresh.pixels, "frame {i} starts clean");
            // A buffer from the pool holds anything: every byte must be written.
            out.fill(0x5A);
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

#[cfg(test)]
mod band_tests {
    use super::*;

    /// A canvas big enough to be written in several bands comes out as one written whole would.
    #[test]
    fn a_canvas_written_in_bands_matches_byte_for_byte() {
        let (w, h) = (301, 257);
        assert!(bands_for(w * h) > 1 || agentwm_ui::par::parts() == 1);
        let mut kept = Kept::new();
        let mut out = vec![0u8; w * h * 4];
        let mut before = vec![0u8; w * h * 4];
        let mut s = 7u32;
        let mut next = move || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s
        };
        for frame in 0..12 {
            let mut fresh = Canvas::new(w, h, 1.0);
            let canvas = kept.begin(w, h, 1.0);
            // A block that moves, one that stays, and stray dabs.
            let blocks = [(frame * 9 % 200, frame * 13 % 180), (40, 200)];
            for (bx, by) in blocks {
                for y in by..by + 40 {
                    for x in bx..bx + 60 {
                        let v = [0.3, (x % 7) as f32 / 7.0, (y % 5) as f32 / 5.0, 0.8];
                        canvas.pixels[y * w + x] = v;
                        fresh.pixels[y * w + x] = v;
                    }
                }
            }
            for _ in 0..20 {
                let i = next() as usize % (w * h);
                let v = [next() as f32 / u32::MAX as f32, 0.5, 1.2, 0.25];
                canvas.pixels[i] = v;
                fresh.pixels[i] = v;
            }
            out.fill(0x5A);
            let damage = kept.write(&mut out);
            let want: Vec<u8> = fresh
                .pixels
                .iter()
                .flat_map(|p| {
                    let [r, g, b, a] = p.map(byte);
                    [b, g, r, a]
                })
                .collect();
            assert!(out == want, "frame {frame}");
            for (i, (o, b)) in out.chunks_exact(4).zip(before.chunks_exact(4)).enumerate() {
                if o != b {
                    let [x0, y0, x1, y1] = damage.expect("a change is damaged");
                    let (x, y) = (i % w, i / w);
                    assert!(
                        (x0..x1).contains(&x) && (y0..y1).contains(&y),
                        "frame {frame}"
                    );
                }
            }
            before.clone_from(&out);
        }
    }
}
