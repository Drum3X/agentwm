//! Helpers that start the compositor, its clients, buses and MCP server.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use agentwm_ipc::{Reply, Request, WindowInfo};

use crate::measure::{close, island_error, wallpaper};

pub(crate) const AGENTWM: &str = env!("CARGO_BIN_EXE_agentwm");

pub(crate) const CLIENT: &str = env!("CARGO_BIN_EXE_agentwm-test-client");

pub(crate) const GLASS_CLIENT: &str = env!("CARGO_BIN_EXE_agentwm-glass-client");

/// Hides the Dynamic Island, for tests of glass that lies where it is.
pub(crate) const NO_ISLAND: &[(&str, &str)] = &[("AGENTWM_HEADLESS_NO_ISLAND", "1")];

pub(crate) const SHELL: &str = env!("CARGO_BIN_EXE_agentwm-shell");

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
        let mut seen = 0;
        wait_for(PATIENCE, || {
            self.send(Request::FrameStats { start: true });
            // Never shorter than a refresh, which could then miss them all.
            let ms = (8 * (n - seen) as u64).clamp(17, 200);
            std::thread::sleep(Duration::from_millis(ms));
            seen += self.frames_counted();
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
#[cfg(feature = "glass")]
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

/// A wallpaper whose red counts x and green counts y (both wrapping at 256), so a pixel's
/// colour says where on the screen it came from.
pub(crate) fn coordinate_wallpaper(name: &str) -> std::path::PathBuf {
    wallpaper(name, |x, y| [(x % 256) as u8, (y % 256) as u8, 128])
}

pub(crate) fn keep_shot(agentwm: &Agentwm, name: &str) {
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            Path::new(&dir).join(format!("{name}.png")),
        )
        .unwrap();
    }
}

pub(crate) fn bench_glide(
    agentwm: &Agentwm,
    from: (f64, f64),
    to: (f64, f64),
    steps: u32,
    pause: u64,
) {
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        agentwm.send(Request::PointerMotion {
            x: from.0 + (to.0 - from.0) * t,
            y: from.1 + (to.1 - from.1) * t,
        });
        if pause > 0 {
            std::thread::sleep(Duration::from_millis(pause));
        }
    }
}

/// A click whose press and release reach the shell in different frames, so every run sees the
/// same press (both in one frame read as no press at all).
pub(crate) fn shots_click(agentwm: &Agentwm) {
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
        agentwm.refreshes(6);
    }
}

/// A compositor over `bg` in `appearance`, with the caster's log in its directory.
pub(crate) fn piece_agentwm(
    name: &str,
    appearance: &str,
    bg: &str,
    extra: &str,
    env: &[(&str, &str)],
) -> Agentwm {
    let wall = wallpaper(&format!("{name}-wall"), |x, y| piece_background(bg, x, y));
    let config = format!(
        "[theme]\nappearance = \"{appearance}\"\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n\
         [input.keyboard]\nlayout = \"us\"\n{extra}",
        wall.display()
    );
    let agentwm = Agentwm::start_with_env(name, &config, env);
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    let want = piece_background(bg, 5, 715);
    agentwm.wait_for(|s| close(s.rgb(5, 715), want), "the wallpaper");
    agentwm
}

fn piece_background(name: &str, x: u32, y: u32) -> [u8; 3] {
    match name {
        "white" => [255; 3],
        "lightgrey" => [200; 3],
        "darkgrey" => [64; 3],
        "black" => [0; 3],
        _ => {
            let h = x as f32 / 1280.0 * 6.0;
            let c = |o: f32| {
                let d = ((h - o).rem_euclid(6.0) - 3.0).abs();
                (d - 1.0).clamp(0.0, 1.0)
            };
            let l = 0.35 + 0.5 * y as f32 / 720.0;
            [c(0.0), c(2.0), c(4.0)].map(|v| ((v * 0.8 + 0.2) * l * 255.0).min(255.0) as u8)
        }
    }
}

