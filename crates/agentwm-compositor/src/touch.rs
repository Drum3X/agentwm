//! An agent's input into the user's windows, with the user's permission, and the coloured
//! frame that shows which window an agent is working in.
//!
//! The input goes through the user's own seat, since the user's programs (Chrome among them)
//! may know no other, but straight to the window: none of it reaches the user's key bindings,
//! the compositor's own window moving, or the permission question, and nothing an agent presses
//! stays down after its request.

use std::{sync::Arc, time::Instant};

use agentwm_ipc::SeatEvent;
use agentwm_layout::WindowId;
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, InputTime, KeyState},
    desktop::{PopupPointerGrab, find_popup_root_surface},
    input::{
        keyboard::{FilterResult, KeyboardSource, Keycode},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
    wayland::compositor::get_parent,
};

use crate::{
    ask::NotDone,
    notice::{Notice, NoticeKind},
    state::State,
};

/// How long a window keeps its frame after an agent's last input into it.
pub const FRAME_FOR: std::time::Duration = std::time::Duration::from_secs(4);
/// How far one wheel notch scrolls, as libinput reports it.
const NOTCH: f64 = 15.0;

/// A user's window an agent touched lately, and the tag naming that agent.
pub struct Touched {
    pub at: Instant,
    pub tag: Notice,
}

impl State {
    /// Frames a user's window as worked in by this agent, for a while.
    pub fn mark_touched(&mut self, agent: &str, id: WindowId) -> Result<(), String> {
        let name: Arc<str> = self.agent(agent)?.name.clone();
        let tag = Notice::new(
            NoticeKind::Agent,
            name.to_string(),
            std::time::Duration::ZERO,
        );
        self.touched.insert(
            id,
            Touched {
                at: Instant::now(),
                tag,
            },
        );
        Ok(())
    }

    /// Whether `surface` is part of window `id`: its own, a subsurface or one of its popups.
    fn part_of_window(&self, surface: &WlSurface, id: WindowId) -> bool {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if let Some(popup) = self.popups.find_popup(&root) {
            match find_popup_root_surface(&popup) {
                Ok(toplevel) => root = toplevel,
                Err(_) => return false,
            }
        }
        self.window_for_surface(&root).is_some_and(|(w, _)| w == id)
    }

    /// Whether what a pointer at `at` reaches is window `id`, not something over it.
    fn reaches_window(&self, at: Point<f64, Logical>, id: WindowId) -> bool {
        self.surface_under(at)
            .is_some_and(|(s, _)| self.part_of_window(&s, id))
    }

