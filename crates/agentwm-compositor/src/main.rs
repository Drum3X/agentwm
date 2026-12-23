//! Taken from kwm-compositor (github.com/Drum3X/kwm, 645c13d), without the Plasma parts.

mod agents;
mod anim;
mod ask;
mod backend;
mod caller;
mod clipboard;
mod constraints;
mod cursor;
mod cursor_hide;
mod desktop;
mod effects;
mod events;
mod frames;
mod fullscreen;
mod gamma;
mod gestures;
#[cfg(feature = "glass")]
mod glass;
#[cfg(not(feature = "glass"))]
#[path = "glass_off.rs"]
mod glass;
mod handlers;
mod icons;
mod input;
mod ipc;
mod island;
mod layers;
mod lock;
mod monitors;
mod notice;
mod notifications;
mod output_management;
mod outputs;
mod own_ui;
mod panel;
mod preview;
mod render;
mod screencopy;
mod session;
mod snapshot;
mod spawn;
mod state;
mod switcher;
mod touch;
mod typing;
mod user_a11y;
mod wallpaper;
mod window_picture;
mod wlr_screencopy;
mod xkb;
mod xwayland;

use std::path::PathBuf;

use agentwm_ipc::{Reply, Request};
use anyhow::bail;
use clap::{Parser, Subcommand, ValueEnum};
use smithay::reexports::{
    calloop::{
        EventLoop, ping,
        timer::{TimeoutAction, Timer},
    },
    wayland_server::Display,
};

use crate::state::State;

/// How often agentwm looks at the config file for changes.
const CONFIG_CHECK: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Parser)]
#[command(
    name = "agentwm",
    version,
    about = "Tiling Wayland compositor that agents can use"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,

    /// Where to show the output: a window inside the current session (winit), the real
    /// screens from a TTY (tty), or nowhere (headless, for tests). By default a window when
    /// started inside a graphical session, the screens otherwise.
    #[arg(long, value_enum)]
    backend: Option<BackendKind>,

    /// Config file; default is $XDG_CONFIG_HOME/agentwm/config.toml.
    #[arg(long)]
    config: Option<PathBuf>,

    /// Screen sizes for the headless backend, one per screen: 1920x1080,1280x1024
    #[arg(long, default_value = "1920x1080", value_parser = parse_size, value_delimiter = ',')]
    size: Vec<(i32, i32)>,

    /// Run as the login session: on the real screens, telling D-Bus and systemd where the
    /// display is and starting `session_startup` too. agentwm-session passes this.
    #[arg(long)]
    session: bool,

    /// Program to start once the compositor is ready (repeatable).
    #[arg(long = "spawn", value_name = "COMMAND")]
    spawn: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BackendKind {
    Winit,
    Headless,
    Tty,
}

#[derive(Subcommand)]
enum Cmd {
    /// Talk to a running agentwm (uses $AGENTWM_SOCKET).
    Msg {
        /// Print the raw JSON reply.
        #[arg(long)]
        json: bool,
        #[command(subcommand)]
        request: MsgCmd,
    },
    /// Serve MCP on stdin and stdout for one agent, e.g.
    /// `claude mcp add agentwm -- agentwm mcp --agent claude`.
    Mcp {
        /// The agent, as named in the config's [agents] names.
        #[arg(long)]
        agent: String,
        /// The compositor's socket; default $AGENTWM_SOCKET, or the only agentwm running.
        #[arg(long)]
        socket: Option<PathBuf>,
    },
    /// Check a config file without starting agentwm; default is $XDG_CONFIG_HOME/agentwm/config.toml.
    CheckConfig { path: Option<PathBuf> },
}

