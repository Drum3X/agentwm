//! agentwm's interface library, the base of it: a tree of rows, columns, text and glass is laid
//! out into what to draw (text at its place, glass bodies), and the glass is moved by the
//! pointer as Liquid Glass UI's buttons are (agentwm_gfx::liquid::Button). The shell and the
//! compositor's own interface draw what it gives. Lengths are logical pixels.

use std::collections::HashMap;

mod action_button;
mod date_reel;
mod icons;
mod slide_to_confirm;

use action_button::{
    ActionButtonSpec, ActionButtonState, ActionResetState, action_metrics, paint_focus_ring,
};
pub use action_button::{ActionState, ActionWork, action_button, action_reset};
use agentwm_gfx::liquid::{
    AccordionMotion, Button, ControlSnapshot, DateReel, DateReelConfig, DateReelKey, DialogMotion,
    Field, Lens, Motion, Opening, Pointer, Popup, SlideKey, Spring, SurfaceLight, SwipeOutcome,
    Tabs, ToasterMotion,
    controls::{Checkbox, Control, Slider, Switch, Touch},
    date_reel::params as date_reel_params,
    field::search_tune,
    overlay::{accordion as accordion_tune, dialog as dialog_tune, toast as toast_tune},
};
pub use agentwm_gfx::liquid::{DateReelLocale, DateReelMode, HourCycle, MinuteStep, SegmentKind};
pub use agentwm_text::{Fonts, Run, Style};
pub use date_reel::date_reel;
use date_reel::{DateReelState, measure_columns};
pub use icons::{Icon, Icons};
pub use slide_to_confirm::{SlideIcon, SlideSize, SlideState, SlideWork, slide_to_confirm};
use slide_to_confirm::{SlideSpec, SlideToConfirmState, slide_metrics};

pub type Rgb = [f32; 3];

/// Keyboard events delivered to focused text/search fields in [`Ui::key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Backspace,
    Delete,
    DeleteWord,
    SelectAll,
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    Enter,
    Escape,
    Tab,
    ShiftTab,
    Up,
    Down,
    PageUp,
    PageDown,
}

/// One searchable item inside a [`SearchLayer`].
#[derive(Debug, Clone, PartialEq)]
pub struct SearchItem {
    pub label: String,
    pub description: Option<String>,
    pub keywords: Vec<String>,
}

/// One layer of a [`Node::Search`] (up to 4 layers bud off as droplets).
#[derive(Debug, Clone, PartialEq)]
pub struct SearchLayer {
    pub label: String,
    pub icon: Icon,
    pub items: Vec<SearchItem>,
}

/// One question/answer tile inside a [`Node::Accordion`].
#[derive(Debug, Clone, PartialEq)]
pub struct AccordionItem {
    pub question: String,
    pub answer: String,
}

/// One notification preset triggered by a [`Node::Toaster`].
#[derive(Debug, Clone, PartialEq)]
pub struct ToastSpec {
    pub title: String,
    pub description: String,
    pub action: Option<String>,
}

/// Where children lie across a row or a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    Start,
    #[default]
    Center,
    End,
    /// Text lined up on its baseline (CSS's items-baseline); other nodes on their bottom.
    Baseline,
}

/// A colour, or one for content on light glass and one for content on dark glass (the kit's
/// `data-glass-tone`), picked by what the glass turned out to be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Colour {
    Fixed(Rgb),
    OnGlass { light: Rgb, dark: Rgb },
}

impl Colour {
    /// The kit's text on glass: neutral-900 on light glass, white on dark.
    pub const TEXT: Colour = Colour::OnGlass {
        light: [23.0 / 255.0, 23.0 / 255.0, 23.0 / 255.0],
        dark: [1.0, 1.0, 1.0],
    };

    /// The colour on glass `dark` of the way from light (0) to dark (1).
    fn pick(self, dark: f32) -> Rgb {
        match self {
            Colour::Fixed(c) => c,
            Colour::OnGlass {
                light,
                dark: on_dark,
            } => {
                let t = dark.clamp(0.0, 1.0);
                [0, 1, 2].map(|i| light[i] + (on_dark[i] - light[i]) * t)
            }
        }
    }
}

/// Room inside a row or column: top, right, bottom, left.
pub type Pad = [f32; 4];

/// A piece of interface.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Row {
        children: Vec<Node>,
        gap: f32,
        pad: Pad,
        align: Align,
    },
    Column {
        children: Vec<Node>,
        gap: f32,
        pad: Pad,
        align: Align,
    },
    Text {
        text: String,
        style: Style,
        colour: Colour,
    },
    /// Glass under `child`: a pill, or corners of `radius`; at least `min` big. `id` names it
    /// for the pointer from one frame to the next.
    Glass {
        id: u32,
        child: Box<Node>,
        radius: Option<f32>,
        min: [f32; 2],
        material: Material,
    },
    /// An item of a Button Group (the kit's GlassButtonGroupItem): its icon, and its word
    /// beside it while open (`reveal`): always, under the pointer, or never.
    Item {
        id: u32,
        icon: Icon,
        word: String,
        open: Open,
        size: Size,
        colour: Colour,
    },
    /// The kit's GlassBadge: its word running by under glass of `fill`, in `ink`.
    Badge {
        id: u32,
        word: String,
        fill: Rgb,
        ink: Rgb,
    },
    /// An icon `size` square; `filled` fills its shapes too.
    Icon {
        icon: Icon,
        size: f32,
        colour: Colour,
        filled: bool,
    },
    /// Text in a CSS line box `height` tall: its glyphs centred in it, half the leading above.
    Line {
        text: String,
        style: Style,
        colour: Colour,
        height: f32,
    },
    /// `child` with its text and icons drawn at `alpha` (CSS's opacity).
    Dim {
        alpha: f32,
        child: Box<Node>,
    },
    /// A box of `colour` with corners of `radius`; 0 for its height stretches it across a row.
    Fill {
        size: [f32; 2],
        radius: f32,
        colour: Rgb,
    },
    /// `children` spread over `length` (down if `vertical`, else across): the first at the start,
    /// the last at the end, the room shared between them (CSS's justify-between).
    Apart {
        children: Vec<Node>,
        length: f32,
        vertical: bool,
        align: Align,
    },
    /// The kit's GlassSelect: a pill trigger and a gooey list that swells out of it.
    Select {
        id: u32,
        label: String,
        placeholder: String,
        options: Vec<SelectOption>,
        width: f32,
    },
    /// The kit's GlassDropdownMenu (stretch opening): a pill button whose menu of actions swells
    /// out centred below it.
    DropdownMenu {
        id: u32,
        label: String,
        entries: Vec<MenuEntry>,
    },
    /// The kit's GlassTabs: a segmented control whose selection slides as a clear glass lens.
    Tabs {
        id: u32,
        options: Vec<String>,
        initial: usize,
        size: Size,
    },
    /// The kit's GlassPopover (`opening: 'morph'`, `from: 'bottom'`, `over: 'center'`):
    /// a pill button that morphs into a floating card centred over it.
    Popover {
        id: u32,
        icon: Icon,
        label: String,
        title: String,
        description: String,
        actions: Vec<PopoverAction>,
        width: f32,
    },
    /// The kit's GlassMenu (`opening: 'grow'`): a round icon button that swells as one shape
    /// into a frosted menu card below it.
    Menu {
        id: u32,
        icon: Icon,
        entries: Vec<MenuEntry>,
    },
    /// The kit's liquid glass Switch control.
    Switch {
        id: u32,
        initial: bool,
        size: Size,
        color: Option<Rgb>,
    },
    /// The kit's liquid glass Checkbox control (rounded square or circle).
    Checkbox {
        id: u32,
        initial: bool,
        size: Size,
        circle: bool,
        color: Option<Rgb>,
    },
    /// The kit's liquid glass RangeSlider control (`initial` in 0..=1).
    Slider {
        id: u32,
        initial: f32,
        width: f32,
        size: Size,
        color: Option<Rgb>,
    },
    /// The kit's GlassInput: frosted field whose clear button pinches off the right end as a
    /// droplet while text is present and melts back in when cleared.
    Input {
        id: u32,
        placeholder: String,
        start_icon: Option<Icon>,
        clearable: bool,
        size: Size,
        width: f32,
    },
    /// The kit's GlassSearch: frosted 48 px search field whose layers bud off as droplets when
    /// waited on, melt back in when typing, and grow downward as one glass body into results.
    Search {
        id: u32,
        placeholder: String,
        layers: Vec<SearchLayer>,
        width: f32,
        limit: usize,
        layers_after: f32,
    },
    /// The kit's GlassDialog: pill trigger that opens a centred frosted modal dialog over a dimmed
    /// backdrop (`DIM = 0.3`), with optional inline text input and capsule action buttons.
    Dialog {
        id: u32,
        trigger_icon: Option<Icon>,
        trigger_label: String,
        title: String,
        description: String,
        initial_value: Option<String>,
        cancel_label: String,
        confirm_label: String,
        destructive: bool,
        pane_width: f32,
        canvas: [f32; 2],
    },
    /// The kit's GlassAccordion (`tiles` variant): stacked glass tiles that part by 10 px and
    /// round their free corners to 18 px as one opens.
    Accordion {
        id: u32,
        items: Vec<AccordionItem>,
        initial_open: Option<usize>,
        width: f32,
    },
    /// The kit's GlassToaster: pill trigger that pushes frosted 22 px-rounded toasts into a
    /// top-right stack that expands on click and auto-dismisses after 5 s.
    Toaster {
        id: u32,
        trigger_icon: Option<Icon>,
        trigger_label: String,
        title: String,
        presets: Vec<ToastSpec>,
        canvas: [f32; 2],
    },
    /// The kit's GlassActionButton: async action button whose icon droplet melts into the body.
    ActionButton {
        id: u32,
        label: String,
        pending_label: Option<String>,
        success_label: Option<String>,
        error_label: Option<String>,
        icon: Option<Icon>,
        size: Size,
        material: Material,
        text: Colour,
        reset_after: Option<f32>,
        disabled: bool,
        work: ActionWork,
    },
    /// Plain reset trigger ("Start over") wired to a [`Node::ActionButton`] by `target` id.
    ActionReset {
        id: u32,
        target: u32,
        label: String,
    },
    /// The kit's GlassSlideToConfirm: slide-to-confirm track with a liquid glass thumb.
    SlideToConfirm {
        id: u32,
        label: String,
        pending_label: Option<String>,
        success_label: Option<String>,
        error_label: Option<String>,
        icon: SlideIcon,
        size: SlideSize,
        width: f32,
        fill: bool,
        mirror: bool,
        hint: bool,
        shimmer: bool,
        threshold: f32,
        reset_after: Option<f32>,
        fill_bg: Colour,
        fill_ink: Colour,
        disabled: bool,
        work: ActionWork,
    },
    /// Flat non-glass pill button (e.g. Snooze above a mirrored SlideToConfirm).
    PlainButton {
        id: u32,
        label: String,
        size: [f32; 2],
        fill: Rgb,
        text: Rgb,
        style: Style,
    },
    /// The kit's GlassDateReel: date/time wheel picker with a flat selection band (no glass lens).
    DateReel {
        id: u32,
        mode: DateReelMode,
        default_value: Option<String>,
        min: Option<String>,
        max: Option<String>,
        hour_cycle: Option<HourCycle>,
        locale: DateReelLocale,
        minute_step: MinuteStep,
        unavailable: Vec<String>,
        intro: bool,
        disabled: bool,
        read_only: bool,
    },
    Space {
        size: [f32; 2],
    },
}

/// Convenience constructor for a flat non-glass pill button.
pub fn plain_button(
    id: u32,
    label: &str,
    size: [f32; 2],
    fill: Rgb,
    text: Rgb,
    style: Style,
) -> Node {
    Node::PlainButton {
        id,
        label: label.into(),
        size,
        fill,
        text,
        style,
    }
}

/// Convenience constructor for the kit's GlassDialog.
#[allow(clippy::too_many_arguments)]
pub fn dialog(
    id: u32,
    trigger_icon: Option<Icon>,
    trigger_label: &str,
    title: &str,
    description: &str,
    initial_value: Option<&str>,
    cancel_label: &str,
    confirm_label: &str,
    destructive: bool,
    pane_width: f32,
    canvas: [f32; 2],
) -> Node {
    Node::Dialog {
        id,
        trigger_icon,
        trigger_label: trigger_label.into(),
        title: title.into(),
        description: description.into(),
        initial_value: initial_value.map(Into::into),
        cancel_label: cancel_label.into(),
        confirm_label: confirm_label.into(),
        destructive,
        pane_width,
        canvas,
    }
}

/// Convenience constructor for the kit's GlassAccordion (`tiles` variant).
pub fn accordion(
    id: u32,
    items: Vec<AccordionItem>,
    initial_open: Option<usize>,
    width: f32,
) -> Node {
    Node::Accordion {
        id,
        items,
        initial_open,
        width,
    }
}

/// Convenience constructor for the kit's GlassToaster.
pub fn toaster(
    id: u32,
    trigger_icon: Option<Icon>,
    trigger_label: &str,
    title: &str,
    presets: Vec<ToastSpec>,
    canvas: [f32; 2],
) -> Node {
    Node::Toaster {
        id,
        trigger_icon,
        trigger_label: trigger_label.into(),
        title: title.into(),
        presets,
        canvas,
    }
}

/// Convenience constructor for the kit's GlassInput.
pub fn input(
    id: u32,
    placeholder: &str,
    start_icon: Option<Icon>,
    clearable: bool,
    size: Size,
    width: f32,
) -> Node {
    Node::Input {
        id,
        placeholder: placeholder.into(),
        start_icon,
        clearable,
        size,
        width,
    }
}

/// Convenience constructor for the kit's GlassSearch.
pub fn search(
    id: u32,
    placeholder: &str,
    layers: Vec<SearchLayer>,
    width: f32,
    limit: usize,
) -> Node {
    Node::Search {
        id,
        placeholder: placeholder.into(),
        layers,
        width,
        limit,
        layers_after: search_tune::LAYERS_AFTER_SECS,
    }
}

/// Convenience constructor for the kit's liquid glass Switch.
pub fn switch(id: u32, initial: bool, size: Size, color: Option<Rgb>) -> Node {
    Node::Switch {
        id,
        initial,
        size,
        color,
    }
}

/// Convenience constructor for the kit's liquid glass Checkbox.
pub fn checkbox(id: u32, initial: bool, size: Size, circle: bool, color: Option<Rgb>) -> Node {
    Node::Checkbox {
        id,
        initial,
        size,
        circle,
        color,
    }
}

/// Convenience constructor for the kit's liquid glass RangeSlider.
pub fn slider(id: u32, initial: f32, width: f32, size: Size, color: Option<Rgb>) -> Node {
    Node::Slider {
        id,
        initial,
        width,
        size,
        color,
    }
}

/// One action pill inside a [`Node::Popover`].
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverAction {
    pub icon: Icon,
    pub label: String,
}

/// Convenience constructor for the kit's GlassPopover (`w-72` = 288 px wide by default).
pub fn popover(
    id: u32,
    icon: Icon,
    label: &str,
    title: &str,
    description: &str,
    actions: Vec<PopoverAction>,
) -> Node {
    Node::Popover {
        id,
        icon,
        label: label.into(),
        title: title.into(),
        description: description.into(),
        actions,
        width: 288.0,
    }
}

/// Convenience constructor for the kit's GlassMenu (`opening: 'grow'`).
pub fn menu(id: u32, icon: Icon, entries: Vec<MenuEntry>) -> Node {
    Node::Menu { id, icon, entries }
}

/// Convenience constructor for the kit's GlassTabs.
pub fn tabs(id: u32, options: Vec<&str>, initial: usize, size: Size) -> Node {
    Node::Tabs {
        id,
        options: options.into_iter().map(String::from).collect(),
        initial,
        size,
    }
}

/// One option inside a [`Node::Select`].
#[derive(Debug, Clone, PartialEq)]
pub struct SelectOption {
    pub label: String,
    pub disabled: bool,
}

/// One row inside a [`Node::DropdownMenu`].
#[derive(Debug, Clone, PartialEq)]
pub enum MenuEntry {
    Action {
        icon: Option<Icon>,
        label: String,
        destructive: bool,
        disabled: bool,
    },
    Separator,
}

/// Convenience constructor for the kit's GlassDropdownMenu.
pub fn dropdown_menu(id: u32, label: &str, entries: Vec<MenuEntry>) -> Node {
    Node::DropdownMenu {
        id,
        label: label.into(),
        entries,
    }
}

/// Convenience constructor for the kit's GlassSelect (256 px wide by default).
pub fn select(id: u32, label: &str, placeholder: &str, options: Vec<SelectOption>) -> Node {
    Node::Select {
        id,
        label: label.into(),
        placeholder: placeholder.into(),
        options,
        width: 256.0,
    }
}

/// What glass is made of (the kit's `material`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Material {
    /// Clear glass that bends what is behind it, its tint covering that by `tint` (the kit's
    /// default is 0.6).
    Clear { tint: f32 },
    /// Glass painted in `fill`, with light and shadow, and a line of `border` (colour, alpha)
    /// on its edge if given.
    Tinted { fill: Rgb, border: Option<[f32; 4]> },
    /// A card: frosted, bent at its rim, still under the pointer.
    Card,
}

impl Material {
    pub const CLEAR: Material = Material::Clear { tint: 0.6 };
}

/// The kit's button sizes: height, room either side, text size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Small,
    Medium,
    Large,
    ExtraLarge,
}

