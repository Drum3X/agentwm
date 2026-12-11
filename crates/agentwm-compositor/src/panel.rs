//! What panels such as Waybar show: the user's workspaces on each screen (ext-workspace) and
//! the user's windows as a task bar (wlr-foreign-toplevel-management). A click on a
//! workspace shows it; a click on a window brings it forward, a middle click closes it.
//! Only the user's programs see these, and they list only the user's screens and windows.

use std::collections::HashMap;

use agentwm_layout::{Command, WindowId, WorkspaceId, WorkspaceTarget};
use smithay::{
    output::Output,
    reexports::{
        wayland_protocols::ext::workspace::v1::server::{
            ext_workspace_group_handle_v1::{self, ExtWorkspaceGroupHandleV1, GroupCapabilities},
            ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1, WorkspaceCapabilities},
            ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
        },
        wayland_protocols_wlr::foreign_toplevel::v1::server::{
            zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
            zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
        },
        wayland_server::{Client, DataInit, DisplayHandle, New, Resource, backend::ClientId},
    },
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::State;

/// One screen's workspaces as last told: id, position and whether shown.
type Screens = Vec<(String, Vec<(WorkspaceId, usize, bool)>)>;

/// A window as last told: title, app id, whether it has the keyboard, and its screen.
#[derive(Clone, PartialEq)]
struct Told {
    title: String,
    app_id: String,
    activated: bool,
    screen: Option<String>,
}

struct WorkspaceClient {
    manager: ExtWorkspaceManagerV1,
    groups: HashMap<String, ExtWorkspaceGroupHandleV1>,
    workspaces: HashMap<WorkspaceId, ExtWorkspaceHandleV1>,
}

struct TaskClient {
    manager: ZwlrForeignToplevelManagerV1,
    handles: HashMap<WindowId, ZwlrForeignToplevelHandleV1>,
}

#[derive(Default)]
pub struct Panel {
    workspace_clients: Vec<WorkspaceClient>,
    told_screens: Screens,
    activate: Vec<WorkspaceId>,
    task_clients: Vec<TaskClient>,
    told_windows: HashMap<WindowId, Told>,
}

pub struct ManagerGlobal;
pub struct ManagerData;
pub struct GroupData;
pub struct WorkspaceData(WorkspaceId);
pub struct TaskGlobal;
pub struct TaskManagerData;
pub struct TaskData(WindowId);

pub fn create_globals(dh: &DisplayHandle) {
    dh.create_global::<State, ExtWorkspaceManagerV1, _>(1, ManagerGlobal);
    dh.create_global::<State, ZwlrForeignToplevelManagerV1, _>(3, TaskGlobal);
}

fn outputs_of(
    state: &State,
    client: &Client,
    screen: &str,
) -> Vec<smithay::reexports::wayland_server::protocol::wl_output::WlOutput> {
    state
        .space
        .outputs()
        .find(|o| o.name() == screen)
        .map(|o: &Output| o.client_outputs(client).collect())
        .unwrap_or_default()
}

impl State {
    fn panel_screens(&self) -> Screens {
        let user: Vec<String> = self.user_outputs().iter().map(|o| o.name()).collect();
        let summary = self.workspaces.summary();
        user.into_iter()
            .map(|screen| {
                let list = summary
                    .iter()
                    .filter(|w| w.screen == screen)
                    .map(|w| (w.id, w.index, w.active))
                    .collect();
                (screen, list)
            })
            .collect()
    }

    fn panel_windows(&self) -> HashMap<WindowId, Told> {
        let focused = self.workspaces.focused();
        self.windows
            .iter()
            .filter(|(id, _)| self.window_agent(**id).is_none())
            .filter_map(|(id, window)| {
                let (app_id, title) = crate::state::toplevel_names(window.toplevel()?);
                Some((
                    *id,
                    Told {
                        title: title.unwrap_or_default(),
                        app_id: app_id.unwrap_or_default(),
                        activated: focused == Some(*id),
                        screen: self.workspaces.screen_of(*id).map(str::to_string),
                    },
                ))
            })
            .collect()
    }

    /// Tells panels what changed since last time.
    pub fn refresh_panel(&mut self) {
        let screens = self.panel_screens();
        if screens != self.panel.told_screens {
            let old = std::mem::replace(&mut self.panel.told_screens, screens.clone());
            let mut clients = std::mem::take(&mut self.panel.workspace_clients);
            clients.retain(|c| c.manager.is_alive());
            for c in &mut clients {
                self.tell_workspaces(c, &old, &screens);
            }
            self.panel.workspace_clients = clients;
        }
        let windows = self.panel_windows();
        if windows != self.panel.told_windows {
            let old = std::mem::replace(&mut self.panel.told_windows, windows.clone());
            let mut clients = std::mem::take(&mut self.panel.task_clients);
            clients.retain(|c| c.manager.is_alive());
            for c in &mut clients {
                self.tell_windows(c, &old, &windows);
            }
            self.panel.task_clients = clients;
        }
    }

