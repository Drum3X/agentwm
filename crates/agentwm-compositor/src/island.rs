//! The Dynamic Island: one liquid glass island at the top centre of each of the user's screens.
//! At rest it is a button of clear glass with the focused window's title. It grows to show a
//! notice (a note goes back by itself, a config error stays until closed), a list to answer an
//! agent's question or a step handed to the user. Small islands go beside it: a red "!" on the
//! left for a closed error, and on the right a red dot for as long as a program shares the
//! screen. They part from the island and melt back into it as droplets.
//!
//! Its motion, shapes and glass are the component library's (`agentwm_ui::IslandMotion`).
//! Everything is painted once on the CPU (`own_ui`) per content; the motion only moves the
//! glass's shapes and the pictures' places and opacity. Light or dark comes from the theme's
//! appearance. The island is drawn by the compositor in front of everything, so no program can
//! cover or imitate it, and only the user's own keyboard and pointer reach it (`input.rs`).

use std::{collections::HashMap, time::Duration};

use agentwm_gfx::design::{self, Highlight, Reached};
use agentwm_gfx::{
    liquid::{Lens, Pointer},
    theme::{SECONDARY_DIM, Tokens},
};
use agentwm_ui::{
    Align, Colour, IslandFrame, IslandMotion, IsletFrame, IsletWant, Material, Node, SelectOption,
    Side, Style, highlight_fill, select_list, text_style, ts,
};
use smithay::{
    backend::renderer::element::memory::MemoryRenderBuffer,
    output::Output,
    utils::{Logical, Point},
};

use crate::{own_ui::OwnUi, state::State};

type Picture = MemoryRenderBuffer;

/// What the island shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// At rest: the focused window's title, if a window is focused.
    Rest { title: Option<String> },
    /// A short note; it goes by itself.
    Info { text: String },
    /// A config error; it stays until the user closes it or the config is fixed.
    Error { text: String },
    /// An agent asks for access; the user picks an answer from the list.
    Question {
        agent: String,
        what: String,
        reason: String,
    },
    /// A step an agent hands to the user; they say whether they did it.
    HandOver { agent: String, text: String },
}

impl Content {
    /// Whether the user answers it from the island's list.
    pub fn is_list(&self) -> bool {
        matches!(self, Content::Question { .. } | Content::HandOver { .. })
    }
}

/// The question's answers, top to bottom, with the key that picks each.
pub const QUESTION_ROWS: [(&str, &str); 5] = [
    ("Hayır", "Esc"),
    ("Bir kez", "1"),
    ("10 dakika", "2"),
    ("Bu oturumda", "3"),
    ("Her zaman", "4"),
];
/// The row a question's highlight starts on: "Bir kez".
pub const QUESTION_START: usize = 1;
/// A handed-over step's answers: done, and will not do it.
pub const HAND_OVER_ROWS: [(&str, &str); 2] = [
    ("Yaptım", "Super+Enter"),
    ("Yapmayacağım", "Super+Backspace"),
];

/// Where the island hangs from the top of the screen, and its height at rest (iPhone's island
/// is 37 pt high, 11 pt from the top).
pub const TOP: f32 = 8.0;
pub const REST_H: f32 = 32.0;
/// The empty pill and the widest title.
const EMPTY_W: f32 = 100.0;
const TITLE_MAX: f32 = 260.0;
/// Room either side of the title: the library's small button's, with its pixel of border.
const TITLE_PAD: f32 = 17.0;
/// A side island's size (a circle this wide).
const SIDE: f32 = REST_H;
/// The side islands' ids in the motion.
const BANG: u32 = 1;
const SHARE: u32 = 2;
/// The widest the island grows for a notice and for a question's list.
const NOTE_MAX: f32 = 560.0;
const ERROR_MAX: f32 = 640.0;
const LIST_W: f32 = 400.0;
/// Lines of an error shown at most.
const MAX_LINES: usize = 10;
/// The list's inset from the island's edge: where its highlight sits.
const LIST_PAD: f32 = design::LIST_INSET;

/// The kit's red-600 and green-600, the same in both appearances.
pub const RED: [f32; 3] = Tokens::LIGHT.destructive;
const GREEN: [f32; 3] = [22.0 / 255.0, 163.0 / 255.0, 74.0 / 255.0];

/// The error's close button, a flat icon button of the kit.
const CLOSE_ID: u32 = 0x4953_0002;
/// The list of a question or a handed-over step.
const LIST_ID: u32 = 0x4953_0003;

/// What part of the island a point is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// The island's body, where nothing answers.
    Body,
    /// The error's close button.
    Close,
    /// A row of the list.
    Row(usize),
    /// The red "!" beside the island.
    Bang,
    /// The share dot beside the island.
    Share,
}

type Key = (Content, u8, u32);
/// Controls and their places, from a content's corner or the screen's.
type Hits = Vec<(Hit, [f32; 4])>;

/// One content as painted: its picture, its size (logical) and where its controls are, from
/// its corner.
#[derive(Clone)]
struct Built {
    key: Key,
    /// The sheet it is painted in.
    sheet: &'static str,
    picture: Picture,
    /// A list's words again, each hint in the ink of a hovered or pressed row: shown on the row
    /// under the pointer, so the highlight moves without painting. Painted at the first hover.
    lit: Option<Picture>,
    size: [f32; 2],
    hits: Vec<(Hit, [f32; 4])>,
    /// The list row selected with the keyboard: its words are in the selection's ink.
    keyed: Option<usize>,
    /// The close button's hover and press.
    close: (bool, bool),
}

