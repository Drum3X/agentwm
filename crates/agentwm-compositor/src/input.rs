use agentwm_config::{Action, ModKey};
use agentwm_layout::{Command, Rect, WindowId, snap_target};
use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, GestureBeginEvent,
        GestureEndEvent, GestureSwipeUpdateEvent, InputBackend, InputEvent, InputTime, KeyState,
        KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    input::{
        keyboard::{FilterResult, Keysym, KeysymHandle, ModifiersState, xkb},
        pointer::{AxisFrame, ButtonEvent, CursorIcon, CursorImageStatus, MotionEvent},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{compositor::with_states, shell::xdg::SurfaceCachedState},
};

use crate::state::{ResolvedBind, State};

fn matches(bind: &ResolvedBind, mods: &ModifiersState, held: HeldMods, sym: Keysym) -> bool {
    bind.ctrl == (mods.ctrl || held.ctrl)
        && bind.alt == (mods.alt || held.alt)
        && bind.shift == (mods.shift || held.shift)
        && bind.logo == (mods.logo || held.logo)
        && bind.keysym == sym
}

impl State {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        self.redraw_requested = true;
        if !matches!(
            event,
            InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. }
        ) {
            self.user_active();
        }
        let spent = wakes_monitors(&event) && self.wake_monitors();
        self.pointer_visibility(&event);
        if spent {
            // Keys and buttons go on, to be dropped together with their release.
            match event {
                InputEvent::Keyboard { .. } | InputEvent::PointerButton { .. } => {
                    self.input_spent = true;
                }
                _ => return,
            }
        }
        match event {
            InputEvent::Keyboard { event } => self.on_key::<I>(event),
            InputEvent::PointerMotion { event } => {
                if self.taken_over().is_some() {
                    let pointer = self.seat.get_pointer().expect("seat has a pointer");
                    let from = pointer.current_location();
                    let to = from + event.delta();
                    let (x, y) = self.clamp_to_outputs((from.x, from.y), (to.x, to.y));
                    self.pointer_motion((x, y).into(), event.time());
                } else {
                    self.relative_pointer_motion(
                        event.delta(),
                        event.delta_unaccel(),
                        event.time(),
                    );
                }
            }
            InputEvent::PointerMotionAbsolute { event } => {
                let Some(output) = self.user_outputs().into_iter().next() else {
                    return;
                };
                let Some(geo) = self.space.output_geometry(&output) else {
                    return;
                };
                let pos = event.position_transformed(geo.size) + geo.loc.to_f64();
                self.pointer_motion(pos, event.time());
            }
            InputEvent::GestureSwipeBegin { event } => {
                self.swipe_begin(GestureBeginEvent::fingers(&event));
            }
            InputEvent::GestureSwipeUpdate { event } => {
                let d = GestureSwipeUpdateEvent::delta(&event);
                self.swipe_update(d.x, d.y, event.time().micros());
            }
            InputEvent::GestureSwipeEnd { event } => {
                self.swipe_end(GestureEndEvent::cancelled(&event), event.time().micros());
            }
            InputEvent::PointerButton { event } => {
                self.pointer_button(event.button_code(), event.state(), event.time());
            }
            InputEvent::PointerAxis { event } => {
                let source = event.source();
                let amount = |axis| {
                    event
                        .amount(axis)
                        .unwrap_or_else(|| event.amount_v120(axis).unwrap_or(0.0) * 15.0 / 120.0)
                };
                let mut frame = AxisFrame::new(event.time()).source(source);
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let value = amount(axis);
                    if value != 0.0 {
                        frame = frame.value(axis, value);
                        if let Some(discrete) = event.amount_v120(axis) {
                            frame = frame.v120(axis, discrete as i32);
                        }
                    } else if source == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                        frame = frame.stop(axis);
                    }
                }
                self.pointer_axis(frame, (amount(Axis::Horizontal), amount(Axis::Vertical)));
            }
            _ => {}
        }
    }

    fn on_key<I: InputBackend>(&mut self, event: I::KeyboardKeyEvent) {
        self.handle_key(event.key_code(), event.state(), event.time());
    }

    /// The outer compositor sends no key releases to a window that lost focus, so keys held at
    /// that moment would stay down here (and in the focused client) for good.
    pub fn release_all_keys(&mut self) {
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        for code in keyboard.pressed_keys() {
            tracing::debug!(code = code.raw(), "releasing a key held while focus left");
            self.handle_key(code, KeyState::Released, InputTime::now());
        }
    }

    pub fn handle_key(&mut self, keycode: xkb::Keycode, key_state: KeyState, time: InputTime) {
        let raw: u32 = keycode.raw();
        let spent = std::mem::take(&mut self.input_spent);
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let pressed = keyboard.pressed_keys();
        if key_state == KeyState::Pressed && pressed.is_empty() {
            self.chord_layout = Some(
                keyboard.with_xkb_state(self, |ctx| ctx.xkb().lock().unwrap().active_layout()),
            );
        }
        // Right Alt types other characters, whatever the layout makes of it.
        let right_alt = pressed.iter().any(|c| c.raw() == KEY_RIGHTALT + 8);
        // What is still held once this key is let go, read as `held` is.
        let held_after = self
            .us_keymap
            .as_ref()
            .map(|k| held_mods(k, pressed.iter().copied().filter(|c| *c != keycode)))
            .unwrap_or_default();
        let held = self
            .us_keymap
            .as_ref()
            .map(|k| held_mods(k, pressed))
            .unwrap_or_default();
        let action = keyboard.input::<Option<Action>, _>(
            self,
            keycode,
            key_state,
            SERIAL_COUNTER.next_serial(),
            time,
            |state, mods, handle| {
                if key_state == KeyState::Released {
                    // Letting go of every modifier switches to the selected window, as in niri.
                    // Read from the keys held: with `grp:alt_shift_toggle` xkb drops Alt while
                    // Shift is down, which would switch in the middle of Alt+Shift+Tab.
                    let any =
                        held_after.alt || held_after.ctrl || held_after.logo || held_after.shift;
                    let any =
                        any || (state.us_keymap.is_none() && (mods.alt || mods.ctrl || mods.shift));
                    if state.switcher.is_some() && !(any || mods.logo) {
                        state.pending_switcher = Some(crate::switcher::SwitcherOp::Confirm);
                    }
                    if state.agent_keys.remove(&raw) {
                        state.key_to_agent = true;
                        return FilterResult::Intercept(None);
                    }
                    return if state.suppressed_keys.remove(&raw) {
                        FilterResult::Intercept(None)
                    } else {
                        FilterResult::Forward
                    };
                }
                // What an earlier press whose release never came left behind: this press's own
                // release goes where the press goes.
                state.suppressed_keys.remove(&raw);
                state.agent_keys.remove(&raw);
                // It woke the monitors, on a question nobody had seen yet.
                if spent {
                    state.suppressed_keys.insert(raw);
                    return FilterResult::Intercept(None);
                }
                // An agent's question on screen takes the user's keys, and only theirs: agent
                // input goes through the agents' own seats, never here.
                // Keys sent over IPC in a real session never answer it: any of the user's processes
                // can send them, and one an agent got started outside its own processes would
                // pass for the user. They are kept from the windows while it is up all the same.
                let grants = may_grant(state.synthetic_input, state.backend_kind);
                if !grants && state.banner_shown() {
                    state.suppressed_keys.insert(raw);
                    return FilterResult::Intercept(None);
                }
                // Switching to another VT and the stop key work over a question too. (Input that
                // may not grant was turned away above.)
                let vt = vt_key(handle.modified_sym(), state.backend_kind);
                let level = mods.iso_level3_shift || mods.iso_level5_shift || right_alt;
                let plain = !(mods.ctrl || mods.alt || mods.shift || mods.logo || level)
                    && held == HeldMods::default();
                let modifier = handle.modified_sym().is_modifier_key();
                let stops = !state.locked()
                    && state.bound_action(mods, held, &handle) == Some(Action::StopAgents);
                // Alt Gr and Shift only pick another character.
                let shortcut = mods.ctrl
                    || mods.logo
                    || held.ctrl
                    || held.logo
                    || (mods.alt || held.alt) && !level;
                if grants && !modifier && !shortcut && !state.question_shown() {
                    state.note_typing();
                }
                if vt.is_none() && state.question_shown() {
                    state.suppressed_keys.insert(raw);
                    if stops {
                        return FilterResult::Intercept(Some(Action::StopAgents));
                    }
                    state.question_key(raw.saturating_sub(8), plain, modifier);
                    return FilterResult::Intercept(None);
                }
                // The user's plain Esc closes an open error on the island; it goes nowhere else.
                let closes = grants && plain && !stops && raw.saturating_sub(8) == 1;
                if closes && state.island_escape() {
                    state.suppressed_keys.insert(raw);
                    return FilterResult::Intercept(None);
                }
                if mods.logo && state.hand_over_key(raw.saturating_sub(8), modifier) {
                    state.suppressed_keys.insert(raw);
                    return FilterResult::Intercept(None);
                }
                if vt.is_some() {
                    state.pending_vt = vt;
                    state.suppressed_keys.insert(raw);
                    return FilterResult::Intercept(None);
                }
                // The locker gets every key; no binding runs while locked.
                if state.locked() {
                    return FilterResult::Forward;
                }
                let Some(sym) = handle.raw_latin_sym_or_raw_current_sym() else {
                    return FilterResult::Forward;
                };
                let hit = state.bound_action(mods, held, &handle);
                // While the switcher is open its keys work with any modifiers, its own binds
                // still move it, and nothing else reaches the windows or runs.
                if state.switcher.is_some() {
                    state.suppressed_keys.insert(raw);
                    if let Some(Action::NextWindow(_) | Action::PreviousWindow(_)) = hit {
                        return FilterResult::Intercept(hit);
                    }
                    let base = handle.raw_syms().first().copied().unwrap_or(sym);
                    state.pending_switcher =
                        crate::switcher::key_op(base).or(crate::switcher::key_op(sym));
                    return FilterResult::Intercept(None);
                }
                match hit {
                    Some(action) => {
                        state.suppressed_keys.insert(raw);
                        FilterResult::Intercept(Some(action))
                    }
                    None if state.taken_over().is_some() => {
                        state.agent_keys.insert(raw);
                        state.key_to_agent = true;
                        FilterResult::Intercept(None)
                    }
                    None => FilterResult::Forward,
                }
            },
        );
        if std::mem::take(&mut self.key_to_agent) {
            let event = agentwm_ipc::SeatEvent::Key {
                code: raw - 8,
                pressed: key_state == KeyState::Pressed,
            };
            self.takeover_input(event, Point::default());
        }
        tracing::debug!(code = raw, ?key_state, ?action, "key");
        if let Some(op) = self.pending_switcher.take() {
            self.switcher_op(op);
        }
        // A key typed into a window makes it count as used at once.
        if action.is_none() && key_state == KeyState::Pressed {
            self.commit_focus();
        }
        if let Some(vt) = self.pending_vt.take() {
            self.change_vt(vt);
        }
        if let Some(Some(action)) = action {
            self.restore_chord_layout();
            // As over IPC: keys that may not grant only stop agents and only take one over.
            match action {
                Action::StopAgents if !may_grant(self.synthetic_input, self.backend_kind) => {
                    self.set_agents_stopped(true);
                }
                Action::TakeOverAgent if !may_grant(self.synthetic_input, self.backend_kind) => {
                    self.toggle_takeover(false);
                }
                action => self.run_action(action),
            }
        }
    }

    /// What the user bound to this key press.
    fn bound_action(
        &self,
        mods: &ModifiersState,
        held: HeldMods,
        handle: &KeysymHandle<'_>,
    ) -> Option<Action> {
        let sym = handle.raw_latin_sym_or_raw_current_sym()?;
        let us = (sym.raw() > 0xff)
            .then(|| us_sym(self.us_keymap.as_ref()?, handle.raw_code()))
            .flatten();
        let hit = self.binds.iter().find(|b| {
            matches(b, mods, held, sym) || us.is_some_and(|us| matches(b, mods, held, us))
        });
        hit.map(|b| b.action.clone())
    }
}

