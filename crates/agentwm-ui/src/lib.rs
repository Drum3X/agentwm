//! agentwm's interface library, the base of it: a tree of rows, columns, text and glass is laid
//! out into what to draw (text at its place, glass bodies), and the glass is moved by the
//! pointer as Liquid Glass UI's buttons are (agentwm_gfx::liquid::Button). The shell and the
//! compositor's own interface draw what it gives. Lengths are logical pixels.

use std::collections::HashMap;

mod icons;

use agentwm_gfx::liquid::{Button, Lens, Pointer};
pub use icons::{Icon, Icons};
pub use agentwm_text::{Fonts, Run, Style};

pub type Rgb = [f32; 3];

/// Where children lie across a row or a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    Start,
    #[default]
    Center,
    End,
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

    fn pick(self, dark: bool) -> Rgb {
        match self {
            Colour::Fixed(c) => c,
            Colour::OnGlass {
                light,
                dark: on_dark,
            } => {
                if dark {
                    on_dark
                } else {
                    light
                }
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
    Text {
        run: Run,
        x: f32,
        baseline: f32,
        colour: Rgb,
    },
    Glass {
        id: u32,
        body: [f32; 4],
        radius: Option<f32>,
        material: Material,
    },
}

/// Lays out trees, and keeps the glass's motion between frames.
pub struct Ui {
    pub fonts: Fonts,
    buttons: HashMap<u32, Button>,
}

impl Ui {
    pub fn new(fonts: Fonts) -> Ui {
        Ui {
            fonts,
            buttons: HashMap::new(),
        }
    }

    /// How big `node` is.
    pub fn measure(&mut self, node: &Node) -> [f32; 2] {
        match node {
            Node::Row {
                children, gap, pad, ..
            }
            | Node::Column {
                children, gap, pad, ..
            } => {
                let row = matches!(node, Node::Row { .. });
                let sizes: Vec<[f32; 2]> = children.iter().map(|c| self.measure(c)).collect();
                let (along, across) = if row { (0, 1) } else { (1, 0) };
                let length = sizes.iter().map(|s| s[along]).sum::<f32>()
                    + gap * sizes.len().saturating_sub(1) as f32;
                let thick = sizes.iter().map(|s| s[across]).fold(0.0, f32::max);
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
        }
    }

    /// `node` laid out with its top left corner at `at`; content on glass takes the colour for
    /// `dark` glass or light.
    pub fn layout(&mut self, node: &Node, at: [f32; 2], dark: bool) -> Vec<Item> {
        let mut items = Vec::new();
        self.place(node, at, dark, &mut items);
        items
    }

    fn place(&mut self, node: &Node, at: [f32; 2], dark: bool, out: &mut Vec<Item>) {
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
                let mut pen = [at[0] + pad[3], at[1] + pad[0]];
                for child in children {
                    let s = self.measure(child);
                    let mut p = pen;
                    let room = inner[across] - s[across];
                    p[across] += match align {
                        Align::Start => 0.0,
                        Align::Center => room / 2.0,
                        Align::End => room,
                    };
                    self.place(child, p, dark, out);
                    pen[along] += s[along] + gap;
                }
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
                let s = self.measure(child);
                let inside = [
                    at[0] + (size[0] - s[0]) / 2.0,
                    at[1] + (size[1] - s[1]) / 2.0,
                ];
                self.place(child, inside, dark, out);
            }
            Node::Space { .. } => {}
        }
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
        moving
    }

    /// The lenses of the glass of `items` as it is now, on a page of colour `surface`.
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

    /// Draws the text of `items` into `layer` (premultiplied RGBA, `width` device pixels a
    /// row) at `scale`.
    pub fn paint(&mut self, items: &[Item], scale: f32, layer: &mut [[f32; 4]], width: usize) {
        for item in items {
            if let Item::Text {
                run,
                x,
                baseline,
                colour,
            } = item
            {
                self.fonts
                    .paint(run, *x, *baseline, scale, *colour, 1.0, layer, width);
            }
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
        let items = ui.layout(&row, [100.0, 50.0], false);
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
        let items = ui.layout(&node, [0.0, 0.0], true);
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
    fn the_pointer_swells_glass_it_is_over_and_lets_it_settle() {
        let mut ui = ui();
        let node = Node::Glass {
            id: 1,
            child: Box::new(text("Saat")),
            radius: None,
            min: [120.0, 44.0],
            material: Material::CLEAR,
        };
        let items = ui.layout(&node, [0.0, 0.0], false);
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
