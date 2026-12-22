use std::collections::HashMap;

use agentwm_gfx::liquid::{
    AccordionMotion, Button, DialogMotion, Field, Opening, Pointer, Popup, Spring, SurfaceLight,
    ToasterMotion, controls::Control, overlay::toast as toast_tune,
};
use agentwm_text::{Fonts, Run};

use crate::icons::Icon;
use crate::*;

use crate::paint::wrap_lines;
/// State of one [`Node::Select`] across frames.
pub(crate) struct SelectState {
    pub(crate) popup: Popup,
    pub(crate) selected: Option<usize>,
    pub(crate) hovered: Option<usize>,
    pub(crate) hl: agentwm_gfx::design::Highlight,
}

impl Default for SelectState {
    fn default() -> SelectState {
        SelectState {
            popup: Popup::new(),
            selected: None,
            hovered: None,
            hl: Default::default(),
        }
    }
}

/// State of one [`Node::DropdownMenu`] across frames.
#[derive(Default)]
pub(crate) struct MenuState {
    pub(crate) popup: Popup,
    pub(crate) hovered: Option<usize>,
    pub(crate) hl: agentwm_gfx::design::Highlight,
    pub(crate) last_action: Option<usize>,
}

/// State of one [`Node::Popover`] across frames.
pub(crate) struct PopoverState {
    pub(crate) popup: Popup,
    pub(crate) picked: Option<usize>,
    pub(crate) hovered: Option<usize>,
}

impl Default for PopoverState {
    fn default() -> PopoverState {
        PopoverState {
            popup: Popup::with_opening(Opening::Morph { from_bottom: true }),
            picked: None,
            hovered: None,
        }
    }
}

/// State of one [`Node::Menu`] (`opening: 'grow'`) across frames.
pub(crate) struct GrowMenuState {
    pub(crate) popup: Popup,
    pub(crate) hovered: Option<usize>,
    pub(crate) hl: agentwm_gfx::design::Highlight,
    pub(crate) last_action: Option<usize>,
}

impl Default for GrowMenuState {
    fn default() -> GrowMenuState {
        GrowMenuState {
            popup: Popup::with_opening(Opening::Grow),
            hovered: None,
            hl: Default::default(),
            last_action: None,
        }
    }
}

/// State of one [`Node::Switch`], [`Node::Checkbox`], or [`Node::Slider`] across frames.
pub(crate) struct ControlState {
    pub(crate) control: Control,
    pub(crate) glow: Spring,
    pub(crate) glow_at: [f32; 2],
    pub(crate) lit: bool,
}

impl ControlState {
    pub(crate) fn new(control: Control) -> ControlState {
        ControlState {
            control,
            glow: Spring::default(),
            glow_at: [0.0; 2],
            lit: false,
        }
    }
}

/// Editable single-line text buffer with char-indexed cursor and select-all (`Ctrl+A`).
#[derive(Default)]
pub(crate) struct TextBuf {
    pub(crate) text: String,
    /// Character index of the caret (`0..=text.chars().count()`).
    pub(crate) cursor: usize,
    pub(crate) selected_all: bool,
}

impl TextBuf {
    pub(crate) fn byte_idx(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map_or(self.text.len(), |(b, _)| b)
    }

