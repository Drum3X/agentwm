//! The compositor's own notices, permission questions and screen-share tag, drawn with the
//! kit's components on the foundation of `own_ui`: a notice is the kit's Toast, a question or a
//! step handed to the user is the kit's Dialog, and the share tag is a red Badge on a frosted
//! pill. Each is painted once on the CPU, lies on the switcher's frosted glass
//! (`switcher::panel_glass`) and comes and goes with the kit's motion, stepped by whole
//! refreshes as Alt-Tab is. Light or dark comes from the theme's appearance only.
//!
//! Only the drawing lives here: what is shown, the keys that answer and who may press them stay
//! in `ask.rs`, `state.rs` and `screencopy.rs`.

use std::time::Duration;

use agentwm_gfx::{
    liquid::{DialogFeel, DialogMotion, Lens, overlay::toast},
    theme::Tokens,
};
use agentwm_ui::{Align, Colour, Node, Style};
use smithay::{backend::renderer::element::memory::MemoryRenderBuffer, output::Output};

use crate::{own_ui::OwnUi, state::State};

type Picture = MemoryRenderBuffer;

/// What one of the pieces shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// A notice: a config error (it stays until fixed) or a short note.
    Toast { error: bool, text: String },
    /// An agent asks for access; the user answers with 1–4 or Esc.
    Question {
        agent: String,
        what: String,
        reason: String,
    },
    /// A step an agent hands to the user; Super+Enter or Super+Backspace answer it.
    HandOver { agent: String, text: String },
    /// Programs share the screen.
    Tag { text: String },
}

/// The kit's toast arriving and leaving (`glass-toast.tsx`): from 0.8 on its arrive spring,
/// fading in over 0.2 s; leaving in 0.15 s, growing to 1.03 while it fades.
pub const TOAST_FEEL: DialogFeel = DialogFeel {
    enter_scale: toast::ARRIVE_SCALE,
    enter_spring: toast::ARRIVE_SPRING,
    enter_fade: toast::ARRIVE_FADE,
    exit_time: toast::LEAVE_TIME,
    exit_scale: toast::LEAVE_SCALE,
};

/// The kit's toast corner (`rounded-[22px]`), width and least height.
const TOAST_RADIUS: f32 = toast::RADIUS;
const TOAST_W: f32 = 360.0;
const TOAST_H: f32 = 72.0;
/// The widest a toast grows for long text.
const TOAST_MAX_W: f32 = 640.0;
/// Lines of a notice's body shown at most, as the old banner.
const MAX_LINES: usize = 12;
/// The kit's Dialog pane corner and its least width.
const DIALOG_RADIUS: f32 = agentwm_gfx::liquid::overlay::dialog::RADIUS;
const DIALOG_W: f32 = 420.0;
/// The kit's Dialog backdrop dim, behind a question only: a step handed to the user leaves the
/// windows it is about in plain view.
const DIM: f32 = agentwm_gfx::liquid::overlay::dialog::DIM;
/// Room between a piece and the screen's edge.
const MARGIN: f32 = 16.0;

/// The kit's red-600 and green-600, the same in both appearances so a notice's kind reads
/// at a glance.
const RED: [f32; 3] = Tokens::LIGHT.destructive;
const GREEN: [f32; 3] = [22.0 / 255.0, 163.0 / 255.0, 74.0 / 255.0];

/// Widget ids of the pieces' flat buttons in the shared `Ui`, apart from the switcher's.
const ID_ICON: u32 = 0x5049_0001;
const ID_CLOSE: u32 = 0x5049_0002;
const ID_CANCEL: u32 = 0x5049_0003;
const ID_CONFIRM: u32 = 0x5049_0004;
const ID_TAG: u32 = 0x5049_0005;

/// One piece as built for its content: its node, size (logical) and corner.
#[derive(Clone)]
struct Built {
    key: (Content, u8, u32),
    node: Node,
    size: [f32; 2],
    radius: f32,
}

