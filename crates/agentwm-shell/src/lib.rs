//! agentwm's shell: islands of Liquid Glass UI along the screen, drawn by the shell and laid on
//! glass agentwm draws under them (agentwm-glass-v1). So far one island, the clock, at the top
//! of each screen's middle.

use std::{
    io::Write,
    os::fd::AsRawFd,
    time::{Duration, Instant},
};

use agentwm_gfx::liquid::{Pointer, controls::Layer as Canvas};
use agentwm_protocols::client::{
    agentwm_glass_manager_v1::AgentwmGlassManagerV1,
    agentwm_glass_v1::{self, AgentwmGlassV1},
};
use agentwm_ui::{Align, Colour, Fonts, Item, Key, Node, Style, Ui};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, QueueHandle, WEnum,
        globals::registry_queue_init,
        protocol::{
            wl_keyboard, wl_output, wl_pointer, wl_region, wl_seat, wl_shm, wl_subcompositor,
            wl_subsurface, wl_surface,
        },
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
    front: Option<(wl_surface::WlSurface, wl_subsurface::WlSubsurface)>,
    front_shown: bool,
    glass: Option<AgentwmGlassV1>,
    ui: Ui,
    pointer: Pointer,
    xkb: Option<xkbcommon::xkb::State>,
    pending_keys: Vec<(Key, bool)>,
    pending_blur: bool,
    /// Queued primary-button press/release snapshots so a fast click within one frame is never dropped.
    pending_pointer_edges: Vec<Pointer>,
    pending_wheel: Vec<(Option<[f32; 2]>, f32, bool)>,
    pointer_axis_source: Option<wl_pointer::AxisSource>,
    date_reel_default: String,
    repeat_rate: i32,
    repeat_delay: i32,
    held_key: Option<(u32, Key, Instant)>,
    dark: bool,
    /// How dark the text is now, fading toward `dark`.
    dark_mix: Option<f32>,
    /// How light the page under each lens is, as agentwm last told (by the lens's index), and
    /// the glass each lens was for when last drawn.
    lights: std::collections::HashMap<u32, f32>,
    lens_ids: Vec<u32>,
    /// Something changed since it was last drawn.
    dirty: bool,
    plain: bool,
    scale: i32,
    configured: bool,
    waiting: bool,
    last: Option<u32>,
    last_draw: Option<Instant>,
    shown: String,
    log: Option<std::fs::File>,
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
    let front = globals
        .bind::<wl_subcompositor::WlSubcompositor, _, _>(&qh, 1..=1, Quiet)
        .ok()
        .map(|sub| {
            let child = compositor.create_surface(&qh);
            let empty: wl_region::WlRegion = compositor.wl_compositor().create_region(&qh, Quiet);
            child.set_input_region(Some(&empty));
            empty.destroy();
            let ss = sub.get_subsurface(&child, &surface, &qh, Quiet);
            ss.set_position(0, 0);
            ss.place_above(&surface);
            (child, ss)
        });
    let glass = globals
        .bind::<AgentwmGlassManagerV1, _, _>(&qh, 1..=1, Quiet)
        .ok()
        .map(|manager| manager.get_glass(&surface, &qh, Quiet));
    let layer = layers.create_layer_surface(&qh, surface, Layer::Top, Some("agentwm-shell"), None);
    let mut ui = Ui::new(Fonts::system());
    let mut size = SURFACE;
    // A gallery gets a surface just around it (with room for items that open and for the glass's
    // shadow): drawing a whole screen on the CPU every frame is too slow to keep up.
    let gallery = options.gallery.map(|(name, at)| {
        let [w, h] = ui.measure(&gallery(&name));
        let pad_left = match name.as_str() {
            "popover" => 140.0,
            "grow-menu" => 120.0,
            "menu" => 100.0,
            "dialog" => 260.0,
            "toast" => 100.0,
            "action" => 60.0,
            "slide" => 180.0,
            "date-reel" => 60.0,
            _ => 40.0,
        };
        let pad_top = match name.as_str() {
            "popover" => 160.0,
            "dialog" | "toast" => 180.0,
            "action" => 60.0,
            "slide" => 110.0,
            "date-reel" => 60.0,
            _ => 40.0,
        };
        let corner = [
            (at[0] - pad_left).max(0.0).floor(),
            (at[1] - pad_top).max(0.0).floor(),
        ];
        // (Below, room for a card's shadow, or a Select/Menu/Popover's open surface and shadow.)
        let extra_h = match name.as_str() {
            "select" | "menu" | "grow-menu" | "search" => 320.0,
            "popover" | "dialog" | "toast" => 260.0,
            "action" => 160.0,
            "slide" => 200.0,
            "date-reel" => 120.0,
            _ => 120.0,
        };
        size = match name.as_str() {
            "dialog" => (700, 460),
            "toast" => (760, 480),
            _ => (
                (w + 240.0 + at[0] - corner[0]).ceil() as u32,
                (h + extra_h + at[1] - corner[1]).ceil() as u32,
            ),
        };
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
    let takes_keys = gallery.as_ref().is_some_and(|(name, _)| {
        matches!(
            name.as_str(),
            "input"
                | "search"
                | "dialog"
                | "select"
                | "menu"
                | "popover"
                | "grow-menu"
                | "action"
                | "slide"
                | "date-reel"
        )
    });
    layer.set_keyboard_interactivity(if takes_keys {
        KeyboardInteractivity::OnDemand
    } else {
        KeyboardInteractivity::None
    });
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
        front,
        front_shown: false,
        glass,
        ui,
        pointer: Pointer::default(),
        xkb: None,
        pending_keys: Vec::new(),
        pending_blur: false,
        pending_pointer_edges: Vec::new(),
        pending_wheel: Vec::new(),
        pointer_axis_source: None,
        date_reel_default: at_days_09(1),
        repeat_rate: 25,
        repeat_delay: 400,
        held_key: None,
        dark: false,
        dark_mix: None,
        lights: std::collections::HashMap::new(),
        lens_ids: Vec::new(),
        dirty: false,
        scale: 1,
        configured: false,
        waiting: false,
        last: None,
        last_draw: None,
        shown: String::new(),
        log: options.log.map(|p| std::fs::File::create(p).expect("log")),
    };
    // Wakes at each new minute for the clock, and whenever agentwm says something.
    loop {
        if queue.dispatch_pending(&mut shell).is_err() {
            return;
        }
        if let Some((_, key, next_at)) = shell.held_key.as_mut()
            && shell.repeat_rate > 0
        {
            let now = Instant::now();
            if now >= *next_at {
                let step = Duration::from_secs_f64(1.0 / shell.repeat_rate as f64);
                shell.pending_keys.push((*key, true));
                *next_at = (*next_at + step).max(now + step / 2);
                shell.dirty = true;
            }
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
        let mut wait = until_next_minute().as_millis().min(60_000) as i32 + 5;
        if let Some((_, _, next_at)) = shell.held_key {
            let rem = next_at
                .saturating_duration_since(Instant::now())
                .as_millis() as i32;
            wait = wait.min(rem.max(1));
        }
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
        let now_inst = Instant::now();
        let dt = match (self.last, time) {
            (Some(a), Some(b)) => (b.wrapping_sub(a) as f32 / 1000.0).clamp(0.0, 1.0 / 30.0),
            _ => self
                .last_draw
                .map_or(0.0, |t| now_inst.duration_since(t).as_secs_f32())
                .clamp(0.0, 1.0 / 30.0),
        };
        self.last = time.or(self.last);
        self.last_draw = Some(now_inst);
        self.shown = clock();
        let (node, at) = match &self.gallery {
            Some((name, at)) => (
                gallery_with_readout(
                    name,
                    &self.date_reel_default,
                    self.ui.date_reel_readout(160),
                ),
                *at,
            ),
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
        // Each glass's content fades with that glass, keyed by lens id so hoisting/removing
        // overlays never shifts tones across unrelated lenses for a frame.
        for &id in &self.lens_ids {
            let light = self.lights.get(&id).copied().filter(|_| !self.plain);
            self.ui.set_dark(id, light.map(|l| 1.0 - l));
        }
        let probed = self.ui.layout(&node, at, mix);
        let mut keyed = false;
        if std::mem::take(&mut self.pending_blur) {
            keyed |= self.ui.blur(&probed);
        }
        for (k, down) in self.pending_keys.drain(..) {
            keyed |= if down {
                self.ui.key(&probed, k)
            } else {
                self.ui.key_up(&probed, k)
            };
        }
        let mut wheeled = false;
        for (wheel_at, dy, discrete) in self.pending_wheel.drain(..) {
            if let Some(pt) = wheel_at.or(self.pointer.at) {
                wheeled |= self.ui.wheel(&probed, pt, dy, discrete);
            }
        }
        let mut stepped = false;
        if !self.plain {
            let edges = std::mem::take(&mut self.pending_pointer_edges);
            if edges.is_empty() {
                stepped = self.ui.step(&probed, self.pointer, dt);
            } else {
                for edge in edges {
                    stepped |= self.ui.step(&probed, edge, 0.0);
                }
                stepped |= self.ui.step(&probed, self.pointer, dt);
            }
        } else {
            self.pending_pointer_edges.clear();
        }
        let mut preset_clicked = false;
        for bid in self.ui.take_clicked_buttons() {
            let iso = match bid {
                161 => Some(in_an_hour()),
                162 => Some(at_days_09(1)),
                163 => Some(next_monday_09()),
                _ => None,
            };
            if let Some(iso) = iso {
                preset_clicked |= self.ui.set_date_reel_value(160, &iso);
            }
        }
        let moving = stepped || keyed || wheeled || preset_clicked || mix != target;
        // Re-lay out after stepping so revealed items, badges, readouts and resting frames match
        // the glass on the very same commit rather than trailing by one frame.
        let node = match &self.gallery {
            Some((name, _)) => gallery_with_readout(
                name,
                &self.date_reel_default,
                self.ui.date_reel_readout(160),
            ),
            None => node,
        };
        let items = self.ui.layout(&node, at, mix);
        let lenses = self.ui.lenses_with_ids(&items, PAGE);
        let controls = self.ui.controls(&items);
        self.lens_ids = lenses.iter().map(|(id, _)| *id).collect();
        let scale = self.scale.max(1);
        let (w, h) = (self.size.0 as i32 * scale, self.size.1 as i32 * scale);
        let mut canvas = Canvas::new(w as usize, h as usize, scale as f32);
        if self.plain {
            use agentwm_ui::{ActionState, Material};
            // Without glass: a plain pill fallback, as the kit falls back to.
            for item in &items {
                match item {
                    Item::Glass { body, .. } => {
                        canvas.round_rect(*body, body[3] / 2.0, [1.0; 3], 0.92);
                    }
                    Item::ActionButton {
                        id,
                        rect,
                        material,
                        disabled,
                        text_colour,
                        ..
                    } => {
                        let op = if *disabled { 0.4 } else { 1.0 };
                        let (fill, alpha) = match material {
                            Material::Tinted { fill, .. } => (*fill, op),
                            Material::Clear { .. } | Material::Card => ([1.0; 3], 0.92 * op),
                        };
                        canvas.round_rect(*rect, rect[3] / 2.0, fill, alpha);
                        if self.ui.action_state(*id) == Some(ActionState::Idle) {
                            let div_x = rect[0] + rect[2] - rect[3];
                            let div_h = (rect[3] - 16.0).max(0.0);
                            canvas.round_rect(
                                [div_x, rect[1] + 8.0, 1.0, div_h],
                                0.0,
                                *text_colour,
                                0.2 * op,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        self.ui
            .paint(&items, scale as f32, &mut canvas.pixels, w as usize);
        if self.plain {
            self.ui
                .paint_slide_plain(&items, scale as f32, &mut canvas.pixels, w as usize);
        }
        if let Some(glass) = &self.glass {
            glass.reset();
            if !self.plain {
                for (_, lens) in lenses {
                    glass.add_lens(serde_json::to_vec(&lens).expect("a lens is JSON"));
                }
                for control in controls {
                    glass.add_control(serde_json::to_vec(&control).expect("a control is JSON"));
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
        if let Some((front_surface, _)) = &self.front {
            let mut front_canvas = Canvas::new(w as usize, h as usize, scale as f32);
            let drew_front = !self.plain
                && self
                    .ui
                    .paint_front(&items, scale as f32, &mut front_canvas.pixels, w as usize);
            if drew_front {
                if let Ok((fbuf, fbytes)) =
                    self.pool
                        .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
                {
                    for (out, p) in fbytes.chunks_exact_mut(4).zip(&front_canvas.pixels) {
                        let [r, g, b, a] = p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                        out.copy_from_slice(&[b, g, r, a]);
                    }
                    if fbuf.attach_to(front_surface).is_ok() {
                        front_surface.set_buffer_scale(scale);
                        front_surface.damage_buffer(0, 0, w, h);
                        front_surface.commit();
                        self.front_shown = true;
                    }
                }
            } else if self.front_shown {
                front_surface.attach(None, 0, 0);
                front_surface.commit();
                self.front_shown = false;
            }
        }
        self.waiting = moving;
        if moving {
            surface.frame(qh, FrameCallbackData(surface.clone()));
        } else {
            self.last = None;
            self.last_draw = None;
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
                if let Some(&id) = shell.lens_ids.get(index as usize) {
                    shell.lights.insert(id, light as f32);
                }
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
        {
            if c.contains(wl_seat::Capability::Pointer) {
                seat.get_pointer(qh, Quiet);
            }
            if c.contains(wl_seat::Capability::Keyboard) {
                seat.get_keyboard(qh, Quiet);
            }
        }
    }
}

impl Dispatch2<wl_keyboard::WlKeyboard, Shell> for Quiet {
    fn event(
        &self,
        shell: &mut Shell,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
        use xkbcommon::xkb::{self, Keycode, Keysym};
        match event {
            wl_keyboard::Event::Keymap { format, fd, size } => {
                if format == WEnum::Value(wl_keyboard::KeymapFormat::XkbV1) {
                    let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
                    // SAFETY: compositor provides a valid keymap memfd of `size` bytes.
                    if let Ok(Some(map)) = unsafe {
                        xkb::Keymap::new_from_fd(
                            &ctx,
                            fd,
                            size as usize,
                            xkb::KEYMAP_FORMAT_TEXT_V1,
                            xkb::KEYMAP_COMPILE_NO_FLAGS,
                        )
                    } {
                        shell.xkb = Some(xkb::State::new(&map));
                    }
                }
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(st) = shell.xkb.as_mut() {
                    st.update_mask(mods_depressed, mods_latched, mods_locked, 0, 0, group);
                }
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                shell.repeat_rate = rate;
                shell.repeat_delay = delay.max(0);
            }
            wl_keyboard::Event::Leave { .. } => {
                shell.held_key = None;
                shell.pending_blur = true;
                shell.dirty = true;
            }
            wl_keyboard::Event::Key { key, state, .. } => {
                let pressed = state == WEnum::Value(wl_keyboard::KeyState::Pressed);
                let released = state == WEnum::Value(wl_keyboard::KeyState::Released);
                if !pressed && !released {
                    return;
                }
                let Some(st) = shell.xkb.as_ref() else {
                    return;
                };
                let code = Keycode::new(key + 8);
                let sym = st.key_get_one_sym(code);
                let ctrl = st.mod_name_is_active(xkb::MOD_NAME_CTRL, xkb::STATE_MODS_EFFECTIVE);
                let shift = st.mod_name_is_active(xkb::MOD_NAME_SHIFT, xkb::STATE_MODS_EFFECTIVE);
                let mapped = if ctrl {
                    match sym {
                        Keysym::a | Keysym::A => Some(Key::SelectAll),
                        Keysym::BackSpace => Some(Key::DeleteWord),
                        Keysym::Left => Some(Key::WordLeft),
                        Keysym::Right => Some(Key::WordRight),
                        _ => None,
                    }
                } else {
                    match sym {
                        Keysym::BackSpace => Some(Key::Backspace),
                        Keysym::Delete => Some(Key::Delete),
                        Keysym::Left => Some(Key::Left),
                        Keysym::Right => Some(Key::Right),
                        Keysym::Home => Some(Key::Home),
                        Keysym::End => Some(Key::End),
                        Keysym::Return | Keysym::KP_Enter => Some(Key::Enter),
                        Keysym::Escape => Some(Key::Escape),
                        Keysym::ISO_Left_Tab => Some(Key::ShiftTab),
                        Keysym::Tab if shift => Some(Key::ShiftTab),
                        Keysym::Tab => Some(Key::Tab),
                        Keysym::Up => Some(Key::Up),
                        Keysym::Down => Some(Key::Down),
                        Keysym::Page_Up | Keysym::KP_Page_Up => Some(Key::PageUp),
                        Keysym::Page_Down | Keysym::KP_Page_Down => Some(Key::PageDown),
                        _ => st
                            .key_get_utf8(code)
                            .chars()
                            .find(|c| !c.is_control())
                            .map(Key::Char),
                    }
                };
                if released {
                    if shell.held_key.is_some_and(|(k, _, _)| k == key) {
                        shell.held_key = None;
                    }
                    if let Some(k) = mapped {
                        shell.pending_keys.push((k, false));
                        shell.dirty = true;
                    }
                    return;
                }
                if let Some(k) = mapped {
                    shell.pending_keys.push((k, true));
                    shell.dirty = true;
                    if shell.repeat_rate > 0
                        && matches!(
                            k,
                            Key::Char(_)
                                | Key::Backspace
                                | Key::Delete
                                | Key::DeleteWord
                                | Key::Left
                                | Key::Right
                                | Key::WordLeft
                                | Key::WordRight
                                | Key::Up
                                | Key::Down
                                | Key::PageUp
                                | Key::PageDown
                        )
                    {
                        let delay = Duration::from_millis(shell.repeat_delay as u64);
                        shell.held_key = Some((key, k, Instant::now() + delay));
                    } else {
                        shell.held_key = None;
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch2<wl_subcompositor::WlSubcompositor, Shell> for Quiet {
    fn event(
        &self,
        _: &mut Shell,
        _: &wl_subcompositor::WlSubcompositor,
        _: wl_subcompositor::Event,
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
    }
}

impl Dispatch2<wl_subsurface::WlSubsurface, Shell> for Quiet {
    fn event(
        &self,
        _: &mut Shell,
        _: &wl_subsurface::WlSubsurface,
        _: wl_subsurface::Event,
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
    }
}

impl Dispatch2<wl_region::WlRegion, Shell> for Quiet {
    fn event(
        &self,
        _: &mut Shell,
        _: &wl_region::WlRegion,
        _: wl_region::Event,
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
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
            } => shell.pointer.at = Some([surface_x as f32, surface_y as f32]),
            wl_pointer::Event::Leave { .. } => {
                shell.pointer.at = None;
                shell.pointer.down = false;
            }
            wl_pointer::Event::Button { button, state, .. } => {
                // Only primary button (BTN_LEFT = 0x110) drives UI clicks and drags.
                if button == 0x110 {
                    shell.pointer.down = state == WEnum::Value(wl_pointer::ButtonState::Pressed);
                    shell.pending_pointer_edges.push(shell.pointer);
                }
            }
            wl_pointer::Event::AxisSource {
                axis_source: WEnum::Value(src),
            } => {
                shell.pointer_axis_source = Some(src);
                return;
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => {
                let dy = value as f32 * (60.0 / 15.0);
                let discrete = !matches!(
                    shell.pointer_axis_source,
                    Some(wl_pointer::AxisSource::Finger | wl_pointer::AxisSource::Continuous)
                );
                shell.pending_wheel.push((shell.pointer.at, dy, discrete));
            }
            wl_pointer::Event::Frame => {
                shell.pointer_axis_source = None;
                return;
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

fn local_now() -> (i32, u8, u8, u8, u8) {
    // SAFETY: time and localtime_r only write into the struct given.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        (
            tm.tm_year + 1900,
            (tm.tm_mon + 1) as u8,
            tm.tm_mday as u8,
            tm.tm_hour as u8,
            tm.tm_min as u8,
        )
    }
}

fn at_days_09(days: i32) -> String {
    let (y, m, d, _, _) = local_now();
    let (y, m, d) = agentwm_gfx::liquid::date_reel::add_days(y, m, d, days);
    format!("{y:04}-{m:02}-{d:02}T09:00")
}

fn in_an_hour() -> String {
    let (y, m, d, h, _) = local_now();
    let hh = h.saturating_add(1).min(23);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:00")
}

fn next_monday_09() -> String {
    let (y, m, d, _, _) = local_now();
    let wday = agentwm_gfx::liquid::date_reel::weekday_sun0(y, m, d) as i32;
    let delta = match (8 - wday) % 7 {
        0 => 7,
        n => n,
    };
    at_days_09(delta)
}

/// A gallery of components as the kit's site shows them: `buttons`, its Button page's props
/// demo (material, tint and size rows).
fn gallery(name: &str) -> Node {
    gallery_with_readout(name, &at_days_09(1), None)
}

fn gallery_with_readout(name: &str, date_reel_default: &str, readout: Option<String>) -> Node {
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
        "select" => agentwm_ui::select(
            60,
            "Delivery",
            "Choose a speed",
            vec![
                agentwm_ui::SelectOption {
                    label: "Standard".into(),
                    disabled: false,
                },
                agentwm_ui::SelectOption {
                    label: "Express".into(),
                    disabled: false,
                },
                agentwm_ui::SelectOption {
                    label: "Same day".into(),
                    disabled: false,
                },
                agentwm_ui::SelectOption {
                    label: "Pickup (closed today)".into(),
                    disabled: true,
                },
            ],
        ),
        "menu" => {
            use agentwm_ui::{Icon, MenuEntry, dropdown_menu};
            dropdown_menu(
                70,
                "Actions",
                vec![
                    MenuEntry::Action {
                        icon: Some(Icon::Pencil),
                        label: "Rename".into(),
                        destructive: false,
                        disabled: false,
                    },
                    MenuEntry::Action {
                        icon: Some(Icon::Copy),
                        label: "Duplicate".into(),
                        destructive: false,
                        disabled: false,
                    },
                    MenuEntry::Action {
                        icon: Some(Icon::Share),
                        label: "Share".into(),
                        destructive: false,
                        disabled: false,
                    },
                    MenuEntry::Separator,
                    MenuEntry::Action {
                        icon: Some(Icon::Delete),
                        label: "Delete".into(),
                        destructive: true,
                        disabled: false,
                    },
                ],
            )
        }
        "tabs" => agentwm_ui::tabs(80, vec!["Day", "Week", "Month", "Year"], 1, Size::Large),
        "popover" => {
            use agentwm_ui::{Icon, PopoverAction, popover};
            popover(
                90,
                Icon::AlarmClock,
                "Remind me",
                "Remind me",
                "We will send one notification, then leave you alone.",
                vec![
                    PopoverAction {
                        icon: Icon::AlarmClock,
                        label: "In an hour".into(),
                    },
                    PopoverAction {
                        icon: Icon::Moon,
                        label: "Tonight at 8".into(),
                    },
                    PopoverAction {
                        icon: Icon::Sunrise,
                        label: "Tomorrow morning".into(),
                    },
                ],
            )
        }
        "grow-menu" => {
            use agentwm_ui::{Icon, MenuEntry, menu};
            menu(
                95,
                Icon::Ellipsis,
                vec![
                    MenuEntry::Action {
                        icon: Some(Icon::Heart),
                        label: "Save to library".into(),
                        destructive: false,
                        disabled: false,
                    },
                    MenuEntry::Action {
                        icon: Some(Icon::Share),
                        label: "Share".into(),
                        destructive: false,
                        disabled: false,
                    },
                    MenuEntry::Action {
                        icon: Some(Icon::Download),
                        label: "Download".into(),
                        destructive: false,
                        disabled: false,
                    },
                    MenuEntry::Separator,
                    MenuEntry::Action {
                        icon: Some(Icon::Delete),
                        label: "Delete".into(),
                        destructive: true,
                        disabled: false,
                    },
                ],
            )
        }
        "controls" => {
            use agentwm_ui::{Material, checkbox, slider, switch};
            let label = |text: &str| Node::Text {
                text: text.into(),
                style: Style::new(14.0, 500),
                colour: Colour::TEXT,
            };
            Node::Glass {
                id: 100,
                child: Box::new(Node::Column {
                    children: vec![
                        Node::Apart {
                            children: vec![
                                label("Notifications"),
                                switch(101, true, Size::Medium, None),
                            ],
                            length: 260.0,
                            vertical: false,
                            align: Align::Center,
                        },
                        Node::Apart {
                            children: vec![
                                label("Remember me"),
                                Node::Row {
                                    children: vec![
                                        checkbox(102, true, Size::Medium, false, None),
                                        checkbox(103, false, Size::Medium, true, None),
                                    ],
                                    gap: 14.0,
                                    pad: [0.0; 4],
                                    align: Align::Center,
                                },
                            ],
                            length: 260.0,
                            vertical: false,
                            align: Align::Center,
                        },
                        Node::Column {
                            children: vec![
                                label("Volume"),
                                slider(104, 0.5, 260.0, Size::Medium, None),
                            ],
                            gap: 8.0,
                            pad: [0.0; 4],
                            align: Align::Start,
                        },
                    ],
                    gap: 20.0,
                    pad: [22.0, 24.0, 22.0, 24.0],
                    align: Align::Start,
                }),
                radius: Some(28.0),
                min: [308.0, 0.0],
                material: Material::Card,
            }
        }
        "input" => {
            use agentwm_ui::{Icon, input};
            input(
                110,
                "you@example.com",
                Some(Icon::MailOpen),
                true,
                Size::Large,
                320.0,
            )
        }
        "search" => {
            use agentwm_ui::{Icon, SearchItem, SearchLayer, search};
            let item = |label: &str, desc: Option<&str>, kw: &[&str]| SearchItem {
                label: label.into(),
                description: desc.map(String::from),
                keywords: kw.iter().map(|s| (*s).into()).collect(),
            };
            search(
                120,
                "Search",
                vec![
                    SearchLayer {
                        label: "Apps".into(),
                        icon: Icon::Grid,
                        items: vec![
                            item("Calendar", None, &["hijri"]),
                            item("Maps", None, &[]),
                            item("Notes", None, &[]),
                            item("Prayer times", None, &["salah", "adhan"]),
                            item("Qibla", None, &["compass"]),
                            item("Quran", None, &["mushaf"]),
                        ],
                    },
                    SearchLayer {
                        label: "Files".into(),
                        icon: Icon::Folder,
                        items: vec![
                            item("Friday khutbah notes.md", Some("Documents"), &[]),
                            item("Hajj checklist.pdf", Some("Documents"), &[]),
                            item("Ramadan plan.md", Some("Documents"), &[]),
                            item("Zakat sheet.xlsx", Some("Documents"), &[]),
                        ],
                    },
                    SearchLayer {
                        label: "People".into(),
                        icon: Icon::Users,
                        items: vec![
                            item("Bilal ibn Rabah", Some("The first muezzin"), &[]),
                            item("Muadh ibn Jabal", Some("Teacher of Yemen"), &[]),
                            item("Musab ibn Umayr", Some("Envoy to Medina"), &[]),
                            item("Umar ibn al-Khattab", Some("Al-Faruq"), &[]),
                        ],
                    },
                    SearchLayer {
                        label: "Actions".into(),
                        icon: Icon::Zap,
                        items: vec![
                            item("New note", None, &["create", "write"]),
                            item("Give sadaqah", None, &["charity", "donate"]),
                            item("Mute for prayer", None, &["silence", "quiet"]),
                            item("Night mode", None, &["dark"]),
                        ],
                    },
                ],
                448.0,
                4,
            )
        }
        "dialog" => {
            use agentwm_ui::{Icon, dialog};
            dialog(
                130,
                Some(Icon::Pencil),
                "Spring launch",
                "Rename Board",
                "Everyone on the team will see the new name.",
                Some("Spring launch"),
                "Cancel",
                "Save",
                false,
                448.0,
                [700.0, 460.0],
            )
        }
        "accordion" => {
            use agentwm_ui::{AccordionItem, accordion};
            accordion(
                131,
                vec![
                    AccordionItem {
                        question: "When does the fast begin and end?".into(),
                        answer: "It begins at dawn, with the call to the fajr prayer, and ends at sunset, with the call to maghrib.".into(),
                    },
                    AccordionItem {
                        question: "Who may leave the fast?".into(),
                        answer: "The sick and the traveller may leave it and make up the days later. Those who cannot fast at all feed a person in need for each day.".into(),
                    },
                    AccordionItem {
                        question: "What is zakat al-fitr?".into(),
                        answer: "A small charity given for every member of the household before the Eid prayer, so that no one goes without on the day of Eid.".into(),
                    },
                    AccordionItem {
                        question: "How is zakat worked out?".into(),
                        answer: "One fortieth of the savings above the nisab that have been held for a lunar year.".into(),
                    },
                ],
                Some(0),
                448.0,
            )
        }
        "toast" => {
            use agentwm_ui::{Icon, ToastSpec, toaster};
            toaster(
                132,
                Some(Icon::Bell),
                "Notify",
                "Notifications",
                vec![
                    ToastSpec {
                        title: "Event created".into(),
                        description: "Friday, June 12 at 10:00".into(),
                        action: Some("Undo".into()),
                    },
                    ToastSpec {
                        title: "Message sent".into(),
                        description: "To the whole design team".into(),
                        action: Some("Undo".into()),
                    },
                    ToastSpec {
                        title: "Hollis joined the board".into(),
                        description: "They can edit the launch plan".into(),
                        action: Some("Open".into()),
                    },
                    ToastSpec {
                        title: "Invoice sent".into(),
                        description: "Ines Moreau · $240.00".into(),
                        action: Some("View".into()),
                    },
                ],
                [760.0, 480.0],
            )
        }
        "action" => {
            use agentwm_ui::{ActionWork, Icon, action_button, action_reset};
            let basic = Node::Column {
                children: vec![
                    action_button(
                        140,
                        "Deploy to production",
                        Some("Deploying"),
                        Some("Deployed"),
                        None,
                        None,
                        Size::Large,
                        tinted(10, 108, 255),
                        white,
                        None,
                        false,
                        ActionWork::SucceedAfter(1.4),
                    ),
                    action_reset(141, 140, "Start over"),
                ],
                gap: 24.0,
                pad: [0.0; 4],
                align: Align::Center,
            };
            let reset_row = Node::Row {
                children: vec![
                    action_button(
                        142,
                        "Add to cart",
                        Some("Adding"),
                        Some("Added"),
                        None,
                        Some(Icon::Plus),
                        Size::Large,
                        tinted(21, 93, 252),
                        white,
                        Some(2.4),
                        false,
                        ActionWork::SucceedAfter(0.9),
                    ),
                    action_button(
                        143,
                        "Send (fails)",
                        Some("Sending"),
                        None,
                        Some("Not sent, retry"),
                        None,
                        Size::Large,
                        tinted(236, 0, 63),
                        white,
                        None,
                        false,
                        ActionWork::FailAfter(0.9),
                    ),
                ],
                gap: 32.0,
                pad: [0.0; 4],
                align: Align::Center,
            };
            Node::Column {
                children: vec![basic, reset_row],
                gap: 40.0,
                pad: [0.0; 4],
                align: Align::Center,
            }
        }
        "slide" => {
            use agentwm_ui::{
                ActionWork, Icon, SlideIcon, SlideSize, plain_button, slide_to_confirm,
            };
            let muted = Colour::OnGlass {
                light: rgb(82, 82, 82),
                dark: rgb(163, 163, 163),
            };
            let display_style = Style {
                size: 18.0,
                weight: 600,
                families: vec!["Cal Sans".into(), "Geist".into()],
                tracking: 0.0,
                tabular_nums: false,
            };
            let mut clock_style = Style::new(72.0, 600);
            clock_style.tracking = -0.025;
            let clock_col = Node::Column {
                children: vec![
                    Node::Row {
                        children: vec![
                            Node::Icon {
                                icon: Icon::AlarmClock,
                                size: 20.0,
                                colour: muted,
                                filled: false,
                            },
                            Node::Row {
                                children: vec![
                                    Node::Text {
                                        text: "Time to ".into(),
                                        style: Style::new(18.0, 300),
                                        colour: muted,
                                    },
                                    Node::Text {
                                        text: "wake up".into(),
                                        style: display_style,
                                        colour: muted,
                                    },
                                ],
                                gap: 0.0,
                                pad: [0.0; 4],
                                align: Align::Baseline,
                            },
                        ],
                        gap: 8.0,
                        pad: [0.0; 4],
                        align: Align::Center,
                    },
                    Node::Line {
                        text: clock(),
                        style: clock_style,
                        colour: Colour::TEXT,
                        height: 72.0,
                    },
                ],
                gap: 4.0,
                pad: [0.0; 4],
                align: Align::Start,
            };
            let right_col = Node::Column {
                children: vec![
                    plain_button(
                        150,
                        "Snooze",
                        [288.0, 96.0],
                        rgb(249, 115, 22),
                        [1.0; 3],
                        Style::new(20.0, 600),
                    ),
                    slide_to_confirm(
                        151,
                        "Slide to stop",
                        None,
                        Some("Stopped"),
                        None,
                        SlideIcon::RoundedSquare,
                        SlideSize::ExtraLarge,
                        288.0,
                        false,
                        true,
                        true,
                        true,
                        0.9,
                        Some(2.6),
                        Colour::OnGlass {
                            light: rgb(23, 23, 23),
                            dark: [1.0; 3],
                        },
                        Colour::OnGlass {
                            light: [1.0; 3],
                            dark: rgb(23, 23, 23),
                        },
                        false,
                        ActionWork::SucceedAfter(0.0),
                    ),
                ],
                gap: 12.0,
                pad: [0.0; 4],
                align: Align::Center,
            };
            let mirror_demo = Node::Apart {
                children: vec![clock_col, right_col],
                length: 672.0,
                vertical: false,
                align: Align::Center,
            };
            let compact_demo = slide_to_confirm(
                152,
                "Send",
                Some("Sending"),
                Some("Sent"),
                None,
                SlideIcon::Chevron,
                SlideSize::ExtraLarge,
                256.0,
                true,
                false,
                true,
                true,
                0.9,
                Some(2.6),
                Colour::Fixed(rgb(50, 145, 255)),
                Colour::Fixed([1.0; 3]),
                false,
                ActionWork::SucceedAfter(1.4),
            );
            Node::Column {
                children: vec![mirror_demo, compact_demo],
                gap: 48.0,
                pad: [0.0; 4],
                align: Align::Center,
            }
        }
        "date-reel" => {
            use agentwm_ui::{DateReelLocale, DateReelMode, MinuteStep, date_reel};
            let mut readout_style = Style::new(14.0, 400);
            readout_style.tabular_nums = true;
            let readout_col = Colour::OnGlass {
                light: rgb(115, 115, 115),
                dark: rgb(161, 161, 161),
            };
            Node::Column {
                children: vec![
                    date_reel(
                        160,
                        DateReelMode::DateTime,
                        Some(date_reel_default),
                        None,
                        None,
                        None,
                        DateReelLocale::EnUs,
                        MinuteStep::Five,
                        Vec::new(),
                        true,
                        false,
                        false,
                    ),
                    Node::Row {
                        children: vec![
                            button(
                                161,
                                "In an hour",
                                Size::Small,
                                tinted(255, 105, 0),
                                white,
                                None,
                            ),
                            button(
                                162,
                                "Tomorrow, 9:00",
                                Size::Small,
                                Material::CLEAR,
                                Colour::TEXT,
                                None,
                            ),
                            button(
                                163,
                                "Monday, 9:00",
                                Size::Small,
                                tinted(152, 16, 250),
                                white,
                                None,
                            ),
                        ],
                        gap: 8.0,
                        pad: [0.0; 4],
                        align: Align::Center,
                    },
                    Node::Line {
                        text: readout.unwrap_or_default(),
                        style: readout_style,
                        colour: readout_col,
                        height: 20.0,
                    },
                ],
                gap: 20.0,
                pad: [0.0; 4],
                align: Align::Center,
            }
        }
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
