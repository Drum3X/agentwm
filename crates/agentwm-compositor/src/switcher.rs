//! The recent windows switcher (Alt+Tab) on screen: when windows count as used, opening it,
//! the keys and the pointer while it is open, and what is drawn for it.
//!
//! Adapted from niri (github.com/YaLTeR/niri, 87b8944): src/ui/mru.rs and the parts of
//! src/niri.rs and src/input/mod.rs that drive it. A window counts as used once it kept the
//! focus for a moment or got a key; the switcher shows after a short delay, so a quick Alt+Tab
//! only switches; letting go of every modifier switches to the selected window.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use agentwm_layout::{
    Rect, WindowId,
    switcher::{Candidate, Scope, Switcher},
};
use smithay::{
    input::keyboard::Keysym,
    output::Output,
    reexports::calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Point},
};

use crate::{
    notice::{Notice, NoticeKind},
    state::State,
};

/// How long the switcher waits before it shows, as niri's `open-delay-ms`.
pub const OPEN_DELAY: Duration = Duration::from_millis(150);
/// How long a window keeps the focus before it counts as used, as niri's `debounce-ms`.
const DEBOUNCE: Duration = Duration::from_millis(750);
/// Space between a preview and its title.
pub const TITLE_GAP: f64 = 14.;

/// When each window was last used, in milliseconds since agentwm started.
#[derive(Default)]
pub struct FocusStamps {
    stamps: HashMap<WindowId, u64>,
    last: Option<WindowId>,
    /// A newly focused window, stamped once its moment has passed.
    pending: Option<(WindowId, u64, RegistrationToken)>,
}

pub struct SwitcherUi {
    pub list: Switcher,
    /// The screen it is on.
    pub output: String,
    /// The strip's x at the screen's left edge.
    pub view: f64,
    opened: Instant,
    titles: HashMap<WindowId, Notice>,
    panel: Option<(Scope, Option<String>, Notice)>,
}

/// What the switcher does with a key or a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitcherOp {
    Advance { forward: bool, same_app: bool },
    Confirm,
    Cancel,
    First,
    Last,
    Scope(Scope),
    CycleScope,
    CloseSelected,
}

/// A preview to draw: the window, its place on the screen (logical, relative to the screen),
/// whether it is selected, and its title.
pub struct Preview {
    pub window: smithay::desktop::Window,
    pub rect: Rect,
    pub selected: bool,
    pub title: Option<crate::render::Banner>,
}

/// What the switcher draws on its screen.
pub struct SwitcherView {
    pub previews: Vec<Preview>,
    /// The line naming the scope, at the top.
    pub panel: Option<crate::render::Banner>,
    /// The screen's size in physical pixels.
    pub size: smithay::utils::Size<i32, smithay::utils::Physical>,
}

/// The switcher's action for a key pressed while it is open, as niri's binds for the open
/// switcher: these work with any modifiers held.
pub fn key_op(sym: Keysym) -> Option<SwitcherOp> {
    let advance = |forward| SwitcherOp::Advance {
        forward,
        same_app: false,
    };
    Some(match sym {
        Keysym::Escape => SwitcherOp::Cancel,
        Keysym::Return | Keysym::KP_Enter | Keysym::space => SwitcherOp::Confirm,
        Keysym::Right | Keysym::l | Keysym::L => advance(true),
        Keysym::Left | Keysym::h | Keysym::H => advance(false),
        Keysym::Home => SwitcherOp::First,
        Keysym::End => SwitcherOp::Last,
        Keysym::a | Keysym::A => SwitcherOp::Scope(Scope::All),
        Keysym::w | Keysym::W => SwitcherOp::Scope(Scope::Workspace),
        Keysym::o | Keysym::O => SwitcherOp::Scope(Scope::Output),
        Keysym::s | Keysym::S => SwitcherOp::CycleScope,
        Keysym::q | Keysym::Q => SwitcherOp::CloseSelected,
        _ => return None,
    })
}

impl State {
    fn now_ms(&self) -> u64 {
        self.start_time.elapsed().as_millis() as u64
    }

    /// Called whenever the layout settles: a window that gets the focus counts as used at once
    /// the first time, else once it kept the focus for a moment.
    pub fn note_focus(&mut self, focused: Option<WindowId>) {
        let focused = focused.filter(|id| self.window_agent(*id).is_none());
        if focused == self.focus_stamps.last {
            return;
        }
        self.focus_stamps.last = focused;
        if let Some((_, _, token)) = self.focus_stamps.pending.take() {
            self.loop_handle.remove(token);
        }
        let Some(id) = focused else { return };
        let stamp = self.now_ms();
        if let std::collections::hash_map::Entry::Vacant(e) = self.focus_stamps.stamps.entry(id) {
            e.insert(stamp);
            return;
        }
        let timer = Timer::from_duration(DEBOUNCE);
        let token = self.loop_handle.insert_source(timer, |_, _, state| {
            state.commit_focus();
            TimeoutAction::Drop
        });
        match token {
            Ok(token) => self.focus_stamps.pending = Some((id, stamp, token)),
            Err(_) => {
                self.focus_stamps.stamps.insert(id, stamp);
            }
        }
    }

