use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

use agentwm_config::{Action, Config, ModKey, Mods};
use agentwm_layout::{Command, Placement, Rect, WindowId, Workspaces};
use anyhow::Context;
use smithay::{
    desktop::{PopupManager, Space, Window, WindowSurfaceType, space::SpaceElement},
    input::{
        Seat, SeatState,
        keyboard::{Keysym, xkb},
    },
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction, generic::Generic,
        },
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            Display, DisplayHandle, Resource,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Size},
    wayland::{
        compositor::{CompositorClientState, CompositorState, with_states},
        dmabuf::{DmabufGlobal, DmabufState},
        output::OutputManagerState,
        selection::{data_device::DataDeviceState, primary_selection::PrimarySelectionState},
        shell::{
            kde::decoration::KdeDecorationState,
            xdg::{
                SurfaceCachedState, ToplevelSurface, XdgShellState, XdgToplevelSurfaceData,
                decoration::XdgDecorationState,
            },
        },
        shm::ShmState,
        socket::ListeningSocketSource,
    },
};

use crate::{BackendKind, backend::Backend};

/// A binding with its key resolved to a keysym and "Mod" resolved to a real modifier.
pub struct ResolvedBind {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
    pub keysym: Keysym,
    pub action: Action,
}

pub struct State {
    pub frames: crate::frames::Frames,
    pub start_time: Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub loop_handle: LoopHandle<'static, State>,
    pub loop_signal: LoopSignal,

    pub space: Space<Window>,
    pub popups: PopupManager,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub _xdg_decoration_state: XdgDecorationState,
    pub kde_decoration_state: KdeDecorationState,
    pub shm_state: ShmState,
    pub dmabuf: Option<(DmabufState, DmabufGlobal)>,
    pub _output_manager_state: OutputManagerState,
    pub _fractional_scale_state: smithay::wayland::fractional_scale::FractionalScaleManagerState,
    pub _viewporter_state: smithay::wayland::viewporter::ViewporterState,
    pub _cursor_shape_state: smithay::wayland::cursor_shape::CursorShapeManagerState,
    pub seat_state: SeatState<State>,
    pub data_device_state: DataDeviceState,
    pub primary_selection_state: PrimarySelectionState,
    pub ext_data_control_state: smithay::wayland::selection::ext_data_control::DataControlState,
    pub wlr_data_control_state: smithay::wayland::selection::wlr_data_control::DataControlState,
    pub xdg_foreign_state: smithay::wayland::xdg_foreign::XdgForeignState,
    pub lock_manager: smithay::wayland::session_lock::SessionLockManagerState,
    pub lock: crate::lock::Lock,
    pub idle_notifier: smithay::wayland::idle_notify::IdleNotifierState<State>,
    pub screencopy: crate::screencopy::Screencopy,
    pub output_management: crate::output_management::OutputManagement,
    pub gamma: crate::gamma::Gamma,
    pub wlr_screencopy: crate::wlr_screencopy::WlrScreencopy,
    /// Screen settings programs applied, kept over the config's until it is reloaded.
    pub output_overrides: std::collections::HashMap<String, agentwm_config::Output>,
    pub panel: crate::panel::Panel,
    pub seat: Seat<State>,
    /// Agents with their own screen, seat and socket; see [`crate::agents`].
    pub agents: Vec<crate::agents::Agent>,
    /// The user pressed the stop key: agents may do nothing until they press it again.
    pub agents_stopped: bool,
    /// The agent screen shown on the user's focused screen, and whether the user took it over.
    pub preview: Option<crate::preview::Preview>,
    /// Keys pressed during a takeover, which went to the agent's seat; their releases go there
    /// too.
    pub agent_keys: HashSet<u32>,
    /// Set by the key filter for a key that goes to the taken-over agent's seat.
    pub key_to_agent: bool,

    pub backend_kind: BackendKind,
    pub backend: Backend,

    pub config: Config,
    pub config_path: Option<PathBuf>,
    pub binds: Vec<ResolvedBind>,
    /// Keys whose press triggered a binding; their release is not sent to clients.
    pub suppressed_keys: HashSet<u32>,
    /// Mouse buttons the user holds down in a window.
    pub user_buttons: HashSet<u32>,
    /// US layout, to match bindings by key position when the active layout gives a
    /// non-Latin symbol (e.g. `ğ` where US has `[`).
    pub us_keymap: Option<xkb::Keymap>,
    pub chord_layout: Option<smithay::input::keyboard::Layout>,