/// The sheets one screen's island paints into.
#[derive(Clone, Copy)]
struct Sheets {
    title: [&'static str; 2],
    main: [&'static str; 2],
    lit: &'static str,
    bang: &'static str,
    share: &'static str,
    highlight: &'static str,
    panels: [&'static str; 3],
}

impl Sheets {
    fn of(output: &str) -> Sheets {
        static NAMES: std::sync::Mutex<Option<HashMap<String, Sheets>>> =
            std::sync::Mutex::new(None);
        let mut names = NAMES.lock().unwrap();
        *names
            .get_or_insert_with(HashMap::new)
            .entry(output.to_string())
            .or_insert_with(|| {
                let leak = |what: &str| -> &'static str {
                    Box::leak(format!("island-{what}-{output}").into_boxed_str())
                };
                Sheets {
                    title: [leak("title-a"), leak("title-b")],
                    main: [leak("a"), leak("b")],
                    lit: leak("lit"),
                    bang: leak("bang"),
                    share: leak("share"),
                    highlight: leak("highlight"),
                    panels: [leak("panel"), leak("bang-panel"), leak("share-panel")],
                }
            })
    }
}

/// One screen's island in motion.
#[derive(Default)]
struct Screen {
    motion: Option<IslandMotion>,
    /// Its shapes as last drawn, and whether its glass answers the pointer (there is glass and
    /// animations are on).
    frame: Option<IslandFrame>,
    live: bool,
    /// The title, which of its two sheets it is in, and the one before it while it fades out.
    title: Option<Built>,
    title_sheet: usize,
    old_title: Option<Built>,
    /// The content shown and the one fading out, by the motion's keys.
    contents: Vec<(u64, Built)>,
    next_key: u64,
    /// The "!" and the share dot, painted once per tone (with glass and without).
    bang: Option<(u8, bool, Picture)>,
    share: Option<(u8, Picture)>,
    /// The list's highlight, painted once per colour and size.
    highlight_picture: Option<((u32, u32, u32), Picture)>,
    last: Option<Duration>,
    moving: bool,
    /// Where things were drawn last, logical from the screen's corner.
    hits: Vec<(Hit, [f32; 4])>,
    /// What the last frame gave, for frame traces: the time it moved by, the island's size,
    /// the content's opacity, how far the side islands are apart, and the opacity of the
    /// strongest picture on the body (title, content or either going) and of the share dot.
    drawn: [f32; 8],
}

/// Every screen's island, and what the user did with it.
#[derive(Default)]
pub struct Island {
    screens: HashMap<String, Screen>,
    /// The error the user closed: it waits as the red "!" until it changes or is fixed.
    pub closed: Option<String>,
    /// The list's highlight: the row picked, and whether by the keyboard (the start row or one
    /// the arrow keys moved to) or by the user's own pointer.
    pub highlight: Highlight,
    /// The row or close button under the user's own pointer (never an agent's, never input
    /// sent over IPC in a real session), and whether its button is held there.
    pub pointer: Option<Hit>,
    pub pressed: bool,
    /// Where that same pointer is while it is on an island (the screen, and logical from its
    /// corner), and the part of the glass its press holds: the resting body or a side island.
    at: Option<(String, [f32; 2])>,
    held: Option<Option<u32>>,
}

impl Island {
    pub fn moving(&self) -> bool {
        self.screens.values().any(|s| s.moving)
    }

    /// The user's own pointer as `part` of the island on `output` feels it.
    fn felt(&self, output: &str) -> impl Fn(Option<u32>) -> Pointer + use<> {
        let at = self.at.as_ref().filter(|a| a.0 == output).map(|a| a.1);
        let held = self.held;
        move |part| match held {
            // A press belongs to the glass it began on.
            Some(h) if h != part => Pointer::default(),
            _ => Pointer {
                at,
                down: held.is_some(),
            },
        }
    }

    /// Tells the glass that the user's pointer or its button changed, so that a press shorter
    /// than a frame counts too; true when something moves because of it.
    fn feel(&mut self) -> bool {
        let mut moving = false;
        for name in self.screens.keys().cloned().collect::<Vec<_>>() {
            let felt = self.felt(&name);
            if let Some(s) = self.screens.get_mut(&name).filter(|s| s.live)
                && let (Some(motion), Some(frame)) = (&mut s.motion, &s.frame)
            {
                moving |= motion.step(frame, felt, 0.0);
            }
        }
        moving
    }

    /// What the island on `output` is at `at` (logical, from the screen's corner).
    pub fn hit(&self, output: &str, at: [f32; 2]) -> Option<Hit> {
        let s = self.screens.get(output)?;
        let inside = |r: &[f32; 4]| {
            at[0] >= r[0] && at[0] < r[0] + r[2] && at[1] >= r[1] && at[1] < r[1] + r[3]
        };
        s.hits.iter().find(|(_, r)| inside(r)).map(|(h, _)| *h)
    }

    /// The content whose rows [`Self::hit`] finds on `output`.
    fn list_drawn(&self, output: &str) -> Option<&Content> {
        let s = self.screens.get(output)?;
        let (key, _) = s.motion.as_ref()?.fades().content?;
        let built = s.contents.iter().find(|c| c.0 == key)?;
        Some(&built.1.key.0)
    }

    /// The last frame of `output`'s island, for frame traces: the time it moved by, its width,
    /// height, content opacity, how far the "!" and the share dot are apart, and the opacity
    /// of what shows on the body and of the dot.
    pub fn drawn(&self, output: &str) -> Option<[f32; 8]> {
        self.screens.get(output).map(|s| s.drawn)
    }
}

/// A picture with its place, opacity and the rectangle it is cut to.
pub type Placed = (Picture, [f32; 4], f32, Option<[f32; 4]>);

/// What the island draws on a screen this frame, logical from the screen's corner.
pub struct IslandView {
    /// Pictures front to back, each with its place, opacity and the rectangle it is cut to.
    pub pictures: Vec<Placed>,
    /// The glass under them with its copy slots, when glass is on; else plain panels (front to
    /// back) with places.
    pub glass: Vec<(Lens, usize)>,
    pub plain: Vec<(Picture, [f32; 4])>,
}

/// `AGENTWM_HEADLESS_NO_ISLAND` hides the island in the headless backend, for tests of glass
/// that lies where it is.
pub fn hidden_for_tests(backend: crate::BackendKind) -> bool {
    static HIDDEN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    backend == crate::BackendKind::Headless
        && *HIDDEN.get_or_init(|| std::env::var_os("AGENTWM_HEADLESS_NO_ISLAND").is_some())
}

/// The copy slot of the glass of the island's body (`None`) or of a side island apart from it,
/// after the switcher's three.
fn slot(part: Option<u32>) -> usize {
    crate::glass::OWN_UI + 3 + part.unwrap_or(0) as usize
}

/// What the island wants to show on a screen: its main content, and whether the "!" and the
/// share dot are beside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Wants {
    pub main: Content,
    pub bang: bool,
    pub share: bool,
}

/// What goes where: a question or handed-over step first, then an open error, a note, and at
/// rest the title. Screens that are not `focused` show only the title. A closed (or covered)
/// error waits beside it as the "!"; the dot is beside it on every screen while one is shared.
pub fn wants(
    focused: bool,
    list: Option<&Content>,
    error: Option<&str>,
    closed: Option<&str>,
    info: Option<&str>,
    share: bool,
    title: Option<String>,
) -> Wants {
    let open_error = error.filter(|e| closed != Some(*e));
    let main = match (focused, list, open_error, info) {
        (true, Some(c), ..) => c.clone(),
        (true, None, Some(e), ..) => Content::Error {
            text: e.to_string(),
        },
        (true, None, None, Some(i)) => Content::Info {
            text: i.to_string(),
        },
        _ => Content::Rest { title },
    };
    let bang = focused && error.is_some() && !matches!(main, Content::Error { .. });
    Wants { main, bang, share }
}

fn text(t: &str, style: Style, colour: Colour) -> Node {
    Node::Text {
        text: t.to_string(),
        style,
        colour,
    }
}

fn mono(size: f32) -> Style {
    let mut s = Style::new(size, 400);
    s.families = [
        "Hack",
        "DejaVu Sans Mono",
        "Noto Sans Mono",
        "Liberation Mono",
    ]
    .map(String::from)
    .to_vec();
    s
}

fn width(own: &mut OwnUi, t: &str, style: &Style) -> f32 {
    own.measure(&text(t, style.clone(), Colour::TEXT))[0]
}

/// `t` cut to fit `max` wide, with an ellipsis where it was cut.
pub fn truncate(own: &mut OwnUi, t: &str, style: &Style, max: f32) -> String {
    if width(own, t, style) <= max {
        return t.to_string();
    }
    let chars: Vec<char> = t.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if width(own, &s, style) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_string()
        + "…"
}

/// `t` in lines no wider than `max`, broken at spaces where it can, else between letters.
fn wrap(own: &mut OwnUi, t: &str, style: &Style, max: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in t.lines() {
        let mut line = String::new();
        for word in para.split_inclusive(' ') {
            let joined = format!("{line}{word}");
            if line.is_empty() || width(own, joined.trim_end(), style) <= max {
                line = joined;
            } else {
                out.push(line.trim_end().to_string());
                line = word.to_string();
            }
            while width(own, line.trim_end(), style) > max && line.chars().count() > 1 {
                let mut head = String::new();
                for c in line.chars() {
                    head.push(c);
                    if width(own, &head, style) > max && head.chars().count() > 1 {
                        head.pop();
                        break;
                    }
                }
                let rest = line[head.len()..].to_string();
                out.push(head);
                line = rest;
            }
        }
        out.push(line.trim_end().to_string());
    }
    out
}

fn disc(label: &str, fill: [f32; 3], d: f32) -> Node {
    Node::PlainButton {
        id: 0x4953_0001,
        label: label.into(),
        size: [d, d],
        fill,
        text: [1.0; 3],
        style: Style::new(d * 0.55, 700),
    }
}

fn dot() -> Node {
    Node::Fill {
        size: [8.0, 8.0],
        radius: 4.0,
        colour: RED,
    }
}

/// A row `h` high padded `pad` across, its children centred down it.
fn pill_row(children: Vec<Node>, h: f32, pad: f32, gap: f32) -> Node {
    let mut all = vec![Node::Space { size: [0.0, h] }];
    all.extend(children);
    Node::Row {
        children: all,
        gap,
        pad: [0.0, pad, 0.0, pad],
        align: Align::Center,
    }
}

/// `child` centred in a box `size` big.
fn centred(child: Node, size: [f32; 2], own: &mut OwnUi) -> Node {
    let [w, h] = own.measure(&child);
    let (x, y) = (
        ((size[0] - w) / 2.0).max(0.0),
        ((size[1] - h) / 2.0).max(0.0),
    );
    Node::Row {
        children: vec![child],
        gap: 0.0,
        pad: [y, size[0] - w - x, size[1] - h - y, x],
        align: Align::Center,
    }
}

/// The node for `content` at most `max_w` wide (the screen's room), with its controls' places
/// from its corner, and its size.
fn node(own: &mut OwnUi, content: &Content, max_w: f32) -> (Node, Hits, [f32; 2]) {
    let mut hits = Vec::new();
    let node = match content {
        Content::Rest { title: None } => Node::Space {
            size: [EMPTY_W, REST_H],
        },
        Content::Rest { title: Some(t) } => {
            let style = text_style(ts::CALLOUT, 600);
            let t = truncate(own, t, &style, TITLE_MAX.min(max_w - 2.0 * TITLE_PAD));
            let words = text(&t, style, Colour::TEXT);
            let w = own.measure(&words)[0] + 2.0 * TITLE_PAD;
            if w < EMPTY_W {
                centred(words, [EMPTY_W, REST_H], own)
            } else {
                pill_row(vec![words], REST_H, TITLE_PAD, 0.0)
            }
        }
        Content::Info { text: t } => {
            let style = text_style(ts::BODY, 500);
            let room = NOTE_MAX.min(max_w) - 32.0 - 22.0 - 10.0;
            let lines: Vec<Node> = wrap(own, t, &style, room)
                .into_iter()
                .take(3)
                .map(|l| text(&l, style.clone(), Colour::TEXT))
                .collect();
            Node::Row {
                children: vec![
                    Node::Space { size: [0.0, 48.0] },
                    disc("i", GREEN, 22.0),
                    Node::Column {
                        children: lines,
                        gap: 2.0,
                        pad: [0.0; 4],
                        align: Align::Start,
                    },
                ],
                gap: 10.0,
                pad: [8.0, 18.0, 8.0, 14.0],
                align: Align::Center,
            }
        }
        Content::Error { text: t } => error_node(own, t, max_w, &mut hits),
        Content::Question {
            agent,
            what,
            reason,
        } => {
            let mut body = format!("{what}.");
            if !reason.is_empty() {
                body.push_str(&format!("\nGerekçesi: {reason}"));
            }
            list_node(
                own,
                &format!("{agent} ajanı izin istiyor"),
                &body,
                &QUESTION_ROWS,
                max_w,
            )
        }
        Content::HandOver { agent, text: t } => list_node(
            own,
            &format!("{agent} ajanı bunu senin yapmanı istiyor:"),
            t,
            &HAND_OVER_ROWS,
            max_w,
        ),
    };
    let rows = own.list_places(&node).into_iter().enumerate();
    hits.extend(rows.map(|(i, r)| (Hit::Row(i), r)));
    let size = own.measure(&node).map(f32::ceil);
    (node, hits, size)
}

/// A config error: the red "!" (the one that parts as a droplet once it is closed), the
/// error's first line and the rest as the kit's body text, and a close button.
fn error_node(own: &mut OwnUi, t: &str, max_w: f32, hits: &mut Hits) -> Node {
    let max = ERROR_MAX.min(max_w);
    let mut lines = t.lines().skip_while(|l| l.trim().is_empty());
    let title = lines.next().unwrap_or_default().trim().to_string();
    let body: Vec<&str> = lines.collect();
    let title_style = text_style(ts::BODY, 600);
    let body_style = mono(agentwm_ui::ts::SUBHEADLINE.size);
    // Left: 14 + icon 24 + 10; right: 10 + close 22 + 12.
    let room = max - 48.0 - 44.0;
    let mut rows: Vec<Node> = wrap(own, &title, &title_style, room)
        .into_iter()
        .map(|l| text(&l, title_style.clone(), Colour::TEXT))
        .collect();
    let mut body_lines = if body.is_empty() {
        Vec::new()
    } else {
        wrap(own, &body.join("\n"), &body_style, room)
    };
    if body_lines.len() > MAX_LINES {
        body_lines.truncate(MAX_LINES);
        body_lines.push("…".into());
    }
    rows.extend(body_lines.into_iter().map(|l| Node::Dim {
        alpha: SECONDARY_DIM,
        child: Box::new(text(
            if l.is_empty() { " " } else { &l },
            body_style.clone(),
            Colour::TEXT,
        )),
    }));
    let words = Node::Column {
        children: rows,
        gap: 2.0,
        pad: [0.0; 4],
        align: Align::Start,
    };
    let [ww, wh] = own.measure(&words);
    let w = (48.0 + ww + 44.0).clamp(300.0, max).ceil();
    let h = (wh + 28.0).max(48.0).ceil();
    hits.push((Hit::Close, [w - 12.0 - 22.0 - 6.0, 7.0, 34.0, 34.0]));
    // A flat icon button: glass is never put on glass.
    let close = agentwm_ui::icon_button(CLOSE_ID, agentwm_ui::Icon::Close, 22.0, Colour::TEXT);
    Node::Row {
        children: vec![
            Node::Space { size: [0.0, h] },
            Node::Apart {
                children: vec![
                    Node::Row {
                        children: vec![disc("!", RED, 24.0), words],
                        gap: 10.0,
                        pad: [12.0, 0.0, 14.0, 14.0],
                        align: Align::Start,
                    },
                    Node::Column {
                        children: vec![close],
                        gap: 0.0,
                        pad: [13.0, 12.0, 0.0, 0.0],
                        align: Align::Start,
                    },
                ],
                length: w,
                vertical: false,
                align: Align::Start,
            },
        ],
        gap: 0.0,
        pad: [0.0; 4],
        align: Align::Start,
    }
}

/// A question or handed-over step: its title and words on top, then the library's select list
/// with a row for each answer and the key that picks it. The list answers nothing itself.
fn list_node(own: &mut OwnUi, title: &str, body: &str, rows: &[(&str, &str)], max_w: f32) -> Node {
    let w = LIST_W.min(max_w);
    let inner = w - 2.0 * (LIST_PAD + 8.0);
    let title_style = text_style(ts::BODY, 600);
    let body_style = text_style(ts::CALLOUT, 400);
    let mut head: Vec<Node> = wrap(own, title, &title_style, inner)
        .into_iter()
        .map(|l| text(&l, title_style.clone(), Colour::TEXT))
        .collect();
    head.push(Node::Space { size: [0.0, 2.0] });
    for l in wrap(own, body, &body_style, inner).into_iter().take(6) {
        head.push(Node::Dim {
            alpha: SECONDARY_DIM,
            child: Box::new(Node::Line {
                text: if l.is_empty() { " ".into() } else { l },
                style: body_style.clone(),
                colour: Colour::TEXT,
                height: 18.0,
            }),
        });
    }
    let mut header = Node::Column {
        children: head,
        gap: 2.0,
        pad: [16.0, LIST_PAD + 8.0, 10.0, LIST_PAD + 8.0],
        align: Align::Start,
    };
    // The list starts on a whole pixel, so its words and its highlight's picture agree.
    let tall = own.measure(&header)[1];
    if let Node::Column { pad, .. } = &mut header {
        pad[2] += tall.ceil() - tall;
    }
    Node::Column {
        children: vec![
            Node::Space { size: [w, 0.0] },
            header,
            Node::Column {
                children: vec![answers(rows, w - 2.0 * LIST_PAD)],
                gap: 0.0,
                pad: [0.0, LIST_PAD, LIST_PAD, LIST_PAD],
                align: Align::Start,
            },
        ],
        gap: 0.0,
        pad: [0.0; 4],
        align: Align::Start,
    }
}

/// `rows` (an answer and its key each) as the library's list, `width` wide, taking no keys.
fn answers(rows: &[(&str, &str)], width: f32) -> Node {
    let options = rows.iter().map(|(word, key)| SelectOption {
        label: word.to_string(),
        disabled: false,
        hint: Some(key.to_string()),
    });
    select_list(LIST_ID, options.collect(), width, 0, false)
}

/// `content` painted into `sheet`, as wide as keeps it centred on whole pixels of a screen
/// `screen_w` wide.
fn build(
    own: &mut OwnUi,
    sheet: &'static str,
    key: Key,
    screen_w: f32,
    scale: i32,
    keyed: Option<usize>,
    close: (bool, bool),
) -> Built {
    if key.0.is_list() {
        let words = keyed.map_or_else(Highlight::default, |r| Highlight::on(Some(r)));
        own.set_list_highlight(LIST_ID, words, false);
    }
    paint_words(own, sheet, key, screen_w, scale, keyed, close)
}

/// The words of `built`'s list with their hints in the ink of a hovered or pressed row, or none
/// if that is the ink they have.
fn build_lit(
    own: &mut OwnUi,
    sheet: &'static str,
    built: &Built,
    screen_w: f32,
    scale: i32,
) -> Option<Picture> {
    let tokens = Tokens::for_dark(f32::from(built.key.1));
    if tokens.text_secondary_lit == tokens.text_secondary {
        return None;
    }
    own.set_list_highlight(LIST_ID, Highlight::default(), true);
    let key = built.key.clone();
    let lit = paint_words(own, sheet, key, screen_w, scale, None, built.close);
    own.set_list_highlight(LIST_ID, Highlight::default(), false);
    Some(lit.picture)
}

fn paint_words(
    own: &mut OwnUi,
    sheet: &'static str,
    key: Key,
    screen_w: f32,
    scale: i32,
    keyed: Option<usize>,
    close: (bool, bool),
) -> Built {
    let (mut node, hits, mut size) = node(own, &key.0, key.2 as f32);
    if (screen_w - size[0]) as i32 % 2 != 0 {
        node = Node::Row {
            children: vec![node],
            gap: 0.0,
            pad: [0.0, 1.0, 0.0, 0.0],
            align: Align::Start,
        };
        size[0] += 1.0;
    }
    let tone = f32::from(key.1);
    let painted = own.paint(sheet, &node, scale, tone, Tokens::for_dark(tone).page);
    Built {
        key,
        sheet,
        picture: painted.buffer,
        lit: None,
        size,
        hits,
        keyed,
        close,
    }
}

impl State {
    /// The title the island shows at rest on `output`: its focused window's.
    fn island_title(&self, output: &str) -> Option<String> {
        let id = self.workspaces.focused_on(output)?;
        let window = self.windows.get(&id)?;
        let (app_id, title) = window
            .toplevel()
            .map(crate::state::toplevel_names)
            .unwrap_or_default();
        title
            .filter(|t| !t.trim().is_empty())
            .or(app_id)
            .filter(|t| !t.trim().is_empty())
    }

