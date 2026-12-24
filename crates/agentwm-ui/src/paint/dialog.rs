//! Paints the Popover and the Dialog.

use super::*;
use agentwm_gfx::theme::SECONDARY_DIM;

impl Ui {
    pub(super) fn paint_popover(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Popover {
            id,
            icon,
            control,
            panel,
            trigger_run,
            title_run,
            desc_runs,
            actions,
            hovered,
            dark,
            text_colour,
        } = item
        else {
            return;
        };
        let (ctrl_off, ctrl_scale, label_op, shadow, cv) = {
            let state = self.popovers.entry(*id).or_default();
            let (off, sc) = state
                .popup
                .control_transform(*control, *panel, POPOVER_PANEL_RADIUS);
            let label_op = state
                .popup
                .label_opacity(*control, *panel, POPOVER_PANEL_RADIUS);
            let shadow = state
                .popup
                .panel_shadow(*control, *panel, POPOVER_PANEL_RADIUS);
            let cv = state
                .popup
                .content_view(*control, *panel, POPOVER_PANEL_RADIUS, POPOVER_PAD);
            (off, sc, label_op, shadow, cv)
        };
        if let Some((rect, radius, alpha)) = shadow {
            let srect = [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
            clear_rounded_rect(srect, radius, alpha, scale, layer, width);
            popup_shadow(srect, radius, alpha, *dark, scale, layer, width);
        }
        // Paint trigger label + icon while visible (fades out as popover morphs open).
        if label_op > 0.004 {
            let ctrl_moving = ctrl_off[0].abs() > 0.01
                || ctrl_off[1].abs() > 0.01
                || (ctrl_scale[0] - 1.0).abs() > 1e-4
                || (ctrl_scale[1] - 1.0).abs() > 1e-4;
            let paint_ctrl = |fonts: &mut Fonts,
                              icons: &mut Icons,
                              c: [f32; 4],
                              op: f32,
                              dst: &mut [[f32; 4]],
                              w: usize| {
                let content_w = 16.0 + 8.0 + trigger_run.width;
                let start_x = c[0] + (c[2] - content_w) / 2.0;
                icons.paint_alpha(
                    *icon,
                    start_x,
                    c[1] + (c[3] - 16.0) / 2.0,
                    16.0,
                    *text_colour,
                    op,
                    false,
                    scale,
                    dst,
                    w,
                );
                let baseline = c[1] + (c[3] - trigger_run.height()) / 2.0 + trigger_run.ascent;
                fonts.paint(
                    trigger_run,
                    start_x + 16.0 + 8.0,
                    baseline,
                    scale,
                    *text_colour,
                    op,
                    dst,
                    w,
                );
            };
            if ctrl_moving {
                let pad = 2.0;
                let lw = ((control[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                let lh = ((control[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                let mut local = vec![[0.0f32; 4]; lw * lh];
                paint_ctrl(
                    &mut self.fonts,
                    &mut self.icons,
                    [pad, pad, control[2], control[3]],
                    1.0,
                    &mut local,
                    lw,
                );
                blit_transformed_clipped(
                    &local,
                    lw,
                    lh,
                    pad,
                    [
                        control[0] - shift[0],
                        control[1] - shift[1],
                        control[2],
                        control[3],
                    ],
                    ctrl_off,
                    ctrl_scale,
                    label_op,
                    None,
                    scale,
                    layer,
                    width,
                );
            } else {
                paint_ctrl(
                    &mut self.fonts,
                    &mut self.icons,
                    [
                        control[0] - shift[0],
                        control[1] - shift[1],
                        control[2],
                        control[3],
                    ],
                    label_op,
                    layer,
                    width,
                );
            }
        }
        // Paint popover content (title, description, action pills), zooming and clipping
        // to the morphing glass while opening/closing, and painting directly at rest.
        if cv.opacity > 0.004 {
            let paint_card = |fonts: &mut Fonts,
                              icons: &mut Icons,
                              origin: [f32; 2],
                              op: f32,
                              dst: &mut [[f32; 4]],
                              w: usize| {
                let tx = origin[0] + POPOVER_PAD;
                let mut ty = origin[1] + POPOVER_PAD;
                fonts.paint(
                    title_run,
                    tx,
                    ty + title_run.ascent,
                    scale,
                    *text_colour,
                    op,
                    dst,
                    w,
                );
                ty += title_run.height() + 4.0;
                for line in desc_runs {
                    fonts.paint(
                        line,
                        tx,
                        ty + line.ascent,
                        scale,
                        *text_colour,
                        op * SECONDARY_DIM,
                        dst,
                        w,
                    );
                    ty += 20.0;
                }
                let pill_col = *text_colour;
                for (idx, (ic, run, rect)) in actions.iter().enumerate() {
                    let rx = origin[0] + (rect[0] - panel[0]);
                    let ry = origin[1] + (rect[1] - panel[1]);
                    let bg_a = if *hovered == Some(idx) { 0.15 } else { 0.10 } * op;
                    fill_alpha(
                        [rx, ry, rect[2], rect[3]],
                        rect[3] / 2.0,
                        pill_col,
                        bg_a,
                        scale,
                        dst,
                        w,
                    );
                    let ix = rx + 16.0;
                    icons.paint_alpha(
                        *ic,
                        ix,
                        ry + (rect[3] - 16.0) / 2.0,
                        16.0,
                        *text_colour,
                        op,
                        false,
                        scale,
                        dst,
                        w,
                    );
                    let baseline = ry + (rect[3] - run.height()) / 2.0 + run.ascent;
                    fonts.paint(
                        run,
                        ix + 16.0 + 8.0,
                        baseline,
                        scale,
                        *text_colour,
                        op,
                        dst,
                        w,
                    );
                }
            };
            let transformed = cv.clip.is_some()
                || (cv.scale[0] - 1.0).abs() > 2e-3
                || (cv.scale[1] - 1.0).abs() > 2e-3;
            if transformed {
                let pad = 2.0;
                let lw = ((panel[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                let lh = ((panel[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                let mut local = vec![[0.0f32; 4]; lw * lh];
                paint_card(
                    &mut self.fonts,
                    &mut self.icons,
                    [pad, pad],
                    1.0,
                    &mut local,
                    lw,
                );
                let shifted_clip = cv
                    .clip
                    .map(|(r, rad)| ([r[0] - shift[0], r[1] - shift[1], r[2], r[3]], rad));
                blit_transformed_clipped(
                    &local,
                    lw,
                    lh,
                    pad,
                    [panel[0] - shift[0], panel[1] - shift[1], panel[2], panel[3]],
                    cv.offset,
                    cv.scale,
                    cv.opacity,
                    shifted_clip,
                    scale,
                    layer,
                    width,
                );
            } else {
                let ox = (cv.offset[0] * scale).round() / scale;
                let oy = (cv.offset[1] * scale).round() / scale;
                paint_card(
                    &mut self.fonts,
                    &mut self.icons,
                    [panel[0] - shift[0] + ox, panel[1] - shift[1] + oy],
                    cv.opacity,
                    layer,
                    width,
                );
            }
        }
    }

    pub(super) fn paint_dialog_trigger(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Dialog {
            id,
            trigger_rect,
            trigger_icon,
            trigger_label,
            has_input,
            text_colour,
            ..
        } = item
        else {
            return;
        };
        // Trigger pill content only; modal backdrop + pane render in the overlay pass
        // after all base items so no sibling ever paints on top of an open Dialog.
        let (saved_val, ([ox, oy], [sx, sy])) = self
            .dialogs
            .get(id)
            .map(|st| (st.saved_value.clone(), st.trigger.transform(*trigger_rect)))
            .unwrap_or_else(|| (String::new(), ([0.0; 2], [1.0; 2])));
        let label = if *has_input && !saved_val.is_empty() {
            saved_val.as_str()
        } else {
            trigger_label.as_str()
        };
        let lrun = self.fonts.shape(label, &text_style(ts::BODY, 600));
        let icon_w = if trigger_icon.is_some() {
            18.0 + 8.0
        } else {
            0.0
        };
        let total_w = icon_w + lrun.width;
        let dst_body = [
            trigger_rect[0] - shift[0],
            trigger_rect[1] - shift[1],
            trigger_rect[2],
            trigger_rect[3],
        ];
        let moving = ox.abs() > 0.01
            || oy.abs() > 0.01
            || (sx - 1.0).abs() > 1e-4
            || (sy - 1.0).abs() > 1e-4;
        if moving {
            let pad = 2.0;
            let lw = ((dst_body[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let lh = ((dst_body[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let mut local = vec![[0.0f32; 4]; lw * lh];
            let lx0 = pad + (dst_body[2] - total_w) / 2.0;
            let ly_mid = pad + dst_body[3] / 2.0;
            if let Some(ic) = trigger_icon {
                self.icons.paint_alpha(
                    *ic,
                    lx0,
                    ly_mid - 9.0,
                    18.0,
                    *text_colour,
                    0.9,
                    false,
                    scale,
                    &mut local,
                    lw,
                );
            }
            self.fonts.paint(
                &lrun,
                lx0 + icon_w,
                ly_mid - lrun.height() / 2.0 + lrun.ascent,
                scale,
                *text_colour,
                1.0,
                &mut local,
                lw,
            );
            blit_transformed(
                &local,
                lw,
                lh,
                pad,
                dst_body,
                [ox, oy],
                [sx, sy],
                scale,
                layer,
                width,
            );
        } else {
            let tx0 = dst_body[0] + (dst_body[2] - total_w) / 2.0;
            let ty_mid = dst_body[1] + dst_body[3] / 2.0;
            if let Some(ic) = trigger_icon {
                self.icons.paint_alpha(
                    *ic,
                    tx0,
                    ty_mid - 9.0,
                    18.0,
                    *text_colour,
                    0.9,
                    false,
                    scale,
                    layer,
                    width,
                );
            }
            self.fonts.paint(
                &lrun,
                tx0 + icon_w,
                ty_mid - lrun.height() / 2.0 + lrun.ascent,
                scale,
                *text_colour,
                1.0,
                layer,
                width,
            );
        }
    }

    /// The modal Dialogs: backdrop dim and pane content.
    pub(super) fn paint_dialogs(
        &mut self,
        items: &[Item],
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        for item in items {
            let Item::Dialog {
                id,
                trigger_rect,
                title,
                description,
                has_input,
                cancel_label,
                confirm_label,
                destructive,
                pane_width,
                pane_height,
                canvas,
                overlay_dark: dark,
                overlay_text_colour: text_colour,
                ..
            } = item
            else {
                continue;
            };
            let Some(st) = self.dialogs.get(id) else {
                continue;
            };
            let visible = st.motion.visible();
            let op = st.motion.opacity();
            if !visible || op <= 0.01 {
                continue;
            }
            let open = st.motion.is_open();
            let sc = st.motion.scale();
            let backdrop = st.motion.backdrop_alpha();
            let cur_text = st.buf.text.clone();
            let cur_prefix = st.buf.prefix().to_string();
            let selected_all = st.buf.selected_all;
            let blink = st.blink;
            let hovered_btn = st.hovered_btn;
            let pressed_btn = st.pressed_btn;

            let pane = dialog_pane_rect(*trigger_rect, *pane_width, *pane_height, *canvas);
            let scaled = scale_rect_center(pane, sc);
            let hole = [
                scaled[0] - shift[0],
                scaled[1] - shift[1],
                scaled[2],
                scaled[3],
            ];
            let canvas_w = if canvas[0] > 0.0 {
                canvas[0]
            } else {
                width as f32 / scale
            };
            let canvas_h = if canvas[1] > 0.0 {
                canvas[1]
            } else {
                (layer.len() / width.max(1)) as f32 / scale
            };
            fill_backdrop_outside(
                [canvas_w, canvas_h],
                hole,
                dialog_tune::RADIUS * sc,
                backdrop,
                scale,
                layer,
                width,
            );
            clear_rounded_rect(hole, dialog_tune::RADIUS * sc, op, scale, layer, width);
            popup_shadow(
                hole,
                dialog_tune::RADIUS * sc,
                op,
                *dark,
                scale,
                layer,
                width,
            );

            let px = hole[0];
            let py = hole[1];
            let pw = hole[2];
            let pad_x = DIALOG_PAD_X * sc;
            let inner_w = (pw - 2.0 * pad_x).max(40.0);
            let mut cur_y = py + DIALOG_PAD_TOP * sc;

            let trun = self.fonts.shape(title, &text_style(ts::TITLE2, 600));
            self.fonts.paint(
                &trun,
                px + pad_x,
                cur_y + trun.ascent,
                scale,
                *text_colour,
                op,
                layer,
                width,
            );
            cur_y += trun.height() + design::space::S * sc;

            let dstyle = text_style(ts::BODY, 400);
            let unscaled_inner_w = (*pane_width - 2.0 * DIALOG_PAD_X).max(40.0);
            let dlines = wrap_lines(&mut self.fonts, description, &dstyle, unscaled_inner_w);
            for line in &dlines {
                self.fonts.paint(
                    line,
                    px + pad_x,
                    cur_y + line.ascent,
                    scale,
                    *text_colour,
                    SECONDARY_DIM * op,
                    layer,
                    width,
                );
                cur_y += ts::BODY.line * sc;
            }

            if *has_input {
                cur_y += design::space::M * sc;
                let inp_h = 44.0 * sc;
                let inp_r = [px + pad_x, cur_y, inner_w, inp_h];
                let is_focused = open && self.focused == Some(*id);
                fill_alpha(
                    inp_r,
                    inp_h / 2.0,
                    *text_colour,
                    (if is_focused { 0.11 } else { 0.08 }) * op,
                    scale,
                    layer,
                    width,
                );
                let irun = self.fonts.shape(&cur_text, &text_style(ts::BODY, 400));
                let ix = inp_r[0] + 16.0 * sc;
                let inp_avail_w = (inp_r[2] - 32.0 * sc).max(1.0);
                let ibase = inp_r[1] + (inp_h - irun.height()) / 2.0 + irun.ascent;
                let cw = if cur_prefix.is_empty() {
                    0.0
                } else {
                    self.fonts
                        .shape(&cur_prefix, &text_style(ts::BODY, 400))
                        .width
                };
                let scroll_x = if cw > inp_avail_w - 2.0 {
                    (cw - (inp_avail_w - 2.0)).max(0.0)
                } else {
                    0.0
                };
                let inp_clip = [ix, inp_r[1], inp_avail_w, inp_h];
                if is_focused && selected_all && !cur_text.is_empty() {
                    let hl_col = Tokens::for_dark(*dark).system_blue;
                    fill_alpha(
                        [
                            ix - 2.0,
                            inp_r[1] + (inp_h - 20.0) / 2.0,
                            irun.width.min(inp_avail_w) + 4.0,
                            20.0,
                        ],
                        4.0,
                        hl_col,
                        0.28 * op,
                        scale,
                        layer,
                        width,
                    );
                }
                self.fonts.paint_clipped(
                    &irun,
                    ix - scroll_x,
                    ibase,
                    inp_clip,
                    scale,
                    *text_colour,
                    op,
                    layer,
                    width,
                );
                if is_focused && !selected_all && blink < 0.53 {
                    let caret_x = (ix + cw - scroll_x + 1.0).clamp(ix, ix + inp_avail_w);
                    fill_alpha(
                        [caret_x, inp_r[1] + (inp_h - 18.0) / 2.0, 1.5, 18.0],
                        0.75,
                        *text_colour,
                        0.85 * op,
                        scale,
                        layer,
                        width,
                    );
                }
            }

            // Action capsule buttons at bottom of pane (`active:scale-[0.97]`).
            let (raw_cancel_r, raw_confirm_r) = dialog_button_rects(hole, sc);
            let cancel_r = if pressed_btn == Some(0) {
                scale_rect_center(raw_cancel_r, 0.97)
            } else {
                raw_cancel_r
            };
            let confirm_r = if pressed_btn == Some(1) {
                scale_rect_center(raw_confirm_r, 0.97)
            } else {
                raw_confirm_r
            };
            let cancel_bg_a = if hovered_btn == Some(0) { 0.15 } else { 0.10 };
            fill_alpha(
                cancel_r,
                cancel_r[3] / 2.0,
                *text_colour,
                cancel_bg_a * op,
                scale,
                layer,
                width,
            );
            let crun = self.fonts.shape(cancel_label, &text_style(ts::BODY, 600));
            self.fonts.paint(
                &crun,
                cancel_r[0] + (cancel_r[2] - crun.width) / 2.0,
                cancel_r[1] + (cancel_r[3] - crun.height()) / 2.0 + crun.ascent,
                scale,
                *text_colour,
                op,
                layer,
                width,
            );

            let (conf_bg, conf_bg_a, conf_ink) = if *destructive {
                let red = Tokens::for_dark(*dark).alert_red;
                (
                    *text_colour,
                    if hovered_btn == Some(1) { 0.15 } else { 0.10 },
                    red,
                )
            } else {
                let blue: [f32; 3] = Tokens::for_dark(*dark).system_blue;
                let bg = if hovered_btn == Some(1) {
                    if *dark > 0.5 {
                        blue.map(|c| (c * 1.10).min(1.0))
                    } else {
                        blue.map(|c| c * 0.95)
                    }
                } else {
                    blue
                };
                (bg, 1.0, [1.0, 1.0, 1.0])
            };
            fill_alpha(
                confirm_r,
                confirm_r[3] / 2.0,
                conf_bg,
                conf_bg_a * op,
                scale,
                layer,
                width,
            );
            let srun = self.fonts.shape(confirm_label, &text_style(ts::BODY, 600));
            self.fonts.paint(
                &srun,
                confirm_r[0] + (confirm_r[2] - srun.width) / 2.0,
                confirm_r[1] + (confirm_r[3] - srun.height()) / 2.0 + srun.ascent,
                scale,
                conf_ink,
                op,
                layer,
                width,
            );
        }
    }
}