    pub(crate) fn len_chars(&self) -> usize {
        self.text.chars().count()
    }

    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.selected_all = false;
    }

    pub(crate) fn set(&mut self, s: String) {
        self.cursor = s.chars().count();
        self.text = s;
        self.selected_all = false;
    }

    pub(crate) fn prefix(&self) -> &str {
        let b = self.byte_idx(self.cursor.min(self.len_chars()));
        &self.text[..b]
    }

    pub(crate) fn handle(&mut self, key: Key) -> bool {
        let len = self.len_chars();
        self.cursor = self.cursor.min(len);
        match key {
            Key::Char(c) if !c.is_control() => {
                if self.selected_all {
                    self.clear();
                }
                let b = self.byte_idx(self.cursor);
                self.text.insert(b, c);
                self.cursor += 1;
                true
            }
            Key::SelectAll => {
                if self.text.is_empty() {
                    return false;
                }
                self.selected_all = true;
                self.cursor = len;
                true
            }
            Key::Backspace => {
                if self.selected_all {
                    self.clear();
                    return true;
                }
                if self.cursor == 0 {
                    return false;
                }
                let start = self.byte_idx(self.cursor - 1);
                let end = self.byte_idx(self.cursor);
                self.text.replace_range(start..end, "");
                self.cursor -= 1;
                true
            }
            Key::Delete => {
                if self.selected_all {
                    self.clear();
                    return true;
                }
                if self.cursor >= len {
                    return false;
                }
                let start = self.byte_idx(self.cursor);
                let end = self.byte_idx(self.cursor + 1);
                self.text.replace_range(start..end, "");
                true
            }
            Key::DeleteWord => {
                if self.selected_all {
                    self.clear();
                    return true;
                }
                if self.cursor == 0 {
                    return false;
                }
                let chars: Vec<char> = self.text.chars().collect();
                let mut i = self.cursor;
                while i > 0 && chars[i - 1].is_whitespace() {
                    i -= 1;
                }
                while i > 0 && !chars[i - 1].is_whitespace() {
                    i -= 1;
                }
                let start = self.byte_idx(i);
                let end = self.byte_idx(self.cursor);
                self.text.replace_range(start..end, "");
                self.cursor = i;
                true
            }
            Key::Left => {
                if self.selected_all {
                    self.selected_all = false;
                    self.cursor = 0;
                    return true;
                }
                if self.cursor > 0 {
                    self.cursor -= 1;
                    true
                } else {
                    false
                }
            }
            Key::Right => {
                if self.selected_all {
                    self.selected_all = false;
                    self.cursor = len;
                    return true;
                }
                if self.cursor < len {
                    self.cursor += 1;
                    true
                } else {
                    false
                }
            }
            Key::WordLeft => {
                self.selected_all = false;
                if self.cursor == 0 {
                    return false;
                }
                let chars: Vec<char> = self.text.chars().collect();
                let mut i = self.cursor;
                while i > 0 && chars[i - 1].is_whitespace() {
                    i -= 1;
                }
                while i > 0 && !chars[i - 1].is_whitespace() {
                    i -= 1;
                }
                self.cursor = i;
                true
            }
            Key::WordRight => {
                self.selected_all = false;
                if self.cursor >= len {
                    return false;
                }
                let chars: Vec<char> = self.text.chars().collect();
                let mut i = self.cursor;
                while i < len && chars[i].is_whitespace() {
                    i += 1;
                }
                while i < len && !chars[i].is_whitespace() {
                    i += 1;
                }
                self.cursor = i;
                true
            }
            Key::Home => {
                self.selected_all = false;
                if self.cursor != 0 {
                    self.cursor = 0;
                    true
                } else {
                    false
                }
            }
            Key::End => {
                self.selected_all = false;
                if self.cursor != len {
                    self.cursor = len;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }
}

/// State of one [`Node::Input`] across frames.
pub(crate) struct InputState {
    pub(crate) field: Field,
    pub(crate) buf: TextBuf,
    pub(crate) blink: f32,
    pub(crate) pressed: bool,
}

impl InputState {
    pub(crate) fn new(height: f32) -> InputState {
        InputState {
            field: Field::input(height),
            buf: TextBuf::default(),
            blink: 0.0,
            pressed: false,
        }
    }
}

/// State of one [`Node::Search`] across frames.
pub(crate) struct SearchState {
    pub(crate) field: Field,
    pub(crate) buf: TextBuf,
    pub(crate) active_layer: Option<usize>,
    pub(crate) wait_timer: f32,
    pub(crate) melt_timer: f32,
    pub(crate) was_apart: bool,
    pub(crate) highlighted: usize,
    pub(crate) hovered_row: Option<usize>,
    pub(crate) hl: agentwm_gfx::design::Highlight,
    pub(crate) last_opened: Option<String>,
    pub(crate) last_results: Vec<(String, Option<String>, Icon)>,
    pub(crate) blink: f32,
    pub(crate) pressed: bool,
}

impl SearchState {
    pub(crate) fn new(layer_count: usize) -> SearchState {
        SearchState {
            field: Field::search(layer_count),
            buf: TextBuf::default(),
            active_layer: None,
            wait_timer: 0.0,
            melt_timer: 0.0,
            was_apart: false,
            highlighted: 0,
            hovered_row: None,
            hl: agentwm_gfx::design::Highlight::on(Some(0)),
            last_opened: None,
            last_results: Vec::new(),
            blink: 0.0,
            pressed: false,
        }
    }
}

/// State of one [`Node::Dialog`] across frames.
pub(crate) struct DialogState {
    pub(crate) trigger: Button,
    pub(crate) trigger_pressed: bool,
    pub(crate) pane_light: SurfaceLight,
    pub(crate) pane_pressed: bool,
    pub(crate) motion: DialogMotion,
    pub(crate) saved_value: String,
    pub(crate) buf: TextBuf,
    pub(crate) blink: f32,
    pub(crate) hovered_btn: Option<u8>,
    pub(crate) pressed_btn: Option<u8>,
    pub(crate) confirmed_count: u32,
}

impl DialogState {
    pub(crate) fn new(initial: Option<&str>) -> Self {
        let s = initial.unwrap_or("").to_string();
        let mut buf = TextBuf::default();
        buf.set(s.clone());
        Self {
            trigger: Button::new(),
            trigger_pressed: false,
            pane_light: SurfaceLight::default(),
            pane_pressed: false,
            motion: DialogMotion::new(),
            saved_value: s,
            buf,
            blink: 0.0,
            hovered_btn: None,
            pressed_btn: None,
            confirmed_count: 0,
        }
    }
}

/// Cached shaped text for one accordion tile so 144 Hz animation frames do zero shaping.
#[derive(Clone)]
pub(crate) struct AccordionCache {
    pub(crate) width: f32,
    pub(crate) content_hash: u64,
    pub(crate) questions: Vec<Run>,
    pub(crate) answers: Vec<Vec<Run>>,
    pub(crate) body_heights: Vec<f32>,
    pub(crate) max_body: f32,
}

pub(crate) fn accordion_content_hash(items: &[AccordionItem]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for it in items {
        it.question.hash(&mut h);
        it.answer.hash(&mut h);
    }
    h.finish()
}

/// State of one [`Node::Accordion`] across frames.
pub(crate) struct AccordionState {
    pub(crate) motion: AccordionMotion,
    pub(crate) tile_lights: Vec<SurfaceLight>,
    pub(crate) open_pulse: Vec<f32>,
    pub(crate) pressed_tile: Option<usize>,
    pub(crate) hovered: Option<usize>,
    pub(crate) cache: Option<AccordionCache>,
}

impl AccordionState {
    pub(crate) fn new(count: usize, initial_open: Option<usize>) -> Self {
        Self {
            motion: AccordionMotion::new(count, initial_open),
            tile_lights: vec![SurfaceLight::default(); count],
            open_pulse: vec![0.0; count],
            pressed_tile: None,
            hovered: None,
            cache: None,
        }
    }

    pub(crate) fn ensure_cache(
        &mut self,
        fonts: &mut Fonts,
        items: &[AccordionItem],
        width: f32,
    ) -> &AccordionCache {
        let hash = accordion_content_hash(items);
        let valid = self.cache.as_ref().is_some_and(|c| {
            (c.width - width).abs() < 0.5
                && c.content_hash == hash
                && c.questions.len() == items.len()
        });
        if !valid {
            // `glass-accordion.tsx`: `px-6` (24 px padding each side), 16 px font-semibold question,
            // 16 px leading-[26px] answer + 10 px bottom padding (`pb-2.5`).
            let text_w = (width - 48.0).max(80.0);
            let qstyle = text_style(ts::TITLE3, 600);
            let astyle = text_style(ts::TITLE3, 400);
            let mut questions = Vec::with_capacity(items.len());
            let mut answers = Vec::with_capacity(items.len());
            let mut body_heights = Vec::with_capacity(items.len());
            let mut max_body = 0.0f32;
            for it in items {
                questions.push(fonts.shape(&it.question, &qstyle));
                let lines = wrap_lines(fonts, &it.answer, &astyle, text_w);
                let bh = lines.len().max(1) as f32 * 26.0 + 10.0;
                max_body = max_body.max(bh);
                answers.push(lines);
                body_heights.push(bh);
            }
            self.cache = Some(AccordionCache {
                width,
                content_hash: hash,
                questions,
                answers,
                body_heights,
                max_body,
            });
        }
        self.cache.as_ref().expect("accordion cache")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastPress {
    Less,
    Clear,
    Close(u64),
    Action(u64),
    ExpandStack,
}

/// State of one [`Node::Toaster`] across frames (`glass-toast.tsx`).
pub(crate) struct ToasterState {
    pub(crate) trigger: Button,
    pub(crate) trigger_pressed: bool,
    pub(crate) less_btn: Button,
    pub(crate) clear_btn: Button,
    pub(crate) motion: ToasterMotion,
    pub(crate) next_id: u64,
    pub(crate) next_preset: usize,
    pub(crate) items: HashMap<u64, ToastSpec>,
    pub(crate) toast_lights: HashMap<u64, SurfaceLight>,
    pub(crate) hovered_toast: Option<u64>,
    pub(crate) corner_alpha: HashMap<u64, f32>,
    pub(crate) hovered_close: Option<u64>,
    pub(crate) hovered_action: Option<u64>,
    pub(crate) pressed_target: Option<ToastPress>,
    pub(crate) last_action: Option<String>,
}

impl ToasterState {
    pub(crate) fn new() -> Self {
        let mut less_btn = Button::new();
        less_btn.pull = false;
        let mut clear_btn = Button::new();
        clear_btn.pull = false;
        Self {
            trigger: Button::new(),
            trigger_pressed: false,
            less_btn,
            clear_btn,
            motion: ToasterMotion::new(),
            next_id: 1,
            next_preset: 0,
            items: HashMap::new(),
            toast_lights: HashMap::new(),
            hovered_toast: None,
            corner_alpha: HashMap::new(),
            hovered_close: None,
            hovered_action: None,
            pressed_target: None,
            last_action: None,
        }
    }
}

pub(crate) struct PlainButtonState {
    pub(crate) pressed: bool,
    pub(crate) scale: f32,
    pub(crate) keyboard_focused: bool,
}

impl PlainButtonState {
    pub(crate) fn new() -> Self {
        Self {
            pressed: false,
            scale: 1.0,
            keyboard_focused: false,
        }
    }

    pub(crate) fn step(
        &mut self,
        rect: [f32; 4],
        pointer: Pointer,
        was_down: bool,
        dt: f32,
    ) -> (bool, bool) {
        let began = pointer.down && !was_down;
        let over = point_in(pointer.at, rect);
        let mut clicked = false;
        if began && over {
            self.pressed = true;
            clicked = true;
            self.keyboard_focused = false;
        } else if !pointer.down && self.pressed {
            self.pressed = false;
        }
        let target = if self.pressed && over { 0.97 } else { 1.0 };
        let step = dt * 0.03 / 0.15;
        let moving = if (self.scale - target).abs() <= step {
            let changed = (self.scale - target).abs() > 1e-4;
            self.scale = target;
            changed
        } else {
            self.scale += (target - self.scale).signum() * step;
            true
        };
        (moving || clicked, clicked)
    }
}

/// High bit tagging overlay lenses (Dialog pane, Toaster stack) so their background probe tone
/// is tracked independently from their trigger pill's tone.
pub(crate) const OVERLAY_TONE_BIT: u32 = 0x8000_0000;

/// The kit's badge: 64 by 22.
pub(crate) const BADGE: (f32, f32) = (64.0, 22.0);
/// The kit's GlassSelect metrics (`glass-select.tsx`).
pub(crate) const SELECT_TRIGGER_H: f32 = 48.0;
pub(crate) const SELECT_PAD_LEFT: f32 = 20.0;
pub(crate) const SELECT_PAD_RIGHT: f32 = 16.0;
pub(crate) const SELECT_GAP: f32 = 12.0;
pub(crate) const SELECT_PANEL_PAD: f32 = design::LIST_INSET;
pub(crate) const SELECT_PANEL_RADIUS: f32 = design::LIST_RADIUS;
pub(crate) const SELECT_OPTION_H: f32 = design::ROW_H;
pub(crate) const SELECT_OPTION_RADIUS: f32 = design::ROW_RADIUS;
pub(crate) const SELECT_OPTION_PAD_X: f32 = design::space::M;
pub(crate) const MENU_MIN_W: f32 = 176.0;
pub(crate) const MENU_ITEM_H: f32 = design::ROW_H;
pub(crate) const MENU_SEP_H: f32 = 9.0;
pub(crate) const POPOVER_PANEL_RADIUS: f32 =
    design::concentric(POPOVER_ACTION_H / 2.0, POPOVER_PAD);
pub(crate) const POPOVER_PAD: f32 = 16.0;
pub(crate) const POPOVER_GAP: f32 = 12.0;
pub(crate) const POPOVER_ACTION_H: f32 = 40.0;
pub(crate) const POPOVER_ACTION_GAP: f32 = design::space::S;
pub(crate) const TABS_PAD: f32 = 4.0;
pub(crate) const TABS_GAP: f32 = 4.0;
pub(crate) const DIALOG_PAD_X: f32 = design::space::XXL;
pub(crate) const DIALOG_PAD_TOP: f32 = design::space::XXL;
pub(crate) const DIALOG_PAD_BOTTOM: f32 = design::space::L;
pub(crate) const DIALOG_BTN_H: f32 = 48.0;
pub(crate) const DIALOG_BTN_GAP: f32 = design::space::M;
pub(crate) const ACCORDION_HEADER_H: f32 = 44.0;
pub(crate) const TOAST_W: f32 = 360.0;
pub(crate) const TOAST_H: f32 = 72.0;
pub(crate) const TOAST_TOP: f32 = 16.0;

pub(crate) fn point_in(pt: Option<[f32; 2]>, r: [f32; 4]) -> bool {
    pt.is_some_and(|[x, y]| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3])
}

pub(crate) fn scale_rect_center(r: [f32; 4], sc: f32) -> [f32; 4] {
    let w = r[2] * sc;
    let h = r[3] * sc;
    let cx = r[0] + r[2] / 2.0;
    let cy = r[1] + r[3] / 2.0;
    [cx - w / 2.0, cy - h / 2.0, w, h]
}

pub(crate) fn dialog_pane_height(
    fonts: &mut Fonts,
    title: &str,
    description: &str,
    pane_width: f32,
    has_input: bool,
) -> f32 {
    let inner_w = (pane_width - 2.0 * DIALOG_PAD_X).max(40.0);
    let title_h = fonts
        .shape(title, &text_style(ts::TITLE2, 600))
        .height()
        .max(20.0);
    let desc_lines = wrap_lines(fonts, description, &text_style(ts::BODY, 400), inner_w)
        .len()
        .max(1);
    let input_h = if has_input {
        design::space::M + 44.0
    } else {
        0.0
    };
    DIALOG_PAD_TOP
        + title_h
        + design::space::S
        + desc_lines as f32 * ts::BODY.line
        + input_h
        + design::space::L
        + DIALOG_BTN_H
        + DIALOG_PAD_BOTTOM
}

pub(crate) fn dialog_pane_rect(
    trigger: [f32; 4],
    pane_width: f32,
    pane_height: f32,
    canvas: [f32; 2],
) -> [f32; 4] {
    let (cx, cy) = if canvas[0] > 0.0 && canvas[1] > 0.0 {
        (canvas[0] / 2.0, canvas[1] / 2.0)
    } else {
        (trigger[0] + trigger[2] / 2.0, trigger[1] + trigger[3] / 2.0)
    };
    [
        cx - pane_width / 2.0,
        cy - pane_height / 2.0,
        pane_width,
        pane_height,
    ]
}

pub(crate) fn dialog_button_rects(pane: [f32; 4], sc: f32) -> ([f32; 4], [f32; 4]) {
    // The buttons sit as far in from the sides as from the bottom, so their capsule corners are
    // concentric with the pane (`overlay::dialog::RADIUS`).
    let pad_x = DIALOG_PAD_BOTTOM * sc;
    let gap = DIALOG_BTN_GAP * sc;
    let pad_bottom = DIALOG_PAD_BOTTOM * sc;
    let btn_h = DIALOG_BTN_H * sc;
    let inner_w = (pane[2] - 2.0 * pad_x).max(40.0);
    let bw = (inner_w - gap) / 2.0;
    let by = pane[1] + pane[3] - pad_bottom - btn_h;
    (
        [pane[0] + pad_x, by, bw, btn_h],
        [pane[0] + pad_x + bw + gap, by, bw, btn_h],
    )
}

pub(crate) fn toaster_x(trigger: [f32; 4], canvas: [f32; 2]) -> f32 {
    if canvas[0] > 0.0 {
        (canvas[0] - TOAST_W - 16.0).max(16.0)
    } else {
        (trigger[0] + trigger[2] / 2.0 - TOAST_W / 2.0).max(16.0)
    }
}

pub(crate) fn toaster_header_rects(x: f32, y: f32, clearing: f32) -> ([f32; 4], [f32; 4]) {
    let bh = 32.0;
    let by = y + (toast_tune::HEADER_ROW - bh) / 2.0;
    let clear_w = 32.0 + (62.0 - 32.0) * clearing;
    let less_w = 94.0 + (32.0 - 94.0) * clearing;
    let clear_r = [x + TOAST_W - 6.0 - clear_w, by, clear_w, bh];
    let less_r = [clear_r[0] - 8.0 - less_w, by, less_w, bh];
    (less_r, clear_r)
}

pub(crate) fn toast_card_rect(stack_x: f32, x_offset: f32, y: f32, scale: f32) -> [f32; 4] {
    let w = TOAST_W * scale;
    let h = TOAST_H * scale;
    let cx = stack_x + TOAST_W / 2.0 + x_offset;
    let bottom = y + TOAST_H;
    [cx - w / 2.0, bottom - h, w, h]
}

pub(crate) fn toast_close_rect(card: [f32; 4]) -> [f32; 4] {
    [card[0] - 6.0, card[1] - 6.0, 22.0, 22.0]
}

pub(crate) fn toast_action_width(fonts: &mut Fonts, label: &str) -> f32 {
    (fonts.shape(label, &text_style(ts::CALLOUT, 600)).width + 28.0).max(48.0)
}

pub(crate) fn toast_action_rect(card: [f32; 4], aw: f32) -> [f32; 4] {
    let ah = 32.0;
    [
        card[0] + card[2] - 12.0 - aw,
        card[1] + (card[3] - ah) / 2.0,
        aw,
        ah,
    ]
}

pub(crate) fn tabs_metrics(size: Size) -> (f32, f32, f32) {
    match size {
        Size::Small => (28.0, 12.0, ts::SUBHEADLINE.size),
        Size::Medium => (32.0, 14.0, ts::CALLOUT.size),
        Size::Large | Size::ExtraLarge => (40.0, 16.0, ts::BODY.size),
    }
}

pub(crate) fn switch_height(size: Size) -> f32 {
    match size {
        Size::Small => 22.0,
        Size::Medium => 28.0,
        Size::Large | Size::ExtraLarge => 36.0,
    }
}

pub(crate) fn checkbox_size(size: Size) -> f32 {
    match size {
        Size::Small => 18.0,
        Size::Medium => 22.0,
        Size::Large | Size::ExtraLarge => 28.0,
    }
}

pub(crate) fn slider_track(size: Size) -> f32 {
    match size {
        Size::Small => 8.0,
        Size::Medium => 12.0,
        Size::Large => 18.0,
        Size::ExtraLarge => 26.0,
    }
}

pub(crate) const SEARCH_ROW_H: f32 = design::ROW_H;

pub(crate) fn input_metrics(size: Size) -> (f32, f32, f32, f32) {
    match size {
        Size::Small => (32.0, 12.0, ts::CALLOUT.size, 14.0),
        Size::Medium => (40.0, 16.0, ts::BODY.size, 16.0),
        Size::Large | Size::ExtraLarge => (48.0, 18.0, ts::TITLE3.size, 18.0),
    }
}

pub(crate) fn fold_search(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'İ' | 'I' | 'ı' => 'i',
            'Ç' | 'ç' => 'c',
            'Ğ' | 'ğ' => 'g',
            'Ö' | 'ö' => 'o',
            'Ş' | 'ş' => 's',
            'Ü' | 'ü' => 'u',
            _ => c.to_ascii_lowercase(),
        })
        .collect()
}

pub(crate) fn rank_item(item: &SearchItem, query: &str) -> u8 {
    if query.is_empty() {
        return 1;
    }
    let q = fold_search(query);
    let label = fold_search(&item.label);
    if label.starts_with(&q) {
        return 5;
    }
    if label
        .split([' ', '-', '_', '.', '/'])
        .any(|w| w.starts_with(&q))
    {
        return 4;
    }
    if label.contains(&q) {
        return 3;
    }
    if item.keywords.iter().any(|k| fold_search(k).contains(&q)) {
        return 2;
    }
    0
}

pub(crate) fn search_results<'a>(
    layers: &'a [SearchLayer],
    query: &str,
    active_layer: Option<usize>,
    limit: usize,
) -> Vec<(&'a SearchItem, &'a SearchLayer)> {
    let trimmed = query.trim();
    let mut scored: Vec<(u8, &SearchItem, &SearchLayer)> = Vec::new();
    for (idx, layer) in layers.iter().enumerate() {
        if active_layer.is_some_and(|only| only != idx) {
            continue;
        }
        for item in &layer.items {
            let s = rank_item(item, trimmed);
            if s > 0 {
                scored.push((s, item, layer));
            }
        }
    }
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, item, layer)| (item, layer))
        .collect()
}

