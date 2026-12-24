//! The Dynamic Island: one liquid glass island at the top centre of each of the user's screens.
//! At rest it is a button of clear glass with the focused window's title. It grows to show a
//! notice (a note goes back by itself, a config error stays until closed), a list to answer an
//! agent's question or a step handed to the user. Small islands go beside it: a red "!" on the
//! left for a closed error, and on the right a red dot for as long as a program shares the
//! screen. They part from the island and melt back into it as droplets.
//!
//! Its motion, shapes and glass are the component library's (`agentwm_ui::IslandMotion`).
//! Everything is painted once on the CPU (`own_ui`) per content (`content.rs`); the motion only moves the
//! glass's shapes and the pictures' places and opacity (`view.rs`). Light or dark comes from the theme's
//! appearance. The island is drawn by the compositor in front of everything, so no program can
//! cover or imitate it, and only the user's own keyboard and pointer reach it (`input.rs`).

use std::{collections::HashMap, time::Duration};

use agentwm_gfx::{design::Highlight, liquid::Pointer, theme::Tokens};
use agentwm_ui::{IslandContents, IslandFrame, IslandMotion};
use smithay::{
    backend::renderer::element::memory::MemoryRenderBuffer,
    output::Output,
    utils::{Logical, Point},
};

use crate::state::State;
use content::Built;

mod content;
mod under;
mod view;

pub use view::IslandView;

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
/// A side island's size (a circle this wide).
const SIDE: f32 = REST_H;
/// The side islands' ids in the motion.
const BANG: u32 = 1;
const SHARE: u32 = 2;

/// The kit's red-600, the same in both appearances.
pub const RED: [f32; 3] = Tokens::LIGHT.destructive;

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

/// Controls and their places, from a content's corner or the screen's.
type Hits = Vec<(Hit, [f32; 4])>;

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
    contents: IslandContents<Built>,
    /// The "!" and the share dot, painted once per tone (with glass and without).
    bang: Option<(u8, bool, Picture)>,
    share: Option<(u8, Picture)>,
    /// The list's highlight, painted once per colour and size.
    highlight_picture: Option<((u32, u32, u32), Picture)>,
    last: Option<Duration>,
    moving: bool,
    /// Where things were drawn last, logical from the screen's corner.
    hits: Hits,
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
    /// Where that same pointer is on any screen (global logical), for the glint of the panels'
    /// edges; None while it is not the desktop's (locked, or on an agent's screen).
    users_at: Option<Point<f64, Logical>>,
    /// Whether it keeps the user's pointer from what is under it, as the windows know it
    /// (`under.rs`).
    pub covering: bool,
}

impl Island {
    pub fn moving(&self) -> bool {
        self.screens.values().any(|s| s.moving)
    }

    /// The island on `output` is not drawn for now: it moves on once it is again, and until then
    /// asks for no frames.
    pub fn pause(&mut self, output: &str) {
        if let Some(s) = self.screens.get_mut(output) {
            s.moving = false;
        }
    }

    /// `output` is gone, and its island with it.
    pub fn forget(&mut self, output: &str) {
        self.screens.remove(output);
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
        Some(&s.contents.get(key)?.key.0)
    }

    /// The last frame of `output`'s island, for frame traces: the time it moved by, its width,
    /// height, content opacity, how far the "!" and the share dot are apart, and the opacity
    /// of what shows on the body and of the dot.
    pub fn drawn(&self, output: &str) -> Option<[f32; 8]> {
        self.screens.get(output).map(|s| s.drawn)
    }
}

/// `AGENTWM_HEADLESS_NO_ISLAND` hides the island in the headless backend, for tests of glass
/// that lies where it is.
pub fn hidden_for_tests(backend: crate::BackendKind) -> bool {
    static HIDDEN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    backend == crate::BackendKind::Headless
        && *HIDDEN.get_or_init(|| std::env::var_os("AGENTWM_HEADLESS_NO_ISLAND").is_some())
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

    /// The pointer moved to `at`: only the user's own (`grants`) moves the panels' glint.
    pub fn glint_pointer(&mut self, at: Point<f64, Logical>, grants: bool) {
        let to = lit_from(self.island.users_at, at, grants);
        self.redraw_requested |= to != self.island.users_at;
        self.island.users_at = to;
    }

    /// The user's own pointer on `output`, logical from its corner; None when it is elsewhere.
    pub fn users_pointer_on(&self, output: &str) -> Option<[f32; 2]> {
        let at = self.island.users_at?;
        let output = self.space.outputs().find(|o| o.name() == output)?;
        let area = self.space.output_geometry(output)?.to_f64();
        area.contains(at)
            .then_some([(at.x - area.loc.x) as f32, (at.y - area.loc.y) as f32])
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
        self.redraw_requested |= self.island.users_at.take().is_some();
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

/// Where the panels' glint follows the pointer to, from `was`, when a pointer moved to `at`: input
/// that is not the user's own (`grants`, see `may_grant`) leaves it where it is.
fn lit_from(
    was: Option<Point<f64, Logical>>,
    at: Point<f64, Logical>,
    grants: bool,
) -> Option<Point<f64, Logical>> {
    if grants { Some(at) } else { was }
}

#[cfg(test)]
mod tests;
