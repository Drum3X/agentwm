//! A Wayland window filled with one colour, redrawn at whatever size the compositor asks for.
//! Usage: agentwm-test-client [--app-id ID] [--title TITLE] [--color RRGGBB] [--popup RRGGBB]
//!   [--fixed WxH] [--fixed-late WxH] [--refuse WxH] [--min WxH] [--ignore-close]
//!   [--maximized] [--fullscreen] [--log-input PATH] [--menu RRGGBB] [--lock-pointer] [--lock-session RRGGBB]
//!   [--panel PATH] [--panel-activate NAME] [--panel-raise APP] [--panel-close APP]
//!   [--launcher RRGGBB] [--activate] [--gamma PATH] [--screencopy PATH] [--presentation PATH] [--frames PATH]
//! `--fixed WxH` asks for exactly that size (equal minimum and maximum), like a fixed-size dialog.
//! `--fixed-late WxH` does so only once it got its first configure, as GTK 4 does.
//! `--refuse WxH` always draws that size, whatever it is asked for, and says nothing about it.
//! `--min WxH` cannot get smaller than that: it says so, and draws at least that size, as
//! terminals do.
//! `--popup` opens a 200x100 popup of that colour just past the right edge of the window.
//! `--ignore-close` keeps the window open when the compositor asks it to close.
//! `--maximized` asks to be maximized before the first commit, as Firefox does.
//! `--fullscreen` asks to be fullscreen before the first commit, as games and video players do.
//! `--log-input` binds every seat there is at start and writes a line per pointer and keyboard
//! event to PATH, starting with the seat's name, and a line for each seat and screen it sees.
//! Modifiers are logged as "mods HELD LOCKED", the two xkb masks.
//! `--menu` (with `--log-input`) works like an app menu: a click on the window opens a 200x100
//! popup of that colour that grabs the seat; a click on the popup opens a dialog (a child window
//! titled "dialog", whose key lines end with " dialog") and closes the popup once the dialog
//! is drawn.
//! `--lock-pointer` (with `--log-input`) locks the pointer on the window as a game does and logs
//! "locked", "unlocked" and "relative DX DY" lines.
//! `--lock-session RRGGBB` (with `--log-input`) locks the session as hyprlock does, fills each
//! screen's lock surface with that colour, logs "session locked", and unlocks on Enter.
//! `--launcher RRGGBB` (with `--log-input`) also opens a 200x100 layer surface of that colour that
//! wants the keyboard for itself, as fuzzel does; it logs "launcher shown", and focus lines of it
//! end with " launcher".
//! `--activate` asks to be activated once it is drawn, then titles its window "activated".
//! `--panel PATH` watches workspaces and windows as a panel does and logs "workspaces 1* 2"
//! (the shown one starred) and "task APP active=BOOL" lines; with `--panel-activate NAME` it
//! shows that workspace, with `--panel-raise APP` or `--panel-close APP` it brings forward or
//! closes that program's window, once.
//! `--gamma PATH` asks for the first screen's colour tables as a night light program does and
//! logs "gamma size N" or "gamma failed".
//! `--screencopy PATH` copies the first screen with wlr-screencopy, as hyprlock does, and logs
//! "screencopy WxH RRGGBB" with the colour of its middle pixel, or "screencopy failed".
//! `--cast PATH` opens an ext-image-copy-capture session on the first screen and keeps it, as
//! a screen sharing portal does; it logs "cast stopped" when the compositor ends it.
//! `--presentation PATH` asks with wp_presentation when each frame reached the screen and logs
//! "presented refresh=NS" (the screen's refresh interval in nanoseconds) or "discarded".
//! `--frames PATH` keeps asking for frame callbacks, as an animating program does, committing
//! without changes, and logs "frame" for each one it gets.
//! `--animate` redraws the whole window in a new shade on every frame callback, as a video
//! or an animating program does.
//!
//! Taken from kwm-compositor (github.com/Drum3X/kwm, 645c13d).

use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, QueueHandle,
        globals::registry_queue_init,
        protocol::wl_surface::WlSurface,
        protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    },
    reexports::protocols::xdg::shell::client::xdg_positioner,
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::{
            XdgPositioner, XdgShell, XdgSurface,
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};

