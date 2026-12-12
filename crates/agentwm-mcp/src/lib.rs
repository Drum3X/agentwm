//! `agentwm mcp --agent NAME`: the stdio MCP server through which one agent works on its own
//! agentwm screen. It talks to the compositor over the `agentwm msg` socket and sees only the
//! agent's screen; the user's windows come with the permissions of a later stage.

mod a11y;
mod keys;
mod picture;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use agentwm_ipc::{Reply, Request, SeatEvent, UserOp, WindowInfo};
use base64::Engine;
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
};
use serde::{Deserialize, Serialize};

use crate::picture::{Picture, Region};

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

/// How long a tool on the user's desktop waits for the user to answer.
const ASK_WAIT: Duration = Duration::from_secs(110);

const INSTRUCTIONS: &str = "\
You have a screen of your own in agentwm, with your own mouse pointer and keyboard. The user \
keeps working on their own screens meanwhile and does not see yours unless they open its \
preview. Their own desktop (screens, workspaces, windows) is reachable only through the user_* \
tools, and only after the user says yes to a question on their screen; the tool waits for the \
answer. Use them only when the user asked for something on their desktop, and say why in \
reason. In their windows, user_ui_tree and user_find_element read the tree and user_input \
clicks and types; element_action works on those elements too. When a step needs the user \
themselves (a password, a payment, a captcha), use hand_over and wait.

Start programs with launch, then wait_for_window. Look with screenshot; after an \
action, screen_changes shows only what changed since your last look, which costs far less. \
events tells what happened on your screen (windows opened or closed, focus, workspaces) and \
can wait for the next change instead of asking again and again. \
Coordinates are logical pixels: relative to a window's top-left corner when you pass its id \
as `window`, otherwise relative to your screen. A screenshot says how its pixels map to those \
coordinates. Type text with type_text (any character of the keyboard layout, Turkish \
included) and press shortcuts with key (`ctrl+s`, `alt+F4`, `ctrl+a Delete`). After an action that changes the \
screen, wait_for_idle before the next screenshot. Windows on your screen are tiled; wm_action \
changes the layout (`set-layout monocle` gives the focused window the whole screen).

Most programs also describe themselves: ui_tree lists a window's buttons, menus and text \
fields with their names and places, often cheaper and more exact than a screenshot. Act on an \
element with element_action (its main action, a named one, or `focus`), or click the middle \
of its place; inside open menus prefer element_action. find_element and wait_for_element \
search by name, role or text. Icon buttons often have no name: use a screenshot for those.

The user can stop you at any moment with a key; then every call fails saying so. Do not retry: \
tell the user where you are and wait for them. Everything you do is logged for the user.";

type A11yCache = Arc<tokio::sync::Mutex<Option<(String, Arc<a11y::Bus>)>>>;

/// Outlines by window id, whether it is the user's, and the element they were under.
type Trees = HashMap<(u64, bool, Option<u64>), Vec<String>>;

#[derive(Clone)]
pub struct Server {
    agent: Arc<str>,
    socket: Option<PathBuf>,
    shots: Arc<AtomicU64>,
    /// Whether agentwm has been told which agent this process speaks for.
    hello: Arc<std::sync::atomic::AtomicBool>,
    /// The accessibility bus, with the session address it was found through.
    a11y: A11yCache,
    /// The accessibility bus of the user's session, likewise.
    user_a11y: A11yCache,
    elements: Arc<std::sync::Mutex<Elements>>,
    /// Events from agentwm not yet handed to the agent.
    feed: Arc<EventFeed>,
    /// The last outline the agent saw of each window (and element), for `changes`.
    trees: Arc<std::sync::Mutex<Trees>>,
    /// The last picture of the agent's screen, which screen_changes compares against.
    last_look: Arc<std::sync::Mutex<Option<(String, Picture)>>>,
    tool_router: ToolRouter<Self>,
}

/// Events read from agentwm in the background, waiting for the `events` tool.
#[derive(Default)]
struct EventFeed {
    queue: std::sync::Mutex<std::collections::VecDeque<agentwm_ipc::EventLine>>,
    arrived: tokio::sync::Notify,
    started: std::sync::atomic::AtomicBool,
}

/// Events kept for the agent at most; older ones are dropped.
const MAX_EVENTS: usize = 1000;

/// Which part of a window's tree to show, and whether only its changes.
struct Show {
    element: Option<u64>,
    max: usize,
    changes: bool,
}

/// Short ids for the accessibility elements the agent has seen; an element keeps its id.
#[derive(Default)]
struct Elements {
    ids: HashMap<a11y::Ref, u64>,
    seen: HashMap<u64, Seen>,
}

/// An element as last shown to the agent: in which window, and where in it.
#[derive(Clone)]
struct Seen {
    r: a11y::Ref,
    window: u64,
    /// In a window of the user's, read through their session.
    user: bool,
    rect: Option<(i32, i32, i32, i32)>,
}

