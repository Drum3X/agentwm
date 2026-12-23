//! Running on the real hardware from a TTY: the screen through DRM/KMS, input through
//! libinput, and access to both through the login session (libseat), which also switches
//! between TTYs. Everything is drawn on the primary GPU; screens on other GPUs get a copy,
//! the way niri (github.com/YaLTeR/niri) does it.

use std::{collections::HashMap, path::Path, time::Duration};

use anyhow::{Context, anyhow};
use smithay::{
    backend::{
        SwapBuffersError,
        allocator::{
            Fourcc,
            format::FormatSet,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmError, DrmEvent, DrmEventMetadata, DrmEventTime, DrmNode,
            NodeType,
            compositor::{FrameFlags, PrimaryPlaneElement},
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
        },
        egl::{EGLDevice, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            ImportDma, ImportMemWl, Renderer,
            gles::GlesRenderer,
            multigpu::{GpuManager, MultiRenderer, MultiTexture, gbm::GbmGlesBackend},
        },
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu},
    },
    desktop::utils::OutputPresentationFeedback as Feedback,
    output::{Mode, Output, PhysicalProperties},
    reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
    reexports::{
        calloop::{
            EventLoop, RegistrationToken,
            timer::{TimeoutAction, Timer},
        },
        drm::{
            Device as _,
            control::{Mode as DrmMode, ModeTypeFlags, connector, crtc},
        },
        input::{DeviceCapability, Libinput},
        rustix::fs::OFlags,
        wayland_server::backend::GlobalId,
    },
    utils::{Clock, DeviceFd, Monotonic, Scale},
    wayland::dmabuf::{DmabufFeedbackBuilder, DmabufState},
    wayland::{
        drm_syncobj::{DrmSyncobjState, supports_syncobj_eventfd},
        presentation::Refresh,
    },
};
use smithay_drm_extras::drm_scanner::{DrmScanEvent, DrmScanner};

use crate::{backend::Backend, render::OutputElement, state::State};

/// 10-bit formats are left out: on some Intel + NVIDIA laptops they leave the screen black.
const COLOR_FORMATS: &[Fourcc] = &[Fourcc::Argb8888, Fourcc::Xrgb8888];

type Gpus = GpuManager<GbmGlesBackend<GlesRenderer, DrmDeviceFd>>;
pub type TtyRenderer<'a> = MultiRenderer<
    'a,
    'a,
    GbmGlesBackend<GlesRenderer, DrmDeviceFd>,
    GbmGlesBackend<GlesRenderer, DrmDeviceFd>,
>;
type Allocator = GbmAllocator<DrmDeviceFd>;
type Exporter = GbmFramebufferExporter<DrmDeviceFd>;

pub struct TtyData {
    pub session: LibSeatSession,
    /// Render node of the GPU that draws everything.
    pub primary: DrmNode,
    pub gpus: Gpus,
    /// Every GPU with screens, by its primary node. Everything is drawn on `primary`; screens
    /// on other GPUs (the HDMI port of many laptops is wired to the discrete one) get a copy.
    cards: HashMap<DrmNode, Device>,
    libinput: Libinput,
    /// Touchpads, mice and keyboards, to apply settings when the config changes.
    pub devices: Vec<smithay::reexports::input::Device>,
    pub cursors: crate::cursor::Cursors,
    /// linux-drm-syncobj-v1, when the GPU can signal its timelines through an eventfd.
    pub syncobj: Option<smithay::wayland::drm_syncobj::DrmSyncobjState>,
}

/// A screen is found by the GPU it is on and its CRTC there; CRTC handles repeat across GPUs.
type Crtc = (DrmNode, crtc::Handle);

struct Device {
    /// The render node of this GPU, the one the frames are copied to.
    render_node: DrmNode,
    gbm: GbmDevice<DrmDeviceFd>,
    /// Whether the GPU has a renderer in `gpus`. A GPU other than the primary one has one only
    /// while a screen on it is in use, so it can sleep otherwise.
    awake: bool,
    drm: DrmOutputManager<Allocator, Exporter, Feedback, DrmDeviceFd>,
    scanner: DrmScanner,
    surfaces: HashMap<crtc::Handle, Surface>,
    /// Connected screens turned off in the config.
    disabled: HashMap<crtc::Handle, connector::Info>,
    token: RegistrationToken,
}

struct Surface {
    output: Output,
    connector: connector::Info,
    mode: DrmMode,
    global: GlobalId,
    drm_output: DrmOutput<Allocator, Exporter, Feedback, DrmDeviceFd>,
    /// A frame was queued and its vblank has not come yet.
    waiting_vblank: bool,
    /// Nothing was queued; a timer draws again at the time the next vblank is expected.
    timer: Option<RegistrationToken>,
    /// Something changed and is drawn at the end of this event loop round.
    queued: bool,
    /// Something changed while a frame was waiting for its vblank; drawn on that vblank.
    redraw: bool,
    /// The last frame showed an animated cursor, which needs the next frames too.
    cursor_animated: bool,
    /// The buffer formats programs should use: for drawing by the GPU and for showing directly.
    dmabuf_feedback: Option<SurfaceFeedback>,
    /// The colour tables a night light program set, put back after switching TTYs.
    gamma: Option<Vec<u16>>,
    /// When the last vblank was, on the monotonic clock.
    last_vblank: Option<Duration>,
    /// Counts refresh cycles, so programs get one frame callback per cycle.
    cycle: u32,
}

