//! Motion and geometry for surface-glass overlays and stacks: Dialog (`glass-dialog.tsx`),
//! Accordion (`glass-accordion.tsx`, `tiles` variant), and Toaster (`glass-toast.tsx`) of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT. Lengths are logical pixels.

use super::tokens::{Motion, Spring};

/// Dialog backdrop and enter/exit timing (`glass-dialog.tsx`).
pub mod dialog {
    use super::Motion;

    /// Backdrop dim opacity when fully open (`DIM = 0.3`).
    pub const DIM: f32 = 0.3;
    /// Dialog pane corner radius (`rounded-[38px]`).
    pub const RADIUS: f32 = 38.0;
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

/// Toast stack spacing, scale step, and timing (`glass-toast.tsx`).
pub mod toast {
    use super::Motion;

    /// Toast corner radius (`rounded-[22px]`).
    pub const RADIUS: f32 = 22.0;
    /// Arrive spring (`mass = 1, stiffness = 256, damping = 19.2` -> `omega = 16, zeta = 0.6`).
    pub const ARRIVE_SPRING: Motion = Motion {
        omega: 16.0,
        zeta: 0.6,
    };
    /// Enter opacity fade duration (s).
    pub const ARRIVE_FADE: f32 = 0.2;
    /// Layout spring matching `0.45s cubic-bezier(0.22, 1, 0.36, 1)` for smooth stack open/close.
    pub const LAYOUT_SPRING: Motion = Motion {
        omega: 13.5,
        zeta: 0.92,
    };
    /// Initial arrive scale (`ARRIVE.from = 0.8`).
    pub const ARRIVE_SCALE: f32 = 0.8;
    /// Leave duration (s) (`LEAVE.time = 0.15`, `opacity 1 -> 0`, `scale 1.0 -> 1.03`).
    pub const LEAVE_TIME: f32 = 0.15;
    /// Swipe-dismiss fly-out duration (s) (`0.3s cubic-bezier(0.32, 0.72, 0, 1)`).
    pub const SWIPE_LEAVE_TIME: f32 = 0.3;
    /// Final leave scale (`LEAVE.scale = 1.03`).
    pub const LEAVE_SCALE: f32 = 1.03;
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
    /// Maximum visible toasts in the collapsed pile.
    pub const MAX_VISIBLE: usize = 3;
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

/// Spring-driven open/close motion of a `GlassDialog`.
#[derive(Debug, Clone)]
pub struct DialogMotion {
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
        Self {
            open: false,
            visible: false,
            scale: Spring::at(dialog::ENTER_SCALE),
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
            self.scale = Spring::at(dialog::ENTER_SCALE);
            self.enter_t = 0.0;
        } else {
            self.scale = Spring::at(self.scale());
            self.enter_t = self.opacity() * dialog::ENTER_FADE;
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
            return dialog::ENTER_SCALE;
        }
        if self.open {
            self.scale.x
        } else {
            let p = ease_out_cubic(self.exit_t / dialog::EXIT_TIME);
            lerp(self.exit_from_scale, dialog::EXIT_SCALE, p)
        }
    }