    fn tell_workspaces(&self, c: &mut WorkspaceClient, old: &Screens, new: &Screens) {
        let Some(client) = c.manager.client() else {
            return;
        };
        let dh = &self.display_handle;
        let version = c.manager.version();
        let find = |list: &Screens, id: WorkspaceId| {
            list.iter()
                .flat_map(|(s, ws)| ws.iter().map(move |w| (s, w)))
                .find(|(_, w)| w.0 == id)
                .map(|(s, w)| (s.clone(), w.1, w.2))
        };
        // Gone workspaces, then gone screens.
        let gone: Vec<WorkspaceId> = c
            .workspaces
            .keys()
            .copied()
            .filter(|id| find(new, *id).is_none())
            .collect();
        for id in gone {
            if let Some(ws) = c.workspaces.remove(&id) {
                if let Some((screen, ..)) = find(old, id)
                    && let Some(group) = c.groups.get(&screen)
                {
                    group.workspace_leave(&ws);
                }
                ws.removed();
            }
        }
        let gone: Vec<String> = c
            .groups
            .keys()
            .filter(|s| !new.iter().any(|(n, _)| n == *s))
            .cloned()
            .collect();
        for screen in gone {
            if let Some(group) = c.groups.remove(&screen) {
                group.removed();
            }
        }
        for (screen, list) in new {
            if !c.groups.contains_key(screen) {
                let Ok(group) = client
                    .create_resource::<ExtWorkspaceGroupHandleV1, _, State>(dh, version, GroupData)
                else {
                    continue;
                };
                c.manager.workspace_group(&group);
                group.capabilities(GroupCapabilities::empty());
                for output in outputs_of(self, &client, screen) {
                    group.output_enter(&output);
                }
                c.groups.insert(screen.clone(), group);
            }
            let group = c.groups[screen].clone();
            for &(id, index, active) in list {
                let before = find(old, id);
                let ws = match c.workspaces.get(&id) {
                    Some(ws) => ws.clone(),
                    None => {
                        let Ok(ws) = client.create_resource::<ExtWorkspaceHandleV1, _, State>(
                            dh,
                            version,
                            WorkspaceData(id),
                        ) else {
                            continue;
                        };
                        c.manager.workspace(&ws);
                        ws.id(format!("{}", id.0));
                        ws.capabilities(WorkspaceCapabilities::Activate);
                        group.workspace_enter(&ws);
                        c.workspaces.insert(id, ws.clone());
                        ws.name((index + 1).to_string());
                        ws.state(state_of(active));
                        continue;
                    }
                };
                match before {
                    Some((s, i, a)) => {
                        if s != *screen {
                            if let Some(g) = c.groups.get(&s) {
                                g.workspace_leave(&ws);
                            }
                            group.workspace_enter(&ws);
                        }
                        if i != index {
                            ws.name((index + 1).to_string());
                        }
                        if a != active {
                            ws.state(state_of(active));
                        }
                    }
                    None => {
                        ws.name((index + 1).to_string());
                        ws.state(state_of(active));
                    }
                }
            }
        }
        c.manager.done();
    }

    fn tell_windows(
        &self,
        c: &mut TaskClient,
        old: &HashMap<WindowId, Told>,
        new: &HashMap<WindowId, Told>,
    ) {
        let Some(client) = c.manager.client() else {
            return;
        };
        let gone: Vec<WindowId> = c
            .handles
            .keys()
            .copied()
            .filter(|id| !new.contains_key(id))
            .collect();
        for id in gone {
            if let Some(handle) = c.handles.remove(&id) {
                handle.closed();
            }
        }
        for (id, told) in new {
            let before = old.get(id).filter(|_| c.handles.contains_key(id));
            if before == Some(told) {
                continue;
            }
            let handle = match c.handles.get(id) {
                Some(h) => h.clone(),
                None => {
                    let Ok(h) = client.create_resource::<ZwlrForeignToplevelHandleV1, _, State>(
                        &self.display_handle,
                        c.manager.version(),
                        TaskData(*id),
                    ) else {
                        continue;
                    };
                    c.manager.toplevel(&h);
                    c.handles.insert(*id, h.clone());
                    h
                }
            };
            if before.is_none_or(|b| b.title != told.title) {
                handle.title(told.title.clone());
            }
            if before.is_none_or(|b| b.app_id != told.app_id) {
                handle.app_id(told.app_id.clone());
            }
            if before.is_none_or(|b| b.screen != told.screen) {
                if let Some(s) = before.and_then(|b| b.screen.as_deref()) {
                    for output in outputs_of(self, &client, s) {
                        handle.output_leave(&output);
                    }
                }
                if let Some(s) = told.screen.as_deref() {
                    for output in outputs_of(self, &client, s) {
                        handle.output_enter(&output);
                    }
                }
            }
            let states: Vec<u8> = if told.activated {
                (zwlr_foreign_toplevel_handle_v1::State::Activated as u32)
                    .to_ne_bytes()
                    .to_vec()
            } else {
                Vec::new()
            };
            handle.state(states);
            handle.done();
        }
    }

