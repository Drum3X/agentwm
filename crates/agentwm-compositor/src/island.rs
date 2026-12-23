//! The Dynamic Island: one liquid glass island at the top centre of each of the user's screens.
//! At rest it is a small pill with the focused window's title. It grows to show a notice (a
//! note goes back by itself, a config error stays until closed), a list to answer an agent's
//! question or a step handed to the user, and who shares the screen. Things that wait for the
//! island go to small islands beside it: a red "!" on the left for a closed error, the share
//! dot on the right. They part from the island and melt back into it as liquid glass droplets:
//! one glass body whose shapes are melted together (`Lens::blob` for the "!", with a neck that
//! thins and breaks, and `Lens::droplets` for the share dot), the softness of each bridge going
//! to nothing as they part.
//!
//! Everything is painted once on the CPU (`own_ui`) per content; the motion only moves the
//! glass's shapes and the pictures' places and opacity. Light or dark comes from the theme's
//! appearance. The island is drawn by the compositor in front of everything, so no program can
//! cover or imitate it, and only the user's own keyboard and pointer reach it (`input.rs`).

use std::{collections::HashMap, time::Duration};

use agentwm_gfx::design;
use agentwm_gfx::{
    liquid::{Blob, BlobMaterial, Lens, Motion, Spring, popup::morph},
    theme::Tokens,
};
use agentwm_ui::{Align, Colour, Node, Style, text_style, ts};
use smithay::{backend::renderer::element::memory::MemoryRenderBuffer, output::Output};

use crate::{own_ui::OwnUi, state::State};

type Picture = MemoryRenderBuffer;

/// What the island shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// At rest: the focused window's title, if a window is focused.
    Rest { title: Option<String> },
    /// Programs share the screen.
    Share { who: String },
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
/// The largest corner once it grows: concentric with the list's rows LIST_PAD in.
const MAX_RADIUS: f32 = design::LIST_RADIUS;
/// A side island's size (a circle this wide), and the gap it parts to.
const SIDE: f32 = 32.0;
const GAP: f32 = 10.0;
/// How soft the bridge to a side island is while it is close: it stretches into a neck and
/// snaps as the island parts.
const MELT: f32 = 16.0;
/// How wide the neck to the "!" is where it thins.
const NECK: f32 = 10.0;
/// The widest the island grows for a notice and for a question's list.
const NOTE_MAX: f32 = 560.0;
const ERROR_MAX: f32 = 640.0;
const LIST_W: f32 = 400.0;
/// Lines of an error shown at most.
const MAX_LINES: usize = 10;
/// A list row's height and the gap between rows (none: hit areas touch).
const ROW_H: f32 = design::ROW_H;
const ROW_GAP: f32 = design::ROW_GAP;
/// The list's inset from the island's edge: where its highlight sits.
const LIST_PAD: f32 = design::LIST_INSET;

/// The kit's red-600 and green-600, the same in both appearances.
pub const RED: [f32; 3] = Tokens::LIGHT.destructive;
const GREEN: [f32; 3] = [22.0 / 255.0, 163.0 / 255.0, 74.0 / 255.0];

/// The kit's morphing surface springs (`MORPH` in `engine.ts`): it grows along its long side
/// with a little bounce and down critically damped, and shrinks without one.
const GROW_W: Motion = Motion {
    omega: morph::CROSS_SPEED,
    zeta: morph::CROSS_DAMPING + 0.2,
};
const GROW_H: Motion = Motion {
    omega: morph::CROSS_SPEED,
    zeta: morph::OPEN_DAMPING,
};
const SHRINK: Motion = Motion {
    omega: morph::CLOSE_SPEED,
    zeta: 1.0,
};
/// A side island melting back: the morph's swing.
const SPLIT: Motion = Motion {
    omega: morph::SWING_SPEED,
    zeta: morph::SWING_DAMPING,
};

/// The spring a side island moves on: parting on the kit's bud spring (`BUD_OUT`), slow enough
/// that the neck stretches for about 0.15 s before it snaps; melting back on the swing.
fn part(on: bool) -> Motion {
    if on {
        agentwm_gfx::liquid::tokens::springs::BUD_OUT
    } else {
        SPLIT
    }
}
/// How long content that is replaced takes to fade out, seconds.
const FADE_OUT: f32 = morph::CLOSE_FADE;

/// The error's close button, a flat icon button of the kit.
const CLOSE_ID: u32 = 0x4953_0002;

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
    picture: Picture,
    size: [f32; 2],
    hits: Vec<(Hit, [f32; 4])>,
    /// The list row selected with the keyboard and its words' colour.
    white: Option<(usize, [f32; 3])>,
    /// The close button's hover and press.
    close: (bool, bool),
}