struct App {
    ignore_close: bool,
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    window: Window,
    color: u32,
    compositor: CompositorState,
    xdg: XdgShell,
    popup_color: Option<u32>,
    popup: Option<Popup>,
    menu_color: Option<u32>,
    menu: Option<Popup>,
    dialog: Option<Window>,
    fixed: Option<(u32, u32)>,
    fixed_late: Option<(u32, u32)>,
    refuse: Option<(u32, u32)>,
    min: (u32, u32),
    log: Option<std::fs::File>,
    seats: Vec<wl_seat::WlSeat>,
    lock: Option<(Constraints, Relatives)>,
    /// The pointer to lock once the window is on screen.
    lock_on: Option<(wl_pointer::WlPointer, SeatName)>,
    session: Option<SessionLock>,
    session_color: u32,
    lock_surfaces: Vec<SessionLockSurface>,
    launcher: Option<LayerSurface>,
    launcher_color: u32,
    /// Until it was asked for.
    activate: Option<ActivationState>,
    activating: Option<ActivationState>,
    panel: Option<std::fs::File>,
    panel_workspaces: Vec<ExtWorkspaceHandleV1>,
    panel_activate: Option<String>,
    panel_raise: Option<String>,
    panel_close: Option<String>,
    panel_seat: Option<wl_seat::WlSeat>,
    copy: Option<smithay_client_toolkit::shm::slot::Buffer>,
    copy_size: (i32, i32),
    presentation: Option<(WpPresentation, QueueHandle<App>)>,
    frames: Option<std::fs::File>,
    animate: bool,
    size: (u32, u32),
    tick: u32,
    exit: bool,
}