    /// Counts the focused window as used now, as a key typed into it does.
    pub fn commit_focus(&mut self) {
        if let Some((id, stamp, token)) = self.focus_stamps.pending.take() {
            self.loop_handle.remove(token);
            self.focus_stamps.stamps.insert(id, stamp);
        }
    }

    pub fn forget_focus(&mut self, id: WindowId) {
        self.focus_stamps.stamps.remove(&id);
        if self.focus_stamps.last == Some(id) {
            self.focus_stamps.last = None;
        }
        if self
            .focus_stamps
            .pending
            .as_ref()
            .is_some_and(|(p, _, _)| *p == id)
            && let Some((_, _, token)) = self.focus_stamps.pending.take()
        {
            self.loop_handle.remove(token);
        }
        if let Some(ui) = &mut self.switcher
            && ui.list.remove(id)
        {
            self.switcher = None;
        }
        self.redraw_requested = true;
    }

    /// Whether the switcher is drawn: open, and its delay has passed.
    pub fn switcher_shown(&self) -> bool {
        !self.locked()
            && self
                .switcher
                .as_ref()
                .is_some_and(|ui| ui.opened.elapsed() >= OPEN_DELAY)
    }

    pub fn switcher_op(&mut self, op: SwitcherOp) {
        if self.locked() {
            self.switcher = None;
            return;
        }
        self.redraw_requested = true;
        let Some(ui) = &mut self.switcher else {
            if let SwitcherOp::Advance { forward, same_app } = op {
                self.open_switcher(forward, same_app);
            }
            return;
        };
        match op {
            SwitcherOp::Advance { forward, same_app } => {
                if same_app {
                    ui.list.filter_same_app(true);
                }
                if forward {
                    ui.list.forward();
                } else {
                    ui.list.backward();
                }
            }
            SwitcherOp::First => ui.list.first(),
            SwitcherOp::Last => ui.list.last(),
            SwitcherOp::Scope(scope) => ui.list.set_scope(scope),
            SwitcherOp::CycleScope => {
                let next = ui.list.scope().next();
                ui.list.set_scope(next);
            }
            SwitcherOp::CloseSelected => {
                if let Some(t) = ui
                    .list
                    .current()
                    .and_then(|id| self.windows.get(&id))
                    .and_then(|w| w.toplevel())
                {
                    t.send_close();
                }
            }
            SwitcherOp::Cancel => self.switcher = None,
            SwitcherOp::Confirm => {
                let chosen = ui.list.current();
                self.switcher = None;
                if let Some(id) = chosen {
                    self.workspaces.focus_window(id);
                    self.needs_relayout = true;
                }
            }
        }
        self.scroll_switcher();
    }

