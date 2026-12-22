use agentwm_gfx::liquid::{
    Button, DateReelKey, Motion, Pointer, SlideKey, SurfaceLight, SwipeOutcome, Tabs,
    controls::Touch, field::search_tune, overlay::toast as toast_tune,
};

use crate::widgets::{action_button::ActionButtonSpec, slide_to_confirm::SlideSpec};
use crate::*;

use crate::lenses::resting;
use crate::state::*;

impl Ui {
    /// Moves the glass of `items` on by `dt` seconds under the pointer; true while any moves.
    pub fn step(&mut self, items: &[Item], pointer: Pointer, dt: f32) -> bool {
        self.clock += dt;
        let mut moving = false;
        self.counter_clock += dt as f64 * 1000.0;
        for item in items {
            if let Item::Counter { id, .. } = item
                && let Some(st) = self.counters.get_mut(id)
            {
                moving |= st.counter.step(self.counter_clock);
            }
        }
        let released_button = if !pointer.down && self.was_down {
            self.grabbed_button
        } else {
            None
        };
        if !pointer.down {
            self.grabbed_control = None;
            self.grabbed_button = None;
        }
        let active_drag_grab = self.grabbed_control.is_some()
            || self.grabbed_button.is_some()
            || self.actions.values().any(|s| s.pressed)
            || self.slides.values().any(|s| s.is_dragging())
            || self.date_reels.values().any(|s| s.dragging_col.is_some());
        let modal_dialog_open = items.iter().any(|it| {
            matches!(it, Item::Dialog { id, .. }
                if self.dialogs.get(id).is_some_and(|s| s.motion.is_open()))
        });
        // Non-modal overlays (floating Toaster stack & open Select/Menu/Popover panels) occlude
        // pointer hits on widgets underneath them unless a control/button drag grab is active.
        let over_toaster_overlay = !modal_dialog_open
            && !active_drag_grab
            && items.iter().any(|it| {
                let Item::Toaster {
                    id,
                    trigger_rect,
                    canvas,
                    ..
                } = it
                else {
                    return false;
                };
                let Some(st) = self.toasters.get(id) else {
                    return false;
                };
                if st.motion.swiping_id().is_some() || st.pressed_target.is_some() {
                    return true;
                }
                let stack_x = toaster_x(*trigger_rect, *canvas);
                let expanded = st.motion.is_expanded() && st.motion.active_count() > 1;
                let head_op = st.motion.header_opacity();
                if expanded && head_op > 0.01 {
                    let hy = TOAST_TOP + (1.0 - head_op) * 8.0;
                    if point_in(pointer.at, [stack_x, hy, TOAST_W, toast_tune::HEADER_ROW]) {
                        return true;
                    }
                }
                st.motion.frames(TOAST_TOP).iter().any(|f| {
                    if f.leaving {
                        return false;
                    }
                    let card = toast_card_rect(stack_x, f.x_offset, f.y, f.scale);
                    point_in(pointer.at, card)
                        || ((expanded || f.front) && point_in(pointer.at, toast_close_rect(card)))
                })
            });
        let any_popup_open = !modal_dialog_open
            && !active_drag_grab
            && items.iter().any(|it| match it {
                Item::Select { id, .. } => self.selects.get(id).is_some_and(|s| s.popup.goal),
                Item::DropdownMenu { id, .. } => self.menus.get(id).is_some_and(|s| s.popup.goal),
                Item::Popover { id, .. } => self.popovers.get(id).is_some_and(|s| s.popup.goal),
                Item::Menu { id, .. } => self.grow_menus.get(id).is_some_and(|s| s.popup.goal),
                _ => false,
            });
        let active_popup_hit: Option<u32> =
            if modal_dialog_open || over_toaster_overlay || active_drag_grab {
                None
            } else {
                items.iter().rev().find_map(|it| match it {
                    Item::Select { id, panel, .. }
                        if self.selects.get(id).is_some_and(|s| s.popup.goal)
                            && point_in(pointer.at, *panel) =>
                    {
                        Some(*id)
                    }
                    Item::DropdownMenu { id, panel, .. }
                        if self.menus.get(id).is_some_and(|s| s.popup.goal)
                            && point_in(pointer.at, *panel) =>
                    {
                        Some(*id)
                    }
                    Item::Popover { id, panel, .. }
                        if self.popovers.get(id).is_some_and(|s| s.popup.goal)
                            && point_in(pointer.at, *panel) =>
                    {
                        Some(*id)
                    }
                    Item::Menu { id, panel, .. }
                        if self.grow_menus.get(id).is_some_and(|s| s.popup.goal)
                            && point_in(pointer.at, *panel) =>
                    {
                        Some(*id)
                    }
                    Item::Search { id, rect, .. }
                        if self.searches.get(id).is_some_and(|s| {
                            let cur_h = s.field.current_height();
                            cur_h > rect[3] + 12.0
                                && point_in(pointer.at, [rect[0], rect[1], rect[2], cur_h])
                        }) =>
                    {
                        Some(*id)
                    }
                    _ => None,
                })
            };
        let toaster_pointer = if modal_dialog_open || active_drag_grab {
            Pointer::default()
        } else {
            pointer
        };
        let popup_pointer = if modal_dialog_open || over_toaster_overlay || active_drag_grab {
            Pointer::default()
        } else {
            pointer
        };
        let bg_pointer = if modal_dialog_open
            || over_toaster_overlay
            || active_popup_hit.is_some()
            || any_popup_open
        {
            Pointer::default()
        } else {
            pointer
        };
        if bg_pointer.down && !self.was_down && self.grabbed_button.is_none() {
            if let Some(at) = bg_pointer.at {
                for item in items {
                    if let Item::Glass {
                        id,
                        body,
                        radius,
                        material,
                        ..
                    } = item
                        && *material != Material::Card
                    {
                        let r = radius.unwrap_or(body[2].min(body[3]) / 2.0);
                        if Button::over(*body, r, at) {
                            self.grabbed_button = Some(*id);
                            self.glass_keyboard_focused = None;
                            break;
                        }
                    }
                }
            }
        }
        for item in items {
            if let Item::Glass {
                id,
                body,
                radius,
                material,
                ..
            } = item
                && *material != Material::Card
            {
                let r = radius.unwrap_or(body[2].min(body[3]) / 2.0);
                if released_button == Some(*id)
                    && let Some(at) = pointer.at
                    && Button::over(*body, r, at)
                {
                    self.clicked_buttons.push(*id);
                }
                let btn_ptr = if self.grabbed_button == Some(*id) {
                    pointer
                } else {
                    bg_pointer
                };
                moving |= self
                    .buttons
                    .entry(*id)
                    .or_insert_with(resting)
                    .step(*body, r, btn_ptr, dt);
            }
        }
        moving |= self.step_islands(items, pointer, bg_pointer, released_button, dt);
        for item in items {
            if let Item::Badge { id, body, .. } = item {
                let over = bg_pointer.at.is_some_and(|[x, y]| {
                    x >= body[0] && y >= body[1] && x < body[0] + body[2] && y < body[1] + body[3]
                });
                let speed = self.badges.entry(*id).or_insert((0.0, 1.0));
                let target = if over { BADGE_HOVER } else { 1.0 };
                speed.1 += (target - speed.1) * (dt * BADGE_ACCEL).min(1.0);
            }
        }
        for item in items {
            if let Item::Select {
                id,
                control,
                panel,
                options,
                ..
            } = item
            {
                let opt_hits: Vec<([f32; 4], bool)> = select_option_rects(*panel, options.len())
                    .into_iter()
                    .enumerate()
                    .map(|(i, r)| (r, options.get(i).is_some_and(|o| o.1)))
                    .collect();
                let p_ptr = if active_popup_hit.is_none() || active_popup_hit == Some(*id) {
                    popup_pointer
                } else {
                    Pointer::default()
                };
                let state = self.selects.entry(*id).or_default();
                let was_hovered = state.hovered;
                state.hovered = if state.popup.goal {
                    p_ptr.at.and_then(|[px, py]| {
                        opt_hits.iter().enumerate().find_map(|(i, (r, disabled))| {
                            (!*disabled
                                && px >= r[0]
                                && py >= r[1]
                                && px < r[0] + r[2]
                                && py < r[1] + r[3])
                                .then_some(i)
                        })
                    })
                } else {
                    None
                };
                moving |= list_highlight(
                    &mut state.hl,
                    state.popup.goal,
                    state.hovered,
                    p_ptr.down,
                    dt,
                );
                if state.hovered != was_hovered {
                    moving = true;
                }
                if let Some(chosen) = state
                    .popup
                    .handle_pointer(*control, *panel, &opt_hits, p_ptr)
                {
                    state.selected = Some(chosen);
                    moving = true;
                }
                moving |=
                    state
                        .popup
                        .step(*control, *panel, SELECT_PANEL_RADIUS, options.len(), dt);
            }
            if let Item::DropdownMenu {
                id,
                control,
                panel,
                rows,
                ..
            } = item
            {
                let hits: Vec<([f32; 4], bool)> = rows
                    .iter()
                    .map(|r| match r {
                        MenuRow::Action { rect, disabled, .. } => (*rect, *disabled),
                        MenuRow::Separator { rect } => (*rect, true),
                    })
                    .collect();
                let p_ptr = if active_popup_hit.is_none() || active_popup_hit == Some(*id) {
                    popup_pointer
                } else {
                    Pointer::default()
                };
                let state = self.menus.entry(*id).or_default();
                let was_hovered = state.hovered;
                state.hovered = if state.popup.goal {
                    p_ptr.at.and_then(|[px, py]| {
                        hits.iter().enumerate().find_map(|(i, (r, disabled))| {
                            (!*disabled
                                && px >= r[0]
                                && py >= r[1]
                                && px < r[0] + r[2]
                                && py < r[1] + r[3])
                                .then_some(i)
                        })
                    })
                } else {
                    None
                };
                moving |= list_highlight(
                    &mut state.hl,
                    state.popup.goal,
                    state.hovered,
                    p_ptr.down,
                    dt,
                );
                if state.hovered != was_hovered {
                    moving = true;
                }
                if let Some(chosen) = state.popup.handle_pointer(*control, *panel, &hits, p_ptr) {
                    state.last_action = Some(chosen);
                    moving = true;
                }
                moving |= state
                    .popup
                    .step(*control, *panel, SELECT_PANEL_RADIUS, rows.len(), dt);
            }
            if let Item::Tabs {
                id,
                track,
                options,
                selected,
                ..
            } = item
            {
                let rects: Vec<[f32; 4]> = options.iter().map(|(_, r)| *r).collect();
                let state = self
                    .tabs
                    .entry(*id)
                    .or_insert_with(|| Tabs::new(*selected, options.len()));
                moving |= state.step(*track, &rects, bg_pointer, dt);
            }
            if let Item::Popover {
                id,
                control,
                panel,
                actions,
                ..
            } = item
            {
                let hits: Vec<([f32; 4], bool)> =
                    actions.iter().map(|(_, _, r)| (*r, false)).collect();
                let p_ptr = if active_popup_hit.is_none() || active_popup_hit == Some(*id) {
                    popup_pointer
                } else {
                    Pointer::default()
                };
                let state = self.popovers.entry(*id).or_default();
                let was_hovered = state.hovered;
                state.hovered = if state.popup.goal {
                    p_ptr.at.and_then(|[px, py]| {
                        hits.iter().enumerate().find_map(|(i, (r, _))| {
                            (px >= r[0] && py >= r[1] && px < r[0] + r[2] && py < r[1] + r[3])
                                .then_some(i)
                        })
                    })
                } else {
                    None
                };
                if state.hovered != was_hovered {
                    moving = true;
                }
                if let Some(chosen) = state.popup.handle_pointer(*control, *panel, &hits, p_ptr) {
                    state.picked = Some(chosen);
                    moving = true;
                }
                moving |=
                    state
                        .popup
                        .step(*control, *panel, POPOVER_PANEL_RADIUS, actions.len(), dt);
            }
            if let Item::Menu {
                id,
                control,
                panel,
                rows,
                ..
            } = item
            {
                let hits: Vec<([f32; 4], bool)> = rows
                    .iter()
                    .map(|r| match r {
                        MenuRow::Action { rect, disabled, .. } => (*rect, *disabled),
                        MenuRow::Separator { rect } => (*rect, true),
                    })
                    .collect();
                let p_ptr = if active_popup_hit.is_none() || active_popup_hit == Some(*id) {
                    popup_pointer
                } else {
                    Pointer::default()
                };
                let state = self.grow_menus.entry(*id).or_default();
                let was_hovered = state.hovered;
                state.hovered = if state.popup.goal {
                    p_ptr.at.and_then(|[px, py]| {
                        hits.iter().enumerate().find_map(|(i, (r, disabled))| {
                            (!*disabled
                                && px >= r[0]
                                && py >= r[1]
                                && px < r[0] + r[2]
                                && py < r[1] + r[3])
                                .then_some(i)
                        })
                    })
                } else {
                    None
                };
                moving |= list_highlight(
                    &mut state.hl,
                    state.popup.goal,
                    state.hovered,
                    p_ptr.down,
                    dt,
                );
                if state.hovered != was_hovered {
                    moving = true;
                }
                if let Some(chosen) = state.popup.handle_pointer(*control, *panel, &hits, p_ptr) {
                    state.last_action = Some(chosen);
                    moving = true;
                }
                moving |= state
                    .popup
                    .step(*control, *panel, SELECT_PANEL_RADIUS, rows.len(), dt);
            }
        }
        // Step Switch, Checkbox and Slider controls with pointer grab isolation.
        if bg_pointer.down && !self.was_down && self.grabbed_control.is_none() {
            if let Some([px, py]) = bg_pointer.at {
                for item in items {
                    if let Item::Control { id, rect, .. } = item
                        && px >= rect[0]
                        && py >= rect[1]
                        && px <= rect[0] + rect[2]
                        && py <= rect[1] + rect[3]
                    {
                        self.grabbed_control = Some(*id);
                        break;
                    }
                }
            }
        }
        for item in items {
            if let Item::Control { id, rect, .. } = item
                && let Some(st) = self.controls.get_mut(id)
            {
                let grabbed = self.grabbed_control == Some(*id);
                let ctrl_ptr = if grabbed { pointer } else { bg_pointer };
                let down = ctrl_ptr.down && grabbed;
                let local = ctrl_ptr.at.map(|[px, py]| [px - rect[0], py - rect[1]]);
                let touch = Touch { at: local, down };
                let moved = st.control.step(touch, self.clock, dt);
                if down && !st.lit {
                    if let Some([lx, ly]) = local {
                        let [cx, cy, hx, hy] = st.control.lens_box();
                        if (lx - cx).abs() <= hx && (ly - cy).abs() <= hy {
                            st.lit = true;
                            st.glow_at = [lx - cx, ly - cy];
                        }
                    }
                } else if !down {
                    st.lit = false;
                }
                let motion = if st.lit {
                    Motion {
                        omega: 2.0 * std::f32::consts::PI / 0.24,
                        zeta: 0.8,
                    }
                } else {
                    Motion {
                        omega: 2.0 * std::f32::consts::PI / 0.42,
                        zeta: 1.0,
                    }
                };
                let glowing = st.glow.step(st.lit as u8 as f32, motion, dt);
                moving |= moved || glowing;
            }
        }
        // Step Input and Search fields (droplets, focus, wait timer, press light, height spring).
        let began = bg_pointer.down && !self.was_down;
        for item in items {
            if let Item::Input {
                id,
                rect,
                clearable,
                ..
            } = item
                && let Some(st) = self.inputs.get_mut(id)
            {
                let [x, y, w, h] = *rect;
                let droplets = st.field.droplet_placements(*rect, h);
                let over_clear = *clearable
                    && droplets.first().is_some_and(|d| {
                        bg_pointer.at.is_some_and(|[px, py]| {
                            (px - d.center[0]).hypot(py - d.center[1]) <= d.radius
                        })
                    });
                let body_w = st.field.body_width(w, h);
                let over_body = bg_pointer
                    .at
                    .is_some_and(|[px, py]| px >= x && py >= y && px <= x + body_w && py <= y + h);
                if !bg_pointer.down {
                    st.pressed = false;
                }
                if began {
                    if over_clear {
                        st.buf.clear();
                        self.focused = Some(*id);
                        st.blink = 0.0;
                        st.pressed = true;
                        moving = true;
                    } else if over_body {
                        st.buf.selected_all = false;
                        self.focused = Some(*id);
                        st.blink = 0.0;
                        st.pressed = true;
                        moving = true;
                    } else if self.focused == Some(*id) {
                        st.buf.selected_all = false;
                        self.focused = None;
                        moving = true;
                    }
                }
                if st.pressed {
                    if let Some([px, py]) = bg_pointer.at {
                        st.field
                            .set_press_light(Some([px - (x + w / 2.0), py - (y + h / 2.0)]));
                    }
                } else {
                    st.field.set_press_light(None);
                }
                if self.focused == Some(*id) {
                    st.blink = (st.blink + dt) % 1.1;
                    moving = true;
                }
                let apart = *clearable && !st.buf.text.is_empty();
                moving |= st.field.step(apart, h, dt);
            }
            if let Item::Search {
                id,
                rect,
                layers,
                limit,
                layers_after,
                ..
            } = item
                && let Some(st) = self.searches.get_mut(id)
            {
                let s_ptr = if active_popup_hit == Some(*id) {
                    popup_pointer
                } else {
                    bg_pointer
                };
                let s_began = s_ptr.down && !self.was_down;
                let [x, y, w, row_h] = *rect;
                let cur_h = st.field.current_height();
                let droplets = st.field.droplet_placements(*rect, row_h);
                let hit_droplet = s_ptr.at.and_then(|[px, py]| {
                    droplets.iter().enumerate().find_map(|(i, d)| {
                        ((px - d.center[0]).hypot(py - d.center[1]) <= d.radius).then_some(i)
                    })
                });
                let body_w = st.field.body_width(w, row_h);
                let over_row = s_ptr.at.is_some_and(|[px, py]| {
                    px >= x && py >= y && px <= x + body_w && py <= y + row_h
                });
                let over_host = s_ptr
                    .at
                    .is_some_and(|[px, py]| px >= x && py >= y && px <= x + w && py <= y + row_h);
                let results = search_results(layers, &st.buf.text, st.active_layer, *limit);
                let show_list = !st.buf.text.is_empty() || st.active_layer.is_some();
                if show_list {
                    st.last_results = results
                        .iter()
                        .map(|(it, lay)| (it.label.clone(), it.description.clone(), lay.icon))
                        .collect();
                }
                let chip_rect = st
                    .active_layer
                    .and_then(|l_idx| layers.get(l_idx))
                    .map(|lay| {
                        let cw = 10.0
                            + 14.0
                            + 6.0
                            + self
                                .fonts
                                .shape(&lay.label, &text_style(ts::CALLOUT, 500))
                                .width
                            + 10.0;
                        [x + 44.0, y + (row_h - 26.0) / 2.0, cw, 26.0]
                    });
                let over_chip = chip_rect.is_some_and(|cr| point_in(s_ptr.at, cr));
                let list_y0 = y + row_h + design::LIST_INSET;
                let hit_row = if show_list && cur_h > row_h + 20.0 {
                    s_ptr.at.and_then(|[px, py]| {
                        (0..results.len()).find(|&idx| {
                            let ry = list_y0 + idx as f32 * SEARCH_ROW_H;
                            ry + SEARCH_ROW_H <= y + cur_h - design::LIST_INSET + 0.5
                                && px >= x + design::LIST_INSET
                                && px <= x + w - design::LIST_INSET
                                && py >= ry
                                && py < ry + SEARCH_ROW_H
                        })
                    })
                } else {
                    None
                };
                if st.hovered_row != hit_row {
                    st.hovered_row = hit_row;
                    if let Some(r) = hit_row {
                        st.highlighted = r;
                    }
                    moving = true;
                }
                moving |= st.hl.pointer(hit_row);
                let pressed = s_ptr.down && hit_row.is_some();
                if st.hl.pressed != pressed {
                    st.hl.pressed = pressed;
                    moving = true;
                }
                moving |= st.hl.step(dt);
                if !s_ptr.down {
                    st.pressed = false;
                }
                if s_began {
                    if let Some(d_idx) = hit_droplet {
                        st.active_layer = Some(d_idx);
                        self.focused = Some(*id);
                        st.highlighted = 0;
                        st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                        st.wait_timer = 0.0;
                        st.pressed = true;
                        moving = true;
                    } else if over_chip {
                        st.active_layer = None;
                        self.focused = Some(*id);
                        st.highlighted = 0;
                        st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                        st.wait_timer = 0.0;
                        st.pressed = true;
                        moving = true;
                    } else if let Some(r_idx) = hit_row {
                        if let Some((item_ref, _)) = results.get(r_idx) {
                            st.last_opened = Some(item_ref.label.clone());
                            st.buf.clear();
                            st.active_layer = None;
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                            st.pressed = true;
                            moving = true;
                        }
                    } else if over_row {
                        st.buf.selected_all = false;
                        self.focused = Some(*id);
                        st.blink = 0.0;
                        st.pressed = true;
                        moving = true;
                    } else if self.focused == Some(*id) {
                        st.buf.selected_all = false;
                        self.focused = None;
                        moving = true;
                    }
                }
                if st.pressed {
                    if let Some([px, py]) = s_ptr.at {
                        st.field
                            .set_press_light(Some([px - (x + w / 2.0), py - (y + cur_h / 2.0)]));
                    }
                } else {
                    st.field.set_press_light(None);
                }
                let focused = self.focused == Some(*id);
                if focused {
                    st.blink = (st.blink + dt) % 1.1;
                    moving = true;
                }
                // Re-evaluate show_list after click handling so droplet clicks immediately arm
                // the 91 ms MELT_SECS delay on the same frame (`glass-search.tsx:388-396`).
                let show_list_now = !st.buf.text.is_empty() || st.active_layer.is_some();
                let waiting = !show_list_now && (focused || over_host || hit_droplet.is_some());
                if waiting {
                    if st.wait_timer < *layers_after {
                        st.wait_timer += dt;
                        moving = true;
                    }
                } else {
                    st.wait_timer = 0.0;
                }
                let apart = waiting && st.wait_timer >= *layers_after;
                if st.was_apart && !apart && show_list_now {
                    st.melt_timer = search_tune::MELT_SECS;
                } else if st.melt_timer > 0.0 {
                    st.melt_timer = (st.melt_timer - dt).max(0.0);
                    moving = true;
                }
                st.was_apart = apart;
                let target_h = if show_list_now && st.melt_timer <= 0.0 {
                    let results_now = search_results(layers, &st.buf.text, st.active_layer, *limit);
                    let rows = results_now.len().max(1);
                    row_h + 2.0 * design::LIST_INSET + rows as f32 * SEARCH_ROW_H
                } else {
                    row_h
                };
                moving |= st.field.step(apart, target_h, dt);
            }
            if let Item::Dialog {
                id,
                trigger_rect,
                has_input,
                destructive,
                pane_width,
                pane_height,
                canvas,
                ..
            } = item
                && let Some(st) = self.dialogs.get_mut(id)
            {
                let just_pressed = pointer.down && !self.was_down;
                let just_released = !pointer.down && self.was_down;
                let modal_open = st.motion.is_open();
                let trig_ptr = if modal_dialog_open {
                    Pointer::default()
                } else {
                    bg_pointer
                };
                moving |= st
                    .trigger
                    .step(*trigger_rect, trigger_rect[3] / 2.0, trig_ptr, dt);
                let pane = dialog_pane_rect(*trigger_rect, *pane_width, *pane_height, *canvas);
                if !pointer.down || !modal_open {
                    st.pane_pressed = false;
                } else if just_pressed && point_in(pointer.at, pane) {
                    st.pane_pressed = true;
                }
                if st.motion.visible() {
                    let down_on_pane = if modal_open && st.pane_pressed {
                        pointer.at
                    } else {
                        None
                    };
                    moving |= st.pane_light.step(pane, down_on_pane, dt);
                }
                if modal_open {
                    if *has_input {
                        st.blink = (st.blink + dt) % 1.06;
                        moving = true;
                    }
                    let (cancel_r, confirm_r) = dialog_button_rects(pane, 1.0);
                    let over_cancel = point_in(pointer.at, cancel_r);
                    let over_confirm = point_in(pointer.at, confirm_r);
                    st.hovered_btn = if over_cancel {
                        Some(0)
                    } else if over_confirm {
                        Some(1)
                    } else {
                        None
                    };
                    if just_pressed {
                        if over_cancel {
                            st.pressed_btn = Some(0);
                            moving = true;
                        } else if over_confirm {
                            st.pressed_btn = Some(1);
                            moving = true;
                        } else if !*destructive && !point_in(pointer.at, pane) {
                            st.motion.close();
                            if self.focused == Some(*id) {
                                self.focused = None;
                            }
                            moving = true;
                        } else if *has_input && point_in(pointer.at, pane) {
                            self.focused = Some(*id);
                            st.blink = 0.0;
                        }
                    } else if just_released {
                        let armed = st.pressed_btn.take();
                        if armed == Some(0) && over_cancel {
                            st.motion.close();
                            if self.focused == Some(*id) {
                                self.focused = None;
                            }
                            moving = true;
                        } else if armed == Some(1) && over_confirm {
                            if *has_input {
                                st.saved_value = st.buf.text.clone();
                            }
                            st.confirmed_count += 1;
                            st.motion.close();
                            if self.focused == Some(*id) {
                                self.focused = None;
                            }
                            moving = true;
                        } else if armed.is_some() {
                            moving = true;
                        }
                    } else if !pointer.down {
                        st.pressed_btn = None;
                    }
                } else {
                    st.hovered_btn = None;
                    st.pressed_btn = None;
                    let bg_released = !bg_pointer.down && self.was_down;
                    if began && point_in(bg_pointer.at, *trigger_rect) {
                        st.trigger_pressed = true;
                        moving = true;
                    } else if bg_released && st.trigger_pressed {
                        st.trigger_pressed = false;
                        if point_in(bg_pointer.at, *trigger_rect) {
                            if *has_input {
                                st.buf.set(st.saved_value.clone());
                                st.blink = 0.0;
                                self.focused = Some(*id);
                            }
                            st.motion.open();
                            moving = true;
                        }
                    } else if !bg_pointer.down {
                        st.trigger_pressed = false;
                    }
                }
                moving |= st.motion.step(dt);
            }
            if let Item::Accordion {
                id,
                rect,
                body_heights,
                ..
            } = item
                && let Some(st) = self.accordions.get_mut(id)
            {
                let tiles = st.motion.layout(rect[1], ACCORDION_HEADER_H, body_heights);
                if st.tile_lights.len() < tiles.len() {
                    st.tile_lights.resize(tiles.len(), SurfaceLight::default());
                }
                if st.open_pulse.len() < tiles.len() {
                    st.open_pulse.resize(tiles.len(), 0.0);
                }
                if !bg_pointer.down {
                    st.pressed_tile = None;
                }
                let mut hovered = None;
                for (i, t) in tiles.iter().enumerate() {
                    let hdr = [rect[0], t.y, rect[2], ACCORDION_HEADER_H];
                    let tile_rect = [rect[0], t.y, rect[2], t.height];
                    if point_in(bg_pointer.at, hdr) {
                        hovered = Some(i);
                        if began {
                            st.motion.toggle(i);
                            if st.motion.active() == Some(i) {
                                st.pressed_tile = Some(i);
                                st.open_pulse[i] = 0.18;
                            }
                            moving = true;
                        }
                    }
                    let pulsing = st.open_pulse[i] > 0.0;
                    if pulsing {
                        st.open_pulse[i] = (st.open_pulse[i] - dt).max(0.0);
                        moving = true;
                    }
                    let down_on_hdr = if st.pressed_tile == Some(i) && bg_pointer.down {
                        bg_pointer.at
                    } else if pulsing {
                        Some([rect[0] + rect[2] / 2.0, t.y + ACCORDION_HEADER_H / 2.0])
                    } else {
                        None
                    };
                    moving |= st.tile_lights[i].step(tile_rect, down_on_hdr, dt);
                }
                if st.hovered != hovered {
                    st.hovered = hovered;
                    moving = true;
                }
                moving |= st.motion.step(dt);
            }
            if let Item::Toaster {
                id,
                trigger_rect,
                presets,
                canvas,
                ..
            } = item
                && let Some(st) = self.toasters.get_mut(id)
            {
                let toast_began = toaster_pointer.down && !self.was_down;
                let toast_released = !toaster_pointer.down && self.was_down;
                let bg_released = !bg_pointer.down && self.was_down;
                moving |= st
                    .trigger
                    .step(*trigger_rect, trigger_rect[3] / 2.0, bg_pointer, dt);
                if began && point_in(bg_pointer.at, *trigger_rect) && !presets.is_empty() {
                    st.trigger_pressed = true;
                    moving = true;
                } else if bg_released && st.trigger_pressed {
                    st.trigger_pressed = false;
                    if point_in(bg_pointer.at, *trigger_rect) && !presets.is_empty() {
                        let spec = presets[st.next_preset % presets.len()].clone();
                        st.next_preset += 1;
                        let tid = st.next_id;
                        st.next_id += 1;
                        st.items.insert(tid, spec);
                        st.motion.push(tid);
                        moving = true;
                    }
                } else if !bg_pointer.down {
                    st.trigger_pressed = false;
                }
                let stack_x = toaster_x(*trigger_rect, *canvas);
                let stack_y = TOAST_TOP;
                let frames = st.motion.frames(stack_y);
                let mut any_hover = false;
                let mut hov_toast = None;
                let mut hov_close = None;
                let mut hov_action = None;
                let expanded = st.motion.is_expanded() && st.motion.active_count() > 1;
                let head_op = st.motion.header_opacity();
                let clearing_p = st.motion.clearing_progress();

                // Header (`ToastHead`): two real GlassButtons (`Show less` <-> `^`, `×` <-> `Clear`).
                let mut header_handled = false;
                let mut over_less = false;
                let mut over_clear = false;
                if expanded || head_op > 0.01 {
                    let hy = stack_y + (1.0 - head_op) * 8.0;
                    let (less_r, clear_r) = toaster_header_rects(stack_x, hy, clearing_p);
                    let hdr_band = [stack_x, hy, TOAST_W, toast_tune::HEADER_ROW];
                    if expanded && point_in(toaster_pointer.at, hdr_band) {
                        any_hover = true;
                        header_handled = true;
                    }
                    over_clear = expanded && point_in(toaster_pointer.at, clear_r);
                    over_less = expanded && point_in(toaster_pointer.at, less_r);
                    st.motion.set_clearing(over_clear);
                    let hdr_ptr = if expanded {
                        toaster_pointer
                    } else {
                        Pointer::default()
                    };
                    moving |= st.less_btn.step(less_r, less_r[3] / 2.0, hdr_ptr, dt);
                    moving |= st.clear_btn.step(clear_r, clear_r[3] / 2.0, hdr_ptr, dt);
                    if toast_began && over_less {
                        st.pressed_target = Some(ToastPress::Less);
                        header_handled = true;
                        moving = true;
                    } else if toast_began && over_clear {
                        st.pressed_target = Some(ToastPress::Clear);
                        header_handled = true;
                        moving = true;
                    }
                } else {
                    st.motion.set_clearing(false);
                }

                // Active swipe drag/release tracking.
                if st.motion.swiping_id().is_some() {
                    any_hover = true;
                    if toaster_pointer.down {
                        if let Some(pt) = toaster_pointer.at {
                            st.motion.update_swipe(pt);
                            moving = true;
                        }
                    } else {
                        if st.motion.end_swipe() == SwipeOutcome::Click
                            && !expanded
                            && st.motion.active_count() > 1
                        {
                            st.motion.set_expanded(true);
                        }
                        moving = true;
                    }
                } else if !header_handled {
                    // Hit-test front-to-back so the top toast catches hover & press first.
                    for f in frames.iter().rev() {
                        if f.leaving {
                            continue;
                        }
                        let card = toast_card_rect(stack_x, f.x_offset, f.y, f.scale);
                        let can_interact = expanded || f.front;
                        let close_r = toast_close_rect(card);
                        let over_close = can_interact && point_in(toaster_pointer.at, close_r);
                        let over_card = point_in(toaster_pointer.at, card);
                        if !over_card && !over_close {
                            continue;
                        }
                        any_hover = true;
                        hov_toast = Some(f.id);
                        let action_r = if can_interact {
                            st.items
                                .get(&f.id)
                                .and_then(|s| s.action.as_deref())
                                .map(|lbl| {
                                    let aw = toast_action_width(&mut self.fonts, lbl);
                                    toast_action_rect(card, aw)
                                })
                        } else {
                            None
                        };
                        if over_close {
                            hov_close = Some(f.id);
                            if toast_began {
                                st.pressed_target = Some(ToastPress::Close(f.id));
                                moving = true;
                            }
                        } else if let Some(ar) = action_r
                            && point_in(toaster_pointer.at, ar)
                        {
                            hov_action = Some(f.id);
                            if toast_began {
                                st.pressed_target = Some(ToastPress::Action(f.id));
                                moving = true;
                            }
                        } else if toast_began {
                            if !can_interact {
                                // Collapsed peeking back card expands on click, never swipes.
                                st.pressed_target = Some(ToastPress::ExpandStack);
                                moving = true;
                            } else if let Some(pt) = toaster_pointer.at {
                                st.motion.begin_swipe(f.id, pt);
                                moving = true;
                            }
                        }
                        break;
                    }
                }
                if toast_released {
                    match st.pressed_target.take() {
                        Some(ToastPress::Less) if over_less => {
                            st.motion.set_expanded(false);
                            moving = true;
                        }
                        Some(ToastPress::Clear) if over_clear => {
                            st.motion.clear();
                            moving = true;
                        }
                        Some(ToastPress::Close(fid)) if hov_close == Some(fid) => {
                            st.motion.dismiss(fid);
                            moving = true;
                        }
                        Some(ToastPress::Action(fid)) if hov_action == Some(fid) => {
                            if let Some(act) = st.items.get(&fid).and_then(|s| s.action.clone()) {
                                st.last_action = Some(act);
                            }
                            st.motion.dismiss(fid);
                            moving = true;
                        }
                        Some(ToastPress::ExpandStack)
                            if any_hover && !expanded && st.motion.active_count() > 1 =>
                        {
                            st.motion.set_expanded(true);
                            moving = true;
                        }
                        Some(_) => {
                            moving = true;
                        }
                        None => {}
                    }
                } else if !toaster_pointer.down {
                    st.pressed_target = None;
                }

                // Fade each toast's top-left corner close circle in/out over 0.15 s on hover.
                for f in &frames {
                    let target = if !f.leaving
                        && (expanded || f.front)
                        && (hov_toast == Some(f.id) || hov_close == Some(f.id))
                        && st.motion.swiping_id().is_none()
                    {
                        1.0
                    } else {
                        0.0
                    };
                    let a = st.corner_alpha.entry(f.id).or_insert(0.0);
                    if (*a - target).abs() > 1e-4 {
                        let step = dt / 0.15;
                        *a = if *a < target {
                            (*a + step).min(target)
                        } else {
                            (*a - step).max(target)
                        };
                        moving = true;
                    }
                }

                // Step each toast's surface `LIGHT` (`engine.ts` lines 490–516): pinned to where
                // the press landed on the glass for as long as held, then sinking back over 0.42 s.
                let swiping_id = st.motion.swiping_id();
                for f in &frames {
                    let card = toast_card_rect(stack_x, f.x_offset, f.y, f.scale);
                    let pressed_action = matches!(
                        st.pressed_target,
                        Some(ToastPress::Action(fid)) if fid == f.id
                    );
                    let down_at =
                        if toaster_pointer.down && (swiping_id == Some(f.id) || pressed_action) {
                            toaster_pointer.at
                        } else {
                            None
                        };
                    moving |= st
                        .toast_lights
                        .entry(f.id)
                        .or_default()
                        .step(card, down_at, dt);
                }

                st.hovered_toast = hov_toast;
                st.hovered_close = hov_close;
                st.hovered_action = hov_action;
                st.motion.set_hovered(any_hover);
                moving |= st.motion.step(dt, TOAST_H, toast_tune::HEADER_HEAD);
                st.items.retain(|k, _| st.motion.contains(*k));
                st.corner_alpha.retain(|k, _| st.motion.contains(*k));
                st.toast_lights.retain(|k, _| st.motion.contains(*k));
            }
            if let Item::ActionButton {
                id,
                rect,
                label,
                pending_label,
                success_label,
                error_label,
                icon,
                size,
                material,
                text,
                reset_after,
                disabled,
                work,
                ..
            } = item
            {
                let spec = ActionButtonSpec {
                    label: label.clone(),
                    pending_label: pending_label.clone(),
                    success_label: success_label.clone(),
                    error_label: error_label.clone(),
                    icon: *icon,
                    size: *size,
                    material: *material,
                    text: *text,
                    reset_after: *reset_after,
                    disabled: *disabled,
                    work: *work,
                };
                if let Some(st) = self.actions.get_mut(id) {
                    let a_ptr = if st.pressed { pointer } else { bg_pointer };
                    let (a_moving, clicked_focus) =
                        st.step(&mut self.fonts, *rect, &spec, a_ptr, self.was_down, dt);
                    moving |= a_moving;
                    if clicked_focus {
                        self.focused = Some(*id);
                    } else if began && self.focused == Some(*id) && !point_in(bg_pointer.at, *rect)
                    {
                        self.focused = None;
                    }
                }
            }
            if let Item::ActionReset {
                id, target, rect, ..
            } = item
            {
                let triggered = if let Some(st) = self.action_resets.get_mut(id) {
                    let (r_moving, triggered) = st.step(*rect, bg_pointer, self.was_down);
                    moving |= r_moving;
                    triggered
                } else {
                    false
                };
                if triggered {
                    moving |= self.reset_action(*target);
                }
            }
            if let Item::SlideToConfirm {
                id,
                rect,
                label,
                pending_label,
                success_label,
                error_label,
                icon,
                size,
                fill,
                mirror,
                hint,
                shimmer,
                threshold,
                reset_after,
                fill_bg,
                fill_ink,
                disabled,
                work,
                ..
            } = item
            {
                let spec = SlideSpec {
                    label: label.clone(),
                    pending_label: pending_label.clone(),
                    success_label: success_label.clone(),
                    error_label: error_label.clone(),
                    icon: *icon,
                    size: *size,
                    width: rect[2],
                    fill: *fill,
                    mirror: *mirror,
                    hint: *hint,
                    shimmer: *shimmer,
                    threshold: *threshold,
                    reset_after: *reset_after,
                    fill_bg: *fill_bg,
                    fill_ink: *fill_ink,
                    disabled: *disabled,
                    work: *work,
                };
                let mut focus_prev_slide = None;
                if let Some(st) = self.slides.get_mut(id) {
                    let s_ptr = if st.is_dragging() {
                        pointer
                    } else {
                        bg_pointer
                    };
                    moving |= st.step(*rect, &spec, s_ptr, dt);
                    if began && !*disabled && point_in(bg_pointer.at, *rect) {
                        st.keyboard_focused = false;
                        focus_prev_slide = self.focused.replace(*id).filter(|&p| p != *id);
                    } else if began && self.focused == Some(*id) && !point_in(bg_pointer.at, *rect)
                    {
                        self.focused = None;
                        st.blur();
                    }
                }
                if let Some(prev) = focus_prev_slide
                    && let Some(prev_s) = self.slides.get_mut(&prev)
                {
                    prev_s.blur();
                }
            }
            if let Item::IconButton { id, rect, .. } = item {
                let r = rect[2] / 2.0;
                let inside = |at: Option<[f32; 2]>| {
                    at.is_some_and(|[x, y]| {
                        let (dx, dy) = (x - rect[0] - r, y - rect[1] - r);
                        dx * dx + dy * dy <= r * r
                    })
                };
                let st = self.icon_buttons.entry(*id).or_default();
                let before = *st;
                st.0 = inside(bg_pointer.at);
                if bg_pointer.down && !self.was_down && st.0 {
                    st.1 = true;
                }
                if !bg_pointer.down && st.1 {
                    st.1 = false;
                    if st.0 {
                        self.clicked_buttons.push(*id);
                    }
                }
                moving |= *st != before;
            }
            if let Item::PlainButton { id, rect, .. } = item
                && let Some(st) = self.plain_buttons.get_mut(id)
            {
                let p_ptr = if st.pressed { pointer } else { bg_pointer };
                let (p_moving, clicked) = st.step(*rect, p_ptr, self.was_down, dt);
                moving |= p_moving;
                if clicked {
                    self.clicked_buttons.push(*id);
                    if let Some(prev) = self.focused.replace(*id)
                        && prev != *id
                        && let Some(prev_s) = self.slides.get_mut(&prev)
                    {
                        prev_s.blur();
                    }
                } else if began && self.focused == Some(*id) && !point_in(bg_pointer.at, *rect) {
                    self.focused = None;
                    st.keyboard_focused = false;
                }
            }
            if let Item::DateReel {
                id, rect, disabled, ..
            } = item
                && let Some(st) = self.date_reels.get_mut(id)
            {
                let d_ptr = if st.dragging_col.is_some() {
                    pointer
                } else {
                    bg_pointer
                };
                if let Some(drag_col) = st.dragging_col {
                    if !d_ptr.down {
                        let y = d_ptr.at.map_or(0.0, |p| p[1]);
                        let cancel = d_ptr.at.is_none();
                        moving |= st.reel.pointer_up(drag_col, y, rect[1], rect[3], cancel);
                        st.dragging_col = None;
                    } else if let Some([_, py]) = d_ptr.at {
                        moving |= st.reel.pointer_move(drag_col, py);
                    }
                } else if began {
                    if let Some([px, py]) = bg_pointer.at
                        && let Some(col_idx) = st.column_at(*rect, px, py)
                    {
                        if !*disabled {
                            if self.focused == Some(*id) && st.focused_col != Some(col_idx) {
                                st.reel.snap_minute_on_blur();
                            }
                            self.focused = Some(*id);
                            self.glass_keyboard_focused = None;
                            st.focused_col = Some(col_idx);
                            st.pressed = true;
                            if st.reel.pointer_down(col_idx, py) {
                                st.dragging_col = Some(col_idx);
                                moving = true;
                            }
                        }
                    } else if self.focused == Some(*id) {
                        st.blur();
                        self.focused = None;
                        moving = true;
                    }
                }
                moving |= st.reel.step(dt);
            }
        }
        moving |= self.step_parts(bg_pointer, dt);
        self.was_down = pointer.down;
        moving
    }

