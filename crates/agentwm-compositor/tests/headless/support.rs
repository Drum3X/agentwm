//! Helpers that start the compositor, its clients, buses and MCP server.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use agentwm_ipc::{Reply, Request, WindowInfo};

use crate::measure::close;

pub(crate) const AGENTWM: &str = env!("CARGO_BIN_EXE_agentwm");

pub(crate) const CLIENT: &str = env!("CARGO_BIN_EXE_agentwm-test-client");

/// Hides the Dynamic Island, for tests of glass that lies where it is.
pub(crate) const NO_ISLAND: &[(&str, &str)] = &[("AGENTWM_HEADLESS_NO_ISLAND", "1")];

pub(crate) const CLEAR: [u8; 3] = [31, 31, 36];

pub(crate) struct Agentwm {
    pub(crate) child: Child,
    pub(crate) dir: PathBuf,
    pub(crate) socket: PathBuf,
}

impl Agentwm {
    pub(crate) fn start(name: &str, config: &str) -> Agentwm {
        Agentwm::start_with_env(name, config, &[])
    }

    pub(crate) fn start_with_env(name: &str, config: &str, env: &[(&str, &str)]) -> Agentwm {
        Agentwm::start_full(name, config, env, "1280x720")
    }

    /// `sizes` gives one screen per entry: "1280x720,1600x1200".
    pub(crate) fn start_full(
        name: &str,
        config: &str,
        env: &[(&str, &str)],
        sizes: &str,
    ) -> Agentwm {
        Agentwm::start_args(name, config, env, sizes, &[])
    }

    pub(crate) fn start_args(
        name: &str,
        config: &str,
        env: &[(&str, &str)],
        sizes: &str,
        extra: &[&str],
    ) -> Agentwm {
        let dir = std::env::temp_dir().join(format!("agentwm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("cfg/agentwm")).unwrap();
        // Pixel checks expect plain windows; tests of the decorations give their own settings.
        let plain = "\n[decoration]\ncorner_radius = 0\n[decoration.border]\nwidth = 0\n[decoration.shadow]\noff = true\n";
        let config = if config.contains("decoration") {
            config.to_string()
        } else {
            format!("{config}{plain}")
        };
        std::fs::write(dir.join("cfg/agentwm/config.toml"), config).unwrap();
        let child = Command::new(AGENTWM)
            .args(["--backend", "headless", "--size", sizes])
            .args(extra)
            .env("XDG_RUNTIME_DIR", &dir)
            .env("XDG_CONFIG_HOME", dir.join("cfg"))
            .env("XDG_STATE_HOME", dir.join("state"))
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .env(
                "RUST_LOG",
                std::env::var("AGENTWM_TEST_LOG").unwrap_or("warn".into()),
            )
            .env("AGENTWM_XWAYLAND_SATELLITE", "/nonexistent")
            .env_remove("XKB_DEFAULT_LAYOUT")
            .env_remove("XKB_DEFAULT_VARIANT")
            .env_remove("XKB_DEFAULT_OPTIONS")
            // What the user refused may be asked again soon, for tests that ask more than once.
            .env("AGENTWM_HEADLESS_REFUSAL_MS", "1000")
            // Never the user's real session: agentwm would start an accessibility bus there.
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .envs(env.iter().copied())
            .spawn()
            .expect("start agentwm");
        let socket = wait_for(PATIENCE, || {
            std::fs::read_dir(&dir)
                .ok()?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "sock"))
                // The file is there a moment before anyone listens on it.
                .filter(|p| std::os::unix::net::UnixStream::connect(p).is_ok())
        })
        .expect("agentwm did not open its IPC socket");
        Agentwm { child, dir, socket }
    }

    pub(crate) fn send(&self, req: Request) -> Reply {
        agentwm_ipc::send_within(&self.socket, &req, PATIENCE).expect("IPC")
    }

    pub(crate) fn action(&self, action: &str) {
        let reply = self.send(Request::Action {
            action: action.into(),
        });
        assert_eq!(reply, Reply::Ok, "{action}");
    }

