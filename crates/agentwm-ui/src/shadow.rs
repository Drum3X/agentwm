//! Card and popup shadows. Each is worked out once as an alpha per pixel (a mask) and kept, so a
//! frame where a shadow stays put only blends the kept alphas; the pixels are the same bits the
//! per-pixel formula gives (see `paint_ref` and the tests).

use std::cell::RefCell;
use std::rc::Rc;

use crate::paint::{corner_len, erf};

/// How much each pixel of a box `x0..x1` by `y0..y1` darkens; `NaN` where nothing is drawn.
struct Mask {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    alpha: Vec<f32>,
    /// Per row, the longest run of columns (relative to `x0`) where nothing is drawn.
    hole: Vec<(usize, usize)>,
}

type Key = [u32; 10];

thread_local! {
    static MASKS: RefCell<Vec<(Key, Rc<Mask>)>> = const { RefCell::new(Vec::new()) };
}

const KEPT_MASKS: usize = 24;

fn kept_mask(key: Key, make: impl FnOnce() -> Option<Mask>) -> Option<Rc<Mask>> {
    if let Some(m) = MASKS.with(|m| {
        m.borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, m)| m.clone())
    }) {
        return Some(m);
    }
    let mask = Rc::new(make()?);
    MASKS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= KEPT_MASKS {
            m.remove(0);
        }
        m.push((key, mask.clone()));
    });
    Some(mask)
}

fn holes(alpha: &[f32], w: usize) -> Vec<(usize, usize)> {
    alpha
        .chunks_exact(w.max(1))
        .map(|row| {
            let (mut best, mut at) = ((0, 0), None);
            for (i, a) in row.iter().enumerate() {
                if a.is_nan() {
                    let s = *at.get_or_insert(i);
                    if i + 1 - s > best.1 - best.0 {
                        best = (s, i + 1);
                    }
                } else {
                    at = None;
                }
            }
            best
        })
        .collect()
}

/// Darkens `layer` by the mask: `p.rgb *= 1 - a`, `p.a = a + p.a * (1 - a)`.
fn apply(mask: &Mask, layer: &mut [[f32; 4]], width: usize) {
    let w = mask.x1 - mask.x0;
    for (yi, py) in (mask.y0..mask.y1).enumerate() {
        let row = &mask.alpha[yi * w..(yi + 1) * w];
        let out = &mut layer[py * width + mask.x0..py * width + mask.x1];
        let (h0, h1) = mask.hole[yi];
        let (left, rest) = out.split_at_mut(h0);
        let right = &mut rest[h1 - h0..];
        darken(&row[..h0], left);
        darken(&row[h1..], right);
    }
}

/// `p.rgb *= 1 - a`, `p.a = a + p.a * (1 - a)` where `a` is not `NaN`.
fn darken(alpha: &[f32], out: &mut [[f32; 4]]) {
    for (&a, p) in alpha.iter().zip(out) {
        let q = 1.0 - a;
        let blended = [p[0] * q, p[1] * q, p[2] * q, a + p[3] * q];
        *p = if a.is_nan() { *p } else { blended };
    }
}

/// How much of a 1D span `[a, b]` a Gaussian of `sigma` at `t` covers.
fn span(t: f32, a: f32, b: f32, sigma: f32) -> f32 {
    let k = std::f32::consts::FRAC_1_SQRT_2 / sigma;
    0.5 * (erf((b - t) * k) - erf((a - t) * k))
}

/// The kit's card shadow (GlassCard's SHADOW, two soft layers of CSS box-shadow): drawn around
/// the card only, as an outer box-shadow is, since the card's own glass lies over the inside.
pub(crate) fn card_shadow(
    body: [f32; 4],
    radius: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let height = layer.len() / width.max(1);
    let b = body.map(f32::to_bits);
    let key = [
        0,
        b[0],
        b[1],
        b[2],
        b[3],
        radius.to_bits(),
        scale.to_bits(),
        0,
        width as u32,
        height as u32,
    ];
    if let Some(mask) = kept_mask(key, || card_mask(body, radius, scale, width, height)) {
        apply(&mask, layer, width);
    }
}