    /// Delivers a vertical wheel event (`dy` in browser pixels, positive scrolls forward/down)
    /// to any [`Node::DateReel`] column under `at`. `discrete` marks stepped mouse-wheel notches.
    pub fn wheel(&mut self, items: &[Item], at: [f32; 2], dy: f32, discrete: bool) -> bool {
        let modal_dialog_open = items.iter().any(|it| {
            matches!(it, Item::Dialog { id, .. }
                if self.dialogs.get(id).is_some_and(|s| s.motion.is_open()))
        });
        if modal_dialog_open {
            return false;
        }
        for item in items {
            if let Item::DateReel {
                id, rect, disabled, ..
            } = item
                && !*disabled
                && let Some(st) = self.date_reels.get_mut(id)
                && let Some(col_idx) = st.column_at(*rect, at[0], at[1])
            {
                return st.reel.wheel(col_idx, dy, discrete);
            }
        }
        false
    }

    /// Delivers a keyboard event to the focused [`Node::Input`], [`Node::Search`], or open [`Node::Dialog`].
    /// Returns `true` if state changed and a redraw is needed.
    pub fn key(&mut self, items: &[Item], key: Key) -> bool {
        if self.key_lists(items, key) {
            return true;
        }
        // Open modal dialog intercepts Escape, Enter, and text input when it has a field.
        for item in items {
            if let Item::Dialog {
                id,
                has_input,
                destructive,
                ..
            } = item
                && let Some(st) = self.dialogs.get_mut(id)
                && st.motion.is_open()
            {
                st.blink = 0.0;
                return match key {
                    Key::Escape => {
                        st.motion.close();
                        if self.focused == Some(*id) {
                            self.focused = None;
                        }
                        true
                    }
                    Key::Enter => {
                        if *destructive && !*has_input {
                            // Alert dialogs focus Cancel by default so Enter never auto-confirms.
                            st.motion.close();
                        } else {
                            if *has_input {
                                st.saved_value = st.buf.text.clone();
                            }
                            st.confirmed_count += 1;
                            st.motion.close();
                        }
                        if self.focused == Some(*id) {
                            self.focused = None;
                        }
                        true
                    }
                    other if *has_input => st.buf.handle(other),
                    _ => false,
                };
            }
        }
        // Escape dismisses any open Select, DropdownMenu, Popover, or Menu (`glass-popup.tsx:315`).
        if key == Key::Escape {
            let mut closed_popup = false;
            for item in items {
                match item {
                    Item::Select { id, .. } => {
                        if let Some(st) = self.selects.get_mut(id)
                            && st.popup.goal
                        {
                            st.popup.goal = false;
                            closed_popup = true;
                        }
                    }
                    Item::DropdownMenu { id, .. } => {
                        if let Some(st) = self.menus.get_mut(id)
                            && st.popup.goal
                        {
                            st.popup.goal = false;
                            closed_popup = true;
                        }
                    }
                    Item::Popover { id, .. } => {
                        if let Some(st) = self.popovers.get_mut(id)
                            && st.popup.goal
                        {
                            st.popup.goal = false;
                            closed_popup = true;
                        }
                    }
                    Item::Menu { id, .. } => {
                        if let Some(st) = self.grow_menus.get_mut(id)
                            && st.popup.goal
                        {
                            st.popup.goal = false;
                            closed_popup = true;
                        }
                    }
                    _ => {}
                }
            }
            if closed_popup {
                return true;
            }
        }
        if matches!(key, Key::Tab | Key::ShiftTab) {
            let search_consumes_tab = key == Key::Tab
                && self.focused.is_some_and(|fid| {
                    items.iter().any(|it| {
                        matches!(it, Item::Search { id, .. } if *id == fid)
                            && self
                                .searches
                                .get(&fid)
                                .is_some_and(|s| !s.buf.text.is_empty())
                    })
                });
            if !search_consumes_tab {
                #[derive(Clone, Copy, PartialEq, Eq)]
                enum FocusTarget {
                    Widget(u32),
                    DateReelCol(u32, usize),
                }
                let mut targets = Vec::new();
                for it in items {
                    match it {
                        Item::ActionButton { id, disabled, .. } if !*disabled => {
                            targets.push(FocusTarget::Widget(*id));
                        }
                        Item::SlideToConfirm { id, disabled, .. } if !*disabled => {
                            targets.push(FocusTarget::Widget(*id));
                        }
                        Item::PlainButton { id, .. } => {
                            targets.push(FocusTarget::Widget(*id));
                        }
                        Item::Glass { id, material, .. } if *material != Material::Card => {
                            targets.push(FocusTarget::Widget(*id));
                        }
                        Item::DateReel {
                            id,
                            columns,
                            disabled,
                            ..
                        } if !*disabled => {
                            for col in 0..columns.len() {
                                targets.push(FocusTarget::DateReelCol(*id, col));
                            }
                        }
                        _ => {}
                    }
                }
                if !targets.is_empty() {
                    let prev_id = self.focused;
                    let current = prev_id.map(|fid| {
                        if let Some(col) = self.date_reels.get(&fid).and_then(|s| s.focused_col) {
                            FocusTarget::DateReelCol(fid, col)
                        } else {
                            FocusTarget::Widget(fid)
                        }
                    });
                    let next = match current.and_then(|cur| targets.iter().position(|&t| t == cur))
                    {
                        Some(pos) => {
                            if key == Key::ShiftTab {
                                targets[(pos + targets.len() - 1) % targets.len()]
                            } else {
                                targets[(pos + 1) % targets.len()]
                            }
                        }
                        None => {
                            if key == Key::ShiftTab {
                                targets[targets.len() - 1]
                            } else {
                                targets[0]
                            }
                        }
                    };
                    let next_id = match next {
                        FocusTarget::Widget(id) | FocusTarget::DateReelCol(id, _) => id,
                    };
                    if let Some(p) = prev_id
                        && p != next_id
                    {
                        if let Some(st) = self.slides.get_mut(&p) {
                            st.blur();
                        }
                        if let Some(st) = self.actions.get_mut(&p) {
                            st.keyboard_focused = false;
                        }
                        if let Some(st) = self.plain_buttons.get_mut(&p) {
                            st.keyboard_focused = false;
                        }
                        if let Some(st) = self.date_reels.get_mut(&p) {
                            st.blur();
                        }
                    }
                    self.focused = Some(next_id);
                    self.glass_keyboard_focused = None;
                    match next {
                        FocusTarget::Widget(id) => {
                            if let Some(st) = self.actions.get_mut(&id) {
                                st.keyboard_focused = true;
                            } else if let Some(st) = self.slides.get_mut(&id) {
                                st.keyboard_focused = true;
                            } else if let Some(st) = self.plain_buttons.get_mut(&id) {
                                st.keyboard_focused = true;
                            } else {
                                self.glass_keyboard_focused = Some(id);
                            }
                        }
                        FocusTarget::DateReelCol(id, col) => {
                            if let Some(st) = self.date_reels.get_mut(&id) {
                                if prev_id == Some(id) && st.focused_col != Some(col) {
                                    st.reel.snap_minute_on_blur();
                                }
                                st.focused_col = Some(col);
                                st.pressed = false;
                            }
                        }
                    }
                    return true;
                }
            }
        }
        let Some(fid) = self.focused else {
            return false;
        };
        for item in items {
            if let Item::ActionButton { id, rect, .. } = item
                && *id == fid
                && matches!(key, Key::Enter | Key::Char(' '))
                && let Some(st) = self.actions.get_mut(id)
            {
                if st.activate(&mut self.fonts) {
                    st.motion.flash_center(*rect);
                    return true;
                }
                return false;
            }
            if let Item::SlideToConfirm { id, rect, .. } = item
                && *id == fid
                && let Some(st) = self.slides.get_mut(id)
            {
                let sk = match key {
                    Key::Left => Some(SlideKey::Left),
                    Key::Right => Some(SlideKey::Right),
                    Key::Up => Some(SlideKey::Up),
                    Key::Down => Some(SlideKey::Down),
                    Key::PageUp => Some(SlideKey::PageUp),
                    Key::PageDown => Some(SlideKey::PageDown),
                    Key::Home => Some(SlideKey::Home),
                    Key::End => Some(SlideKey::End),
                    Key::Enter | Key::Char(' ') => Some(SlideKey::Hold),
                    _ => None,
                };
                if let Some(sk) = sk {
                    return st.key_down(*rect, sk);
                }
                return false;
            }
            if let Item::Input { id, .. } = item
                && *id == fid
                && let Some(st) = self.inputs.get_mut(id)
            {
                st.blink = 0.0;
                if key == Key::Escape {
                    if !st.buf.text.is_empty() {
                        st.buf.clear();
                        return true;
                    }
                    self.focused = None;
                    return true;
                }
                return st.buf.handle(key);
            }
            if let Item::Search {
                id, layers, limit, ..
            } = item
                && *id == fid
                && let Some(st) = self.searches.get_mut(id)
            {
                st.blink = 0.0;
                let results = search_results(layers, &st.buf.text, st.active_layer, *limit);
                match key {
                    Key::Escape => {
                        if !st.buf.text.is_empty() {
                            st.buf.clear();
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                            return true;
                        }
                        if st.active_layer.is_some() {
                            st.active_layer = None;
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                            return true;
                        }
                        self.focused = None;
                        return true;
                    }
                    Key::Tab => {
                        if !st.buf.text.is_empty()
                            && let Some((first, _)) = results.first()
                            && fold_search(&first.label).starts_with(&fold_search(&st.buf.text))
                        {
                            st.buf.set(first.label.clone());
                            return true;
                        }
                        return false;
                    }
                    Key::Right
                        if !st.buf.text.is_empty()
                            && !st.buf.selected_all
                            && st.buf.cursor == st.buf.len_chars() =>
                    {
                        if let Some((first, _)) = results.first()
                            && fold_search(&first.label).starts_with(&fold_search(&st.buf.text))
                            && first.label.chars().count() > st.buf.text.chars().count()
                        {
                            st.buf.set(first.label.clone());
                            return true;
                        }
                        return st.buf.handle(Key::Right);
                    }
                    Key::Down => {
                        if !results.is_empty() {
                            if st.hl.shown().is_some() {
                                st.highlighted = (st.highlighted + 1) % results.len();
                            }
                            st.hl.key(Some(st.highlighted));
                            return true;
                        }
                        return false;
                    }
                    Key::Up => {
                        if !results.is_empty() {
                            if st.hl.shown().is_some() {
                                st.highlighted =
                                    (st.highlighted + results.len() - 1) % results.len();
                            }
                            st.hl.key(Some(st.highlighted));
                            return true;
                        }
                        return false;
                    }
                    Key::Enter => {
                        if let Some((picked, _)) = results.get(st.highlighted) {
                            st.last_opened = Some(picked.label.clone());
                            st.buf.clear();
                            st.active_layer = None;
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                            return true;
                        }
                        return false;
                    }
                    Key::Backspace if st.buf.text.is_empty() => {
                        if st.active_layer.take().is_some() {
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            return true;
                        }
                        return false;
                    }
                    other => {
                        let changed = st.buf.handle(other);
                        if changed {
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                        }
                        return changed;
                    }
                }
            }
            if let Item::Glass { id, material, .. } = item
                && *id == fid
                && *material != Material::Card
                && matches!(key, Key::Enter | Key::Char(' '))
            {
                self.clicked_buttons.push(*id);
                return true;
            }
            if let Item::DateReel { id, .. } = item
                && *id == fid
                && let Some(st) = self.date_reels.get_mut(id)
            {
                st.pressed = false;
                let col = st.focused_col.unwrap_or(0);
                let dk = match key {
                    Key::Left => Some(DateReelKey::Left),
                    Key::Right => Some(DateReelKey::Right),
                    Key::Up => Some(DateReelKey::Up),
                    Key::Down => Some(DateReelKey::Down),
                    Key::PageUp => Some(DateReelKey::PageUp),
                    Key::PageDown => Some(DateReelKey::PageDown),
                    Key::Home => Some(DateReelKey::Home),
                    Key::End => Some(DateReelKey::End),
                    Key::Char(c) => Some(DateReelKey::Char(c)),
                    _ => None,
                };
                if let Some(dk) = dk {
                    let (handled, next_col) = st.reel.key(col, dk);
                    st.focused_col = Some(next_col);
                    return handled;
                }
                return false;
            }
        }
        false
    }