    pub fn opacity(&self) -> f32 {
        if !self.visible {
            return 0.0;
        }
        if self.open {
            ease_out_cubic(self.enter_t / dialog::ENTER_FADE)
        } else {
            let p = ease_out_cubic(self.exit_t / dialog::EXIT_TIME);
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
            let mut moving = self.scale.step(1.0, dialog::ENTER_SPRING, dt);
            if self.enter_t < dialog::ENTER_FADE {
                self.enter_t = (self.enter_t + dt).min(dialog::ENTER_FADE);
                moving = true;
            }
            moving
        } else {
            self.exit_t += dt;
            if self.exit_t >= dialog::EXIT_TIME {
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
    /// Content opacity (0..1).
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
                let gap = if i > 0 && (is_open || prev_open) {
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
                AccordionItemMotion {
                    open: Spring::at(if is_open { 1.0 } else { 0.0 }),
                    gap_before: Spring::at(gap),
                    top_r: Spring::at(top),
                    bot_r: Spring::at(bot),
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
            let target_gap = if i > 0 && (is_open || prev_open) {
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
        }
        moving
    }

    /// Computes each tile's position, height, and corner radii given its header height and
    /// expanded body height.
    pub fn layout(&self, top_y: f32, header_h: f32, body_heights: &[f32]) -> Vec<AccordionTile> {
        let mut y = top_y;
        let mut out = Vec::with_capacity(self.items.len());
        for (i, item) in self.items.iter().enumerate() {
            y += item.gap_before.x.max(0.0);
            let body_h = body_heights.get(i).copied().unwrap_or(0.0);
            let open = item.open.x.max(0.0);
            let h = (header_h + body_h * open).max(header_h);
            let tr = item.top_r.x.clamp(0.0, accordion::CORNER);
            let br = item.bot_r.x.clamp(0.0, accordion::CORNER);
            let content_opacity = ((item.open.x - 0.15) / 0.65).clamp(0.0, 1.0);
            out.push(AccordionTile {
                y,
                height: h,
                corners: [tr, tr, br, br],
                open: item.open.x,
                content_opacity,
            });
            y += h;
        }
        out
    }
}

#[derive(Debug, Clone)]
struct ToastEntry {
    id: u64,
    age: f32,
    arrive_t: f32,
    leaving: bool,
    leave_t: f32,
    swipe_dir: Option<SwipeDir>,
    leave_from_swipe: [f32; 2],
    arrive: Spring,
    y: Spring,
    scale: Spring,
    opacity: Spring,
    content_opacity: Spring,
    swipe_x: Spring,
    swipe_y: Spring,
    positioned: bool,
}

#[derive(Debug, Clone, Copy)]
struct ActiveSwipe {
    id: u64,
    start: [f32; 2],
    last: [f32; 2],
    moved: bool,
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

/// Stack, swipe, header-reveal, and arrive/leave motion for `GlassToaster`.
#[derive(Debug, Clone, Default)]
pub struct ToasterMotion {
    entries: Vec<ToastEntry>,
    expanded: bool,
    hovered: bool,
    clearing: bool,
    clearing_t: f32,
    header_t: f32,
    swipe: Option<ActiveSwipe>,
}

impl ToasterMotion {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, id: u64) {
        self.entries.insert(
            0,
            ToastEntry {
                id,
                age: 0.0,
                arrive_t: 0.0,
                leaving: false,
                leave_t: 0.0,
                swipe_dir: None,
                leave_from_swipe: [0.0, 0.0],
                arrive: Spring::at(0.0),
                y: Spring::at(0.0),
                scale: Spring::at(1.0),
                opacity: Spring::at(1.0),
                content_opacity: Spring::at(1.0),
                swipe_x: Spring::at(0.0),
                swipe_y: Spring::at(0.0),
                positioned: false,
            },
        );
    }

    pub fn dismiss(&mut self, id: u64) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id && !e.leaving) {
            e.leaving = true;
            e.leave_t = 0.0;
            e.swipe_dir = None;
            e.leave_from_swipe = [e.swipe_x.x, e.swipe_y.x];
        }
        if self.swipe.is_some_and(|s| s.id == id) {
            self.swipe = None;
        }
        if self.active_count() <= 1 {
            self.expanded = false;
            self.clearing = false;
        }
    }

    pub fn clear(&mut self) {
        for e in &mut self.entries {
            if !e.leaving {
                e.leaving = true;
                e.leave_t = 0.0;
                e.swipe_dir = None;
                e.leave_from_swipe = [e.swipe_x.x, e.swipe_y.x];
            }
        }
        self.swipe = None;
        self.expanded = false;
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
        let t = self.clearing_t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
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
                last: pos,
                moved: false,
            });
        }
    }

    pub fn update_swipe(&mut self, pos: [f32; 2]) {
        let Some(sw) = self.swipe.as_mut() else {
            return;
        };
        sw.last = pos;
        let dx = pos[0] - sw.start[0];
        let dy = pos[1] - sw.start[1];
        if dx.hypot(dy) > 6.0 {
            sw.moved = true;
        }
        if let Some(e) = self
            .entries
            .iter_mut()
            .find(|e| e.id == sw.id && !e.leaving)
        {
            if dx.abs() >= dy.abs() {
                e.swipe_x = Spring::at(dx);
                e.swipe_y = Spring::at(dy * 0.15);
            } else {
                e.swipe_x = Spring::at(dx * 0.15);
                e.swipe_y = Spring::at(dy);
            }
        }
    }

