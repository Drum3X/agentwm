//! `GlassCounter`'s drums on the page: the `.t-reel` layout (columns as wide as a `0`, 1.2em
//! tall, digits centred in them) and each digit drawn with its CSS transform, blur and opacity,
//! ported from `src/components/liquid-glass/glass-counter.tsx` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT. The motion is
//! `agentwm_gfx::liquid::counter`.

use std::collections::HashMap;

use agentwm_gfx::liquid::counter::{Counter, Glyph, format_en_us, reel};
use agentwm_text::{Fonts, Run, Style};

use crate::{Colour, Node, Rgb};

/// Blurs are drawn from copies blurred in steps of this many logical px, blended between.
const BLUR_STEP: f32 = 0.25;

/// The kit's `GlassCounter` showing `value` (formatted as `Intl.NumberFormat('en-US')`) in
/// `style`; with `follow` the drums turn the way the value went.
pub fn counter(id: u32, value: f64, follow: bool, style: Style, colour: Colour) -> Node {
    Node::Counter {
        id,
        value,
        follow,
        style,
        colour,
    }
}

/// Where each character of `text` goes: (x from the left, width) and the run drawn there.
pub(crate) fn columns(fonts: &mut Fonts, text: &str, style: &Style) -> Vec<(f32, f32, Run)> {
    let zero = fonts.shape("0", style);
    let mut x = 0.0;
    text.chars()
        .map(|ch| {
            let run = fonts.shape(&ch.to_string(), style);
            let w = if ch.is_ascii_digit() {
                zero.width
            } else {
                run.width
            };
            let at = (x, w, run);
            x += w;
            at
        })
        .collect()
}

pub(crate) fn measure(fonts: &mut Fonts, value: f64, style: &Style) -> [f32; 2] {
    let w = columns(fonts, &format_en_us(value), style)
        .iter()
        .map(|c| c.1)
        .sum();
    [w, cell_height(style)]
}

pub(crate) fn cell_height(style: &Style) -> f32 {
    reel::CELL as f32 * style.size
}

/// How far down a column its digits' baseline lies.
pub(crate) fn baseline(fonts: &mut Fonts, style: &Style) -> f32 {
    let zero = fonts.shape("0", style);
    (cell_height(style) - zero.height()) / 2.0 + zero.ascent
}

struct Mask {
    w: usize,
    h: usize,
    a: Vec<f32>,
}

pub(crate) struct CounterState {
    pub counter: Counter,
    style: Style,
    /// Blurred digits by (scale bits, digit, blur step).
    masks: HashMap<(u32, u8, u32), Mask>,
}

impl CounterState {
    pub fn new(value: f64, style: &Style) -> CounterState {
        CounterState {
            counter: Counter::new(&format_en_us(value), value, style.size as f64),
            style: style.clone(),
            masks: HashMap::new(),
        }
    }

    pub fn sync(&mut self, value: f64, follow: bool, style: &Style, now: f64) -> bool {
        if *style != self.style {
            *self = CounterState::new(value, style);
            return false;
        }
        self.counter.set(&format_en_us(value), value, follow, now)
    }

    fn pad(&self) -> f32 {
        let most = agentwm_gfx::liquid::counter::side_blur(self.style.size as f64) as f32;
        (3.0 * most).ceil() + 2.0
    }

    fn levels(&self) -> u32 {
        let most = agentwm_gfx::liquid::counter::side_blur(self.style.size as f64) as f32;
        (most / BLUR_STEP).ceil() as u32 + 1
    }

    /// Digit `digit` at blur step `step` for `scale`, made the first time it is drawn.
    fn ensure_mask(&mut self, fonts: &mut Fonts, digit: u8, step: u32, col_w: f32, scale: f32) {
        if self.masks.contains_key(&(scale.to_bits(), digit, step)) {
            return;
        }
        if step > 0 {
            self.ensure_mask(fonts, digit, 0, col_w, scale);
            let sharp = &self.masks[&(scale.to_bits(), digit, 0)];
            let (w, h) = (sharp.w, sharp.h);
            let mut a = sharp.a.clone();
            blur(&mut a, w, h, step as f32 * BLUR_STEP * scale);
            self.masks
                .insert((scale.to_bits(), digit, step), Mask { w, h, a });
            return;
        }
        let pad = self.pad();
        let cell_h = cell_height(&self.style);
        let w = ((col_w + 2.0 * pad) * scale).ceil() as usize;
        let h = ((cell_h + 2.0 * pad) * scale).ceil() as usize;
        let run = fonts.shape(&digit.to_string(), &self.style);
        let mut layer = vec![[0.0f32; 4]; w * h];
        fonts.paint(
            &run,
            pad + (col_w - run.width) / 2.0,
            pad + (cell_h - run.height()) / 2.0 + run.ascent,
            scale,
            [1.0; 3],
            1.0,
            &mut layer,
            w,
        );
        let a = layer.iter().map(|p| p[3]).collect();
        self.masks
            .insert((scale.to_bits(), digit, 0), Mask { w, h, a });
    }