    /// Delivers a key-release event to the focused widget (e.g. cancels Space/Enter hold glide
    /// on a [`Node::SlideToConfirm`]). Returns `true` if state changed.
    pub fn key_up(&mut self, items: &[Item], key: Key) -> bool {
        let Some(fid) = self.focused else {
            return false;
        };
        if !matches!(key, Key::Enter | Key::Char(' ')) {
            return false;
        }
        for item in items {
            if let Item::SlideToConfirm { id, .. } = item
                && *id == fid
                && let Some(st) = self.slides.get_mut(id)
            {
                return st.key_up(SlideKey::Hold);
            }
        }
        false
    }

    /// Cancels active keyboard hold/step state and clears focus on window/keyboard blur.
    pub fn blur(&mut self, _items: &[Item]) -> bool {
        let mut changed = false;
        for st in self.slides.values_mut() {
            changed |= st.blur();
        }
        self.glass_keyboard_focused = None;
        if let Some(fid) = self.focused.take() {
            if let Some(st) = self.actions.get_mut(&fid) {
                st.keyboard_focused = false;
            }
            if let Some(st) = self.plain_buttons.get_mut(&fid) {
                st.keyboard_focused = false;
            }
            if let Some(st) = self.date_reels.get_mut(&fid) {
                st.blur();
            }
            changed = true;
        }
        changed
    }

