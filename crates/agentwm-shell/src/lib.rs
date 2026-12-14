//! agentwm's shell: islands of Liquid Glass UI along the screen, drawn by the shell and laid on
//! glass agentwm draws under them (agentwm-glass-v1). So far one island, the clock, at the top
//! of each screen's middle.

use std::{io::Write, os::fd::AsRawFd, time::Duration};

use agentwm_gfx::liquid::{Pointer, controls::Layer as Canvas};
use agentwm_protocols::client::{
    agentwm_glass_manager_v1::AgentwmGlassManagerV1,
    agentwm_glass_v1::{self, AgentwmGlassV1},
};
use agentwm_ui::{Align, Colour, Fonts, Icon, Item, MenuItem, Node, Style, Ui};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
    delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, QueueHandle, WEnum,
        globals::registry_queue_init,
        protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_subsurface, wl_surface},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
    subcompositor::SubcompositorState,
};

/// The surface the clock island lies in: room around the glass for its swell and its pull.
const SURFACE: (u32, u32) = (200, 64);
/// Space windows keep clear below the top edge for the islands.
const ZONE: i32 = 52;
/// How long the text takes to get most of the way to its colour on newly light or dark glass
/// (as agentwm fades the glass), in seconds.
const TONE_FADE: f32 = 0.12;
/// The page colour glass is shaded for before agentwm says what lies behind it.
const PAGE: [f32; 3] = [0.87, 0.875, 0.886];

/// How the shell runs: where it writes what it did, for tests.
#[derive(Debug, Default)]
pub struct Options {
    pub log: Option<String>,
    /// Instead of the islands, a gallery of components over the whole screen, laid out from
    /// a point, for setting them beside the kit's: `buttons`.
    pub gallery: Option<(String, [f32; 2])>,
}

struct Shell {
    gallery: Option<(String, [f32; 2])>,
    size: (u32, u32),
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    layer: LayerSurface,
    glass: Option<AgentwmGlassV1>,
    ui: Ui,
    pointer: Pointer,
    dark: bool,
    /// How dark the text is now, fading toward `dark`.
    dark_mix: Option<f32>,
    /// How light the page under each lens is, as agentwm last told (by the lens's index), and
    /// the glass each lens was for when last drawn.
    lights: Vec<Option<f32>>,
    lens_ids: Vec<u32>,
    /// Something changed since it was last drawn.
    dirty: bool,
    plain: bool,
    scale: i32,
    configured: bool,
    waiting: bool,
    last: Option<u32>,
    shown: String,
    log: Option<std::fs::File>,
    script: Option<Script>,
    /// A layer above the glass agentwm lays over the shell's content, for what a lens carries in
    /// front of it (Tabs' selected label on its frost), and whether it shows something now.
    front: Option<(wl_subsurface::WlSubsurface, wl_surface::WlSurface)>,
    front_shown: bool,
}