#[derive(Subcommand)]
enum MsgCmd {
    Version,
    /// Puts glass islands on a screen, for trying the glass until the shell draws it: a JSON
    /// list like `[{"shapes": [[x, y, w, h, radius]], "blend": 40}]`, or `[]` to take them away.
    /// Samples for a 1920x1080 screen: `demo` and `demo-open` (islands along the top, a popup
    /// out of the middle one), `demo-select` and `demo-split` (a button lighting up and
    /// splitting into three, as in Apple's "Meet Liquid Glass"), `demo-siri` (a dark orb coming
    /// out of the top edge; `[]` sends it back).
    DebugGlass {
        islands: String,
        #[arg(long)]
        output: Option<String>,
        /// Moves take this many times longer, for watching them.
        #[arg(long)]
        slow: Option<f64>,
    },
    /// Records how long frames take: `--start` begins, without it the numbers since then are
    /// printed (per screen, in ms) and recording stops.
    FrameStats {
        #[arg(long)]
        start: bool,
    },
    /// Shows Liquid Glass UI's controls (a switch, two checkboxes and a slider) in the middle
    /// of a screen, for trying them; `--off` takes them away.
    DebugControls {
        #[arg(long)]
        output: Option<String>,
        #[arg(long)]
        dark: bool,
        #[arg(long)]
        off: bool,
    },
    Windows,
    Outputs,
    Workspaces,
    /// Agents with their screen, seat, Wayland socket, X11 display and D-Bus session.
    Agents,
    /// What an agent did lately, oldest first.
    AgentLog {
        agent: String,
        /// How many entries.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Start a program on an agent's screen.
    Launch {
        agent: String,
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Run an action in config syntax, e.g. `agentwm msg action focus-left`.
    Action {
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        action: Vec<String>,
    },
    /// Save a screen (the first one by default) as a PNG file.
    Screenshot {
        path: PathBuf,
        #[arg(long)]
        output: Option<String>,
    },
    /// The page that plays back what an agent did in this run of agentwm.
    Replay {
        agent: String,
    },
    /// Prints a JSON line for every change from now on: windows opening, closing, moving or
    /// changing title, focus changes, workspaces shown.
    Events,
    /// Programs sharing your screens or windows now; `agentwm msg action stop-casts` stops them.
    Casts,
    /// What agents may do on your desktop, and for how long.
    Permissions,
    /// Take back what an agent (every agent, without one) may do on your desktop, "always"
    /// answers included; with --target only for `desktop` or one app id.
    Revoke {
        agent: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    /// Press or release a key by its Linux evdev code, e.g. `agentwm msg key 31 down` for S.
    Key {
        code: u32,
        #[arg(value_parser = ["down", "up"])]
        state: String,
    },
}

fn parse_size(s: &str) -> Result<(i32, i32), String> {
    let (w, h) = s.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
    let w: i32 = w.parse().map_err(|_| "bad width")?;
    let h: i32 = h.parse().map_err(|_| "bad height")?;
    if w < 64 || h < 64 {
        return Err("size is too small".into());
    }
    Ok((w, h))
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Cmd::Msg { json, request }) => msg(json, request),
        Some(Cmd::CheckConfig { path }) => check_config(path.or(cli.config)),
        Some(Cmd::Mcp { agent, socket }) => agentwm_mcp::run(agent, socket),
        None => run(cli),
    }
}

fn msg(json: bool, cmd: MsgCmd) -> anyhow::Result<()> {
    if let MsgCmd::Events = cmd {
        let socket = agentwm_ipc::socket_from_env()?;
        for line in agentwm_ipc::subscribe(&socket)? {
            println!("{}", serde_json::to_string(&line?)?);
        }
        return Ok(());
    }
    let request = match cmd {
        MsgCmd::Events => unreachable!("handled above"),
        MsgCmd::Version => Request::Version,
        MsgCmd::Windows => Request::Windows,
        MsgCmd::Outputs => Request::Outputs,
        MsgCmd::Workspaces => Request::Workspaces,
        MsgCmd::Agents => Request::Agents,
        MsgCmd::AgentLog { agent, limit } => Request::AgentLog { agent, limit },
        MsgCmd::Launch { agent, command } => Request::Launch { agent, command },
        MsgCmd::Action { action } => Request::Action {
            action: action.join(" "),
        },
        MsgCmd::Screenshot { path, output } => Request::Screenshot {
            path: std::path::absolute(&path)?,
            output,
        },
        MsgCmd::Replay { agent } => Request::AgentReplay { agent },
        MsgCmd::Casts => Request::Casts,
        MsgCmd::DebugControls { output, dark, off } => Request::DebugControls { output, dark, off },
        MsgCmd::FrameStats { start } => Request::FrameStats { start },
        MsgCmd::DebugGlass {
            islands,
            output,
            slow,
        } => Request::DebugGlass {
            output,
            slow,
            groups: serde_json::from_str(match islands.as_str() {
                "demo" => GLASS_DEMO_CLOSED,
                "demo-open" => GLASS_DEMO_OPEN,
                "demo-select" => GLASS_DEMO_SELECT,
                "demo-split" => GLASS_DEMO_SPLIT,
                "demo-siri" => GLASS_DEMO_SIRI,
                other => other,
            })?,
        },
        MsgCmd::Permissions => Request::Permissions,
        MsgCmd::Revoke { agent, target } => Request::Revoke { agent, target },
        MsgCmd::Key { code, state } => Request::Key {
            code,
            pressed: state == "down",
        },
    };
    let socket = agentwm_ipc::socket_from_env()?;
    let reply = agentwm_ipc::send(&socket, &request)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&reply)?);
        return Ok(());
    }
    match reply {
        Reply::Ok => {}
        Reply::Asked { ticket } => println!("asked the user (ticket {ticket})"),
        Reply::UserA11y { .. } => println!("{}", serde_json::to_string_pretty(&reply)?),
        Reply::Desktop { .. } => println!("{}", serde_json::to_string_pretty(&reply)?),
        Reply::Version { version } => println!("{version}"),
        Reply::FrameStats { screens } => {
            for s in screens {
                println!(
                    "{}: {} frames; drawn in {:.2} ms on average, {:.2} at p95, {:.2} at most; started every {:.2} ms on average, {:.2} at p50, {:.2} at p95, {:.2} at most; shown every {:.2} ms on average, {:.2} at p50, {:.2} at p95",
                    s.output,
                    s.frames,
                    s.draw_ms_mean,
                    s.draw_ms_p95,
                    s.draw_ms_max,
                    s.interval_ms_mean,
                    s.interval_ms_p50,
                    s.interval_ms_p95,
                    s.interval_ms_max,
                    s.shown_ms_mean,
                    s.shown_ms_p50,
                    s.shown_ms_p95
                );
            }
        }
        Reply::Windows { windows } => {
            for w in windows {
                println!(
                    "{}{} {}:{} {} {:?} {}x{}+{}+{}{}{}{}",
                    if w.focused { "*" } else { " " },
                    w.id,
                    w.output,
                    w.workspace,
                    w.app_id.as_deref().unwrap_or("-"),
                    w.title.as_deref().unwrap_or(""),
                    w.width,
                    w.height,
                    w.x,
                    w.y,
                    w.pid.map(|p| format!(" pid {p}")).unwrap_or_default(),
                    if w.floating { " (floating)" } else { "" },
                    if w.visible { "" } else { " (hidden)" },
                );
            }
        }
        Reply::Outputs { outputs } => {
            for o in outputs {
                println!(
                    "{}{} {}x{}+{}+{} scale {} {:.2} Hz",
                    if o.focused { "*" } else { " " },
                    o.name,
                    o.width,
                    o.height,
                    o.x,
                    o.y,
                    o.scale,
                    o.refresh
                );
            }
        }
        Reply::Workspaces { workspaces } => {
            for w in workspaces {
                let ids: Vec<String> = w
                    .windows
                    .iter()
                    .map(|id| match w.focused_window == Some(*id) {
                        true => format!("*{id}"),
                        false => id.to_string(),
                    })
                    .collect();
                println!(
                    "{}{}:{} {} [{}]",
                    if w.active { "*" } else { " " },
                    w.output,
                    w.number,
                    w.layout,
                    ids.join(" ")
                );
            }
        }
        Reply::Agents { agents } => {
            for a in agents {
                println!(
                    "{} {} {}x{} seat {} socket {} display {} dbus {}{}{}",
                    a.name,
                    a.output,
                    a.width,
                    a.height,
                    a.seat,
                    a.socket,
                    a.display.as_deref().unwrap_or("-"),
                    a.dbus.as_deref().unwrap_or("-"),
                    if a.stopped { " (stopped)" } else { "" },
                    if a.taken_over { " (taken over)" } else { "" },
                );
            }
        }
        Reply::Launched { pid } => println!("{pid}"),
        Reply::Revoked { count } => println!("took back {count}"),
        Reply::Clipboard { text } => print!("{text}"),
        Reply::Notifications { notifications } => {
            for n in notifications {
                println!(
                    "{} {}: {} {}",
                    local_time(n.time_ms),
                    n.app,
                    n.summary,
                    n.body
                );
            }
        }
        Reply::Casts { casts } => {
            for c in casts {
                println!("{} shares {}", c.program, c.shares);
            }
        }
        Reply::AgentReplay { page } => match page {
            Some(page) => println!("{}", page.display()),
            None => println!("nothing done yet in this run of agentwm"),
        },
        Reply::Permissions { grants } => {
            for g in grants {
                let lasts = match g.seconds_left {
                    Some(s) => format!("{s} more seconds"),
                    None => g.lasts,
                };
                println!("{} {} {} {lasts}", g.agent, g.access, g.target);
            }
        }
        Reply::AgentBus { address } => println!("{}", address.unwrap_or_default()),
        Reply::AgentLog { entries } => {
            for e in entries {
                println!(
                    "{} {} {}{}{} -> {}",
                    local_time(e.time_ms),
                    if e.ok { "ok  " } else { "FAIL" },
                    e.tool,
                    e.window.map(|w| format!(" window {w}")).unwrap_or_default(),
                    if e.detail.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", e.detail)
                    },
                    e.result.replace('\n', " "),
                );
            }
        }
        Reply::Error { message } => bail!(message),
    }
    Ok(())
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let backend_kind = cli
        .backend
        .or(cli.session.then_some(BackendKind::Tty))
        .unwrap_or_else(|| {
            let graphical = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"]
                .iter()
                .any(|v| std::env::var_os(v).is_some());
            if graphical {
                BackendKind::Winit
            } else {
                BackendKind::Tty
            }
        });
    init_logging(backend_kind == BackendKind::Tty);
    if backend_kind == BackendKind::Tty {
        set_session_env();
    }

    let config_path = cli.config.or_else(agentwm_config::Config::default_path);
    // A broken config never stops agentwm: it starts with the defaults and shows the error.
    let (config, config_error) = match config_path.as_deref().map(agentwm_config::Config::load) {
        Some(Ok(config)) => {
            for w in &config.theme.warnings {
                tracing::warn!("config: {w}");
            }
            (config, None)
        }
        Some(Err(e)) => {
            tracing::warn!("config not loaded, using the defaults: {e}");
            (agentwm_config::Config::default(), Some(e))
        }
        None => (agentwm_config::Config::default(), None),
    };

    let mut event_loop: EventLoop<State> = EventLoop::try_new()?;
    stop_on_signals(&event_loop)?;
    let display: Display<State> = Display::new()?;
    let mut state = State::new(&mut event_loop, display, config, config_path, backend_kind)?;
    state.config_stamp = state.config_file_stamp();
    state.watch_notifications();
    if let Some(e) = config_error {
        state.show_notice(
            notice::NoticeKind::Error,
            format!("Ayar hatası, varsayılan ayarlar kullanılıyor:\n{e}"),
        );
    }
    event_loop
        .handle()
        .insert_source(Timer::from_duration(CONFIG_CHECK), |_, _, state| {
            state.check_config_file();
            TimeoutAction::ToDuration(CONFIG_CHECK)
        })
        .map_err(|e| anyhow::anyhow!("config timer: {e}"))?;

    match backend_kind {
        BackendKind::Winit => backend::winit::init(&mut event_loop, &mut state)?,
        BackendKind::Tty => backend::tty::init(&mut event_loop, &mut state)?,
        BackendKind::Headless => backend::headless::init(&mut event_loop, &mut state, &cli.size)?,
    }

    state.setup_xwayland();
    state.setup_agents();
    for cmd in state.config.startup.clone() {
        state.spawn(&cmd);
    }
    state.session = cli.session;
    state.apply_desktop_settings();
    if cli.session {
        let vars = session::variables(&state.socket_name, &state.ipc_path);
        if let Err(e) = session::announce(&vars) {
            tracing::warn!("cannot tell D-Bus and systemd where the display is: {e}");
        }
        session::notify_ready();
        for cmd in state.config.session_startup.clone() {
            state.spawn(&cmd);
        }
    }
    for cmd in &cli.spawn {
        match shlex_split(cmd) {
            Some(argv) => state.spawn(&argv),
            None => tracing::warn!("cannot parse --spawn {cmd:?}"),
        }
    }

    tracing::info!(
        socket = ?state.socket_name,
        ipc = %state.ipc_path.display(),
        "agentwm is running"
    );
    let result = event_loop.run(None, &mut state, |state| state.after_dispatch());
    let _ = std::fs::remove_file(&state.ipc_path);
    if cli.session {
        session::withdraw(&["WAYLAND_DISPLAY", "DISPLAY", agentwm_ipc::SOCKET_ENV]);
    }
    result?;
    Ok(())
}