/// The VT that `sym` (Ctrl+Alt+F1…F12) switches to in a real session.
fn vt_key(sym: Keysym, backend: crate::BackendKind) -> Option<i32> {
    let first = Keysym::XF86_Switch_VT_1.raw();
    let vt = sym.raw();
    (backend == crate::BackendKind::Tty && (first..=Keysym::XF86_Switch_VT_12.raw()).contains(&vt))
        .then(|| (vt - first + 1) as i32)
}

/// Whether input may answer an agent's question, hand-over or let agents go on. In a real
/// session only the user's own devices may; input sent over IPC (`synthetic`) stands in for
/// them only in the nested and headless backends, where tests drive agentwm.
pub fn may_grant(synthetic: bool, backend: crate::BackendKind) -> bool {
    !synthetic || backend != crate::BackendKind::Tty
}

/// What the island does with a button event, when the user holds that button on it (`held`):
/// `Some(true)` lets go, `Some(false)` drops the event, `None` leaves it to the rest. Only input
/// that `grants` may let go of what the user holds; other input with the same button (over IPC in a
/// real session) neither ends the press nor reaches a window as half a click.
fn held_by_island(held: bool, pressed: bool, grants: bool) -> Option<bool> {
    match (held, pressed, grants) {
        (true, false, true) => Some(true),
        (true, _, false) => Some(false),
        _ => None,
    }
}