pub fn init(event_loop: &mut EventLoop<'static, State>, state: &mut State) -> anyhow::Result<()> {
    let (session, notifier) = LibSeatSession::new().map_err(|e| {
        anyhow!("cannot open the login session (start agentwm from a TTY login): {e}")
    })?;
    let seat = session.seat();

    let primary = match std::env::var("AGENTWM_DRM_DEVICE") {
        Ok(path) => DrmNode::from_path(path).context("AGENTWM_DRM_DEVICE")?,
        Err(_) => primary_gpu(&seat)
            .ok()
            .flatten()
            .and_then(|p| DrmNode::from_path(p).ok())
            .or_else(|| {
                all_gpus(&seat)
                    .ok()?
                    .into_iter()
                    .find_map(|p| DrmNode::from_path(p).ok())
            })
            .ok_or_else(|| anyhow!("no GPU found"))?,
    };
    let primary = primary
        .node_with_type(NodeType::Render)
        .and_then(|n| n.ok())
        .unwrap_or(primary);
    tracing::info!(%primary, "drawing on this GPU");

    let gpus =
        GpuManager::new(GbmGlesBackend::default()).map_err(|e| anyhow!("GPU manager: {e}"))?;

    let mut libinput =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput
        .udev_assign_seat(&seat)
        .map_err(|()| anyhow!("libinput cannot use seat {seat}"))?;

    state.backend = Backend::Tty(Box::new(TtyData {
        session,
        primary,
        gpus,
        cards: HashMap::new(),
        libinput: libinput.clone(),
        devices: Vec::new(),
        cursors: crate::cursor::Cursors::new(&state.config.cursor),
        syncobj: None,
    }));

    let udev = UdevBackend::new(&seat).map_err(|e| anyhow!("udev: {e}"))?;
    // The primary GPU first: screens on the others are drawn by it.
    let mut found: Vec<(DrmNode, std::path::PathBuf)> = udev
        .device_list()
        .filter_map(|(id, path)| Some((DrmNode::from_dev_id(id).ok()?, path.to_path_buf())))
        .collect();
    found.sort_by_key(|(node, _)| {
        node.node_with_type(NodeType::Render).and_then(|n| n.ok()) != Some(primary)
    });
    for (node, path) in found {
        state.device_added(node, &path);
    }
    let Backend::Tty(tty) = &mut state.backend else {
        unreachable!()
    };
    if !tty.cards.values().any(|d| d.render_node == primary) {
        anyhow::bail!(
            "the primary GPU {primary} could not be opened; agentwm needs a TTY of its own with no \
             other graphical session on it"
        );
    }
    if state.space.outputs().next().is_none() {
        anyhow::bail!("no screen could be started; the log says why");
    }
    let Backend::Tty(tty) = &mut state.backend else {
        unreachable!()
    };

    let renderer = tty
        .gpus
        .single_renderer(&primary)
        .map_err(|e| anyhow!("renderer: {e}"))?;
    state.shm_state.update_formats(renderer.shm_formats());
    let formats = renderer.dmabuf_formats();
    drop(renderer);
    let mut dmabuf_state = DmabufState::new();
    let global = match DmabufFeedbackBuilder::new(primary.dev_id(), formats.clone()).build() {
        Ok(feedback) => dmabuf_state
            .create_global_with_default_feedback::<State>(&state.display_handle, &feedback),
        Err(_) => dmabuf_state.create_global::<State>(&state.display_handle, formats),
    };
    state.dmabuf = Some((dmabuf_state, global));

    let handle = event_loop.handle();
    handle
        .insert_source(udev, |event, _, state| match event {
            UdevEvent::Added { device_id, path } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    state.device_added(node, &path);
                }
            }
            UdevEvent::Changed { device_id } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    state.device_changed(node);
                }
            }
            UdevEvent::Removed { device_id } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    state.device_removed(node);
                }
            }
        })
        .map_err(|e| anyhow!("udev source: {e}"))?;

    handle
        .insert_source(
            LibinputInputBackend::new(libinput),
            |mut event, _, state| {
                match &mut event {
                    InputEvent::DeviceAdded { device } => state.input_device_added(device),
                    InputEvent::DeviceRemoved { device } => {
                        if let Backend::Tty(tty) = &mut state.backend {
                            tty.devices.retain(|d| d != device);
                        }
                    }
                    _ => {}
                }
                state.process_input_event(event);
            },
        )
        .map_err(|e| anyhow!("libinput source: {e}"))?;

    handle
        .insert_source(notifier, |event, _, state| match event {
            SessionEvent::PauseSession => state.pause_session(),
            SessionEvent::ActivateSession => state.activate_session(),
        })
        .map_err(|e| anyhow!("session source: {e}"))?;

    state.needs_relayout = true;
    Ok(())
}

impl State {
    fn device_added(&mut self, node: DrmNode, path: &Path) {
        if let Err(e) = self.try_device_added(node, path) {
            tracing::warn!(%node, "GPU not used: {e:#}");
        }
    }

    fn try_device_added(&mut self, node: DrmNode, path: &Path) -> anyhow::Result<()> {
        let Some(tty) = tty_of(&mut self.backend) else {
            return Ok(());
        };
        let render_node = node
            .node_with_type(NodeType::Render)
            .and_then(|n| n.ok())
            .unwrap_or(node);
        if node.ty() != NodeType::Primary || tty.cards.contains_key(&node) {
            return Ok(());
        }
        let is_primary = render_node == tty.primary;
        let fd = tty
            .session
            .open(
                path,
                OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
            )
            .map_err(|e| anyhow!("opening {}: {e}", path.display()))?;
        let fd = DrmDeviceFd::new(DeviceFd::from(fd));
        let (drm, notifier) = DrmDevice::new(fd.clone(), true).context("DRM device")?;
        if is_primary && tty.syncobj.is_none() && supports_syncobj_eventfd(&fd) {
            tty.syncobj = Some(DrmSyncobjState::new::<State>(
                &self.display_handle,
                fd.clone(),
            ));
        }
        let gbm = GbmDevice::new(fd).context("GBM device")?;

        // SAFETY: the display only lives as long as the GBM device it was made from.
        let display = unsafe { EGLDisplay::new(gbm.clone()) }.context("EGL display")?;
        let egl_device = EGLDevice::device_for_display(&display).context("EGL device")?;
        if egl_device.is_software() {
            anyhow::bail!("only software rendering is available");
        }
        tty.gpus
            .as_mut()
            .add_node(render_node, gbm.clone())
            .context("adding the GPU")?;

        let allocator = GbmAllocator::new(
            gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        );
        let exporter = GbmFramebufferExporter::new(gbm.clone(), Some(render_node).into());
        let render_formats = {
            let mut renderer = tty
                .gpus
                .single_renderer(&render_node)
                .map_err(|e| anyhow!("renderer: {e}"))?;
            renderer
                .as_mut()
                .egl_context()
                .dmabuf_render_formats()
                .iter()
                .copied()
                .collect::<FormatSet>()
        };
        let drm = DrmOutputManager::new(
            drm,
            allocator,
            exporter,
            Some(gbm.clone()),
            COLOR_FORMATS.iter().copied(),
            render_formats,
        );

        let token = self
            .loop_handle
            .insert_source(notifier, move |event, meta, state| match event {
                DrmEvent::VBlank(crtc) => state.on_vblank((node, crtc), meta.take()),
                DrmEvent::Error(e) => tracing::error!("DRM error: {e}"),
            })
            .map_err(|e| anyhow!("DRM source: {e}"))?;

        let Some(tty) = tty_of(&mut self.backend) else {
            return Ok(());
        };
        tty.cards.insert(
            node,
            Device {
                render_node,
                gbm,
                awake: true,
                drm,
                scanner: DrmScanner::new(),
                surfaces: HashMap::new(),
                disabled: HashMap::new(),
                token,
            },
        );
        self.device_changed(node);
        self.let_gpu_sleep(node);
        Ok(())
    }

