//! The set of workspaces. Every screen has its own list of workspaces and shows one of them;
//! switching workspaces changes only the focused screen. The lists are dynamic, as in niri:
//! the last workspace of every screen is always empty, and an empty workspace that is neither
//! shown nor last goes away. A window belongs to exactly one workspace.
//!
//! When a screen goes away its workspaces move, whole, to the focused screen, and they go back
//! when it returns.
//!
//! Agent screens (see [`Workspaces::add_agent_screen`]) have workspaces like any other screen,
//! but the user's focus never goes there: focusing a window on one shows it on that screen and
//! leaves the focused screen alone. Commands reach them only through [`Workspaces::apply_on`].

use std::collections::HashMap;

use crate::{
    Command, Layout, LayoutKind, MinSizes, Placement, Rect, Settings, WindowId, Workspace,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTarget {
    /// Zero-based index on the focused screen; past the end means the last (empty) one.
    Index(usize),
    Next,
    Previous,
}

/// Stays the same while a workspace exists, wherever it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WorkspaceId(pub u64);

/// One workspace as seen from outside, for IPC and panels.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceSummary {
    pub id: WorkspaceId,
    pub screen: String,
    /// Zero-based position on its screen.
    pub index: usize,
    pub kind: LayoutKind,
    pub windows: Vec<WindowId>,
    pub focused: Option<WindowId>,
    /// Shown on its screen.
    pub active: bool,
}

/// Screen name used until the compositor reports real ones.
const PLACEHOLDER: &str = "";

struct Entry {
    id: WorkspaceId,
    ws: Workspace,
    /// The screen it lived on before that screen went away, to send it back.
    origin: Option<String>,
}

struct Screen {
    name: String,
    on: bool,
    agent: bool,
    list: Vec<Entry>,
    /// Index into `list` of the shown workspace.
    active: usize,
}

pub struct Workspaces {
    /// Every screen seen so far. Disconnected ones have no workspaces.
    screens: Vec<Screen>,
    /// Index into `screens`; always a connected one.
    focused_screen: usize,
    home: HashMap<WindowId, WorkspaceId>,
    next_id: u64,
    default: LayoutKind,
    layouts: Vec<LayoutKind>,
    /// Layouts the user's screens may use, in the order next-layout steps through them.
    /// Agent screens may use every layout.
    enabled: Vec<LayoutKind>,
    /// Starting layout of every workspace on an agent screen.
    agent_layout: LayoutKind,
    settings: Settings,
    mins: MinSizes,
}

impl Workspaces {
    /// `layouts[i]` is the starting layout of a workspace made at position `i` on its screen;
    /// missing entries use `default`.
    pub fn new(default: LayoutKind, layouts: Vec<LayoutKind>, settings: Settings) -> Self {
        let mut w = Self {
            screens: vec![Screen {
                name: PLACEHOLDER.to_string(),
                on: true,
                agent: false,
                list: Vec::new(),
                active: 0,
            }],
            focused_screen: 0,
            home: HashMap::new(),
            next_id: 1,
            default,
            layouts,
            enabled: LayoutKind::ALL.to_vec(),
            agent_layout: default,
            settings,
            mins: MinSizes::new(),
        };
        w.tidy();
        w
    }

    fn make(&mut self, index: usize, agent: bool) -> Entry {
        let kind = if agent {
            self.agent_layout
        } else {
            self.layouts.get(index).copied().unwrap_or(self.default)
        };
        let id = WorkspaceId(self.next_id);
        self.next_id += 1;
        Entry {
            id,
            ws: Workspace::new(kind, self.settings.clone()),
            origin: None,
        }
    }

    fn locate(&self, ws: WorkspaceId) -> Option<(usize, usize)> {
        self.screens
            .iter()
            .enumerate()
            .find_map(|(s, screen)| screen.list.iter().position(|e| e.id == ws).map(|i| (s, i)))
    }

    fn entry_of(&self, id: WindowId) -> Option<&Entry> {
        let (s, i) = self.locate(*self.home.get(&id)?)?;
        Some(&self.screens[s].list[i])
    }

    fn entry_of_mut(&mut self, id: WindowId) -> Option<&mut Entry> {
        let (s, i) = self.locate(*self.home.get(&id)?)?;
        Some(&mut self.screens[s].list[i])
    }

    fn fscreen(&self) -> &Screen {
        &self.screens[self.focused_screen]
    }

    /// Workspaces on the focused screen.
    pub fn count(&self) -> usize {
        self.fscreen().list.len()
    }

    /// Position of the shown workspace on the focused screen.
    pub fn active(&self) -> usize {
        self.fscreen().active
    }

    pub fn active_id(&self) -> WorkspaceId {
        let screen = self.fscreen();
        screen.list[screen.active].id
    }

    /// The workspace at `index` on the focused screen.
    pub fn id_at(&self, index: usize) -> Option<WorkspaceId> {
        self.fscreen().list.get(index).map(|e| e.id)
    }

    /// Names of the connected screens.
    pub fn screens(&self) -> Vec<&str> {
        self.screens
            .iter()
            .filter(|s| s.on)
            .map(|s| s.name.as_str())
            .collect()
    }

    pub fn focused_screen(&self) -> &str {
        &self.fscreen().name
    }

    fn screen_index(&self, name: &str) -> Option<usize> {
        self.screens.iter().position(|s| s.on && s.name == name)
    }

    /// The shown workspace of the focused screen.
    pub fn current(&self) -> &Workspace {
        let screen = self.fscreen();
        &screen.list[screen.active].ws
    }

    fn current_mut(&mut self) -> &mut Workspace {
        let screen = &mut self.screens[self.focused_screen];
        &mut screen.list[screen.active].ws
    }

    /// Workspace `index` on `screen`.
    pub fn get(&self, index: usize, screen: &str) -> Option<&Workspace> {
        let s = self.screen_index(screen)?;
        self.screens[s].list.get(index).map(|e| &e.ws)
    }

    pub fn workspace_of(&self, id: WindowId) -> Option<WorkspaceId> {
        self.home.get(&id).copied()
    }

    /// The screen a workspace is on and its position there.
    pub fn position_of(&self, ws: WorkspaceId) -> Option<(&str, usize)> {
        let (s, i) = self.locate(ws)?;
        Some((self.screens[s].name.as_str(), i))
    }

    pub fn screen_of(&self, id: WindowId) -> Option<&str> {
        let (s, _) = self.locate(*self.home.get(&id)?)?;
        Some(&self.screens[s].name)
    }

