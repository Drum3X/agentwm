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

use crate::state::State;

/// How long the switcher waits before it shows, as niri's `open-delay-ms`.
pub const OPEN_DELAY: Duration = Duration::from_millis(150);
/// How long a window keeps the focus before it counts as used, as niri's `debounce-ms`.
const DEBOUNCE: Duration = Duration::from_millis(750);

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
    opened: Instant,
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

type Picture = smithay::backend::renderer::element::memory::MemoryRenderBuffer;

/// The kit's popover panel radius (`POPOVER_PANEL_RADIUS`); the strip's ends lie this far
/// beyond the screen's sides, so only its long edges show, as macOS Tahoe's band.
const STRIP_RADIUS: f32 = 26.0;
/// The resting selection's corner, as a share of its size.
const SELECTION_CORNER: f32 = 0.24;
/// Room around an icon its selection takes, as a share of the icon.
const SELECTION_PAD: f64 = 0.14;
/// How long the label's text takes to turn between its light and dark colours, as the
/// shell's (seconds).
const TONE_FADE: f32 = 0.12;

/// What the switcher shows now, as laid out: on which screen, its band, its icons and which
/// is selected, and the line under it.
#[derive(Clone)]
pub struct Shown {
    pub output: String,
    pub band: Rect,
    pub icon: f64,
    pub icons: Vec<(WindowId, Rect, Option<Picture>)>,
    pub selected: usize,
    pub label: Option<String>,
}

/// How the switcher's glass moves, with the kit's own motions: the strip comes and goes as
/// the kit's Dialog pane (`DialogMotion`: a spring from 0.92 up with a fade in, a short fade
/// and shrink out), and the selection is a Tabs lens (`agentwm_gfx::liquid::Tabs`) that
/// travels from icon to icon and rests as a flat highlight.
pub struct Look {
    motion: agentwm_gfx::liquid::DialogMotion,
    tabs: Option<(Vec<WindowId>, agentwm_gfx::liquid::Tabs)>,
    shown: Option<Shown>,
    last: Option<Duration>,
    /// Whether it still moves, so frames keep coming.
    pub moving: bool,
    /// How light the page under the label's glass came out (f32 bits, NaN while unknown), as
    /// the renderer last read it.
    pub light: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// The label's text colour, from light glass (0) to dark (1).
    dark: f32,
}

/// One frame of the switcher, logical from the screen's corner.
pub struct LookFrame {
    /// The strip's glass body, grown with the opening.
    pub strip: [f32; 4],
    pub icons: Vec<(Rect, Option<Picture>)>,
    pub icon: f64,
    /// How far it has come in (opacity) and how big it is.
    pub alpha: f32,
    pub scale: f32,
    /// The resting selection: its rect, corner and opacity.
    pub highlight: Option<([f32; 4], f32, f32)>,
    /// The selection's lens while it travels.
    pub selection: Option<agentwm_gfx::liquid::Lens>,
    /// The selected icon drawn again over a frosted lens (the kit's front layer for the
    /// selected label), and how strongly.
    pub front: Option<(Rect, Option<Picture>, f32)>,
    pub label: Option<String>,
    /// Where the label's top centre is before growing, and the centre things grow around.
    pub label_at: [f32; 2],
    pub centre: [f32; 2],
    pub dark: f32,
}

fn arr(r: Rect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
}

/// `r` grown by `s` around `c`.
pub fn grow(r: [f32; 4], c: [f32; 2], s: f32) -> [f32; 4] {
    [
        c[0] + (r[0] - c[0]) * s,
        c[1] + (r[1] - c[1]) * s,
        r[2] * s,
        r[3] * s,
    ]
}

impl Default for Look {
    fn default() -> Look {
        Look {
            motion: Default::default(),
            tabs: None,
            shown: None,
            last: None,
            moving: false,
            light: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(f32::NAN.to_bits())),
            dark: 0.0,
        }
    }
}

fn selection_rect(icon: Rect) -> [f32; 4] {
    let pad = icon.w * SELECTION_PAD;
    arr(Rect::new(
        icon.x - pad,
        icon.y - pad,
        icon.w + 2. * pad,
        icon.h + 2. * pad,
    ))
}