fn main() {
    let mut app_id = "agentwm-test-client".to_string();
    let mut title = "agentwm test client".to_string();
    let mut color = 0xff_80_80_80u32;
    let mut popup_color = None;
    let mut menu_color = None;
    let mut fixed: Option<(u32, u32)> = None;
    let mut fixed_late = None;
    let mut refuse = None;
    let mut min = None;
    let mut ignore_close = false;
    let mut maximized = false;
    let mut fullscreen = false;
    let mut log_input = None;
    let mut lock_pointer = false;
    let mut animate = false;
    let mut lock_session = None;
    let mut launcher = None;
    let mut activate = false;
    let mut panel = None;
    let mut gamma = None;
    let mut screencopy = None;
    let mut cast = None;
    let mut presentation = None;
    let mut frames = None;
    let mut panel_activate = None;
    let mut panel_raise = None;
    let mut panel_close = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--ignore-close" {
            ignore_close = true;
            continue;
        }
        if arg == "--maximized" {
            maximized = true;
            continue;
        }
        if arg == "--fullscreen" {
            fullscreen = true;
            continue;
        }
        if arg == "--animate" {
            animate = true;
            continue;
        }
        if arg == "--activate" {
            activate = true;
            continue;
        }
        if arg == "--lock-pointer" {
            lock_pointer = true;
            continue;
        }
        let value = args.next().unwrap_or_default();
        match arg.as_str() {
            "--app-id" => app_id = value,
            "--title" => title = value,
            "--color" => color = parse_color(&value),
            "--popup" => popup_color = Some(parse_color(&value)),
            "--menu" => menu_color = Some(parse_color(&value)),
            "--log-input" => log_input = Some(value),
            "--lock-session" => lock_session = Some(parse_color(&value)),
            "--launcher" => launcher = Some(parse_color(&value)),
            "--panel" => panel = Some(value),
            "--gamma" => gamma = Some(value),
            "--screencopy" => screencopy = Some(value),
            "--cast" => cast = Some(value),
            "--presentation" => presentation = Some(value),
            "--frames" => frames = Some(value),
            "--panel-activate" => panel_activate = Some(value),
            "--panel-raise" => panel_raise = Some(value),
            "--panel-close" => panel_close = Some(value),
            "--fixed" => fixed = Some(parse_size(&value)),
            "--fixed-late" => fixed_late = Some(parse_size(&value)),
            "--refuse" => refuse = Some(parse_size(&value)),
            "--min" => min = Some(parse_size(&value)),
            _ => panic!("unknown argument {arg}"),
        }
    }

    let conn = Connection::connect_to_env().expect("no Wayland compositor");
    let (globals, mut queue) = registry_queue_init(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let xdg = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");

    let window = xdg.create_window(
        compositor.create_surface(&qh),
        WindowDecorations::RequestServer,
        &qh,
    );
    window.set_title(title);
    window.set_app_id(app_id);
    if let Some(size) = fixed {
        window.set_min_size(Some(size));
        window.set_max_size(Some(size));
    }
    if min.is_some() {
        window.set_min_size(min);
    }
    if maximized {
        window.set_maximized();
    }
    if fullscreen {
        window.set_fullscreen(None);
    }
    window.commit();

    let pool = SlotPool::new(64 * 64 * 4, &shm).expect("shm pool");
    let mut app = App {
        ignore_close,
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        shm,
        pool,
        window,
        color,
        compositor,
        xdg,
        popup_color,
        popup: None,
        menu_color,
        menu: None,
        dialog: None,
        fixed,
        fixed_late,
        refuse,
        min: min.unwrap_or_default(),
        log: None,
        seats: Vec::new(),
        lock: None,
        lock_on: None,
        session: None,
        session_color: lock_session.unwrap_or(0),
        lock_surfaces: Vec::new(),
        launcher: None,
        launcher_color: launcher.unwrap_or(0),
        activate: activate.then(|| ActivationState::bind(&globals, &qh).expect("xdg-activation")),
        activating: None,
        panel: None,
        panel_workspaces: Vec::new(),
        panel_activate,
        panel_raise,
        panel_close,
        copy: None,
        copy_size: (0, 0),
        presentation: None,
        frames: None,
        animate,
        size: (0, 0),
        tick: 0,
        panel_seat: None,
        exit: false,
    };
    if let Some(path) = log_input {
        app.log = Some(std::fs::File::create(path).expect("input log"));
        if lock_pointer {
            let constraints: Constraints = globals
                .bind(&qh, 1..=1, Quiet)
                .expect("pointer constraints");
            let relatives: Relatives = globals.bind(&qh, 1..=1, Quiet).expect("relative pointer");
            app.lock = Some((constraints, relatives));
        }
        for global in globals.contents().clone_list() {
            if global.interface == "wl_seat" {
                let seat: wl_seat::WlSeat = globals.registry().bind(
                    global.name,
                    global.version.min(5),
                    &qh,
                    SeatName::default(),
                );
                app.seats.push(seat);
            }
        }
    }
    if let Some(path) = panel {
        app.panel = Some(std::fs::File::create(path).expect("panel log"));
        let _: ExtWorkspaceManagerV1 = globals
            .bind(&qh, 1..=1, PanelData::default())
            .expect("ext-workspace");
        let _: ZwlrForeignToplevelManagerV1 = globals
            .bind(&qh, 1..=3, PanelData::default())
            .expect("foreign toplevels");
        app.panel_seat = globals.bind(&qh, 1..=5, SeatName::default()).ok();
    }
    if let Some(path) = gamma {
        app.panel = Some(std::fs::File::create(path).expect("gamma log"));
        queue.roundtrip(&mut app).expect("roundtrip");
        let output = app.outputs.outputs().next().expect("a screen");
        let manager: ZwlrGammaControlManagerV1 = globals
            .bind(&qh, 1..=1, PanelData::default())
            .expect("gamma control");
        manager.get_gamma_control(&output, &qh, PanelData::default());
    }
    if let Some(path) = screencopy {
        app.panel = Some(std::fs::File::create(path).expect("screencopy log"));
        queue.roundtrip(&mut app).expect("roundtrip");
        let output = app.outputs.outputs().next().expect("a screen");
        let manager: ZwlrScreencopyManagerV1 = globals
            .bind(&qh, 1..=3, PanelData::default())
            .expect("wlr-screencopy");
        manager.capture_output(0, &output, &qh, PanelData::default());
    }
    if let Some(path) = cast {
        app.panel = Some(std::fs::File::create(path).expect("cast log"));
        queue.roundtrip(&mut app).expect("roundtrip");
        let output = app.outputs.outputs().next().expect("a screen");
        let sources: ExtOutputImageCaptureSourceManagerV1 = globals
            .bind(&qh, 1..=1, PanelData::default())
            .expect("output capture sources");
        let capture: ExtImageCopyCaptureManagerV1 = globals
            .bind(&qh, 1..=1, PanelData::default())
            .expect("image copy capture");
        let source = sources.create_source(&output, &qh, PanelData::default());
        capture.create_session(
            &source,
            ext_image_copy_capture_manager_v1::Options::empty(),
            &qh,
            PanelData::default(),
        );
    }
    if let Some(path) = frames {
        app.frames = Some(std::fs::File::create(path).expect("frames log"));
    }
    if let Some(path) = presentation {
        app.panel = Some(std::fs::File::create(path).expect("presentation log"));
        let presentation: WpPresentation = globals
            .bind(&qh, 1..=2, PanelData::default())
            .expect("wp_presentation");
        app.presentation = Some((presentation, qh.clone()));
    }
    if launcher.is_some() {
        let layers = LayerShell::bind(&globals, &qh).expect("layer shell");
        let surface = app.compositor.create_surface(&qh);
        let layer = layers.create_layer_surface(&qh, surface, Layer::Overlay, Some("menu"), None);
        layer.set_size(200, 100);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        app.launcher = Some(layer);
    }
    if lock_session.is_some() {
        let manager = SessionLockState::new(&globals, &qh);
        app.session = Some(manager.lock(&qh).expect("ext-session-lock"));
    }
    while !app.exit {
        if queue.blocking_dispatch(&mut app).is_err() {
            break;
        }
    }
}

fn parse_size(s: &str) -> (u32, u32) {
    let (w, h) = s.split_once('x').expect("sizes are WxH");
    (w.parse().expect("width"), h.parse().expect("height"))
}

fn parse_color(s: &str) -> u32 {
    0xff00_0000 | u32::from_str_radix(s.trim_start_matches('#'), 16).expect("colours are RRGGBB")
}

