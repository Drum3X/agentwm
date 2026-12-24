//! Where windows are drawn. The layout and input work with the target places in the space;
//! drawing follows animations from `agentwm-anim` that glide towards them, each kind set up in
//! `[animations]` of the config.

use std::{rc::Rc, time::Duration};

use agentwm_anim::{Animated, AnimatedRect, Curve, Motion};
use agentwm_config::{Anim, Style};
use agentwm_layout::{Rect, WindowId, WorkspaceId};
use smithay::desktop::Window;

use crate::{snapshot::Snapshot, state::State};

/// Opening, closing and workspace switches run their progress from 0 to this; spring
/// thresholds are in these units.
pub(crate) const FULL: f64 = 100.0;

const INSTANT: Motion = Motion::Easing {
    duration: Duration::ZERO,
    curve: Curve::Linear,
};

pub struct WindowAnim {
    pub rect: AnimatedRect,
    /// Progress of the opening animation; None once there is nothing to animate.
    open: Option<Animated>,
    /// Whether the layout showed it the last time it was arranged.
    pub shown: bool,
}

pub struct WorkspaceSwitch {
    pub(crate) from: WorkspaceId,
    /// Only this screen switches.
    pub(crate) screen: String,
    pub(crate) progress: Animated,
    /// 1 towards higher workspace numbers, -1 back.
    pub(crate) dir: f64,
    pub(crate) style: Style,
    /// A touchpad gesture holds it where the fingers are.
    pub(crate) held: bool,
}

/// A window that has closed, still drawn from its last picture while it animates away.
pub struct Closing {
    snapshot: Rc<Snapshot>,
    rect: [f64; 4],
    progress: Animated,
    anim: Anim,
    workspace: WorkspaceId,
    /// Screen it was on and that screen's area.
    screen: Option<(String, Rect)>,
    /// How the window was decorated, for its corners.
    deco: Option<crate::effects::Deco>,
}

pub enum Source {
    Window(Window),
    Snapshot(Rc<Snapshot>),
    /// A plain colour, premultiplied RGBA.
    Fill([f32; 4]),
}

/// Something to draw: its logical rectangle on the output and its opacity.
pub struct RenderItem {
    pub source: Source,
    pub rect: [f64; 4],
    pub alpha: f32,
    /// Only drawn on this screen; None draws it wherever it shows.
    pub output: Option<String>,
    /// A tiled window larger than its place, because it cannot get smaller, is cut to it.
    pub clip: Option<[f64; 4]>,
    /// While workspaces slide, everything drawn for the item (popups, ring and shadow too) is
    /// cut to its workspace's own screen area, which slides along: what is scrolled out of view
    /// there stays out of view.
    pub cut: Option<[f64; 4]>,
    /// Rounded corners, ring and shadow; None draws the window as it is.
    pub deco: Option<crate::effects::Deco>,
    /// A shader effect the window opens or closes through, and how far it is.
    pub effect: Option<(agentwm_config::EffectShader, f32)>,
}

/// How a workspace is drawn while the screen switches: its shift, its opacity, and the area its
/// windows are cut to ([`RenderItem::cut`]).
type Look = ((f64, f64), f32, Option<[f64; 4]>);

impl State {
    /// The animation clock; `slowdown` stretches it. It runs on from where it was when the
    /// slowdown changes, so nothing jumps.
    /// Whether an animation runs; while one does, every refresh is drawn.
    pub fn animating(&self) -> bool {
        let now = self.anim_now();
        self.workspace_switch.is_some()
            || !self.closing.is_empty()
            || self.glass_animating(now)
            || self.switcher_look.moving
            || self.island.moving()
            || self.wallpaper_fading()
            || self
                .anims
                .values()
                .any(|a| !a.rect.is_done(now) || a.open.as_ref().is_some_and(|o| !o.is_done(now)))
    }

    pub fn anim_now(&self) -> Duration {
        if let Some(now) = self.stepped_clock {
            return now;
        }
        let (since, base) = self.anim_epoch;
        base + since.elapsed().div_f64(self.config.animations.slowdown)
    }

    pub fn restart_anim_clock(&mut self) {
        self.anim_epoch = (std::time::Instant::now(), self.anim_now());
    }

    /// How an animation of this kind moves now, or None when it should not animate.
    pub(crate) fn motion(&self, anim: &Anim) -> Option<Motion> {
        (self.config.animations.enabled && !anim.off).then_some(anim.motion)
    }