    pub fn end_swipe(&mut self) -> SwipeOutcome {
        let Some(sw) = self.swipe.take() else {
            return SwipeOutcome::Cancelled;
        };
        let dx = sw.last[0] - sw.start[0];
        let dy = sw.last[1] - sw.start[1];
        if !sw.moved && dx.hypot(dy) <= 6.0 {
            return SwipeOutcome::Click;
        }
        let dir = if dx.abs() >= dy.abs() && dx.abs() > 64.0 {
            Some(if dx > 0.0 {
                SwipeDir::Right
            } else {
                SwipeDir::Left
            })
        } else if dy.abs() > dx.abs() && dy.abs() > 42.0 {
            Some(if dy > 0.0 {
                SwipeDir::Down
            } else {
                SwipeDir::Up
            })
        } else {
            None
        };
        if let Some(d) = dir {
            if let Some(e) = self
                .entries
                .iter_mut()
                .find(|e| e.id == sw.id && !e.leaving)
            {
                e.leaving = true;
                e.leave_t = 0.0;
                e.swipe_dir = Some(d);
                e.leave_from_swipe = [e.swipe_x.x, e.swipe_y.x];
            }
            if self.active_count() <= 1 {
                self.expanded = false;
                self.clearing = false;
            }
            SwipeOutcome::Dismissed
        } else {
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

    /// Advances all toast springs, header reveal, and auto-dismiss timers.
    pub fn step(&mut self, dt: f32, card_h: f32, header_h: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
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
        let mut active_idx = 0usize;
        for entry in &mut self.entries {
            if entry.leaving {
                entry.leave_t += dt;
                moving = true;
                continue;
            }
            if !self.expanded && !self.hovered && swiping_id.is_none() {
                entry.age += dt;
                if entry.age >= toast::AUTO_DISMISS {
                    entry.leaving = true;
                    entry.leave_t = 0.0;
                    entry.swipe_dir = None;
                    entry.leave_from_swipe = [entry.swipe_x.x, entry.swipe_y.x];
                    moving = true;
                    continue;
                }
            }

            let (target_y, target_scale, target_opacity, target_content) = if self.expanded {
                let y = header_h + active_idx as f32 * (card_h + toast::EXPANDED_GAP);
                (y, 1.0, 1.0, 1.0)
            } else if active_idx < toast::MAX_VISIBLE {
                let y = active_idx as f32 * toast::PEEK;
                let s = 1.0 - active_idx as f32 * toast::SCALE_STEP;
                let c = if active_idx == 0 { 1.0 } else { 0.0 };
                (y, s, 1.0, c)
            } else {
                let last = (toast::MAX_VISIBLE - 1) as f32;
                (last * toast::PEEK, 1.0 - last * toast::SCALE_STEP, 0.0, 0.0)
            };

            if !entry.positioned {
                entry.y = Spring::at(target_y);
                entry.scale = Spring::at(target_scale);
                entry.opacity = Spring::at(target_opacity);
                entry.content_opacity = Spring::at(target_content);
                entry.positioned = true;
            }

            if entry.arrive_t < toast::ARRIVE_FADE {
                entry.arrive_t = (entry.arrive_t + dt).min(toast::ARRIVE_FADE);
                moving = true;
            }
            moving |= entry.arrive.step(1.0, toast::ARRIVE_SPRING, dt);
            moving |= entry.y.step(target_y, toast::LAYOUT_SPRING, dt);
            moving |= entry.scale.step(target_scale, toast::LAYOUT_SPRING, dt);
            moving |= entry.opacity.step(target_opacity, toast::LAYOUT_SPRING, dt);
            moving |= entry
                .content_opacity
                .step(target_content, toast::LAYOUT_SPRING, dt);
            if swiping_id != Some(entry.id) {
                moving |= entry.swipe_x.step(0.0, toast::LAYOUT_SPRING, dt);
                moving |= entry.swipe_y.step(0.0, toast::LAYOUT_SPRING, dt);
            }
            active_idx += 1;
        }

        self.entries.retain(|e| {
            let max_t = if e.swipe_dir.is_some() {
                toast::SWIPE_LEAVE_TIME
            } else {
                toast::LEAVE_TIME
            };
            !e.leaving || e.leave_t < max_t
        });
        if self.active_count() <= 1 {
            self.expanded = false;
            self.clearing = false;
        }

        moving
            || (!self.expanded && !self.hovered && swiping_id.is_none() && self.active_count() > 0)
    }

    /// Returns toast frames ordered back-to-front so callers can paint older toasts underneath
    /// the newest one.
    pub fn frames(&self, base_y: f32) -> Vec<ToastFrame> {
        let front_id = self.entries.iter().find(|e| !e.leaving).map(|e| e.id);
        self.entries
            .iter()
            .rev()
            .filter_map(|e| {
                let (x_off, y_off, scale, opacity, content_opacity) = if e.leaving {
                    let p_fade = ease_out_cubic(e.leave_t / toast::LEAVE_TIME);
                    let s = lerp(e.scale.x, e.scale.x * toast::LEAVE_SCALE, p_fade);
                    let (sx, sy, o) = match e.swipe_dir {
                        Some(dir) => {
                            let p_move = ease_out_cubic(e.leave_t / toast::SWIPE_LEAVE_TIME);
                            let (tx, ty) = match dir {
                                SwipeDir::Left => (-396.0, 0.0),
                                SwipeDir::Right => (396.0, 0.0),
                                SwipeDir::Up => (0.0, -96.0),
                                SwipeDir::Down => (0.0, 96.0),
                            };
                            (
                                lerp(e.leave_from_swipe[0], tx, p_move),
                                lerp(e.leave_from_swipe[1], ty, p_move),
                                e.opacity.x * (1.0 - p_move),
                            )
                        }
                        None => (
                            e.leave_from_swipe[0],
                            e.leave_from_swipe[1],
                            e.opacity.x * (1.0 - p_fade),
                        ),
                    };
                    (sx, sy, s, o, e.content_opacity.x.clamp(0.0, 1.0) * o)
                } else {
                    let arrive_scale = lerp(toast::ARRIVE_SCALE, 1.0, e.arrive.x);
                    let arrive_opacity = ease_out_cubic(e.arrive_t / toast::ARRIVE_FADE);
                    let o = e.opacity.x * arrive_opacity;
                    (
                        e.swipe_x.x,
                        e.swipe_y.x,
                        e.scale.x * arrive_scale,
                        o,
                        e.content_opacity.x.clamp(0.0, 1.0) * o,
                    )
                };
                if opacity <= 0.01 {
                    return None;
                }
                Some(ToastFrame {
                    id: e.id,
                    x_offset: x_off,
                    y: base_y + e.y.x + y_off,
                    scale,
                    opacity,
                    content_opacity,
                    leaving: e.leaving,
                    front: front_id == Some(e.id),
                })
            })
            .collect()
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
        let tiles = acc.layout(0.0, 52.0, &[60.0, 60.0, 60.0, 60.0]);
        assert!((tiles[0].height - 112.0).abs() < 0.5);
        assert_eq!(tiles[0].corners, [accordion::CORNER; 4]);
        assert!((tiles[1].y - (112.0 + accordion::GAP)).abs() < 0.5);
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
        let tiles = acc.layout(0.0, 52.0, &[60.0, 60.0, 60.0, 60.0]);
        assert!((tiles[0].height - 52.0).abs() < 0.5);
        assert!((tiles[2].height - 112.0).abs() < 0.5);
        assert!(tiles[2].corners[0] > 17.5 && tiles[2].corners[2] > 17.5);
        assert!(tiles[1].corners[2] > 17.5);
        assert!(tiles[3].corners[0] > 17.5);
    }

    #[test]
    fn toaster_stacks_expands_and_auto_dismisses() {
        let mut t = ToasterMotion::new();
        t.push(1);
        t.push(2);
        t.push(3);
        for _ in 0..120 {
            t.step(DT, 72.0, 40.0);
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
            t.step(DT, 72.0, 40.0);
        }
        let frames = t.frames(20.0);
        assert!((frames[2].y - 60.0).abs() < 1.0);
        assert!((frames[1].y - (60.0 + 72.0 + toast::EXPANDED_GAP)).abs() < 1.5);
        assert!((frames[0].scale - 1.0).abs() < 0.02);
        assert!(frames.iter().all(|f| f.content_opacity > 0.95));

        t.set_expanded(false);
        // Advance past AUTO_DISMISS + LEAVE_TIME.
        for _ in 0..900 {
            t.step(DT, 72.0, 40.0);
        }
        assert!(t.is_empty());
    }
}