    pub workspaces: Workspaces,
    /// Last place each window had on screen, kept for windows on hidden workspaces.
    pub last_rects: HashMap<WindowId, Rect>,
    /// Windows not yet placed in a workspace; see [`State::place_window`].
    pub unplaced: HashSet<WindowId>,
    /// Windows that have not shown a buffer yet.
    pub unmapped: HashSet<WindowId>,
    /// When each window last committed, to tell when it has settled.
    pub last_commit: HashMap<WindowId, Instant>,
    /// Floating windows waiting for their first buffer to learn the size they picked.
    pub awaiting_size: HashSet<WindowId>,
    pub drag: Option<crate::input::Drag>,
    /// Where the floating window being dragged would snap if dropped now: screen and rect.
    pub snap_preview: Option<(String, Rect)>,
    pub anims: HashMap<WindowId, crate::anim::WindowAnim>,
    pub workspace_switch: Option<crate::anim::WorkspaceSwitch>,
    pub closing: Vec<crate::anim::Closing>,
    /// The last picture of each window on screen, for the closing animation.
    pub snapshots: HashMap<WindowId, crate::snapshot::Snapshot>,
    pub notice: Option<crate::notice::Notice>,
    pub asking: crate::ask::Asking,
    /// The accessibility bus agentwm runs in the user's session, if it had none.
    pub user_a11y: crate::user_a11y::UserA11y,
    /// The user's windows agents touched lately, framed in the agent colour.
    pub touched: HashMap<WindowId, crate::touch::Touched>,
    pub fonts: crate::notice::Fonts,
    /// Modification time and length of the config file when last read, to notice edits.
    pub config_stamp: Vec<Option<(std::time::SystemTime, u64)>>,
    /// When the animation clock last restarted, and its reading then.
    pub anim_epoch: (Instant, std::time::Duration),
    /// A clock that moves one refresh per frame drawn instead of with the wall clock
    /// (`AGENTWM_HEADLESS_STEPPED`, headless only), for frame-by-frame pictures of motions.
    pub stepped_clock: Option<std::time::Duration>,
    pub windows: HashMap<WindowId, Window>,
    pub placements: Vec<Placement>,
    /// Windows asked to be fullscreen; see the fullscreen module.
    pub fullscreen: HashSet<WindowId>,
    /// Screens a fullscreen window covers now.
    pub fullscreen_screens: HashSet<String>,
    /// The screens are off until the user does something; see the monitors module.
    pub monitors_off: bool,
    /// agentwm is the login session (`--session`).
    pub session: bool,
    /// The pointer is not drawn: hidden while typing or after it stood still.
    pub pointer_hidden: bool,
    /// When the user's windows were last used, for the recent windows switcher.
    pub focus_stamps: crate::switcher::FocusStamps,
    /// The recent windows switcher while it is open.
    pub switcher: Option<crate::switcher::SwitcherUi>,
    /// How the switcher's glass moves; it keeps drawing while the switcher goes.
    pub switcher_look: crate::switcher::Look,
    /// The Dynamic Island: notices, questions and the share dot, with their motion.
    pub island: crate::island::Island,
    /// Buttons of the user's pointer the island took when pressed: their release is its too.
    pub island_buttons: HashSet<u32>,
    /// The key or button press being handled only woke the monitors on a question or step.
    pub input_spent: bool,
    /// The buttons of such presses, and whether each came over IPC, until let go.
    pub spent_buttons: HashSet<(u32, bool)>,
    /// The compositor's own interface drawn with agentwm-ui.
    pub own_ui: crate::own_ui::OwnUi,
    /// What a key pressed while it is open asked of it, done once the key is handled.
    pub pending_switcher: Option<crate::switcher::SwitcherOp>,
    /// Connections that get a line for every change on the desktop.
    pub events: crate::events::Events,
    /// Glass islands on each screen.
    #[cfg_attr(not(feature = "glass"), allow(dead_code))]
    pub glass: crate::glass::Islands,
    /// Notifications programs sent the user, for agents allowed to read them.
    pub notifications: crate::notifications::Notifications,
    /// The input being handled was sent over IPC rather than by a device.
    pub synthetic_input: bool,
    pub pointer_idle: Option<smithay::reexports::calloop::RegistrationToken>,
    pub wallpapers: crate::wallpaper::Wallpapers,
    pub icons: crate::icons::Icons,
    next_window_id: u64,
    pub needs_relayout: bool,
    /// Something from outside (a program, input, a request) may have changed the screens.
    pub redraw_requested: bool,
    /// Wakes the loop when a notice or an agent's window frame goes away.
    expiry_timer: Option<smithay::reexports::calloop::RegistrationToken>,
    /// The pointer image clients asked for; only drawn when agentwm draws the cursor itself.
    pub cursor_status: smithay::input::pointer::CursorImageStatus,
    /// A TTY switch asked for by the key being handled.
    pub pending_vt: Option<i32>,
    pub gesture: crate::gestures::Gesture,
    pub satellite: Option<crate::xwayland::Satellite>,
    /// The xwayland-satellite to run, once it is known to work.
    pub xwayland_path: Option<PathBuf>,
    pub layer_shell_state: smithay::wayland::shell::wlr_layer::WlrLayerShellState,
    /// A layer surface (a panel, a launcher) that has the keyboard instead of the windows.
    pub layer_focus: Option<WlSurface>,
    pub xdg_activation_state: smithay::wayland::xdg_activation::XdgActivationState,