    /// Points a window's animation at the place the layout gave it.
    pub fn animate_to(&mut self, id: WindowId, target: [f64; 4], shown: bool) {
        let now = self.anim_now();
        let a = &self.config.animations;
        let dragging = self.drag.is_some() || self.gesture.is_view();
        let movement = self.motion(&a.window_movement).filter(|_| !dragging);
        let resize = self.motion(&a.window_resize).filter(|_| !dragging);
        let anim = self.anims.entry(id).or_insert_with(|| WindowAnim {
            rect: AnimatedRect::new(target),
            open: None,
            shown,
        });
        anim.shown = shown;
        anim.rect.set_target(
            target,
            now,
            movement.unwrap_or(INSTANT),
            resize.unwrap_or(INSTANT),
        );
    }

    /// Starts the opening animation once a window shows its first buffer.
    pub fn start_open_animation(&mut self, id: WindowId) {
        let now = self.anim_now();
        let motion = self.motion(&self.config.animations.window_open);
        if let Some(anim) = self.anims.get_mut(&id)
            && anim.open.is_none()
            && let Some(motion) = motion
        {
            let mut open = Animated::new(0.0);
            open.set_target(FULL, now, motion);
            anim.open = Some(open);
        }
    }

    /// Animates a window that just closed from the picture taken of it, if it was on screen.
    pub fn start_close_animation(&mut self, id: WindowId, snapshot: Option<Snapshot>) {
        let close = self.config.animations.window_close;
        let (Some(motion), Some(snapshot), Some(anim)) =
            (self.motion(&close), snapshot, self.anims.get(&id))
        else {
            return;
        };
        let Some(workspace) = self
            .workspaces
            .workspace_of(id)
            .filter(|w| anim.shown && self.workspaces.is_shown(*w))
        else {
            return;
        };
        let now = self.anim_now();
        let mut rect = anim.rect.value(now);
        if let Some(open) = anim.open {
            rect = self
                .styled(
                    rect,
                    open.value(now) / FULL,
                    &self.config.animations.window_open,
                    self.window_area(id),
                )
                .0;
        }
        let mut progress = Animated::new(FULL);
        progress.set_target(0.0, now, motion);
        self.closing.push(Closing {
            snapshot: Rc::new(snapshot),
            rect,
            progress,
            anim: close,
            workspace,
            screen: self
                .workspaces
                .screen_of(id)
                .and_then(|s| Some((s.to_string(), self.screen_area(s)?))),
            deco: self.windows.get(&id).and_then(|w| self.deco_of(id, w)),
        });
    }

    /// Animates the focused screen leaving workspace `from`; `dir` is 1 when the one now shown
    /// comes after it, -1 when before.
    pub fn start_workspace_switch(&mut self, from: WorkspaceId, dir: f64) {
        let anim = self.config.animations.workspace_switch;
        let Some(motion) = self.motion(&anim) else {
            return;
        };
        let screen = self.workspaces.focused_screen().to_string();
        if self.screen_area(&screen).is_none() {
            return;
        }
        let mut progress = Animated::new(0.0);
        progress.set_target(FULL, self.anim_now(), motion);
        self.workspace_switch = Some(WorkspaceSwitch {
            from,
            screen,
            progress,
            dir,
            style: anim.style,
            held: false,
        });
    }

    /// A window's rectangle and opacity part way (`p` from 0 to 1) through appearing with the
    /// style of `anim`; closing runs the same way backwards.
    fn styled(&self, rect: [f64; 4], p: f64, anim: &Anim, area: Option<Rect>) -> ([f64; 4], f32) {
        let p = p.clamp(0.0, 1.0);
        let [x, y, w, h] = rect;
        match anim.style {
            Style::Popin => {
                let s = anim.scale + (1.0 - anim.scale) * p;
                let r = [
                    x + w * (1.0 - s) / 2.0,
                    y + h * (1.0 - s) / 2.0,
                    w * s,
                    h * s,
                ];
                (r, p as f32)
            }
            Style::Slide | Style::SlideVertical => {
                let area = area.unwrap_or(Rect::new(0.0, 0.0, w, h));
                let gaps = [
                    (x + w - area.x, -1.0, 0.0),
                    (area.right() - x, 1.0, 0.0),
                    (y + h - area.y, 0.0, -1.0),
                    (area.bottom() - y, 0.0, 1.0),
                ];
                let (dist, dx, dy) = gaps
                    .into_iter()
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap_or((0.0, 0.0, 0.0));
                let off = dist * (1.0 - p);
                ([x + dx * off, y + dy * off, w, h], 1.0)
            }
            Style::Fade | Style::Plain => (rect, p as f32),
            Style::Shader => (rect, 1.0),
        }
    }