    /// The error shown as a notice, if there is one.
    fn island_error(&self) -> Option<&str> {
        self.notice
            .as_ref()
            .filter(|n| n.kind == crate::notice::NoticeKind::Error)
            .map(|n| n.text.as_str())
    }

    /// What the island wants on `output` now.
    fn island_wants(&mut self, output: &Output, focused: bool) -> Wants {
        let now = self.notice_clock();
        if self.notice.as_ref().is_some_and(|n| n.expired(now)) {
            self.notice = None;
        }
        if self.island_error().is_none() {
            self.island.closed = None;
        }
        let info = self
            .notice
            .as_ref()
            .filter(|n| n.kind != crate::notice::NoticeKind::Error)
            .map(|n| n.text.as_str());
        let share = !self.casts().is_empty();
        let title = self.island_title(&output.name());
        // The list stays on the screen it came up on; the rest follows the focus.
        let list = self.asking.content_on(&output.name());
        let mut wants = wants(
            focused || list.is_some(),
            list,
            self.island_error(),
            self.island.closed.as_deref(),
            info,
            share,
            title,
        );
        wants.bang &= focused;
        wants
    }

    /// The island to draw on `output`, one of the user's screens; `focused` says whether it is
    /// the screen notices show on.
    pub fn island_view(
        &mut self,
        output: &Output,
        scale: i32,
        focused: bool,
    ) -> Option<IslandView> {
        let area = self.space.output_geometry(output)?;
        let screen_w = area.size.w as f32;
        let now = self.anim_now();
        let refresh = output
            .current_mode()
            .map_or(1.0 / 60.0, |m| 1000.0 / m.refresh.max(1000) as f32);
        let glass = cfg!(feature = "glass") && self.config.glass.enabled;
        let settle = !self.config.animations.enabled || !glass;
        let dark = self.config.theme.appearance.dark();
        let ink = u8::from(dark > 0.5);
        let tone = f32::from(ink);
        let max_w = (screen_w - 2.0 * (IslandMotion::GAP + SIDE + 16.0)).max(160.0);
        let name = output.name();
        let title = self.island_title(&name);
        let wants = self.island_wants(output, focused);
        let sheets = Sheets::of(&name);
        // The list's row and the close button under the user's own pointer are pressed while
        // its button is held.
        let pressed = self.island.pressed;
        let on_row = matches!(self.island.pointer, Some(Hit::Row(_)));
        self.island.highlight.pressed = pressed && on_row;
        let over_close = self.island.pointer == Some(Hit::Close);
        let close = (over_close, over_close && pressed);
        let felt = self.island.felt(&name);
        let own = &mut self.own_ui;
        let highlight = &mut self.island.highlight;
        let screen = self.island.screens.entry(name).or_default();
        let key: Key = (wants.main, ink, max_w as u32);
        let list = key.0.is_list();
        let keyed = highlight
            .row
            .filter(|_| list && highlight.reached == Reached::Keyboard);
        let close = if matches!(key.0, Content::Error { .. }) {
            close
        } else {
            (false, false)
        };
        let title_key: Key = (Content::Rest { title }, ink, key.2);
        if screen.title.as_ref().is_none_or(|b| b.key != title_key) {
            let fades = screen.motion.as_mut().is_some_and(|m| m.relabel());
            if fades {
                screen.title_sheet = 1 - screen.title_sheet;
            }
            let sheet = sheets.title[screen.title_sheet];
            let new = build(own, sheet, title_key, screen_w, scale, None, (false, false));
            let old = screen.title.replace(new);
            if fades {
                screen.old_title = old;
            }
        }
        let rest = screen.title.as_ref()?.size;
        // Content that goes now loses its selection, and with it the colour of that row's words:
        // painted once more, on this frame only, before it fades.
        let shown = screen.motion.as_ref().and_then(|m| m.fades().content);
        let going = shown.and_then(|(k, _)| screen.contents.iter_mut().find(|c| c.0 == k));
        if let Some((_, b)) = going
            && b.key != key
            && b.keyed.is_some()
            && !settle
        {
            *b = build(own, b.sheet, b.key.clone(), screen_w, scale, None, b.close);
        }
        let mut content = None;
        if !matches!(key.0, Content::Rest { .. }) {
            let same = shown
                .and_then(|(k, _)| screen.contents.iter().position(|c| c.0 == k))
                .filter(|&i| screen.contents[i].1.key == key);
            // The keys moving the selection, or the pointer coming onto or off the close
            // button, repaint the words in place, without the fade of a new content.
            let stale = same.is_none_or(|i| {
                let b = &screen.contents[i].1;
                b.keyed != keyed || b.close != close
            });
            if stale {
                let sheet = match same {
                    Some(i) => screen.contents[i].1.sheet,
                    None => {
                        screen.next_key += 1;
                        // Not over the picture that still fades out.
                        let stays = screen.motion.as_ref().and_then(|m| m.staying());
                        let stays = screen.contents.iter().find(|c| Some(c.0) == stays);
                        let taken = stays.map(|c| c.1.sheet);
                        sheets.main[usize::from(taken == Some(sheets.main[0]))]
                    }
                };
                own.set_icon_button(CLOSE_ID, close.0, close.1);
                let built = build(own, sheet, key, screen_w, scale, keyed, close);
                match same {
                    Some(i) => screen.contents[i].1 = built,
                    None => screen.contents.push((screen.next_key, built)),
                }
            }
            let i = same.unwrap_or(screen.contents.len() - 1);
            let built = &mut screen.contents[i].1;
            if list && keyed.is_none() && highlight.shown().is_some() && built.lit.is_none() {
                built.lit = build_lit(own, sheets.lit, built, screen_w, scale);
            }
            content = Some((screen.contents[i].0, screen.contents[i].1.size));
        }
        if wants.bang
            && screen
                .bang
                .as_ref()
                .is_none_or(|(i, g, _)| *i != ink || *g != glass)
        {
            // On red glass the "!" alone; without glass a red disc.
            let mark = if glass {
                text("!", text_style(ts::TITLE2, 800), Colour::TEXT)
            } else {
                disc("!", RED, 24.0)
            };
            let node = centred(mark, [SIDE, SIDE], own);
            let painted = own.paint(sheets.bang, &node, scale, 1.0, [0.0; 3]);
            screen.bang = Some((ink, glass, painted.buffer));
        }
        if wants.share && screen.share.as_ref().is_none_or(|(i, _)| *i != ink) {
            let node = centred(dot(), [SIDE, SIDE], own);
            let painted = own.paint(sheets.share, &node, scale, tone, [0.0; 3]);
            screen.share = Some((ink, painted.buffer));
        }
        let mut islets = Vec::new();
        if wants.bang {
            islets.push(IsletWant {
                id: BANG,
                side: Side::Left,
                tint: Some(RED),
            });
        }
        if wants.share {
            islets.push(IsletWant {
                id: SHARE,
                side: Side::Right,
                tint: None,
            });
        }
        // A second picture of the same frame (a screenshot, a screen copy) moves nothing.
        let again = screen.last == Some(now);
        let dt = if again {
            0.0
        } else {
            crate::switcher::refresh_step(&mut screen.last, screen.moving, now, refresh)
        };
        let middle = [screen_w / 2.0, TOP];
        let motion = screen
            .motion
            .get_or_insert_with(|| IslandMotion::new(rest, content, &islets));
        motion.want(rest, content, &islets);
        if settle {
            motion.jump();
            highlight.step(f32::INFINITY);
        } else if dt > 0.0 {
            let shown = motion.frame(middle);
            motion.step(&shown, felt, dt);
            if list {
                highlight.step(dt);
            }
        }
        screen.live = !settle;
        // (A highlight the pointer left fades out.)
        let fading = list
            && highlight.reached == Reached::Pointer
            && !highlight.hovering()
            && highlight.shown().is_some();
        screen.moving = motion.moving() || fading;
        let frame = motion.frame(middle);
        let fades = motion.fades();
        if fades.old_label <= 0.0 {
            screen.old_title = None;
        }
        let used = [fades.content, fades.leaving].map(|f| f.map(|f| f.0));
        screen.contents.retain(|(k, _)| used.contains(&Some(*k)));
        let alpha = fades.content.map_or(fades.label, |c| c.1);
        let islet = |id: u32| frame.islets.iter().find(|i| i.id == id);

        // Content never shows outside the glass: it is cut to the largest rectangle inside the
        // body's rounded outline that keeps its full width and height but for the corners'
        // reach (the corner of this rectangle lies on the corner's arc).
        let clip = {
            let [x, y, w, h] = frame.body;
            let r = frame.radius.min(w / 2.0).min(h / 2.0);
            let inset = r * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
            [x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset]
        };
        // What is painted on glass that is pulled goes along with it. It does not swell with
        // it: the pictures keep their own pixels, so words stay sharp.
        let along = |part: Option<u32>, [x, y, w, h]: [f32; 4]| {
            let [dx, dy] = motion
                .button(part)
                .map_or([0.0; 2], |b| b.transform([x, y, w, h]).0);
            [x + dx, y + dy, w, h]
        };
        let mut pictures = Vec::new();
        let mut hits = Vec::new();
        let mut dot_alpha = 0.0;
        let marks = [
            (BANG, Hit::Bang, screen.bang.as_ref().map(|b| &b.2)),
            (SHARE, Hit::Share, screen.share.as_ref().map(|s| &s.1)),
        ];
        for (id, hit, picture) in marks {
            if let (Some(i), Some(p)) = (islet(id), picture) {
                let rect = i.rect();
                pictures.push((p.clone(), along(Some(id), rect), i.mark_alpha(), None));
                if i.apart {
                    hits.push((hit, rect));
                }
                if id == SHARE {
                    dot_alpha = i.mark_alpha();
                }
            }
        }
        let on_body = pictures.len();
        let place = |b: &Built| {
            let [w, h] = b.size;
            [((screen_w - w) / 2.0).round(), TOP, w, h]
        };
        let shown = |key: Option<u64>| {
            let found = screen.contents.iter().find(|c| Some(c.0) == key);
            found.map(|c| &c.1)
        };
        let built = shown(fades.content.map(|c| c.0));
        let leaving = shown(fades.leaving.map(|c| c.0));
        if let Some(b) = built {
            let lit_row = highlight.shown().filter(|_| list && keyed.is_none());
            let row = lit_row.and_then(|(row, _)| {
                let found = b.hits.iter().find(|(hit, _)| *hit == Hit::Row(row));
                found.map(|(_, [_, y, _, h])| (TOP + y, TOP + y + h))
            });
            let [x, y, w, h] = clip;
            let cut = |from: f32, to: f32| {
                let (from, to) = (from.max(y), to.min(y + h));
                Some([x, from, w, (to - from).max(0.0)])
            };
            let at = place(b);
            if let (Some((top, bottom)), Some(lit)) = (row, &b.lit) {
                pictures.push((lit.clone(), at, alpha, cut(top, bottom)));
                pictures.push((b.picture.clone(), at, alpha, cut(y, top)));
                pictures.push((b.picture.clone(), at, alpha, cut(bottom, y + h)));
            } else {
                pictures.push((b.picture.clone(), at, alpha, Some(clip)));
            }
        }
        if let (Some(b), Some((_, a))) = (leaving, fades.leaving) {
            pictures.push((b.picture.clone(), place(b), a.clamp(0.0, 1.0), Some(clip)));
        }
        let titles = [
            screen.title.as_ref().map(|b| (b, fades.label)),
            screen.old_title.as_ref().map(|b| (b, fades.old_label)),
        ];
        for (b, a) in titles.into_iter().flatten() {
            let (rect, clip) = if frame.resting {
                let [dx, dy, ..] = along(None, frame.body);
                let (dx, dy) = (dx - frame.body[0], dy - frame.body[1]);
                let moved = |[x, y, w, h]: [f32; 4]| [x + dx, y + dy, w, h];
                (moved(place(b)), moved(clip))
            } else {
                (place(b), clip)
            };
            pictures.push((b.picture.clone(), rect, a, Some(clip)));
        }
        if !again {
            let part = |id| islet(id).map_or(0.0, |i| i.part);
            let [_, _, w, h] = frame.body;
            let shown = pictures[on_body..].iter().map(|p| p.2);
            let shown = shown.fold(0.0, f32::max);
            let (bang, dot) = (part(BANG), part(SHARE));
            screen.drawn = [dt, w, h, alpha, bang, dot, shown, dot_alpha];
        }
        let at = built.map_or([0.0; 2], |b| [place(b)[0], TOP]);
        let own_hits: &[(Hit, [f32; 4])] = built.map_or(&[], |b| &b.hits);
        // The list's one highlight, as the library's lists fill it: it moves to its row at once
        // and never leaves the body, LIST_PAD in. It is painted once per colour and size (with
        // the content, not while it grows) and drawn after the words, so it lies under them.
        if let Some((row, _)) = highlight.shown().filter(|_| list)
            && let Some((_, [x, y, w, h])) = own_hits.iter().find(|(hit, _)| *hit == Hit::Row(row))
        {
            let place = [at[0] + x, at[1] + y, *w, *h];
            let inner = design::inset(frame.body, LIST_PAD);
            // Its colour does not wait for the place to show, so growing paints nothing.
            let colour = highlight_fill(highlight, place, place, place, tone, 1.0).map(|f| f.1);
            if let Some(colour) = colour {
                let bits = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
                let [r, g, b] = colour.map(bits);
                let size_key = ((r << 16) | (g << 8) | b, *w as u32, *h as u32);
                let kept = screen.highlight_picture.as_ref();
                if kept.is_none_or(|(k, _)| *k != size_key) {
                    let fill = Node::Fill {
                        size: [*w, *h],
                        radius: design::ROW_RADIUS,
                        colour,
                    };
                    let painted = own.paint(sheets.highlight, &fill, scale, tone, [0.0; 3]);
                    screen.highlight_picture = Some((size_key, painted.buffer));
                }
            }
            if let Some((shown, _, a, _)) =
                highlight_fill(highlight, place, place, inner, tone, alpha)
                && let Some((_, p)) = &screen.highlight_picture
            {
                if shown[2] >= place[2] - 0.01 {
                    pictures.push((p.clone(), place, a, Some(shown)));
                } else {
                    // While the body is narrower than the row, the picture's two ends stand at the ends
                    // of what shows, so its corners stay round without painting it again.
                    let [x, y, w, h] = shown;
                    let half = (x + w / 2.0).round() - x;
                    let end = [x + w - place[2], place[1], place[2], place[3]];
                    let start = [x, place[1], place[2], place[3]];
                    pictures.push((p.clone(), start, a, Some([x, y, half, h])));
                    pictures.push((p.clone(), end, a, Some([x + half, y, w - half, h])));
                }
            }
        }
        if motion.arrived() {
            for (hit, [x, y, w, h]) in own_hits {
                hits.push((*hit, [at[0] + x, at[1] + y, *w, *h]));
            }
        }
        hits.push((Hit::Body, frame.body));

        let mut plain = Vec::new();
        let mut lenses = Vec::new();
        if glass {
            let page = Tokens::for_dark(dark).page;
            let made = motion.lenses(&frame, Material::CLEAR, dark, page);
            lenses.extend(made.into_iter().map(|(part, lens)| (lens, slot(part))));
        } else {
            let look = crate::own_ui::PanelLook::GlassFallback;
            let m = crate::own_ui::PANEL_MARGIN;
            let round = |i: &IsletFrame| (i.rect(), i.r);
            let panels = [
                Some((frame.body, frame.radius)),
                islet(BANG).map(round),
                islet(SHARE).map(round),
            ];
            for (sheet, panel) in sheets.panels.into_iter().zip(panels) {
                if let Some(([x, y, w, h], r)) = panel {
                    let p = own.paint_panel(sheet, [w, h], r, scale, dark, look);
                    plain.push((p.buffer, [x - m, y - m, p.size[0], p.size[1]]));
                }
            }
        }
        screen.hits = hits;
        screen.frame = Some(frame);
        Some(IslandView {
            pictures,
            glass: lenses,
            plain,
        })
    }

