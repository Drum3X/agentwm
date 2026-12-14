//! Backend without any display: windows are laid out and drawn (with GLES on a surfaceless EGL
//! display, the way niri does, so shaders work as on a real screen) on every frame,
//! with damage tracking, so frame callbacks and presentation feedback follow what is shown,
//! as on a real screen. Used by tests and CI. It can show several screens, named HEADLESS-1,
//! HEADLESS-2 and so on.

use std::{collections::HashMap, time::Duration};

use anyhow::{Context, anyhow};
use smithay::{
    backend::{
        allocator::Fourcc,
        egl::{EGLContext, EGLDisplay, native::EGLSurfacelessDisplay},
        renderer::{
            Bind, Offscreen,
            damage::OutputDamageTracker,
            element::RenderElementStates,
            gles::{GlesRenderbuffer, GlesRenderer},
        },
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::{
        EventLoop,
        timer::{TimeoutAction, Timer},
    },
};

use crate::{backend::Backend, state::State};

const FRAME: Duration = Duration::from_millis(16);

pub struct HeadlessData {
    pub renderer: GlesRenderer,
    screens: HashMap<String, Screen>,
}

/// What a screen was drawn into, and its refresh cycles.
struct Screen {
    /// The buffers it is drawn into in turn (as a real screen's swap chain), each with the cycle
    /// it was last drawn on (0: never), and the one drawn last.
    buffers: Vec<(GlesRenderbuffer, u32)>,
    last: usize,
    damage: OutputDamageTracker,
    /// The mode size and scale the buffer was made for.
    size: (smithay::utils::Size<i32, smithay::utils::Physical>, f64),
    turn: smithay::utils::Transform,
    cycle: u32,
}

pub fn init(
    event_loop: &mut EventLoop<'static, State>,
    state: &mut State,
    sizes: &[(i32, i32)],
) -> anyhow::Result<()> {
    // SAFETY: the display lives as long as the context made from it, inside the renderer.
    let display = unsafe { EGLDisplay::new(EGLSurfacelessDisplay) }.context("EGL display")?;
    let context = EGLContext::new(&display).context("EGL context")?;
    let renderer = unsafe { GlesRenderer::new(context) }.context("GLES renderer")?;
    for (i, (w, h)) in sizes.iter().enumerate() {
        let output = Output::new(
            format!("HEADLESS-{}", i + 1),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "agentwm".into(),
                model: "Headless".into(),
                serial_number: i.to_string(),
            },
        );
        let mode = Mode {
            size: (*w, *h).into(),
            refresh: 60_000,
        };
        let _global = output
            .create_global_with_filter::<State, _>(&state.display_handle, crate::agents::for_user);
        output.change_current_state(Some(mode), None, None, None);
        output.set_preferred(mode);
        state.add_output(&output);
    }
    state.backend = Backend::Headless(Box::new(HeadlessData {
        renderer,
        screens: HashMap::new(),
    }));
    state.needs_relayout = true;

    event_loop
        .handle()
        .insert_source(Timer::from_duration(FRAME), |_, _, state| {
            for output in state.user_outputs() {
                state.headless_frame(&output);
            }
            TimeoutAction::ToDuration(FRAME)
        })
        .map_err(|e| anyhow!("frame timer: {e}"))?;
    Ok(())
}

impl State {
    /// One refresh of a screen: draw what changed, then tell the programs shown on it that
    /// their frame is on screen and they may draw the next one.
    fn headless_frame(&mut self, output: &Output) {
        use smithay::{
            reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind,
            utils::{Clock, Monotonic},
            wayland::presentation::Refresh,
        };
        if self.monitors_off {
            self.send_frames_once(output, 0);
            return;
        }
        if self.needs_relayout {
            self.relayout();
        }
        let Some((states, cycle)) = self.headless_draw(output) else {
            return;
        };
        self.update_primary_scanout(output, &states);
        self.send_frames_once(output, cycle);
        self.presentation_feedback(output, &states)
            .presented::<_, Monotonic>(
                Clock::<Monotonic>::new().now(),
                Refresh::Fixed(FRAME),
                cycle as u64,
                Kind::Vsync,
            );
    }