static STOP: std::sync::OnceLock<ping::Ping> = std::sync::OnceLock::new();

extern "C" fn on_stop_signal(_: libc::c_int) {
    if let Some(p) = STOP.get() {
        p.ping();
    }
}

/// SIGTERM (systemd stopping the session) and SIGINT end agentwm cleanly. A handler rather than
/// a blocked signal mask, so programs agentwm starts get the default behaviour.
fn stop_on_signals(event_loop: &EventLoop<State>) -> anyhow::Result<()> {
    let (ping, source) = ping::make_ping()?;
    event_loop
        .handle()
        .insert_source(source, |_, _, state| {
            tracing::info!("asked to stop");
            state.loop_signal.stop();
        })
        .map_err(|e| anyhow::anyhow!("signal source: {e}"))?;
    let _ = STOP.set(ping);
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: the handler only reads a OnceLock and writes to an eventfd.
        unsafe {
            libc::signal(signal, on_stop_signal as *const () as libc::sighandler_t);
        }
    }
    Ok(())
}

fn shlex_split(s: &str) -> Option<Vec<String>> {
    shlex::split(s).filter(|v| !v.is_empty())
}

fn init_logging(to_file: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // On a TTY the screen belongs to agentwm, so the log goes to a file that outlives a crash.
    let file = to_file.then(log_file).flatten();
    match file {
        Some((path, file)) => {
            eprintln!("agentwm: log in {}", path.display());
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .init();
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                tracing::error!(
                    "agentwm crashed: {info}\n{}",
                    std::backtrace::Backtrace::force_capture()
                );
                default_hook(info);
            }));
        }
        None => tracing_subscriber::fmt().with_env_filter(filter).init(),
    }
}