    /// Whether a workspace is the one shown on its screen.
    pub fn is_shown(&self, ws: WorkspaceId) -> bool {
        self.locate(ws)
            .is_some_and(|(s, i)| self.screens[s].active == i)
    }

    pub fn windows_of(&self, ws: WorkspaceId) -> Vec<WindowId> {
        self.locate(ws)
            .map(|(s, i)| self.screens[s].list[i].ws.windows())
            .unwrap_or_default()
    }

    pub fn set_defaults(&mut self, default: LayoutKind, layouts: Vec<LayoutKind>) {
        self.default = default;
        self.layouts = layouts;
    }

    /// Limits the user's screens to `enabled` (every layout when empty); a workspace showing
    /// another layout switches to the default one.
    pub fn set_enabled_layouts(&mut self, enabled: Vec<LayoutKind>) {
        self.enabled = if enabled.is_empty() {
            LayoutKind::ALL.to_vec()
        } else {
            enabled
        };
        let fallback = if self.enabled.contains(&self.default) {
            self.default
        } else {
            self.enabled[0]
        };
        for screen in self.screens.iter_mut().filter(|s| !s.agent) {
            for e in &mut screen.list {
                if !self.enabled.contains(&e.ws.kind()) {
                    e.ws.set_layout(fallback);
                }
            }
        }
    }

    pub fn enabled_layouts(&self) -> &[LayoutKind] {
        &self.enabled
    }

    /// Starting layout of workspaces made on agent screens from now on.
    pub fn set_agent_layout(&mut self, kind: LayoutKind) {
        self.agent_layout = kind;
    }

    /// Takes workspace `i` out of screen `s`, keeping the same workspace shown when it stays.
    fn take_entry(&mut self, s: usize, i: usize) -> Entry {
        let screen = &mut self.screens[s];
        let entry = screen.list.remove(i);
        if i < screen.active {
            screen.active -= 1;
        }
        screen.active = screen.active.min(screen.list.len().saturating_sub(1));
        entry
    }

    /// Puts a workspace on screen `s` just before its trailing empty one and returns its
    /// position.
    fn insert_entry(&mut self, s: usize, entry: Entry) -> usize {
        let screen = &mut self.screens[s];
        let at = screen.list.len().saturating_sub(1);
        screen.list.insert(at, entry);
        if screen.list.len() > 1 && at <= screen.active {
            screen.active += 1;
        }
        at
    }

    /// Keeps the invariants that need no decision: every connected screen has workspaces and
    /// ends with an empty one, and the shown index is in range.
    fn tidy(&mut self) {
        for s in 0..self.screens.len() {
            if !self.screens[s].on {
                continue;
            }
            let last_empty = self.screens[s]
                .list
                .last()
                .is_some_and(|e| e.ws.windows().is_empty());
            if !last_empty {
                let index = self.screens[s].list.len();
                let entry = self.make(index, self.screens[s].agent);
                self.screens[s].list.push(entry);
            }
            let screen = &mut self.screens[s];
            screen.active = screen.active.min(screen.list.len() - 1);
        }
    }

    /// Drops empty workspaces that are neither shown nor last.
    pub fn clean_up(&mut self) {
        for screen in self.screens.iter_mut().filter(|s| s.on) {
            let shown = screen.list[screen.active].id;
            let last = screen.list.len() - 1;
            let mut i = 0;
            screen.list.retain(|e| {
                let keep = i == last || e.id == shown || !e.ws.windows().is_empty();
                i += 1;
                keep
            });
            screen.active = screen.list.iter().position(|e| e.id == shown).unwrap_or(0);
        }
        self.tidy();
    }

    /// Tells which screens are connected, in order. Workspaces of screens that went away move
    /// to the focused screen (or the first one); workspaces that were moved away from a screen
    /// that is back return to it. An empty list is ignored: workspaces need somewhere to be.
    pub fn set_screens(&mut self, names: &[&str]) {
        let names: Vec<&str> = names
            .iter()
            .copied()
            .filter(|n| !self.is_agent_screen(n))
            .collect();
        if names.is_empty() {
            return;
        }
        for name in &names {
            if !self.screens.iter().any(|s| s.name == *name) {
                self.screens.push(Screen {
                    name: name.to_string(),
                    on: false,
                    agent: false,
                    list: Vec::new(),
                    active: 0,
                });
            }
        }
        let was_on: Vec<bool> = self.screens.iter().map(|s| s.on).collect();
        for screen in self.screens.iter_mut().filter(|s| !s.agent) {
            screen.on = names.contains(&screen.name.as_str());
        }
        if !self.screens[self.focused_screen].on {
            self.focused_screen = self
                .screens
                .iter()
                .position(|s| s.on && !s.agent)
                .expect("names is not empty");
        }
        self.tidy();

        let target = self.focused_screen;
        for (s, &was) in was_on.iter().enumerate() {
            if !was || self.screens[s].on {
                continue;
            }
            let name = self.screens[s].name.clone();
            let shown = self.screens[s]
                .list
                .get(self.screens[s].active)
                .map(|e| e.id);
            let moved: Vec<Entry> = std::mem::take(&mut self.screens[s].list)
                .into_iter()
                .filter(|e| !e.ws.windows().is_empty())
                .collect();
            for mut entry in moved {
                if entry.origin.is_none() && name != PLACEHOLDER {
                    entry.origin = Some(name.clone());
                }
                let id = entry.id;
                let at = self.insert_entry(target, entry);
                // The screen that was the only one (the placeholder at start) hands over
                // what it showed.
                if name == PLACEHOLDER && Some(id) == shown {
                    self.screens[target].active = at;
                }
            }
        }

        for (s, &was) in was_on.iter().enumerate() {
            if was || !self.screens[s].on {
                continue;
            }
            let name = self.screens[s].name.clone();
            let returning: Vec<WorkspaceId> = self
                .screens
                .iter()
                .flat_map(|sc| &sc.list)
                .filter(|e| e.origin.as_deref() == Some(name.as_str()))
                .map(|e| e.id)
                .collect();
            for ws in returning {
                let Some((from, i)) = self.locate(ws) else {
                    continue;
                };
                let mut entry = self.take_entry(from, i);
                entry.origin = None;
                self.insert_entry(s, entry);
            }
        }
        self.tidy();
        self.clean_up();
    }