    /// Things to draw this frame, bottom to top.
    pub fn render_items(&mut self) -> Vec<RenderItem> {
        let now = self.anim_now();
        let mut items = Vec::new();

        if self
            .workspace_switch
            .as_ref()
            .is_some_and(|s| !s.held && s.progress.is_done(now))
        {
            self.workspace_switch = None;
        }
        self.closing.retain(|c| !c.progress.is_done(now));

        // How the workspace being left (old) and the one arriving are drawn on the given screen:
        // shift, opacity and cut. Only the switching screen moves, by its own size.
        let switch = self.workspace_switch.as_ref().and_then(|s| {
            let p = (s.progress.value(now) / FULL).clamp(0.0, 1.0);
            let area = self.screen_area(&s.screen)?;
            Some((s.from, p, s.dir, s.style, s.screen.clone(), area))
        });
        let look = |screen: Option<&str>, old: bool| -> Look {
            let Some((_, p, dir, style, _, area)) = switch
                .as_ref()
                .filter(|(.., s, _)| screen == Some(s.as_str()))
            else {
                return ((0.0, 0.0), 1.0, None);
            };
            let (p, dir, style, area) = (*p, *dir, *style, *area);
            let (shift, alpha) = match (style, old) {
                (Style::Fade, false) => ((0.0, 0.0), p as f32),
                (Style::Fade, true) => ((0.0, 0.0), 1.0 - p as f32),
                (Style::SlideVertical, false) => ((0.0, dir * area.h * (1.0 - p)), 1.0),
                (Style::SlideVertical, true) => ((0.0, -dir * area.h * p), 1.0),
                (_, false) => ((dir * area.w * (1.0 - p), 0.0), 1.0),
                (_, true) => ((-dir * area.w * p, 0.0), 1.0),
            };
            let cut = (style != Style::Fade).then_some([
                area.x + shift.0,
                area.y + shift.1,
                area.w,
                area.h,
            ]);
            (shift, alpha, cut)
        };
        let switching = switch.is_some();
        let shifted = |mut r: [f64; 4], (dx, dy): (f64, f64)| {
            r[0] += dx;
            r[1] += dy;
            r
        };
        // Tiled windows only show on their own screen, so a column scrolled half out of view
        // does not spill onto the next one; floating windows may cross screens.
        let screen_of = |id: WindowId| -> Option<String> {
            let tiled = !self.workspaces.is_floating(id);
            (tiled || switching)
                .then(|| self.workspaces.screen_of(id).map(str::to_string))
                .flatten()
        };

        if let Some(&(from, ..)) = switch.as_ref() {
            for id in self.workspaces.windows_of(from) {
                if let (Some(window), Some(anim)) = (self.windows.get(&id), self.anims.get(&id))
                    && anim.shown
                {
                    let (shift, alpha, cut) = look(self.workspaces.screen_of(id), true);
                    items.push(RenderItem {
                        source: Source::Window(window.clone()),
                        rect: shifted(anim.rect.value(now), shift),
                        alpha,
                        output: screen_of(id),
                        clip: None,
                        cut,
                        deco: self.deco_of(id, window),
                        effect: None,
                    });
                }
            }
            for c in self.closing.iter().filter(|c| c.workspace == from) {
                let look = look(c.screen.as_ref().map(|s| s.0.as_str()), true);
                items.push(self.closing_item(c, now, look));
            }
        }

        // Windows the layout just moved out of view still glide out before they vanish.
        for p in self.placements.iter().filter(|p| !p.visible) {
            if let (Some(window), Some(anim)) = (self.windows.get(&p.id), self.anims.get(&p.id))
                && !anim.rect.is_done(now)
            {
                let (shift, alpha, cut) = look(self.workspaces.screen_of(p.id), false);
                items.push(RenderItem {
                    source: Source::Window(window.clone()),
                    rect: shifted(anim.rect.value(now), shift),
                    alpha,
                    output: screen_of(p.id),
                    clip: None,
                    cut,
                    deco: self.deco_of(p.id, window),
                    effect: None,
                });
            }
        }

        let dragged = self
            .drag
            .filter(|d| d.swap_location().is_some())
            .map(|d| d.id);
        let snapping = self
            .drag
            .filter(|d| d.kind == crate::input::DragKind::MoveFloating)
            .map(|d| d.id);
        let open_anim = self.config.animations.window_open;
        let stack: Vec<Window> = self.space.elements().cloned().collect();
        for window in stack {
            let id = State::window_id(&window);
            let area = id.and_then(|id| self.window_area(id));
            let anim = id
                .and_then(|id| self.anims.get(&id))
                .filter(|_| id != dragged);
            let mut clip = None;
            let mut effect = None;
            let (rect, alpha) = match anim {
                Some(anim) => {
                    let place = anim.rect.value(now);
                    let rect = if anim.rect.is_done(now) {
                        own_size(&window, place)
                    } else {
                        place
                    };
                    match anim.open.filter(|o| !o.is_done(now)) {
                        Some(open) => {
                            let p = open.value(now) / FULL;
                            if open_anim.style == agentwm_config::Style::Shader {
                                effect = self
                                    .config
                                    .animations
                                    .open_shader
                                    .clone()
                                    .map(|s| (s, p.clamp(0.0, 1.0) as f32));
                            }
                            self.styled(rect, p, &open_anim, area)
                        }
                        None => {
                            let tiled = id.is_some_and(|id| !self.workspaces.is_floating(id));
                            if tiled && (rect[2] > place[2] + 0.5 || rect[3] > place[3] + 0.5) {
                                clip = Some(place);
                            }
                            (rect, 1.0)
                        }
                    }
                }
                None => {
                    let Some(loc) = self.space.element_location(&window) else {
                        continue;
                    };
                    let size = window.geometry().size;
                    (
                        [loc.x as f64, loc.y as f64, size.w as f64, size.h as f64],
                        1.0,
                    )
                }
            };
            let (shift, switch_alpha, cut) =
                look(id.and_then(|id| self.workspaces.screen_of(id)), false);
            let output = match id {
                Some(id) if Some(id) != dragged => screen_of(id),
                _ => None,
            };
            // Where a floating window being dragged against an edge would snap, under it.
            if let (Some(_), Some((screen, r))) =
                (id.filter(|id| Some(*id) == snapping), &self.snap_preview)
            {
                items.push(RenderItem {
                    source: Source::Fill({
                        let a = self.config.theme.accent;
                        [a.r * 0.3, a.g * 0.3, a.b * 0.3, 0.3]
                    }),
                    rect: [r.x, r.y, r.w, r.h],
                    alpha: 1.0,
                    output: Some(screen.clone()),
                    clip: None,
                    cut: None,
                    deco: None,
                    effect: None,
                });
            }
            let deco = id.and_then(|id| self.deco_of(id, &window));
            items.push(RenderItem {
                source: Source::Window(window),
                rect: shifted(rect, shift),
                alpha: alpha * switch_alpha,
                output,
                clip: clip.map(|c| shifted(c, shift)),
                // A window in the user's hand belongs to no place yet.
                cut: cut.filter(|_| id.is_none() || (id != dragged && id != snapping)),
                deco,
                effect,
            });
        }

        for c in self
            .closing
            .iter()
            .filter(|c| self.workspaces.is_shown(c.workspace))
        {
            let look = look(c.screen.as_ref().map(|s| s.0.as_str()), false);
            items.push(self.closing_item(c, now, look));
        }
        items
    }