impl Elements {
    fn id(&mut self, n: &a11y::Node, window: u64, user: bool) -> u64 {
        let Some(r) = n.r.as_ref() else {
            return 0;
        };
        let next = self.ids.len() as u64 + 1;
        let id = *self.ids.entry(r.clone()).or_insert(next);
        self.seen.insert(
            id,
            Seen {
                r: r.clone(),
                window,
                user,
                rect: n.rect,
            },
        );
        id
    }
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
struct ChangesArgs {
    /// Largest width of each image in pixels; bigger parts are shrunk to fit. Default 1280.
    max_width: Option<u32>,
    /// Largest height of each image in pixels. Default 1280.
    max_height: Option<u32>,
}

/// More changed parts than this come back as one picture around all of them.
const MAX_CHANGES: usize = 6;

#[derive(Debug, Deserialize, JsonSchema)]
struct ReasonArgs {
    /// Why you need it, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserTreeArgs {
    /// A window id from user_desktop.
    window: u64,
    /// An element id from an earlier answer: show only the part under it.
    element: Option<u64>,
    /// Most lines in the answer. Default 300.
    max_lines: Option<usize>,
    /// Only what changed since your last look at this window (and element), like ui_tree's.
    changes: Option<bool>,
    /// Why you need it, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserFindArgs {
    /// A window id from user_desktop.
    window: u64,
    /// Part of the element's name or description (case ignored).
    name: Option<String>,
    /// Its role, e.g. "push button", "menu item", "text".
    role: Option<String>,
    /// Part of the text it shows or holds.
    text: Option<String>,
    /// Why you need it, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserScreenshotArgs {
    /// A screen name from user_desktop; the focused screen by default.
    screen: Option<String>,
    /// One of the user's windows instead (it has to be shown): asks to see that app only.
    window: Option<u64>,
    /// Why you need it, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserInputArgs {
    /// The user's window, by its id from user_desktop.
    window: u64,
    /// click, double_click, move, type, key or scroll.
    action: String,
    x: Option<f64>,
    y: Option<f64>,
    /// For click: left (default), right, middle, back or forward.
    button: Option<Button>,
    /// For type.
    text: Option<String>,
    /// For key, e.g. "ctrl+s" or "ctrl+a Delete".
    keys: Option<String>,
    /// For scroll: notches, positive is right.
    dx: Option<f64>,
    /// For scroll: notches, positive is down.
    dy: Option<f64>,
    /// Why, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct HandOverArgs {
    /// What the user should do, in a sentence or two.
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserActionArgs {
    action: String,
    /// Why, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserWindowArgs {
    window: u64,
    /// "focus" or "close".
    action: String,
    /// Why, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserLaunchArgs {
    /// The program and its arguments; no shell is involved.
    command: Vec<String>,
    /// Why, shown to the user when they are asked.
    reason: Option<String>,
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
struct EventsArgs {
    /// When nothing happened yet, wait up to this long for something. Default 0, at most
    /// 60000.
    wait_ms: Option<u64>,
    /// Only these kinds: window-opened, window-closed, title-changed, window-moved,
    /// focus-changed, workspace-shown. Others are dropped.
    kinds: Option<Vec<String>>,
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
struct ChooseFileArgs {
    /// The full path of the file to open or to save as, e.g. "~/notes/today.txt".
    path: String,
    /// The file window's id from list_windows; by default the newest window on your
    /// screen.
    window: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ClipboardArgs {
    /// Text to put on the clipboard; leave out to read it.
    text: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserClipboardArgs {
    /// Text to put on the user's clipboard; leave out to read it.
    text: Option<String>,
    /// Why you need it, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SendNotificationArgs {
    /// The title line.
    summary: String,
    /// More text under it.
    body: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserNotificationsArgs {
    /// How many of the latest. Default 20, at most 50.
    limit: Option<usize>,
    /// Why you need it, shown to the user when they are asked.
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct NotifyArgs {
    /// A short message (up to 300 characters).
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct TreeArgs {
    /// A window id from list_windows.
    window: u64,
    /// An element id from an earlier answer: show only the part under it.
    element: Option<u64>,
    /// Most lines in the answer. Default 300.
    max_lines: Option<usize>,
    /// Only what changed since your last look at this window (and element): new, changed
    /// and gone elements. Much shorter than the whole tree after a small action.
    changes: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct FindArgs {
    /// A window id from list_windows.
    window: u64,
    /// Part of the element's name or description, e.g. "Save" (case ignored).
    name: Option<String>,
    /// Its role, e.g. "push button", "menu item", "text", "check box", "page tab".
    role: Option<String>,
    /// Part of the text it shows or holds (text fields, labels).
    text: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ElementArgs {
    /// An element id from ui_tree or find_element.
    element: u64,
    /// One of the element's actions as listed, e.g. "Press", "Toggle", "SetFocus"; or
    /// "focus" to give it keyboard focus. Default: its main action, what a click would do.
    action: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct WaitElementArgs {
    /// A window id from list_windows.
    window: u64,
    /// Part of the element's name (case ignored).
    name: Option<String>,
    /// Its role, e.g. "push button".
    role: Option<String>,
    /// Part of the text it shows.
    text: Option<String>,
    /// Wait until no such element is shown any more, e.g. a progress dialog.
    gone: Option<bool>,
    /// Default 10000.
    timeout_ms: Option<u64>,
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
            hello: Default::default(),
            a11y: Arc::default(),
            user_a11y: Arc::default(),
            elements: Arc::default(),
            trees: Arc::default(),
            feed: Arc::default(),
            last_look: Arc::default(),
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
        let full = self.look(&screen).await?;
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
        description = "What changed on your screen since your last screenshot or screen_changes: \
                       only the changed parts, each as a small PNG with its place, so checking \
                       the result of an action costs far less than a new screenshot. The first \
                       call, or a change of most of the screen, gives the whole screen."
    )]
    async fn screen_changes(
        &self,
        Parameters(args): Parameters<ChangesArgs>,
    ) -> Result<CallToolResult, String> {
        let screen = self.screen().await?;
        let before = self
            .last_look
            .lock()
            .unwrap()
            .take()
            .filter(|(output, _)| *output == screen.output)
            .map(|(_, picture)| picture);
        let now = self.look(&screen).await?;
        let scale = now.width as f64 / screen.width.max(1) as f64;
        let (max_width, max_height) = (
            args.max_width.unwrap_or(1280).max(16),
            args.max_height.unwrap_or(1280).max(16),
        );
        let whole = Region {
            x: 0,
            y: 0,
            width: now.width,
            height: now.height,
        };
        let mut regions = match &before {
            Some(before) => picture::changes(before, &now, (16.0 * scale).round() as u32),
            None => vec![whole],
        };
        if regions.is_empty() {
            return Ok(CallToolResult::success(vec![ContentBlock::text(
                "Nothing changed on your screen since your last look.",
            )]));
        }
        if regions.len() > MAX_CHANGES {
            let all = regions.iter().fold(regions[0], |a, r| a.union(r));
            regions = vec![all];
        }
        let changed: u64 = regions.iter().map(Region::area).sum();
        if before.is_none() || changed * 10 > whole.area() * 6 {
            regions = vec![whole];
        }
        let (_, windows) = self.windows().await?;
        let windows: Vec<Window> = windows
            .into_iter()
            .map(|w| Window::new(&screen, w))
            .filter(|w| w.visible)
            .collect();
        let mut content = Vec::new();
        let mut notes = vec![if before.is_none() {
            "No earlier look at this screen: here is all of it.".to_string()
        } else if regions == [whole] {
            "Most of your screen changed: here is all of it.".to_string()
        } else {
            format!(
                "{} part(s) of your screen changed; the rest is as you last saw it.",
                regions.len()
            )
        }];
        for (i, region) in regions.iter().enumerate() {
            let shrunk = now
                .crop(
                    region.x as i64,
                    region.y as i64,
                    region.width as i64,
                    region.height as i64,
                )
                .fit(max_width, max_height);
            let (x, y) = (region.x as f64 / scale, region.y as f64 / scale);
            let (width, height) = (region.width as f64 / scale, region.height as f64 / scale);
            let per_pixel = region.width as f64 / shrunk.width.max(1) as f64 / scale;
            let inside: Vec<String> = windows
                .iter()
                .filter(|w| {
                    (w.x as f64) < x + width
                        && x < (w.x + w.width) as f64
                        && (w.y as f64) < y + height
                        && y < (w.y + w.height) as f64
                })
                .map(|w| format!("{} ({})", w.id, w.app_id.as_deref().unwrap_or("-")))
                .collect();
            notes.push(format!(
                "Image {}: x={x:.0} y={y:.0} width={width:.0} height={height:.0} on your \
                 screen{}. Image {}x{}: screen x = {x:.0} + image x * {per_pixel:.3}, likewise \
                 y; pass no window to click there.",
                i + 1,
                if inside.is_empty() {
                    String::new()
                } else {
                    format!(", over window {}", inside.join(", "))
                },
                shrunk.width,
                shrunk.height,
            ));
            let png = base64::engine::general_purpose::STANDARD.encode(shrunk.encode_png());
            content.push(ContentBlock::image(png, "image/png"));
        }
        content.push(ContentBlock::text(notes.join("\n")));
        Ok(CallToolResult::success(content))
    }

    #[tool(
        description = "What happened on your screen since your last call (or your first tool \
                       call): windows opened and closed, titles changed, windows moved to \
                       another workspace, focus changes, workspaces shown. With wait_ms it \
                       waits for the next one, e.g. for a window or a dialog to appear, instead \
                       of calling list_windows again and again."
    )]
    async fn events(&self, Parameters(args): Parameters<EventsArgs>) -> ToolResult {
        let screen = self.screen().await?;
        let wait = Duration::from_millis(args.wait_ms.unwrap_or(0).min(60_000));
        let deadline = Instant::now() + wait;
        loop {
            let notified = self.feed.arrived.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let lines: Vec<agentwm_ipc::EventLine> =
                self.feed.queue.lock().unwrap().drain(..).collect();
            let got: Vec<serde_json::Value> = lines
                .into_iter()
                .filter(|l| l.event.output() == screen.output)
                .filter_map(|l| {
                    let mut value = serde_json::to_value(&l).ok()?;
                    let kind = value["event"].as_str().unwrap_or_default().to_string();
                    if args.kinds.as_ref().is_some_and(|k| !k.contains(&kind)) {
                        return None;
                    }
                    if let agentwm_ipc::Event::WindowOpened { window } = l.event {
                        value["window"] =
                            serde_json::to_value(Window::new(&screen, window)).ok()?;
                    }
                    if let Some(map) = value.as_object_mut() {
                        map.remove("output");
                    }
                    Some(value)
                })
                .collect();
            if !got.is_empty() {
                return json(&got);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok("[] (nothing happened on your screen)".into());
            }
            let _ = tokio::time::timeout(left, notified).await;
        }
    }

    #[tool(
        description = "The user's own desktop: their screens, workspaces and windows. The first \
                       time, the user is asked on screen and this waits for their answer; say \
                       why in reason."
    )]
    async fn user_desktop(&self, Parameters(args): Parameters<ReasonArgs>) -> ToolResult {
        match self.on_user_desktop(UserOp::Desktop, args.reason).await? {
            Reply::Desktop {
                outputs,
                workspaces,
                windows,
            } => json(&serde_json::json!({
                "screens": outputs,
                "workspaces": workspaces,
                "windows": windows,
            })),
            other => Err(unexpected(other)),
        }
    }

    #[tool(
        description = "A PNG picture of one of the user's screens (the focused one by default). \
                       Asks the user first, like user_desktop."
    )]
    async fn user_screenshot(
        &self,
        Parameters(args): Parameters<UserScreenshotArgs>,
    ) -> Result<CallToolResult, String> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = runtime.join(format!(
            "agentwm-mcp-{}-{}.png",
            std::process::id(),
            self.shots.fetch_add(1, Ordering::Relaxed)
        ));
        let op = UserOp::Screenshot {
            path: path.clone(),
            output: args.screen.clone(),
            window: args.window,
        };
        let done = self.on_user_desktop(op, args.reason).await;
        let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string());
        let _ = tokio::fs::remove_file(&path).await;
        let full = Picture::decode_png(&bytes?)?;
        let (picture, what, scale) = match done? {
            Reply::Desktop {
                outputs, windows, ..
            } if !windows.is_empty() && !outputs.is_empty() => {
                let (w, o) = (&windows[0], &outputs[0]);
                let scale = full.width as f64 / o.width.max(1) as f64;
                let cut = full.crop(
                    (w.x as f64 * scale).round() as i64,
                    (w.y as f64 * scale).round() as i64,
                    (w.width as f64 * scale).round() as i64,
                    (w.height as f64 * scale).round() as i64,
                );
                let what = format!(
                    "The user's window {} ({}, {:?}), {}x{} logical pixels",
                    w.id,
                    w.app_id.as_deref().unwrap_or("-"),
                    w.title.as_deref().unwrap_or(""),
                    w.width,
                    w.height
                );
                (cut, what, Some(scale))
            }
            _ => {
                let what = format!(
                    "The user's screen {}",
                    args.screen.as_deref().unwrap_or("(focused)")
                );
                (full, what, None)
            }
        };
        let shrunk = picture.fit(1600, 1600);
        let what = match scale {
            Some(scale) => format!(
                "{what}. Multiply image coordinates by {:.3} for the x and y of user_input",
                picture.width as f64 / shrunk.width.max(1) as f64 / scale
            ),
            None => what,
        };
        let png = base64::engine::general_purpose::STANDARD.encode(shrunk.encode_png());
        Ok(CallToolResult::success(vec![
            ContentBlock::image(png, "image/png"),
            ContentBlock::text(format!("{what}, image {}x{}.", shrunk.width, shrunk.height)),
        ]))
    }

    #[tool(
        description = "Shows the accessibility tree of one of the user's windows, like ui_tree. \
                       Asks the user first, for that app. Act on its elements with \
                       element_action (which asks to touch that app)."
    )]
    async fn user_ui_tree(&self, Parameters(args): Parameters<UserTreeArgs>) -> ToolResult {
        let max = args.max_lines.unwrap_or(300).clamp(10, 2000);
        let (title, root, popups) = self
            .user_window_tree(args.window, max * 4, args.reason)
            .await?;
        self.outline(
            args.window,
            true,
            &title,
            root,
            &popups,
            Show {
                element: args.element,
                max,
                changes: args.changes.unwrap_or(false),
            },
        )
    }

