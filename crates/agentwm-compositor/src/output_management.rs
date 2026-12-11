//! Screen settings from programs such as kanshi, wdisplays and wlr-randr
//! (wlr-output-management). An applied change is kept over the config's `[outputs]` until
//! the config is reloaded, and goes through the same path as a reload. Only the user's
//! programs see it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use smithay::{
    output::{Mode, Output},
    reexports::{
        wayland_protocols_wlr::output_management::v1::server::{
            zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
            zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
            zwlr_output_head_v1::{self, AdaptiveSyncState, ZwlrOutputHeadV1},
            zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
            zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource, WEnum, backend::ClientId,
            protocol::wl_output::Transform,
        },
    },
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::State;

/// A screen as programs are told about it.
#[derive(Clone, PartialEq)]
pub struct Head {
    pub name: String,
    pub description: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    pub physical: (i32, i32),
    pub modes: Vec<Mode>,
    pub preferred: Option<Mode>,
    pub enabled: bool,
    pub current: Option<Mode>,
    pub position: (i32, i32),
    pub transform: Transform,
    pub scale: f64,
}

impl Head {
    pub fn of(output: &Output) -> Head {
        let p = output.physical_properties();
        Head {
            name: output.name(),
            description: output.description(),
            make: p.make,
            model: p.model,
            serial: p.serial_number,
            physical: (p.size.w, p.size.h),
            modes: output.modes(),
            preferred: output.preferred_mode(),
            enabled: true,
            current: output.current_mode(),
            position: output.current_location().into(),
            transform: output.current_transform().into(),
            scale: output.current_scale().fractional_scale(),
        }
    }
}

struct ClientHeads {
    manager: ZwlrOutputManagerV1,
    heads: HashMap<String, (ZwlrOutputHeadV1, Vec<(Mode, ZwlrOutputModeV1)>)>,
}

#[derive(Default)]
pub struct OutputManagement {
    clients: Vec<ClientHeads>,
    told: Vec<Head>,
    serial: u32,
}

pub struct ManagerGlobal;
pub struct ManagerData;
pub struct HeadData(String);
pub struct ModeData(Mode);

#[derive(Default, Clone, Copy)]
struct Wanted {
    mode: Option<(i32, i32, i32)>,
    position: Option<(i32, i32)>,
    transform: Option<Transform>,
    scale: Option<f64>,
}

#[derive(Default)]
struct Pending {
    used: bool,
    /// None turns the screen off.
    heads: Vec<(String, Option<Arc<Mutex<Wanted>>>)>,
}

pub struct ConfigData {
    serial: u32,
    pending: Mutex<Pending>,
}

pub struct ConfigHeadData {
    modes: Vec<Mode>,
    wanted: Arc<Mutex<Wanted>>,
}

pub fn create_global(dh: &DisplayHandle) {
    dh.create_global::<State, ZwlrOutputManagerV1, _>(4, ManagerGlobal);
}

fn to_config(t: Transform) -> agentwm_config::OutputTransform {
    use agentwm_config::OutputTransform as T;
    match t {
        Transform::_90 => T::Rotate90,
        Transform::_180 => T::Rotate180,
        Transform::_270 => T::Rotate270,
        Transform::Flipped => T::Flipped,
        Transform::Flipped90 => T::Flipped90,
        Transform::Flipped180 => T::Flipped180,
        Transform::Flipped270 => T::Flipped270,
        _ => T::Normal,
    }
}

impl State {
    fn heads(&self) -> Vec<Head> {
        let mut heads: Vec<Head> = self.user_outputs().iter().map(Head::of).collect();
        heads.extend(self.screens_turned_off());
        heads
    }

