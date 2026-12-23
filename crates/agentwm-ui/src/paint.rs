use agentwm_gfx::liquid::overlay::{dialog as dialog_tune, toast as toast_tune};
use agentwm_text::{Fonts, Run, Style};

use crate::icons::{Icon, Icons};
use crate::widgets::action_button::paint_focus_ring;
use crate::*;

pub(crate) use crate::shadow::{card_shadow, popup_shadow};
use crate::state::*;

impl Ui {
    /// Draws the base (non-overlay) text and icons of `items` into `layer` (premultiplied RGBA,
    /// `width` device pixels a row) at `scale`.
    pub fn paint(&mut self, items: &[Item], scale: f32, layer: &mut [[f32; 4]], width: usize) {
        self.painted_highlights.clear();
        self.paint_shifted(items, [0.0, 0.0], scale, layer, width, false);
    }

    /// Draws the front layer that lies above `over: true` glass (a Tabs lens's crisp selected
    /// label as the lens frosts back into its resting pill). Returns `true` if anything was drawn.
    pub fn paint_front(
        &mut self,
        items: &[Item],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) -> bool {
        let mut drew = false;
        let height = layer.len() / width.max(1);
        for item in items {
            if let Item::SlideToConfirm { id, rect, dark, .. } = item
                && let Some(st) = self.slides.get(id)
            {
                drew |= st.paint_front(&mut self.icons, *rect, *dark, scale, layer, width);
                continue;
            }
            let Item::Tabs {
                id,
                track,
                options,
                dark,
                ..
            } = item
            else {
                continue;
            };
            let Some((frost, pill)) = self.tabs.get(id).and_then(|t| t.front_layer(*track)) else {
                continue;
            };
            let selected_col = Colour::TEXT.pick(*dark);
            let mut tmp = vec![[0.0f32; 4]; layer.len()];
            for (run, rect) in options {
                let tx = rect[0] + (rect[2] - run.width) / 2.0;
                let baseline = rect[1] + (rect[3] - run.height()) / 2.0 + run.ascent;
                self.fonts.paint(
                    run,
                    tx,
                    baseline,
                    scale,
                    selected_col,
                    frost,
                    &mut tmp,
                    width,
                );
            }
            let [px, py, pw, ph] = pill;
            let r = (ph / 2.0).min(pw / 2.0);
            let x0 = (px * scale).floor().max(0.0) as usize;
            let y0 = (py * scale).floor().max(0.0) as usize;
            let x1 = (((px + pw) * scale).ceil().max(0.0) as usize).min(width);
            let y1 = (((py + ph) * scale).ceil().max(0.0) as usize).min(height);
            for yy in y0..y1 {
                let ly = (yy as f32 + 0.5) / scale;
                let qy = (ly - (py + ph / 2.0)).abs() - (ph / 2.0 - r);
                for xx in x0..x1 {
                    let s = tmp[yy * width + xx];
                    if s[3] <= 0.0 {
                        continue;
                    }
                    let lx = (xx as f32 + 0.5) / scale;
                    let qx = (lx - (px + pw / 2.0)).abs() - (pw / 2.0 - r);
                    let d = if qx > 0.0 && qy > 0.0 {
                        (qx * qx + qy * qy).sqrt() - r
                    } else {
                        qx.max(qy) - r
                    } * scale;
                    let cover = (0.5 - d).clamp(0.0, 1.0);
                    if cover <= 0.0 {
                        continue;
                    }
                    let p = &mut layer[yy * width + xx];
                    let sa = s[3] * cover;
                    for c in 0..3 {
                        p[c] = s[c] * cover + p[c] * (1.0 - sa);
                    }
                    p[3] = sa + p[3] * (1.0 - sa);
                    drew = true;
                }
            }
        }
        let has_overlays = items.iter().any(|it| match it {
            Item::Select { id, .. } => self
                .selects
                .get(id)
                .is_some_and(|s| s.popup.goal || s.popup.visible()),
            Item::DropdownMenu { id, .. } => self
                .menus
                .get(id)
                .is_some_and(|s| s.popup.goal || s.popup.visible()),
            Item::Popover { id, .. } => self
                .popovers
                .get(id)
                .is_some_and(|s| s.popup.goal || s.popup.visible()),
            Item::Menu { id, .. } => self
                .grow_menus
                .get(id)
                .is_some_and(|s| s.popup.goal || s.popup.visible()),
            Item::Search { id, rect, .. } => self
                .searches
                .get(id)
                .is_some_and(|s| s.field.current_height() > rect[3] + 1.0),
            Item::Toaster { id, .. } => self
                .toasters
                .get(id)
                .is_some_and(|s| !s.motion.is_empty() || s.motion.header_opacity() > 0.01),
            Item::Dialog { id, .. } => self
                .dialogs
                .get(id)
                .is_some_and(|s| s.motion.visible() && s.motion.opacity() > 0.01),
            _ => false,
        });
        if has_overlays {
            self.paint_shifted(items, [0.0, 0.0], scale, layer, width, true);
            drew = true;
        }
        drew
    }

