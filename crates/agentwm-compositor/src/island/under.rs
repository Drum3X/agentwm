//! What lies under the island gets nothing of the user's pointer: no motion, no scroll. The
//! window sees the pointer leave onto the island and come back from it, also when the island
//! grows under a resting pointer or shrinks away from it.

use smithay::{
    backend::input::InputTime,
    desktop::PopupPointerGrab,
    input::pointer::MotionEvent,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
};

use crate::state::State;

impl State {
    /// Whether what the user began with a button held goes on (a press in a window, a drag, a
    /// window being moved): it stays with what it began on. An open menu's grab holds nothing.
    pub fn pointer_held(&self) -> bool {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let menu = || {
            pointer
                .with_grab(|_, g| g.is::<PopupPointerGrab<State>>())
                .unwrap_or(false)
        };
        !self.user_buttons.is_empty() || self.drag.is_some() || (pointer.is_grabbed() && !menu())
    }

    /// Whether the island keeps a pointer at `at` (global logical) from what is under it:
    /// wherever it would take a click.
    pub fn island_covers(&self, at: Point<f64, Logical>) -> bool {
        !self.locked()
            && self.taken_over().is_none()
            && self.island_at(at).is_some_and(|(_, _, hit)| hit.is_some())
            && !self.pointer_held()
    }

    /// The surface the user's pointer at `at` reaches: none under the island.
    pub fn users_surface_under(
        &self,
        at: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        (!self.island_covers(at))
            .then(|| self.surface_under(at))
            .flatten()
    }

    /// Tells the windows when the island came under the resting pointer or went from it, or a
    /// button held over it is up. Runs after every dispatch: only compares until that happens.
    pub fn island_recheck(&mut self) {
        if self.locked() || self.taken_over().is_some() || self.switcher_shown() {
            self.island.covering = false;
            return;
        }
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let location = pointer.current_location();
        let covers = self.island_covers(location);
        if covers == self.island.covering || self.pointer_held() {
            return;
        }
        self.island.covering = covers;
        let under = self.users_surface_under(location);
        let event = MotionEvent {
            location,
            serial: SERIAL_COUNTER.next_serial(),
            time: InputTime::now(),
        };
        pointer.motion(self, under, &event);
        pointer.frame(self);
        self.redraw_requested = true;
    }
}