/// For comparing motion frame by frame with the kit's (AGENTWM_SHELL_SCRIPT): from the first
/// time the pointer comes in, each frame steps exactly 1/60 s, the button goes down and up
/// and the pointer moves on the frames given; after the last event it runs as it would, and at
/// `stop` all stands still.
/// "down@1 up@4 move:200,90@10 stop@30".
#[derive(Debug, Default)]
struct Script {
    events: Vec<(u32, ScriptEvent)>,
    stop: u32,
    frame: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
enum ScriptEvent {
    Down,
    Up,
    Move([f32; 2]),
}

impl Script {
    fn parse(text: &str) -> Option<Script> {
        let mut script = Script::default();
        for word in text.split_whitespace() {
            let (what, at) = word.split_once('@')?;
            let at: u32 = at.parse().ok()?;
            let event = match what {
                "down" => ScriptEvent::Down,
                "up" => ScriptEvent::Up,
                "stop" => {
                    script.stop = at;
                    continue;
                }
                _ => {
                    let (x, y) = what.strip_prefix("move:")?.split_once(',')?;
                    ScriptEvent::Move([x.parse().ok()?, y.parse().ok()?])
                }
            };
            script.events.push((at, event));
        }
        Some(script)
    }
}

/// Runs the shell until agentwm goes away.
pub fn run(options: Options) {
    let conn = Connection::connect_to_env().expect("no Wayland display");
    let (globals, mut queue) = registry_queue_init(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layers = LayerShell::bind(&globals, &qh).expect("layer shell");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    for global in globals.contents().clone_list() {
        if global.interface == "wl_seat" {
            let _: wl_seat::WlSeat =
                globals
                    .registry()
                    .bind(global.name, global.version.min(5), &qh, Quiet);
        }
    }
    let surface = compositor.create_surface(&qh);
    let glass = globals
        .bind::<AgentwmGlassManagerV1, _, _>(&qh, 1..=1, Quiet)
        .ok()
        .map(|manager| manager.get_glass(&surface, &qh, Quiet));
    let layer = layers.create_layer_surface(&qh, surface, Layer::Top, Some("agentwm-shell"), None);
    let front = SubcompositorState::bind(compositor.wl_compositor().clone(), &globals, &qh)
        .ok()
        .map(|sub| {
            let (subsurface, surface) = sub.create_subsurface(layer.wl_surface().clone(), &qh);
            subsurface.set_position(0, 0);
            // (It takes no input: the pointer goes to the shell's own surface beneath.)
            if let Ok(region) = Region::new(&compositor) {
                surface.set_input_region(Some(region.wl_region()));
            }
            (subsurface, surface)
        });
    let mut ui = Ui::new(Fonts::system());
    let mut size = SURFACE;
    // A gallery gets a surface just around it (with room for items that open and for the glass's
    // shadow): drawing a whole screen on the CPU every frame is too slow to keep up.
    let gallery = options.gallery.map(|(name, at)| {
        let [w, h] = ui.measure(&gallery(&name, &ui));
        let corner = [
            (at[0] - 40.0).max(0.0).floor(),
            (at[1] - 40.0).max(0.0).floor(),
        ];
        // (Below, room for a card's shadow and a popup's list.)
        size = (
            (w + 240.0 + at[0] - corner[0]).ceil() as u32,
            (h + 300.0 + at[1] - corner[1]).ceil() as u32,
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_margin(corner[1] as i32, 0, 0, corner[0] as i32);
        layer.set_exclusive_zone(-1);
        (name, [at[0] - corner[0], at[1] - corner[1]])
    });
    if gallery.is_some() {
        layer.set_size(size.0, size.1);
    } else {
        layer.set_anchor(Anchor::TOP);
        layer.set_size(SURFACE.0, SURFACE.1);
        layer.set_exclusive_zone(ZONE);
    }
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.commit();
    let pool = SlotPool::new((SURFACE.0 * SURFACE.1 * 4) as usize, &shm).expect("shm pool");
    let mut shell = Shell {
        gallery,
        size,
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        shm,
        pool,
        plain: glass.is_none(),
        layer,
        glass,
        ui,
        pointer: Pointer::default(),
        dark: false,
        dark_mix: None,
        lights: Vec::new(),
        lens_ids: Vec::new(),
        dirty: false,
        scale: 1,
        configured: false,
        waiting: false,
        last: None,
        shown: String::new(),
        log: options.log.map(|p| std::fs::File::create(p).expect("log")),
        script: std::env::var("AGENTWM_SHELL_SCRIPT")
            .ok()
            .and_then(|s| Script::parse(&s)),
        front,
        front_shown: false,
    };
    // Wakes at each new minute for the clock, and whenever agentwm says something.
    loop {
        if queue.dispatch_pending(&mut shell).is_err() {
            return;
        }
        // Whatever came in is drawn once, not once for each event: agentwm tells each lens's
        // light every frame while glass fades, and a mouse moves many times a frame.
        if shell.dirty && !shell.waiting {
            shell.draw(&qh, None);
        }
        if conn.flush().is_err() {
            return;
        }
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let mut fd = libc::pollfd {
            fd: guard.connection_fd().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let wait = until_next_minute().as_millis().min(60_000) as i32 + 5;
        // SAFETY: one valid pollfd for the duration of the call.
        let ready = unsafe { libc::poll(&mut fd, 1, wait) };
        if ready > 0 {
            if guard.read().is_err() {
                return;
            }
        } else {
            drop(guard);
        }
        if clock() != shell.shown {
            shell.draw(&qh, None);
        }
    }
}

/// The local time as the clock shows it, "HH:MM".
fn clock() -> String {
    // SAFETY: time and localtime_r only write into the struct given.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

/// Today: the day of the week (English, as the kit's demo shows it) and of the month.
fn today() -> (&'static str, i32) {
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    // SAFETY: time and localtime_r only write into the struct given.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        (DAYS[tm.tm_wday.clamp(0, 6) as usize], tm.tm_mday)
    }
}

fn until_next_minute() -> Duration {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Duration::from_secs(60) - Duration::from_millis((now.as_millis() % 60_000) as u64)
}

/// The clock island: the time on a glass pill.
fn island(time: &str) -> Node {
    Node::Glass {
        id: 1,
        child: Box::new(Node::Row {
            children: vec![Node::Text {
                text: time.into(),
                style: Style::new(15.0, 600),
                colour: Colour::TEXT,
            }],
            gap: 0.0,
            pad: [0.0, 18.0, 0.0, 18.0],
            align: Align::Center,
        }),
        radius: None,
        min: [96.0, 38.0],
        material: agentwm_ui::Material::CLEAR,
    }
}

impl Shell {
    fn write(&mut self, line: std::fmt::Arguments) {
        if let Some(file) = &mut self.log {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
    }

    /// Lays the island out, moves its glass on to `time` (ms), draws its content and sends
    /// this frame's lenses with it.
    fn draw(&mut self, qh: &QueueHandle<Self>, time: Option<u32>) {
        if !self.configured {
            return;
        }
        self.dirty = false;
        // (As the kit's engine does, the first frame of a motion steps a 60th of a second.)
        let mut dt = match (self.last, time) {
            (Some(a), Some(b)) => (b.wrapping_sub(a) as f32 / 1000.0).clamp(0.0, 1.0 / 30.0),
            (None, Some(_)) => 1.0 / 60.0,
            _ => 0.0,
        };
        let mut scripted = None;
        if let Some(script) = self.script.as_mut() {
            if script.frame.is_none() && self.pointer.at.is_some() {
                script.frame = Some(0);
            }
            dt = 0.0;
            if let Some(f) = script.frame {
                if time.is_some() && f < script.stop {
                    script.frame = Some(f + 1);
                    dt = 1.0 / 60.0;
                }
                let f = script.frame.unwrap_or(0);
                for &(at, event) in &script.events {
                    if at <= f {
                        match event {
                            ScriptEvent::Down => self.pointer.down = true,
                            ScriptEvent::Up => self.pointer.down = false,
                            ScriptEvent::Move(p) => self.pointer.at = Some(p),
                        }
                    }
                }
                // Frames go on until the last event; after it, only while something moves.
                let last = script.events.iter().map(|e| e.0).max().unwrap_or(0);
                scripted = Some((f < last, f < script.stop));
            }
        }
        self.last = time.or(self.last);
        self.shown = clock();
        let (node, at) = match &self.gallery {
            Some((name, at)) => (gallery(name, &self.ui), *at),
            None => {
                let node = island(&self.shown);
                let size = self.ui.measure(&node);
                let at = [
                    ((self.size.0 as f32 - size[0]) / 2.0).round(),
                    ((self.size.1 as f32 - size[1]) / 2.0).round() - 6.0,
                ];
                (node, at)
            }
        };
        // The text fades between its colours as the glass does between light and dark.
        let dark = self.dark && !self.plain;
        let target = if dark { 1.0 } else { 0.0 };
        let now = self.dark_mix.unwrap_or(target);
        let mut mix = now + (target - now) * (1.0 - (-dt / TONE_FADE).exp());
        if (mix - target).abs() < 0.01 {
            mix = target;
        }
        self.dark_mix = Some(mix);
        // Each glass's content fades with that glass, as agentwm tells it lens by lens.
        for (i, id) in self.lens_ids.iter().enumerate() {
            let light = self
                .lights
                .get(i)
                .copied()
                .flatten()
                .filter(|_| !self.plain);
            self.ui.set_dark(*id, light.map(|l| 1.0 - l));
        }
        let (items, moving) = if self.plain {
            (self.ui.layout(&node, at, mix), false)
        } else {
            self.ui.frame(&node, at, mix, self.pointer, dt)
        };
        self.lens_ids = Ui::lens_ids(&items);
        let moving = moving || mix != target;
        let moving = match scripted {
            Some((waiting, going)) => waiting || (moving && going),
            None => moving,
        };
        let scale = self.scale.max(1);
        let (w, h) = (self.size.0 as i32 * scale, self.size.1 as i32 * scale);
        let mut canvas = Canvas::new(w as usize, h as usize, scale as f32);
        if self.plain {
            // Without glass: a plain white pill, as the kit falls back to.
            for item in &items {
                if let Item::Glass { body, .. } = item {
                    canvas.round_rect(*body, body[3] / 2.0, [1.0; 3], 0.92);
                }
            }
        }
        self.ui
            .paint(&items, scale as f32, &mut canvas.pixels, w as usize);
        if let Some(glass) = &self.glass {
            glass.reset();
            if !self.plain {
                for lens in self.ui.lenses(&items, PAGE) {
                    glass.add_lens(serde_json::to_vec(&lens).expect("a lens is JSON"));
                }
            }
        }
        let Ok((buffer, bytes)) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        for (out, p) in bytes.chunks_exact_mut(4).zip(&canvas.pixels) {
            let [r, g, b, a] = p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            out.copy_from_slice(&[b, g, r, a]);
        }
        let surface = self.layer.wl_surface().clone();
        if buffer.attach_to(&surface).is_err() {
            return;
        }
        surface.set_buffer_scale(scale);
        surface.damage_buffer(0, 0, w, h);
        self.waiting = moving;
        if moving {
            surface.frame(qh, FrameCallbackData(surface.clone()));
        } else {
            self.last = None;
        }
        // What lies in front of the glass, committed with the shell's surface (the layer is synced).
        if let Some((_, front)) = self.front.clone() {
            let any = !self.plain && items.iter().any(|i| matches!(i, Item::Front(_)));
            if any {
                let mut layer = Canvas::new(w as usize, h as usize, scale as f32);
                self.ui
                    .paint_front(&items, scale as f32, &mut layer.pixels, w as usize);
                if let Ok((buffer, bytes)) =
                    self.pool
                        .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
                {
                    for (out, p) in bytes.chunks_exact_mut(4).zip(&layer.pixels) {
                        let [r, g, b, a] = p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                        out.copy_from_slice(&[b, g, r, a]);
                    }
                    if buffer.attach_to(&front).is_ok() {
                        front.set_buffer_scale(scale);
                        front.damage_buffer(0, 0, w, h);
                        front.commit();
                        self.front_shown = true;
                    }
                }
            } else if self.front_shown {
                front.attach(None, 0, 0);
                front.commit();
                self.front_shown = false;
            }
        }
        self.layer.commit();
        let shown = self.shown.clone();
        let plain = self.plain;
        self.write(format_args!("drawn {shown} dark={dark} plain={plain}"));
    }
}

impl LayerShellHandler for Shell {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        std::process::exit(0);
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (w, h) = configure.new_size;
        if w > 0 && h > 0 {
            self.size = (w, h);
        }
        self.configured = true;
        self.draw(qh, None);
    }
}

impl CompositorHandler for Shell {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        scale: i32,
    ) {
        if scale != self.scale {
            self.scale = scale;
            self.draw(qh, None);
        }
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

impl ShmHandler for Shell {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl OutputHandler for Shell {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ProvidesRegistryState for Shell {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_registry!(Shell);
smithay_client_toolkit::delegate_dispatch2!(Shell);

struct Quiet;

impl Dispatch2<AgentwmGlassManagerV1, Shell> for Quiet {
    fn event(
        &self,
        _: &mut Shell,
        _: &AgentwmGlassManagerV1,
        _: <AgentwmGlassManagerV1 as wayland_client::Proxy>::Event,
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
    }
}

impl Dispatch2<AgentwmGlassV1, Shell> for Quiet {
    fn event(
        &self,
        shell: &mut Shell,
        _: &AgentwmGlassV1,
        event: agentwm_glass_v1::Event,
        _: &Connection,
        qh: &QueueHandle<Shell>,
    ) {
        match event {
            agentwm_glass_v1::Event::State { state } => {
                shell.plain = state != WEnum::Value(agentwm_glass_v1::State::Glass);
            }
            agentwm_glass_v1::Event::Tone { tone } => {
                shell.dark = tone == WEnum::Value(agentwm_glass_v1::Tone::Dark);
            }
            agentwm_glass_v1::Event::LensLight { index, light } => {
                let index = index as usize;
                if shell.lights.len() <= index {
                    shell.lights.resize(index + 1, None);
                }
                shell.lights[index] = Some(light as f32);
            }
            _ => return,
        }
        let _ = qh;
        shell.dirty = true;
    }
}

impl Dispatch2<wl_seat::WlSeat, Shell> for Quiet {
    fn event(
        &self,
        _: &mut Shell,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &Connection,
        qh: &QueueHandle<Shell>,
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

impl Dispatch2<wl_pointer::WlPointer, Shell> for Quiet {
    fn event(
        &self,
        shell: &mut Shell,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &Connection,
        qh: &QueueHandle<Shell>,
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
                // (A script moves the pointer itself once it has begun.)
                if shell.script.as_ref().is_some_and(|s| s.frame.is_some()) {
                    return;
                }
                shell.pointer.at = Some([surface_x as f32, surface_y as f32])
            }
            wl_pointer::Event::Leave { .. } if shell.script.is_some() => return,
            wl_pointer::Event::Leave { .. } => shell.pointer.at = None,
            wl_pointer::Event::Button { .. } if shell.script.is_some() => return,
            wl_pointer::Event::Button { state, .. } => {
                shell.pointer.down = state == WEnum::Value(wl_pointer::ButtonState::Pressed);
            }
            _ => return,
        }
        let _ = qh;
        shell.dirty = true;
    }
}

fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

/// A gallery of components as the kit's site shows them: `buttons`, its Button page's props
/// demo (material, tint and size rows).
fn gallery(name: &str, ui: &Ui) -> Node {
    use agentwm_ui::{Material, Size, button};
    let white = Colour::Fixed([1.0; 3]);
    let ink = Colour::Fixed(rgb(23, 23, 23));
    let tinted = |r, g, b| Material::Tinted {
        fill: rgb(r, g, b),
        border: None,
    };
    let row = |children| Node::Row {
        children,
        gap: 10.0,
        pad: [0.0; 4],
        align: Align::Center,
    };
    match name {
        "buttons" => Node::Column {
            children: vec![
                row(vec![
                    button(1, "Clear", Size::Large, Material::CLEAR, Colour::TEXT, None),
                    button(2, "Save", Size::Large, tinted(21, 93, 252), white, None),
                    button(3, "Delete", Size::Large, tinted(236, 0, 63), white, None),
                    button(
                        4,
                        "Share",
                        Size::Large,
                        Material::Tinted {
                            fill: [1.0; 3],
                            border: Some([0.0, 0.0, 0.0, 0.15]),
                        },
                        ink,
                        None,
                    ),
                ]),
                row([0.0, 0.25, 0.5, 0.75, 1.0]
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        button(
                            10 + i as u32,
                            &format!("{t}"),
                            Size::Large,
                            Material::Clear { tint: *t },
                            Colour::TEXT,
                            Some(80.0),
                        )
                    })
                    .collect()),
                row(vec![
                    button(20, "sm", Size::Small, tinted(0, 153, 102), white, None),
                    button(21, "md", Size::Medium, tinted(0, 153, 102), white, None),
                    button(22, "lg", Size::Large, tinted(0, 153, 102), white, None),
                    button(23, "xl", Size::ExtraLarge, tinted(0, 153, 102), white, None),
                ]),
            ],
            gap: 40.0,
            pad: [0.0; 4],
            align: Align::Start,
        },
        "group" => {
            use agentwm_ui::{Icon, Open, group, item};
            let md = Size::Medium;
            let tinted_white = Material::Tinted {
                fill: [1.0; 3],
                border: None,
            };
            Node::Row {
                children: vec![
                    group(
                        30,
                        tinted(23, 23, 23),
                        md,
                        vec![item(31, Icon::ArrowLeft, "Back", Open::Hover, md, white)],
                    ),
                    group(
                        32,
                        tinted_white,
                        md,
                        vec![
                            item(33, Icon::Archive, "Archive", Open::Always, md, ink),
                            item(34, Icon::Flag, "Report", Open::Always, md, ink),
                        ],
                    ),
                    group(
                        35,
                        Material::CLEAR,
                        md,
                        vec![item(
                            36,
                            Icon::Clock,
                            "Snooze",
                            Open::Hover,
                            md,
                            Colour::TEXT,
                        )],
                    ),
                    group(
                        37,
                        tinted_white,
                        md,
                        vec![item(38, Icon::Ellipsis, "", Open::Always, md, ink)],
                    ),
                ],
                gap: 8.0,
                pad: [0.0; 4],
                align: Align::Center,
            }
        }
        "badge" => agentwm_ui::badge(40, "New", rgb(245, 73, 0), [1.0; 3]),
        "cards" => cards(),
        "tabs" => tabs(ui.selected(60).unwrap_or(1)),
        "menu" => Node::DropdownMenu {
            id: 80,
            label: "Actions".into(),
            items: vec![
                action(Icon::Pencil, "Rename", false),
                action(Icon::Copy, "Duplicate", false),
                action(Icon::Share, "Share", false),
                MenuItem::Separator,
                action(Icon::Delete, "Delete", true),
            ],
        },
        "select" => Node::Select {
            id: 70,
            label: "Delivery".into(),
            placeholder: "Choose a speed".into(),
            options: vec![
                ("Standard".into(), false),
                ("Express".into(), false),
                ("Same day".into(), false),
                ("Pickup (closed today)".into(), true),
            ],
            width: 256.0,
        },
        _ => Node::Space { size: [0.0, 0.0] },
    }
}

/// The kit's Card demo: a weather card and a calendar card on glass.
fn cards() -> Node {
    use agentwm_ui::{Icon, Material};
    let ink = Colour::TEXT;
    let line = |text: &str, size: f32, weight: u16, tracking: f32, height: f32| {
        let mut style = Style::new(size, weight);
        style.tracking = tracking;
        Node::Line {
            text: text.into(),
            style,
            colour: ink,
            height,
        }
    };
    let dim = |node| Node::Dim {
        alpha: 0.6,
        child: Box::new(node),
    };
    let column = |children, gap| Node::Column {
        children,
        gap,
        pad: [0.0; 4],
        align: Align::Start,
    };
    // A card's content sits inside its padding and its pixel of border.
    let card = |id, size: [f32; 2], pad: f32, content: Node| {
        let inner = [size[0] - 2.0 * (pad + 1.0), size[1] - 2.0 * (pad + 1.0)];
        Node::Glass {
            id,
            child: Box::new(column(
                vec![
                    Node::Space {
                        size: [inner[0], 0.0],
                    },
                    Node::Apart {
                        children: match content {
                            Node::Column { children, .. } => children,
                            other => vec![other],
                        },
                        length: inner[1],
                        vertical: true,
                        align: Align::Start,
                    },
                ],
                0.0,
            )),
            radius: Some(28.0),
            min: size,
            material: Material::Card,
        }
    };
    let weather = card(
        50,
        [176.0, 176.0],
        16.0,
        column(
            vec![
                column(
                    vec![
                        Node::Row {
                            children: vec![
                                line("Istanbul", 13.0, 600, 0.0, 19.5),
                                Node::Icon {
                                    icon: Icon::Navigation,
                                    size: 10.0,
                                    colour: ink,
                                    filled: true,
                                },
                            ],
                            gap: 4.0,
                            pad: [0.0; 4],
                            align: Align::Center,
                        },
                        Node::Space { size: [0.0, 2.0] },
                        line("16°", 44.0, 300, -0.04, 44.0),
                    ],
                    0.0,
                ),
                column(
                    vec![
                        Node::Icon {
                            icon: Icon::Cloud,
                            size: 16.0,
                            colour: ink,
                            filled: true,
                        },
                        Node::Space { size: [0.0, 4.0] },
                        line("Cloudy", 12.0, 600, 0.0, 16.5),
                        dim(line("H:19° L:15°", 12.0, 600, 0.0, 16.5)),
                    ],
                    0.0,
                ),
            ],
            0.0,
        ),
    );
    let (day, date) = today();
    let event = |title: &str, note: &str, colour| Node::Row {
        children: vec![
            Node::Fill {
                size: [4.0, 0.0],
                radius: 2.0,
                colour,
            },
            column(
                vec![
                    line(title, 13.0, 600, 0.0, 16.25),
                    dim(line(note, 11.0, 500, 0.0, 16.5)),
                ],
                0.0,
            ),
        ],
        gap: 10.0,
        pad: [0.0; 4],
        align: Align::Start,
    };
    let calendar = card(
        51,
        [256.0, 176.0],
        20.0,
        column(
            vec![
                Node::Apart {
                    children: vec![
                        line(day, 14.0, 600, 0.0, 21.0),
                        line(&date.to_string(), 34.0, 600, -0.05, 34.0),
                    ],
                    length: 214.0,
                    vertical: false,
                    align: Align::Baseline,
                },
                column(
                    vec![
                        event("Design review", "10:00 · Studio", rgb(10, 132, 255)),
                        event("Team standup", "14:30 · Room 4", rgb(255, 107, 61)),
                    ],
                    8.0,
                ),
            ],
            0.0,
        ),
    );
    Node::Row {
        children: vec![weather, calendar],
        gap: 20.0,
        pad: [0.0; 4],
        align: Align::Center,
    }
}

/// The kit's Tabs demo: a distance for the range chosen, above the tabs that choose it.
fn tabs(selected: usize) -> Node {
    use agentwm_ui::Size;
    const RANGES: [(&str, &str); 4] = [
        ("Day", "8.4"),
        ("Week", "52.1"),
        ("Month", "214"),
        ("Year", "2,480"),
    ];
    let (range, distance) = RANGES[selected.min(3)];
    let line = |text: &str, size: f32, weight: u16, tracking: f32, height: f32, colour| {
        let mut style = Style::new(size, weight);
        style.tracking = tracking;
        Node::Line {
            text: text.into(),
            style,
            colour,
            height,
        }
    };
    let ink = Colour::OnGlass {
        light: rgb(23, 23, 23),
        dark: [1.0; 3],
    };
    let figure = Node::Row {
        children: vec![
            {
                // (The kit's counter turns each digit in a cell of its own: tabular figures.)
                let mut style = Style::new(60.0, 600);
                style.tracking = -0.025;
                style.tabular = true;
                Node::Line {
                    text: distance.into(),
                    style,
                    colour: ink,
                    height: 60.0,
                }
            },
            Node::Space { size: [6.0, 0.0] },
            line(
                "km",
                24.0,
                500,
                -0.0625,
                32.0,
                Colour::Fixed(rgb(115, 115, 115)),
            ),
        ],
        gap: 0.0,
        pad: [0.0; 4],
        align: Align::Baseline,
    };
    Node::Column {
        children: vec![
            Node::Column {
                children: vec![
                    figure,
                    Node::Space { size: [0.0, 8.0] },
                    line(
                        &format!("Distance this {}", range.to_lowercase()),
                        14.0,
                        400,
                        0.0,
                        20.0,
                        Colour::Fixed(rgb(82, 82, 82)),
                    ),
                ],
                gap: 0.0,
                pad: [0.0; 4],
                align: Align::Center,
            },
            Node::Tabs {
                id: 60,
                options: RANGES.iter().map(|(r, _)| r.to_string()).collect(),
                size: Size::Large,
                selected: 1,
            },
        ],
        gap: 32.0,
        pad: [0.0; 4],
        align: Align::Center,
    }
}

fn action(icon: Icon, label: &str, destructive: bool) -> MenuItem {
    MenuItem::Action {
        icon: Some(icon),
        label: label.into(),
        destructive,
    }
}