pub(crate) fn piece_ask(agentwm: &Agentwm, ticket: Option<u64>) -> Reply {
    agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op: agentwm_ipc::UserOp::Action {
            action: "focus-workspace 3".into(),
        },
        reason: "the user asked me to tidy up".into(),
        ticket,
    })
}

pub(crate) fn user_tap(agentwm: &Agentwm, code: u32) {
    agentwm.key(code, true);
    agentwm.key(code, false);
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

/// The glass copies and probe reads the headless screen counted so far (`glass-*.txt` in the
/// trace directory): `(cycle, copies, reads)` of the last frame drawn.
pub(crate) fn glass_counts(dir: &Path) -> Option<(u64, u64, u64)> {
    let file = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("glass-"))?;
    let text = std::fs::read_to_string(file.path()).ok()?;
    let v: Vec<u64> = text
        .lines()
        .last()?
        .split(' ')
        .map(|w| w.parse().unwrap())
        .collect();
    Some((v[0], v[1], v[2]))
}

/// A compositor drawing only what changed at 144 Hz, tracing its glass, with an animating
/// window: alone, or with `far` the last of three in a dwindle layout (the bottom right
/// quarter, far from the top of the screen). The glass resting at the top is a config error
/// that stays, or with `cast` the screen shared by a program from workspace 2.
pub(crate) fn glass_cost_agentwm(name: &str, dir: &Path, far: bool, cast: bool) -> Agentwm {
    let _ = std::fs::remove_dir_all(dir);
    let agentwm = piece_agentwm(
        name,
        "dark",
        "colourful",
        "",
        &[
            ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ("AGENTWM_HEADLESS_HZ", "144"),
            ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
        ],
    );
    if cast {
        agentwm.action("focus-workspace 2");
        let log = agentwm.dir.join("cast.log");
        agentwm.action(&format!(
            "spawn {CLIENT} --app-id caster --color 808080 --cast {}",
            log.display()
        ));
        agentwm.wait_for_window("caster");
        wait_for(PATIENCE, || {
            matches!(agentwm.send(Request::Casts), Reply::Casts { casts } if !casts.is_empty())
                .then_some(())
        })
        .expect("the cast was never listed");
        agentwm.action("focus-workspace 1");
    } else {
        drop(island_error(&agentwm));
    }
    if far {
        agentwm.action("set-layout dwindle");
        for (id, colour) in [("still-a", "e0e0e0"), ("still-b", "c0c0c0")] {
            agentwm.spawn_client(id, colour);
            agentwm.wait_for_window(id);
        }
    }
    agentwm.action(&format!("spawn {CLIENT} --app-id moving --animate"));
    agentwm.wait_for_window("moving");
    agentwm
}

/// The shell's gallery Island page (`--gallery island 100,100`), and its log.
#[cfg(feature = "glass")]
pub(crate) struct IslandPage {
    pub(crate) agentwm: Agentwm,
    pub(crate) log: PathBuf,
}

#[cfg(feature = "glass")]
impl IslandPage {
    pub(crate) fn open(agentwm: Agentwm) -> IslandPage {
        let log = agentwm.dir.join("shell.log");
        agentwm.action(&format!(
            "spawn {SHELL} --gallery island 100,100 --log {}",
            log.display()
        ));
        let page = IslandPage { agentwm, log };
        wait_for(PATIENCE, || page.line()).expect("the island page never drew");
        page.until("the light under every glass", |p| {
            p.lines().iter().any(|l| {
                l.strip_prefix("light ")
                    .and_then(|l| l.split_once(" of "))
                    .is_some_and(|(known, of)| known == of)
            })
        });
        page
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    pub(crate) fn drawn(&self) -> usize {
        self.lines()
            .iter()
            .filter(|l| l.starts_with("drawn"))
            .count()
    }

    pub(crate) fn line(&self) -> Option<String> {
        self.lines()
            .into_iter()
            .rev()
            .find(|l| l.starts_with("island "))
    }

    /// The values of `key=` in the last line, as numbers.
    pub(crate) fn nums(line: &str, key: &str) -> Option<Vec<f32>> {
        line.split(' ')
            .find_map(|w| w.strip_prefix(&format!("{key}=")))
            .map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect())
    }

