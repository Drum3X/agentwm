//! Turning the screens off until the user does something, as niri's power-off-monitors.
//! While they are off nothing is drawn and programs get a frame callback about once a second.

use crate::state::State;

impl State {
    pub fn power_off_monitors(&mut self) {
        if self.monitors_off {
            return;
        }
        self.monitors_off = true;
        self.tty_clear_screens();
    }

    /// Called for the user's own input that should light the screens again: a key or button
    /// press, pointer movement, scrolling, the start of a gesture or a touch. Key releases are
    /// left out, or letting go of the key that turned them off would turn them on again.
    ///
    /// True when that is all this input may do: a question or a handed-over step is up, and
    /// nobody could see it.
    pub fn wake_monitors(&mut self) -> bool {
        if !self.monitors_off {
            return false;
        }
        self.monitors_off = false;
        self.tty_wake_screens();
        self.needs_relayout = true;
        self.redraw_requested = true;
        self.settle_again(true);
        self.banner_shown()
    }
}