    fn device_changed(&mut self, node: DrmNode) {
        let Some(device) = tty_of(&mut self.backend).and_then(|t| t.cards.get_mut(&node)) else {
            return;
        };
        let events = match device.scanner.scan_connectors(device.drm.device()) {
            Ok(result) => result.into_iter().collect::<Vec<_>>(),
            Err(e) => {
                tracing::warn!("cannot scan the screens: {e}");
                return;
            }
        };
        for event in events {
            match event {
                DrmScanEvent::Connected {
                    connector,
                    crtc: Some(crtc),
                } => self.connector_connected(connector, (node, crtc)),
                DrmScanEvent::Disconnected {
                    crtc: Some(crtc), ..
                } => self.connector_disconnected((node, crtc)),
                _ => {}
            }
        }
        self.let_gpu_sleep(node);
        self.needs_relayout = true;
    }

    fn device_removed(&mut self, node: DrmNode) {
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let Some(device) = tty.cards.get(&node) else {
            return;
        };
        let crtcs: Vec<_> = device.surfaces.keys().copied().collect();
        for crtc in crtcs {
            self.connector_disconnected((node, crtc));
        }
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        if let Some(device) = tty.cards.remove(&node) {
            if device.render_node == tty.primary {
                tty.syncobj = None;
            }
            tty.gpus.as_mut().remove_node(&device.render_node);
            self.loop_handle.remove(device.token);
        }
    }

    /// Drops the renderer of a GPU other than the primary one when none of its screens is in
    /// use, so it can power down (the HDMI port's GPU on many laptops).
    fn let_gpu_sleep(&mut self, node: DrmNode) {
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let primary = tty.primary;
        let Some(device) = tty.cards.get_mut(&node) else {
            return;
        };
        if device.render_node == primary || !device.awake || !device.surfaces.is_empty() {
            return;
        }
        device.awake = false;
        tty.gpus.as_mut().remove_node(&device.render_node);
        tracing::info!(%node, "no screen in use on this GPU, letting it sleep");
    }

    fn wake_gpu(&mut self, node: DrmNode) -> anyhow::Result<()> {
        let Some(tty) = tty_of(&mut self.backend) else {
            return Ok(());
        };
        let Some(device) = tty.cards.get_mut(&node) else {
            return Ok(());
        };
        if device.awake {
            return Ok(());
        }
        tty.gpus
            .as_mut()
            .add_node(device.render_node, device.gbm.clone())
            .context("adding the GPU")?;
        device.awake = true;
        tracing::info!(%node, "a screen on this GPU is in use, waking it");
        Ok(())
    }

