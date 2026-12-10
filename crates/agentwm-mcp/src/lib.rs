//! `agentwm mcp --agent NAME`: the stdio MCP server through which one agent works on its own
//! agentwm screen. It talks to the compositor over the `agentwm msg` socket and sees only the
//! agent's screen; the user's windows come with the permissions of a later stage.

mod keys;
mod picture;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use agentwm_ipc::{Reply, Request, SeatEvent, WindowInfo};
use base64::Engine;
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
};
use serde::{Deserialize, Serialize};

use crate::picture::Picture;

/// Serves MCP on stdin and stdout until the client goes away. Without `socket`, the compositor
/// is found through `$AGENTWM_SOCKET`, or as the only agentwm running for this user.
pub fn run(agent: String, socket: Option<PathBuf>) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let service = Server::new(agent, socket)
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|e| anyhow::anyhow!("starting MCP: {e}"))?;
        service.waiting().await?;
        Ok(())
    })
}

/// The compositor's socket: `$AGENTWM_SOCKET`, or the one agentwm socket in
/// `$XDG_RUNTIME_DIR` that answers.
pub fn find_socket() -> Result<PathBuf, String> {
    if let Ok(socket) = agentwm_ipc::socket_from_env() {
        return Ok(socket);
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or("neither AGENTWM_SOCKET nor XDG_RUNTIME_DIR is set")?;
    let mut live: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("agentwm.") && n.ends_with(".sock"))
        })
        .filter(|path| std::os::unix::net::UnixStream::connect(path).is_ok())
        .collect();
    match live.len() {
        1 => Ok(live.remove(0)),
        0 => Err("agentwm is not running (no socket answers in $XDG_RUNTIME_DIR)".into()),
        _ => Err(format!(
            "several agentwm instances are running; pass --socket or set AGENTWM_SOCKET: {}",
            live.iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

const INSTRUCTIONS: &str = "\
You have a screen of your own in agentwm, with your own mouse pointer and keyboard. The user \
keeps working on their own screens meanwhile and does not see yours unless they open its \
preview; you cannot see or touch their windows.

Start programs with launch, then wait_for_window. Look with screenshot. Coordinates are \
logical pixels: relative to a window's top-left corner when you pass its id as `window`, \
otherwise relative to your screen. A screenshot says how its pixels map to those coordinates. \
Type text with type_text (any character of the keyboard layout, Turkish included) and press \
shortcuts with key (`ctrl+s`, `alt+F4`, `ctrl+a Delete`). After an action that changes the \
screen, wait_for_idle before the next screenshot. Windows on your screen are tiled; wm_action \
changes the layout (`set-layout monocle` gives the focused window the whole screen).

The user can stop you at any moment with a key; then every call fails saying so. Do not retry: \
tell the user where you are and wait for them. Everything you do is logged for the user.";

#[derive(Clone)]
pub struct Server {
    agent: Arc<str>,
    socket: Option<PathBuf>,
    shots: Arc<AtomicU64>,
    tool_router: ToolRouter<Self>,
}

/// The agent's screen, placed in the compositor's global space.
#[derive(Debug, Clone)]
struct Screen {
    output: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

/// A window as the agent sees it, placed on its screen.
#[derive(Debug, Serialize)]
struct Window {
    id: u64,
    app_id: Option<String>,
    title: Option<String>,
    pid: Option<i32>,
    workspace: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    focused: bool,
    visible: bool,
    floating: bool,
    idle_ms: u64,
}

impl Window {
    fn new(screen: &Screen, w: WindowInfo) -> Window {
        Window {
            id: w.id,
            app_id: w.app_id,
            title: w.title,
            pid: w.pid,
            workspace: w.workspace,
            x: w.x - screen.x,
            y: w.y - screen.y,
            width: w.width,
            height: w.height,
            focused: w.focused,
            visible: w.visible,
            floating: w.floating,
            idle_ms: w.idle_ms,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Button {
    #[default]
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl Button {
    fn code(self) -> u32 {
        match self {
            Button::Left => 0x110,
            Button::Right => 0x111,
            Button::Middle => 0x112,
            Button::Back => 0x113,
            Button::Forward => 0x114,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
struct Empty {}

#[derive(Debug, Deserialize, JsonSchema)]
struct ScreenshotArgs {
    /// A window id from list_windows; without it, the whole screen.
    window: Option<u64>,
    /// Largest image width in pixels; the image is shrunk to fit. Default 1280.
    max_width: Option<u32>,
    /// Largest image height in pixels. Default 1280.
    max_height: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct LaunchArgs {
    /// The program and its arguments, e.g. ["kate", "/tmp/notes.txt"]. No shell is involved.
    command: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PointArgs {
    /// A window id; x and y are then relative to its top-left corner. Without it they are
    /// relative to your screen.
    window: Option<u64>,
    x: f64,
    y: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ClickArgs {
    /// A window id; x and y are then relative to its top-left corner. Without it they are
    /// relative to your screen.
    window: Option<u64>,
    x: f64,
    y: f64,
    /// Default left.
    button: Option<Button>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct DragArgs {
    /// A window id; the points are then relative to its top-left corner.
    window: Option<u64>,
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    /// Default left.
    button: Option<Button>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ScrollArgs {
    /// A window id; x and y are then relative to its top-left corner.
    window: Option<u64>,
    /// Where the pointer is while scrolling.
    x: f64,
    y: f64,
    /// Wheel notches down (negative: up). Default 0.
    dy: Option<f64>,
    /// Wheel notches right (negative: left). Default 0.
    dx: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct KeyArgs {
    /// Keys joined with + are held together; combos separated by spaces are pressed one after
    /// another. Examples: "ctrl+s", "Return", "ctrl+shift+t", "alt+F4", "ctrl+a Delete".
    /// Names are xkb keysym names or ctrl, shift, alt, altgr, super, enter, esc, tab, space,
    /// backspace, delete, up, down, left, right, pageup, pagedown, home, end, F1-F35.
    keys: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct TextArgs {
    /// The text; \n presses Return and \t presses Tab.
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct WindowArgs {
    /// A window id from list_windows.
    window: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ActionArgs {
    /// A layout action in agentwm's config syntax, e.g. "set-layout monocle", "focus-left",
    /// "move-left", "focus-workspace 2", "move-to-workspace 2", "toggle-floating",
    /// "close-window".
    action: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct WaitWindowArgs {
    /// Matches the app id exactly (case ignored), e.g. "org.kde.kate".
    app_id: Option<String>,
    /// Matches when the title contains this (case ignored).
    title: Option<String>,
    /// Matches the window of this process, e.g. the pid launch returned.
    pid: Option<i32>,
    /// Default 10000.
    timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct WaitIdleArgs {
    /// A window id; without it, every shown window on your screen.
    window: Option<u64>,
    /// How long the windows must go without drawing anything new. Default 300.
    quiet_ms: Option<u64>,
    /// Default 10000.
    timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct NotifyArgs {
    /// A short message (up to 300 characters).
    text: String,
}

type ToolResult = Result<String, String>;

fn json<T: Serialize>(value: &T) -> ToolResult {
    serde_json::to_string(value).map_err(|e| e.to_string())
}

fn unexpected(reply: Reply) -> String {
    format!("unexpected reply from agentwm: {reply:?}")
}

#[tool_router]
impl Server {
    pub fn new(agent: String, socket: Option<PathBuf>) -> Server {
        Server {
            agent: agent.into(),
            socket,
            shots: Arc::new(AtomicU64::new(0)),
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "The windows on your screen: id, app_id, title, pid, workspace, position \
                       and size on your screen, whether it has your keyboard focus, whether it \
                       is shown, and idle_ms (time since it last drew something)."
    )]
    async fn list_windows(&self, Parameters(_): Parameters<Empty>) -> ToolResult {
        let (screen, windows) = self.windows().await?;
        let windows: Vec<Window> = windows
            .into_iter()
            .map(|w| Window::new(&screen, w))
            .collect();
        json(&windows)
    }

    #[tool(description = "Your screen: its name and size in logical pixels.")]
    async fn list_outputs(&self, Parameters(_): Parameters<Empty>) -> ToolResult {
        let screen = self.screen().await?;
        json(&[serde_json::json!({
            "name": screen.output,
            "width": screen.width,
            "height": screen.height,
        })])
    }

    #[tool(
        description = "The workspaces on your screen: number, layout, window ids in layout \
                       order, the focused window, and which one is shown."
    )]
    async fn list_workspaces(&self, Parameters(_): Parameters<Empty>) -> ToolResult {
        let screen = self.screen().await?;
        let Reply::Workspaces { workspaces } = self.call(Request::Workspaces).await? else {
            return Err("unexpected reply from agentwm".into());
        };
        let mine: Vec<_> = workspaces
            .into_iter()
            .filter(|w| w.output == screen.output)
            .map(|w| {
                serde_json::json!({
                    "number": w.number,
                    "layout": w.layout,
                    "windows": w.windows,
                    "focused_window": w.focused_window,
                    "shown": w.active,
                })
            })
            .collect();
        json(&mine)
    }

    #[tool(
        description = "A PNG picture of your screen or of one window on it. The reply says how \
                       image pixels map to the coordinates the other tools take."
    )]
    async fn screenshot(
        &self,
        Parameters(args): Parameters<ScreenshotArgs>,
    ) -> Result<CallToolResult, String> {
        let screen = self.screen().await?;
        let window = match args.window {
            Some(id) => Some(self.shown_window(&screen, id).await?),
            None => None,
        };
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = runtime.join(format!(
            "agentwm-mcp-{}-{}.png",
            std::process::id(),
            self.shots.fetch_add(1, Ordering::Relaxed)
        ));
        self.call(Request::Screenshot {
            path: path.clone(),
            output: Some(screen.output.clone()),
        })
        .await?;
        let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string());
        let _ = tokio::fs::remove_file(&path).await;
        let full = Picture::decode_png(&bytes?)?;
        let scale = full.width as f64 / screen.width.max(1) as f64;
        let (picture, what) = match &window {
            Some(w) => (
                full.crop(
                    (w.x as f64 * scale).round() as i64,
                    (w.y as f64 * scale).round() as i64,
                    (w.width as f64 * scale).round() as i64,
                    (w.height as f64 * scale).round() as i64,
                ),
                format!(
                    "Window {} ({}, {:?}), {}x{} logical pixels",
                    w.id,
                    w.app_id.as_deref().unwrap_or("-"),
                    w.title.as_deref().unwrap_or(""),
                    w.width,
                    w.height
                ),
            ),
            None => (
                full,
                format!(
                    "Your screen {}, {}x{} logical pixels",
                    screen.output, screen.width, screen.height
                ),
            ),
        };
        let shrunk = picture.fit(
            args.max_width.unwrap_or(1280).max(16),
            args.max_height.unwrap_or(1280).max(16),
        );
        let per_pixel = picture.width as f64 / shrunk.width.max(1) as f64 / scale;
        let target = match &window {
            Some(w) => format!("pass window={}", w.id),
            None => "pass no window".into(),
        };
        let text = format!(
            "{what}. Image {}x{}: multiply image coordinates by {per_pixel:.3} and {target} to \
             click there.",
            shrunk.width, shrunk.height
        );
        let png = base64::engine::general_purpose::STANDARD.encode(shrunk.encode_png());
        Ok(CallToolResult::success(vec![
            ContentBlock::image(png, "image/png"),
            ContentBlock::text(text),
        ]))
    }

    #[tool(
        description = "Starts a program on your screen and returns its pid. It gets its own \
                       D-Bus session and X11 display, so it never joins a copy the user runs. \
                       Follow with wait_for_window."
    )]
    async fn launch(&self, Parameters(args): Parameters<LaunchArgs>) -> ToolResult {
        match self
            .call(Request::Launch {
                agent: self.agent.to_string(),
                command: args.command,
            })
            .await?
        {
            Reply::Launched { pid } => Ok(format!("started, pid {pid}")),
            other => Err(unexpected(other)),
        }
    }

    #[tool(description = "Clicks once. A click on a window also gives it your keyboard focus.")]
    async fn click(&self, Parameters(args): Parameters<ClickArgs>) -> ToolResult {
        let (x, y) = self.move_to(args.window, args.x, args.y).await?;
        self.press(args.button.unwrap_or_default()).await?;
        Ok(format!("clicked at {x:.0},{y:.0} on your screen"))
    }

    #[tool(description = "Clicks twice quickly, e.g. to open a file or select a word.")]
    async fn double_click(&self, Parameters(args): Parameters<PointArgs>) -> ToolResult {
        let (x, y) = self.move_to(args.window, args.x, args.y).await?;
        self.press(Button::Left).await?;
        tokio::time::sleep(Duration::from_millis(40)).await;
        self.press(Button::Left).await?;
        Ok(format!("double-clicked at {x:.0},{y:.0} on your screen"))
    }

    #[tool(description = "Presses a mouse button at one point, moves to another and lets go.")]
    async fn drag(&self, Parameters(args): Parameters<DragArgs>) -> ToolResult {
        const STEPS: u32 = 12;
        let button = args.button.unwrap_or_default().code();
        let (x0, y0) = self.move_to(args.window, args.from_x, args.from_y).await?;
        let (x1, y1) = (x0 + args.to_x - args.from_x, y0 + args.to_y - args.from_y);
        self.input(SeatEvent::Button {
            button,
            pressed: true,
        })
        .await?;
        for step in 1..=STEPS {
            tokio::time::sleep(Duration::from_millis(16)).await;
            let t = step as f64 / STEPS as f64;
            self.input(SeatEvent::Motion {
                x: x0 + (x1 - x0) * t,
                y: y0 + (y1 - y0) * t,
            })
            .await?;
        }
        self.input(SeatEvent::Button {
            button,
            pressed: false,
        })
        .await?;
        Ok(format!(
            "dragged from {x0:.0},{y0:.0} to {x1:.0},{y1:.0} on your screen"
        ))
    }

    #[tool(description = "Turns the mouse wheel with the pointer at a point.")]
    async fn scroll(&self, Parameters(args): Parameters<ScrollArgs>) -> ToolResult {
        self.move_to(args.window, args.x, args.y).await?;
        let (dx, dy) = (args.dx.unwrap_or(0.0), args.dy.unwrap_or(0.0));
        self.input(SeatEvent::Wheel { dx, dy }).await?;
        Ok("scrolled".into())
    }

    #[tool(description = "Moves the pointer without clicking, e.g. to show a tooltip.")]
    async fn move_pointer(&self, Parameters(args): Parameters<PointArgs>) -> ToolResult {
        let (x, y) = self.move_to(args.window, args.x, args.y).await?;
        Ok(format!("pointer at {x:.0},{y:.0} on your screen"))
    }

    #[tool(description = "Presses keys or shortcuts in the window that has your keyboard focus.")]
    async fn key(&self, Parameters(args): Parameters<KeyArgs>) -> ToolResult {
        for keys in keys::parse(&args.keys)? {
            self.input(SeatEvent::Keys { keys }).await?;
        }
        Ok("pressed".into())
    }

    #[tool(
        description = "Types text into the window that has your keyboard focus, character by \
                       character in the keyboard layout. Fails before typing anything when a \
                       character is not in the layout."
    )]
    async fn type_text(&self, Parameters(args): Parameters<TextArgs>) -> ToolResult {
        let count = args.text.chars().count();
        self.input(SeatEvent::Text { text: args.text }).await?;
        Ok(format!("typed {count} characters"))
    }

    #[tool(description = "Gives a window your keyboard focus and shows its workspace.")]
    async fn focus(&self, Parameters(args): Parameters<WindowArgs>) -> ToolResult {
        self.input(SeatEvent::Focus {
            window: args.window,
        })
        .await?;
        Ok("focused".into())
    }

    #[tool(
        description = "Asks a window to close, as its close button would. The program may ask \
                       about unsaved changes first."
    )]
    async fn close(&self, Parameters(args): Parameters<WindowArgs>) -> ToolResult {
        self.call(Request::AgentClose {
            agent: self.agent.to_string(),
            window: args.window,
        })
        .await?;
        Ok("asked to close".into())
    }

    #[tool(description = "Runs a window manager action on your screen.")]
    async fn wm_action(&self, Parameters(args): Parameters<ActionArgs>) -> ToolResult {
        self.call(Request::AgentAction {
            agent: self.agent.to_string(),
            action: args.action,
        })
        .await?;
        Ok("done".into())
    }

    #[tool(
        description = "Waits until a window on your screen matches every given condition \
                       (app_id, title, pid) and returns it."
    )]
    async fn wait_for_window(&self, Parameters(args): Parameters<WaitWindowArgs>) -> ToolResult {
        let timeout = Duration::from_millis(args.timeout_ms.unwrap_or(10_000));
        let start = Instant::now();
        let app_id = args.app_id.map(|a| a.to_lowercase());
        let title = args.title.map(|t| t.to_lowercase());
        loop {
            let (screen, windows) = self.windows().await?;
            let found = windows.into_iter().find(|w| {
                w.width > 0
                    && app_id
                        .as_ref()
                        .is_none_or(|a| w.app_id.as_ref().is_some_and(|id| id.to_lowercase() == *a))
                    && title.as_ref().is_none_or(|t| {
                        w.title
                            .as_ref()
                            .is_some_and(|s| s.to_lowercase().contains(t))
                    })
                    && args.pid.is_none_or(|p| w.pid == Some(p))
            });
            if let Some(w) = found {
                return json(&Window::new(&screen, w));
            }
            if start.elapsed() >= timeout {
                return Err(format!("no such window after {} ms", timeout.as_millis()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    #[tool(
        description = "Waits until a window (or every shown window on your screen) has drawn \
                       nothing new for quiet_ms, e.g. after a click, before a screenshot. A \
                       blinking text cursor redraws about twice a second, so keep quiet_ms \
                       under 500."
    )]
    async fn wait_for_idle(&self, Parameters(args): Parameters<WaitIdleArgs>) -> ToolResult {
        let quiet = args.quiet_ms.unwrap_or(300);
        let timeout = Duration::from_millis(args.timeout_ms.unwrap_or(10_000));
        let start = Instant::now();
        loop {
            let (_, windows) = self.windows().await?;
            let watched: Vec<&WindowInfo> = windows
                .iter()
                .filter(|w| match args.window {
                    Some(id) => w.id == id,
                    None => w.visible,
                })
                .collect();
            if args.window.is_some() && watched.is_empty() {
                return Err(format!(
                    "no window {} on your screen",
                    args.window.unwrap_or(0)
                ));
            }
            if watched.iter().all(|w| w.idle_ms >= quiet) {
                return Ok(format!("idle after {} ms", start.elapsed().as_millis()));
            }
            if start.elapsed() >= timeout {
                return Err(format!("still drawing after {} ms", timeout.as_millis()));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    #[tool(
        description = "Shows the user a short message on their screen, e.g. when a task is \
                       done or you need them."
    )]
    async fn notify_user(&self, Parameters(args): Parameters<NotifyArgs>) -> ToolResult {
        self.call(Request::AgentNotify {
            agent: self.agent.to_string(),
            text: args.text,
        })
        .await?;
        Ok("shown".into())
    }
}

impl Server {
    async fn call(&self, request: Request) -> Result<Reply, String> {
        let socket = self.socket.clone();
        let reply = tokio::task::spawn_blocking(move || {
            let socket = match socket {
                Some(socket) => socket,
                None => find_socket()?,
            };
            agentwm_ipc::send(&socket, &request).map_err(|e| format!("cannot reach agentwm: {e}"))
        })
        .await
        .map_err(|e| e.to_string())??;
        match reply {
            Reply::Error { message } => Err(message),
            reply => Ok(reply),
        }
    }

    async fn input(&self, event: SeatEvent) -> Result<(), String> {
        self.call(Request::AgentInput {
            agent: self.agent.to_string(),
            event,
        })
        .await
        .map(drop)
    }

    async fn press(&self, button: Button) -> Result<(), String> {
        for pressed in [true, false] {
            self.input(SeatEvent::Button {
                button: button.code(),
                pressed,
            })
            .await?;
        }
        Ok(())
    }

    async fn screen(&self) -> Result<Screen, String> {
        let Reply::Agents { agents } = self.call(Request::Agents).await? else {
            return Err("unexpected reply from agentwm".into());
        };
        let me = agents
            .into_iter()
            .find(|a| *a.name == *self.agent)
            .ok_or_else(|| {
                format!(
                    "agentwm has no agent named {:?}; add it to [agents] names in its config \
                     and restart agentwm",
                    self.agent
                )
            })?;
        if me.stopped {
            return Err(
                "the user stopped you with the stop key; nothing you ask is done until they \
                 press it again"
                    .into(),
            );
        }
        let Reply::Outputs { outputs } = self.call(Request::Outputs).await? else {
            return Err("unexpected reply from agentwm".into());
        };
        let output = outputs
            .into_iter()
            .find(|o| o.name == me.output)
            .ok_or_else(|| format!("agentwm has no screen {}", me.output))?;
        Ok(Screen {
            output: me.output,
            x: output.x,
            y: output.y,
            width: me.width,
            height: me.height,
        })
    }

    async fn windows(&self) -> Result<(Screen, Vec<WindowInfo>), String> {
        let screen = self.screen().await?;
        let Reply::Windows { windows } = self.call(Request::Windows).await? else {
            return Err("unexpected reply from agentwm".into());
        };
        let mine = windows
            .into_iter()
            .filter(|w| w.output == screen.output)
            .collect();
        Ok((screen, mine))
    }

    /// A window on the agent's screen in screen coordinates, brought into view first.
    async fn shown_window(&self, screen: &Screen, id: u64) -> Result<Window, String> {
        let find = |windows: Vec<WindowInfo>| {
            windows
                .into_iter()
                .find(|w| w.id == id)
                .ok_or_else(|| format!("no window {id} on your screen; see list_windows"))
        };
        let mut window = find(self.windows().await?.1)?;
        if !window.visible {
            self.input(SeatEvent::Focus { window: id }).await?;
            window = find(self.windows().await?.1)?;
        }
        Ok(Window::new(screen, window))
    }

    /// Moves the pointer to a point given relative to a window or the screen, and returns it
    /// in screen coordinates.
    async fn move_to(&self, window: Option<u64>, x: f64, y: f64) -> Result<(f64, f64), String> {
        let (x, y) = match window {
            Some(id) => {
                let screen = self.screen().await?;
                let w = self.shown_window(&screen, id).await?;
                (w.x as f64 + x, w.y as f64 + y)
            }
            None => (x, y),
        };
        self.input(SeatEvent::Motion { x, y }).await?;
        Ok((x, y))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("agentwm", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::CallToolResponse, rmcp::ErrorData> {
        let tool = request.name.to_string();
        let args = request.arguments.clone();
        let context = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        let response = self.tool_router.call(context).await;
        let (ok, result) = match &response {
            Ok(rmcp::model::CallToolResponse::Complete(r)) => (
                r.is_error != Some(true),
                r.content
                    .iter()
                    .filter_map(|c| match c {
                        ContentBlock::Text(t) => Some(t.text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            Ok(_) => (true, String::new()),
            Err(e) => (false, e.message.to_string()),
        };
        let entry = agentwm_agent::entry_for(&tool, args.as_ref(), ok, &result);
        let _ = self
            .call(Request::RecordAgentAction {
                agent: self.agent.to_string(),
                entry,
            })
            .await;
        response
    }
}