/// The sheets one screen's island paints into.
#[derive(Clone, Copy)]
struct Sheets {
    main: [&'static str; 2],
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
                    main: [leak("a"), leak("b")],
                    bang: leak("bang"),
                    share: leak("share"),
                    highlight: leak("highlight"),
                    panels: [leak("panel"), leak("bang-panel"), leak("share-panel")],
                }
            })
    }
}

/// One screen's island in motion.
struct Screen {
    w: Spring,
    h: Spring,
    /// How far the side islands have parted: 0 melted in, 1 apart.
    left: Spring,
    right: Spring,
    left_on: bool,
    right_on: bool,
    /// The content shown, which of the two main sheets it is in, and the one before it while
    /// it fades out (its place and opacity).
    shown: Option<Built>,
    sheet: usize,
    fading: Option<(Built, [f32; 2], f32)>,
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
    /// the content's opacity and how far the side islands are apart.
    drawn: [f32; 6],
}

impl Screen {
    fn new() -> Screen {
        Screen {
            w: Spring::at(EMPTY_W),
            h: Spring::at(REST_H),
            left: Spring::at(0.0),
            right: Spring::at(0.0),
            left_on: false,
            right_on: false,
            shown: None,
            sheet: 0,
            fading: None,
            bang: None,
            share: None,
            highlight_picture: None,
            last: None,
            moving: true,
            hits: Vec::new(),
            drawn: [0.0; 6],
        }
    }
}

/// Every screen's island, and what the user did with it.
#[derive(Default)]
pub struct Island {
    screens: HashMap<String, Screen>,
    /// The error the user closed: it waits as the red "!" until it changes or is fixed.
    pub closed: Option<String>,
    /// The list row picked, and whether it is a keyboard selection (the start row or one the
    /// arrow keys moved to): then it is the neutral selection.
    pub highlight: usize,
    pub keyed: bool,
    /// The row or close button under the user's own pointer (never an agent's, never input
    /// sent over IPC in a real session), and whether its button is held there.
    pub pointer: Option<Hit>,
    pub pressed: bool,
}

impl Island {
    pub fn moving(&self) -> bool {
        self.screens.values().any(|s| s.moving)
    }

    /// What the island on `output` is at `at` (logical, from the screen's corner).
    pub fn hit(&self, output: &str, at: [f32; 2]) -> Option<Hit> {
        let s = self.screens.get(output)?;
        let inside = |r: &[f32; 4]| {
            at[0] >= r[0] && at[0] < r[0] + r[2] && at[1] >= r[1] && at[1] < r[1] + r[3]
        };
        s.hits.iter().find(|(_, r)| inside(r)).map(|(h, _)| *h)
    }

    /// The last frame of `output`'s island, for frame traces: the time it moved by, its width,
    /// height, content opacity, and how far the "!" and the share dot are apart.
    pub fn drawn(&self, output: &str) -> Option<[f32; 6]> {
        self.screens.get(output).map(|s| s.drawn)
    }
}

/// A picture with its place, opacity and the rectangle it is cut to.
pub type Placed = (Picture, [f32; 4], f32, Option<[f32; 4]>);

/// What the island draws on a screen this frame, logical from the screen's corner.
pub struct IslandView {
    /// Pictures front to back, each with its place, opacity and the rectangle it is cut to.
    pub pictures: Vec<Placed>,
    /// The glass under them, when glass is on; else plain panels (front to back) with places.
    pub glass: Option<Lens>,
    pub plain: Vec<(Picture, [f32; 4])>,
    pub slot: usize,
}

/// `AGENTWM_HEADLESS_NO_ISLAND` hides the island in the headless backend, for tests of glass
/// that lies where it is.
pub fn hidden_for_tests(backend: crate::BackendKind) -> bool {
    static HIDDEN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    backend == crate::BackendKind::Headless
        && *HIDDEN.get_or_init(|| std::env::var_os("AGENTWM_HEADLESS_NO_ISLAND").is_some())
}

/// The copy slot of the island's glass.
pub const SLOT: usize = crate::glass::OWN_UI + 3;

/// What the island wants to show on a screen: its main content, and whether the "!" and the
/// share dot wait beside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Wants {
    pub main: Content,
    pub bang: bool,
    pub share: bool,
}

