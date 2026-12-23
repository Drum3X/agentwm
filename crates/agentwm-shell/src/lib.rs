//! agentwm's shell: islands of Liquid Glass UI along the screen, drawn by the shell and laid on
//! glass agentwm draws under them (agentwm-glass-v1). So far only the old clock island at the
//! top of each screen's middle, off unless `--clock` asks for it, and the galleries.

mod gallery;
mod kept;
mod sweep;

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
use agentwm_ui::{Align, Colour, Fonts, Item, Key, Node, Ui, text_style, ts};
use gallery::{at_days_09, gallery, gallery_with_readout, in_an_hour, next_monday_09};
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
/// The lens that reads the page under a whole gallery page.
const GALLERY_PAGE: u32 = 9_990;
/// The page colour glass is shaded for before agentwm says what lies behind it.
const PAGE: [f32; 3] = [0.87, 0.875, 0.886];

/// How the shell runs: where it writes what it did, for tests.
#[derive(Debug, Default)]
pub struct Options {
    pub log: Option<String>,
    /// Instead of the islands, a gallery of components over the whole screen, laid out from
    /// a point, for setting them beside the kit's: `buttons`.
    pub gallery: Option<(String, [f32; 2])>,
    /// The old clock island at the top centre (off by default: agentwm draws its Dynamic
    /// Island there).
    pub clock: bool,
}

struct Shell {
    gallery: Option<(String, [f32; 2])>,
    clock: bool,
    sweep: Option<sweep::SweepDemo>,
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
    /// The theme agentwm told (agentwm-glass-v1 theme): it alone picks light or dark.
    theme: Option<agentwm_gfx::theme::Theme>,
    /// The sweep demo's page as last painted, and what it was painted for.
    painted: Option<(String, Vec<u8>)>,
    /// The canvases drawn into, kept from frame to frame: the page, and what lies over its glass.
    main: kept::Kept,
    front_kept: kept::Kept,
    /// The lenses last sent, as sent.
    sent_lenses: Vec<Vec<u8>>,
    /// How dark the text is now, fading toward `dark`.
    dark_mix: Option<f32>,
    /// How light the page under each lens is, as agentwm last told (by the lens's index), and
    /// the glass each lens was for when last drawn.
    lights: std::collections::HashMap<u32, f32>,
    lens_ids: Vec<u32>,
    /// Something changed since it was last drawn.
    dirty: bool,
    /// What asked for the next frame, for the log.
    why: Vec<&'static str>,
    plain: bool,
    scale: i32,
    configured: bool,
    waiting: bool,
    last: Option<u32>,
    last_draw: Option<Instant>,
    /// `AGENTWM_SHELL_CLOCK=PATH`: the interface's clock (seconds) read from PATH each frame
    /// instead of the frame times, for frame-by-frame comparisons; and its last reading.
    outside_clock: Option<(String, Option<f64>)>,
    /// What of the time was last drawn.
    shown: Option<String>,
    /// The Island page's state.
    island_demo: gallery::IslandDemo,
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
        .bind::<AgentwmGlassManagerV1, _, _>(&qh, 2..=2, Quiet)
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
        (name, [at[0] - corner[0], at[1] - corner[1]], corner)
    });
    let sweep = gallery
        .as_ref()
        .filter(|g| g.0 == "sweep")
        .map(|g| sweep::SweepDemo::new(g.2));
    let gallery = gallery.map(|(name, at, _)| (name, at));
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
                | "island"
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
        clock: options.clock,
        sweep,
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
        theme: None,
        painted: None,
        main: kept::Kept::new(),
        front_kept: kept::Kept::new(),
        sent_lenses: Vec::new(),
        dark_mix: None,
        lights: std::collections::HashMap::new(),
        lens_ids: Vec::new(),
        dirty: false,
        why: Vec::new(),
        scale: 1,
        configured: false,
        waiting: false,
        last: None,
        last_draw: None,
        shown: None,
        island_demo: gallery::IslandDemo::default(),
        outside_clock: std::env::var("AGENTWM_SHELL_CLOCK").ok().map(|p| (p, None)),
        log: options.log.map(|p| std::fs::File::create(p).expect("log")),
    };
    // Wakes at each new minute if it shows the time, and whenever agentwm says something.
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
                shell.wake("key repeat");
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
        // Without the time on it nothing but an event wakes it.
        let mut wait = match shell.time_shown() {
            Some(_) => until_next_minute().as_millis().min(60_000) as i32 + 5,
            None => i32::MAX,
        };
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
        if shell.configured && shell.time_shown() != shell.shown {
            shell.wake("minute");
            shell.draw(&qh, None);
        }
    }
}