    fn resolve(&self, target: WorkspaceTarget) -> Option<usize> {
        let screen = self.fscreen();
        let last = screen.list.len() - 1;
        match target {
            WorkspaceTarget::Index(i) => Some(i.min(last)),
            WorkspaceTarget::Next => (screen.active < last).then_some(screen.active + 1),
            WorkspaceTarget::Previous => screen.active.checked_sub(1),
        }
    }

    /// Shows another workspace on the focused screen and drops the one left if it is empty.
    pub fn switch_to(&mut self, target: WorkspaceTarget) -> bool {
        let changed = self.peek_to(target);
        if changed {
            self.clean_up();
        }
        changed
    }

    /// Shows another workspace on the focused screen without dropping the one left, for a
    /// switch that may still be taken back (a touchpad swipe). Call `clean_up` after.
    pub fn peek_to(&mut self, target: WorkspaceTarget) -> bool {
        match self.resolve(target) {
            Some(i) if i != self.fscreen().active => {
                self.screens[self.focused_screen].active = i;
                true
            }
            _ => false,
        }
    }

    /// Moves a window to workspace `ws`, keeping whether it floats.
    fn move_window(&mut self, id: WindowId, ws: WorkspaceId) -> bool {
        let Some(from) = self.home.get(&id).copied() else {
            return false;
        };
        if from == ws {
            return false;
        }
        let (Some((fs, fi)), Some((ts, ti))) = (self.locate(from), self.locate(ws)) else {
            return false;
        };
        let Some(t) = self.screens[fs].list[fi].ws.take(id) else {
            return false;
        };
        self.screens[ts].list[ti].ws.put(id, t);
        self.home.insert(id, ws);
        self.tidy();
        true
    }

    /// Sends the focused window to another workspace on the same screen, where it becomes the
    /// focused window. The view stays on the current workspace.
    pub fn move_focused_to(&mut self, target: WorkspaceTarget) -> bool {
        let Some(i) = self.resolve(target).filter(|i| *i != self.active()) else {
            return false;
        };
        let Some(id) = self.current().focused() else {
            return false;
        };
        let to = self.fscreen().list[i].id;
        self.move_window(id, to)
    }

    /// Makes `screen` the one that keyboard focus and new windows go to.
    pub fn focus_screen(&mut self, screen: &str) -> bool {
        match self.screen_index(screen) {
            Some(s) if s != self.focused_screen && !self.screens[s].agent => {
                self.focused_screen = s;
                true
            }
            _ => false,
        }
    }

    /// Moves the focused window to the shown workspace of `screen` and follows it there.
    pub fn move_focused_to_screen(&mut self, screen: &str) -> bool {
        let Some(s) = self
            .screen_index(screen)
            .filter(|s| *s != self.focused_screen && !self.screens[*s].agent)
        else {
            return false;
        };
        let Some(id) = self.current().focused() else {
            return false;
        };
        let to = self.screens[s].list[self.screens[s].active].id;
        if !self.move_window(id, to) {
            return false;
        }
        self.focused_screen = s;
        self.current_mut().focus_window(id);
        true
    }

    /// Moves the shown workspace of the focused screen to `screen`, where it is shown, and
    /// follows it. An empty workspace stays where it is.
    pub fn move_workspace_to_screen(&mut self, screen: &str) -> bool {
        let Some(to) = self
            .screen_index(screen)
            .filter(|s| *s != self.focused_screen && !self.screens[*s].agent)
        else {
            return false;
        };
        if self.current().windows().is_empty() {
            return false;
        }
        let from = self.focused_screen;
        let mut entry = self.take_entry(from, self.screens[from].active);
        entry.origin = None;
        let at = self.insert_entry(to, entry);
        self.screens[to].active = at;
        self.focused_screen = to;
        self.tidy();
        self.clean_up();
        true
    }

    /// Adds a window to workspace `index` of the focused screen (the shown one when not
    /// given; past the end means the last, empty one, or a new one after it when that one is
    /// shown), floating with the given size when `floating` is set. A zero size lets the
    /// client choose.
    pub fn add_window_to(
        &mut self,
        index: Option<usize>,
        id: WindowId,
        floating: Option<(f64, f64)>,
    ) {
        self.add_at(self.focused_screen, index, id, floating);
    }

    /// [`Workspaces::add_window_to`] on a given screen, which stays as focused as it was.
    /// False when there is no such screen.
    pub fn add_window_on(
        &mut self,
        screen: &str,
        index: Option<usize>,
        id: WindowId,
        floating: Option<(f64, f64)>,
    ) -> bool {
        let Some(s) = self.screen_index(screen) else {
            return false;
        };
        self.add_at(s, index, id, floating);
        true
    }

    fn add_at(
        &mut self,
        s: usize,
        index: Option<usize>,
        id: WindowId,
        floating: Option<(f64, f64)>,
    ) {
        let screen = &self.screens[s];
        let last = screen.list.len() - 1;
        let i = match index {
            None => screen.active,
            Some(i) if i > last && last == screen.active => {
                let entry = self.make(last + 1, self.screens[s].agent);
                self.screens[s].list.push(entry);
                last + 1
            }
            Some(i) => i.min(last),
        };
        let entry = &mut self.screens[s].list[i];
        match floating {
            Some((w, h)) => entry.ws.add_floating(id, w, h),
            None => entry.ws.add_window(id),
        }
        self.home.insert(id, entry.id);
        self.tidy();
    }

    /// Adds a screen that only an agent uses. It is never focused: see the module docs.
    pub fn add_agent_screen(&mut self, name: &str) -> bool {
        if self.screens.iter().any(|s| s.name == name) {
            return false;
        }
        self.screens.push(Screen {
            name: name.to_string(),
            on: true,
            agent: true,
            list: Vec::new(),
            active: 0,
        });
        self.tidy();
        true
    }

    pub fn is_agent_screen(&self, name: &str) -> bool {
        self.screens.iter().any(|s| s.agent && s.name == name)
    }

    /// Runs a command on `screen` as if it were focused, leaving the focused screen as it is.
    pub fn apply_on(&mut self, screen: &str, cmd: Command) -> bool {
        let Some(s) = self.screen_index(screen) else {
            return false;
        };
        let focused = std::mem::replace(&mut self.focused_screen, s);
        let changed = self.apply(cmd);
        self.focused_screen = focused;
        changed
    }

    /// The focused window of the shown workspace of `screen`.
    pub fn focused_on(&self, screen: &str) -> Option<WindowId> {
        let s = self.screen_index(screen)?;
        let screen = &self.screens[s];
        screen.list[screen.active].ws.focused()
    }