    /// Draws the number with its top left at `at` in `colour`.
    pub fn paint(
        &mut self,
        fonts: &mut Fonts,
        at: [f32; 2],
        colour: Rgb,
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let style = self.style.clone();
        let text = self.counter.text().to_string();
        let cols = columns(fonts, &text, &style);
        let cell_h = cell_height(&style);
        let pad = self.pad();
        let glyphs = self.counter.glyphs().to_vec();
        for (glyph, (x, w, run)) in glyphs.iter().zip(cols) {
            let col_x = at[0] + x;
            match *glyph {
                Glyph::Sep(_) => fonts.paint(
                    &run,
                    col_x,
                    at[1] + (cell_h - run.height()) / 2.0 + run.ascent,
                    scale,
                    colour,
                    1.0,
                    layer,
                    width,
                ),
                Glyph::Digit(col) => {
                    let cells = *self.counter.cells(col);
                    let mut order: Vec<usize> =
                        (0..10).filter(|&d| cells[d].opacity > 0.0).collect();
                    order.sort_by_key(|&d| cells[d].z);
                    for d in order {
                        let cell = cells[d];
                        if cell.blur == 0.0 && cell.scale == 1.0 {
                            let run = fonts.shape(&d.to_string(), &style);
                            fonts.paint(
                                &run,
                                col_x + (w - run.width) / 2.0,
                                at[1] + cell.y as f32 + (cell_h - run.height()) / 2.0 + run.ascent,
                                scale,
                                colour,
                                cell.opacity as f32,
                                layer,
                                width,
                            );
                            continue;
                        }
                        let level = (cell.blur as f32 / BLUR_STEP).min(self.levels() as f32);
                        let lo = (level.floor() as u32).min(self.levels() - 1);
                        self.ensure_mask(fonts, d as u8, lo, w, scale);
                        self.ensure_mask(fonts, d as u8, lo + 1, w, scale);
                        let mix = level - lo as f32;
                        let key = |step| (scale.to_bits(), d as u8, step);
                        // Two blur steps blended as coverage, before it is composited.
                        blit(
                            [&self.masks[&key(lo)], &self.masks[&key(lo + 1)]],
                            mix,
                            [col_x - pad, at[1] - pad],
                            [col_x + w / 2.0, at[1] + cell_h / 2.0],
                            cell.y as f32,
                            cell.scale as f32,
                            colour,
                            cell.opacity as f32,
                            scale,
                            layer,
                            width,
                        );
                    }
                }
            }
        }
    }
}

/// `m[0]` and `m[1]` blended by `mix` (laid out from logical `origin`) under CSS `translateY(dy) scale(s)` about `centre`.
#[allow(clippy::too_many_arguments)]
fn blit(
    m: [&Mask; 2],
    mix: f32,
    origin: [f32; 2],
    centre: [f32; 2],
    dy: f32,
    s: f32,
    colour: Rgb,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    if alpha <= 0.0 || s < 0.01 || width == 0 {
        return;
    }
    let height = layer.len() / width;
    let (a0, a1) = (&m[0].a, &m[1].a);
    let m = m[0];
    let half = [
        (centre[0] - origin[0]) * s,
        (centre[1] - origin[1]) * s,
        (origin[0] + m.w as f32 / scale - centre[0]) * s,
        (origin[1] + m.h as f32 / scale - centre[1]) * s,
    ];
    let x0 = ((centre[0] - half[0]) * scale).floor().max(0.0) as usize;
    let y0 = ((centre[1] + dy - half[1]) * scale).floor().max(0.0) as usize;
    let x1 = (((centre[0] + half[2]) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((centre[1] + dy + half[3]) * scale).ceil().max(0.0) as usize).min(height);
    let sample = |ix: i32, iy: i32| -> f32 {
        if ix < 0 || iy < 0 || ix >= m.w as i32 || iy >= m.h as i32 {
            0.0
        } else {
            let i = iy as usize * m.w + ix as usize;
            a0[i] + (a1[i] - a0[i]) * mix
        }
    };
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        let fy = (centre[1] + (ly - centre[1] - dy) / s - origin[1]) * scale - 0.5;
        let iy = fy.floor() as i32;
        let ty = fy - iy as f32;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let fx = (centre[0] + (lx - centre[0]) / s - origin[0]) * scale - 0.5;
            let ix = fx.floor() as i32;
            let tx = fx - ix as f32;
            let v = (sample(ix, iy) * (1.0 - tx) + sample(ix + 1, iy) * tx) * (1.0 - ty)
                + (sample(ix, iy + 1) * (1.0 - tx) + sample(ix + 1, iy + 1) * tx) * ty;
            let a = (v * alpha).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            for i in 0..3 {
                p[i] = colour[i] * a + p[i] * (1.0 - a);
            }
            p[3] = a + p[3] * (1.0 - a);
        }
    }
}

