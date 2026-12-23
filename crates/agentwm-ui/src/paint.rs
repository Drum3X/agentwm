use agentwm_gfx::liquid::overlay::{dialog as dialog_tune, toast as toast_tune};
use agentwm_text::{Fonts, Run, Style};

use crate::icons::{Icon, Icons};
use crate::widgets::action_button::paint_focus_ring;
use crate::*;

pub(crate) use crate::shadow::{card_shadow, popup_shadow};
use crate::state::*;

mod controls;
mod dialog;
mod fields;
mod menus;

pub use menus::highlight_fill;
mod shapes;
mod text;
mod toaster;

use controls::paint_badge;
pub(crate) use shapes::*;
pub use text::shape_truncated;
pub(crate) use text::wrap_lines;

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
                    item @ Item::Select { .. } => {
                        self.paint_select(item, shift, scale, layer, width)
                    }
                    item @ Item::DropdownMenu { .. } => {
                        self.paint_dropdown_menu(item, shift, scale, layer, width)
                    }
                    item @ Item::Tabs { .. } => self.paint_tabs(item, shift, scale, layer, width),
                    item @ Item::Popover { .. } => {
                        self.paint_popover(item, shift, scale, layer, width)
                    }
                    item @ Item::Menu { .. } => {
                        self.paint_grow_menu(item, shift, scale, layer, width)
                    }
                    Item::Control { .. } => {}
                    item @ Item::Input { .. } => self.paint_input(item, shift, scale, layer, width),
                    item @ Item::Search { .. } => {
                        self.paint_search(item, shift, scale, layer, width)
                    }
                    item @ Item::Dialog { .. } => {
                        self.paint_dialog_trigger(item, shift, scale, layer, width)
                    }
                    item @ Item::Accordion { .. } => {
                        self.paint_accordion(item, shift, scale, layer, width)
                    }
                    item @ Item::Toaster { .. } => {
                        self.paint_toaster_trigger(item, shift, scale, layer, width)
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
                    item @ Item::ActionReset { .. } => {
                        self.paint_action_reset(item, shift, scale, layer, width)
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
                    item @ Item::PlainButton { .. } => {
                        self.paint_plain_button(item, shift, scale, layer, width)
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
        self.paint_toasts(items, shift, scale, layer, width);
        // Overlay pass 2: modal Dialog backdrop dim + pane content above everything else.
        self.paint_dialogs(items, shift, scale, layer, width);
    }
}
