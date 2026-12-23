//! IPC between the compositor and `agentwm msg`: one JSON request per connection, one JSON
//! reply, each on a single line.
//!
//! Taken from kwm-ipc (github.com/Drum3X/kwm, 645c13d).

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

/// Environment variable the compositor sets for its children.
pub const SOCKET_ENV: &str = "AGENTWM_SOCKET";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "kebab-case")]
pub enum Request {
    Version,
    Windows,
    Outputs,
    Workspaces,
    /// An action in config syntax, e.g. `"focus-left"` or `"spawn foot"`.
    Action {
        action: String,
    },
    /// Renders a screen (the first one when not given) into a PNG file.
    Screenshot {
        path: PathBuf,
        #[serde(default)]
        output: Option<String>,
    },
    /// Feeds a key event through the normal keyboard path, as if typed. `code` is the Linux
    /// evdev key code (KEY_A is 30). Meant for tests and debugging.
    Key {
        code: u32,
        pressed: bool,
    },
    /// Feeds a touchpad swipe as if made with `fingers` fingers: begins it, moves it by `dx`,
    /// `dy` at `time_us`, or ends it. Meant for tests and debugging.
    Swipe {
        phase: SwipePhase,
        fingers: u32,
        dx: f64,
        dy: f64,
        time_us: u64,
    },
    /// Moves the pointer to a position in logical output coordinates, as if the mouse moved.
    PointerMotion {
        x: f64,
        y: f64,
    },
    /// Moves the pointer by a distance, as a mouse does; programs reading relative motion
    /// (games) see it even while they hold the pointer in place.
    PointerMove {
        dx: f64,
        dy: f64,
    },
    /// Turns the mouse wheel by notches (parts of one too), right and down positive.
    PointerWheel {
        dx: f64,
        dy: f64,
    },
    /// Presses or releases a mouse button (Linux code: BTN_LEFT is 272, BTN_RIGHT 273).
    PointerButton {
        button: u32,
        pressed: bool,
    },
    /// The agents from the config, each with its own screen, seat and Wayland socket.
    Agents,
    /// Sent by `agentwm mcp` when it starts: from then on the MCP client it runs under, and
    /// everything that client starts (its shell commands too), acts as this agent on this socket.
    AgentHello {
        agent: String,
    },
    /// The D-Bus session of an agent's programs, started if it is not running yet, so that
    /// `agentwm mcp` can prepare it (accessibility) before the first program starts.
    AgentBus {
        agent: String,
    },
    /// Starts a program on an agent's screen. It and its children see only that agent's
    /// screen and seat.
    Launch {
        agent: String,
        command: Vec<String>,
    },
    /// Feeds an input event to an agent's seat. Its input goes straight to the programs on the
    /// agent's screen: no key bindings, no window moves, and it never changes the user's focus.
    AgentInput {
        agent: String,
        event: SeatEvent,
    },
    /// Runs a layout action in config syntax (`set-layout master`, `focus-left`,
    /// `focus-workspace 2`, `close-window`) on an agent's screen. Actions that start programs,
    /// touch other screens or the compositor itself are refused.
    AgentAction {
        agent: String,
        action: String,
    },
    /// Asks a window on an agent's screen to close.
    AgentClose {
        agent: String,
        window: u64,
    },
    /// Reads the agent's own clipboard, or with `text` puts that on it; replies `clipboard`
    /// (the text, or empty after writing).
    AgentClipboard {
        agent: String,
        #[serde(default)]
        text: Option<String>,
    },
    /// Puts glass islands on a screen (the focused one by default), replacing those there;
    /// shapes that were there move to their new places. For trying the glass until the shell
    /// draws it.
    DebugGlass {
        #[serde(default)]
        output: Option<String>,
        groups: Vec<GlassSpec>,
        /// Moves take this many times longer, for watching them.
        #[serde(default)]
        slow: Option<f64>,
    },
    /// Shows Liquid Glass UI's controls (a switch, two checkboxes and a slider) on a screen
    /// (the focused one by default), for trying them until the shell draws its own; `off`
    /// takes them away.
    DebugControls {
        #[serde(default)]
        output: Option<String>,
        #[serde(default)]
        dark: bool,
        #[serde(default)]
        off: bool,
    },
    /// Starts recording how long each screen's frames take (`start`), or stops and tells.
    FrameStats {
        #[serde(default)]
        start: bool,
    },
    /// Sends the user a desktop notification from an agent, through their notification server.
    AgentNotification {
        agent: String,
        summary: String,
        #[serde(default)]
        body: String,
    },
    /// Shows the user a short message from an agent.
    AgentNotify {
        agent: String,
        text: String,
    },
    /// Adds an entry to an agent's action log; `agentwm mcp` sends one for every tool call.
    /// Taken also while agents are stopped.
    RecordAgentAction {
        agent: String,
        entry: LogEntry,
    },
    /// The last `limit` entries of an agent's action log, oldest first.
    AgentLog {
        agent: String,
        limit: usize,
    },
    /// Something an agent wants to do on the user's desktop. Unless the user allowed it
    /// already, a question goes up on screen and the reply is `asked`: send the request again
    /// with that ticket until the reply is something else.
    UserDesktop {
        agent: String,
        op: UserOp,
        /// Why, in the agent's words; shown to the user with the question.
        #[serde(default)]
        reason: String,
        #[serde(default)]
        ticket: Option<u64>,
    },
    /// The page that plays back what an agent did in this run of agentwm, once it did something.
    AgentReplay {
        agent: String,
    },
    /// Keeps the connection open and sends an `Event` line for every change from then on: windows
    /// opening, closing, changing title or moving, focus changes, workspaces shown. An agent gets
    /// only those on its own screen. The first line is the reply `ok`.
    Events,
    /// The programs sharing the user's screens or windows now.
    Casts,
    /// What agents may do on the user's desktop now; an agent sees only its own grants.
    Permissions,
    /// Takes back grants of `agent` (every agent's without one), only those for `target`
    /// (`desktop` or an app id) when given. An agent can only give up its own.
    Revoke {
        #[serde(default)]
        agent: Option<String>,
        #[serde(default)]
        target: Option<String>,
    },
}