    pub(crate) fn windows(&self) -> Vec<WindowInfo> {
        match self.send(Request::Windows) {
            Reply::Windows { windows } => windows,
            other => panic!("unexpected reply {other:?}"),
        }
    }

    pub(crate) fn window(&self, app_id: &str) -> WindowInfo {
        self.windows()
            .into_iter()
            .find(|w| w.app_id.as_deref() == Some(app_id))
            .unwrap_or_else(|| panic!("no window {app_id}"))
    }

    /// Waits until the window exists and has taken the size and place the layout gave it.
    pub(crate) fn expect_geometry(&self, app_id: &str, want: (i32, i32, i32, i32)) {
        let got = || {
            self.windows()
                .into_iter()
                .find(|w| w.app_id.as_deref() == Some(app_id))
                .map(|w| (w.x, w.y, w.width, w.height))
        };
        if wait_for(PATIENCE, || (got() == Some(want)).then_some(())).is_none() {
            panic!("{app_id}: want {want:?}, got {:?}", got());
        }
    }

    pub(crate) fn key(&self, code: u32, pressed: bool) {
        assert_eq!(self.send(Request::Key { code, pressed }), Reply::Ok);
    }

    /// Presses the keys in order, then releases them in reverse.
    pub(crate) fn chord(&self, keys: &[u32]) {
        for k in keys {
            self.key(*k, true);
        }
        for k in keys.iter().rev() {
            self.key(*k, false);
        }
    }

    pub(crate) fn wait_for_window(&self, app_id: &str) {
        wait_for(PATIENCE, || {
            self.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(app_id))
                .then_some(())
        })
        .unwrap_or_else(|| panic!("{app_id} never appeared"));
    }

    pub(crate) fn spawn_client(&self, app_id: &str, color: &str) {
        self.action(&format!("spawn {CLIENT} --app-id {app_id} --color {color}"));
    }

    pub(crate) fn screenshot(&self) -> Image {
        self.screenshot_of(None)
    }

    pub(crate) fn screenshot_of(&self, output: Option<&str>) -> Image {
        let path = self.dir.join("shot.png");
        assert_eq!(
            self.send(Request::Screenshot {
                path: path.clone(),
                output: output.map(str::to_string),
            }),
            Reply::Ok
        );
        Image::read(&path)
    }

    /// Waits until a screenshot satisfies `ok`.
    pub(crate) fn wait_for(&self, ok: impl Fn(&Image) -> bool, what: &str) {
        if wait_for(PATIENCE, || ok(&self.screenshot()).then_some(())).is_none() {
            let shot = self.screenshot();
            let h = shot.data.len() as u32 / 4 / shot.width;
            let path = std::env::temp_dir().join(format!(
                "never-saw-{}.png",
                self.dir.file_name().unwrap().to_string_lossy()
            ));
            if let Some(img) = image::RgbaImage::from_raw(shot.width, h, shot.data) {
                let _ = img.save(&path);
            }
            panic!("never saw {what} (last screen: {})", path.display());
        }
    }

    /// Waits until the rendered output shows `want` at each point.
    pub(crate) fn wait_for_pixels(&self, want: &[((u32, u32), [u8; 3])]) {
        let ok = wait_for(PATIENCE, || {
            let img = self.screenshot();
            want.iter()
                .all(|(p, c)| close(img.rgb(p.0, p.1), *c))
                .then_some(())
        });
        if ok.is_none() {
            let img = self.screenshot();
            let got: Vec<_> = want.iter().map(|(p, _)| (p, img.rgb(p.0, p.1))).collect();
            panic!("pixels never matched; want {want:?}, got {got:?}");
        }
    }
}

impl Agentwm {
    /// What the user hears of changes on the desktop, from now on.
    pub(crate) fn events(&self) -> std::sync::mpsc::Receiver<agentwm_ipc::Event> {
        let (tx, heard) = std::sync::mpsc::channel();
        let (listening, ready) = std::sync::mpsc::channel();
        let socket = self.socket.clone();
        std::thread::spawn(move || {
            let lines = agentwm_ipc::subscribe(&socket).expect("subscribe");
            listening.send(()).unwrap();
            for line in lines {
                let Ok(line) = line else { break };
                if tx.send(line.event).is_err() {
                    break;
                }
            }
        });
        ready.recv().expect("subscribed");
        heard
    }

