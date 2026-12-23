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

/// The screens' refresh: every 16 ms, or `AGENTWM_HEADLESS_HZ` times a second (as 144, to
/// measure frame pacing at a real screen's rate).
fn frame() -> Duration {
    hz().map_or(Duration::from_millis(16), |hz| {
        Duration::from_secs_f64(1.0 / hz)
    })
}

/// `AGENTWM_HEADLESS_TRACE` names a directory: each frame drawn while the switcher shows (and
/// the one after) adds a line to `frames.txt` there: the refresh number, when the frame began
/// and how long it took with the GPU done (ms), the time the switcher moved by (ms), its scale
/// and opacity, how many pictures the compositor's own interface has painted so far, and the
/// animation clock the switcher moved by (ms; read later in the frame than its beginning). With
/// `AGENTWM_HEADLESS_DUMP` set too, each such frame is also saved there as a PNG: whole, or only
/// the part `x,y,w,h` when it says so.
fn trace() -> Option<&'static (std::time::Instant, std::path::PathBuf)> {
    static TRACE: std::sync::OnceLock<Option<(std::time::Instant, std::path::PathBuf)>> =
        std::sync::OnceLock::new();
    TRACE
        .get_or_init(|| {
            let dir = std::path::PathBuf::from(std::env::var_os("AGENTWM_HEADLESS_TRACE")?);
            std::fs::create_dir_all(&dir).ok()?;
            Some((std::time::Instant::now(), dir))
        })
        .as_ref()
}

fn dump_frame(
    renderer: &mut GlesRenderer,
    framebuffer: &smithay::backend::renderer::gles::GlesTarget<'_>,
    size: smithay::utils::Size<i32, smithay::utils::Physical>,
    path: &std::path::Path,
) {
    use smithay::{backend::renderer::ExportMem, utils::Rectangle};
    let Ok(part) = std::env::var("AGENTWM_HEADLESS_DUMP") else {
        return;
    };
    let part: Vec<i32> = part.split(',').filter_map(|n| n.parse().ok()).collect();
    let rect = match part[..] {
        [x, y, w, h] => Rectangle::new((x, y).into(), (w, h).into()),
        _ => Rectangle::from_size((size.w, size.h).into()),
    };
    let saved = renderer
        .copy_framebuffer(framebuffer, rect, Fourcc::Abgr8888)
        .map_err(anyhow::Error::from)
        .and_then(|m| {
            let bytes = renderer.map_texture(&m)?;
            let (w, h) = (rect.size.w as u32, rect.size.h as u32);
            crate::render::write_png(path, w, h, bytes, false, png::Compression::NoCompression)
        });
    if let Err(err) = saved {
        tracing::warn!("{}: {err}", path.display());
    }
}

fn hz() -> Option<f64> {
    static HZ: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    *HZ.get_or_init(|| {
        std::env::var("AGENTWM_HEADLESS_HZ")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|hz| *hz >= 1.0)
    })
}

/// With `AGENTWM_HEADLESS_ON_DEMAND` a refresh is drawn only when something asked for it or
/// moves, by the rule a real screen follows; otherwise every refresh is, also at rest.
fn on_demand() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("AGENTWM_HEADLESS_ON_DEMAND").is_some())
}

pub struct HeadlessData {
    pub renderer: GlesRenderer,
    /// Something asked for a redraw since the last refresh.
    pub queued: bool,
    screens: HashMap<String, Screen>,
}

/// What a screen was drawn into, and its refresh cycles.
struct Screen {
    buffer: GlesRenderbuffer,
    damage: OutputDamageTracker,
    /// The mode size and scale the buffer was made for.
    size: (smithay::utils::Size<i32, smithay::utils::Physical>, f64),
    turn: smithay::utils::Transform,
    cycle: u32,
    /// The buffer's age for the next frame (0: drawn whole).
    age: usize,
    /// Whether the last frame had the switcher in it, for the trace.
    traced: bool,
    /// The same for the island: whether it moved on the frame before.
    traced_pieces: [bool; 2],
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
            refresh: hz().map_or(60_000, |hz| (hz * 1000.0).round() as i32),
        };
        let _global = output
            .create_global_with_filter::<State, _>(&state.display_handle, crate::agents::for_user);
        output.change_current_state(Some(mode), None, None, None);
        output.set_preferred(mode);
        state.add_output(&output);
    }
    state.backend = Backend::Headless(Box::new(HeadlessData {
        renderer,
        queued: true,
        screens: HashMap::new(),
    }));
    state.needs_relayout = true;
    if std::env::var_os("AGENTWM_HEADLESS_STEPPED").is_some() {
        state.stepped_clock = Some(state.anim_now());
    }

    // Refreshes on a fixed beat, as a screen's vblanks, however long a frame took.
    let mut next = std::time::Instant::now() + frame();
    // While this file exists every screen is unplugged, for tests.
    let unplug = std::env::var_os("AGENTWM_HEADLESS_UNPLUG").map(std::path::PathBuf::from);
    let mut unplugged: Vec<Output> = Vec::new();
    event_loop
        .handle()
        .insert_source(Timer::from_duration(frame()), move |_, _, state| {
            if let Some(now) = &mut state.stepped_clock {
                *now += frame();
            }
            if let Some(file) = &unplug {
                if !file.exists() {
                    for output in unplugged.drain(..) {
                        state.add_output(&output);
                    }
                } else if unplugged.is_empty() {
                    unplugged = state.user_outputs();
                    for output in &unplugged {
                        state.remove_output(output);
                    }
                }
            }
            let draw = !on_demand() || state.headless_wants_frame();
            for output in state.user_outputs().iter().filter(|_| draw) {
                state.headless_frame(output);
            }
            if draw && on_demand() {
                // A notice that goes by itself wakes a resting screen.
                state.schedule_expiry();
            }
            next += frame();
            let now = std::time::Instant::now();
            while next <= now {
                next += frame();
            }
            TimeoutAction::ToInstant(next)
        })
        .map_err(|e| anyhow!("frame timer: {e}"))?;
    Ok(())
}