    pub ipc_path: PathBuf,
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
    /// The agent whose socket the client connected through.
    pub agent: Option<Arc<str>>,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

impl State {
    pub fn new(
        event_loop: &mut EventLoop<'static, State>,
        display: Display<State>,
        config: Config,
        config_path: Option<PathBuf>,
        backend_kind: BackendKind,
    ) -> anyhow::Result<Self> {
        let dh = display.handle();

        let compositor_state = CompositorState::new_v6::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let kde_decoration_state = KdeDecorationState::new::<Self>(
            &dh,
            smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode::Server,
        );
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let _fractional_scale_state =
            smithay::wayland::fractional_scale::FractionalScaleManagerState::new::<Self>(&dh);
        let _viewporter_state = smithay::wayland::viewporter::ViewporterState::new::<Self>(&dh);
        let layer_shell_state =
            smithay::wayland::shell::wlr_layer::WlrLayerShellState::new::<Self>(&dh);
        let xdg_activation_state =
            smithay::wayland::xdg_activation::XdgActivationState::new::<Self>(&dh);
        let _cursor_shape_state =
            smithay::wayland::cursor_shape::CursorShapeManagerState::new::<Self>(&dh);
        let primary_selection_state = PrimarySelectionState::new::<Self>(&dh);
        smithay::wayland::pointer_constraints::PointerConstraintsState::new::<Self>(&dh);
        smithay::wayland::relative_pointer::RelativePointerManagerState::new::<Self>(&dh);
        // Clipboard managers; agents' programs have clipboards of their own and never see these.
        let ext_data_control_state =
            smithay::wayland::selection::ext_data_control::DataControlState::new::<Self, _>(
                &dh,
                Some(&primary_selection_state),
                crate::agents::for_user,
            );
        let wlr_data_control_state =
            smithay::wayland::selection::wlr_data_control::DataControlState::new::<Self, _>(
                &dh,
                Some(&primary_selection_state),
                crate::agents::for_user,
            );
        let xdg_foreign_state = smithay::wayland::xdg_foreign::XdgForeignState::new::<Self>(&dh);
        smithay::wayland::single_pixel_buffer::SinglePixelBufferState::new::<Self>(&dh);
        smithay::wayland::presentation::PresentationState::new::<Self>(
            &dh,
            <smithay::utils::Monotonic as smithay::utils::ClockSource>::ID as u32,
        );
        // Only the user's programs may lock the user's session.
        let lock_manager = smithay::wayland::session_lock::SessionLockManagerState::new::<Self, _>(
            &dh,
            crate::agents::for_user,
        );
        let screencopy = crate::screencopy::Screencopy::new(&dh);
        crate::panel::create_globals(&dh);
        crate::output_management::create_global(&dh);
        crate::gamma::create_global(&dh);
        #[cfg(feature = "glass")]
        crate::glass::surface::create_global(&dh);
        crate::wlr_screencopy::create_global(&dh);
        let idle_notifier =
            smithay::wayland::idle_notify::IdleNotifierState::new(&dh, event_loop.handle());
        smithay::wayland::idle_inhibit::IdleInhibitManagerState::new::<Self>(&dh);

        let mut seat_state = SeatState::new();
        let mut seat: Seat<Self> =
            seat_state.new_wl_seat_with_filter(&dh, "seat0", crate::agents::for_user);
        let kb = &config.keyboard;
        let xkb = crate::xkb::Xkb::for_config(kb);
        seat.add_keyboard(xkb.as_config(), kb.repeat_delay, kb.repeat_rate)
            .map_err(|e| anyhow::anyhow!("keyboard setup failed: {e:?}"))?;
        seat.add_pointer();

        let socket = ListeningSocketSource::new_auto().context("creating the Wayland socket")?;
        let socket_name = socket.socket_name().to_os_string();
        let loop_handle = event_loop.handle();
        loop_handle
            .insert_source(socket, |stream, _, state| {
                if let Err(e) = state
                    .display_handle
                    .insert_client(stream, Arc::new(ClientState::default()))
                {
                    tracing::warn!("cannot add client: {e}");
                }
            })
            .map_err(|e| anyhow::anyhow!("socket source: {e}"))?;
        loop_handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, state| {
                    // SAFETY: the display is never dropped while the event loop runs.
                    unsafe {
                        display.get_mut().dispatch_clients(state).unwrap();
                    }
                    state.redraw_requested = true;
                    Ok(PostAction::Continue)
                },
            )
            .map_err(|e| anyhow::anyhow!("display source: {e}"))?;

        let ipc_path = crate::ipc::init(&loop_handle, &socket_name)?;

        let mut workspaces = Workspaces::new(
            config.default_layout,
            config.workspaces.layouts.clone(),
            config.layout.clone(),
        );
        workspaces.set_enabled_layouts(config.enabled_layouts.clone());
        workspaces.set_agent_layout(config.agents.layout);
        let asking = crate::ask::Asking::new(
            crate::ask::permissions_file(config_path.as_deref()),
            backend_kind,
        );
        crate::glass::set_tint(&config.theme.glass);
        crate::glass::set_appearance(config.theme.appearance);
        let mut state = Self {
            start_time: Instant::now(),
            socket_name,
            display_handle: dh,
            loop_handle,
            loop_signal: event_loop.get_signal(),
            space: Space::default(),
            popups: PopupManager::default(),
            compositor_state,
            xdg_shell_state,
            _xdg_decoration_state: xdg_decoration_state,
            kde_decoration_state,
            shm_state,
            dmabuf: None,
            _output_manager_state: output_manager_state,
            _fractional_scale_state,
            _viewporter_state,
            _cursor_shape_state,
            seat_state,
            data_device_state,
            primary_selection_state,
            ext_data_control_state,
            wlr_data_control_state,
            xdg_foreign_state,
            lock_manager,
            lock: Default::default(),
            idle_notifier,
            screencopy,
            panel: Default::default(),
            output_management: Default::default(),
            gamma: Default::default(),
            wlr_screencopy: Default::default(),
            output_overrides: Default::default(),
            seat,
            agents: Vec::new(),
            agents_stopped: false,
            preview: None,
            agent_keys: HashSet::new(),
            key_to_agent: false,
            backend_kind,
            backend: Backend::None,
            config,
            config_path,
            binds: Vec::new(),
            suppressed_keys: HashSet::new(),
            user_buttons: HashSet::new(),
            us_keymap: crate::input::us_keymap(),
            chord_layout: None,
            workspaces,
            last_rects: HashMap::new(),
            unplaced: HashSet::new(),
            unmapped: HashSet::new(),
            last_commit: HashMap::new(),
            awaiting_size: HashSet::new(),
            drag: None,
            snap_preview: None,
            anims: HashMap::new(),
            workspace_switch: None,
            closing: Vec::new(),
            snapshots: HashMap::new(),
            notice: None,
            asking,
            user_a11y: Default::default(),
            touched: HashMap::new(),
            fonts: crate::notice::Fonts::default(),
            config_stamp: Vec::new(),
            anim_epoch: (Instant::now(), std::time::Duration::ZERO),
            stepped_clock: None,
            frames: Default::default(),
            windows: HashMap::new(),
            placements: Vec::new(),
            fullscreen: HashSet::new(),
            fullscreen_screens: HashSet::new(),
            monitors_off: false,
            session: false,
            pointer_hidden: false,
            focus_stamps: Default::default(),
            switcher: None,
            switcher_look: Default::default(),
            island: Default::default(),
            island_buttons: HashSet::new(),
            input_spent: false,
            spent_buttons: HashSet::new(),
            own_ui: Default::default(),
            pending_switcher: None,
            events: Default::default(),
            glass: Default::default(),
            notifications: Default::default(),
            synthetic_input: false,
            pointer_idle: None,
            wallpapers: Default::default(),
            icons: Default::default(),
            next_window_id: 1,
            needs_relayout: false,
            redraw_requested: true,
            expiry_timer: None,
            cursor_status: smithay::input::pointer::CursorImageStatus::default_named(),
            pending_vt: None,
            gesture: crate::gestures::Gesture::None,
            satellite: None,
            xwayland_path: None,
            layer_shell_state,
            layer_focus: None,
            xdg_activation_state,
            ipc_path,
        };
        state.binds = state.resolve_binds();
        Ok(state)
    }