    /// The refreshes counted since `FrameStats { start: true }`; counting stops.
    pub(crate) fn frames_counted(&self) -> usize {
        let Reply::FrameStats { screens } = self.send(Request::FrameStats { start: false }) else {
            panic!("no frame stats");
        };
        screens.iter().map(|s| s.frames).max().unwrap_or(0)
    }

    /// Waits until the screen has refreshed `n` times, and gives how often it did: the
    /// compositor's own time, which slows down with the machine.
    pub(crate) fn refreshes(&self, n: usize) -> usize {
        // How long one takes: a guess for a fast screen, then as measured.
        let (mut seen, mut each) = (0, 0.008);
        wait_for(PATIENCE, || {
            self.send(Request::FrameStats { start: true });
            let since = Instant::now();
            // Never shorter than a refresh, which could then miss them all.
            let wait = (each * (n - seen) as f64).clamp(0.017, 0.2);
            std::thread::sleep(Duration::from_secs_f64(wait));
            let new = self.frames_counted();
            if new > 0 {
                each = since.elapsed().as_secs_f64() / new as f64;
            }
            seen += new;
            (seen >= n).then_some(seen)
        })
        .expect("the screen stopped refreshing")
    }

    /// Waits until the screen shows the same picture over 40 refreshes and 600 ms (glass
    /// looks at what is behind it every 100 ms), and gives that picture.
    pub(crate) fn still(&self) -> Image {
        let mut last = self.screenshot();
        let (mut refreshes, mut since) = (0, Instant::now());
        wait_for(PATIENCE, || {
            refreshes += self.refreshes(10);
            let now = self.screenshot();
            if now.data != last.data {
                (refreshes, since) = (0, Instant::now());
            }
            last = now;
            (refreshes >= 40 && since.elapsed() >= Duration::from_millis(600)).then_some(())
        })
        .expect("the screen never came to rest");
        last
    }
}

impl Drop for Agentwm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(crate) struct Image {
    pub(crate) width: u32,
    pub(crate) data: Vec<u8>,
}

impl Image {
    pub(crate) fn read(path: &Path) -> Image {
        let decoder =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        Image {
            width: info.width,
            data,
        }
    }

    pub(crate) fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }
}

/// How long to wait for something that must happen. Only a real failure takes this long; what
/// must happen in time is measured by its own test.
pub(crate) const PATIENCE: Duration = Duration::from_secs(60);

/// Whether `reply` turns away what the user said no to before, without asking them.
pub(crate) fn refused_before(reply: &Reply) -> bool {
    matches!(reply, Reply::Error { message } if message.contains("do not ask for it again"))
}

/// What `ask` answers once an earlier no of the user's no longer holds.
pub(crate) fn after_the_no(ask: impl Fn() -> Reply) -> Reply {
    wait_for(PATIENCE, || Some(ask()).filter(|r| !refused_before(r))).expect("the no never ends")
}