/// $XDG_STATE_HOME/agentwm/agentwm.log; the log of the previous run is kept as agentwm.log.old.
fn log_file() -> Option<(PathBuf, std::fs::File)> {
    let dir = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?
        .join("agentwm");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("agentwm.log");
    let _ = std::fs::rename(&path, dir.join("agentwm.log.old"));
    let file = std::fs::File::create(&path).ok()?;
    Some((path, file))
}

/// What programs started in a session of their own expect to find.
fn set_session_env() {
    // SAFETY: called before any other thread is started.
    unsafe {
        std::env::set_var("XDG_SESSION_TYPE", "wayland");
        if std::env::var_os("XDG_CURRENT_DESKTOP").is_none() {
            std::env::set_var("XDG_CURRENT_DESKTOP", "agentwm");
        }
    }
}

fn check_config(path: Option<PathBuf>) -> anyhow::Result<()> {
    let Some(path) = path.or_else(agentwm_config::Config::default_path) else {
        bail!("no config path: set XDG_CONFIG_HOME or HOME");
    };
    if !path.exists() {
        println!(
            "{} does not exist; agentwm would use the defaults",
            path.display()
        );
        return Ok(());
    }
    let config = agentwm_config::Config::load(&path)?;
    for w in &config.theme.warnings {
        println!("warning: {w}");
    }
    println!("{} is valid", path.display());
    Ok(())
}