    pub fn mod_key(&self) -> ModKey {
        match self.config.mod_key {
            ModKey::Auto if self.backend_kind == BackendKind::Winit => ModKey::Alt,
            ModKey::Auto => ModKey::Super,
            m => m,
        }
    }

    fn resolve_binds(&self) -> Vec<ResolvedBind> {
        let mod_key = self.mod_key();
        self.config
            .binds
            .iter()
            .filter_map(|b| {
                let keysym = xkb::keysym_from_name(&b.key, xkb::KEYSYM_CASE_INSENSITIVE);
                if keysym.raw() == xkb::keysyms::KEY_NoSymbol {
                    tracing::warn!("unknown key {:?} in binding", b.key);
                    return None;
                }
                let Mods {
                    mut ctrl,
                    mut alt,
                    shift,
                    super_,
                    mod_,
                } = b.mods;
                let mut logo = super_;
                if mod_ {
                    match mod_key {
                        ModKey::Alt => alt = true,
                        ModKey::Ctrl => ctrl = true,
                        _ => logo = true,
                    }
                }
                Some(ResolvedBind {
                    ctrl,
                    alt,
                    shift,
                    logo,
                    keysym,
                    action: b.action.clone(),
                })
            })
            .collect()
    }

    /// When the config file and every file it includes last changed, and their sizes.
    pub fn config_file_stamp(&self) -> Vec<Option<(std::time::SystemTime, u64)>> {
        let Some(path) = &self.config_path else {
            return Vec::new();
        };
        agentwm_config::config_files(path)
            .iter()
            .map(|file| {
                let meta = std::fs::metadata(file).ok()?;
                Some((meta.modified().ok()?, meta.len()))
            })
            .collect()
    }

    /// Reloads the config when its file changed since it was last read. Called on a timer:
    /// editors often replace the file instead of writing into it, which file watches miss.
    pub fn check_config_file(&mut self) {
        let stamp = self.config_file_stamp();
        if stamp != self.config_stamp {
            self.config_stamp = stamp;
            self.reload_config();
        }
    }

    /// What notices are timed by: the real time, or the stepped clock when there is one, so a
    /// notice stays for as many refreshes however slowly they are drawn.
    pub fn notice_clock(&self) -> std::time::Duration {
        self.stepped_clock
            .unwrap_or_else(|| self.start_time.elapsed())
    }

    pub fn show_notice(&mut self, kind: crate::notice::NoticeKind, text: impl Into<String>) {
        self.redraw_requested = true;
        self.notice = Some(crate::notice::Notice::new(kind, text, self.notice_clock()));
    }

    /// Reads the config file again and applies it. A broken file leaves the current settings
    /// in place and shows the error on screen until it is fixed.
    pub fn reload_config(&mut self) {
        self.redraw_requested = true;
        use crate::notice::NoticeKind;
        let Some(path) = self.config_path.clone() else {
            return;
        };
        self.config_stamp = self.config_file_stamp();
        let config = match Config::load(&path) {
            Ok(config) => config,
            Err(e) => {
                tracing::warn!("config not reloaded: {e}");
                self.show_notice(
                    NoticeKind::Error,
                    format!("Ayar hatası, eski ayarlar korundu:\n{e}"),
                );
                return;
            }
        };
        self.restart_anim_clock();
        self.workspaces.set_settings(config.layout.clone());
        self.workspaces
            .set_defaults(config.default_layout, config.workspaces.layouts.clone());
        self.workspaces
            .set_enabled_layouts(config.enabled_layouts.clone());
        self.workspaces.set_agent_layout(config.agents.layout);
        let look_changed = config.theme != self.config.theme || config.cursor != self.config.cursor;
        if config.keyboard != self.config.keyboard {
            self.apply_keyboard(&config.keyboard);
        }
        for w in &config.theme.warnings {
            tracing::warn!("config: {w}");
        }
        crate::glass::set_tint(&config.theme.glass);
        crate::glass::set_appearance(config.theme.appearance);
        self.config = config;
        if look_changed {
            self.tell_theme();
        }
        self.glass_state_changed();
        self.apply_input_settings();
        if !self.config.glass.enabled {
            self.glass_off();
        }
        self.output_overrides.clear();
        self.reconfigure_outputs();
        self.apply_output_modes();
        self.binds = self.resolve_binds();
        if look_changed {
            self.apply_desktop_settings();
            self.apply_cursor_settings();
        }
        self.needs_relayout = true;
        tracing::info!("config reloaded");
        self.show_notice(NoticeKind::Info, "Ayarlar yeniden yüklendi");
    }

