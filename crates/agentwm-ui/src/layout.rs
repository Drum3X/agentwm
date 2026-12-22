use agentwm_gfx::liquid::{
    DateReel, DateReelConfig, Tabs,
    controls::{Checkbox, Control, Slider, Switch},
    date_reel::params as date_reel_params,
    field::search_tune,
    overlay::accordion as accordion_tune,
};
use agentwm_text::{Run, Style};

use crate::widgets::{
    action_button::{ActionButtonSpec, ActionButtonState, ActionResetState, action_metrics},
    date_reel::{DateReelState, measure_columns},
    slide_to_confirm::{SlideSpec, SlideToConfirmState, slide_metrics},
};
use crate::*;

use crate::paint::wrap_lines;
use crate::state::*;

impl Ui {
    /// How big `node` is.
    pub fn measure(&mut self, node: &Node) -> [f32; 2] {
        match node {
            Node::Row {
                children,
                gap,
                pad,
                align,
            }
            | Node::Column {
                children,
                gap,
                pad,
                align,
            } => {
                let row = matches!(node, Node::Row { .. });
                let sizes: Vec<[f32; 2]> = children.iter().map(|c| self.measure(c)).collect();
                let (along, across) = if row { (0, 1) } else { (1, 0) };
                let length = sizes.iter().map(|s| s[along]).sum::<f32>()
                    + gap * sizes.len().saturating_sub(1) as f32;
                let thick = self.across(children, &sizes, across, *align).0;
                let mut size = [0.0; 2];
                size[along] = length;
                size[across] = thick;
                [size[0] + pad[1] + pad[3], size[1] + pad[0] + pad[2]]
            }
            Node::Text { text, style, .. } => {
                let run = self.fonts.shape(text, style);
                [run.width, run.height()]
            }
            Node::OnPage { child, .. } => self.measure(child),
            Node::Glass { child, min, .. } => {
                let s = self.measure(child);
                [s[0].max(min[0]), s[1].max(min[1])]
            }
            Node::Space { size } => *size,
            Node::Island { area, .. } => *area,
            Node::SelectList { options, width, .. } => {
                [*width, options.len() as f32 * SELECT_OPTION_H]
            }
            Node::Line {
                text,
                style,
                height,
                ..
            } => [self.fonts.shape(text, style).width, *height],
            Node::Dim { child, .. } => self.measure(child),
            Node::Fill { size, .. } => *size,
            Node::Apart {
                children,
                length,
                vertical,
                align,
            } => {
                let sizes: Vec<[f32; 2]> = children.iter().map(|c| self.measure(c)).collect();
                let across = usize::from(!*vertical);
                let thick = self.across(children, &sizes, across, *align).0;
                if *vertical {
                    [thick, *length]
                } else {
                    [*length, thick]
                }
            }
            Node::Icon { size, .. } | Node::IconButton { size, .. } => [*size, *size],
            Node::Item {
                id,
                icon: _,
                word,
                open,
                size,
                ..
            } => {
                let o = self.open_of(*id, *open);
                let m = size.item();
                let word = if word.is_empty() {
                    0.0
                } else {
                    m.gap + self.fonts.shape(word, &Style::new(m.font, 600)).width
                };
                [
                    (2.0 * m.room * o + m.icon + word * o).max(m.height),
                    m.height,
                ]
            }
            Node::Badge { .. } => [BADGE.0, BADGE.1],
            Node::Select { label, width, .. } => {
                let label_h = if label.is_empty() {
                    0.0
                } else {
                    self.fonts.shape(label, &text_style(ts::BODY, 500)).height() + 8.0
                };
                [*width, label_h + SELECT_TRIGGER_H]
            }
            Node::DropdownMenu { label, .. } => {
                let label_w = self.fonts.shape(label, &text_style(ts::BODY, 600)).width;
                // px-6 (24 either side) + 1 px clear border either side + gap-2 (8) + 16 px chevron.
                [label_w + 2.0 * (24.0 + 1.0) + 8.0 + 16.0, SELECT_TRIGGER_H]
            }
            Node::Tabs { options, size, .. } => {
                let (h, pad_x, font) = tabs_metrics(*size);
                let total_w: f32 = options
                    .iter()
                    .map(|o| self.fonts.shape(o, &Style::new(font, 600)).width + 2.0 * pad_x)
                    .sum::<f32>()
                    + TABS_GAP * options.len().saturating_sub(1) as f32
                    + 2.0 * TABS_PAD;
                [total_w, h + 2.0 * TABS_PAD]
            }
            Node::Popover {
                id, label, actions, ..
            } => {
                let shown = self
                    .popovers
                    .get(id)
                    .and_then(|s| s.picked)
                    .and_then(|idx| actions.get(idx))
                    .map_or(label.as_str(), |a| a.label.as_str());
                let w = self.fonts.shape(shown, &text_style(ts::BODY, 500)).width;
                // px-5 (20 either side) + 1 px clear border either side + 16 px icon + gap-2 (8).
                [w + 2.0 * (20.0 + 1.0) + 16.0 + 8.0, SELECT_TRIGGER_H]
            }
            Node::Menu { .. } => [SELECT_TRIGGER_H, SELECT_TRIGGER_H],
            Node::Switch { size, .. } => {
                Control::Switch(Switch::new(false, switch_height(*size))).size()
            }
            Node::Checkbox { size, circle, .. } => {
                Control::Checkbox(Checkbox::new(false, checkbox_size(*size), *circle)).size()
            }
            Node::Slider { width, size, .. } => {
                Control::Slider(Slider::new(0.0, *width, slider_track(*size))).size()
            }
            Node::Input { size, width, .. } => [*width, input_metrics(*size).0],
            Node::Search { width, .. } => [*width, search_tune::HEIGHT],
            Node::Dialog {
                id,
                trigger_icon,
                trigger_label,
                initial_value,
                ..
            } => {
                let label = self
                    .dialogs
                    .get(id)
                    .filter(|st| initial_value.is_some() && !st.saved_value.is_empty())
                    .map(|st| st.saved_value.as_str())
                    .unwrap_or(trigger_label.as_str());
                let run = self.fonts.shape(label, &text_style(ts::BODY, 600));
                let icon_w = if trigger_icon.is_some() {
                    18.0 + 8.0
                } else {
                    0.0
                };
                [(icon_w + run.width + 44.0).max(112.0), 48.0]
            }
            Node::Accordion {
                id,
                items,
                initial_open,
                width,
            } => {
                let st = self
                    .accordions
                    .entry(*id)
                    .or_insert_with(|| AccordionState::new(items.len(), *initial_open));
                let max_body = st.ensure_cache(&mut self.fonts, items, *width).max_body;
                let h =
                    items.len() as f32 * ACCORDION_HEADER_H + max_body + 2.0 * accordion_tune::GAP;
                [*width, h.max(ACCORDION_HEADER_H)]
            }
            Node::Toaster {
                trigger_icon,
                trigger_label,
                ..
            } => {
                let run = self.fonts.shape(trigger_label, &text_style(ts::BODY, 600));
                let icon_w = if trigger_icon.is_some() {
                    18.0 + 8.0
                } else {
                    0.0
                };
                [(icon_w + run.width + 44.0).max(112.0), 48.0]
            }
            Node::ActionButton {
                id, label, size, ..
            } => {
                if let Some(st) = self.actions.get(id) {
                    st.current_size()
                } else {
                    let m = action_metrics(*size);
                    let w = self.fonts.shape(label, &Style::new(m.font, 600)).width;
                    [m.pl + w + m.apart, m.h]
                }
            }
            Node::ActionReset { label, .. } => {
                let run = self.fonts.shape(label, &text_style(ts::BODY, 400));
                [14.0 + 6.0 + run.width, run.height().max(20.0)]
            }
            Node::SlideToConfirm { size, width, .. } => [*width, slide_metrics(*size).h],
            Node::PlainButton { size, .. } => *size,
            Node::DateReel {
                id,
                mode,
                default_value,
                min,
                max,
                hour_cycle,
                locale,
                minute_step,
                unavailable,
                intro,
                disabled,
                read_only,
            } => {
                let cfg = DateReelConfig {
                    mode: *mode,
                    default_value: default_value.clone(),
                    min: min.clone(),
                    max: max.clone(),
                    hour_cycle: *hour_cycle,
                    locale: *locale,
                    minute_step: *minute_step,
                    unavailable: unavailable.clone(),
                    intro: *intro,
                    disabled: *disabled,
                    read_only: *read_only,
                };
                let w: f32 = if let Some(st) = self.date_reels.get(id)
                    && st.reel.config() == &cfg
                {
                    st.total_width()
                } else {
                    let reel = DateReel::new(cfg);
                    measure_columns(&mut self.fonts, &reel).into_iter().sum()
                };
                [w, date_reel_params::HEIGHT]
            }
            Node::Counter { value, style, .. } => {
                crate::widgets::counter::measure(&mut self.fonts, *value, style)
            }
        }
    }