impl Size {
    fn metrics(self) -> (f32, f32, f32) {
        match self {
            Size::Small => (32.0, 16.0, 13.0),
            Size::Medium => (40.0, 20.0, 14.0),
            Size::Large => (48.0, 24.0, 15.0),
            Size::ExtraLarge => (64.0, 32.0, 18.0),
        }
    }
}

/// The kit's GlassButton: a pill of `material` with a semibold `label`, `size` tall; clear
/// glass and bordered glass keep a pixel of border either side. `text` is the label's colour
/// (on clear glass, the tone's). `width` fixes its width, as `w-20 px-0` does.
pub fn button(
    id: u32,
    label: &str,
    size: Size,
    material: Material,
    text: Colour,
    width: Option<f32>,
) -> Node {
    let (height, room, font) = size.metrics();
    let edge = match material {
        Material::Clear { .. } => 1.0,
        Material::Tinted { border, .. } => border.map_or(0.0, |_| 1.0),
        Material::Card => 0.0,
    };
    let room = if width.is_some() { 0.0 } else { room + edge };
    Node::Glass {
        id,
        child: Box::new(Node::Row {
            children: vec![Node::Text {
                text: label.into(),
                style: Style::new(font, 600),
                colour: text,
            }],
            gap: 0.0,
            pad: [0.0, room, 0.0, room],
            align: Align::Center,
        }),
        radius: None,
        min: [width.unwrap_or(0.0), height],
        material,
    }
}

/// What a laid out tree draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Fill {
        rect: [f32; 4],
        radius: f32,
        colour: Rgb,
    },
    Text {
        run: Run,
        x: f32,
        baseline: f32,
        colour: Rgb,
        alpha: f32,
    },
    Glass {
        id: u32,
        body: [f32; 4],
        radius: Option<f32>,
        material: Material,
        /// Number of immediately following items that lie inside this glass.
        children: usize,
    },
    Icon {
        icon: Icon,
        at: [f32; 2],
        size: f32,
        colour: Rgb,
        filled: bool,
    },
    Badge {
        id: u32,
        body: [f32; 4],
        run: Run,
        fill: Rgb,
        ink: Rgb,
        offset: f32,
    },
    Select {
        id: u32,
        label_run: Option<Run>,
        label_at: [f32; 2],
        control: [f32; 4],
        panel: [f32; 4],
        value_run: Run,
        options: Vec<(Run, bool)>,
        selected: Option<usize>,
        hovered: Option<usize>,
        dark: f32,
        text_colour: Rgb,
    },
    DropdownMenu {
        id: u32,
        control: [f32; 4],
        panel: [f32; 4],
        label_run: Run,
        rows: Vec<MenuRow>,
        hovered: Option<usize>,
        dark: f32,
        text_colour: Rgb,
    },
    Tabs {
        id: u32,
        track: [f32; 4],
        options: Vec<(Run, [f32; 4])>,
        selected: usize,
        dark: f32,
    },
    Popover {
        id: u32,
        icon: Icon,
        control: [f32; 4],
        panel: [f32; 4],
        trigger_run: Run,
        title_run: Run,
        desc_runs: Vec<Run>,
        actions: Vec<(Icon, Run, [f32; 4])>,
        hovered: Option<usize>,
        dark: f32,
        text_colour: Rgb,
    },
    Menu {
        id: u32,
        icon: Icon,
        control: [f32; 4],
        panel: [f32; 4],
        rows: Vec<MenuRow>,
        hovered: Option<usize>,
        dark: f32,
        text_colour: Rgb,
    },
    Control {
        id: u32,
        rect: [f32; 4],
        dark: f32,
    },
    Input {
        id: u32,
        rect: [f32; 4],
        size: Size,
        start_icon: Option<Icon>,
        clearable: bool,
        placeholder: String,
        dark: f32,
        text_colour: Rgb,
    },
    Search {
        id: u32,
        rect: [f32; 4],
        placeholder: String,
        layers: Vec<SearchLayer>,
        limit: usize,
        layers_after: f32,
        dark: f32,
        text_colour: Rgb,
    },
    Dialog {
        id: u32,
        trigger_rect: [f32; 4],
        trigger_icon: Option<Icon>,
        trigger_label: String,
        title: String,
        description: String,
        has_input: bool,
        cancel_label: String,
        confirm_label: String,
        destructive: bool,
        pane_width: f32,
        pane_height: f32,
        canvas: [f32; 2],
        dark: f32,
        overlay_dark: f32,
        text_colour: Rgb,
        overlay_text_colour: Rgb,
    },
    Accordion {
        id: u32,
        rect: [f32; 4],
        items: Vec<AccordionItem>,
        body_heights: Vec<f32>,
        dark: f32,
        text_colour: Rgb,
    },
    Toaster {
        id: u32,
        trigger_rect: [f32; 4],
        trigger_icon: Option<Icon>,
        trigger_label: String,
        title: String,
        presets: Vec<ToastSpec>,
        canvas: [f32; 2],
        dark: f32,
        overlay_dark: f32,
        text_colour: Rgb,
        overlay_text_colour: Rgb,
    },
    ActionButton {
        id: u32,
        rect: [f32; 4],
        label: String,
        pending_label: Option<String>,
        success_label: Option<String>,
        error_label: Option<String>,
        icon: Option<Icon>,
        size: Size,
        material: Material,
        text: Colour,
        reset_after: Option<f32>,
        disabled: bool,
        work: ActionWork,
        dark: f32,
        text_colour: Rgb,
    },
    ActionReset {
        id: u32,
        target: u32,
        rect: [f32; 4],
        label: String,
        dark: f32,
    },
    SlideToConfirm {
        id: u32,
        rect: [f32; 4],
        label: String,
        pending_label: Option<String>,
        success_label: Option<String>,
        error_label: Option<String>,
        icon: SlideIcon,
        size: SlideSize,
        fill: bool,
        mirror: bool,
        hint: bool,
        shimmer: bool,
        threshold: f32,
        reset_after: Option<f32>,
        fill_bg: Colour,
        fill_ink: Colour,
        disabled: bool,
        work: ActionWork,
        dark: f32,
    },
    PlainButton {
        id: u32,
        label: String,
        rect: [f32; 4],
        fill: Rgb,
        text: Rgb,
        style: Style,
    },
    DateReel {
        id: u32,
        rect: [f32; 4],
        columns: Vec<f32>,
        disabled: bool,
        dark: f32,
    },
}

/// One laid-out row of a [`Item::DropdownMenu`].
#[derive(Debug, Clone, PartialEq)]
pub enum MenuRow {
    Action {
        icon: Option<Icon>,
        run: Run,
        destructive: bool,
        disabled: bool,
        rect: [f32; 4],
    },
    Separator {
        rect: [f32; 4],
    },
}

/// When an item of a Button Group shows its word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open {
    Always,
    Hover,
    Never,
}

/// State of one [`Node::Select`] across frames.
struct SelectState {
    popup: Popup,
    selected: Option<usize>,
    hovered: Option<usize>,
}

impl Default for SelectState {
    fn default() -> SelectState {
        SelectState {
            popup: Popup::new(),
            selected: None,
            hovered: None,
        }
    }
}

/// State of one [`Node::DropdownMenu`] across frames.
#[derive(Default)]
struct MenuState {
    popup: Popup,
    hovered: Option<usize>,
    last_action: Option<usize>,
}

