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
    input::{
        keyboard::{FilterResult, Keycode},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::SERIAL_COUNTER,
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
    /// Replays `events` into the user's window `id` for `agent`; the window is focused and
    /// shown first. Motion positions are relative to the window and stay inside it.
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
        self.mark_touched(agent, id)?;
        let time = smithay::backend::input::InputTime::now();
        for event in events {
            let serial = SERIAL_COUNTER.next_serial();
            match event {
                SeatEvent::Motion { x, y } => {
                    let location = (
                        rect.loc.x + x.clamp(0.0, (rect.size.w - 1.0).max(0.0)),
                        rect.loc.y + y.clamp(0.0, (rect.size.h - 1.0).max(0.0)),
                    )
                        .into();
                    let under = self.surface_under(location);
                    let event = MotionEvent {
                        location,
                        serial,
                        time,
                    };
                    pointer.motion(self, under, &event);
                }
                SeatEvent::Button { button, pressed } => {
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
                    keyboard.input::<(), _>(
                        self,
                        Keycode::new(code + 8),
                        state,
                        serial,
                        time,
                        |_, _, _| FilterResult::Forward,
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
}