    /// The user's own pointer moved to `at` (global logical): the row or close button under it
    /// gets the hover, and the glass that is a button now feels it. Called only for the user's
    /// own seat, and only with input that may answer the island (`may_grant`). Asks for a frame
    /// only when something changes.
    pub fn island_pointer(&mut self, at: Point<f64, Logical>) {
        let on = self.island_at(at);
        // The glass a press holds keeps the pointer past its edge; a pointer that drags
        // something else belongs to that.
        let busy = self.drag.is_some() || self.seat.get_pointer().is_some_and(|p| p.is_grabbed());
        let place = on
            .as_ref()
            .filter(|(_, _, hit)| self.island.held.is_some() || (hit.is_some() && !busy))
            .map(|(name, local, _)| (name.clone(), *local));
        if self.island.at != place {
            self.island.at = place;
            self.redraw_requested |= self.island.feel();
        }
        // The rows of a list that is on its way out are nothing to move onto.
        let under = on.and_then(|(name, _, hit)| match hit? {
            Hit::Row(_) if self.island.list_drawn(&name) != self.asking.content() => None,
            hit => matches!(hit, Hit::Row(_) | Hit::Close).then_some(hit),
        });
        if under == self.island.pointer {
            return;
        }
        self.island.pointer = under;
        self.island.highlight.pointer(match under {
            Some(Hit::Row(r)) => Some(r),
            _ => None,
        });
        self.redraw_requested = true;
    }

