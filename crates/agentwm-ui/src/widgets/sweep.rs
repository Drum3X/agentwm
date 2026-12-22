//! Sweep's demo ("Choose where the wave comes from", `src/docs/demos/glass-sweep-options.tsx` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT) and the page turn it plays
//! (`sweepPage` of `glass-sweep.ts`, whose motion is `agentwm_gfx::liquid::sweep`).

use crate::{text_style, ts};
use agentwm_gfx::liquid::sweep::{SweepFrame, SweepFrom, Turn};
use agentwm_text::Style;

use crate::{Align, Colour, Material, Node, Size, button, plain_button};

/// The demo's sets of four, each read from the back of the wave to its front; `None` is the kit's
/// palette.
pub const SWEEP_SETS: [(&str, Option<[&str; 4]>); 6] = [
    ("Kit", None),
    ("Green", Some(["#0d4d1e", "#3fae2a", "#86d44a", "#e4f5dc"])),
    ("Ocean", Some(["#18c8ff", "#2f6bff", "#5b3dff", "#19e0c4"])),
    ("Sunset", Some(["#ffc233", "#ff7a2f", "#ff3d6e", "#b45cff"])),
    ("Candy", Some(["#ff5ac8", "#ffc233", "#30d5ff", "#8a5cff"])),
    ("Mono", Some(["#f0f0f5", "#b9bcc8", "#f0f0f5", "#8f93a3"])),
];
/// What the four swatches show while the kit's palette is on.
pub const SWEEP_KIT: [&str; 4] = ["#35d6f2", "#2f7dff", "#5a4bff", "#9a4dff"];
pub const SWEEP_FROM: [(SweepFrom, &str, &str); 5] = [
    (SweepFrom::Top, "Top", "top"),
    (SweepFrom::Bottom, "Bottom", "bottom"),
    (SweepFrom::Left, "Left", "left"),
    (SweepFrom::Right, "Right", "right"),
    (SweepFrom::Center, "Button", "center"),
];
/// The demo's work: a request that takes 300 ms.
pub const SWEEP_WORK: f64 = 0.3;

/// Ids of the demo's parts.
pub const SWEEP_TABS: u32 = 170;
pub const SWEEP_PLAY: u32 = 171;
pub const SWEEP_SET: u32 = 172;

fn rgb(hex: &str) -> [f32; 3] {
    agentwm_gfx::liquid::wave::hex_to_rgb(hex).map(|v| (v / 255.0) as f32)
}

/// The demo laid out as the kit's: the controls over the button, the page under it. `dark` is
/// the page's own theme (the kit's `dark:` classes).
pub fn sweep_demo(from: usize, set: usize, turned: bool, dark: bool) -> Node {
    let ink = if dark { [1.0; 3] } else { rgb("#171717") };
    let muted = if dark { rgb("#a3a3a3") } else { rgb("#525252") };
    let colors = SWEEP_SETS[set].1;
    let mut pill = text_style(ts::SUBHEADLINE, 500);
    pill.tracking = 0.0;
    let sets = Node::Row {
        children: SWEEP_SETS
            .iter()
            .enumerate()
            .map(|(i, (name, _))| {
                let on = i == set;
                let (fill, text) = match (on, dark) {
                    (true, false) => (rgb("#171717"), [1.0; 3]),
                    (true, true) => ([1.0; 3], rgb("#171717")),
                    (false, false) => ([0.95; 3], rgb("#525252")),
                    (false, true) => ([0.15; 3], rgb("#a3a3a3")),
                };
                let width = agentwm_text_width(name, &pill) + 24.0;
                plain_button(
                    SWEEP_SET + i as u32,
                    name,
                    [width, 28.0],
                    fill,
                    text,
                    pill.clone(),
                )
            })
            .collect(),
        gap: 4.0,
        pad: [0.0; 4],
        align: Align::Center,
    };
    let swatches = Node::Row {
        children: colors
            .unwrap_or(SWEEP_KIT)
            .iter()
            .map(|c| Node::Fill {
                size: [36.0, 36.0],
                radius: 18.0,
                colour: rgb(c),
            })
            .collect(),
        gap: 8.0,
        pad: [0.0; 4],
        align: Align::Center,
    };
    let controls = Node::Column {
        children: vec![
            crate::tabs(
                SWEEP_TABS,
                SWEEP_FROM.iter().map(|f| f.1).collect(),
                from,
                Size::Small,
            ),
            sets,
            swatches,
        ],
        gap: 12.0,
        pad: [0.0, 0.0, 24.0, 0.0],
        align: Align::Center,
    };
    let call = format!(
        "sweepPage({{ ...sweepFrom(button, '{}'), colors: {}, work, change }})",
        SWEEP_FROM[from].2,
        match colors {
            Some(c) => format!("['{}']", c.join("', '")),
            None => "null".into(),
        }
    );
    let mut code = text_style(ts::SUBHEADLINE, 400);
    code.families = vec!["Geist Mono".into(), "monospace".into()];
    let page = Node::Column {
        children: vec![
            Node::Text {
                text: if turned { "Page two" } else { "Page one" }.into(),
                style: text_style(ts::BODY, 500),
                colour: Colour::Fixed(ink),
            },
            Node::Text {
                text: call,
                style: code,
                colour: Colour::Fixed(muted),
            },
        ],
        gap: 12.0,
        pad: [24.0, 16.0, 0.0, 16.0],
        align: Align::Center,
    };
    Node::Column {
        children: vec![
            controls,
            button(
                SWEEP_PLAY,
                if turned { "Play it back" } else { "Play" },
                Size::Large,
                Material::CLEAR,
                Colour::TEXT,
                None,
            ),
            page,
        ],
        gap: 0.0,
        pad: [0.0; 4],
        align: Align::Center,
    }
}