    fn connector_connected(&mut self, connector: connector::Info, (node, crtc): Crtc) {
        let name = format!(
            "{}-{}",
            connector.interface().as_str(),
            connector.interface_id()
        );
        let config = self.output_settings(&name);
        if config.as_ref().is_some_and(|c| c.off) {
            tracing::info!(name, "screen turned off in the config");
            if let Some(device) = tty_of(&mut self.backend).and_then(|t| t.cards.get_mut(&node)) {
                device.disabled.insert(crtc, connector);
            }
            return;
        }
        let Some(mode) = self.pick_mode(&name, &connector, config.and_then(|c| c.mode)) else {
            tracing::warn!(name, "screen has no modes");
            return;
        };
        let (w, h) = connector.size().unwrap_or((0, 0));
        let output = Output::new(
            name.clone(),
            PhysicalProperties {
                size: (w as i32, h as i32).into(),
                subpixel: connector.subpixel().into(),
                make: "Unknown".into(),
                model: "Unknown".into(),
                serial_number: "Unknown".into(),
            },
        );
        let wl_mode = Mode::from(mode);
        for m in connector.modes() {
            output.add_mode(Mode::from(*m));
        }
        let preferred = connector
            .modes()
            .iter()
            .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
            .map_or(wl_mode, |m| Mode::from(*m));
        output.set_preferred(preferred);
        output.change_current_state(Some(wl_mode), None, None, None);
        if let Err(e) = self.wake_gpu(node) {
            tracing::warn!(name, "cannot use the GPU of the screen: {e:#}");
            return;
        }
        let global = output
            .create_global_with_filter::<State, _>(&self.display_handle, crate::agents::for_user);

        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let primary = tty.primary;
        let Some(device) = tty.cards.get_mut(&node) else {
            self.display_handle.remove_global::<State>(global);
            return;
        };
        let mut planes = device.drm.device().planes(&crtc).ok();
        let is_nvidia = device
            .drm
            .device()
            .get_driver()
            .map(|d| d.name().to_string_lossy().to_lowercase().contains("nvidia"))
            .unwrap_or(false);
        if is_nvidia && let Some(p) = planes.as_mut() {
            p.overlay.clear();
        }
        let Ok(mut renderer) = renderer_for(&mut tty.gpus, primary, device.render_node, None)
        else {
            tracing::warn!(name, "no renderer for the screen");
            self.display_handle.remove_global::<State>(global);
            return;
        };
        let drm_output = match device
            .drm
            .lock()
            .initialize_output::<_, OutputElement<TtyRenderer<'_>>>(
                crtc,
                mode,
                &[connector.handle()],
                &output,
                planes,
                &mut renderer,
                &DrmOutputRenderElements::default(),
            ) {
            Ok(o) => o,
            Err(e) => {
                tracing::warn!(name, "cannot start the screen: {e}");
                self.display_handle.remove_global::<State>(global);
                return;
            }
        };
        let dmabuf_feedback = surface_feedback(
            &drm_output,
            &renderer.dmabuf_formats(),
            primary,
            device.render_node,
        );
        drop(renderer);
        tracing::info!(
            name,
            size = ?wl_mode.size,
            refresh = wl_mode.refresh,
            "screen connected"
        );
        device.surfaces.insert(
            crtc,
            Surface {
                output: output.clone(),
                connector,
                mode,
                global,
                drm_output,
                waiting_vblank: false,
                timer: None,
                queued: true,
                redraw: false,
                cursor_animated: false,
                dmabuf_feedback,
                gamma: None,
                last_vblank: None,
                cycle: 0,
            },
        );
        self.add_output(&output);
        if self.user_outputs().len() == 1 {
            self.center_pointer();
        }
    }

    fn connector_disconnected(&mut self, (node, crtc): Crtc) {
        let Some(device) = tty_of(&mut self.backend).and_then(|t| t.cards.get_mut(&node)) else {
            return;
        };
        device.disabled.remove(&crtc);
        let Some(surface) = device.surfaces.remove(&crtc) else {
            return;
        };
        if let Some(t) = surface.timer {
            self.loop_handle.remove(t);
        }
        tracing::info!(name = surface.output.name(), "screen disconnected");
        self.remove_output(&surface.output);
        self.display_handle.remove_global::<State>(surface.global);
        self.let_gpu_sleep(node);
    }

    /// The mode the config asks for, or the screen's preferred one. Without a refresh rate
    /// the highest one for the size is taken.
    fn pick_mode(
        &mut self,
        name: &str,
        connector: &connector::Info,
        want: Option<agentwm_config::OutputMode>,
    ) -> Option<DrmMode> {
        let modes = connector.modes();
        let infos: Vec<ModeInfo> = modes
            .iter()
            .map(|m| ModeInfo {
                width: m.size().0 as i32,
                height: m.size().1 as i32,
                hz: Mode::from(*m).refresh as f64 / 1000.0,
                preferred: m.mode_type().contains(ModeTypeFlags::PREFERRED),
            })
            .collect();
        match choose_mode(&infos, want) {
            Ok(i) => i.map(|i| modes[i]),
            Err(fallback) => {
                let want = want.expect("only a wanted mode can be missing");
                let mut sizes: Vec<String> = modes
                    .iter()
                    .map(|m| format!("{}x{}", m.size().0, m.size().1))
                    .collect();
                sizes.dedup();
                tracing::warn!(name, ?sizes, "the screen has no such mode");
                self.show_notice(
                    crate::notice::NoticeKind::Info,
                    format!(
                        "{name} has no mode {}x{}; it can do {}",
                        want.width,
                        want.height,
                        sizes.join(", ")
                    ),
                );
                fallback.map(|i| modes[i])
            }
        }
    }

    fn crtc_of(&self, output: &Output) -> Option<(&Device, crtc::Handle)> {
        let Backend::Tty(tty) = &self.backend else {
            return None;
        };
        tty.cards.values().find_map(|device| {
            let crtc = device
                .surfaces
                .iter()
                .find(|(_, s)| s.output == *output)
                .map(|(c, _)| *c)?;
            Some((device, crtc))
        })
    }

    /// How many entries each colour table of a screen has; None where they cannot be set.
    pub fn gamma_size(&self, output: &Output) -> Option<u32> {
        let (device, crtc) = self.crtc_of(output)?;
        let size = smithay::reexports::drm::control::Device::get_crtc(device.drm.device(), crtc)
            .ok()?
            .gamma_length();
        (size > 1).then_some(size)
    }

    /// Sets a screen's red, green and blue tables, one after another; None puts back the
    /// normal ones.
    pub fn set_gamma(&mut self, output: &Output, ramp: Option<&[u16]>) -> bool {
        let ramp_kept = ramp.map(<[u16]>::to_vec);
        let Some(size) = self.gamma_size(output) else {
            return false;
        };
        let Some((device, crtc)) = self.crtc_of(output) else {
            return false;
        };
        let n = size as usize;
        let normal: Vec<u16>;
        let ramp = match ramp {
            Some(r) if r.len() == n * 3 => r,
            Some(_) => return false,
            None => {
                let one: Vec<u16> = (0..n).map(|i| (i * 0xffff / (n - 1)) as u16).collect();
                normal = [one.as_slice(); 3].concat();
                &normal
            }
        };
        let (r, rest) = ramp.split_at(n);
        let (g, b) = rest.split_at(n);
        let set =
            smithay::reexports::drm::control::Device::set_gamma(device.drm.device(), crtc, r, g, b);
        match set {
            Ok(()) => {
                if let Some(s) = tty_of(&mut self.backend)
                    .into_iter()
                    .flat_map(|t| t.cards.values_mut())
                    .flat_map(|d| d.surfaces.values_mut())
                    .find(|s| s.output == *output)
                {
                    s.gamma = ramp_kept;
                }
                true
            }
            Err(e) => {
                tracing::warn!(name = output.name(), "cannot set the colour tables: {e}");
                false
            }
        }
    }

    /// Connected screens that are turned off, for screen setting programs.
    pub fn screens_turned_off(&self) -> Vec<crate::output_management::Head> {
        let Backend::Tty(tty) = &self.backend else {
            return Vec::new();
        };
        let mut heads: Vec<_> = tty
            .cards
            .values()
            .flat_map(|d| d.disabled.values())
            .map(|c| {
                let modes: Vec<Mode> = c.modes().iter().map(|m| Mode::from(*m)).collect();
                let (w, h) = c.size().unwrap_or((0, 0));
                crate::output_management::Head {
                    name: format!("{}-{}", c.interface().as_str(), c.interface_id()),
                    description: String::new(),
                    make: "Unknown".into(),
                    model: "Unknown".into(),
                    serial: "Unknown".into(),
                    physical: (w as i32, h as i32),
                    preferred: c
                        .modes()
                        .iter()
                        .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
                        .map(|m| Mode::from(*m)),
                    modes,
                    enabled: false,
                    current: None,
                    position: (0, 0),
                    transform: smithay::utils::Transform::Normal.into(),
                    scale: 1.0,
                }
            })
            .collect();
        heads.sort_by(|a, b| a.name.cmp(&b.name));
        heads
    }

    /// Applies the screen modes and on/off settings of a reloaded config.
    pub fn apply_output_modes(&mut self) {
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let mut surfaces: Vec<(Crtc, connector::Info, DrmMode, String)> = Vec::new();
        let mut disabled: Vec<(Crtc, connector::Info)> = Vec::new();
        for (node, device) in &tty.cards {
            for (c, s) in &device.surfaces {
                surfaces.push(((*node, *c), s.connector.clone(), s.mode, s.output.name()));
            }
            for (c, i) in &device.disabled {
                disabled.push(((*node, *c), i.clone()));
            }
        }
        for (crtc, connector, current, name) in surfaces {
            let config = self.output_settings(&name);
            if config.as_ref().is_some_and(|c| c.off) {
                self.connector_disconnected(crtc);
                if let Some(device) =
                    tty_of(&mut self.backend).and_then(|t| t.cards.get_mut(&crtc.0))
                {
                    device.disabled.insert(crtc.1, connector);
                }
                continue;
            }
            let Some(mode) = self.pick_mode(&name, &connector, config.and_then(|c| c.mode)) else {
                continue;
            };
            if mode == current {
                continue;
            }
            let Some(tty) = tty_of(&mut self.backend) else {
                return;
            };
            let primary = tty.primary;
            let Some(device) = tty.cards.get_mut(&crtc.0) else {
                continue;
            };
            let target = device.render_node;
            let Some(surface) = device.surfaces.get_mut(&crtc.1) else {
                continue;
            };
            let format = surface.drm_output.with_compositor(|c| c.format());
            let Ok(mut renderer) = renderer_for(&mut tty.gpus, primary, target, Some(format))
            else {
                continue;
            };
            match surface
                .drm_output
                .use_mode::<_, OutputElement<TtyRenderer<'_>>>(
                    mode,
                    &mut renderer,
                    &DrmOutputRenderElements::default(),
                ) {
                Ok(()) => {
                    surface.mode = mode;
                    let wl_mode = Mode::from(mode);
                    surface
                        .output
                        .change_current_state(Some(wl_mode), None, None, None);
                    tracing::info!(name, size = ?wl_mode.size, refresh = wl_mode.refresh, "mode changed");
                }
                Err(e) => tracing::warn!(name, "cannot change the mode: {e}"),
            }
        }
        for (crtc, connector) in disabled {
            let name = format!(
                "{}-{}",
                connector.interface().as_str(),
                connector.interface_id()
            );
            if !self.output_settings(&name).is_some_and(|c| c.off) {
                if let Some(device) =
                    tty_of(&mut self.backend).and_then(|t| t.cards.get_mut(&crtc.0))
                {
                    device.disabled.remove(&crtc.1);
                }
                self.connector_connected(connector, crtc);
            }
        }
        let nodes: Vec<DrmNode> = tty_of(&mut self.backend)
            .map(|t| t.cards.keys().copied().collect())
            .unwrap_or_default();
        for node in nodes {
            self.let_gpu_sleep(node);
        }
        self.arrange_outputs();
    }

    fn center_pointer(&mut self) {
        let Some(area) = self.output_area() else {
            return;
        };
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let center = (area.x + area.w / 2.0, area.y + area.h / 2.0).into();
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        let time = smithay::backend::input::InputTime::now();
        let under = self.surface_under(center);
        pointer.motion(
            self,
            under,
            &smithay::input::pointer::MotionEvent {
                location: center,
                serial,
                time,
            },
        );
        pointer.frame(self);
    }

    fn input_device_added(&mut self, device: &mut smithay::reexports::input::Device) {
        let (touchpad, mouse) = (self.config.touchpad, self.config.mouse);
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        if device.has_capability(DeviceCapability::Pointer)
            || device.has_capability(DeviceCapability::Keyboard)
        {
            apply_pointer_settings(device, touchpad, mouse);
            tty.devices.push(device.clone());
        }
    }

    /// Applies the touchpad and mouse settings of the config to the connected devices.
    pub fn apply_input_settings(&mut self) {
        let (touchpad, mouse) = (self.config.touchpad, self.config.mouse);
        if let Some(tty) = tty_of(&mut self.backend) {
            for device in &mut tty.devices {
                apply_pointer_settings(device, touchpad, mouse);
            }
        }
    }

    fn pause_session(&mut self) {
        tracing::info!("session paused (switched to another TTY)");
        self.release_all_keys();
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        tty.libinput.suspend();
        for device in tty.cards.values_mut() {
            device.drm.pause();
        }
    }

    fn activate_session(&mut self) {
        tracing::info!("session active again");
        self.settle_again(true);
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        if tty.libinput.resume().is_err() {
            tracing::error!("cannot resume input");
        }
        for device in tty.cards.values_mut() {
            if let Err(e) = device.drm.lock().activate(false) {
                tracing::error!("cannot take the screens back: {e}");
            }
            for s in device.surfaces.values_mut() {
                s.waiting_vblank = false;
                s.queued = true;
            }
        }
        // Screens may have been plugged in or out while away.
        let nodes: Vec<DrmNode> = tty.cards.keys().copied().collect();
        for node in nodes {
            self.device_changed(node);
        }
        // Another session may have changed the colour tables.
        let kept: Vec<(Output, Vec<u16>)> = tty_of(&mut self.backend)
            .into_iter()
            .flat_map(|t| t.cards.values())
            .flat_map(|d| d.surfaces.values())
            .filter_map(|s| Some((s.output.clone(), s.gamma.clone()?)))
            .collect();
        for (output, ramp) in kept {
            self.set_gamma(&output, Some(&ramp));
        }
    }

    /// Switches to TTY `vt` (Ctrl+Alt+F1…F12).
    pub fn change_vt(&mut self, vt: i32) {
        if let Some(tty) = tty_of(&mut self.backend)
            && let Err(e) = tty.session.change_vt(vt)
        {
            tracing::warn!(vt, "cannot switch TTY: {e}");
        }
    }

    fn on_vblank(&mut self, crtc: Crtc, meta: Option<DrmEventMetadata>) {
        let now = monotonic_now();
        let Some(surface) = self.tty_surface(crtc) else {
            return;
        };
        let (time, hw_clock) = match meta.map(|m| m.time) {
            Some(DrmEventTime::Monotonic(t)) if !t.is_zero() => (t, true),
            _ => (now, false),
        };
        surface.waiting_vblank = false;
        surface.last_vblank = Some(time);
        let name = surface.output.name();
        surface.cycle = surface.cycle.wrapping_add(1);
        let refresh = refresh_interval(&surface.output);
        match surface.drm_output.frame_submitted() {
            Ok(Some(mut feedback)) => {
                let mut flags = wp_presentation_feedback::Kind::Vsync
                    | wp_presentation_feedback::Kind::HwCompletion;
                if hw_clock {
                    flags |= wp_presentation_feedback::Kind::HwClock;
                }
                let seq = meta.map_or(0, |m| m.sequence as u64);
                feedback.presented::<_, Monotonic>(time, Refresh::Fixed(refresh), seq, flags);
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("frame not shown: {e:?}"),
        }
        self.frames.shown(&name, std::time::Instant::now());
        self.settle_on_frame();
        self.next_frame(crtc);
    }

    /// At a vblank or when one was expected: draws again if something changed or moves on its
    /// own, otherwise lets the programs draw their next frame and waits for a change.
    fn next_frame(&mut self, crtc: Crtc) {
        let animating = self.animating() || self.monitors_off;
        let Some(surface) = self.tty_surface(crtc) else {
            return;
        };
        if surface.redraw || surface.cursor_animated || animating {
            self.render_tty(crtc);
        } else {
            let (output, cycle) = (surface.output.clone(), surface.cycle);
            self.send_frames_once(&output, cycle);
        }
    }

    /// Turns every screen off: their CRTCs are disabled, and the next frame drawn turns them
    /// on again in the same commit.
    pub fn tty_clear_screens(&mut self) {
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        for surface in tty.cards.values_mut().flat_map(|d| d.surfaces.values_mut()) {
            if let Err(e) = surface.drm_output.with_compositor(|c| c.clear()) {
                tracing::warn!("cannot turn a screen off: {e:?}");
            }
            surface.waiting_vblank = false;
            surface.queued = true;
        }
    }

    pub fn tty_wake_screens(&mut self) {
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        for surface in tty.cards.values_mut().flat_map(|d| d.surfaces.values_mut()) {
            surface.waiting_vblank = false;
            surface.queued = true;
            surface.redraw = true;
        }
    }

    fn tty_surface(&mut self, crtc: Crtc) -> Option<&mut Surface> {
        tty_of(&mut self.backend)?
            .cards
            .get_mut(&crtc.0)?
            .surfaces
            .get_mut(&crtc.1)
    }

    /// Something on the screens may have changed: they are drawn at the end of this event loop
    /// round, or on their vblank if a frame is still waiting for it.
    pub fn tty_queue_redraw(&mut self) {
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        for surface in tty.cards.values_mut().flat_map(|d| d.surfaces.values_mut()) {
            if surface.waiting_vblank {
                surface.redraw = true;
            } else {
                surface.queued = true;
            }
        }
    }

    pub fn tty_render_queued(&mut self) {
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let queued: Vec<Crtc> = tty
            .cards
            .iter()
            .flat_map(|(n, d)| d.surfaces.iter().map(move |(c, s)| ((*n, *c), s)))
            .filter(|(_, s)| s.queued)
            .map(|(c, _)| c)
            .collect();
        for crtc in queued {
            self.render_tty(crtc);
        }
    }

    /// Draws a frame on one screen. Without changes on it nothing is sent to the screen, and
    /// at the time the next vblank is expected programs get their frame callbacks.
    pub fn render_tty(&mut self, crtc: Crtc) {
        if self.needs_relayout {
            self.relayout();
        }
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let active = tty.session.is_active();
        let Some(surface) = tty
            .cards
            .get_mut(&crtc.0)
            .and_then(|d| d.surfaces.get_mut(&crtc.1))
        else {
            return;
        };
        surface.queued = false;
        if surface.waiting_vblank || !active {
            return;
        }
        surface.redraw = false;
        if let Some(t) = surface.timer.take() {
            self.loop_handle.remove(t);
        }
        let output = surface.output.clone();
        let off = self.monitors_off;
        let queued = !off && self.draw_tty(crtc, &output);
        let Some(surface) = self.tty_surface(crtc) else {
            return;
        };
        let cycle = surface.cycle;
        if !queued {
            let refresh = refresh_interval(&output);
            let now = monotonic_now();
            let wait = if off {
                crate::outputs::HIDDEN_FRAME_EVERY
            } else {
                next_vblank(now, surface.last_vblank, refresh) - now
            };
            let token = self
                .loop_handle
                .insert_source(Timer::from_duration(wait), move |_, _, state| {
                    if let Some(s) = state.tty_surface(crtc) {
                        s.timer = None;
                        s.cycle = s.cycle.wrapping_add(1);
                    }
                    state.next_frame(crtc);
                    TimeoutAction::Drop
                })
                .ok();
            if let Some(s) = self.tty_surface(crtc) {
                s.timer = token;
            }
        }
        self.refresh_snapshots();
        self.send_frames_once(&output, cycle);
        self.schedule_expiry();
    }

    /// Renders the screen and queues the frame; whether a frame was queued.
    fn draw_tty(&mut self, crtc: Crtc, output: &Output) -> bool {
        let frame_start = std::time::Instant::now();
        let Some(geometry) = self.space.output_geometry(output) else {
            return false;
        };
        let items = self.render_items();
        let banner = self.overlay(output);
        let preview = self.preview_view(output);
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let pointer_pos = pointer.current_location();
        let cursor_status = self.shown_cursor();
        let pointer_hidden = self.pointer_hidden;
        let recording = self.frames.recording;
        let time = self.start_time.elapsed();
        let Some(tty) = tty_of(&mut self.backend) else {
            return false;
        };
        let primary = tty.primary;
        let Some(device) = tty.cards.get_mut(&crtc.0) else {
            return false;
        };
        let target = device.render_node;
        let Some(surface) = device.surfaces.get_mut(&crtc.1) else {
            return false;
        };
        let format = surface.drm_output.with_compositor(|c| c.format());
        let Ok(mut renderer) = renderer_for(&mut tty.gpus, primary, target, Some(format)) else {
            return false;
        };
        let scale = output.current_scale().fractional_scale();
        let mut elements = Vec::new();
        surface.cursor_animated = false;
        if !pointer_hidden && geometry.to_f64().contains(pointer_pos) {
            let cursor = tty.cursors.render_cursor(
                &cursor_status,
                output.current_scale().integer_scale(),
                time.as_millis() as u32,
            );
            surface.cursor_animated = cursor.animated();
            elements.extend(crate::render::cursor_elements(
                &mut renderer,
                cursor,
                pointer_pos - geometry.loc.to_f64(),
                Scale::from(scale),
            ));
        }
        elements.extend(crate::render::output_elements(
            &mut renderer,
            &items,
            geometry.loc,
            scale,
            &banner,
            output.current_mode().map_or(0, |m| m.size.w),
            Some(output),
            preview.as_ref(),
        ));
        // Overlay planes are left out, as niri does: on some machines they cost more than they
        // save. A window covering the screen can still be shown directly on the primary plane.
        // A program's buffer can only be shown directly by the GPU that drew it.
        let flags = if target == primary {
            FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT_ANY | FrameFlags::ALLOW_CURSOR_PLANE_SCANOUT
        } else {
            FrameFlags::ALLOW_CURSOR_PLANE_SCANOUT
        };
        let result = surface
            .drm_output
            .render_frame(&mut renderer, &elements, banner.background, flags)
            .map(|frame| {
                if frame.needs_sync()
                    && let PrimaryPlaneElement::Swapchain(element) = &frame.primary_element
                    && let Err(e) = element.sync.wait()
                {
                    tracing::warn!("cannot wait for the frame to be drawn: {e:?}");
                }
                (frame.is_empty, frame.states)
            });
        if recording {
            let _ = crate::effects::AsGles::gles(&mut renderer)
                .with_context(|gl| unsafe { gl.Finish() });
        }
        drop(renderer);
        if recording && result.as_ref().is_ok_and(|r| !r.0) {
            self.frames
                .record(&output.name(), frame_start, frame_start.elapsed());
        }
        let states = match result {
            Ok((is_empty, states)) => {
                self.update_primary_scanout(output, &states);
                self.tty_send_dmabuf_feedback(crtc, output, &states);
                if is_empty {
                    return false;
                }
                states
            }
            Err(e) => {
                let e = match e {
                    smithay::backend::drm::compositor::RenderFrameError::PrepareFrame(e) => {
                        SwapBuffersError::from(e)
                    }
                    e => SwapBuffersError::TemporaryFailure(format!("{e:?}").into()),
                };
                if let SwapBuffersError::ContextLost(cause) = &e
                    && matches!(
                        cause.downcast_ref::<DrmError>(),
                        Some(DrmError::TestFailed(_))
                    )
                    && let Some(device) =
                        tty_of(&mut self.backend).and_then(|t| t.cards.get_mut(&crtc.0))
                {
                    tracing::warn!("screen state lost, resetting it");
                    let _ = device.drm.device_mut().reset_state();
                } else {
                    tracing::warn!("drawing failed: {e:?}");
                }
                return false;
            }
        };
        let feedback = self.presentation_feedback(output, &states);
        let Some(surface) = self.tty_surface(crtc) else {
            return false;
        };
        match surface.drm_output.queue_frame(feedback) {
            Ok(()) => {
                surface.waiting_vblank = true;
                true
            }
            Err(e) => {
                tracing::warn!("cannot show the frame: {e}");
                false
            }
        }
    }

    fn tty_send_dmabuf_feedback(
        &mut self,
        crtc: Crtc,
        output: &Output,
        states: &smithay::backend::renderer::element::RenderElementStates,
    ) {
        use smithay::{
            backend::renderer::element::utils::select_dmabuf_feedback,
            desktop::utils::surface_primary_scanout_output,
        };
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let Some(feedback) = tty
            .cards
            .get(&crtc.0)
            .and_then(|d| d.surfaces.get(&crtc.1))
            .and_then(|s| s.dmabuf_feedback.as_ref())
        else {
            return;
        };
        let select = |surface: &_, _: &_| {
            select_dmabuf_feedback(surface, states, &feedback.render, &feedback.scanout)
        };
        for window in self.windows.values() {
            window.send_dmabuf_feedback(output, surface_primary_scanout_output, select);
        }
        for layer in smithay::desktop::layer_map_for_output(output).layers() {
            layer.send_dmabuf_feedback(output, surface_primary_scanout_output, select);
        }
    }

    /// Takes a picture of a window with the renderer of the primary GPU.
    pub fn tty_snapshot(
        &mut self,
        surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
        geometry: smithay::utils::Rectangle<i32, smithay::utils::Logical>,
    ) -> Option<crate::snapshot::Snapshot> {
        let tty = tty_of(&mut self.backend)?;
        let primary = tty.primary;
        let mut renderer = tty.gpus.single_renderer(&primary).ok()?;
        let mut snapshot = crate::snapshot::take(&renderer, surface, geometry)?;
        let gles = renderer.as_mut().context_id();
        snapshot.detach::<MultiTexture>(|t| {
            let native = t.get::<GbmGlesBackend<GlesRenderer, DrmDeviceFd>>(&gles)?;
            MultiTexture::from_native_texture::<GbmGlesBackend<GlesRenderer, DrmDeviceFd>>(
                &gles, native,
            )
        });
        Some(snapshot)
    }

    pub fn tty_import_dmabuf(
        &mut self,
        dmabuf: &smithay::backend::allocator::dmabuf::Dmabuf,
    ) -> bool {
        let Some(tty) = tty_of(&mut self.backend) else {
            return false;
        };
        let primary = tty.primary;
        tty.gpus
            .single_renderer(&primary)
            .and_then(|mut r| r.import_dmabuf(dmabuf, None))
            .is_ok()
    }

    /// Lets clients start using a new buffer on the GPU before it is drawn.
    pub fn tty_early_import(
        &mut self,
        surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    ) {
        if let Some(tty) = tty_of(&mut self.backend) {
            let primary = tty.primary;
            if let Err(e) = tty.gpus.early_import(primary, surface) {
                tracing::trace!("early import failed: {e}");
            }
        }
    }
}