    /// Plain-mode fallback for [`Item::SlideToConfirm`]: draws the flat white thumb disc, soft
    /// drop shadow, success colour disc, and thumb icon directly onto the main `layer`.
    pub fn paint_slide_plain(
        &mut self,
        items: &[Item],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        for item in items {
            if let Item::SlideToConfirm { id, rect, dark, .. } = item
                && let Some(st) = self.slides.get(id)
            {
                st.paint_plain_thumb(*rect, *dark, scale, layer, width);
                st.paint_front(&mut self.icons, *rect, *dark, scale, layer, width);
            }
        }
    }

    pub(crate) fn paint_shifted(
        &mut self,
        items: &[Item],
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
        overlays: bool,
    ) {
        // When `overlays == false`, paint only base widgets (pass 0); when `overlays == true`,
        // paint hoisted overlays (open popups & expanded Search, then Toaster, then Dialog).
        let pass = if overlays { 1 } else { 0 };
        {
            let mut i = 0;
            while i < items.len() {
                let is_open_popup = match &items[i] {
                    Item::Select { id, .. } => self
                        .selects
                        .get(id)
                        .is_some_and(|s| s.popup.goal || s.popup.visible()),
                    Item::DropdownMenu { id, .. } => self
                        .menus
                        .get(id)
                        .is_some_and(|s| s.popup.goal || s.popup.visible()),
                    Item::Popover { id, .. } => self
                        .popovers
                        .get(id)
                        .is_some_and(|s| s.popup.goal || s.popup.visible()),
                    Item::Menu { id, .. } => self
                        .grow_menus
                        .get(id)
                        .is_some_and(|s| s.popup.goal || s.popup.visible()),
                    Item::Search { id, rect, .. } => self
                        .searches
                        .get(id)
                        .is_some_and(|s| s.field.current_height() > rect[3] + 1.0),
                    _ => false,
                };
                if (pass == 0) == is_open_popup {
                    i += 1;
                    continue;
                }
                match &items[i] {
                    Item::Probe { .. } => {}
                    Item::Island { .. } => {
                        let own = self.paint_island(items, i, shift, scale, layer, width);
                        i += 1 + own;
                        continue;
                    }
                    item @ Item::SelectList { .. } => {
                        self.paint_select_list(item, shift, scale, layer, width)
                    }
                    Item::Text {
                        run,
                        x,
                        baseline,
                        colour,
                        alpha,
                    } => self.fonts.paint(
                        run,
                        *x - shift[0],
                        *baseline - shift[1],
                        scale,
                        *colour,
                        *alpha,
                        layer,
                        width,
                    ),
                    Item::Badge {
                        body,
                        run,
                        fill,
                        ink,
                        offset,
                        ..
                    } => paint_badge(
                        &mut self.fonts,
                        [body[0] - shift[0], body[1] - shift[1], body[2], body[3]],
                        run,
                        *fill,
                        *ink,
                        *offset,
                        scale,
                        layer,
                        width,
                    ),
                    Item::IconButton {
                        id,
                        icon,
                        rect,
                        colour,
                        dark,
                    } => {
                        let r = [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
                        let (hovered, pressed) =
                            self.icon_buttons.get(id).copied().unwrap_or_default();
                        let tokens = Tokens::for_dark(*dark);
                        let ink = if pressed {
                            Some(tokens.highlight_pressed())
                        } else {
                            hovered.then_some(tokens.highlight)
                        };
                        if let Some(ink) = ink {
                            fill_alpha(r, r[2] / 2.0, ink.color, ink.alpha, scale, layer, width);
                        }
                        let s = (r[2] * 0.5).round();
                        self.icons.paint(
                            *icon,
                            r[0] + (r[2] - s) / 2.0,
                            r[1] + (r[3] - s) / 2.0,
                            s,
                            *colour,
                            false,
                            scale,
                            layer,
                            width,
                        );
                    }
                    Item::Icon {
                        icon,
                        at,
                        size,
                        colour,
                        filled,
                    } => self.icons.paint(
                        *icon,
                        at[0] - shift[0],
                        at[1] - shift[1],
                        *size,
                        *colour,
                        *filled,
                        scale,
                        layer,
                        width,
                    ),
                    Item::Fill {
                        rect,
                        radius,
                        colour,
                    } => fill(
                        [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]],
                        *radius,
                        *colour,
                        scale,
                        layer,
                        width,
                    ),
                    Item::Glass {
                        body,
                        radius,
                        material: Material::Card,
                        ..
                    } => card_shadow(
                        [body[0] - shift[0], body[1] - shift[1], body[2], body[3]],
                        radius.unwrap_or(body[3].min(body[2]) / 2.0),
                        scale,
                        layer,
                        width,
                    ),
                    Item::Glass {
                        id, body, children, ..
                    } if *children > 0 => {
                        let ([ox, oy], [sx, sy]) = self
                            .buttons
                            .get(id)
                            .map_or(([0.0; 2], [1.0; 2]), |b| b.transform(*body));
                        let moving = ox.abs() > 0.01
                            || oy.abs() > 0.01
                            || (sx - 1.0).abs() > 1e-4
                            || (sy - 1.0).abs() > 1e-4;
                        if moving {
                            let pad = 2.0;
                            let origin = [body[0] - pad, body[1] - pad];
                            let lw = ((body[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                            let lh = ((body[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                            let mut local = vec![[0.0f32; 4]; lw * lh];
                            let end = (i + 1 + *children).min(items.len());
                            self.paint_shifted(
                                &items[i + 1..end],
                                origin,
                                scale,
                                &mut local,
                                lw,
                                false,
                            );
                            let dst_body =
                                [body[0] - shift[0], body[1] - shift[1], body[2], body[3]];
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
                            i = end;
                            continue;
                        }
                    }
                    Item::Glass { .. } => {}
                    Item::Select {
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
                    } => {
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
                            let (off, sc) = state.popup.control_transform(
                                *control,
                                *panel,
                                SELECT_PANEL_RADIUS,
                            );
                            let shadow =
                                state
                                    .popup
                                    .panel_shadow(*control, *panel, SELECT_PANEL_RADIUS);
                            let ride_y =
                                state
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
                        let paint_ctrl = |fonts: &mut Fonts,
                                          c: [f32; 4],
                                          dst: &mut [[f32; 4]],
                                          w: usize| {
                            let baseline =
                                c[1] + (c[3] - value_run.height()) / 2.0 + value_run.ascent;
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
                                &local, lw, lh, pad, dst_body, ctrl_off, ctrl_scale, scale, layer,
                                width,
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
                        for ((idx, (run, disabled)), rect) in
                            options.iter().enumerate().zip(opt_rects)
                        {
                            let (op, dy) = opt_states[idx];
                            if op <= 0.004 {
                                continue;
                            }
                            let alpha = if *disabled { op * 0.4 } else { op };
                            let oy = dy + ride_y;
                            let hl = self.selects.get(id).map(|s| s.hl).unwrap_or_default();
                            if hl.shown().is_some_and(|(r, _)| r == idx) && !*disabled {
                                let ride = |r: [f32; 4], y: f32| [r[0], r[1] + y, r[2], r[3]];
                                let inner = ride(
                                    agentwm_gfx::design::inset(*panel, SELECT_PANEL_PAD),
                                    ride_y,
                                );
                                self.paint_highlight(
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
                            }
                            let baseline = rect[1] - shift[1]
                                + oy
                                + (rect[3] - run.height()) / 2.0
                                + run.ascent;
                            self.fonts.paint(
                                run,
                                rect[0] - shift[0] + SELECT_OPTION_PAD_X,
                                baseline,
                                scale,
                                *text_colour,
                                alpha,
                                layer,
                                width,
                            );
                            if let Some(Some(h)) = hints.get(idx) {
                                let hb = rect[1] - shift[1]
                                    + oy
                                    + (rect[3] - h.height()) / 2.0
                                    + h.ascent;
                                self.fonts.paint(
                                    h,
                                    rect[0] - shift[0] + rect[2] - SELECT_OPTION_PAD_X - h.width,
                                    hb,
                                    scale,
                                    Tokens::for_dark(*dark).text_secondary,
                                    alpha,
                                    layer,
                                    width,
                                );
                            }
                        }
                    }
                    Item::DropdownMenu {
                        id,
                        control,
                        panel,
                        label_run,
                        rows,
                        hovered: _,
                        dark,
                        text_colour,
                    } => {
                        let (ctrl_off, ctrl_scale, shadow, ride_y, row_states) = {
                            let state = self.menus.entry(*id).or_default();
                            let (off, sc) = state.popup.control_transform(
                                *control,
                                *panel,
                                SELECT_PANEL_RADIUS,
                            );
                            let shadow =
                                state
                                    .popup
                                    .panel_shadow(*control, *panel, SELECT_PANEL_RADIUS);
                            let ride_y =
                                state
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
                        let paint_ctrl = |fonts: &mut Fonts,
                                          icons: &mut Icons,
                                          c: [f32; 4],
                                          dst: &mut [[f32; 4]],
                                          w: usize| {
                            let content_w = label_run.width + 8.0 + 16.0;
                            let start_x = c[0] + (c[2] - content_w) / 2.0;
                            let baseline =
                                c[1] + (c[3] - label_run.height()) / 2.0 + label_run.ascent;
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
                                &local, lw, lh, pad, dst_body, ctrl_off, ctrl_scale, scale, layer,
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
                                    let col = if *destructive { red } else { *text_colour };
                                    let hl = self.menus.get(id).map(|s| s.hl).unwrap_or_default();
                                    if hl.shown().is_some_and(|(r, _)| r == idx) && !*disabled {
                                        let ride =
                                            |r: [f32; 4], y: f32| [r[0], r[1] + y, r[2], r[3]];
                                        let inner = ride(
                                            agentwm_gfx::design::inset(*panel, SELECT_PANEL_PAD),
                                            ride_y,
                                        );
                                        self.paint_highlight(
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
                                    let baseline = rect[1] - shift[1]
                                        + oy
                                        + (rect[3] - run.height()) / 2.0
                                        + run.ascent;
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
                    Item::Tabs {
                        id,
                        track,
                        options,
                        selected,
                        dark,
                    } => {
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
                            let col = [0, 1, 2]
                                .map(|c| muted_col[c] + (active_col[c] - muted_col[c]) * mix_t);
                            let tx = rect[0] - shift[0] + (rect[2] - run.width) / 2.0;
                            let baseline =
                                rect[1] - shift[1] + (rect[3] - run.height()) / 2.0 + run.ascent;
                            self.fonts
                                .paint(run, tx, baseline, scale, col, 1.0, layer, width);
                        }
                    }
                    Item::Popover {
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
                    } => {
                        let (ctrl_off, ctrl_scale, label_op, shadow, cv) = {
                            let state = self.popovers.entry(*id).or_default();
                            let (off, sc) = state.popup.control_transform(
                                *control,
                                *panel,
                                POPOVER_PANEL_RADIUS,
                            );
                            let label_op =
                                state
                                    .popup
                                    .label_opacity(*control, *panel, POPOVER_PANEL_RADIUS);
                            let shadow =
                                state
                                    .popup
                                    .panel_shadow(*control, *panel, POPOVER_PANEL_RADIUS);
                            let cv = state.popup.content_view(
                                *control,
                                *panel,
                                POPOVER_PANEL_RADIUS,
                                POPOVER_PAD,
                            );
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
                            let paint_ctrl =
                                |fonts: &mut Fonts,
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
                                    let baseline = c[1]
                                        + (c[3] - trigger_run.height()) / 2.0
                                        + trigger_run.ascent;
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
                                let lw =
                                    ((control[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                                let lh =
                                    ((control[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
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
                            let paint_card =
                                |fonts: &mut Fonts,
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
                                            op * 0.7,
                                            dst,
                                            w,
                                        );
                                        ty += 20.0;
                                    }
                                    let pill_col = *text_colour;
                                    for (idx, (ic, run, rect)) in actions.iter().enumerate() {
                                        let rx = origin[0] + (rect[0] - panel[0]);
                                        let ry = origin[1] + (rect[1] - panel[1]);
                                        let bg_a =
                                            if *hovered == Some(idx) { 0.15 } else { 0.10 } * op;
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
                                        let baseline =
                                            ry + (rect[3] - run.height()) / 2.0 + run.ascent;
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
                                let shifted_clip = cv.clip.map(|(r, rad)| {
                                    ([r[0] - shift[0], r[1] - shift[1], r[2], r[3]], rad)
                                });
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
                    Item::Menu {
                        id,
                        icon,
                        control,
                        panel,
                        rows,
                        hovered: _,
                        dark,
                        text_colour,
                    } => {
                        let (ctrl_off, ctrl_scale, label_op, shadow, cv) = {
                            let state = self.grow_menus.entry(*id).or_default();
                            let (off, sc) = state.popup.control_transform(
                                *control,
                                *panel,
                                SELECT_PANEL_RADIUS,
                            );
                            let label_op =
                                state
                                    .popup
                                    .label_opacity(*control, *panel, SELECT_PANEL_RADIUS);
                            let shadow =
                                state
                                    .popup
                                    .panel_shadow(*control, *panel, SELECT_PANEL_RADIUS);
                            let cv = state.popup.content_view(
                                *control,
                                *panel,
                                SELECT_PANEL_RADIUS,
                                0.0,
                            );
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
                                let lw =
                                    ((control[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                                let lh =
                                    ((control[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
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
                            let on_selection = Tokens::for_dark(*dark).selection_text;
                            let paint_rows =
                                |fonts: &mut Fonts,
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
                                                let mut col =
                                                    if *destructive { red } else { *text_colour };
                                                let alpha = if *disabled { op * 0.4 } else { op };
                                                if grow_hl.shown().is_some_and(|(r, _)| r == idx)
                                                    && !*disabled
                                                {
                                                    let row = [rx, ry, rect[2], rect[3]];
                                                    let inner = agentwm_gfx::design::inset(
                                                        [origin[0], origin[1], panel[2], panel[3]],
                                                        SELECT_PANEL_PAD,
                                                    );
                                                    if let Some((r, c, a, keyed)) = highlight_fill(
                                                        &grow_hl, row, row, inner, *dark, op,
                                                    ) {
                                                        fill_alpha(
                                                            r,
                                                            SELECT_OPTION_RADIUS.min(r[3] / 2.0),
                                                            c,
                                                            a,
                                                            scale,
                                                            dst,
                                                            w,
                                                        );
                                                        if keyed {
                                                            col = on_selection;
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
                                                let baseline = ry
                                                    + (rect[3] - run.height()) / 2.0
                                                    + run.ascent;
                                                fonts.paint(
                                                    run, tx, baseline, scale, col, alpha, dst, w,
                                                );
                                            }
                                            MenuRow::Separator { rect } => {
                                                let rx = origin[0] + (rect[0] - panel[0]);
                                                let ry = origin[1] + (rect[1] - panel[1]);
                                                fill_alpha(
                                                    [
                                                        rx + SELECT_OPTION_PAD_X,
                                                        ry + 4.0,
                                                        (rect[2] - 2.0 * SELECT_OPTION_PAD_X)
                                                            .max(0.0),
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
                                let shifted_clip = cv.clip.map(|(r, rad)| {
                                    ([r[0] - shift[0], r[1] - shift[1], r[2], r[3]], rad)
                                });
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
                    Item::Control { .. } => {}
                    Item::Input {
                        id,
                        rect,
                        size,
                        start_icon,
                        placeholder,
                        text_colour,
                        ..
                    } => {
                        let (h, pad, font, icon_sz) = input_metrics(*size);
                        let [x, y, w, _] = *rect;
                        let sx = x - shift[0];
                        let sy = y - shift[1];
                        let (value, prefix, selected_all, droplets, body_w, show_caret) =
                            match self.inputs.get(id) {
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
                    Item::Search {
                        id,
                        rect,
                        placeholder,
                        layers,
                        limit,
                        dark,
                        text_colour,
                        ..
                    } => {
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
                            let chip_run =
                                self.fonts.shape(&lay.label, &text_style(ts::CALLOUT, 500));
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
                                let run =
                                    self.fonts.shape(&shown_placeholder, &Style::new(font, 400));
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
                                let prefix_match: String =
                                    first.label.chars().take(q_chars).collect();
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
                                    .map(|(res, lay)| {
                                        (res.label.clone(), res.description.clone(), lay.icon)
                                    })
                                    .collect()
                            } else {
                                last_results
                            };
                            if rows_to_draw.is_empty() {
                                let erun =
                                    self.fonts.shape("No results", &text_style(ts::BODY, 400));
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
                                    let row =
                                        [sx + inset, ry, (w - 2.0 * inset).max(0.0), SEARCH_ROW_H];
                                    let keyed = shl.shown().is_some_and(|(r, _)| r == idx)
                                        && self.paint_highlight(
                                            *id, &shl, row, row, inner, *dark, list_alpha,
                                            [0.0; 2], scale, layer, width,
                                        );
                                    let ink = Tokens::for_dark(*dark).selection_text;
                                    let text_colour = &if keyed { ink } else { *text_colour };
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
                                    let lbase =
                                        ry + (SEARCH_ROW_H - lrun.height()) / 2.0 + lrun.ascent;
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
                                        let drun = self
                                            .fonts
                                            .shape(desc, &text_style(ts::SUBHEADLINE, 400));
                                        self.fonts.paint_clipped(
                                            &drun,
                                            sx + w - 16.0 - drun.width,
                                            ry + (SEARCH_ROW_H - drun.height()) / 2.0 + drun.ascent,
                                            list_clip,
                                            scale,
                                            *text_colour,
                                            0.5 * list_alpha,
                                            layer,
                                            width,
                                        );
                                    }
                                }
                            }
                        }
                    }
                    Item::Dialog {
                        id,
                        trigger_rect,
                        trigger_icon,
                        trigger_label,
                        has_input,
                        text_colour,
                        ..
                    } => {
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
                    Item::Accordion {
                        id,
                        rect,
                        items,
                        body_heights,
                        text_colour,
                        ..
                    } => {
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
                                    qrun_owned = self
                                        .fonts
                                        .shape(&it.question, &text_style(ts::TITLE3, 600));
                                    &qrun_owned
                                }
                            };
                            let qbase =
                                ty + (ACCORDION_HEADER_H - qrun.height()) / 2.0 + qrun.ascent;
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
                            if tile.content_opacity > 0.01 && tile.height > ACCORDION_HEADER_H + 8.0
                            {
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
                                let body_clip =
                                    [sx + 24.0, ty + ACCORDION_HEADER_H, text_w, clip_h];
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
                                        0.70 * tile.content_opacity,
                                        layer,
                                        width,
                                    );
                                    ay += 26.0;
                                }
                            }
                        }
                    }
                    Item::Toaster {
                        id,
                        trigger_rect,
                        trigger_icon,
                        trigger_label,
                        text_colour,
                        ..
                    } => {
                        // Trigger pill content only; floating header + toasts render in the overlay pass.
                        let ([ox, oy], [sx, sy]) =
                            self.toasters.get(id).map_or(([0.0; 2], [1.0; 2]), |st| {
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
                    Item::ActionButton {
                        id,
                        rect,
                        dark,
                        text_colour,
                        ..
                    } => {
                        if let Some(st) = self.actions.get(id) {
                            let shifted =
                                [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
                            st.paint(
                                &mut self.fonts,
                                &mut self.icons,
                                shifted,
                                *text_colour,
                                *dark,
                                self.focused == Some(*id),
                                scale,
                                layer,
                                width,
                            );
                        }
                    }
                    Item::ActionReset {
                        id,
                        rect,
                        label,
                        dark,
                        ..
                    } => {
                        let hovered = self.action_resets.get(id).is_some_and(|s| s.hovered);
                        let t = dark.clamp(0.0, 1.0);
                        let col = if hovered {
                            Colour::TEXT
                        } else {
                            Colour::SECONDARY
                        }
                        .pick(t);
                        let sx = rect[0] - shift[0];
                        let sy = rect[1] - shift[1];
                        self.icons.paint(
                            Icon::RotateCcw,
                            sx,
                            sy + (rect[3] - 14.0) / 2.0,
                            14.0,
                            col,
                            false,
                            scale,
                            layer,
                            width,
                        );
                        let run = self.fonts.shape(label, &text_style(ts::BODY, 400));
                        self.fonts.paint(
                            &run,
                            sx + 14.0 + 6.0,
                            sy + (rect[3] - run.height()) / 2.0 + run.ascent,
                            scale,
                            col,
                            1.0,
                            layer,
                            width,
                        );
                    }
                    Item::SlideToConfirm { id, rect, dark, .. } => {
                        if let Some(st) = self.slides.get(id) {
                            let shifted =
                                [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
                            st.paint(
                                &mut self.fonts,
                                shifted,
                                *dark,
                                self.focused == Some(*id),
                                true,
                                scale,
                                layer,
                                width,
                            );
                        }
                    }
                    Item::PlainButton {
                        id,
                        label,
                        rect,
                        fill: btn_fill,
                        text,
                        style,
                    } => {
                        let [bx, by, bw, bh] =
                            [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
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
                    Item::Counter { id, at, colour } => {
                        if let Some(st) = self.counters.get_mut(id) {
                            st.paint(
                                &mut self.fonts,
                                [at[0] - shift[0], at[1] - shift[1]],
                                *colour,
                                scale,
                                layer,
                                width,
                            );
                        }
                    }
                    Item::DateReel {
                        id,
                        rect,
                        disabled,
                        dark,
                        ..
                    } => {
                        let focused = self.focused == Some(*id);
                        if let Some(st) = self.date_reels.get_mut(id) {
                            let shifted =
                                [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
                            st.paint(
                                &mut self.fonts,
                                shifted,
                                *dark,
                                focused,
                                *disabled,
                                scale,
                                layer,
                                width,
                            );
                        }
                    }
                }
                i += 1;
            }
            if pass == 0
                && let Some(fid) = self.focused
                && self.glass_keyboard_focused == Some(fid)
            {
                for item in items {
                    if let Item::Glass {
                        id, body, material, ..
                    } = item
                        && *id == fid
                        && *material != Material::Card
                    {
                        paint_focus_ring(
                            [body[0] - shift[0], body[1] - shift[1], body[2], body[3]],
                            scale,
                            layer,
                            width,
                        );
                    }
                }
            }
        }
        if !overlays {
            return;
        }
        // Overlay pass 1: floating Toaster headers + toast cards above all base widgets.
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
                    0.70 * co,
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
        // Overlay pass 2: modal Dialog backdrop dim + pane content above everything else.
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
                    0.70 * op,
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

pub(crate) fn shape_truncated(fonts: &mut Fonts, text: &str, style: &Style, max_w: f32) -> Run {
    let full = fonts.shape(text, style);
    if full.width <= max_w || max_w <= 12.0 {
        return full;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut s: String = chars[..mid].iter().collect();
        s.push('…');
        if fonts.shape(&s, style).width <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut s: String = chars[..lo].iter().collect();
    s.push('…');
    fonts.shape(&s, style)
}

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

pub(crate) fn wrap_lines(fonts: &mut Fonts, text: &str, style: &Style, max_w: f32) -> Vec<Run> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if !cur.is_empty() && fonts.shape(&candidate, style).width > max_w {
            lines.push(fonts.shape(&cur, style));
            cur = word.to_string();
        } else {
            cur = candidate;
        }
    }
    if !cur.is_empty() {
        lines.push(fonts.shape(&cur, style));
    }
    lines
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

/// A list row's highlight fill as docs/TASARIM.md has it: `row` as drawn now, kept inside its
/// `slot` and the container's inset rect `inner`; the neutral selection when the keyboard put
/// it there, a stronger neutral when pressed, else the neutral highlight. `fade` is the row's
/// own opacity.
/// Gives the rect, colour and opacity, and whether it is the selection (its words take
/// `Tokens::selection_text`).
pub(crate) fn highlight_fill(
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
        (tokens.selection, 1.0)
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
