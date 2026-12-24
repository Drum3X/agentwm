//! Paints the Input and the Search.

use super::*;
use crate::widgets::island::RowInk;

impl Ui {
    pub(super) fn paint_input(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Input {
            id,
            rect,
            size,
            start_icon,
            placeholder,
            text_colour,
            ..
        } = item
        else {
            return;
        };
        let (h, pad, font, icon_sz) = input_metrics(*size);
        let [x, y, w, _] = *rect;
        let sx = x - shift[0];
        let sy = y - shift[1];
        let (value, prefix, selected_all, droplets, body_w, show_caret) = match self.inputs.get(id)
        {
            Some(st) => (
                st.buf.text.clone(),
                st.buf.prefix().to_string(),
                st.buf.selected_all,
                st.field.droplet_placements(*rect, h),
                st.field.body_width(w, h),
                self.focused == Some(*id) && st.blink < 0.55,
            ),
            None => (String::new(), String::new(), false, Vec::new(), w, false),
        };
        let mut tx = sx + pad;
        if let Some(ic) = start_icon {
            self.icons.paint_alpha(
                *ic,
                tx,
                sy + (h - icon_sz) / 2.0,
                icon_sz,
                *text_colour,
                0.6,
                false,
                scale,
                layer,
                width,
            );
            tx += icon_sz + 8.0;
        }
        let text_str = if value.is_empty() {
            placeholder.as_str()
        } else {
            value.as_str()
        };
        let alpha = if value.is_empty() { 0.45 } else { 1.0 };
        let weight = if value.is_empty() { 400 } else { 500 };
        let run = self.fonts.shape(text_str, &Style::new(font, weight));
        let baseline = sy + (h - run.height()) / 2.0 + run.ascent;
        let max_text_x = sx + body_w - pad;
        let avail_w = (max_text_x - tx).max(0.0);
        let caret_w = if prefix.is_empty() {
            0.0
        } else {
            self.fonts.shape(&prefix, &Style::new(font, weight)).width
        };
        let scroll_x = if !value.is_empty() && caret_w > avail_w - 2.0 {
            (caret_w - (avail_w - 2.0)).max(0.0)
        } else {
            0.0
        };
        let text_clip = [tx, sy, avail_w, h];
        if selected_all && !value.is_empty() {
            let sel_w = run.width.min(avail_w);
            fill_alpha(
                [
                    tx - 2.0,
                    sy + (h - font * 1.25) / 2.0,
                    sel_w + 4.0,
                    font * 1.25,
                ],
                4.0,
                [10.0 / 255.0, 132.0 / 255.0, 1.0],
                0.28,
                scale,
                layer,
                width,
            );
        }
        if avail_w > 1.0 {
            self.fonts.paint_clipped(
                &run,
                tx - scroll_x,
                baseline,
                text_clip,
                scale,
                *text_colour,
                alpha,
                layer,
                width,
            );
        }
        if show_caret && !selected_all && avail_w > 1.0 {
            let cx = (tx + caret_w - scroll_x + 1.0).clamp(tx, max_text_x);
            fill_alpha(
                [cx, sy + (h - font * 1.15) / 2.0, 1.5, font * 1.15],
                0.75,
                *text_colour,
                0.85,
                scale,
                layer,
                width,
            );
        }
        if let Some(d) = droplets.first()
            && d.icon_opacity > 0.004
        {
            let sz = (icon_sz * d.icon_scale).max(4.0);
            self.icons.paint_alpha(
                Icon::Close,
                d.center[0] - shift[0] - sz / 2.0,
                d.center[1] - shift[1] - sz / 2.0,
                sz,
                *text_colour,
                d.icon_opacity * 0.75,
                false,
                scale,
                layer,
                width,
            );
        }
    }