impl State {
    /// Whether a real screen would draw this refresh (`next_frame` in tty.rs).
    fn headless_wants_frame(&mut self) -> bool {
        let animating = self.animating();
        let Backend::Headless(data) = &mut self.backend else {
            return false;
        };
        std::mem::take(&mut data.queued) || animating
    }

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
                Refresh::Fixed(frame()),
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
            let buffer = data
                .renderer
                .create_buffer(Fourcc::Abgr8888, (mode.size.w, mode.size.h).into())
                .ok()?;
            let damage = OutputDamageTracker::new(mode.size, scale, output.current_transform());
            data.screens.insert(
                name.clone(),
                Screen {
                    buffer,
                    damage,
                    size: (mode.size, scale),
                    turn: output.current_transform(),
                    cycle: 0,
                    age: 0,
                    traced: false,
                    traced_pieces: [false; 2],
                },
            );
        }
        let screen = data.screens.get_mut(&name)?;
        screen.cycle = screen.cycle.wrapping_add(1);
        // AGENTWM_HEADLESS_DAMAGE draws only what changed into the buffer as it was, as a real
        // screen does, and screenshots read that buffer: for tests of damage.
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
        let mut framebuffer = data.renderer.bind(&mut screen.buffer).ok()?;
        let result = screen
            .damage
            .render_output(
                &mut data.renderer,
                &mut framebuffer,
                screen.age,
                &elements,
                overlay.background,
            )
            .ok()?;
        screen.age = usize::from(damaged);
        if let Some(trace) = trace() {
            // What glass cost this frame: copies of what is behind and probe reads, in all.
            let (copies, reads) = crate::glass::copies_and_reads();
            let line = format!("{} {copies} {reads}\n", screen.cycle);
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(trace.1.join(format!("glass-{name}.txt")))
            {
                let _ = f.write_all(line.as_bytes());
            }
        }
        if let Some(trace) = trace() {
            let _ = data.renderer.with_context(|gl| unsafe { gl.Finish() });
            let took = frame_start.elapsed();
            // The island, while it moves and on the frame it came to rest: when the frame
            // began and how long it took, how far its motion went, its size, the content's
            // opacity, how far the "!" and the share dot are apart, how many CPU paints there
            // were so far, and the opacity of what shows on the body and of the dot.
            let moving = self.island.moving();
            let was = std::mem::replace(&mut screen.traced_pieces, [moving, false])[0];
            let dump = moving || was;
            if let Some([dt, w, h, a, l, r, shown, dot]) = self.island.drawn(&name).filter(|_| dump)
            {
                let line = format!(
                    "{} {:.3} {:.3} {:.4} {:.3} {:.3} {:.5} {:.5} {:.5} {} {:.5} {:.5}\n",
                    screen.cycle,
                    frame_start.duration_since(trace.0).as_secs_f64() * 1000.0,
                    took.as_secs_f64() * 1000.0,
                    dt * 1000.0,
                    w,
                    h,
                    a,
                    l,
                    r,
                    self.own_ui.paints.len(),
                    shown,
                    dot,
                );
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(trace.1.join("island.txt"))
                {
                    let _ = f.write_all(line.as_bytes());
                }
            }
            if dump {
                let path = trace.1.join(format!("p{:06}.png", screen.cycle));
                dump_frame(&mut data.renderer, &framebuffer, mode.size, &path);
            }
        }
        if let Some(trace) = trace() {
            let _ = data.renderer.with_context(|gl| unsafe { gl.Finish() });
            let took = frame_start.elapsed();
            let shown = overlay.switcher.is_some();
            let was = std::mem::replace(&mut screen.traced, shown);
            if shown || was {
                let [dt, s, a] = self
                    .switcher_look
                    .drawn
                    .filter(|_| shown)
                    .unwrap_or_default();
                let line = format!(
                    "{} {:.3} {:.3} {:.4} {:.5} {:.5} {} {:.6}\n",
                    screen.cycle,
                    frame_start.duration_since(trace.0).as_secs_f64() * 1000.0,
                    took.as_secs_f64() * 1000.0,
                    dt * 1000.0,
                    s,
                    a,
                    self.own_ui.paints.len(),
                    self.switcher_look.last.unwrap_or_default().as_secs_f64() * 1000.0,
                );
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(trace.1.join("frames.txt"))
                {
                    let _ = f.write_all(line.as_bytes());
                }
                let path = trace.1.join(format!("{:06}.png", screen.cycle));
                dump_frame(&mut data.renderer, &framebuffer, mode.size, &path);
            }
        }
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
        let framebuffer = self.renderer.bind(&mut screen.buffer).ok()?;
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