/// What an agent may do on the user's desktop, with the user's permission.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum UserOp {
    /// The user's screens, workspaces and windows (agents' screens left out); replies `desktop`.
    Desktop,
    /// Saves one of the user's screens (the focused one by default) as a PNG file. With
    /// `window`, only that window, drawn alone at its screen's scale, and the reply is
    /// `desktop` with that screen and window.
    Screenshot {
        path: PathBuf,
        output: Option<String>,
        #[serde(default)]
        window: Option<u64>,
    },
    /// An action in config syntax, as from a key binding (not spawn, quit or the agent keys).
    Action { action: String },
    /// Focuses a window of the user, switching to its workspace.
    Focus { window: u64 },
    /// Asks a window of the user to close.
    Close { window: u64 },
    /// Asks the user to do something themselves (type a password, say), shown until they
    /// press Super+Enter (done) or Super+Backspace (they will not). Needs no permission.
    HandOver { text: String },
    /// Starts a program on the user's focused screen, as their own key bindings would.
    Launch { command: Vec<String> },
    /// Leave to read (or, with `touch`, act on) the accessibility tree of a user's window.
    /// Replies `user-a11y` with the user's D-Bus session and the window.
    A11y { window: u64, touch: bool },
    /// Input into a window of the user through their own pointer and keyboard, after
    /// focusing it; positions are relative to the window. Key bindings do not run.
    Input { window: u64, events: Vec<SeatEvent> },
    /// The latest notifications programs sent the user, oldest first; replies `notifications`.
    Notifications { limit: usize },
    /// Reads the user's clipboard, or with `text` puts that on it; replies `clipboard`.
    Clipboard {
        #[serde(default)]
        text: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SeatEvent {
    /// Moves the seat's pointer, in logical coordinates of the agent's screen; a position off
    /// the screen goes to its nearest edge.
    Motion { x: f64, y: f64 },
    /// Presses or releases a mouse button. A press on a window also gives it the seat's
    /// keyboard focus.
    Button { button: u32, pressed: bool },
    /// Turns the mouse wheel by this many notches; positive is down and right.
    Wheel { dx: f64, dy: f64 },
    /// Presses or releases a key (Linux evdev code).
    Key { code: u32, pressed: bool },
    /// Gives the seat's keyboard focus to a window on the agent's screen, showing its
    /// workspace there.
    Focus { window: u64 },
    /// Types text by the characters it is made of, in the agent's keyboard layout. Fails
    /// without typing anything when a character is not in the layout.
    Text { text: String },
    /// Holds keys given by keysym name (`Control_L`, `s`, `Return`) in order, then lets them
    /// go in reverse: a shortcut.
    Keys { keys: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentInfo {
    pub name: String,
    /// The agent's screen.
    pub output: String,
    pub seat: String,
    /// The Wayland socket its programs connect to.
    pub socket: String,
    /// The X11 display its programs use, if X11 programs can run.
    pub display: Option<String>,
    /// The D-Bus session its programs use, once one has started.
    pub dbus: Option<String>,
    pub width: i32,
    pub height: i32,
    /// The user stopped every agent with the stop key; their requests are refused.
    #[serde(default)]
    pub stopped: bool,
    /// The user has taken over this agent's screen; its input requests are refused meanwhile.
    #[serde(default)]
    pub taken_over: bool,
}

/// Something that changed, sent to `events` subscribers with the time it happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventLine {
    /// Unix time in milliseconds.
    pub time_ms: u64,
    #[serde(flatten)]
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum Event {
    WindowOpened {
        window: WindowInfo,
    },
    WindowClosed {
        id: u64,
        app_id: Option<String>,
        output: String,
    },
    TitleChanged {
        id: u64,
        title: Option<String>,
        output: String,
    },
    /// To another workspace or screen.
    WindowMoved {
        id: u64,
        output: String,
        workspace: usize,
    },
    /// The window with the keyboard focus of the screen's seat; none when it went away.
    FocusChanged {
        output: String,
        window: Option<u64>,
    },
    WorkspaceShown {
        output: String,
        number: usize,
    },
    /// A program sent the user a notification; only the user's subscribers hear it.
    Notification {
        notification: NotificationInfo,
    },
}

impl Event {
    /// The screen it happened on.
    pub fn output(&self) -> &str {
        match self {
            Event::WindowOpened { window } => &window.output,
            Event::WindowClosed { output, .. }
            | Event::TitleChanged { output, .. }
            | Event::WindowMoved { output, .. }
            | Event::FocusChanged { output, .. }
            | Event::WorkspaceShown { output, .. } => output,
            Event::Notification { .. } => "",
        }
    }
}

/// A notification a program sent the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotificationInfo {
    /// Unix time in milliseconds.
    pub time_ms: u64,
    pub app: String,
    pub summary: String,
    pub body: String,
}

/// A program sharing a screen or a window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CastInfo {
    /// The process name of the program.
    pub program: String,
    /// The screen name or the app id of the window.
    pub shares: String,
}

/// Something an agent may do on the user's desktop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrantInfo {
    pub agent: String,
    /// `see` or `touch`.
    pub access: String,
    /// `desktop` or an app id.
    pub target: String,
    /// `always` (kept in permissions.toml), `session` (until agentwm stops) or `timed`.
    pub lasts: String,
    /// For a timed grant, the seconds it has left.
    #[serde(default)]
    pub seconds_left: Option<u64>,
}