pub(crate) fn select_option_rects(panel: [f32; 4], count: usize) -> Vec<[f32; 4]> {
    let w = (panel[2] - 2.0 * SELECT_PANEL_PAD).max(0.0);
    (0..count)
        .map(|i| {
            [
                panel[0] + SELECT_PANEL_PAD,
                panel[1] + SELECT_PANEL_PAD + i as f32 * SELECT_OPTION_H,
                w,
                SELECT_OPTION_H,
            ]
        })
        .collect()
}
/// GlassBadge: its glass's design height, its word's speed (words a second) and how it speeds
/// up under the pointer.
pub(crate) const BADGE_UNITS: f32 = 80.0;
pub(crate) const BADGE_SPEED: f32 = 0.4;
pub(crate) const BADGE_HOVER: f32 = 3.5;
pub(crate) const BADGE_ACCEL: f32 = 1.6;
pub(crate) const BADGE_TINT: f32 = 0.82;

/// How long a Button Group item takes to reveal or hide its word (GLASS_REVEAL: 320 ms).
pub(crate) const REVEAL_DURATION: f32 = 0.32;

/// CSS `cubic-bezier(0.4, 0, 0.6, 1)` (GLASS_REVEAL): starts as gently as it ends.
pub(crate) fn reveal_ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    // P1 = (0.4, 0), P2 = (0.6, 1): x(t) = 3(1-t)^2 t * 0.4 + 3(1-t) t^2 * 0.6 + t^3
    // y(t) = 3(1-t) t^2 + t^3 = t^2 (3 - 2t).
    let mut t = x;
    for _ in 0..5 {
        let u = 1.0 - t;
        let bx = 1.2 * u * u * t + 1.8 * u * t * t + t * t * t;
        let dx = 1.2 * u * u + 1.2 * u * t + 1.2 * t * t;
        t = (t - (bx - x) / dx).clamp(0.0, 1.0);
    }
    t * t * (3.0 - 2.0 * t)
}

impl Ui {
    pub(crate) fn open_of(&mut self, id: u32, open: Open) -> f32 {
        let p = *self.opens.entry(id).or_insert(match open {
            Open::Always => 1.0,
            _ => 0.0,
        });
        reveal_ease(p)
    }
}
