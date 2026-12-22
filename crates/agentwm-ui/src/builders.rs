use agentwm_gfx::liquid::field::search_tune;
use agentwm_text::Style;

use crate::icons::Icon;
use crate::{Align, Colour, Material, Node, Open, Rgb, Size};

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
    /// A key shown at the row's end (for example the number that picks it).
    pub hint: Option<String>,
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

/// Convenience constructor for a [`Node::Glass`] button (`width` fixes width, as `w-20 px-0`).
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

/// Which side of a [`Node::Island`] an islet buds off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// What an islet shows.
#[derive(Debug, Clone, PartialEq)]
pub enum IsletMark {
    /// A bold word in white (for example "!").
    Word(String),
    /// A dot of this colour.
    Dot(Rgb),
}

/// A small round islet that buds off a [`Node::Island`] as a liquid droplet; a button of its
/// own (its id is reported by [`crate::Ui::take_clicked_buttons`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Islet {
    pub id: u32,
    pub side: Side,
    /// Glass tinted wholly in this colour; `None` for the island's own glass.
    pub tint: Option<Rgb>,
    pub mark: IsletMark,
}

/// The Island: a [`button`] that holds `label` (cut short to `max_label` with an ellipsis) at
/// rest and grows to hold `content` when given; it hangs from the top centre of `area` and buds
/// `islets` beside it. A press at rest reports `id` as a clicked button.
#[allow(clippy::too_many_arguments)]
pub fn island(
    id: u32,
    label: &str,
    max_label: f32,
    size: Size,
    material: Material,
    content: Option<Node>,
    islets: Vec<Islet>,
    area: [f32; 2],
) -> Node {
    Node::Island {
        id,
        label: label.into(),
        max_label,
        size,
        material,
        content: content.map(Box::new),
        islets,
        area,
    }
}

/// A Select's option list on its own, `width` wide, its highlight starting on `start`. With
/// `keys` it answers Up, Down, Enter, a row's number and Escape while it is laid out; choices
/// are reported by [`crate::Ui::take_chosen`].
pub fn select_list(
    id: u32,
    options: Vec<SelectOption>,
    width: f32,
    start: usize,
    keys: bool,
) -> Node {
    Node::SelectList {
        id,
        options,
        width,
        start,
        keys,
    }
}

/// A flat icon button `size` across, for controls inside glass (see [`Node::IconButton`]).
pub fn icon_button(id: u32, icon: Icon, size: f32, colour: Colour) -> Node {
    Node::IconButton {
        id,
        icon,
        size,
        colour,
    }
}
