//! Agents. Each agent named in the config gets, when agentwm starts, its own screen (an output
//! that is never shown on the user's monitors), its own seat (pointer and keyboard focus) and
//! its own Wayland socket. Programs that connect through that socket see only the agent's
//! screen and seat, their windows open on the agent's screen, and the user's programs never
//! see either. The agent's programs also get their own D-Bus session, so a program the user
//! already runs (Kate, Dolphin) starts again for the agent instead of opening a window in the
//! user's copy, and their own X11 display.
//!
//! Agent input goes straight to the programs on the agent's screen. It never runs key bindings,
//! never moves windows between screens and never changes the user's focus, so it cannot reach
//! anything that grants rights.

use std::{
    ffi::OsString,
    io::{BufRead, BufReader},
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::Arc,
};

use agentwm_ipc::{AgentInfo, SeatEvent};
use agentwm_layout::WindowId;
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, InputTime, KeyState},
    input::{
        Seat,
        keyboard::{FilterResult, Keycode},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::{Client, Resource},
    },
    utils::SERIAL_COUNTER,
    wayland::socket::ListeningSocketSource,
};

use crate::state::{ClientState, State};

/// How far one wheel notch scrolls, as libinput reports it.
const NOTCH: f64 = 15.0;
/// Agent screens sit far to the right of anything a monitor shows, a fixed distance apart.
const ORIGIN_X: i32 = 1 << 20;
const SPACING: i32 = 1 << 14;
/// How often windows on agent screens may draw a new frame.
const FRAME: std::time::Duration = std::time::Duration::from_millis(33);

pub struct Agent {
    pub name: Arc<str>,
    pub output: Output,
    pub seat: Seat<State>,
    pub socket_name: OsString,
    pub bus: Option<Bus>,
    pub satellite: Option<crate::xwayland::Satellite>,
    pub log: agentwm_agent::ActionLog,
    /// Its actions with pictures of its screen, for the user to watch later.
    pub replay: Option<agentwm_agent::replay::Replay>,
    /// Mouse buttons the agent holds down, let go when the user stops agents.
    pub held_buttons: Vec<u32>,
    /// Processes whose descendants act as this agent on the IPC socket: the programs it
    /// started, its D-Bus daemon and the MCP client it runs under.
    pub owned: Vec<crate::caller::Proc>,
}

/// A D-Bus session daemon of an agent's own; it is stopped with agentwm. Its services start
/// on the agent's screen, and it starts the AT-SPI bus launcher when a program first asks
/// for the accessibility bus.
pub struct Bus {
    pub address: String,
    child: Child,
    services: Option<std::path::PathBuf>,
}

impl Bus {
    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(dir) = &self.services {
            let _ = std::fs::remove_dir_all(dir);
            if let Some(base) = dir.to_str().and_then(|d| d.strip_suffix("-bus")) {
                let _ = std::fs::remove_file(format!("{base}.bus"));
            }
        }
    }
}

/// The agent whose socket a client connected through.
pub fn client_agent(client: &Client) -> Option<&str> {
    client.get_data::<ClientState>()?.agent.as_deref()
}

/// Global filter for what only the user's programs see: their screens and seat.
pub fn for_user(client: &Client) -> bool {
    client_agent(client).is_none()
}

fn for_agent(name: Arc<str>) -> impl Fn(&Client) -> bool + Send + Sync + 'static {
    move |client| client_agent(client) == Some(&*name)
}

/// at-spi-bus-launcher: $AGENTWM_AT_SPI_BUS_LAUNCHER, then the one the Nix package was built
/// with, then next to the programs on PATH, then the usual places.
pub(crate) fn a11y_launcher() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    if let Some(path) = std::env::var_os("AGENTWM_AT_SPI_BUS_LAUNCHER") {
        return Some(PathBuf::from(path)).filter(|p| p.is_file());
    }
    let built = option_env!("AGENTWM_AT_SPI_BUS_LAUNCHER").map(PathBuf::from);
    let path_dirs = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    built
        .into_iter()
        .chain(path_dirs.into_iter().flat_map(|d| {
            [
                d.join("at-spi-bus-launcher"),
                d.join("../libexec/at-spi-bus-launcher"),
            ]
        }))
        .chain(
            [
                "/run/current-system/sw/libexec/at-spi-bus-launcher",
                "/usr/libexec/at-spi-bus-launcher",
                "/usr/lib/at-spi2-core/at-spi-bus-launcher",
                "/usr/lib/at-spi-bus-launcher",
            ]
            .map(PathBuf::from),
        )
        .find(|p| p.is_file())
}
/// D-Bus names an agent's session must never start: password stores and desktop portals.
/// They would run with the user's real home and could read the user's keyrings, or write
/// the keyring files under the user's own store (several wallet daemons on one file lose
/// each other's entries).
fn activatable(name: &str) -> bool {
    !(name == "org.freedesktop.secrets"
        || name.starts_with("org.freedesktop.impl.portal.")
        || name.starts_with("org.freedesktop.portal.")
        || name.starts_with("org.kde.kwalletd")
        || name.starts_with("org.kde.secret")
        || name == "org.kde.kwalletmanager"
        || name.starts_with("org.gnome.keyring")
        || name == "org.gnome.seahorse"
        || name.starts_with("org.keepassxc"))
}