/// One of the pieces on screen: its content, how far it has come in or gone, and on which
/// screen its motion is stepped.
pub struct Piece {
    sheet: &'static str,
    panel: &'static str,
    slot: usize,
    motion: DialogMotion,
    last: Option<Duration>,
    /// Whether it still moves, so frames keep coming.
    pub moving: bool,
    shown: Option<Built>,
    /// The screen whose frames move it on, so two screens do not step it twice.
    stepper: Option<String>,
    /// The last frame it gave: the time it moved by, its scale and opacity (for frame traces).
    pub drawn: Option<[f32; 3]>,
}

impl Piece {
    fn new(sheet: &'static str, panel: &'static str, slot: usize) -> Piece {
        Piece {
            sheet,
            panel,
            slot,
            motion: DialogMotion::with(crate::switcher::FEEL),
            last: None,
            moving: false,
            shown: None,
            stepper: None,
            drawn: None,
        }
    }
}

/// The banner (a notice, a question or a handed-over step) and the share tag.
pub struct Pieces {
    pub banner: Piece,
    pub tag: Piece,
}

impl Default for Pieces {
    fn default() -> Pieces {
        Pieces {
            banner: Piece::new("banner", "banner-panel", crate::glass::OWN_UI + 3),
            tag: Piece::new("share-tag", "share-tag-panel", crate::glass::OWN_UI + 4),
        }
    }
}

impl Pieces {
    pub fn moving(&self) -> bool {
        self.banner.moving || self.tag.moving
    }
}

/// What a piece draws on its screen this frame, logical from the screen's corner.
pub struct PieceView {
    /// Its content, and the plain panel under it (shadow room included; with glass only the
    /// shadow), each with where it goes this frame (grown with the motion).
    pub content: (Picture, [f32; 4]),
    pub panel: (Picture, [f32; 4]),
    /// The frosted glass under it, when glass is on.
    pub frost: Option<Lens>,
    pub alpha: f32,
    /// How much the whole screen behind it is dimmed.
    pub dim: f32,
    pub slot: usize,
    /// The first frame of a showing: its glass forgets the page it read before.
    pub fresh: bool,
}

/// One frame of a piece's motion: where it rests, how big and how opaque it is now.
struct Frame {
    built: Built,
    scale: f32,
    alpha: f32,
    fresh: bool,
}

impl Piece {
    /// Moves on with `want` shown (None once it should go) on a screen that refreshes every
    /// `refresh` seconds; `build` makes the node for new content. `settle` jumps to the end of
    /// every motion, as with animations off.
    fn step(
        &mut self,
        want: Option<(Content, u8, u32)>,
        output: &str,
        now: Duration,
        refresh: f32,
        settle: bool,
        build: impl FnOnce(&(Content, u8, u32)) -> Built,
    ) -> Option<Frame> {
        let toast = |c: &Content| matches!(c, Content::Toast { .. });
        if self.stepper.is_none() && want.is_some() {
            self.stepper = Some(output.to_string());
        }
        let mine = self.stepper.as_deref() == Some(output);
        if !mine {
            // Another screen moves it; this one draws it as it is.
            let built = self.shown.clone()?;
            return Some(Frame {
                built,
                scale: self.motion.scale(),
                alpha: self.motion.opacity(),
                fresh: false,
            });
        }
        let fresh = want.is_some() && !self.motion.visible();
        match want {
            Some(key) => {
                let changed = self.shown.as_ref().is_none_or(|b| b.key != key);
                if changed {
                    // A new toast arrives as the kit's do; other pieces change in place.
                    let feel = if toast(&key.0) {
                        TOAST_FEEL
                    } else {
                        crate::switcher::FEEL
                    };
                    let new_toast = toast(&key.0)
                        && self
                            .shown
                            .as_ref()
                            .is_none_or(|b| b.key.0 != key.0 || !self.motion.visible());
                    if new_toast || !self.motion.visible() {
                        self.motion = DialogMotion::with(feel);
                    }
                    self.shown = Some(build(&key));
                }
                self.motion.open();
            }
            None => self.motion.close(),
        }
        if self.shown.is_none() {
            self.stepper = None;
            return None;
        }
        // A second picture of the same frame (a screenshot, a screen copy) moves nothing.
        let again = self.last == Some(now);
        let dt = if again {
            0.0
        } else {
            crate::switcher::refresh_step(&mut self.last, self.moving, now, refresh)
        };
        self.moving = if again {
            self.moving
        } else if settle {
            let mut moving = true;
            for _ in 0..600 {
                moving = self.motion.step(1.0 / 60.0);
                if !moving {
                    break;
                }
            }
            moving
        } else {
            self.motion.step(dt)
        };
        if !self.motion.visible() {
            self.shown = None;
            self.stepper = None;
            self.moving = false;
            self.drawn = None;
            return None;
        }
        let (scale, alpha) = (self.motion.scale(), self.motion.opacity());
        if !again {
            self.drawn = Some([dt, scale, alpha]);
        }
        Some(Frame {
            built: self.shown.clone()?,
            scale,
            alpha,
            fresh,
        })
    }
}