fn agentwm_text_width(text: &str, style: &Style) -> f32 {
    // The pills are sized by their word, measured once.
    thread_local! {
        static FONTS: std::cell::RefCell<(agentwm_text::Fonts, std::collections::HashMap<String, f32>)> =
            std::cell::RefCell::new((agentwm_text::Fonts::system(), Default::default()));
    }
    FONTS.with(|f| {
        let (fonts, widths) = &mut *f.borrow_mut();
        *widths
            .entry(text.to_string())
            .or_insert_with(|| fonts.shape(text, style).width)
    })
}

/// Where a sweep comes from for a control (`sweepFrom`): on a side, the place of that side in
/// line with the control; for a ring, the control. All in the screen's logical px.
pub fn sweep_from(control: [f32; 4], from: SweepFrom, screen: [f32; 2]) -> [f64; 2] {
    let mid = [control[0] + control[2] / 2.0, control[1] + control[3] / 2.0];
    let at = match from {
        SweepFrom::Top => [mid[0], 0.0],
        SweepFrom::Bottom => [mid[0], screen[1]],
        SweepFrom::Left => [0.0, mid[1]],
        SweepFrom::Right => [screen[0], mid[1]],
        SweepFrom::Center => mid,
    };
    at.map(|v| v as f64)
}

/// A page turned behind the wave: the work it waits on, then the turn. The page changes on the
/// frame [`PageTurn::turned`] first says so.
#[derive(Debug, Clone)]
pub struct PageTurn {
    turn: Turn,
    clock: f64,
    work: f64,
}

impl PageTurn {
    /// `control` is the button pressed, `screen` the screen, both logical px; `light` whether the
    /// page is a light surface; `work` how long the work runs (s).
    pub fn new(
        from: SweepFrom,
        colors: Option<&[&str]>,
        control: [f32; 4],
        screen: [f32; 2],
        light: bool,
        work: f64,
    ) -> PageTurn {
        let point = sweep_from(control, from, screen);
        let under = Some(control.map(|v| v as f64));
        PageTurn {
            turn: Turn::new(from, colors, screen.map(|v| v as f64), point, under, light),
            clock: 0.0,
            work,
        }
    }

    /// Moves on by `dt` seconds; false once the turn is over.
    pub fn step(&mut self, dt: f64) -> bool {
        self.at(self.clock + dt)
    }

    /// Moves on to `clock` seconds since it began.
    pub fn at(&mut self, clock: f64) -> bool {
        self.clock = clock;
        if self.clock >= self.work {
            self.turn.work_done();
        }
        self.turn.step(self.clock)
    }

    pub fn turned(&self) -> bool {
        self.turn.turned()
    }

    pub fn frame(&self) -> Option<SweepFrame> {
        self.turn.frame()
    }

    pub fn turn(&self) -> &Turn {
        &self.turn
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentwm_gfx::liquid::sweep::Take;

    #[test]
    fn the_page_waits_on_its_work_then_turns_on_the_frame_the_new_page_is_taken() {
        let mut turn = PageTurn::new(
            SweepFrom::Center,
            SWEEP_SETS[2].1.as_ref().map(|c| &c[..]),
            [600.0, 340.0, 80.0, 40.0],
            [1280.0, 720.0],
            false,
            SWEEP_WORK,
        );
        let mut t = 0.0;
        let mut seen = Vec::new();
        while turn.step(1.0 / 144.0) {
            t += 1.0 / 144.0;
            if let Some(f) = turn.frame() {
                seen.push((f.take, turn.turned()));
            }
        }
        assert!(t > SWEEP_WORK + turn.turn().total() - 0.02);
        assert_eq!(seen[0], (Take::Old, false));
        assert_eq!(seen[1], (Take::New, true));
        assert!(seen[2..].iter().all(|s| *s == (Take::None, true)));
    }

    #[test]
    fn sides_leave_from_the_edge_in_line_with_the_control() {
        let c = [600.0, 340.0, 80.0, 40.0];
        let s = [1280.0, 720.0];
        assert_eq!(sweep_from(c, SweepFrom::Top, s), [640.0, 0.0]);
        assert_eq!(sweep_from(c, SweepFrom::Right, s), [1280.0, 360.0]);
        assert_eq!(sweep_from(c, SweepFrom::Center, s), [640.0, 360.0]);
    }

    #[test]
    fn the_demo_shows_the_call_as_it_stands() {
        let node = sweep_demo(4, 0, true, true);
        let text = format!("{node:?}");
        assert!(text.contains("sweepFrom(button, 'center'), colors: null"));
        assert!(text.contains("Page two") && text.contains("Play it back"));
    }
}