impl App {
    fn draw(&mut self, width: u32, height: u32) {
        let surface = self.window.wl_surface().clone();
        self.fill(&surface, width, height, self.color);
        if let Some((presentation, qh)) = &self.presentation {
            presentation.feedback(&surface, qh, PanelData::default());
        }
        self.window.commit();
    }

    fn fill(&mut self, surface: &WlSurface, width: u32, height: u32, color: u32) {
        let stride = width as i32 * 4;
        let (buffer, canvas) = self
            .pool
            .create_buffer(
                width as i32,
                height as i32,
                stride,
                wl_shm::Format::Argb8888,
            )
            .expect("buffer");
        let px = color.to_le_bytes();
        for chunk in canvas.chunks_exact_mut(4) {
            chunk.copy_from_slice(&px);
        }
        surface.damage_buffer(0, 0, width as i32, height as i32);
        buffer.attach_to(surface).expect("attach");
    }

    fn open_popup(&mut self, qh: &QueueHandle<Self>, width: i32, height: i32) {
        let positioner = XdgPositioner::new(&self.xdg).expect("positioner");
        positioner.set_size(200, 100);
        positioner.set_anchor_rect(0, 0, width, height);
        positioner.set_anchor(xdg_positioner::Anchor::Right);
        positioner.set_gravity(xdg_positioner::Gravity::BottomRight);
        let popup = Popup::new(
            self.window.xdg_surface(),
            &positioner,
            qh,
            &self.compositor,
            &self.xdg,
        )
        .expect("popup");
        popup.wl_surface().commit();
        self.popup = Some(popup);
    }

    /// The menu: a popup at 10,10 in the window that grabs `seat`, as app menus do.
    fn open_menu(&mut self, qh: &QueueHandle<Self>, seat: &wl_seat::WlSeat, serial: u32) {
        let positioner = XdgPositioner::new(&self.xdg).expect("positioner");
        positioner.set_size(200, 100);
        positioner.set_anchor_rect(10, 10, 1, 1);
        positioner.set_anchor(xdg_positioner::Anchor::TopLeft);
        positioner.set_gravity(xdg_positioner::Gravity::BottomRight);
        let menu = Popup::new(
            self.window.xdg_surface(),
            &positioner,
            qh,
            &self.compositor,
            &self.xdg,
        )
        .expect("menu");
        menu.xdg_popup().grab(seat, serial);
        menu.wl_surface().commit();
        self.menu = Some(menu);
    }

    fn clicked(
        &mut self,
        qh: &QueueHandle<Self>,
        seat: &wl_seat::WlSeat,
        serial: u32,
        surface: &WlSurface,
    ) {
        if self.menu_color.is_none() {
            return;
        }
        if self
            .menu
            .as_ref()
            .is_some_and(|m| m.wl_surface() == surface)
        {
            let dialog = self.xdg.create_window(
                self.compositor.create_surface(qh),
                WindowDecorations::RequestServer,
                qh,
            );
            dialog.set_title("dialog");
            dialog.set_parent(Some(&self.window));
            dialog.commit();
            self.dialog = Some(dialog);
        } else if surface == self.window.wl_surface()
            && self.menu.is_none()
            && self.dialog.is_none()
        {
            self.open_menu(qh, seat, serial);
        }
    }

    fn is_dialog(&self, surface: Option<&WlSurface>) -> bool {
        self.dialog
            .as_ref()
            .is_some_and(|d| Some(d.wl_surface()) == surface)
    }
}

impl WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, window: &Window) {
        if self.is_dialog(Some(window.wl_surface())) {
            self.dialog = None;
            return;
        }
        self.exit = !self.ignore_close;
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        if let Some(activation) = self.activate.take() {
            let request = RequestData {
                app_id: None,
                seat_and_serial: None,
                surface: None,
                udata: (),
            };
            activation.request_token(qh, request);
            self.activating = Some(activation);
        }
        if self.is_dialog(Some(window.wl_surface())) {
            let w = configure.new_size.0.map_or(300, |v| v.get());
            let h = configure.new_size.1.map_or(150, |v| v.get());
            let surface = window.wl_surface().clone();
            let color = self.menu_color.unwrap_or(self.color);
            self.fill(&surface, w, h, color);
            // The menu closes only once the dialog is on screen, as Qt's do.
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
            window.commit();
            return;
        }
        if let Some(size) = self.fixed_late.take() {
            self.window.set_min_size(Some(size));
            self.window.set_max_size(Some(size));
            self.fixed = Some(size);
        }
        let (w, h) = self.fixed.or(self.refuse).unwrap_or((
            configure.new_size.0.map_or(300, |v| v.get()),
            configure.new_size.1.map_or(200, |v| v.get()),
        ));
        let (w, h) = (w.max(self.min.0), h.max(self.min.1));
        self.size = (w, h);
        if self.frames.is_some() || self.animate || self.lock.is_some() {
            let surface = window.wl_surface().clone();
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
        }
        self.draw(w, h);
        let sized = configure.new_size.0.is_some() && configure.new_size.1.is_some();
        if sized && self.popup_color.is_some() && self.popup.is_none() {
            self.open_popup(qh, w as i32, h as i32);
        }
    }
}

