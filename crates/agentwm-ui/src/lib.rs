//! agentwm's interface library, the base of it: a tree of rows, columns, text and glass is laid
//! out into what to draw (text at its place, glass bodies), and the glass is moved by the
//! pointer as Liquid Glass UI's buttons are (agentwm_gfx::liquid::Button). The shell and the
//! compositor's own interface draw what it gives. Lengths are logical pixels.

use std::collections::HashMap;

mod builders;
mod icons;
mod layout;
mod lenses;
mod paint;
#[cfg(test)]
mod paint_ref;
pub mod par;
mod shadow;
mod state;
mod step;
#[cfg(test)]
mod tests;
mod widgets;

pub use builders::*;
pub(crate) use paint::{blit_transformed, blit_transformed_clipped, fill_alpha};
pub use paint::{highlight_fill, shape_truncated};
use state::*;
pub use widgets::island::{
    IslandContents, IslandFades, IslandFrame, IslandMotion, IsletFrame, IsletItem, IsletWant,
};
use widgets::{action_button, counter as counter_widget, date_reel, slide_to_confirm};

use action_button::{ActionButtonState, ActionResetState};
pub use action_button::{ActionState, ActionWork, action_button, action_reset};
use agentwm_gfx::liquid::{Button, Tabs};
pub use agentwm_gfx::liquid::{DateReelLocale, DateReelMode, HourCycle, MinuteStep, SegmentKind};
use agentwm_gfx::theme::Tokens;
pub use agentwm_text::{Fonts, Run, Style};
use counter_widget::CounterState;
pub use counter_widget::counter;
use date_reel::DateReelState;
pub use date_reel::date_reel;
pub use icons::{Icon, Icons};
use slide_to_confirm::SlideToConfirmState;
pub use slide_to_confirm::{SlideIcon, SlideSize, SlideState, SlideWork, slide_to_confirm};
pub use widgets::sweep::{
    PageTurn, SWEEP_FROM, SWEEP_KIT, SWEEP_PLAY, SWEEP_SET, SWEEP_SETS, SWEEP_TABS, SWEEP_WORK,
    sweep_demo, sweep_from,
};

pub type Rgb = [f32; 3];

pub use agentwm_gfx::design::{self, TextStyle, text as ts};

/// A list highlight as painted: its rect, the container's inset rect it must stay in, the
/// slot of the one row it belongs to, and its fill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintedHighlight {
    pub list: u32,
    pub rect: [f32; 4],
    pub inner: [f32; 4],
    pub slot: [f32; 4],
    pub colour: Rgb,
    pub alpha: f32,
}

/// The type scale's `role` at `weight`, as a text style.
pub fn text_style(role: TextStyle, weight: u16) -> Style {
    Style::new(role.size, weight)
}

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
    /// A pair from the theme (agentwm_gfx::theme): the light appearance's and the dark one's.
    const fn themed(light: Rgb, dark: Rgb) -> Colour {
        Colour::OnGlass { light, dark }
    }

    /// The kit's text on glass: neutral-900 on light glass, white on dark.
    pub const TEXT: Colour = Colour::themed(Tokens::LIGHT.text, Tokens::DARK.text);
    /// Text on a chip of the other tone.
    pub const INVERSE: Colour = Colour::themed(Tokens::DARK.text, Tokens::LIGHT.text);
    pub const SECONDARY: Colour =
        Colour::themed(Tokens::LIGHT.text_secondary, Tokens::DARK.text_secondary);
    pub const TERTIARY: Colour =
        Colour::themed(Tokens::LIGHT.text_tertiary, Tokens::DARK.text_tertiary);
    pub const DESTRUCTIVE: Colour =
        Colour::themed(Tokens::LIGHT.destructive, Tokens::DARK.destructive);
    pub const SYSTEM_RED: Colour =
        Colour::themed(Tokens::LIGHT.system_red, Tokens::DARK.system_red);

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
    /// `child` drawn straight on the page: agentwm reads the page under it (a lens that draws
    /// nothing, `id`), and its content takes light or dark ink from that page.
    OnPage {
        id: u32,
        child: Box<Node>,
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
    /// A flat icon button for use inside glass (glass is never put on glass): the icon alone at
    /// rest, a round faint fill under the pointer that darkens while pressed. `size` is its
    /// diameter.
    IconButton {
        id: u32,
        icon: Icon,
        size: f32,
        colour: Colour,
    },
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
    /// The kit's GlassCounter: `value` as `Intl.NumberFormat("en-US")` writes it, each digit
    /// rolling on a drum to its new value; with `follow` the way the value went.
    Counter {
        id: u32,
        value: f64,
        follow: bool,
        style: Style,
        colour: Colour,
    },
    /// The Island: a glass button holding `label` at rest that grows to hold `content`, and
    /// buds `islets` beside it as liquid droplets; it hangs from the top centre of `area`.
    Island {
        id: u32,
        label: String,
        max_label: f32,
        size: Size,
        material: Material,
        content: Option<Box<Node>>,
        islets: Vec<Islet>,
        area: [f32; 2],
    },
    /// A Select's option list on its own (rows, highlight, hover), answering keys if `keys`.
    SelectList {
        id: u32,
        options: Vec<SelectOption>,
        width: f32,
        start: usize,
        keys: bool,
    },
    Space {
        size: [f32; 2],
    },
}