    fn activate_workspace(&mut self, id: WorkspaceId) {
        let Some(ws) = self.workspaces.summary().into_iter().find(|w| w.id == id) else {
            return;
        };
        if !self.user_outputs().iter().any(|o| o.name() == ws.screen) {
            return;
        }
        self.workspaces.focus_screen(&ws.screen);
        self.run_action(agentwm_config::Action::Layout(Command::FocusWorkspace(
            WorkspaceTarget::Index(ws.index),
        )));
        self.needs_relayout = true;
    }
}

fn state_of(active: bool) -> ext_workspace_handle_v1::State {
    if active {
        ext_workspace_handle_v1::State::Active
    } else {
        ext_workspace_handle_v1::State::empty()
    }
}

impl GlobalDispatch2<ExtWorkspaceManagerV1, State> for ManagerGlobal {
    fn bind(
        &self,
        state: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<ExtWorkspaceManagerV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        let manager = data_init.init(resource, ManagerData);
        let mut c = WorkspaceClient {
            manager,
            groups: HashMap::new(),
            workspaces: HashMap::new(),
        };
        let now = state.panel_screens();
        state.tell_workspaces(&mut c, &Vec::new(), &now);
        state.panel.workspace_clients.push(c);
    }

    fn can_view(&self, client: &Client) -> bool {
        crate::agents::for_user(client)
    }
}

impl Dispatch2<ExtWorkspaceManagerV1, State> for ManagerData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        resource: &ExtWorkspaceManagerV1,
        request: ext_workspace_manager_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        match request {
            ext_workspace_manager_v1::Request::Commit => {
                for id in std::mem::take(&mut state.panel.activate) {
                    state.activate_workspace(id);
                }
            }
            ext_workspace_manager_v1::Request::Stop => {
                resource.finished();
                state
                    .panel
                    .workspace_clients
                    .retain(|c| c.manager != *resource);
            }
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut State, _: ClientId, resource: &ExtWorkspaceManagerV1) {
        state
            .panel
            .workspace_clients
            .retain(|c| c.manager != *resource);
    }
}

impl Dispatch2<ExtWorkspaceGroupHandleV1, State> for GroupData {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &ExtWorkspaceGroupHandleV1,
        _: ext_workspace_group_handle_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        // Workspaces come and go by themselves; none is made on request.
    }
}

impl Dispatch2<ExtWorkspaceHandleV1, State> for WorkspaceData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &ExtWorkspaceHandleV1,
        request: ext_workspace_handle_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let ext_workspace_handle_v1::Request::Activate = request {
            state.panel.activate.push(self.0);
        }
    }
}

impl GlobalDispatch2<ZwlrForeignToplevelManagerV1, State> for TaskGlobal {
    fn bind(
        &self,
        state: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrForeignToplevelManagerV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        let manager = data_init.init(resource, TaskManagerData);
        let mut c = TaskClient {
            manager,
            handles: HashMap::new(),
        };
        let now = state.panel_windows();
        state.tell_windows(&mut c, &HashMap::new(), &now);
        state.panel.task_clients.push(c);
    }

    fn can_view(&self, client: &Client) -> bool {
        crate::agents::for_user(client)
    }
}

impl Dispatch2<ZwlrForeignToplevelManagerV1, State> for TaskManagerData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        resource: &ZwlrForeignToplevelManagerV1,
        request: zwlr_foreign_toplevel_manager_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Request::Stop = request {
            resource.finished();
            state.panel.task_clients.retain(|c| c.manager != *resource);
        }
    }

    fn destroyed(&self, state: &mut State, _: ClientId, resource: &ZwlrForeignToplevelManagerV1) {
        state.panel.task_clients.retain(|c| c.manager != *resource);
    }
}

impl Dispatch2<ZwlrForeignToplevelHandleV1, State> for TaskData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &ZwlrForeignToplevelHandleV1,
        request: zwlr_foreign_toplevel_handle_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        let id = self.0;
        if state.window_agent(id).is_some() || !state.windows.contains_key(&id) {
            return;
        }
        match request {
            zwlr_foreign_toplevel_handle_v1::Request::Activate { .. } => {
                if state.locked() {
                    return;
                }
                state.layer_focus = None;
                state.workspaces.focus_window(id);
                state.needs_relayout = true;
            }
            zwlr_foreign_toplevel_handle_v1::Request::Close => {
                if let Some(t) = state.windows.get(&id).and_then(|w| w.toplevel()) {
                    t.send_close();
                }
            }
            _ => {}
        }
    }
}
