//! Shapes and pictures painted into a layer of premultiplied RGBA.

use super::*;

/// Attenuates underlying `layer` pixels inside a rounded rectangle by `alpha` (0..=1) so
/// hoisted overlays (Dialog, Toaster, Popups, expanded Search) never let base widgets on the
/// shared `wl_surface` bleed through their glass pane.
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
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let dxs: Vec<f32> = (x0..x1)
        .map(|px| ((px as f32 + 0.5) - cx).abs() - (hx - r))
        .collect();
    // `dxs` never rises before its least value and never falls after it.
    let mid = least(&dxs);
    crate::par::rows(
        &mut layer[y0 * width..y1 * width],
        width,
        64,
        |first, band| {
            for (i, line) in band.chunks_exact_mut(width).enumerate() {
                let py = y0 + first + i;
                let dy = ((py as f32 + 0.5) - cy).abs() - (hy - r);
                let row = &mut line[x0..x1];
                // Along `i0..i1` the distance is the same for every column (see `inner_run`).
                let (i0, i1) = inner_run(&dxs, mid, dy);
                let edge = |dx: f32, p: &mut [f32; 4]| {
                    let sd = corner_len(dx.max(0.0), dy.max(0.0)) + dx.max(dy).min(0.0) - r;
                    let inside = (0.5 - sd).clamp(0.0, 1.0);
                    let cov = a * inside;
                    if cov <= 0.0 {
                        return;
                    }
                    let keep = 1.0 - cov;
                    p[0] *= keep;
                    p[1] *= keep;
                    p[2] *= keep;
                    p[3] *= keep;
                };
                for (p, &dx) in row[..i0].iter_mut().zip(&dxs[..i0]) {
                    edge(dx, p);
                }
                for (p, &dx) in row[i1..].iter_mut().zip(&dxs[i1..]) {
                    edge(dx, p);
                }
                let sd = corner_len(0.0, dy.max(0.0)) + dy.min(0.0) - r;
                let cov = a * (0.5 - sd).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let keep = 1.0 - cov;
                    for p in &mut row[i0..i1] {
                        *p = p.map(|c| c * keep);
                    }
                }
            }
        },
    );
}

/// The first index of the least value of `xs` (0 when empty).
pub(crate) fn least(xs: &[f32]) -> usize {
    xs.iter()
        .enumerate()
        .fold(0, |m, (i, q)| if *q < xs[m] { i } else { m })
}

/// Paints a black dim backdrop of opacity `alpha` over `canvas`, leaving a clean rounded hole
/// where the dialog's live glass pane sits so the glass refracts undimmed.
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
    let far = |d: f32| d > 0.0 && (d - r) + 0.5 >= 1.0;
    let dxs: Vec<f32> = (0..x1)
        .map(|px| ((px as f32 + 0.5) - cx).abs() - (hx - r))
        .collect();
    crate::par::rows(&mut layer[..y1 * width], width, 64, |first, band| {
        for (i, line) in band.chunks_exact_mut(width).enumerate() {
            let py = first + i;
            let row = &mut line[..x1];
            let dy = ((py as f32 + 0.5) - cy).abs() - (hy - r);
            // Far enough from the hole along a row or column, `outside` is 1 (`hypot(a, b) >= b`).
            let row_full = far(dy);
            for (px, &dx) in dxs.iter().enumerate() {
                let outside = if row_full || far(dx) {
                    1.0
                } else {
                    let sd = corner_len(dx.max(0.0), dy.max(0.0)) + dx.max(dy).min(0.0) - r;
                    (sd + 0.5).clamp(0.0, 1.0)
                };
                let cov = a * outside;
                let p = &mut row[px];
                let inv = 1.0 - cov;
                let dimmed = [p[0] * inv, p[1] * inv, p[2] * inv, cov + p[3] * inv];
                if cov > 0.0 {
                    *p = dimmed;
                }
            }
        }
    });
}