/// Modifier keys that are physically held, read by their US-layout position. xkb options such as
/// `grp:alt_shift_toggle` turn Shift (or Alt) into a layout switch while the other is held, so
/// the xkb modifier state alone would never see Alt+Shift. Right Alt is left out: it is AltGr
/// on most non-US layouts.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct HeldMods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
}

fn held_mods(keymap: &xkb::Keymap, keys: impl IntoIterator<Item = xkb::Keycode>) -> HeldMods {
    let mut held = HeldMods::default();
    for code in keys {
        match us_sym(keymap, code) {
            Some(Keysym::Control_L | Keysym::Control_R) => held.ctrl = true,
            Some(Keysym::Alt_L) => held.alt = true,
            Some(Keysym::Shift_L | Keysym::Shift_R) => held.shift = true,
            Some(Keysym::Super_L | Keysym::Super_R) => held.logo = true,
            _ => {}
        }
    }
    held
}

const KEY_RIGHTALT: u32 = 100;

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;

/// A window being moved or resized with Mod and a mouse button.
#[derive(Debug, Clone, Copy)]
pub struct Drag {
    pub id: WindowId,
    button: u32,
    pub kind: DragKind,
    start: Point<f64, Logical>,
    /// Pointer position at the previous motion.
    last: Point<f64, Logical>,
    rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    MoveFloating,
    /// Which edges follow the pointer: -1 left/top, 1 right/bottom.
    ResizeFloating(i8, i8),
    /// A tiled window follows the pointer and swaps places with the window it is dropped on.
    SwapTiled,
    /// The layout grows the window towards the edges it was grabbed by.
    ResizeTiled(i8, i8),
}