fn card_mask(body: [f32; 4], radius: f32, scale: f32, width: usize, height: usize) -> Option<Mask> {
    const LAYERS: [(f32, f32, f32); 2] = [(16.5, 36.0, 0.08), (26.4, 55.9, 0.08)];
    let [x, y, w, h] = body;
    let reach = 3.0 * 55.9 / 2.0 + 26.4;
    let x0 = ((x - reach) * scale).floor().max(0.0) as usize;
    let y0 = ((y - reach) * scale).floor().max(0.0) as usize;
    let x1 = (((x + w + reach) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + h + reach) * scale).ceil().max(0.0) as usize).min(height);
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let r = radius.min(w / 2.0).min(h / 2.0);
    let xs: [Vec<f32>; 2] = std::array::from_fn(|l| {
        let sigma = LAYERS[l].1 / 2.0;
        (x0..x1)
            .map(|px| span((px as f32 + 0.5) / scale, x, x + w, sigma))
            .collect()
    });
    let ys: [Vec<f32>; 2] = std::array::from_fn(|l| {
        let (dy, blur, alpha) = LAYERS[l];
        let sigma = blur / 2.0;
        (y0..y1)
            .map(|py| alpha * span((py as f32 + 0.5) / scale, y + dy, y + dy + h, sigma))
            .collect()
    });
    let qxs: Vec<f32> = (x0..x1)
        .map(|px| ((px as f32 + 0.5) / scale - (x + w / 2.0)).abs() - (w / 2.0 - r))
        .collect();
    let mut alpha = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for (yi, py) in (y0..y1).enumerate() {
        let ly = (py as f32 + 0.5) / scale;
        let qy = (ly - (y + h / 2.0)).abs() - (h / 2.0 - r);
        let (y0v, y1v) = (ys[0][yi], ys[1][yi]);
        for (xi, &qx) in qxs.iter().enumerate() {
            let d = (corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
            let outside = (0.5 + d).clamp(0.0, 1.0);
            alpha.push(if outside <= 0.0 {
                f32::NAN
            } else {
                ((y0v * xs[0][xi] + y1v * xs[1][xi]) * outside).min(1.0)
            });
        }
    }
    let hole = holes(&alpha, x1 - x0);
    Some(Mask {
        x0,
        y0,
        x1,
        y1,
        alpha,
        hole,
    })
}

/// The kit's popup card shadow (`glass-popup.tsx` `[data-glass-card-shadow]`): precomputed 1D
/// Gaussian tables per row/column. A popup that is still moving or fading is drawn straight
/// away; one that stayed the same since the frame before gets a kept mask.
pub(crate) fn popup_shadow(
    body: [f32; 4],
    radius: f32,
    opacity: f32,
    dark: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    thread_local! {
        static LAST_MISS: std::cell::Cell<Option<Key>> = const { std::cell::Cell::new(None) };
    }
    if opacity <= 0.001 {
        return;
    }
    let height = layer.len() / width.max(1);
    let b = body.map(f32::to_bits);
    let key = [
        1 + u32::from(dark > 0.5),
        b[0],
        b[1],
        b[2],
        b[3],
        radius.to_bits(),
        scale.to_bits(),
        opacity.to_bits(),
        width as u32,
        height as u32,
    ];
    let kept = MASKS.with(|m| {
        m.borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, m)| m.clone())
    });
    if let Some(mask) = kept {
        apply(&mask, layer, width);
        return;
    }
    let Some(geo) = PopupGeometry::new(body, radius, opacity, dark, scale, width, height) else {
        return;
    };
    if LAST_MISS.with(|l| l.replace(Some(key))) == Some(key) {
        let mask = kept_mask(key, || Some(geo.mask())).expect("made");
        apply(&mask, layer, width);
    } else {
        geo.paint(layer, width);
    }
}

struct PopupGeometry {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    xs: [Vec<f32>; 2],
    ys: [Vec<f32>; 2],
    qxs: Vec<f32>,
    /// Where `qxs` is least: it never rises before and never falls after.
    mid: usize,
    r: f32,
    cy: f32,
    inner_y: f32,
    scale: f32,
}

