//! The older screen copy protocol (wlr-screencopy), for programs that have not moved to
//! ext-image-copy-capture: hyprlock, older xdg-desktop-portal-wlr and screen recorders.
//! A screen or part of it is copied into a shared memory buffer. Only the user's programs see
//! it, and only the user's screens can be copied.

use smithay::{
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
            zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource, protocol::wl_buffer::WlBuffer,
            protocol::wl_shm,
        },
    },
    utils::{Buffer as BufferCoords, Rectangle},
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::State;

#[derive(Default)]
pub struct WlrScreencopy {
    pending: Vec<(ZwlrScreencopyFrameV1, WlBuffer)>,
    timer: bool,
}

pub struct ManagerGlobal;
pub struct ManagerData;
pub struct FrameData {
    output: Option<Output>,
    /// The part of the screen, in its pixels.
    crop: Rectangle<i32, BufferCoords>,
    copied: std::sync::atomic::AtomicBool,
}

pub fn create_global(dh: &DisplayHandle) {
    dh.create_global::<State, ZwlrScreencopyManagerV1, _>(3, ManagerGlobal);
}

impl GlobalDispatch2<ZwlrScreencopyManagerV1, State> for ManagerGlobal {
    fn bind(
        &self,
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrScreencopyManagerV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        data_init.init(resource, ManagerData);
    }

    fn can_view(&self, client: &Client) -> bool {
        crate::agents::for_user(client)
    }
}

impl Dispatch2<ZwlrScreencopyManagerV1, State> for ManagerData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        let (frame, output, region) = match request {
            zwlr_screencopy_manager_v1::Request::CaptureOutput { frame, output, .. } => {
                (frame, output, None)
            }
            zwlr_screencopy_manager_v1::Request::CaptureOutputRegion {
                frame,
                output,
                x,
                y,
                width,
                height,
                ..
            } => (frame, output, Some((x, y, width, height))),
            _ => return,
        };
        let output = Output::from_resource(&output).filter(|o| state.user_outputs().contains(o));
        let size = output
            .as_ref()
            .and_then(|o| o.current_mode())
            .map(|m| (m.size.w, m.size.h));
        let crop = match (&output, size) {
            (Some(output), Some((w, h))) => {
                let full = Rectangle::<i32, BufferCoords>::from_size((w, h).into());
                match region {
                    None => Some(full),
                    Some((x, y, rw, rh)) => {
                        let scale = output.current_scale().fractional_scale();
                        let px = |v: i32| (v as f64 * scale).round() as i32;
                        Rectangle::new((px(x), px(y)).into(), (px(rw), px(rh)).into())
                            .intersection(full)
                    }
                }
            }
            _ => None,
        };
        let frame = data_init.init(
            frame,
            FrameData {
                output: output.filter(|_| crop.is_some()),
                crop: crop.unwrap_or_default(),
                copied: false.into(),
            },
        );
        let Some(crop) = crop else {
            frame.failed();
            return;
        };
        let (w, h) = (crop.size.w as u32, crop.size.h as u32);
        frame.buffer(wl_shm::Format::Xrgb8888, w, h, w * 4);
        if frame.version() >= 3 {
            frame.buffer_done();
        }
    }
}

impl Dispatch2<ZwlrScreencopyFrameV1, State> for FrameData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        resource: &ZwlrScreencopyFrameV1,
        request: zwlr_screencopy_frame_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        let buffer = match request {
            zwlr_screencopy_frame_v1::Request::Copy { buffer }
            | zwlr_screencopy_frame_v1::Request::CopyWithDamage { buffer } => buffer,
            _ => return,
        };
        if self.output.is_none() || self.copied.swap(true, std::sync::atomic::Ordering::Relaxed) {
            resource.failed();
            return;
        }
        state
            .wlr_screencopy
            .pending
            .push((resource.clone(), buffer));
        if !state.wlr_screencopy.timer {
            state.wlr_screencopy.timer = true;
            let _ = state.loop_handle.insert_source(
                Timer::from_duration(crate::screencopy::FRAME_EVERY),
                |_, _, state| {
                    state.wlr_screencopy.timer = false;
                    state.answer_wlr_frames();
                    TimeoutAction::Drop
                },
            );
        }
    }
}

impl State {
    fn answer_wlr_frames(&mut self) {
        let pending = std::mem::take(&mut self.wlr_screencopy.pending);
        let mut shots: std::collections::HashMap<String, (u32, u32, Vec<u8>)> = Default::default();
        let started = self.start_time.elapsed();
        for (frame, buffer) in pending {
            if !frame.is_alive() {
                continue;
            }
            let Some(data) = frame.data::<FrameData>() else {
                continue;
            };
            let Some(output) = data
                .output
                .clone()
                .filter(|o| self.user_outputs().contains(o))
            else {
                frame.failed();
                continue;
            };
            let name = output.name();
            if !shots.contains_key(&name) {
                match self.capture_for_programs(&output) {
                    Ok(shot) => {
                        shots.insert(name.clone(), shot);
                    }
                    Err(e) => {
                        tracing::warn!("screen copy: {e:#}");
                        frame.failed();
                        continue;
                    }
                }
            }
            let (w, h, rgba) = &shots[&name];
            if !crate::screencopy::copy_into(&buffer, rgba, *w, *h, data.crop) {
                frame.failed();
                continue;
            }
            frame.flags(zwlr_screencopy_frame_v1::Flags::empty());
            if frame.version() >= 2 {
                frame.damage(0, 0, data.crop.size.w as u32, data.crop.size.h as u32);
            }
            let secs = started.as_secs();
            frame.ready((secs >> 32) as u32, secs as u32, started.subsec_nanos());
        }
    }
}