impl Drag {
    /// Where a tiled window being swapped is drawn while it follows the pointer.
    pub fn swap_location(&self) -> Option<Point<i32, Logical>> {
        (self.kind == DragKind::SwapTiled).then(|| {
            (
                (self.rect.x + self.last.x - self.start.x).round() as i32,
                (self.rect.y + self.last.y - self.start.y).round() as i32,
            )
                .into()
        })
    }
}

impl State {
    pub fn pointer_motion(&mut self, pos: Point<f64, Logical>, time: InputTime) {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        if self.taken_over().is_some() {
            // The user's pointer still moves and is drawn, but rests on none of their windows.
            let event = MotionEvent {
                location: pos,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            };
            pointer.motion(self, None, &event);
            pointer.frame(self);
            self.takeover_input(agentwm_ipc::SeatEvent::Motion { x: 0.0, y: 0.0 }, pos);
            return;
        }
        // Hover on the island follows only the user's own pointer: never an agent's (agents
        // have seats of their own) and, in a real session, never input sent over IPC.
        let grants = may_grant(self.synthetic_input, self.backend_kind) && !self.locked();
        self.glint_pointer(pos, grants);
        if grants {
            self.island_pointer(pos);
            self.question_pointer();
        }
        let drag = self.drag;
        self.island.covering = false;
        let under = match drag {
            Some(drag) => {
                self.drag_to(drag, pos);
                None
            }
            // Over the switcher the pointer selects previews and rests on no window.
            None if self.switcher_pointer(pos) => None,
            None => {
                self.island.covering = self.island_covers(pos);
                self.users_surface_under(pos)
            }
        };
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location: pos,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
    }

