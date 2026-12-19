//! The paint paths as they were before they were made faster, kept as the reference the faster
//! ones must match bit for bit.

use crate::Rgb;
use crate::paint::{corner_len, erf};

#[allow(clippy::too_many_arguments)]
pub(crate) fn clear_rounded_rect(
    rect: [f32; 4],
    radius: f32,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 || width == 0 || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return;
    }
    let height = layer.len() / width;
    let x0 = ((rect[0] * scale).floor() as i64).max(0) as usize;
    let y0 = ((rect[1] * scale).floor() as i64).max(0) as usize;
    let x1 = (((rect[0] + rect[2]) * scale).ceil() as i64)
        .min(width as i64)
        .max(0) as usize;
    let y1 = (((rect[1] + rect[3]) * scale).ceil() as i64)
        .min(height as i64)
        .max(0) as usize;
    let hx = (rect[2] * scale) * 0.5;
    let hy = (rect[3] * scale) * 0.5;
    let cx = (rect[0] * scale) + hx;
    let cy = (rect[1] * scale) + hy;
    let r = (radius * scale).min(hx).min(hy).max(0.0);
    for py in y0..y1 {
        let dy = ((py as f32 + 0.5) - cy).abs() - (hy - r);
        for px in x0..x1 {
            let dx = ((px as f32 + 0.5) - cx).abs() - (hx - r);
            let sd = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            let inside = (0.5 - sd).clamp(0.0, 1.0);
            let cov = a * inside;
            if cov <= 0.0 {
                continue;
            }
            let keep = 1.0 - cov;
            let p = &mut layer[py * width + px];
            p[0] *= keep;
            p[1] *= keep;
            p[2] *= keep;
            p[3] *= keep;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_backdrop_outside(
    canvas: [f32; 2],
    hole: [f32; 4],
    hole_radius: f32,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 || width == 0 {
        return;
    }
    let height = layer.len() / width;
    let x1 = ((canvas[0] * scale).ceil() as usize).min(width);
    let y1 = ((canvas[1] * scale).ceil() as usize).min(height);
    let hx = (hole[2] * scale) * 0.5;
    let hy = (hole[3] * scale) * 0.5;
    let cx = (hole[0] * scale) + hx;
    let cy = (hole[1] * scale) + hy;
    let r = (hole_radius * scale).min(hx).min(hy).max(0.0);
    for py in 0..y1 {
        let dy = ((py as f32 + 0.5) - cy).abs() - (hy - r);
        for px in 0..x1 {
            let dx = ((px as f32 + 0.5) - cx).abs() - (hx - r);
            let sd = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            let outside = (sd + 0.5).clamp(0.0, 1.0);
            let cov = a * outside;
            if cov <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let inv = 1.0 - cov;
            p[0] *= inv;
            p[1] *= inv;
            p[2] *= inv;
            p[3] = cov + p[3] * inv;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_alpha(
    rect: [f32; 4],
    radius: f32,
    colour: Rgb,
    opacity: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    if opacity <= 0.0 {
        return;
    }
    let [x, y, w, h] = rect;
    let r = radius.min(w / 2.0).min(h / 2.0);
    let height = layer.len() / width.max(1);
    let (x0, y0) = (
        (x * scale).floor().max(0.0) as usize,
        (y * scale).floor().max(0.0) as usize,
    );
    let x1 = (((x + w) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + h) * scale).ceil().max(0.0) as usize).min(height);
    for py in y0..y1 {
        for px in x0..x1 {
            let (lx, ly) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
            let qx = (lx - (x + w / 2.0)).abs() - (w / 2.0 - r);
            let qy = (ly - (y + h / 2.0)).abs() - (h / 2.0 - r);
            let d = (corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
            let a = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if a <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            for c in 0..3 {
                p[c] = colour[c] * a + p[c] * (1.0 - a);
            }
            p[3] = a + p[3] * (1.0 - a);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn popup_shadow(
    body: [f32; 4],
    radius: f32,
    opacity: f32,
    dark: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    if opacity <= 0.001 {
        return;
    }
    let layers: [(f32, f32, f32); 2] = if dark > 0.5 {
        [(22.0, 55.0, 0.34 * opacity), (0.0, 1.0, 0.0)]
    } else {
        [(20.0, 48.0, 0.105 * opacity), (3.0, 10.0, 0.045 * opacity)]
    };
    let [x, y, w, h] = body;
    let height = layer.len() / width.max(1);
    let reach = 3.0 * 55.0 / 2.0 + 22.0;
    let x0 = ((x - reach) * scale).floor().max(0.0) as usize;
    let y0 = ((y - reach) * scale).floor().max(0.0) as usize;
    let x1 = (((x + w + reach) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + h + reach) * scale).ceil().max(0.0) as usize).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let r = radius.min(w / 2.0).min(h / 2.0);
    let span = |t: f32, a: f32, b: f32, sigma: f32| {
        let k = std::f32::consts::FRAC_1_SQRT_2 / sigma;
        0.5 * (erf((b - t) * k) - erf((a - t) * k))
    };
    let xs: [Vec<f32>; 2] = std::array::from_fn(|l| {
        if layers[l].2 <= 0.0 {
            return Vec::new();
        }
        let sigma = layers[l].1 / 2.0;
        (x0..x1)
            .map(|px| span((px as f32 + 0.5) / scale, x, x + w, sigma))
            .collect()
    });
    let ys: [Vec<f32>; 2] = std::array::from_fn(|l| {
        let (dy, blur, alpha) = layers[l];
        if alpha <= 0.0 {
            return Vec::new();
        }
        let sigma = blur / 2.0;
        (y0..y1)
            .map(|py| alpha * span((py as f32 + 0.5) / scale, y + dy, y + dy + h, sigma))
            .collect()
    });
    let has1 = !xs[1].is_empty();
    let half_w = w / 2.0;
    let half_h = h / 2.0;
    let cx = x + half_w;
    let cy = y + half_h;
    let inner_x = half_w - r;
    let inner_y = half_h - r;
    for (yi, py) in (y0..y1).enumerate() {
        let ly = (py as f32 + 0.5) / scale;
        let qy = (ly - cy).abs() - inner_y;
        let y0v = ys[0][yi];
        let y1v = if has1 { ys[1][yi] } else { 0.0 };
        for (xi, px) in (x0..x1).enumerate() {
            let lx = (px as f32 + 0.5) / scale;
            let qx = (lx - cx).abs() - inner_x;
            let d = if qx > 0.0 && qy > 0.0 {
                (qx * qx + qy * qy).sqrt() - r
            } else {
                qx.max(qy) - r
            } * scale;
            let outside = (0.5 + d).clamp(0.0, 1.0);
            if outside <= 0.0 {
                continue;
            }
            let raw = y0v * xs[0][xi] + if has1 { y1v * xs[1][xi] } else { 0.0 };
            let a = (raw * outside).min(1.0);
            if a <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            for c in p.iter_mut().take(3) {
                *c *= 1.0 - a;
            }
            p[3] = a + p[3] * (1.0 - a);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn card_shadow(
    body: [f32; 4],
    radius: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    const LAYERS: [(f32, f32, f32); 2] = [(16.5, 36.0, 0.08), (26.4, 55.9, 0.08)];
    let [x, y, w, h] = body;
    let height = layer.len() / width.max(1);
    let reach = 3.0 * 55.9 / 2.0 + 26.4;
    let x0 = ((x - reach) * scale).floor().max(0.0) as usize;
    let y0 = ((y - reach) * scale).floor().max(0.0) as usize;
    let x1 = (((x + w + reach) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + h + reach) * scale).ceil().max(0.0) as usize).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let r = radius.min(w / 2.0).min(h / 2.0);
    // How much of a 1D span [a, b] a Gaussian of `sigma` at `t` covers (precomputed per row/col).
    let span = |t: f32, a: f32, b: f32, sigma: f32| {
        let k = std::f32::consts::FRAC_1_SQRT_2 / sigma;
        0.5 * (erf((b - t) * k) - erf((a - t) * k))
    };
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
    for (yi, py) in (y0..y1).enumerate() {
        let ly = (py as f32 + 0.5) / scale;
        let qy = (ly - (y + h / 2.0)).abs() - (h / 2.0 - r);
        let y0v = ys[0][yi];
        let y1v = ys[1][yi];
        for (xi, px) in (x0..x1).enumerate() {
            let lx = (px as f32 + 0.5) / scale;
            let qx = (lx - (x + w / 2.0)).abs() - (w / 2.0 - r);
            let d = (corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
            let outside = (0.5 + d).clamp(0.0, 1.0);
            if outside <= 0.0 {
                continue;
            }
            let a = ((y0v * xs[0][xi] + y1v * xs[1][xi]) * outside).min(1.0);
            let p = &mut layer[py * width + px];
            for c in p.iter_mut().take(3) {
                *c *= 1.0 - a;
            }
            p[3] = a + p[3] * (1.0 - a);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_transformed_clipped(
    src: &[[f32; 4]],
    sw: usize,
    sh: usize,
    pad: f32,
    body: [f32; 4],
    offset: [f32; 2],
    stretch: [f32; 2],
    opacity: f32,
    clip: Option<([f32; 4], f32)>,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 || stretch[0] < 0.01 || stretch[1] < 0.01 {
        return;
    }
    let height = layer.len() / width.max(1);
    let [bx, by, bw, bh] = body;
    let (cx, cy) = (bx + bw / 2.0, by + bh / 2.0);
    let (sx, sy) = (stretch[0].max(0.01), stretch[1].max(0.01));
    let half_w = (bw / 2.0 + pad) * sx;
    let half_h = (bh / 2.0 + pad) * sy;
    let mut x0 = ((cx + offset[0] - half_w) * scale).floor().max(0.0) as usize;
    let mut y0 = ((cy + offset[1] - half_h) * scale).floor().max(0.0) as usize;
    let mut x1 = (((cx + offset[0] + half_w) * scale).ceil().max(0.0) as usize).min(width);
    let mut y1 = (((cy + offset[1] + half_h) * scale).ceil().max(0.0) as usize).min(height);
    if let Some(([rx, ry, rw, rh], _)) = clip {
        x0 = x0.max((rx * scale).floor().max(0.0) as usize);
        y0 = y0.max((ry * scale).floor().max(0.0) as usize);
        x1 = x1.min((((rx + rw) * scale).ceil().max(0.0) as usize).min(width));
        y1 = y1.min((((ry + rh) * scale).ceil().max(0.0) as usize).min(height));
    }
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let origin_x = bx - pad;
    let origin_y = by - pad;
    let sample = |ix: i32, iy: i32| -> [f32; 4] {
        if ix < 0 || iy < 0 || ix >= sw as i32 || iy >= sh as i32 {
            return [0.0; 4];
        }
        src[iy as usize * sw + ix as usize]
    };
    let clip_info = clip.map(|([rx, ry, rw, rh], rad)| {
        let r = rad.min(rw / 2.0).min(rh / 2.0);
        (rx + rw / 2.0, ry + rh / 2.0, rw / 2.0 - r, rh / 2.0 - r, r)
    });
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        let src_ly = cy + (ly - cy - offset[1]) / sy;
        let fy = (src_ly - origin_y) * scale - 0.5;
        let iy = fy.floor() as i32;
        let ty = fy - iy as f32;
        if iy < -1 || iy >= sh as i32 {
            continue;
        }
        let qy_clip = clip_info.map(|(_, ccy, _, in_y, _)| (ly - ccy).abs() - in_y);
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let cover = if let (Some((ccx, _, in_x, _, r)), Some(qy)) = (clip_info, qy_clip) {
                let qx = (lx - ccx).abs() - in_x;
                let d = if qx > 0.0 && qy > 0.0 {
                    (qx * qx + qy * qy).sqrt() - r
                } else {
                    qx.max(qy) - r
                } * scale;
                let c = (0.5 - d).clamp(0.0, 1.0) * opacity;
                if c <= 0.0 {
                    continue;
                }
                c
            } else {
                opacity
            };
            let src_lx = cx + (lx - cx - offset[0]) / sx;
            let fx = (src_lx - origin_x) * scale - 0.5;
            let ix = fx.floor() as i32;
            let tx = fx - ix as f32;
            if ix < -1 || ix >= sw as i32 {
                continue;
            }
            let c00 = sample(ix, iy);
            let c10 = sample(ix + 1, iy);
            let c01 = sample(ix, iy + 1);
            let c11 = sample(ix + 1, iy + 1);
            let mut s = [0.0f32; 4];
            let w00 = (1.0 - tx) * (1.0 - ty);
            let w10 = tx * (1.0 - ty);
            let w01 = (1.0 - tx) * ty;
            let w11 = tx * ty;
            for c in 0..4 {
                s[c] = (c00[c] * w00 + c10[c] * w10 + c01[c] * w01 + c11[c] * w11) * cover;
            }
            if s[3] <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let inv = 1.0 - s[3];
            for c in 0..4 {
                p[c] = s[c] + p[c] * inv;
            }
        }
    }
}

/// `slide_to_confirm::flat_bed` before it worked out a row's inner run once.
pub(crate) fn flat_bed(
    track: [f32; 4],
    base_a: f32,
    rgb_p: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [track_left, ry, track_width, h] = track;
    let height = layer.len() / width.max(1);
    let r = (h / 2.0).min(track_width / 2.0);
    let x0 = (track_left * scale).floor().max(0.0) as usize;
    let y0 = (ry * scale).floor().max(0.0) as usize;
    let x1 = (((track_left + track_width) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((ry + h) * scale).ceil().max(0.0) as usize).min(height);
    let cx = track_left + track_width / 2.0;
    let cy = ry + h / 2.0;
    let in_x = track_width / 2.0 - r;
    let in_y = h / 2.0 - r;
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        let qy = (ly - cy).abs() - in_y;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let qx = (lx - cx).abs() - in_x;
            let d = (crate::paint::corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r)
                * scale;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let a = base_a * cov;
            let inv = 1.0 - a;
            for ch in p.iter_mut().take(3) {
                *ch = rgb_p * cov + *ch * inv;
            }
            p[3] = a + p[3] * inv;
        }
    }
}