    pub(crate) fn now(&self, key: &str) -> Option<Vec<f32>> {
        Self::nums(&self.line()?, key)
    }

    pub(crate) fn said(&self) -> String {
        self.line()
            .and_then(|l| {
                l.split(' ')
                    .find_map(|w| w.strip_prefix("said="))
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }

    /// A rect `[x, y, w, h]` from the log on the screen.
    pub(crate) fn screen(&self, r: &[f32]) -> [f64; 4] {
        let o = self.now("origin").unwrap();
        [
            (r[0] - o[0] + 100.0) as f64,
            (r[1] - o[1] + 100.0) as f64,
            r[2] as f64,
            r[3] as f64,
        ]
    }

    /// The rect of glass `id`, or of islet or row `key=id:…`, on the screen.
    pub(crate) fn rect_of(&self, key: &str, id: u32) -> Option<[f64; 4]> {
        let line = self.line()?;
        let r: Vec<f32> = line.split(' ').find_map(|w| {
            let v = w.strip_prefix(&format!("{key}={id}:"))?;
            let v = v.rsplit(':').next()?;
            Some(v.split(',').filter_map(|x| x.parse().ok()).collect())
        })?;
        Some(self.screen(&r))
    }

    pub(crate) fn islet(&self, id: u32) -> Option<f32> {
        Self::part(&self.line()?, id)
    }

    pub(crate) fn part(line: &str, id: u32) -> Option<f32> {
        line.split(' ').find_map(|w| {
            let v = w.strip_prefix(&format!("islet={id}:"))?;
            v.split(':').next()?.parse().ok()
        })
    }

    pub(crate) fn body(&self) -> [f64; 4] {
        self.screen(&self.now("body").unwrap())
    }

    pub(crate) fn point(&self, at: (f64, f64)) {
        self.agentwm
            .send(Request::PointerMotion { x: at.0, y: at.1 });
    }

    pub(crate) fn click(&self, at: (f64, f64)) {
        self.point(at);
        self.agentwm.refreshes(9);
        for pressed in [true, false] {
            let before = self.drawn();
            self.agentwm.send(Request::PointerButton {
                button: 272,
                pressed,
            });
            // The frame after the one that may have been under way has seen it.
            self.until("a press drawn", |p| p.drawn() >= before + 2);
        }
    }

    pub(crate) fn click_glass(&self, id: u32) {
        let r = self
            .rect_of("glass", id)
            .unwrap_or_else(|| panic!("no glass {id}"));
        self.click(centre_of(r));
    }

    pub(crate) fn until(&self, what: &str, ok: impl Fn(&IslandPage) -> bool) {
        wait_for(PATIENCE, || ok(self).then_some(()))
            .unwrap_or_else(|| panic!("never: {what}; last: {:?}", self.line()));
    }

    /// Waits until nothing moves: the shell says its last frame ends every motion, and no
    /// other follows for a while.
    pub(crate) fn rest(&self) {
        let still = || {
            let lines = self.lines();
            let drawn: Vec<_> = lines.iter().filter(|l| l.starts_with("drawn")).collect();
            drawn
                .last()
                .is_some_and(|l| l.ends_with("moving=false"))
                .then_some(drawn.len())
        };
        wait_for(PATIENCE, || {
            let before = still()?;
            std::thread::sleep(Duration::from_millis(500));
            (still() == Some(before)).then_some(())
        })
        .expect("the island page never came to rest");
    }

    /// How far islet `id` was apart in each frame drawn since line `from` of the log (None:
    /// not there).
    pub(crate) fn parts(&self, from: usize, id: u32) -> Vec<Option<f32>> {
        self.lines()[from..]
            .iter()
            .filter(|l| l.starts_with("island "))
            .map(|l| Self::part(l, id))
            .collect()
    }
}

#[cfg(feature = "glass")]
pub(crate) fn centre_of(r: [f64; 4]) -> (f64, f64) {
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}
