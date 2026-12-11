//! Fullscreen windows: one per workspace, over its whole screen and the panels on it. A
//! window stays fullscreen while it or a window it opened (a dialog) has the workspace's
//! focus; focus going to another window ends it, as with a new window opening there.

use std::collections::HashSet;

use agentwm_layout::{Rect, WindowId};

use crate::state::State;

impl State {
    pub fn set_fullscreen(&mut self, id: WindowId, on: bool) {
        if on {
            let ws = self.workspaces.workspace_of(id);
            let others: Vec<WindowId> = self
                .fullscreen
                .iter()
                .copied()
                .filter(|o| *o != id && ws.is_some() && self.workspaces.workspace_of(*o) == ws)
                .collect();
            for o in others {
                self.fullscreen.remove(&o);
            }
            self.fullscreen.insert(id);
        } else {
            self.fullscreen.remove(&id);
        }
        self.needs_relayout = true;
    }

    pub fn toggle_fullscreen(&mut self, id: WindowId) {
        let on = !self.fullscreen.contains(&id);
        self.set_fullscreen(id, on);
    }

    /// Whether `id` was opened, directly or through others, by `ancestor`.
    fn is_child_of(&self, id: WindowId, ancestor: WindowId) -> bool {
        let mut current = id;
        for _ in 0..16 {
            let Some(parent) = self
                .windows
                .get(&current)
                .and_then(|w| w.toplevel())
                .and_then(|t| t.parent())
            else {
                return false;
            };
            let Some((parent, _)) = self.window_for_surface(&parent) else {
                return false;
            };
            if parent == ancestor {
                return true;
            }
            current = parent;
        }
        false
    }

    /// Gives the fullscreen windows among the placements their whole screen and hides the
    /// other windows of that screen, except their dialogs. Returns the windows shown
    /// fullscreen and fills `fullscreen_screens`.
    pub(crate) fn place_fullscreen(&mut self) -> HashSet<WindowId> {
        let mut shown = Vec::new();
        let candidates: Vec<WindowId> = self.fullscreen.iter().copied().collect();
        for f in candidates {
            if !self.placements.iter().any(|p| p.id == f && p.visible) {
                continue;
            }
            let Some(screen) = self.workspaces.screen_of(f).map(str::to_string) else {
                continue;
            };
            let focus = self.workspaces.focused_on(&screen);
            if focus.is_some_and(|w| w != f && !self.is_child_of(w, f)) {
                self.fullscreen.remove(&f);
                continue;
            }
            let Some(geo) = self
                .space
                .outputs()
                .find(|o| o.name() == screen)
                .and_then(|o| self.space.output_geometry(o))
            else {
                continue;
            };
            shown.push((f, screen, geo));
        }

        let mut hide = HashSet::new();
        for (f, screen, _) in &shown {
            for p in &self.placements {
                if p.id != *f
                    && p.visible
                    && self.workspaces.screen_of(p.id) == Some(screen.as_str())
                    && !self.is_child_of(p.id, *f)
                {
                    hide.insert(p.id);
                }
            }
        }
        for p in &mut self.placements {
            if hide.contains(&p.id) {
                p.visible = false;
            }
            if let Some((_, _, geo)) = shown.iter().find(|(f, _, _)| *f == p.id) {
                p.rect = Rect::new(
                    geo.loc.x as f64,
                    geo.loc.y as f64,
                    geo.size.w as f64,
                    geo.size.h as f64,
                );
            }
        }
        self.fullscreen_screens = shown.iter().map(|(_, s, _)| s.clone()).collect();
        shown.into_iter().map(|(f, _, _)| f).collect()
    }
}