/// Paints an anti-aliased chevron centred at `(cx, cy)` rotated by `angle` radians (0 = pointing down).
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_rotated_chevron(
    cx: f32,
    cy: f32,
    size: f32,
    angle: f32,
    colour: Rgb,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.0 || width == 0 {
        return;
    }
    let height = layer.len() / width;
    let (sin, cos) = angle.sin_cos();
    let rot = |x: f32, y: f32| -> [f32; 2] {
        [
            (cx + x * cos - y * sin) * scale,
            (cy + x * sin + y * cos) * scale,
        ]
    };
    let a = rot(-size, -size * 0.45);
    let b = rot(0.0, size * 0.55);
    let c = rot(size, -size * 0.45);
    let half_w = 0.85 * scale;
    let pad = (size * scale + half_w + 2.0).ceil();
    let x0 = ((cx * scale - pad).floor() as i64).max(0) as usize;
    let y0 = ((cy * scale - pad).floor() as i64).max(0) as usize;
    let x1 = ((cx * scale + pad).ceil() as i64).min(width as i64) as usize;
    let y1 = ((cy * scale + pad).ceil() as i64).min(height as i64) as usize;
    let seg_dist = |px: f32, py: f32, p0: [f32; 2], p1: [f32; 2]| -> f32 {
        let vx = p1[0] - p0[0];
        let vy = p1[1] - p0[1];
        let l2 = vx * vx + vy * vy;
        let t = if l2 > 1e-6 {
            (((px - p0[0]) * vx + (py - p0[1]) * vy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (px - (p0[0] + vx * t)).hypot(py - (p0[1] + vy * t))
    };
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let d = seg_dist(fx, fy, a, b).min(seg_dist(fx, fy, b, c));
            let cov = (half_w + 0.5 - d).clamp(0.0, 1.0) * alpha;
            if cov <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let inv = 1.0 - cov;
            p[0] = colour[0] * cov + p[0] * inv;
            p[1] = colour[1] * cov + p[1] * inv;
            p[2] = colour[2] * cov + p[2] * inv;
            p[3] = cov + p[3] * inv;
        }
    }
}

/// A box of `colour` at `opacity` with corners of `radius`, smoothed at its edge, painted over `layer`.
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
    if x0 >= x1 {
        return;
    }
    let qxs: Vec<f32> = (x0..x1)
        .map(|px| ((px as f32 + 0.5) / scale - (x + w / 2.0)).abs() - (w / 2.0 - r))
        .collect();
    let mid = least(&qxs);
    for py in y0..y1 {
        let qy = ((py as f32 + 0.5) / scale - (y + h / 2.0)).abs() - (h / 2.0 - r);
        let row = &mut layer[py * width + x0..py * width + x1];
        let (i0, i1) = inner_run(&qxs, mid, qy);
        let edge = |qx: f32, p: &mut [f32; 4]| {
            let d = (corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
            let a = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if a <= 0.0 {
                return;
            }
            for c in 0..3 {
                p[c] = colour[c] * a + p[c] * (1.0 - a);
            }
            p[3] = a + p[3] * (1.0 - a);
        };
        for (p, &qx) in row[..i0].iter_mut().zip(&qxs[..i0]) {
            edge(qx, p);
        }
        for (p, &qx) in row[i1..].iter_mut().zip(&qxs[i1..]) {
            edge(qx, p);
        }
        let d = (corner_len(0.0, qy.max(0.0)) + qy.min(0.0) - r) * scale;
        let a = (0.5 - d).clamp(0.0, 1.0) * opacity;
        if a > 0.0 {
            let ca = colour.map(|c| c * a);
            let keep = 1.0 - a;
            for p in &mut row[i0..i1] {
                *p = [
                    ca[0] + p[0] * keep,
                    ca[1] + p[1] * keep,
                    ca[2] + p[2] * keep,
                    a + p[3] * keep,
                ];
            }
        }
    }
}

/// For `qxs` that never rise before index `mid` and never fall after it, the columns `i0..i1`
/// where `qx <= min(qy, 0)`. There a rounded box's distance (`corner_len(qx.max(0),
/// qy.max(0)) + qx.max(qy).min(0)`) no longer depends on `qx`: it is the same along the run.
pub(crate) fn inner_run(qxs: &[f32], mid: usize, qy: f32) -> (usize, usize) {
    let t = qy.min(0.0);
    let i0 = qxs[..mid].partition_point(|&q| q > t);
    let i1 = mid + qxs[mid..].partition_point(|&q| q <= t);
    (i0, i1)
}

/// Paints the kit's chevron-down (`M6 9 l6 6 6 -6`, strokeWidth 2 in a 24×24 viewBox) with AA.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_chevron(
    x: f32,
    y: f32,
    size: f32,
    colour: Rgb,
    opacity: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let height = layer.len() / width.max(1);
    let k = size / 24.0;
    let half_w = 1.0 * k;
    let p0 = [x + 6.0 * k, y + 9.0 * k];
    let p1 = [x + 12.0 * k, y + 15.0 * k];
    let p2 = [x + 18.0 * k, y + 9.0 * k];
    let seg_dist = |p: [f32; 2], a: [f32; 2], b: [f32; 2]| -> f32 {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
        (p[0] - (a[0] + dx * t)).hypot(p[1] - (a[1] + dy * t))
    };
    let x0 = ((x - 1.0) * scale).floor().max(0.0) as usize;
    let y0 = ((y - 1.0) * scale).floor().max(0.0) as usize;
    let x1 = (((x + size + 1.0) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + size + 1.0) * scale).ceil().max(0.0) as usize).min(height);
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let d = (seg_dist([lx, ly], p0, p1).min(seg_dist([lx, ly], p1, p2)) - half_w) * scale;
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