/// State of one [`Node::Popover`] across frames.
struct PopoverState {
    popup: Popup,
    picked: Option<usize>,
    hovered: Option<usize>,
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
struct GrowMenuState {
    popup: Popup,
    hovered: Option<usize>,
    last_action: Option<usize>,
}

impl Default for GrowMenuState {
    fn default() -> GrowMenuState {
        GrowMenuState {
            popup: Popup::with_opening(Opening::Grow),
            hovered: None,
            last_action: None,
        }
    }
}

/// State of one [`Node::Switch`], [`Node::Checkbox`], or [`Node::Slider`] across frames.
struct ControlState {
    control: Control,
    glow: Spring,
    glow_at: [f32; 2],
    lit: bool,
}

impl ControlState {
    fn new(control: Control) -> ControlState {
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
struct TextBuf {
    text: String,
    /// Character index of the caret (`0..=text.chars().count()`).
    cursor: usize,
    selected_all: bool,
}

impl TextBuf {
    fn byte_idx(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map_or(self.text.len(), |(b, _)| b)
    }

    fn len_chars(&self) -> usize {
        self.text.chars().count()
    }

    fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.selected_all = false;
    }

    fn set(&mut self, s: String) {
        self.cursor = s.chars().count();
        self.text = s;
        self.selected_all = false;
    }

    fn prefix(&self) -> &str {
        let b = self.byte_idx(self.cursor.min(self.len_chars()));
        &self.text[..b]
    }

    fn handle(&mut self, key: Key) -> bool {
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
struct InputState {
    field: Field,
    buf: TextBuf,
    blink: f32,
    pressed: bool,
}

impl InputState {
    fn new(height: f32) -> InputState {
        InputState {
            field: Field::input(height),
            buf: TextBuf::default(),
            blink: 0.0,
            pressed: false,
        }
    }
}

/// State of one [`Node::Search`] across frames.
struct SearchState {
    field: Field,
    buf: TextBuf,
    active_layer: Option<usize>,
    wait_timer: f32,
    melt_timer: f32,
    was_apart: bool,
    highlighted: usize,
    hovered_row: Option<usize>,
    last_opened: Option<String>,
    last_results: Vec<(String, Option<String>, Icon)>,
    blink: f32,
    pressed: bool,
}

impl SearchState {
    fn new(layer_count: usize) -> SearchState {
        SearchState {
            field: Field::search(layer_count),
            buf: TextBuf::default(),
            active_layer: None,
            wait_timer: 0.0,
            melt_timer: 0.0,
            was_apart: false,
            highlighted: 0,
            hovered_row: None,
            last_opened: None,
            last_results: Vec::new(),
            blink: 0.0,
            pressed: false,
        }
    }
}

/// State of one [`Node::Dialog`] across frames.
struct DialogState {
    trigger: Button,
    trigger_pressed: bool,
    pane_light: SurfaceLight,
    pane_pressed: bool,
    motion: DialogMotion,
    saved_value: String,
    buf: TextBuf,
    blink: f32,
    hovered_btn: Option<u8>,
    pressed_btn: Option<u8>,
    confirmed_count: u32,
}

impl DialogState {
    fn new(initial: Option<&str>) -> Self {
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
struct AccordionCache {
    width: f32,
    content_hash: u64,
    questions: Vec<Run>,
    answers: Vec<Vec<Run>>,
    body_heights: Vec<f32>,
    max_body: f32,
}

fn accordion_content_hash(items: &[AccordionItem]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for it in items {
        it.question.hash(&mut h);
        it.answer.hash(&mut h);
    }
    h.finish()
}

/// State of one [`Node::Accordion`] across frames.
struct AccordionState {
    motion: AccordionMotion,
    tile_lights: Vec<SurfaceLight>,
    open_pulse: Vec<f32>,
    pressed_tile: Option<usize>,
    hovered: Option<usize>,
    cache: Option<AccordionCache>,
}

impl AccordionState {
    fn new(count: usize, initial_open: Option<usize>) -> Self {
        Self {
            motion: AccordionMotion::new(count, initial_open),
            tile_lights: vec![SurfaceLight::default(); count],
            open_pulse: vec![0.0; count],
            pressed_tile: None,
            hovered: None,
            cache: None,
        }
    }

    fn ensure_cache(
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
            let qstyle = Style::new(16.0, 600);
            let astyle = Style::new(16.0, 400);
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
enum ToastPress {
    Less,
    Clear,
    Close(u64),
    Action(u64),
    ExpandStack,
}

/// State of one [`Node::Toaster`] across frames (`glass-toast.tsx`).
struct ToasterState {
    trigger: Button,
    trigger_pressed: bool,
    less_btn: Button,
    clear_btn: Button,
    motion: ToasterMotion,
    next_id: u64,
    next_preset: usize,
    items: HashMap<u64, ToastSpec>,
    toast_lights: HashMap<u64, SurfaceLight>,
    hovered_toast: Option<u64>,
    corner_alpha: HashMap<u64, f32>,
    hovered_close: Option<u64>,
    hovered_action: Option<u64>,
    pressed_target: Option<ToastPress>,
    last_action: Option<String>,
}

impl ToasterState {
    fn new() -> Self {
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

struct PlainButtonState {
    pressed: bool,
    scale: f32,
    keyboard_focused: bool,
}

impl PlainButtonState {
    fn new() -> Self {
        Self {
            pressed: false,
            scale: 1.0,
            keyboard_focused: false,
        }
    }

    fn step(&mut self, rect: [f32; 4], pointer: Pointer, was_down: bool, dt: f32) -> (bool, bool) {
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

/// Lays out trees, and keeps the glass's motion between frames.
pub struct Ui {
    pub fonts: Fonts,
    icons: Icons,
    buttons: HashMap<u32, Button>,
    selects: HashMap<u32, SelectState>,
    menus: HashMap<u32, MenuState>,
    tabs: HashMap<u32, Tabs>,
    popovers: HashMap<u32, PopoverState>,
    grow_menus: HashMap<u32, GrowMenuState>,
    controls: HashMap<u32, ControlState>,
    inputs: HashMap<u32, InputState>,
    searches: HashMap<u32, SearchState>,
    dialogs: HashMap<u32, DialogState>,
    accordions: HashMap<u32, AccordionState>,
    toasters: HashMap<u32, ToasterState>,
    actions: HashMap<u32, ActionButtonState>,
    action_resets: HashMap<u32, ActionResetState>,
    slides: HashMap<u32, SlideToConfirmState>,
    plain_buttons: HashMap<u32, PlainButtonState>,
    date_reels: HashMap<u32, DateReelState>,
    clicked_buttons: Vec<u32>,
    glass_keyboard_focused: Option<u32>,
    /// Currently focused widget id.
    focused: Option<u32>,
    /// Control id currently grabbed by a held pointer, and accumulated seconds for switch flicks.
    grabbed_control: Option<u32>,
    /// Glass button id currently grabbed by a held pointer so dragging over overlays keeps pull.
    grabbed_button: Option<u32>,
    clock: f32,
    /// How open each item of a Button Group is (0 to 1), and where it was last laid out.
    opens: HashMap<u32, f32>,
    places: HashMap<u32, ([f32; 4], Open)>,
    /// How far each badge's word has run, and how fast it runs now.
    badges: HashMap<u32, (f32, f32)>,
    /// The item a press held now began on, and whether the button was down at the last step.
    grabbed: Option<u32>,
    was_down: bool,
    /// How dark each glass turned out (0 light to 1 dark), where the program was told.
    darks: HashMap<u32, f32>,
}

impl Ui {
    pub fn new(fonts: Fonts) -> Ui {
        Ui {
            fonts,
            icons: Icons::default(),
            opens: HashMap::new(),
            places: HashMap::new(),
            badges: HashMap::new(),
            grabbed: None,
            was_down: false,
            darks: HashMap::new(),
            buttons: HashMap::new(),
            selects: HashMap::new(),
            menus: HashMap::new(),
            tabs: HashMap::new(),
            popovers: HashMap::new(),
            grow_menus: HashMap::new(),
            controls: HashMap::new(),
            inputs: HashMap::new(),
            searches: HashMap::new(),
            dialogs: HashMap::new(),
            accordions: HashMap::new(),
            toasters: HashMap::new(),
            actions: HashMap::new(),
            action_resets: HashMap::new(),
            slides: HashMap::new(),
            plain_buttons: HashMap::new(),
            date_reels: HashMap::new(),
            clicked_buttons: Vec::new(),
            glass_keyboard_focused: None,
            focused: None,
            grabbed_control: None,
            grabbed_button: None,
            clock: 0.0,
        }
    }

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
            Node::Glass { child, min, .. } => {
                let s = self.measure(child);
                [s[0].max(min[0]), s[1].max(min[1])]
            }
            Node::Space { size } => *size,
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
            Node::Icon { size, .. } => [*size, *size],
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
                    self.fonts.shape(label, &Style::new(14.0, 500)).height() + 8.0
                };
                [*width, label_h + SELECT_TRIGGER_H]
            }
            Node::DropdownMenu { label, .. } => {
                let label_w = self.fonts.shape(label, &Style::new(15.0, 600)).width;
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
                let w = self.fonts.shape(shown, &Style::new(15.0, 500)).width;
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
                let run = self.fonts.shape(label, &Style::new(15.0, 600));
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
                let run = self.fonts.shape(trigger_label, &Style::new(15.0, 600));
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
                let run = self.fonts.shape(label, &Style::new(14.0, 400));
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
        }
    }

    /// `node` laid out with its top left corner at `at`; content on glass takes its colour
    /// `dark` of the way from light glass (0) to dark (1).
    pub fn layout(&mut self, node: &Node, at: [f32; 2], dark: f32) -> Vec<Item> {
        let mut items = Vec::new();
        self.place(node, at, dark, &mut items);
        items
    }

    fn place(&mut self, node: &Node, at: [f32; 2], dark: f32, out: &mut Vec<Item>) {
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
                let mut style = Style::new(12.0, 600);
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
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let (label_run, trigger_y) = if label.is_empty() {
                    (None, at[1])
                } else {
                    let run = self.fonts.shape(label, &Style::new(14.0, 500));
                    let h = run.height();
                    (Some(run), at[1] + h + 8.0)
                };
                let state = self.selects.entry(*id).or_default();
                let selected = state.selected;
                let hovered = state.hovered;
                let shown = selected
                    .and_then(|i| options.get(i))
                    .map_or(placeholder.as_str(), |o| o.label.as_str());
                let value_run = self.fonts.shape(shown, &Style::new(15.0, 500));
                let opt_runs: Vec<(Run, bool)> = options
                    .iter()
                    .enumerate()
                    .map(|(i, o)| {
                        let weight = if selected == Some(i) { 600 } else { 500 };
                        (
                            self.fonts.shape(&o.label, &Style::new(15.0, weight)),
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
                    selected,
                    hovered,
                    dark,
                    text_colour,
                });
            }
            Node::DropdownMenu { id, label, entries } => {
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let text_colour = Colour::TEXT.pick(dark);
                let label_run = self.fonts.shape(label, &Style::new(15.0, 600));
                let control = [at[0], at[1], size[0], size[1]];
                let mut inner_w = MENU_MIN_W - 2.0 * SELECT_PANEL_PAD;
                let shaped: Vec<Option<Run>> = entries
                    .iter()
                    .map(|e| match e {
                        MenuEntry::Action { icon, label, .. } => {
                            let run = self.fonts.shape(label, &Style::new(14.0, 500));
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
                let trigger_run = self.fonts.shape(shown, &Style::new(15.0, 500));
                let title_run = self.fonts.shape(title, &Style::new(16.0, 600));
                let inner_w = (*pop_w - 2.0 * POPOVER_PAD).max(80.0);
                let desc_runs = wrap_lines(
                    &mut self.fonts,
                    description,
                    &Style::new(14.0, 400),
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
                    let run = self.fonts.shape(&act.label, &Style::new(14.0, 600));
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
                            let run = self.fonts.shape(label, &Style::new(15.0, 500));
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

    /// Moves the glass of `items` on by `dt` seconds under the pointer; true while any moves.
    pub fn step(&mut self, items: &[Item], pointer: Pointer, dt: f32) -> bool {
        self.clock += dt;
        let mut moving = false;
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
                            + self.fonts.shape(&lay.label, &Style::new(13.0, 500)).width
                            + 10.0;
                        [x + 44.0, y + (row_h - 26.0) / 2.0, cw, 26.0]
                    });
                let over_chip = chip_rect.is_some_and(|cr| point_in(s_ptr.at, cr));
                let list_y0 = y + row_h + 6.0;
                let hit_row = if show_list && cur_h > row_h + 20.0 {
                    s_ptr.at.and_then(|[px, py]| {
                        (0..results.len()).find(|&idx| {
                            let ry = list_y0 + idx as f32 * SEARCH_ROW_H;
                            ry + SEARCH_ROW_H <= y + cur_h - 4.0
                                && px >= x + 6.0
                                && px <= x + w - 6.0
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
                if !s_ptr.down {
                    st.pressed = false;
                }
                if s_began {
                    if let Some(d_idx) = hit_droplet {
                        st.active_layer = Some(d_idx);
                        self.focused = Some(*id);
                        st.highlighted = 0;
                        st.wait_timer = 0.0;
                        st.pressed = true;
                        moving = true;
                    } else if over_chip {
                        st.active_layer = None;
                        self.focused = Some(*id);
                        st.highlighted = 0;
                        st.wait_timer = 0.0;
                        st.pressed = true;
                        moving = true;
                    } else if let Some(r_idx) = hit_row {
                        if let Some((item_ref, _)) = results.get(r_idx) {
                            st.last_opened = Some(item_ref.label.clone());
                            st.buf.clear();
                            st.active_layer = None;
                            st.highlighted = 0;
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
                    row_h + 12.0 + rows as f32 * SEARCH_ROW_H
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
            if let Item::PlainButton { id, rect, .. } = item
                && let Some(st) = self.plain_buttons.get_mut(id)
            {
                let p_ptr = if st.pressed { pointer } else { bg_pointer };
                let (p_moving, clicked) = st.step(*rect, p_ptr, self.was_down, dt);
                moving |= p_moving;
                if clicked {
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
                            st.wait_timer = 0.0;
                            return true;
                        }
                        if st.active_layer.is_some() {
                            st.active_layer = None;
                            st.highlighted = 0;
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
                            st.highlighted = (st.highlighted + 1) % results.len();
                            return true;
                        }
                        return false;
                    }
                    Key::Up => {
                        if !results.is_empty() {
                            st.highlighted = (st.highlighted + results.len() - 1) % results.len();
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
                            st.wait_timer = 0.0;
                            return true;
                        }
                        return false;
                    }
                    Key::Backspace if st.buf.text.is_empty() => {
                        if st.active_layer.take().is_some() {
                            st.highlighted = 0;
                            return true;
                        }
                        return false;
                    }
                    other => {
                        let changed = st.buf.handle(other);
                        if changed {
                            st.highlighted = 0;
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

    /// Current text of a [`Node::Input`] by `id`.
    pub fn input_value(&self, id: u32) -> Option<&str> {
        self.inputs.get(&id).map(|s| s.buf.text.as_str())
    }

    /// Last item opened from a [`Node::Search`] by `id`.
    pub fn search_opened(&self, id: u32) -> Option<&str> {
        self.searches
            .get(&id)
            .and_then(|s| s.last_opened.as_deref())
    }

    /// Whether a [`Node::Dialog`] is currently open.
    pub fn dialog_open(&self, id: u32) -> bool {
        self.dialogs.get(&id).is_some_and(|s| s.motion.is_open())
    }

    /// Current saved value of a [`Node::Dialog`] by `id`.
    pub fn dialog_value(&self, id: u32) -> Option<&str> {
        self.dialogs.get(&id).map(|s| s.saved_value.as_str())
    }

    /// Number of times a [`Node::Dialog`] was confirmed/saved.
    pub fn dialog_confirmed_count(&self, id: u32) -> u32 {
        self.dialogs.get(&id).map_or(0, |s| s.confirmed_count)
    }

    /// Active (open) tile index of a [`Node::Accordion`].
    pub fn accordion_active(&self, id: u32) -> Option<usize> {
        self.accordions.get(&id).and_then(|s| s.motion.active())
    }

    /// Number of active (non-leaving) toasts in a [`Node::Toaster`].
    pub fn toaster_count(&self, id: u32) -> usize {
        self.toasters
            .get(&id)
            .map_or(0, |s| s.motion.active_count())
    }

    /// Whether a [`Node::Toaster`] stack is currently expanded.
    pub fn toaster_expanded(&self, id: u32) -> bool {
        self.toasters
            .get(&id)
            .is_some_and(|s| s.motion.is_expanded())
    }

    /// Last toast action button clicked in a [`Node::Toaster`].
    pub fn toaster_last_action(&self, id: u32) -> Option<&str> {
        self.toasters
            .get(&id)
            .and_then(|s| s.last_action.as_deref())
    }

    /// Programmatically resets a [`Node::ActionButton`] to `Idle`, clearing any failure and
    /// smoothly splitting the droplet back out without remounting.
    pub fn reset_action(&mut self, id: u32) -> bool {
        self.actions
            .get_mut(&id)
            .is_some_and(|st| st.reset(&mut self.fonts))
    }

    /// Completes a running [`Node::ActionButton`] if `run_id` still matches the active run.
    pub fn complete_action(&mut self, id: u32, run_id: u64) -> bool {
        self.actions
            .get_mut(&id)
            .is_some_and(|st| st.succeed(&mut self.fonts, run_id))
    }

    /// Fails a running [`Node::ActionButton`] if `run_id` still matches the active run.
    pub fn fail_action(&mut self, id: u32, run_id: u64) -> bool {
        self.actions
            .get_mut(&id)
            .is_some_and(|st| st.fail(&mut self.fonts, run_id))
    }

    /// Current lifecycle state of a [`Node::ActionButton`].
    pub fn action_state(&self, id: u32) -> Option<ActionState> {
        self.actions.get(&id).map(|st| st.state)
    }

    /// Whether a [`Node::ActionButton`] is currently displaying its failure state.
    pub fn action_failed(&self, id: u32) -> bool {
        self.actions.get(&id).is_some_and(|st| st.failed)
    }

    /// Current monotonically increasing run id of a [`Node::ActionButton`].
    pub fn action_run_id(&self, id: u32) -> Option<u64> {
        self.actions.get(&id).map(|st| st.run_id)
    }

    /// Programmatically resets a [`Node::SlideToConfirm`] to `Idle`, unlocking the track.
    pub fn reset_slide(&mut self, id: u32) -> bool {
        self.slides.get_mut(&id).is_some_and(|st| st.reset())
    }

    /// Completes a running [`Node::SlideToConfirm`] if `run_id` still matches the active run.
    pub fn complete_slide(&mut self, id: u32, run_id: u64) -> bool {
        self.slides
            .get_mut(&id)
            .is_some_and(|st| st.succeed(run_id))
    }

    /// Fails a running [`Node::SlideToConfirm`] if `run_id` still matches the active run.
    pub fn fail_slide(&mut self, id: u32, run_id: u64) -> bool {
        self.slides.get_mut(&id).is_some_and(|st| st.fail(run_id))
    }

    /// Current lifecycle state of a [`Node::SlideToConfirm`].
    pub fn slide_state(&self, id: u32) -> Option<SlideState> {
        self.slides.get(&id).map(|st| st.state)
    }

    /// Whether a [`Node::SlideToConfirm`] is currently displaying its failure state.
    pub fn slide_failed(&self, id: u32) -> bool {
        self.slides.get(&id).is_some_and(|st| st.failed)
    }

    /// Current monotonically increasing run id of a [`Node::SlideToConfirm`].
    pub fn slide_run_id(&self, id: u32) -> Option<u64> {
        self.slides.get(&id).map(|st| st.run_id)
    }

    /// Programmatically sets the ISO value of a [`Node::DateReel`] by `id`.
    pub fn set_date_reel_value(&mut self, id: u32, iso: &str) -> bool {
        self.date_reels
            .get_mut(&id)
            .is_some_and(|st| st.reel.set_value(iso))
    }

    /// Current ISO value of a [`Node::DateReel`] by `id`.
    pub fn date_reel_value(&self, id: u32) -> Option<String> {
        self.date_reels
            .get(&id)
            .map(|st| st.reel.value().to_string())
    }

    /// Formatted readout of a [`Node::DateReel`] once settled or set externally.
    pub fn date_reel_readout(&self, id: u32) -> Option<String> {
        self.date_reels
            .get(&id)
            .and_then(|st| st.reel.formatted_readout())
    }

    /// Drains the IDs of [`Node::Glass`] buttons clicked (or keyboard-activated) since the last call.
    pub fn take_clicked_buttons(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.clicked_buttons)
    }

    /// Sets the focused widget id (e.g. for keyboard activation of [`Node::ActionButton`] or [`Node::SlideToConfirm`]).
    pub fn set_focus(&mut self, id: Option<u32>) {
        if let Some(prev) = self.focused
            && Some(prev) != id
        {
            if let Some(st) = self.slides.get_mut(&prev) {
                st.blur();
            }
            if let Some(st) = self.actions.get_mut(&prev) {
                st.keyboard_focused = false;
            }
            if let Some(st) = self.plain_buttons.get_mut(&prev) {
                st.keyboard_focused = false;
            }
            if let Some(st) = self.date_reels.get_mut(&prev) {
                st.blur();
            }
        }
        self.focused = id;
        self.glass_keyboard_focused = None;
        if let Some(fid) = id {
            if let Some(st) = self.actions.get_mut(&fid) {
                st.keyboard_focused = true;
            } else if let Some(st) = self.slides.get_mut(&fid) {
                st.keyboard_focused = true;
            } else if let Some(st) = self.plain_buttons.get_mut(&fid) {
                st.keyboard_focused = true;
            } else if let Some(st) = self.date_reels.get_mut(&fid) {
                st.focused_col.get_or_insert(0);
                st.pressed = false;
            }
        }
    }

    /// Currently focused widget id.
    pub fn focused(&self) -> Option<u32> {
        self.focused
    }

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
        for item in items {
            match item {
                Item::Glass {
                    id,
                    body,
                    radius,
                    material,
                    ..
                } => out.push((*id, self.lens(*id, *body, *radius, *material, surface))),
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

    /// Draws the base (non-overlay) text and icons of `items` into `layer` (premultiplied RGBA,
    /// `width` device pixels a row) at `scale`.
    pub fn paint(&mut self, items: &[Item], scale: f32, layer: &mut [[f32; 4]], width: usize) {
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

    fn paint_shifted(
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
                        hovered,
                        dark,
                        text_colour,
                        ..
                    } => {
                        if let Some(run) = label_run {
                            self.fonts.paint(
                                run,
                                label_at[0] - shift[0],
                                label_at[1] - shift[1] + run.ascent,
                                scale,
                                *text_colour,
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
                            if *hovered == Some(idx) && !*disabled {
                                let bg = if *dark > 0.5 { [1.0; 3] } else { [0.0; 3] };
                                let bg_a = if *dark > 0.5 { 0.12 } else { 0.08 } * op;
                                fill_alpha(
                                    [
                                        rect[0] - shift[0],
                                        rect[1] - shift[1] + oy,
                                        rect[2],
                                        rect[3],
                                    ],
                                    SELECT_OPTION_RADIUS,
                                    bg,
                                    bg_a,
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
                        }
                    }
                    Item::DropdownMenu {
                        id,
                        control,
                        panel,
                        label_run,
                        rows,
                        hovered,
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
                        let red = Colour::OnGlass {
                            light: [220.0 / 255.0, 38.0 / 255.0, 38.0 / 255.0],
                            dark: [248.0 / 255.0, 113.0 / 255.0, 113.0 / 255.0],
                        }
                        .pick(*dark);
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
                                    let alpha = if *disabled { op * 0.4 } else { op };
                                    if *hovered == Some(idx) && !*disabled {
                                        fill_alpha(
                                            [
                                                rect[0] - shift[0],
                                                rect[1] - shift[1] + oy,
                                                rect[2],
                                                rect[3],
                                            ],
                                            SELECT_OPTION_RADIUS,
                                            col,
                                            0.10 * op,
                                            scale,
                                            layer,
                                            width,
                                        );
                                    }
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
                        let (track_col, track_a) = if *dark > 0.5 {
                            ([1.0; 3], 0.08)
                        } else {
                            ([0.0; 3], 0.05)
                        };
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
                            let hl_col = if *dark > 0.5 {
                                [64.0 / 255.0; 3]
                            } else {
                                [1.0; 3]
                            };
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
                        let muted_col = Colour::OnGlass {
                            light: [115.0 / 255.0; 3],
                            dark: [163.0 / 255.0; 3],
                        }
                        .pick(*dark);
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
                        hovered,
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
                            let red = Colour::OnGlass {
                                light: [220.0 / 255.0, 38.0 / 255.0, 38.0 / 255.0],
                                dark: [248.0 / 255.0, 113.0 / 255.0, 113.0 / 255.0],
                            }
                            .pick(*dark);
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
                                                let col =
                                                    if *destructive { red } else { *text_colour };
                                                let alpha = if *disabled { op * 0.4 } else { op };
                                                if *hovered == Some(idx) && !*disabled {
                                                    fill_alpha(
                                                        [rx, ry, rect[2], rect[3]],
                                                        SELECT_OPTION_RADIUS,
                                                        col,
                                                        0.10 * op,
                                                        scale,
                                                        dst,
                                                        w,
                                                    );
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
                            highlighted,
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
                            let chip_run = self.fonts.shape(&lay.label, &Style::new(13.0, 500));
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
                        let font = 16.0;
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
                                (row_h / 2.0).min(24.0),
                                list_alpha,
                                scale,
                                layer,
                                width,
                            );
                            let list_clip = [
                                sx + 6.0,
                                sy + row_h + 1.0,
                                (w - 12.0).max(0.0),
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
                            let list_y0 = sy + row_h + 6.0;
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
                                let erun = self.fonts.shape("No results", &Style::new(14.0, 400));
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
                                let hl_bg = if *dark > 0.5 { [1.0; 3] } else { [0.0; 3] };
                                let hl_a = if *dark > 0.5 { 0.12 } else { 0.08 } * list_alpha;
                                for (idx, (label, desc, icon)) in rows_to_draw.iter().enumerate() {
                                    let ry = list_y0 + idx as f32 * SEARCH_ROW_H;
                                    if ry >= sy + cur_h - 4.0 {
                                        break;
                                    }
                                    let row_h_vis = (sy + cur_h - 4.0 - ry).min(SEARCH_ROW_H);
                                    if idx == highlighted && row_h_vis > 8.0 {
                                        fill_alpha(
                                            [sx + 6.0, ry, (w - 12.0).max(0.0), row_h_vis],
                                            14.0_f32.min(row_h_vis / 2.0),
                                            hl_bg,
                                            hl_a,
                                            scale,
                                            layer,
                                            width,
                                        );
                                    }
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
                                    let lrun = self.fonts.shape(label, &Style::new(15.0, 500));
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
                                        let drun = self.fonts.shape(desc, &Style::new(12.0, 400));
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
                        let lrun = self.fonts.shape(label, &Style::new(15.0, 600));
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
                                    qrun_owned =
                                        self.fonts.shape(&it.question, &Style::new(16.0, 600));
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
                                            &Style::new(16.0, 400),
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
                        let lrun = self.fonts.shape(trigger_label, &Style::new(15.0, 600));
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
                        let light_col = if hovered {
                            [23.0 / 255.0; 3]
                        } else {
                            [82.0 / 255.0; 3]
                        };
                        let dark_col = if hovered {
                            [1.0; 3]
                        } else {
                            [163.0 / 255.0; 3]
                        };
                        let col =
                            [0, 1, 2].map(|c| light_col[c] + (dark_col[c] - light_col[c]) * t);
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
                        let run = self.fonts.shape(label, &Style::new(14.0, 400));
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
                let hrun = self.fonts.shape(title, &Style::new(15.0, 600));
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
                        let lrun = self.fonts.shape("Show less", &Style::new(13.0, 600));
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
                        let crun = self.fonts.shape("Clear", &Style::new(13.0, 600));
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
                    &Style::new(14.0, 600),
                    max_text_w,
                );
                let drun = shape_truncated(
                    &mut self.fonts,
                    &spec.description,
                    &Style::new(14.0, 400),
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
                    let arun = self.fonts.shape(act, &Style::new(13.0, 600));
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

            let trun = self.fonts.shape(title, &Style::new(17.0, 600));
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
            cur_y += trun.height() + 6.0 * sc;

            let dstyle = Style::new(15.0, 400);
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
                cur_y += 20.0 * sc;
            }

            if *has_input {
                cur_y += 10.0 * sc;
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
                let irun = self.fonts.shape(&cur_text, &Style::new(15.0, 400));
                let ix = inp_r[0] + 16.0 * sc;
                let inp_avail_w = (inp_r[2] - 32.0 * sc).max(1.0);
                let ibase = inp_r[1] + (inp_h - irun.height()) / 2.0 + irun.ascent;
                let cw = if cur_prefix.is_empty() {
                    0.0
                } else {
                    self.fonts.shape(&cur_prefix, &Style::new(15.0, 400)).width
                };
                let scroll_x = if cw > inp_avail_w - 2.0 {
                    (cw - (inp_avail_w - 2.0)).max(0.0)
                } else {
                    0.0
                };
                let inp_clip = [ix, inp_r[1], inp_avail_w, inp_h];
                if is_focused && selected_all && !cur_text.is_empty() {
                    let hl_col = if *dark > 0.5 {
                        [0.0, 145.0 / 255.0, 1.0]
                    } else {
                        [0.0, 136.0 / 255.0, 1.0]
                    };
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
            let crun = self.fonts.shape(cancel_label, &Style::new(15.0, 600));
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
                let red = if *dark > 0.5 {
                    [1.0, 66.0 / 255.0, 69.0 / 255.0]
                } else {
                    [1.0, 56.0 / 255.0, 60.0 / 255.0]
                };
                (
                    *text_colour,
                    if hovered_btn == Some(1) { 0.15 } else { 0.10 },
                    red,
                )
            } else {
                let blue: [f32; 3] = if *dark > 0.5 {
                    [0.0, 145.0 / 255.0, 1.0]
                } else {
                    [0.0, 136.0 / 255.0, 1.0]
                };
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
            let srun = self.fonts.shape(confirm_label, &Style::new(15.0, 600));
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

/// High bit tagging overlay lenses (Dialog pane, Toaster stack) so their background probe tone
/// is tracked independently from their trigger pill's tone.
const OVERLAY_TONE_BIT: u32 = 0x8000_0000;

/// The kit's badge: 64 by 22.
const BADGE: (f32, f32) = (64.0, 22.0);
/// The kit's GlassSelect metrics (`glass-select.tsx`).
const SELECT_TRIGGER_H: f32 = 48.0;
const SELECT_PAD_LEFT: f32 = 20.0;
const SELECT_PAD_RIGHT: f32 = 16.0;
const SELECT_GAP: f32 = 12.0;
const SELECT_PANEL_PAD: f32 = 6.0;
const SELECT_PANEL_RADIUS: f32 = 24.0;
const SELECT_OPTION_H: f32 = 40.0;
const SELECT_OPTION_RADIUS: f32 = 16.0;
const SELECT_OPTION_PAD_X: f32 = 14.0;
const MENU_MIN_W: f32 = 176.0;
const MENU_ITEM_H: f32 = 40.0;
const MENU_SEP_H: f32 = 9.0;
const POPOVER_PANEL_RADIUS: f32 = 26.0;
const POPOVER_PAD: f32 = 16.0;
const POPOVER_GAP: f32 = 12.0;
const POPOVER_ACTION_H: f32 = 40.0;
const POPOVER_ACTION_GAP: f32 = 6.0;
const TABS_PAD: f32 = 4.0;
const TABS_GAP: f32 = 4.0;
const DIALOG_PAD_X: f32 = 22.0;
const DIALOG_PAD_TOP: f32 = 23.0;
const DIALOG_PAD_BOTTOM: f32 = 14.0;
const DIALOG_BTN_H: f32 = 48.0;
const DIALOG_BTN_GAP: f32 = 10.0;
const ACCORDION_HEADER_H: f32 = 44.0;
const TOAST_W: f32 = 360.0;
const TOAST_H: f32 = 72.0;
const TOAST_TOP: f32 = 16.0;

pub(crate) fn point_in(pt: Option<[f32; 2]>, r: [f32; 4]) -> bool {
    pt.is_some_and(|[x, y]| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3])
}

fn scale_rect_center(r: [f32; 4], sc: f32) -> [f32; 4] {
    let w = r[2] * sc;
    let h = r[3] * sc;
    let cx = r[0] + r[2] / 2.0;
    let cy = r[1] + r[3] / 2.0;
    [cx - w / 2.0, cy - h / 2.0, w, h]
}

fn dialog_pane_height(
    fonts: &mut Fonts,
    title: &str,
    description: &str,
    pane_width: f32,
    has_input: bool,
) -> f32 {
    let inner_w = (pane_width - 2.0 * DIALOG_PAD_X).max(40.0);
    let title_h = fonts
        .shape(title, &Style::new(17.0, 600))
        .height()
        .max(20.0);
    let desc_lines = wrap_lines(fonts, description, &Style::new(15.0, 400), inner_w)
        .len()
        .max(1);
    let input_h = if has_input { 10.0 + 44.0 } else { 0.0 };
    DIALOG_PAD_TOP
        + title_h
        + 6.0
        + desc_lines as f32 * 20.0
        + input_h
        + 18.0
        + DIALOG_BTN_H
        + DIALOG_PAD_BOTTOM
}

fn dialog_pane_rect(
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

fn dialog_button_rects(pane: [f32; 4], sc: f32) -> ([f32; 4], [f32; 4]) {
    // `glass-dialog.tsx` lines 109–113 & 259 (`-mx-2` inside `px-[22px]` = 14 px from pane edge):
    // 14 px inset + 24 px capsule radius = 38 px concentric pane corner radius.
    let pad_x = 14.0 * sc;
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

fn toaster_x(trigger: [f32; 4], canvas: [f32; 2]) -> f32 {
    if canvas[0] > 0.0 {
        (canvas[0] - TOAST_W - 16.0).max(16.0)
    } else {
        (trigger[0] + trigger[2] / 2.0 - TOAST_W / 2.0).max(16.0)
    }
}

fn toaster_header_rects(x: f32, y: f32, clearing: f32) -> ([f32; 4], [f32; 4]) {
    let bh = 32.0;
    let by = y + (toast_tune::HEADER_ROW - bh) / 2.0;
    let clear_w = 32.0 + (62.0 - 32.0) * clearing;
    let less_w = 94.0 + (32.0 - 94.0) * clearing;
    let clear_r = [x + TOAST_W - 6.0 - clear_w, by, clear_w, bh];
    let less_r = [clear_r[0] - 8.0 - less_w, by, less_w, bh];
    (less_r, clear_r)
}

fn toast_card_rect(stack_x: f32, x_offset: f32, y: f32, scale: f32) -> [f32; 4] {
    let w = TOAST_W * scale;
    let h = TOAST_H * scale;
    let cx = stack_x + TOAST_W / 2.0 + x_offset;
    let bottom = y + TOAST_H;
    [cx - w / 2.0, bottom - h, w, h]
}

fn toast_close_rect(card: [f32; 4]) -> [f32; 4] {
    [card[0] - 6.0, card[1] - 6.0, 22.0, 22.0]
}

fn toast_action_width(fonts: &mut Fonts, label: &str) -> f32 {
    (fonts.shape(label, &Style::new(13.0, 600)).width + 28.0).max(48.0)
}

fn toast_action_rect(card: [f32; 4], aw: f32) -> [f32; 4] {
    let ah = 32.0;
    [
        card[0] + card[2] - 12.0 - aw,
        card[1] + (card[3] - ah) / 2.0,
        aw,
        ah,
    ]
}

fn shape_truncated(fonts: &mut Fonts, text: &str, style: &Style, max_w: f32) -> Run {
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
fn clear_rounded_rect(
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
    for py in y0..y1 {
        let dy = ((py as f32 + 0.5) - cy).abs() - (hy - r);
        for px in x0..x1 {
            let dx = ((px as f32 + 0.5) - cx).abs() - (hx - r);
            let sd = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            let inside = (0.5 - sd).clamp(0.0, 1.0);
            let cov = a * inside;
            if cov <= 0.0 {
                continue;
            }
            let keep = 1.0 - cov;
            let p = &mut layer[py * width + px];
            p[0] *= keep;
            p[1] *= keep;
            p[2] *= keep;
            p[3] *= keep;
        }
    }
}

/// Paints a black dim backdrop of opacity `alpha` over `canvas`, leaving a clean rounded hole
/// where the dialog's live glass pane sits so the glass refracts undimmed.
fn fill_backdrop_outside(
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
    for py in 0..y1 {
        let dy = ((py as f32 + 0.5) - cy).abs() - (hy - r);
        for px in 0..x1 {
            let dx = ((px as f32 + 0.5) - cx).abs() - (hx - r);
            let sd = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            let outside = (sd + 0.5).clamp(0.0, 1.0);
            let cov = a * outside;
            if cov <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            let inv = 1.0 - cov;
            p[0] *= inv;
            p[1] *= inv;
            p[2] *= inv;
            p[3] = cov + p[3] * inv;
        }
    }
}

/// Paints an anti-aliased chevron centred at `(cx, cy)` rotated by `angle` radians (0 = pointing down).
#[allow(clippy::too_many_arguments)]
fn paint_rotated_chevron(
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

fn wrap_lines(fonts: &mut Fonts, text: &str, style: &Style, max_w: f32) -> Vec<Run> {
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

fn tabs_metrics(size: Size) -> (f32, f32, f32) {
    match size {
        Size::Small => (28.0, 12.0, 12.0),
        Size::Medium => (32.0, 14.0, 13.0),
        Size::Large | Size::ExtraLarge => (40.0, 16.0, 14.0),
    }
}

fn switch_height(size: Size) -> f32 {
    match size {
        Size::Small => 22.0,
        Size::Medium => 28.0,
        Size::Large | Size::ExtraLarge => 36.0,
    }
}

fn checkbox_size(size: Size) -> f32 {
    match size {
        Size::Small => 18.0,
        Size::Medium => 22.0,
        Size::Large | Size::ExtraLarge => 28.0,
    }
}

fn slider_track(size: Size) -> f32 {
    match size {
        Size::Small => 8.0,
        Size::Medium => 12.0,
        Size::Large => 18.0,
        Size::ExtraLarge => 26.0,
    }
}

const SEARCH_ROW_H: f32 = 40.0;

fn input_metrics(size: Size) -> (f32, f32, f32, f32) {
    match size {
        Size::Small => (32.0, 12.0, 13.0, 14.0),
        Size::Medium => (40.0, 16.0, 14.0, 16.0),
        Size::Large | Size::ExtraLarge => (48.0, 18.0, 16.0, 18.0),
    }
}

fn fold_search(text: &str) -> String {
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

fn rank_item(item: &SearchItem, query: &str) -> u8 {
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

fn search_results<'a>(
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

fn select_option_rects(panel: [f32; 4], count: usize) -> Vec<[f32; 4]> {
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
const BADGE_UNITS: f32 = 80.0;
const BADGE_SPEED: f32 = 0.4;
const BADGE_HOVER: f32 = 3.5;
const BADGE_ACCEL: f32 = 1.6;
const BADGE_TINT: f32 = 0.82;

/// An item of a Button Group at a size: height, room either side while open, text size, icon
/// size and the gap before the word.
pub struct ItemMetrics {
    pub height: f32,
    pub room: f32,
    pub font: f32,
    pub icon: f32,
    pub gap: f32,
}

impl Size {
    pub fn item(self) -> ItemMetrics {
        let (height, room, font, icon, gap) = match self {
            Size::Small => (28.0, 12.0, 13.0, 14.0, 6.0),
            Size::Medium => (32.0, 14.0, 14.0, 16.0, 8.0),
            Size::Large | Size::ExtraLarge => (40.0, 18.0, 15.0, 18.0, 8.0),
        };
        ItemMetrics {
            height,
            room,
            font,
            icon,
            gap,
        }
    }

    /// The room a Button Group keeps around its items.
    pub fn group_pad(self) -> f32 {
        match self {
            Size::Small => 2.0,
            _ => 4.0,
        }
    }
}

/// The kit's GlassButtonGroup: `items` side by side on one body of glass.
pub fn group(id: u32, material: Material, size: Size, items: Vec<Node>) -> Node {
    // (Clear glass keeps the kit's pixel of border.)
    let edge = if matches!(material, Material::Clear { .. }) {
        1.0
    } else {
        0.0
    };
    let p = size.group_pad() + edge;
    Node::Glass {
        id,
        child: Box::new(Node::Row {
            children: items,
            gap: 0.0,
            pad: [p; 4],
            align: Align::Center,
        }),
        radius: None,
        min: [0.0, 0.0],
        material,
    }
}

/// How long a Button Group item takes to reveal or hide its word (GLASS_REVEAL: 320 ms).
const REVEAL_DURATION: f32 = 0.32;

/// CSS `cubic-bezier(0.4, 0, 0.6, 1)` (GLASS_REVEAL): starts as gently as it ends.
fn reveal_ease(x: f32) -> f32 {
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
    fn open_of(&mut self, id: u32, open: Open) -> f32 {
        let p = *self.opens.entry(id).or_insert(match open {
            Open::Always => 1.0,
            _ => 0.0,
        });
        reveal_ease(p)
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

/// What a badge draws under its glass: its colour over what is behind, and its word with a
/// dot between each, running to the left; all of it inside its pill.
#[allow(clippy::too_many_arguments)]
fn paint_badge(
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
            let d = (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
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

/// An item of a Button Group.
pub fn item(id: u32, icon: Icon, word: &str, open: Open, size: Size, colour: Colour) -> Node {
    Node::Item {
        id,
        icon,
        word: word.into(),
        open,
        size,
        colour,
    }
}

/// The kit's GlassBadge.
pub fn badge(id: u32, word: &str, fill: Rgb, ink: Rgb) -> Node {
    Node::Badge {
        id,
        word: word.into(),
        fill,
        ink,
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
    for py in y0..y1 {
        for px in x0..x1 {
            let (lx, ly) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
            let qx = (lx - (x + w / 2.0)).abs() - (w / 2.0 - r);
            let qy = (ly - (y + h / 2.0)).abs() - (h / 2.0 - r);
            let d = (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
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

/// Paints the kit's chevron-down (`M6 9 l6 6 6 -6`, strokeWidth 2 in a 24×24 viewBox) with AA.
#[allow(clippy::too_many_arguments)]
fn paint_chevron(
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

/// The kit's popup card shadow (`glass-popup.tsx` `[data-glass-card-shadow]`): precomputed 1D
/// Gaussian tables per row/column so a 144 Hz frame stays well under 1 ms on the CPU.
fn popup_shadow(
    body: [f32; 4],
    radius: f32,
    opacity: f32,
    dark: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    if opacity <= 0.001 {
        return;
    }
    let layers: [(f32, f32, f32); 2] = if dark > 0.5 {
        [(22.0, 55.0, 0.34 * opacity), (0.0, 1.0, 0.0)]
    } else {
        [(20.0, 48.0, 0.105 * opacity), (3.0, 10.0, 0.045 * opacity)]
    };
    let [x, y, w, h] = body;
    let height = layer.len() / width.max(1);
    let reach = 3.0 * 55.0 / 2.0 + 22.0;
    let x0 = ((x - reach) * scale).floor().max(0.0) as usize;
    let y0 = ((y - reach) * scale).floor().max(0.0) as usize;
    let x1 = (((x + w + reach) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + h + reach) * scale).ceil().max(0.0) as usize).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let r = radius.min(w / 2.0).min(h / 2.0);
    let span = |t: f32, a: f32, b: f32, sigma: f32| {
        let k = std::f32::consts::FRAC_1_SQRT_2 / sigma;
        0.5 * (erf((b - t) * k) - erf((a - t) * k))
    };
    let xs: [Vec<f32>; 2] = std::array::from_fn(|l| {
        if layers[l].2 <= 0.0 {
            return Vec::new();
        }
        let sigma = layers[l].1 / 2.0;
        (x0..x1)
            .map(|px| span((px as f32 + 0.5) / scale, x, x + w, sigma))
            .collect()
    });
    let ys: [Vec<f32>; 2] = std::array::from_fn(|l| {
        let (dy, blur, alpha) = layers[l];
        if alpha <= 0.0 {
            return Vec::new();
        }
        let sigma = blur / 2.0;
        (y0..y1)
            .map(|py| alpha * span((py as f32 + 0.5) / scale, y + dy, y + dy + h, sigma))
            .collect()
    });
    let has1 = !xs[1].is_empty();
    let half_w = w / 2.0;
    let half_h = h / 2.0;
    let cx = x + half_w;
    let cy = y + half_h;
    let inner_x = half_w - r;
    let inner_y = half_h - r;
    for (yi, py) in (y0..y1).enumerate() {
        let ly = (py as f32 + 0.5) / scale;
        let qy = (ly - cy).abs() - inner_y;
        let y0v = ys[0][yi];
        let y1v = if has1 { ys[1][yi] } else { 0.0 };
        for (xi, px) in (x0..x1).enumerate() {
            let lx = (px as f32 + 0.5) / scale;
            let qx = (lx - cx).abs() - inner_x;
            let d = if qx > 0.0 && qy > 0.0 {
                (qx * qx + qy * qy).sqrt() - r
            } else {
                qx.max(qy) - r
            } * scale;
            let outside = (0.5 + d).clamp(0.0, 1.0);
            if outside <= 0.0 {
                continue;
            }
            let raw = y0v * xs[0][xi] + if has1 { y1v * xs[1][xi] } else { 0.0 };
            let a = (raw * outside).min(1.0);
            if a <= 0.0 {
                continue;
            }
            let p = &mut layer[py * width + px];
            for c in p.iter_mut().take(3) {
                *c *= 1.0 - a;
            }
            p[3] = a + p[3] * (1.0 - a);
        }
    }
}

/// A box of `colour` with corners of `radius`, smoothed at its edge, painted over `layer`.
fn fill(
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
    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        let src_ly = cy + (ly - cy - offset[1]) / sy;
        let fy = (src_ly - origin_y) * scale - 0.5;
        let iy = fy.floor() as i32;
        let ty = fy - iy as f32;
        if iy < -1 || iy >= sh as i32 {
            continue;
        }
        let qy_clip = clip_info.map(|(_, ccy, _, in_y, _)| (ly - ccy).abs() - in_y);
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let cover = if let (Some((ccx, _, in_x, _, r)), Some(qy)) = (clip_info, qy_clip) {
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
            let src_lx = cx + (lx - cx - offset[0]) / sx;
            let fx = (src_lx - origin_x) * scale - 0.5;
            let ix = fx.floor() as i32;
            let tx = fx - ix as f32;
            if ix < -1 || ix >= sw as i32 {
                continue;
            }
            let c00 = sample(ix, iy);
            let c10 = sample(ix + 1, iy);
            let c01 = sample(ix, iy + 1);
            let c11 = sample(ix + 1, iy + 1);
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
            let p = &mut layer[py * width + px];
            let inv = 1.0 - s[3];
            for c in 0..4 {
                p[c] = s[c] + p[c] * inv;
            }
        }
    }
}

/// The kit's card shadow (GlassCard's SHADOW, two soft layers of CSS box-shadow): drawn around
/// the card only, as an outer box-shadow is, since the card's own glass lies over the inside.
fn card_shadow(body: [f32; 4], radius: f32, scale: f32, layer: &mut [[f32; 4]], width: usize) {
    const LAYERS: [(f32, f32, f32); 2] = [(16.5, 36.0, 0.08), (26.4, 55.9, 0.08)];
    let [x, y, w, h] = body;
    let height = layer.len() / width.max(1);
    let reach = 3.0 * 55.9 / 2.0 + 26.4;
    let x0 = ((x - reach) * scale).floor().max(0.0) as usize;
    let y0 = ((y - reach) * scale).floor().max(0.0) as usize;
    let x1 = (((x + w + reach) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + h + reach) * scale).ceil().max(0.0) as usize).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let r = radius.min(w / 2.0).min(h / 2.0);
    // How much of a 1D span [a, b] a Gaussian of `sigma` at `t` covers (precomputed per row/col).
    let span = |t: f32, a: f32, b: f32, sigma: f32| {
        let k = std::f32::consts::FRAC_1_SQRT_2 / sigma;
        0.5 * (erf((b - t) * k) - erf((a - t) * k))
    };
    let xs: [Vec<f32>; 2] = std::array::from_fn(|l| {
        let sigma = LAYERS[l].1 / 2.0;
        (x0..x1)
            .map(|px| span((px as f32 + 0.5) / scale, x, x + w, sigma))
            .collect()
    });
    let ys: [Vec<f32>; 2] = std::array::from_fn(|l| {
        let (dy, blur, alpha) = LAYERS[l];
        let sigma = blur / 2.0;
        (y0..y1)
            .map(|py| alpha * span((py as f32 + 0.5) / scale, y + dy, y + dy + h, sigma))
            .collect()
    });
    for (yi, py) in (y0..y1).enumerate() {
        let ly = (py as f32 + 0.5) / scale;
        let qy = (ly - (y + h / 2.0)).abs() - (h / 2.0 - r);
        let y0v = ys[0][yi];
        let y1v = ys[1][yi];
        for (xi, px) in (x0..x1).enumerate() {
            let lx = (px as f32 + 0.5) / scale;
            let qx = (lx - (x + w / 2.0)).abs() - (w / 2.0 - r);
            let d = (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
            let outside = (0.5 + d).clamp(0.0, 1.0);
            if outside <= 0.0 {
                continue;
            }
            let a = ((y0v * xs[0][xi] + y1v * xs[1][xi]) * outside).min(1.0);
            let p = &mut layer[py * width + px];
            for c in p.iter_mut().take(3) {
                *c *= 1.0 - a;
            }
            p[3] = a + p[3] * (1.0 - a);
        }
    }
}

/// The error function (Abramowitz and Stegun 7.1.26, within 1.5e-7).
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_7) * t - 0.284_496_74) * t
            + 0.254_829_6)
            * t
            * (-x * x).exp();
    y.copysign(x)
}

/// Applies a [`Material`] to a base button lens.
fn apply_material(mut lens: Lens, material: Material) -> Lens {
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
fn resting() -> Button {
    Button::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> Ui {
        Ui::new(Fonts::from_env_dirs())
    }

    fn text(t: &str) -> Node {
        Node::Text {
            text: t.into(),
            style: Style::new(14.0, 500),
            colour: Colour::TEXT,
        }
    }

    #[test]
    fn a_row_lays_its_children_side_by_side_with_their_gap_and_room() {
        let mut ui = ui();
        let a = ui.measure(&text("Saat"));
        let b = ui.measure(&text("14:32"));
        let row = Node::Row {
            children: vec![text("Saat"), text("14:32")],
            gap: 8.0,
            pad: [4.0, 10.0, 4.0, 10.0],
            align: Align::Center,
        };
        let size = ui.measure(&row);
        assert!((size[0] - (a[0] + b[0] + 8.0 + 20.0)).abs() < 1e-3);
        assert!((size[1] - (a[1].max(b[1]) + 8.0)).abs() < 1e-3);
        let items = ui.layout(&row, [100.0, 50.0], 0.0);
        let xs: Vec<f32> = items
            .iter()
            .map(|i| match i {
                Item::Text { x, .. } => *x,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(xs[0], 110.0);
        assert!((xs[1] - (110.0 + a[0] + 8.0)).abs() < 1e-3);
    }

    #[test]
    fn glass_lies_under_its_content_centred_and_the_content_takes_its_tone() {
        let mut ui = ui();
        let node = Node::Glass {
            id: 7,
            child: Box::new(text("14:32")),
            radius: None,
            min: [120.0, 44.0],
            material: Material::CLEAR,
        };
        let t = ui.measure(&text("14:32"));
        let items = ui.layout(&node, [0.0, 0.0], 1.0);
        assert_eq!(
            items[0],
            Item::Glass {
                id: 7,
                body: [0.0, 0.0, 120.0, 44.0],
                radius: None,
                material: Material::CLEAR,
                children: 1,
            }
        );
        let Item::Text { x, colour, .. } = &items[1] else {
            panic!("{items:?}");
        };
        assert!((x - (120.0 - t[0]) / 2.0).abs() < 1e-3);
        assert_eq!(*colour, [1.0; 3], "white on dark glass");
        assert_eq!(Ui::glass_at(&items, [60.0, 22.0]), Some(7));
        assert_eq!(
            Ui::glass_at(&items, [2.0, 2.0]),
            None,
            "outside its round end"
        );
    }

    #[test]
    fn buttons_are_as_wide_and_tall_as_the_kit_lays_them_out() {
        let mut ui = ui();
        let white = Colour::Fixed([1.0; 3]);
        let tinted = Material::Tinted {
            fill: [0.0; 3],
            border: None,
        };
        let bordered = Material::Tinted {
            fill: [1.0; 3],
            border: Some([0.0, 0.0, 0.0, 0.15]),
        };
        // As the site lays out the props demo (px, from the browser).
        let cases = [
            ("Clear", Size::Large, Material::CLEAR, [88.67, 48.0]),
            ("Save", Size::Large, tinted, [83.56, 48.0]),
            ("Delete", Size::Large, tinted, [95.39, 48.0]),
            ("Share", Size::Large, bordered, [92.08, 48.0]),
            ("sm", Size::Small, tinted, [50.66, 32.0]),
            ("md", Size::Medium, tinted, [61.02, 40.0]),
            ("lg", Size::Large, tinted, [61.64, 48.0]),
            ("xl", Size::ExtraLarge, tinted, [79.84, 64.0]),
        ];
        for (label, size, material, want) in cases {
            let got = ui.measure(&button(1, label, size, material, white, None));
            assert!(
                (got[0] - want[0]).abs() < 0.05 && got[1] == want[1],
                "{label}: {got:?} not {want:?}"
            );
        }
        assert_eq!(
            ui.measure(&button(
                1,
                "0.25",
                Size::Large,
                Material::CLEAR,
                white,
                Some(80.0)
            )),
            [80.0, 48.0]
        );
    }

    #[test]
    fn a_button_group_is_as_wide_as_the_kit_lays_it_out() {
        let mut ui = ui();
        let md = Size::Medium;
        let ink = Colour::Fixed([0.0; 3]);
        let white = Material::Tinted {
            fill: [1.0; 3],
            border: None,
        };
        // The site's Button Group demo, from the browser: each group's width.
        let groups = [
            (
                group(
                    1,
                    white,
                    md,
                    vec![item(2, Icon::ArrowLeft, "Back", Open::Hover, md, ink)],
                ),
                40.0,
            ),
            (
                group(
                    3,
                    white,
                    md,
                    vec![
                        item(4, Icon::Archive, "Archive", Open::Always, md, ink),
                        item(5, Icon::Flag, "Report", Open::Always, md, ink),
                    ],
                ),
                208.41,
            ),
            (
                group(
                    6,
                    Material::CLEAR,
                    md,
                    vec![item(7, Icon::Clock, "Snooze", Open::Hover, md, ink)],
                ),
                42.0,
            ),
            (
                group(
                    8,
                    white,
                    md,
                    vec![item(9, Icon::Ellipsis, "", Open::Always, md, ink)],
                ),
                52.0,
            ),
        ];
        for (node, want) in groups {
            let got = ui.measure(&node)[0];
            assert!((got - want).abs() < 0.05, "{got} not {want}");
        }
        assert_eq!(
            ui.measure(&badge(10, "New", [1.0; 3], [1.0; 3])),
            [64.0, 22.0]
        );
    }

    #[test]
    fn apart_spreads_its_children_and_rows_line_up_baselines_and_stretch_fills() {
        let mut ui = ui();
        let ink = Colour::Fixed([0.0; 3]);
        let line = |text: &str, size: f32, height: f32| Node::Line {
            text: text.into(),
            style: Style::new(size, 600),
            colour: ink,
            height,
        };
        let node = Node::Apart {
            children: vec![line("Sunday", 14.0, 21.0), line("13", 34.0, 34.0)],
            length: 214.0,
            vertical: false,
            align: Align::Baseline,
        };
        assert_eq!(ui.measure(&node)[0], 214.0);
        let items = ui.layout(&node, [0.0, 0.0], 0.0);
        let (
            Item::Text { baseline: a, .. },
            Item::Text {
                x,
                baseline: b,
                run,
                ..
            },
        ) = (&items[0], &items[1])
        else {
            panic!("two lines");
        };
        assert!((a - b).abs() < 0.01, "one baseline: {a} {b}");
        assert!((x + run.width - 214.0).abs() < 0.01, "the last at the end");
        let row = Node::Row {
            children: vec![
                Node::Fill {
                    size: [4.0, 0.0],
                    radius: 2.0,
                    colour: [1.0, 0.0, 0.0],
                },
                Node::Dim {
                    alpha: 0.6,
                    child: Box::new(Node::Column {
                        children: vec![
                            line("Design review", 13.0, 16.25),
                            line("10:00", 11.0, 16.5),
                        ],
                        gap: 0.0,
                        pad: [0.0; 4],
                        align: Align::Start,
                    }),
                },
            ],
            gap: 10.0,
            pad: [0.0; 4],
            align: Align::Start,
        };
        let items = ui.layout(&row, [0.0, 0.0], 0.0);
        let Item::Fill { rect, .. } = items[0] else {
            panic!("a fill first");
        };
        assert_eq!(rect, [0.0, 0.0, 4.0, 32.75], "as tall as the row");
        assert!(items[1..].iter().all(|i| matches!(i, Item::Text { alpha, x, .. } if (*alpha - 0.6).abs() < 1e-6 && *x == 14.0)));
    }

    #[test]
    fn an_item_opens_under_the_pointer_and_closes_after_it() {
        let mut ui = ui();
        let md = Size::Medium;
        let node = group(
            1,
            Material::CLEAR,
            md,
            vec![item(
                2,
                Icon::Clock,
                "Snooze",
                Open::Hover,
                md,
                Colour::TEXT,
            )],
        );
        let closed = ui.measure(&node)[0];
        let items = ui.layout(&node, [0.0, 0.0], 0.0);
        let over = Pointer {
            at: Some([20.0, 20.0]),
            down: false,
        };
        for _ in 0..60 {
            ui.step(&items, over, 1.0 / 60.0);
        }
        assert!(ui.measure(&node)[0] > closed + 50.0, "its word came in");
        for _ in 0..60 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.measure(&node)[0], closed);
    }

    #[test]
    fn the_pointer_swells_glass_it_is_over_and_lets_it_settle() {
        let mut ui = ui();
        let node = Node::Glass {
            id: 1,
            child: Box::new(text("Saat")),
            radius: None,
            min: [120.0, 44.0],
            material: Material::CLEAR,
        };
        let items = ui.layout(&node, [0.0, 0.0], 0.0);
        let rest = ui.lenses(&items, [1.0; 3])[0].hx;
        let over = Pointer {
            at: Some([60.0, 22.0]),
            down: false,
        };
        for _ in 0..120 {
            ui.step(&items, over, 1.0 / 120.0);
        }
        assert!(ui.lenses(&items, [1.0; 3])[0].hx > rest + 3.0);
        while ui.step(&items, Pointer::default(), 1.0 / 120.0) {}
        assert_eq!(ui.lenses(&items, [1.0; 3])[0].hx, rest);
    }

    #[test]
    fn reveal_uses_symmetric_320ms_cubic_bezier() {
        assert_eq!(reveal_ease(0.0), 0.0);
        assert_eq!(reveal_ease(1.0), 1.0);
        assert!((reveal_ease(0.5) - 0.5).abs() < 1e-4);
        // At 120 ms (37.5% of 320 ms) cubic-bezier(0.4, 0, 0.6, 1) is gentle (~0.32),
        // unlike an ease-out that is already 80% done.
        let at_120ms = reveal_ease(0.12 / REVEAL_DURATION);
        assert!((0.25..0.40).contains(&at_120ms), "at 120ms: {at_120ms}");
    }

    #[test]
    fn button_content_moves_with_a_pulled_glass() {
        let mut ui = ui();
        let node = button(
            1,
            "Save",
            Size::Large,
            Material::CLEAR,
            Colour::Fixed([0.0; 3]),
            None,
        );
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        let center_x = |layer: &[[f32; 4]], w: usize| -> f32 {
            let (mut sum_x, mut sum_a) = (0.0f32, 0.0f32);
            for (i, p) in layer.iter().enumerate() {
                if p[3] > 0.01 {
                    sum_x += (i % w) as f32 * p[3];
                    sum_a += p[3];
                }
            }
            sum_x / sum_a.max(1e-6)
        };
        let (w, h) = (200usize, 140usize);
        let mut rest_layer = vec![[0.0; 4]; w * h];
        ui.paint(&items, 1.0, &mut rest_layer, w);
        let rest_cx = center_x(&rest_layer, w);
        // Press and drag far to the right so the button pulls right.
        ui.step(
            &items,
            Pointer {
                at: Some([80.0, 64.0]),
                down: true,
            },
            1.0 / 144.0,
        );
        for _ in 0..60 {
            ui.step(
                &items,
                Pointer {
                    at: Some([260.0, 64.0]),
                    down: true,
                },
                1.0 / 144.0,
            );
        }
        let mut pulled_layer = vec![[0.0; 4]; w * h];
        ui.paint(&items, 1.0, &mut pulled_layer, w);
        let pulled_cx = center_x(&pulled_layer, w);
        assert!(
            pulled_cx > rest_cx + 3.0,
            "label should follow pull right: rest={rest_cx}, pulled={pulled_cx}"
        );
    }

    #[test]
    fn badge_lens_is_a_surface_not_a_button() {
        let mut ui = ui();
        let items = ui.layout(&badge(1, "New", [0.2, 0.5, 1.0], [1.0; 3]), [0.0, 0.0], 0.0);
        let lenses = ui.lenses(&items, [1.0; 3]);
        assert_eq!(lenses[0].kind, agentwm_gfx::liquid::Kind::Surface);
    }

    #[test]
    fn select_opens_picks_an_option_and_paints_within_144hz_budget() {
        let mut ui = ui();
        let node = select(
            60,
            "Delivery",
            "Choose a speed",
            vec![
                SelectOption {
                    label: "Standard".into(),
                    disabled: false,
                },
                SelectOption {
                    label: "Express".into(),
                    disabled: false,
                },
                SelectOption {
                    label: "Same day".into(),
                    disabled: false,
                },
                SelectOption {
                    label: "Pickup (closed today)".into(),
                    disabled: true,
                },
            ],
        );
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        let Item::Select { control, panel, .. } = &items[0] else {
            panic!("expected Select");
        };
        assert_eq!(control[2], 256.0);
        assert_eq!(control[3], 48.0);
        // Click and release on control to open.
        let click = Pointer {
            at: Some([control[0] + 60.0, control[1] + 24.0]),
            down: true,
        };
        ui.step(&items, click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click
            },
            1.0 / 144.0,
        );
        for _ in 0..200 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        let open_items = ui.layout(&node, [40.0, 40.0], 0.0);
        let lenses = ui.lenses_with_ids(&open_items, [1.0; 3]);
        assert_eq!(lenses.len(), 2, "parted select emits control + surface");
        assert_eq!(lenses[0].0, 60);
        assert_eq!(lenses[1].0, 60);
        assert_eq!(lenses[0].1.tone_of, Some(1));

        // Warm up glyph cache once, then measure steady-state CPU paint time on a 420x420 canvas.
        let (w, h) = (420usize, 420usize);
        let mut layer = vec![[0.0; 4]; w * h];
        ui.paint(&open_items, 1.0, &mut layer, w);
        layer.fill([0.0; 4]);
        let t0 = std::time::Instant::now();
        ui.paint(&open_items, 1.0, &mut layer, w);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let budget_ms = if cfg!(debug_assertions) { 25.0 } else { 2.5 };
        assert!(
            elapsed_ms < budget_ms,
            "select paint took {elapsed_ms:.2} ms (budget {budget_ms:.1} ms)"
        );

        // Clicking disabled option 3 does not select it; clicking option 1 selects "Express".
        let disabled_pt = Pointer {
            at: Some([panel[0] + 60.0, panel[1] + 6.0 + 3.0 * 40.0 + 20.0]),
            down: true,
        };
        ui.step(&open_items, disabled_pt, 1.0 / 144.0);
        ui.step(
            &open_items,
            Pointer {
                down: false,
                ..disabled_pt
            },
            1.0 / 144.0,
        );
        assert_eq!(ui.selects[&60].selected, None);

        let express_pt = Pointer {
            at: Some([panel[0] + 60.0, panel[1] + 6.0 + 40.0 + 20.0]),
            down: true,
        };
        ui.step(&open_items, express_pt, 1.0 / 144.0);
        assert_eq!(ui.selects[&60].selected, Some(1));
    }

    #[test]
    fn dropdown_menu_centres_under_trigger_skips_separator_and_runs_destructive_action() {
        let mut ui = ui();
        let node = dropdown_menu(
            70,
            "Actions",
            vec![
                MenuEntry::Action {
                    icon: Some(Icon::Pencil),
                    label: "Rename".into(),
                    destructive: false,
                    disabled: false,
                },
                MenuEntry::Separator,
                MenuEntry::Action {
                    icon: Some(Icon::Delete),
                    label: "Delete".into(),
                    destructive: true,
                    disabled: false,
                },
            ],
        );
        let items = ui.layout(&node, [120.0, 40.0], 0.0);
        let Item::DropdownMenu {
            control,
            panel,
            rows,
            ..
        } = &items[0]
        else {
            panic!("expected DropdownMenu");
        };
        assert_eq!(control[3], 48.0);
        assert!(panel[2] >= MENU_MIN_W);
        let ctrl_cx = control[0] + control[2] / 2.0;
        let panel_cx = panel[0] + panel[2] / 2.0;
        assert!(
            (ctrl_cx - panel_cx).abs() < 0.01,
            "panel centred on trigger"
        );
        // Open on click + release.
        let on = Pointer {
            at: Some([ctrl_cx, control[1] + 24.0]),
            down: true,
        };
        ui.step(&items, on, 1.0 / 144.0);
        ui.step(&items, Pointer { down: false, ..on }, 1.0 / 144.0);
        for _ in 0..200 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        let open_items = ui.layout(&node, [120.0, 40.0], 0.0);
        let lenses = ui.lenses_with_ids(&open_items, [1.0; 3]);
        assert_eq!(lenses.len(), 2);
        assert_eq!(lenses[0].1.tone_of, Some(1));
        // Clicking the separator (row 1) does nothing.
        let MenuRow::Separator { rect: sep } = rows[1] else {
            panic!("expected separator");
        };
        let sep_pt = Pointer {
            at: Some([sep[0] + 20.0, sep[1] + 4.0]),
            down: true,
        };
        ui.step(&open_items, sep_pt, 1.0 / 144.0);
        ui.step(
            &open_items,
            Pointer {
                down: false,
                ..sep_pt
            },
            1.0 / 144.0,
        );
        assert_eq!(ui.menus[&70].last_action, None);
        assert!(ui.menus[&70].popup.goal, "separator click leaves menu open");
        // Clicking Delete (row 2) triggers action 2 and closes.
        let MenuRow::Action { rect: del, .. } = rows[2] else {
            panic!("expected Delete");
        };
        let del_pt = Pointer {
            at: Some([del[0] + 20.0, del[1] + 20.0]),
            down: true,
        };
        ui.step(&open_items, del_pt, 1.0 / 144.0);
        assert_eq!(ui.menus[&70].last_action, Some(2));
        assert!(!ui.menus[&70].popup.goal);
    }

    #[test]
    fn tabs_slides_its_lens_and_paints_front_layer_as_it_frosts() {
        let mut ui = ui();
        let node = tabs(80, vec!["Day", "Week", "Month", "Year"], 1, Size::Large);
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        let Item::Tabs { options, .. } = &items[0] else {
            panic!("expected Tabs");
        };
        assert_eq!(options.len(), 4);
        assert!(
            ui.lenses(&items, [1.0; 3]).is_empty(),
            "rests with flat highlight"
        );
        // Click Month (index 2).
        let r2 = options[2].1;
        let pt = Pointer {
            at: Some([r2[0] + r2[2] / 2.0, r2[1] + r2[3] / 2.0]),
            down: true,
        };
        ui.step(&items, pt, 1.0 / 144.0);
        ui.step(&items, Pointer { down: false, ..pt }, 1.0 / 144.0);
        let mut saw_lens = false;
        let mut saw_front = false;
        let (w, h) = (400usize, 140usize);
        let mut front = vec![[0.0; 4]; w * h];
        for _ in 0..300 {
            let moving = ui.step(&items, Pointer::default(), 1.0 / 144.0);
            let cur = ui.layout(&node, [40.0, 40.0], 0.0);
            if !ui.lenses(&cur, [1.0; 3]).is_empty() {
                saw_lens = true;
            }
            front.fill([0.0; 4]);
            if ui.paint_front(&cur, 1.0, &mut front, w) {
                saw_front = true;
            }
            if !moving {
                break;
            }
        }
        assert!(saw_lens, "emitted sliding over-lens");
        assert!(saw_front, "painted front layer as lens frosted");
        assert_eq!(ui.tabs[&80].selected, 2);
    }

    #[test]
    fn popover_morphs_picks_an_action_updates_trigger_and_paints_fast() {
        let mut ui = ui();
        let node = popover(
            90,
            Icon::AlarmClock,
            "Remind me",
            "Remind me",
            "We will send one notification, then leave you alone.",
            vec![
                PopoverAction {
                    icon: Icon::AlarmClock,
                    label: "In an hour".into(),
                },
                PopoverAction {
                    icon: Icon::Moon,
                    label: "Tonight at 8".into(),
                },
                PopoverAction {
                    icon: Icon::Sunrise,
                    label: "Tomorrow morning".into(),
                },
            ],
        );
        let items = ui.layout(&node, [150.0, 200.0], 0.0);
        let Item::Popover {
            control, actions, ..
        } = &items[0]
        else {
            panic!("expected Popover");
        };
        assert_eq!(actions.len(), 3);
        let pt = Pointer {
            at: Some([control[0] + control[2] / 2.0, control[1] + control[3] / 2.0]),
            down: true,
        };
        ui.step(&items, pt, 1.0 / 144.0);
        ui.step(&items, Pointer { down: false, ..pt }, 1.0 / 144.0);
        let (w, h) = (440usize, 440usize);
        let mut layer = vec![[0.0; 4]; w * h];
        // Warm up glyph & icon cache, then step mid-morph and paint.
        for _ in 0..35 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        let open_items = ui.layout(&node, [150.0, 200.0], 0.0);
        ui.paint(&open_items, 1.0, &mut layer, w);
        layer.fill([0.0; 4]);
        let start = std::time::Instant::now();
        ui.paint(&open_items, 1.0, &mut layer, w);
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        let budget_ms = if cfg!(debug_assertions) { 40.0 } else { 3.5 };
        assert!(
            elapsed_ms < budget_ms,
            "popover mid-morph paint took {elapsed_ms:.2} ms (budget {budget_ms} ms)"
        );
        // Settle and pick action 1 ("Tonight at 8").
        for _ in 0..200 {
            ui.step(&open_items, Pointer::default(), 1.0 / 144.0);
        }
        let act1 = actions[1].2;
        let pick_pt = Pointer {
            at: Some([act1[0] + 20.0, act1[1] + 20.0]),
            down: true,
        };
        ui.step(&open_items, pick_pt, 1.0 / 144.0);
        assert_eq!(ui.popovers[&90].picked, Some(1));
        assert!(!ui.popovers[&90].popup.goal);
    }

    #[test]
    fn grow_menu_opens_picks_action_and_closes_cleanly() {
        let mut ui = ui();
        let node = menu(
            95,
            Icon::Ellipsis,
            vec![
                MenuEntry::Action {
                    icon: Some(Icon::Heart),
                    label: "Save to library".into(),
                    destructive: false,
                    disabled: false,
                },
                MenuEntry::Action {
                    icon: Some(Icon::Share),
                    label: "Share".into(),
                    destructive: false,
                    disabled: false,
                },
                MenuEntry::Separator,
                MenuEntry::Action {
                    icon: Some(Icon::Delete),
                    label: "Delete".into(),
                    destructive: true,
                    disabled: false,
                },
            ],
        );
        let items = ui.layout(&node, [180.0, 40.0], 0.0);
        let Item::Menu { control, rows, .. } = &items[0] else {
            panic!("expected Menu");
        };
        assert_eq!(control[2], 48.0);
        assert_eq!(control[3], 48.0);
        let pt = Pointer {
            at: Some([control[0] + 24.0, control[1] + 24.0]),
            down: true,
        };
        ui.step(&items, pt, 1.0 / 144.0);
        ui.step(&items, Pointer { down: false, ..pt }, 1.0 / 144.0);
        for _ in 0..200 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        let open_items = ui.layout(&node, [180.0, 40.0], 0.0);
        assert_eq!(ui.lenses(&open_items, [1.0; 3]).len(), 1);
        let MenuRow::Action { rect: del, .. } = rows[3] else {
            panic!("expected Delete");
        };
        let del_pt = Pointer {
            at: Some([del[0] + 20.0, del[1] + 18.0]),
            down: true,
        };
        ui.step(&open_items, del_pt, 1.0 / 144.0);
        assert_eq!(ui.grow_menus[&95].last_action, Some(3));
        assert!(!ui.grow_menus[&95].popup.goal);
    }

    #[test]
    fn switch_checkbox_and_slider_respond_to_pointer_and_emit_snapshots() {
        let mut ui = ui();
        let tree = Node::Column {
            children: vec![
                switch(101, false, Size::Medium, None),
                checkbox(102, false, Size::Medium, false, None),
                slider(103, 0.25, 240.0, Size::Medium, None),
            ],
            gap: 16.0,
            pad: [20.0; 4],
            align: Align::Start,
        };
        let items = ui.layout(&tree, [0.0, 0.0], 0.0);
        assert_eq!(ui.controls(&items).len(), 3);
        let rects: Vec<[f32; 4]> = items
            .iter()
            .filter_map(|i| match i {
                Item::Control { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        // Click Switch (101) -> toggles on.
        let s_pt = Pointer {
            at: Some([rects[0][0] + 10.0, rects[0][1] + rects[0][3] / 2.0]),
            down: true,
        };
        ui.step(&items, s_pt, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..s_pt
            },
            1.0 / 144.0,
        );
        assert_eq!(ui.control_value(101), Some(1.0));
        // Click Checkbox (102) -> toggles on.
        let c_pt = Pointer {
            at: Some([rects[1][0] + 10.0, rects[1][1] + 10.0]),
            down: true,
        };
        ui.step(&items, c_pt, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..c_pt
            },
            1.0 / 144.0,
        );
        assert_eq!(ui.control_value(102), Some(1.0));
        // Click Slider (103) at 75% -> jumps to 0.75.
        let sl_pt = Pointer {
            at: Some([
                rects[2][0] + rects[2][2] * 0.75,
                rects[2][1] + rects[2][3] / 2.0,
            ]),
            down: true,
        };
        ui.step(&items, sl_pt, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..sl_pt
            },
            1.0 / 144.0,
        );
        let v = ui.control_value(103).expect("slider value");
        assert!((v - 0.75).abs() < 0.02, "slider moved to {v}");
    }

    #[test]
    fn input_types_pinches_clear_droplet_and_clears_on_droplet_click() {
        let mut ui = ui();
        let node = input(110, "Email", Some(Icon::MailOpen), true, Size::Large, 320.0);
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        // Click inside field to focus.
        let click = Pointer {
            at: Some([100.0, 64.0]),
            down: true,
        };
        ui.step(&items, click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click
            },
            1.0 / 144.0,
        );
        for c in "hi@a.io".chars() {
            assert!(ui.key(&items, Key::Char(c)));
        }
        assert_eq!(ui.input_value(110), Some("hi@a.io"));
        for _ in 0..300 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        let lenses = ui.lenses(&items, [1.0; 3]);
        assert_eq!(lenses.len(), 1);
        assert!(lenses[0].droplet.is_some(), "clear droplet pinched off");
        // Click the clear droplet on the right end (x = 40 + 320 - 24 = 336).
        let clear_pt = Pointer {
            at: Some([336.0, 64.0]),
            down: true,
        };
        ui.step(&items, clear_pt, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..clear_pt
            },
            1.0 / 144.0,
        );
        assert_eq!(ui.input_value(110), Some(""));
        // Ctrl+Backspace deletes the last word; Ctrl+A + typing replaces everything.
        for c in "hello world".chars() {
            ui.key(&items, Key::Char(c));
        }
        assert!(ui.key(&items, Key::DeleteWord));
        assert_eq!(ui.input_value(110), Some("hello "));
        assert!(ui.key(&items, Key::SelectAll));
        assert!(ui.key(&items, Key::Char('x')));
        assert_eq!(ui.input_value(110), Some("x"));
    }

    #[test]
    fn search_buds_droplets_ranks_results_and_opens_on_enter() {
        let mut ui = ui();
        let layers = vec![
            SearchLayer {
                label: "Apps".into(),
                icon: Icon::Grid,
                items: vec![
                    SearchItem {
                        label: "Notes".into(),
                        description: None,
                        keywords: vec![],
                    },
                    SearchItem {
                        label: "Calendar".into(),
                        description: None,
                        keywords: vec!["hijri".into()],
                    },
                ],
            },
            SearchLayer {
                label: "Files".into(),
                icon: Icon::Folder,
                items: vec![SearchItem {
                    label: "Ramadan plan.md".into(),
                    description: Some("Documents".into()),
                    keywords: vec![],
                }],
            },
        ];
        let node = search(120, "Search", layers, 400.0, 4);
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        let click = Pointer {
            at: Some([100.0, 64.0]),
            down: true,
        };
        ui.step(&items, click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click
            },
            1.0 / 144.0,
        );
        // Wait > 2.0s so droplets bud off.
        for _ in 0..450 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        assert_eq!(ui.lenses(&items, [1.0; 3])[0].droplets.len(), 2);
        // Type "no" -> melts droplets and expands into "Notes".
        assert!(ui.key(&items, Key::Char('n')));
        assert!(ui.key(&items, Key::Char('o')));
        for _ in 0..350 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        let l = &ui.lenses(&items, [1.0; 3])[0];
        assert!(l.droplets.is_empty());
        assert!(l.hy * 2.0 > 70.0, "search expanded into results");
        // Enter opens "Notes" and clears query.
        assert!(ui.key(&items, Key::Enter));
        assert_eq!(ui.search_opened(120), Some("Notes"));
    }

    #[test]
    fn dialog_opens_edits_saves_and_closes() {
        let mut ui = ui();
        let node = dialog(
            130,
            Some(Icon::Pencil),
            "Spring launch",
            "Rename Board",
            "Everyone on the team will see the new name.",
            Some("Spring launch"),
            "Cancel",
            "Save",
            false,
            448.0,
            [640.0, 400.0],
        );
        let items = ui.layout(&node, [220.0, 176.0], 0.0);
        assert!(!ui.dialog_open(130));
        assert_eq!(ui.lenses(&items, [1.0; 3]).len(), 1);

        // Click trigger to open dialog.
        let click = Pointer {
            at: Some([260.0, 200.0]),
            down: true,
        };
        ui.step(&items, click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click
            },
            1.0 / 144.0,
        );
        assert!(ui.dialog_open(130));
        for _ in 0..80 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        assert_eq!(ui.lenses(&items, [1.0; 3]).len(), 2);

        // Select all, type new board name, press Enter to save.
        assert!(ui.key(&items, Key::SelectAll));
        for ch in "Autumn".chars() {
            assert!(ui.key(&items, Key::Char(ch)));
        }
        assert!(ui.key(&items, Key::Enter));
        assert!(!ui.dialog_open(130));
        assert_eq!(ui.dialog_value(130), Some("Autumn"));
        assert_eq!(ui.dialog_confirmed_count(130), 1);
    }

    #[test]
    fn accordion_toggles_tiles_and_emits_parted_lenses() {
        let mut ui = ui();
        let node = accordion(
            131,
            vec![
                AccordionItem {
                    question: "When does the fast begin?".into(),
                    answer: "At dawn, with the call to fajr.".into(),
                },
                AccordionItem {
                    question: "Who may leave the fast?".into(),
                    answer: "The sick and the traveller may make it up later.".into(),
                },
            ],
            Some(0),
            448.0,
        );
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        assert_eq!(ui.accordion_active(131), Some(0));
        let lenses = ui.lenses(&items, [1.0; 3]);
        assert_eq!(lenses.len(), 2);
        assert!(lenses[0].corners.is_some());

        // Click second tile header (below tile 0 + 10 px gap).
        let y2 = lenses[1].top + 12.0 + 20.0;
        let click = Pointer {
            at: Some([120.0, y2]),
            down: true,
        };
        ui.step(&items, click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click
            },
            1.0 / 144.0,
        );
        assert_eq!(ui.accordion_active(131), Some(1));
        for _ in 0..200 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
        let lenses = ui.lenses(&items, [1.0; 3]);
        assert!(lenses[1].hy > lenses[0].hy);
    }

    #[test]
    fn toaster_pushes_expands_and_dismisses() {
        let mut ui = ui();
        let node = toaster(
            132,
            Some(Icon::Bell),
            "Notify",
            "Notifications",
            vec![
                ToastSpec {
                    title: "Event created".into(),
                    description: "Friday, June 12 at 10:00".into(),
                    action: Some("Undo".into()),
                },
                ToastSpec {
                    title: "Message sent".into(),
                    description: "To the whole design team".into(),
                    action: Some("Open".into()),
                },
            ],
            [640.0, 400.0],
        );
        let items = ui.layout(&node, [260.0, 260.0], 0.0);
        let click_trig = Pointer {
            at: Some([300.0, 280.0]),
            down: true,
        };
        // Push 2 toasts.
        for _ in 0..2 {
            ui.step(&items, click_trig, 1.0 / 144.0);
            ui.step(
                &items,
                Pointer {
                    down: false,
                    ..click_trig
                },
                1.0 / 144.0,
            );
            for _ in 0..80 {
                ui.step(&items, Pointer::default(), 1.0 / 144.0);
            }
        }
        assert_eq!(ui.toaster_count(132), 2);
        // Trigger + 2 toast lenses.
        assert_eq!(ui.lenses(&items, [1.0; 3]).len(), 3);

        // Click on top toast body (top-right stack) to expand.
        let click_stack = Pointer {
            at: Some([400.0, 50.0]),
            down: true,
        };
        ui.step(&items, click_stack, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click_stack
            },
            1.0 / 144.0,
        );
        assert!(ui.toaster_expanded(132));
    }

    #[test]
    fn open_dialog_blocks_clicks_on_background_widgets() {
        let mut ui = ui();
        let node = Node::Column {
            gap: 16.0,
            pad: [0.0; 4],
            align: Align::Start,
            children: vec![
                dialog(
                    201,
                    None,
                    "Open",
                    "Confirm",
                    "Are you sure?",
                    None,
                    "Cancel",
                    "OK",
                    false,
                    320.0,
                    [640.0, 400.0],
                ),
                accordion(
                    202,
                    vec![
                        AccordionItem {
                            question: "Q1".into(),
                            answer: "A1".into(),
                        },
                        AccordionItem {
                            question: "Q2".into(),
                            answer: "A2".into(),
                        },
                    ],
                    Some(0),
                    320.0,
                ),
            ],
        };
        let items = ui.layout(&node, [20.0, 20.0], 0.0);
        // Open the dialog by clicking its trigger at (50, 40).
        let open_click = Pointer {
            at: Some([50.0, 40.0]),
            down: true,
        };
        ui.step(&items, open_click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..open_click
            },
            1.0 / 144.0,
        );
        assert!(ui.dialog_open(201));

        // Find the second accordion tile header and click it while the dialog is open.
        let acc_lenses = ui.lenses_with_ids(&items, [1.0; 3]);
        let tile1 = acc_lenses
            .iter()
            .filter(|(id, _)| *id == 202)
            .nth(1)
            .map(|(_, l)| l.top + 10.0)
            .expect("second accordion tile");
        let bg_click = Pointer {
            at: Some([80.0, tile1]),
            down: true,
        };
        ui.step(&items, bg_click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..bg_click
            },
            1.0 / 144.0,
        );
        // Clicking outside the dialog closes the dialog, and must NOT toggle the accordion behind it.
        assert!(!ui.dialog_open(201));
        assert_eq!(ui.accordion_active(202), Some(0));
    }

    #[test]
    fn search_ghost_completion_handles_multibyte_turkish_i_without_panicking() {
        let mut ui = ui();
        let node = search(
            203,
            "Search",
            vec![SearchLayer {
                label: "Cities".into(),
                icon: Icon::Search,
                items: vec![SearchItem {
                    label: "İstanbul".into(),
                    description: Some("City".into()),
                    keywords: vec![],
                }],
            }],
            320.0,
            5,
        );
        let items = ui.layout(&node, [20.0, 20.0], 0.0);
        // Focus the search field and type uppercase Turkish 'İ' (2 UTF-8 bytes; lowercases to 3 bytes).
        let click = Pointer {
            at: Some([60.0, 40.0]),
            down: true,
        };
        ui.step(&items, click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click
            },
            1.0 / 144.0,
        );
        assert!(ui.key(&items, Key::Char('İ')));
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
        let mut layer = vec![[0.0f32; 4]; 400 * 200];
        ui.paint_front(&items, 1.0, &mut layer, 400);
    }

    #[test]
    fn overlay_lenses_hoist_above_earlier_widgets_and_preserve_tone_of() {
        let mut ui = ui();
        let node = Node::Column {
            gap: 16.0,
            pad: [0.0; 4],
            align: Align::Start,
            children: vec![
                select(
                    210,
                    "Pick",
                    "Choose",
                    vec![
                        SelectOption {
                            label: "One".into(),
                            disabled: false,
                        },
                        SelectOption {
                            label: "Two".into(),
                            disabled: false,
                        },
                    ],
                ),
                dialog(
                    211,
                    None,
                    "Open",
                    "Longer title",
                    "Line one of a much longer description that wraps across several lines inside the dialog pane so its height must grow dynamically without overlapping the buttons.",
                    None,
                    "Cancel",
                    "Delete",
                    true,
                    280.0,
                    [640.0, 400.0],
                ),
            ],
        };
        let items = ui.layout(&node, [20.0, 20.0], 0.0);
        // Verify C4: multi-line description grew pane_height above the old 164 px constant.
        let pane_h = items
            .iter()
            .find_map(|it| match it {
                Item::Dialog { pane_height, .. } => Some(*pane_height),
                _ => None,
            })
            .expect("dialog item");
        assert!(
            pane_h > 180.0,
            "expected dynamic pane height > 180, got {pane_h}"
        );

        // Open the dialog by clicking its trigger.
        let trig = items
            .iter()
            .find_map(|it| match it {
                Item::Dialog { trigger_rect, .. } => Some(*trigger_rect),
                _ => None,
            })
            .expect("dialog trigger");
        let open_click = Pointer {
            at: Some([trig[0] + 10.0, trig[1] + 10.0]),
            down: true,
        };
        ui.step(&items, open_click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..open_click
            },
            1.0 / 144.0,
        );
        assert!(ui.dialog_open(211));
        // C2 & C3: dialog pane lens (tagged with OVERLAY_TONE_BIT) must be emitted BEFORE
        // the earlier Select lens (id 210) and keep an independent tone id from its trigger (211).
        let lenses = ui.lenses_with_ids(&items, [1.0; 3]);
        assert_eq!(
            lenses[0].0,
            211 | OVERLAY_TONE_BIT,
            "open dialog pane must be topmost lens with independent tone id"
        );
        // M6: destructive/alert dialog must NOT close on outside click.
        let outside = Pointer {
            at: Some([5.0, 5.0]),
            down: true,
        };
        ui.step(&items, outside, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..outside
            },
            1.0 / 144.0,
        );
        assert!(
            ui.dialog_open(211),
            "destructive alert dialog should ignore outside clicks"
        );
    }

    #[test]
    fn search_escape_clears_query_then_layer_and_right_arrow_completes() {
        let mut ui = ui();
        let node = search(
            212,
            "Search",
            vec![
                SearchLayer {
                    label: "Cities".into(),
                    icon: Icon::Search,
                    items: vec![SearchItem {
                        label: "İstanbul".into(),
                        description: None,
                        keywords: vec![],
                    }],
                },
                SearchLayer {
                    label: "Docs".into(),
                    icon: Icon::Folder,
                    items: vec![],
                },
            ],
            320.0,
            5,
        );
        let items = ui.layout(&node, [20.0, 20.0], 0.0);
        let click = Pointer {
            at: Some([60.0, 40.0]),
            down: true,
        };
        ui.step(&items, click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click
            },
            1.0 / 144.0,
        );
        // Select layer 0 directly in state and type Turkish 'İ' (2 UTF-8 bytes) -> Right arrow
        // must still recognize end-of-input (char index == len_chars) and complete to "İstanbul".
        ui.searches.get_mut(&212).unwrap().active_layer = Some(0);
        assert!(ui.key(&items, Key::Char('İ')));
        assert!(ui.key(&items, Key::Right));
        assert_eq!(ui.searches.get(&212).unwrap().buf.text, "İstanbul");
        // First Escape clears query only, keeping active_layer.
        assert!(ui.key(&items, Key::Escape));
        assert!(ui.searches.get(&212).unwrap().buf.text.is_empty());
        assert_eq!(ui.searches.get(&212).unwrap().active_layer, Some(0));
        // Second Escape clears active_layer.
        assert!(ui.key(&items, Key::Escape));
        assert_eq!(ui.searches.get(&212).unwrap().active_layer, None);
    }

    #[test]
    fn dialog_buttons_scale_while_pressed_and_activate_on_release() {
        let mut ui = ui();
        let node = dialog(
            213,
            None,
            "Open",
            "Confirm",
            "Proceed?",
            None,
            "Cancel",
            "OK",
            false,
            320.0,
            [640.0, 400.0],
        );
        let items = ui.layout(&node, [20.0, 20.0], 0.0);
        let trig_click = Pointer {
            at: Some([50.0, 40.0]),
            down: true,
        };
        ui.step(&items, trig_click, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..trig_click
            },
            1.0 / 144.0,
        );
        assert!(ui.dialog_open(213));

        let (trigger_rect, pane_width, pane_height, canvas) = items
            .iter()
            .find_map(|it| match it {
                Item::Dialog {
                    trigger_rect,
                    pane_width,
                    pane_height,
                    canvas,
                    ..
                } => Some((*trigger_rect, *pane_width, *pane_height, *canvas)),
                _ => None,
            })
            .expect("dialog item");
        let pane = dialog_pane_rect(trigger_rect, pane_width, pane_height, canvas);
        let (_, confirm_r) = dialog_button_rects(pane, 1.0);
        let on_confirm = [confirm_r[0] + 10.0, confirm_r[1] + 10.0];

        // Pointer down arms confirm button (for active:scale-[0.97]) without closing yet.
        ui.step(
            &items,
            Pointer {
                at: Some(on_confirm),
                down: true,
            },
            1.0 / 144.0,
        );
        assert!(ui.dialog_open(213));
        assert_eq!(ui.dialogs.get(&213).unwrap().pressed_btn, Some(1));

        // Pointer release inside confirm activates and closes.
        ui.step(
            &items,
            Pointer {
                at: Some(on_confirm),
                down: false,
            },
            1.0 / 144.0,
        );
        assert!(!ui.dialog_open(213));
        assert_eq!(ui.dialog_confirmed_count(213), 1);
    }

    #[test]
    fn action_button_sizes_and_touched_mount_guard() {
        let mut ui = ui();
        for (sz, exp_h, exp_pl, exp_apart, exp_merged) in [
            (Size::Small, 32.0, 16.0, 52.0, 30.0),
            (Size::Medium, 40.0, 20.0, 65.0, 36.0),
            (Size::Large, 48.0, 24.0, 78.0, 42.0),
        ] {
            let id = 500 + exp_h as u32;
            let node = action_button(
                id,
                "Deploy",
                Some("Deploying"),
                Some("Deployed"),
                None,
                None,
                sz,
                Material::CLEAR,
                Colour::TEXT,
                None,
                false,
                ActionWork::Manual,
            );
            let m = action_metrics(sz);
            assert_eq!(m.h, exp_h);
            assert_eq!(m.pl, exp_pl);
            assert_eq!(m.apart, exp_apart);
            assert_eq!(m.merged, exp_merged);
            assert_eq!(m.spacer, exp_apart - exp_merged);

            let items = ui.layout(&node, [20.0, 20.0], 0.0);
            let st = ui.actions.get(&id).unwrap();
            assert_eq!(st.state, ActionState::Idle);
            assert!(!st.touched, "animations must stay off on initial mount");
            assert_eq!(st.motion.drop_x(), 1.0, "droplet mounts apart");
            assert_eq!(items.len(), 1);
            let label_w = ui.fonts.shape("Deploy", &Style::new(m.font, 600)).width;
            let measured = ui.measure(&node);
            assert!((measured[0] - (exp_pl + label_w + exp_apart)).abs() < 0.01);
            assert_eq!(measured[1], exp_h);
        }
    }

    #[test]
    fn action_button_state_machine_pulse_reset_after_and_paint() {
        let mut ui = ui();
        let node = action_button(
            550,
            "Add to cart",
            Some("Adding"),
            Some("Added"),
            None,
            Some(Icon::Plus),
            Size::Large,
            Material::Tinted {
                fill: [0.1, 0.4, 0.9],
                border: None,
            },
            Colour::Fixed([1.0; 3]),
            Some(2.4),
            false,
            ActionWork::SucceedAfter(0.9),
        );
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        let Item::ActionButton { rect, .. } = items[0] else {
            panic!("expected ActionButton item");
        };
        let center = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];

        // Pointer down melts droplet immediately; release inside activates Pending.
        ui.step(
            &items,
            Pointer {
                at: Some(center),
                down: true,
            },
            1.0 / 60.0,
        );
        assert_eq!(ui.action_state(550), Some(ActionState::Idle));
        ui.step(
            &items,
            Pointer {
                at: Some(center),
                down: false,
            },
            1.0 / 60.0,
        );
        assert_eq!(ui.action_state(550), Some(ActionState::Pending));
        assert!(ui.actions.get(&550).unwrap().touched);
        assert_eq!(ui.action_run_id(550), Some(1));

        // Step 0.95 s -> transitions to Success and triggers pulse.
        for _ in 0..60 {
            let cur = ui.layout(&node, [40.0, 40.0], 0.0);
            ui.step(&cur, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.action_state(550), Some(ActionState::Success));
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        let lenses = ui.lenses_with_ids(&items, [1.0; 3]);
        assert_eq!(lenses.len(), 1);
        assert!(
            lenses[0].1.glow.is_some(),
            "success pulse lights center flash"
        );

        // Paint during entrance animation exercises letter blur, check draw, and bend_scale.
        let cur = ui.layout(&node, [40.0, 40.0], 0.0);
        let mut layer = vec![[0.0f32; 4]; 320 * 120];
        ui.paint(&cur, 1.0, &mut layer, 320);
        assert!(layer.iter().any(|p| p[3] > 0.1));

        // Wait past resetAfter = 2.4 s and allow DROPLET_OUT (omega = 5) to settle back to 1.0.
        for _ in 0..240 {
            let cur = ui.layout(&node, [40.0, 40.0], 0.0);
            ui.step(&cur, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.action_state(550), Some(ActionState::Idle));
        assert!((ui.actions.get(&550).unwrap().motion.drop_x() - 1.0).abs() < 0.02);
    }

    #[test]
    fn action_button_error_recovery_and_stale_completion_drop_and_reset_action() {
        let mut ui = ui();
        let node = action_button(
            560,
            "Deploy to production",
            Some("Deploying"),
            Some("Deployed"),
            Some("Not sent, retry"),
            None,
            Size::Large,
            Material::CLEAR,
            Colour::TEXT,
            None,
            false,
            ActionWork::Manual,
        );
        let reset_node = action_reset(561, 560, "Start over");
        let tree = Node::Column {
            children: vec![node.clone(), reset_node],
            gap: 24.0,
            pad: [0.0; 4],
            align: Align::Center,
        };

        let items = ui.layout(&tree, [40.0, 40.0], 0.0);
        let (btn_rect, reset_rect) = match (&items[0], &items[1]) {
            (Item::ActionButton { rect: b, .. }, Item::ActionReset { rect: r, .. }) => (*b, *r),
            _ => panic!("unexpected layout"),
        };

        // Focus via Tab and activate via Space.
        assert!(ui.key(&items, Key::Tab));
        assert_eq!(ui.focused(), Some(560));
        assert!(ui.key(&items, Key::Char(' ')));
        assert_eq!(ui.action_state(560), Some(ActionState::Pending));
        let run1 = ui.action_run_id(560).unwrap();

        // Click "Start over" -> resets immediately, bumps run_id, drops stale completion.
        let r_pt = [reset_rect[0] + 5.0, reset_rect[1] + 5.0];
        ui.step(
            &items,
            Pointer {
                at: Some(r_pt),
                down: true,
            },
            1.0 / 60.0,
        );
        ui.step(
            &items,
            Pointer {
                at: Some(r_pt),
                down: false,
            },
            1.0 / 60.0,
        );
        assert_eq!(ui.action_state(560), Some(ActionState::Idle));
        assert!(
            !ui.complete_action(560, run1),
            "stale run1 completion must be dropped"
        );
        assert_eq!(ui.action_state(560), Some(ActionState::Idle));

        // Activate again with Enter and fail it -> shows error_label until next press.
        let items = ui.layout(&tree, [40.0, 40.0], 0.0);
        ui.set_focus(Some(560));
        assert!(ui.key(&items, Key::Enter));
        let run2 = ui.action_run_id(560).unwrap();
        assert_ne!(run2, run1);
        assert!(ui.fail_action(560, run2));
        assert_eq!(ui.action_state(560), Some(ActionState::Idle));
        assert!(ui.action_failed(560));
        let st = ui.actions.get(&560).unwrap();
        let spec = ActionButtonSpec {
            label: "Deploy to production".into(),
            pending_label: Some("Deploying".into()),
            success_label: Some("Deployed".into()),
            error_label: Some("Not sent, retry".into()),
            icon: None,
            size: Size::Large,
            material: Material::CLEAR,
            text: Colour::TEXT,
            reset_after: None,
            disabled: false,
            work: ActionWork::Manual,
        };
        assert_eq!(st.displayed_label(&spec), "Not sent, retry");

        // Next press clears `failed`.
        let b_pt = [btn_rect[0] + 10.0, btn_rect[1] + 10.0];
        let items = ui.layout(&tree, [40.0, 40.0], 0.0);
        ui.step(
            &items,
            Pointer {
                at: Some(b_pt),
                down: true,
            },
            1.0 / 60.0,
        );
        ui.step(
            &items,
            Pointer {
                at: Some(b_pt),
                down: false,
            },
            1.0 / 60.0,
        );
        assert_eq!(ui.action_state(560), Some(ActionState::Pending));
        assert!(!ui.action_failed(560));
    }

    #[test]
    fn slide_to_confirm_sizes_match_reference_heights() {
        let mut ui = ui();
        let cases = [
            (SlideSize::Small, 40.0),
            (SlideSize::Medium, 48.0),
            (SlideSize::Large, 56.0),
            (SlideSize::ExtraLarge, 96.0),
        ];
        for (size, expected_h) in cases {
            let node = slide_to_confirm(
                600,
                "Slide",
                None,
                None,
                None,
                SlideIcon::Chevron,
                size,
                256.0,
                true,
                false,
                false,
                true,
                0.9,
                None,
                Colour::Fixed([0.2, 0.57, 1.0]),
                Colour::Fixed([1.0; 3]),
                false,
                ActionWork::Manual,
            );
            assert_eq!(ui.measure(&node), [256.0, expected_h]);
        }
    }

    #[test]
    fn slide_to_confirm_drag_outside_bounds_async_reset_and_paint_layers() {
        let mut ui = ui();
        let node = slide_to_confirm(
            610,
            "Send",
            Some("Sending"),
            Some("Sent"),
            Some("Failed"),
            SlideIcon::Chevron,
            SlideSize::ExtraLarge,
            256.0,
            true,
            true,
            false,
            true,
            0.9,
            Some(2.6),
            Colour::Fixed([0x32 as f32 / 255.0, 0x91 as f32 / 255.0, 1.0]),
            Colour::Fixed([1.0; 3]),
            false,
            ActionWork::SucceedAfter(0.5),
        );
        let items = ui.layout(&node, [120.0, 40.0], 0.0);
        let Item::SlideToConfirm { rect, .. } = items[0] else {
            panic!("expected SlideToConfirm item");
        };
        assert_eq!(rect, [120.0, 40.0, 256.0, 96.0]);

        // Initial lens is over=true, fixed_color=true, Kind::Surface, reflection=Some(88.0).
        let lenses = ui.lenses_with_ids(&items, [1.0; 3]);
        assert_eq!(lenses.len(), 1);
        assert!(lenses[0].1.over);
        assert!(lenses[0].1.fixed_color);
        assert_eq!(lenses[0].1.reflection, Some(88.0));

        // Grab thumb (center x = 120 + 4 + 44 = 168, y = 88) and drag slightly,
        // even leaving the vertical track bounds, to verify drag grab capture.
        ui.step(
            &items,
            Pointer {
                at: Some([168.0, 88.0]),
                down: true,
            },
            1.0 / 60.0,
        );
        assert!(ui.slides.get(&610).unwrap().is_dragging());
        ui.step(
            &items,
            Pointer {
                at: Some([220.0, 10.0]),
                down: true,
            },
            1.0 / 60.0,
        );
        assert!(ui.slides.get(&610).unwrap().is_dragging());
        // Release early -> springs back, remains Idle.
        ui.step(
            &items,
            Pointer {
                at: Some([220.0, 10.0]),
                down: false,
            },
            1.0 / 60.0,
        );
        assert_eq!(ui.slide_state(610), Some(SlideState::Idle));

        // Settle back, then drag to end (travel = 160 px -> x >= 328) -> Pending.
        for _ in 0..90 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        ui.step(
            &items,
            Pointer {
                at: Some([168.0, 88.0]),
                down: true,
            },
            1.0 / 60.0,
        );
        for i in 1..=20 {
            let px = (168.0 + i as f32 * 18.0).min(168.0 + 180.0);
            ui.step(
                &items,
                Pointer {
                    at: Some([px, 88.0]),
                    down: true,
                },
                1.0 / 60.0,
            );
        }
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
        assert_eq!(ui.slide_state(610), Some(SlideState::Pending));

        // Paint during pending/shimmer exercises bed, label/fill, status, and front glyph.
        let mut base = vec![[0.0f32; 4]; 440 * 200];
        let mut front = vec![[0.0f32; 4]; 440 * 200];
        ui.paint(&items, 1.0, &mut base, 440);
        assert!(ui.paint_front(&items, 1.0, &mut front, 440));
        assert!(base.iter().any(|p| p[3] > 0.1));
        assert!(front.iter().any(|p| p[3] > 0.1));

        // Advance past 0.5 s -> Success.
        for _ in 0..40 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.slide_state(610), Some(SlideState::Success));

        // Advance past resetAfter = 2.6 s -> returns to Idle.
        for _ in 0..170 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.slide_state(610), Some(SlideState::Idle));
    }

    #[test]
    fn slide_to_confirm_keyboard_step_hold_and_error_recovery() {
        let mut ui = ui();
        let node = slide_to_confirm(
            620,
            "Slide to stop",
            None,
            Some("Stopped"),
            Some("Try again"),
            SlideIcon::RoundedSquare,
            SlideSize::ExtraLarge,
            288.0,
            false,
            true,
            false,
            true,
            0.9,
            None,
            Colour::Fixed([23.0 / 255.0; 3]),
            Colour::Fixed([1.0; 3]),
            false,
            ActionWork::Manual,
        );
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        assert!(ui.key(&items, Key::Tab));
        assert_eq!(ui.focused(), Some(620));

        // PageUp steps +25%, key_up releases hold.
        assert!(ui.key(&items, Key::PageUp));
        for _ in 0..30 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        assert!((ui.slides.get(&620).unwrap().motion.thumb_x() - 48.0).abs() < 2.0);

        // Hold Space briefly then key_up cancels; then hold for 0.9s commits.
        assert!(ui.key(&items, Key::Char(' ')));
        for _ in 0..15 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        assert!(ui.key_up(&items, Key::Char(' ')));
        assert_eq!(ui.slide_state(620), Some(SlideState::Idle));

        // Hold Enter, then blur cancels active hold and clears focus.
        assert!(ui.key(&items, Key::Enter));
        for _ in 0..20 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        assert!(ui.blur(&items));
        assert_eq!(ui.focused(), None);
        for _ in 0..60 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.slide_state(620), Some(SlideState::Idle));

        assert!(ui.key(&items, Key::Tab));
        assert!(ui.key(&items, Key::Enter));
        for _ in 0..70 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.slide_state(620), Some(SlideState::Pending));
        let run1 = ui.slide_run_id(620).unwrap();
        assert!(ui.fail_slide(620, run1));
        assert_eq!(ui.slide_state(620), Some(SlideState::Idle));
        assert!(ui.slide_failed(620));
        assert!(!ui.complete_slide(620, run1));
    }

    #[test]
    fn date_reel_layout_columns_zero_lenses_and_interaction() {
        let mut ui = ui();
        let en = date_reel(
            700,
            DateReelMode::DateTime,
            Some("2026-12-18T09:00"),
            None,
            None,
            None,
            DateReelLocale::EnUs,
            MinuteStep::Five,
            Vec::new(),
            false,
            false,
            false,
        );
        let size_en = ui.measure(&en);
        assert!((size_en[1] - 241.92).abs() < 1e-3);
        let items_en = ui.layout(&en, [20.0, 20.0], 0.0);
        let Item::DateReel { rect, columns, .. } = &items_en[0] else {
            panic!("expected DateReel");
        };
        assert_eq!(columns.len(), 6);
        assert!((rect[3] - 241.92).abs() < 1e-3);
        assert!(
            ui.lenses(&items_en, [1.0; 3]).is_empty(),
            "DateReel emits zero lenses"
        );

        // tr-TR DateTime defaults to 5 columns (24h).
        let tr = date_reel(
            701,
            DateReelMode::DateTime,
            Some("2026-12-18T09:00"),
            None,
            None,
            None,
            DateReelLocale::TrTr,
            MinuteStep::Five,
            Vec::new(),
            false,
            false,
            false,
        );
        let items_tr = ui.layout(&tr, [20.0, 20.0], 0.0);
        let Item::DateReel {
            columns: cols_tr, ..
        } = &items_tr[0]
        else {
            panic!("expected DateReel");
        };
        assert_eq!(cols_tr.len(), 5);

        // Readout is empty initially, then populates on tap / wheel / drag / preset.
        assert_eq!(ui.date_reel_readout(700), None);
        // Discrete mouse-wheel notch on minute column (col 4): exactly 1 row (+5 minutes).
        let min_x = rect[0] + columns[..4].iter().sum::<f32>() + columns[4] * 0.5;
        let center_y = rect[1] + rect[3] / 2.0;
        assert!(ui.wheel(&items_en, [min_x, center_y], 60.0, true));
        for _ in 0..180 {
            ui.step(&items_en, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.date_reel_value(700).as_deref(), Some("2026-12-18T09:05"));
        assert_eq!(
            ui.date_reel_readout(700).as_deref(),
            Some("Friday, December 18 at 9:05 AM")
        );

        // Drag Month (col 0) even outside column rect (grabbed pointer capture).
        let mon_x = rect[0] + columns[0] * 0.5;
        ui.step(
            &items_en,
            Pointer {
                at: Some([mon_x, center_y]),
                down: true,
            },
            1.0 / 60.0,
        );
        ui.step(
            &items_en,
            Pointer {
                at: Some([mon_x + 200.0, center_y - 42.0]),
                down: true,
            },
            1.0 / 60.0,
        );
        // Pause briefly while held so velocity decays past FLICK_WINDOW (clean drag, not flick).
        for _ in 0..5 {
            ui.step(
                &items_en,
                Pointer {
                    at: Some([mon_x + 200.0, center_y - 42.0]),
                    down: true,
                },
                1.0 / 60.0,
            );
        }
        ui.step(
            &items_en,
            Pointer {
                at: Some([mon_x + 200.0, center_y - 42.0]),
                down: false,
            },
            1.0 / 60.0,
        );
        for _ in 0..180 {
            ui.step(&items_en, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.date_reel_value(700).as_deref(), Some("2026-01-18T09:05"));

        // Tap 1 row below center on Day (col 1) -> Jan 19.
        let day_x = rect[0] + columns[0] + columns[1] * 0.5;
        let tap_y = center_y + 120.96 * (20.0 * std::f32::consts::PI / 180.0).sin();
        ui.step(
            &items_en,
            Pointer {
                at: Some([day_x, tap_y]),
                down: true,
            },
            1.0 / 60.0,
        );
        ui.step(
            &items_en,
            Pointer {
                at: Some([day_x, tap_y]),
                down: false,
            },
            1.0 / 60.0,
        );
        for _ in 0..180 {
            ui.step(&items_en, Pointer::default(), 1.0 / 60.0);
        }
        assert_eq!(ui.date_reel_value(700).as_deref(), Some("2026-01-19T09:05"));
    }

    #[test]
    fn date_reel_focus_ring_pressed_suppression_presets_and_invalid_color() {
        let mut ui = ui();
        let tree = Node::Column {
            children: vec![
                date_reel(
                    710,
                    DateReelMode::DateTime,
                    Some("2026-12-18T09:00"),
                    Some("2026-12-18T09:00"),
                    Some("2026-12-20T23:59"),
                    None,
                    DateReelLocale::EnUs,
                    MinuteStep::Five,
                    Vec::new(),
                    false,
                    false,
                    false,
                ),
                button(
                    711,
                    "Tomorrow, 9:00",
                    Size::Small,
                    Material::CLEAR,
                    Colour::TEXT,
                    None,
                ),
            ],
            gap: 20.0,
            pad: [0.0; 4],
            align: Align::Center,
        };
        let items = ui.layout(&tree, [40.0, 20.0], 0.0);
        let Item::DateReel { rect, columns, .. } = &items[0] else {
            panic!("expected DateReel");
        };
        let Item::Glass { body: btn_body, .. } = &items[1] else {
            panic!("expected GlassButton");
        };

        // Pointer press focuses DateReel without drawing the #3291FF focus ring (`pressed = true`).
        let col0_pt = [rect[0] + columns[0] * 0.5, rect[1] + rect[3] / 2.0];
        ui.step(
            &items,
            Pointer {
                at: Some(col0_pt),
                down: true,
            },
            1.0 / 60.0,
        );
        ui.step(
            &items,
            Pointer {
                at: Some(col0_pt),
                down: false,
            },
            1.0 / 60.0,
        );
        assert_eq!(ui.focused(), Some(710));
        let (w, h) = (440usize, 360usize);
        let mut pressed_layer = vec![[0.0f32; 4]; w * h];
        ui.paint(&items, 1.0, &mut pressed_layer, w);
        let has_ring = |buf: &[[f32; 4]]| {
            buf.iter()
                .any(|p| p[3] > 0.3 && p[2] > 0.7 && p[0] < 0.35 && p[1] > 0.35)
        };
        assert!(!has_ring(&pressed_layer), "pressed suppresses focus ring");

        // Any non-Shift keydown (e.g. Right) clears `pressed` and shows the blue focus ring.
        assert!(ui.key(&items, Key::Right));
        let mut key_layer = vec![[0.0f32; 4]; w * h];
        ui.paint(&items, 1.0, &mut key_layer, w);
        assert!(
            has_ring(&key_layer),
            "keyboard focus ring must paint in #3291FF"
        );

        // ShiftTab moves back to col 0; Down changes Day to Dec 19; Up below min triggers invalid red.
        assert!(ui.key(&items, Key::ShiftTab));
        assert_eq!(ui.date_reels.get(&710).unwrap().focused_col, Some(0));
        assert!(ui.key(&items, Key::Right));
        assert!(ui.key(&items, Key::Up)); // Dec 17 < min Dec 18 -> invalid
        for _ in 0..120 {
            ui.step(&items, Pointer::default(), 1.0 / 60.0);
        }
        let mut invalid_layer = vec![[0.0f32; 4]; w * h];
        ui.paint(&items, 1.0, &mut invalid_layer, w);
        let has_red = invalid_layer
            .iter()
            .any(|p| p[3] > 0.4 && p[0] > 0.8 && p[1] < 0.3 && p[2] < 0.3);
        assert!(has_red, "invalid value must draw sharp window in #FF3B30");

        // Clicking GlassButton emits clicked button id, drives set_date_reel_value & readout.
        let btn_pt = [
            btn_body[0] + btn_body[2] / 2.0,
            btn_body[1] + btn_body[3] / 2.0,
        ];
        ui.step(
            &items,
            Pointer {
                at: Some(btn_pt),
                down: true,
            },
            1.0 / 60.0,
        );
        ui.step(
            &items,
            Pointer {
                at: Some(btn_pt),
                down: false,
            },
            1.0 / 60.0,
        );
        assert_eq!(ui.take_clicked_buttons(), vec![711]);
        assert!(ui.set_date_reel_value(710, "2026-12-18T09:00"));
        assert_eq!(
            ui.date_reel_readout(710).as_deref(),
            Some("Friday, December 18 at 9:00 AM")
        );
    }
}