    #[tool(
        description = "Finds elements in one of the user's windows by name, role or text, like \
                       find_element. Asks the user first, for that app."
    )]
    async fn user_find_element(&self, Parameters(args): Parameters<UserFindArgs>) -> ToolResult {
        let query = a11y::Query {
            name: args.name,
            role: args.role,
            text: args.text,
        };
        if query.is_empty() {
            return Err("give at least one of name, role or text".into());
        }
        let (_, root, popups) = self
            .user_window_tree(args.window, 2000, args.reason)
            .await?;
        let lines = self.hits(args.window, true, &query, &root, &popups);
        if lines.is_empty() {
            return Ok("no such element is shown; see user_ui_tree".into());
        }
        Ok(lines.join("\n"))
    }

    #[tool(
        description = "Clicks, types, presses keys or scrolls in one of the user's windows, \
                       through their own pointer and keyboard (the window is focused and shown \
                       first, and framed in your colour while you work). action is click, \
                       double_click, move, type (text), key (keys, as for key) or scroll (dx, \
                       dy notches); x and y are logical pixels relative to the window. Asks the \
                       user first, for that app."
    )]
    async fn user_input(&self, Parameters(args): Parameters<UserInputArgs>) -> ToolResult {
        let at = |args: &UserInputArgs| -> Result<SeatEvent, String> {
            match (args.x, args.y) {
                (Some(x), Some(y)) => Ok(SeatEvent::Motion { x, y }),
                _ => Err(format!("{} needs x and y", args.action)),
            }
        };
        let button = args.button.unwrap_or_default().code();
        let click = [
            SeatEvent::Button {
                button,
                pressed: true,
            },
            SeatEvent::Button {
                button,
                pressed: false,
            },
        ];
        let events: Vec<SeatEvent> = match args.action.as_str() {
            "click" => std::iter::once(at(&args)?).chain(click.clone()).collect(),
            "double_click" => std::iter::once(at(&args)?)
                .chain(click.clone())
                .chain(click)
                .collect(),
            "move" => vec![at(&args)?],
            "type" => vec![SeatEvent::Text {
                text: args.text.clone().ok_or("type needs text")?,
            }],
            "key" => keys::parse(args.keys.as_deref().ok_or("key needs keys")?)?
                .into_iter()
                .map(|keys| SeatEvent::Keys { keys })
                .collect(),
            "scroll" => {
                let mut events: Vec<SeatEvent> = at(&args).into_iter().collect();
                events.push(SeatEvent::Wheel {
                    dx: args.dx.unwrap_or(0.0),
                    dy: args.dy.unwrap_or(0.0),
                });
                events
            }
            other => return Err(format!("unknown action {other:?}")),
        };
        let op = UserOp::Input {
            window: args.window,
            events,
        };
        self.on_user_desktop(op, args.reason).await?;
        Ok(format!("done in the user's window {}", args.window))
    }

    #[tool(
        description = "Asks the user to do a step themselves that you should not (type a \
                       password, confirm a payment, solve a captcha), shown on their screen \
                       until they say it is done or that they will not; waits up to 10 minutes. \
                       Needs no permission."
    )]
    async fn hand_over(&self, Parameters(args): Parameters<HandOverArgs>) -> ToolResult {
        self.on_user_desktop(UserOp::HandOver { text: args.text }, None)
            .await?;
        Ok("the user says it is done".into())
    }

    #[tool(
        description = "Runs a window manager action on the user's desktop, in config syntax: \
                       `focus-workspace 2`, `move-to-workspace 3`, `set-layout master`, \
                       `toggle-floating`, `focus-left`, `close-window` (acts on the focused \
                       window; focus one first with user_window). Asks the user first."
    )]
    async fn user_action(&self, Parameters(args): Parameters<UserActionArgs>) -> ToolResult {
        let op = UserOp::Action {
            action: args.action,
        };
        self.on_user_desktop(op, args.reason).await?;
        Ok("done".into())
    }

    #[tool(
        description = "Focuses (switching to its workspace) or closes one of the user's windows, \
                       by its id from user_desktop. Asks the user first."
    )]
    async fn user_window(&self, Parameters(args): Parameters<UserWindowArgs>) -> ToolResult {
        let op = match args.action.as_str() {
            "focus" => UserOp::Focus {
                window: args.window,
            },
            "close" => UserOp::Close {
                window: args.window,
            },
            other => return Err(format!("action is \"focus\" or \"close\", not {other:?}")),
        };
        self.on_user_desktop(op, args.reason).await?;
        Ok("done".into())
    }

    #[tool(
        description = "Starts a program on the user's own focused screen, as their key bindings \
                       would (it is theirs, not on your screen). Asks the user first."
    )]
    async fn user_launch(&self, Parameters(args): Parameters<UserLaunchArgs>) -> ToolResult {
        let op = UserOp::Launch {
            command: args.command,
        };
        self.on_user_desktop(op, args.reason).await?;
        Ok("started".into())
    }

    #[tool(
        description = "Starts a program on your screen and returns its pid. It gets its own \
                       D-Bus session and X11 display, so it never joins a copy the user runs. \
                       Says so when the program exits within a second (a copy already on your \
                       screen may have taken over). \
                       Follow with wait_for_window."
    )]
    async fn launch(&self, Parameters(args): Parameters<LaunchArgs>) -> ToolResult {
        // Programs look at this once, when they start.
        if let Ok(session) = self.session_bus().await {
            let _ = a11y::enable(&session).await;
        }
        match self
            .call(Request::Launch {
                agent: self.agent.to_string(),
                command: args.command,
            })
            .await?
        {
            Reply::Launched { pid } => {
                let start = Instant::now();
                while start.elapsed() < EARLY_EXIT {
                    if !running(pid) {
                        let (_, windows) = self.windows().await?;
                        let others: Vec<String> = windows
                            .iter()
                            .map(|w| format!("{} ({})", w.id, w.app_id.as_deref().unwrap_or("?")))
                            .collect();
                        return Ok(format!(
                            "started pid {pid}, but it exited within a second. It may have \
                             failed, or handed the request to a copy already running on your \
                             screen (windows now: {}); single-copy programs then need an \
                             option such as --new-window",
                            if others.is_empty() {
                                "none".into()
                            } else {
                                others.join(", ")
                            }
                        ));
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Ok(format!("started, pid {pid}"))
            }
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

    #[tool(
        description = "Your own clipboard, which the programs on your screen copy to and paste \
                       from: without text, answers what is on it; with text, puts that on it \
                       (then paste with key ctrl+v). Text only."
    )]
    async fn clipboard(&self, Parameters(args): Parameters<ClipboardArgs>) -> ToolResult {
        self.screen().await?;
        let writing = args.text.is_some();
        match self
            .call(Request::AgentClipboard {
                agent: self.agent.to_string(),
                text: args.text,
            })
            .await?
        {
            Reply::Clipboard { .. } if writing => Ok("copied".into()),
            Reply::Clipboard { text } => Ok(text),
            other => Err(unexpected(other)),
        }
    }

    #[tool(
        description = "The user's clipboard: without text, answers what they copied; with \
                       text, puts that on it for them to paste. Asks the user first, like \
                       user_desktop; reading and writing are asked for separately."
    )]
    async fn user_clipboard(&self, Parameters(args): Parameters<UserClipboardArgs>) -> ToolResult {
        let writing = args.text.is_some();
        match self
            .on_user_desktop(UserOp::Clipboard { text: args.text }, args.reason)
            .await?
        {
            Reply::Clipboard { .. } if writing => Ok("copied to the user's clipboard".into()),
            Reply::Clipboard { text } => Ok(text),
            other => Err(unexpected(other)),
        }
    }

    #[tool(
        description = "Answers an open or save window (file chooser) of a program on your \
                       screen with a path, without clicking through its folders: types the \
                       path into it and confirms (made for GTK, Qt and KDE file windows; \
                       tested with GTK's; if one stays open, look with screenshot). \
                       Then the program opens or saves that file."
    )]
    async fn choose_file(&self, Parameters(args): Parameters<ChooseFileArgs>) -> ToolResult {
        self.screen().await?;
        let path = match args.path.strip_prefix("~/") {
            Some(rest) => std::env::var("HOME").map_err(|e| e.to_string())? + "/" + rest,
            None => args.path.clone(),
        };
        if !path.starts_with('/') {
            return Err("give the full path, starting with / or ~/".into());
        }
        let (_, windows) = self.windows().await?;
        let dialog = match args.window {
            Some(id) => windows.iter().find(|w| w.id == id),
            // A file window is the newest one: ids only grow.
            None => windows.iter().filter(|w| w.visible).max_by_key(|w| w.id),
        }
        .ok_or("no such window on your screen; pass the file window's id from list_windows")?
        .id;
        self.input(SeatEvent::Focus { window: dialog }).await?;
        // Ctrl+L opens the typed location in GTK's window and focuses it in KDE's; Ctrl+A then
        // replaces whatever name is there.
        for keys in [
            vec!["Control_L".into(), "l".into()],
            vec!["Control_L".into(), "a".into()],
        ] {
            self.input(SeatEvent::Keys { keys }).await?;
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        self.input(SeatEvent::Text { text: path.clone() }).await?;
        tokio::time::sleep(Duration::from_millis(150)).await;
        // GTK's first Enter may only take its completion; a second one, sent only while the
        // window is still open, confirms.
        for _ in 0..2 {
            self.input(SeatEvent::Keys {
                keys: vec!["Return".into()],
            })
            .await?;
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(2500) {
                let (_, windows) = self.windows().await?;
                if !windows.iter().any(|w| w.id == dialog) {
                    return Ok(format!("chose {path}; the file window closed"));
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }

        Err(format!(
            "typed {path} and pressed Enter, but window {dialog} is still open: it may ask \
             something (overwrite?) or the path may not exist; look with screenshot"
        ))
    }

    #[tool(
        description = "Sends the user a desktop notification, which stays in their notification \
                       list (notify_user only shows a banner for a moment). It comes from \
                       \"agentwm: <your name>\"."
    )]
    async fn send_notification(
        &self,
        Parameters(args): Parameters<SendNotificationArgs>,
    ) -> ToolResult {
        self.screen().await?;
        self.call(Request::AgentNotification {
            agent: self.agent.to_string(),
            summary: args.summary,
            body: args.body.unwrap_or_default(),
        })
        .await?;
        Ok("sent".into())
    }

    #[tool(
        description = "The latest notifications programs sent the user (app, summary, body, \
                       time), oldest first. Asks the user first, like user_desktop."
    )]
    async fn user_notifications(
        &self,
        Parameters(args): Parameters<UserNotificationsArgs>,
    ) -> ToolResult {
        let op = UserOp::Notifications {
            limit: args.limit.unwrap_or(20).clamp(1, 50),
        };
        match self.on_user_desktop(op, args.reason).await? {
            Reply::Notifications { notifications } => json(&notifications),
            other => Err(unexpected(other)),
        }
    }

    #[tool(
        description = "The buttons, menus, text fields and other elements shown in a window, \
                       from its accessibility tree, one per line: [id] role \"name\" x,y \
                       widthxheight, state, (actions), = \"text\". Positions are relative to \
                       the window, like click's. Press elements with element_action instead \
                       of guessing coordinates. After an action, changes=true answers only \
                       what changed since your last look. Programs without a tree (games, some \
                       Electron apps) need screenshot."
    )]
    async fn ui_tree(&self, Parameters(args): Parameters<TreeArgs>) -> ToolResult {
        let max = args.max_lines.unwrap_or(300).clamp(10, 2000);
        let (window, root, popups) = self.window_tree(args.window, max * 4).await?;
        let title = window.title.clone().unwrap_or_default();
        self.outline(
            args.window,
            false,
            &title,
            root,
            &popups,
            Show {
                element: args.element,
                max,
                changes: args.changes.unwrap_or(false),
            },
        )
    }

    #[tool(
        description = "Finds elements in a window by name, role or text (every given part must \
                       match; case ignored). Answers lines like ui_tree's."
    )]
    async fn find_element(&self, Parameters(args): Parameters<FindArgs>) -> ToolResult {
        let query = a11y::Query {
            name: args.name,
            role: args.role,
            text: args.text,
        };
        if query.is_empty() {
            return Err("give at least one of name, role or text".into());
        }
        let lines = self.find_lines(args.window, &query).await?;
        if lines.is_empty() {
            return Ok("no such element is shown; see ui_tree".into());
        }
        Ok(lines.join("\n"))
    }

    #[tool(
        description = "Runs an element's action through its accessibility interface: presses a \
                       button, opens a menu, toggles a check box, without moving your pointer. \
                       An element without such an action (or that cannot take focus that way) \
                       is clicked in its middle instead. Follow with wait_for_idle."
    )]
    async fn element_action(&self, Parameters(args): Parameters<ElementArgs>) -> ToolResult {
        let seen = self.element(args.element)?;
        let bus = if seen.user {
            self.user_element_bus(seen.window).await?
        } else {
            self.screen().await?;
            self.a11y_bus().await?
        };
        match bus.act(&seen.r, args.action.as_deref()).await {
            a11y::Act::Done(done) => Ok(format!("{done}: done on element {}", args.element)),
            a11y::Act::Failed(why) => Err(why),
            a11y::Act::Click => {
                let Some((x, y, w, h)) = seen.rect else {
                    return Err(
                        "it offers no way to do that and its place is unknown; take a \
                         screenshot and click it"
                            .into(),
                    );
                };
                let (cx, cy) = (x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
                if seen.user {
                    let button = Button::Left.code();
                    let events = vec![
                        SeatEvent::Motion { x: cx, y: cy },
                        SeatEvent::Button {
                            button,
                            pressed: true,
                        },
                        SeatEvent::Button {
                            button,
                            pressed: false,
                        },
                    ];
                    let op = UserOp::Input {
                        window: seen.window,
                        events,
                    };
                    self.on_user_desktop(op, None).await?;
                } else {
                    self.move_to(Some(seen.window), cx, cy).await?;
                    self.press(Button::Left).await?;
                }
                Ok(format!(
                    "clicked the middle of element {} ({cx:.0},{cy:.0} in window {}): it \
                     offers no action for that",
                    args.element, seen.window
                ))
            }
        }
    }

    #[tool(
        description = "Waits until an element matching name, role or text is shown in a window \
                       (or, with gone, until none is), and answers its lines."
    )]
    async fn wait_for_element(&self, Parameters(args): Parameters<WaitElementArgs>) -> ToolResult {
        let query = a11y::Query {
            name: args.name,
            role: args.role,
            text: args.text,
        };
        if query.is_empty() {
            return Err("give at least one of name, role or text".into());
        }
        let gone = args.gone.unwrap_or(false);
        let timeout = Duration::from_millis(args.timeout_ms.unwrap_or(10_000));
        let start = Instant::now();
        loop {
            let lines = self.find_lines(args.window, &query).await?;
            match (gone, lines.is_empty()) {
                (false, false) => return Ok(lines.join("\n")),
                (true, true) => return Ok("gone".into()),
                _ => {}
            }
            if start.elapsed() >= timeout {
                return Err(format!(
                    "{} after {} ms",
                    if gone { "still shown" } else { "not shown" },
                    timeout.as_millis()
                ));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

fn find_by_ref<'a>(n: &'a a11y::Node, r: &a11y::Ref) -> Option<&'a a11y::Node> {
    if n.r.as_ref() == Some(r) {
        return Some(n);
    }
    n.children.iter().find_map(|c| find_by_ref(c, r))
}

impl Server {
    async fn call(&self, request: Request) -> Result<Reply, String> {
        let socket = self.socket.clone();
        let hello = (!self.hello.swap(true, Ordering::Relaxed)).then(|| Request::AgentHello {
            agent: self.agent.to_string(),
        });
        let reply = tokio::task::spawn_blocking(move || {
            let socket = match socket {
                Some(socket) => socket,
                None => find_socket()?,
            };
            if let Some(hello) = hello {
                let _ = agentwm_ipc::send(&socket, &hello);
            }
            agentwm_ipc::send(&socket, &request).map_err(|e| format!("cannot reach agentwm: {e}"))
        })
        .await
        .map_err(|e| e.to_string())??;
        match reply {
            Reply::Error { message } => Err(message),
            reply => Ok(reply),
        }
    }

    /// Does `op` on the user's desktop, waiting while the user is asked.
    async fn on_user_desktop(&self, op: UserOp, reason: Option<String>) -> Result<Reply, String> {
        // A step the user does themselves may take a while; a question should not.
        let wait = match op {
            UserOp::HandOver { .. } => Duration::from_secs(600),
            _ => ASK_WAIT,
        };
        let start = Instant::now();
        let mut ticket = None;
        loop {
            let reply = self
                .call(Request::UserDesktop {
                    agent: self.agent.to_string(),
                    op: op.clone(),
                    reason: reason.clone().unwrap_or_default(),
                    ticket,
                })
                .await?;
            let Reply::Asked { ticket: asked } = reply else {
                return Ok(reply);
            };
            if start.elapsed() > wait {
                return Err("the user has not answered; ask them in chat, or try later".into());
            }
            ticket = Some(asked);
            tokio::time::sleep(Duration::from_millis(250)).await;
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

    /// Starts reading events from agentwm in the background, once.
    fn listen(&self) {
        if self.feed.started.swap(true, Ordering::Relaxed) {
            return;
        }
        let socket = self.socket.clone();
        let feed = self.feed.clone();
        std::thread::spawn(move || {
            let Ok(socket) = socket.map_or_else(find_socket, Ok) else {
                return;
            };
            let Ok(lines) = agentwm_ipc::subscribe(&socket) else {
                return;
            };
            for line in lines {
                let Ok(line) = line else { break };
                let mut queue = feed.queue.lock().unwrap();
                queue.push_back(line);
                while queue.len() > MAX_EVENTS {
                    queue.pop_front();
                }
                drop(queue);
                feed.arrived.notify_waiters();
            }
            feed.started.store(false, Ordering::Relaxed);
        });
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
        // Listening starts once agentwm knows this process speaks for the agent, so it only
        // ever gets the agent's own events.
        self.listen();
        Ok(Screen {
            output: me.output,
            x: output.x,
            y: output.y,
            width: me.width,
            height: me.height,
        })
    }

    /// A picture of the agent's whole screen, kept as the one screen_changes compares with.
    async fn look(&self, screen: &Screen) -> Result<Picture, String> {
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
        let picture = Picture::decode_png(&bytes?)?;
        *self.last_look.lock().unwrap() = Some((screen.output.clone(), picture.clone()));
        Ok(picture)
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

    /// The agent's D-Bus session, started if needed.
    async fn session_bus(&self) -> Result<String, String> {
        match self
            .call(Request::AgentBus {
                agent: self.agent.to_string(),
            })
            .await?
        {
            Reply::AgentBus {
                address: Some(address),
            } => Ok(address),
            Reply::AgentBus { address: None } => {
                Err("your programs have no D-Bus session of their own".into())
            }
            other => Err(unexpected(other)),
        }
    }

    /// The accessibility bus of the agent's programs, opened once per session.
    async fn a11y_bus(&self) -> Result<Arc<a11y::Bus>, String> {
        let session = self.session_bus().await?;
        let mut cached = self.a11y.lock().await;
        if let Some((address, bus)) = cached.as_ref()
            && *address == session
        {
            return Ok(bus.clone());
        }
        let bus = Arc::new(a11y::Bus::open(&session).await?);
        *cached = Some((session, bus.clone()));
        Ok(bus)
    }

    fn element(&self, id: u64) -> Result<Seen, String> {
        self.elements
            .lock()
            .expect("not poisoned")
            .seen
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("no element {id}; get ids from ui_tree or find_element"))
    }

    /// ui_tree's answer: the tree, or the part under `element`, as numbered lines.
    fn outline(
        &self,
        window: u64,
        user: bool,
        title: &str,
        root: a11y::Node,
        popups: &[a11y::Node],
        show: Show,
    ) -> ToolResult {
        let Show {
            element,
            max,
            changes,
        } = show;
        let root = match element {
            Some(id) => {
                let r = self.element(id)?.r;
                find_by_ref(&root, &r)
                    .or_else(|| popups.iter().find_map(|p| find_by_ref(p, &r)))
                    .ok_or_else(|| format!("element {id} is not shown in window {window}"))?
                    .clone()
            }
            None => root,
        };
        let mut elements = self.elements.lock().expect("not poisoned");
        let mut id = |n: &a11y::Node| elements.id(n, window, user);
        let (mut lines, mut complete) = a11y::outline(&root, max, &mut id);
        if element.is_none() {
            for popup in popups {
                let left = max.saturating_sub(lines.len());
                let (more, done) = a11y::outline(popup, left, &mut id);
                lines.extend(more);
                complete &= done;
            }
        }
        drop(elements);
        let before = self
            .trees
            .lock()
            .expect("not poisoned")
            .insert((window, user, element), lines.clone());
        if changes && let Some(before) = before {
            let diff = a11y::outline_changes(&before, &lines);
            if diff.is_empty() {
                return Ok(format!(
                    "Window {window} ({title}): nothing changed since your last look at it."
                ));
            }
            let cut = if complete {
                ""
            } else {
                "\n(the tree was cut short, so some of this may be where it was cut)"
            };
            return Ok(format!(
                "Window {window} ({title}) since your last look at it: + new, ~ changed (as it \
                 is now), - gone; the rest is as it was.\n{}{cut}",
                diff.join("\n")
            ));
        }
        let mut text = format!(
            "Window {window} ({title}): {} elements shown.\n{}",
            lines.len(),
            lines.join("\n")
        );
        if !complete {
            text += "\n(cut short: pass element=<id> to see one part, or a larger max_lines)";
        }
        Ok(text)
    }

    /// The shown part of a window's accessibility tree, and the program's open popups (menus)
    /// that are not windows of their own. Reads at most about `budget` elements.
    async fn window_tree(
        &self,
        id: u64,
        budget: usize,
    ) -> Result<(Window, a11y::Node, Vec<a11y::Node>), String> {
        let screen = self.screen().await?;
        let window = self.shown_window(&screen, id).await?;
        let pid = window
            .pid
            .ok_or("this window's process is unknown; use screenshot")?;
        let bus = self.a11y_bus().await?;
        let (_, windows) = self.windows().await?;
        let others: Vec<String> = windows
            .iter()
            .filter(|w| w.id != id && w.pid == Some(pid))
            .filter_map(|w| w.title.clone())
            .collect();
        let title = window.title.clone().unwrap_or_default();
        let (root, popups) = read_tree(&bus, id, pid, &title, &others, budget).await?;
        Ok((window, root, popups))
    }

    /// The accessibility bus of the user's session at `address`, opened once.
    async fn user_bus(&self, address: String) -> Result<Arc<a11y::Bus>, String> {
        let mut cached = self.user_a11y.lock().await;
        if let Some((a, bus)) = cached.as_ref()
            && *a == address
        {
            return Ok(bus.clone());
        }
        let bus = Arc::new(a11y::Bus::open(&address).await.map_err(|e| {
            format!("the user's session has no accessibility bus ({e}); use user_screenshot")
        })?);
        *cached = Some((address, bus.clone()));
        Ok(bus)
    }

    /// Asks to touch the user's window an element is in, and answers the bus to act through.
    async fn user_element_bus(&self, window: u64) -> Result<Arc<a11y::Bus>, String> {
        let reply = self
            .on_user_desktop(
                UserOp::A11y {
                    window,
                    touch: true,
                },
                None,
            )
            .await?;
        let Reply::UserA11y {
            address: Some(address),
            ..
        } = reply
        else {
            return Err(unexpected(reply));
        };
        self.user_bus(address).await
    }

    /// Like window_tree, for a window of the user's, after asking them. Answers its title too.
    async fn user_window_tree(
        &self,
        id: u64,
        budget: usize,
        reason: Option<String>,
    ) -> Result<(String, a11y::Node, Vec<a11y::Node>), String> {
        let reply = self
            .on_user_desktop(
                UserOp::A11y {
                    window: id,
                    touch: false,
                },
                reason,
            )
            .await?;
        let Reply::UserA11y {
            address,
            window,
            others,
        } = reply
        else {
            return Err(unexpected(reply));
        };
        let address = address.ok_or("the user's session has no D-Bus; use user_screenshot")?;
        let pid = window
            .pid
            .ok_or("this window's process is unknown; use user_screenshot")?;
        let bus = self.user_bus(address).await?;
        let title = window.title.unwrap_or_default();
        let (root, popups) = read_tree(&bus, id, pid, &title, &others, budget)
            .await
            .map_err(|e| {
                format!(
                    "{e}. Programs the user started before agentwm, or while accessibility was \
                     off in their session, have none."
                )
            })?;
        Ok((title, root, popups))
    }

    async fn find_lines(&self, window: u64, query: &a11y::Query) -> Result<Vec<String>, String> {
        let (_, root, popups) = self.window_tree(window, 2000).await?;
        Ok(self.hits(window, false, query, &root, &popups))
    }

    fn hits(
        &self,
        window: u64,
        user: bool,
        query: &a11y::Query,
        root: &a11y::Node,
        popups: &[a11y::Node],
    ) -> Vec<String> {
        let mut hits = Vec::new();
        for tree in std::iter::once(root).chain(popups) {
            a11y::find(tree, query, &mut hits);
        }
        let mut elements = self.elements.lock().expect("not poisoned");
        hits.into_iter()
            .take(50)
            .map(|n| a11y::line(elements.id(n, window, user), n))
            .collect()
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

/// The tree of the window titled `title` of process `pid`, and that program's shown popups,
/// leaving out its other windows (titled as in `others`).
async fn read_tree(
    bus: &a11y::Bus,
    id: u64,
    pid: i32,
    title: &str,
    others: &[String],
    budget: usize,
) -> Result<(a11y::Node, Vec<a11y::Node>), String> {
    let apps: Vec<a11y::Ref> = bus
        .programs()
        .await?
        .into_iter()
        .filter(|(_, p)| *p == Some(pid as u32))
        .map(|(r, _)| r)
        .collect();
    let mut frames = Vec::new();
    for app in &apps {
        for frame in bus.children(app).await.unwrap_or_default() {
            let (name, states) = tokio::join!(bus.name(&frame), bus.states(&frame));
            frames.push((frame, name, states));
        }
    }
    if frames.is_empty() {
        return Err(format!(
            "window {id}'s program has no accessibility tree (it may still be starting, \
             or it does not support one); use a screenshot"
        ));
    }
    let named: Vec<(String, a11y::States)> =
        frames.iter().map(|(_, n, s)| (n.clone(), *s)).collect();
    let main = a11y::pick_frame(&named, title)
        .ok_or_else(|| format!("found no part of the tree for window {id}; use a screenshot"))?;
    let mut budget = budget;
    let root = bus.tree(&frames[main].0, true, &mut budget).await;
    let mut popups = Vec::new();
    for (i, (frame, name, states)) in frames.iter().enumerate() {
        if i == main
            || !states.has(a11y::state::SHOWING)
            || others.iter().any(|t| t.trim() == name.trim())
        {
            continue;
        }
        popups.push(bus.tree(frame, false, &mut budget).await);
    }
    Ok((root, popups))
}

/// How long launch watches a program for exiting at once.
const EARLY_EXIT: Duration = Duration::from_secs(1);

/// Whether process `pid` still runs (a zombie waiting to be reaped does not).
fn running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .is_some_and(|state| state != "Z" && state != "X")
    })
}