    /// The user scrolled by `frame`, which moves `amount` sideways and down.
    pub fn pointer_axis(&mut self, frame: AxisFrame, amount: (f64, f64)) {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let at = pointer.current_location();
        if self.taken_over().is_some() {
            let wheel = agentwm_ipc::SeatEvent::Wheel {
                dx: amount.0 / 15.0,
                dy: amount.1 / 15.0,
            };
            self.takeover_input(wheel, at);
            return;
        }
        if self.island_covers(at) {
            return;
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    pub fn pointer_button(&mut self, button: u32, state: ButtonState, time: InputTime) {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        // The island takes the whole click: the release of a press it took goes nowhere else, also
        // when the screen was taken over or locked meanwhile.
        let grants = may_grant(self.synthetic_input, self.backend_kind);
        let pressed = state == ButtonState::Pressed;
        // The window that saw a press gets its release, whatever came up since: a takeover, the
        // switcher. (Not when the release belongs to a click kept from the windows.)
        let kept = self.spent_buttons.contains(&(button, self.synthetic_input))
            || self.island_buttons.contains(&button);
        if !pressed && !kept && self.user_buttons.remove(&button) {
            self.input_spent = false;
            self.glass_button(button, false);
            pointer.button(
                self,
                &ButtonEvent {
                    button,
                    state,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
            return;
        }
        // The click that woke the monitors on a question goes nowhere, nor does its release.
        // (Kept apart by source: IPC input must not use up the user's own release.)
        let click = (button, self.synthetic_input);
        if pressed {
            // Left by a press whose release never came.
            self.spent_buttons.remove(&click);
        }
        if std::mem::take(&mut self.input_spent) {
            self.spent_buttons.insert(click);
            return;
        }
        if !pressed && self.spent_buttons.remove(&click) {
            return;
        }
        match held_by_island(self.island_buttons.contains(&button), pressed, grants) {
            Some(true) => {
                self.island_buttons.remove(&button);
                self.island_release();
                return;
            }
            Some(false) => return,
            None => {}
        }
        if self.taken_over().is_some() {
            let pressed = state == ButtonState::Pressed;
            let event = agentwm_ipc::SeatEvent::Button { button, pressed };
            self.takeover_input(event, pointer.current_location());
            return;
        }
        // The island answers only the user's own pointer.
        if pressed && grants && !self.locked() && self.island_click(pointer.current_location()) {
            self.island_buttons.insert(button);
            return;
        }
        self.glass_button(button, state == ButtonState::Pressed);
        if self.controls_take_button(state == ButtonState::Pressed) {
            self.redraw_requested = true;
            return;
        }
        let serial = SERIAL_COUNTER.next_serial();
        if self.switcher_shown() {
            if state == ButtonState::Pressed {
                self.switcher_click(pointer.current_location());
            }
            return;
        }
        if let Some(drag) = self.drag {
            if state == ButtonState::Released && button == drag.button {
                self.drag = None;
                self.redraw_requested = true;
                let mut changed = drag.last != drag.start;
                if drag.kind == DragKind::SwapTiled {
                    if let (Some(loc), Some(anim)) =
                        (drag.swap_location(), self.anims.get_mut(&drag.id))
                    {
                        let [_, _, w, h] = anim.rect.target();
                        anim.rect.jump([loc.x as f64, loc.y as f64, w, h]);
                    }
                    changed = self.drop_swapped(drag.id, pointer.current_location());
                }
                if drag.kind == DragKind::MoveFloating {
                    match self.snap_preview.take() {
                        Some((screen, rect)) => self.snap_floating(drag.id, &screen, rect),
                        None => self.drop_floating(drag.id),
                    }
                }
                if let DragKind::ResizeTiled(..) = drag.kind {
                    self.workspaces.end_resize();
                    self.needs_relayout = true;
                }
                self.workspaces.end_change(changed);
            }
            return;
        }
        if state == ButtonState::Pressed && !pointer.is_grabbed() && !self.locked() {
            let at = pointer.current_location();
            let clicked = self.window_under(at).and_then(|(w, _)| State::window_id(w));
            let on_layer = self
                .layer_surface_under(
                    at,
                    &[
                        smithay::wayland::shell::wlr_layer::Layer::Overlay,
                        smithay::wayland::shell::wlr_layer::Layer::Top,
                    ],
                )
                .is_some();
            let clicked = clicked.filter(|_| !on_layer);
            if on_layer && self.focus_layer_under(at) {
                // A panel or launcher was clicked.
            } else if let Some(id) = clicked {
                if self.layer_focus.take().is_some() {
                    self.needs_relayout = true;
                }
                if self.workspaces.focused() != Some(id) {
                    self.workspaces.focus_window(id);
                    self.needs_relayout = true;
                }
                if self.mod_held() && self.start_drag(id, button, at) {
                    return;
                }
            } else {
                // An empty part of a screen: a launcher or panel loses the keyboard.
                if !self.focus_layer_under(at) && self.layer_focus.take().is_some() {
                    self.needs_relayout = true;
                }
                if let Some(screen) = self.output_at(at.x, at.y)
                    && self.workspaces.focus_screen(&screen)
                {
                    self.needs_relayout = true;
                }
            }
        }
        if pressed {
            self.user_buttons.insert(button);
        }
        pointer.button(
            self,
            &ButtonEvent {
                button,
                state,
                serial,
                time,
            },
        );
        pointer.frame(self);
    }

    fn start_drag(&mut self, id: WindowId, button: u32, at: Point<f64, Logical>) -> bool {
        let Some(rect) = self.placements.iter().find(|p| p.id == id).map(|p| p.rect) else {
            return false;
        };
        let side = |p: f64, start: f64, len: f64| if p < start + len / 2.0 { -1 } else { 1 };
        let edges = (side(at.x, rect.x, rect.w), side(at.y, rect.y, rect.h));
        let floating = self.workspaces.is_floating(id);
        let kind = match (button, floating) {
            (BTN_LEFT, true) => DragKind::MoveFloating,
            (BTN_RIGHT, true) => DragKind::ResizeFloating(edges.0, edges.1),
            (BTN_LEFT, false) => DragKind::SwapTiled,
            (BTN_RIGHT, false) => DragKind::ResizeTiled(edges.0, edges.1),
            _ => return false,
        };
        self.redraw_requested = true;
        self.workspaces.begin_change();
        self.drag = Some(Drag {
            id,
            button,
            kind,
            start: at,
            last: at,
            rect,
        });
        true
    }

    fn drag_to(&mut self, mut drag: Drag, pos: Point<f64, Logical>) {
        let (dx, dy) = (pos.x - drag.start.x, pos.y - drag.start.y);
        let r = drag.rect;
        match drag.kind {
            DragKind::MoveFloating | DragKind::ResizeFloating(..) => {
                let new = match drag.kind {
                    DragKind::ResizeFloating(ex, ey) => {
                        let (min, max) = self.size_limits(drag.id);
                        let edge = |start: f64, len: f64, d: f64, e: i8, min: f64, max: f64| {
                            let len2 = (len + d * e as f64).min(max).max(min.max(FLOAT_MIN));
                            let start2 = if e < 0 { start + len - len2 } else { start };
                            (start2, len2)
                        };
                        let (x, w) = edge(r.x, r.w, dx, ex, min.0, max.0);
                        let (y, h) = edge(r.y, r.h, dy, ey, min.1, max.1);
                        Rect::new(x, y, w, h)
                    }
                    _ => {
                        self.snap_preview = self.snap_at(pos);
                        Rect::new(r.x + dx, r.y + dy, r.w, r.h)
                    }
                };
                if self.workspaces.set_floating_rect(drag.id, new) {
                    self.needs_relayout = true;
                }
            }
            DragKind::ResizeTiled(ex, ey) => {
                let grow = Command::Resize {
                    dx: (pos.x - drag.last.x) * ex as f64,
                    dy: (pos.y - drag.last.y) * ey as f64,
                    from_top: ey < 0,
                };
                if self.workspaces.focused() == Some(drag.id) && self.workspaces.apply(grow) {
                    self.needs_relayout = true;
                }
            }
            DragKind::SwapTiled => {}
        }
        drag.last = pos;
        self.drag = Some(drag);
        if let (Some(loc), Some(window)) = (drag.swap_location(), self.windows.get(&drag.id)) {
            self.space.map_element(window.clone(), loc, false);
        }
    }

    fn drop_swapped(&mut self, id: WindowId, at: Point<f64, Logical>) -> bool {
        let target = self.placements.iter().find(|p| {
            p.visible
                && p.id != id
                && !self.workspaces.is_floating(p.id)
                && at.x >= p.rect.x
                && at.x < p.rect.right()
                && at.y >= p.rect.y
                && at.y < p.rect.bottom()
        });
        self.needs_relayout = true;
        let target = target.map(|p| p.id);
        if target.is_some_and(|t| self.workspaces.swap_windows(id, t)) {
            return true;
        }
        // Dropped on another screen: the window moves there.
        let screen = self.output_at(at.x, at.y);
        match screen {
            Some(s) if Some(s.as_str()) != self.workspaces.screen_of(id) => {
                self.workspaces.focus_window(id);
                self.workspaces.move_focused_to_screen(&s)
            }
            _ => false,
        }
    }

    /// Where a floating window dropped with the pointer at `pos` snaps to, if anywhere.
    fn snap_at(&self, pos: Point<f64, Logical>) -> Option<(String, Rect)> {
        let name = self.output_at(pos.x, pos.y)?;
        let screen = self.screen_area(&name)?;
        let (_, area) = self.working_areas().into_iter().find(|(n, _)| *n == name)?;
        snap_target(screen, area, (pos.x, pos.y), &self.config.layout).map(|r| (name, r))
    }

    /// Gives a floating window the place it snapped to, moving it to that screen first.
    fn snap_floating(&mut self, id: WindowId, screen: &str, rect: Rect) {
        if Some(screen) != self.workspaces.screen_of(id) {
            self.workspaces.focus_window(id);
            self.workspaces.move_focused_to_screen(screen);
            self.relayout();
        }
        self.workspaces.set_floating_rect(id, rect);
        self.needs_relayout = true;
    }

    /// A floating window dropped with its centre on another screen moves to that screen and
    /// stays where it was dropped.
    fn drop_floating(&mut self, id: WindowId) {
        let Some(rect) = self.placements.iter().find(|p| p.id == id).map(|p| p.rect) else {
            return;
        };
        let Some(screen) = self.output_at(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0) else {
            return;
        };
        if Some(screen.as_str()) == self.workspaces.screen_of(id) {
            return;
        }
        self.workspaces.focus_window(id);
        if self.workspaces.move_focused_to_screen(&screen) {
            self.relayout();
            self.workspaces.set_floating_rect(id, rect);
            self.needs_relayout = true;
        }
    }

    fn mod_held(&self) -> bool {
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let mods = keyboard.modifier_state();
        let held = self
            .us_keymap
            .as_ref()
            .map(|k| held_mods(k, keyboard.pressed_keys()))
            .unwrap_or_default();
        match self.mod_key() {
            ModKey::Alt => mods.alt || held.alt,
            ModKey::Ctrl => mods.ctrl || held.ctrl,
            _ => mods.logo || held.logo,
        }
    }
}

/// The resize arrow for pulling the corner on sides `ex` and `ey` (-1 left or top, 1 right or bottom).
fn corner_cursor(ex: i8, ey: i8) -> CursorIcon {
    match (ex < 0, ey < 0) {
        (true, true) => CursorIcon::NwResize,
        (false, true) => CursorIcon::NeResize,
        (true, false) => CursorIcon::SwResize,
        (false, false) => CursorIcon::SeResize,
    }
}

const FLOAT_MIN: f64 = 50.0;

impl State {
    /// The pointer image to draw: while a window is dragged with the modifier, a grabbing hand
    /// or the arrow of the corner being pulled, as Hyprland does; else what the client asked.
    pub fn shown_cursor(&self) -> CursorImageStatus {
        let icon = match self.drag.map(|d| d.kind) {
            None => return self.cursor_status.clone(),
            Some(DragKind::MoveFloating | DragKind::SwapTiled) => CursorIcon::Grabbing,
            Some(DragKind::ResizeFloating(ex, ey) | DragKind::ResizeTiled(ex, ey)) => {
                corner_cursor(ex, ey)
            }
        };
        CursorImageStatus::Named(icon)
    }

    /// The smallest and largest size the client of `id` accepts; no largest is infinity.
    pub fn size_limits(&self, id: WindowId) -> ((f64, f64), (f64, f64)) {
        let Some(toplevel) = self.windows.get(&id).and_then(|w| w.toplevel()) else {
            return ((0.0, 0.0), (f64::INFINITY, f64::INFINITY));
        };
        let (min, max) = with_states(toplevel.wl_surface(), |states| {
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let s = cached.current();
            (s.min_size, s.max_size)
        });
        let most = |v: i32| if v > 0 { v as f64 } else { f64::INFINITY };
        (
            (min.w.max(0) as f64, min.h.max(0) as f64),
            (most(max.w), most(max.h)),
        )
    }

    /// A binding pressed as Alt+Shift+key also toggled the layout on the way; undo that.
    fn restore_chord_layout(&mut self) {
        let Some(layout) = self.chord_layout.take() else {
            return;
        };
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        keyboard.with_xkb_state(self, |mut ctx| {
            let current = ctx.xkb().lock().unwrap().active_layout();
            if current != layout {
                ctx.set_layout(layout);
            }
        });
    }
}

pub fn us_keymap() -> Option<xkb::Keymap> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    xkb::Keymap::new_from_names(
        &context,
        "",
        "",
        "us",
        "",
        None,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
}

fn us_sym(keymap: &xkb::Keymap, code: xkb::Keycode) -> Option<Keysym> {
    keymap.key_get_syms_by_level(code, 0, 0).first().copied()
}

/// Input that turns the screens on again after power-off-monitors, as in niri: not key
/// releases, device changes or the end of a gesture.
fn wakes_monitors<I: InputBackend>(event: &InputEvent<I>) -> bool {
    match event {
        InputEvent::Keyboard { event } => event.state() == KeyState::Pressed,
        InputEvent::PointerButton { event } => event.state() == ButtonState::Pressed,
        InputEvent::PointerMotion { .. }
        | InputEvent::PointerMotionAbsolute { .. }
        | InputEvent::PointerAxis { .. }
        | InputEvent::GestureSwipeBegin { .. }
        | InputEvent::GesturePinchBegin { .. }
        | InputEvent::GestureHoldBegin { .. }
        | InputEvent::TouchDown { .. }
        | InputEvent::TouchMotion { .. }
        | InputEvent::TabletToolAxis { .. }
        | InputEvent::TabletToolProximity { .. }
        | InputEvent::TabletToolTip { .. }
        | InputEvent::TabletToolButton { .. } => true,
        _ => false,
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resize_arrow_points_at_the_corner_being_pulled() {
        assert_eq!(corner_cursor(-1, -1), CursorIcon::NwResize);
        assert_eq!(corner_cursor(1, -1), CursorIcon::NeResize);
        assert_eq!(corner_cursor(-1, 1), CursorIcon::SwResize);
        assert_eq!(corner_cursor(1, 1), CursorIcon::SeResize);
    }

    #[test]
    fn keys_sent_over_ipc_grant_nothing_in_a_real_session() {
        use crate::BackendKind;
        assert!(may_grant(false, BackendKind::Tty));
        assert!(!may_grant(true, BackendKind::Tty));
        // Tests drive the nested and headless backends over IPC, standing in for the user.
        assert!(may_grant(true, BackendKind::Headless));
        assert!(may_grant(true, BackendKind::Winit));
    }

    #[test]
    fn only_a_real_session_switches_vts() {
        use crate::BackendKind;
        let f3 = Keysym::XF86_Switch_VT_3;
        assert_eq!(vt_key(f3, BackendKind::Tty), Some(3));
        assert_eq!(vt_key(Keysym::F3, BackendKind::Tty), None);
        assert_eq!(vt_key(f3, BackendKind::Headless), None);
    }

    #[test]
    fn only_input_that_grants_lets_go_of_what_the_user_holds_on_the_island() {
        use crate::BackendKind;
        let release =
            |synthetic, backend| held_by_island(true, false, may_grant(synthetic, backend));
        assert_eq!(
            release(false, BackendKind::Tty),
            Some(true),
            "the user's own"
        );
        assert_eq!(release(true, BackendKind::Tty), Some(false), "IPC, dropped");
        assert_eq!(release(true, BackendKind::Headless), Some(true));
        // A press over IPC with the held button is dropped too, or its release would be missing.
        assert_eq!(held_by_island(true, true, false), Some(false));
        // Nothing held: the event goes on to the windows.
        for (pressed, grants) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(held_by_island(false, pressed, grants), None);
        }
    }

    #[test]
    fn us_fallback_finds_brackets_by_position() {
        let us = us_keymap().expect("xkb data for the us layout");
        // evdev KEY_LEFTBRACE is 26; XKB keycodes are evdev + 8.
        assert_eq!(
            us_sym(&us, xkb::Keycode::new(26 + 8)),
            Some(Keysym::bracketleft)
        );
        assert_eq!(us_sym(&us, xkb::Keycode::new(35 + 8)), Some(Keysym::h));
    }

    #[test]
    fn alt_shift_survives_a_layout_toggle_option() {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_names(
            &context,
            "",
            "pc104",
            "tr,us",
            "",
            Some("grp:alt_shift_toggle".into()),
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .expect("xkb data for tr,us");
        let mut state = xkb::State::new(&keymap);
        let (lalt, lshift, ralt) = (
            xkb::Keycode::new(56 + 8),
            xkb::Keycode::new(42 + 8),
            xkb::Keycode::new(100 + 8),
        );
        state.update_key(lalt, xkb::KeyDirection::Down);
        state.update_key(lshift, xkb::KeyDirection::Down);
        assert!(
            !state.mod_name_is_active(xkb::MOD_NAME_SHIFT, xkb::STATE_MODS_EFFECTIVE),
            "xkb no longer eats Shift here; the workaround may be unneeded"
        );

        let us = us_keymap().unwrap();
        let held = held_mods(&us, [lalt, lshift]);
        assert!(held.alt && held.shift && !held.ctrl && !held.logo);
        assert_eq!(held_mods(&us, [ralt]), HeldMods::default());
    }
}