/// Damages `area` (device pixels) of `surface`.
fn damage_area(surface: &wl_surface::WlSurface, [x0, y0, x1, y1]: kept::Area) {
    surface.damage_buffer(x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32);
}

/// The local time as the clock shows it, "HH:MM".
/// Seconds since the epoch; under a stepped clock (`AGENTWM_SHELL_CLOCK`, for screenshots that
/// must come out the same every run) a fixed moment instead of the real time.
fn wall_time() -> libc::time_t {
    if std::env::var_os("AGENTWM_SHELL_CLOCK").is_some() {
        // 2026-01-05 09:41:00 UTC.
        return 1_767_606_060;
    }
    // SAFETY: `time` with a null pointer only returns the time.
    unsafe { libc::time(std::ptr::null_mut()) }
}

fn clock() -> String {
    // SAFETY: time and localtime_r only write into the struct given.
    unsafe {
        let now = wall_time();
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
        let now = wall_time();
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
                style: text_style(ts::BODY, 600),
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
    /// What of the time is on the screen: the minute, the day, or nothing, and then a new minute
    /// draws nothing.
    fn time_shown(&self) -> Option<String> {
        match &self.gallery {
            Some((name, _)) => gallery::time_shown(name),
            None => self.clock.then(clock),
        }
    }

    /// Gallery page `name` (or the sweep demo); what it draws straight on the page takes its
    /// ink from the page.
    fn gallery_page(&self, name: &str) -> Node {
        let page = match &self.sweep {
            Some(sweep) => sweep.node(&self.ui, self.dark() || self.plain),
            None if name == "island" => gallery::island_page(&self.island_demo),
            None => gallery_with_readout(
                name,
                &self.date_reel_default,
                gallery::readout(name, &self.ui),
            ),
        };
        Node::OnPage {
            id: GALLERY_PAGE,
            child: Box::new(page),
        }
    }

    /// Dark glass, as the theme says; dark until agentwm has told it.
    fn dark(&self) -> bool {
        self.theme
            .is_none_or(|t| t.appearance == agentwm_gfx::theme::Appearance::Dark)
    }

    /// The screen the shell is on, logical px.
    fn screen(&self) -> [f32; 2] {
        self.outputs
            .outputs()
            .find_map(|o| self.outputs.info(&o)?.logical_size)
            .map_or([1280.0, 720.0], |(w, h)| [w as f32, h as f32])
    }

    /// While the sweep demo's wave crosses and nothing else moves, the page and its glass are
    /// what they were: only the wave's frame is new, sent with the same picture. False when the
    /// whole frame must be drawn (`swept`: the turn has been moved on already).
    fn fast_sweep(
        &mut self,
        qh: &QueueHandle<Self>,
        dt: f32,
        began: Instant,
        swept: &mut bool,
    ) -> bool {
        let Some(sweep) = &mut self.sweep else {
            return false;
        };
        let scale = self.scale.max(1);
        let (w, h) = (self.size.0 as i32 * scale, self.size.1 as i32 * scale);
        let quiet = sweep.playing()
            && self.pending_keys.is_empty()
            && self.pending_pointer_edges.is_empty()
            && self.pending_wheel.is_empty()
            && !self.plain
            && self
                .painted
                .as_ref()
                .is_some_and(|(_, b)| b.len() == (w * h * 4) as usize);
        if !quiet {
            return false;
        }
        let was = sweep.turned();
        let playing = sweep.step(dt);
        *swept = true;
        if sweep.turned() != was || !playing {
            return false;
        }
        let frame = sweep.frame();
        let Some(glass) = &self.glass else {
            return false;
        };
        let Ok((buffer, bytes)) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        else {
            return false;
        };
        bytes.copy_from_slice(&self.painted.as_ref().expect("checked").1);
        glass.reset();
        for lens in &self.sent_lenses {
            glass.add_lens(lens.clone());
        }
        if let Some(frame) = frame {
            glass.set_sweep(serde_json::to_vec(&frame).expect("a sweep is JSON"));
        }
        let surface = self.layer.wl_surface().clone();
        if buffer.attach_to(&surface).is_err() {
            return false;
        }
        surface.set_buffer_scale(scale);
        surface.damage_buffer(0, 0, w, h);
        self.waiting = true;
        surface.frame(qh, FrameCallbackData(surface.clone()));
        self.layer.commit();
        let paint = began.elapsed().as_secs_f64() * 1000.0;
        self.write(format_args!("drawn sweep paint={paint:.2}ms"));
        true
    }

    /// Asks for a frame, because of `why`.
    fn wake(&mut self, why: &'static str) {
        self.dirty = true;
        if !self.why.contains(&why) {
            self.why.push(why);
        }
    }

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
        let why = std::mem::take(&mut self.why).join("+");
        let now_inst = Instant::now();
        let dt = match (self.last, time) {
            (Some(a), Some(b)) => (b.wrapping_sub(a) as f32 / 1000.0).clamp(0.0, 1.0 / 30.0),
            _ => self
                .last_draw
                .map_or(0.0, |t| now_inst.duration_since(t).as_secs_f32())
                .clamp(0.0, 1.0 / 30.0),
        };
        let dt = match &mut self.outside_clock {
            Some((path, last)) => {
                let t = std::fs::read_to_string(&*path)
                    .ok()
                    .and_then(|s| s.trim().parse::<f64>().ok());
                let step = match (*last, t) {
                    (Some(a), Some(b)) => (b - a).max(0.0) as f32,
                    _ => 0.0,
                };
                *last = t.or(*last);
                step
            }
            None => dt,
        };
        self.last = time.or(self.last);
        self.last_draw = Some(now_inst);
        self.shown = self.time_shown();
        let mut swept = false;
        if self.fast_sweep(qh, dt, now_inst, &mut swept) {
            return;
        }
        let (node, at) = match &self.gallery {
            Some((name, at)) => (self.gallery_page(name), *at),
            None => {
                // The clock is off unless asked for: agentwm's own Dynamic Island is at the
                // top centre now.
                let node = if self.clock {
                    island(&clock())
                } else {
                    Node::Space { size: [0.0, 0.0] }
                };
                let size = self.ui.measure(&node);
                let at = [
                    ((self.size.0 as f32 - size[0]) / 2.0).round(),
                    ((self.size.1 as f32 - size[1]) / 2.0).round() - 6.0,
                ];
                (node, at)
            }
        };
        // The text fades between its colours as the glass does between light and dark.
        let dark = self.dark() && !self.plain;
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
        let t_pre = now_inst.elapsed();
        let probed = self.ui.layout(&node, at, mix);
        let t_layout1 = now_inst.elapsed();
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
        let t_step = now_inst.elapsed();
        let mut preset_clicked = false;
        let screen = self.screen();
        let light = !(self.dark() || self.plain);
        let clicked = self.ui.take_clicked_buttons();
        if let Some(sweep) = &mut self.sweep {
            for &bid in &clicked {
                sweep.clicked(bid, &probed, &self.ui, screen, light);
            }
            // (Played from outside only once agentwm has told the theme.)
            if self.theme.is_some() {
                sweep.autoplay(&probed, &self.ui, screen, light);
            }
            preset_clicked |= !clicked.is_empty();
            preset_clicked |= if swept {
                sweep.playing()
            } else {
                sweep.step(dt)
            };
        }
        let chosen = self.ui.take_chosen();
        preset_clicked |= self.island_demo.take(&clicked, &chosen);
        for bid in clicked {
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
        let quiet = self.sweep.is_some() && !(stepped || keyed || wheeled || mix != target);
        let moving = stepped
            || keyed
            || wheeled
            || preset_clicked
            || mix != target
            || self.outside_clock.is_some();
        // Re-lay out after stepping so revealed items, badges, readouts and resting frames match
        // the glass on the very same commit rather than trailing by one frame.
        let node = match &self.gallery {
            Some((name, _)) => self.gallery_page(name),
            None => node,
        };
        let t_mid = now_inst.elapsed();
        let items = self.ui.layout(&node, at, mix);
        let t_layout2 = now_inst.elapsed();
        let lenses = self.ui.lenses_with_ids(&items, PAGE);
        if self.gallery.as_ref().is_some_and(|g| g.0 == "island") {
            let line = gallery::island_log(&items, &self.ui, &self.island_demo, at);
            self.write(format_args!("{line}"));
        }
        let controls = self.ui.controls(&items);
        let t_lenses = now_inst.elapsed();
        self.lens_ids = lenses.iter().map(|(id, _)| *id).collect();
        let scale = self.scale.max(1);
        let (w, h) = (self.size.0 as i32 * scale, self.size.1 as i32 * scale);
        // While only a sweep moves, the page is the same picture each frame: it is not painted again.
        let key = format!("{w}x{h} {node:?}");
        let reuse = quiet && self.painted.as_ref().is_some_and(|(k, _)| *k == key);
        let mut unused = Canvas::new(0, 0, scale as f32);
        let canvas = if reuse {
            &mut unused
        } else {
            self.main.begin(w as usize, h as usize, scale as f32)
        };
        if self.plain && !reuse {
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
        let painting = Instant::now();
        if !reuse {
            self.ui
                .paint(&items, scale as f32, &mut canvas.pixels, w as usize);
        }
        let ui_paint = painting.elapsed().as_secs_f64() * 1000.0;
        if self.plain && !reuse {
            self.ui
                .paint_slide_plain(&items, scale as f32, &mut canvas.pixels, w as usize);
        }
        let t_paint = now_inst.elapsed();
        if let Some(glass) = &self.glass {
            glass.reset();
            if !self.plain {
                let mut sent = Vec::new();
                for (_, lens) in lenses {
                    let json = serde_json::to_vec(&lens).expect("a lens is JSON");
                    glass.add_lens(json.clone());
                    sent.push(json);
                }
                self.sent_lenses = sent;
                for control in controls {
                    glass.add_control(serde_json::to_vec(&control).expect("a control is JSON"));
                }
                if let Some(frame) = self.sweep.as_ref().and_then(sweep::SweepDemo::frame) {
                    glass.set_sweep(serde_json::to_vec(&frame).expect("a sweep is JSON"));
                }
            }
        }
        let t_send = now_inst.elapsed();
        let Ok((buffer, bytes)) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        let damage = if let (true, Some((_, kept))) = (reuse, &self.painted) {
            bytes.copy_from_slice(kept);
            None
        } else {
            let damage = self.main.write(bytes);
            if self.sweep.is_some() {
                self.painted = Some((key, bytes.to_vec()));
            }
            damage
        };
        let t_upload = now_inst.elapsed();
        let mut front_paint = t_upload;
        let surface = self.layer.wl_surface().clone();
        if buffer.attach_to(&surface).is_err() {
            return;
        }
        surface.set_buffer_scale(scale);
        if reuse {
            surface.damage_buffer(0, 0, w, h);
        } else if let Some(area) = damage {
            damage_area(&surface, area);
        }
        if let (false, Some((front_surface, _))) = (reuse, &self.front) {
            let front_canvas = self.front_kept.begin(w as usize, h as usize, scale as f32);
            let drew_front = !self.plain
                && self
                    .ui
                    .paint_front(&items, scale as f32, &mut front_canvas.pixels, w as usize);
            front_paint = now_inst.elapsed();
            if drew_front {
                if let Ok((fbuf, fbytes)) =
                    self.pool
                        .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
                {
                    let damage = self.front_kept.write(fbytes);
                    if fbuf.attach_to(front_surface).is_ok() {
                        front_surface.set_buffer_scale(scale);
                        if let Some(area) = damage {
                            damage_area(front_surface, area);
                        }
                        front_surface.commit();
                        self.front_shown = true;
                    }
                }
            } else if self.front_shown {
                front_surface.attach(None, 0, 0);
                front_surface.commit();
                self.front_shown = false;
                self.front_kept.blank();
            }
        }
        let t_front = now_inst.elapsed();
        self.waiting = moving;
        if moving {
            surface.frame(qh, FrameCallbackData(surface.clone()));
        } else {
            self.last = None;
            self.last_draw = None;
        }
        self.layer.commit();
        let shown = clock();
        let plain = self.plain;
        let t_end = now_inst.elapsed();
        let paint = t_end.as_secs_f64() * 1000.0;
        let ms = |a: Duration, b: Duration| (b.saturating_sub(a)).as_secs_f64() * 1000.0;
        self.write(format_args!(
            "drawn {shown} why={why} dark={dark} plain={plain} paint={paint:.2}ms ui={ui_paint:.2}ms \
             phases pre={:.3} layout={:.3} step={:.3} mid={:.3} layout2={:.3} lenses={:.3} \
             paint={:.3} send={:.3} upload={:.3} fpaint={:.3} front={:.3} commit={:.3} moving={moving}",
            ms(Duration::ZERO, t_pre),
            ms(t_pre, t_layout1),
            ms(t_layout1, t_step),
            ms(t_step, t_mid),
            ms(t_mid, t_layout2),
            ms(t_layout2, t_lenses),
            ms(t_lenses, t_paint),
            ms(t_paint, t_send),
            ms(t_send, t_upload),
            ms(t_upload, front_paint),
            ms(front_paint, t_front),
            ms(t_front, t_end),
        ));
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
        self.wake("configure");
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
            self.wake("scale");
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
        self.wake("frame");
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
        let why = match event {
            agentwm_glass_v1::Event::State { state } => {
                shell.plain = state != WEnum::Value(agentwm_glass_v1::State::Glass);
                "glass state"
            }
            agentwm_glass_v1::Event::Theme {
                serial,
                appearance,
                accent,
                tint,
                tint_amount,
                background_hint,
            } => {
                let light = appearance == WEnum::Value(agentwm_glass_v1::Appearance::Light);
                shell.write(format_args!("theme {serial} light={light}"));
                shell.theme = Some(theme_of(
                    light,
                    accent,
                    tint,
                    tint_amount as f32,
                    background_hint as f32,
                ));
                "theme"
            }
            agentwm_glass_v1::Event::LensLight { index, light } => {
                if let Some(&id) = shell.lens_ids.get(index as usize) {
                    shell.lights.insert(id, light as f32);
                    let known = shell
                        .lens_ids
                        .iter()
                        .filter(|id| shell.lights.contains_key(id));
                    let (known, of) = (known.count(), shell.lens_ids.len());
                    shell.write(format_args!("light {known} of {of}"));
                }
                "light"
            }
            _ => return,
        };
        let _ = qh;
        shell.wake(why);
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
                shell.wake("keyboard leave");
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
                        shell.wake("key");
                    }
                    return;
                }
                if let Some(k) = mapped {
                    shell.pending_keys.push((k, true));
                    shell.wake("key");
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
        shell.wake("pointer");
    }
}

/// The theme from agentwm-glass-v1's theme event.
fn theme_of(
    light: bool,
    accent: u32,
    tint: u32,
    tint_amount: f32,
    background_hint: f32,
) -> agentwm_gfx::theme::Theme {
    use agentwm_gfx::theme::{Appearance, Theme, unpack};
    Theme {
        appearance: if light {
            Appearance::Light
        } else {
            Appearance::Dark
        },
        accent: unpack(accent),
        tint: agentwm_gfx::tint::Tint {
            color: unpack(tint),
            amount: tint_amount,
            background: background_hint,
        },
    }
}

#[cfg(test)]
mod theme_tests {
    use super::theme_of;
    use agentwm_gfx::theme::Appearance;

    #[test]
    fn the_theme_event_gives_the_appearance_and_colours() {
        let t = theme_of(true, 0xff0000, 0x007aff, 0.08, 0.05);
        assert_eq!(t.appearance, Appearance::Light);
        assert_eq!(t.accent, [1.0, 0.0, 0.0]);
        assert_eq!(t.tint.amount, 0.08);
        assert_eq!(theme_of(false, 0, 0, 0.0, 0.0).appearance, Appearance::Dark);
    }
}
