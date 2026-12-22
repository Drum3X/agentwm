//! Motion and geometry for surface-glass overlays and stacks: Dialog (`glass-dialog.tsx`),
//! Accordion (`glass-accordion.tsx`, `tiles` variant), and Toaster (`glass-toast.tsx`) of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT. Lengths are logical pixels.

use super::{
    lens::Lens,
    tokens::{Motion, Spring, light},
};

/// `LIGHT` for a glass surface (`engine.ts` lines 490–516 & 2972–2982):
/// soft white light inside the glass at the exact point where the press landed, held there for
/// as long as the press lasts (it never follows the pointer), then sinking back on release.
#[derive(Debug, Clone, Default)]
pub struct SurfaceLight {
    shine: Spring,
    pressed: bool,
    local_at: [f32; 2],
}

impl SurfaceLight {
    /// Updates press state. `down_at` is `Some([px, py])` while this surface is actively pressed.
    /// `card` is `[x, y, w, h]` of the surface on screen.
    pub fn step(&mut self, card: [f32; 4], down_at: Option<[f32; 2]>, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        let now_pressed = down_at.is_some();
        if now_pressed && !self.pressed {
            if let Some([px, py]) = down_at {
                let cx = card[0] + card[2] / 2.0;
                let cy = card[1] + card[3] / 2.0;
                self.local_at = [px - cx, py - cy];
            }
        }
        self.pressed = now_pressed;
        let motion = if now_pressed {
            Motion {
                omega: 2.0 * std::f32::consts::PI / light::RISE,
                zeta: (1.0 - light::RISE_BOUNCE).clamp(0.05, 1.0),
            }
        } else {
            Motion {
                omega: 2.0 * std::f32::consts::PI / light::FADE,
                zeta: 1.0,
            }
        };
        self.shine
            .step(if now_pressed { 1.0 } else { 0.0 }, motion, dt)
    }

    /// Computes `[x, y, span, amount]` for `lens.light` if currently lit (`shine > 0`).
    pub fn apply(&self, lens: &mut Lens) {
        let amount = self.shine.x.clamp(0.0, 1.0);
        if amount > 1e-4 {
            lens.light = Some(lens.press_light(self.local_at[0], self.local_at[1], amount));
        }
    }
}

/// Dialog backdrop and enter/exit timing (`glass-dialog.tsx`).
pub mod dialog {
    use super::Motion;

    /// Backdrop dim opacity when fully open (`DIM = 0.3`).
    pub const DIM: f32 = 0.3;
    /// Dialog pane corner radius: concentric with its 48 px capsule buttons, 16 px in from the
    /// edge (docs/TASARIM.md; the kit had `rounded-[38px]` with a 14 px inset).
    pub const RADIUS: f32 = crate::design::concentric(24.0, crate::design::space::L);
    /// Enter spring (`omega = 16, zeta = 0.6`).
    pub const ENTER_SPRING: Motion = Motion {
        omega: 16.0,
        zeta: 0.6,
    };
    /// Initial enter scale (`0.92 -> 1.0`).
    pub const ENTER_SCALE: f32 = 0.92;
    /// Enter opacity fade duration (s).
    pub const ENTER_FADE: f32 = 0.2;
    /// Exit duration (s) (`scale 1.0 -> 0.97`, `opacity 1 -> 0`).
    pub const EXIT_TIME: f32 = 0.15;
    /// Final exit scale.
    pub const EXIT_SCALE: f32 = 0.97;
}

/// Accordion tile spacing, corner radius, and spring (`glass-accordion.tsx`, `tiles`).
pub mod accordion {
    use super::Motion;

    /// Gap opened around an active tile (`GAP = 10`).
    pub const GAP: f32 = 10.0;
    /// Radius of free corners (`CORNER = 18`).
    pub const CORNER: f32 = 18.0;
    /// Motion spring (`stiffness = 300, damping = 20` -> `omega = sqrt(300), zeta = 20 / (2*sqrt(300))`).
    pub const SPRING: Motion = Motion {
        omega: 17.320_508,
        zeta: 0.577_350_27,
    };
}

/// Toast stack spacing, scale step, and timing (`glass-toast.tsx` + `@ui-sdk/core` `swipe.ts`).
pub mod toast {
    use super::Motion;

