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

/// The kit's popover panel radius (`POPOVER_PANEL_RADIUS`), the panel's corners.
pub const PANEL_RADIUS: f32 = 26.0;
/// The resting selection's corner, as a share of its size.
const SELECTION_CORNER: f32 = 0.24;
/// Room around an icon its selection takes, as a share of the icon.
const SELECTION_PAD: f64 = 0.14;
/// How long the label's text takes to turn between its light and dark colours, as the
/// shell's (seconds).
const TONE_FADE: f32 = 0.12;

/// What the switcher shows now, as laid out: on which screen, its panel, its icons and which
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

/// How the switcher's glass moves, with the kit's own motions: the panel comes and goes as
/// the kit's Dialog pane (`DialogMotion`: a spring from 0.92 up with a fade in, a short fade
/// and shrink out), and the selection keeps its resting shape and only slides from icon to
/// icon on the kit's Tabs slide spring (`springs::SLIDE`).
pub struct Look {
    motion: agentwm_gfx::liquid::DialogMotion,
    /// The icons the selection slides over, and where its left side is.
    slide: Option<(Vec<WindowId>, agentwm_gfx::liquid::Spring)>,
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
    /// The panel, grown with the opening; and where it rests.
    pub strip: [f32; 4],
    pub panel: [f32; 4],
    pub icons: Vec<(Rect, Option<Picture>)>,
    pub icon: f64,
    /// How far it has come in (opacity) and how big it is.
    pub alpha: f32,
    pub scale: f32,
    /// The selection: its rect, corner and opacity.
    pub highlight: Option<([f32; 4], f32, f32)>,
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
            slide: None,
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
    /// gives the frame to draw while it shows or goes. `settle` jumps to the end of every
    /// motion, as with animations off.
    pub fn step(&mut self, shown: Option<Shown>, dt: f32, settle: bool) -> Option<LookFrame> {
        match shown {
            Some(now) => {
                let ids: Vec<WindowId> = now.icons.iter().map(|(id, _, _)| *id).collect();
                let goal = now
                    .icons
                    .get(now.selected)
                    .map_or(0.0, |(_, r, _)| selection_rect(*r)[0]);
                // A new list (opened, or windows came or went) starts the selection in place.
                if !(self.motion.is_open()
                    && self.slide.as_ref().is_some_and(|(had, _)| *had == ids))
                {
                    self.slide = Some((ids, agentwm_gfx::liquid::Spring::at(goal)));
                }
                self.motion.open();
                self.shown = Some(now);
            }
            None => self.motion.close(),
        }
        let shown = self.shown.as_ref()?;
        let rects: Vec<[f32; 4]> = shown
            .icons
            .iter()
            .map(|(_, r, _)| selection_rect(*r))
            .collect();
        let goal = rects.get(shown.selected).map_or(0.0, |r| r[0]);
        let light = f32::from_bits(self.light.load(std::sync::atomic::Ordering::Relaxed));
        let target = if light.is_nan() { 0.0 } else { 1.0 - light };
        let step = |look: &mut Look, dt: f32| {
            let mut moving = look.motion.step(dt);
            if let Some((_, x)) = &mut look.slide {
                moving |= x.step(goal, agentwm_gfx::liquid::tokens::springs::SLIDE, dt);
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
            self.slide = None;
            self.moving = false;
            return None;
        }
        let shown = self.shown.as_ref()?;
        let (alpha, scale) = (self.motion.opacity(), self.motion.scale());
        let band = arr(shown.band);
        let centre = [band[0] + band[2] / 2.0, band[1] + band[3] / 2.0];
        let strip = grow(band, centre, scale);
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
        // The resting shape, only its left side sliding.
        let highlight = self
            .slide
            .as_ref()
            .zip(rects.get(shown.selected))
            .map(|((_, x), r)| {
                let r = grow([x.x, r[1], r[2], r[3]], centre, scale);
                (r, r[3] * SELECTION_CORNER, alpha)
            });
        Some(LookFrame {
            strip,
            panel: band,
            icons,
            icon: shown.icon * scale as f64,
            alpha,
            scale,
            highlight,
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
    /// The plain panels painted by the compositor's own interface, shadow room included, and
    /// their places (logical): the icons' and the label's.
    pub panel: (Picture, [f32; 4]),
    pub label_panel: Option<(Picture, [f32; 4])>,
    /// The selection's glass, in front of the icon it is on.
    pub selector: Option<agentwm_gfx::liquid::Lens>,
    /// Clear glass behind the panel that is never seen: it reads how light the page under the
    /// panel is, for the panel's tone.
    pub probe: agentwm_gfx::liquid::Lens,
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
        let frame = self.switcher_look.step(shown, dt, settle)?;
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
        let panel = self.paint_plain(
            "switcher-panel",
            frame.panel,
            PANEL_RADIUS,
            &frame,
            scale,
            dark,
        );
        let label_panel = label.as_ref().map(|(_, r)| {
            let s = frame.scale.max(0.01);
            let rest = [
                frame.label_at[0] - r[2] / s / 2.0,
                frame.label_at[1],
                r[2] / s,
                r[3] / s,
            ];
            self.paint_plain(
                "switcher-label-panel",
                rest,
                rest[3] / 2.0,
                &frame,
                scale,
                dark,
            )
        });
        if label_panel.is_none() {
            self.own_ui.forget("switcher-label-panel");
        }
        let selector = frame
            .highlight
            .map(|(r, corner, alpha)| selector_glass(r, corner, alpha, dark));
        let probe = clear_glass(frame.strip, PANEL_RADIUS * frame.scale, 0.0);
        Some(SwitcherView {
            frame,
            label,
            panel,
            label_panel,
            selector,
            probe,
            light: self.switcher_look.light.clone(),
            glass,
        })
    }
}

impl State {
    /// A plain panel resting at `rest` with corners of `radius`, painted on the CPU, and where
    /// its picture goes this frame (grown with the opening).
    fn paint_plain(
        &mut self,
        name: &'static str,
        rest: [f32; 4],
        radius: f32,
        frame: &LookFrame,
        scale: i32,
        dark: f32,
    ) -> (Picture, [f32; 4]) {
        let painted = self
            .own_ui
            .paint_panel(name, [rest[2], rest[3]], radius, scale, dark);
        let m = crate::own_ui::PANEL_MARGIN;
        let at = [rest[0] - m, rest[1] - m, painted.size[0], painted.size[1]];
        (painted.buffer, grow(at, frame.centre, frame.scale))
    }
}

/// The selection's glass over `r`: the kit's Tabs lens, clear, in the tone of the panel under
/// it, faded in by `alpha`.
fn selector_glass(r: [f32; 4], corner: f32, alpha: f32, dark: f32) -> agentwm_gfx::liquid::Lens {
    agentwm_gfx::liquid::tabs::selection_lens(r, corner, crate::own_ui::popover::fill(dark))
        .with_opacity(alpha)
}

/// The page colour the switcher's glass is made for before it reads what is really under it,
/// as the islands'.
const SURFACE: [f32; 3] = [0.87, 0.875, 0.886];

/// The kit's clear glass over `r` with `corner`, faded in by `alpha`: no tint, it only bends
/// what is behind it.
fn clear_glass(r: [f32; 4], corner: f32, alpha: f32) -> agentwm_gfx::liquid::Lens {
    agentwm_gfx::liquid::Lens::clear_pane(r[0], r[1], r[2], r[3], corner, SURFACE)
        .with_opacity(alpha)
}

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
        shown_of(3, selected, label)
    }

    fn shown_of(n: u64, selected: usize, label: Option<&str>) -> Shown {
        let strip = Switcher::new(
            (0..n)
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
        let first = look.step(Some(shown(1, None)), 0.0, false).unwrap();
        assert!(first.alpha < 0.05 && (first.scale - 0.92).abs() < 0.01);
        assert!(first.strip[2] < 1280.0, "it grows from smaller");
        let mut last = first;
        for _ in 0..200 {
            last = look.step(Some(shown(1, None)), DT, false).unwrap();
        }
        assert!(!look.moving, "it comes to rest");
        assert!((last.alpha - 1.0).abs() < 1e-3 && (last.scale - 1.0).abs() < 1e-3);
        // At rest the panel lies in the middle of the screen, as wide as its icons need.
        let [x, y, w, h] = last.strip;
        assert!((x + w / 2.0 - 640.0).abs() <= 1.0 && (y + h / 2.0 - 360.0).abs() <= 1.0);
        assert!(x > 0.0 && w < 600.0);
        let (rect, _, op) = last.highlight.expect("the selection rests as a highlight");
        assert!(op > 0.99);
        let icon = last.icons[1].0;
        assert!(rect[0] < icon.x as f32 && rect[0] + rect[2] > icon.right() as f32);
        let mut frames = 0;
        while look.step(None, DT, false).is_some() {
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
    fn a_new_selection_only_slides_there_keeping_its_size() {
        let mut look = Look::default();
        let rest = look.step(Some(shown(1, None)), 0.0, true).unwrap();
        let (from, corner, _) = rest.highlight.unwrap();
        let mut xs = Vec::new();
        for i in 0..300 {
            let f = look.step(Some(shown(2, None)), DT, false).unwrap();
            let (r, c, op) = f.highlight.expect("the selection shows all the way");
            assert_eq!(
                (r[1], r[2], r[3], c, op),
                (from[1], from[2], from[3], corner, 1.0)
            );
            assert_eq!(f.strip, rest.strip, "the panel stays still");
            xs.push(r[0]);
            if i > 10 && !look.moving {
                break;
            }
        }
        assert!(xs.len() > 10, "it slides rather than jumps");
        assert!(xs.len() < 144, "and settles within a second: {}", xs.len());
        assert!(xs.windows(2).filter(|w| w[1] < w[0] - 0.5).count() < 3);
        let f = look.step(Some(shown(2, None)), DT, false).unwrap();
        let (rect, _, _) = f.highlight.expect("rests on the new icon");
        let icon = f.icons[2].0;
        assert!(rect[0] < icon.x as f32 && rect[0] + rect[2] > icon.right() as f32);
    }

    #[test]
    fn the_panel_follows_the_number_of_apps_and_is_not_glass() {
        let mut look = Look::default();
        let two = look.step(Some(shown_of(2, 0, None)), 0.0, true).unwrap();
        let five = look.step(Some(shown_of(5, 0, None)), 0.0, true).unwrap();
        assert!(five.strip[2] > two.strip[2] + 200.0, "wider with more apps");
        for s in [two.strip, five.strip] {
            assert!((s[0] + s[2] / 2.0 - 640.0).abs() <= 1.0);
            assert!((s[1] + s[3] / 2.0 - 360.0).abs() <= 1.0);
        }
        // The panel is the kit's plain popover, painted on the CPU: opaque fill, no glass.
        let mut own = crate::own_ui::OwnUi::default();
        let size = [five.panel[2], five.panel[3]];
        let painted = own.paint_panel("p", size, PANEL_RADIUS, 1, 0.0);
        assert!(painted.lenses.is_empty(), "the panel is not glass");
        let m = crate::own_ui::PANEL_MARGIN;
        assert_eq!(painted.size, [size[0] + 2.0 * m, size[1] + 2.0 * m]);
    }

    #[test]
    fn the_selector_is_clear_glass_of_one_size_that_only_moves_across() {
        let mut look = Look::default();
        let rest = look.step(Some(shown_of(5, 1, None)), 0.0, true).unwrap();
        let (r, corner, alpha) = rest.highlight.unwrap();
        let first = selector_glass(r, corner, alpha, 0.0);
        let refr = first.refraction.unwrap();
        assert_eq!((refr.frost, refr.blur), (0.0, 0.0), "clear glass");
        assert!(refr.refract > 0.0, "it bends what is under it");
        assert!(first.over && first.tabs_lens);
        assert_eq!(first.radius, corner);
        let mut lefts = Vec::new();
        for _ in 0..300 {
            let f = look.step(Some(shown_of(5, 3, None)), DT, false).unwrap();
            let (r, corner, alpha) = f.highlight.unwrap();
            let lens = selector_glass(r, corner, alpha, 0.0);
            assert_eq!(
                (
                    lens.top,
                    lens.width,
                    lens.height,
                    lens.hx,
                    lens.hy,
                    lens.radius
                ),
                (
                    first.top,
                    first.width,
                    first.height,
                    first.hx,
                    first.hy,
                    first.radius
                ),
                "only its place across changes"
            );
            assert_eq!(lens.refraction.unwrap(), refr, "the material never changes");
            lefts.push(lens.left);
            if !look.moving {
                break;
            }
        }
        assert!(lefts.len() > 10, "it slides");
        assert!(lefts.last().unwrap() > &(first.left + 100.0), "to icon 3");
    }

    #[test]
    fn with_animations_off_everything_is_at_its_end_at_once() {
        let mut look = Look::default();
        let f = look.step(Some(shown(0, Some("x"))), 0.0, true).unwrap();
        assert_eq!((f.alpha, f.scale), (1.0, 1.0));
        let f = look.step(Some(shown(2, Some("x"))), 0.0, true).unwrap();
        assert!(f.highlight.is_some());
        assert!(look.step(None, 0.0, true).is_none());
    }

    #[test]
    fn the_labels_text_follows_the_glass_it_came_out_on() {
        let mut look = Look::default();
        let f = look.step(Some(shown(0, Some("x"))), 0.0, true).unwrap();
        assert_eq!(f.dark, 0.0, "dark text until the glass is read");
        look.light
            .store(0.1f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
        let f = look.step(Some(shown(0, Some("x"))), DT, false).unwrap();
        assert!(f.dark > 0.0 && f.dark < 0.9 && look.moving, "it fades");
        let f = look.step(Some(shown(0, Some("x"))), 0.0, true).unwrap();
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
                let f = look.step(Some(shown(sel, Some(title))), DT, false).unwrap();
                let painted = own.paint("switcher-label", &label_node(title), 2, f.dark, SURFACE);
                let _ = clear_glass(f.strip, PANEL_RADIUS, f.alpha);
                std::hint::black_box((&painted.buffer, &f.highlight));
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