/// `HH:MM:SS` in local time.
fn local_time(unix_ms: u64) -> String {
    let secs = (unix_ms / 1000) as libc::time_t;
    // SAFETY: localtime_r only writes the struct it is given.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Islands along the top of a screen; the open one has a popup out of the middle island.
const GLASS_DEMO_CLOSED: &str = r#"[
    {"shapes": [[12, 10, 240, 36, 18]]},
    {"shapes": [[540, 10, 200, 36, 18], [580, 12, 120, 32, 16]], "blend": 60},
    {"shapes": [[1000, 10, 268, 36, 18]]}
]"#;
const GLASS_DEMO_OPEN: &str = r#"[
    {"shapes": [[12, 10, 240, 36, 18]]},
    {"shapes": [[540, 10, 200, 36, 18], [490, 80, 300, 150, 30]], "blend": 60},
    {"shapes": [[1000, 10, 268, 36, 18]]}
]"#;
/// One button, then three coming out of it when touched; then back.
const GLASS_DEMO_SELECT: &str = r#"[
    {"shapes": [[810, 470, 300, 140, 70]], "blend": 90, "glow": true}
]"#;
const GLASS_DEMO_SPLIT: &str = r#"[
    {"shapes": [[986, 470, 276, 140, 70], [818, 473, 132, 132, 66], [651, 473, 133, 133, 66.5]],
     "blend": 90, "glow": true}
]"#;
/// A dark orb held by the top edge, as Siri's in iOS 27.
const GLASS_DEMO_SIRI: &str = r#"[
    {"shapes": [[860, 14, 200, 150, 75]], "dark": true, "edge": "top", "blend": 100,
     "response": 0.55, "damping": 0.62}
]"#;