    /// Toast corner radius (`rounded-[22px]`).
    pub const RADIUS: f32 = 22.0;
    /// Gather lead + half gather-in wait before a newly pushed toast pops in:
    /// `LEAD (48 ms) + GATHER.in (360 ms) * ARRIVE.wait (0.5) = 228 ms`.
    /// During this window, older toasts already begin shrinking and sliding back.
    pub const ARRIVE_WAIT: f32 = 0.228;
    /// Arrive spring (`mass = 1, stiffness = 256, damping = 19.2` -> `omega = 16, zeta = 0.6`).
    pub const ARRIVE_SPRING: Motion = Motion {
        omega: 16.0,
        zeta: 0.6,
    };
    /// Enter opacity fade duration (s) (`opacity .2s ease-out`).
    pub const ARRIVE_FADE: f32 = 0.2;
    /// Stack position & scale transition duration (`0.45s cubic-bezier(.22, 1, .36, 1)`).
    pub const STACK_TIME: f32 = 0.45;
    /// Stack transition bezier (`cubic-bezier(.22, 1, .36, 1)`).
    pub const STACK_BEZIER: [f32; 4] = [0.22, 1.0, 0.36, 1.0];
    /// Initial arrive scale (`ARRIVE.from = 0.8`).
    pub const ARRIVE_SCALE: f32 = 0.8;
    /// Leave duration (s) (`LEAVE.time = 0.15`, `opacity 1 -> 0`, `scale -> cur * 1.03`).
    pub const LEAVE_TIME: f32 = 0.15;
    /// Swipe-dismiss fly-out duration (s) (`0.3s cubic-bezier(.32, .72, 0, 1)`).
    pub const SWIPE_LEAVE_TIME: f32 = 0.3;
    /// Swipe-dismiss fly-out bezier (`cubic-bezier(.32, .72, 0, 1)`).
    pub const SWIPE_LEAVE_BEZIER: [f32; 4] = [0.32, 0.72, 0.0, 1.0];
    /// Final leave scale (`LEAVE.scale = 1.03`).
    pub const LEAVE_SCALE: f32 = 1.03;
    /// Content fade duration (`0.20 s`) and hide delay (`ARRIVE_WAIT = 0.228 s`) so the old front
    /// toast stays legible while sliding back and fades right as the new toast covers it.
    pub const CONTENT_FADE: f32 = 0.20;
    pub const CONTENT_HIDE_DELAY: f32 = ARRIVE_WAIT;
    /// Auto-dismiss lifetime when collapsed and not hovered (s).
    pub const AUTO_DISMISS: f32 = 5.0;
    /// Vertical peek per stacked toast behind the newest (logical px).
    pub const PEEK: f32 = 10.0;
    /// Scale shrink per step back in the collapsed pile.
    pub const SCALE_STEP: f32 = 0.05;
    /// Gap between toasts when expanded (`GAP = 10`).
    pub const EXPANDED_GAP: f32 = 10.0;
    /// Expanded header row height (`ROW = 44`) and total headroom (`HEAD = ROW + 10 = 54`).
    pub const HEADER_ROW: f32 = 44.0;
    pub const HEADER_HEAD: f32 = 54.0;
    /// Header button reveal transition duration (s) (`GLASS_REVEAL`: 320 ms).
    pub const REVEAL_TIME: f32 = 0.32;
    /// Maximum visible toasts in the stack (`maxVisible = 3`).
    pub const MAX_VISIBLE: usize = 3;
    /// `@ui-sdk/core` `swipe.ts` constants.
    pub const SWIPE_SLOP: f32 = 8.0;
    pub const SWIPE_THRESHOLD: f32 = 40.0;
    /// `flick = 0.3 px/ms` = `300 px/s`.
    pub const SWIPE_FLICK_SPEED: f32 = 300.0;
}

/// Evaluates a CSS `cubic-bezier(x1, y1, x2, y2)` at normalized time `t` in `0..=1`.
fn cubic_bezier(b: [f32; 4], t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let [x1, y1, x2, y2] = b;
    let sample_x =
        |u: f32| ((3.0 * x1 - 3.0 * x2 + 1.0) * u + (3.0 * x2 - 6.0 * x1)) * u * u + 3.0 * x1 * u;
    let sample_dx =
        |u: f32| ((9.0 * x1 - 9.0 * x2 + 3.0) * u + (6.0 * x2 - 12.0 * x1)) * u + 3.0 * x1;
    let sample_y =
        |u: f32| ((3.0 * y1 - 3.0 * y2 + 1.0) * u + (3.0 * y2 - 6.0 * y1)) * u * u + 3.0 * y1 * u;
    let mut u = x;
    for _ in 0..6 {
        let err = sample_x(u) - x;
        let dx = sample_dx(u);
        if err.abs() < 1e-5 || dx.abs() < 1e-6 {
            break;
        }
        u = (u - err / dx).clamp(0.0, 1.0);
    }
    sample_y(u)
}

/// A retargetable CSS transition tween (`from -> to` over `dur` with `bezier`).
#[derive(Debug, Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    t: f32,
    dur: f32,
    bezier: [f32; 4],
}

impl Tween {
    fn at(v: f32, dur: f32, bezier: [f32; 4]) -> Self {
        Self {
            from: v,
            to: v,
            t: dur,
            dur,
            bezier,
        }
    }

    fn value(&self) -> f32 {
        if self.dur <= 0.0 || self.t >= self.dur {
            self.to
        } else {
            let p = cubic_bezier(self.bezier, self.t / self.dur);
            lerp(self.from, self.to, p)
        }
    }

    fn retarget(&mut self, next: f32) {
        if (self.to - next).abs() > 1e-4 {
            self.from = self.value();
            self.to = next;
            self.t = 0.0;
        }
    }

    fn snap(&mut self, v: f32) {
        self.from = v;
        self.to = v;
        self.t = self.dur;
    }

    fn step(&mut self, dt: f32) -> bool {
        if self.t < self.dur {
            self.t = (self.t + dt).min(self.dur);
            true
        } else {
            false
        }
    }
}

/// Logarithmic rubber-band resistance from `@ui-sdk/core` `swipe.ts`:
/// `Math.sign(d) * 4 * Math.log1p(Math.abs(d) / 4)`.
fn swipe_resist(distance: f32) -> f32 {
    if distance == 0.0 {
        0.0
    } else {
        distance.signum() * 4.0 * (distance.abs() / 4.0).ln_1p()
    }
}

/// Direction a toast was swiped away in (`data-swipe-direction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwipeDir {
    Left,
    Right,
    Up,
    Down,
}

/// Result of releasing a pointer press on a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwipeOutcome {
    /// Pointer moved <= 6 px: treat as a click (expands a collapsed pile).
    Click,
    /// Pointer crossed the swipe threshold: toast is now flying off-screen.
    Dismissed,
    /// Drag was too short: toast is springing back to rest.
    Cancelled,
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// How a dialog-like surface comes and goes: the scale it grows from and the spring it grows
/// on, how long it fades in, and how long it takes to shrink to `exit_scale` and fade out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogFeel {
    pub enter_scale: f32,
    pub enter_spring: Motion,
    pub enter_fade: f32,
    pub exit_time: f32,
    pub exit_scale: f32,
}

impl DialogFeel {
    /// The kit's `GlassDialog`.
    pub const KIT: DialogFeel = DialogFeel {
        enter_scale: dialog::ENTER_SCALE,
        enter_spring: dialog::ENTER_SPRING,
        enter_fade: dialog::ENTER_FADE,
        exit_time: dialog::EXIT_TIME,
        exit_scale: dialog::EXIT_SCALE,
    };
}

/// Spring-driven open/close motion of a `GlassDialog`.
#[derive(Debug, Clone)]
pub struct DialogMotion {
    feel: DialogFeel,
    open: bool,
    visible: bool,
    scale: Spring,
    enter_t: f32,
    exit_t: f32,
    exit_from_scale: f32,
    exit_from_opacity: f32,
}

