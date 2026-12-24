//! Paints the Toaster: its trigger, header and cards.

use super::*;
use agentwm_gfx::theme::SECONDARY_DIM;

impl Ui {
    pub(super) fn paint_toaster_trigger(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Toaster {
            id,
            trigger_rect,
            trigger_icon,
            trigger_label,
            text_colour,
            ..
        } = item
        else {
            return;
        };
        // Trigger pill content only; floating header + toasts render in the overlay pass.
        let ([ox, oy], [sx, sy]) = self.toasters.get(id).map_or(([0.0; 2], [1.0; 2]), |st| {
            st.trigger.transform(*trigger_rect)
        });
        let lrun = self.fonts.shape(trigger_label, &text_style(ts::BODY, 600));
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

    /// The floating Toaster headers and toast cards.
    pub(super) fn paint_toasts(
        &mut self,
        items: &[Item],
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        for item in items {
            let Item::Toaster {
                id,
                trigger_rect,
                title,
                canvas,
                overlay_dark: dark,
                overlay_text_colour: text_colour,
                ..
            } = item
            else {
                continue;
            };
            let (
                frames,
                head_op,
                clearing_p,
                hov_close,
                hov_action,
                corner_alphas,
                specs,
                less_xf,
                clear_xf,
            ) = match self.toasters.get(id) {
                Some(st) => {
                    let stack_x0 = toaster_x(*trigger_rect, *canvas);
                    let hy0 = TOAST_TOP + (1.0 - st.motion.header_opacity()) * 8.0;
                    let (lr0, cr0) =
                        toaster_header_rects(stack_x0, hy0, st.motion.clearing_progress());
                    (
                        st.motion.frames(TOAST_TOP),
                        st.motion.header_opacity(),
                        st.motion.clearing_progress(),
                        st.hovered_close,
                        st.hovered_action,
                        st.corner_alpha.clone(),
                        st.items.clone(),
                        st.less_btn.transform(lr0),
                        st.clear_btn.transform(cr0),
                    )
                }
                None => continue,
            };
            let stack_x = toaster_x(*trigger_rect, *canvas);
            if head_op > 0.01 {
                let hx = stack_x - shift[0];
                let hy = TOAST_TOP - shift[1] + (1.0 - head_op) * 8.0;
                let hrun = self.fonts.shape(title, &text_style(ts::BODY, 600));
                self.fonts.paint(
                    &hrun,
                    hx + 16.0,
                    hy + (toast_tune::HEADER_ROW - hrun.height()) / 2.0 + hrun.ascent,
                    scale,
                    *text_colour,
                    head_op,
                    layer,
                    width,
                );
                let (less_r, clear_r) = toaster_header_rects(hx, hy, clearing_p);
                let show_less_a = (1.0 - clearing_p) * head_op;
                let chev_a = clearing_p * head_op;
                if show_less_a > 0.05 || chev_a > 0.05 {
                    let ([ox, oy], [sx, sy]) = less_xf;
                    let pad = 2.0;
                    let lw = ((less_r[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                    let lh = ((less_r[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                    let mut local = vec![[0.0f32; 4]; lw * lh];
                    if show_less_a > 0.05 {
                        let lrun = self.fonts.shape("Show less", &text_style(ts::CALLOUT, 600));
                        self.fonts.paint(
                            &lrun,
                            pad + (less_r[2] - lrun.width) / 2.0,
                            pad + (less_r[3] - lrun.height()) / 2.0 + lrun.ascent,
                            scale,
                            *text_colour,
                            show_less_a,
                            &mut local,
                            lw,
                        );
                    }
                    if chev_a > 0.05 {
                        paint_rotated_chevron(
                            pad + less_r[2] / 2.0,
                            pad + less_r[3] / 2.0,
                            4.5,
                            std::f32::consts::PI,
                            *text_colour,
                            chev_a,
                            scale,
                            &mut local,
                            lw,
                        );
                    }
                    blit_transformed(
                        &local,
                        lw,
                        lh,
                        pad,
                        less_r,
                        [ox, oy],
                        [sx, sy],
                        scale,
                        layer,
                        width,
                    );
                }
                let cross_a = (1.0 - clearing_p) * head_op;
                let clear_word_a = clearing_p * head_op;
                if cross_a > 0.05 || clear_word_a > 0.05 {
                    let ([ox, oy], [sx, sy]) = clear_xf;
                    let pad = 2.0;
                    let lw = ((clear_r[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                    let lh = ((clear_r[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                    let mut local = vec![[0.0f32; 4]; lw * lh];
                    if cross_a > 0.05 {
                        self.icons.paint_alpha(
                            Icon::Close,
                            pad + (clear_r[2] - 12.0) / 2.0,
                            pad + (clear_r[3] - 12.0) / 2.0,
                            12.0,
                            *text_colour,
                            cross_a,
                            false,
                            scale,
                            &mut local,
                            lw,
                        );
                    }
                    if clear_word_a > 0.05 {
                        let crun = self.fonts.shape("Clear", &text_style(ts::CALLOUT, 600));
                        self.fonts.paint(
                            &crun,
                            pad + (clear_r[2] - crun.width) / 2.0,
                            pad + (clear_r[3] - crun.height()) / 2.0 + crun.ascent,
                            scale,
                            *text_colour,
                            clear_word_a,
                            &mut local,
                            lw,
                        );
                    }
                    blit_transformed(
                        &local,
                        lw,
                        lh,
                        pad,
                        clear_r,
                        [ox, oy],
                        [sx, sy],
                        scale,
                        layer,
                        width,
                    );
                }
            }
            for f in &frames {
                let Some(spec) = specs.get(&f.id) else {
                    continue;
                };
                let raw_card = toast_card_rect(stack_x, f.x_offset, f.y, f.scale);
                let card = [
                    raw_card[0] - shift[0],
                    raw_card[1] - shift[1],
                    raw_card[2],
                    raw_card[3],
                ];
                if f.opacity > 0.01 {
                    clear_rounded_rect(
                        card,
                        toast_tune::RADIUS * f.scale,
                        f.opacity,
                        scale,
                        layer,
                        width,
                    );
                    popup_shadow(
                        card,
                        toast_tune::RADIUS * f.scale,
                        f.opacity * 0.65,
                        *dark,
                        scale,
                        layer,
                        width,
                    );
                }
                let co = f.content_opacity;
                if co <= 0.01 {
                    continue;
                }
                let pad_x = 16.0 * f.scale;
                let action_w = spec
                    .action
                    .as_deref()
                    .map(|lbl| toast_action_width(&mut self.fonts, lbl));
                let right_reserved = match action_w {
                    Some(aw) => aw + 24.0,
                    None => pad_x,
                };
                let max_text_w = (card[2] - pad_x - right_reserved).max(40.0);
                let trun = shape_truncated(
                    &mut self.fonts,
                    &spec.title,
                    &text_style(ts::BODY, 600),
                    max_text_w,
                );
                let drun = shape_truncated(
                    &mut self.fonts,
                    &spec.description,
                    &text_style(ts::BODY, 400),
                    max_text_w,
                );
                let block_h = trun.height() + 2.0 + drun.height();
                let top_text = card[1] + (card[3] - block_h) / 2.0;
                self.fonts.paint(
                    &trun,
                    card[0] + pad_x,
                    top_text + trun.ascent,
                    scale,
                    *text_colour,
                    co,
                    layer,
                    width,
                );
                self.fonts.paint(
                    &drun,
                    card[0] + pad_x,
                    top_text + trun.height() + 2.0 + drun.ascent,
                    scale,
                    *text_colour,
                    SECONDARY_DIM * co,
                    layer,
                    width,
                );
                if let Some(act) = &spec.action {
                    let aw = action_w.unwrap_or(62.0);
                    let ar = toast_action_rect(card, aw);
                    fill_alpha(
                        ar,
                        ar[3] / 2.0,
                        *text_colour,
                        (if hov_action == Some(f.id) { 0.15 } else { 0.10 }) * co,
                        scale,
                        layer,
                        width,
                    );
                    let arun = self.fonts.shape(act, &text_style(ts::CALLOUT, 600));
                    self.fonts.paint(
                        &arun,
                        ar[0] + (ar[2] - arun.width) / 2.0,
                        ar[1] + (ar[3] - arun.height()) / 2.0 + arun.ascent,
                        scale,
                        *text_colour,
                        co,
                        layer,
                        width,
                    );
                }
                let ca = corner_alphas.get(&f.id).copied().unwrap_or(0.0) * co;
                if ca > 0.01 && !f.leaving {
                    let cr = toast_close_rect(card);
                    let is_dark = *dark > 0.5;
                    let ring_col = if is_dark { [1.0; 3] } else { [0.0; 3] };
                    let ring_a = if is_dark { 0.22 } else { 0.14 };
                    let bg_col = if is_dark { [38.0 / 255.0; 3] } else { [1.0; 3] };
                    let icon_col = if is_dark {
                        if hov_close == Some(f.id) {
                            [1.0; 3]
                        } else {
                            [212.0 / 255.0; 3]
                        }
                    } else if hov_close == Some(f.id) {
                        [23.0 / 255.0; 3]
                    } else {
                        [82.0 / 255.0; 3]
                    };
                    fill_alpha(
                        [cr[0] - 0.5, cr[1] - 0.5, cr[2] + 1.0, cr[3] + 1.0],
                        (cr[3] + 1.0) / 2.0,
                        ring_col,
                        ring_a * ca,
                        scale,
                        layer,
                        width,
                    );
                    fill_alpha(cr, cr[3] / 2.0, bg_col, ca, scale, layer, width);
                    self.icons.paint_alpha(
                        Icon::Close,
                        cr[0] + (cr[2] - 10.0) / 2.0,
                        cr[1] + (cr[3] - 10.0) / 2.0,
                        10.0,
                        icon_col,
                        ca,
                        false,
                        scale,
                        layer,
                        width,
                    );
                }
            }
        }
    }
}