impl Look {
    /// Moves on by `dt` seconds with the switcher showing `shown` (None once it closed), and
    /// gives the frame to draw while it shows or goes. `surface` is the page colour its glass
    /// is made for; `settle` jumps to the end of every motion, as with animations off.
    pub fn step(
        &mut self,
        shown: Option<Shown>,
        dt: f32,
        settle: bool,
        surface: [f32; 3],
    ) -> Option<LookFrame> {
        match shown {
            Some(now) => {
                let ids: Vec<WindowId> = now.icons.iter().map(|(id, _, _)| *id).collect();
                let track = arr(now.band);
                let rects: Vec<[f32; 4]> = now
                    .icons
                    .iter()
                    .map(|(_, r, _)| selection_rect(*r))
                    .collect();
                match &mut self.tabs {
                    Some((had, tabs)) if *had == ids && self.motion.is_open() => {
                        if tabs.selected != now.selected {
                            tabs.choose(now.selected, track, &rects);
                        }
                    }
                    _ => {
                        self.tabs = Some((
                            ids,
                            agentwm_gfx::liquid::Tabs::new(now.selected, now.icons.len()),
                        ))
                    }
                }
                self.motion.open();
                self.shown = Some(now);
            }
            None => self.motion.close(),
        }
        let shown = self.shown.as_ref()?;
        let track = arr(shown.band);
        let rects: Vec<[f32; 4]> = shown
            .icons
            .iter()
            .map(|(_, r, _)| selection_rect(*r))
            .collect();
        let light = f32::from_bits(self.light.load(std::sync::atomic::Ordering::Relaxed));
        let target = if light.is_nan() { 0.0 } else { 1.0 - light };
        let step = |look: &mut Look, dt: f32| {
            let mut moving = look.motion.step(dt);
            if let Some((_, tabs)) = &mut look.tabs {
                moving |= tabs.step(track, &rects, agentwm_gfx::liquid::Pointer::default(), dt);
            }
            look.dark = if dt >= 1.0 {
                target
            } else {
                look.dark + (target - look.dark) * (1.0 - (-dt / TONE_FADE).exp())
            };
            if (look.dark - target).abs() < 0.01 {
                look.dark = target;
            }
            moving || look.dark != target
        };
        self.moving = if settle {
            let mut moving = true;
            for _ in 0..600 {
                moving = step(self, 1.0 / 60.0);
                if !moving {
                    break;
                }
            }
            moving
        } else {
            step(self, dt)
        };
        if !self.motion.visible() {
            self.shown = None;
            self.tabs = None;
            self.moving = false;
            return None;
        }
        let shown = self.shown.as_ref()?;
        let (alpha, scale) = (self.motion.opacity(), self.motion.scale());
        let band = arr(shown.band);
        let centre = [band[0] + band[2] / 2.0, band[1] + band[3] / 2.0];
        let strip = grow(
            [
                band[0] - STRIP_RADIUS,
                band[1],
                band[2] + 2.0 * STRIP_RADIUS,
                band[3],
            ],
            centre,
            scale,
        );
        let icons: Vec<(Rect, Option<Picture>)> = shown
            .icons
            .iter()
            .map(|(_, r, image)| {
                let [x, y, w, h] = grow(arr(*r), centre, scale);
                (
                    Rect::new(x as f64, y as f64, w as f64, h as f64),
                    image.clone(),
                )
            })
            .collect();
        let (highlight, selection, front) = match &self.tabs {
            Some((_, tabs)) => {
                let op = tabs.highlight_opacity() * alpha;
                let highlight = rects.get(tabs.selected).filter(|_| op > 0.004).map(|r| {
                    let r = grow(*r, centre, scale);
                    (r, r[3] * SELECTION_CORNER, op)
                });
                let selection = tabs.lens(track, surface).map(|mut lens| {
                    let size = rects.first().map_or(lens.hy * 2.0, |r| r[3]);
                    lens.radius = size * SELECTION_CORNER;
                    lens
                });
                let front = tabs
                    .front_layer(track)
                    .zip(icons.get(tabs.selected))
                    .map(|((frost, _), (r, image))| (*r, image.clone(), frost * alpha));
                (highlight, selection, front)
            }
            None => (None, None, None),
        };
        Some(LookFrame {
            strip,
            icons,
            icon: shown.icon * scale as f64,
            alpha,
            scale,
            highlight,
            selection,
            front,
            label: shown.label.clone(),
            label_at: [centre[0], band[1] + band[3] + 16.0],
            centre,
            dark: self.dark,
        })
    }
}