    /// Which of the user's screens `at` (global logical) is on, where on it, and what of its
    /// island is there.
    fn island_at(&self, at: Point<f64, Logical>) -> Option<(String, [f32; 2], Option<Hit>)> {
        let output = self.space.outputs().find(|o| {
            self.space
                .output_geometry(o)
                .is_some_and(|g| g.to_f64().contains(at))
        })?;
        if self.is_agent_output(output) {
            return None;
        }
        let area = self.space.output_geometry(output)?;
        let local = [
            (at.x - area.loc.x as f64) as f32,
            (at.y - area.loc.y as f64) as f32,
        ];
        let name = output.name();
        let hit = self.island.hit(&name, local);
        Some((name, local, hit))
    }

    /// The user's own pointer pressed at `at` (global logical): true when it was on an island,
    /// which takes the press. Called only for the user's own seat.
    pub fn island_click(&mut self, at: Point<f64, Logical>) -> bool {
        let Some((name, local, Some(hit))) = self.island_at(at) else {
            return false;
        };
        // Rows answer only for the list drawn: what is up may have changed since that frame. And
        // only once the user's own pointer moved onto them: one that rests there chose nothing.
        let current = self.island.list_drawn(&name) == self.asking.content()
            && self.island.pointer == Some(hit);
        // Only glass that is a button now is pressed: the body at rest and the side islands.
        let screen = self.island.screens.get(&name);
        let resting = screen.is_some_and(|s| s.frame.as_ref().is_some_and(|f| f.resting));
        self.island.held = match hit {
            Hit::Body if resting => Some(None),
            Hit::Bang => Some(Some(BANG)),
            Hit::Share => Some(Some(SHARE)),
            _ => None,
        };
        self.island.at = Some((name, local));
        self.island.feel();
        self.island.pressed = true;
        self.redraw_requested = true;
        match hit {
            Hit::Close => self.island.closed = self.island_error().map(str::to_string),
            Hit::Bang => self.island.closed = None,
            Hit::Row(i) if current => self.answer_row(i),
            Hit::Row(_) | Hit::Body | Hit::Share => {}
        }
        true
    }