    /// `node` laid out with its top left corner at `at`; content on glass takes its colour
    /// `dark` of the way from light glass (0) to dark (1).
    pub fn layout(&mut self, node: &Node, at: [f32; 2], dark: f32) -> Vec<Item> {
        let mut items = Vec::new();
        self.place(node, at, dark, &mut items);
        items
    }

    pub(crate) fn place(&mut self, node: &Node, at: [f32; 2], dark: f32, out: &mut Vec<Item>) {
        let size = self.measure(node);
        match node {
            Node::Row {
                children,
                gap,
                pad,
                align,
            }
            | Node::Column {
                children,
                gap,
                pad,
                align,
            } => {
                let row = matches!(node, Node::Row { .. });
                let (along, across) = if row { (0, 1) } else { (1, 0) };
                let inner = [size[0] - pad[1] - pad[3], size[1] - pad[0] - pad[2]];
                let pen = [at[0] + pad[3], at[1] + pad[0]];
                let gaps = vec![*gap; children.len()];
                self.flow(
                    children,
                    &gaps,
                    along,
                    *align,
                    pen,
                    inner[across],
                    dark,
                    out,
                );
            }
            Node::Text {
                text,
                style,
                colour,
            } => {
                let run = self.fonts.shape(text, style);
                let baseline = at[1] + run.ascent;
                out.push(Item::Text {
                    run,
                    x: at[0],
                    baseline,
                    colour: colour.pick(dark),
                    alpha: 1.0,
                });
            }
            Node::Island {
                id,
                label,
                max_label,
                size: s,
                material,
                content,
                islets,
                area,
            } => self.place_island(
                *id,
                label,
                *max_label,
                *s,
                *material,
                content.as_deref(),
                islets,
                *area,
                at,
                dark,
                out,
            ),
            Node::SelectList {
                id,
                options,
                width,
                start,
                keys,
            } => self.place_select_list(*id, options, *width, *start, *keys, at, dark, out),
            Node::OnPage { id, child } => {
                out.push(Item::Probe {
                    id: *id,
                    body: [at[0], at[1], size[0], size[1]],
                });
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                self.place(child, at, dark, out);
            }
            Node::Glass {
                id,
                child,
                radius,
                material,
                ..
            } => {
                let start = out.len();
                out.push(Item::Glass {
                    id: *id,
                    body: [at[0], at[1], size[0], size[1]],
                    radius: *radius,
                    material: *material,
                    children: 0,
                });
                // Content on this glass takes its colour from how dark this glass turned out.
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let s = self.measure(child);
                let inside = [
                    at[0] + (size[0] - s[0]) / 2.0,
                    at[1] + (size[1] - s[1]) / 2.0,
                ];
                self.place(child, inside, dark, out);
                let count = out.len() - start - 1;
                if let Item::Glass { children, .. } = &mut out[start] {
                    *children = count;
                }
            }
            Node::Item {
                id,
                icon,
                word,
                open,
                size: s,
                colour,
            } => {
                let o = self.open_of(*id, *open);
                let m = s.item();
                self.places
                    .insert(*id, ([at[0], at[1], size[0], size[1]], *open));
                let c = colour.pick(dark);
                let run = self.fonts.shape(word, &Style::new(m.font, 600));
                let gap = if word.is_empty() { 0.0 } else { m.gap };
                let left = at[0] + (size[0] - (m.icon + (gap + run.width) * o)) / 2.0;
                out.push(Item::Icon {
                    icon: *icon,
                    at: [left, at[1] + (m.height - m.icon) / 2.0],
                    size: m.icon,
                    colour: c,
                    filled: false,
                });
                if o > 0.01 {
                    let baseline = at[1] + (m.height - run.height()) / 2.0 + run.ascent;
                    out.push(Item::Text {
                        run,
                        x: left + m.icon + m.gap,
                        baseline,
                        colour: c,
                        alpha: o,
                    });
                }
            }
            Node::Badge {
                id,
                word,
                fill,
                ink,
            } => {
                let mut style = text_style(ts::SUBHEADLINE, 600);
                style.tracking = -0.01;
                let run = self.fonts.shape(word, &style);
                let offset = self.badges.get(id).map_or(0.0, |b| b.0);
                out.push(Item::Badge {
                    id: *id,
                    body: [at[0], at[1], size[0], size[1]],
                    run,
                    fill: *fill,
                    ink: *ink,
                    offset,
                });
            }
            Node::Select {
                id,
                label,
                placeholder,
                options,
                width,
            } => {
                // The label lies on the page, not on the control's glass.
                let label_colour = Colour::TEXT.pick(dark);
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let (label_run, trigger_y) = if label.is_empty() {
                    (None, at[1])
                } else {
                    let run = self.fonts.shape(label, &text_style(ts::BODY, 500));
                    let h = run.height();
                    (Some(run), at[1] + h + 8.0)
                };
                let state = self.selects.entry(*id).or_default();
                let selected = state.selected;
                let hovered = state.hovered;
                let shown = selected
                    .and_then(|i| options.get(i))
                    .map_or(placeholder.as_str(), |o| o.label.as_str());
                let value_run = self.fonts.shape(shown, &text_style(ts::BODY, 500));
                let hints: Vec<Option<Run>> = options
                    .iter()
                    .map(|o| {
                        o.hint
                            .as_ref()
                            .map(|h| self.fonts.shape(h, &text_style(ts::CALLOUT, 500)))
                    })
                    .collect();
                let opt_runs: Vec<(Run, bool)> = options
                    .iter()
                    .enumerate()
                    .map(|(i, o)| {
                        let weight = if selected == Some(i) { 600 } else { 500 };
                        (
                            self.fonts.shape(&o.label, &text_style(ts::BODY, weight)),
                            o.disabled,
                        )
                    })
                    .collect();
                let control = [at[0], trigger_y, *width, SELECT_TRIGGER_H];
                let panel_h = 2.0 * SELECT_PANEL_PAD + options.len() as f32 * SELECT_OPTION_H;
                let panel = [
                    at[0],
                    trigger_y + SELECT_TRIGGER_H + SELECT_GAP,
                    *width,
                    panel_h,
                ];
                out.push(Item::Select {
                    id: *id,
                    label_run,
                    label_at: [at[0], at[1]],
                    control,
                    panel,
                    value_run,
                    options: opt_runs,
                    hints,
                    selected,
                    hovered,
                    dark,
                    text_colour,
                    label_colour,
                });
            }
            Node::DropdownMenu { id, label, entries } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let label_run = self.fonts.shape(label, &text_style(ts::BODY, 600));
                let control = [at[0], at[1], size[0], size[1]];
                let mut inner_w = MENU_MIN_W - 2.0 * SELECT_PANEL_PAD;
                let shaped: Vec<Option<Run>> = entries
                    .iter()
                    .map(|e| match e {
                        MenuEntry::Action { icon, label, .. } => {
                            let run = self.fonts.shape(label, &text_style(ts::BODY, 500));
                            let icon_w = if icon.is_some() { 16.0 + 10.0 } else { 0.0 };
                            inner_w = inner_w.max(run.width + icon_w + 2.0 * SELECT_OPTION_PAD_X);
                            Some(run)
                        }
                        MenuEntry::Separator => None,
                    })
                    .collect();
                let panel_w = inner_w + 2.0 * SELECT_PANEL_PAD;
                let panel_x = control[0] + (control[2] - panel_w) / 2.0;
                let panel_y = control[1] + control[3] + SELECT_GAP;
                let mut y = panel_y + SELECT_PANEL_PAD;
                let mut rows = Vec::with_capacity(entries.len());
                for (entry, run) in entries.iter().zip(shaped) {
                    match entry {
                        MenuEntry::Action {
                            icon,
                            destructive,
                            disabled,
                            ..
                        } => {
                            rows.push(MenuRow::Action {
                                icon: *icon,
                                run: run.expect("action has run"),
                                destructive: *destructive,
                                disabled: *disabled,
                                rect: [panel_x + SELECT_PANEL_PAD, y, inner_w, SELECT_OPTION_H],
                            });
                            y += SELECT_OPTION_H;
                        }
                        MenuEntry::Separator => {
                            rows.push(MenuRow::Separator {
                                rect: [panel_x + SELECT_PANEL_PAD, y, inner_w, MENU_SEP_H],
                            });
                            y += MENU_SEP_H;
                        }
                    }
                }
                let panel_h = (y - panel_y) + SELECT_PANEL_PAD;
                let hovered = self.menus.entry(*id).or_default().hovered;
                out.push(Item::DropdownMenu {
                    id: *id,
                    control,
                    panel: [panel_x, panel_y, panel_w, panel_h],
                    label_run,
                    rows,
                    hovered,
                    dark,
                    text_colour,
                });
            }
            Node::Tabs {
                id,
                options,
                initial,
                size: sz,
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let (h, pad_x, font) = tabs_metrics(*sz);
                let state = self
                    .tabs
                    .entry(*id)
                    .or_insert_with(|| Tabs::new(*initial, options.len()));
                let selected = state.selected.min(options.len().saturating_sub(1));
                let mut pen_x = at[0] + TABS_PAD;
                let mut laid = Vec::with_capacity(options.len());
                for label in options {
                    let run = self.fonts.shape(label, &Style::new(font, 600));
                    let w = run.width + 2.0 * pad_x;
                    laid.push((run, [pen_x, at[1] + TABS_PAD, w, h]));
                    pen_x += w + TABS_GAP;
                }
                out.push(Item::Tabs {
                    id: *id,
                    track: [at[0], at[1], size[0], size[1]],
                    options: laid,
                    selected,
                    dark,
                });
            }
            Node::Popover {
                id,
                icon,
                label,
                title,
                description,
                actions,
                width: pop_w,
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let control = [at[0], at[1], size[0], SELECT_TRIGGER_H];
                let (picked, hovered) = {
                    let st = self.popovers.entry(*id).or_default();
                    (st.picked, st.hovered)
                };
                let shown = picked
                    .and_then(|idx| actions.get(idx))
                    .map_or(label.as_str(), |a| a.label.as_str());
                let trigger_run = self.fonts.shape(shown, &text_style(ts::BODY, 500));
                let title_run = self.fonts.shape(title, &text_style(ts::TITLE3, 600));
                let inner_w = (*pop_w - 2.0 * POPOVER_PAD).max(80.0);
                let desc_runs = wrap_lines(
                    &mut self.fonts,
                    description,
                    &text_style(ts::BODY, 400),
                    inner_w,
                );
                let desc_line_h = 20.0;
                let desc_h = desc_runs.len() as f32 * desc_line_h;
                let actions_h = actions.len() as f32 * POPOVER_ACTION_H
                    + actions.len().saturating_sub(1) as f32 * POPOVER_ACTION_GAP;
                let panel_h = POPOVER_PAD
                    + title_run.height()
                    + 4.0
                    + desc_h
                    + POPOVER_GAP
                    + actions_h
                    + POPOVER_PAD;
                let panel_x = control[0] + (control[2] - *pop_w) / 2.0;
                let panel_y = control[1] + (control[3] - panel_h) / 2.0;
                let mut ay =
                    panel_y + POPOVER_PAD + title_run.height() + 4.0 + desc_h + POPOVER_GAP;
                let mut laid_actions = Vec::with_capacity(actions.len());
                for act in actions {
                    let run = self.fonts.shape(&act.label, &text_style(ts::BODY, 600));
                    laid_actions.push((
                        act.icon,
                        run,
                        [panel_x + POPOVER_PAD, ay, inner_w, POPOVER_ACTION_H],
                    ));
                    ay += POPOVER_ACTION_H + POPOVER_ACTION_GAP;
                }
                out.push(Item::Popover {
                    id: *id,
                    icon: *icon,
                    control,
                    panel: [panel_x, panel_y, *pop_w, panel_h],
                    trigger_run,
                    title_run,
                    desc_runs,
                    actions: laid_actions,
                    hovered,
                    dark,
                    text_colour,
                });
            }
            Node::Menu { id, icon, entries } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let control = [at[0], at[1], SELECT_TRIGGER_H, SELECT_TRIGGER_H];
                let mut max_row_w = 0.0f32;
                let mut shaped = Vec::with_capacity(entries.len());
                for e in entries {
                    match e {
                        MenuEntry::Action {
                            icon,
                            label,
                            destructive,
                            disabled,
                        } => {
                            let run = self.fonts.shape(label, &text_style(ts::BODY, 500));
                            let icon_w = if icon.is_some() { 16.0 + 10.0 } else { 0.0 };
                            max_row_w =
                                max_row_w.max(icon_w + run.width + 2.0 * SELECT_OPTION_PAD_X);
                            shaped.push(Some((*icon, run, *destructive, *disabled)));
                        }
                        MenuEntry::Separator => shaped.push(None),
                    }
                }
                let panel_w = (max_row_w + 2.0 * SELECT_PANEL_PAD).max(MENU_MIN_W);
                let panel_x = control[0] + (control[2] - panel_w) / 2.0;
                let panel_y = control[1] + control[3] + 8.0;
                let inner_w = panel_w - 2.0 * SELECT_PANEL_PAD;
                let mut y = panel_y + SELECT_PANEL_PAD;
                let mut rows = Vec::with_capacity(entries.len());
                for item in shaped {
                    match item {
                        Some((ic, run, destructive, disabled)) => {
                            rows.push(MenuRow::Action {
                                icon: ic,
                                run,
                                destructive,
                                disabled,
                                rect: [panel_x + SELECT_PANEL_PAD, y, inner_w, MENU_ITEM_H],
                            });
                            y += MENU_ITEM_H;
                        }
                        None => {
                            rows.push(MenuRow::Separator {
                                rect: [panel_x + SELECT_PANEL_PAD, y, inner_w, MENU_SEP_H],
                            });
                            y += MENU_SEP_H;
                        }
                    }
                }
                let panel_h = (y - panel_y) + SELECT_PANEL_PAD;
                let hovered = self.grow_menus.entry(*id).or_default().hovered;
                out.push(Item::Menu {
                    id: *id,
                    icon: *icon,
                    control,
                    panel: [panel_x, panel_y, panel_w, panel_h],
                    rows,
                    hovered,
                    dark,
                    text_colour,
                });
            }
            Node::Switch {
                id,
                initial,
                size: sz,
                color,
            } => {
                let h = switch_height(*sz);
                self.controls.entry(*id).or_insert_with(|| {
                    let mut s = Switch::new(*initial, h);
                    s.color = *color;
                    ControlState::new(Control::Switch(s))
                });
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                out.push(Item::Control {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    dark,
                });
            }
            Node::Checkbox {
                id,
                initial,
                size: sz,
                circle,
                color,
            } => {
                let b = checkbox_size(*sz);
                self.controls.entry(*id).or_insert_with(|| {
                    let mut c = Checkbox::new(*initial, b, *circle);
                    c.color = *color;
                    ControlState::new(Control::Checkbox(c))
                });
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                out.push(Item::Control {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    dark,
                });
            }
            Node::Slider {
                id,
                initial,
                width: w,
                size: sz,
                color,
            } => {
                let th = slider_track(*sz);
                self.controls.entry(*id).or_insert_with(|| {
                    let mut s = Slider::new(*initial, *w, th);
                    s.color = *color;
                    ControlState::new(Control::Slider(s))
                });
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                out.push(Item::Control {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    dark,
                });
            }
            Node::Input {
                id,
                placeholder,
                start_icon,
                clearable,
                size: sz,
                ..
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let h = input_metrics(*sz).0;
                self.inputs.entry(*id).or_insert_with(|| InputState::new(h));
                out.push(Item::Input {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    size: *sz,
                    start_icon: *start_icon,
                    clearable: *clearable,
                    placeholder: placeholder.clone(),
                    dark,
                    text_colour,
                });
            }
            Node::Search {
                id,
                placeholder,
                layers,
                limit,
                layers_after,
                ..
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                self.searches
                    .entry(*id)
                    .or_insert_with(|| SearchState::new(layers.len().max(1)));
                out.push(Item::Search {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    placeholder: placeholder.clone(),
                    layers: layers.clone(),
                    limit: *limit,
                    layers_after: *layers_after,
                    dark,
                    text_colour,
                });
            }
            Node::Dialog {
                id,
                trigger_icon,
                trigger_label,
                title,
                description,
                initial_value,
                cancel_label,
                confirm_label,
                destructive,
                pane_width,
                canvas,
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let overlay_dark = self
                    .darks
                    .get(&(*id | OVERLAY_TONE_BIT))
                    .copied()
                    .unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let overlay_text_colour = Colour::TEXT.pick(overlay_dark);
                self.dialogs
                    .entry(*id)
                    .or_insert_with(|| DialogState::new(initial_value.as_deref()));
                let pane_height = dialog_pane_height(
                    &mut self.fonts,
                    title,
                    description,
                    *pane_width,
                    initial_value.is_some(),
                );
                out.push(Item::Dialog {
                    id: *id,
                    trigger_rect: [at[0], at[1], size[0], size[1]],
                    trigger_icon: *trigger_icon,
                    trigger_label: trigger_label.clone(),
                    title: title.clone(),
                    description: description.clone(),
                    has_input: initial_value.is_some(),
                    cancel_label: cancel_label.clone(),
                    confirm_label: confirm_label.clone(),
                    destructive: *destructive,
                    pane_width: *pane_width,
                    pane_height,
                    canvas: *canvas,
                    dark,
                    overlay_dark,
                    text_colour,
                    overlay_text_colour,
                });
            }
            Node::Accordion {
                id,
                items,
                initial_open,
                width,
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let st = self
                    .accordions
                    .entry(*id)
                    .or_insert_with(|| AccordionState::new(items.len(), *initial_open));
                let body_heights = st
                    .ensure_cache(&mut self.fonts, items, *width)
                    .body_heights
                    .clone();
                out.push(Item::Accordion {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    items: items.clone(),
                    body_heights,
                    dark,
                    text_colour,
                });
            }
            Node::Toaster {
                id,
                trigger_icon,
                trigger_label,
                title,
                presets,
                canvas,
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let overlay_dark = self
                    .darks
                    .get(&(*id | OVERLAY_TONE_BIT))
                    .copied()
                    .unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let overlay_text_colour = Colour::TEXT.pick(overlay_dark);
                self.toasters.entry(*id).or_insert_with(ToasterState::new);
                out.push(Item::Toaster {
                    id: *id,
                    trigger_rect: [at[0], at[1], size[0], size[1]],
                    trigger_icon: *trigger_icon,
                    trigger_label: trigger_label.clone(),
                    title: title.clone(),
                    presets: presets.clone(),
                    canvas: *canvas,
                    dark,
                    overlay_dark,
                    text_colour,
                    overlay_text_colour,
                });
            }
            Node::ActionButton {
                id,
                label,
                pending_label,
                success_label,
                error_label,
                icon,
                size: sz,
                material,
                text,
                reset_after,
                disabled,
                work,
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = text.pick(dark);
                let spec = ActionButtonSpec {
                    label: label.clone(),
                    pending_label: pending_label.clone(),
                    success_label: success_label.clone(),
                    error_label: error_label.clone(),
                    icon: *icon,
                    size: *sz,
                    material: *material,
                    text: *text,
                    reset_after: *reset_after,
                    disabled: *disabled,
                    work: *work,
                };
                if let Some(st) = self.actions.get_mut(id) {
                    st.sync_spec(&mut self.fonts, spec);
                } else {
                    self.actions
                        .insert(*id, ActionButtonState::new(&mut self.fonts, spec));
                }
                out.push(Item::ActionButton {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    label: label.clone(),
                    pending_label: pending_label.clone(),
                    success_label: success_label.clone(),
                    error_label: error_label.clone(),
                    icon: *icon,
                    size: *sz,
                    material: *material,
                    text: *text,
                    reset_after: *reset_after,
                    disabled: *disabled,
                    work: *work,
                    dark,
                    text_colour,
                });
            }
            Node::ActionReset { id, target, label } => {
                self.action_resets
                    .entry(*id)
                    .or_insert_with(ActionResetState::new);
                out.push(Item::ActionReset {
                    id: *id,
                    target: *target,
                    rect: [at[0], at[1], size[0], size[1]],
                    label: label.clone(),
                    dark,
                });
            }
            Node::SlideToConfirm {
                id,
                label,
                pending_label,
                success_label,
                error_label,
                icon,
                size: sz,
                width,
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
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let spec = SlideSpec {
                    label: label.clone(),
                    pending_label: pending_label.clone(),
                    success_label: success_label.clone(),
                    error_label: error_label.clone(),
                    icon: *icon,
                    size: *sz,
                    width: *width,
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
                if let Some(st) = self.slides.get_mut(id) {
                    st.sync_spec(spec);
                } else {
                    self.slides.insert(*id, SlideToConfirmState::new(spec));
                }
                out.push(Item::SlideToConfirm {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    label: label.clone(),
                    pending_label: pending_label.clone(),
                    success_label: success_label.clone(),
                    error_label: error_label.clone(),
                    icon: *icon,
                    size: *sz,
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
                    dark,
                });
            }
            Node::PlainButton {
                id,
                label,
                fill,
                text,
                style,
                ..
            } => {
                self.plain_buttons
                    .entry(*id)
                    .or_insert_with(PlainButtonState::new);
                out.push(Item::PlainButton {
                    id: *id,
                    label: label.clone(),
                    rect: [at[0], at[1], size[0], size[1]],
                    fill: *fill,
                    text: *text,
                    style: style.clone(),
                });
            }
            Node::DateReel {
                id,
                mode,
                default_value,
                min,
                max,
                hour_cycle,
                locale,
                minute_step,
                unavailable,
                intro,
                disabled,
                read_only,
            } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let cfg = DateReelConfig {
                    mode: *mode,
                    default_value: default_value.clone(),
                    min: min.clone(),
                    max: max.clone(),
                    hour_cycle: *hour_cycle,
                    locale: *locale,
                    minute_step: *minute_step,
                    unavailable: unavailable.clone(),
                    intro: *intro,
                    disabled: *disabled,
                    read_only: *read_only,
                };
                let cols = if let Some(st) = self.date_reels.get_mut(id) {
                    st.sync_config(&mut self.fonts, cfg);
                    st.col_widths.clone()
                } else {
                    let st = DateReelState::new(&mut self.fonts, cfg);
                    let cols = st.col_widths.clone();
                    self.date_reels.insert(*id, st);
                    cols
                };
                out.push(Item::DateReel {
                    id: *id,
                    rect: [at[0], at[1], size[0], size[1]],
                    columns: cols,
                    disabled: *disabled,
                    dark,
                });
            }
            Node::Counter {
                id,
                value,
                follow,
                style,
                colour,
            } => {
                let now = self.counter_clock;
                match self.counters.get_mut(id) {
                    Some(st) => {
                        st.sync(*value, *follow, style, now);
                    }
                    None => {
                        self.counters.insert(*id, CounterState::new(*value, style));
                    }
                }
                out.push(Item::Counter {
                    id: *id,
                    at,
                    colour: colour.pick(dark),
                });
            }
            Node::IconButton {
                id,
                icon,
                size,
                colour,
            } => out.push(Item::IconButton {
                id: *id,
                icon: *icon,
                rect: [at[0], at[1], *size, *size],
                colour: colour.pick(dark),
                dark,
            }),
            Node::Icon {
                icon,
                size,
                colour,
                filled,
            } => out.push(Item::Icon {
                icon: *icon,
                at,
                size: *size,
                colour: colour.pick(dark),
                filled: *filled,
            }),
            Node::Space { .. } => {}
            Node::Line {
                text,
                style,
                colour,
                height,
            } => {
                let run = self.fonts.shape(text, style);
                let baseline = at[1] + (height - run.height()) / 2.0 + run.ascent;
                out.push(Item::Text {
                    run,
                    x: at[0],
                    baseline,
                    colour: colour.pick(dark),
                    alpha: 1.0,
                });
            }
            Node::Dim { alpha, child } => {
                let from = out.len();
                self.place(child, at, dark, out);
                for item in &mut out[from..] {
                    if let Item::Text { alpha: a, .. } = item {
                        *a *= alpha;
                    }
                }
            }
            Node::Fill {
                size: s,
                radius,
                colour,
            } => out.push(Item::Fill {
                rect: [at[0], at[1], s[0], s[1]],
                radius: *radius,
                colour: *colour,
            }),
            Node::Apart {
                children,
                length,
                vertical,
                align,
            } => {
                let along = usize::from(*vertical);
                let sizes: Vec<[f32; 2]> = children.iter().map(|c| self.measure(c)).collect();
                let used: f32 = sizes.iter().map(|s| s[along]).sum();
                let between = if children.len() > 1 {
                    (length - used) / (children.len() - 1) as f32
                } else {
                    0.0
                };
                let gaps = vec![between; children.len()];
                self.flow(
                    children,
                    &gaps,
                    along,
                    *align,
                    at,
                    size[1 - along],
                    dark,
                    out,
                );
            }
        }
    }

    /// The thickness across a row or column of `children` (`sizes` measured), and where each
    /// lies across it when lined up on their baselines.
    fn across(
        &mut self,
        children: &[Node],
        sizes: &[[f32; 2]],
        across: usize,
        align: Align,
    ) -> (f32, Vec<f32>) {
        let plain = sizes.iter().map(|s| s[across]).fold(0.0, f32::max);
        if align != Align::Baseline || across != 1 {
            return (plain, vec![0.0; children.len()]);
        }
        let lines: Vec<f32> = children
            .iter()
            .zip(sizes)
            .map(|(c, s)| self.baseline(c).unwrap_or(s[1]))
            .collect();
        let top = lines.iter().copied().fold(0.0, f32::max);
        let offsets: Vec<f32> = lines.iter().map(|b| top - b).collect();
        let thick = offsets
            .iter()
            .zip(sizes)
            .map(|(o, s)| o + s[1])
            .fold(0.0, f32::max);
        (thick, offsets)
    }

    /// How far down from its top a node's first line of text sits, if it is text.
    fn baseline(&mut self, node: &Node) -> Option<f32> {
        match node {
            Node::Text { text, style, .. } => Some(self.fonts.shape(text, style).ascent),
            Node::Line {
                text,
                style,
                height,
                ..
            } => {
                let run = self.fonts.shape(text, style);
                Some((height - run.height()) / 2.0 + run.ascent)
            }
            Node::Dim { child, .. } => self.baseline(child),
            Node::Counter { style, .. } => {
                Some(crate::widgets::counter::baseline(&mut self.fonts, style))
            }
            _ => None,
        }
    }

    /// Places `children` one after another along axis `along` from `pen`, `gaps` after each,
    /// lined up across a room `inner` thick by `align`. A fill with no thickness across fills it.
    #[allow(clippy::too_many_arguments)]
    fn flow(
        &mut self,
        children: &[Node],
        gaps: &[f32],
        along: usize,
        align: Align,
        mut pen: [f32; 2],
        inner: f32,
        dark: f32,
        out: &mut Vec<Item>,
    ) {
        let across = 1 - along;
        let sizes: Vec<[f32; 2]> = children.iter().map(|c| self.measure(c)).collect();
        let (_, lines) = self.across(children, &sizes, across, align);
        for ((child, s), (gap, line)) in children.iter().zip(&sizes).zip(gaps.iter().zip(lines)) {
            let mut p = pen;
            if let Node::Fill {
                size,
                radius,
                colour,
            } = child
                && size[across] == 0.0
            {
                let mut rect = [p[0], p[1], size[0], size[1]];
                rect[2 + across] = inner;
                out.push(Item::Fill {
                    rect,
                    radius: *radius,
                    colour: *colour,
                });
            } else {
                let room = inner - s[across];
                p[across] += match align {
                    Align::Start => 0.0,
                    Align::Center => room / 2.0,
                    Align::End => room,
                    Align::Baseline => line,
                };
                self.place(child, p, dark, out);
            }
            pen[along] += s[along] + gap;
        }
    }
}