    fn apply_keyboard(&mut self, kb: &agentwm_config::Keyboard) {
        let xkb = crate::xkb::Xkb::for_config(kb);
        let seats: Vec<Seat<State>> = std::iter::once(self.seat.clone())
            .chain(self.agents.iter().map(|a| a.seat.clone()))
            .collect();
        for seat in seats {
            let keyboard = seat.get_keyboard().expect("seats have a keyboard");
            if let Err(e) = keyboard.set_xkb_config(self, xkb.as_config()) {
                tracing::warn!("keyboard settings not applied: {e:?}");
                self.show_notice(
                    crate::notice::NoticeKind::Error,
                    format!("Klavye ayarları uygulanamadı: {e:?}"),
                );
                return;
            }
            keyboard.change_repeat_info(kb.repeat_rate, kb.repeat_delay);
        }
    }

    /// Registers a new window. It is placed on its first commit, once the client has sent its
    /// app id, title and size limits, so window rules can see them.
    pub fn add_window(&mut self, window: Window) {
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;
        window.user_data().insert_if_missing(|| id);
        self.windows.insert(id, window);
        self.unplaced.insert(id);
        self.unmapped.insert(id);
    }

    /// GTK 4 says a window has a fixed size only once it shows, after it was placed; such a
    /// window floats then, as it would have from the start, unless a rule says otherwise.
    pub fn first_shown(&mut self, id: WindowId) {
        let Some(toplevel) = self.windows.get(&id).and_then(|w| w.toplevel()).cloned() else {
            return;
        };
        let (min, max) = with_states(toplevel.wl_surface(), |states| {
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let c = cached.current();
            (c.min_size, c.max_size)
        });
        if min.w <= 0 || min.h <= 0 || min != max {
            return;
        }
        let (app_id, title) = toplevel_names(&toplevel);
        let rule = agentwm_config::settings_for(
            &self.config.rules,
            app_id.as_deref().unwrap_or(""),
            title.as_deref().unwrap_or(""),
        );
        if rule.floating.is_none() && self.workspaces.float_tiled(id, min.w as f64, min.h as f64) {
            self.needs_relayout = true;
        }
    }

    pub fn place_window(&mut self, id: WindowId) {
        if !self.unplaced.remove(&id) {
            return;
        }
        let Some(toplevel) = self.windows.get(&id).and_then(|w| w.toplevel()).cloned() else {
            return;
        };
        let (app_id, title) = toplevel_names(&toplevel);
        let (min, max) = with_states(toplevel.wl_surface(), |states| {
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let c = cached.current();
            (c.min_size, c.max_size)
        });
        let fixed = min.w > 0 && min.h > 0 && min == max;
        let dialog = toplevel.parent().is_some();
        let rule = agentwm_config::settings_for(
            &self.config.rules,
            app_id.as_deref().unwrap_or(""),
            title.as_deref().unwrap_or(""),
        );
        let floating = rule.floating.unwrap_or(fixed || dialog).then(|| {
            let (w, h) = if fixed {
                (min.w as f64, min.h as f64)
            } else {
                (0.0, 0.0)
            };
            (
                rule.width.map_or(w, f64::from),
                rule.height.map_or(h, f64::from),
            )
        });
        let index = rule.workspace.map(|n| n - 1);
        let agent_screen = self.window_agent(id).map(|a| a.output.name());
        tracing::debug!(
            ?app_id,
            ?title,
            ?rule,
            ?floating,
            ?agent_screen,
            "placing window"
        );
        match agent_screen {
            Some(screen) => {
                self.workspaces.add_window_on(&screen, index, id, floating);
            }
            None => self.workspaces.add_window_to(index, id, floating),
        }
        self.needs_relayout = true;
    }