/// One thing an agent did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Unix time in milliseconds, set by the compositor.
    #[serde(default)]
    pub time_ms: u64,
    /// The MCP tool, or `stopped` and `resumed` for the stop key.
    pub tool: String,
    /// The window it acted on.
    #[serde(default)]
    pub window: Option<u64>,
    /// Its other arguments, shortened.
    #[serde(default)]
    pub detail: String,
    pub ok: bool,
    /// What came back, shortened.
    #[serde(default)]
    pub result: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "kebab-case")]
pub enum Reply {
    Ok,
    Desktop {
        outputs: Vec<OutputInfo>,
        workspaces: Vec<WorkspaceInfo>,
        windows: Vec<WindowInfo>,
    },
    UserA11y {
        /// The user's D-Bus session, whose accessibility bus has the window's tree.
        address: Option<String>,
        window: Box<WindowInfo>,
        /// Titles of the other windows of the same process, to tell its popups apart.
        others: Vec<String>,
    },
    /// The user was asked; repeat the request with this ticket to learn the answer.
    Asked {
        ticket: u64,
    },
    Version {
        version: String,
    },
    Windows {
        windows: Vec<WindowInfo>,
    },
    Outputs {
        outputs: Vec<OutputInfo>,
    },
    Workspaces {
        workspaces: Vec<WorkspaceInfo>,
    },
    Agents {
        agents: Vec<AgentInfo>,
    },
    Launched {
        pid: u32,
    },
    /// `None` when the agent's programs share the user's session because no daemon could start.
    AgentBus {
        address: Option<String>,
    },
    AgentLog {
        entries: Vec<LogEntry>,
    },
    Permissions {
        grants: Vec<GrantInfo>,
    },
    AgentReplay {
        page: Option<PathBuf>,
    },
    Notifications {
        notifications: Vec<NotificationInfo>,
    },
    Clipboard {
        text: String,
    },
    Casts {
        casts: Vec<CastInfo>,
    },
    Revoked {
        count: usize,
    },
    FrameStats {
        screens: Vec<FrameStatsInfo>,
    },
    Error {
        message: String,
    },
}