/// What the switcher draws on its screen this frame.
pub struct SwitcherView {
    pub frame: LookFrame,
    /// The label painted by the compositor's own interface, and its place (logical).
    pub label: Option<(Picture, [f32; 4])>,
    /// Its glass, behind everything else of it: the strip, then the label's.
    pub strip: agentwm_gfx::liquid::Lens,
    pub label_glass: Option<agentwm_gfx::liquid::Lens>,
    pub light: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub glass: bool,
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
            opened: Instant::now(),
        });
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
            && let Some(id) = ui.list.under(local, pos.x - area.x, pos.y - area.y)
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
            ui.list.under(local, pos.x - area.x, pos.y - area.y)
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

    /// What the switcher shows now on its screen, laid out; None while it does not show.
    fn switcher_shown_now(&mut self, scale: i32) -> Option<Shown> {
        if !self.switcher_shown() {
            return None;
        }
        let (_, area) = self.switcher_area()?;
        let local = Rect::new(0., 0., area.w, area.h);
        let ui = self.switcher.as_ref()?;
        let strip = ui.list.strip(local);
        let current = ui.list.current();
        let apps: HashMap<WindowId, Option<String>> =
            ui.list.shown().map(|c| (c.id, c.app_id.clone())).collect();
        let px = (strip.icon * scale as f64).round() as u32;
        let selected = strip
            .icons
            .iter()
            .position(|(id, _)| Some(*id) == current)
            .unwrap_or(0);
        // Under the row: the picked window's title while only one app's windows show, or which
        // windows show when not all of them.
        let label = if ui.list.app_filter().is_some() {
            current
                .and_then(|id| self.windows.get(&id))
                .and_then(|w| w.toplevel().and_then(|t| crate::state::toplevel_names(t).1))
                .filter(|t| !t.trim().is_empty())
        } else {
            match ui.list.scope() {
                Scope::All => None,
                Scope::Workspace => Some("Bu çalışma alanındakiler".to_string()),
                Scope::Output => Some("Bu ekrandakiler".to_string()),
            }
        };
        let output = ui.output.clone();
        let icons = strip
            .icons
            .iter()
            .map(|(id, rect)| {
                let image = apps
                    .get(id)
                    .cloned()
                    .flatten()
                    .and_then(|app| self.app_icon(&app, px));
                (*id, *rect, image)
            })
            .collect();
        Some(Shown {
            output,
            band: strip.band,
            icon: strip.icon,
            icons,
            selected,
            label,
        })
    }

    /// What to draw for the switcher on `output`, while it shows or goes there.
    pub fn switcher_view(&mut self, output: &Output, scale: i32) -> Option<SwitcherView> {
        let shown = self.switcher_shown_now(scale);
        let mine = shown.as_ref().map(|s| s.output.as_str()).or(self
            .switcher_look
            .shown
            .as_ref()
            .map(|s| s.output.as_str()))?;
        if mine != output.name() {
            return None;
        }
        let now = self.anim_now();
        let dt = self
            .switcher_look
            .last
            .map_or(0.0, |last| now.saturating_sub(last).as_secs_f32());
        self.switcher_look.last = Some(now);
        let settle = !self.config.animations.enabled;
        let frame = self.switcher_look.step(shown, dt, settle, SURFACE)?;
        let glass = cfg!(feature = "glass") && self.config.glass.enabled;
        let dark = if glass { frame.dark } else { 1.0 };
        let label = frame.label.as_ref().map(|text| {
            let node = label_node(text);
            let painted = self
                .own_ui
                .paint("switcher-label", &node, scale, dark, SURFACE);
            let [w, h] = painted.size;
            let at = [frame.label_at[0] - w / 2.0, frame.label_at[1], w, h];
            (
                painted.buffer,
                crate::switcher::grow(at, frame.centre, frame.scale),
            )
        });
        if label.is_none() {
            self.own_ui.forget("switcher-label");
        }
        let strip = agentwm_gfx::liquid::Lens::surface_pane(
            frame.strip[0],
            frame.strip[1],
            frame.strip[2],
            frame.strip[3],
            STRIP_RADIUS * frame.scale,
            SURFACE,
        )
        .with_opacity(frame.alpha);
        let label_glass = label.as_ref().map(|(_, [x, y, w, h])| {
            agentwm_gfx::liquid::Lens::surface_pane(*x, *y, *w, *h, h / 2.0, SURFACE)
                .with_opacity(frame.alpha)
        });
        Some(SwitcherView {
            frame,
            label,
            strip,
            label_glass,
            light: self.switcher_look.light.clone(),
            glass,
        })
    }
}