impl PopupGeometry {
    fn new(
        body: [f32; 4],
        radius: f32,
        opacity: f32,
        dark: f32,
        scale: f32,
        width: usize,
        height: usize,
    ) -> Option<PopupGeometry> {
        let layers: [(f32, f32, f32); 2] = agentwm_gfx::theme::Tokens::for_dark(dark)
            .shadow
            .layers
            .map(|(blur, spread, a)| (blur, spread, a * opacity));
        let [x, y, w, h] = body;
        let reach = 3.0 * 55.0 / 2.0 + 22.0;
        let x0 = ((x - reach) * scale).floor().max(0.0) as usize;
        let y0 = ((y - reach) * scale).floor().max(0.0) as usize;
        let x1 = (((x + w + reach) * scale).ceil().max(0.0) as usize).min(width);
        let y1 = (((y + h + reach) * scale).ceil().max(0.0) as usize).min(height);
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let r = radius.min(w / 2.0).min(h / 2.0);
        // A layer with no alpha adds `0.0` per pixel, as zeros in its tables do.
        let xs: [Vec<f32>; 2] = std::array::from_fn(|l| {
            if layers[l].2 <= 0.0 {
                return vec![0.0; x1 - x0];
            }
            let sigma = layers[l].1 / 2.0;
            (x0..x1)
                .map(|px| span((px as f32 + 0.5) / scale, x, x + w, sigma))
                .collect()
        });
        let ys: [Vec<f32>; 2] = std::array::from_fn(|l| {
            let (dy, blur, alpha) = layers[l];
            if alpha <= 0.0 {
                return vec![0.0; y1 - y0];
            }
            let sigma = blur / 2.0;
            (y0..y1)
                .map(|py| alpha * span((py as f32 + 0.5) / scale, y + dy, y + dy + h, sigma))
                .collect()
        });
        let half_w = w / 2.0;
        let half_h = h / 2.0;
        let cx = x + half_w;
        let inner_x = half_w - r;
        let qxs: Vec<f32> = (x0..x1)
            .map(|px| ((px as f32 + 0.5) / scale - cx).abs() - inner_x)
            .collect();
        let mid = qxs
            .iter()
            .enumerate()
            .fold(0, |m, (i, q)| if *q < qxs[m] { i } else { m });
        Some(PopupGeometry {
            x0,
            y0,
            x1,
            y1,
            xs,
            ys,
            qxs,
            mid,
            r,
            cy: y + half_h,
            inner_y: half_h - r,
            scale,
        })
    }

    /// The alpha of every pixel of row `yi` into `out`, `NaN` where nothing is drawn. Returns
    /// the columns `i0..i1` left all `NaN` (empty when there are none).
    ///
    /// Where `qx <= min(qy, 0)` the per-pixel formula always takes its flat branch with
    /// `max(qx, qy) == qy`, so the edge coverage is the same for the whole run of columns and is
    /// worked out once; elsewhere every pixel goes through the whole formula.
    #[inline(always)]
    fn row(&self, yi: usize, out: &mut [f32]) -> (usize, usize) {
        let ly = ((self.y0 + yi) as f32 + 0.5) / self.scale;
        let qy = (ly - self.cy).abs() - self.inner_y;
        let (y0v, y1v) = (self.ys[0][yi], self.ys[1][yi]);
        let (r, scale) = (self.r, self.scale);
        let (i0, i1) = crate::paint::inner_run(&self.qxs, self.mid, qy);
        let full = |range: std::ops::Range<usize>, out: &mut [f32]| {
            for (o, ((&qx, &a0), &a1)) in out[range.clone()].iter_mut().zip(
                self.qxs[range.clone()]
                    .iter()
                    .zip(&self.xs[0][range.clone()])
                    .zip(&self.xs[1][range]),
            ) {
                let corner = (qx * qx + qy * qy).sqrt() - r;
                let flat = qx.max(qy) - r;
                let d = if qx > 0.0 && qy > 0.0 { corner } else { flat } * scale;
                let outside = (0.5 + d).clamp(0.0, 1.0);
                let raw = y0v * a0 + y1v * a1;
                let a = (raw * outside).min(1.0);
                *o = if outside > 0.0 && a > 0.0 {
                    a
                } else {
                    f32::NAN
                };
            }
        };
        full(0..i0, out);
        full(i1..out.len(), out);
        let outside = (0.5 + (qy - r) * scale).clamp(0.0, 1.0);
        if outside <= 0.0 {
            out[i0..i1].fill(f32::NAN);
            return (i0, i1);
        }
        for (o, (&a0, &a1)) in out[i0..i1]
            .iter_mut()
            .zip(self.xs[0][i0..i1].iter().zip(&self.xs[1][i0..i1]))
        {
            let a = ((y0v * a0 + y1v * a1) * outside).min(1.0);
            *o = if a > 0.0 { a } else { f32::NAN };
        }
        (i0, i0)
    }