    /// Tells screen setting programs what changed since last time.
    pub fn refresh_output_management(&mut self) {
        let heads = self.heads();
        if heads == self.output_management.told {
            return;
        }
        let old = std::mem::replace(&mut self.output_management.told, heads.clone());
        self.output_management.serial = self.output_management.serial.wrapping_add(1);
        let serial = self.output_management.serial;
        let dh = self.display_handle.clone();
        let clients = &mut self.output_management.clients;
        clients.retain(|c| c.manager.is_alive());
        for c in clients {
            tell(&dh, c, &old, &heads, serial);
        }
    }

    /// Checks a configuration and, unless only testing, applies it.
    fn configure_outputs(&mut self, config: &ConfigData, apply: bool) -> Result<(), ()> {
        if config.serial != self.output_management.serial {
            return Err(());
        }
        let pending = config.pending.lock().unwrap();
        let heads = self.heads();
        let mut changes = Vec::new();
        for (name, wanted) in &pending.heads {
            let head = heads.iter().find(|h| h.name == *name).ok_or(())?;
            let mut settings = self
                .output_settings(name)
                .unwrap_or(agentwm_config::Output {
                    name: name.clone(),
                    off: false,
                    mode: None,
                    scale: None,
                    position: None,
                    transform: agentwm_config::OutputTransform::Normal,
                });
            match wanted {
                None => {
                    // Only real screens can be turned off.
                    if self.backend_kind != crate::BackendKind::Tty {
                        return Err(());
                    }
                    settings.off = true;
                }
                Some(wanted) => {
                    let w = *wanted.lock().unwrap();
                    settings.off = false;
                    if let Some((width, height, refresh)) = w.mode {
                        let known = head.modes.iter().any(|m| {
                            m.size == (width, height).into()
                                && (refresh == 0 || m.refresh == refresh)
                        });
                        if !known {
                            return Err(());
                        }
                        settings.mode = Some(agentwm_config::OutputMode {
                            width,
                            height,
                            refresh: (refresh != 0).then_some(refresh as f64 / 1000.0),
                        });
                    }
                    if let Some(p) = w.position {
                        settings.position = Some(p);
                    }
                    if let Some(t) = w.transform {
                        settings.transform = to_config(t);
                    }
                    if let Some(s) = w.scale {
                        if !(0.5..=4.0).contains(&s) {
                            return Err(());
                        }
                        settings.scale = Some(s);
                    }
                }
            }
            changes.push(settings);
        }
        let on = heads
            .iter()
            .filter(|h| match pending.heads.iter().find(|(n, _)| *n == h.name) {
                Some((_, wanted)) => wanted.is_some(),
                None => h.enabled,
            });
        if on.count() == 0 {
            return Err(());
        }
        if apply {
            for settings in changes {
                self.output_overrides
                    .insert(settings.name.clone(), settings);
            }
            self.reconfigure_outputs();
            self.apply_output_modes();
        }
        Ok(())
    }
}