impl PopupHandler for App {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        let surface = popup.wl_surface().clone();
        let color = if self
            .menu
            .as_ref()
            .is_some_and(|m| m.wl_surface() == &surface)
        {
            self.menu_color.unwrap_or(self.color)
        } else {
            self.popup_color.unwrap_or(self.color)
        };
        self.fill(&surface, config.width as u32, config.height as u32, color);
        surface.commit();
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup) {
        if self
            .menu
            .as_ref()
            .is_some_and(|m| m.wl_surface() == popup.wl_surface())
        {
            self.menu = None;
        } else {
            self.popup = None;
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.launcher = None;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        let surface = layer.wl_surface().clone();
        self.fill(&surface, 200, 100, self.launcher_color);
        surface.commit();
        self.log(format_args!("launcher shown"));
    }
}

impl ActivationHandler for App {
    type RequestUdata = ();

    fn new_token(&mut self, token: String, _: &RequestData<()>) {
        if let Some(activation) = self.activating.take() {
            activation.activate::<App>(self.window.wl_surface(), token);
            self.window.set_title("activated");
            self.window.commit();
        }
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
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.is_dialog(Some(surface)) {
            self.menu = None;
        }
        if surface == self.window.wl_surface()
            && let Some((pointer, seat)) = self.lock_on.take()
            && let Some((constraints, relatives)) = &self.lock
        {
            constraints.lock_pointer(
                surface,
                &pointer,
                None,
                zwp_pointer_constraints_v1::Lifetime::Persistent,
                qh,
                seat.clone(),
            );
            relatives.get_relative_pointer(&pointer, qh, seat);
        }
        if self.animate && surface == self.window.wl_surface() {
            self.tick = self.tick.wrapping_add(1);
            let v = (self.tick * 7 % 200 + 28) as u8;
            let color = u32::from_be_bytes([0xff, v, 255 - v, 128]);
            let (w, h) = self.size;
            let surface = surface.clone();
            self.fill(&surface, w, h, color);
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
            surface.commit();
            return;
        }
        if surface == self.window.wl_surface()
            && let Some(file) = &mut self.frames
        {
            let _ = writeln!(file, "frame");
            let _ = file.flush();
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
            surface.commit();
        }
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

delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if let Some(name) = self.outputs.info(&output).and_then(|i| i.name) {
            self.log(format_args!("output {name}"));
        }
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl App {
    fn log(&mut self, line: std::fmt::Arguments) {
        if let Some(file) = &mut self.log {
            let _ = writeln!(file, "{line}");
        }
    }
}

/// A seat's name, shared with its pointer and keyboard, which only learn it later, and the
/// surfaces they are on.
#[derive(Default, Clone)]
struct SeatName {
    name: Arc<Mutex<String>>,
    seat: Arc<Mutex<Option<wl_seat::WlSeat>>>,
    pointer_on: Arc<Mutex<Option<WlSurface>>>,
    keyboard_on: Arc<Mutex<Option<WlSurface>>>,
}

impl SeatName {
    fn get(&self) -> String {
        self.name.lock().unwrap().clone()
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<wl_seat::WlSeat, App> for SeatName {
    fn event(
        &self,
        app: &mut App,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &Connection,
        qh: &QueueHandle<App>,
    ) {
        *self.seat.lock().unwrap() = Some(seat.clone());
        match event {
            wl_seat::Event::Name { name } => {
                app.log(format_args!("seat {name}"));
                *self.name.lock().unwrap() = name;
            }
            wl_seat::Event::Capabilities { capabilities } => {
                let caps = wl_seat::Capability::from_bits_truncate(capabilities.into());
                if caps.contains(wl_seat::Capability::Pointer) {
                    let pointer = seat.get_pointer(qh, self.clone());
                    if app.lock.is_some() {
                        app.lock_on = Some((pointer, self.clone()));
                    }
                }
                if caps.contains(wl_seat::Capability::Keyboard) {
                    seat.get_keyboard(qh, self.clone());
                }
            }
            _ => {}
        }
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<wl_pointer::WlPointer, App> for SeatName {
    fn event(
        &self,
        app: &mut App,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &Connection,
        qh: &QueueHandle<App>,
    ) {
        let seat = self.get();
        match event {
            wl_pointer::Event::Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                *self.pointer_on.lock().unwrap() = Some(surface);
                app.log(format_args!("{seat} enter"));
                app.log(format_args!("{seat} motion {surface_x:.0} {surface_y:.0}"));
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => app.log(format_args!("{seat} motion {surface_x:.0} {surface_y:.0}")),
            wl_pointer::Event::Leave { .. } => app.log(format_args!("{seat} leave")),
            wl_pointer::Event::Button {
                serial,
                button,
                state,
                ..
            } => {
                let pressed =
                    state == wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed);
                app.log(format_args!("{seat} button {button} {pressed}"));
                let on = self.pointer_on.lock().unwrap().clone();
                let wl_seat = self.seat.lock().unwrap().clone();
                if let (true, Some(surface), Some(wl_seat)) = (pressed, on, wl_seat) {
                    app.clicked(qh, &wl_seat, serial, &surface);
                }
            }
            wl_pointer::Event::Axis { axis, value, .. } => {
                app.log(format_args!("{seat} axis {axis:?} {value}"))
            }
            _ => {}
        }
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<wl_keyboard::WlKeyboard, App> for SeatName {
    fn event(
        &self,
        app: &mut App,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        let seat = self.get();
        match event {
            wl_keyboard::Event::Enter { surface, .. } => {
                let suffix = if app.is_dialog(Some(&surface)) {
                    " dialog"
                } else if app
                    .launcher
                    .as_ref()
                    .is_some_and(|l| *l.wl_surface() == surface)
                {
                    " launcher"
                } else {
                    ""
                };
                *self.keyboard_on.lock().unwrap() = Some(surface);
                app.log(format_args!("{seat} focus{suffix}"))
            }
            wl_keyboard::Event::Leave { .. } => app.log(format_args!("{seat} unfocus")),
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_locked,
                ..
            } => app.log(format_args!("{seat} mods {mods_depressed} {mods_locked}")),
            wl_keyboard::Event::Key { key, state, .. } => {
                let pressed = state == wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed);
                let on = self.keyboard_on.lock().unwrap().clone();
                let suffix = if app.is_dialog(on.as_ref()) {
                    " dialog"
                } else {
                    ""
                };
                app.log(format_args!("{seat} key {key} {pressed}{suffix}"));
                if pressed && key == 28 && !app.lock_surfaces.is_empty() {
                    if let Some(session) = app.session.take() {
                        session.unlock();
                        app.lock_surfaces.clear();
                        app.log(format_args!("session unlocked"));
                    }
                }
            }
            _ => {}
        }
    }
}

use smithay_client_toolkit::reexports::protocols::wp::{
    pointer_constraints::zv1::client::{
        zwp_locked_pointer_v1, zwp_pointer_constraints_v1,
        zwp_pointer_constraints_v1::ZwpPointerConstraintsV1 as Constraints,
    },
    relative_pointer::zv1::client::{
        zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1 as Relatives,
        zwp_relative_pointer_v1,
    },
};

/// Data for objects whose events say nothing the client needs.
struct Quiet;

impl smithay_client_toolkit::dispatch2::Dispatch2<Constraints, App> for Quiet {
    fn event(
        &self,
        _: &mut App,
        _: &Constraints,
        _: zwp_pointer_constraints_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<Relatives, App> for Quiet {
    fn event(
        &self,
        _: &mut App,
        _: &Relatives,
        _: <Relatives as wayland_client::Proxy>::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<zwp_locked_pointer_v1::ZwpLockedPointerV1, App>
    for SeatName
{
    fn event(
        &self,
        app: &mut App,
        _: &zwp_locked_pointer_v1::ZwpLockedPointerV1,
        event: zwp_locked_pointer_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match event {
            zwp_locked_pointer_v1::Event::Locked => app.log(format_args!("locked")),
            zwp_locked_pointer_v1::Event::Unlocked => app.log(format_args!("unlocked")),
            _ => {}
        }
    }
}

impl
    smithay_client_toolkit::dispatch2::Dispatch2<zwp_relative_pointer_v1::ZwpRelativePointerV1, App>
    for SeatName
{
    fn event(
        &self,
        app: &mut App,
        _: &zwp_relative_pointer_v1::ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        if let zwp_relative_pointer_v1::Event::RelativeMotion { dx, dy, .. } = event {
            app.log(format_args!("relative {dx:.0} {dy:.0}"));
        }
    }
}

use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
    SessionLockSurfaceConfigure,
};

impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, qh: &QueueHandle<Self>, session_lock: SessionLock) {
        self.log(format_args!("session locked"));
        for output in self.outputs.outputs() {
            let surface = self.compositor.create_surface(qh);
            self.lock_surfaces
                .push(session_lock.create_lock_surface(surface, &output, qh));
        }
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.log(format_args!("session lock refused"));
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        let (w, h) = configure.new_size;
        let wl = surface.wl_surface().clone();
        self.fill(&wl, w, h, self.session_color);
        wl.commit();
    }
}

use smithay_client_toolkit::reexports::{
    protocols::ext::workspace::v1::client::{
        ext_workspace_group_handle_v1::{self, ExtWorkspaceGroupHandleV1},
        ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1},
        ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
    },
    protocols_wlr::foreign_toplevel::v1::client::{
        zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
        zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
    },
};
use wayland_client::Proxy as _;

/// What a panel object last heard about itself.
#[derive(Default, Clone)]
struct PanelData(Arc<Mutex<PanelInfo>>);

#[derive(Default)]
struct PanelInfo {
    name: String,
    app_id: String,
    active: bool,
    gone: bool,
}

impl App {
    fn panel_log(&mut self, line: std::fmt::Arguments) {
        if let Some(file) = &mut self.panel {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<ExtWorkspaceManagerV1, App> for PanelData {
    fn event(
        &self,
        app: &mut App,
        manager: &ExtWorkspaceManagerV1,
        event: ext_workspace_manager_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match event {
            ext_workspace_manager_v1::Event::Workspace { workspace } => {
                app.panel_workspaces.push(workspace);
            }
            ext_workspace_manager_v1::Event::Done => {
                app.panel_workspaces
                    .retain(|w| !w.data::<PanelData>().unwrap().0.lock().unwrap().gone);
                let mut names: Vec<(String, bool)> = app
                    .panel_workspaces
                    .iter()
                    .map(|w| {
                        let i = w.data::<PanelData>().unwrap().0.lock().unwrap();
                        (i.name.clone(), i.active)
                    })
                    .collect();
                names.sort();
                let line = names
                    .iter()
                    .map(|(n, a)| format!("{n}{}", if *a { "*" } else { "" }))
                    .collect::<Vec<_>>()
                    .join(" ");
                app.panel_log(format_args!("workspaces {line}"));
                if let Some(name) = app.panel_activate.clone()
                    && let Some(w) = app
                        .panel_workspaces
                        .iter()
                        .find(|w| w.data::<PanelData>().unwrap().0.lock().unwrap().name == name)
                {
                    w.activate();
                    manager.commit();
                    app.panel_activate = None;
                }
            }
            _ => {}
        }
    }

    fn event_created_child(
        opcode: u16,
        qh: &QueueHandle<App>,
    ) -> Arc<dyn wayland_client::backend::ObjectData> {
        match opcode {
            0 => qh.make_data::<ExtWorkspaceGroupHandleV1, _>(PanelData::default()),
            _ => qh.make_data::<ExtWorkspaceHandleV1, _>(PanelData::default()),
        }
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<ExtWorkspaceGroupHandleV1, App> for PanelData {
    fn event(
        &self,
        _: &mut App,
        _: &ExtWorkspaceGroupHandleV1,
        _: ext_workspace_group_handle_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<ExtWorkspaceHandleV1, App> for PanelData {
    fn event(
        &self,
        _: &mut App,
        _: &ExtWorkspaceHandleV1,
        event: ext_workspace_handle_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        let mut info = self.0.lock().unwrap();
        match event {
            ext_workspace_handle_v1::Event::Name { name } => info.name = name,
            ext_workspace_handle_v1::Event::State { state } => {
                info.active = match state {
                    wayland_client::WEnum::Value(s) => {
                        s.contains(ext_workspace_handle_v1::State::Active)
                    }
                    wayland_client::WEnum::Unknown(bits) => bits & 1 != 0,
                }
            }
            ext_workspace_handle_v1::Event::Removed => info.gone = true,
            _ => {}
        }
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<ZwlrForeignToplevelManagerV1, App> for PanelData {
    fn event(
        &self,
        _: &mut App,
        _: &ZwlrForeignToplevelManagerV1,
        _: zwlr_foreign_toplevel_manager_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }

    fn event_created_child(
        _: u16,
        qh: &QueueHandle<App>,
    ) -> Arc<dyn wayland_client::backend::ObjectData> {
        qh.make_data::<ZwlrForeignToplevelHandleV1, _>(PanelData::default())
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<ZwlrForeignToplevelHandleV1, App> for PanelData {
    fn event(
        &self,
        app: &mut App,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match event {
            zwlr_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                self.0.lock().unwrap().app_id = app_id;
            }
            zwlr_foreign_toplevel_handle_v1::Event::State { state } => {
                let activated = state
                    .chunks_exact(4)
                    .map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
                    .any(|s| s == zwlr_foreign_toplevel_handle_v1::State::Activated as u32);
                self.0.lock().unwrap().active = activated;
            }
            zwlr_foreign_toplevel_handle_v1::Event::Done => {
                let (app_id, active) = {
                    let i = self.0.lock().unwrap();
                    (i.app_id.clone(), i.active)
                };
                app.panel_log(format_args!("task {app_id} active={active}"));
                if app.panel_raise.as_deref() == Some(app_id.as_str())
                    && let Some(seat) = &app.panel_seat
                {
                    handle.activate(seat);
                    app.panel_raise = None;
                }
                if app.panel_close.as_deref() == Some(app_id.as_str()) {
                    handle.close();
                    app.panel_close = None;
                }
            }
            zwlr_foreign_toplevel_handle_v1::Event::Closed => {
                let app_id = self.0.lock().unwrap().app_id.clone();
                app.panel_log(format_args!("task {app_id} closed"));
            }
            _ => {}
        }
    }
}

use smithay_client_toolkit::reexports::protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};

impl smithay_client_toolkit::dispatch2::Dispatch2<ZwlrGammaControlManagerV1, App> for PanelData {
    fn event(
        &self,
        _: &mut App,
        _: &ZwlrGammaControlManagerV1,
        _: zwlr_gamma_control_manager_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<ZwlrGammaControlV1, App> for PanelData {
    fn event(
        &self,
        app: &mut App,
        _: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => {
                app.panel_log(format_args!("gamma size {size}"));
            }
            zwlr_gamma_control_v1::Event::Failed => app.panel_log(format_args!("gamma failed")),
            _ => {}
        }
    }
}

use smithay_client_toolkit::reexports::protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
};

impl smithay_client_toolkit::dispatch2::Dispatch2<ZwlrScreencopyManagerV1, App> for PanelData {
    fn event(
        &self,
        _: &mut App,
        _: &ZwlrScreencopyManagerV1,
        _: zwlr_screencopy_manager_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<ZwlrScreencopyFrameV1, App> for PanelData {
    fn event(
        &self,
        app: &mut App,
        frame: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer {
                format,
                width,
                height,
                stride,
            } => {
                let format = format.into_result().expect("a known format");
                let (buffer, _) = app
                    .pool
                    .create_buffer(width as i32, height as i32, stride as i32, format)
                    .expect("buffer");
                app.copy_size = (width as i32, height as i32);
                if frame.version() < 3 {
                    frame.copy(buffer.wl_buffer());
                }
                app.copy = Some(buffer);
            }
            zwlr_screencopy_frame_v1::Event::BufferDone => {
                if let Some(buffer) = &app.copy {
                    frame.copy(buffer.wl_buffer());
                }
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => {
                let (w, h) = app.copy_size;
                let Some(buffer) = app.copy.take() else {
                    return;
                };
                let canvas = buffer.canvas(&mut app.pool).expect("canvas");
                let at = ((h / 2 * w + w / 2) * 4) as usize;
                let [b, g, r, _] = [canvas[at], canvas[at + 1], canvas[at + 2], canvas[at + 3]];
                app.panel_log(format_args!("screencopy {w}x{h} {r:02x}{g:02x}{b:02x}"));
            }
            zwlr_screencopy_frame_v1::Event::Failed => {
                app.panel_log(format_args!("screencopy failed"))
            }
            _ => {}
        }
    }
}

use smithay_client_toolkit::reexports::protocols::wp::presentation_time::client::{
    wp_presentation::{self, WpPresentation},
    wp_presentation_feedback::{self, WpPresentationFeedback},
};

impl smithay_client_toolkit::dispatch2::Dispatch2<WpPresentation, App> for PanelData {
    fn event(
        &self,
        _: &mut App,
        _: &WpPresentation,
        _: wp_presentation::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

impl smithay_client_toolkit::dispatch2::Dispatch2<WpPresentationFeedback, App> for PanelData {
    fn event(
        &self,
        app: &mut App,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match event {
            wp_presentation_feedback::Event::Presented { refresh, .. } => {
                app.panel_log(format_args!("presented refresh={refresh}"))
            }
            wp_presentation_feedback::Event::Discarded => app.panel_log(format_args!("discarded")),
            _ => {}
        }
    }
}

use smithay_client_toolkit::reexports::protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::{self, ExtImageCaptureSourceV1},
        ext_output_image_capture_source_manager_v1::{self, ExtOutputImageCaptureSourceManagerV1},
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1},
        ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    },
};

macro_rules! quiet {
    ($object:ty, $event:ty) => {
        impl smithay_client_toolkit::dispatch2::Dispatch2<$object, App> for PanelData {
            fn event(
                &self,
                _: &mut App,
                _: &$object,
                _: $event,
                _: &Connection,
                _: &QueueHandle<App>,
            ) {
            }
        }
    };
}

quiet!(
    ExtOutputImageCaptureSourceManagerV1,
    ext_output_image_capture_source_manager_v1::Event
);
quiet!(ExtImageCaptureSourceV1, ext_image_capture_source_v1::Event);
quiet!(
    ExtImageCopyCaptureManagerV1,
    ext_image_copy_capture_manager_v1::Event
);

impl smithay_client_toolkit::dispatch2::Dispatch2<ExtImageCopyCaptureSessionV1, App> for PanelData {
    fn event(
        &self,
        app: &mut App,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        if let ext_image_copy_capture_session_v1::Event::Stopped = event {
            app.panel_log(format_args!("cast stopped"));
        }
    }
}