    fn mask(&self) -> Mask {
        let w = self.x1 - self.x0;
        let mut alpha = vec![0.0; w * (self.y1 - self.y0)];
        for yi in 0..self.y1 - self.y0 {
            let out = &mut alpha[yi * w..(yi + 1) * w];
            self.row(yi, out);
        }
        let hole = holes(&alpha, w);
        Mask {
            x0: self.x0,
            y0: self.y0,
            x1: self.x1,
            y1: self.y1,
            alpha,
            hole,
        }
    }

    fn paint(&self, layer: &mut [[f32; 4]], width: usize) {
        let rows = &mut layer[self.y0 * width..self.y1 * width];
        crate::par::rows(rows, width, 48, |first, band| {
            let mut alpha = vec![0.0; self.x1 - self.x0];
            for (i, line) in band.chunks_exact_mut(width).enumerate() {
                let (h0, h1) = self.row(first + i, &mut alpha);
                let out = &mut line[self.x0..self.x1];
                let (left, rest) = out.split_at_mut(h0);
                darken(&alpha[..h0], left);
                darken(&alpha[h1..], &mut rest[h1 - h0..]);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::{bits, noise};
    use crate::paint_ref;

    const BODIES: [[f32; 4]; 6] = [
        [40.0, 30.0, 200.0, 120.0],
        [-30.5, 12.25, 90.0, 300.0],
        [120.3, 140.7, 33.0, 21.0],
        [0.0, 0.0, 400.0, 260.0],
        [300.0, 200.0, 180.0, 90.0],
        [10.0, 250.0, 4.0, 4.0],
    ];

    #[test]
    fn card_shadow_matches_the_per_pixel_formula() {
        let (w, h) = (420, 330);
        for (i, body) in BODIES.iter().enumerate() {
            for scale in [1.0, 1.5, 2.0] {
                for radius in [0.0, 12.0, 28.0, 500.0] {
                    let (lw, lh) = ((w as f32 * scale) as usize, (h as f32 * scale) as usize);
                    let mut a = noise(lw * lh, i as u32 + 7);
                    let mut b = a.clone();
                    // Twice: the second call uses the kept mask.
                    for _ in 0..2 {
                        paint_ref::card_shadow(*body, radius, scale, &mut a, lw);
                        super::card_shadow(*body, radius, scale, &mut b, lw);
                        assert!(bits(&a) == bits(&b), "{body:?} {scale} {radius}");
                    }
                }
            }
        }
    }

    #[test]
    fn popup_shadow_matches_the_per_pixel_formula() {
        let (w, h) = (420, 330);
        for (i, body) in BODIES.iter().enumerate() {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                for (radius, opacity, dark) in [
                    (14.0, 1.0, 0.0),
                    (14.0, 0.37, 1.0),
                    (0.0, 0.8, 0.0),
                    (60.0, 0.002, 0.0),
                    (7.3, 0.61, 0.0),
                    (500.0, 0.9, 1.0),
                ] {
                    let (lw, lh) = ((w as f32 * scale) as usize, (h as f32 * scale) as usize);
                    let mut a = noise(lw * lh, i as u32 + 3);
                    let mut b = a.clone();
                    // Drawn straight away, then made into a mask, then from the kept mask.
                    for _ in 0..3 {
                        paint_ref::popup_shadow(*body, radius, opacity, dark, scale, &mut a, lw);
                        super::popup_shadow(*body, radius, opacity, dark, scale, &mut b, lw);
                        assert!(bits(&a) == bits(&b), "{body:?} {scale} {radius} {opacity}");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod fill_tests {
    use super::tests_support::{bits, noise};
    use crate::{paint, paint_ref};

    const RECTS: [[f32; 4]; 8] = [
        [40.0, 30.0, 200.0, 120.0],
        [-30.5, 12.25, 90.0, 300.0],
        [120.3, 140.7, 33.0, 21.0],
        [0.0, 0.0, 400.0, 260.0],
        [300.0, 200.0, 180.0, 90.0],
        [10.5, 250.25, 300.0, 44.0],
        [500.0, 400.0, 50.0, 30.0],
        [60.0, 60.0, 0.6, 3.0],
    ];

    #[test]
    fn fills_and_clears_match_the_per_pixel_formula() {
        let (w, h) = (420, 330);
        // The rectangles on four threads.
        let check = |part: usize| {
            for (i, rect) in RECTS.iter().enumerate().filter(|(i, _)| i % 4 == part) {
                for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
                    let (lw, lh) = ((w as f32 * scale) as usize, (h as f32 * scale) as usize);
                    let noise = noise(lw * lh, i as u32 + 11);
                    for radius in [0.0, 9.5, 40.0, 500.0] {
                        for alpha in [1.0, 0.43] {
                            let start = noise.clone();
                            let colour = [0.2, 0.5, 0.9];
                            let (mut a, mut b) = (start.clone(), start.clone());
                            paint_ref::fill_alpha(*rect, radius, colour, alpha, scale, &mut a, lw);
                            paint::fill_alpha(*rect, radius, colour, alpha, scale, &mut b, lw);
                            assert!(bits(&a) == bits(&b), "fill {rect:?} {scale} {radius}");
                            let (mut a, mut b) = (start.clone(), start.clone());
                            paint_ref::clear_rounded_rect(*rect, radius, alpha, scale, &mut a, lw);
                            paint::clear_rounded_rect(*rect, radius, alpha, scale, &mut b, lw);
                            assert!(bits(&a) == bits(&b), "clear {rect:?} {scale} {radius}");
                            let (mut a, mut b) = (start.clone(), start.clone());
                            let (base_a, rgb_p) = (0.08 * alpha, 0.031 * alpha);
                            paint_ref::flat_bed(*rect, base_a, rgb_p, scale, &mut a, lw);
                            crate::widgets::slide_to_confirm::flat_bed(
                                *rect, base_a, rgb_p, scale, &mut b, lw,
                            );
                            assert!(bits(&a) == bits(&b), "bed {rect:?} {scale}");
                            let (mut a, mut b) = (start.clone(), start);
                            let canvas = [400.0, 300.0];
                            paint_ref::fill_backdrop_outside(
                                canvas, *rect, radius, alpha, scale, &mut a, lw,
                            );
                            paint::fill_backdrop_outside(
                                canvas, *rect, radius, alpha, scale, &mut b, lw,
                            );
                            assert!(bits(&a) == bits(&b), "backdrop {rect:?} {scale} {radius}");
                        }
                    }
                }
            }
        };
        std::thread::scope(|s| {
            for part in 0..4 {
                s.spawn(move || check(part));
            }
        });
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    pub(crate) fn noise(n: usize, seed: u32) -> Vec<[f32; 4]> {
        let mut s = seed.wrapping_mul(2_654_435_761).max(1);
        (0..n)
            .map(|_| {
                std::array::from_fn(|_| {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    if s % 3 == 0 {
                        0.0
                    } else {
                        (s % 1000) as f32 / 999.0
                    }
                })
            })
            .collect()
    }

    pub(crate) fn bits(l: &[[f32; 4]]) -> Vec<[u32; 4]> {
        l.iter().map(|p| p.map(f32::to_bits)).collect()
    }
}

#[cfg(test)]
mod blit_tests {
    use super::tests_support::{bits, noise};
    use crate::{paint, paint_ref};

    #[test]
    fn blits_match_the_per_pixel_formula() {
        let (sw, sh) = (61, 27);
        let mut src = noise(sw * sh, 5);
        // Leave most of the source empty, as text on a clear picture is.
        for (i, p) in src.iter_mut().enumerate() {
            let (x, y) = (i % sw, i / sw);
            if !(10..40).contains(&x) || !(6..20).contains(&y) || (x + y) % 3 == 0 {
                *p = [0.0; 4];
            }
        }
        let width = 200;
        for scale in [1.0f32, 1.5, 2.0] {
            let body = [40.0, 30.0, sw as f32 / scale - 4.0, sh as f32 / scale - 4.0];
            for offset in [[0.0, 0.0], [3.3, -7.1], [-20.0, 12.5]] {
                for stretch in [[1.0, 1.0], [0.8, 0.35], [1.3, 1.1]] {
                    for clip in [
                        None,
                        Some(([45.0, 33.0, 20.0, 9.0], 0.0)),
                        Some(([30.0, 25.0, 50.0, 30.0], 6.0)),
                    ] {
                        for opacity in [1.0, 0.6] {
                            let start = noise(width * 120, 9);
                            let (mut a, mut b) = (start.clone(), start);
                            paint_ref::blit_transformed_clipped(
                                &src, sw, sh, 2.0, body, offset, stretch, opacity, clip, scale,
                                &mut a, width,
                            );
                            paint::blit_transformed_clipped(
                                &src, sw, sh, 2.0, body, offset, stretch, opacity, clip, scale,
                                &mut b, width,
                            );
                            assert!(
                                bits(&a) == bits(&b),
                                "{scale} {offset:?} {stretch:?} {clip:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
