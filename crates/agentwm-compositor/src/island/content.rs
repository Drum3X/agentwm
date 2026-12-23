//! What each of the island's contents looks like: its nodes, the places of its controls, and
//! its picture.

use agentwm_gfx::{
    design::{self, Highlight},
    theme::{SECONDARY_DIM, Tokens},
};
use agentwm_ui::{
    Align, Colour, Node, SelectOption, Style, select_list, shape_truncated, text_style, ts,
};

use super::{Content, HAND_OVER_ROWS, Hit, Hits, Picture, QUESTION_ROWS, RED, REST_H};
use crate::own_ui::OwnUi;

/// The empty pill and the widest title.
pub(super) const EMPTY_W: f32 = 100.0;
pub(super) const TITLE_MAX: f32 = 260.0;
/// Room either side of the title: the library's small button's, with its pixel of border.
pub(super) const TITLE_PAD: f32 = 17.0;
/// The widest the island grows for a notice and for a question's list.
const NOTE_MAX: f32 = 560.0;
const ERROR_MAX: f32 = 640.0;
pub(super) const LIST_W: f32 = 400.0;
/// Lines of an error shown at most.
const MAX_LINES: usize = 10;
/// The list's inset from the island's edge: where its highlight sits.
pub(super) const LIST_PAD: f32 = design::LIST_INSET;

/// The kit's green-600, the same in both appearances.
const GREEN: [f32; 3] = [22.0 / 255.0, 163.0 / 255.0, 74.0 / 255.0];

/// The error's close button, a flat icon button of the kit.
pub(super) const CLOSE_ID: u32 = 0x4953_0002;
/// The list of a question or a handed-over step.
const LIST_ID: u32 = 0x4953_0003;

/// A content, the appearance it is painted for (1 is dark) and the room it has across.
pub(super) type Key = (Content, u8, u32);

/// One content as painted: its picture, its size (logical) and where its controls are, from
/// its corner.
#[derive(Clone)]
pub(super) struct Built {
    pub(super) key: Key,
    /// The sheet it is painted in.
    pub(super) sheet: &'static str,
    pub(super) picture: Picture,
    /// A list's words again, each hint in the ink of a hovered or pressed row: shown on the row
    /// under the pointer, so the highlight moves without painting. Painted at the first hover.
    pub(super) lit: Option<Picture>,
    pub(super) size: [f32; 2],
    pub(super) hits: Hits,
    /// The list row selected with the keyboard: its words are in the selection's ink.
    pub(super) keyed: Option<usize>,
    /// The close button's hover and press.
    pub(super) close: (bool, bool),
}

pub(super) fn text(t: &str, style: Style, colour: Colour) -> Node {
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

/// `t` cut to fit `max` wide, with an ellipsis where it was cut; unlike the library's own cut
/// labels, never after a space.
pub(super) fn truncate(own: &mut OwnUi, t: &str, style: &Style, max: f32) -> String {
    let cut = shape_truncated(own.fonts(), t, style, max).text;
    match cut.strip_suffix('…') {
        Some(kept) if cut != t => format!("{}…", kept.trim_end()),
        _ => cut,
    }
}

/// `t` in lines no wider than `max`.
fn wrap(own: &mut OwnUi, t: &str, style: &Style, max: f32) -> Vec<String> {
    let lines = own.fonts().wrap(t, style, max);
    lines.into_iter().map(|run| run.text).collect()
}

pub(super) fn disc(label: &str, fill: [f32; 3], d: f32) -> Node {
    Node::PlainButton {
        id: 0x4953_0001,
        label: label.into(),
        size: [d, d],
        fill,
        text: [1.0; 3],
        style: Style::new(d * 0.55, 700),
    }
}

pub(super) fn dot() -> Node {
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
pub(super) fn centred(child: Node, size: [f32; 2], own: &mut OwnUi) -> Node {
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
pub(super) fn node(own: &mut OwnUi, content: &Content, max_w: f32) -> (Node, Hits, [f32; 2]) {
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
    let body_style = mono(ts::SUBHEADLINE.size);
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
pub(super) fn build(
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
pub(super) fn build_lit(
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
    let painted = own.paint(sheet, &node, scale, tone);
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