    /// The button the island took is up again.
    pub fn island_release(&mut self) {
        self.island.pressed = false;
        self.island.held = None;
        self.island.feel();
        self.redraw_requested = true;
    }

    /// The user's pointer is no longer the island's (their screen is locked, or they work on an
    /// agent's): no hover and no held press stays on it.
    pub fn island_let_go(&mut self) {
        let over = self.island.pointer.take().is_some();
        if over {
            self.island.highlight.pointer(None);
        }
        let had = self.island.at.take().is_some() | over;
        if had || self.island.held.is_some() || self.island.pressed {
            self.island_release();
        }
    }

    /// The user's Esc while an error is open on the island closes it; true when it did.
    pub fn island_escape(&mut self) -> bool {
        if self.banner_shown() {
            return false;
        }
        let open = self
            .island_error()
            .filter(|t| self.island.closed.as_deref() != Some(*t))
            .map(str::to_string);
        if open.is_none() {
            return false;
        }
        self.island.closed = open;
        self.redraw_requested = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn question() -> Content {
        Content::Question {
            agent: "claude".into(),
            what: "x".into(),
            reason: String::new(),
        }
    }

    #[test]
    fn a_question_takes_the_island_first_and_the_rest_waits_beside_it() {
        let q = question();
        let w = wants(true, Some(&q), Some("bad"), None, None, true, None);
        assert_eq!(w.main, q);
        assert!(w.bang, "the error waits as the \"!\"");
        assert!(w.share);
        // An open error, then a closed one.
        let w = wants(true, None, Some("bad"), None, None, false, None);
        assert!(matches!(w.main, Content::Error { .. }) && !w.bang);
        let w = wants(
            true,
            None,
            Some("bad"),
            Some("bad"),
            None,
            false,
            Some("t".into()),
        );
        assert_eq!(
            w.main,
            Content::Rest {
                title: Some("t".into())
            }
        );
        assert!(w.bang);
        // A different error opens again.
        let w = wants(true, None, Some("worse"), Some("bad"), None, false, None);
        assert!(matches!(w.main, Content::Error { .. }));
        // Sharing changes nothing the island shows: the dot is beside it.
        for (error, info) in [(None, None), (None, Some("ok")), (Some("bad"), None)] {
            let title = || Some("t".to_string());
            let with = wants(true, None, error, None, info, true, title());
            let without = wants(true, None, error, None, info, false, title());
            assert_eq!(with.main, without.main);
            assert!(with.share && !without.share);
        }
        // Another screen: only the title and the dot.
        let w = wants(
            false,
            Some(&q),
            Some("bad"),
            None,
            None,
            false,
            Some("t".into()),
        );
        assert!(matches!(w.main, Content::Rest { .. }) && !w.bang);
        let w = wants(false, Some(&q), None, None, None, true, None);
        assert!(matches!(w.main, Content::Rest { .. }) && w.share);
    }

    #[test]
    fn long_titles_are_cut_with_an_ellipsis_and_short_ones_kept() {
        let mut own = OwnUi::default();
        let style = text_style(ts::CALLOUT, 600);
        assert_eq!(truncate(&mut own, "Terminal", &style, 260.0), "Terminal");
        let long = "a very long window title that goes on and on and on and never ends at all";
        let cut = truncate(&mut own, long, &style, 260.0);
        assert!(cut.ends_with('…') && cut.len() < long.len(), "{cut}");
        assert!(width(&mut own, &cut, &style) <= 260.0);
        let (_, _, size) = node(
            &mut own,
            &Content::Rest {
                title: Some(long.into()),
            },
            1000.0,
        );
        assert!(
            size[0] <= TITLE_MAX + 2.0 * TITLE_PAD + 1.0 && size[1] == REST_H,
            "{size:?}"
        );
        let (_, _, empty) = node(&mut own, &Content::Rest { title: None }, 1000.0);
        assert_eq!(empty, [EMPTY_W, REST_H]);
    }

    #[test]
    fn the_question_lists_its_answers_as_rows_with_their_keys() {
        let mut own = OwnUi::default();
        let (_, hits, size) = node(&mut own, &question(), 1000.0);
        let rows: Vec<_> = hits
            .iter()
            .filter(|(h, _)| matches!(h, Hit::Row(_)))
            .collect();
        assert_eq!(rows.len(), 5);
        assert_eq!(QUESTION_ROWS[QUESTION_START].0, "Bir kez");
        for w in rows.windows(2) {
            assert!(w[1].1[1] > w[0].1[1], "top to bottom");
        }
        let last = rows.last().unwrap().1;
        assert!(last[1] + last[3] <= size[1], "{last:?} in {size:?}");
        assert_eq!(size[0], LIST_W);
    }
}

#[cfg(test)]
mod design_tests {
    use super::*;