    fn headless_draw(&mut self, output: &Output) -> Option<(RenderElementStates, u32)> {
        let frame_start = std::time::Instant::now();
        let mode = output.current_mode()?;
        let output_loc = self.space.output_geometry(output)?.loc;
        let items = self.render_items();
        let overlay = self.overlay(output);
        let preview = self.preview_view(output);
        let Backend::Headless(data) = &mut self.backend else {
            return None;
        };
        let scale = output.current_scale().fractional_scale();
        let name = output.name();
        if data
            .screens
            .get(&name)
            .is_none_or(|s| s.size != (mode.size, scale) || s.turn != output.current_transform())
        {
            // AGENTWM_HEADLESS_DAMAGE draws only what changed into the buffer as it was, as a real
            // screen does, and screenshots read that buffer: for tests of damage. Its number is
            // how many buffers take turns (a real screen has two or three), 1 if it is not one.
            let count = std::env::var("AGENTWM_HEADLESS_DAMAGE")
                .ok()
                .filter(|v| !v.is_empty())
                .map_or(1, |v| v.parse::<usize>().unwrap_or(1).clamp(1, 4));
            let mut buffers = Vec::new();
            for _ in 0..count {
                let buffer = data
                    .renderer
                    .create_buffer(Fourcc::Abgr8888, (mode.size.w, mode.size.h).into())
                    .ok()?;
                buffers.push((buffer, 0));
            }
            let damage = OutputDamageTracker::new(mode.size, scale, output.current_transform());
            data.screens.insert(
                name.clone(),
                Screen {
                    buffers,
                    last: 0,
                    damage,
                    size: (mode.size, scale),
                    turn: output.current_transform(),
                    cycle: 0,
                },
            );
        }
        let screen = data.screens.get_mut(&name)?;
        screen.cycle = screen.cycle.wrapping_add(1);
        let damaged = !std::env::var("AGENTWM_HEADLESS_DAMAGE")
            .unwrap_or_default()
            .is_empty();
        let elements = crate::render::output_elements(
            &mut data.renderer,
            &items,
            output_loc,
            scale,
            &overlay,
            mode.size.w,
            Some(output),
            preview.as_ref(),
        );
        let turn = (screen.last + 1) % screen.buffers.len();
        let cycle = screen.cycle;
        let (buffer, drawn_on) = &mut screen.buffers[turn];
        let age = if damaged && *drawn_on > 0 {
            cycle.wrapping_sub(*drawn_on) as usize
        } else {
            0
        };
        *drawn_on = cycle;
        screen.last = turn;
        let mut framebuffer = data.renderer.bind(buffer).ok()?;
        let result = screen
            .damage
            .render_output(
                &mut data.renderer,
                &mut framebuffer,
                age,
                &elements,
                overlay.background,
            )
            .ok()?;
        if self.frames.recording {
            let _ = data.renderer.with_context(|gl| unsafe { gl.Finish() });
            self.frames
                .record(&name, frame_start, frame_start.elapsed());
        }
        Some((result.states, screen.cycle))
    }
}

impl HeadlessData {
    /// The screen as last drawn into its own buffer, when AGENTWM_HEADLESS_DAMAGE is set.
    pub fn drawn(&mut self, output: &Output) -> Option<(u32, u32, Vec<u8>)> {
        use smithay::backend::renderer::{ExportMem, Renderer as _};
        if std::env::var("AGENTWM_HEADLESS_DAMAGE")
            .unwrap_or_default()
            .is_empty()
        {
            return None;
        }
        let screen = self.screens.get_mut(&output.name())?;
        let size = screen.size.0;
        let last = screen.last;
        let framebuffer = self.renderer.bind(&mut screen.buffers[last].0).ok()?;
        let rect = smithay::utils::Rectangle::from_size((size.w, size.h).into());
        let mapping = self
            .renderer
            .copy_framebuffer(&framebuffer, rect, Fourcc::Abgr8888)
            .ok()?;
        drop(framebuffer);
        self.renderer
            .wait(&smithay::backend::renderer::sync::SyncPoint::signaled())
            .ok();
        let bytes = self.renderer.map_texture(&mapping).ok()?.to_vec();
        Some((size.w as u32, size.h as u32, bytes))
    }
}