pub(crate) fn wait_for<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if start.elapsed() > timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs `f` over `items`, `at_once` of them at a time, each with a compositor of its own, and
/// gives the results in order: most of what such a scene takes is waiting.
pub(crate) fn side_by_side<T: Sync, R: Send>(
    at_once: usize,
    items: &[T],
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..at_once {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let r = f(item);
                    done.lock().unwrap().push((i, r));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

pub(crate) const RED: [u8; 3] = [255, 0, 0];

pub(crate) const GREEN: [u8; 3] = [0, 255, 0];

pub(crate) const BLUE: [u8; 3] = [0, 0, 255];

pub(crate) fn outputs(agentwm: &Agentwm) -> Vec<(String, i32, i32, i32, i32, f64, bool)> {
    let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
        panic!("no output list");
    };
    outputs
        .into_iter()
        .filter(|o| o.agent.is_none())
        .map(|o| (o.name, o.x, o.y, o.width, o.height, o.scale, o.focused))
        .collect()
}

pub(crate) fn active_workspace(agentwm: &Agentwm) -> usize {
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    workspaces.iter().find(|w| w.active).unwrap().number
}

/// Workspaces on the user's screens; every test run also has the default agent's screen.
pub(crate) fn without_agents(
    workspaces: Vec<agentwm_ipc::WorkspaceInfo>,
) -> Vec<agentwm_ipc::WorkspaceInfo> {
    workspaces
        .into_iter()
        .filter(|w| !w.output.starts_with("AGENT-"))
        .collect()
}

/// Speaks MCP to `agentwm mcp` over its stdin and stdout, one JSON-RPC message per line.
pub(crate) struct McpClient {
    pub(crate) child: Child,
    pub(crate) stdin: std::process::ChildStdin,
    pub(crate) lines: std::sync::mpsc::Receiver<String>,
    pub(crate) next_id: u64,
}

impl McpClient {
    pub(crate) fn start(agentwm: &Agentwm, agent: &str) -> McpClient {
        use std::io::BufRead;
        // Through a shell that stays, so the MCP client agentwm sees is that shell and not
        // this test, whose own requests must keep counting as the user's.
        let mut child = Command::new("sh")
            .args(["-c", "\"$0\" mcp --agent \"$1\"; exit $?", AGENTWM, agent])
            .env("AGENTWM_SOCKET", &agentwm.socket)
            .env("XDG_RUNTIME_DIR", &agentwm.dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("start agentwm mcp");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = McpClient {
            child,
            stdin,
            lines,
            next_id: 0,
        };
        let init = client.request(
            "initialize",
            serde_json::json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "agentwm-test", "version": "0" },
            }),
        );
        assert_eq!(init["serverInfo"]["name"], "agentwm", "{init}");
        assert!(
            init["instructions"]
                .as_str()
                .is_some_and(|i| i.contains("screenshot"))
        );
        client.write(serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
        }));
        client
    }

    pub(crate) fn write(&mut self, message: serde_json::Value) {
        use std::io::Write;
        let mut line = message.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).unwrap();
        self.stdin.flush().unwrap();
    }

    pub(crate) fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        self.next_id += 1;
        let id = self.next_id;
        self.write(serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }));
        loop {
            let line = self
                .lines
                .recv_timeout(Duration::from_secs(60))
                .unwrap_or_else(|_| panic!("no reply to {method}"));
            let message: serde_json::Value = serde_json::from_str(&line).unwrap();
            if message["id"] == id {
                assert!(message["error"].is_null(), "{method}: {message}");
                return message["result"].clone();
            }
        }
    }

    /// Calls a tool and returns its text and whether it failed.
    pub(crate) fn call(&mut self, tool: &str, args: serde_json::Value) -> (String, bool) {
        let result = self.call_raw(tool, args);
        let text = result["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        (text, result["isError"] == true)
    }

    pub(crate) fn call_raw(&mut self, tool: &str, args: serde_json::Value) -> serde_json::Value {
        self.request(
            "tools/call",
            serde_json::json!({ "name": tool, "arguments": args }),
        )
    }

    pub(crate) fn ok(&mut self, tool: &str, args: serde_json::Value) -> String {
        let (text, failed) = self.call(tool, args.clone());
        assert!(!failed, "{tool} {args}: {text}");
        text
    }

    pub(crate) fn fails(&mut self, tool: &str, args: serde_json::Value) -> String {
        let (text, failed) = self.call(tool, args.clone());
        assert!(failed, "{tool} {args} should fail but said: {text}");
        text
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The id and the window-relative rectangle in a line of ui_tree or find_element.
pub(crate) fn element(line: &str) -> (u64, Option<(i32, i32, i32, i32)>) {
    let id = line
        .trim_start()
        .strip_prefix('[')
        .and_then(|l| l.split(']').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no element id in {line:?}"));
    let rect = line
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find_map(|w| {
            let (x, y) = w[0].split_once(',')?;
            let (width, height) = w[1].split_once('x')?;
            Some((
                x.parse().ok()?,
                y.parse().ok()?,
                width.parse().ok()?,
                height.parse().ok()?,
            ))
        });
    (id, rect)
}

/// A D-Bus session of the test's own, standing in for the user's.
pub(crate) struct TestSession {
    pub(crate) child: std::process::Child,
    pub(crate) address: String,
}

impl TestSession {
    pub(crate) fn start(dir: &std::path::Path) -> TestSession {
        use std::io::BufRead;
        std::fs::create_dir_all(dir).unwrap();
        // No service directories: nothing of the real desktop (a wallet, portals) is started.
        let config = dir.join("session.conf");
        std::fs::write(
            &config,
            format!(
                "<busconfig><type>session</type><listen>unix:dir={}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\"><allow send_destination=\"*\" \
                 eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/></policy>\
                 </busconfig>",
                dir.display()
            ),
        )
        .unwrap();
        let mut child = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--nopidfile", "--print-address"])
            .env("XDG_RUNTIME_DIR", dir)
            .env("GSETTINGS_BACKEND", "memory")
            .env_remove("LD_LIBRARY_PATH")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("dbus-daemon");
        let mut address = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim().to_string();
        assert!(!address.is_empty(), "dbus-daemon gave no address");
        TestSession { child, address }
    }
}

impl Drop for TestSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A session bus of the test's own, with a notification server that records what it gets.
pub(crate) struct TestBus {
    pub(crate) daemon: Child,
    pub(crate) socket: std::path::PathBuf,
    pub(crate) address: String,
    pub(crate) got: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    pub(crate) _server: zbus::blocking::Connection,
}

struct Server(std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>);

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app: String,
        _replaces: u32,
        _icon: String,
        summary: String,
        body: String,
        _actions: Vec<String>,
        _hints: std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
        _timeout: i32,
    ) -> u32 {
        let mut got = self.0.lock().unwrap();
        got.push((app, summary, body));
        got.len() as u32
    }
}

impl TestBus {
    pub(crate) fn start() -> TestBus {
        use std::io::BufRead;
        // A short path of its own: the default may be an abstract socket or a path too long.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let socket =
            std::path::PathBuf::from(format!("/tmp/agentwm-test-bus-{}-{n}", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        // A config of its own too: the system's session config may pull in more from /etc.
        let config = socket.with_extension("conf");
        std::fs::write(
            &config,
            format!(
                "<busconfig><type>session</type><listen>unix:path={}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\"><allow send_destination=\"*\" \
                 eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/></policy>\
                 </busconfig>",
                socket.display()
            ),
        )
        .unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address=1"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("dbus-daemon is in the dev shell");
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim().to_string();
        if address.is_empty() {
            let mut err = String::new();
            let _ = std::io::Read::read_to_string(&mut daemon.stderr.take().unwrap(), &mut err);
            panic!("the test's dbus-daemon did not start: {err}");
        }
        let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let server = zbus::blocking::connection::Builder::address(address.as_str())
            .unwrap()
            .name("org.freedesktop.Notifications")
            .unwrap()
            .serve_at("/org/freedesktop/Notifications", Server(got.clone()))
            .unwrap()
            .build()
            .expect("the test's notification server");
        TestBus {
            daemon,
            socket,
            address,
            got,
            _server: server,
        }
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_file(self.socket.with_extension("conf"));
    }
}

/// Waits until the island has rested for 30 refreshes, by the trace in `dir`, and a stepped
/// clock has run for at least a second.
pub(crate) fn island_rested(dir: &Path) {
    let last_refresh = |file: &str| -> Option<u64> {
        let text = std::fs::read_to_string(dir.join(file)).ok()?;
        let (whole, _) = text.rsplit_once('\n')?;
        whole.lines().last()?.split(' ').next()?.parse().ok()
    };
    wait_for(Duration::from_secs(120), || {
        let now = last_refresh("glass-HEADLESS-1.txt")?;
        // island.txt gets a line for each frame the island moves in.
        let moved = last_refresh("island.txt").unwrap_or(0);
        (now >= 144 && now >= moved + 30).then_some(())
    })
    .expect("the island never came to rest");
}