/// CSS `blur()` of standard deviation `sigma` device px, as Filter Effects specifies it: for
/// sigma of 2 and more, three box blurs of size d (d + 1 for the middle one when d is even);
/// below, a true Gaussian.
fn blur(a: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma <= 0.05 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0.0f32; a.len()];
    if sigma < 2.0 {
        let r = (3.0 * sigma).ceil() as i32;
        let kernel: Vec<f32> = (-r..=r)
            .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
            .collect();
        let sum: f32 = kernel.iter().sum();
        let kernel: Vec<f32> = kernel.iter().map(|k| k / sum).collect();
        convolve(a, &mut tmp, w, h, &kernel, r, true);
        convolve(&tmp, a, w, h, &kernel, r, false);
        return;
    }
    let d = (sigma * 3.0 * (2.0 * std::f32::consts::PI).sqrt() / 4.0 + 0.5).floor() as usize;
    let boxes: [(usize, usize); 3] = if d % 2 == 1 {
        [(d, d / 2); 3]
    } else {
        // Two boxes of d, one off to each side of the pixel, then one of d + 1 centred.
        [(d, d / 2), (d, d / 2 - 1), (d + 1, d / 2)]
    };
    for horizontal in [true, false] {
        for &(size, left) in &boxes {
            box_pass(a, &mut tmp, w, h, size, left, horizontal);
            a.copy_from_slice(&tmp);
        }
    }
}

/// One box blur along a row (or a column): each output the mean of `size` inputs starting
/// `left` before it.
fn box_pass(
    src: &[f32],
    dst: &mut [f32],
    w: usize,
    h: usize,
    size: usize,
    left: usize,
    horizontal: bool,
) {
    let (lines, len, step, stride) = if horizontal {
        (h, w, 1, w)
    } else {
        (w, h, w, 1)
    };
    let inv = 1.0 / size as f32;
    for line in 0..lines {
        let base = line * stride;
        let at = |i: isize| -> f32 {
            if i < 0 || i >= len as isize {
                0.0
            } else {
                src[base + i as usize * step]
            }
        };
        let mut sum: f32 = (0..size as isize).map(|k| at(k - left as isize)).sum();
        for i in 0..len {
            dst[base + i * step] = sum * inv;
            let i = i as isize;
            sum += at(i + size as isize - left as isize) - at(i - left as isize);
        }
    }
}

fn convolve(
    src: &[f32],
    dst: &mut [f32],
    w: usize,
    h: usize,
    kernel: &[f32],
    r: i32,
    horizontal: bool,
) {
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (k, kv) in kernel.iter().enumerate() {
                let (sx, sy) = if horizontal {
                    (x as i32 + k as i32 - r, y as i32)
                } else {
                    (x as i32, y as i32 + k as i32 - r)
                };
                if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                    acc += src[sy as usize * w + sx as usize] * kv;
                }
            }
            dst[y * w + x] = acc;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The box approximation keeps what is blurred and spreads it as wide as the Gaussian.
    #[test]
    fn blur_keeps_coverage_and_spreads_like_a_gaussian() {
        for sigma in [1.0f32, 2.5, 8.16] {
            let (w, h) = (101, 101);
            let mut a = vec![0.0f32; w * h];
            a[50 * w + 50] = 1.0;
            blur(&mut a, w, h, sigma);
            let total: f32 = a.iter().sum();
            assert!((total - 1.0).abs() < 1e-3, "{sigma}: {total}");
            let var: f32 = (0..w)
                .map(|x| a[50 * w + x] * ((x as f32 - 50.0).powi(2)))
                .sum::<f32>()
                / (0..w).map(|x| a[50 * w + x]).sum::<f32>();
            assert!(
                (var.sqrt() - sigma).abs() < 0.12 * sigma,
                "{sigma}: {}",
                var.sqrt()
            );
        }
    }
}
