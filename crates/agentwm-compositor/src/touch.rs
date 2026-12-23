//! An agent's input into the user's windows, with the user's permission, and the coloured
//! frame that shows which window an agent is working in.
//!
//! The input goes through the user's own seat, since the user's programs (Chrome among them)
//! may know no other, but straight to the window: none of it reaches the user's key bindings,
//! the compositor's own window moving, or the permission question.

use std::{sync::Arc, time::Instant};

use agentwm_ipc::SeatEvent;
use agentwm_layout::WindowId;
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, KeyState},
    desktop::{PopupPointerGrab, find_popup_root_surface},
    input::{
        keyboard::{FilterResult, Keycode},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::{IsAlive, Logical, Point, Rectangle, SERIAL_COUNTER},
    wayland::compositor::get_parent,
};

use crate::{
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
        // What a button held down sends everything to, wherever the pointer is. A menu's grab
        // does not: it only keeps other programs' surfaces from getting anything.
        let menu = pointer
            .with_grab(|_, g| g.is::<PopupPointerGrab<State>>())
            .unwrap_or(false);
        let held = pointer
            .grab_start_data()
            .filter(|_| !menu)
            .map(|start| start.focus.map(|(s, _)| s));
        let client = |s: &WlSurface| s.client().map(|c| c.id());
        let own_client = self
            .windows
            .get(&id)
            .and_then(|w| w.toplevel())
            .and_then(|t| client(t.wl_surface()));
        let busy = || "the user is holding a mouse button elsewhere; try again in a moment".into();
        let mut at = pointer.current_location();
        for event in events {
            match event {
                SeatEvent::Motion { .. }
                | SeatEvent::Wheel { .. }
                | SeatEvent::Button { pressed: true, .. } => {
                    if let Some(start) = &held
                        && !start
                            .as_ref()
                            .is_some_and(|s| !s.alive() || self.part_of_window(s, id))
                    {
                        return Err(busy());
                    }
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
                // Let go even when something came over the window since the press; a menu
                // entry's surface may be gone by then, so its program is enough.
                SeatEvent::Button { pressed: false, .. } => {
                    if let Some(start) = &held
                        && !start
                            .as_ref()
                            .is_some_and(|s| !s.alive() || client(s) == own_client)
                    {
                        return Err(busy());
                    }
                }
                SeatEvent::Key { pressed: true, .. }
                | SeatEvent::Text { .. }
                | SeatEvent::Keys { .. } => {
                    if !keyboard
                        .current_focus()
                        .is_some_and(|s| self.part_of_window(&s, id))
                    {
                        return Err(format!(
                            "the keyboard is held by something else than window {}, such as an \
                             open menu; nothing was done. Try again once it is closed",
                            id.0
                        ));
                    }
                }
                SeatEvent::Key { pressed: false, .. } | SeatEvent::Focus { .. } => {}
            }
        }
        Ok(())
    }

    /// Replays `events` into the user's window `id` for `agent`; the window is focused and
    /// shown first. Motion positions are relative to the window and stay inside it. Refused
    /// when one of them would reach anything else.
    pub fn user_input(
        &mut self,
        agent: &str,
        id: WindowId,
        events: Vec<SeatEvent>,
    ) -> Result<(), String> {
        if self.taken_over().is_some() {
            return Err("the user has taken over an agent's screen; try again later".into());
        }
        let window = self
            .windows
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("the user has no window {}", id.0))?;
        self.workspaces.focus_window(id);
        self.relayout();
        let rect = self
            .space
            .element_geometry(&window)
            .ok_or("the window is not on screen")?
            .to_f64();
        let surface = window.toplevel().map(|t| t.wl_surface().clone());
        let seat = self.seat.clone();
        let pointer = seat.get_pointer().expect("seat has a pointer");
        let keyboard = seat.get_keyboard().expect("seat has a keyboard");
        if keyboard.current_focus() != surface {
            keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        }
        self.check_input(id, rect, &events)?;
        self.mark_touched(agent, id)?;
        let time = smithay::backend::input::InputTime::now();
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
                    self.point_at_window(id, serial, time);
                    let state = if pressed {
                        ButtonState::Pressed
                    } else {
                        ButtonState::Released
                    };
                    let event = ButtonEvent {
                        button,
                        state,
                        serial,
                        time,
                    };
                    pointer.button(self, &event);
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
                    let state = if pressed {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    };
                    // A key let go while something else has the keyboard is only noted.
                    let ours = keyboard
                        .current_focus()
                        .is_some_and(|s| self.part_of_window(&s, id));
                    keyboard.input::<(), _>(
                        self,
                        Keycode::new(code + 8),
                        state,
                        serial,
                        time,
                        |_, _, _| match ours {
                            true => FilterResult::Forward,
                            false => FilterResult::Intercept(()),
                        },
                    );
                }
                SeatEvent::Focus { .. } => {}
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
                        for &m in &stroke.mods {
                            crate::agents::agent_key(self, &keyboard, m, true);
                        }
                        crate::agents::agent_key(self, &keyboard, stroke.key, true);
                        crate::agents::agent_key(self, &keyboard, stroke.key, false);
                        for &m in stroke.mods.iter().rev() {
                            crate::agents::agent_key(self, &keyboard, m, false);
                        }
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
                    for stroke in strokes {
                        for code in stroke.mods.into_iter().chain([stroke.key]) {
                            if !held.contains(&code) {
                                crate::agents::agent_key(self, &keyboard, code, true);
                                held.push(code);
                            }
                        }
                    }
                    for code in held.into_iter().rev() {
                        crate::agents::agent_key(self, &keyboard, code, false);
                    }
                }
            }
            pointer.frame(self);
        }
        Ok(())
    }

    /// Buttons and the wheel go to what the pointer was last moved onto, which may be out of
    /// date: moves it, where it is, onto what is there now, or onto nothing when that is not
    /// part of window `id`.
    fn point_at_window(
        &mut self,
        id: WindowId,
        serial: smithay::utils::Serial,
        time: smithay::backend::input::InputTime,
    ) {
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

/// The point `x`, `y` of a window at `rect`, kept inside it.
fn inside(rect: Rectangle<f64, Logical>, x: f64, y: f64) -> Point<f64, Logical> {
    (
        rect.loc.x + x.clamp(0.0, (rect.size.w - 1.0).max(0.0)),
        rect.loc.y + y.clamp(0.0, (rect.size.h - 1.0).max(0.0)),
    )
        .into()
}
