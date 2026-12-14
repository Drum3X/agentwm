//! agentwm's interface library, the base of it: a tree of rows, columns, text and glass is laid
//! out into what to draw (text at its place, glass bodies), and the glass is moved by the
//! pointer as Liquid Glass UI's buttons are (agentwm_gfx::liquid::Button). The shell and the
//! compositor's own interface draw what it gives. Lengths are logical pixels.

use std::collections::HashMap;

mod icons;

use agentwm_gfx::liquid::{Button, Lens, Pointer, Spring};
pub use agentwm_text::{Fonts, Run, Style};
pub use icons::{Icon, Icons};

pub type Rgb = [f32; 3];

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

/// A child of a Dropdown Menu's list.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuItem {
    /// An action; `destructive` paints it red.
    Action {
        icon: Option<Icon>,
        label: String,
        destructive: bool,
    },
    /// A hairline between actions.
    Separator,
}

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
    /// The kit's GlassSelect: a label over a glass control showing the choice (or `placeholder`);
    /// a click swells its list out of it as one body of glass. `options` are (label, disabled).
    Select {
        id: u32,
        label: String,
        placeholder: String,
        options: Vec<(String, bool)>,
        width: f32,
    },
    /// The kit's GlassDropdownMenu: a glass button (`label` and a chevron) whose menu of actions
    /// swells out of it as one body of glass, centred under it. The last action pressed is
    /// [`Ui::chosen`].
    DropdownMenu {
        id: u32,
        label: String,
        items: Vec<MenuItem>,
    },
    /// The kit's GlassTabs: `options` side by side on a track, the selected one on a white
    /// pill; choosing another slides a lens of clear glass to it that bends the labels it passes.
    /// `selected` is where it starts: after that the choice is its own.
    Tabs {
        id: u32,
        options: Vec<String>,
        size: Size,
        selected: usize,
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
    Space {
        size: [f32; 2],
    },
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
    /// What lies in front of the glass over the content (a lens's front layer: the selected
    /// label on Tabs' frosted lens), drawn by [`Ui::paint_front`] into a layer above the glass.
    Front(Vec<Item>),
    /// Text, icons and fills drawn `k` times their size about `centre`, as content on glass that
    /// swells with it (CSS `scale` on its host).
    Scaled {
        items: Vec<Item>,
        centre: [f32; 2],
        k: f32,
    },
    /// A popup surface's drop shadow around `rect`, `amount` of it.
    Shadow {
        rect: [f32; 4],
        radius: f32,
        amount: f32,
    },
    /// Text cut to a rounded box (`clip`, corners of `radius`): a label as it reads under a lens.
    Clipped {
        run: Run,
        x: f32,
        baseline: f32,
        colour: Rgb,
        clip: [f32; 4],
        radius: f32,
        alpha: f32,
    },
    /// Glass whose lens a component builds itself (the sliding lens of Tabs).
    Lens { id: u32, lens: Box<Lens> },
    Fill {
        rect: [f32; 4],
        radius: f32,
        colour: Rgb,
        alpha: f32,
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
    },
    Icon {
        icon: Icon,
        at: [f32; 2],
        size: f32,
        colour: Rgb,
        alpha: f32,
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
    icons: Icons,
    buttons: HashMap<u32, Button>,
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
    tabs: HashMap<u32, Tabs>,
    selects: HashMap<u32, Popup>,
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
            tabs: HashMap::new(),
            selects: HashMap::new(),
            buttons: HashMap::new(),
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
            Node::Select { width, .. } => [*width, SELECT_LABEL + SELECT_GAP + SELECT_HEIGHT],
            Node::DropdownMenu { label, .. } => [self.menu_trigger(label), SELECT_HEIGHT],
            Node::Tabs { options, size, .. } => {
                let (h, room, font) = tab_metrics(*size);
                let style = Style::new(font, 600);
                let widths: f32 = options
                    .iter()
                    .map(|o| self.fonts.shape(o, &style).width + 2.0 * room)
                    .sum();
                [
                    widths + TAB_GAP * options.len().saturating_sub(1) as f32 + 2.0 * TAB_PAD,
                    h + 2.0 * TAB_PAD,
                ]
            }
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
                out.push(Item::Glass {
                    id: *id,
                    body: [at[0], at[1], size[0], size[1]],
                    radius: *radius,
                    material: *material,
                });
                // Content on this glass takes its colour from how dark this glass turned out.
                let dark = self.darks.get(id).copied().unwrap_or(dark);
                let s = self.measure(child);
                let inside = [
                    at[0] + (size[0] - s[0]) / 2.0,
                    at[1] + (size[1] - s[1]) / 2.0,
                ];
                self.place(child, inside, dark, out);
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
                    alpha: 1.0,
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
                alpha: 1.0,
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
            Node::DropdownMenu { id, label, items } => {
                self.place_menu(*id, label, items, at, dark, out)
            }
            Node::Select {
                id,
                label,
                placeholder,
                options,
                width,
            } => self.place_select(*id, label, placeholder, options, *width, at, dark, out),
            Node::Tabs {
                id,
                options,
                size: s,
                selected,
            } => self.place_tabs(*id, options, *s, *selected, at, size, dark, out),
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
                alpha: 1.0,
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
                    alpha: 1.0,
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

    /// One frame: lays `node` out at `at`, moves its glass on by `dt` under the pointer, and lays
    /// it out again, so what is drawn is where the glass is after the step. (Drawn from the first
    /// layout, the frame on which the motion comes to rest would show the frame before it, and
    /// stay on screen: a popup's surface just short of being back in.) True while any moves.
    pub fn frame(
        &mut self,
        node: &Node,
        at: [f32; 2],
        dark: f32,
        pointer: Pointer,
        dt: f32,
    ) -> (Vec<Item>, bool) {
        let items = self.layout(node, at, dark);
        let moving = self.step(&items, pointer, dt);
        (self.layout(node, at, dark), moving)
    }

    /// Moves the glass of `items` on by `dt` seconds under the pointer; true while any moves.
    pub fn step(&mut self, items: &[Item], pointer: Pointer, dt: f32) -> bool {
        let mut moving = false;
        for item in items {
            if let Item::Glass {
                id,
                body,
                radius,
                material,
            } = item
                && *material != Material::Card
            {
                let r = radius.unwrap_or(body[2].min(body[3]) / 2.0);
                moving |= self
                    .buttons
                    .entry(*id)
                    .or_insert_with(resting)
                    .step(*body, r, pointer, dt);
            }
        }
        for item in items {
            if let Item::Badge { id, body, .. } = item {
                let over = pointer.at.is_some_and(|[x, y]| {
                    x >= body[0] && y >= body[1] && x < body[0] + body[2] && y < body[1] + body[3]
                });
                let speed = self.badges.entry(*id).or_insert((0.0, 1.0));
                let target = if over { BADGE_HOVER } else { 1.0 };
                speed.1 += (target - speed.1) * (dt * BADGE_ACCEL).min(1.0);
            }
        }
        moving |= self.step_parts(pointer, dt);
        moving |= self.step_tabs(pointer, dt);
        moving |= self.step_selects(pointer, dt);
        moving
    }

    /// The lenses of the glass of `items` as it is now, on a page of colour `surface`.
    /// The glass ids of `items`, in the order `lenses` gives their lenses.
    pub fn lens_ids(items: &[Item]) -> Vec<u32> {
        items
            .iter()
            .filter_map(|item| match item {
                Item::Glass { id, .. } | Item::Badge { id, .. } | Item::Lens { id, .. } => {
                    Some(*id)
                }
                _ => None,
            })
            .collect()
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
        items
            .iter()
            .filter_map(|item| match item {
                Item::Glass {
                    id,
                    body,
                    radius,
                    material,
                } => Some(self.lens(*id, *body, *radius, *material, surface)),
                Item::Badge { body, .. } => Some(self.badge_lens(*body, surface)),
                Item::Lens { lens, .. } => {
                    let mut lens = (**lens).clone();
                    lens.surface = surface;
                    Some(lens)
                }
                _ => None,
            })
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
            Material::Clear { tint } => {
                let mut lens = self
                    .buttons
                    .entry(id)
                    .or_insert_with(resting)
                    .lens(body, radius, surface);
                if let Some(r) = lens.refraction.as_mut() {
                    r.frost = tint.clamp(0.0, 1.0);
                }
                lens
            }
            Material::Tinted { fill, border } => {
                let mut lens = self
                    .buttons
                    .entry(id)
                    .or_insert_with(resting)
                    .lens(body, radius, surface);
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

    /// Draws what `items` lay in front of the glass into `layer`, as [`Ui::paint`] does the rest;
    /// false if there is nothing.
    pub fn paint_front(
        &mut self,
        items: &[Item],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) -> bool {
        let mut any = false;
        for item in items {
            if let Item::Front(front) = item {
                self.paint(front, scale, layer, width);
                any = true;
            }
        }
        any
    }

    /// Draws the text and icons of `items` into `layer` (premultiplied RGBA, `width` device pixels a
    /// row) at `scale`.
    pub fn paint(&mut self, items: &[Item], scale: f32, layer: &mut [[f32; 4]], width: usize) {
        for item in items {
            match item {
                Item::Scaled { items, centre, k } => {
                    // Drawn at `scale * k`, a point p lands where c + k (p - c) does at `scale`.
                    let k = k.max(0.1);
                    let [dx, dy] = [centre[0] / k - centre[0], centre[1] / k - centre[1]];
                    let moved: Vec<Item> = items
                        .iter()
                        .map(|item| {
                            let mut item = item.clone();
                            match &mut item {
                                Item::Text { x, baseline, .. } => {
                                    *x += dx;
                                    *baseline += dy;
                                }
                                Item::Icon { at, .. } => {
                                    at[0] += dx;
                                    at[1] += dy;
                                }
                                Item::Fill { rect, .. } => {
                                    rect[0] += dx;
                                    rect[1] += dy;
                                }
                                _ => {}
                            }
                            item
                        })
                        .collect();
                    self.paint(&moved, scale * k, layer, width);
                }
                Item::Text {
                    run,
                    x,
                    baseline,
                    colour,
                    alpha,
                } => self
                    .fonts
                    .paint(run, *x, *baseline, scale, *colour, *alpha, layer, width),
                Item::Badge {
                    body,
                    run,
                    fill,
                    ink,
                    offset,
                    ..
                } => paint_badge(
                    &mut self.fonts,
                    *body,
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
                    alpha,
                    filled,
                } => self.icons.paint(
                    *icon, at[0], at[1], *size, *colour, *alpha, *filled, scale, layer, width,
                ),
                Item::Fill {
                    rect,
                    radius,
                    colour,
                    alpha,
                } => fill(*rect, *radius, *colour, *alpha, scale, layer, width),
                Item::Clipped {
                    run,
                    x,
                    baseline,
                    colour,
                    clip,
                    radius,
                    alpha,
                } => clipped(
                    &mut self.fonts,
                    run,
                    *x,
                    *baseline,
                    *colour,
                    *clip,
                    *radius,
                    *alpha,
                    scale,
                    layer,
                    width,
                ),
                Item::Lens { .. } | Item::Front(_) => {}
                Item::Shadow {
                    rect,
                    radius,
                    amount,
                } => shadow(
                    *rect,
                    *radius,
                    &SURFACE_SHADOW,
                    *amount,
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
                    *body,
                    radius.unwrap_or(body[3].min(body[2]) / 2.0),
                    scale,
                    layer,
                    width,
                ),
                Item::Glass { .. } => {}
            }
        }
    }
}

/// The kit's badge: 64 by 22.
const BADGE: (f32, f32) = (64.0, 22.0);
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

impl Ui {
    fn open_of(&mut self, id: u32, open: Open) -> f32 {
        *self.opens.entry(id).or_insert(match open {
            Open::Always => 1.0,
            _ => 0.0,
        })
    }

    /// Opens and closes the items of Button Groups under the pointer, and runs the badges'
    /// words; true while any of it moves.
    fn step_parts(&mut self, pointer: Pointer, dt: f32) -> bool {
        let mut moving = false;
        let ease = 1.0 - (-dt * 14.0).exp();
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
            *now += (target - *now) * ease;
            if (*now - target).abs() < 0.002 {
                *now = target;
            } else {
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

/// A box of `colour` with corners of `radius`, smoothed at its edge, painted over `layer`.
fn fill(
    rect: [f32; 4],
    radius: f32,
    colour: Rgb,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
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
            let a = (0.5 - d).clamp(0.0, 1.0) * alpha;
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

/// The kit's card shadow (GlassCard's SHADOW, two soft layers of CSS box-shadow): drawn around
/// the card only, as an outer box-shadow is, since the card's own glass lies over the inside.
fn card_shadow(body: [f32; 4], radius: f32, scale: f32, layer: &mut [[f32; 4]], width: usize) {
    shadow(body, radius, &CARD_SHADOW, 1.0, scale, layer, width);
}

/// GlassCard's SHADOW: each layer's offset down, blur and alpha.
const CARD_SHADOW: [(f32, f32, f32); 2] = [(16.5, 36.0, 0.08), (26.4, 55.9, 0.08)];
/// A popup surface's shadow (`data-glass-card-shadow`).
const SURFACE_SHADOW: [(f32, f32, f32); 2] = [(20.0, 48.0, 0.105), (3.0, 10.0, 0.045)];

/// Soft layers of CSS box-shadow around a rounded box, `amount` of them, outside it only.
fn shadow(
    body: [f32; 4],
    radius: f32,
    layers: &[(f32, f32, f32)],
    amount: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let [x, y, w, h] = body;
    let height = layer.len() / width.max(1);
    let reach = layers
        .iter()
        .map(|(dy, blur, _)| 1.5 * blur + dy)
        .fold(0.0, f32::max);
    let x0 = ((x - reach) * scale).floor().max(0.0) as usize;
    let y0 = ((y - reach) * scale).floor().max(0.0) as usize;
    let x1 = (((x + w + reach) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((y + h + reach) * scale).ceil().max(0.0) as usize).min(height);
    let r = radius.min(w / 2.0).min(h / 2.0);
    // How much of a 1D span [a, b] a Gaussian of `sigma` at `t` covers.
    let span = |t: f32, a: f32, b: f32, sigma: f32| {
        let k = std::f32::consts::FRAC_1_SQRT_2 / sigma;
        0.5 * (erf((b - t) * k) - erf((a - t) * k))
    };
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    // Each layer's spans along a row and down a column, worked out once.
    let along: Vec<Vec<f32>> = layers
        .iter()
        .map(|&(_, blur, _)| {
            (x0..x1)
                .map(|px| span((px as f32 + 0.5) / scale, x, x + w, blur / 2.0))
                .collect()
        })
        .collect();
    let down: Vec<Vec<f32>> = layers
        .iter()
        .map(|&(dy, blur, alpha)| {
            (y0..y1)
                .map(|py| alpha * span((py as f32 + 0.5) / scale, y + dy, y + dy + h, blur / 2.0))
                .collect()
        })
        .collect();
    for py in y0..y1 {
        for px in x0..x1 {
            let (lx, ly) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
            let qx = (lx - (x + w / 2.0)).abs() - (w / 2.0 - r);
            let qy = (ly - (y + h / 2.0)).abs() - (h / 2.0 - r);
            let outside = if qx < -1.0 && qy < -1.0 {
                0.0
            } else {
                let d = (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
                (0.5 + d).clamp(0.0, 1.0)
            };
            if outside <= 0.0 {
                continue;
            }
            let mut a = 0.0;
            for (l, d) in down.iter().enumerate() {
                a += d[py - y0] * along[l][px - x0];
            }
            let a = (a * outside * amount).min(1.0);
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

/// Text drawn only inside a rounded box: painted aside, then laid over `layer` through the box.
#[allow(clippy::too_many_arguments)]
fn clipped(
    fonts: &mut Fonts,
    run: &Run,
    x: f32,
    baseline: f32,
    colour: Rgb,
    clip: [f32; 4],
    radius: f32,
    alpha: f32,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let height = layer.len() / width.max(1);
    let [cx, cy, cw, ch] = clip;
    let x0 = (cx * scale).floor().max(0.0) as usize;
    let y0 = (cy * scale).floor().max(0.0) as usize;
    let x1 = (((cx + cw) * scale).ceil().max(0.0) as usize).min(width);
    let y1 = (((cy + ch) * scale).ceil().max(0.0) as usize).min(height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut aside = vec![[0.0f32; 4]; w * h];
    let (ox, oy) = (x0 as f32 / scale, y0 as f32 / scale);
    fonts.paint(
        run,
        x - ox,
        baseline - oy,
        scale,
        colour,
        alpha,
        &mut aside,
        w,
    );
    let r = radius.min(cw / 2.0).min(ch / 2.0);
    for py in 0..h {
        for px in 0..w {
            let s = aside[py * w + px];
            if s[3] <= 0.0 {
                continue;
            }
            let (lx, ly) = (
                (px + x0) as f32 / scale + 0.5 / scale,
                (py + y0) as f32 / scale + 0.5 / scale,
            );
            let qx = (lx - (cx + cw / 2.0)).abs() - (cw / 2.0 - r);
            let qy = (ly - (cy + ch / 2.0)).abs() - (ch / 2.0 - r);
            let d = (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r) * scale;
            let m = (0.5 - d).clamp(0.0, 1.0);
            if m <= 0.0 {
                continue;
            }
            let p = &mut layer[(py + y0) * width + px + x0];
            for i in 0..4 {
                p[i] = s[i] * m + p[i] * (1.0 - s[3] * m);
            }
        }
    }
}

/// GlassTabs: the track's padding and the gap between options.
const TAB_PAD: f32 = 4.0;
const TAB_GAP: f32 = 4.0;
/// GlassLens: an option is designed 80 units tall, its optics scaled from the slider's 120; the
/// lens swells while it travels (width +12 %, height +35 %).
const TAB_UNITS: f32 = 80.0;
const TAB_OPTICS: f32 = TAB_UNITS * 1.35 / 120.0;
const TAB_TRAVEL_W: f32 = 0.12;
const TAB_TRAVEL_H: f32 = 0.35;

/// A size of GlassTabs: an option's height, room either side of its label, and text size.
fn tab_metrics(size: Size) -> (f32, f32, f32) {
    match size {
        Size::Small => (28.0, 12.0, 12.0),
        Size::Medium => (32.0, 14.0, 13.0),
        Size::Large | Size::ExtraLarge => (40.0, 16.0, 14.0),
    }
}

/// GlassLens: a press on another option is held this long (s) before glass appears under it (a
/// quicker click sends the lens travelling); let go there, the click that chooses comes within
/// GRACE (s) or the glass goes out again. A drag begins past DRAG_FROM px.
const TAB_HOLD: f32 = 0.1;
const TAB_GRACE: f32 = 0.08;
const TAB_DRAG_FROM: f32 = 4.0;
/// An option's label darkens under the pointer over this long (Tailwind's `transition-colors
/// duration-200`, CSS `ease`).
const TAB_HOVER: f32 = 0.2;
/// How long the selected highlight takes to fade when glass appears apart from it (s).
const TAB_FADE: f32 = 0.14;

/// GLOW, timed by GLOW_BRIEF: the light of the lens as it lands by itself.
mod brief {
    pub const AMOUNT: f32 = 3.55;
    pub const REACH: f32 = 1.65;
    pub const SPREAD: f32 = 3.0;
    pub const HOLD: f32 = 0.05;
    pub const RISE_SPEED: f32 = 90.0;
    pub const FADE_SPEED: f32 = 11.0;
    pub const SPREAD_SPEED: f32 = 10.0;
}

/// CSS `ease-out`: cubic-bezier(0, 0, 0.58, 1).
fn css_ease_out(t: f32) -> f32 {
    bezier_ease(0.0, 0.0, 0.58, 1.0, t)
}

/// CSS `ease`: cubic-bezier(0.25, 0.1, 0.25, 1).
fn css_ease(t: f32) -> f32 {
    bezier_ease(0.25, 0.1, 0.25, 1.0, t)
}

/// A CSS cubic-bezier timing function at `t`.
fn bezier_ease(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let bezier = |a: f32, b: f32, s: f32| {
        3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3)
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if bezier(x1, x2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier(y1, y2, (lo + hi) / 2.0)
}

/// A Tabs's choice and its lens (GlassLens): the options' places, the lens's centre and size on
/// springs, how open (clear) it is, how much of it has grown out of a press, and the press.
#[derive(Default)]
struct Tabs {
    selected: usize,
    rects: Vec<[f32; 4]>,
    x: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    press: Spring,
    /// Glass that appears apart from the selection grows out of the press (0 to 1).
    bud: Spring,
    active: bool,
    /// The press, where it began and on which option, whether it has moved, and where a drag
    /// has the lens.
    pressed: bool,
    down_on: Option<usize>,
    down_at: [f32; 2],
    moved: bool,
    drag: Option<f32>,
    /// Seconds a press on another option has been held, until glass appears under it.
    hold: Option<f32>,
    /// Glass that appeared under a press, apart from the selection; on its way out.
    apart: bool,
    leaving: bool,
    /// Seconds since a press let go of glass apart from the selection, waiting for its click.
    grace: Option<f32>,
    was_down: bool,
    was_traveling: bool,
    /// How far each label is into its hover colour (0 to 1, linear in time).
    hover: Vec<f32>,
    /// The landing light: how bright, how far spread, and how long it still holds.
    glow: Spring,
    spread: Spring,
    glow_hold: f32,
    glow_level: f32,
    /// Seconds into the selected highlight's fade as glass appears apart from it (back again as
    /// that glass leaves).
    fade: f32,
}

impl Tabs {
    /// The option's centre and size.
    fn target(&self) -> Option<[f32; 4]> {
        self.rects
            .get(self.selected)
            .map(|&[x, y, w, h]| [x + w / 2.0, y + h / 2.0, w, h])
    }

    fn place(&mut self, [x, y, w, h]: [f32; 4]) {
        self.x = Spring::at(x);
        self.y = Spring::at(y);
        self.w = Spring::at(w);
        self.h = Spring::at(h);
    }

    fn rest(&mut self) {
        if let Some(t) = self.target() {
            self.place(t);
        }
    }

    /// The lens shows, placed on the selection.
    fn start(&mut self) {
        if !self.active {
            self.rest();
            self.active = true;
        }
    }

    /// The flat highlight is back.
    fn stop(&mut self) {
        self.active = false;
        self.press = Spring::default();
        self.apart = false;
        self.leaving = false;
        self.bud = Spring::at(1.0);
        self.rest();
    }

    /// The option nearest `x` along the options, and a goal at `x` held between the first and
    /// last options' centres, as large as that option.
    fn near(&self, x: f32) -> Option<(usize, [f32; 4])> {
        let centres: Vec<f32> = self.rects.iter().map(|r| r[0] + r[2] / 2.0).collect();
        let (i, _) = centres
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))?;
        let r = self.rects[i];
        let lo = centres.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = centres.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        Some((i, [x.clamp(lo, hi), r[1] + r[3] / 2.0, r[2], r[3]]))
    }

    /// Whether the lens is still far from its goal: it stays clear until it is within 6 % of
    /// an option's width of it.
    fn traveling(&self) -> bool {
        let Some([x, y, w, _]) = self.target() else {
            return false;
        };
        self.active && self.drag.is_none() && (self.x.x - x).hypot(self.y.x - y) > w * 0.06
    }

    /// The lens is clear: pressed, travelling, or apart from the selection.
    fn open(&self) -> bool {
        self.pressed || self.traveling() || self.apart
    }

    /// The selected label is painted as the others are while the lens is out and clear.
    fn painted_unselected(&self) -> bool {
        self.active && self.open() && !self.leaving
    }

    /// The lens's body now: centre, half size (grown out of the press, swollen while clear).
    fn body(&self) -> [f32; 4] {
        let p = self.press.x.clamp(-0.12, 1.15);
        let s = self.bud.x.clamp(0.0, 1.15);
        [
            self.x.x,
            self.y.x,
            self.w.x / 2.0 * (1.0 + TAB_TRAVEL_W * p) * s,
            self.h.x / 2.0 * (1.0 + TAB_TRAVEL_H * p) * s,
        ]
    }

    /// Chooses option `i`: glass apart from the selection becomes its lens, and the lens
    /// slides there from where it is.
    fn choose(&mut self, i: usize) {
        if i == self.selected {
            self.apart = false;
            return;
        }
        if self.apart {
            self.apart = false;
            self.leaving = false;
            self.grace = None;
        }
        self.start();
        self.selected = i;
    }

    /// Glass grows out of a press held on another option, already clear.
    fn appear(&mut self) {
        self.hold = None;
        if !self.pressed || self.active {
            return;
        }
        let x = self.drag.unwrap_or(self.down_at[0]);
        let Some((_, goal)) = self.near(x) else {
            return;
        };
        self.place(goal);
        self.bud = Spring::at(0.0);
        self.press = Spring::at(1.0);
        self.apart = true;
        self.active = true;
        self.drag = Some(x);
        self.fade = 0.0;
    }

    /// The light of the lens as it lands (GLOW_BRIEF): it peaks at once and fades fast.
    fn land(&mut self) {
        if self.glow.x < 0.08 {
            self.spread = Spring::default();
        }
        self.glow_level = (self.glow.x.max(0.0) + 1.0).min(3.0);
        self.glow_hold = brief::HOLD;
    }

    fn step_glow(&mut self, dt: f32) -> bool {
        use agentwm_gfx::liquid::Motion;
        let lit = self.glow_hold > 0.0;
        self.glow_hold = (self.glow_hold - dt).max(0.0);
        let a = self.glow.step(
            if lit { self.glow_level } else { 0.0 },
            Motion {
                omega: if lit {
                    brief::RISE_SPEED
                } else {
                    brief::FADE_SPEED
                },
                zeta: 1.0,
            },
            dt,
        );
        let b = self.spread.step(
            if lit || self.glow.x > 0.004 { 1.0 } else { 0.0 },
            Motion {
                omega: brief::SPREAD_SPEED,
                zeta: 1.0,
            },
            dt,
        );
        lit || a || (b && self.glow.x > 0.004)
    }

    /// The lens as GlassLens builds it: the flat highlight's colour and frost at rest, clear,
    /// swollen and bending the options it passes as it opens. `height`: the track's, which the
    /// landing light is measured on.
    fn lens(&self, highlight: Rgb, height: f32) -> Lens {
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let pc = self.press.x.clamp(0.0, 1.0);
        let frost = 1.0 - pc;
        let s = self.bud.x.clamp(0.0, 1.15);
        let [cx, cy, hx, hy] = self.body();
        let tall = self.h.x.max(self.target().map_or(0.0, |t| t[3]));
        let mut lens = Lens::button(cx - hx, cy - hy, 2.0 * hx, 2.0 * hy, None, [1.0; 3]);
        lens.unit = self.h.x / TAB_UNITS * s;
        lens.hx = hx;
        lens.hy = hy;
        lens.radius = 999.0;
        lens.bevel = lerp(TAB_UNITS * 0.42, 62.0 * TAB_OPTICS, pc);
        lens.band = None;
        lens.shadow = 0.12 * lerp(0.55, 1.0, pc);
        lens.shadow_softness = 34.0 * TAB_OPTICS * lerp(0.6, 1.0, pc);
        lens.shadow_offset = 22.0 * TAB_OPTICS * lerp(0.5, 1.0, pc);
        lens.strength = pc;
        lens.color = highlight;
        lens.kind = agentwm_gfx::liquid::Kind::Tinted;
        lens.edge_clear = 0.0;
        lens.over = true;
        lens.cursor_light = true;
        lens.reflection = Some(tall);
        if let Some(r) = lens.refraction.as_mut() {
            r.refract = lerp(6.0, 37.0, pc) * TAB_OPTICS * lerp(0.06, 1.0, pc);
            r.magnify = 0.12 * pc;
            r.dispersion = 0.12 * pc;
            r.blur_center = lerp(0.35, 4.0, frost);
            r.blur_edge = lerp(2.2, 4.0, frost);
            r.frost = frost;
        }
        if self.glow.x > 0.004 {
            let spread = self.spread.x.clamp(0.0, 1.0);
            lens.glow = Some([
                0.0,
                0.0,
                height * (brief::REACH + brief::SPREAD * spread),
                self.glow.x.max(0.0) * brief::AMOUNT,
            ]);
        }
        lens
    }
}

impl Ui {
    /// The choice of Tabs `id`, once it has been laid out.
    pub fn selected(&self, id: u32) -> Option<usize> {
        self.tabs.get(&id).map(|t| t.selected)
    }

    #[allow(clippy::too_many_arguments)]
    fn place_tabs(
        &mut self,
        id: u32,
        options: &[String],
        size: Size,
        selected: usize,
        at: [f32; 2],
        whole: [f32; 2],
        dark: f32,
        out: &mut Vec<Item>,
    ) {
        let (h, room, font) = tab_metrics(size);
        let style = Style::new(font, 600);
        let runs: Vec<Run> = options
            .iter()
            .map(|o| self.fonts.shape(o, &style))
            .collect();
        let mut x = at[0] + TAB_PAD;
        let rects: Vec<[f32; 4]> = runs
            .iter()
            .map(|r| {
                let rect = [x, at[1] + TAB_PAD, r.width + 2.0 * room, h];
                x += rect[2] + TAB_GAP;
                rect
            })
            .collect();
        let state = self.tabs.entry(id).or_insert_with(|| Tabs {
            selected: selected.min(options.len().saturating_sub(1)),
            bud: Spring::at(1.0),
            ..Tabs::default()
        });
        state.rects = rects.clone();
        state.hover.resize(options.len(), 0.0);
        if !state.active {
            state.rest();
        }
        let mix = |a: Rgb, b: Rgb| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * dark);
        let grey = |v: f32| [v / 255.0; 3];
        // The kit's colours on a light page and a dark one.
        let chosen = mix(grey(23.0), [1.0; 3]);
        let other = mix(grey(115.0), grey(163.0));
        let highlight = mix([1.0; 3], grey(64.0));
        out.push(Item::Fill {
            rect: [at[0], at[1], whole[0], whole[1]],
            radius: whole[1] / 2.0,
            colour: mix([0.0; 3], [1.0; 3]),
            alpha: 0.05 + 0.03 * dark,
        });
        let sel = state.selected;
        // The flat highlight hides while the lens is out: the lens at rest looks just like it.
        if !state.active {
            out.push(Item::Fill {
                rect: rects[sel],
                radius: h / 2.0,
                colour: highlight,
                alpha: 1.0,
            });
        } else if (state.apart || state.leaving) && state.fade < TAB_FADE {
            // Glass grew out of a press apart from it: the highlight fades out (CSS `ease-out`), and
            // back in as that glass leaves.
            out.push(Item::Fill {
                rect: rects[sel],
                radius: h / 2.0,
                colour: highlight,
                alpha: 1.0 - css_ease_out(state.fade / TAB_FADE),
            });
        }
        let unselected = state.painted_unselected();
        let lens = state.active.then(|| {
            (
                state.body(),
                state.press.x.clamp(0.0, 1.0),
                state.lens(highlight, whole[1]),
            )
        });
        let hover = state.hover.clone();
        let mut front = Vec::new();
        for (i, (run, rect)) in runs.into_iter().zip(&rects).enumerate() {
            let baseline = rect[1] + (h - run.height()) / 2.0 + run.ascent;
            let x = rect[0] + room;
            let colour = if i == sel && !unselected {
                chosen
            } else {
                let k = css_ease(hover.get(i).copied().unwrap_or(0.0));
                [0, 1, 2].map(|c| other[c] + (chosen[c] - other[c]) * k)
            };
            out.push(Item::Text {
                run: run.clone(),
                x,
                baseline,
                colour,
                alpha: 1.0,
            });
            // Beneath the lens every label reads in the selected colour, bent by it; on the
            // lens's frost the selected colour lies on top, as much as it is frosted.
            if let Some(([cx, cy, hx, hy], pc, _)) = &lens {
                let clip = [cx - hx, cy - hy, 2.0 * hx, 2.0 * hy];
                out.push(Item::Clipped {
                    run: run.clone(),
                    x,
                    baseline,
                    colour: chosen,
                    clip,
                    radius: *hy,
                    alpha: 1.0,
                });
                front.push(Item::Clipped {
                    run,
                    x,
                    baseline,
                    colour: chosen,
                    clip,
                    radius: *hy,
                    alpha: 1.0 - pc,
                });
            }
        }
        if let Some((_, _, lens)) = lens {
            out.push(Item::Lens {
                id,
                lens: Box::new(lens),
            });
            out.push(Item::Front(front));
        }
    }

    /// GlassLens under the pointer: hovered labels darken; a click on another option slides
    /// the lens there; a press opens the lens where it lands (in place on the selection, as
    /// glass growing out of the press when held on another option); a drag carries it and
    /// chooses where it is let go. True while any moves.
    fn step_tabs(&mut self, pointer: Pointer, dt: f32) -> bool {
        use agentwm_gfx::liquid::tokens::springs;
        let mut moving = false;
        for state in self.tabs.values_mut() {
            let on = |r: &[f32; 4]| {
                pointer.at.is_some_and(|[x, y]| {
                    x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]
                })
            };
            let under = state.rects.iter().position(on);
            for (i, k) in state.hover.iter_mut().enumerate() {
                let goal = if under == Some(i) && i != state.selected {
                    1.0
                } else {
                    0.0
                };
                let before = *k;
                *k = if goal > *k {
                    (*k + dt / TAB_HOVER).min(1.0)
                } else {
                    (*k - dt / TAB_HOVER).max(0.0)
                };
                moving |= *k != before;
            }
            if pointer.down && !state.was_down {
                if let Some(i) = under {
                    state.grace = None;
                    // A new press ends glass on its way out.
                    if state.leaving {
                        state.stop();
                    }
                    state.pressed = true;
                    state.down_on = Some(i);
                    state.down_at = pointer.at.unwrap_or_default();
                    state.moved = false;
                    if !state.active && i != state.selected {
                        state.hold = Some(0.0);
                    } else {
                        state.start();
                    }
                }
            } else if pointer.down && state.pressed {
                if let Some(t) = state.hold.as_mut() {
                    *t += dt;
                    if *t >= TAB_HOLD {
                        state.appear();
                    }
                }
                if let Some([x, _]) = pointer.at {
                    if !state.moved && (x - state.down_at[0]).abs() >= TAB_DRAG_FROM {
                        state.moved = true;
                        state.drag = Some(x);
                        if state.hold.is_some() {
                            state.appear();
                        }
                    }
                    if state.moved {
                        state.drag = Some(x);
                    }
                }
            } else if !pointer.down && state.pressed {
                state.pressed = false;
                state.hold = None;
                let dragged = state.moved && state.drag.is_some();
                if dragged {
                    if let Some((near, _)) = state.drag.and_then(|x| state.near(x)) {
                        state.choose(near);
                    }
                } else if let Some(i) = state.down_on.filter(|i| under == Some(*i)) {
                    // The click: the option it began and ended on.
                    state.choose(i);
                }
                if state.apart {
                    state.grace = Some(0.0);
                }
                state.drag = None;
                state.down_on = None;
            }
            state.was_down = pointer.down;
            if let Some(t) = state.grace.as_mut() {
                *t += dt;
                if *t >= TAB_GRACE {
                    state.grace = None;
                    if state.apart && !state.pressed {
                        state.leaving = true;
                    }
                }
            }
            if !state.active {
                continue;
            }
            let Some(target) = state.target() else {
                continue;
            };
            let dragging = state.drag.is_some();
            let goal = if let Some((_, g)) = state.drag.and_then(|x| state.near(x)) {
                g
            } else if state.apart {
                [state.x.x, state.y.x, state.w.x, state.h.x]
            } else {
                target
            };
            let spring = if dragging {
                springs::DRAG
            } else {
                springs::SLIDE
            };
            let a = state.x.step(goal[0], spring, dt);
            let b = state.y.step(goal[1], spring, dt);
            let c = state.w.step(goal[2], spring, dt);
            let d = state.h.step(goal[3], spring, dt);
            let traveling = state.traveling();
            if state.was_traveling && !traveling && !state.pressed && !state.apart && !state.leaving
            {
                state.land();
            }
            state.was_traveling = traveling;
            let open = state.open();
            let e = state
                .press
                .step(if open { 1.0 } else { 0.0 }, springs::PRESS, dt);
            let g = state
                .bud
                .step(if state.leaving { 0.0 } else { 1.0 }, springs::PRESS, dt);
            let lit = state.step_glow(dt);
            if state.apart || state.leaving {
                state.fade = if state.leaving {
                    (state.fade - dt).max(0.0)
                } else {
                    (state.fade + dt).min(TAB_FADE)
                };
            }
            if state.leaving && state.bud.x < 0.02 {
                state.stop();
                moving = true;
                continue;
            }
            let still = !(a || b || c || d || e || g);
            if still && !state.pressed && !state.apart && !lit {
                state.stop();
            }
            moving |= !still || lit || state.pressed || state.apart;
        }
        moving
    }
}

/// GlassSelect's layout: the label's line, the gap under it, the control's height and its room
/// either side, the gap to the list, the list's padding, an option's height and its room, and
/// the list's corners.
const SELECT_LABEL: f32 = 20.0;
const SELECT_GAP: f32 = 8.0;
const SELECT_HEIGHT: f32 = 48.0;
const SELECT_LEFT: f32 = 21.0;
const SELECT_RIGHT: f32 = 17.0;
const SELECT_OFFSET: f32 = 12.0;
const SELECT_PAD: f32 = 6.0;
const OPTION_HEIGHT: f32 = 40.0;
const OPTION_ROOM: f32 = 14.0;
const PANEL_RADIUS: f32 = 24.0;
/// A Dropdown Menu: the gap between its trigger's label and chevron, and between an action's
/// icon and label.
const MENU_GAP: f32 = 8.0;
const MENU_ICON_GAP: f32 = 10.0;

/// The gooey popup (the kit's GOOEY): how heavy the two halves are, the opening and closing
/// springs, when the surface lets go of its control, how fast the neck snaps, its softness and
/// pull, the jolts, how far the control sags while held, and the options' arrival.
mod gooey {
    pub const WEIGHT: f32 = 6.0;
    pub const OPEN_SPEED: f32 = 11.0;
    pub const OPEN_DAMPING: f32 = 1.0;
    pub const CLOSE_SPEED: f32 = 26.0;
    pub const DETACH_AT: f32 = 0.1;
    pub const SNAP_SPEED: f32 = 5.6;
    pub const NECK_SOFTNESS: f32 = 50.0;
    pub const NECK_PULL: f32 = 11.0;
    pub const KICK: f32 = 6.0;
    pub const RECOIL_SPEED: f32 = 4.0;
    pub const RECOIL_DAMPING: f32 = 1.0;
    pub const TRIGGER_SAG: f32 = 6.0;
    pub const ITEMS_AT: f32 = 0.85;
    pub const ITEMS_GAP: f32 = 0.06;
    pub const ITEMS_FADE: f32 = 0.22;
    pub const SMALL_NECK_SOFTNESS: f32 = 14.0;
    /// The bridge forms fast (ATTACH); once the thread has broken what is left lets go (LET_GO).
    pub const ATTACH: f32 = 28.0;
    pub const LET_GO: f32 = 16.0;
    /// How far through the opening the near edge has crossed the gap and the list shows; how
    /// long the list takes to go ahead of the glass when it closes (seconds).
    pub const NEAR_EDGE: f32 = 0.3;
    pub const LIST_OUT: f32 = 0.07;
}

/// One frame of an opening, kept so closing can play it backwards.
#[derive(Clone, Copy)]
struct Played {
    t: f32,
    open: f32,
    bridge: f32,
    recoil: f32,
    reveal: f32,
    snapped: bool,
}

/// A popup's state (a Select's or a Dropdown Menu's): its choice, whether it is open, the popup's springs and the opening as it
/// played, where its control and list lie, and the option under the pointer.
#[derive(Default)]
struct Popup {
    chosen: Option<usize>,
    goal: bool,
    open: Spring,
    bridge: Spring,
    recoil: Spring,
    pushed: bool,
    snapped: bool,
    joined: bool,
    was_joined: bool,
    reveal: f32,
    out: f32,
    played: Vec<Played>,
    played_t: f32,
    rewind: Option<f32>,
    control: [f32; 4],
    panel: [f32; 4],
    options: usize,
    /// Each child of the list, where it lies; a separator is not to be chosen.
    rows: Vec<[f32; 4]>,
    disabled: Vec<bool>,
    /// A menu opens with nothing highlighted; a Select with its first option.
    menu: bool,
    hover: Option<usize>,
    down_on: Option<Target>,
    was_down: bool,
    /// Shut, the control is a button (GlassPopup's `stepSwell`): it swells under the pointer,
    /// grows and lights up when pressed, and is pulled after a held pointer.
    button: Button,
    /// The light of the press that opens the surface grows with it until it covers it.
    glow_wide: bool,
    /// The light is a choice made in the list: wide and soft around it, gone as the surface
    /// starts back in.
    glow_list: bool,
    /// Seconds left of the swell that greets the surface back in (SETTLE).
    settle: f32,
    was_shut: bool,
}

/// GlassPopup: SETTLE, and GLOW's `cover` and `halo`.
const SETTLE: f32 = 0.16;
const GLOW_COVER: f32 = 0.9;
const GLOW_HALO: f32 = 0.35;
/// GLOW's `select`, `selectReach`, `selectSpread` and `selectLeave`.
const GLOW_SELECT: f32 = 0.45;
const GLOW_SELECT_REACH: f32 = 1.6;
const GLOW_SELECT_SPREAD: f32 = 1.2;
const GLOW_SELECT_LEAVE: f32 = 0.5;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Control,
    Option(usize),
    Elsewhere,
}

/// The popup's shape this frame: the control's body (centre, half size) and the surface as a
/// blob melted into it (centre from the body's, half size, radius, softness, neck width), and how
/// far the surface sticks out (0 to 1).
struct Shape {
    body: [f32; 4],
    blob: [f32; 6],
    neck: f32,
    out: f32,
    joined: bool,
    /// How small the control is (1: an icon or a short word).
    small: f32,
    /// How much the control's content is squashed along each axis by the hold and the jolt
    /// (GlassPopup's `sway`); text is drawn at the mean of the two.
    sway: [f32; 2],
}

fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Popup {
    /// A popup at rest, shut, its control a button at rest.
    fn shut() -> Popup {
        Popup {
            button: Button::new(),
            was_shut: true,
            ..Popup::default()
        }
    }

    /// GlassPopup's `measure` for a surface that stretches out below its control.
    fn shape(&self) -> Shape {
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let [_, _, aw, ah] = self.control;
        let [cx, cy, cw, ch] = self.panel;
        let b = self.bridge.x.clamp(0.0, 1.1);
        let rc = (self.recoil.x * 128.0).round() / 128.0;
        let hold = b * smoothstep(0.0, 0.6, self.open.x.clamp(0.0, 1.0));
        // The control as the pointer has it (swollen, pressed, pulled), sagging while the surface
        // holds on to it and taking the jolt.
        let [bx, by, bhx, bhy] = self.button.shape(self.control);
        let body = [
            bx,
            by + gooey::TRIGGER_SAG * hold,
            bhx - 1.5 * hold + 3.2 * rc,
            bhy + hold - 2.0 * rc,
        ];
        let y = self.open.x.clamp(-0.04, 1.08);
        let t = y.clamp(0.0, 1.0);
        let edge = by + ah / 2.0;
        let near = lerp(
            edge - 6.0,
            cy - gooey::NECK_PULL * b,
            smoothstep(0.0, gooey::NEAR_EDGE, t),
        );
        let far = lerp(edge - 1.0, cy + ch, y);
        let hx = lerp(aw * 0.3, cw / 2.0, y) * (1.0 - 0.012 * rc);
        let hy = ((far - near).abs() / 2.0).max(0.5);
        let small = 1.0 - smoothstep(2.0, 2.4, aw / ah);
        let k = (lerp(gooey::NECK_SOFTNESS, gooey::SMALL_NECK_SOFTNESS, small)
            * b
            * smoothstep(0.0, 90.0, far - edge))
        .max(0.05);
        let joined = k > 2.0 * (near - (body[1] + body[3])).max(0.0);
        Shape {
            body,
            blob: [
                lerp(body[0], cx + cw / 2.0, t) - body[0],
                (near + far) / 2.0 - body[1],
                hx,
                hy,
                lerp(PANEL_RADIUS, PANEL_RADIUS * 1.8, b).min(hx).min(hy),
                k,
            ],
            neck: (aw * lerp(0.2, 0.6, b.clamp(0.0, 1.0)))
                .max(small * ah * lerp(0.6, 1.2, b.clamp(0.0, 1.0))),
            out: smoothstep(0.0, 48.0, far - edge),
            joined,
            small,
            sway: [
                1.0 + (3.2 * rc - 1.5 * hold) / (aw / 2.0),
                1.0 + (hold - 2.0 * rc) / (ah / 2.0),
            ],
        }
    }

    /// The popup's springs `dt` on, toward open or shut; true while anything moves. Closing
    /// plays the opening backwards, as the kit does.
    fn step(&mut self, dt: f32) -> bool {
        use agentwm_gfx::liquid::Motion;
        let goal = self.goal;
        if !goal && self.rewind.is_none() && self.played.len() > 1 && self.open.x > 0.004 {
            let shown = self.options as f32 * gooey::ITEMS_GAP + gooey::ITEMS_FADE;
            let mut i = self.played.len() - 1;
            let rested = |f: &Played| f.open >= 0.995 && f.bridge <= 0.02 && f.reveal >= shown;
            while i > 0 && rested(&self.played[i]) {
                i -= 1;
            }
            self.rewind = Some(self.played[(i + 1).min(self.played.len() - 1)].t);
        }
        if goal && let Some(at) = self.rewind.take() {
            // Opened again on the way back: the opening carries on from this frame.
            self.played.retain(|f| f.t <= at);
            self.played_t = at;
            self.open.v = 0.0;
            self.bridge.v = 0.0;
            self.recoil.v = 0.0;
            self.pushed = self.open.x > 0.02;
        }
        if let Some(rewind) = self.rewind.as_mut() {
            *rewind -= dt * gooey::CLOSE_SPEED / gooey::OPEN_SPEED;
            self.out = (self.out - dt / gooey::LIST_OUT).max(0.0);
            if *rewind <= 0.0 {
                self.rewind = None;
                self.played.clear();
                self.open = Spring::default();
                self.bridge = Spring::default();
                self.recoil = Spring::default();
                self.pushed = false;
                self.snapped = false;
                self.was_joined = false;
                self.reveal = 0.0;
                self.out = 0.0;
                return false;
            }
            let at = *rewind;
            let mut j = self.played.len() - 2;
            while j > 0 && self.played[j].t > at {
                j -= 1;
            }
            let (f0, f1) = (self.played[j], self.played[j + 1]);
            let u = ((at - f0.t) / (f1.t - f0.t).max(1e-4)).clamp(0.0, 1.0);
            let lerp = |a: f32, b: f32| a + (b - a) * u;
            self.open = Spring::at(lerp(f0.open, f1.open));
            self.bridge = Spring::at(lerp(f0.bridge, f1.bridge));
            self.recoil = Spring::at(lerp(f0.recoil, f1.recoil));
            // The options go back with the opening too: opened again on the way, only those that
            // had arrived by then are there.
            self.reveal = lerp(f0.reveal, f1.reveal);
            self.snapped = f0.snapped;
            self.was_joined = self.joined;
            return true;
        }
        let kick = gooey::KICK / gooey::WEIGHT;
        let m1 = self.open.step(
            if goal { 1.0 } else { 0.0 },
            if goal {
                Motion {
                    omega: gooey::OPEN_SPEED,
                    zeta: gooey::OPEN_DAMPING,
                }
            } else {
                Motion {
                    omega: gooey::CLOSE_SPEED,
                    zeta: 0.7,
                }
            },
            dt,
        );
        // The surface is on the page only while it shows: shut, there is nothing to hold on to.
        let live = self.showing();
        let attached = live && (!goal || self.open.x < gooey::DETACH_AT);
        let omega = if attached || !goal {
            gooey::ATTACH
        } else if self.snapped {
            gooey::LET_GO
        } else {
            gooey::SNAP_SPEED
        };
        let m2 = self.bridge.step(
            if attached { 1.0 } else { 0.0 },
            Motion { omega, zeta: 1.0 },
            dt,
        );
        if goal && !self.pushed && self.open.x > 0.02 {
            self.pushed = true;
            self.recoil.v += kick * 0.5;
        }
        if !goal {
            self.pushed = false;
            self.snapped = false;
        }
        self.joined = self.shape().joined;
        if self.was_joined && !self.joined && goal && !self.snapped {
            self.snapped = true;
            self.recoil.v += kick;
        }
        if !self.was_joined && self.joined && !goal {
            self.recoil.v += kick * 0.5;
        }
        self.was_joined = self.joined;
        let mut m3 = self.recoil.step(
            0.0,
            Motion {
                omega: gooey::RECOIL_SPEED / gooey::WEIGHT.sqrt(),
                zeta: gooey::RECOIL_DAMPING.min(0.999),
            },
            dt,
        );
        if m3 && self.recoil.x.abs() < 0.006 && self.recoil.v.abs() < 0.02 {
            self.recoil = Spring::default();
            m3 = false;
        }
        let shown = self.options as f32 * gooey::ITEMS_GAP + gooey::ITEMS_FADE;
        let m4 = if goal {
            self.out = 1.0;
            if self.open.x > gooey::ITEMS_AT {
                self.reveal = (self.reveal + dt).min(99.0);
            }
            self.reveal < shown
        } else {
            self.out = (self.out - dt / gooey::LIST_OUT).max(0.0);
            if self.out == 0.0 {
                self.reveal = 0.0;
            }
            self.out > 0.0
        };
        let moving = m1 || m2 || m3 || m4;
        if goal && moving && self.played.len() < 1500 {
            self.played_t += dt;
            self.played.push(Played {
                t: self.played_t,
                open: self.open.x,
                bridge: self.bridge.x,
                recoil: self.recoil.x,
                reveal: self.reveal,
                snapped: self.snapped,
            });
        }
        moving
    }

    /// Whether the popup shows at all.
    fn showing(&self) -> bool {
        self.goal || self.open.x > 0.004 || self.rewind.is_some()
    }

    /// The control's glass (GlassButton's, as the pointer has it) with the surface melted into it
    /// (Card's glass), lit by a press: GlassPopup's `lensFor` for a stretching surface.
    fn lenses(&self, surface: Rgb) -> Vec<Lens> {
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let s = self.shape();
        // Once the neck has let go and the surface is turning into the card, the two are apart:
        // the surface is Card's glass of its own, with no light of its own (GlassPopup draws it on
        // a canvas of its own then, `card` 1).
        let card = (1.0 - smoothstep(0.0, 0.35, self.bridge.x.clamp(0.0, 1.0)))
            * smoothstep(0.35, 0.8, self.open.x.clamp(0.0, 1.0));
        let parted = self.showing() && card > 0.0 && !s.joined;
        let [cx, cy, hx, hy] = s.body;
        let t = self.open.x.clamp(0.0, 1.0);
        let mut lens = self.button.lens(self.control, None, surface);
        // The popup's control keeps its bevel and bend when pressed; its shadow comes with the
        // surface.
        lens.bevel = 120.0 * 0.42;
        if let Some(r) = lens.refraction.as_mut() {
            r.refract = 44.0;
            r.frost = 0.6;
        }
        lens.shadow = 0.12 * lerp(0.55, 1.0, t);
        lens.shadow_softness = 34.0 * lerp(0.6, 1.0, t);
        lens.shadow_offset = 22.0 * lerp(0.5, 1.0, t);
        lens.border = Some([0.0; 3]);
        lens.border_alpha = 0.1;
        lens.border_width = 1.0;
        lens.radius = 999.0;
        // The canvas: the control with room for its swell, and the list too while it shows.
        let showing = self.showing();
        let (mut left, top) = (cx - hx - 28.0, cy - hy - 28.0);
        let (mut right, mut bottom) = (cx + hx + 28.0, cy + hy + 56.0);
        if showing {
            let [px, py, pw, ph] = self.panel;
            left = left.min(px - 28.0);
            right = right.max(px + pw + 28.0);
            bottom = bottom.max(py + ph + 56.0);
        }
        lens.left = left;
        lens.top = top;
        lens.width = right - left;
        lens.height = bottom - top;
        lens.cx = cx - left;
        lens.cy = cy - top;
        lens.hx = hx;
        lens.hy = hy;
        if showing && !parted {
            lens.blob = Some(s.blob);
            lens.blob_neck = Some([0.0, s.neck]);
            lens.blob_fade = Some([s.small, 0.5]);
            lens.blob_material = Some(agentwm_gfx::liquid::BlobMaterial {
                frost: 0.6,
                blur: 10.25,
                bend_curve: 12.0,
                bend_depth: 0.7,
                border_width: 0.3,
                border_alpha: 0.08,
                border_shade: 0.0,
                color: [1.0; 3],
                saturation: 1.5,
            });
        }
        // The light: around where the press landed, a little wider as it fades. The press that
        // opens the surface moves its light to the surface's middle and widens it with the
        // surface until it covers it whole, spilling a little past its edge while they are one.
        let mut apart = None;
        if parted {
            apart = Some(self.surface_lens(s.body, s.blob, surface));
        }
        if let Some([gx, gy, reach, amount, spread]) = self.button.flash(self.control) {
            let sway = cy - (self.control[1] + self.control[3] / 2.0);
            let (reach, amount) = if self.glow_list {
                (
                    self.control[3]
                        * self.button.grown()
                        * (GLOW_SELECT_REACH + GLOW_SELECT_SPREAD * spread),
                    amount * smoothstep(GLOW_SELECT_LEAVE, 1.0, t),
                )
            } else {
                (reach, amount)
            };
            let b = s.blob;
            let wide = if self.glow_wide && showing {
                smoothstep(0.0, 1.0, t)
            } else {
                0.0
            };
            let glow = [
                lerp(gx, b[0], wide),
                lerp(gy - sway, b[1], wide),
                lerp(reach, reach.max(2.0 * GLOW_COVER * b[2].hypot(b[3])), wide),
                amount,
            ];
            let on_surface = self.glow_wide || self.glow_list;
            match apart.as_mut() {
                // Apart, the surface carries a light that is its own; the control keeps the rest.
                Some(card) if on_surface => {
                    card.glow = Some([glow[0] - b[0], glow[1] - b[1], glow[2], glow[3]]);
                }
                _ => {
                    lens.glow = Some(glow);
                    lens.glow_blob = Some(if on_surface { 1.0 } else { 0.0 });
                    if showing && self.glow_wide && !parted {
                        lens.glow_halo = Some(s.out * GLOW_HALO);
                    }
                }
            }
        }
        let mut out = vec![lens];
        out.extend(apart);
        out
    }

    /// The surface apart from its control: GlassPopup's `lensFor` with `card` 1, Card's glass at
    /// the blob's place (`blob` from the control's `body` centre) and with no light or shading of
    /// its own, a hairline at its edge.
    fn surface_lens(&self, body: [f32; 4], blob: [f32; 6], surface: Rgb) -> Lens {
        let [bx, by, hx, hy, r, _] = blob;
        let (cx, cy) = (body[0] + bx, body[1] + by);
        let mut lens = Lens::button(
            cx - hx,
            cy - hy,
            2.0 * hx,
            2.0 * hy,
            Some(r.min(hx).min(hy)),
            surface,
        );
        lens.kind = agentwm_gfx::liquid::Kind::Surface;
        lens.unit = self.control[3] * self.button.grown() / 120.0;
        lens.bevel = 120.0 * 0.42;
        lens.band = None;
        lens.strength = 0.0;
        lens.shadow = 0.0;
        lens.color = [1.0; 3];
        lens.border = Some([0.0; 3]);
        lens.border_alpha = 0.08;
        lens.border_width = 0.3;
        lens.edge_clear = 0.2;
        lens.cursor_light = false;
        lens.reflection = None;
        lens.tune.bend_curve = 12.0;
        lens.tune.bend_depth = 0.7;
        lens.tune.saturation = 1.5;
        lens.tune.frost_edge = 1.15;
        lens.tune.fresnel = 0.0;
        if let Some(rf) = lens.refraction.as_mut() {
            rf.refract = 44.0;
            rf.dispersion = 0.0;
            rf.blur_center = 0.35;
            rf.blur_edge = 2.2;
            rf.frost = 0.6;
            rf.blur = 10.25;
            rf.blur_mix = 0.89;
        }
        lens
    }
}

impl Ui {
    /// The choice of Select `id`, if one was made.
    pub fn chosen(&self, id: u32) -> Option<usize> {
        self.selects.get(&id).and_then(|s| s.chosen)
    }

    #[allow(clippy::too_many_arguments)]
    fn place_select(
        &mut self,
        id: u32,
        label: &str,
        placeholder: &str,
        options: &[(String, bool)],
        width: f32,
        at: [f32; 2],
        dark: f32,
        out: &mut Vec<Item>,
    ) {
        let mix = |a: Rgb, b: Rgb| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * dark);
        let ink = mix([23.0 / 255.0; 3], [1.0; 3]);
        let shape = |fonts: &mut Fonts, text: &str, size: f32, weight: u16| {
            fonts.shape(text, &Style::new(size, weight))
        };
        let line = |run: Run, x: f32, top: f32, height: f32, colour: Rgb, alpha: f32| Item::Text {
            baseline: top + (height - run.height()) / 2.0 + run.ascent,
            run,
            x,
            colour,
            alpha,
        };
        out.push(line(
            shape(&mut self.fonts, label, 14.0, 500),
            at[0],
            at[1],
            SELECT_LABEL,
            ink,
            1.0,
        ));
        let control = [
            at[0],
            at[1] + SELECT_LABEL + SELECT_GAP,
            width,
            SELECT_HEIGHT,
        ];
        let panel_h = 2.0 * SELECT_PAD + OPTION_HEIGHT * options.len() as f32;
        let panel = [
            control[0],
            control[1] + control[3] + SELECT_OFFSET,
            width,
            panel_h,
        ];
        let state = self.selects.entry(id).or_insert_with(Popup::shut);
        state.control = control;
        state.panel = panel;
        state.options = options.len();
        state.disabled = options.iter().map(|o| o.1).collect();
        state.rows = (0..options.len())
            .map(|i| {
                [
                    panel[0] + SELECT_PAD,
                    panel[1] + SELECT_PAD + OPTION_HEIGHT * i as f32,
                    width - 2.0 * SELECT_PAD,
                    OPTION_HEIGHT,
                ]
            })
            .collect();
        let (chosen, showing, reveal, list_out, hover) = (
            state.chosen,
            state.showing(),
            state.reveal,
            state.out,
            state.hover,
        );
        let shape_now = state.shape();
        let lenses = state.lenses([1.0; 3]);
        let grown = state.button.grown();
        // What lies on the glass takes its colour from how dark that glass turned out.
        let dark = self.darks.get(&id).copied().unwrap_or(dark);
        let mix = |a: Rgb, b: Rgb| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * dark);
        let ink = mix([23.0 / 255.0; 3], [1.0; 3]);
        // The control: the choice, or the placeholder, and the chevron, carried with the glass.
        let value = chosen.and_then(|i| options.get(i)).map(|o| o.0.as_str());
        let text = value.unwrap_or(placeholder);
        let mid = control[1] + SELECT_HEIGHT / 2.0;
        let [cx, cy, _, _] = shape_now.body;
        let (dx, dy) = (cx - (control[0] + width / 2.0), cy - mid);
        let on_glass = vec![
            line(
                shape(&mut self.fonts, text, 15.0, 500),
                control[0] + SELECT_LEFT + dx,
                control[1] + dy,
                SELECT_HEIGHT,
                ink,
                1.0,
            ),
            Item::Icon {
                icon: Icon::ChevronDown,
                at: [
                    control[0] + width - SELECT_RIGHT - 16.0 + dx,
                    mid - 8.0 + dy,
                ],
                size: 16.0,
                // (The chevron at 60 % over the glass.)
                colour: mix([116.0 / 255.0; 3], [163.0 / 255.0; 3]),
                alpha: 1.0,
                filled: false,
            },
        ];
        out.push(Item::Scaled {
            items: on_glass,
            centre: [cx, cy],
            k: grown * (shape_now.sway[0] * shape_now.sway[1]).sqrt(),
        });
        if showing {
            let [bx, by] = [shape_now.body[0], shape_now.body[1]];
            let b = shape_now.blob;
            let surface = [bx + b[0] - b[2], by + b[1] - b[3], 2.0 * b[2], 2.0 * b[3]];
            out.push(Item::Shadow {
                rect: surface,
                radius: b[4],
                amount: shape_now.out,
            });
            // The options come in one after another, each rising 6 px as it fades in; the list
            // shows only inside the surface while it arrives.
            for (i, (label, disabled)) in options.iter().enumerate() {
                let arrive =
                    ((reveal - i as f32 * gooey::ITEMS_GAP) / gooey::ITEMS_FADE).clamp(0.0, 1.0);
                let alpha = list_out * arrive * if *disabled { 0.4 } else { 1.0 };
                if alpha <= 0.0 {
                    continue;
                }
                let row = [
                    panel[0] + SELECT_PAD,
                    panel[1] + SELECT_PAD + OPTION_HEIGHT * i as f32 + (1.0 - arrive) * 6.0,
                    width - 2.0 * SELECT_PAD,
                    OPTION_HEIGHT,
                ];
                if hover == Some(i) && !disabled {
                    out.push(Item::Fill {
                        rect: row,
                        radius: 16.0,
                        colour: mix([0.0; 3], [1.0; 3]),
                        alpha: (0.08 + 0.04 * dark) * alpha,
                    });
                }
                let weight = if chosen == Some(i) { 600 } else { 500 };
                out.push(line(
                    shape(&mut self.fonts, label, 15.0, weight),
                    row[0] + OPTION_ROOM,
                    row[1],
                    OPTION_HEIGHT,
                    ink,
                    alpha,
                ));
            }
        }
        for lens in lenses {
            out.push(Item::Lens {
                id,
                lens: Box::new(lens),
            });
        }
    }

    /// A Dropdown Menu's trigger: as wide as its label and chevron with their room (CSS px-6,
    /// gap-2 and its 1 px border).
    fn menu_trigger(&mut self, label: &str) -> f32 {
        let run = self.fonts.shape(label, &Style::new(15.0, 600));
        2.0 * (1.0 + 24.0) + run.width + MENU_GAP + 16.0
    }

    fn place_menu(
        &mut self,
        id: u32,
        label: &str,
        items: &[MenuItem],
        at: [f32; 2],
        dark: f32,
        out: &mut Vec<Item>,
    ) {
        let width = self.menu_trigger(label);
        let control = [at[0], at[1], width, SELECT_HEIGHT];
        let runs: Vec<Option<Run>> = items
            .iter()
            .map(|item| match item {
                MenuItem::Action { label, .. } => {
                    Some(self.fonts.shape(label, &Style::new(15.0, 500)))
                }
                MenuItem::Separator => None,
            })
            .collect();
        let widest = runs.iter().flatten().map(|r| r.width).fold(0.0, f32::max);
        let pw = (2.0 * SELECT_PAD + 2.0 * OPTION_ROOM + 16.0 + MENU_ICON_GAP + widest).max(176.0);
        let height = |item: &MenuItem| match item {
            MenuItem::Action { .. } => OPTION_HEIGHT,
            MenuItem::Separator => 1.0 + 2.0 * 4.0,
        };
        let ph = 2.0 * SELECT_PAD + items.iter().map(height).sum::<f32>();
        let panel = [
            control[0] + width / 2.0 - pw / 2.0,
            control[1] + control[3] + SELECT_OFFSET,
            pw,
            ph,
        ];
        let mut top = panel[1] + SELECT_PAD;
        let rows: Vec<[f32; 4]> = items
            .iter()
            .map(|item| {
                let row = [
                    panel[0] + SELECT_PAD,
                    top,
                    pw - 2.0 * SELECT_PAD,
                    height(item),
                ];
                top += row[3];
                row
            })
            .collect();
        let state = self.selects.entry(id).or_insert_with(Popup::shut);
        state.menu = true;
        state.control = control;
        state.panel = panel;
        state.options = items.len();
        state.rows = rows.clone();
        state.disabled = items
            .iter()
            .map(|i| matches!(i, MenuItem::Separator))
            .collect();
        let (showing, reveal, list_out, hover) =
            (state.showing(), state.reveal, state.out, state.hover);
        let shape_now = state.shape();
        let lenses = state.lenses([1.0; 3]);
        let grown = state.button.grown();
        // What lies on the glass takes its colour from how dark that glass turned out.
        let dark = self.darks.get(&id).copied().unwrap_or(dark);
        let mix = |a: Rgb, b: Rgb| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * dark);
        let ink = mix([23.0 / 255.0; 3], [1.0; 3]);
        // Tailwind's red-600, and red-400 on dark glass.
        let red = mix(
            [231.0 / 255.0, 0.0, 11.0 / 255.0],
            [1.0, 100.0 / 255.0, 103.0 / 255.0],
        );
        // The label and chevron are one element on the glass: they go with it.
        let [cx, cy, _, _] = shape_now.body;
        let (dx, dy) = (
            cx - (control[0] + width / 2.0),
            cy - (control[1] + SELECT_HEIGHT / 2.0),
        );
        let run = self.fonts.shape(label, &Style::new(15.0, 600));
        let x = control[0] + 25.0 + dx;
        let baseline = control[1] + dy + (SELECT_HEIGHT - run.height()) / 2.0 + run.ascent;
        let chevron = x + run.width + MENU_GAP;
        let on_glass = vec![
            Item::Text {
                run,
                x,
                baseline,
                colour: ink,
                alpha: 1.0,
            },
            Item::Icon {
                icon: Icon::ArrowDown,
                at: [chevron, control[1] + dy + SELECT_HEIGHT / 2.0 - 8.0],
                size: 16.0,
                colour: ink,
                alpha: 0.6,
                filled: false,
            },
        ];
        out.push(Item::Scaled {
            items: on_glass,
            centre: [cx, cy],
            k: grown * (shape_now.sway[0] * shape_now.sway[1]).sqrt(),
        });
        if showing {
            let [bx, by] = [shape_now.body[0], shape_now.body[1]];
            let b = shape_now.blob;
            out.push(Item::Shadow {
                rect: [bx + b[0] - b[2], by + b[1] - b[3], 2.0 * b[2], 2.0 * b[3]],
                radius: b[4],
                amount: shape_now.out,
            });
            for (i, (item, run)) in items.iter().zip(runs).enumerate() {
                let arrive =
                    ((reveal - i as f32 * gooey::ITEMS_GAP) / gooey::ITEMS_FADE).clamp(0.0, 1.0);
                let alpha = list_out * arrive;
                if alpha <= 0.0 {
                    continue;
                }
                let mut row = rows[i];
                row[1] += (1.0 - arrive) * 6.0;
                match (item, run) {
                    (
                        MenuItem::Action {
                            icon, destructive, ..
                        },
                        Some(run),
                    ) => {
                        let colour = if *destructive { red } else { ink };
                        if hover == Some(i) {
                            out.push(Item::Fill {
                                rect: row,
                                radius: 16.0,
                                colour,
                                alpha: 0.1 * alpha,
                            });
                        }
                        let x = row[0] + OPTION_ROOM;
                        if let Some(icon) = icon {
                            out.push(Item::Icon {
                                icon: *icon,
                                at: [x, row[1] + (OPTION_HEIGHT - 16.0) / 2.0],
                                size: 16.0,
                                colour,
                                alpha,
                                filled: false,
                            });
                        }
                        out.push(Item::Text {
                            baseline: row[1] + (OPTION_HEIGHT - run.height()) / 2.0 + run.ascent,
                            x: x + if icon.is_some() {
                                16.0 + MENU_ICON_GAP
                            } else {
                                0.0
                            },
                            run,
                            colour,
                            alpha,
                        });
                    }
                    _ => out.push(Item::Fill {
                        rect: [
                            row[0] + OPTION_ROOM,
                            row[1] + 4.0,
                            row[2] - 2.0 * OPTION_ROOM,
                            1.0,
                        ],
                        radius: 0.0,
                        colour: ink,
                        alpha: 0.15 * alpha,
                    }),
                }
            }
        }
        for lens in lenses {
            out.push(Item::Lens {
                id,
                lens: Box::new(lens),
            });
        }
    }

    /// Opens a Select on a click on its control, chooses on a click on an option, shuts on a
    /// click anywhere else; moves the popups on. True while any moves.
    fn step_selects(&mut self, pointer: Pointer, dt: f32) -> bool {
        let mut moving = false;
        for state in self.selects.values_mut() {
            let inside = |r: [f32; 4]| {
                pointer.at.is_some_and(|[x, y]| {
                    x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]
                })
            };
            let option_at = |state: &Popup| {
                if !state.goal || state.reveal <= 0.0 {
                    return None;
                }
                state.rows.iter().position(|&r| inside(r))
            };
            let target = if inside(state.control) {
                Target::Control
            } else if let Some(i) = option_at(state) {
                Target::Option(i)
            } else {
                Target::Elsewhere
            };
            // An open list keeps an option highlighted: the first at first (as UI SDK has it), then
            // the last the pointer was over.
            // (A menu's highlight goes with the pointer.)
            match target {
                Target::Option(i) if !state.disabled.get(i).copied().unwrap_or(true) => {
                    state.hover = Some(i)
                }
                _ if state.menu => state.hover = None,
                _ => {}
            }
            let shut = !state.goal && state.open.x < 0.004 && state.rewind.is_none();
            let [ax, ay, aw, ah] = state.control;
            if pointer.down && !state.was_down && target == Target::Control {
                if shut {
                    // This press opens the surface: its light grows with it.
                    state.glow_wide = true;
                    state.glow_list = false;
                } else if let Some([x, y]) = pointer.at {
                    // The press that shuts it lights the control alone.
                    state.glow_wide = false;
                    state.glow_list = false;
                    state.button.light_up(
                        [x - ax - aw / 2.0, y - ay - ah / 2.0],
                        aw,
                        ah,
                        1.0,
                        false,
                    );
                }
            }
            // A press on a choice lights the surface around it.
            if pointer.down
                && !state.was_down
                && let (Target::Option(i), Some([x, y])) = (target, pointer.at)
                && !state.disabled.get(i).copied().unwrap_or(true)
            {
                state.glow_wide = false;
                state.glow_list = true;
                state.button.light_up(
                    [x - ax - aw / 2.0, y - ay - ah / 2.0],
                    aw,
                    ah,
                    GLOW_SELECT,
                    true,
                );
            }
            // Back in, the control swells as if hovered for a moment (SETTLE).
            if shut && !state.was_shut {
                state.settle = SETTLE;
            }
            state.was_shut = shut;
            let greeting = state.settle > 0.0;
            state.settle = (state.settle - dt).max(0.0);
            // Shut, the control is a button; with its surface out it is held still.
            let felt = if shut {
                Pointer {
                    at: pointer
                        .at
                        .or(greeting.then_some([ax + aw / 2.0, ay + ah / 2.0])),
                    ..pointer
                }
            } else {
                Pointer {
                    at: None,
                    ..pointer
                }
            };
            moving |= state.button.step(state.control, ah / 2.0, felt, dt) || greeting;
            if pointer.down && !state.was_down {
                state.down_on = Some(target);
            } else if !pointer.down && state.was_down {
                match (state.down_on.take(), target) {
                    (Some(Target::Control), Target::Control) => {
                        state.goal = !state.goal;
                        state.hover = if state.menu {
                            None
                        } else {
                            state.disabled.iter().position(|d| !d)
                        };
                    }
                    (Some(Target::Option(i)), Target::Option(j))
                        if i == j && !state.disabled.get(i).copied().unwrap_or(true) =>
                    {
                        state.chosen = Some(i);
                        state.goal = false;
                    }
                    (Some(Target::Elsewhere), Target::Elsewhere) => state.goal = false,
                    _ => {}
                }
            }
            state.was_down = pointer.down;
            state
                .button
                .set_cover((state.glow_wide && state.goal).then_some(state.open.x));
            moving |= state.step(dt);
        }
        moving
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
                material: Material::CLEAR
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
    fn tabs_choose_on_a_click_and_slide_a_lens_to_the_choice() {
        let mut ui = ui();
        let node = Node::Tabs {
            id: 1,
            options: ["Day", "Week", "Month", "Year"].map(String::from).to_vec(),
            size: Size::Large,
            selected: 1,
        };
        // As wide and tall as the site lays out its demo.
        let size = ui.measure(&node);
        assert!(
            (size[0] - 284.53).abs() < 0.1 && size[1] == 48.0,
            "{size:?}"
        );
        let items = ui.layout(&node, [0.0, 0.0], 0.0);
        let year = [226.0 + 30.0, 24.0];
        let at = |down| Pointer {
            at: Some(year),
            down,
        };
        ui.step(&items, at(true), 1.0 / 60.0);
        ui.step(&items, at(false), 1.0 / 60.0);
        assert_eq!(ui.selected(1), Some(3));
        let mut lensed = false;
        for _ in 0..120 {
            let items = ui.layout(&node, [0.0, 0.0], 0.0);
            lensed |= items.iter().any(|i| matches!(i, Item::Lens { .. }));
            ui.step(&items, at(false), 1.0 / 60.0);
        }
        assert!(lensed, "a lens slid there");
        let items = ui.layout(&node, [0.0, 0.0], 0.0);
        assert!(
            !items.iter().any(|i| matches!(i, Item::Lens { .. })),
            "and became the highlight"
        );
        let highlight = items.iter().find_map(|i| match i {
            Item::Fill { rect, alpha, .. } if *alpha == 1.0 => Some(*rect),
            _ => None,
        });
        assert!(
            highlight.is_some_and(|r| (r[0] - 218.85).abs() < 0.1),
            "on Year: {highlight:?}"
        );
    }

    #[test]
    fn a_select_opens_on_a_click_chooses_and_shuts_by_the_same_motion_backwards() {
        let mut ui = ui();
        let node = Node::Select {
            id: 1,
            label: "Delivery".into(),
            placeholder: "Choose a speed".into(),
            options: vec![
                ("Standard".into(), false),
                ("Express".into(), false),
                ("Pickup".into(), true),
            ],
            width: 256.0,
        };
        let frames =
            |ui: &mut Ui, at: [f32; 2], down: bool, n: usize, surfaces: &mut Vec<Option<Lens>>| {
                let mut lenses = Vec::new();
                for _ in 0..n {
                    let items = ui.layout(&node, [0.0, 0.0], 0.0);
                    let mut all = ui.lenses(&items, [1.0; 3]);
                    lenses.push(all.remove(0));
                    surfaces.push(all.pop());
                    ui.step(&items, Pointer { at: Some(at), down }, 1.0 / 60.0);
                }
                lenses
            };
        let mut surfaces: Vec<Option<Lens>> = Vec::new();
        let control = [100.0, 52.0];
        frames(&mut ui, control, true, 1, &mut surfaces);
        let opening = frames(&mut ui, control, false, 90, &mut surfaces);
        // The surface swells out of the control, holds on by a neck, and lets go: apart, it is a
        // glass of its own, Card's, with no light or shading, as tall as its list.
        assert!(
            opening.iter().any(|l| l.blob.is_some_and(|b| b[5] > 20.0)),
            "joined at first"
        );
        assert!(opening.last().unwrap().blob.is_none(), "apart");
        let open = surfaces.last().unwrap().clone().expect("the surface");
        assert_eq!(open.kind, agentwm_gfx::liquid::Kind::Surface);
        assert_eq!(open.strength, 0.0);
        assert!(!open.cursor_light);
        assert!(
            (open.hy * 2.0 - (12.0 + 3.0 * 40.0)).abs() < 2.0,
            "as tall as its list: {}",
            open.hy
        );
        // Express, the second option, is chosen; Pickup is not to be chosen.
        let express = [100.0, 76.0 + 12.0 + 6.0 + 40.0 + 20.0];
        frames(&mut ui, express, false, 1, &mut surfaces);
        frames(&mut ui, express, true, 1, &mut surfaces);
        let closing = frames(&mut ui, express, false, 60, &mut surfaces);
        assert_eq!(ui.chosen(1), Some(1));
        assert!(
            closing.iter().any(|l| l.blob.is_some_and(|b| b[5] > 20.0)),
            "joined again on the way back"
        );
        assert!(
            closing.last().unwrap().blob.is_none(),
            "back in its control"
        );
    }

    #[test]
    fn a_menu_opens_centred_under_its_button_and_runs_the_action_pressed() {
        let mut ui = ui();
        let action = |label: &str| MenuItem::Action {
            icon: Some(Icon::Pencil),
            label: label.into(),
            destructive: false,
        };
        let node = Node::DropdownMenu {
            id: 1,
            label: "Actions".into(),
            items: vec![action("Rename"), MenuItem::Separator, action("Delete")],
        };
        let [w, h] = ui.measure(&node);
        let frames = |ui: &mut Ui, at: [f32; 2], down: bool, n: usize| {
            let mut items = Vec::new();
            for _ in 0..n {
                items = ui.layout(&node, [0.0, 0.0], 0.0);
                ui.step(&items, Pointer { at: Some(at), down }, 1.0 / 60.0);
            }
            items
        };
        frames(&mut ui, [w / 2.0, h / 2.0], true, 1);
        frames(&mut ui, [w / 2.0, h / 2.0], false, 90);
        // Open, 176 px wide (its least), centred under the button, 12 px below it; nothing lit.
        let open = frames(&mut ui, [w / 2.0, h / 2.0], false, 1);
        let shadow = open.iter().find_map(|i| match i {
            Item::Shadow { rect, .. } => Some(*rect),
            _ => None,
        });
        let s = shadow.expect("open");
        assert!(
            (s[2] - 176.0).abs() < 1.0 && (s[0] + s[2] / 2.0 - w / 2.0).abs() < 1.0,
            "{s:?}"
        );
        assert!(
            (s[1] - (h + 12.0)).abs() < 1.0 && (s[3] - (12.0 + 80.0 + 9.0)).abs() < 1.0,
            "{s:?}"
        );
        assert!(
            !open
                .iter()
                .any(|i| matches!(i, Item::Fill { radius, .. } if *radius > 0.0)),
            "nothing lit"
        );
        // The separator is not an action; Delete is.
        let sep = [w / 2.0, h + 12.0 + 6.0 + 40.0 + 4.0];
        frames(&mut ui, sep, true, 1);
        frames(&mut ui, sep, false, 2);
        assert_eq!(ui.chosen(1), None);
        let delete = [w / 2.0, h + 12.0 + 6.0 + 49.0 + 20.0];
        frames(&mut ui, delete, true, 1);
        frames(&mut ui, delete, false, 1);
        assert_eq!(ui.chosen(1), Some(2));
        let shut = frames(&mut ui, delete, false, 60);
        assert!(
            !shut.iter().any(|i| matches!(i, Item::Shadow { .. })),
            "it went back in"
        );
    }

    #[test]
    fn the_frame_on_which_a_popup_comes_to_rest_shows_it_back_in() {
        let node = Node::Select {
            id: 1,
            label: "Delivery".into(),
            placeholder: "Choose a speed".into(),
            options: vec![("Standard".into(), false), ("Express".into(), false)],
            width: 256.0,
        };
        let (control, away) = ([100.0, 52.0], [400.0, 400.0]);
        // Opened with a click, then shut with a click away from it a moment later, the pointer
        // staying away: nothing else moves once the surface is back in.
        let script = |f: usize| match f {
            0 => (control, true),
            1..=2 => (control, false),
            12 => (away, true),
            _ => (away, false),
        };
        let mut ui = ui();
        let mut drawn = Vec::new();
        for f in 0..400 {
            let (at, down) = script(f);
            let pointer = Pointer { at: Some(at), down };
            let (items, moving) = ui.frame(&node, [0.0, 0.0], 0.0, pointer, 1.0 / 60.0);
            drawn = ui.lenses(&items, [1.0; 3]);
            if !moving && f > 12 {
                break;
            }
        }
        // The last frame drawn is the glass at rest: what a layout now gives, the surface back in.
        let now = ui.layout(&node, [0.0, 0.0], 0.0);
        assert_eq!(drawn, ui.lenses(&now, [1.0; 3]));
        assert!(drawn[0].blob.is_none());
    }

    #[test]
    fn tabs_open_glass_under_a_held_press_carry_it_on_a_drag_and_choose_where_it_is_let_go() {
        let mut ui = ui();
        let node = Node::Tabs {
            id: 1,
            options: ["Day", "Week", "Month", "Year"].map(String::from).to_vec(),
            size: Size::Large,
            selected: 1,
        };
        let run = |ui: &mut Ui, at: [f32; 2], down: bool, n: usize| {
            let mut items = Vec::new();
            for _ in 0..n {
                items = ui
                    .frame(
                        &node,
                        [0.0, 0.0],
                        0.0,
                        Pointer { at: Some(at), down },
                        1.0 / 60.0,
                    )
                    .0;
            }
            items
        };
        let (day, month) = ([33.0, 24.0], [177.0, 24.0]);
        // Under the pointer, Month darkens over a fifth of a second.
        let label = |items: &[Item], x: f32| {
            items.iter().find_map(|i| match i {
                Item::Text { x: tx, colour, .. } if (*tx - x).abs() < 30.0 => Some(colour[0]),
                _ => None,
            })
        };
        let before = label(&run(&mut ui, month, false, 1), 160.0).unwrap();
        let after = label(&run(&mut ui, month, false, 15), 160.0).unwrap();
        assert!(after < before - 0.2, "{before} -> {after}");
        // Held on Month, glass appears under the press after a tenth of a second; nothing is chosen.
        let held = run(&mut ui, month, true, 3);
        assert!(
            !held.iter().any(|i| matches!(i, Item::Lens { .. })),
            "not yet"
        );
        let held = run(&mut ui, month, true, 8);
        assert!(
            held.iter().any(|i| matches!(i, Item::Lens { .. })),
            "glass under the press"
        );
        assert_eq!(ui.selected(1), Some(1));
        // Dragged to Day and let go there, Day is chosen; the glass lands and the highlight returns.
        for k in 1..=10 {
            let x = month[0] + (day[0] - month[0]) * k as f32 / 10.0;
            run(&mut ui, [x, 24.0], true, 1);
        }
        run(&mut ui, day, true, 20);
        run(&mut ui, day, false, 1);
        assert_eq!(ui.selected(1), Some(0));
        let rest = run(&mut ui, day, false, 120);
        assert!(
            !rest.iter().any(|i| matches!(i, Item::Lens { .. })),
            "landed"
        );
    }

    #[test]
    fn the_selected_label_lies_on_the_lens_frost_as_much_as_it_is_frosted() {
        let mut ui = ui();
        let node = Node::Tabs {
            id: 1,
            options: ["Day", "Week"].map(String::from).to_vec(),
            size: Size::Large,
            selected: 1,
        };
        let at = |down| Pointer {
            at: Some([90.0, 24.0]),
            down,
        };
        // Pressed on the selection, the lens opens in place: its front fades as its frost clears.
        ui.frame(&node, [0.0, 0.0], 0.0, at(true), 1.0 / 60.0);
        let mut fronts = Vec::new();
        for _ in 0..30 {
            let (items, _) = ui.frame(&node, [0.0, 0.0], 0.0, at(true), 1.0 / 60.0);
            let lens = items.iter().find_map(|i| match i {
                Item::Lens { lens, .. } => Some(lens.refraction.as_ref().unwrap().frost),
                _ => None,
            });
            let front = items.iter().find_map(|i| match i {
                Item::Front(f) => f.iter().find_map(|i| match i {
                    Item::Clipped { alpha, .. } => Some(*alpha),
                    _ => None,
                }),
                _ => None,
            });
            fronts.push((lens.unwrap(), front.unwrap()));
        }
        assert!(
            fronts
                .iter()
                .all(|(frost, front)| (frost - front).abs() < 1e-5)
        );
        assert!(
            fronts.last().unwrap().0 < 0.05,
            "clear while held: {fronts:?}"
        );
    }

    #[test]
    fn opened_again_on_its_way_back_the_list_shows_no_option_before_its_glass_is_there() {
        let mut ui = ui();
        let node = Node::Select {
            id: 1,
            label: "Delivery".into(),
            placeholder: "Choose a speed".into(),
            options: vec![("Standard".into(), false), ("Express".into(), false)],
            width: 256.0,
        };
        let control = [100.0, 52.0];
        let click = |ui: &mut Ui| {
            for down in [true, false] {
                ui.frame(
                    &node,
                    [0.0, 0.0],
                    0.0,
                    Pointer {
                        at: Some(control),
                        down,
                    },
                    1.0 / 60.0,
                );
            }
        };
        let run = |ui: &mut Ui, n: usize| -> Vec<(f32, f32)> {
            (0..n)
                .map(|_| {
                    let (items, _) = ui.frame(
                        &node,
                        [0.0, 0.0],
                        0.0,
                        Pointer {
                            at: Some(control),
                            down: false,
                        },
                        1.0 / 60.0,
                    );
                    // How far the surface sticks out below the control, and the most visible option.
                    let out = items
                        .iter()
                        .find_map(|i| match i {
                            Item::Shadow { rect, .. } => Some(rect[1] + rect[3] - 76.0),
                            _ => None,
                        })
                        .unwrap_or(0.0);
                    let shown = items
                        .iter()
                        .filter_map(|i| match i {
                            Item::Text {
                                baseline, alpha, ..
                            } if *baseline > 90.0 => Some(*alpha),
                            _ => None,
                        })
                        .fold(0.0, f32::max);
                    (out, shown)
                })
                .collect()
        };
        click(&mut ui);
        run(&mut ui, 90);
        click(&mut ui);
        run(&mut ui, 18);
        click(&mut ui);
        let again = run(&mut ui, 40);
        for (out, shown) in &again {
            assert!(
                *out > 80.0 || *shown < 0.05,
                "an option before its glass: {again:?}"
            );
        }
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
}

#[cfg(test)]
mod cost {
    use super::*;

    /// Not a check: how long the shell's CPU work takes for a frame of a Select opening and
    /// open, at its gallery's size (AGENTWM_COST_SCALE, default 1).
    #[test]
    #[ignore]
    fn select_frame_cost() {
        let scale: f32 = std::env::var("AGENTWM_COST_SCALE").map_or(1.0, |s| s.parse().unwrap());
        let mut ui = Ui::new(Fonts::from_env_dirs());
        let node = Node::Select {
            id: 1,
            label: "Delivery".into(),
            placeholder: "Choose a speed".into(),
            options: vec![
                ("Standard".into(), false),
                ("Express".into(), false),
                ("Same day".into(), false),
                ("Pickup (closed today)".into(), true),
            ],
            width: 256.0,
        };
        let (w, h) = ((536.0 * scale) as usize, (456.0 * scale) as usize);
        let at = [40.0, 40.0];
        let mut times = Vec::new();
        for f in 0..120 {
            let down = (2..4).contains(&f);
            let pointer = Pointer {
                at: Some([150.0, 92.0]),
                down,
            };
            let start = std::time::Instant::now();
            let (items, _) = ui.frame(&node, at, 0.0, pointer, 1.0 / 60.0);
            let mut layer = vec![[0.0f32; 4]; w * h];
            ui.paint(&items, scale, &mut layer, w);
            let _ = ui.lenses(&items, [1.0; 3]);
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(|a, b| a.total_cmp(b));
        println!(
            "frame ms: p50 {:.2} p90 {:.2} max {:.2}",
            times[60], times[108], times[119]
        );
    }
}