    fn closing_item(&self, c: &Closing, now: Duration, ((dx, dy), alpha, cut): Look) -> RenderItem {
        let area = c.screen.as_ref().map(|s| s.1);
        let (mut rect, a) = self.styled(c.rect, c.progress.value(now) / FULL, &c.anim, area);
        rect[0] += dx;
        rect[1] += dy;
        RenderItem {
            source: Source::Snapshot(c.snapshot.clone()),
            rect,
            alpha: a * alpha,
            output: c.screen.as_ref().map(|s| s.0.clone()),
            clip: None,
            cut,
            deco: c.deco,
            effect: (c.anim.style == agentwm_config::Style::Shader)
                .then(|| self.config.animations.close_shader.clone())
                .flatten()
                .map(|s| (s, (c.progress.value(now) / FULL).clamp(0.0, 1.0) as f32)),
        }
    }
}

/// A window that answered the size it was given with another keeps its own size, from the top
/// left of its place, instead of being stretched over it. While its answer is still on the way,
/// the stretch stands in for it.
fn own_size(window: &Window, rect: [f64; 4]) -> [f64; 4] {
    let Some(toplevel) = window.toplevel() else {
        return rect;
    };
    let wanted = toplevel.with_pending_state(|s| s.size);
    let answered = !toplevel.has_pending_changes()
        && toplevel.with_committed_state(|s| s.and_then(|s| s.size)) == wanted;
    let size = window.geometry().size;
    if answered && size.w > 0 && size.h > 0 {
        [rect[0], rect[1], size.w as f64, size.h as f64]
    } else {
        rect
    }
}