/// A box of `colour` with corners of `radius`, smoothed at its edge, painted over `layer`.
pub(crate) fn fill(
    rect: [f32; 4],
    radius: f32,
    colour: Rgb,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    fill_alpha(rect, radius, colour, 1.0, scale, layer, width);
}

/// Composites a local content buffer onto `layer`, translated by `offset` and scaled by `stretch`
/// about `body`'s centre using bilinear sampling (premultiplied RGBA).
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_transformed(
    src: &[[f32; 4]],
    sw: usize,
    sh: usize,
    pad: f32,
    body: [f32; 4],
    offset: [f32; 2],
    stretch: [f32; 2],
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    blit_transformed_clipped(
        src, sw, sh, pad, body, offset, stretch, 1.0, None, scale, layer, width,
    );
}

/// As [`blit_transformed`], with an overall `opacity` (0..1) and optional rounded-rectangle `clip`
/// `(rect, radius)` in destination coordinates.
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
    // Source rows and columns with any alpha: a pixel whose four samples have none draws nothing.
    let mut row_live = vec![false; sh + 2];
    let mut col_live = vec![false; sw + 2];
    for (y, row) in src.chunks_exact(sw.max(1)).take(sh).enumerate() {
        for (x, p) in row.iter().enumerate() {
            if p[3] != 0.0 {
                row_live[y + 1] = true;
                col_live[x + 1] = true;
            }
        }
    }
    let live = |flags: &[bool], i: i32| flags[(i + 1) as usize] || flags[(i + 2) as usize];
    // What each column samples does not depend on the row: worked out once.
    struct Column {
        px: usize,
        lx: f32,
        ix: i32,
        tx: f32,
    }
    let columns: Vec<Column> = (x0..x1)
        .filter_map(|px| {
            let lx = (px as f32 + 0.5) / scale;
            let src_lx = cx + (lx - cx - offset[0]) / sx;
            let fx = (src_lx - origin_x) * scale - 0.5;
            let ix = fx.floor() as i32;
            let tx = fx - ix as f32;
            (ix >= -1 && ix < sw as i32 && live(&col_live, ix)).then_some(Column { px, lx, ix, tx })
        })
        .collect();
    crate::par::rows(
        &mut layer[y0 * width..y1 * width],
        width,
        32,
        |first, band| {
            for (i, line) in band.chunks_exact_mut(width).enumerate() {
                let py = y0 + first + i;
                let ly = (py as f32 + 0.5) / scale;
                let src_ly = cy + (ly - cy - offset[1]) / sy;
                let fy = (src_ly - origin_y) * scale - 0.5;
                let iy = fy.floor() as i32;
                let ty = fy - iy as f32;
                if iy < -1 || iy >= sh as i32 {
                    continue;
                }
                if !live(&row_live, iy) {
                    continue;
                }
                let qy_clip = clip_info.map(|(_, ccy, _, in_y, _)| (ly - ccy).abs() - in_y);
                for &Column { px, lx, ix, tx } in &columns {
                    let c00 = sample(ix, iy);
                    let c10 = sample(ix + 1, iy);
                    let c01 = sample(ix, iy + 1);
                    let c11 = sample(ix + 1, iy + 1);
                    if c00[3] == 0.0 && c10[3] == 0.0 && c01[3] == 0.0 && c11[3] == 0.0 {
                        continue;
                    }
                    let cover = if let (Some((ccx, _, in_x, _, r)), Some(qy)) = (clip_info, qy_clip)
                    {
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
                    let p = &mut line[px];
                    let inv = 1.0 - s[3];
                    for c in 0..4 {
                        p[c] = s[c] + p[c] * inv;
                    }
                }
            }
        },
    );
}

/// The error function (Abramowitz and Stegun 7.1.26, within 1.5e-7).
pub(crate) fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_7) * t - 0.284_496_74) * t
            + 0.254_829_6)
            * t
            * (-x * x).exp();
    y.copysign(x)
}

/// `a.hypot(b)` for lengths that are 0 or more. glibc's `hypotf` is the square root of the sum of
/// squares in double precision, rounded once to single: done here inline (and so in vector
/// registers) instead of a call per pixel. `corner_len_is_hypot` checks it bit for bit.
#[inline]
pub(crate) fn corner_len(a: f32, b: f32) -> f32 {
    let (x, y) = (f64::from(a), f64::from(b));
    let h = (x * x + y * y).sqrt() as f32;
    if a == 0.0 {
        b
    } else if b == 0.0 {
        a
    } else {
        h
    }
}
