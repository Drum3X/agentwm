//! Seats beside the user's, opened through IPC, with their own pointer and keyboard focus.
//! Their input goes straight to programs. It never runs key bindings, never moves windows and
//! never changes the user's focus, so it cannot reach anything that grants rights.

use agentwm_ipc::SeatEvent;
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, InputTime, KeyState},
    input::{
        Seat,
        keyboard::{FilterResult, Keycode},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::SERIAL_COUNTER,
};

use crate::state::State;

/// How far one wheel notch scrolls, as libinput reports it.
const NOTCH: f64 = 15.0;

impl State {
    pub fn add_seat(&mut self, name: &str) -> Result<(), String> {
        if name.is_empty() || self.seat.name() == name || self.seat_named(name).is_some() {
            return Err(format!("there is already a seat called {name:?}"));
        }
        let mut seat = self.seat_state.new_wl_seat(&self.display_handle, name);
        let kb = &self.config.keyboard;
        let xkb = crate::xkb::Xkb::for_config(kb);
        seat.add_keyboard(xkb.as_config(), kb.repeat_delay, kb.repeat_rate)
            .map_err(|e| format!("keyboard setup failed: {e:?}"))?;
        seat.add_pointer();
        self.extra_seats.push(seat);
        Ok(())
    }

    fn seat_named(&self, name: &str) -> Option<Seat<State>> {
        self.extra_seats.iter().find(|s| s.name() == name).cloned()
    }

    pub fn seat_input(&mut self, name: &str, event: SeatEvent) -> Result<(), String> {
        let seat = self
            .seat_named(name)
            .ok_or_else(|| format!("no seat called {name:?}"))?;
        let pointer = seat.get_pointer().expect("extra seats have a pointer");
        let keyboard = seat.get_keyboard().expect("extra seats have a keyboard");
        let time = InputTime::now();
        let serial = SERIAL_COUNTER.next_serial();
        match event {
            SeatEvent::Motion { x, y } => {
                let location = (x, y).into();
                let under = self.surface_under(location);
                let event = MotionEvent {
                    location,
                    serial,
                    time,
                };
                pointer.motion(self, under, &event);
            }
            SeatEvent::Button { button, pressed } => {
                if pressed {
                    let at = pointer.current_location();
                    let clicked = self
                        .space
                        .element_under(at)
                        .and_then(|(w, _)| w.toplevel().map(|t| t.wl_surface().clone()));
                    if clicked.is_some() && keyboard.current_focus() != clicked {
                        keyboard.set_focus(self, clicked, serial);
                    }
                }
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
            SeatEvent::Focus { window } => {
                let surface = match window {
                    Some(id) => Some(
                        self.windows
                            .get(&agentwm_layout::WindowId(id))
                            .and_then(|w| w.toplevel())
                            .map(|t| t.wl_surface().clone())
                            .ok_or_else(|| format!("no window {id}"))?,
                    ),
                    None => None,
                };
                keyboard.set_focus(self, surface, serial);
            }
        }
        pointer.frame(self);
        Ok(())
    }
}