    /// The island's rows (words, with the highlight's own picture under them) are, pixel for
    /// pixel, what a program's select list of the same options paints in the same place: the
    /// start row, a hovered and a pressed one, in both appearances.
    #[test]
    fn the_answers_are_drawn_as_every_other_select_list() {
        let step = Content::HandOver {
            agent: "claude".into(),
            text: "x".into(),
        };
        let cases = [
            (tests::question(), &QUESTION_ROWS[..], 3),
            (step, &HAND_OVER_ROWS[..], 1),
        ];
        for (content, answers, other) in cases {
            for (ink, how) in [0, 1]
                .into_iter()
                .flat_map(|i| ["keyed", "hover", "press"].map(|h| (i, h)))
            {
                let tone = f32::from(ink);
                let row = if how == "keyed" { 1 } else { other };
                let mut hl = Highlight::on(Some(row));
                if how != "keyed" {
                    hl.pointer(Some(row));
                    hl.pressed = how == "press";
                }
                let mut own = OwnUi::default();
                let keyed = (how == "keyed").then_some(row);
                let key = (content.clone(), ink, 1000);
                let built = build(&mut own, "words", key, 1000.0, 1, keyed, (false, false));
                let place = |i: usize| built.hits.iter().find(|h| h.0 == Hit::Row(i)).unwrap().1;
                let rect = place(row);
                let (shown, colour, alpha, _) =
                    highlight_fill(&hl, rect, rect, rect, tone, 1.0).unwrap();
                assert_eq!(shown, rect);
                let fill = Node::Fill {
                    size: [rect[2], rect[3]],
                    radius: design::ROW_RADIUS,
                    colour,
                };
                own.paint("fill", &fill, 1, tone, [0.0; 3]);

                // The library's own, moved by its own pointer.
                let mut ui = agentwm_ui::Ui::new(agentwm_ui::Fonts::system());
                let options = answers.iter().map(|(label, hint)| SelectOption {
                    label: label.to_string(),
                    disabled: false,
                    hint: Some(hint.to_string()),
                });
                let first = place(0);
                let list = select_list(9, options.collect(), LIST_W - 2.0 * LIST_PAD, 1, false);
                let lay = |ui: &mut agentwm_ui::Ui| ui.layout(&list, [first[0], first[1]], tone);
                if how != "keyed" {
                    for down in [false, how == "press"] {
                        let items = lay(&mut ui);
                        let at = Some([rect[0] + 40.0, rect[1] + 20.0]);
                        ui.step(&items, Pointer { at, down }, 0.01);
                    }
                }
                let items = lay(&mut ui);
                // The row under the pointer shows the lit words.
                let lit = how != "keyed" && build_lit(&mut own, "lit", &built, 1000.0, 1).is_some();
                let (words, w) = own.pixels("words");
                let lit = if lit { own.pixels("lit").0 } else { words };
                let mut want = vec![[0.0; 4]; words.len()];
                ui.paint(&items, 1.0, &mut want, w);

                let (fill, fill_w) = own.pixels("fill");
                let corner = [rect[0].round() as usize, rect[1].round() as usize];
                let (mut most, mut inked) = (0.0f32, 0);
                for y in first[1] as usize..built.size[1] as usize {
                    for x in 0..w {
                        let on_row = (rect[1]..rect[1] + rect[3]).contains(&(y as f32));
                        let mut p = if on_row { lit } else { words }[y * w + x];
                        let (fx, fy) = (x.wrapping_sub(corner[0]), y.wrapping_sub(corner[1]));
                        if fx < fill_w && fy < fill.len() / fill_w {
                            let under = 1.0 - p[3];
                            let f = fill[fy * fill_w + fx];
                            (0..4).for_each(|i| p[i] += f[i] * alpha * under);
                        }
                        let q = want[y * w + x];
                        inked += usize::from(q[3] > 0.3);
                        (0..4).for_each(|i| most = most.max((p[i] - q[i]).abs()));
                    }
                }
                assert!(inked > 200, "{how} {ink}: {inked} pixels inked");
                assert!(
                    most < 1.5 / 255.0,
                    "{how} {ink}: off by {most}, rows at {first:?}"
                );
            }
        }
    }