/// The page colour the switcher's glass is made for before it reads what is really under it,
/// as the islands'.
const SURFACE: [f32; 3] = [0.87, 0.875, 0.886];

/// The line under the strip, as the kit's text on glass.
fn label_node(text: &str) -> agentwm_ui::Node {
    agentwm_ui::Node::Row {
        children: vec![agentwm_ui::Node::Text {
            text: text.to_string(),
            style: agentwm_ui::Style::new(15.0, 500),
            colour: agentwm_ui::Colour::TEXT,
        }],
        gap: 0.0,
        pad: [9.0, 18.0, 9.0, 18.0],
        align: agentwm_ui::Align::Center,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 144.0;

    fn shown(selected: usize, label: Option<&str>) -> Shown {
        let strip = Switcher::new(
            (0..3)
                .map(|i| Candidate {
                    id: WindowId(i),
                    stamp: Some(10 - i),
                    app_id: Some(format!("app{i}")),
                    on_workspace: true,
                    on_output: true,
                    width: 800.,
                    height: 600.,
                })
                .collect(),
        )
        .strip(Rect::new(0., 0., 1280., 720.));
        Shown {
            output: "HEADLESS-1".into(),
            band: strip.band,
            icon: strip.icon,
            icons: strip.icons.iter().map(|(id, r)| (*id, *r, None)).collect(),
            selected,
            label: label.map(String::from),
        }
    }

    #[test]
    fn the_strip_opens_as_the_kits_dialog_and_goes_after_it_closes() {
        let mut look = Look::default();
        let first = look
            .step(Some(shown(1, None)), 0.0, false, SURFACE)
            .unwrap();
        assert!(first.alpha < 0.05 && (first.scale - 0.92).abs() < 0.01);
        assert!(first.strip[2] < 1280.0, "it grows from smaller");
        let mut last = first;
        for _ in 0..200 {
            last = look.step(Some(shown(1, None)), DT, false, SURFACE).unwrap();
        }
        assert!(!look.moving, "it comes to rest");
        assert!((last.alpha - 1.0).abs() < 1e-3 && (last.scale - 1.0).abs() < 1e-3);
        // At rest the strip reaches past both sides of the screen, so only its long edges show.
        assert!(last.strip[0] < 0.0 && last.strip[0] + last.strip[2] > 1280.0);
        let (rect, _, op) = last.highlight.expect("the selection rests as a highlight");
        assert!(op > 0.99 && last.selection.is_none());
        let icon = last.icons[1].0;
        assert!(rect[0] < icon.x as f32 && rect[0] + rect[2] > icon.right() as f32);
        let mut frames = 0;
        while look.step(None, DT, false, SURFACE).is_some() {
            frames += 1;
            assert!(frames < 100, "it never went");
        }
        assert!(
            (15..40).contains(&frames),
            "the kit's 0.15 s exit, {frames} frames"
        );
        assert!(!look.moving);
    }

    #[test]
    fn a_new_selection_travels_there_as_a_lens_and_rests_again() {
        let mut look = Look::default();
        look.step(Some(shown(1, None)), 0.0, true, SURFACE);
        let mut xs = Vec::new();
        for i in 0..300 {
            let f = look.step(Some(shown(2, None)), DT, false, SURFACE).unwrap();
            if let Some(lens) = &f.selection {
                assert!(lens.over, "the lens lies over the icons");
                assert!(
                    f.highlight.is_none(),
                    "no flat highlight under a travelling lens"
                );
                xs.push(lens.left + lens.cx);
            }
            if i > 10 && !look.moving {
                break;
            }
        }
        assert!(xs.len() > 10, "the lens shows while it travels");
        assert!(xs.windows(2).filter(|w| w[1] < w[0] - 0.5).count() < 3);
        let f = look.step(Some(shown(2, None)), DT, false, SURFACE).unwrap();
        let (rect, _, _) = f.highlight.expect("rests on the new icon");
        let icon = f.icons[2].0;
        assert!(rect[0] < icon.x as f32 && rect[0] + rect[2] > icon.right() as f32);
    }

    #[test]
    fn with_animations_off_everything_is_at_its_end_at_once() {
        let mut look = Look::default();
        let f = look
            .step(Some(shown(0, Some("x"))), 0.0, true, SURFACE)
            .unwrap();
        assert_eq!((f.alpha, f.scale), (1.0, 1.0));
        let f = look
            .step(Some(shown(2, Some("x"))), 0.0, true, SURFACE)
            .unwrap();
        assert!(f.selection.is_none() && f.highlight.is_some());
        assert!(look.step(None, 0.0, true, SURFACE).is_none());
    }

    #[test]
    fn the_labels_text_follows_the_glass_it_came_out_on() {
        let mut look = Look::default();
        let f = look
            .step(Some(shown(0, Some("x"))), 0.0, true, SURFACE)
            .unwrap();
        assert_eq!(f.dark, 0.0, "dark text until the glass is read");
        look.light
            .store(0.1f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
        let f = look
            .step(Some(shown(0, Some("x"))), DT, false, SURFACE)
            .unwrap();
        assert!(f.dark > 0.0 && f.dark < 0.9 && look.moving, "it fades");
        let f = look
            .step(Some(shown(0, Some("x"))), 0.0, true, SURFACE)
            .unwrap();
        assert!((f.dark - 0.9).abs() < 1e-3);
    }

    /// Not a check: the CPU cost of a switcher frame (the look's step, its lenses and painting
    /// its label with agentwm-ui), at rest and while the selection and label change. Prints
    /// mean and p95.
    #[test]
    #[ignore]
    fn switcher_frame_bench() {
        let mut look = Look::default();
        let mut own = crate::own_ui::OwnUi::default();
        let titles = ["Firefox — agentwm", "Terminal", "Dosyalar"];
        let mut run = |name: &str, frames: usize, change: bool| {
            let mut times = Vec::new();
            let paints = own.paints.len();
            for i in 0..frames {
                let sel = if change { (i / 20) % 3 } else { 1 };
                let title = if change {
                    titles[(i / 45) % 3]
                } else {
                    titles[0]
                };
                let began = std::time::Instant::now();
                let f = look
                    .step(Some(shown(sel, Some(title))), DT, false, SURFACE)
                    .unwrap();
                let painted = own.paint("switcher-label", &label_node(title), 2, f.dark, SURFACE);
                let _ = agentwm_gfx::liquid::Lens::surface_pane(
                    f.strip[0], f.strip[1], f.strip[2], f.strip[3], 26.0, SURFACE,
                )
                .with_opacity(f.alpha);
                std::hint::black_box((&painted.buffer, &f.selection));
                times.push(began.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            let mean = times.iter().sum::<f64>() / times.len() as f64;
            let p95 = times[times.len() * 95 / 100];
            println!(
                "{name}: mean={mean:.4}ms p95={p95:.4}ms max={:.4}ms paints={}",
                times.last().unwrap(),
                own.paints.len() - paints
            );
        };
        run("warm-up", 200, true);
        run("at rest", 1000, false);
        run("moving", 1000, true);
    }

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