    /// Adds a window on the shown workspace of the focused screen and focuses it.
    pub fn add_window(&mut self, id: WindowId) {
        self.add_window_to(None, id, None);
    }

    pub fn is_floating(&self, id: WindowId) -> bool {
        self.entry_of(id).is_some_and(|e| e.ws.is_floating(id))
    }

    pub fn begin_change(&mut self) {
        self.current_mut().begin_change();
    }

    pub fn end_change(&mut self, changed: bool) {
        self.current_mut().end_change(changed);
    }

    pub fn float_tiled(&mut self, id: WindowId, w: f64, h: f64) -> bool {
        self.entry_of_mut(id)
            .is_some_and(|e| e.ws.float_tiled(id, w, h))
    }

    pub fn set_floating_size(&mut self, id: WindowId, w: f64, h: f64) -> bool {
        self.entry_of_mut(id)
            .is_some_and(|e| e.ws.set_floating_size(id, w, h))
    }

    pub fn set_floating_rect(&mut self, id: WindowId, rect: Rect) -> bool {
        self.entry_of_mut(id)
            .is_some_and(|e| e.ws.set_floating_rect(id, rect))
    }

    /// Every workspace of every connected screen, screens in order, for IPC.
    pub fn summary(&self) -> Vec<WorkspaceSummary> {
        self.screens
            .iter()
            .filter(|s| s.on)
            .flat_map(|s| {
                s.list
                    .iter()
                    .enumerate()
                    .map(move |(i, e)| WorkspaceSummary {
                        id: e.id,
                        screen: s.name.clone(),
                        index: i,
                        kind: e.ws.kind(),
                        windows: e.ws.windows(),
                        focused: e.ws.focused(),
                        active: i == s.active,
                    })
            })
            .collect()
    }

    /// Records the smallest size a window accepts; returns true when it changed.
    pub fn set_min_size(&mut self, id: WindowId, w: f64, h: f64) -> bool {
        let size = (w.max(0.0), h.max(0.0));
        if size == (0.0, 0.0) {
            return self.mins.remove(&id).is_some();
        }
        self.mins.insert(id, size) != Some(size)
    }

    pub fn remove_window(&mut self, id: WindowId) -> bool {
        self.mins.remove(&id);
        let removed = self
            .entry_of_mut(id)
            .is_some_and(|e| e.ws.remove_window(id));
        self.home.remove(&id);
        if removed {
            self.clean_up();
        }
        removed
    }

    /// The focused window of the focused screen.
    pub fn focused(&self) -> Option<WindowId> {
        self.current().focused()
    }

    /// Focusing a window on another workspace or screen switches to it. On an agent screen
    /// only that screen switches; the focused screen stays.
    pub fn focus_window(&mut self, id: WindowId) -> bool {
        let Some((s, i)) = self.home.get(&id).and_then(|ws| self.locate(*ws)) else {
            return false;
        };
        let agent = self.screens[s].agent;
        let moved = (!agent && self.focused_screen != s) || self.screens[s].active != i;
        if !agent {
            self.focused_screen = s;
        }
        self.screens[s].active = i;
        if moved {
            self.clean_up();
        }
        let screen = &mut self.screens[s];
        screen.list[screen.active].ws.focus_window(id)
    }

    /// Windows of the shown workspace of every connected screen.
    pub fn windows(&self) -> Vec<WindowId> {
        self.screens
            .iter()
            .filter(|s| s.on)
            .flat_map(|s| s.list[s.active].ws.windows())
            .collect()
    }