fn tell(dh: &DisplayHandle, c: &mut ClientHeads, old: &[Head], new: &[Head], serial: u32) {
    let Some(client) = c.manager.client() else {
        return;
    };
    let version = c.manager.version();
    let gone: Vec<String> = c
        .heads
        .keys()
        .filter(|name| {
            let now = new.iter().find(|h| h.name == **name);
            let before = old.iter().find(|h| h.name == **name);
            // A changed mode list is told as a new screen.
            now.is_none_or(|n| before.is_some_and(|b| b.modes != n.modes))
        })
        .cloned()
        .collect();
    for name in gone {
        if let Some((head, modes)) = c.heads.remove(&name) {
            for (_, mode) in modes {
                mode.finished();
            }
            head.finished();
        }
    }
    for h in new {
        let before = old
            .iter()
            .find(|o| o.name == h.name)
            .filter(|_| c.heads.contains_key(&h.name));
        if before == Some(h) {
            continue;
        }
        if !c.heads.contains_key(&h.name) {
            let Ok(head) = client.create_resource::<ZwlrOutputHeadV1, _, State>(
                dh,
                version,
                HeadData(h.name.clone()),
            ) else {
                continue;
            };
            c.manager.head(&head);
            head.name(h.name.clone());
            head.description(h.description.clone());
            if h.physical.0 > 0 && h.physical.1 > 0 {
                head.physical_size(h.physical.0, h.physical.1);
            }
            let mut modes = Vec::new();
            for m in &h.modes {
                let Ok(mode) =
                    client.create_resource::<ZwlrOutputModeV1, _, State>(dh, version, ModeData(*m))
                else {
                    continue;
                };
                head.mode(&mode);
                mode.size(m.size.w, m.size.h);
                if m.refresh > 0 {
                    mode.refresh(m.refresh);
                }
                if h.preferred == Some(*m) {
                    mode.preferred();
                }
                modes.push((*m, mode));
            }
            if version >= 2 {
                head.make(h.make.clone());
                head.model(h.model.clone());
                head.serial_number(h.serial.clone());
            }
            if version >= 4 {
                head.adaptive_sync(AdaptiveSyncState::Disabled);
            }
            c.heads.insert(h.name.clone(), (head, modes));
        }
        let (head, modes) = &c.heads[&h.name];
        if before.is_none_or(|b| b.enabled != h.enabled) {
            head.enabled(h.enabled as i32);
        }
        if !h.enabled {
            continue;
        }
        if before.is_none_or(|b| !b.enabled || b.current != h.current)
            && let Some((_, mode)) = modes.iter().find(|(m, _)| Some(*m) == h.current)
        {
            head.current_mode(mode);
        }
        if before.is_none_or(|b| !b.enabled || b.position != h.position) {
            head.position(h.position.0, h.position.1);
        }
        if before.is_none_or(|b| !b.enabled || b.transform != h.transform) {
            head.transform(h.transform);
        }
        if before.is_none_or(|b| !b.enabled || b.scale != h.scale) {
            head.scale(h.scale);
        }
    }
    c.manager.done(serial);
}

impl GlobalDispatch2<ZwlrOutputManagerV1, State> for ManagerGlobal {
    fn bind(
        &self,
        state: &mut State,
        dh: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrOutputManagerV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        let manager = data_init.init(resource, ManagerData);
        let mut c = ClientHeads {
            manager,
            heads: HashMap::new(),
        };
        let heads = state.output_management.told.clone();
        tell(dh, &mut c, &[], &heads, state.output_management.serial);
        state.output_management.clients.push(c);
    }

    fn can_view(&self, client: &Client) -> bool {
        crate::agents::for_user(client)
    }
}

impl Dispatch2<ZwlrOutputManagerV1, State> for ManagerData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        resource: &ZwlrOutputManagerV1,
        request: zwlr_output_manager_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        match request {
            zwlr_output_manager_v1::Request::CreateConfiguration { id, serial } => {
                data_init.init(
                    id,
                    ConfigData {
                        serial,
                        pending: Mutex::default(),
                    },
                );
            }
            zwlr_output_manager_v1::Request::Stop => {
                state
                    .output_management
                    .clients
                    .retain(|c| c.manager != *resource);
                resource.finished();
            }
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut State, _: ClientId, resource: &ZwlrOutputManagerV1) {
        state
            .output_management
            .clients
            .retain(|c| c.manager != *resource);
    }
}