    /// A floating window that let the client pick its size gets placed once it has one.
    pub fn floating_size_known(&mut self, id: WindowId) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let size = window.geometry().size;
        if size.w > 0
            && size.h > 0
            && self.awaiting_size.contains(&id)
            && self
                .workspaces
                .set_floating_size(id, size.w as f64, size.h as f64)
        {
            self.awaiting_size.remove(&id);
            self.needs_relayout = true;
        }
    }

    /// Passes on the smallest size the client accepts, so the layout makes room for it.
    pub fn min_size_known(&mut self, id: WindowId) {
        let Some(toplevel) = self.windows.get(&id).and_then(|w| w.toplevel()) else {
            return;
        };
        let min = with_states(toplevel.wl_surface(), |states| {
            states
                .cached_state
                .get::<SurfaceCachedState>()
                .current()
                .min_size
        });
        if self
            .workspaces
            .set_min_size(id, min.w.max(0) as f64, min.h.max(0) as f64)
        {
            self.needs_relayout = true;
        }
    }

    pub fn remove_window(&mut self, id: WindowId) {
        self.forget_focus(id);
        let snapshot = self
            .take_snapshot(id)
            .or_else(|| self.snapshots.remove(&id));
        self.snapshots.remove(&id);
        tracing::debug!(?id, snapshot = snapshot.is_some(), "window closed");
        self.start_close_animation(id, snapshot);
        if let Some(window) = self.windows.remove(&id) {
            self.space.unmap_elem(&window);
        }
        self.unplaced.remove(&id);
        self.unmapped.remove(&id);
        self.last_commit.remove(&id);
        self.awaiting_size.remove(&id);
        self.anims.remove(&id);
        self.fullscreen.remove(&id);
        self.workspaces.remove_window(id);
        self.last_rects.remove(&id);
        self.needs_relayout = true;
    }

    pub fn take_snapshot(&mut self, id: WindowId) -> Option<crate::snapshot::Snapshot> {
        let window = self.windows.get(&id)?;
        let surface = window.toplevel()?.wl_surface().clone();
        let geometry = window.geometry();
        if matches!(self.backend, Backend::Tty(_)) {
            return self.tty_snapshot(&surface, geometry);
        }
        match &mut self.backend {
            Backend::Headless(data) => crate::snapshot::take(&data.renderer, &surface, geometry),
            Backend::Winit(data) => {
                crate::snapshot::take(data.backend.renderer(), &surface, geometry)
            }
            Backend::Tty(_) => None,
            Backend::None => None,
        }
    }

    /// Keeps the picture each window on screen was just drawn with, so a window that closes,
    /// however it closes, can still be animated away.
    pub fn refresh_snapshots(&mut self) {
        let ids: Vec<WindowId> = self.space.elements().filter_map(State::window_id).collect();
        for id in ids {
            if let Some(snapshot) = self.take_snapshot(id) {
                self.snapshots.insert(id, snapshot);
            }
        }
    }

    pub fn window_id(window: &Window) -> Option<WindowId> {
        window.user_data().get::<WindowId>().copied()
    }

    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<(WindowId, &Window)> {
        self.windows
            .iter()
            .find(|(_, w)| w.toplevel().is_some_and(|t| t.wl_surface() == surface))
            .map(|(id, w)| (*id, w))
    }

    pub fn relayout(&mut self) {
        self.needs_relayout = false;
        self.arrange_layers();
        let areas = self.working_areas();
        if areas.is_empty() {
            return;
        }
        let areas: Vec<(&str, Rect)> = areas.iter().map(|(n, r)| (n.as_str(), *r)).collect();
        self.placements = self.workspaces.arrange(&areas);
        let fullscreen = self.place_fullscreen();
        let focused = self.workspaces.focused();
        self.note_focus(focused);
        let agent_focused = self.agent_focused_windows();
        let mut targets = Vec::new();
        for p in &self.placements {
            let Some(window) = self.windows.get(&p.id) else {
                continue;
            };
            self.last_rects.insert(p.id, p.rect);
            let (x0, y0) = (p.rect.x.round() as i32, p.rect.y.round() as i32);
            let x1 = p.rect.right().round() as i32;
            let y1 = p.rect.bottom().round() as i32;
            let floating = self.workspaces.is_floating(p.id);
            let client_sized = floating && p.rect.w <= 0.0;
            if client_sized {
                self.awaiting_size.insert(p.id);
            }
            let size = (!client_sized).then(|| Size::from(((x1 - x0).max(1), (y1 - y0).max(1))));
            let full = fullscreen.contains(&p.id);
            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|s| {
                    s.size = size;
                    if full {
                        s.states.set(xdg_toplevel::State::Fullscreen);
                    } else {
                        s.states.unset(xdg_toplevel::State::Fullscreen);
                    }
                    for edge in [
                        xdg_toplevel::State::TiledLeft,
                        xdg_toplevel::State::TiledRight,
                        xdg_toplevel::State::TiledTop,
                        xdg_toplevel::State::TiledBottom,
                    ] {
                        if floating || full {
                            s.states.unset(edge);
                        } else {
                            s.states.set(edge);
                        }
                    }
                });
                window.set_activated(Some(p.id) == focused || agent_focused.contains(&p.id));
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
            let shown = size.map(|s| (s.w, s.h)).or_else(|| {
                let g = window.geometry().size;
                (g.w > 0 && g.h > 0).then_some((g.w, g.h))
            });
            if let Some((w, h)) = shown {
                targets.push((p.id, [x0 as f64, y0 as f64, w as f64, h as f64], p.visible));
            }
            if p.visible {
                self.space.map_element(window.clone(), (x0, y0), false);
            } else {
                self.space.unmap_elem(window);
            }
        }

        for (id, target, visible) in targets {
            self.animate_to(id, target, visible);
        }

        if let Some(drag) = self.drag
            && let Some(loc) = drag.swap_location()
            && let Some(window) = self.windows.get(&drag.id)
            && self.placements.iter().any(|p| p.id == drag.id && p.visible)
        {
            self.space.map_element(window.clone(), loc, false);
        }

        let shown: HashSet<WindowId> = self
            .placements
            .iter()
            .filter(|p| p.visible)
            .map(|p| p.id)
            .collect();
        let stale: Vec<Window> = self
            .space
            .elements()
            .filter(|w| State::window_id(w).is_none_or(|id| !shown.contains(&id)))
            .cloned()
            .collect();
        for window in stale {
            self.space.unmap_elem(&window);
        }

        let window_surface = |id: WindowId| {
            self.windows
                .get(&id)
                .and_then(|w| w.toplevel())
                .map(|t| t.wl_surface().clone())
        };
        let target = if self.locked() {
            self.lock_focus()
        } else {
            self.layer_focus
                .clone()
                .or_else(|| focused.and_then(window_surface))
        };
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        if keyboard.current_focus() != target {
            keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
        }
        self.update_agent_focus();
        self.send_scales();
    }

    /// Wakes the loop to draw again when the notice or an agent's window frame goes away.
    pub fn schedule_expiry(&mut self) {
        use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
        let now = self.notice_clock();
        let notice = self.notice.as_ref().and_then(|n| n.expires_in(now));
        let touched = self
            .touched
            .values()
            .map(|t| crate::touch::FRAME_FOR.saturating_sub(t.at.elapsed()))
            .min();
        if let Some(t) = self.expiry_timer.take() {
            self.loop_handle.remove(t);
        }
        let Some(next) = notice.into_iter().chain(touched).min() else {
            return;
        };
        let wait = next + std::time::Duration::from_millis(5);
        self.expiry_timer = self
            .loop_handle
            .insert_source(Timer::from_duration(wait), |_, _, state| {
                state.expiry_timer = None;
                state.redraw_requested = true;
                TimeoutAction::Drop
            })
            .ok();
    }

    pub fn after_dispatch(&mut self) {
        // First, so a menu's grab has ended by the time relayout gives keyboard focus out.
        self.popups.cleanup();
        if self.needs_relayout {
            self.redraw_requested = true;
            self.relayout();
        }
        self.space.refresh();
        self.refresh_toplevels();
        self.refresh_panel();
        self.refresh_output_management();
        self.settle_if_moved();
        self.island_recheck();
        if std::mem::take(&mut self.redraw_requested) {
            self.tty_queue_redraw();
            if let crate::backend::Backend::Headless(data) = &mut self.backend {
                data.queued = true;
            }
        }
        self.tty_render_queued();
        if let Err(e) = self.display_handle.flush_clients() {
            tracing::warn!("flushing clients failed: {e}");
        }
    }

    /// The window under `pos` and where its surface is drawn. A tiled window larger than its
    /// place is cut to it, so the part cut away does not take the pointer from its neighbour.
    pub fn window_under(&self, pos: Point<f64, Logical>) -> Option<(&Window, Point<i32, Logical>)> {
        self.space.elements().rev().find_map(|window| {
            let location = self.space.element_location(window)?;
            if !self.space.element_bbox(window)?.to_f64().contains(pos) {
                return None;
            }
            let size = window.geometry().size;
            let own = Rectangle::new(location, size).to_f64();
            let cut = State::window_id(window)
                .filter(|id| !self.workspaces.is_floating(*id))
                .and_then(|id| self.placements.iter().find(|p| p.id == id && p.visible))
                .is_some_and(|p| {
                    let r = p.rect;
                    let place =
                        Rectangle::<f64, Logical>::new((r.x, r.y).into(), (r.w, r.h).into());
                    own.contains(pos) && !place.contains(pos)
                });
            if cut {
                return None;
            }
            let drawn = location - window.geometry().loc;
            window
                .is_in_input_region(&(pos - drawn.to_f64()))
                .then_some((window, drawn))
        })
    }

    /// The surface under `pos`: panels and other top layers first, then windows, then the
    /// desktop and other bottom layers.
    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        use smithay::wayland::shell::wlr_layer::Layer;
        if self.locked() {
            return self.lock_surface_under(pos);
        }
        let covered = self
            .space
            .output_under(pos)
            .next()
            .is_some_and(|o| self.fullscreen_screens.contains(&o.name()));
        let (above, below): (&[Layer], &[Layer]) = if covered {
            (
                &[Layer::Overlay],
                &[Layer::Top, Layer::Bottom, Layer::Background],
            )
        } else {
            (
                &[Layer::Overlay, Layer::Top],
                &[Layer::Bottom, Layer::Background],
            )
        };
        self.layer_surface_under(pos, above)
            .or_else(|| {
                self.window_under(pos).and_then(|(window, location)| {
                    window
                        .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
                        .map(|(s, p)| (s, (p + location).to_f64()))
                })
            })
            .or_else(|| self.layer_surface_under(pos, below))
    }

    pub fn run_action(&mut self, action: Action) {
        match action {
            Action::Spawn(argv) => self.spawn(&argv),
            Action::CloseWindow => {
                if let Some(t) = self
                    .workspaces
                    .focused()
                    .and_then(|id| self.windows.get(&id))
                    .and_then(|w| w.toplevel())
                {
                    t.send_close();
                }
            }
            Action::Quit => self.loop_signal.stop(),
            Action::StopAgents => self.set_agents_stopped(!self.agents_stopped),
            Action::ToggleAgentPreview => self.cycle_preview(),
            Action::TakeOverAgent => self.toggle_takeover(true),
            Action::OpenAgentReplay => self.open_agent_replay(),
            Action::NextWindow(same_app) => {
                self.switcher_op(crate::switcher::SwitcherOp::Advance {
                    forward: true,
                    same_app,
                })
            }
            Action::PreviousWindow(same_app) => {
                self.switcher_op(crate::switcher::SwitcherOp::Advance {
                    forward: false,
                    same_app,
                })
            }
            Action::StopCasts => {
                let count = self.stop_casts();
                self.show_notice(
                    crate::notice::NoticeKind::Info,
                    format!("Ekran paylaşımı durduruldu ({count})."),
                );
            }
            Action::RevokePermissions => {
                let count = self.revoke_grants(None, None);
                self.show_notice(
                    crate::notice::NoticeKind::Info,
                    format!("Ajanların bütün izinleri geri alındı ({count})."),
                );
            }
            Action::PowerOffMonitors => self.power_off_monitors(),
            Action::ToggleFullscreen => {
                if let Some(id) = self.workspaces.focused() {
                    self.toggle_fullscreen(id);
                }
            }
            Action::ReloadConfig => self.reload_config(),
            Action::FocusOutput(dir) => {
                if let Some(name) = self.output_towards(dir)
                    && self.workspaces.focus_screen(&name)
                {
                    self.needs_relayout = true;
                }
            }
            Action::MoveToOutput(dir) => {
                if let Some(name) = self.output_towards(dir)
                    && self.workspaces.move_focused_to_screen(&name)
                {
                    self.needs_relayout = true;
                }
            }
            Action::MoveWorkspaceToOutput(dir) => {
                if let Some(name) = self.output_towards(dir)
                    && self.workspaces.move_workspace_to_screen(&name)
                {
                    self.needs_relayout = true;
                }
            }
            Action::Layout(cmd) => {
                let (from, before) = (self.workspaces.active_id(), self.workspaces.active());
                // Peek first: the workspace left behind may go away, and with it the direction.
                let changed = match cmd {
                    Command::FocusWorkspace(t) => self.workspaces.peek_to(t),
                    cmd => self.workspaces.apply(cmd),
                };
                if changed {
                    self.needs_relayout = true;
                    if self.workspaces.active_id() != from {
                        let dir = if self.workspaces.active() > before {
                            1.0
                        } else {
                            -1.0
                        };
                        self.start_workspace_switch(from, dir);
                    }
                    self.workspaces.clean_up();
                }
            }
        }
    }

    /// Windows of the shown workspaces in layout order, then those of the other workspaces.
    pub fn window_info(&self) -> Vec<agentwm_ipc::WindowInfo> {
        let mut focused = self.agent_focused_windows();
        focused.extend(self.workspaces.focused());
        let mut out: Vec<_> =
            self.placements
                .iter()
                .filter_map(|p| {
                    let window = self.windows.get(&p.id)?;
                    let loc = self.space.element_location(window).unwrap_or_else(|| {
                        (p.rect.x.round() as i32, p.rect.y.round() as i32).into()
                    });
                    Some(self.describe(p.id, window, loc, focused.contains(&p.id), p.visible))
                })
                .collect();
        for ws in self.workspaces.summary().into_iter().filter(|w| !w.active) {
            for id in ws.windows {
                let Some(window) = self.windows.get(&id) else {
                    continue;
                };
                let loc = self
                    .last_rects
                    .get(&id)
                    .map(|r| (r.x.round() as i32, r.y.round() as i32).into())
                    .unwrap_or_default();
                out.push(self.describe(id, window, loc, false, false));
            }
        }
        out
    }

    fn describe(
        &self,
        id: WindowId,
        window: &Window,
        loc: Point<i32, Logical>,
        focused: bool,
        visible: bool,
    ) -> agentwm_ipc::WindowInfo {
        let (app_id, title) = window.toplevel().map(toplevel_names).unwrap_or_default();
        let (output, workspace) = self
            .workspaces
            .workspace_of(id)
            .and_then(|w| self.workspaces.position_of(w))
            .map(|(s, i)| (s.to_string(), i + 1))
            .unwrap_or_default();
        let size = window.geometry().size;
        let pid = window
            .toplevel()
            .and_then(|t| t.wl_surface().client())
            .and_then(|c| c.get_credentials(&self.display_handle).ok())
            .map(|c| c.pid)
            .filter(|pid| !self.is_satellite(*pid));
        let agent = self
            .agents
            .iter()
            .find(|a| a.output.name() == output)
            .map(|a| a.name.to_string());
        agentwm_ipc::WindowInfo {
            id: id.0,
            app_id,
            title,
            x: loc.x,
            y: loc.y,
            width: size.w,
            height: size.h,
            focused,
            visible,
            workspace,
            output,
            pid,
            floating: self.workspaces.is_floating(id),
            agent,
            idle_ms: self
                .last_commit
                .get(&id)
                .map_or(0, |t| t.elapsed().as_millis() as u64),
        }
    }

    pub fn workspace_info(&self) -> Vec<agentwm_ipc::WorkspaceInfo> {
        self.workspaces
            .summary()
            .into_iter()
            .map(|w| agentwm_ipc::WorkspaceInfo {
                id: w.id.0,
                output: w.screen,
                number: w.index + 1,
                layout: w.kind.to_string(),
                windows: w.windows.iter().map(|w| w.0).collect(),
                focused_window: w.focused.map(|w| w.0),
                active: w.active,
            })
            .collect()
    }
}

pub fn toplevel_names(toplevel: &ToplevelSurface) -> (Option<String>, Option<String>) {
    with_states(toplevel.wl_surface(), |states| {
        let data = states
            .data_map
            .get::<XdgToplevelSurfaceData>()?
            .lock()
            .ok()?;
        Some((data.app_id.clone(), data.title.clone()))
    })
    .unwrap_or_default()
}
