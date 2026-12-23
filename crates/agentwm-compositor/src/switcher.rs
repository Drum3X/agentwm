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

/// The panel's corners, concentric with the selection inside it (docs/TASARIM.md): the
/// selection's corner plus the room between it and the panel's edge, for icons `icon` wide in
/// a band `band_h` tall.
pub fn panel_radius(icon: f64, band_h: f64) -> f32 {
    let sel = icon * (1.0 + 2.0 * SELECTION_PAD);
    agentwm_gfx::design::concentric(sel as f32 * SELECTION_CORNER, ((band_h - sel) / 2.0) as f32)
}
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

/// The selection's slide: the kit's Tabs slide speed, critically damped.
const SELECT_SLIDE: agentwm_gfx::liquid::tokens::Motion = agentwm_gfx::liquid::tokens::Motion {
    omega: agentwm_gfx::liquid::tokens::springs::SLIDE.omega,
    zeta: 1.0,
};

/// How the switcher's glass moves, with the kit's own motions: the panel comes and goes as
/// the kit's Dialog pane (`DialogMotion`: a spring from 0.92 up with a fade in, a short fade
/// and shrink out), and the selection keeps its resting shape and only slides from icon to
/// icon, critically damped (`SELECT_SLIDE`): no overshoot, never past the panel's edge.
pub struct Look {
    motion: agentwm_gfx::liquid::DialogMotion,
    /// Where the selection's left side is.
    slide: Option<agentwm_gfx::liquid::Spring>,
    shown: Option<Shown>,
    /// The clock at the last frame, which the next one counts its refreshes from (and frame
    /// traces).
    pub last: Option<Duration>,
    /// Whether it still moves, so frames keep coming.
    pub moving: bool,
    /// The last frame it gave: the time it moved by, its scale and opacity (for frame traces).
    pub drawn: Option<[f32; 3]>,
    /// How light the page under the label's glass came out (f32 bits, NaN while unknown), as
    /// the renderer last read it.
    pub light: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// The glass's material and the label's text colour, from light (0) to dark (1).
    dark: f32,
    /// The theme's appearance (0 light, 1 dark): what `dark` goes to. The page under the panel
    /// does not pick it, as on macOS.
    pub appearance: f32,
}

/// One frame of the switcher, logical from the screen's corner.
pub struct LookFrame {
    /// The panel, grown with the opening; and where it rests.
    pub strip: [f32; 4],
    pub panel: [f32; 4],
    pub icons: Vec<(Rect, Option<Picture>)>,
    pub icon: f64,
    /// The panel's corner at rest (it grows with `scale`).
    pub radius: f32,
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
    /// The first frame of an opening: the glass probes forget the page they read before.
    pub fresh: bool,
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
            motion: agentwm_gfx::liquid::DialogMotion::with(FEEL),
            slide: None,
            shown: None,
            last: None,
            moving: false,
            drawn: None,
            light: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(f32::NAN.to_bits())),
            dark: 1.0,
            appearance: 1.0,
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

/// The switcher's coming and going: the kit's Dialog motion, gentler. It grows from 0.96 on a
/// critically damped spring (no overshoot, settled in about 0.3 s) while fading in over 0.25 s,
/// and shrinks back to 0.96 while fading out over 0.22 s on the kit's ease-out curve.
pub const FEEL: agentwm_gfx::liquid::DialogFeel = agentwm_gfx::liquid::DialogFeel {
    enter_scale: 0.96,
    enter_spring: agentwm_gfx::liquid::Motion {
        omega: 15.0,
        zeta: 1.0,
    },
    enter_fade: 0.25,
    exit_time: 0.22,
    exit_scale: 0.96,
};

/// The longest step one frame moves the motions by (seconds): a late frame slows them down
/// rather than making them jump.
const MAX_DT: f32 = 1.0 / 30.0;