impl Default for DialogMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl DialogMotion {
    pub fn new() -> Self {
        Self::with(DialogFeel::KIT)
    }

    /// The same motion with another feel.
    pub fn with(feel: DialogFeel) -> Self {
        Self {
            feel,
            open: false,
            visible: false,
            scale: Spring::at(feel.enter_scale),
            enter_t: 0.0,
            exit_t: 0.0,
            exit_from_scale: 1.0,
            exit_from_opacity: 0.0,
        }
    }

    pub fn open(&mut self) {
        if self.open {
            return;
        }
        self.open = true;
        if !self.visible {
            self.scale = Spring::at(self.feel.enter_scale);
            self.enter_t = 0.0;
        } else {
            self.scale = Spring::at(self.scale());
            self.enter_t = self.opacity() * self.feel.enter_fade;
        }
        self.visible = true;
        self.exit_t = 0.0;
    }

    pub fn close(&mut self) {
        if !self.open {
            return;
        }
        self.exit_from_scale = self.scale();
        self.exit_from_opacity = self.opacity();
        self.open = false;
        self.exit_t = 0.0;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn scale(&self) -> f32 {
        if !self.visible {
            return self.feel.enter_scale;
        }
        if self.open {
            self.scale.x
        } else {
            let p = cubic_bezier([0.23, 1.0, 0.32, 1.0], self.exit_t / self.feel.exit_time);
            lerp(self.exit_from_scale, self.feel.exit_scale, p)
        }
    }

    pub fn opacity(&self) -> f32 {
        if !self.visible {
            return 0.0;
        }
        if self.open {
            ease_out_cubic(self.enter_t / self.feel.enter_fade)
        } else {
            let p = cubic_bezier([0.23, 1.0, 0.32, 1.0], self.exit_t / self.feel.exit_time);
            self.exit_from_opacity * (1.0 - p)
        }
    }

    pub fn backdrop_alpha(&self) -> f32 {
        dialog::DIM * self.opacity()
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        if !self.visible {
            return false;
        }
        if self.open {
            let mut moving = self.scale.step(1.0, self.feel.enter_spring, dt);
            if self.enter_t < self.feel.enter_fade {
                self.enter_t = (self.enter_t + dt).min(self.feel.enter_fade);
                moving = true;
            }
            moving
        } else {
            self.exit_t += dt;
            if self.exit_t >= self.feel.exit_time {
                self.visible = false;
                false
            } else {
                true
            }
        }
    }
}

#[derive(Debug, Clone)]
struct AccordionItemMotion {
    open: Spring,
    gap_before: Spring,
    top_r: Spring,
    bot_r: Spring,
    chevron: Tween,
    content_opacity: Tween,
}

/// Geometry of one accordion tile on the current frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccordionTile {
    pub y: f32,
    pub height: f32,
    /// Corner radii `[top_left, top_right, bottom_right, bottom_left]`.
    pub corners: [f32; 4],
    /// Open progress (0..1, may slightly overshoot with the spring).
    pub open: f32,
    /// Non-bouncy chevron rotation progress (`0..=1` over `200 ms`, `glass-accordion.tsx:788`).
    pub chevron: f32,
    /// Content opacity (`0..=1` over `300 ms cubic-bezier(0.22, 1, 0.36, 1)`, `glass-accordion.tsx:183`).
    pub content_opacity: f32,
}

/// Spring-driven motion for a `tiles`-variant `GlassAccordion`.
#[derive(Debug, Clone)]
pub struct AccordionMotion {
    active: Option<usize>,
    items: Vec<AccordionItemMotion>,
}

impl AccordionMotion {
    pub fn new(count: usize, initial_open: Option<usize>) -> Self {
        let active = initial_open.filter(|&i| i < count);
        let items = (0..count)
            .map(|i| {
                let is_open = active == Some(i);
                let prev_open = i > 0 && active == Some(i - 1);
                let next_open = i + 1 < count && active == Some(i + 1);
                let gap = if is_open || prev_open {
                    accordion::GAP
                } else {
                    0.0
                };
                let top = if i == 0 || is_open || prev_open {
                    accordion::CORNER
                } else {
                    0.0
                };
                let bot = if i + 1 == count || is_open || next_open {
                    accordion::CORNER
                } else {
                    0.0
                };
                let v = if is_open { 1.0 } else { 0.0 };
                AccordionItemMotion {
                    open: Spring::at(v),
                    gap_before: Spring::at(gap),
                    top_r: Spring::at(top),
                    bot_r: Spring::at(bot),
                    chevron: Tween::at(v, 0.2, [0.4, 0.0, 0.2, 1.0]),
                    content_opacity: Tween::at(v, 0.3, [0.22, 1.0, 0.36, 1.0]),
                }
            })
            .collect();
        Self { active, items }
    }

    pub fn active(&self) -> Option<usize> {
        self.active
    }

    pub fn toggle(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        if self.active == Some(index) {
            self.active = None;
        } else {
            self.active = Some(index);
        }
    }

    pub fn set_active(&mut self, index: Option<usize>) {
        self.active = index.filter(|&i| i < self.items.len());
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        let count = self.items.len();
        let mut moving = false;
        for (i, item) in self.items.iter_mut().enumerate() {
            let is_open = self.active == Some(i);
            let prev_open = i > 0 && self.active == Some(i - 1);
            let next_open = i + 1 < count && self.active == Some(i + 1);
            let target_open = if is_open { 1.0 } else { 0.0 };
            let target_gap = if is_open || prev_open {
                accordion::GAP
            } else {
                0.0
            };
            let target_top = if i == 0 || is_open || prev_open {
                accordion::CORNER
            } else {
                0.0
            };
            let target_bot = if i + 1 == count || is_open || next_open {
                accordion::CORNER
            } else {
                0.0
            };
            moving |= item.open.step(target_open, accordion::SPRING, dt);
            moving |= item.gap_before.step(target_gap, accordion::SPRING, dt);
            moving |= item.top_r.step(target_top, accordion::SPRING, dt);
            moving |= item.bot_r.step(target_bot, accordion::SPRING, dt);
            item.chevron.retarget(target_open);
            item.content_opacity.retarget(target_open);
            moving |= item.chevron.step(dt);
            moving |= item.content_opacity.step(dt);
        }
        moving
    }