fn service_name(file: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    text.lines()
        .find_map(|l| l.trim().strip_prefix("Name="))
        .map(|n| n.trim().to_string())
}

/// A directory with the bus config of an agent's D-Bus session and the services it may
/// start: the system's ones less those `activatable` refuses, and one that starts the AT-SPI
/// bus launcher when a program first asks for the accessibility bus.
fn bus_dir(agent: &str, data_dirs: &std::ffi::OsStr) -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = runtime.join(format!("agentwm-{}-{agent}-bus", std::process::id()));
    // Beside the directory, not in it: a socket path may be at most 107 bytes long.
    let socket = runtime.join(format!("agentwm-{}-{agent}.bus", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let _ = std::fs::remove_dir_all(&dir);
    let services = dir.join("services");
    std::fs::create_dir_all(&services).context("creating the bus directory")?;
    let mut seen = std::collections::HashSet::new();
    for data in std::env::split_paths(data_dirs) {
        let Ok(entries) = std::fs::read_dir(data.join("dbus-1/services")) else {
            continue;
        };
        let mut files: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        files.sort();
        for file in files {
            let Some(name) = service_name(&file) else {
                continue;
            };
            if !activatable(&name) || name == "org.a11y.Bus" || !seen.insert(name.clone()) {
                continue;
            }
            let _ = std::os::unix::fs::symlink(&file, services.join(format!("{name}.service")));
        }
    }
    match a11y_launcher() {
        Some(launcher) => {
            let env = find_on_path("env").unwrap_or_else(|| "/usr/bin/env".into());
            let a11y = dir.join("a11y");
            std::fs::create_dir_all(&a11y).context("creating the AT-SPI directory")?;
            // GSettings in memory: the launcher keeps "accessibility is on" there, and that
            // must never reach the user's own desktop settings. dbus-daemon: dbus-broker would
            // ask systemd to start the registry, which an agent's session cannot reach.
            // XDG_RUNTIME_DIR: the bus socket goes into this agent's directory instead of one
            // path shared by every agent.
            std::fs::write(
                services.join("org.a11y.Bus.service"),
                format!(
                    "[D-BUS Service]\nName=org.a11y.Bus\nExec={} GSETTINGS_BACKEND=memory \
                     ATSPI_DBUS_IMPLEMENTATION=dbus-daemon XDG_RUNTIME_DIR={} {}\n",
                    quote(&env),
                    quote(&a11y),
                    quote(&launcher)
                ),
            )
            .context("writing the AT-SPI service")?;
        }
        None => tracing::warn!(
            "at-spi-bus-launcher not found: agents cannot read accessibility trees \
             (install at-spi2-core or set AGENTWM_AT_SPI_BUS_LAUNCHER)"
        ),
    }
    std::fs::write(
        dir.join("bus.conf"),
        format!(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\"\n \
             \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n\
             <busconfig>\n  <type>session</type>\n  <keep_umask/>\n  \
             <listen>unix:path={}</listen>\n  <auth>EXTERNAL</auth>\n  \
             <servicedir>{}</servicedir>\n  <policy context=\"default\">\n    \
             <allow send_destination=\"*\" eavesdrop=\"true\"/>\n    \
             <allow eavesdrop=\"true\"/>\n    <allow own=\"*\"/>\n  </policy>\n</busconfig>\n",
            xml(&socket),
            xml(&services)
        ),
    )
    .context("writing the bus config")?;
    Ok(dir)
}

/// What an agent's programs get when its own bus did not start.
const NO_BUS: &str = "unix:path=/nonexistent/agentwm-agent-has-no-bus";

fn xml(path: &std::path::Path) -> String {
    path.display()
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn find_on_path(name: &str) -> Option<std::path::PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// A path as a single-quoted word, as D-Bus reads the Exec line.
fn quote(path: &std::path::Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

fn start_bus(agent: &str, wayland: &std::ffi::OsStr) -> anyhow::Result<Bus> {
    use anyhow::Context;
    let data_dirs = std::env::var_os("XDG_DATA_DIRS")
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let dir = bus_dir(agent, &data_dirs)?;
    let mut cmd = Command::new("dbus-daemon");
    cmd.arg(format!("--config-file={}", dir.join("bus.conf").display()))
        .args(["--nofork", "--nopidfile", "--print-address"])
        .env("WAYLAND_DISPLAY", wayland)
        .env_remove("DISPLAY")
        // The compositor's own library path (set in the dev shell) would break the system
        // programs this daemon starts, such as the AT-SPI bus.
        .env_remove("LD_LIBRARY_PATH")
        .env_remove(agentwm_ipc::SOCKET_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(
            std::fs::File::create(dir.join("bus.log")).map_or_else(|_| Stdio::null(), Stdio::from),
        );
    // SAFETY: prctl is async-signal-safe; the daemon goes away with agentwm even if it crashes.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut child = cmd.spawn().context("starting dbus-daemon")?;
    let mut address = String::new();
    let stdout = child.stdout.take().expect("stdout is piped");
    BufReader::new(stdout)
        .read_line(&mut address)
        .context("reading the D-Bus address")?;
    let address = address.trim().to_string();
    if address.is_empty() {
        let _ = child.kill();
        let log = std::fs::read_to_string(dir.join("bus.log")).unwrap_or_default();
        anyhow::bail!("dbus-daemon gave no address: {}", log.trim());
    }
    Ok(Bus {
        address,
        child,
        services: Some(dir),
    })
}

impl State {
    /// Opens a screen, a seat and a socket for every agent in the config.
    pub fn setup_agents(&mut self) {
        if self.config.agents.user_accessibility {
            self.user_a11y = crate::user_a11y::start();
        }
        let names = self.config.agents.names.clone();
        let (w, h) = self.config.agents.screen;
        for (i, name) in names.into_iter().enumerate() {
            let name: Arc<str> = name.into();
            let output = Output::new(
                format!("AGENT-{name}"),
                PhysicalProperties {
                    size: (0, 0).into(),
                    subpixel: Subpixel::Unknown,
                    make: "agentwm".into(),
                    model: "Agent screen".into(),
                    serial_number: name.to_string(),
                },
            );
            let mode = Mode {
                size: (w, h).into(),
                refresh: 30_000,
            };
            output.create_global_with_filter::<State, _>(
                &self.display_handle,
                for_agent(name.clone()),
            );
            let pos = (ORIGIN_X + i as i32 * SPACING, 0);
            output.change_current_state(Some(mode), None, None, Some(pos.into()));
            output.set_preferred(mode);
            self.space.map_output(&output, pos);
            self.workspaces.add_agent_screen(&output.name());

            let mut seat = self.seat_state.new_wl_seat_with_filter(
                &self.display_handle,
                format!("agent-{name}"),
                for_agent(name.clone()),
            );
            let kb = &self.config.keyboard;
            let xkb = crate::xkb::Xkb::for_config(kb);
            if let Err(e) = seat.add_keyboard(xkb.as_config(), kb.repeat_delay, kb.repeat_rate) {
                tracing::warn!(%name, "agent keyboard setup failed: {e:?}");
                continue;
            }
            seat.add_pointer();

            let socket_name = format!("{}-agent-{name}", self.socket_name.to_string_lossy());
            let socket = match ListeningSocketSource::with_name(&socket_name) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!(%name, "cannot open the agent's Wayland socket: {e}");
                    continue;
                }
            };
            let client_agent = name.clone();
            let inserted = self
                .loop_handle
                .insert_source(socket, move |stream, _, state| {
                    let data = ClientState {
                        agent: Some(client_agent.clone()),
                        ..Default::default()
                    };
                    if let Err(e) = state.display_handle.insert_client(stream, Arc::new(data)) {
                        tracing::warn!("cannot add an agent's client: {e}");
                    }
                });
            if let Err(e) = inserted {
                tracing::warn!(%name, "cannot watch the agent's Wayland socket: {e}");
                continue;
            }
            tracing::info!(%name, socket = socket_name, "agent screen ready");
            let log = agentwm_agent::ActionLog::open(log_file(&name));
            let replay = replay(&name);
            self.agents.push(Agent {
                name,
                output,
                seat,
                socket_name: socket_name.into(),
                bus: None,
                satellite: None,
                log,
                replay,
                held_buttons: Vec::new(),
                owned: Vec::new(),
            });
            self.setup_agent_xwayland(self.agents.len() - 1);
        }
        if !self.agents.is_empty() {
            let timer =
                self.loop_handle
                    .insert_source(Timer::from_duration(FRAME), |_, _, state| {
                        state.send_agent_frames();
                        TimeoutAction::ToDuration(FRAME)
                    });
            if let Err(e) = timer {
                tracing::warn!("agent frame timer: {e}");
            }
        }
        self.needs_relayout = true;
    }

    fn send_agent_frames(&self) {
        let time = self.start_time.elapsed();
        for agent in &self.agents {
            for window in self.space.elements() {
                if self
                    .space
                    .outputs_for_element(window)
                    .contains(&agent.output)
                {
                    let output = &agent.output;
                    window.send_frame(output, time, Some(FRAME), |_, _| Some(output.clone()));
                }
            }
            self.send_layer_frames(&agent.output, Some(FRAME));
        }
    }

    /// An agent that may act now: refused while the user has stopped agents.
    pub fn acting(&self, name: &str) -> Result<&Agent, String> {
        let agent = self.handing_over(name)?;
        if self
            .taken_over()
            .is_some_and(|i| &*self.agents[i].name == name)
        {
            return Err(TAKEN_OVER.into());
        }
        Ok(agent)
    }

    /// An agent that may hand the user a step and ask how it went: also while they have taken
    /// over its screen, perhaps to do that very step.
    pub fn handing_over(&self, name: &str) -> Result<&Agent, String> {
        if self.agents_stopped {
            return Err(STOPPED.into());
        }
        self.agent(name)
    }

    pub fn agent(&self, name: &str) -> Result<&Agent, String> {
        self.agents
            .iter()
            .find(|a| &*a.name == name)
            .ok_or_else(|| format!("there is no agent called {name:?}"))
    }

    pub fn is_agent_output(&self, output: &Output) -> bool {
        self.agents.iter().any(|a| &a.output == output)
    }

    /// The agent a window's program belongs to.
    pub fn window_agent(&self, id: WindowId) -> Option<&Agent> {
        let client = self.windows.get(&id)?.toplevel()?.wl_surface().client()?;
        let name = client_agent(&client)?;
        self.agents.iter().find(|a| &*a.name == name)
    }

    pub fn agent_info(&self) -> Vec<AgentInfo> {
        self.agents
            .iter()
            .map(|a| {
                let size = a.output.current_mode().map(|m| m.size).unwrap_or_default();
                AgentInfo {
                    name: a.name.to_string(),
                    output: a.output.name(),
                    seat: a.seat.name().to_string(),
                    socket: a.socket_name.to_string_lossy().into_owned(),
                    display: a.satellite.as_ref().map(|s| s.display_name.clone()),
                    dbus: a.bus.as_ref().map(|b| b.address.clone()),
                    width: size.w,
                    height: size.h,
                    stopped: self.agents_stopped,
                    taken_over: self
                        .taken_over()
                        .is_some_and(|t| std::ptr::eq(&self.agents[t], a)),
                }
            })
            .collect()
    }

    /// Starts a program on an agent's screen and returns its process id.
    /// The address of the agent's D-Bus session, started on first use.
    pub fn agent_bus(&mut self, name: &str) -> Result<Option<String>, String> {
        self.acting(name)?;
        let i = self.agent_index(name)?;
        Ok(self.ensure_bus(i))
    }

    fn agent_index(&self, name: &str) -> Result<usize, String> {
        self.agents
            .iter()
            .position(|a| &*a.name == name)
            .ok_or_else(|| format!("there is no agent called {name:?}"))
    }

    fn ensure_bus(&mut self, i: usize) -> Option<String> {
        if self.agents[i].bus.is_none() {
            match start_bus(&self.agents[i].name, &self.agents[i].socket_name) {
                Ok(bus) => {
                    let pid = bus.pid();
                    self.agents[i].bus = Some(bus);
                    self.own(i, pid);
                }
                Err(e) => tracing::warn!(
                    agent = &*self.agents[i].name,
                    "the agent's programs get no D-Bus session: {e:#}"
                ),
            }
        }
        self.agents[i].bus.as_ref().map(|b| b.address.clone())
    }

    pub fn launch(&mut self, name: &str, argv: &[String]) -> Result<u32, String> {
        self.acting(name)?;
        let i = self.agent_index(name)?;
        self.ensure_bus(i);
        let agent = &self.agents[i];
        let argv = agentwm_agent::access::command(argv);
        let pid = crate::spawn::spawn(&argv, |cmd| {
            for var in agentwm_agent::access::ENV_REMOVED {
                cmd.env_remove(var);
            }
            cmd.envs(agentwm_agent::access::ENV.iter().copied())
                .env("WAYLAND_DISPLAY", &agent.socket_name)
                .env("AGENTWM_AGENT", &*agent.name)
                .env_remove(agentwm_ipc::SOCKET_ENV)
                .env_remove("XDG_ACTIVATION_TOKEN")
                .env_remove("DESKTOP_STARTUP_ID")
                .envs(
                    agent
                        .satellite
                        .as_ref()
                        .map(|s| ("DISPLAY", s.display_name.as_str())),
                )
                // Never the user's session: without a bus of its own, a bus that is not there.
                .env(
                    "DBUS_SESSION_BUS_ADDRESS",
                    agent.bus.as_ref().map_or(NO_BUS, |b| b.address.as_str()),
                );
        })?;
        self.own(i, pid);
        Ok(pid)
    }

    /// Counts a process, and so its descendants, as the agent's on the IPC socket.
    fn own(&mut self, i: usize, pid: u32) {
        let owned = &mut self.agents[i].owned;
        owned.retain(|p| p.alive());
        if let Some(proc) = crate::caller::Proc::of(pid)
            && !owned.contains(&proc)
        {
            owned.push(proc);
        }
    }

    /// `agentwm mcp` for this agent runs under the client of process `pid`.
    pub fn agent_hello(&mut self, name: &str, pid: u32) -> Result<(), String> {
        let i = self.agent_index(name)?;
        let client = crate::caller::Proc::of(pid)
            .and_then(|p| p.parent())
            .ok_or("cannot see the calling process")?;
        self.own(i, client.pid);
        Ok(())
    }

    /// The agent the process `pid` acts for, if any.
    pub fn caller_agent(&self, pid: u32) -> Option<String> {
        let names: Vec<&str> = self.agents.iter().map(|a| &*a.name).collect();
        crate::caller::agent_of(
            pid,
            |p| {
                self.agents
                    .iter()
                    .find(|a| a.owned.contains(p))
                    .map(|a| &*a.name)
            },
            &names,
        )
    }

    pub fn agent_input(&mut self, name: &str, event: SeatEvent) -> Result<(), String> {
        self.acting(name)?;
        if self.question_shown() {
            return Err("the user is answering a question on screen; try again in a moment".into());
        }
        self.seat_input(name, event)
    }

    /// Input on an agent's seat, from the agent or from the user who took its screen over.
    pub fn seat_input(&mut self, name: &str, event: SeatEvent) -> Result<(), String> {
        if matches!(
            event,
            SeatEvent::Key { .. } | SeatEvent::Text { .. } | SeatEvent::Keys { .. }
        ) {
            self.update_agent_focus();
        }
        let agent = self.agent(name)?;
        let seat = agent.seat.clone();
        let screen = agent.output.name();
        let area = self
            .screen_area(&screen)
            .ok_or_else(|| format!("{screen} has no area"))?;
        let pointer = seat.get_pointer().expect("agent seats have a pointer");
        let keyboard = seat.get_keyboard().expect("agent seats have a keyboard");
        let time = InputTime::now();
        let serial = SERIAL_COUNTER.next_serial();
        match event {
            SeatEvent::Motion { x, y } => {
                let location = (
                    area.x + x.clamp(0.0, area.w - 1.0),
                    area.y + y.clamp(0.0, area.h - 1.0),
                )
                    .into();
                let under = self.surface_under(location);
                let event = MotionEvent {
                    location,
                    serial,
                    time,
                };
                pointer.motion(self, under, &event);
            }
            SeatEvent::Button { button, pressed } => {
                if pressed {
                    let at = pointer.current_location();
                    let clicked = self.window_under(at).and_then(|(w, _)| State::window_id(w));
                    if let Some(id) = clicked {
                        self.focus_agent_window(&seat, &screen, id)?;
                    }
                }
                let state = if pressed {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                let event = ButtonEvent {
                    button,
                    state,
                    serial,
                    time,
                };
                pointer.button(self, &event);
                if let Some(agent) = self.agents.iter_mut().find(|a| a.seat == seat) {
                    agent.held_buttons.retain(|b| *b != button);
                    if pressed {
                        agent.held_buttons.push(button);
                    }
                }
            }
            SeatEvent::Wheel { dx, dy } => {
                let mut frame = AxisFrame::new(time).source(AxisSource::Wheel);
                for (axis, notches) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
                    if notches != 0.0 {
                        frame = frame
                            .value(axis, notches * NOTCH)
                            .v120(axis, (notches * 120.0) as i32);
                    }
                }
                pointer.axis(self, frame);
            }
            SeatEvent::Key { code, pressed } => {
                let state = if pressed {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                };
                keyboard.input::<(), _>(
                    self,
                    Keycode::new(code + 8),
                    state,
                    serial,
                    time,
                    |_, _, _| FilterResult::Forward,
                );
            }
            SeatEvent::Focus { window } => {
                self.focus_agent_window(&seat, &screen, WindowId(window))?;
            }
            SeatEvent::Text { text } => {
                let keysyms: Vec<_> = text.chars().map(crate::typing::char_keysym).collect();
                let strokes = strokes(self, &keyboard, &keysyms).map_err(|missing| {
                    let missing: String = missing
                        .iter()
                        .map(|&i| text.chars().nth(i).unwrap_or(' '))
                        .collect();
                    format!("these characters are not in the keyboard layout: {missing:?}")
                })?;
                for stroke in strokes {
                    for &m in &stroke.mods {
                        agent_key(self, &keyboard, m, true);
                    }
                    agent_key(self, &keyboard, stroke.key, true);
                    agent_key(self, &keyboard, stroke.key, false);
                    for &m in stroke.mods.iter().rev() {
                        agent_key(self, &keyboard, m, false);
                    }
                }
            }
            SeatEvent::Keys { keys } => {
                let keysyms = keys
                    .iter()
                    .map(|k| {
                        crate::typing::named_keysym(k).ok_or_else(|| format!("unknown key {k:?}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let strokes = strokes(self, &keyboard, &keysyms).map_err(|missing| {
                    let missing: Vec<&String> = missing.iter().map(|&i| &keys[i]).collect();
                    format!("these keys are not in the keyboard layout: {missing:?}")
                })?;
                let mut held: Vec<u32> = Vec::new();
                for stroke in strokes {
                    for code in stroke.mods.into_iter().chain([stroke.key]) {
                        if !held.contains(&code) {
                            agent_key(self, &keyboard, code, true);
                            held.push(code);
                        }
                    }
                }
                for code in held.into_iter().rev() {
                    agent_key(self, &keyboard, code, false);
                }
            }
        }
        pointer.frame(self);
        Ok(())
    }

    /// Runs a layout action on an agent's screen; see [`agentwm_ipc::Request::AgentAction`].
    pub fn agent_action(&mut self, name: &str, action: &str) -> Result<(), String> {
        let screen = self.acting(name)?.output.name();
        match action.parse::<agentwm_config::Action>()? {
            agentwm_config::Action::Layout(cmd) => {
                if self.workspaces.apply_on(&screen, cmd) {
                    self.needs_relayout = true;
                }
                Ok(())
            }
            agentwm_config::Action::CloseWindow => match self.workspaces.focused_on(&screen) {
                Some(id) => self.agent_close(name, id.0),
                None => Ok(()),
            },
            agentwm_config::Action::ToggleFullscreen => {
                if let Some(id) = self.workspaces.focused_on(&screen) {
                    self.toggle_fullscreen(id);
                }
                Ok(())
            }
            _ => Err(format!("{action:?} is not allowed on an agent's screen")),
        }
    }

    pub fn agent_close(&mut self, name: &str, window: u64) -> Result<(), String> {
        let screen = self.acting(name)?.output.name();
        let id = WindowId(window);
        if self.workspaces.screen_of(id) != Some(screen.as_str()) {
            return Err(format!("window {window} is not on {screen}"));
        }
        if let Some(toplevel) = self.windows.get(&id).and_then(|w| w.toplevel()) {
            toplevel.send_close();
        }
        Ok(())
    }

    pub fn agent_notify(&mut self, name: &str, text: &str) -> Result<(), String> {
        let name = self.acting(name)?.name.clone();
        let text: String = text.chars().take(300).collect();
        self.show_notice(crate::notice::NoticeKind::Info, format!("{name}: {text}"));
        Ok(())
    }

    /// Gives an agent's keyboard focus to a window on its screen, showing the window's
    /// workspace there.
    fn focus_agent_window(
        &mut self,
        seat: &Seat<State>,
        screen: &str,
        id: WindowId,
    ) -> Result<(), String> {
        if self.workspaces.screen_of(id) != Some(screen) {
            return Err(format!("window {} is not on {screen}", id.0));
        }
        self.workspaces.focus_window(id);
        self.needs_relayout = true;
        let surface = self
            .windows
            .get(&id)
            .and_then(|w| w.toplevel())
            .map(|t| t.wl_surface().clone());
        let keyboard = seat.get_keyboard().expect("agent seats have a keyboard");
        if keyboard.current_focus() != surface {
            keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        }
        Ok(())
    }

    /// Gives each agent's keyboard focus to the focused window of its screen.
    pub fn update_agent_focus(&mut self) {
        let targets: Vec<_> = self
            .agents
            .iter()
            .map(|a| {
                let surface = self
                    .workspaces
                    .focused_on(&a.output.name())
                    .and_then(|id| self.windows.get(&id))
                    .and_then(|w| w.toplevel())
                    .map(|t| t.wl_surface().clone());
                (a.seat.clone(), surface)
            })
            .collect();
        for (seat, surface) in targets {
            let keyboard = seat.get_keyboard().expect("agent seats have a keyboard");
            // An open menu's grab ignores this; one that has ended would otherwise give the next
            // key to the menu's window instead of a dialog that opened since.
            if keyboard.current_focus() != surface {
                keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
            }
        }
    }

    /// Windows focused on agent screens, which draw as active.
    pub fn agent_focused_windows(&self) -> Vec<WindowId> {
        self.agents
            .iter()
            .filter_map(|a| self.workspaces.focused_on(&a.output.name()))
            .collect()
    }
}

/// The keys that type each keysym in the keyboard's active layout, or the positions of those
/// that have none.
pub(crate) fn strokes(
    state: &mut State,
    keyboard: &smithay::input::keyboard::KeyboardHandle<State>,
    keysyms: &[smithay::input::keyboard::Keysym],
) -> Result<Vec<crate::typing::Stroke>, Vec<usize>> {
    let found: Vec<_> = keyboard.with_xkb_state(state, |context| {
        let xkb = context.xkb().lock().unwrap();
        let layout = xkb.active_layout().0;
        // SAFETY: the keymap is only used while the lock is held.
        let keymap = unsafe { xkb.keymap() };
        keysyms
            .iter()
            .map(|k| crate::typing::stroke_for(keymap, layout, *k))
            .collect()
    });
    let missing: Vec<usize> = (0..found.len()).filter(|&i| found[i].is_none()).collect();
    if missing.is_empty() {
        Ok(found.into_iter().flatten().collect())
    } else {
        Err(missing)
    }
}

fn agent_key(
    state: &mut State,
    keyboard: &smithay::input::keyboard::KeyboardHandle<State>,
    code: u32,
    pressed: bool,
) {
    let key_state = if pressed {
        KeyState::Pressed
    } else {
        KeyState::Released
    };
    keyboard.input::<(), _>(
        state,
        Keycode::new(code + 8),
        key_state,
        SERIAL_COUNTER.next_serial(),
        InputTime::now(),
        |_, _, _| FilterResult::Forward,
    );
}

const TAKEN_OVER: &str = "the user has taken over your screen and is using it now; your input \
                          waits until they give it back";

const STOPPED: &str = "the user stopped the agents with the stop key; nothing an agent asks is \
                       done until they press it again";

impl State {
    /// The stop key. Stopping lets go of every key and button an agent holds, so no program is
    /// left with a key stuck down; while stopped, every agent request is refused.
    pub fn set_agents_stopped(&mut self, stopped: bool) {
        if self.agents_stopped == stopped || self.agents.is_empty() {
            return;
        }
        self.agents_stopped = stopped;
        if stopped {
            self.drop_questions();
            for i in 0..self.agents.len() {
                self.release_agent_seat(i);
            }
        }
        let tool = if stopped { "stopped" } else { "resumed" };
        for i in 0..self.agents.len() {
            let name = self.agents[i].name.to_string();
            let entry = agentwm_ipc::LogEntry {
                time_ms: 0,
                tool: tool.into(),
                window: None,
                detail: String::new(),
                ok: true,
                result: "by the user's stop key".into(),
            };
            let _ = self.record_agent_action(&name, entry);
        }
        self.show_notice(
            crate::notice::NoticeKind::Info,
            if stopped {
                "Ajanlar durduruldu. Devam etmeleri için durdurma tuşuna yeniden bas."
            } else {
                "Ajanlar devam edebilir."
            },
        );
    }

    pub fn record_agent_action(
        &mut self,
        name: &str,
        mut entry: agentwm_ipc::LogEntry,
    ) -> Result<(), String> {
        let i = self
            .agents
            .iter()
            .position(|a| &*a.name == name)
            .ok_or_else(|| format!("there is no agent called {name:?}"))?;
        entry.time_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        if let Err(e) = self.agents[i].log.push(entry.clone()) {
            tracing::warn!("writing the action log of {name}: {e}");
        }
        if self.agents[i].replay.is_none() {
            return Ok(());
        }
        // The picture is taken a moment later, once the program has drawn what the action did.
        let timer = Timer::from_duration(REPLAY_AFTER);
        let inserted = self.loop_handle.insert_source(timer, move |_, _, state| {
            let frame = state.replay_frame(i);
            if let Some(replay) = &mut state.agents[i].replay
                && let Err(e) = replay.record(entry.clone(), frame)
            {
                tracing::warn!("writing the replay of an agent: {e}");
            }
            TimeoutAction::Drop
        });
        if let Err(e) = inserted {
            tracing::warn!("cannot keep the replay of {name}: {e}");
        }
        Ok(())
    }

    /// A small picture of agent `i`'s screen for its replay.
    fn replay_frame(&mut self, i: usize) -> Option<agentwm_agent::replay::Frame> {
        use std::hash::{Hash, Hasher};
        if !self.agents[i].replay.as_ref()?.wants_frame() {
            return None;
        }
        if self.needs_relayout {
            self.relayout();
        }
        let output = self.agents[i].output.clone();
        let (width, height, rgba) = match self.capture_output(&output) {
            Ok(picture) => picture,
            Err(e) => {
                tracing::warn!("cannot take a picture for the replay: {e:#}");
                return None;
            }
        };
        let (width, height, rgb) = half_rgb(width, height, &rgba);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        rgb.hash(&mut hasher);
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut w| w.write_image_data(&rgb))
            .ok()?;
        Some(agentwm_agent::replay::Frame {
            hash: hasher.finish(),
            png,
        })
    }

    /// The replay page of agent `name` for this run of agentwm, once it did something.
    pub fn agent_replay(&self, name: &str) -> Result<Option<std::path::PathBuf>, String> {
        Ok(self.agent(name)?.replay.as_ref().and_then(|r| r.page()))
    }

    /// Opens the replay of the agent shown in the preview, or else of the one that acted last.
    pub fn open_agent_replay(&mut self) {
        let shown = self.preview.map(|p| p.agent);
        let latest = self
            .agents
            .iter()
            .enumerate()
            .filter(|(_, a)| a.replay.as_ref().is_some_and(|r| r.page().is_some()))
            .max_by_key(|(_, a)| a.log.recent(1).first().map_or(0, |e| e.time_ms))
            .map(|(i, _)| i);
        let page = shown
            .or(latest)
            .and_then(|i| self.agents[i].replay.as_ref()?.page());
        match page {
            Some(page) => self.spawn(&["xdg-open".into(), page.display().to_string()]),
            None => self.show_notice(
                crate::notice::NoticeKind::Info,
                "Bu oturumda henüz hiçbir ajan bir şey yapmadı.",
            ),
        }
    }

    /// Lets go of every key and button held on an agent's seat, so no program is left with one
    /// stuck down.
    pub fn release_agent_seat(&mut self, i: usize) {
        let seat = self.agents[i].seat.clone();
        let buttons = std::mem::take(&mut self.agents[i].held_buttons);
        release_everything(self, &seat, &buttons);
    }

    pub fn agent_log(
        &self,
        name: &str,
        limit: usize,
    ) -> Result<Vec<agentwm_ipc::LogEntry>, String> {
        Ok(self.agent(name)?.log.recent(limit))
    }
}

fn release_everything(state: &mut State, seat: &Seat<State>, buttons: &[u32]) {
    if let Some(keyboard) = seat.get_keyboard() {
        for key in keyboard.pressed_keys() {
            keyboard.input::<(), _>(
                state,
                key,
                KeyState::Released,
                SERIAL_COUNTER.next_serial(),
                InputTime::now(),
                |_, _, _| FilterResult::Forward,
            );
        }
    }
    if let Some(pointer) = seat.get_pointer() {
        for &button in buttons {
            let event = ButtonEvent {
                button,
                state: ButtonState::Released,
                serial: SERIAL_COUNTER.next_serial(),
                time: InputTime::now(),
            };
            pointer.button(state, &event);
        }
        pointer.frame(state);
    }
}

/// How long after an action the replay's picture of it is taken.
const REPLAY_AFTER: std::time::Duration = std::time::Duration::from_millis(250);

/// Sessions kept per agent in its replay folder.
const REPLAY_SESSIONS: usize = 10;

/// `$XDG_STATE_HOME/agentwm`, by default `~/.local/state/agentwm`.
fn state_dir() -> Option<std::path::PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".local/state"))
        })?;
    Some(state.join("agentwm"))
}

