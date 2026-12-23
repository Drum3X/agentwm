//! Pointer locks and confinement (pointer-constraints) with relative motion, which games and
//! 3D programs use to turn the view with the mouse. A constraint is active only on the window
//! the user's keyboard is in, while the pointer is over it; Smithay lifts it when the pointer
//! leaves.

use smithay::{
    backend::input::InputTime,
    input::pointer::{MotionEvent, RelativeMotionEvent},
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::pointer_constraints::{PointerConstraint, with_pointer_constraint},
};

use crate::state::State;

/// What an active constraint on the surface under the pointer allows.
enum Hold {
    Free,
    Locked,
    Confined(WlSurface, Point<f64, Logical>),
}

impl State {
    fn hold(&self, under: &Option<(WlSurface, Point<f64, Logical>)>) -> Hold {
        let Some((surface, origin)) = under else {
            return Hold::Free;
        };
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        with_pointer_constraint(surface, &pointer, |c| match c.as_deref() {
            Some(c) if c.is_active() => match c {
                PointerConstraint::Locked(_) => Hold::Locked,
                PointerConstraint::Confined(_) => Hold::Confined(surface.clone(), *origin),
            },
            _ => Hold::Free,
        })
    }

    /// The user's pointer moved by `delta` (and `raw` before acceleration): tells programs
    /// that read relative motion, then moves the pointer unless a constraint holds it.
    pub fn relative_pointer_motion(
        &mut self,
        delta: Point<f64, Logical>,
        raw: Point<f64, Logical>,
        time: InputTime,
    ) {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let from = pointer.current_location();
        let under = self.users_surface_under(from);
        let hold = self.hold(&under);
        pointer.relative_motion(
            self,
            under,
            &RelativeMotionEvent {
                delta,
                delta_unaccel: raw,
                time,
            },
        );
        let to = from + delta;
        let (x, y) = self.clamp_to_outputs((from.x, from.y), (to.x, to.y));
        let to: Point<f64, Logical> = (x, y).into();
        match hold {
            Hold::Locked => {
                // A program holds the pointer: the island no longer has it.
                if crate::input::may_grant(self.synthetic_input, self.backend_kind) {
                    self.island_let_go();
                }
                pointer.frame(self);
                return;
            }
            Hold::Confined(surface, origin) => {
                let inside = self.surface_under(to).is_some_and(|(s, _)| s == surface)
                    && with_pointer_constraint(&surface, &pointer, |c| {
                        c.and_then(|c| c.region().cloned())
                            .is_none_or(|r| r.contains((to - origin).to_i32_round()))
                    });
                if !inside {
                    pointer.frame(self);
                    return;
                }
            }
            Hold::Free => {}
        }
        self.pointer_motion(to, time);
        self.activate_constraint();
    }

    /// Activates the constraint of the surface under the user's pointer, if its program has
    /// the keyboard and the pointer is in the constraint's region.
    pub fn activate_constraint(&mut self) {
        if self.taken_over().is_some() {
            return;
        }
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let at = pointer.current_location();
        let Some((surface, origin)) = self.users_surface_under(at) else {
            return;
        };
        let focused = keyboard
            .current_focus()
            .is_some_and(|f| f.client().is_some() && f.client() == surface.client());
        if !focused {
            return;
        }
        let wanted = with_pointer_constraint(&surface, &pointer, |c| {
            c.is_some_and(|c| {
                !c.is_active()
                    && c.region()
                        .is_none_or(|r| r.contains((at - origin).to_i32_round()))
            })
        });
        if !wanted {
            return;
        }
        // A window that opened under a resting pointer was never entered. Locked, the pointer
        // would never enter it later either, and relative motion goes only where it entered.
        if pointer.current_focus().as_ref() != Some(&surface) {
            if self.drag.is_some() || self.switcher_shown() {
                return;
            }
            pointer.motion(
                self,
                Some((surface.clone(), origin)),
                &MotionEvent {
                    location: at,
                    serial: SERIAL_COUNTER.next_serial(),
                    time: InputTime::now(),
                },
            );
            pointer.frame(self);
            // A grab may keep the pointer elsewhere.
            if pointer.current_focus().as_ref() != Some(&surface) {
                return;
            }
        }
        with_pointer_constraint(&surface, &pointer, |c| {
            if let Some(c) = c {
                c.activate();
            }
        });
    }
}

impl State {
    /// Lifts the constraint under the pointer when the keyboard went to another program.
    pub fn release_constraint(
        &mut self,
        focused: Option<&smithay::reexports::wayland_server::Client>,
    ) {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let Some((surface, _)) = self.surface_under(pointer.current_location()) else {
            return;
        };
        if surface.client().as_ref() == focused {
            return;
        }
        with_pointer_constraint(&surface, &pointer, |c| {
            if let Some(c) = c {
                c.deactivate();
            }
        });
    }
}