impl State {
    /// The banner to draw on `output`: a question, else a step handed over, else a notice.
    pub fn banner_view(&mut self, output: &Output, scale: i32, on: bool) -> Option<PieceView> {
        if self.notice.as_ref().is_some_and(|n| n.expired()) {
            self.notice = None;
        }
        let want = if !on {
            None
        } else if let Some(c) = self.asking.content() {
            Some(c.clone())
        } else {
            self.notice.as_ref().map(|n| Content::Toast {
                error: n.kind == crate::notice::NoticeKind::Error,
                text: n.text.clone(),
            })
        };
        // Another screen still showing the banner lets it go there.
        if !on && self.pieces.banner.stepper.as_deref() != Some(&*output.name()) {
            return None;
        }
        self.piece_view(false, want, output, scale)
    }

    /// The share tag to draw on `output` while programs share the screen.
    pub fn sharing_view(&mut self, output: &Output, scale: i32) -> Option<PieceView> {
        // A picture for a program leaves the tag out, and does not move it on.
        if self.screencopy.untagged {
            return None;
        }
        let want = self.sharing_text().map(|text| Content::Tag { text });
        self.piece_view(true, want, output, scale)
    }

    fn piece_view(
        &mut self,
        tag: bool,
        want: Option<Content>,
        output: &Output,
        scale: i32,
    ) -> Option<PieceView> {
        let area = self.space.output_geometry(output)?;
        let screen = [area.size.w as f32, area.size.h as f32];
        let now = self.anim_now();
        let refresh = output
            .current_mode()
            .map_or(1.0 / 60.0, |m| 1000.0 / m.refresh.max(1000) as f32);
        let settle = !self.config.animations.enabled;
        let glass = cfg!(feature = "glass") && self.config.glass.enabled;
        let dark = self.config.theme.appearance.dark();
        let ink = u8::from(dark > 0.5);
        let max_w = (screen[0] - 2.0 * MARGIN).max(120.0);
        let want = want.map(|c| (c, ink, max_w as u32));
        let piece = if tag {
            &mut self.pieces.tag
        } else {
            &mut self.pieces.banner
        };
        let own = &mut self.own_ui;
        let frame = piece.step(want, &output.name(), now, refresh, settle, |key| {
            build(own, key)
        });
        let Some(frame) = frame else {
            self.own_ui.forget(piece.sheet);
            self.own_ui.forget(piece.panel);
            return None;
        };
        let (sheet, panel_name, slot) = (piece.sheet, piece.panel, piece.slot);
        let ink = f32::from(frame.built.key.1);
        let painted = self.own_ui.paint(
            sheet,
            &frame.built.node,
            scale,
            ink,
            Tokens::for_dark(ink).page,
        );
        let [w, h] = frame.built.size;
        let rest = match &frame.built.key.0 {
            Content::Question { .. } => [
                ((screen[0] - w) / 2.0).round(),
                ((screen[1] - h) / 2.0).round(),
                w,
                h,
            ],
            Content::Tag { .. } => [screen[0] - w - MARGIN, MARGIN, w, h],
            _ => [((screen[0] - w) / 2.0).round(), MARGIN, w, h],
        };
        let centre = [rest[0] + w / 2.0, rest[1] + h / 2.0];
        let grow = |r: [f32; 4]| crate::switcher::grow(r, centre, frame.scale);
        let look = if glass {
            crate::own_ui::PanelLook::Glass
        } else {
            crate::own_ui::PanelLook::GlassFallback
        };
        let radius = frame.built.radius;
        let plain = self
            .own_ui
            .paint_panel(panel_name, [w, h], radius, scale, ink, look);
        let m = crate::own_ui::PANEL_MARGIN;
        let panel_at = [rest[0] - m, rest[1] - m, plain.size[0], plain.size[1]];
        let frost =
            glass.then(|| crate::switcher::panel_glass(grow(rest), radius * frame.scale, dark));
        let dim = match frame.built.key.0 {
            Content::Question { .. } => DIM * frame.alpha,
            _ => 0.0,
        };
        Some(PieceView {
            content: (painted.buffer, grow(rest)),
            panel: (plain.buffer, grow(panel_at)),
            frost,
            alpha: frame.alpha,
            dim,
            slot,
            fresh: frame.fresh,
        })
    }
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

fn build(own: &mut OwnUi, key: &(Content, u8, u32)) -> Built {
    let (content, ink, max_w) = key;
    let dark = f32::from(*ink);
    let max_w = *max_w as f32;
    let (node, radius) = match content {
        Content::Toast { error, text } => {
            (toast_node(own, *error, text, dark, max_w), TOAST_RADIUS)
        }
        Content::Question {
            agent,
            what,
            reason,
        } => {
            let title = format!("{agent} ajanı izin istiyor");
            let mut body = format!("{what}.");
            if !reason.is_empty() {
                body.push_str(&format!("\nGerekçesi: {reason}"));
            }
            (
                dialog_node(
                    own,
                    &title,
                    &body,
                    Some("2  10 dakika      3  bu oturumda      4  her zaman"),
                    ("Esc  hayır", "1  bir kez"),
                    dark,
                    max_w,
                ),
                DIALOG_RADIUS,
            )
        }
        Content::HandOver { agent, text } => (
            dialog_node(
                own,
                &format!("{agent} ajanı bunu senin yapmanı istiyor:"),
                text,
                None,
                ("Super+Backspace  yapmayacağım", "Super+Enter  yaptım"),
                dark,
                max_w,
            ),
            DIALOG_RADIUS,
        ),
        Content::Tag { text } => (tag_node(own, text), 0.0),
    };
    let size = own.measure(&node).map(f32::ceil);
    let radius = if radius == 0.0 { size[1] / 2.0 } else { radius };
    Built {
        key: key.clone(),
        node,
        size,
        radius,
    }
}

/// The kit's Toast: a round icon in the notice's colour, its title and body (the body as the
/// kit's at 70 %), and the kit's close button, 360 wide at least and 72 high.
fn toast_node(own: &mut OwnUi, error: bool, t: &str, dark: f32, max_w: f32) -> Node {
    let max_w = max_w.min(TOAST_MAX_W);
    let mut lines = t.lines().skip_while(|l| l.trim().is_empty());
    let title = lines.next().unwrap_or_default().trim().to_string();
    let body: Vec<&str> = lines.collect();
    let title_style = Style::new(14.0, 600);
    let body_style = if error {
        mono(13.0)
    } else {
        Style::new(14.0, 400)
    };
    // Left: 16 + icon 28 + 12; right: 12 + close 22 + 14.
    let room = max_w - 56.0 - 48.0;
    let mut rows: Vec<Node> = wrap(own, &title, &title_style, room)
        .into_iter()
        .map(|l| text(&l, title_style.clone(), Colour::TEXT))
        .collect();
    let mut body_lines = wrap(own, &body.join("\n"), &body_style, room);
    if body.is_empty() {
        body_lines.clear();
    }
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
    let words_w = own.measure(&words)[0];
    let w = (56.0 + words_w + 48.0).clamp(TOAST_W, max_w.max(TOAST_W));
    let icon = Node::PlainButton {
        id: ID_ICON,
        label: if error { "!" } else { "i" }.into(),
        size: [28.0, 28.0],
        fill: if error { RED } else { GREEN },
        text: [1.0; 3],
        style: Style::new(15.0, 700),
    };
    let is_dark = dark > 0.5;
    let close = Node::PlainButton {
        id: ID_CLOSE,
        label: "×".into(),
        size: [22.0, 22.0],
        fill: if is_dark { [38.0 / 255.0; 3] } else { [1.0; 3] },
        text: if is_dark {
            [212.0 / 255.0; 3]
        } else {
            [82.0 / 255.0; 3]
        },
        style: Style::new(14.0, 600),
    };
    Node::Row {
        children: vec![
            Node::Space {
                size: [0.0, TOAST_H],
            },
            Node::Apart {
                children: vec![
                    Node::Row {
                        children: vec![icon, words],
                        gap: 12.0,
                        pad: [14.0, 0.0, 14.0, 16.0],
                        align: Align::Center,
                    },
                    Node::Row {
                        children: vec![close],
                        gap: 0.0,
                        pad: [0.0, 14.0, 0.0, 12.0],
                        align: Align::Center,
                    },
                ],
                length: w,
                vertical: false,
                align: Align::Center,
            },
        ],
        gap: 0.0,
        pad: [0.0; 4],
        align: Align::Center,
    }
}

/// The kit's Dialog pane: its title (17, semibold), body (15 at 70 %, 20 a line), an optional
/// line of further answers, and its two capsule buttons 48 high, 14 in from the pane's edge
/// and 10 apart: the cancel one in the text colour at 10 %, the confirm one systemBlue.
fn dialog_node(
    own: &mut OwnUi,
    title: &str,
    body: &str,
    more: Option<&str>,
    (cancel, confirm): (&str, &str),
    dark: f32,
    max_w: f32,
) -> Node {
    let t = Tokens::for_dark(dark);
    let button = Style::new(15.0, 600);
    let label_w = width(own, cancel, &button).max(width(own, confirm, &button)) + 40.0;
    let w = (2.0 * label_w + 10.0 + 28.0).max(DIALOG_W).min(max_w);
    let inner = w - 44.0;
    let title_style = Style::new(17.0, 600);
    let body_style = Style::new(15.0, 400);
    let mut words: Vec<Node> = wrap(own, title, &title_style, inner)
        .into_iter()
        .map(|l| text(&l, title_style.clone(), Colour::TEXT))
        .collect();
    words.push(Node::Space { size: [0.0, 6.0] });
    for l in wrap(own, body, &body_style, inner) {
        words.push(Node::Dim {
            alpha: 0.7,
            child: Box::new(Node::Line {
                text: if l.is_empty() { " ".into() } else { l },
                style: body_style.clone(),
                colour: Colour::TEXT,
                height: 20.0,
            }),
        });
    }
    if let Some(more) = more {
        words.push(Node::Space { size: [0.0, 12.0] });
        for l in wrap(own, more, &Style::new(13.0, 500), inner) {
            words.push(text(&l, Style::new(13.0, 500), Colour::SECONDARY));
        }
    }
    let fill = crate::own_ui::frosted::fallback(dark);
    let cancel_fill: [f32; 3] = [0, 1, 2].map(|i| fill[i] + (t.text[i] - fill[i]) * 0.10);
    let bw = (w - 28.0 - 10.0) / 2.0;
    Node::Column {
        children: vec![
            Node::Column {
                children: words,
                gap: 0.0,
                pad: [23.0, 22.0, 0.0, 22.0],
                align: Align::Start,
            },
            Node::Space { size: [w, 18.0] },
            Node::Row {
                children: vec![
                    Node::PlainButton {
                        id: ID_CANCEL,
                        label: cancel.into(),
                        size: [bw, 48.0],
                        fill: cancel_fill,
                        text: t.text,
                        style: button.clone(),
                    },
                    Node::PlainButton {
                        id: ID_CONFIRM,
                        label: confirm.into(),
                        size: [bw, 48.0],
                        fill: t.system_blue,
                        text: [1.0; 3],
                        style: button,
                    },
                ],
                gap: 10.0,
                pad: [0.0, 14.0, 14.0, 14.0],
                align: Align::Center,
            },
        ],
        gap: 0.0,
        pad: [0.0; 4],
        align: Align::Start,
    }
}

/// The share tag: the kit's Badge, red with white words, on a frosted pill 4 wider all round.
fn tag_node(own: &mut OwnUi, t: &str) -> Node {
    let style = Style::new(13.0, 600);
    let w = width(own, t, &style) + 28.0;
    Node::Row {
        children: vec![Node::PlainButton {
            id: ID_TAG,
            label: t.into(),
            size: [w, 28.0],
            fill: RED,
            text: [1.0; 3],
            style,
        }],
        gap: 0.0,
        pad: [4.0; 4],
        align: Align::Center,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 144.0;

    fn toast_key(text: &str) -> (Content, u8, u32) {
        (
            Content::Toast {
                error: false,
                text: text.into(),
            },
            1,
            1248,
        )
    }

    fn built(key: &(Content, u8, u32)) -> Built {
        Built {
            key: key.clone(),
            node: Node::Space { size: [10.0, 10.0] },
            size: [10.0, 10.0],
            radius: 5.0,
        }
    }

    /// Steps `piece` frame by frame at 144 Hz from `t`, showing `want`, until it rests.
    fn run(
        piece: &mut Piece,
        want: Option<(Content, u8, u32)>,
        t: &mut Duration,
    ) -> Vec<(f32, f32, f32)> {
        let mut out = Vec::new();
        for _ in 0..400 {
            *t += Duration::from_secs_f32(DT);
            let f = piece.step(want.clone(), "A", *t, DT, false, built);
            let Some(f) = f else {
                out.push((0.0, 0.0, 0.0));
                break;
            };
            out.push((piece.drawn.unwrap()[0], f.scale, f.alpha));
            if !piece.moving {
                break;
            }
        }
        out
    }

    #[test]
    fn a_toast_comes_as_the_kits_and_goes_without_a_trail() {
        let mut piece = Pieces::default().banner;
        let mut t = Duration::ZERO;
        let opening = run(&mut piece, Some(toast_key("Ayarlar")), &mut t);
        let (_, s0, a0) = opening[0];
        assert!(
            (s0 - 0.8).abs() < 0.05 && a0 > 0.0 && a0 < 0.3,
            "{:?}",
            opening[0]
        );
        // The kit's arrive spring overshoots a little and settles.
        let top = opening.iter().map(|f| f.1).fold(0.0, f32::max);
        assert!((1.0..1.1).contains(&top), "{top}");
        // Every frame moved by one refresh, and the fade only rose.
        for w in opening.windows(2) {
            assert!((w[1].0 - DT).abs() < 1e-4);
            assert!(w[1].2 >= w[0].2);
        }
        let last = opening.last().unwrap();
        assert!((last.1 - 1.0).abs() < 1e-3 && (last.2 - 1.0).abs() < 1e-3);
        assert!(
            opening.len() > 20,
            "it moves over frames: {}",
            opening.len()
        );
        let closing = run(&mut piece, None, &mut t);
        assert_eq!(closing.last().unwrap(), &(0.0, 0.0, 0.0), "gone");
        // 0.15 s at 144 Hz, growing towards 1.03 while fading.
        assert!((20..25).contains(&closing.len()), "{}", closing.len());
        assert!(
            closing
                .windows(2)
                .all(|w| w[1].2 <= w[0].2 || w[1].1 == 0.0)
        );
        assert!(piece.shown.is_none() && !piece.moving && piece.drawn.is_none());
    }

    #[test]
    fn the_dialog_moves_as_alt_tab_and_a_second_screen_does_not_step_it() {
        let mut piece = Pieces::default().banner;
        let key = (
            Content::Question {
                agent: "a".into(),
                what: "b".into(),
                reason: String::new(),
            },
            1,
            1248,
        );
        let f = piece
            .step(Some(key.clone()), "A", Duration::ZERO, DT, false, built)
            .unwrap();
        assert!((f.scale - 0.96).abs() < 0.01 && f.fresh);
        let before = piece.drawn;
        let g = piece
            .step(
                Some(key.clone()),
                "B",
                Duration::from_millis(7),
                DT,
                false,
                built,
            )
            .unwrap();
        assert_eq!(piece.drawn, before, "screen B only reads it");
        assert_eq!((g.scale, g.alpha), (f.scale, f.alpha));
        let mut t = Duration::ZERO;
        let opening = run(&mut piece, Some(key), &mut t);
        assert!(opening.iter().all(|f| f.1 <= 1.0 + 1e-4), "no overshoot");
    }

    #[test]
    fn a_new_notice_arrives_again_and_a_changed_tag_changes_in_place() {
        let mut pieces = Pieces::default();
        let mut t = Duration::ZERO;
        run(&mut pieces.banner, Some(toast_key("one")), &mut t);
        t += Duration::from_secs_f32(DT);
        let f = pieces
            .banner
            .step(Some(toast_key("two")), "A", t, DT, false, built)
            .unwrap();
        assert!(f.scale < 0.9, "the new toast arrives: {}", f.scale);
        let tag = |s: &str| (Content::Tag { text: s.into() }, 1, 1248);
        run(&mut pieces.tag, Some(tag("x")), &mut t);
        t += Duration::from_secs_f32(DT);
        let f = pieces
            .tag
            .step(Some(tag("x, y")), "A", t, DT, false, built)
            .unwrap();
        assert!((f.scale - 1.0).abs() < 1e-3 && (f.alpha - 1.0).abs() < 1e-3);
    }

    #[test]
    fn pieces_are_painted_once_and_not_at_rest() {
        let mut own = OwnUi::default();
        for (content, ink) in [
            (
                Content::Toast {
                    error: true,
                    text: "config.toml: TOML parse error at line 3\n3 | gap = \"wide\"\n  |       ^^^^^^".into(),
                },
                1,
            ),
            (
                Content::HandOver {
                    agent: "claude".into(),
                    text: "Şifreni gir".into(),
                },
                0,
            ),
            (
                Content::Tag {
                    text: "Ekran paylaşılıyor: obs".into(),
                },
                1,
            ),
        ] {
            let b = build(&mut own, &(content, ink, 1248));
            assert!(b.size[0] >= 100.0 && b.size[1] >= 30.0, "{:?}", b.size);
            let first = own.paint("t", &b.node, 1, f32::from(ink), [1.0; 3]);
            assert!(first.fresh && first.lenses.is_empty(), "flat content");
            let again = own.paint("t", &b.node, 1, f32::from(ink), [1.0; 3]);
            assert!(!again.fresh, "nothing painted at rest");
            own.forget("t");
        }
    }

    #[test]
    fn long_lines_wrap_inside_the_toast() {
        let mut own = OwnUi::default();
        let long = "kelime ".repeat(80);
        let b = build(
            &mut own,
            &(
                Content::Toast {
                    error: false,
                    text: format!("Başlık\n{long}"),
                },
                1,
                1248,
            ),
        );
        assert!(b.size[0] <= TOAST_MAX_W + 0.5, "{:?}", b.size);
        assert!(b.size[1] > TOAST_H, "more lines, taller");
    }
}