struct ModeInfo {
    width: i32,
    height: i32,
    hz: f64,
    preferred: bool,
}

/// Index of the mode to use: the one the config asks for, or the preferred one (the first
/// when none is marked). Without a refresh rate the highest one for the size is taken. A size
/// the screen does not have gives `Err` with the preferred mode.
fn choose_mode(
    modes: &[ModeInfo],
    want: Option<agentwm_config::OutputMode>,
) -> Result<Option<usize>, Option<usize>> {
    let preferred = modes
        .iter()
        .position(|m| m.preferred)
        .or((!modes.is_empty()).then_some(0));
    let Some(want) = want else {
        return Ok(preferred);
    };
    let same = modes
        .iter()
        .enumerate()
        .filter(|(_, m)| (m.width, m.height) == (want.width, want.height));
    let picked = match want.refresh {
        Some(r) => same.min_by(|(_, a), (_, b)| (a.hz - r).abs().total_cmp(&(b.hz - r).abs())),
        None => same.max_by(|(_, a), (_, b)| a.hz.total_cmp(&b.hz)),
    };
    picked.map(|(i, _)| Some(i)).ok_or(preferred)
}

fn tty_of(backend: &mut Backend) -> Option<&mut TtyData> {
    match backend {
        Backend::Tty(tty) => Some(tty),
        _ => None,
    }
}

