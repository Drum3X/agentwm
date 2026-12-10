//! The floating layout. Its windows live on the workspace's floating layer, where they move
//! and resize freely; the tiled part of the workspace stays empty.

use crate::{Command, Layout, Placement, Rect, Settings, WindowId};

#[derive(Debug, Clone, Default)]
pub struct Floating;

impl Layout for Floating {
    fn add_window(&mut self, _: WindowId) {}

    fn remove_window(&mut self, _: WindowId) -> bool {
        false
    }

    fn focused(&self) -> Option<WindowId> {
        None
    }

    fn focus_window(&mut self, _: WindowId) -> bool {
        false
    }

    fn windows(&self) -> Vec<WindowId> {
        Vec::new()
    }

    fn apply(&mut self, _: Command) -> bool {
        false
    }

    fn arrange(&mut self, _: Rect) -> Vec<Placement> {
        Vec::new()
    }

    fn set_settings(&mut self, _: Settings) {}

    fn reorder(&mut self, _: &[WindowId]) {}

    fn swap_windows(&mut self, _: WindowId, _: WindowId) -> bool {
        false
    }
}