/// Convenience constructor for a flat non-glass pill button.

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
            Size::Small => (32.0, 16.0, ts::CALLOUT.size),
            Size::Medium => (40.0, 20.0, ts::BODY.size),
            Size::Large => (48.0, 24.0, ts::TITLE3.size),
            Size::ExtraLarge => (64.0, 32.0, ts::TITLE2.size),
        }
    }
}

/// The kit's GlassButton: a pill of `material` with a semibold `label`, `size` tall; clear
/// glass and bordered glass keep a pixel of border either side. `text` is the label's colour

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A [`Node::Island`] as it is this frame: its body and corner; the label's and content's
    /// items follow it (`label` items, then each content's count and opacity, the content
    /// fading out first).
    Island {
        id: u32,
        body: [f32; 4],
        radius: f32,
        material: Material,
        resting: bool,
        /// How far it has grown out of its resting pill (0 to 1), and how dark it is.
        grown: f32,
        dark: f32,
        label: (usize, f32),
        contents: Vec<(usize, f32, [f32; 4])>,
        islets: Vec<IsletItem>,
    },
    /// A [`Node::SelectList`]: its rows (label, hint, disabled, place) and its highlight.
    SelectList {
        id: u32,
        rows: Vec<(Run, Option<Run>, bool, [f32; 4])>,
        highlighted: Option<usize>,
        selected: Option<usize>,
        keys: bool,
        dark: f32,
        text_colour: Rgb,
    },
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
    /// Where agentwm reads the page for content straight on it (`Node::OnPage`); drawn as nothing.
    Probe {
        id: u32,
        body: [f32; 4],
    },
    Glass {
        id: u32,
        body: [f32; 4],
        radius: Option<f32>,
        material: Material,
        /// Number of immediately following items that lie inside this glass.
        children: usize,
    },
    IconButton {
        id: u32,
        icon: Icon,
        rect: [f32; 4],
        colour: Rgb,
        dark: f32,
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
        /// Each option's key hint, shown at the row's end.
        hints: Vec<Option<Run>>,
        selected: Option<usize>,
        hovered: Option<usize>,
        dark: f32,
        text_colour: Rgb,
        /// Its label's, which lies on the page.
        label_colour: Rgb,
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
    Counter {
        id: u32,
        at: [f32; 2],
        colour: Rgb,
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

/// Lays out trees, and keeps the glass's motion between frames.
pub struct Ui {
    pub fonts: Fonts,
    pub(crate) icons: Icons,
    pub(crate) buttons: HashMap<u32, Button>,
    pub(crate) selects: HashMap<u32, SelectState>,
    pub(crate) menus: HashMap<u32, MenuState>,
    pub(crate) tabs: HashMap<u32, Tabs>,
    pub(crate) popovers: HashMap<u32, PopoverState>,
    pub(crate) grow_menus: HashMap<u32, GrowMenuState>,
    pub(crate) controls: HashMap<u32, ControlState>,
    pub(crate) inputs: HashMap<u32, InputState>,
    pub(crate) searches: HashMap<u32, SearchState>,
    pub(crate) dialogs: HashMap<u32, DialogState>,
    pub(crate) accordions: HashMap<u32, AccordionState>,
    pub(crate) toasters: HashMap<u32, ToasterState>,
    pub(crate) actions: HashMap<u32, ActionButtonState>,
    pub(crate) action_resets: HashMap<u32, ActionResetState>,
    pub(crate) slides: HashMap<u32, SlideToConfirmState>,
    pub(crate) plain_buttons: HashMap<u32, PlainButtonState>,
    /// Each flat icon button: hovered, and pressed (a press that began on it).
    pub(crate) icon_buttons: HashMap<u32, (bool, bool)>,
    pub(crate) date_reels: HashMap<u32, DateReelState>,
    pub(crate) counters: HashMap<u32, CounterState>,
    /// Milliseconds stepped so far, the counters' clock.
    pub(crate) counter_clock: f64,
    pub(crate) clicked_buttons: Vec<u32>,
    pub(crate) glass_keyboard_focused: Option<u32>,
    /// Currently focused widget id.
    pub(crate) focused: Option<u32>,
    /// Control id currently grabbed by a held pointer, and accumulated seconds for switch flicks.
    pub(crate) grabbed_control: Option<u32>,
    /// Glass button id currently grabbed by a held pointer so dragging over overlays keeps pull.
    pub(crate) grabbed_button: Option<u32>,
    pub(crate) clock: f32,
    /// How open each item of a Button Group is (0 to 1), and where it was last laid out.
    pub(crate) opens: HashMap<u32, f32>,
    pub(crate) places: HashMap<u32, ([f32; 4], Open)>,
    /// How far each badge's word has run, and how fast it runs now.
    pub(crate) badges: HashMap<u32, (f32, f32)>,
    /// The item a press held now began on, and whether the button was down at the last step.
    pub(crate) grabbed: Option<u32>,
    pub(crate) was_down: bool,
    /// How dark each glass turned out (0 light to 1 dark), where the program was told.
    pub(crate) darks: HashMap<u32, f32>,
    pub(crate) islands: HashMap<u32, widgets::island::IslandState>,
    pub(crate) lists: HashMap<u32, widgets::island::ListState>,
    /// Rows chosen from select lists since last taken: (list, row), `None` for Escape.
    pub(crate) chosen: Vec<(u32, Option<usize>)>,
    /// Each list highlight painted in the last frame: (highlight, the container's inset rect,
    /// the row's slot), for tests of the design rules.
    pub(crate) painted_highlights: Vec<PaintedHighlight>,
    /// While an island paints its content: the inset rect of its body that list highlights
    /// stay in, and whether this content is fading out (it shows no highlight then).
    pub(crate) list_clip: Option<[f32; 4]>,
    pub(crate) list_muted: bool,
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
            islands: HashMap::new(),
            lists: HashMap::new(),
            chosen: Vec::new(),
            painted_highlights: Vec::new(),
            list_clip: None,
            list_muted: false,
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
            icon_buttons: HashMap::new(),
            date_reels: HashMap::new(),
            counters: HashMap::new(),
            counter_clock: 0.0,
            clicked_buttons: Vec::new(),
            glass_keyboard_focused: None,
            focused: None,
            grabbed_control: None,
            grabbed_button: None,
            clock: 0.0,
        }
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
    /// The option a Tabs has chosen.
    pub fn tabs_selected(&self, id: u32) -> Option<usize> {
        self.tabs.get(&id).map(|t| t.selected)
    }

    pub fn take_clicked_buttons(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.clicked_buttons)
    }

    /// Drains the rows chosen from [`Node::SelectList`]s since the last call: (list id, row),
    /// `None` when Escape dismissed the list.
    pub fn take_chosen(&mut self) -> Vec<(u32, Option<usize>)> {
        std::mem::take(&mut self.chosen)
    }

    /// A [`Node::Island`]'s size now, and how far each islet has parted (0 melted in, 1 apart).
    #[allow(clippy::type_complexity)]
    pub fn island_now(&self, id: u32) -> Option<([f32; 2], Vec<(u32, f32)>)> {
        let motion = &self.islands.get(&id)?.motion;
        let islets = motion.frame([0.0; 2]).islets;
        Some((
            motion.size(),
            islets.iter().map(|i| (i.id, i.part)).collect(),
        ))
    }

    /// How a glass button (or island, or islet) is moving now: hover swell, press, press light.
    pub fn button_feel(&self, id: u32) -> Option<[f32; 3]> {
        let island = || {
            self.islands
                .iter()
                .find_map(|(own, s)| s.motion.button((*own != id).then_some(id)))
        };
        self.buttons.get(&id).or_else(island).map(|b| b.feel())
    }

    /// A flat icon button's state: hovered, pressed.
    pub fn icon_button_state(&self, id: u32) -> Option<(bool, bool)> {
        self.icon_buttons.get(&id).copied()
    }

    /// Sets a flat icon button's state from outside, for a host that tracks the pointer itself
    /// (the compositor's own UI): hovered, pressed.
    pub fn set_icon_button_state(&mut self, id: u32, hovered: bool, pressed: bool) {
        self.icon_buttons.insert(id, (hovered, pressed));
    }

    /// Sets a [`Node::SelectList`]'s highlight from outside, for a host that tracks the pointer
    /// and the keys itself (the compositor's own UI) and draws the highlight as a picture of its
    /// own, where [`highlight_fill`] says: the list paints only its words, the highlighted row's
    /// hint in the full text colour if the keyboard put it there. With `lit` every row's hint is in
    /// the ink of a hovered or pressed row, for the host to show where the highlight lies.
    pub fn set_list_highlight(&mut self, id: u32, highlight: design::Highlight, lit: bool) {
        let list = self.lists.entry(id).or_default();
        list.hl = highlight;
        list.hosted = true;
        list.lit = lit;
    }

    /// The list highlights painted in the last frame.
    pub fn painted_highlights(&self) -> &[PaintedHighlight] {
        &self.painted_highlights
    }

    /// The highlighted row of a [`Node::SelectList`].
    pub fn list_highlighted(&self, id: u32) -> Option<usize> {
        self.lists
            .get(&id)
            .and_then(|s| s.hl.shown())
            .map(|(r, _)| r)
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
}
