//! Paints the Tabs, the Accordion, the plain button and the badge.

use super::*;
use agentwm_gfx::theme::SECONDARY_DIM;

impl Ui {
    pub(super) fn paint_tabs(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Tabs {
            id,
            track,
            options,
            selected,
            dark,
        } = item
        else {
            return;
        };
        let tr = [track[0] - shift[0], track[1] - shift[1], track[2], track[3]];
        let track = Tokens::for_dark(*dark).control_track;
        let (track_col, track_a) = (track.color, track.alpha);
        fill_alpha(tr, tr[3] / 2.0, track_col, track_a, scale, layer, width);
        let (hl_op, traveling, hovers) = match self.tabs.get(id) {
            Some(st) => (
                st.highlight_opacity(),
                st.is_traveling(),
                (0..options.len())
                    .map(|idx| st.hover_amount(idx))
                    .collect::<Vec<_>>(),
            ),
            None => (1.0, false, vec![0.0; options.len()]),
        };
        if hl_op > 0.004
            && let Some((_, rect)) = options.get(*selected)
        {
            let hl_col = Tokens::for_dark(*dark).selected_segment;
            fill_alpha(
                [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]],
                rect[3] / 2.0,
                hl_col,
                hl_op,
                scale,
                layer,
                width,
            );
        }
        let active_col = Colour::TEXT.pick(*dark);
        let muted_col = Colour::TERTIARY.pick(*dark);
        for (idx, (run, rect)) in options.iter().enumerate() {
            let mix_t = if idx == *selected && !traveling {
                1.0
            } else {
                hovers[idx]
            };
            let col = [0, 1, 2].map(|c| muted_col[c] + (active_col[c] - muted_col[c]) * mix_t);
            let tx = rect[0] - shift[0] + (rect[2] - run.width) / 2.0;
            let baseline = rect[1] - shift[1] + (rect[3] - run.height()) / 2.0 + run.ascent;
            self.fonts
                .paint(run, tx, baseline, scale, col, 1.0, layer, width);
        }
    }

    pub(super) fn paint_accordion(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Accordion {
            id,
            rect,
            items,
            body_heights,
            text_colour,
            ..
        } = item
        else {
            return;
        };
        let (tiles, hovered, cache) = match self.accordions.get(id) {
            Some(st) => (
                st.motion.layout(rect[1], ACCORDION_HEADER_H, body_heights),
                st.hovered,
                st.cache.clone(),
            ),
            None => (Vec::new(), None, None),
        };
        let sx = rect[0] - shift[0];
        let w = rect[2];
        let text_w = (w - 48.0).max(80.0);
        for (idx, (tile, it)) in tiles.iter().zip(items.iter()).enumerate() {
            let ty = tile.y - shift[1];
            // Question header (`px-6` = 24 px inset, 16 px semibold, cached shaped Run).
            let qrun_owned;
            let qrun = match cache.as_ref().and_then(|c| c.questions.get(idx)) {
                Some(r) => r,
                None => {
                    qrun_owned = self.fonts.shape(&it.question, &text_style(ts::TITLE3, 600));
                    &qrun_owned
                }
            };
            let qbase = ty + (ACCORDION_HEADER_H - qrun.height()) / 2.0 + qrun.ascent;
            let q_max_w = (w - 64.0).max(40.0);
            let q_clip = [sx + 24.0, ty, q_max_w, ACCORDION_HEADER_H];
            self.fonts.paint_clipped(
                qrun,
                sx + 24.0,
                qbase,
                q_clip,
                scale,
                *text_colour,
                1.0,
                layer,
                width,
            );
            // Upstream `hover:underline` on the trigger question text.
            if hovered == Some(idx) {
                fill_alpha(
                    [sx + 24.0, qbase + 2.0, qrun.width.min(q_max_w), 1.0],
                    0.0,
                    *text_colour,
                    0.9,
                    scale,
                    layer,
                    width,
                );
            }
            // Non-bouncy 200 ms rotating chevron on right (`px-6` = 24 px inset).
            let angle = tile.chevron * std::f32::consts::PI;
            paint_rotated_chevron(
                sx + w - 28.0,
                ty + ACCORDION_HEADER_H / 2.0,
                4.5,
                angle,
                *text_colour,
                0.60,
                scale,
                layer,
                width,
            );
            // Answer body when opening / open (cached wrapped Runs, 16 px leading-[26px]).
            if tile.content_opacity > 0.01 && tile.height > ACCORDION_HEADER_H + 8.0 {
                let alines_owned;
                let alines = match cache.as_ref().and_then(|c| c.answers.get(idx)) {
                    Some(ls) => ls.as_slice(),
                    None => {
                        alines_owned = wrap_lines(
                            &mut self.fonts,
                            &it.answer,
                            &text_style(ts::TITLE3, 400),
                            text_w,
                        );
                        alines_owned.as_slice()
                    }
                };
                let mut ay = ty + ACCORDION_HEADER_H;
                let clip_h = (tile.height - ACCORDION_HEADER_H - 6.0).max(0.0);
                let body_clip = [sx + 24.0, ty + ACCORDION_HEADER_H, text_w, clip_h];
                for line in alines {
                    if ay >= body_clip[1] + body_clip[3] {
                        break;
                    }
                    self.fonts.paint_clipped(
                        line,
                        sx + 24.0,
                        ay + line.ascent,
                        body_clip,
                        scale,
                        *text_colour,
                        SECONDARY_DIM * tile.content_opacity,
                        layer,
                        width,
                    );
                    ay += 26.0;
                }
            }
        }
    }

    pub(super) fn paint_plain_button(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::PlainButton {
            id,
            label,
            rect,
            fill: btn_fill,
            text,
            style,
        } = item
        else {
            return;
        };
        let [bx, by, bw, bh] = [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
        let (btn_scale, kf) = self
            .plain_buttons
            .get(id)
            .map_or((1.0, false), |s| (s.scale, s.keyboard_focused));
        let run = self.fonts.shape(label, style);
        if (btn_scale - 1.0).abs() > 1e-4 {
            let pad = 8.0;
            let lw = ((bw + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let lh = ((bh + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let mut local = vec![[0.0f32; 4]; lw * lh];
            fill(
                [pad, pad, bw, bh],
                bh / 2.0,
                *btn_fill,
                scale,
                &mut local,
                lw,
            );
            self.fonts.paint(
                &run,
                pad + (bw - run.width) / 2.0,
                pad + (bh - run.height()) / 2.0 + run.ascent,
                scale,
                *text,
                1.0,
                &mut local,
                lw,
            );
            blit_transformed(
                &local,
                lw,
                lh,
                pad,
                [bx, by, bw, bh],
                [0.0, 0.0],
                [btn_scale, btn_scale],
                scale,
                layer,
                width,
            );
        } else {
            fill([bx, by, bw, bh], bh / 2.0, *btn_fill, scale, layer, width);
            self.fonts.paint(
                &run,
                bx + (bw - run.width) / 2.0,
                by + (bh - run.height()) / 2.0 + run.ascent,
                scale,
                *text,
                1.0,
                layer,
                width,
            );
        }
        if self.focused == Some(*id) && kf {
            paint_focus_ring([bx, by, bw, bh], scale, layer, width);
        }
    }
}

/// What a badge draws under its glass: its colour over what is behind, and its word with a
/// dot between each, running to the left; all of it inside its pill.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_badge(
    fonts: &mut Fonts,
    body: [f32; 4],
    run: &Run,
    fill: Rgb,
    ink: Rgb,
    offset: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [x, y, w, h] = body;
    let height = layer.len() / width.max(1);
    let mut under = vec![[0.0f32; 4]; layer.len()];
    let tw = run.width + 12.0;
    let mid = y + h / 2.0 + 0.5;
    let baseline = mid + (run.ascent + run.descent) / 2.0;
    let mut at = x - (offset.rem_euclid(1.0)) * tw - tw;
    while at < x + w + tw {
        fonts.paint(run, at + 6.0, baseline, scale, ink, 1.0, &mut under, width);
        let (dx, dy) = (
            ((at - 2.0) * scale).round() as i64,
            ((y + h / 2.0 - 1.5) * scale).round() as i64,
        );
        let d = (4.0 * scale).round() as i64;
        for py in dy..dy + d {
            for px in dx..dx + d {
                if px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < height {
                    under[py as usize * width + px as usize] = [ink[0], ink[1], ink[2], 1.0];
                }
            }
        }
        at += tw;
    }
    let r = h / 2.0;
    let (x0, y0) = (
        (x * scale).floor().max(0.0) as usize,
        (y * scale).floor().max(0.0) as usize,
    );
    let (x1, y1) = (
        (((x + w) * scale).ceil() as usize).min(width),
        (((y + h) * scale).ceil() as usize).min(height),
    );
    for py in y0..y1 {
        for px in x0..x1 {
            let (lx, ly) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
            let qx = (lx - (x + w / 2.0)).abs() - (w / 2.0 - r);
            let qy = (ly - (y + h / 2.0)).abs() - (h / 2.0 - r);
            let d = (crate::paint::corner_len(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r)
                * scale;
            let cover = (0.5 - d).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let i = py * width + px;
            let p = &mut layer[i];
            let a = BADGE_TINT * cover;
            for c in 0..3 {
                p[c] = fill[c] * a + p[c] * (1.0 - a);
            }
            p[3] = a + p[3] * (1.0 - a);
            let s = under[i];
            let k = cover;
            for c in 0..4 {
                p[c] = s[c] * k + p[c] * (1.0 - s[3] * k);
            }
        }
    }
}
