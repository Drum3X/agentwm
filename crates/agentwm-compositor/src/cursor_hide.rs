//! Hiding the pointer while the user types or after it stood still, and taking up new cursor
//! settings.

use std::time::Duration;

use smithay::{
    backend::input::{InputBackend, InputEvent, KeyState, KeyboardKeyEvent},
    reexports::calloop::timer::{TimeoutAction, Timer},
};

use crate::state::State;

/// Evdev codes of keys that are held for shortcuts rather than typed.
const MODIFIERS: [u32; 9] = [29, 97, 42, 54, 56, 100, 125, 126, 58];

impl State {
    /// Hides or shows the pointer for a piece of the user's input.
    pub fn pointer_visibility<I: InputBackend>(&mut self, event: &InputEvent<I>) {
        match event {
            InputEvent::Keyboard { event } => {
                let code = event.key_code().raw().saturating_sub(8);
                if self.config.cursor.hide_when_typing
                    && event.state() == KeyState::Pressed
                    && !MODIFIERS.contains(&code)
                {
                    self.hide_pointer();
                }
            }
            InputEvent::PointerMotion { .. }
            | InputEvent::PointerMotionAbsolute { .. }
            | InputEvent::PointerButton { .. }
            | InputEvent::PointerAxis { .. }
            | InputEvent::GestureSwipeBegin { .. }
            | InputEvent::GesturePinchBegin { .. }
            | InputEvent::TabletToolAxis { .. }
            | InputEvent::TabletToolProximity { .. } => {
                self.show_pointer();
            }
            _ => {}
        }
    }

    pub fn hide_pointer(&mut self) {
        if let Some(token) = self.pointer_idle.take() {
            self.loop_handle.remove(token);
        }
        if !self.pointer_hidden {
            self.pointer_hidden = true;
            self.redraw_requested = true;
        }
    }

    /// Shows the pointer and starts counting the time it stands still again.
    pub fn show_pointer(&mut self) {
        if self.pointer_hidden {
            self.pointer_hidden = false;
            self.redraw_requested = true;
        }
        if let Some(token) = self.pointer_idle.take() {
            self.loop_handle.remove(token);
        }
        let after = self.config.cursor.hide_after_ms;
        if after > 0 {
            let timer = Timer::from_duration(Duration::from_millis(after));
            self.pointer_idle = self
                .loop_handle
                .insert_source(timer, |_, _, state| {
                    state.pointer_idle = None;
                    state.hide_pointer();
                    TimeoutAction::Drop
                })
                .ok();
        }
    }

    /// New cursor settings: a new theme or size, and the hiding timer as now set.
    pub fn apply_cursor_settings(&mut self) {
        if let crate::backend::Backend::Tty(tty) = &mut self.backend {
            tty.cursors = crate::cursor::Cursors::new(&self.config.cursor);
        }
        self.show_pointer();
    }
}
