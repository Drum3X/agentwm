use agentwm_gfx::liquid::{
    Button, ControlSnapshot, Lens,
    overlay::{accordion as accordion_tune, dialog as dialog_tune, toast as toast_tune},
};

use crate::*;

use crate::state::*;

impl Ui {
    /// The GPU control snapshots of `items` (Switch, Checkbox, Slider), for `agentwm-glass-v1`.
    pub fn controls(&self, items: &[Item]) -> Vec<ControlSnapshot> {
        let mut out = Vec::new();
        for item in items {
            if let Item::Control { id, rect, dark } = item
                && let Some(st) = self.controls.get(id)
            {
                let press_light = (st.glow.x > 0.004).then_some((st.glow_at, st.glow.x));
                out.push(st.control.snapshot([rect[0], rect[1]], *dark, press_light));
            }
        }
        out
    }

    /// Current value of a Switch/Checkbox (0 or 1) or Slider (0..=1) by `id`.
    pub fn control_value(&self, id: u32) -> Option<f32> {
        self.controls.get(&id).map(|st| st.control.value())
    }

    /// The lenses of the glass of `items` as it is now, on a page of colour `surface`, paired
    /// with the node id each lens belongs to (a parted Select emits two lenses for one id).
    pub fn lenses_with_ids(&mut self, items: &[Item], surface: Rgb) -> Vec<(u32, Lens)> {
        let mut dialog_overlays = Vec::new();
        let mut toast_overlays = Vec::new();
        let mut popup_overlays = Vec::new();
        let mut out = Vec::new();
        // Last, so they are drawn first and read the page before any glass is over it.
        let mut probes = Vec::new();
        // Where each item's lenses begin in `out`, for the islands below.
        let mut marks = Vec::with_capacity(items.len() + 1);
        for item in items {
            marks.push(out.len());
            match item {
                Item::Island { .. } => out.extend(self.island_lenses(item, surface)),
                Item::Glass {
                    id,
                    body,
                    radius,
                    material,
                    ..
                } => out.push((*id, self.lens(*id, *body, *radius, *material, surface))),
                Item::Probe { id, body } => {
                    let [x, y, w, h] = *body;
                    probes.push((*id, Lens::probe(x, y, w, h, surface)));
                }
                Item::Badge { id, body, .. } => out.push((*id, self.badge_lens(*body, surface))),
                Item::Select {
                    id, control, panel, ..
                } => {
                    let control_index = out.len();
                    let state = self.selects.entry(*id).or_default();
                    let open = state.popup.goal || state.popup.visible();
                    let lenses = state.popup.lenses(
                        *control,
                        *panel,
                        SELECT_PANEL_RADIUS,
                        surface,
                        control_index,
                    );
                    let single_open = open && lenses.len() == 1;
                    for (idx, lens) in lenses.into_iter().enumerate() {
                        if idx == 0 && !single_open {
                            out.push((*id, lens));
                        } else {
                            popup_overlays.push((*id, lens));
                        }
                    }
                }
                Item::DropdownMenu {
                    id, control, panel, ..
                } => {
                    let control_index = out.len();
                    let state = self.menus.entry(*id).or_default();
                    let open = state.popup.goal || state.popup.visible();
                    let lenses = state.popup.lenses(
                        *control,
                        *panel,
                        SELECT_PANEL_RADIUS,
                        surface,
                        control_index,
                    );
                    let single_open = open && lenses.len() == 1;
                    for (idx, lens) in lenses.into_iter().enumerate() {
                        if idx == 0 && !single_open {
                            out.push((*id, lens));
                        } else {
                            popup_overlays.push((*id, lens));
                        }
                    }
                }
                Item::Tabs { id, track, .. } => {
                    if let Some(state) = self.tabs.get(id)
                        && let Some(lens) = state.lens(*track, surface)
                    {
                        out.push((*id, lens));
                    }
                }
                Item::Popover {
                    id, control, panel, ..
                } => {
                    let control_index = out.len();
                    let state = self.popovers.entry(*id).or_default();
                    let open = state.popup.goal || state.popup.visible();
                    let lenses = state.popup.lenses(
                        *control,
                        *panel,
                        POPOVER_PANEL_RADIUS,
                        surface,
                        control_index,
                    );
                    let single_open = open && lenses.len() == 1;
                    for (idx, lens) in lenses.into_iter().enumerate() {
                        if idx == 0 && !single_open {
                            out.push((*id, lens));
                        } else {
                            popup_overlays.push((*id, lens));
                        }
                    }
                }
                Item::Menu {
                    id, control, panel, ..
                } => {
                    let control_index = out.len();
                    let state = self.grow_menus.entry(*id).or_default();
                    let open = state.popup.goal || state.popup.visible();
                    let lenses = state.popup.lenses(
                        *control,
                        *panel,
                        SELECT_PANEL_RADIUS,
                        surface,
                        control_index,
                    );
                    let single_open = open && lenses.len() == 1;
                    for (idx, lens) in lenses.into_iter().enumerate() {
                        if idx == 0 && !single_open {
                            out.push((*id, lens));
                        } else {
                            popup_overlays.push((*id, lens));
                        }
                    }
                }
                Item::Input { id, rect, .. } => {
                    if let Some(st) = self.inputs.get(id) {
                        out.push((*id, st.field.lens(*rect, surface)));
                    }
                }
                Item::Search { id, rect, .. } => {
                    if let Some(st) = self.searches.get(id) {
                        let lens = st.field.lens(*rect, surface);
                        if st.field.current_height() > rect[3] + 1.0 {
                            popup_overlays.push((*id, lens));
                        } else {
                            out.push((*id, lens));
                        }
                    }
                }
                Item::Dialog {
                    id,
                    trigger_rect,
                    pane_width,
                    pane_height,
                    canvas,
                    overlay_dark,
                    ..
                } => {
                    if let Some(st) = self.dialogs.get(id) {
                        out.push((*id, st.trigger.lens(*trigger_rect, None, surface)));
                        if st.motion.visible() {
                            let pane =
                                dialog_pane_rect(*trigger_rect, *pane_width, *pane_height, *canvas);
                            let sc = st.motion.scale();
                            let op = st.motion.opacity();
                            let scaled = scale_rect_center(pane, sc);
                            let tone_surface = [1.0 - *overlay_dark; 3];
                            let mut lens = Lens::surface_pane(
                                scaled[0],
                                scaled[1],
                                scaled[2],
                                scaled[3],
                                dialog_tune::RADIUS * sc,
                                tone_surface,
                            );
                            st.pane_light.apply(&mut lens);
                            dialog_overlays.push((*id | OVERLAY_TONE_BIT, lens.with_opacity(op)));
                        }
                    }
                }
                Item::Accordion {
                    id,
                    rect,
                    body_heights,
                    dark,
                    ..
                } => {
                    if let Some(st) = self.accordions.get(id) {
                        let tiles = st.motion.layout(rect[1], ACCORDION_HEADER_H, body_heights);
                        let tone_surface = [1.0 - *dark; 3];
                        for (idx, t) in tiles.iter().enumerate() {
                            let mut lens = Lens::surface_pane(
                                rect[0],
                                t.y,
                                rect[2],
                                t.height,
                                accordion_tune::CORNER,
                                tone_surface,
                            );
                            lens.corners = Some(t.corners);
                            if let Some(sl) = st.tile_lights.get(idx) {
                                sl.apply(&mut lens);
                            }
                            out.push((*id, lens));
                        }
                    }
                }
                Item::Toaster {
                    id,
                    trigger_rect,
                    canvas,
                    overlay_dark,
                    ..
                } => {
                    if let Some(st) = self.toasters.get(id) {
                        out.push((*id, st.trigger.lens(*trigger_rect, None, surface)));
                        let stack_x = toaster_x(*trigger_rect, *canvas);
                        let tone_surface = [1.0 - *overlay_dark; 3];
                        let overlay_id = *id | OVERLAY_TONE_BIT;
                        // Smithay renders elements front-to-back, so emit newest toast first
                        // in toast_overlays so toasts cover stacked cards and all base widgets.
                        for f in st.motion.frames(TOAST_TOP).into_iter().rev() {
                            let card = toast_card_rect(stack_x, f.x_offset, f.y, f.scale);
                            let r = toast_tune::RADIUS * f.scale;
                            let mut lens = Lens::surface_pane(
                                card[0],
                                card[1],
                                card[2],
                                card[3],
                                r,
                                tone_surface,
                            );
                            if let Some(sl) = st.toast_lights.get(&f.id) {
                                sl.apply(&mut lens);
                            }
                            toast_overlays.push((overlay_id, lens.with_opacity(f.opacity)));
                        }
                        // Header GlassButtons (`size="sm" tint={1}`) when the list is open.
                        let head_op = st.motion.header_opacity();
                        if head_op > 0.01 {
                            let hy = TOAST_TOP + (1.0 - head_op) * 8.0;
                            let (less_r, clear_r) =
                                toaster_header_rects(stack_x, hy, st.motion.clearing_progress());
                            for (btn, r) in [(&st.less_btn, less_r), (&st.clear_btn, clear_r)] {
                                let mut l = btn.lens(r, None, tone_surface);
                                if let Some(ref mut rf) = l.refraction {
                                    rf.frost = 1.0;
                                }
                                toast_overlays.push((overlay_id, l.with_opacity(head_op)));
                            }
                        }
                    }
                }
                Item::ActionButton {
                    id,
                    rect,
                    material,
                    disabled,
                    ..
                } => {
                    if let Some(st) = self.actions.get(id) {
                        let base = st.motion.lens(*rect, None, surface);
                        let mut lens = apply_material(base, *material);
                        if *disabled {
                            lens = lens.with_opacity(0.4);
                        }
                        out.push((*id, lens));
                    }
                }
                Item::SlideToConfirm {
                    id,
                    rect,
                    fill_bg,
                    mirror,
                    disabled,
                    dark,
                    ..
                } => {
                    if let Some(st) = self.slides.get(id) {
                        let mut lens =
                            st.motion
                                .lens(*rect, surface, fill_bg.pick(*dark), st.state, *mirror);
                        if *disabled {
                            lens = lens.with_opacity(0.4);
                        }
                        out.push((*id, lens));
                    }
                }
                _ => {}
            }
        }
        marks.push(out.len());
        // Glass inside an island's content fades with it and lies over the island.
        for (i, item) in items.iter().enumerate() {
            let Item::Island {
                label, contents, ..
            } = item
            else {
                continue;
            };
            let mut at = i + 1 + label.0;
            for &(n, alpha, _) in contents {
                let end = (at + n).min(items.len());
                for (_, l) in &mut out[marks[at]..marks[end]] {
                    *l = l.clone().with_opacity(alpha);
                }
                at = end;
            }
            let own = marks[i + 1] - marks[i];
            out[marks[i]..marks[at]].rotate_left(own);
        }
        out.extend(probes);
        let mut front = dialog_overlays;
        front.extend(toast_overlays);
        front.extend(popup_overlays);
        if !front.is_empty() {
            let shift = front.len();
            for (_, l) in &mut front {
                // Hoisted overlays render in the compositor's `over` pass (strictly above
                // `surface_controls` and base `wl_surface`), with their content on `front_surface`.
                l.over = true;
                if let Some(ref mut idx) = l.tone_of {
                    *idx += shift;
                }
            }
            for (_, l) in &mut out {
                if let Some(ref mut idx) = l.tone_of {
                    *idx += shift;
                }
            }
            front.extend(out);
            front
        } else {
            out
        }
    }