    /// Computes each tile's position, height, and corner radii given its header height and
    /// expanded body height.
    pub fn layout(&self, top_y: f32, header_h: f32, body_heights: &[f32]) -> Vec<AccordionTile> {
        let mut y = top_y;
        let mut out = Vec::with_capacity(self.items.len());
        for (i, item) in self.items.iter().enumerate() {
            // `glass-accordion.tsx` lines 176 & 555: tile 0 gets `GAP` top margin when open;
            // closed touching tiles (`i > 0`) overlap by 1 px (`-mt-px`) so hairline borders do not double.
            let gap = item.gap_before.x.max(0.0);
            if i > 0 {
                let overlap = (1.0 - (gap / accordion::GAP).clamp(0.0, 1.0)) * 1.0;
                y += gap - overlap;
            } else {
                y += gap;
            }
            let body_h = body_heights.get(i).copied().unwrap_or(0.0);
            let raw_body = body_h * item.open.x;
            let h = (header_h + raw_body.max(0.0)).max(header_h);
            // Close-bounce undershoot pulls following tiles up briefly (`glass-accordion.tsx:105-107`).
            let margin_bottom = raw_body.min(0.0);
            let tr = item.top_r.x.clamp(0.0, accordion::CORNER);
            let br = item.bot_r.x.clamp(0.0, accordion::CORNER);
            out.push(AccordionTile {
                y,
                height: h,
                corners: [tr, tr, br, br],
                open: item.open.x,
                chevron: item.chevron.value().clamp(0.0, 1.0),
                content_opacity: item.content_opacity.value().clamp(0.0, 1.0),
            });
            y += h + margin_bottom;
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwipeAxis {
    X,
    Y,
}

#[derive(Debug, Clone)]
struct ToastEntry {
    id: u64,
    age: f32,
    /// Countdown before arrival begins (`ARRIVE_WAIT = 0.228 s`, matching `LEAD + GATHER.in * ARRIVE.wait`).
    arrive_wait: f32,
    arrive_t: f32,
    leaving: bool,
    leave_t: f32,
    swipe_dir: Option<SwipeDir>,
    leave_from_swipe: [f32; 2],
    leave_from_opacity: f32,
    leave_from_scale: f32,
    arrive: Spring,
    y: Tween,
    scale: Tween,
    content_opacity: f32,
    content_delay: f32,
    content_target: f32,
    swipe_x: Tween,
    swipe_y: Tween,
    positioned: bool,
    /// Frozen stack index (`--glass-toast-index`, 0 = frontmost) so a dismissed front toast stays
    /// on top while fading/swiping out instead of jumping behind remaining toasts.
    z_index: usize,
}

#[derive(Debug, Clone, Copy)]
struct ActiveSwipe {
    id: u64,
    start: [f32; 2],
    prev: [f32; 2],
    last: [f32; 2],
    prev_t: f32,
    last_t: f32,
    axis: Option<SwipeAxis>,
}

/// Geometry of one toast card on the current frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToastFrame {
    pub id: u64,
    /// Horizontal translation from swipe drag or swipe-out (logical px).
    pub x_offset: f32,
    pub y: f32,
    pub scale: f32,
    pub opacity: f32,
    /// Opacity of the toast's inner text and controls (0 for collapsed back cards so only their
    /// glass edge peeks out behind the front toast; 1 when frontmost or expanded).
    pub content_opacity: f32,
    pub leaving: bool,
    /// True for the newest active toast (`data-front`).
    pub front: bool,
}

/// Stack, queue, swipe, header-reveal, and arrive/leave motion for `GlassToaster` (`glass-toast.tsx` +
/// `@ui-sdk/core` `toast-api.ts` / `swipe.ts`, default `side="top"`, `align="end"`).
#[derive(Debug, Clone, Default)]
pub struct ToasterMotion {
    /// Full undismissed queue (newest first), matching `toaster().toasts()` in `@ui-sdk/core`.
    /// Only the first `MAX_VISIBLE` (3) are shown at once; dismissing one promotes the next.
    queue: Vec<u64>,
    entries: Vec<ToastEntry>,
    expanded: bool,
    hovered: bool,
    clearing: bool,
    clearing_t: f32,
    header_t: f32,
    clock: f32,
    swipe: Option<ActiveSwipe>,
}

impl ToasterMotion {
    pub fn new() -> Self {
        Self::default()
    }

    /// True if `id` is either queued or currently visible/leaving.
    pub fn contains(&self, id: u64) -> bool {
        self.queue.contains(&id) || self.entries.iter().any(|e| e.id == id)
    }

    pub fn push(&mut self, id: u64) {
        self.queue.insert(0, id);
        self.sync_visible(Some(id));
    }

    /// Synchronizes `entries` with the top `MAX_VISIBLE` items of `self.queue`, matching
    /// `@ui-sdk/core` `toast-api.ts` `refresh()`. Newly pushed front toast (`fresh_front`) waits
    /// `ARRIVE_WAIT`; a toast promoted back from the queue when a newer one is dismissed appears
    /// directly in the stack without the 228 ms gather wait.
    fn sync_visible(&mut self, fresh_front: Option<u64>) {
        let visible: Vec<u64> = self
            .queue
            .iter()
            .take(toast::MAX_VISIBLE)
            .copied()
            .collect();
        for e in &mut self.entries {
            if !e.leaving && !visible.contains(&e.id) {
                e.leaving = true;
                e_begin_leave(e);
            }
        }
        let mut next = Vec::with_capacity(self.entries.len() + 1);
        for (slot, &vid) in visible.iter().enumerate() {
            if let Some(pos) = self.entries.iter().position(|e| e.id == vid) {
                let mut e = self.entries.remove(pos);
                e.leaving = false;
                e.leave_t = 0.0;
                e.swipe_dir = None;
                e.z_index = slot;
                next.push(e);
            } else {
                let is_fresh = fresh_front == Some(vid);
                next.push(ToastEntry {
                    id: vid,
                    age: 0.0,
                    arrive_wait: if is_fresh { toast::ARRIVE_WAIT } else { 0.0 },
                    arrive_t: 0.0,
                    leaving: false,
                    leave_t: 0.0,
                    swipe_dir: None,
                    leave_from_swipe: [0.0, 0.0],
                    leave_from_opacity: 1.0,
                    leave_from_scale: 1.0,
                    arrive: Spring::at(if is_fresh { 0.0 } else { 1.0 }),
                    y: Tween::at(0.0, toast::STACK_TIME, toast::STACK_BEZIER),
                    scale: Tween::at(1.0, toast::STACK_TIME, toast::STACK_BEZIER),
                    content_opacity: 1.0,
                    content_delay: 0.0,
                    content_target: 1.0,
                    swipe_x: Tween::at(0.0, toast::STACK_TIME, toast::STACK_BEZIER),
                    swipe_y: Tween::at(0.0, toast::STACK_TIME, toast::STACK_BEZIER),
                    positioned: false,
                    z_index: slot,
                });
            }
        }
        // Keep still-leaving entries so their exit animations finish cleanly.
        for e in self.entries.drain(..) {
            if e.leaving {
                next.push(e);
            }
        }
        self.entries = next;
    }

    pub fn dismiss(&mut self, id: u64) {
        self.queue.retain(|&q| q != id);
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id && !e.leaving) {
            e.leaving = true;
            e_begin_leave(e);
        }
        if self.swipe.is_some_and(|s| s.id == id) {
            self.swipe = None;
        }
        self.sync_visible(None);
    }

    pub fn clear(&mut self) {
        self.queue.clear();
        for e in &mut self.entries {
            if !e.leaving {
                e.leaving = true;
                e_begin_leave(e);
            }
        }
        self.swipe = None;
        self.clearing = false;
    }

    pub fn set_expanded(&mut self, expanded: bool) {
        self.expanded = expanded && self.active_count() > 1;
        if !self.expanded {
            self.clearing = false;
        }
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    pub fn set_clearing(&mut self, clearing: bool) {
        self.clearing = clearing && self.expanded && self.active_count() > 1;
    }

    /// 0 at rest (`Show less` + `×`), 1 while hovering Clear (`^` + `Clear`), eased with
    /// `cubic-bezier(0.4, 0, 0.6, 1)`.
    pub fn clearing_progress(&self) -> f32 {
        cubic_bezier([0.4, 0.0, 0.6, 1.0], self.clearing_t)
    }

    /// Header visibility opacity (0..1), fading over 0.3 s.
    pub fn header_opacity(&self) -> f32 {
        ease_out_cubic(self.header_t)
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        self.hovered = hovered;
    }

    pub fn swiping_id(&self) -> Option<u64> {
        self.swipe.map(|s| s.id)
    }

    pub fn begin_swipe(&mut self, id: u64, pos: [f32; 2]) {
        if self.entries.iter().any(|e| e.id == id && !e.leaving) {
            self.swipe = Some(ActiveSwipe {
                id,
                start: pos,
                prev: pos,
                last: pos,
                prev_t: self.clock,
                last_t: self.clock,
                axis: None,
            });
        }
    }

    pub fn update_swipe(&mut self, pos: [f32; 2]) {
        let Some(sw) = self.swipe.as_mut() else {
            return;
        };
        if (self.clock - sw.last_t) >= 0.004 || sw.prev_t == sw.last_t {
            sw.prev = sw.last;
            sw.prev_t = sw.last_t;
        }
        sw.last = pos;
        sw.last_t = self.clock;
        let dx = pos[0] - sw.start[0];
        let dy = pos[1] - sw.start[1];
        if sw.axis.is_none() {
            if dx.hypot(dy) < toast::SWIPE_SLOP {
                return;
            }
            sw.axis = Some(if dx.abs() > dy.abs() {
                SwipeAxis::X
            } else {
                SwipeAxis::Y
            });
        }
        let (ox, oy) = match sw.axis {
            Some(SwipeAxis::X) => {
                let x = if dx > 0.0 { dx } else { swipe_resist(dx) };
                (x, 0.0)
            }
            Some(SwipeAxis::Y) => {
                let y = if dy < 0.0 { dy } else { swipe_resist(dy) };
                (0.0, y)
            }
            None => (0.0, 0.0),
        };
        if let Some(e) = self
            .entries
            .iter_mut()
            .find(|e| e.id == sw.id && !e.leaving)
        {
            e.swipe_x.snap(ox);
            e.swipe_y.snap(oy);
        }
    }

    pub fn end_swipe(&mut self) -> SwipeOutcome {
        let Some(sw) = self.swipe.take() else {
            return SwipeOutcome::Cancelled;
        };
        let dx = sw.last[0] - sw.start[0];
        let dy = sw.last[1] - sw.start[1];
        if sw.axis.is_none() && dx.hypot(dy) <= 6.0 {
            return SwipeOutcome::Click;
        }
        let elapsed = (sw.last_t - sw.prev_t).max(0.001);
        let vx = (sw.last[0] - sw.prev[0]) / elapsed;
        let vy = (sw.last[1] - sw.prev[1]) / elapsed;
        let dir = match sw.axis {
            Some(SwipeAxis::X) => {
                if dx >= toast::SWIPE_THRESHOLD
                    || (dx > toast::SWIPE_SLOP && vx >= toast::SWIPE_FLICK_SPEED)
                {
                    Some(SwipeDir::Right)
                } else {
                    None
                }
            }
            Some(SwipeAxis::Y) => {
                let up = -dy;
                let up_v = -vy;
                if up >= toast::SWIPE_THRESHOLD
                    || (up > toast::SWIPE_SLOP && up_v >= toast::SWIPE_FLICK_SPEED)
                {
                    Some(SwipeDir::Up)
                } else {
                    None
                }
            }
            None => None,
        };
        if let Some(d) = dir {
            self.queue.retain(|&q| q != sw.id);
            if let Some(e) = self
                .entries
                .iter_mut()
                .find(|e| e.id == sw.id && !e.leaving)
            {
                e.leaving = true;
                e_begin_leave(e);
                e.swipe_dir = Some(d);
            }
            self.sync_visible(None);
            SwipeOutcome::Dismissed
        } else {
            if let Some(e) = self
                .entries
                .iter_mut()
                .find(|e| e.id == sw.id && !e.leaving)
            {
                e.swipe_x.retarget(0.0);
                e.swipe_y.retarget(0.0);
            }
            SwipeOutcome::Cancelled
        }
    }

    pub fn active_count(&self) -> usize {
        self.entries.iter().filter(|e| !e.leaving).count()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Advances all toast transitions, arrival wait, header reveal, and auto-dismiss timers.
    pub fn step(&mut self, dt: f32, card_h: f32, header_h: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        self.clock += dt;
        let mut moving = false;

        let show_head = self.expanded && self.active_count() > 1;
        let head_target = if show_head { 1.0 } else { 0.0 };
        if (self.header_t - head_target).abs() > 1e-4 {
            let step = dt / 0.3;
            self.header_t = if self.header_t < head_target {
                (self.header_t + step).min(head_target)
            } else {
                (self.header_t - step).max(head_target)
            };
            moving = true;
        }
        let clear_target = if self.clearing && show_head { 1.0 } else { 0.0 };
        if (self.clearing_t - clear_target).abs() > 1e-4 {
            let step = dt / toast::REVEAL_TIME;
            self.clearing_t = if self.clearing_t < clear_target {
                (self.clearing_t + step).min(clear_target)
            } else {
                (self.clearing_t - step).max(clear_target)
            };
            moving = true;
        }

        let swiping_id = self.swipe.map(|s| s.id);
        let mut timed_out = Vec::new();
        let mut active_idx = 0usize;
        for entry in &mut self.entries {
            if entry.leaving {
                entry.leave_t += dt;
                moving = true;
                continue;
            }
            entry.z_index = active_idx;
            if !self.expanded && !self.hovered && swiping_id.is_none() {
                entry.age += dt;
                if entry.age >= toast::AUTO_DISMISS {
                    entry.leaving = true;
                    e_begin_leave(entry);
                    timed_out.push(entry.id);
                    moving = true;
                    continue;
                }
            }

            let (target_y, target_scale, target_content) = if self.expanded {
                let y = header_h + active_idx as f32 * (card_h + toast::EXPANDED_GAP);
                (y, 1.0, 1.0)
            } else {
                let idx = active_idx.min(toast::MAX_VISIBLE - 1);
                let y = idx as f32 * toast::PEEK;
                let s = 1.0 - idx as f32 * toast::SCALE_STEP;
                let c = if active_idx == 0 { 1.0 } else { 0.0 };
                (y, s, c)
            };

            if !entry.positioned {
                entry.y.snap(target_y);
                entry.scale.snap(target_scale);
                entry.content_opacity = target_content;
                entry.content_target = target_content;
                entry.positioned = true;
            } else {
                entry.y.retarget(target_y);
                entry.scale.retarget(target_scale);
                if (entry.content_target - target_content).abs() > 1e-4 {
                    entry.content_target = target_content;
                    entry.content_delay = if target_content < 0.5 && !self.expanded {
                        toast::CONTENT_HIDE_DELAY
                    } else {
                        0.0
                    };
                }
            }

            if entry.arrive_wait > 0.0 {
                entry.arrive_wait = (entry.arrive_wait - dt).max(0.0);
                moving = true;
            } else {
                if entry.arrive_t < toast::ARRIVE_FADE {
                    entry.arrive_t = (entry.arrive_t + dt).min(toast::ARRIVE_FADE);
                    moving = true;
                }
                moving |= entry.arrive.step(1.0, toast::ARRIVE_SPRING, dt);
            }

            moving |= entry.y.step(dt);
            moving |= entry.scale.step(dt);

            if (entry.content_opacity - entry.content_target).abs() > 1e-4 {
                if entry.content_delay > 0.0 {
                    entry.content_delay = (entry.content_delay - dt).max(0.0);
                } else {
                    let step = dt / toast::CONTENT_FADE;
                    entry.content_opacity = if entry.content_opacity < entry.content_target {
                        (entry.content_opacity + step).min(entry.content_target)
                    } else {
                        (entry.content_opacity - step).max(entry.content_target)
                    };
                }
                moving = true;
            }

            if swiping_id != Some(entry.id) {
                moving |= entry.swipe_x.step(dt);
                moving |= entry.swipe_y.step(dt);
            }
            active_idx += 1;
        }

        if !timed_out.is_empty() {
            self.queue.retain(|id| !timed_out.contains(id));
            self.sync_visible(None);
        }

        self.entries.retain(|e| {
            let max_t = if e.swipe_dir.is_some() {
                toast::SWIPE_LEAVE_TIME
            } else {
                toast::LEAVE_TIME
            };
            !e.leaving || e.leave_t < max_t
        });
        if self.entries.len() < 2 {
            self.expanded = false;
            self.clearing = false;
        }

        moving
            || (!self.expanded && !self.hovered && swiping_id.is_none() && self.active_count() > 0)
    }

    /// Returns toast frames ordered back-to-front so callers can paint older toasts underneath
    /// the newest one, while keeping a leaving front toast on top until its exit finishes.
    pub fn frames(&self, base_y: f32) -> Vec<ToastFrame> {
        let front_id = self.entries.iter().find(|e| !e.leaving).map(|e| e.id);
        let mut ordered: Vec<(usize, bool, ToastFrame)> = self
            .entries
            .iter()
            .filter_map(|e| {
                if !e.leaving && e.arrive_wait > 0.0 {
                    return None;
                }
                let base_scale = e.scale.value();
                let (x_off, y_off, scale, opacity, content_opacity) = if e.leaving {
                    let p_fade = ease_out_cubic(e.leave_t / toast::LEAVE_TIME);
                    let s = lerp(
                        e.leave_from_scale,
                        e.leave_from_scale * toast::LEAVE_SCALE,
                        p_fade,
                    );
                    let o = e.leave_from_opacity * (1.0 - p_fade);
                    let (sx, sy) = match e.swipe_dir {
                        Some(dir) => {
                            let p_move = cubic_bezier(
                                toast::SWIPE_LEAVE_BEZIER,
                                e.leave_t / toast::SWIPE_LEAVE_TIME,
                            );
                            let (tx, ty) = match dir {
                                SwipeDir::Left => (-396.0, 0.0),
                                SwipeDir::Right => (396.0, 0.0),
                                SwipeDir::Up => (0.0, -96.0),
                                SwipeDir::Down => (0.0, 96.0),
                            };
                            (
                                lerp(e.leave_from_swipe[0], tx, p_move),
                                lerp(e.leave_from_swipe[1], ty, p_move),
                            )
                        }
                        None => (e.leave_from_swipe[0], e.leave_from_swipe[1]),
                    };
                    (sx, sy, s, o, e.content_opacity.clamp(0.0, 1.0) * o)
                } else {
                    let arrive_scale = lerp(toast::ARRIVE_SCALE, 1.0, e.arrive.x);
                    let arrive_opacity = ease_out_cubic(e.arrive_t / toast::ARRIVE_FADE);
                    (
                        e.swipe_x.value(),
                        e.swipe_y.value(),
                        base_scale * arrive_scale,
                        arrive_opacity,
                        e.content_opacity.clamp(0.0, 1.0) * arrive_opacity,
                    )
                };
                if opacity <= 0.01 {
                    return None;
                }
                Some((
                    e.z_index,
                    e.leaving,
                    ToastFrame {
                        id: e.id,
                        x_offset: x_off,
                        y: base_y + e.y.value() + y_off,
                        scale,
                        opacity,
                        content_opacity,
                        leaving: e.leaving,
                        front: front_id == Some(e.id),
                    },
                ))
            })
            .collect();
        ordered.sort_by_key(|(z, leaving, _)| (std::cmp::Reverse(*z), *leaving));
        ordered.into_iter().map(|(_, _, f)| f).collect()
    }
}

fn e_begin_leave(entry: &mut ToastEntry) {
    entry.swipe_dir = None;
    entry.leave_from_swipe = [entry.swipe_x.value(), entry.swipe_y.value()];
    if entry.arrive_wait > 0.0 {
        // Dismissed before ever appearing: mark finished immediately so it never phantom-flashes.
        entry.leave_from_opacity = 0.0;
        entry.leave_from_scale = entry.scale.value();
        entry.leave_t = toast::LEAVE_TIME;
    } else {
        entry.leave_from_opacity = ease_out_cubic(entry.arrive_t / toast::ARRIVE_FADE);
        entry.leave_from_scale =
            entry.scale.value() * lerp(toast::ARRIVE_SCALE, 1.0, entry.arrive.x);
        entry.leave_t = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 144.0;

    #[test]
    fn dialog_opens_with_spring_overshoot_and_closes_cleanly() {
        let mut d = DialogMotion::new();
        assert!(!d.visible());
        assert_eq!(d.opacity(), 0.0);

        d.open();
        assert!(d.visible());
        let mut peak = 0.0f32;
        for _ in 0..300 {
            d.step(DT);
            peak = peak.max(d.scale());
        }
        assert!(
            peak > 1.0,
            "underdamped enter spring should overshoot 1.0 (got {peak})"
        );
        assert!((d.scale() - 1.0).abs() < 0.01);
        assert!((d.opacity() - 1.0).abs() < 0.01);
        assert!((d.backdrop_alpha() - dialog::DIM).abs() < 0.01);

        d.close();
        for _ in 0..40 {
            d.step(DT);
        }
        assert!(!d.visible());
        assert_eq!(d.opacity(), 0.0);
    }

    #[test]
    fn accordion_parts_neighbors_and_rounds_free_corners() {
        let mut acc = AccordionMotion::new(4, Some(0));
        let tiles = acc.layout(0.0, 44.0, &[60.0, 60.0, 60.0, 60.0]);
        assert!((tiles[0].y - accordion::GAP).abs() < 0.5);
        assert!((tiles[0].height - 104.0).abs() < 0.5);
        assert_eq!(tiles[0].corners, [accordion::CORNER; 4]);
        assert!((tiles[1].y - (accordion::GAP + 104.0 + accordion::GAP)).abs() < 0.5);
        assert_eq!(
            tiles[1].corners,
            [accordion::CORNER, accordion::CORNER, 0.0, 0.0]
        );
        assert_eq!(tiles[2].corners, [0.0; 4]);
        assert_eq!(
            tiles[3].corners,
            [0.0, 0.0, accordion::CORNER, accordion::CORNER]
        );

        acc.toggle(2);
        for _ in 0..300 {
            acc.step(DT);
        }
        let tiles = acc.layout(0.0, 44.0, &[60.0, 60.0, 60.0, 60.0]);
        assert!((tiles[0].height - 44.0).abs() < 0.5);
        assert!((tiles[2].height - 104.0).abs() < 0.5);
        assert!(tiles[2].corners[0] > 17.5 && tiles[2].corners[2] > 17.5);
        assert!(tiles[1].corners[2] > 17.5);
        assert!(tiles[3].corners[0] > 17.5);
    }

    #[test]
    fn toaster_two_beat_arrival_older_shrinks_before_new_pops_in() {
        let mut t = ToasterMotion::new();
        t.push(1);
        for _ in 0..160 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        assert_eq!(t.frames(20.0).len(), 1);
        assert!((t.frames(20.0)[0].scale - 1.0).abs() < 0.02);

        // Push toast 2: during the 228 ms wait, toast 1 immediately starts moving back & shrinking
        // while toast 2 has not appeared yet.
        t.push(2);
        for _ in 0..18 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        let mid = t.frames(20.0);
        assert_eq!(mid.len(), 1, "toast 2 waits 228 ms before appearing");
        assert_eq!(mid[0].id, 1);
        assert!(mid[0].y > 24.0, "toast 1 already sliding back");
        assert!(mid[0].scale < 0.98, "toast 1 already shrinking");

        let mut peak2 = 0.0f32;
        for _ in 0..80 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
            if let Some(f2) = t.frames(20.0).iter().find(|f| f.id == 2) {
                peak2 = peak2.max(f2.scale);
            }
        }
        assert!(peak2 > 1.015, "toast 2 springs past 1.0 (got {peak2})");
    }

    #[test]
    fn toaster_swipe_matches_ui_sdk_directions_and_resistance() {
        let mut t = ToasterMotion::new();
        t.push(1);
        for _ in 0..120 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        // Left drag is NOT in ["up", "right"]: logarithmic resistance, never dismisses.
        t.begin_swipe(1, [400.0, 50.0]);
        t.step(DT, 72.0, toast::HEADER_HEAD);
        t.update_swipe([300.0, 50.0]);
        let f = t.frames(20.0)[0];
        assert!(
            f.x_offset < 0.0 && f.x_offset > -16.0,
            "left drag hits logarithmic resistance (got {})",
            f.x_offset
        );
        assert_eq!(t.end_swipe(), SwipeOutcome::Cancelled);

        // Down drag is NOT in ["up", "right"]: logarithmic resistance, never dismisses.
        for _ in 0..80 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        t.begin_swipe(1, [400.0, 50.0]);
        t.step(DT, 72.0, toast::HEADER_HEAD);
        t.update_swipe([400.0, 150.0]);
        let f = t.frames(20.0)[0];
        assert!(
            f.y > 20.0 && f.y < 36.0,
            "down drag hits logarithmic resistance (got y={})",
            f.y
        );
        assert_eq!(t.end_swipe(), SwipeOutcome::Cancelled);

        // Right drag >= 40 px moves 1:1 and dismisses.
        for _ in 0..80 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        t.begin_swipe(1, [400.0, 50.0]);
        t.step(DT, 72.0, toast::HEADER_HEAD);
        t.update_swipe([450.0, 50.0]);
        let f = t.frames(20.0)[0];
        assert!((f.x_offset - 50.0).abs() < 0.5, "right drag is 1:1");
        assert_eq!(t.end_swipe(), SwipeOutcome::Dismissed);
    }

    #[test]
    fn toaster_stacks_expands_and_auto_dismisses() {
        let mut t = ToasterMotion::new();
        t.push(1);
        t.push(2);
        t.push(3);
        for _ in 0..200 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        let frames = t.frames(20.0);
        assert_eq!(frames.len(), 3);
        // Back-to-front: oldest (1) first, newest (3) last.
        assert_eq!(frames[0].id, 1);
        assert_eq!(frames[2].id, 3);
        assert!((frames[2].y - 20.0).abs() < 1.0);
        assert!((frames[1].y - (20.0 + toast::PEEK)).abs() < 1.0);
        assert!((frames[1].scale - (1.0 - toast::SCALE_STEP)).abs() < 0.02);
        assert!(frames[2].content_opacity > 0.95);
        assert!(
            frames[1].content_opacity < 0.05 && frames[0].content_opacity < 0.05,
            "stacked back cards hide their text so it never overlaps the front card"
        );

        t.set_expanded(true);
        for _ in 0..180 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        let frames = t.frames(20.0);
        assert!((frames[2].y - (20.0 + toast::HEADER_HEAD)).abs() < 1.0);
        assert!(
            (frames[1].y - (20.0 + toast::HEADER_HEAD + 72.0 + toast::EXPANDED_GAP)).abs() < 1.5
        );
        assert!((frames[0].scale - 1.0).abs() < 0.02);
        assert!(frames.iter().all(|f| f.content_opacity > 0.95));

        t.set_expanded(false);
        // Advance past AUTO_DISMISS + LEAVE_TIME.
        for _ in 0..900 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        assert!(t.is_empty());
    }

    #[test]
    fn toaster_queue_promotes_waiting_toasts_when_visible_one_is_dismissed() {
        let mut t = ToasterMotion::new();
        for id in 1..=5 {
            t.push(id);
        }
        for _ in 0..120 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        // Only top 3 (5, 4, 3) are visible; 2 and 1 remain queued.
        assert_eq!(t.active_count(), 3);
        assert!(t.contains(1) && t.contains(2));
        let ids: Vec<u64> = t.frames(20.0).iter().map(|f| f.id).collect();
        assert_eq!(ids, vec![3, 4, 5]);

        // Dismiss newest (5) -> queued toast 2 promotes into the 3rd slot!
        t.dismiss(5);
        for _ in 0..60 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        let ids: Vec<u64> = t
            .frames(20.0)
            .iter()
            .filter(|f| !f.leaving)
            .map(|f| f.id)
            .collect();
        assert_eq!(ids, vec![2, 3, 4]);
    }

    #[test]
    fn leaving_front_toast_stays_on_top_during_exit() {
        let mut t = ToasterMotion::new();
        t.push(1);
        t.push(2);
        for _ in 0..120 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        t.dismiss(2);
        t.step(DT, 72.0, toast::HEADER_HEAD);
        let frames = t.frames(20.0);
        // frames() is ordered back-to-front, so the leaving front toast (2) must be LAST (on top).
        assert_eq!(
            frames.last().map(|f| (f.id, f.leaving)),
            Some((2, true)),
            "dismissed front toast must stay on top during its exit animation, got {frames:?}"
        );
    }

    #[test]
    fn dismiss_during_arrive_wait_never_phantom_flashes() {
        let mut t = ToasterMotion::new();
        t.push(1);
        for _ in 0..80 {
            t.step(DT, 72.0, toast::HEADER_HEAD);
        }
        // Push toast 2 (enters 228 ms arrive_wait) and immediately dismiss it before it appears.
        t.push(2);
        t.step(DT, 72.0, toast::HEADER_HEAD);
        assert!(t.frames(20.0).iter().all(|f| f.id != 2));
        t.dismiss(2);
        assert!(
            t.frames(20.0).iter().all(|f| f.id != 2),
            "toast dismissed during arrive_wait must never flash visible"
        );
    }
}