    /// What the user holds down that `events` would mix with. Looked at before anything is
    /// moved for them, since it is asked again and again until the user lets go.
    fn held_in_the_way(&self, events: &[SeatEvent]) -> Option<&'static str> {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let mixes = |e: &SeatEvent| {
            matches!(
                e,
                SeatEvent::Key { pressed: true, .. }
                    | SeatEvent::Button { pressed: true, .. }
                    | SeatEvent::Wheel { .. }
            )
        };
        let mods = keyboard.modifier_state().serialized;
        if mods.depressed | mods.latched != 0 && events.iter().any(mixes) {
            return Some(
                "the user is holding a modifier key (Shift, Ctrl, Alt or Super), which would \
                 change what is typed or clicked; nothing was done. Try again in a moment",
            );
        }
        // A menu's grab only keeps other programs' surfaces from getting anything; any other
        // comes from a button held down.
        let menu = pointer
            .with_grab(|_, g| g.is::<PopupPointerGrab<State>>())
            .unwrap_or(false);
        let dragging =
            !self.user_buttons.is_empty() || self.drag.is_some() || (pointer.is_grabbed() && !menu);
        let users_keys = keyboard.pressed_keys();
        events.iter().find_map(|event| match event {
            SeatEvent::Motion { .. }
            | SeatEvent::Wheel { .. }
            | SeatEvent::Button { pressed: true, .. }
                if dragging =>
            {
                Some(
                    "the user is holding a mouse button; nothing was done. Try again in a \
                     moment",
                )
            }
            SeatEvent::Key {
                code,
                pressed: true,
            } if users_keys.contains(&Keycode::new(code + 8)) && !self.kept_from_windows(*code) => {
                Some(
                    "the user is holding down a key this input needs; nothing was done. Try \
                     again in a moment",
                )
            }
            _ => None,
        })
    }

    /// Refuses `events` when any of them would reach something else than window `id`, shown at
    /// `rect` and focused. Checked for all of them before the first is sent, so that no drag
    /// stops halfway; programs cannot change anything in between.
    fn check_input(
        &self,
        id: WindowId,
        rect: Rectangle<f64, Logical>,
        events: &[SeatEvent],
    ) -> Result<(), String> {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let mut at = pointer.current_location();
        for event in events {
            match event {
                SeatEvent::Motion { .. }
                | SeatEvent::Wheel { .. }
                | SeatEvent::Button { pressed: true, .. } => {
                    let moved = matches!(event, SeatEvent::Motion { .. });
                    if let SeatEvent::Motion { x, y } = event {
                        at = inside(rect, *x, *y);
                    }
                    if !self.reaches_window(at, id) {
                        let (x, y) = (at.x - rect.loc.x, at.y - rect.loc.y);
                        return Err(if !moved && !rect.contains(at) {
                            format!(
                                "the pointer is not over window {}; give x and y in it",
                                id.0
                            )
                        } else {
                            format!(
                                "something else lies over window {} at {x:.0},{y:.0}, and you may \
                                 only touch this window; nothing was done. Raise the window with \
                                 user_window, or use a part of it that is not covered",
                                id.0
                            )
                        });
                    }
                }
                SeatEvent::Key { pressed: true, .. } => {
                    if !keyboard
                        .current_focus()
                        .is_some_and(|s| self.part_of_window(&s, id))
                    {
                        return Err(keyboard_held(id));
                    }
                }
                SeatEvent::Button { pressed: false, .. }
                | SeatEvent::Key { pressed: false, .. }
                | SeatEvent::Focus { .. } => {}
                SeatEvent::Text { .. } | SeatEvent::Keys { .. } => {
                    unreachable!("turned into keys before")
                }
            }
        }
        Ok(())
    }

    /// Replays `events` into the user's window `id` for `agent`; the window is focused and
    /// shown first. Motion positions are relative to the window and stay inside it. Refused
    /// when one of them would reach anything else, or would mix with what the user holds down.
    ///
    /// Nothing `events` press outlives the call: what they leave down is let go at its end, so
    /// between two requests the seat holds only the user's own keys and buttons. No key binding,
    /// question, stop key or lock can come in between.
    pub fn user_input(
        &mut self,
        agent: &str,
        id: WindowId,
        events: Vec<SeatEvent>,
    ) -> Result<(), NotDone> {
        if self.taken_over().is_some() {
            let message = "the user has taken over an agent's screen; try again later";
            return Err(NotDone::Refused(message.into()));
        }
        let window = self
            .windows
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("the user has no window {}", id.0))?;
        let events = self.as_keys(events)?;
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let before = keyboard.modifier_state().serialized;
        if let Some(message) = self.held_in_the_way(&events) {
            return Err(NotDone::ForNow(message.into()));
        }
        // What lies over a window is known only once it is brought up. Where it is up already
        // nothing has moved, and a refusal costs the agent nothing.
        let holds_keys = keyboard
            .current_focus()
            .is_some_and(|s| self.part_of_window(&s, id));
        let types = |e: &SeatEvent| matches!(e, SeatEvent::Key { pressed: true, .. });
        if keyboard.is_grabbed() && !holds_keys && events.iter().any(types) {
            return Err(NotDone::Refused(keyboard_held(id)));
        }
        let up = holds_keys && self.workspaces.focused() == Some(id);
        let refused = if up { NotDone::Refused } else { NotDone::Moved };
        self.workspaces.focus_window(id);
        self.relayout();
        let Some(rect) = self.space.element_geometry(&window) else {
            return Err(refused("the window is not on screen".into()));
        };
        let rect = rect.to_f64();
        let surface = window.toplevel().map(|t| t.wl_surface().clone());
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        if keyboard.current_focus() != surface {
            keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        }
        self.check_input(id, rect, &events).map_err(refused)?;
        self.mark_touched(agent, id)?;
        let time = InputTime::now();
        let source = KeyboardSource::new_auxiliary();
        let mut keys: Vec<u32> = Vec::new();
        let mut buttons: Vec<u32> = Vec::new();
        for event in events {
            let serial = SERIAL_COUNTER.next_serial();
            match event {
                SeatEvent::Motion { x, y } => {
                    let location = inside(rect, x, y);
                    let under = self.surface_under(location);
                    let event = MotionEvent {
                        location,
                        serial,
                        time,
                    };
                    pointer.motion(self, under, &event);
                }
                SeatEvent::Button { button, pressed } => {
                    // Only what these events pressed is theirs to let go.
                    if buttons.contains(&button) == pressed {
                        continue;
                    }
                    self.point_at_window(id, serial, time);
                    if pressed {
                        buttons.push(button);
                    } else {
                        buttons.retain(|b| *b != button);
                    }
                    self.agents_button(button, pressed);
                }
                SeatEvent::Wheel { dx, dy } => {
                    self.point_at_window(id, serial, time);
                    let mut frame = AxisFrame::new(time).source(AxisSource::Wheel);
                    for (axis, notches) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
                        if notches != 0.0 {
                            frame = frame
                                .value(axis, notches * NOTCH)
                                .v120(axis, (notches * 120.0) as i32);
                        }
                    }
                    pointer.axis(self, frame);
                }
                SeatEvent::Key { code, pressed } => {
                    if keys.contains(&code) == pressed {
                        continue;
                    }
                    if pressed {
                        // An earlier click may have given the keyboard to something else.
                        if !keyboard
                            .current_focus()
                            .is_some_and(|s| self.part_of_window(&s, id))
                        {
                            continue;
                        }
                        keys.push(code);
                    } else {
                        keys.retain(|k| *k != code);
                    }
                    self.agents_key(source, code, pressed);
                }
                SeatEvent::Focus { .. } => {}
                SeatEvent::Text { .. } | SeatEvent::Keys { .. } => {
                    unreachable!("turned into keys above")
                }
            }
            pointer.frame(self);
        }
        for code in keys.into_iter().rev() {
            self.agents_key(source, code, false);
        }
        for button in buttons.into_iter().rev() {
            self.agents_button(button, false);
        }
        pointer.frame(self);
        // Caps Lock, a latch or a layout switch outlives its key: back to the user's.
        let after = keyboard.modifier_state().serialized;
        if after != before {
            keyboard.with_xkb_state(self, |mut xkb| {
                xkb.set_modifier_mask(
                    before.depressed,
                    before.latched,
                    before.locked,
                    before.layout_effective,
                );
            });
        }
        Ok(())
    }

    /// `events` with text and named keys as the presses and releases that type them in the
    /// user's keyboard layout; fails when one has no key there.
    fn as_keys(&mut self, events: Vec<SeatEvent>) -> Result<Vec<SeatEvent>, String> {
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let mut out = Vec::new();
        let key = |code, pressed| SeatEvent::Key { code, pressed };
        for event in events {
            match event {
                SeatEvent::Text { text } => {
                    let keysyms: Vec<_> = text.chars().map(crate::typing::char_keysym).collect();
                    let strokes =
                        crate::agents::strokes(self, &keyboard, &keysyms).map_err(|missing| {
                            let missing: String = missing
                                .iter()
                                .map(|&i| text.chars().nth(i).unwrap_or(' '))
                                .collect();
                            format!("these characters are not in the keyboard layout: {missing:?}")
                        })?;
                    for stroke in strokes {
                        out.extend(stroke.mods.iter().map(|&m| key(m, true)));
                        out.extend([key(stroke.key, true), key(stroke.key, false)]);
                        out.extend(stroke.mods.iter().rev().map(|&m| key(m, false)));
                    }
                }
                SeatEvent::Keys { keys } => {
                    let keysyms = keys
                        .iter()
                        .map(|k| {
                            crate::typing::named_keysym(k)
                                .ok_or_else(|| format!("unknown key {k:?}"))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let strokes =
                        crate::agents::strokes(self, &keyboard, &keysyms).map_err(|missing| {
                            let missing: Vec<&String> = missing.iter().map(|&i| &keys[i]).collect();
                            format!("these keys are not in the keyboard layout: {missing:?}")
                        })?;
                    let mut held: Vec<u32> = Vec::new();
                    for code in strokes
                        .into_iter()
                        .flat_map(|s| [s.mods, vec![s.key]].concat())
                    {
                        if !held.contains(&code) {
                            out.push(key(code, true));
                            held.push(code);
                        }
                    }
                    out.extend(held.into_iter().rev().map(|code| key(code, false)));
                }
                event => out.push(event),
            }
        }
        Ok(out)
    }

    /// Whether the user's press of `code` went to a binding, a question or a taken-over screen,
    /// so that no window knows of it.
    fn kept_from_windows(&self, code: u32) -> bool {
        self.suppressed_keys.contains(&(code + 8)) || self.agent_keys.contains(&(code + 8))
    }

    /// A key of an agent's on the user's seat, from a source of its own: smithay lets a key go
    /// only once every source has, and none of it runs through the user's key bindings.
    fn agents_key(&mut self, source: KeyboardSource, code: u32, pressed: bool) {
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let keycode = Keycode::new(code + 8);
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        let serial = SERIAL_COUNTER.next_serial();
        let time = InputTime::now();
        // The key that answered the question may still be down. The seat would swallow the same
        // key from an agent, but the window never saw it: it gets the agent's directly.
        if keyboard.pressed_keys().contains(&keycode) && self.kept_from_windows(code) {
            keyboard.input_forward(self, keycode, state, serial, time, false);
            return;
        }
        keyboard.input_from_source::<(), _>(
            source,
            self,
            keycode,
            state,
            serial,
            time,
            |_, _, _| FilterResult::Forward,
        );
    }

    fn agents_button(&mut self, button: u32, pressed: bool) {
        let event = ButtonEvent {
            button,
            state: if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
            serial: SERIAL_COUNTER.next_serial(),
            time: InputTime::now(),
        };
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        pointer.button(self, &event);
    }

    /// Buttons and the wheel go to what the pointer was last moved onto, which may be out of
    /// date: moves it, where it is, onto what is there now, or onto nothing when that is not
    /// part of window `id`.
    fn point_at_window(&mut self, id: WindowId, serial: smithay::utils::Serial, time: InputTime) {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let location = pointer.current_location();
        let under = self
            .surface_under(location)
            .filter(|(s, _)| self.part_of_window(s, id));
        if pointer.current_focus() != under.as_ref().map(|(s, _)| s.clone()) {
            let event = MotionEvent {
                location,
                serial,
                time,
            };
            pointer.motion(self, under, &event);
        }
    }
}

fn keyboard_held(id: WindowId) -> String {
    format!(
        "the keyboard is held by something else than window {}, such as an open menu; nothing was \
         done. Try again once it is closed",
        id.0
    )
}

/// The point `x`, `y` of a window at `rect`, kept inside it.
fn inside(rect: Rectangle<f64, Logical>, x: f64, y: f64) -> Point<f64, Logical> {
    (
        rect.loc.x + x.clamp(0.0, (rect.size.w - 1.0).max(0.0)),
        rect.loc.y + y.clamp(0.0, (rect.size.h - 1.0).max(0.0)),
    )
        .into()
}