fn apply_pointer_settings(
    device: &mut smithay::reexports::input::Device,
    touchpad: agentwm_config::Pointer,
    mouse: agentwm_config::Pointer,
) {
    let is_touchpad = device.config_tap_finger_count() > 0;
    let settings = if is_touchpad { touchpad } else { mouse };
    if is_touchpad {
        let _ = device.config_tap_set_enabled(settings.tap);
        let _ = device.config_dwt_set_enabled(settings.disable_while_typing);
    }
    if device.config_scroll_has_natural_scroll() {
        let _ = device.config_scroll_set_natural_scroll_enabled(settings.natural_scroll);
    }
    if device.config_accel_is_available() {
        let _ = device.config_accel_set_speed(settings.accel_speed);
        let _ = device.config_accel_set_profile(if settings.accel_flat {
            smithay::reexports::input::AccelProfile::Flat
        } else {
            smithay::reexports::input::AccelProfile::Adaptive
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(width: i32, height: i32, hz: f64, preferred: bool) -> ModeInfo {
        ModeInfo {
            width,
            height,
            hz,
            preferred,
        }
    }

    #[test]
    fn modes_are_chosen_from_the_config_or_the_screen() {
        let modes = [
            m(1920, 1080, 60.0, false),
            m(1920, 1080, 144.0, true),
            m(1280, 720, 60.0, false),
        ];
        let want = |width, height, refresh| {
            Some(agentwm_config::OutputMode {
                width,
                height,
                refresh,
            })
        };
        assert_eq!(choose_mode(&modes, None), Ok(Some(1)));
        assert_eq!(choose_mode(&modes, want(1920, 1080, None)), Ok(Some(1)));
        assert_eq!(
            choose_mode(&modes, want(1920, 1080, Some(59.9))),
            Ok(Some(0))
        );
        assert_eq!(choose_mode(&modes, want(1280, 720, None)), Ok(Some(2)));
        assert_eq!(choose_mode(&modes, want(800, 600, None)), Err(Some(1)));
        let unmarked = [m(1366, 768, 60.0, false)];
        assert_eq!(choose_mode(&unmarked, None), Ok(Some(0)));
        assert_eq!(choose_mode(&[], None), Ok(None));
    }
}

fn monotonic_now() -> Duration {
    Clock::<Monotonic>::new().now().into()
}

fn refresh_interval(output: &Output) -> Duration {
    let refresh = output
        .current_mode()
        .map_or(60_000, |m| m.refresh.max(1000));
    Duration::from_nanos(1_000_000_000_000 / refresh as u64)
}

/// The time of the first vblank after `now`, counting whole refresh intervals from the last
/// one seen, so a frame drawn on that timer lines up with the screen.
fn next_vblank(now: Duration, last: Option<Duration>, refresh: Duration) -> Duration {
    match last {
        Some(last) if last <= now && !refresh.is_zero() => {
            let passed = (now - last).as_nanos() / refresh.as_nanos();
            last + refresh * (passed as u32 + 1)
        }
        _ => now + refresh,
    }
}

#[cfg(test)]
mod timing_tests {
    use super::*;

    const HZ144: Duration = Duration::from_nanos(6_944_444);

    #[test]
    fn the_timer_lands_on_the_next_vblank_counted_from_the_last_one() {
        let last = Duration::from_millis(1000);
        let now = last + Duration::from_millis(3);
        assert_eq!(next_vblank(now, Some(last), HZ144), last + HZ144);
        let now = last + HZ144 * 5 + Duration::from_millis(1);
        assert_eq!(next_vblank(now, Some(last), HZ144), last + HZ144 * 6);
        assert_eq!(next_vblank(last, Some(last), HZ144), last + HZ144);
    }

    #[test]
    fn without_a_vblank_yet_the_timer_waits_one_refresh() {
        let now = Duration::from_millis(50);
        assert_eq!(next_vblank(now, None, HZ144), now + HZ144);
        let future = now + Duration::from_millis(5);
        assert_eq!(next_vblank(now, Some(future), HZ144), now + HZ144);
    }

    #[test]
    fn refresh_rates_turn_into_frame_lengths() {
        let mode = |refresh| Mode {
            size: (1920, 1080).into(),
            refresh,
        };
        let output = Output::new(
            "test".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: smithay::output::Subpixel::Unknown,
                make: String::new(),
                model: String::new(),
                serial_number: String::new(),
            },
        );
        output.change_current_state(Some(mode(144_002)), None, None, None);
        assert_eq!(refresh_interval(&output).as_micros(), 6944);
        output.change_current_state(Some(mode(60_000)), None, None, None);
        assert_eq!(refresh_interval(&output).as_micros(), 16666);
    }
}

/// Buffer formats for programs on one screen: `render` when they are drawn by the GPU,
/// `scanout` when they cover the screen and could be shown as they are, without a copy.
pub struct SurfaceFeedback {
    render: smithay::wayland::dmabuf::DmabufFeedback,
    scanout: smithay::wayland::dmabuf::DmabufFeedback,
}

/// The formats are limited to ones the GPU can also draw, so a buffer that cannot be shown
/// directly can still be drawn. Taken from niri (github.com/YaLTeR/niri, v26.04,
/// src/backend/tty.rs `surface_dmabuf_feedback`).
fn surface_feedback(
    drm_output: &DrmOutput<Allocator, Exporter, Feedback, DrmDeviceFd>,
    render_formats: &FormatSet,
    primary: DrmNode,
    scanout: DrmNode,
) -> Option<SurfaceFeedback> {
    use smithay::reexports::wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1::TrancheFlags;
    let (primary_plane, any_plane) = drm_output.with_compositor(|c| {
        let surface = c.surface();
        let primary_plane = surface.plane_info().formats.clone();
        let any_plane: FormatSet = primary_plane
            .iter()
            .chain(
                surface
                    .planes()
                    .overlay
                    .iter()
                    .flat_map(|p| p.formats.iter()),
            )
            .copied()
            .collect();
        (primary_plane, any_plane)
    });
    let primary_plane: Vec<_> = primary_plane
        .intersection(render_formats)
        .copied()
        .collect();
    let any_plane: Vec<_> = any_plane.intersection(render_formats).copied().collect();
    let builder = DmabufFeedbackBuilder::new(primary.dev_id(), render_formats.clone());
    let render = builder.clone().build().ok()?;
    let scanout = builder
        .add_preference_tranche(
            scanout.dev_id(),
            TrancheFlags::Scanout,
            primary_plane,
            0..=u32::MAX,
        )
        .add_preference_tranche(
            scanout.dev_id(),
            TrancheFlags::Scanout,
            any_plane,
            0..=u32::MAX,
        )
        .build()
        .ok()?;
    Some(SurfaceFeedback { render, scanout })
}

/// A renderer drawing on the primary GPU into buffers of `target`: copied there when it is
/// another GPU, in `format` (the screen's, or a common one before the screen exists).
fn renderer_for(
    gpus: &mut Gpus,
    primary: DrmNode,
    target: DrmNode,
    format: Option<Fourcc>,
) -> anyhow::Result<TtyRenderer<'_>> {
    let renderer = if target == primary {
        gpus.single_renderer(&primary)
    } else {
        gpus.renderer(&primary, &target, format.unwrap_or(Fourcc::Xrgb8888))
    };
    renderer.map_err(|e| anyhow!("renderer: {e}"))
}