    #[test]
    fn the_list_highlight_stays_in_one_row_and_inside_the_body_as_it_grows() {
        let mut own = OwnUi::default();
        let (_, hits, size) = node(&mut own, &tests::question(), 1000.0);
        let rows: Vec<[f32; 4]> = hits
            .iter()
            .filter_map(|(h, r)| matches!(h, Hit::Row(_)).then_some(*r))
            .collect();
        // Rows touch, LIST_PAD in from the sides, and the corner is concentric with theirs.
        for w in rows.windows(2) {
            assert_eq!(w[0][1] + w[0][3], w[1][1]);
        }
        assert_eq!(rows[0][0], LIST_PAD);
        assert_eq!(rows[0][0] + rows[0][2], size[0] - LIST_PAD);
        assert_eq!(
            design::LIST_RADIUS,
            design::concentric(design::ROW_RADIUS, LIST_PAD)
        );
        // On the springs from the resting pill to the list, for every row the keys reach.
        let screen_w = 1280.0;
        let at = [((screen_w - size[0]) / 2.0).round(), TOP];
        let middle = [screen_w / 2.0, TOP];
        let mut motion = IslandMotion::new([EMPTY_W, REST_H], None, &[]);
        motion.want([EMPTY_W, REST_H], Some((1, size)), &[]);
        for frame in 0..200 {
            let shown = motion.frame(middle);
            motion.step(&shown, |_| Pointer::default(), 1.0 / 144.0);
            let body = motion.frame(middle).body;
            let inner = design::inset(body, LIST_PAD);
            for (row, r) in rows.iter().enumerate() {
                let rect = [at[0] + r[0], at[1] + r[1], r[2], r[3]];
                let hl = Highlight::on(Some(row));
                let Some((shown, ..)) = highlight_fill(&hl, rect, rect, inner, 1.0, 1.0) else {
                    continue;
                };
                let within = |a: [f32; 4], b: [f32; 4]| {
                    a[0] >= b[0] - 1e-3
                        && a[1] >= b[1] - 1e-3
                        && a[0] + a[2] <= b[0] + b[2] + 1e-3
                        && a[1] + a[3] <= b[1] + b[3] + 1e-3
                };
                assert!(within(shown, inner), "frame {frame} row {row}");
                assert!(within(shown, rect), "frame {frame} row {row}: one row only");
            }
        }
    }
}