    /// Opens and closes the items of Button Groups under the pointer, and runs the badges'
    /// words; true while any of it moves.
    fn step_parts(&mut self, pointer: Pointer, dt: f32) -> bool {
        let mut moving = false;
        let step = dt / REVEAL_DURATION;
        let inside = |rect: &[f32; 4]| {
            pointer.at.is_some_and(|[x, y]| {
                x >= rect[0] && y >= rect[1] && x < rect[0] + rect[2] && y < rect[1] + rect[3]
            })
        };
        // An item pressed stays open while held, wherever the pointer goes, and while it is held
        // no other item opens under the pointer (the kit's pointer capture).
        if pointer.down && !self.was_down {
            self.grabbed = self
                .places
                .iter()
                .find(|(_, (r, _))| inside(r))
                .map(|(id, _)| *id);
        } else if !pointer.down {
            self.grabbed = None;
        }
        self.was_down = pointer.down;
        for (id, (rect, open)) in &self.places {
            let over = match self.grabbed {
                Some(g) => g == *id,
                None => !pointer.down && inside(rect),
            };
            let target = match open {
                Open::Always => 1.0,
                Open::Hover if over => 1.0,
                _ => 0.0,
            };
            let now = self.opens.entry(*id).or_insert(target);
            if (*now - target).abs() <= step {
                *now = target;
            } else {
                *now = (*now + step * (target - *now).signum()).clamp(0.0, 1.0);
                moving = true;
            }
        }
        for (offset, rate) in self.badges.values_mut() {
            *offset += dt * BADGE_SPEED * *rate;
            moving = true;
        }
        moving
    }
}

/// Moves an open popup list's one highlight (docs/TASARIM.md): onto the row under the pointer
/// at once, a step stronger while pressed, fading once the pointer has left; gone when shut.
fn list_highlight(
    hl: &mut agentwm_gfx::design::Highlight,
    open: bool,
    under: Option<usize>,
    down: bool,
    dt: f32,
) -> bool {
    if !open {
        let was = hl.shown().is_some();
        *hl = agentwm_gfx::design::Highlight::default();
        return was;
    }
    let mut moving = hl.pointer(under);
    let pressed = down && under.is_some();
    if hl.pressed != pressed {
        hl.pressed = pressed;
        moving = true;
    }
    moving | hl.step(dt)
}