/// A screen's frames while recording: how many, how long each took to draw until the GPU
/// finished it, and the time from one to the next while drawing went on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameStatsInfo {
    pub output: String,
    pub frames: usize,
    pub draw_ms_mean: f64,
    pub draw_ms_p95: f64,
    pub draw_ms_max: f64,
    pub interval_ms_mean: f64,
    pub interval_ms_p95: f64,
    pub interval_ms_max: f64,
    pub interval_ms_p50: f64,
    /// From one frame shown on the screen to the next (its vblanks).
    pub shown_ms_mean: f64,
    pub shown_ms_p50: f64,
    pub shown_ms_p95: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwipePhase {
    Begin,
    Update,
    End,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u64,
    pub app_id: Option<String>,
    pub title: Option<String>,
    /// Logical position and size of the window's geometry on the output.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Has the keyboard focus of its screen's seat: the user's, or on an agent's screen the
    /// agent's.
    pub focused: bool,
    pub visible: bool,
    /// One-based workspace number on its screen.
    #[serde(default)]
    pub workspace: usize,
    /// The screen its workspace is on.
    #[serde(default)]
    pub output: String,
    /// Process id of the program; missing for X11 programs, which all come through
    /// xwayland-satellite.
    #[serde(default)]
    pub pid: Option<i32>,
    #[serde(default)]
    pub floating: bool,
    /// The agent whose screen the window is on.
    #[serde(default)]
    pub agent: Option<String>,
    /// Milliseconds since the window last drew something new.
    #[serde(default)]
    pub idle_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    /// Stays the same while the workspace exists, also when it moves to another screen.
    #[serde(default)]
    pub id: u64,
    pub output: String,
    /// One-based position on its screen, as in `focus-workspace N`.
    pub number: usize,
    pub layout: String,
    /// Window ids in layout order.
    pub windows: Vec<u64>,
    pub focused_window: Option<u64>,
    /// Shown on its screen.
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputInfo {
    pub name: String,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
    /// Refresh rate in Hz.
    #[serde(default)]
    pub refresh: f64,
    /// Keyboard focus and new windows go to this screen.
    #[serde(default)]
    pub focused: bool,
    /// The agent this screen belongs to; such screens are never shown on a monitor.
    #[serde(default)]
    pub agent: Option<String>,
}

#[derive(Debug)]
pub enum Error {
    NoSocket,
    Io(std::io::Error),
    Json(serde_json::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoSocket => write!(f, "{SOCKET_ENV} is not set; is agentwm running?"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Json(e) => write!(f, "bad message: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

pub fn socket_from_env() -> Result<PathBuf, Error> {
    std::env::var_os(SOCKET_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or(Error::NoSocket)
}

pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    let mut line = serde_json::to_vec(msg).expect("IPC messages always serialize");
    line.push(b'\n');
    line
}

/// Subscribes to events; each item is one line from the compositor.
pub fn subscribe(socket: &Path) -> Result<impl Iterator<Item = Result<EventLine, Error>>, Error> {
    let mut stream = UnixStream::connect(socket)?;
    stream.write_all(&encode(&Request::Events))?;
    let mut lines = BufReader::new(stream).lines();
    let first = lines.next().ok_or(Error::NoSocket)??;
    match serde_json::from_str::<Reply>(&first)? {
        Reply::Ok => {}
        Reply::Error { message } => {
            return Err(Error::Io(std::io::Error::other(message)));
        }
        _ => return Err(Error::Io(std::io::Error::other("unexpected reply"))),
    }
    Ok(lines.map(|line| Ok(serde_json::from_str(&line?)?)))
}

pub fn send(socket: &Path, request: &Request) -> Result<Reply, Error> {
    send_within(socket, request, Duration::from_secs(10))
}

/// [`send`] with another limit on how long the reply may take.
pub fn send_within(socket: &Path, request: &Request, limit: Duration) -> Result<Reply, Error> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(limit))?;
    stream.write_all(&encode(request))?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_is_stable() {
        let req = Request::Action {
            action: "focus-left".into(),
        };
        assert_eq!(
            encode(&req),
            b"{\"request\":\"action\",\"action\":\"focus-left\"}\n"
        );
        let req = Request::AgentInput {
            agent: "claude".into(),
            event: SeatEvent::Motion { x: 1.0, y: 2.5 },
        };
        assert_eq!(
            encode(&req),
            b"{\"request\":\"agent-input\",\"agent\":\"claude\",\"event\":{\"kind\":\"motion\",\"x\":1.0,\"y\":2.5}}\n"
        );
        let req = Request::Launch {
            agent: "claude".into(),
            command: vec!["kate".into()],
        };
        assert_eq!(
            encode(&req),
            b"{\"request\":\"launch\",\"agent\":\"claude\",\"command\":[\"kate\"]}\n"
        );
        let reply: Reply = serde_json::from_str(r#"{"reply":"error","message":"nope"}"#).unwrap();
        assert_eq!(
            reply,
            Reply::Error {
                message: "nope".into()
            }
        );
    }

    #[test]
    fn round_trip_over_a_socket() {
        let dir = std::env::temp_dir().join(format!("agentwm-ipc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s");
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let req: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req, Request::Version);
            (&stream)
                .write_all(&encode(&Reply::Version {
                    version: "x".into(),
                }))
                .unwrap();
        });
        let reply = send(&path, &Request::Version).unwrap();
        server.join().unwrap();
        assert_eq!(
            reply,
            Reply::Version {
                version: "x".into()
            }
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// One body of glass for `debug-glass`: shapes that melt into one another when close.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlassSpec {
    /// Each shape as [x, y, width, height, corner radius], logical, from the screen's corner.
    pub shapes: Vec<[f64; 5]>,
    /// How far apart shapes reach for each other.
    #[serde(default)]
    pub blend: f64,
    /// Glass that changes nothing, to check that what is under it shows through exactly.
    #[serde(default)]
    pub identity: bool,
    /// Apple's clear variant, for glass over photos and video.
    #[serde(default)]
    pub clear: bool,
    /// Lights the glass up from within for a moment, as a touch does.
    #[serde(default)]
    pub glow: bool,
    /// A screen edge ("top", "bottom", "left" or "right") the glass is held by like a drop of
    /// liquid: shapes come out of it and go back into it, pulling the edge along.
    #[serde(default)]
    pub edge: Option<String>,
    /// How long one swing of its shapes' spring takes, in seconds, and how little it
    /// bounces (1 does not); for quick pops and slow morphs.
    #[serde(default)]
    pub response: Option<f64>,
    #[serde(default)]
    pub damping: Option<f64>,
    /// How high the glass stands; the higher, the more its rim bends what is behind it.
    #[serde(default)]
    pub thickness: Option<f64>,
    /// How wide its curved rim is.
    #[serde(default)]
    pub bezel: Option<f64>,
    #[serde(default)]
    pub frost: Option<f64>,
    /// How much white (or, over dark things, dark) is laid over it, 0 to 1.
    #[serde(default)]
    pub tint: Option<f64>,
    /// Dark glass whatever is behind it, like Siri's orb.
    #[serde(default)]
    pub dark: bool,
    /// Liquid Glass UI's card instead of its button: frosted, bent at its rim, no light.
    #[serde(default)]
    pub card: bool,
    /// Glass a control turns into while it is touched: a clear lens with a thin rim.
    #[serde(default)]
    pub lens: bool,
    #[serde(default)]
    pub highlight: Option<f64>,
}