/// [`Look::tick`] for any piece of the compositor's own interface: `last` is when it last
/// moved on, `moving` whether it was moving then.
pub fn refresh_step(last: &mut Option<Duration>, moving: bool, now: Duration, refresh: f32) -> f32 {
    let since = last.map_or(0.0, |last| now.saturating_sub(last).as_secs_f32());
    *last = Some(now);
    let refresh = refresh.clamp(1.0 / 1000.0, MAX_DT);
    if !moving {
        return refresh;
    }
    ((since / refresh).round().max(1.0) * refresh).min(MAX_DT)
}

impl Look {
    /// The time to move on by for a frame drawn at `now` on a screen that refreshes every
    /// `refresh` seconds. Frames reach the screen on its refreshes, so the time moved is a whole
    /// number of refreshes: when a frame began a little early or late does not make the motion
    /// uneven. Nothing is drawn while the switcher rests, so the time since its last frame is
    /// not time it moved: the first frame after rest moves by one refresh.
    pub fn tick(&mut self, now: Duration, refresh: f32) -> f32 {
        refresh_step(&mut self.last, self.moving, now, refresh)
    }

    /// Moves on by `dt` seconds with the switcher showing `shown` (None once it closed), and
    /// gives the frame to draw while it shows or goes. `settle` jumps to the end of every
    /// motion, as with animations off.
    pub fn step(&mut self, shown: Option<Shown>, dt: f32, settle: bool) -> Option<LookFrame> {
        let fresh = shown.is_some() && !self.motion.visible();
        match shown {
            Some(now) => {
                let goal = now
                    .icons
                    .get(now.selected)
                    .map_or(0.0, |(_, r, _)| selection_rect(*r)[0]);
                // Only on opening does the selection start in place; while open it slides from
                // where it is, also when windows come or go or the panel changes width.
                if !(self.motion.is_open() && self.slide.is_some()) {
                    self.slide = Some(agentwm_gfx::liquid::Spring::at(goal));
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
        // The material is the appearance's: an opening takes it at once, and only a changed
        // appearance (the config saved while open) eases over to the other one.
        let target = self.appearance.clamp(0.0, 1.0);
        if fresh {
            self.dark = target;
        }
        let step = |look: &mut Look, dt: f32| {
            let dt = dt.min(MAX_DT);
            let mut moving = look.motion.step(dt);
            if let Some(x) = &mut look.slide {
                let before = x.x;
                moving |= x.step(goal, SELECT_SLIDE, dt);
                // Never past the icon it goes to, nor out past the first or last icon.
                let (lo, hi) = rects
                    .iter()
                    .fold((goal, goal), |(lo, hi), r| (lo.min(r[0]), hi.max(r[0])));
                if (before - goal) * (x.x - goal) < 0.0 {
                    *x = agentwm_gfx::liquid::Spring::at(goal);
                }
                x.x = x.x.clamp(lo, hi);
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
            self.drawn = None;
            return None;
        }
        let shown = self.shown.as_ref()?;
        let (alpha, scale) = (self.motion.opacity(), self.motion.scale());
        self.drawn = Some([dt, scale, alpha]);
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
            .map(|(x, r)| {
                let r = grow([x.x, r[1], r[2], r[3]], centre, scale);
                (r, r[3] * SELECTION_CORNER, alpha)
            });
        Some(LookFrame {
            strip,
            panel: band,
            icons,
            icon: shown.icon * scale as f64,
            radius: panel_radius(shown.icon, shown.band.h),
            alpha,
            scale,
            highlight,
            label: shown.label.clone(),
            label_at: [centre[0], band[1] + band[3] + 16.0],
            centre,
            dark: self.dark,
            fresh,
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
    /// The frosted liquid glass of the panel (it also reads how light the page under the panel
    /// is, for the panel's tone), and of the label's.
    pub frost: agentwm_gfx::liquid::Lens,
    pub label_frost: Option<agentwm_gfx::liquid::Lens>,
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
        self.prepare_switcher();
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
        self.switcher_layout(scale)
    }

    /// Paints the open switcher's panel in both tones while it waits to show, so its first
    /// frames (and a page that turns light or dark under it) do not wait for the CPU.
    fn prepare_switcher(&mut self) {
        let Some(output) = self
            .switcher
            .as_ref()
            .and_then(|ui| self.output_named(&ui.output))
            .cloned()
        else {
            return;
        };
        let scale = output.current_scale().integer_scale();
        let Some(shown) = self.switcher_layout(scale) else {
            return;
        };
        let look = if cfg!(feature = "glass") && self.config.glass.enabled {
            crate::own_ui::PanelLook::Glass
        } else {
            crate::own_ui::PanelLook::GlassFallback
        };
        let size = [shown.band.w as f32, shown.band.h as f32];
        for dark in [0.0, 1.0] {
            self.own_ui.paint_panel(
                "switcher-panel",
                size,
                panel_radius(shown.icon, shown.band.h),
                scale,
                dark,
                look,
            );
        }
    }

    /// The switcher laid out on its screen, shown or not yet.
    fn switcher_layout(&mut self, scale: i32) -> Option<Shown> {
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
        let refresh = output
            .current_mode()
            .map_or(1.0 / 60.0, |m| 1000.0 / m.refresh.max(1000) as f32);
        let dt = self.switcher_look.tick(now, refresh);
        let settle = !self.config.animations.enabled;
        self.switcher_look.appearance = self.config.theme.appearance.dark();
        let frame = self.switcher_look.step(shown, dt, settle)?;
        let glass = cfg!(feature = "glass") && self.config.glass.enabled;
        let dark = if glass { frame.dark } else { 1.0 };
        // Text and edges are only light or dark, so they are not painted again on the CPU
        // while the page's tone eases; the glass eases on the GPU.
        let ink = f32::from(u8::from(dark > 0.5));
        let label = frame.label.as_ref().map(|text| {
            let node = label_node(text);
            let painted = self
                .own_ui
                .paint("switcher-label", &node, scale, ink, SURFACE);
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
        let look = if glass {
            crate::own_ui::PanelLook::Glass
        } else {
            crate::own_ui::PanelLook::GlassFallback
        };
        let panel = self.paint_plain(
            "switcher-panel",
            frame.panel,
            frame.radius,
            &frame,
            scale,
            ink,
            look,
        );
        let mut label_frost = None;
        let label_panel = label.as_ref().map(|(_, r)| {
            let s = frame.scale.max(0.01);
            let rest = [
                frame.label_at[0] - r[2] / s / 2.0,
                frame.label_at[1],
                r[2] / s,
                r[3] / s,
            ];
            let now = grow(rest, frame.centre, frame.scale);
            label_frost = Some(panel_glass(now, now[3] / 2.0, dark));
            self.paint_plain(
                "switcher-label-panel",
                rest,
                rest[3] / 2.0,
                &frame,
                scale,
                ink,
                look,
            )
        });
        if label_panel.is_none() {
            self.own_ui.forget("switcher-label-panel");
        }
        let selector = frame
            .highlight
            .map(|(r, corner, _)| selector_glass(r, corner, dark));
        let frost = panel_glass(frame.strip, frame.radius * frame.scale, dark);
        Some(SwitcherView {
            frame,
            label,
            panel,
            label_panel,
            selector,
            frost,
            label_frost,
            light: self.switcher_look.light.clone(),
            glass,
        })
    }
}

impl State {
    /// A plain panel resting at `rest` with corners of `radius`, painted on the CPU, and where
    /// its picture goes this frame (grown with the opening). Over glass only its edge and
    /// shadow are painted, around the [`panel_glass`] drawn on the GPU.
    #[allow(clippy::too_many_arguments)]
    fn paint_plain(
        &mut self,
        name: &'static str,
        rest: [f32; 4],
        radius: f32,
        frame: &LookFrame,
        scale: i32,
        dark: f32,
        look: crate::own_ui::PanelLook,
    ) -> (Picture, [f32; 4]) {
        let painted = self
            .own_ui
            .paint_panel(name, [rest[2], rest[3]], radius, scale, dark, look);
        let m = crate::own_ui::PANEL_MARGIN;
        let at = [rest[0] - m, rest[1] - m, painted.size[0], painted.size[1]];
        (painted.buffer, grow(at, frame.centre, frame.scale))
    }
}

/// The selection's glass over `r`: the kit's Tabs lens, clear, in the tone of the frosted
/// panel under it (it fades in with the panel as a whole, as it is drawn).
fn selector_glass(r: [f32; 4], corner: f32, dark: f32) -> agentwm_gfx::liquid::Lens {
    agentwm_gfx::liquid::tabs::selection_lens(r, corner, crate::own_ui::frosted::fallback(dark))
}

/// The page colour the switcher's glass is made for before it reads what is really under it,
/// as the islands'.
const SURFACE: [f32; 3] = [0.87, 0.875, 0.886];

/// How far the panel's rim pulls the page in, as a share of the screen (the kit's surface
/// pane: 0.065), and how sharply that falls off inward (the kit's: 12). Gentle, so a line or
/// an edge behind the rim bends a little instead of being drawn out into hooks or spikes.
pub const RIM_RADIAL: f32 = 0.02;
pub const RIM_BEND_CURVE: f32 = 4.0;
/// How far the rim's own refraction reaches (design units; the kit's surface pane: 44).
pub const RIM_REFRACT: f32 = 12.0;
/// The panel's blur and how much of it shows (the kit's surface pane: 10.25 and 0.89): about
/// half, so shapes behind stay softly recognisable, as macOS Tahoe's Alt-Tab glass.
pub const PANEL_BLUR: f32 = 5.0;
pub const PANEL_BLUR_MIX: f32 = 0.7;

/// The frosted liquid glass of a panel over `body` with `corner`, light or dark as `dark`:
/// the kit's surface pane (blur, frost, hairline rim, its material) with a gentle rim bend,
/// only for the switcher. On a dark page it is dark grey glass, not black. It fades as a
/// whole with the switcher (the element's fade), so it leaves no trail.
pub fn panel_glass(body: [f32; 4], corner: f32, dark: f32) -> agentwm_gfx::liquid::Lens {
    use crate::own_ui::frosted;
    let [x, y, w, h] = body;
    let light = 1.0 - dark.clamp(0.0, 1.0);
    let m = Material::eased(dark);
    let mut lens = agentwm_gfx::liquid::Lens::surface_pane(x, y, w, h, corner, SURFACE);
    lens.on_page_eased(frosted::fallback(dark), light);
    lens.color = [m.fill; 3];
    lens.fixed_color = true;
    lens.backdrop_range = Some(m.range);
    lens.tune.saturation = m.saturation;
    lens.tune.bend_curve = RIM_BEND_CURVE;
    if let Some(r) = lens.refraction.as_mut() {
        r.frost = m.fill_alpha;
        r.blur = PANEL_BLUR;
        r.blur_mix = PANEL_BLUR_MIX;
        r.radial = RIM_RADIAL;
        r.refract = RIM_REFRACT;
        r.dispersion = 0.0;
        r.magnify = 0.0;
    }
    lens
}

/// The panel's vibrancy material: the theme's (docs/LIQUIDGLASS.md §9).
pub use agentwm_gfx::theme::Material;

/// The line under the strip, as the kit's text on glass.
fn label_node(text: &str) -> agentwm_ui::Node {
    agentwm_ui::Node::Row {
        children: vec![agentwm_ui::Node::Text {
            text: text.to_string(),
            style: agentwm_ui::text_style(agentwm_ui::ts::BODY, 500),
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
        assert!(first.alpha < 0.05 && (first.scale - 0.96).abs() < 0.005);
        assert!(first.strip[2] < 1280.0, "it grows from smaller");
        let mut last = first;
        let (mut faded_in, mut grown) = (None, None);
        for i in 1..=200 {
            last = look.step(Some(shown(1, None)), DT, false).unwrap();
            assert!(last.scale <= 1.0 + 1e-4, "no overshoot: {}", last.scale);
            let t = i as f32 * DT;
            if last.alpha > 0.999 && faded_in.is_none() {
                faded_in = Some(t);
            }
            if (1.0 - last.scale) < 0.04 * 0.05 && grown.is_none() {
                grown = Some(t);
            }
        }
        // Gentler than the kit's dialog: an ease-out fade in over 0.25 s, 95 % grown in about 0.3 s.
        let (faded_in, grown) = (faded_in.unwrap(), grown.unwrap());
        assert!((0.2..0.26).contains(&faded_in), "faded in at {faded_in}");
        assert!((0.25..0.4).contains(&grown), "grown at {grown}");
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
        let mut prev = (1.0, 1.0);
        let mut drops = Vec::new();
        while let Some(f) = look.step(None, DT, false) {
            frames += 1;
            assert!(frames < 100, "it never went");
            assert!(f.scale >= 0.96 - 1e-4 && f.scale <= prev.0 && f.alpha <= prev.1);
            drops.push(prev.1 - f.alpha);
            prev = (f.scale, f.alpha);
        }
        // 0.22 s at 144 Hz, easing out: it fades fastest at first.
        assert!((30..34).contains(&frames), "0.22 s exit, {frames} frames");
        assert!(drops[0] > drops[drops.len() / 2] && prev.0 < 0.965);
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
    fn the_selection_slides_without_overshoot_and_never_past_the_panels_edge() {
        let n = 5;
        let x_of = |i: usize| selection_rect(shown_of(n, i, None).icons[i].1)[0];
        let (first, last) = (x_of(0), x_of(n as usize - 1));
        let mut look = Look::default();
        look.step(Some(shown_of(n, 0, None)), 0.0, true).unwrap();
        // To the last icon: only ever forward, and never past it.
        let mut prev = first;
        for _ in 0..300 {
            let f = look
                .step(Some(shown_of(n, n as usize - 1, None)), DT, false)
                .unwrap();
            let x = f.highlight.unwrap().0[0];
            assert!(
                x >= prev - 0.01 && x <= last + 0.01,
                "{prev} -> {x}, last {last}"
            );
            prev = x;
        }
        assert!((prev - last).abs() < 0.5);
        // Turned back mid-way while fast: still never out past the first icon.
        for i in [0usize, 4, 0, 4, 0] {
            for _ in 0..6 {
                let f = look.step(Some(shown_of(n, i, None)), DT, false).unwrap();
                let x = f.highlight.unwrap().0[0];
                assert!((first - 0.01..=last + 0.01).contains(&x), "{x}");
            }
        }
        for _ in 0..300 {
            let f = look.step(Some(shown_of(n, 0, None)), DT, false).unwrap();
            assert!(
                f.highlight.unwrap().0[0] >= first - 0.01,
                "past the first icon"
            );
        }
        assert!(!look.moving);
    }

    #[test]
    fn the_panels_corner_is_concentric_with_the_selection() {
        for (icon, band) in [(64.0, 112.0), (40.0, 70.0)] {
            let sel = selection_rect(Rect::new(0.0, (band - icon) / 2.0, icon, icon));
            let room = sel[1];
            let r = panel_radius(icon, band);
            assert!((r - (sel[3] * SELECTION_CORNER + room)).abs() < 1e-3, "{r}");
        }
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
        // The panel is painted on the CPU, not bending glass.
        let mut own = crate::own_ui::OwnUi::default();
        let size = [five.panel[2], five.panel[3]];
        let painted = own.paint_panel(
            "p",
            size,
            panel_radius(five.icon, five.strip[3] as f64),
            1,
            0.0,
            crate::own_ui::PanelLook::Glass,
        );
        assert!(painted.lenses.is_empty(), "the panel is not glass");
        let m = crate::own_ui::PANEL_MARGIN;
        assert_eq!(painted.size, [size[0] + 2.0 * m, size[1] + 2.0 * m]);
    }

    #[test]
    fn the_panel_is_the_kits_frosted_glass_with_a_gentle_rim() {
        let body = [400.0, 300.0, 480.0, 120.0];
        let kit =
            agentwm_gfx::liquid::Lens::surface_pane(400.0, 300.0, 480.0, 120.0, 26.0, SURFACE);
        let kr = kit.refraction.unwrap();
        for dark in [0.0, 0.5, 1.0] {
            let lens = panel_glass(body, panel_radius(64.0, 112.0), dark);
            let r = lens.refraction.unwrap();
            // Frosted, with about half the kit's blur so shapes behind stay softly
            // recognisable, and less frost on a light page than on a dark one.
            assert_eq!((r.blur, r.blur_mix), (PANEL_BLUR, PANEL_BLUR_MIX));
            assert!(r.blur <= kr.blur / 2.0 && r.blur_mix < kr.blur_mix);
            assert!(r.blur >= 4.0, "misty");
            // The appearance's material: its fill, range and saturation.
            let m = Material::eased(dark);
            assert_eq!(r.frost, m.fill_alpha);
            assert_eq!(lens.backdrop_range, Some(m.range));
            assert_eq!(lens.tune.saturation, m.saturation);
            assert!(lens.border.is_some() && lens.border_alpha > 0.0);
            assert_eq!(lens.kind, agentwm_gfx::liquid::Kind::Surface);
            assert_eq!(lens.radius, panel_radius(64.0, 112.0));
            // A gentle rim: far less pull and a softer fall-off than the kit's hooks.
            assert!(r.radial <= 0.02 && r.radial < kr.radial / 3.0);
            assert!(lens.tune.bend_curve <= 4.0 && lens.tune.bend_curve < kit.tune.bend_curve);
            assert!(r.refract < kr.refract / 3.0);
            assert_eq!((r.dispersion, r.magnify), (0.0, 0.0));
            // Its own colour, so the probe does not turn it white or black.
            assert!(lens.fixed_color);
            assert_eq!(lens.color, [m.fill; 3]);
        }
        // The shell's own surface glass keeps the kit's values.
        assert_eq!((kr.radial, kit.tune.bend_curve), (0.065, 12.0));
    }

    #[cfg(feature = "glass")]
    #[test]
    fn the_panel_takes_the_theme_tint_as_frosted_glass_does() {
        let tint = agentwm_gfx::tint::Tint {
            color: [0.0, 0.48, 1.0],
            amount: 0.1,
            background: 0.05,
        };
        let red = Some([0.9, 0.1, 0.1]);
        let lens = panel_glass([0.0, 0.0, 300.0, 120.0], panel_radius(64.0, 112.0), 0.0);
        let frost = lens.refraction.unwrap().frost;
        let shift = crate::glass::tint_shift(&lens, &tint, red);
        let whole = tint.shift(red);
        for i in 0..3 {
            assert!((shift[i] - whole[i] * frost).abs() < 1e-5);
        }
        assert!(shift.iter().any(|v| v.abs() > 1e-3), "it is tinted");
    }

    #[test]
    fn without_glass_the_panel_is_the_frosted_glass_average_colour() {
        for dark in [0.0, 1.0] {
            let [r, g, b] = crate::own_ui::frosted::fallback(dark);
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            if dark > 0.5 {
                assert!((0.12..0.3).contains(&lum), "{lum}");
            } else {
                assert!((0.8..0.97).contains(&lum), "{lum}");
            }
        }
    }

    fn left(f: &LookFrame) -> f32 {
        f.highlight.expect("a selection").0[0]
    }

    /// Runs `look` from rest to `selected` frame by frame at 144 Hz on the compositor's clock,
    /// after `idle` with no frames, and gives the selection's left side on each frame.
    fn slide_after_idle(
        look: &mut Look,
        at: &mut Duration,
        idle: Duration,
        shown: impl Fn() -> Shown,
    ) -> Vec<f32> {
        *at += idle;
        let mut xs = Vec::new();
        for _ in 0..400 {
            let dt = look.tick(*at, DT);
            xs.push(left(&look.step(Some(shown()), dt, false).unwrap()));
            *at += Duration::from_secs_f32(DT);
            if xs.len() > 2 && !look.moving {
                break;
            }
        }
        xs
    }

    fn assert_slides(xs: &[f32], from: f32, to: f32) {
        let span = (to - from).abs();
        assert!(span > 50.0);
        assert!(
            (xs[0] - from).abs() < span * 0.05,
            "the first frame starts where it was"
        );
        let step = xs
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            step < span * 0.2,
            "no frame jumps: {step} of {span}, {xs:?}"
        );
        let halfway = xs
            .iter()
            .position(|x| (x - from).abs() > span / 2.0)
            .unwrap();
        assert!(halfway >= 5, "it slides over frames, half way at {halfway}");
        assert!((xs.last().unwrap() - to).abs() < 0.5);
    }

    #[test]
    fn the_selector_slides_even_after_resting_without_frames() {
        // Nothing is drawn while the switcher rests, so the clock jumps by the whole pause
        // before the next Tab. That pause used to move the spring all the way at once.
        let mut look = Look::default();
        let mut at = Duration::from_secs(5);
        let rest = slide_after_idle(&mut look, &mut at, Duration::ZERO, || shown_of(5, 1, None));
        let from = *rest.last().unwrap();
        assert!(!look.moving);
        let to = left(&look.step(Some(shown_of(5, 2, None)), 0.0, true).unwrap());
        let mut look2 = Look::default();
        let mut at2 = Duration::from_secs(5);
        slide_after_idle(&mut look2, &mut at2, Duration::ZERO, || {
            shown_of(5, 1, None)
        });
        let xs = slide_after_idle(&mut look2, &mut at2, Duration::from_millis(1500), || {
            shown_of(5, 2, None)
        });
        assert_slides(&xs, from, to);
        // A late frame in the middle only slows it down.
        let mut look3 = Look::default();
        let mut at3 = Duration::from_secs(5);
        slide_after_idle(&mut look3, &mut at3, Duration::ZERO, || {
            shown_of(5, 1, None)
        });
        let first = look3.tick(at3, DT);
        look3.step(Some(shown_of(5, 2, None)), first, false);
        at3 += Duration::from_millis(8);
        let dt = look3.tick(at3, DT);
        let a = left(&look3.step(Some(shown_of(5, 2, None)), dt, false).unwrap());
        at3 += Duration::from_millis(400);
        let dt = look3.tick(at3, DT);
        let b = left(&look3.step(Some(shown_of(5, 2, None)), dt, false).unwrap());
        assert!((b - a).abs() < (to - from).abs() * 0.5, "{a} -> {b}");
    }

    #[test]
    fn wrapping_round_from_the_last_to_the_first_slides_back() {
        let mut look = Look::default();
        let mut at = Duration::from_secs(1);
        let xs = slide_after_idle(&mut look, &mut at, Duration::ZERO, || shown_of(5, 4, None));
        let from = *xs.last().unwrap();
        let to = shown_of(5, 0, None).icons[0].1;
        let to = selection_rect(to)[0];
        let xs = slide_after_idle(&mut look, &mut at, Duration::from_millis(300), || {
            shown_of(5, 0, None)
        });
        assert_slides(&xs, from, to);
    }

    #[test]
    fn a_changed_list_while_open_does_not_make_it_jump() {
        // Windows come or go (or the list is made again) while the switcher is open: the
        // selection slides from where it was rather than starting over in place.
        let mut look = Look::default();
        let mut at = Duration::from_secs(1);
        let xs = slide_after_idle(&mut look, &mut at, Duration::ZERO, || shown_of(5, 1, None));
        let from = *xs.last().unwrap();
        let mut moved = shown_of(5, 3, None);
        moved.icons.swap(0, 4);
        let to = selection_rect(moved.icons[3].1)[0];
        let xs = slide_after_idle(&mut look, &mut at, Duration::from_millis(100), || {
            let mut s = shown_of(5, 3, None);
            s.icons.swap(0, 4);
            s
        });
        assert_slides(&xs, from, to);
        // Only on opening does it start in place.
        while look.step(None, DT, false).is_some() {}
        let f = look.step(Some(shown_of(5, 2, None)), 0.0, false).unwrap();
        let rest = grow(
            selection_rect(shown_of(5, 2, None).icons[2].1),
            f.centre,
            f.scale,
        );
        assert!((left(&f) - rest[0]).abs() < 1e-3);
    }

    #[test]
    fn the_selector_is_clear_glass_of_one_size_that_only_moves_across() {
        let mut look = Look::default();
        let rest = look.step(Some(shown_of(5, 1, None)), 0.0, true).unwrap();
        let (r, corner, _) = rest.highlight.unwrap();
        let first = selector_glass(r, corner, 0.0);
        let refr = first.refraction.unwrap();
        assert_eq!((refr.frost, refr.blur), (0.0, 0.0), "clear glass");
        assert!(refr.refract > 0.0, "it bends what is under it");
        assert!(first.over && first.tabs_lens);
        assert_eq!(first.radius, corner);
        let mut lefts = Vec::new();
        for _ in 0..300 {
            let f = look.step(Some(shown_of(5, 3, None)), DT, false).unwrap();
            let (r, corner, _) = f.highlight.unwrap();
            let lens = selector_glass(r, corner, 0.0);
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
    fn the_material_comes_from_the_appearance_not_the_page_under_it() {
        let mut look = Look::default();
        let open = |look: &mut Look| look.step(Some(shown(0, Some("x"))), DT, false).unwrap();
        // Whatever the probe reads, the dark appearance gives dark glass at once.
        look.light
            .store(1.0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
        assert_eq!(open(&mut look).dark, 1.0);
        for _ in 0..200 {
            assert_eq!(
                open(&mut look).dark,
                1.0,
                "it does not drift while held open"
            );
        }
        look.step(None, 0.0, true);
        // Light appearance: a new opening is light at once, also over a dark page.
        look.appearance = 0.0;
        look.light
            .store(0.0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
        let f = open(&mut look);
        assert!(f.fresh);
        assert_eq!(f.dark, 0.0);
        // Changed while open (the config saved): it eases over, then rests.
        look.appearance = 1.0;
        let f = open(&mut look);
        assert!(f.dark > 0.0 && f.dark < 1.0 && look.moving);
        let f = look.step(Some(shown(0, Some("x"))), 0.0, true).unwrap();
        assert_eq!(f.dark, 1.0);
    }

    fn luma(c: [f32; 3]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    #[test]
    fn dark_glass_lightens_over_bright_pages_and_light_glass_darkens_over_dark_ones() {
        let (white, black) = ([1.0; 3], [0.0; 3]);
        let d = Material::DARK;
        let (dw, db) = (luma(d.over(white)), luma(d.over(black)));
        assert!(dw > db + 0.2, "dark glass is lighter over white: {dw} {db}");
        assert!(
            dw < 0.5 && db > 0.1,
            "but stays dark grey, not black: {dw} {db}"
        );
        let l = Material::LIGHT;
        let (lw, lb) = (luma(l.over(white)), luma(l.over(black)));
        assert!(lb < lw - 0.2, "light glass is darker over black: {lw} {lb}");
        assert!(
            lb > 0.6 && lw < 0.98,
            "but stays light, not white: {lw} {lb}"
        );
        // Over any page the two never meet: dark is always darker than light.
        let pages = [
            white,
            [0.8; 3],
            [0.25; 3],
            black,
            [0.9, 0.2, 0.1],
            [0.1, 0.4, 0.95],
            [0.2, 0.85, 0.3],
        ];
        for p in pages {
            let (dc, lc) = (d.over(p), l.over(p));
            assert!(luma(dc) + 0.15 < luma(lc), "{p:?}: {dc:?} {lc:?}");
            for c in dc.into_iter().chain(lc) {
                assert!((0.0..=1.0).contains(&c));
            }
            // What shows through is bounded by the fill: a nudge, not a change of tone.
            assert!((luma(dc) - d.fill).abs() <= (1.0 - d.fill_alpha) + 1e-4);
            assert!((luma(lc) - l.fill).abs() <= (1.0 - l.fill_alpha) + 1e-4);
        }
        assert_eq!(Material::eased(1.0), d);
        assert_eq!(Material::eased(0.0), l);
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
                let _ = panel_glass(f.strip, f.radius * f.scale, f.dark);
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
