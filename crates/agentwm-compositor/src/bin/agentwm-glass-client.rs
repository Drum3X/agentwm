//! A small shell surface with a glass button, as the shell will make them (agentwm-glass-v1): a
//! 240x100 layer surface along the top of the screen, see-through, with Liquid Glass UI's
//! button under it. The button swells, lights up and is pulled as the pointer works it; each
//! frame's lens goes with that frame's commit.
//! Usage: agentwm-glass-client [--log PATH] [--clicks PATH]
//! `--log` writes "state glass" or "state plain" whenever agentwm says which it draws. Without
//! the global (as for an agent's programs) it writes "state none" and ends.
//! `--clicks` writes "click" each time the button is pressed and let go over it.

use std::io::Write;

use agentwm_gfx::liquid::{Button, Pointer};
use agentwm_protocols::client::{
    agentwm_glass_manager_v1::AgentwmGlassManagerV1,
    agentwm_glass_v1::{self, AgentwmGlassV1},
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, QueueHandle, WEnum,
        globals::registry_queue_init,
        protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};

const SIZE: (u32, u32) = (240, 100);
const BODY: [f32; 4] = [40.0, 26.0, 160.0, 48.0];

struct App {
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    layer: LayerSurface,
    glass: AgentwmGlassV1,
    button: Button,
    pointer: Pointer,
    configured: bool,
    waiting: bool,
    last: Option<u32>,
    log: Option<std::fs::File>,
    clicks: Option<std::fs::File>,
}

fn main() {
    let mut log = None;
    let mut clicks = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args.next().unwrap_or_default();
        match arg.as_str() {
            "--log" => log = Some(std::fs::File::create(value).expect("log")),
            "--clicks" => clicks = Some(std::fs::File::create(value).expect("clicks")),
            other => panic!("unknown argument {other}"),
        }
    }
    let conn = Connection::connect_to_env().expect("wayland");
    let (globals, mut queue) = registry_queue_init(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layers = LayerShell::bind(&globals, &qh).expect("layer shell");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let Ok(manager) = globals.bind::<AgentwmGlassManagerV1, _, _>(&qh, 1..=1, Quiet) else {
        if let Some(file) = &mut log {
            let _ = writeln!(file, "state none");
        }
        return;
    };
    for global in globals.contents().clone_list() {
        if global.interface == "wl_seat" {
            let _: wl_seat::WlSeat =
                globals
                    .registry()
                    .bind(global.name, global.version.min(5), &qh, Quiet);
        }
    }
    let surface = compositor.create_surface(&qh);
    let glass = manager.get_glass(&surface, &qh, Quiet);
    let layer = layers.create_layer_surface(&qh, surface, Layer::Top, Some("glass-test"), None);
    layer.set_anchor(Anchor::TOP);
    layer.set_size(SIZE.0, SIZE.1);
    layer.commit();
    let pool = SlotPool::new((SIZE.0 * SIZE.1 * 4) as usize, &shm).expect("shm pool");
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        shm,
        pool,
        layer,
        glass,
        button: Button::new(),
        pointer: Pointer::default(),
        configured: false,
        waiting: false,
        last: None,
        log,
        clicks,
    };
    loop {
        if queue.blocking_dispatch(&mut app).is_err() {
            return;
        }
    }
}

impl App {
    /// Moves the button on to `time` (ms), sends this frame's lens with a see-through buffer,
    /// and asks for the next frame while anything moves.
    fn draw(&mut self, qh: &QueueHandle<Self>, time: Option<u32>) {
        if !self.configured {
            return;
        }
        let dt = match (self.last, time) {
            (Some(a), Some(b)) => (b.wrapping_sub(a) as f32 / 1000.0).clamp(0.0, 1.0 / 30.0),
            _ => 0.0,
        };
        self.last = time.or(self.last);
        let moving = self.button.step(BODY, 24.0, self.pointer, dt);
        let lens = self.button.lens(BODY, None, [0.87, 0.875, 0.886]);
        self.glass.reset();
        self.glass
            .add_lens(serde_json::to_vec(&lens).expect("a lens is JSON"));
        let (w, h) = SIZE;
        let (buffer, canvas) = self
            .pool
            .create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888)
            .expect("buffer");
        canvas.fill(0);
        let surface = self.layer.wl_surface();
        buffer.attach_to(surface).expect("attach");
        surface.damage_buffer(0, 0, w as i32, h as i32);
        self.waiting = moving;
        if moving {
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
        } else {
            self.last = None;
        }
        self.layer.commit();
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        std::process::exit(0);
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.configured = true;
        self.draw(qh, None);
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        time: u32,
    ) {
        self.draw(qh, Some(time));
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);

struct Quiet;

impl smithay_client_toolkit::dispatch2::Dispatch2<AgentwmGlassManagerV1, App> for Quiet {
    fn event(
        &self,
        _: &mut App,
        _: &AgentwmGlassManagerV1,
        _: <AgentwmGlassManagerV1 as smithay_client_toolkit::reexports::client::Proxy>::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<AgentwmGlassV1, App> for Quiet {
    fn event(
        &self,
        app: &mut App,
        _: &AgentwmGlassV1,
        event: agentwm_glass_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        let agentwm_glass_v1::Event::State { state } = event else {
            return;
        };
        let word = match state {
            WEnum::Value(agentwm_glass_v1::State::Glass) => "glass",
            _ => "plain",
        };
        if let Some(file) = &mut app.log {
            let _ = writeln!(file, "state {word}");
            let _ = file.flush();
        }
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<wl_seat::WlSeat, App> for Quiet {
    fn event(
        &self,
        _: &mut App,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &Connection,
        qh: &QueueHandle<App>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = event
            && c.contains(wl_seat::Capability::Pointer)
        {
            seat.get_pointer(qh, Quiet);
        }
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<wl_pointer::WlPointer, App> for Quiet {
    fn event(
        &self,
        app: &mut App,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &Connection,
        qh: &QueueHandle<App>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            }
            | wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                app.pointer.at = Some([surface_x as f32, surface_y as f32]);
            }
            wl_pointer::Event::Leave { .. } => app.pointer.at = None,
            wl_pointer::Event::Button { state, .. } => {
                let down = state == WEnum::Value(wl_pointer::ButtonState::Pressed);
                let over = app
                    .pointer
                    .at
                    .is_some_and(|at| Button::over(BODY, 24.0, at));
                if app.pointer.down
                    && !down
                    && over
                    && let Some(file) = &mut app.clicks
                {
                    let _ = writeln!(file, "click");
                    let _ = file.flush();
                }
                app.pointer.down = down;
            }
            _ => return,
        }
        if !app.waiting {
            app.draw(qh, None);
        }
    }
}
