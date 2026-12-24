//! Paints the Select, the DropdownMenu, the grow Menu and the highlight of list rows.

use super::*;
use crate::widgets::island::RowInk;

impl Ui {
    pub(super) fn paint_select(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Select {
            id,
            label_run,
            label_at,
            control,
            panel,
            value_run,
            options,
            hints,
            hovered: _,
            dark,
            text_colour,
            label_colour,
            ..
        } = item
        else {
            return;
        };
        if let Some(run) = label_run {
            self.fonts.paint(
                run,
                label_at[0] - shift[0],
                label_at[1] - shift[1] + run.ascent,
                scale,
                *label_colour,
                1.0,
                layer,
                width,
            );
        }
        let (ctrl_off, ctrl_scale, shadow, ride_y, opt_states) = {
            let state = self.selects.entry(*id).or_default();
            let (off, sc) = state
                .popup
                .control_transform(*control, *panel, SELECT_PANEL_RADIUS);
            let shadow = state
                .popup
                .panel_shadow(*control, *panel, SELECT_PANEL_RADIUS);
            let ride_y = state
                .popup
                .list_ride_y(*control, *panel, SELECT_PANEL_RADIUS);
            let opt_states: Vec<(f32, f32)> = (0..options.len())
                .map(|idx| state.popup.option_state(idx))
                .collect();
            (off, sc, shadow, ride_y, opt_states)
        };
        // Paint the popup's soft card drop shadow under the emerging/detached list.
        if let Some((rect, radius, alpha)) = shadow {
            let srect = [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
            clear_rounded_rect(srect, radius, alpha, scale, layer, width);
            popup_shadow(srect, radius, alpha, *dark, scale, layer, width);
        }
        // Paint the control's label and chevron, moving and scaling with the glass.
        let ctrl_moving = ctrl_off[0].abs() > 0.01
            || ctrl_off[1].abs() > 0.01
            || (ctrl_scale[0] - 1.0).abs() > 1e-4
            || (ctrl_scale[1] - 1.0).abs() > 1e-4;
        let paint_ctrl = |fonts: &mut Fonts, c: [f32; 4], dst: &mut [[f32; 4]], w: usize| {
            let baseline = c[1] + (c[3] - value_run.height()) / 2.0 + value_run.ascent;
            fonts.paint(
                value_run,
                c[0] + SELECT_PAD_LEFT,
                baseline,
                scale,
                *text_colour,
                1.0,
                dst,
                w,
            );
            let chev_x = c[0] + c[2] - SELECT_PAD_RIGHT - 16.0;
            let chev_y = c[1] + (c[3] - 16.0) / 2.0;
            paint_chevron(chev_x, chev_y, 16.0, *text_colour, 0.6, scale, dst, w);
        };
        if ctrl_moving {
            let pad = 2.0;
            let lw = ((control[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let lh = ((control[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let mut local = vec![[0.0f32; 4]; lw * lh];
            paint_ctrl(
                &mut self.fonts,
                [pad, pad, control[2], control[3]],
                &mut local,
                lw,
            );
            let dst_body = [
                control[0] - shift[0],
                control[1] - shift[1],
                control[2],
                control[3],
            ];
            blit_transformed(
                &local, lw, lh, pad, dst_body, ctrl_off, ctrl_scale, scale, layer, width,
            );
        } else {
            paint_ctrl(
                &mut self.fonts,
                [
                    control[0] - shift[0],
                    control[1] - shift[1],
                    control[2],
                    control[3],
                ],
                layer,
                width,
            );
        }
        // Paint visible options with stagger opacity, 6 px rise, and hover pill.
        let opt_rects = select_option_rects(*panel, options.len());
        for ((idx, (run, disabled)), rect) in options.iter().enumerate().zip(opt_rects) {
            let (op, dy) = opt_states[idx];
            if op <= 0.004 {
                continue;
            }
            let alpha = if *disabled { op * 0.4 } else { op };
            let oy = dy + ride_y;
            let hl = self.selects.get(id).map(|s| s.hl).unwrap_or_default();
            let mut ink = RowInk::Plain;
            if hl.shown().is_some_and(|(r, _)| r == idx) && !*disabled {
                let ride = |r: [f32; 4], y: f32| [r[0], r[1] + y, r[2], r[3]];
                let inner = ride(agentwm_gfx::design::inset(*panel, SELECT_PANEL_PAD), ride_y);
                let keyed = self.paint_highlight(
                    *id,
                    &hl,
                    ride(rect, oy),
                    ride(rect, ride_y),
                    inner,
                    *dark,
                    op,
                    shift,
                    scale,
                    layer,
                    width,
                );
                ink = if keyed { RowInk::Selected } else { RowInk::Lit };
            }
            let word = match ink {
                RowInk::Selected => Tokens::for_dark(*dark).text,
                _ => *text_colour,
            };
            let baseline = rect[1] - shift[1] + oy + (rect[3] - run.height()) / 2.0 + run.ascent;
            self.fonts.paint(
                run,
                rect[0] - shift[0] + SELECT_OPTION_PAD_X,
                baseline,
                scale,
                word,
                alpha,
                layer,
                width,
            );
            if let Some(Some(h)) = hints.get(idx) {
                let hb = rect[1] - shift[1] + oy + (rect[3] - h.height()) / 2.0 + h.ascent;
                self.fonts.paint(
                    h,
                    rect[0] - shift[0] + rect[2] - SELECT_OPTION_PAD_X - h.width,
                    hb,
                    scale,
                    ink.hint(*dark, *text_colour),
                    alpha,
                    layer,
                    width,
                );
            }
        }
    }

    pub(super) fn paint_dropdown_menu(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::DropdownMenu {
            id,
            control,
            panel,
            label_run,
            rows,
            hovered: _,
            dark,
            text_colour,
        } = item
        else {
            return;
        };
        let (ctrl_off, ctrl_scale, shadow, ride_y, row_states) = {
            let state = self.menus.entry(*id).or_default();
            let (off, sc) = state
                .popup
                .control_transform(*control, *panel, SELECT_PANEL_RADIUS);
            let shadow = state
                .popup
                .panel_shadow(*control, *panel, SELECT_PANEL_RADIUS);
            let ride_y = state
                .popup
                .list_ride_y(*control, *panel, SELECT_PANEL_RADIUS);
            let row_states: Vec<(f32, f32)> = (0..rows.len())
                .map(|idx| state.popup.option_state(idx))
                .collect();
            (off, sc, shadow, ride_y, row_states)
        };
        if let Some((rect, radius, alpha)) = shadow {
            let srect = [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
            clear_rounded_rect(srect, radius, alpha, scale, layer, width);
            popup_shadow(srect, radius, alpha, *dark, scale, layer, width);
        }
        let ctrl_moving = ctrl_off[0].abs() > 0.01
            || ctrl_off[1].abs() > 0.01
            || (ctrl_scale[0] - 1.0).abs() > 1e-4
            || (ctrl_scale[1] - 1.0).abs() > 1e-4;
        let paint_ctrl =
            |fonts: &mut Fonts, icons: &mut Icons, c: [f32; 4], dst: &mut [[f32; 4]], w: usize| {
                let content_w = label_run.width + 8.0 + 16.0;
                let start_x = c[0] + (c[2] - content_w) / 2.0;
                let baseline = c[1] + (c[3] - label_run.height()) / 2.0 + label_run.ascent;
                fonts.paint(
                    label_run,
                    start_x,
                    baseline,
                    scale,
                    *text_colour,
                    1.0,
                    dst,
                    w,
                );
                icons.paint_alpha(
                    Icon::ChevronDown,
                    start_x + label_run.width + 8.0,
                    c[1] + (c[3] - 16.0) / 2.0,
                    16.0,
                    *text_colour,
                    0.6,
                    false,
                    scale,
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
                &mut local,
                lw,
            );
            let dst_body = [
                control[0] - shift[0],
                control[1] - shift[1],
                control[2],
                control[3],
            ];
            blit_transformed(
                &local, lw, lh, pad, dst_body, ctrl_off, ctrl_scale, scale, layer, width,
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
                layer,
                width,
            );
        }
        let red = Colour::DESTRUCTIVE.pick(*dark);
        for (idx, row) in rows.iter().enumerate() {
            let (op, dy) = row_states[idx];
            if op <= 0.004 {
                continue;
            }
            let oy = dy + ride_y;
            match row {
                MenuRow::Action {
                    icon,
                    run,
                    destructive,
                    disabled,
                    rect,
                } => {
                    let mut col = if *destructive { red } else { *text_colour };
                    let hl = self.menus.get(id).map(|s| s.hl).unwrap_or_default();
                    if hl.shown().is_some_and(|(r, _)| r == idx) && !*disabled {
                        let ride = |r: [f32; 4], y: f32| [r[0], r[1] + y, r[2], r[3]];
                        let inner =
                            ride(agentwm_gfx::design::inset(*panel, SELECT_PANEL_PAD), ride_y);
                        let keyed = self.paint_highlight(
                            *id,
                            &hl,
                            ride(*rect, oy),
                            ride(*rect, ride_y),
                            inner,
                            *dark,
                            op,
                            shift,
                            scale,
                            layer,
                            width,
                        );
                        if keyed && !*destructive {
                            col = Tokens::for_dark(*dark).text;
                        }
                    }
                    let alpha = if *disabled { op * 0.4 } else { op };
                    let mut tx = rect[0] - shift[0] + SELECT_OPTION_PAD_X;
                    if let Some(ic) = icon {
                        self.icons.paint_alpha(
                            *ic,
                            tx,
                            rect[1] - shift[1] + oy + (rect[3] - 16.0) / 2.0,
                            16.0,
                            col,
                            alpha,
                            false,
                            scale,
                            layer,
                            width,
                        );
                        tx += 16.0 + 10.0;
                    }
                    let baseline =
                        rect[1] - shift[1] + oy + (rect[3] - run.height()) / 2.0 + run.ascent;
                    self.fonts
                        .paint(run, tx, baseline, scale, col, alpha, layer, width);
                }
                MenuRow::Separator { rect } => {
                    fill_alpha(
                        [
                            rect[0] - shift[0] + SELECT_OPTION_PAD_X,
                            rect[1] - shift[1] + oy + 4.0,
                            (rect[2] - 2.0 * SELECT_OPTION_PAD_X).max(0.0),
                            1.0,
                        ],
                        0.0,
                        *text_colour,
                        0.15 * op,
                        scale,
                        layer,
                        width,
                    );
                }
            }
        }
    }

    pub(super) fn paint_grow_menu(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::Menu {
            id,
            icon,
            control,
            panel,
            rows,
            hovered: _,
            dark,
            text_colour,
        } = item
        else {
            return;
        };
        let (ctrl_off, ctrl_scale, label_op, shadow, cv) = {
            let state = self.grow_menus.entry(*id).or_default();
            let (off, sc) = state
                .popup
                .control_transform(*control, *panel, SELECT_PANEL_RADIUS);
            let label_op = state
                .popup
                .label_opacity(*control, *panel, SELECT_PANEL_RADIUS);
            let shadow = state
                .popup
                .panel_shadow(*control, *panel, SELECT_PANEL_RADIUS);
            let cv = state
                .popup
                .content_view(*control, *panel, SELECT_PANEL_RADIUS, 0.0);
            (off, sc, label_op, shadow, cv)
        };
        if let Some((rect, radius, alpha)) = shadow {
            let srect = [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
            clear_rounded_rect(srect, radius, alpha, scale, layer, width);
            popup_shadow(srect, radius, alpha, *dark, scale, layer, width);
        }
        if label_op > 0.004 {
            let ctrl_moving = ctrl_off[0].abs() > 0.01
                || ctrl_off[1].abs() > 0.01
                || (ctrl_scale[0] - 1.0).abs() > 1e-4
                || (ctrl_scale[1] - 1.0).abs() > 1e-4;
            if ctrl_moving {
                let pad = 2.0;
                let lw = ((control[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                let lh = ((control[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                let mut local = vec![[0.0f32; 4]; lw * lh];
                self.icons.paint_alpha(
                    *icon,
                    pad + (control[2] - 20.0) / 2.0,
                    pad + (control[3] - 20.0) / 2.0,
                    20.0,
                    *text_colour,
                    1.0,
                    false,
                    scale,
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
                self.icons.paint_alpha(
                    *icon,
                    control[0] - shift[0] + (control[2] - 20.0) / 2.0,
                    control[1] - shift[1] + (control[3] - 20.0) / 2.0,
                    20.0,
                    *text_colour,
                    label_op,
                    false,
                    scale,
                    layer,
                    width,
                );
            }
        }
        if cv.opacity > 0.004 {
            let red = Colour::DESTRUCTIVE.pick(*dark);
            let grow_hl = self.grow_menus.get(id).map(|s| s.hl).unwrap_or_default();
            let picked = Tokens::for_dark(*dark).text;
            let paint_rows = |fonts: &mut Fonts,
                              icons: &mut Icons,
                              origin: [f32; 2],
                              op: f32,
                              dst: &mut [[f32; 4]],
                              w: usize| {
                for (idx, row) in rows.iter().enumerate() {
                    match row {
                        MenuRow::Action {
                            icon: ic,
                            run,
                            destructive,
                            disabled,
                            rect,
                        } => {
                            let rx = origin[0] + (rect[0] - panel[0]);
                            let ry = origin[1] + (rect[1] - panel[1]);
                            let mut col = if *destructive { red } else { *text_colour };
                            let alpha = if *disabled { op * 0.4 } else { op };
                            if grow_hl.shown().is_some_and(|(r, _)| r == idx) && !*disabled {
                                let row = [rx, ry, rect[2], rect[3]];
                                let inner = agentwm_gfx::design::inset(
                                    [origin[0], origin[1], panel[2], panel[3]],
                                    SELECT_PANEL_PAD,
                                );
                                if let Some((r, c, a, keyed)) =
                                    highlight_fill(&grow_hl, row, row, inner, *dark, op)
                                {
                                    fill_alpha(
                                        r,
                                        SELECT_OPTION_RADIUS.min(r[3] / 2.0),
                                        c,
                                        a,
                                        scale,
                                        dst,
                                        w,
                                    );
                                    if keyed && !*destructive {
                                        col = picked;
                                    }
                                }
                            }
                            let mut tx = rx + SELECT_OPTION_PAD_X;
                            if let Some(ic) = ic {
                                icons.paint_alpha(
                                    *ic,
                                    tx,
                                    ry + (rect[3] - 16.0) / 2.0,
                                    16.0,
                                    col,
                                    alpha,
                                    false,
                                    scale,
                                    dst,
                                    w,
                                );
                                tx += 16.0 + 10.0;
                            }
                            let baseline = ry + (rect[3] - run.height()) / 2.0 + run.ascent;
                            fonts.paint(run, tx, baseline, scale, col, alpha, dst, w);
                        }
                        MenuRow::Separator { rect } => {
                            let rx = origin[0] + (rect[0] - panel[0]);
                            let ry = origin[1] + (rect[1] - panel[1]);
                            fill_alpha(
                                [
                                    rx + SELECT_OPTION_PAD_X,
                                    ry + 4.0,
                                    (rect[2] - 2.0 * SELECT_OPTION_PAD_X).max(0.0),
                                    1.0,
                                ],
                                0.0,
                                *text_colour,
                                0.15 * op,
                                scale,
                                dst,
                                w,
                            );
                        }
                    }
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
                paint_rows(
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
                paint_rows(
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
}

/// A list row's highlight fill as docs/TASARIM.md has it: `row` as drawn now, kept inside its
/// `slot` and the container's inset rect `inner`; the neutral selection when the keyboard put
/// it there, a stronger neutral when pressed, else the neutral highlight. `fade` is the row's
/// own opacity.
/// Gives the rect, colour and opacity, and whether it is the selection (its words
/// take `Tokens::text`).
pub fn highlight_fill(
    hl: &agentwm_gfx::design::Highlight,
    row: [f32; 4],
    slot: [f32; 4],
    inner: [f32; 4],
    dark: f32,
    fade: f32,
) -> Option<([f32; 4], Rgb, f32, bool)> {
    let rect = agentwm_gfx::design::clip_highlight(row, slot, inner)?;
    let tokens = Tokens::for_dark(dark);
    let keyed = hl.reached == agentwm_gfx::design::Reached::Keyboard;
    let (colour, alpha) = if keyed {
        (tokens.selection.color, tokens.selection.alpha)
    } else if hl.pressed {
        let ink = tokens.highlight_pressed();
        (ink.color, ink.alpha)
    } else {
        (tokens.highlight.color, tokens.highlight.alpha)
    };
    let a = alpha * hl.alpha * fade;
    (a > 0.004).then_some((rect, colour, a, keyed))
}

impl Ui {
    /// Paints a list row's highlight (see [`highlight_fill`]) shifted by `shift`, and notes it
    /// for the design tests. True if it is the selection.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_highlight(
        &mut self,
        list: u32,
        hl: &agentwm_gfx::design::Highlight,
        row: [f32; 4],
        slot: [f32; 4],
        inner: [f32; 4],
        dark: f32,
        fade: f32,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) -> bool {
        let Some((rect, colour, alpha, keyed)) = highlight_fill(hl, row, slot, inner, dark, fade)
        else {
            return false;
        };
        self.painted_highlights.push(PaintedHighlight {
            list,
            rect,
            inner,
            slot,
            colour,
            alpha,
        });
        fill_alpha(
            [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]],
            SELECT_OPTION_RADIUS.min(rect[3] / 2.0),
            colour,
            alpha,
            scale,
            layer,
            width,
        );
        keyed
    }
}