    /// Runs a command; layout commands go to the focused screen.
    pub fn apply(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::FocusWorkspace(t) => self.switch_to(t),
            Command::MoveToWorkspace(t) => self.move_focused_to(t),
            Command::SetLayout(kind) if !self.layout_allowed(kind) => false,
            Command::CycleLayout(step) if !self.fscreen().agent => {
                let list = &self.enabled;
                let n = list.len() as isize;
                let next = match list.iter().position(|k| *k == self.current().kind()) {
                    Some(i) => list[(i as isize + step).rem_euclid(n) as usize],
                    None if step < 0 => list[list.len() - 1],
                    None => list[0],
                };
                self.current_mut().apply(Command::SetLayout(next))
            }
            _ => self.current_mut().apply(cmd),
        }
    }

    fn layout_allowed(&self, kind: LayoutKind) -> bool {
        self.fscreen().agent || self.enabled.contains(&kind)
    }

    /// Places the windows of the shown workspace of each screen in `areas`.
    pub fn arrange(&mut self, areas: &[(&str, Rect)]) -> Vec<Placement> {
        let mut out = Vec::new();
        for (name, area) in areas {
            if let Some(s) = self.screen_index(name) {
                let screen = &mut self.screens[s];
                let ws = &mut screen.list[screen.active].ws;
                ws.set_min_sizes(&self.mins);
                out.extend(ws.arrange(*area));
            }
        }
        out
    }

    pub fn set_settings(&mut self, settings: Settings) {
        for screen in &mut self.screens {
            for e in &mut screen.list {
                e.ws.set_settings(settings.clone());
            }
        }
        self.settings = settings;
    }

    pub fn reorder(&mut self, order: &[WindowId]) {
        self.current_mut().reorder(order);
    }

    /// Swaps two windows of the same workspace.
    pub fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        match (self.home.get(&a), self.home.get(&b)) {
            (Some(wa), Some(wb)) if wa == wb => self
                .entry_of_mut(a)
                .is_some_and(|e| e.ws.swap_windows(a, b)),
            _ => false,
        }
    }

    pub fn end_resize(&mut self) {
        self.current_mut().end_resize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use WorkspaceTarget::*;

    fn ws() -> Workspaces {
        Workspaces::new(
            LayoutKind::Scrolling,
            vec![LayoutKind::Scrolling, LayoutKind::Master],
            Settings::default(),
        )
    }

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 800.0,
        h: 600.0,
    };

    fn arrange(w: &mut Workspaces) -> Vec<Placement> {
        w.arrange(&[(PLACEHOLDER, AREA)])
    }

    fn sizes(w: &Workspaces) -> Vec<usize> {
        w.summary().iter().map(|s| s.windows.len()).collect()
    }

    #[test]
    fn a_floating_window_is_never_placed_smaller_than_its_client_accepts() {
        let mut w = Workspaces::new(
            LayoutKind::Floating,
            vec![LayoutKind::Floating],
            Settings::default(),
        );
        w.add_window(WindowId(1));
        w.set_min_size(WindowId(1), 360.0, 240.0);
        arrange(&mut w);
        assert!(w.set_floating_rect(WindowId(1), Rect::new(100.0, 80.0, 120.0, 90.0)));
        let placed = arrange(&mut w)
            .into_iter()
            .find(|p| p.id == WindowId(1))
            .unwrap();
        assert_eq!(placed.rect, Rect::new(100.0, 80.0, 360.0, 240.0));
        assert!(w.apply(Command::AdjustWidth(-0.5)));
        let placed = arrange(&mut w)
            .into_iter()
            .find(|p| p.id == WindowId(1))
            .unwrap();
        assert!(
            placed.rect.w >= 360.0 && placed.rect.h >= 240.0,
            "{placed:?}"
        );
    }

    #[test]
    fn a_floating_window_keeps_its_place_on_the_workspace_it_is_sent_to() {
        let rect_of = |w: &mut Workspaces, id| {
            arrange(w)
                .into_iter()
                .find(|p| p.id == id && p.visible)
                .map(|p| p.rect)
        };
        for layouts in [
            vec![LayoutKind::Scrolling],
            vec![LayoutKind::Floating],
            vec![
                LayoutKind::Floating,
                LayoutKind::Scrolling,
                LayoutKind::Floating,
            ],
        ] {
            let mut w = Workspaces::new(layouts[0], layouts.clone(), Settings::default());
            w.add_window(WindowId(1));
            w.add_window(WindowId(2));
            if layouts[0] != LayoutKind::Floating {
                assert!(w.apply(Command::ToggleFloating));
            }
            arrange(&mut w);
            let placed = Rect::new(130.0, 90.0, 300.0, 200.0);
            assert!(w.set_floating_rect(WindowId(2), placed));
            assert_eq!(rect_of(&mut w, WindowId(2)), Some(placed));
            for _ in 1..layouts.len().max(2) {
                assert!(w.apply(Command::MoveToWorkspace(Next)));
                assert!(w.switch_to(Next));
                if w.current().kind() == LayoutKind::Floating || layouts.len() == 1 {
                    assert_eq!(rect_of(&mut w, WindowId(2)), Some(placed), "{layouts:?}");
                }
            }
        }
    }

    #[test]
    fn a_window_keeps_its_width_on_the_workspace_it_is_sent_to() {
        let width_of = |w: &mut Workspaces, id| {
            arrange(w)
                .into_iter()
                .find(|p| p.id == id && p.visible)
                .map(|p| p.rect.w)
        };
        for widen in [Command::ToggleFullWidth, Command::AdjustWidth(0.2)] {
            let mut w = Workspaces::new(
                LayoutKind::Scrolling,
                vec![LayoutKind::Scrolling],
                Settings::default(),
            );
            w.add_window(WindowId(1));
            assert!(w.apply(widen));
            let before = width_of(&mut w, WindowId(1)).unwrap();
            assert!(w.apply(Command::MoveToWorkspace(Next)));
            assert!(w.switch_to(Next));
            assert_eq!(
                width_of(&mut w, WindowId(1)),
                Some(before),
                "after {widen:?}"
            );
        }
    }

    #[test]
    fn there_is_always_one_empty_workspace_at_the_end() {
        let mut w = ws();
        assert_eq!(w.count(), 1);
        w.add_window(WindowId(1));
        assert_eq!(sizes(&w), vec![1, 0]);
        assert!(w.switch_to(Next));
        assert!(!w.switch_to(Next));
        assert_eq!(w.current().kind(), LayoutKind::Master);
        w.add_window(WindowId(2));
        assert_eq!(sizes(&w), vec![1, 1, 0]);
        assert!(w.switch_to(Index(9)));
        assert_eq!(w.active(), 2);
    }

    #[test]
    fn an_empty_workspace_goes_away_when_left() {
        let mut w = ws();
        w.add_window(WindowId(1));
        w.switch_to(Next);
        w.add_window(WindowId(2));
        w.switch_to(Index(0));
        assert!(w.remove_window(WindowId(1)));
        assert_eq!(sizes(&w), vec![0, 1, 0], "the shown one stays while shown");
        assert!(w.switch_to(Next));
        assert_eq!(sizes(&w), vec![1, 0]);
        assert_eq!(w.active(), 0);
        assert_eq!(w.focused(), Some(WindowId(2)));
    }

    #[test]
    fn each_workspace_keeps_its_windows_and_layout() {
        let mut w = ws();
        w.add_window(WindowId(1));
        w.add_window(WindowId(2));
        assert!(w.switch_to(Next));
        assert_eq!(w.focused(), None);
        assert!(arrange(&mut w).is_empty());
        w.add_window(WindowId(3));
        w.apply(Command::SetLayout(LayoutKind::Monocle));
        assert!(w.switch_to(Previous));
        assert_eq!(w.windows(), vec![WindowId(1), WindowId(2)]);
        assert_eq!(w.focused(), Some(WindowId(2)));
        assert_eq!(w.get(1, "").unwrap().kind(), LayoutKind::Monocle);
        assert!(!w.switch_to(Previous));
        assert!(!w.switch_to(Index(0)));
    }

    #[test]
    fn moving_a_window_keeps_the_view() {
        let mut w = ws();
        w.add_window(WindowId(1));
        w.add_window(WindowId(2));
        assert!(w.move_focused_to(Next));
        assert_eq!(w.active(), 0);
        assert_eq!(w.windows(), vec![WindowId(1)]);
        assert_eq!(w.focused(), Some(WindowId(1)));
        let second = w.workspace_of(WindowId(2)).unwrap();
        assert_eq!(w.position_of(second), Some(("", 1)));
        assert_eq!(sizes(&w), vec![1, 1, 0]);
        assert!(!w.move_focused_to(Index(0)));
        assert!(w.focus_window(WindowId(2)));
        assert_eq!(w.active(), 1);
        assert!(w.remove_window(WindowId(2)));
        assert!(!w.remove_window(WindowId(2)));
        assert_eq!(w.focused(), None);
    }

    #[test]
    fn every_screen_has_its_own_workspaces() {
        let mut w = ws();
        w.set_screens(&["eDP-1", "HDMI-A-1"]);
        assert_eq!(w.focused_screen(), "eDP-1");
        w.add_window(WindowId(1));
        assert!(w.focus_screen("HDMI-A-1"));
        assert_eq!(w.focused(), None);
        assert_eq!(w.count(), 1);
        w.add_window(WindowId(2));
        w.apply(Command::SetLayout(LayoutKind::Master));
        assert_eq!(w.get(0, "eDP-1").unwrap().kind(), LayoutKind::Scrolling);
        assert_eq!(w.screen_of(WindowId(2)), Some("HDMI-A-1"));
        let right = Rect::new(800.0, 0.0, 800.0, 600.0);
        let both = [("eDP-1", AREA), ("HDMI-A-1", right)];
        assert_eq!(w.arrange(&both).len(), 2);

        assert!(w.switch_to(Next));
        let p = w.arrange(&both);
        assert_eq!(p.len(), 1, "only the focused screen switched");
        assert_eq!(p[0].id, WindowId(1));
        assert_eq!(
            w.get(0, "eDP-1").map(|ws| ws.windows()),
            Some(vec![WindowId(1)])
        );

        assert!(w.focus_window(WindowId(1)));
        assert_eq!((w.active(), w.focused_screen()), (0, "eDP-1"));
        assert!(w.move_focused_to_screen("HDMI-A-1"));
        assert_eq!(w.focused_screen(), "HDMI-A-1");
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert!(!w.focus_screen("DP-9"));
    }

    #[test]
    fn a_workspace_moves_to_another_screen_whole() {
        let mut w = ws();
        w.set_screens(&["eDP-1", "HDMI-A-1"]);
        w.add_window(WindowId(1));
        w.add_window(WindowId(2));
        let moved = w.active_id();
        assert!(w.move_workspace_to_screen("HDMI-A-1"));
        assert_eq!(w.focused_screen(), "HDMI-A-1");
        assert_eq!(w.position_of(moved), Some(("HDMI-A-1", 0)));
        assert_eq!(w.focused(), Some(WindowId(2)));
        assert_eq!(w.get(0, "eDP-1").map(|ws| ws.windows().len()), Some(0));
        w.focus_screen("eDP-1");
        assert!(!w.move_workspace_to_screen("HDMI-A-1"), "empty ones stay");
    }

    #[test]
    fn workspaces_come_back_when_their_screen_does() {
        let mut w = ws();
        w.set_screens(&["eDP-1", "HDMI-A-1"]);
        w.add_window(WindowId(1));
        w.focus_screen("HDMI-A-1");
        w.add_window(WindowId(2));
        w.move_focused_to(Next);
        w.add_window(WindowId(3));
        let (a, b) = (
            w.workspace_of(WindowId(3)).unwrap(),
            w.workspace_of(WindowId(2)).unwrap(),
        );
        w.set_screens(&["eDP-1"]);
        assert_eq!(w.focused_screen(), "eDP-1");
        assert_eq!(w.screen_of(WindowId(2)), Some("eDP-1"));
        assert_eq!(w.workspace_of(WindowId(2)), Some(b));
        assert_eq!(sizes(&w), vec![1, 1, 1, 0]);
        assert_eq!(w.windows(), vec![WindowId(1)]);
        w.set_screens(&[]);
        assert_eq!(w.screens(), vec!["eDP-1"]);
        w.set_screens(&["eDP-1", "HDMI-A-1"]);
        assert_eq!(w.position_of(a), Some(("HDMI-A-1", 0)));
        assert_eq!(w.position_of(b), Some(("HDMI-A-1", 1)));
        assert_eq!(w.screen_of(WindowId(1)), Some("eDP-1"));
        assert_eq!(sizes(&w), vec![1, 0, 1, 1, 0]);
    }

    #[test]
    fn a_window_sent_past_the_end_does_not_land_on_the_shown_workspace() {
        let mut w = ws();
        w.add_window_to(Some(1), WindowId(1), None);
        assert_eq!(sizes(&w), vec![0, 1, 0]);
        assert_eq!(w.active(), 0);
        assert_eq!(w.get(1, "").unwrap().kind(), LayoutKind::Master);
        w.add_window_to(Some(7), WindowId(2), None);
        assert_eq!(sizes(&w), vec![0, 1, 1, 0]);
        w.add_window_to(Some(0), WindowId(3), None);
        assert_eq!(w.focused(), Some(WindowId(3)));
        w.switch_to(Index(9));
        w.add_window_to(Some(3), WindowId(4), None);
        assert_eq!(sizes(&w), vec![1, 1, 1, 1, 0], "asked for the shown one");
    }

    #[test]
    fn a_held_switch_keeps_the_empty_workspace_until_cleaned_up() {
        let mut w = ws();
        w.add_window(WindowId(1));
        w.switch_to(Next);
        w.add_window(WindowId(2));
        w.switch_to(Index(0));
        w.remove_window(WindowId(1));
        assert!(w.peek_to(Next));
        assert_eq!(sizes(&w), vec![0, 1, 0]);
        assert!(w.peek_to(Previous));
        assert_eq!(w.active(), 0);
        w.peek_to(Next);
        w.clean_up();
        assert_eq!(sizes(&w), vec![1, 0]);
        assert_eq!(w.active(), 0);
    }

    const AGENT: &str = "AGENT-a";

    #[test]
    fn agent_screens_start_their_workspaces_with_their_own_layout() {
        let mut w = Workspaces::new(
            LayoutKind::Scrolling,
            vec![LayoutKind::Master],
            Settings::default(),
        );
        w.set_agent_layout(LayoutKind::Monocle);
        w.set_screens(&["eDP-1"]);
        w.add_agent_screen(AGENT);
        assert_eq!(w.get(0, "eDP-1").unwrap().kind(), LayoutKind::Master);
        assert_eq!(w.get(0, AGENT).unwrap().kind(), LayoutKind::Monocle);
        assert!(w.add_window_on(AGENT, Some(1), WindowId(1), None));
        assert_eq!(w.get(1, AGENT).unwrap().kind(), LayoutKind::Monocle);
        assert_eq!(w.get(2, AGENT).unwrap().kind(), LayoutKind::Monocle);
        w.add_window(WindowId(2));
        assert_eq!(w.get(1, "eDP-1").unwrap().kind(), LayoutKind::Scrolling);
    }

    #[test]
    fn an_agent_screen_never_takes_the_users_focus() {
        let mut w = ws();
        w.add_agent_screen(AGENT);
        w.set_screens(&["eDP-1"]);
        assert_eq!(w.focused_screen(), "eDP-1");
        w.add_window(WindowId(1));
        assert!(w.add_window_on(AGENT, None, WindowId(2), None));
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert_eq!(w.focused_on(AGENT), Some(WindowId(2)));
        assert_eq!(w.screen_of(WindowId(2)), Some(AGENT));

        assert!(w.add_window_on(AGENT, Some(1), WindowId(3), None));
        assert!(w.focus_window(WindowId(3)));
        assert_eq!(w.focused_screen(), "eDP-1");
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert_eq!(w.focused_on(AGENT), Some(WindowId(3)));

        assert!(!w.focus_screen(AGENT));
        assert!(!w.move_focused_to_screen(AGENT));
        assert!(!w.move_workspace_to_screen(AGENT));
        w.set_screens(&[AGENT]);
        assert_eq!(w.focused_screen(), "eDP-1");
        assert!(w.screens().contains(&AGENT));

        w.set_screens(&["HDMI-A-1"]);
        assert_eq!(w.focused_screen(), "HDMI-A-1");
        assert_eq!(w.screen_of(WindowId(1)), Some("HDMI-A-1"));
        assert_eq!(w.screen_of(WindowId(2)), Some(AGENT));
        assert_eq!(w.screen_of(WindowId(3)), Some(AGENT));
    }

    #[test]
    fn commands_reach_an_agent_screen_only_through_apply_on() {
        let mut w = ws();
        w.set_screens(&["eDP-1"]);
        w.add_agent_screen(AGENT);
        w.add_window(WindowId(1));
        w.add_window_on(AGENT, None, WindowId(2), None);
        w.add_window_on(AGENT, None, WindowId(3), None);

        assert!(w.apply_on(AGENT, Command::SetLayout(LayoutKind::Monocle)));
        assert!(w.apply_on(AGENT, Command::MoveToWorkspace(Next)));
        assert_eq!(w.focused_screen(), "eDP-1");
        assert_eq!(w.current().kind(), LayoutKind::Scrolling);
        assert_eq!(w.count(), 2);
        assert!(w.apply_on(AGENT, Command::FocusWorkspace(Next)));
        assert_eq!(w.focused_on(AGENT), Some(WindowId(3)));
        assert_eq!(w.active(), 0);
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert!(!w.apply_on("nowhere", Command::FocusWorkspace(Next)));
    }

    #[test]
    fn the_user_steps_only_through_the_enabled_layouts() {
        use LayoutKind::*;
        let mut w = ws();
        w.set_screens(&["eDP-1"]);
        w.add_agent_screen(AGENT);
        w.add_window(WindowId(1));
        w.apply(Command::SetLayout(Strip));
        w.set_enabled_layouts(vec![Master, Dwindle, Scrolling]);
        assert_eq!(
            w.current().kind(),
            Scrolling,
            "a disabled layout falls back"
        );

        let mut seen = Vec::new();
        for _ in 0..4 {
            assert!(w.apply(Command::CycleLayout(1)));
            seen.push(w.current().kind());
        }
        assert_eq!(seen, [Master, Dwindle, Scrolling, Master]);
        assert!(w.apply(Command::CycleLayout(-1)));
        assert_eq!(w.current().kind(), Scrolling);

        assert!(!w.apply(Command::SetLayout(Monocle)));
        assert!(w.apply(Command::SetLayout(Dwindle)));
        assert!(w.apply_on(AGENT, Command::SetLayout(Monocle)));
        assert!(w.apply_on(AGENT, Command::CycleLayout(1)));
        assert_eq!(w.get(0, AGENT).unwrap().kind(), Floating);

        w.set_enabled_layouts(Vec::new());
        assert!(w.apply(Command::SetLayout(Monocle)));
    }

    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Op {
        Add,
        AddTo(usize),
        Remove(usize),
        Focus(usize),
        Switch(usize),
        Move(usize),
        Next(bool),
        Layout(usize),
        Float,
        SwitchLayer,
        FloatMove(usize),
        Undo(bool),
        Screens(u8),
        FocusScreen(usize),
        MoveToScreen(usize),
        MoveWorkspace(usize),
        Peek(bool),
        AgentAdd,
        AgentRemove(usize),
        AgentFocus(usize),
        AgentSwitch(usize),
        AgentMove(usize),
    }

    const NAMES: [&str; 3] = ["eDP-1", "HDMI-A-1", "DP-1"];

    proptest! {
        #[test]
        fn every_window_lives_in_exactly_one_workspace(ops in prop::collection::vec(prop_oneof![
            3 => Just(Op::Add),
            1 => (0usize..5).prop_map(Op::AddTo),
            1 => any::<usize>().prop_map(Op::Remove),
            1 => any::<usize>().prop_map(Op::Focus),
            2 => (0usize..6).prop_map(Op::Switch),
            2 => (0usize..6).prop_map(Op::Move),
            1 => any::<bool>().prop_map(Op::Next),
            1 => (0usize..6).prop_map(Op::Layout),
            2 => Just(Op::Float),
            1 => Just(Op::SwitchLayer),
            1 => (0usize..4).prop_map(Op::FloatMove),
            2 => any::<bool>().prop_map(Op::Undo),
            1 => (0u8..8).prop_map(Op::Screens),
            1 => (0usize..3).prop_map(Op::FocusScreen),
            1 => (0usize..3).prop_map(Op::MoveToScreen),
            1 => (0usize..3).prop_map(Op::MoveWorkspace),
            1 => any::<bool>().prop_map(Op::Peek),
            2 => Just(Op::AgentAdd),
            1 => any::<usize>().prop_map(Op::AgentRemove),
            1 => any::<usize>().prop_map(Op::AgentFocus),
            1 => (0usize..4).prop_map(Op::AgentSwitch),
            1 => (0usize..4).prop_map(Op::AgentMove),
        ], 0..80), agent_first in any::<bool>()) {
            let mut w = ws();
            if agent_first {
                w.add_agent_screen(AGENT);
            } else {
                w.set_screens(&[NAMES[0]]);
                w.add_agent_screen(AGENT);
            }
            let mut live: Vec<WindowId> = Vec::new();
            let mut agent_live: Vec<WindowId> = Vec::new();
            let mut next = 1;
            for op in ops {
                let mut peeked = false;
                let user_focus = (w.focused_screen().to_string(), w.focused());
                match op {
                    Op::AgentAdd => {
                        prop_assert!(w.add_window_on(AGENT, None, WindowId(next), None));
                        prop_assert_eq!(w.focused_on(AGENT), Some(WindowId(next)));
                        agent_live.push(WindowId(next));
                        next += 1;
                    }
                    Op::AgentRemove(i) if !agent_live.is_empty() => {
                        let id = agent_live.remove(i % agent_live.len());
                        prop_assert!(w.remove_window(id));
                    }
                    Op::AgentFocus(i) if !agent_live.is_empty() => {
                        let id = agent_live[i % agent_live.len()];
                        prop_assert!(w.focus_window(id));
                        prop_assert_eq!(w.focused_on(AGENT), Some(id));
                    }
                    Op::AgentSwitch(i) => {
                        w.apply_on(AGENT, Command::FocusWorkspace(Index(i)));
                    }
                    Op::AgentMove(i) => {
                        w.apply_on(AGENT, Command::MoveToWorkspace(Index(i)));
                    }
                    _ => {}
                }
                if matches!(
                    op,
                    Op::AgentAdd | Op::AgentRemove(_) | Op::AgentFocus(_) | Op::AgentSwitch(_) | Op::AgentMove(_)
                ) {
                    prop_assert_eq!((w.focused_screen().to_string(), w.focused()), user_focus);
                }
                for id in &agent_live {
                    prop_assert_eq!(w.screen_of(*id), Some(AGENT));
                }
                prop_assert!(w.focused_screen() != AGENT);
                match op {
                    Op::Add => {
                        w.add_window(WindowId(next));
                        live.push(WindowId(next));
                        next += 1;
                    }
                    Op::AddTo(i) => {
                        w.add_window_to(Some(i), WindowId(next), None);
                        live.push(WindowId(next));
                        next += 1;
                    }
                    Op::Remove(i) if !live.is_empty() => {
                        let id = live.remove(i % live.len());
                        prop_assert!(w.remove_window(id));
                    }
                    Op::Focus(i) if !live.is_empty() => {
                        let id = live[i % live.len()];
                        prop_assert!(w.focus_window(id));
                        prop_assert_eq!(w.focused(), Some(id));
                    }
                    Op::Switch(i) => {
                        w.apply(Command::FocusWorkspace(Index(i)));
                    }
                    Op::Move(i) => {
                        let before = w.focused();
                        let screen = w.focused_screen().to_string();
                        if w.apply(Command::MoveToWorkspace(Index(i))) {
                            let ws = w.workspace_of(before.unwrap()).unwrap();
                            prop_assert_eq!(w.position_of(ws).map(|p| p.0), Some(screen.as_str()));
                        }
                    }
                    Op::Next(fwd) => {
                        w.apply(Command::FocusWorkspace(if fwd { Next } else { Previous }));
                    }
                    Op::Undo(back) => {
                        w.apply(if back { Command::Undo } else { Command::Redo });
                    }
                    Op::Float => {
                        let id = w.focused();
                        let was = id.is_some_and(|id| w.is_floating(id));
                        if w.apply(Command::ToggleFloating) {
                            prop_assert_eq!(w.is_floating(id.unwrap()), !was);
                            prop_assert_eq!(w.focused(), id);
                        }
                    }
                    Op::SwitchLayer => {
                        w.apply(Command::SwitchFocusFloating);
                    }
                    Op::FloatMove(d) => {
                        let dirs = [crate::Direction::Left, crate::Direction::Right, crate::Direction::Up, crate::Direction::Down];
                        w.apply(Command::Move(dirs[d]));
                        w.apply(Command::Focus(dirs[d]));
                    }
                    Op::Layout(k) => {
                        w.apply(Command::SetLayout(LayoutKind::ALL[k % LayoutKind::ALL.len()]));
                    }
                    Op::Screens(mask) => {
                        let names: Vec<&str> = (0..3).filter(|i| mask & (1 << i) != 0).map(|i| NAMES[i]).collect();
                        w.set_screens(&names);
                    }
                    Op::FocusScreen(i) => {
                        w.focus_screen(NAMES[i]);
                    }
                    Op::MoveToScreen(i) => {
                        let before = w.focused();
                        if w.move_focused_to_screen(NAMES[i]) {
                            prop_assert_eq!(w.screen_of(before.unwrap()), Some(NAMES[i]));
                            prop_assert_eq!(w.focused(), before);
                        }
                    }
                    Op::MoveWorkspace(i) => {
                        let id = w.active_id();
                        if w.move_workspace_to_screen(NAMES[i]) {
                            prop_assert_eq!(w.position_of(id).map(|p| p.0), Some(NAMES[i]));
                            prop_assert!(w.is_shown(id));
                        }
                    }
                    Op::Peek(fwd) => {
                        peeked = w.peek_to(if fwd { Next } else { Previous });
                    }
                    _ => {}
                }
                prop_assert!(w.active() < w.count());
                let screens: Vec<String> = w.screens().iter().map(|s| s.to_string()).collect();
                prop_assert!(screens.iter().any(|s| s == w.focused_screen()));

                let summary = w.summary();
                for s in &screens {
                    let list: Vec<&WorkspaceSummary> = summary.iter().filter(|x| &x.screen == s).collect();
                    prop_assert!(!list.is_empty());
                    prop_assert!(list.last().unwrap().windows.is_empty(), "last workspace is empty");
                    prop_assert_eq!(list.iter().filter(|x| x.active).count(), 1);
                    if !peeked {
                        for (i, x) in list.iter().enumerate() {
                            prop_assert!(
                                !x.windows.is_empty() || x.active || i == list.len() - 1,
                                "an empty workspace is shown or last"
                            );
                        }
                    }
                }
                let mut all = Vec::new();
                for x in &summary {
                    for id in &x.windows {
                        prop_assert_eq!(w.workspace_of(*id), Some(x.id));
                        prop_assert_eq!(w.screen_of(*id), Some(x.screen.as_str()));
                        all.push(*id);
                    }
                }
                all.sort();
                let mut want = live.clone();
                want.extend(&agent_live);
                want.sort();
                prop_assert_eq!(all, want);
                prop_assert_eq!(w.focused().is_some(), !w.current().windows().is_empty());
                if let Some(f) = w.focused() {
                    let areas: Vec<(&str, Rect)> = screens
                        .iter()
                        .enumerate()
                        .map(|(i, s)| (s.as_str(), Rect::new(i as f64 * 900.0, 0.0, 900.0, 700.0)))
                        .collect();
                    let p = w.arrange(&areas);
                    prop_assert!(p.iter().any(|p| p.id == f && p.visible));
                }
                if peeked {
                    w.clean_up();
                }
            }
        }
    }
}