/// What goes where: a question or handed-over step first, then an open error, a note, the
/// share indicator, and at rest the title. `focused` screens show all of it, others only the
/// share indicator and the title. What waits goes beside: a closed (or covered) error as the
/// "!", sharing as the dot.
pub fn wants(
    focused: bool,
    list: Option<&Content>,
    error: Option<&str>,
    closed: Option<&str>,
    info: Option<&str>,
    share: Option<&str>,
    title: Option<String>,
) -> Wants {
    let open_error = error.filter(|e| closed != Some(*e));
    let main = match (focused, list, open_error, info, share) {
        (true, Some(c), ..) => c.clone(),
        (true, None, Some(e), ..) => Content::Error {
            text: e.to_string(),
        },
        (true, None, None, Some(i), _) => Content::Info {
            text: i.to_string(),
        },
        (_, _, _, _, Some(who)) => Content::Share {
            who: who.to_string(),
        },
        _ => Content::Rest { title },
    };
    let bang = focused && error.is_some() && !matches!(main, Content::Error { .. });
    let share = share.is_some() && !matches!(main, Content::Share { .. });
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
/// `white`: the list row selected with the keyboard (the neutral selection) and its words' colour.
fn node(
    own: &mut OwnUi,
    content: &Content,
    max_w: f32,
    white: Option<(usize, [f32; 3])>,
) -> (Node, Hits, [f32; 2]) {
    let mut hits = Vec::new();
    let node = match content {
        Content::Rest { title: None } => Node::Space {
            size: [EMPTY_W, REST_H],
        },
        Content::Rest { title: Some(t) } => {
            let style = text_style(ts::CALLOUT, 600);
            let t = truncate(own, t, &style, TITLE_MAX.min(max_w - 32.0));
            let words = text(&t, style, Colour::TEXT);
            let w = own.measure(&words)[0] + 32.0;
            if w < EMPTY_W {
                centred(words, [EMPTY_W, REST_H], own)
            } else {
                pill_row(vec![words], REST_H, 16.0, 0.0)
            }
        }
        Content::Share { who } => {
            let style = text_style(ts::CALLOUT, 600);
            let t = truncate(own, who, &style, NOTE_MAX.min(max_w - 48.0));
            pill_row(
                vec![dot(), text(&t, style, Colour::TEXT)],
                REST_H,
                16.0,
                8.0,
            )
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
                white,
                max_w,
                &mut hits,
            )
        }
        Content::HandOver { agent, text: t } => list_node(
            own,
            &format!("{agent} ajanı bunu senin yapmanı istiyor:"),
            t,
            &HAND_OVER_ROWS,
            white,
            max_w,
            &mut hits,
        ),
    };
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
        alpha: 0.7,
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

/// A question's or handed-over step's list as the kit's Select list: its title and words on
/// top, then a row for each answer with the key that picks it.
fn list_node(
    own: &mut OwnUi,
    title: &str,
    body: &str,
    rows: &[(&str, &str)],
    white: Option<(usize, [f32; 3])>,
    max_w: f32,
    hits: &mut Hits,
) -> Node {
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
            alpha: 0.7,
            child: Box::new(Node::Line {
                text: if l.is_empty() { " ".into() } else { l },
                style: body_style.clone(),
                colour: Colour::TEXT,
                height: 18.0,
            }),
        });
    }
    let header = Node::Column {
        children: head,
        gap: 2.0,
        pad: [16.0, LIST_PAD + 8.0, 10.0, LIST_PAD + 8.0],
        align: Align::Start,
    };
    let top = own.measure(&header)[1];
    let label = text_style(ts::BODY, 500);
    let key = text_style(ts::SUBHEADLINE, 500);
    let mut list = Vec::new();
    for (i, (word, keys)) in rows.iter().enumerate() {
        let y = top + i as f32 * (ROW_H + ROW_GAP);
        hits.push((Hit::Row(i), [LIST_PAD, y, w - 2.0 * LIST_PAD, ROW_H]));
        let ink = match white {
            Some((row, c)) if row == i => Colour::Fixed(c),
            _ => Colour::TEXT,
        };
        list.push(Node::Row {
            children: vec![
                Node::Space { size: [0.0, ROW_H] },
                Node::Apart {
                    children: vec![
                        text(word, label.clone(), ink),
                        Node::Dim {
                            alpha: 0.5,
                            child: Box::new(text(keys, key.clone(), ink)),
                        },
                    ],
                    length: w - 2.0 * (LIST_PAD + design::space::M),
                    vertical: false,
                    align: Align::Center,
                },
            ],
            gap: 0.0,
            pad: [
                0.0,
                LIST_PAD + design::space::M,
                0.0,
                LIST_PAD + design::space::M,
            ],
            align: Align::Center,
        });
    }
    Node::Column {
        children: vec![
            Node::Space { size: [w, 0.0] },
            header,
            Node::Column {
                children: list,
                gap: ROW_GAP,
                pad: [0.0, 0.0, LIST_PAD, 0.0],
                align: Align::Start,
            },
        ],
        gap: 0.0,
        pad: [0.0; 4],
        align: Align::Start,
    }
}

fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The island's shapes on a screen this frame: the body and its corner, the "!" circle and the
/// share circle (centre and radius), each with how soft its bridge to the body is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shapes {
    pub body: [f32; 4],
    pub radius: f32,
    pub bang: Option<([f32; 2], f32, f32)>,
    pub share: Option<([f32; 2], f32, f32)>,
}

/// Where the shapes are for an island `w` by `h` on a screen `screen_w` wide, the "!" parted
/// by `left` and the share circle by `right` (0 melted in, 1 apart); None for a side island
/// not shown.
pub fn shapes(screen_w: f32, [w, h]: [f32; 2], left: Option<f32>, right: Option<f32>) -> Shapes {
    let body = [((screen_w - w) / 2.0).round(), TOP, w, h];
    let radius = (h / 2.0).min(MAX_RADIUS);
    let soft = |s: f32| MELT * (1.0 - smoothstep(0.55, 1.0, s));
    let size = |s: f32| SIDE / 2.0 * lerp(0.5, 1.0, s.clamp(0.0, 1.0));
    let cy = TOP + SIDE / 2.0;
    let bang = left.map(|s| {
        let cx = lerp(body[0] + SIDE / 2.0, body[0] - GAP - SIDE / 2.0, s);
        ([cx, cy], size(s), soft(s))
    });
    let share = right.map(|s| {
        let cx = lerp(body[0] + w - SIDE / 2.0, body[0] + w + GAP + SIDE / 2.0, s);
        ([cx, cy], size(s), soft(s))
    });
    Shapes {
        body,
        radius,
        bang,
        share,
    }
}

/// The red glass of the "!" droplet: the island's frosted surface tinted the kit's red, so the
/// whole droplet is red glass rather than a red disc inside clear glass.
pub fn red_glass() -> BlobMaterial {
    BlobMaterial {
        frost: 0.85,
        blur: crate::switcher::PANEL_BLUR,
        bend_curve: crate::switcher::RIM_BEND_CURVE,
        bend_depth: 1.0,
        border_alpha: 0.3,
        border_width: 0.5,
        color: Some(RED),
        saturation: Some(1.4),
        border_shade: 1.0,
    }
}

/// The island's glass: the kit's frosted surface (the Alt-Tab panel's material and gentle rim)
/// for the body, the "!" melted in as a second box of red glass whose neck thins and breaks,
/// and the share circle as a droplet. One lens whose canvas covers every shape.
pub fn glass(shapes: &Shapes, dark: f32) -> Lens {
    let mut lens = crate::switcher::panel_glass(shapes.body, shapes.radius, dark);
    let [bx, by, bw, bh] = shapes.body;
    let centre = [bx + bw / 2.0, by + bh / 2.0];
    // The canvas reaches over every shape, with the room the kit keeps around a surface.
    let pad = lens.cx - bw / 2.0;
    let (mut x0, mut y0, mut x1, mut y1) = (bx, by, bx + bw, by + bh);
    let mut reach = |[cx, cy]: [f32; 2], r: f32| {
        x0 = x0.min(cx - r);
        y0 = y0.min(cy - r);
        x1 = x1.max(cx + r);
        y1 = y1.max(cy + r);
    };
    if let Some((c, r, k)) = shapes.bang {
        reach(c, r);
        // The neck lies between the droplet's right edge and the body's left one: it thins to
        // a thread there before it breaks.
        let neck = (bx + c[0] + r) / 2.0 - centre[0];
        lens.blob = Some(Blob {
            x: c[0] - centre[0],
            y: c[1] - centre[1],
            hx: r,
            hy: r,
            r,
            k: k.max(0.01),
            neck: Some([neck, NECK]),
            fade: None,
            material: Some(red_glass()),
        });
    }
    if let Some((c, r, k)) = shapes.share {
        reach(c, r);
        lens.droplets
            .push([c[0] - centre[0], c[1] - centre[1], r, k.max(0.01)]);
    }
    lens.left = x0 - pad;
    lens.top = y0 - pad;
    lens.width = x1 - x0 + 2.0 * pad;
    lens.height = y1 - y0 + 2.0 * pad;
    lens.cx = centre[0] - lens.left;
    lens.cy = centre[1] - lens.top;
    lens
}
/// Where row `row`'s highlight is drawn for a content placed at `at` in an island whose body
/// is `body`: the row's place, and the part of it that may show (inside that row, and inside
/// the body LIST_PAD in). None when nothing of it shows.
pub fn highlight_place(
    rows: &[[f32; 4]],
    row: usize,
    at: [f32; 2],
    body: [f32; 4],
) -> Option<([f32; 4], [f32; 4])> {
    let r = rows.get(row)?;
    let rect = [at[0] + r[0], at[1] + r[1], r[2], r[3]];
    let shown = design::clip_highlight(rect, rect, design::inset(body, LIST_PAD))?;
    Some((rect, shown))
}