    /// How dark glass `id` turned out (0 light, 1 dark); `None` leaves it to the darkness given
    /// to `layout`.
    pub fn set_dark(&mut self, id: u32, dark: Option<f32>) {
        match dark {
            Some(d) => self.darks.insert(id, d),
            None => self.darks.remove(&id),
        };
    }

    pub fn lenses(&mut self, items: &[Item], surface: Rgb) -> Vec<Lens> {
        self.lenses_with_ids(items, surface)
            .into_iter()
            .map(|(_, l)| l)
            .collect()
    }

    fn lens(
        &mut self,
        id: u32,
        body: [f32; 4],
        radius: Option<f32>,
        material: Material,
        surface: Rgb,
    ) -> Lens {
        let [x, y, w, h] = body;
        match material {
            Material::Card => Lens::card(x, y, w, h, radius.unwrap_or(h.min(w) / 2.0), surface),
            Material::Clear { .. } | Material::Tinted { .. } => {
                let base = self
                    .buttons
                    .entry(id)
                    .or_insert_with(resting)
                    .lens(body, radius, surface);
                apply_material(base, material)
            }
        }
    }

    /// The id of the glass under `at`, if any: the last drawn, the one on top.
    pub fn glass_at(items: &[Item], at: [f32; 2]) -> Option<u32> {
        items.iter().rev().find_map(|item| match item {
            Item::Glass {
                id, body, radius, ..
            } => {
                let r = radius.unwrap_or(body[2].min(body[3]) / 2.0);
                Button::over(*body, r, at).then_some(*id)
            }
            _ => None,
        })
    }