    pub(super) fn paint_search(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Search {
            id,
            rect,
            placeholder,
            layers,
            limit,
            dark,
            text_colour,
            ..
        } = item
        else {
            return;
        };
        let [x, y, w, row_h] = *rect;
        let sx = x - shift[0];
        let sy = y - shift[1];
        let (
            query,
            prefix,
            selected_all,
            active_layer,
            droplets,
            body_w,
            cur_h,
            _highlighted,
            last_opened,
            last_results,
            show_caret,
        ) = match self.searches.get(id) {
            Some(st) => (
                st.buf.text.clone(),
                st.buf.prefix().to_string(),
                st.buf.selected_all,
                st.active_layer,
                st.field.droplet_placements(*rect, row_h),
                st.field.body_width(w, row_h),
                st.field.current_height(),
                st.highlighted,
                st.last_opened.clone(),
                st.last_results.clone(),
                self.focused == Some(*id) && st.blink < 0.55,
            ),
            None => (
                String::new(),
                String::new(),
                false,
                None,
                Vec::new(),
                w,
                row_h,
                0,
                None,
                Vec::new(),
                false,
            ),
        };
        // Magnifying glass icon.
        let mut tx = sx + 16.0;
        self.icons.paint_alpha(
            Icon::Search,
            tx,
            sy + (row_h - 18.0) / 2.0,
            18.0,
            *text_colour,
            0.6,
            false,
            scale,
            layer,
            width,
        );
        tx += 18.0 + 10.0;
        // Active layer chip when filtered to one layer.
        if let Some(l_idx) = active_layer
            && let Some(lay) = layers.get(l_idx)
        {
            let chip_run = self.fonts.shape(&lay.label, &text_style(ts::CALLOUT, 500));
            let chip_w = 10.0 + 14.0 + 6.0 + chip_run.width + 10.0;
            let chip_h = 26.0;
            let chip_y = sy + (row_h - chip_h) / 2.0;
            fill_alpha(
                [tx, chip_y, chip_w, chip_h],
                chip_h / 2.0,
                *text_colour,
                0.12,
                scale,
                layer,
                width,
            );
            self.icons.paint_alpha(
                lay.icon,
                tx + 10.0,
                chip_y + (chip_h - 14.0) / 2.0,
                14.0,
                *text_colour,
                0.85,
                false,
                scale,
                layer,
                width,
            );
            self.fonts.paint(
                &chip_run,
                tx + 10.0 + 14.0 + 6.0,
                chip_y + (chip_h - chip_run.height()) / 2.0 + chip_run.ascent,
                scale,
                *text_colour,
                0.9,
                layer,
                width,
            );
            tx += chip_w + 8.0;
        }
        let results = search_results(layers, &query, active_layer, *limit);
        let shown_placeholder = match &last_opened {
            Some(name) if query.is_empty() && active_layer.is_none() => {
                format!("Opened {name}. {placeholder}")
            }
            _ => placeholder.clone(),
        };
        let font = ts::TITLE3.size;
        let max_text_x = sx + body_w - 14.0;
        let avail_w = (max_text_x - tx).max(0.0);
        let text_clip = [tx, sy, avail_w, row_h];
        if query.is_empty() {
            if avail_w > 1.0 {
                let run = self.fonts.shape(&shown_placeholder, &Style::new(font, 400));
                let baseline = sy + (row_h - run.height()) / 2.0 + run.ascent;
                self.fonts.paint_clipped(
                    &run,
                    tx,
                    baseline,
                    text_clip,
                    scale,
                    *text_colour,
                    0.45,
                    layer,
                    width,
                );
                if show_caret {
                    fill_alpha(
                        [tx, sy + (row_h - 18.0) / 2.0, 1.5, 18.0],
                        0.75,
                        *text_colour,
                        0.85,
                        scale,
                        layer,
                        width,
                    );
                }
            }
        } else {
            let qrun = self.fonts.shape(&query, &Style::new(font, 500));
            let baseline = sy + (row_h - qrun.height()) / 2.0 + qrun.ascent;
            let caret_w = if prefix.is_empty() {
                0.0
            } else {
                self.fonts.shape(&prefix, &Style::new(font, 500)).width
            };
            let scroll_x = if caret_w > avail_w - 2.0 {
                (caret_w - (avail_w - 2.0)).max(0.0)
            } else {
                0.0
            };
            if selected_all && avail_w > 1.0 {
                fill_alpha(
                    [
                        tx - 2.0,
                        sy + (row_h - font * 1.25) / 2.0,
                        qrun.width.min(avail_w) + 4.0,
                        font * 1.25,
                    ],
                    4.0,
                    [10.0 / 255.0, 132.0 / 255.0, 1.0],
                    0.28,
                    scale,
                    layer,
                    width,
                );
            }
            if avail_w > 1.0 {
                self.fonts.paint_clipped(
                    &qrun,
                    tx - scroll_x,
                    baseline,
                    text_clip,
                    scale,
                    *text_colour,
                    1.0,
                    layer,
                    width,
                );
            }
            if show_caret && !selected_all && avail_w > 1.0 {
                let cx = (tx + caret_w - scroll_x + 1.0).clamp(tx, max_text_x);
                fill_alpha(
                    [cx, sy + (row_h - 18.0) / 2.0, 1.5, 18.0],
                    0.75,
                    *text_colour,
                    0.85,
                    scale,
                    layer,
                    width,
                );
            }
            // Inline ghost completion from the top match (char-safe & fold_search).
            if avail_w > 1.0
                && let Some((first, _)) = results.first()
            {
                let q_chars = query.chars().count();
                let prefix_match: String = first.label.chars().take(q_chars).collect();
                if fold_search(&prefix_match) == fold_search(&query) {
                    let rest: String = first.label.chars().skip(q_chars).collect();
                    if !rest.is_empty() {
                        let rrun = self.fonts.shape(&rest, &Style::new(font, 400));
                        self.fonts.paint_clipped(
                            &rrun,
                            tx - scroll_x + qrun.width,
                            baseline,
                            text_clip,
                            scale,
                            *text_colour,
                            0.35,
                            layer,
                            width,
                        );
                    }
                }
            }
        }
        // Budding layer droplets' icons.
        for (i, d) in droplets.iter().enumerate() {
            if d.icon_opacity <= 0.004 {
                continue;
            }
            if let Some(lay) = layers.get(i) {
                let sz = (18.0 * d.icon_scale).max(4.0);
                self.icons.paint_alpha(
                    lay.icon,
                    d.center[0] - shift[0] - sz / 2.0,
                    d.center[1] - shift[1] - sz / 2.0,
                    sz,
                    *text_colour,
                    d.icon_opacity * 0.85,
                    false,
                    scale,
                    layer,
                    width,
                );
            }
        }
        // Results list inside the expanded single glass body (kept clipped while closing).
        let show_list = !query.is_empty() || active_layer.is_some();
        if cur_h > row_h + 12.0 {
            let list_alpha = ((cur_h - row_h - 12.0) / 36.0).clamp(0.0, 1.0);
            clear_rounded_rect(
                [sx, sy + row_h, w, (cur_h - row_h).max(0.0)],
                agentwm_gfx::design::LIST_RADIUS,
                list_alpha,
                scale,
                layer,
                width,
            );
            let list_clip = [
                sx + agentwm_gfx::design::LIST_INSET,
                sy + row_h + 1.0,
                (w - 2.0 * agentwm_gfx::design::LIST_INSET).max(0.0),
                (cur_h - row_h - 5.0).max(0.0),
            ];
            // Subtle hairline separator under the search row.
            fill_alpha(
                [sx + 14.0, sy + row_h, (w - 28.0).max(0.0), 1.0],
                0.0,
                *text_colour,
                0.12 * list_alpha,
                scale,
                layer,
                width,
            );
            let list_y0 = sy + row_h + agentwm_gfx::design::LIST_INSET;
            let rows_to_draw: Vec<(String, Option<String>, Icon)> = if show_list {
                results
                    .iter()
                    .map(|(res, lay)| (res.label.clone(), res.description.clone(), lay.icon))
                    .collect()
            } else {
                last_results
            };
            if rows_to_draw.is_empty() {
                let erun = self.fonts.shape("No results", &text_style(ts::BODY, 400));
                self.fonts.paint_clipped(
                    &erun,
                    sx + (w - erun.width) / 2.0,
                    list_y0 + (SEARCH_ROW_H - erun.height()) / 2.0 + erun.ascent,
                    list_clip,
                    scale,
                    *text_colour,
                    0.5 * list_alpha,
                    layer,
                    width,
                );
            } else {
                let shl = self.searches.get(id).map(|s| s.hl).unwrap_or_default();
                let inset = agentwm_gfx::design::LIST_INSET;
                let inner = [
                    sx + inset,
                    list_y0,
                    (w - 2.0 * inset).max(0.0),
                    (sy + cur_h - inset - list_y0).max(0.0),
                ];
                for (idx, (label, desc, icon)) in rows_to_draw.iter().enumerate() {
                    let ry = list_y0 + idx as f32 * SEARCH_ROW_H;
                    if ry >= sy + cur_h - inset {
                        break;
                    }
                    let row = [sx + inset, ry, (w - 2.0 * inset).max(0.0), SEARCH_ROW_H];
                    let ink = if !shl.shown().is_some_and(|(r, _)| r == idx) {
                        RowInk::Plain
                    } else if self.paint_highlight(
                        *id, &shl, row, row, inner, *dark, list_alpha, [0.0; 2], scale, layer,
                        width,
                    ) {
                        RowInk::Selected
                    } else {
                        RowInk::Lit
                    };
                    let desc_colour = ink.hint(*dark, *text_colour);
                    let text_colour = match ink {
                        RowInk::Selected => &desc_colour,
                        _ => text_colour,
                    };
                    if ry + (SEARCH_ROW_H + 16.0) / 2.0 <= sy + cur_h - 4.0 {
                        self.icons.paint_alpha(
                            *icon,
                            sx + 16.0,
                            ry + (SEARCH_ROW_H - 16.0) / 2.0,
                            16.0,
                            *text_colour,
                            0.7 * list_alpha,
                            false,
                            scale,
                            layer,
                            width,
                        );
                    }
                    let lrun = self.fonts.shape(label, &text_style(ts::BODY, 500));
                    let lbase = ry + (SEARCH_ROW_H - lrun.height()) / 2.0 + lrun.ascent;
                    self.fonts.paint_clipped(
                        &lrun,
                        sx + 42.0,
                        lbase,
                        list_clip,
                        scale,
                        *text_colour,
                        list_alpha,
                        layer,
                        width,
                    );
                    if let Some(desc) = desc {
                        let drun = self.fonts.shape(desc, &text_style(ts::SUBHEADLINE, 400));
                        self.fonts.paint_clipped(
                            &drun,
                            sx + w - 16.0 - drun.width,
                            ry + (SEARCH_ROW_H - drun.height()) / 2.0 + drun.ascent,
                            list_clip,
                            scale,
                            desc_colour,
                            list_alpha,
                            layer,
                            width,
                        );
                    }
                }
            }
        }
    }
}
