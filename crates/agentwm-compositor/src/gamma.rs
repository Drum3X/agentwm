//! Night light programs such as wlsunset and gammastep (wlr-gamma-control): they set a
//! screen's colour tables. Only real screens have them, one program per screen at a time,
//! and the tables go back to normal when the program lets go. Only the user's programs see it.

use std::{collections::HashMap, os::unix::fs::FileExt};

use smithay::{
    output::Output,
    reexports::{
        wayland_protocols_wlr::gamma_control::v1::server::{
            zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
            zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
        },
        wayland_server::{Client, DataInit, DisplayHandle, New, Resource, backend::ClientId},
    },
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::State;

#[derive(Default)]
pub struct Gamma {
    /// Screen name to the program's object holding its tables.
    controls: HashMap<String, ZwlrGammaControlV1>,
}

pub struct ManagerGlobal;
pub struct ManagerData;
pub struct ControlData {
    output: Option<Output>,
    size: u32,
}

pub fn create_global(dh: &DisplayHandle) {
    dh.create_global::<State, ZwlrGammaControlManagerV1, _>(1, ManagerGlobal);
}

impl State {
    fn let_go_of_gamma(&mut self, control: &ZwlrGammaControlV1) {
        let Some(data) = control.data::<ControlData>() else {
            return;
        };
        let Some(output) = &data.output else {
            return;
        };
        let name = output.name();
        if self.gamma.controls.get(&name) == Some(control) {
            self.gamma.controls.remove(&name);
            self.set_gamma(output, None);
        }
    }
}

impl GlobalDispatch2<ZwlrGammaControlManagerV1, State> for ManagerGlobal {
    fn bind(
        &self,
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrGammaControlManagerV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        data_init.init(resource, ManagerData);
    }

    fn can_view(&self, client: &Client) -> bool {
        crate::agents::for_user(client)
    }
}

impl Dispatch2<ZwlrGammaControlManagerV1, State> for ManagerData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &ZwlrGammaControlManagerV1,
        request: zwlr_gamma_control_manager_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        if let zwlr_gamma_control_manager_v1::Request::GetGammaControl { id, output } = request {
            let output = Output::from_resource(&output)
                .filter(|o| state.user_outputs().contains(o))
                .filter(|o| {
                    state
                        .gamma
                        .controls
                        .get(&o.name())
                        .is_none_or(|c| !c.is_alive())
                });
            let size = output.as_ref().and_then(|o| state.gamma_size(o));
            let control = data_init.init(
                id,
                ControlData {
                    output: output.clone().filter(|_| size.is_some()),
                    size: size.unwrap_or(0),
                },
            );
            match (output, size) {
                (Some(output), Some(size)) => {
                    control.gamma_size(size);
                    state.gamma.controls.insert(output.name(), control);
                }
                _ => control.failed(),
            }
        }
    }
}

impl Dispatch2<ZwlrGammaControlV1, State> for ControlData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        resource: &ZwlrGammaControlV1,
        request: zwlr_gamma_control_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        let zwlr_gamma_control_v1::Request::SetGamma { fd } = request else {
            return;
        };
        let Some(output) = &self.output else {
            return;
        };
        if state.gamma.controls.get(&output.name()) != Some(resource) {
            return;
        }
        let mut bytes = vec![0u8; self.size as usize * 3 * 2];
        let file = std::fs::File::from(fd);
        let ramp: Option<Vec<u16>> = file.read_exact_at(&mut bytes, 0).ok().map(|()| {
            bytes
                .chunks_exact(2)
                .map(|b| u16::from_ne_bytes([b[0], b[1]]))
                .collect()
        });
        let applied = ramp.is_some_and(|ramp| state.set_gamma(output, Some(&ramp)));
        if !applied {
            resource.failed();
            state.let_go_of_gamma(resource);
        }
    }

    fn destroyed(&self, state: &mut State, _: ClientId, resource: &ZwlrGammaControlV1) {
        state.let_go_of_gamma(resource);
    }
}