    fn badge_lens(&self, body: [f32; 4], surface: Rgb) -> Lens {
        let [x, y, w, h] = body;
        let optics = BADGE_UNITS * 1.35 / 120.0;
        let mut lens = Lens::button(x, y, w, h, None, surface);
        lens.kind = agentwm_gfx::liquid::Kind::Surface;
        lens.unit = h / BADGE_UNITS;
        lens.bevel = BADGE_UNITS * 0.42;
        lens.band = None;
        lens.shadow = 0.1;
        lens.shadow_softness = 30.0 * optics;
        lens.shadow_offset = 12.0 * optics;
        lens.edge_clear = 0.0;
        lens.reflection = None;
        lens.over = true;
        if let Some(r) = lens.refraction.as_mut() {
            r.refract = 22.0 * optics;
            r.magnify = 0.1;
            r.dispersion = 0.12;
            r.blur_center = 0.0;
            r.blur_edge = 2.2;
            r.frost = 0.0;
        }
        lens
    }
}

/// Applies a [`Material`] to a base button lens.
pub(crate) fn apply_material(mut lens: Lens, material: Material) -> Lens {
    match material {
        Material::Card => lens,
        Material::Clear { tint } => {
            if let Some(r) = lens.refraction.as_mut() {
                r.frost = tint.clamp(0.0, 1.0);
            }
            lens
        }
        Material::Tinted { fill, border } => {
            lens.kind = agentwm_gfx::liquid::Kind::Tinted;
            lens.refraction = None;
            lens.reflection = None;
            lens.color = fill;
            if let Some([r, g, b, a]) = border {
                lens.border = Some([0, 1, 2].map(|i| fill[i] + ([r, g, b][i] - fill[i]) * a));
                lens.border_alpha = 1.0;
                lens.border_width = 1.0;
            }
            lens
        }
    }
}

/// A button at rest (its `Default` has no scale yet: `new` gives it one).
pub(crate) fn resting() -> Button {
    Button::new()
}