impl Dispatch2<ZwlrOutputHeadV1, State> for HeadData {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &ZwlrOutputHeadV1,
        _: zwlr_output_head_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

impl Dispatch2<ZwlrOutputModeV1, State> for ModeData {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &ZwlrOutputModeV1,
        _: zwlr_output_mode_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

impl Dispatch2<ZwlrOutputConfigurationV1, State> for ConfigData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        resource: &ZwlrOutputConfigurationV1,
        request: zwlr_output_configuration_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        use zwlr_output_configuration_v1::{Error, Request};
        let head_name = |head: &ZwlrOutputHeadV1| head.data::<HeadData>().map(|d| d.0.clone());
        let mut pending = self.pending.lock().unwrap();
        if pending.used && !matches!(request, Request::Destroy) {
            resource.post_error(Error::AlreadyUsed, "the configuration was already used");
            return;
        }
        match request {
            Request::EnableHead { id, head } => {
                let name = head_name(&head).unwrap_or_default();
                let modes = state
                    .output_management
                    .told
                    .iter()
                    .find(|h| h.name == name)
                    .map(|h| h.modes.clone())
                    .unwrap_or_default();
                let wanted = Arc::new(Mutex::new(Wanted::default()));
                data_init.init(
                    id,
                    ConfigHeadData {
                        modes,
                        wanted: wanted.clone(),
                    },
                );
                if pending.heads.iter().any(|(n, _)| *n == name) {
                    resource.post_error(Error::AlreadyConfiguredHead, "head configured twice");
                    return;
                }
                pending.heads.push((name, Some(wanted)));
            }
            Request::DisableHead { head } => {
                let name = head_name(&head).unwrap_or_default();
                if pending.heads.iter().any(|(n, _)| *n == name) {
                    resource.post_error(Error::AlreadyConfiguredHead, "head configured twice");
                    return;
                }
                pending.heads.push((name, None));
            }
            Request::Apply | Request::Test => {
                pending.used = true;
                drop(pending);
                let apply = matches!(request, Request::Apply);
                if self.serial != state.output_management.serial {
                    resource.cancelled();
                } else if state.configure_outputs(self, apply).is_ok() {
                    resource.succeeded();
                } else {
                    resource.failed();
                }
            }
            _ => {}
        }
    }
}

impl Dispatch2<ZwlrOutputConfigurationHeadV1, State> for ConfigHeadData {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        resource: &ZwlrOutputConfigurationHeadV1,
        request: zwlr_output_configuration_head_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use zwlr_output_configuration_head_v1::{Error, Request};
        let mut w = self.wanted.lock().unwrap();
        let set = |taken: bool| {
            if taken {
                resource.post_error(Error::AlreadySet, "property already set");
            }
            !taken
        };
        match request {
            Request::SetMode { mode } => {
                let Some(m) = mode.data::<ModeData>().map(|d| d.0) else {
                    return;
                };
                if !self.modes.contains(&m) {
                    resource.post_error(Error::InvalidMode, "the mode is not one of this head's");
                } else if set(w.mode.is_some()) {
                    w.mode = Some((m.size.w, m.size.h, m.refresh));
                }
            }
            Request::SetCustomMode {
                width,
                height,
                refresh,
            } => {
                if width <= 0 || height <= 0 || refresh < 0 {
                    resource.post_error(Error::InvalidCustomMode, "the mode is invalid");
                } else if set(w.mode.is_some()) {
                    w.mode = Some((width, height, refresh));
                }
            }
            Request::SetPosition { x, y } => {
                if set(w.position.is_some()) {
                    w.position = Some((x, y));
                }
            }
            Request::SetTransform { transform } => match transform {
                WEnum::Value(t) => {
                    if set(w.transform.is_some()) {
                        w.transform = Some(t);
                    }
                }
                WEnum::Unknown(_) => {
                    resource.post_error(Error::InvalidTransform, "unknown transform");
                }
            },
            Request::SetScale { scale } => {
                if scale <= 0.0 {
                    resource.post_error(Error::InvalidScale, "the scale must be above zero");
                } else if set(w.scale.is_some()) {
                    w.scale = Some(scale);
                }
            }
            Request::SetAdaptiveSync { state }
                if !matches!(state, WEnum::Value(AdaptiveSyncState::Disabled)) =>
            {
                resource.post_error(
                    Error::InvalidAdaptiveSyncState,
                    "adaptive sync is not supported",
                );
            }
            _ => {}
        }
    }
}