    fn open_switcher(&mut self, forward: bool, same_app: bool) {
        // The window focused now counts as used before the list is made, as in niri.
        self.commit_focus();
        let screen = self.workspaces.focused_screen().to_string();
        let shown: std::collections::HashSet<WindowId> = self
            .placements
            .iter()
            .filter(|p| p.visible)
            .map(|p| p.id)
            .collect();
        let items: Vec<Candidate> = self
            .windows
            .iter()
            .filter(|(id, _)| self.window_agent(**id).is_none())
            .map(|(id, window)| {
                let on_output = self.workspaces.screen_of(*id) == Some(screen.as_str());
                let size = window.geometry().size;
                Candidate {
                    id: *id,
                    stamp: self.focus_stamps.stamps.get(id).copied(),
                    app_id: window
                        .toplevel()
                        .and_then(|t| crate::state::toplevel_names(t).0),
                    on_workspace: on_output && shown.contains(id),
                    on_output,
                    width: size.w as f64,
                    height: size.h as f64,
                }
            })
            .collect();
        let mut list = Switcher::new(items);
        if list.is_empty() {
            return;
        }
        if same_app {
            list.filter_same_app(true);
        }
        // With nothing focused the first window is the one to go back to.
        let keep_first = forward && self.workspaces.focused().is_none();
        if !keep_first {
            if forward {
                list.forward();
            } else {
                list.backward();
            }
        }
        self.switcher = Some(SwitcherUi {
            list,
            output: screen,
            view: 0.,
            opened: Instant::now(),
            titles: HashMap::new(),
            panel: None,
        });
        self.scroll_switcher();
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(OPEN_DELAY), |_, _, state| {
                state.redraw_requested = true;
                TimeoutAction::Drop
            });
    }

    /// The switcher's screen area, in global logical coordinates.
    fn switcher_area(&self) -> Option<(Output, Rect)> {
        let ui = self.switcher.as_ref()?;
        let output = self.output_named(&ui.output)?.clone();
        let geo = self.space.output_geometry(&output)?;
        let area = Rect::new(
            geo.loc.x as f64,
            geo.loc.y as f64,
            geo.size.w as f64,
            geo.size.h as f64,
        );
        Some((output, area))
    }

    /// Moves the strip so the selected preview is on screen.
    fn scroll_switcher(&mut self) {
        let Some((_, area)) = self.switcher_area() else {
            return;
        };
        let local = Rect::new(0., 0., area.w, area.h);
        if let Some(ui) = &mut self.switcher {
            ui.view = ui.list.view(local, ui.view);
        }
    }

    /// The pointer moved to `pos`: the preview under it is selected. True when the switcher
    /// took the motion.
    pub fn switcher_pointer(&mut self, pos: Point<f64, Logical>) -> bool {
        if !self.switcher_shown() {
            return false;
        }
        let Some((_, area)) = self.switcher_area() else {
            return false;
        };
        let local = Rect::new(0., 0., area.w, area.h);
        if let Some(ui) = &mut self.switcher
            && let Some(id) = ui
                .list
                .under(local, ui.view, pos.x - area.x, pos.y - area.y)
            && ui.list.current() != Some(id)
        {
            ui.list.select(id);
            self.redraw_requested = true;
        }
        true
    }

    /// A click while the switcher shows: on a preview it switches there, elsewhere it leaves.
    pub fn switcher_click(&mut self, pos: Point<f64, Logical>) -> bool {
        if !self.switcher_shown() {
            return false;
        }
        let under = self.switcher_area().and_then(|(_, area)| {
            let ui = self.switcher.as_ref()?;
            let local = Rect::new(0., 0., area.w, area.h);
            ui.list
                .under(local, ui.view, pos.x - area.x, pos.y - area.y)
        });
        match under {
            Some(id) => {
                if let Some(ui) = &mut self.switcher {
                    ui.list.select(id);
                }
                self.switcher_op(SwitcherOp::Confirm);
            }
            None => self.switcher_op(SwitcherOp::Cancel),
        }
        true
    }

    /// What to draw for the switcher on `output`, when it shows there.
    pub fn switcher_view(&mut self, output: &Output, scale: i32) -> Option<SwitcherView> {
        if !self.switcher_shown() || self.switcher.as_ref()?.output != output.name() {
            return None;
        }
        let (_, area) = self.switcher_area()?;
        let local = Rect::new(0., 0., area.w, area.h);
        let ui = self.switcher.as_mut()?;
        for (id, w) in &self.windows {
            let size = w.geometry().size;
            ui.list.resize(*id, size.w as f64, size.h as f64);
        }
        let current = ui.list.current();
        let mut previews = Vec::new();
        for (id, rect) in ui.list.previews(local, ui.view) {
            let Some(window) = self.windows.get(&id).cloned() else {
                continue;
            };
            let title = window
                .toplevel()
                .and_then(|t| crate::state::toplevel_names(t).1)
                .filter(|t| !t.trim().is_empty())
                .map(|t| {
                    let width = (rect.w * scale as f64).max(1.) as u32;
                    let shown: String = t.chars().take((rect.w / 7.).max(4.) as usize).collect();
                    let notice = ui
                        .titles
                        .entry(id)
                        .or_insert_with(|| Notice::new(NoticeKind::Title, shown.clone()));
                    if notice.text != shown {
                        *notice = Notice::new(NoticeKind::Title, shown);
                    }
                    let (buffer, size) = notice.picture(&mut self.fonts, width, scale);
                    (buffer.clone(), size)
                });
            previews.push(Preview {
                window,
                rect,
                selected: Some(id) == current,
                title,
            });
        }
        let scope = ui.list.scope();
        let app = ui.list.app_filter().map(str::to_string);
        if ui
            .panel
            .as_ref()
            .is_none_or(|(s, a, _)| *s != scope || *a != app)
        {
            let mark = |s: Scope, name: &str| {
                if s == scope {
                    format!("[ {name} ]")
                } else {
                    name.to_string()
                }
            };
            let mut text = format!(
                "{}   {}   {}",
                mark(Scope::All, "a: tüm pencereler"),
                mark(Scope::Workspace, "w: çalışma alanı"),
                mark(Scope::Output, "o: ekran"),
            );
            if let Some(app) = &app {
                text += &format!("   (yalnızca {app})");
            }
            ui.panel = Some((scope, app, Notice::new(NoticeKind::Panel, text)));
        }
        let panel = ui.panel.as_mut().map(|(_, _, notice)| {
            let (buffer, size) =
                notice.picture(&mut self.fonts, (area.w as i32 * scale) as u32, scale);
            (buffer.clone(), size)
        });
        let size = output.current_mode()?.size;
        Some(SwitcherView {
            previews,
            panel,
            size,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_of_the_open_switcher() {
        assert_eq!(key_op(Keysym::Escape), Some(SwitcherOp::Cancel));
        assert_eq!(key_op(Keysym::Return), Some(SwitcherOp::Confirm));
        assert_eq!(
            key_op(Keysym::Left),
            Some(SwitcherOp::Advance {
                forward: false,
                same_app: false
            })
        );
        assert_eq!(key_op(Keysym::s), Some(SwitcherOp::CycleScope));
        assert_eq!(key_op(Keysym::Tab), None, "Tab goes through the binds");
        assert_eq!(key_op(Keysym::x), None);
    }
}
