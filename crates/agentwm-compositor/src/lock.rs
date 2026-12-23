//! Locking the session (ext-session-lock, for hyprlock), noticing when the user is idle
//! (ext-idle-notify, for hypridle) and programs keeping the screen awake (idle-inhibit).
//!
//! While locked, every user screen shows only its lock surface (or black until there is
//! one), the user's keys and pointer go only to the lock surface, and agents cannot reach the
//! user's desktop at all: no questions, no pictures, no input. Agents keep working on their
//! own screens. If the locker dies the session stays locked.

use std::collections::{HashMap, HashSet};

use smithay::{
    output::Output,
    reexports::wayland_server::{
        Resource,
        protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    },
    utils::{Logical, Point},
    wayland::{
        idle_inhibit::IdleInhibitHandler,
        idle_notify::{IdleNotifierHandler, IdleNotifierState},
        session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
    },
};

use crate::state::State;

#[derive(Default)]
pub struct Lock {
    pub locked: bool,
    /// The lock surface of each screen, by screen name.
    surfaces: HashMap<String, LockSurface>,
    /// User's surfaces asking to keep the screen awake.
    inhibitors: HashSet<WlSurface>,
}

impl SessionLockHandler for State {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.lock_manager
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        if self.taken_over().is_some() {
            self.toggle_takeover(true);
        }
        self.preview = None;
        self.drop_questions();
        self.island_let_go();
        self.lock.locked = true;
        self.lock.surfaces.clear();
        self.needs_relayout = true;
        confirmation.lock();
        tracing::info!("session locked");
    }

    fn unlock(&mut self) {
        self.lock.locked = false;
        self.lock.surfaces.clear();
        self.needs_relayout = true;
        tracing::info!("session unlocked");
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        let Some(output) = Output::from_resource(&output) else {
            return;
        };
        let Some(geo) = self.space.output_geometry(&output) else {
            return;
        };
        surface.with_pending_state(|s| {
            s.size = Some((geo.size.w as u32, geo.size.h as u32).into());
        });
        surface.send_configure();
        self.lock.surfaces.insert(output.name(), surface);
        self.needs_relayout = true;
    }
}

impl IdleNotifierHandler for State {
    fn idle_notifier_state(&mut self) -> &mut IdleNotifierState<Self> {
        &mut self.idle_notifier
    }
}

impl IdleInhibitHandler for State {
    fn inhibit(&mut self, surface: WlSurface) {
        // An agent's video player does not keep the user's screen awake.
        if surface
            .client()
            .is_some_and(|c| crate::agents::client_agent(&c).is_none())
        {
            self.lock.inhibitors.insert(surface);
            self.refresh_inhibit();
        }
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.lock.inhibitors.remove(&surface);
        self.refresh_inhibit();
    }
}

impl State {
    pub fn locked(&self) -> bool {
        self.lock.locked
    }

    /// The real user did something: their idle timers start over.
    pub fn user_active(&mut self) {
        let seat = self.seat.clone();
        self.idle_notifier.notify_activity(&seat);
    }

    pub fn refresh_inhibit(&mut self) {
        self.lock.inhibitors.retain(|s| s.is_alive());
        let inhibited = !self.lock.inhibitors.is_empty();
        self.idle_notifier.set_is_inhibited(inhibited);
    }

    /// The lock surface of screen `output`, if its locker has made one yet.
    pub fn lock_surface(&self, output: &Output) -> Option<WlSurface> {
        self.lock
            .surfaces
            .get(&output.name())
            .map(|s| s.wl_surface().clone())
    }

    /// While locked, the lock surface under `pos`, and where it starts.
    pub fn lock_surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.space.output_under(pos).next()?;
        let geo = self.space.output_geometry(output)?;
        Some((self.lock_surface(output)?, geo.loc.to_f64()))
    }

    /// While locked, where the keyboard goes: the lock surface of the focused screen, else any.
    pub fn lock_focus(&self) -> Option<WlSurface> {
        let focused = self.workspaces.focused_screen();
        self.lock
            .surfaces
            .get(focused)
            .or_else(|| self.lock.surfaces.values().next())
            .map(|s| s.wl_surface().clone())
    }
}