/// `$XDG_STATE_HOME/agentwm/agents/<name>.jsonl`.
fn log_file(name: &str) -> Option<std::path::PathBuf> {
    Some(state_dir()?.join("agents").join(format!("{name}.jsonl")))
}

/// The replay of agent `name` for this run: `$XDG_STATE_HOME/agentwm/replays/<name>/<start>`.
fn replay(name: &str) -> Option<agentwm_agent::replay::Replay> {
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(agentwm_agent::replay::Replay::new(
        state_dir()?.join("replays").join(name),
        format!("{:013}", started.as_millis()),
        REPLAY_SESSIONS,
    ))
}

/// RGBA rows made half as wide and high (when wider than 960 pixels) and without alpha.
fn half_rgb(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    if width <= 960 {
        let rgb = rgba
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        return (width, height, rgb);
    }
    let (w, h) = (width / 2, height / 2);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            for c in 0..3 {
                let at = |dx: u32, dy: u32| {
                    rgba[(((y * 2 + dy) * width + x * 2 + dx) * 4 + c) as usize] as u32
                };
                rgb.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8);
            }
        }
    }
    (w, h, rgb)
}

#[cfg(test)]
mod bus_tests {
    use super::activatable;

    #[test]
    fn agents_sessions_never_start_password_stores_or_portals() {
        for name in [
            "org.freedesktop.secrets",
            "org.kde.kwalletd6",
            "org.kde.kwalletd5",
            "org.kde.secretservicecompat",
            "org.kde.secretprompter",
            "org.kde.kwalletmanager",
            "org.freedesktop.impl.portal.desktop.kwallet",
            "org.freedesktop.impl.portal.desktop.kde",
            "org.freedesktop.portal.Desktop",
            "org.gnome.keyring.SystemPrompter",
            "org.keepassxc.KeePassXC.MainWindow",
        ] {
            assert!(!activatable(name), "{name}");
        }
        for name in ["ca.desrt.dconf", "org.gtk.vfs.Daemon", "org.a11y.Bus"] {
            assert!(activatable(name), "{name}");
        }
    }
}