/// The new content shows as the island reaches its size: its opacity when the island is `w`
/// by `h` on its way to `target`.
pub fn content_alpha([w, h]: [f32; 2], [tw, th]: [f32; 2]) -> f32 {
    let off = ((w - tw).abs() / tw.max(1.0)).max((h - th).abs() / th.max(1.0));
    1.0 - smoothstep(0.0, 0.2, off)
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
        let share = self.sharing_text();
        let title = self.island_title(&output.name());
        wants(
            focused,
            self.asking.content(),
            self.island_error(),
            self.island.closed.as_deref(),
            info,
            share.as_deref(),
            title,
        )
    }

    /// The island to draw on `output`, one of the user's screens; `focused` says whether it is
    /// the screen notices and questions show on.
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
        let max_w = (screen_w - 2.0 * (GAP + SIDE + 16.0)).max(160.0);
        let wants = self.island_wants(output, focused);
        let name = output.name();
        let sheets = Sheets::of(&name);
        let highlight = self.island.highlight;
        let selection = Tokens::for_dark(tone);
        // The row the user's own pointer is over, while the keys have not moved the highlight
        // since; and the close button under it, pressed while the button is held.
        let pressed = self.island.pressed;
        let hover = match self.island.pointer {
            Some(Hit::Row(r)) if !self.island.keyed => Some(r),
            _ => None,
        };
        let over_close = self.island.pointer == Some(Hit::Close);
        let close = (over_close, over_close && pressed);
        let own = &mut self.own_ui;
        let screen = self.island.screens.entry(name).or_insert_with(Screen::new);
        let key: Key = (wants.main, ink, max_w as u32);
        let white =
            (self.island.keyed && key.0.is_list()).then_some((highlight, selection.selection_text));
        let close = if matches!(key.0, Content::Error { .. }) {
            close
        } else {
            (false, false)
        };
        let changed = screen.shown.as_ref().is_none_or(|b| b.key != key);
        // The keys moving the selection, or the pointer coming onto or off the close button,
        // repaint the words in place, without the fade of a new content.
        let rewhite = !changed
            && screen
                .shown
                .as_ref()
                .is_some_and(|b| b.white != white || b.close != close);
        if changed || rewhite {
            let next = 1 - screen.sheet;
            own.set_icon_button(CLOSE_ID, close.0, close.1);
            let (node, hits, size) = node(own, &key.0, max_w, white);
            let painted = own.paint(
                sheets.main[next],
                &node,
                scale,
                tone,
                Tokens::for_dark(tone).page,
            );
            if changed && let Some(old) = screen.shown.take() {
                let at = [((screen_w - old.size[0]) / 2.0).round(), TOP];
                screen.fading = Some((old, at, screen.drawn[3]));
            }
            screen.shown = Some(Built {
                key,
                picture: painted.buffer,
                size,
                hits,
                white,
                close,
            });
            screen.sheet = next;
            screen.moving = true;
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
        if wants.bang != screen.left_on || wants.share != screen.right_on {
            screen.moving = true;
        }
        screen.left_on = wants.bang;
        screen.right_on = wants.share;
        let built = screen.shown.clone()?;
        // A second picture of the same frame (a screenshot, a screen copy) moves nothing.
        let again = screen.last == Some(now);
        let dt = if again {
            0.0
        } else {
            crate::switcher::refresh_step(&mut screen.last, screen.moving, now, refresh)
        };
        let [tw, th] = built.size;
        if settle {
            screen.w = Spring::at(tw);
            screen.h = Spring::at(th);
            screen.left = Spring::at(f32::from(u8::from(screen.left_on)));
            screen.right = Spring::at(f32::from(u8::from(screen.right_on)));
            screen.fading = None;
            screen.moving = false;
        } else if dt > 0.0 {
            let growing = tw * th > screen.w.x * screen.h.x;
            let (mw, mh) = if growing {
                (GROW_W, GROW_H)
            } else {
                (SHRINK, SHRINK)
            };
            let mut moving = screen.w.step(tw, mw, dt);
            moving |= screen.h.step(th, mh, dt);
            moving |= screen.left.step(
                f32::from(u8::from(screen.left_on)),
                part(screen.left_on),
                dt,
            );
            moving |= screen.right.step(
                f32::from(u8::from(screen.right_on)),
                part(screen.right_on),
                dt,
            );
            if let Some((_, _, a)) = &mut screen.fading {
                *a -= dt / FADE_OUT;
                if *a <= 0.0 {
                    screen.fading = None;
                } else {
                    moving = true;
                }
            }
            screen.moving = moving;
        }
        let (w, h) = (screen.w.x.max(SIDE), screen.h.x.max(REST_H * 0.8));
        let alpha = content_alpha([w, h], [tw, th]);
        let left = (screen.left_on || screen.left.x > 0.002).then_some(screen.left.x);
        let right = (screen.right_on || screen.right.x > 0.002).then_some(screen.right.x);
        let shapes = shapes(screen_w, [w, h], left, right);
        if !again {
            screen.drawn = [dt, w, h, alpha, screen.left.x, screen.right.x];
        }

        // Content never shows outside the glass: it is cut to the largest rectangle inside the
        // body's rounded outline that keeps its full width and height but for the corners'
        // reach (the corner of this rectangle lies on the corner's arc).
        let clip = {
            let [x, y, w, h] = shapes.body;
            let r = shapes.radius.min(w / 2.0).min(h / 2.0);
            let inset = r * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
            [x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset]
        };
        let mut pictures = Vec::new();
        let mut hits = Vec::new();
        let side = |s: f32, ([cx, cy], r, _): ([f32; 2], f32, f32)| {
            let d = SIDE * r / (SIDE / 2.0);
            ([cx - d / 2.0, cy - d / 2.0, d, d], smoothstep(0.6, 1.0, s))
        };
        if let (Some(b), Some((_, _, p))) = (shapes.bang, &screen.bang) {
            let s = screen.left.x.clamp(0.0, 1.0);
            let (rect, a) = side(s, b);
            pictures.push((p.clone(), rect, a, None));
            if screen.left_on && s > 0.9 {
                hits.push((Hit::Bang, rect));
            }
        }
        if let (Some(b), Some((_, p))) = (shapes.share, &screen.share) {
            let s = screen.right.x.clamp(0.0, 1.0);
            let (rect, a) = side(s, b);
            pictures.push((p.clone(), rect, a, None));
            if screen.right_on && s > 0.9 {
                hits.push((Hit::Share, rect));
            }
        }
        let at = [((screen_w - tw) / 2.0).round(), TOP];
        pictures.push((
            built.picture.clone(),
            [at[0], at[1], tw, th],
            alpha,
            Some(clip),
        ));
        if let Some((old, old_at, a)) = &screen.fading {
            pictures.push((
                old.picture.clone(),
                [old_at[0], old_at[1], old.size[0], old.size[1]],
                a.clamp(0.0, 1.0),
                Some(clip),
            ));
        }
        let rows: Vec<[f32; 4]> = built
            .hits
            .iter()
            .filter_map(|(h, r)| matches!(h, Hit::Row(_)).then_some(*r))
            .collect();
        let shown_row = white.map(|(r, _)| r).or(hover);
        if let Some(index) = shown_row
            && let Some(row) = rows.get(index)
        {
            // The one highlighted row: the neutral selection where the list starts and where the
            // keys move it, the hover under the user's pointer (stronger while pressed), gone once
            // the pointer left. It moves to its row at once and never leaves the body,
            // LIST_PAD in. It is painted once per colour and size (with the content, not
            // while it grows) and drawn after the words, so it lies under them.
            let (colour, opacity) = if white.is_some() {
                (selection.selection, 1.0)
            } else {
                let tokens = Tokens::for_dark(tone);
                let t = if pressed {
                    tokens.highlight_pressed()
                } else {
                    tokens.highlight
                };
                (t.color, t.alpha)
            };
            let bits = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
            let colour_key = (bits(colour[0]) << 16) | (bits(colour[1]) << 8) | bits(colour[2]);
            let size_key = (colour_key, row[2] as u32, row[3] as u32);
            if screen
                .highlight_picture
                .as_ref()
                .is_none_or(|(k, _)| *k != size_key)
            {
                let fill = Node::Fill {
                    size: [row[2], row[3]],
                    radius: design::ROW_RADIUS,
                    colour,
                };
                let painted = own.paint(sheets.highlight, &fill, scale, tone, [0.0; 3]);
                screen.highlight_picture = Some((size_key, painted.buffer));
            }
            if let Some((rect, shown)) = highlight_place(&rows, index, at, shapes.body)
                && let Some((_, p)) = &screen.highlight_picture
            {
                pictures.push((p.clone(), rect, alpha * opacity, Some(shown)));
            }
        }
        if alpha > 0.5 {
            for (hit, [x, y, w, h]) in &built.hits {
                hits.push((*hit, [at[0] + x, at[1] + y, *w, *h]));
            }
        }
        hits.push((Hit::Body, shapes.body));
        screen.hits = hits;

        let mut plain = Vec::new();
        let lens = if glass {
            Some(self::glass(&shapes, dark))
        } else {
            let look = crate::own_ui::PanelLook::GlassFallback;
            let m = crate::own_ui::PANEL_MARGIN;
            let [x, y, w, h] = shapes.body;
            let p = own.paint_panel(sheets.panels[0], [w, h], shapes.radius, scale, dark, look);
            plain.push((p.buffer, [x - m, y - m, p.size[0], p.size[1]]));
            for (i, c) in [(1, shapes.bang), (2, shapes.share)] {
                if let Some(([cx, cy], r, _)) = c {
                    let p =
                        own.paint_panel(sheets.panels[i], [2.0 * r, 2.0 * r], r, scale, dark, look);
                    plain.push((p.buffer, [cx - r - m, cy - r - m, p.size[0], p.size[1]]));
                }
            }
            None
        };
        Some(IslandView {
            pictures,
            glass: lens,
            plain,
            slot: SLOT,
        })
    }

    /// The user's own pointer moved to `at` (global logical): the row or close button under it
    /// gets the hover. Called only for the user's own seat, and only with input that may
    /// answer the island (`may_grant`). Asks for a frame only when what is under it changed.
    pub fn island_pointer(&mut self, at: smithay::utils::Point<f64, smithay::utils::Logical>) {
        let under = self
            .island_hit_at(at)
            .filter(|h| matches!(h, Hit::Row(_) | Hit::Close));
        if under == self.island.pointer {
            return;
        }
        self.island.pointer = under;
        if let Some(Hit::Row(r)) = under {
            self.island.highlight = r;
            self.island.keyed = false;
        }
        self.redraw_requested = true;
    }

    /// What of an island on one of the user's screens is at `at` (global logical).
    fn island_hit_at(
        &self,
        at: smithay::utils::Point<f64, smithay::utils::Logical>,
    ) -> Option<Hit> {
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
        self.island.hit(&output.name(), local)
    }

    /// The user's own pointer pressed at `at` (global logical): true when it was on an island,
    /// which takes the press. Called only for the user's own seat.
    pub fn island_click(
        &mut self,
        at: smithay::utils::Point<f64, smithay::utils::Logical>,
    ) -> bool {
        let Some(hit) = self.island_hit_at(at) else {
            return false;
        };
        self.island.pressed = true;
        self.redraw_requested = true;
        match hit {
            Hit::Close => self.island.closed = self.island_error().map(str::to_string),
            Hit::Bang => self.island.closed = None,
            Hit::Row(i) => self.answer_row(i),
            Hit::Body | Hit::Share => {}
        }
        true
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
        let w = wants(true, Some(&q), Some("bad"), None, None, Some("obs"), None);
        assert_eq!(w.main, q);
        assert!(w.bang, "the error waits as the \"!\"");
        assert!(w.share);
        // An open error, then a closed one.
        let w = wants(true, None, Some("bad"), None, None, None, None);
        assert!(matches!(w.main, Content::Error { .. }) && !w.bang);
        let w = wants(
            true,
            None,
            Some("bad"),
            Some("bad"),
            None,
            None,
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
        let w = wants(true, None, Some("worse"), Some("bad"), None, None, None);
        assert!(matches!(w.main, Content::Error { .. }));
        // Sharing alone widens the island; a note puts it beside.
        let w = wants(true, None, None, None, None, Some("obs"), None);
        assert!(matches!(w.main, Content::Share { .. }) && !w.share);
        let w = wants(true, None, None, None, Some("ok"), Some("obs"), None);
        assert!(matches!(w.main, Content::Info { .. }) && w.share);
        // Another screen: only sharing and the title.
        let w = wants(
            false,
            Some(&q),
            Some("bad"),
            None,
            None,
            None,
            Some("t".into()),
        );
        assert!(matches!(w.main, Content::Rest { .. }) && !w.bang);
        let w = wants(false, Some(&q), None, None, None, Some("obs"), None);
        assert!(matches!(w.main, Content::Share { .. }));
    }

    #[test]
    fn a_side_island_starts_inside_the_island_and_parts_to_a_gap_with_its_neck_gone() {
        let melted = shapes(1280.0, [200.0, 32.0], Some(0.0), Some(0.0));
        let b = melted.body;
        let ([cx, _], r, k) = melted.bang.unwrap();
        assert!(cx - r >= b[0] && k == MELT, "inside and melted: {melted:?}");
        let ([cx, _], r, _) = melted.share.unwrap();
        assert!(cx + r <= b[0] + b[2] + 0.01);
        let apart = shapes(1280.0, [200.0, 32.0], Some(1.0), Some(1.0));
        let ([cx, _], r, k) = apart.bang.unwrap();
        assert!(
            (b[0] - (cx + r) - GAP).abs() < 0.01 && k < 0.01,
            "{apart:?}"
        );
        let ([cx, _], r, k) = apart.share.unwrap();
        assert!((cx - r - (b[0] + b[2]) - GAP).abs() < 0.01 && k < 0.01);
        // On the way the bridge is still there, softer.
        let mid = shapes(1280.0, [200.0, 32.0], Some(0.8), None);
        let (_, _, k) = mid.bang.unwrap();
        assert!(k > 0.0 && k < MELT);
    }

    #[test]
    fn the_glass_reaches_over_every_shape_and_the_bang_is_red_glass() {
        let s = shapes(1280.0, [300.0, 48.0], Some(1.0), Some(1.0));
        for dark in [0.0, 1.0] {
            let lens = glass(&s, dark);
            let [bx, by, bw, bh] = s.body;
            assert!((lens.left + lens.cx - (bx + bw / 2.0)).abs() < 0.01);
            assert!((lens.top + lens.cy - (by + bh / 2.0)).abs() < 0.01);
            assert!((lens.hx - bw / 2.0).abs() < 0.01 && (lens.hy - bh / 2.0).abs() < 0.01);
            let ([cx, _], r, _) = s.bang.unwrap();
            assert!(lens.left <= cx - r);
            let ([cx, _], r, _) = s.share.unwrap();
            assert!(lens.left + lens.width >= cx + r);
            assert_eq!(lens.droplets.len(), 1);
            let blob = lens.blob.unwrap();
            let m = blob.material.unwrap();
            assert_eq!(m.color, Some(RED));
            assert!(m.frost > 0.8, "red through and through");
            assert!(blob.neck.is_some());
            // The gentle rim of the Alt-Tab panel.
            let r = lens.refraction.unwrap();
            assert_eq!(r.radial, crate::switcher::RIM_RADIAL);
            assert_eq!(r.refract, crate::switcher::RIM_REFRACT);
            assert_eq!(lens.tune.bend_curve, crate::switcher::RIM_BEND_CURVE);
            // The page's tone does not wash the red out.
            let mut toned = lens.clone();
            toned.on_page_eased([1.0; 3], 1.0);
            assert_eq!(toned.blob.unwrap().material.unwrap().color, Some(RED));
        }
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
            None,
        );
        assert!(
            size[0] <= TITLE_MAX + 32.0 + 1.0 && size[1] == REST_H,
            "{size:?}"
        );
        let (_, _, empty) = node(&mut own, &Content::Rest { title: None }, 1000.0, None);
        assert_eq!(empty, [EMPTY_W, REST_H]);
    }

    #[test]
    fn the_question_lists_its_answers_as_rows_with_their_keys() {
        let mut own = OwnUi::default();
        let (_, hits, size) = node(&mut own, &question(), 1000.0, None);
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

    #[test]
    fn content_shows_only_as_the_island_reaches_its_size() {
        assert_eq!(content_alpha([400.0, 300.0], [400.0, 300.0]), 1.0);
        assert_eq!(content_alpha([100.0, 32.0], [400.0, 300.0]), 0.0);
        assert!(content_alpha([380.0, 290.0], [400.0, 300.0]) > 0.5);
    }
}

#[cfg(test)]
mod design_tests {
    use super::*;

    #[test]
    fn the_list_highlight_stays_in_one_row_and_inside_the_body_as_it_grows() {
        let mut own = OwnUi::default();
        let (_, hits, size) = node(&mut own, &tests::question(), 1000.0, Some((2, [1.0; 3])));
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
        assert_eq!(MAX_RADIUS, design::concentric(design::ROW_RADIUS, LIST_PAD));
        // On the springs from the resting pill to the list, for every row the keys reach.
        let screen_w = 1280.0;
        let at = [((screen_w - size[0]) / 2.0).round(), TOP];
        let (mut w, mut h) = (Spring::at(EMPTY_W), Spring::at(REST_H));
        for frame in 0..200 {
            w.step(size[0], GROW_W, 1.0 / 144.0);
            h.step(size[1], GROW_H, 1.0 / 144.0);
            let body = shapes(screen_w, [w.x, h.x], None, None).body;
            let inner = design::inset(body, LIST_PAD);
            for row in 0..rows.len() {
                let Some((rect, shown)) = highlight_place(&rows, row, at, body) else {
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
