//! Run the real compositor on the headless backend with real Wayland clients, drives it over
//! IPC and checks window geometry and the rendered pixels.
//!
//! Taken from kwm-compositor (github.com/Drum3X/kwm, 645c13d).

use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};

use agentwm_ipc::{Reply, Request, SeatEvent, WindowInfo};

const AGENTWM: &str = env!("CARGO_BIN_EXE_agentwm");
const CLIENT: &str = env!("CARGO_BIN_EXE_agentwm-test-client");
const GLASS_CLIENT: &str = env!("CARGO_BIN_EXE_agentwm-glass-client");
/// Hides the Dynamic Island, for tests of glass that lies where it is.
const NO_ISLAND: &[(&str, &str)] = &[("AGENTWM_HEADLESS_NO_ISLAND", "1")];
const SHELL: &str = env!("CARGO_BIN_EXE_agentwm-shell");
const CLEAR: [u8; 3] = [31, 31, 36];

struct Agentwm {
    child: Child,
    dir: PathBuf,
    socket: PathBuf,
}

impl Agentwm {
    fn start(name: &str, config: &str) -> Agentwm {
        Agentwm::start_with_env(name, config, &[])
    }

    fn start_with_env(name: &str, config: &str, env: &[(&str, &str)]) -> Agentwm {
        Agentwm::start_full(name, config, env, "1280x720")
    }

    /// `sizes` gives one screen per entry: "1280x720,1600x1200".
    fn start_full(name: &str, config: &str, env: &[(&str, &str)], sizes: &str) -> Agentwm {
        Agentwm::start_args(name, config, env, sizes, &[])
    }

    fn start_args(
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

    fn send(&self, req: Request) -> Reply {
        agentwm_ipc::send_within(&self.socket, &req, PATIENCE).expect("IPC")
    }

    fn action(&self, action: &str) {
        let reply = self.send(Request::Action {
            action: action.into(),
        });
        assert_eq!(reply, Reply::Ok, "{action}");
    }

    fn windows(&self) -> Vec<WindowInfo> {
        match self.send(Request::Windows) {
            Reply::Windows { windows } => windows,
            other => panic!("unexpected reply {other:?}"),
        }
    }

    fn window(&self, app_id: &str) -> WindowInfo {
        self.windows()
            .into_iter()
            .find(|w| w.app_id.as_deref() == Some(app_id))
            .unwrap_or_else(|| panic!("no window {app_id}"))
    }

    /// Waits until the window exists and has taken the size and place the layout gave it.
    fn expect_geometry(&self, app_id: &str, want: (i32, i32, i32, i32)) {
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

    fn key(&self, code: u32, pressed: bool) {
        assert_eq!(self.send(Request::Key { code, pressed }), Reply::Ok);
    }

    /// Presses the keys in order, then releases them in reverse.
    fn chord(&self, keys: &[u32]) {
        for k in keys {
            self.key(*k, true);
        }
        for k in keys.iter().rev() {
            self.key(*k, false);
        }
    }

    fn wait_for_window(&self, app_id: &str) {
        wait_for(PATIENCE, || {
            self.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(app_id))
                .then_some(())
        })
        .unwrap_or_else(|| panic!("{app_id} never appeared"));
    }

    fn spawn_client(&self, app_id: &str, color: &str) {
        self.action(&format!("spawn {CLIENT} --app-id {app_id} --color {color}"));
    }

    fn screenshot(&self) -> Image {
        self.screenshot_of(None)
    }

    fn screenshot_of(&self, output: Option<&str>) -> Image {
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
    fn wait_for(&self, ok: impl Fn(&Image) -> bool, what: &str) {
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
    fn wait_for_pixels(&self, want: &[((u32, u32), [u8; 3])]) {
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

impl Drop for Agentwm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Image {
    width: u32,
    data: Vec<u8>,
}

impl Image {
    fn read(path: &Path) -> Image {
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

    fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }
}

/// How long to wait for something that must happen. Only a real failure takes this long; what
/// must happen in time is measured by its own test.
const PATIENCE: Duration = Duration::from_secs(60);

fn wait_for<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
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
fn side_by_side<T: Sync, R: Send>(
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

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

#[test]
fn scrolling_layout_end_to_end() {
    let agentwm = Agentwm::start("scroll", "");
    assert!(matches!(
        agentwm.send(Request::Version),
        Reply::Version { .. }
    ));

    for (id, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        agentwm.spawn_client(id, color);
        wait_for(PATIENCE, || {
            agentwm
                .windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(id))
                .then_some(())
        })
        .unwrap_or_else(|| panic!("{id} never appeared"));
    }

    // 1280 wide, 8 px gaps, half-width columns: 628 px each. The newest window (blue) has
    // focus, so the view scrolls right and red is pushed out of view.
    agentwm.expect_geometry("green", (8, 8, 628, 704));
    agentwm.expect_geometry("blue", (644, 8, 628, 704));
    let red = agentwm.window("red");
    assert!(agentwm.window("blue").focused && !red.visible);
    agentwm.wait_for_pixels(&[((320, 360), GREEN), ((960, 360), BLUE), ((640, 360), CLEAR)]);

    // Focus green and move it into red's column: red on top, green below, view back at 0.
    agentwm.action("focus-left");
    agentwm.action("consume-or-expel-left");
    agentwm.expect_geometry("red", (8, 8, 628, 348));
    agentwm.expect_geometry("green", (8, 364, 628, 348));
    assert!(agentwm.window("green").focused);
    agentwm.wait_for_pixels(&[((320, 180), RED), ((320, 540), GREEN), ((960, 360), BLUE)]);

    // Full width for the focused column, then close the focused window.
    agentwm.action("toggle-full-width");
    agentwm.expect_geometry("green", (8, 364, 1264, 348));
    agentwm.action("close-window");
    wait_for(PATIENCE, || (agentwm.windows().len() == 2).then_some(()))
        .expect("green did not close");

    agentwm.action("quit");
}

#[test]
fn the_window_list_names_the_process() {
    let agentwm = Agentwm::start("pid", "");
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    let red = agentwm.window("red");
    let pid = red.pid.unwrap_or_else(|| panic!("no pid: {red:?}"));
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap();
    let args: Vec<_> = cmdline
        .split(|b| *b == 0)
        .map(String::from_utf8_lossy)
        .collect();
    assert!(
        args[0].ends_with("agentwm-test-client") && args.iter().any(|a| a == "red"),
        "{args:?}"
    );
}

#[test]
fn bad_requests_get_errors() {
    let agentwm = Agentwm::start("errors", "");
    assert!(matches!(
        agentwm.send(Request::Action {
            action: "fly-away".into()
        }),
        Reply::Error { .. }
    ));
    assert!(matches!(
        agentwm.send(Request::Screenshot {
            path: "/nonexistent/dir/x.png".into(),
            output: None,
        }),
        Reply::Error { .. }
    ));
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

#[test]
fn popups_draw_over_neighbouring_windows() {
    let agentwm = Agentwm::start("popup", "");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id left --color ff0000 --popup ffff00"
    ));
    agentwm.expect_geometry("left", (8, 8, 628, 704));
    agentwm.spawn_client("right", "0000ff");
    agentwm.expect_geometry("right", (644, 8, 628, 704));

    // The popup hangs off the middle of left's right edge (x 636..836, y 360..460) and so
    // covers part of the right window, which was mapped later.
    agentwm.wait_for_pixels(&[
        ((740, 410), [255, 255, 0]),
        ((900, 410), BLUE),
        ((320, 410), RED),
    ]);
}

#[test]
fn layouts_switch_live_and_keep_order() {
    let agentwm = Agentwm::start("layouts", "[layout]\nmaster_ratio = 0.5\n");
    for (id, color, x) in [
        ("red", "ff0000", 8),
        ("green", "00ff00", 644),
        ("blue", "0000ff", 644),
    ] {
        agentwm.spawn_client(id, color);
        agentwm.expect_geometry(id, (x, 8, 628, 704));
    }
    let order = |agentwm: &Agentwm| -> Vec<String> {
        agentwm
            .windows()
            .into_iter()
            .filter_map(|w| w.app_id)
            .collect()
    };
    assert_eq!(order(&agentwm), ["red", "green", "blue"]);

    agentwm.action("set-layout master");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.expect_geometry("green", (644, 8, 628, 348));
    agentwm.expect_geometry("blue", (644, 364, 628, 348));
    assert!(agentwm.window("blue").focused);
    agentwm.wait_for_pixels(&[((320, 360), RED), ((960, 180), GREEN), ((960, 540), BLUE)]);

    agentwm.action("promote");
    agentwm.expect_geometry("blue", (8, 8, 628, 704));
    assert_eq!(order(&agentwm), ["blue", "red", "green"]);

    agentwm.action("set-layout monocle");
    agentwm.expect_geometry("blue", (8, 8, 1264, 704));
    let hidden: Vec<_> = agentwm
        .windows()
        .into_iter()
        .filter(|w| !w.visible)
        .collect();
    assert_eq!(hidden.len(), 2);
    agentwm.wait_for_pixels(&[((100, 100), BLUE), ((1200, 650), BLUE)]);
    agentwm.action("focus-right");
    agentwm.wait_for_pixels(&[((100, 100), RED), ((1200, 650), RED)]);

    agentwm.action("set-layout scrolling");
    assert_eq!(order(&agentwm), ["blue", "red", "green"]);
    assert!(agentwm.window("red").focused);
    // The scrolling layout kept its view; red is already in it, so nothing scrolls.
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.expect_geometry("green", (644, 8, 628, 704));
}

#[test]
fn bindings_work_from_the_keyboard_with_a_layout_toggle_option() {
    // The xkb option turns Shift into a layout switch while Alt is held; Alt+Shift bindings
    // must still fire.
    let agentwm = Agentwm::start_with_env(
        "keys",
        "mod_key = \"alt\"\n[layout]\nenabled = [\"scrolling\", \"master\"]\n",
        &[
            ("XKB_DEFAULT_LAYOUT", "tr,us"),
            ("XKB_DEFAULT_OPTIONS", "grp:alt_shift_toggle"),
        ],
    );
    const ALT: u32 = 56;
    const SHIFT: u32 = 42;
    const KEY_H: u32 = 35;
    const KEY_N: u32 = 49;
    for (id, color) in [("red", "ff0000"), ("green", "00ff00")] {
        agentwm.spawn_client(id, color);
        agentwm.wait_for_window(id);
    }
    agentwm.expect_geometry("green", (644, 8, 628, 704));

    agentwm.chord(&[ALT, SHIFT, KEY_H]);
    agentwm.expect_geometry("green", (8, 8, 628, 704));
    agentwm.expect_geometry("red", (644, 8, 628, 704));

    agentwm.chord(&[SHIFT, ALT, KEY_H]);
    agentwm.chord(&[ALT, KEY_N]);
    // Master with the default ratio of 0.55.
    agentwm.expect_geometry("green", (8, 8, 692, 704));
    agentwm.expect_geometry("red", (708, 8, 564, 704));
    agentwm.chord(&[ALT, SHIFT, KEY_N]);
    agentwm.expect_geometry("green", (8, 8, 628, 704));
    agentwm.chord(&[ALT, KEY_H]);
    assert!(agentwm.window("green").focused);
}

#[test]
fn dwindle_and_strip_with_real_clients() {
    let agentwm = Agentwm::start("dwindle", "[layout]\ndefault = \"dwindle\"\n");
    for (id, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        agentwm.spawn_client(id, color);
        agentwm.wait_for_window(id);
    }
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.expect_geometry("green", (644, 8, 628, 348));
    agentwm.expect_geometry("blue", (644, 364, 628, 348));
    agentwm.wait_for_pixels(&[((320, 360), RED), ((960, 180), GREEN), ((960, 540), BLUE)]);

    agentwm.action("toggle-split");
    agentwm.expect_geometry("green", (644, 8, 310, 704));
    agentwm.expect_geometry("blue", (962, 8, 310, 704));

    // Half-height rows, scrolled down to the focused (newest) row.
    agentwm.action("set-layout strip");
    agentwm.expect_geometry("green", (8, 8, 1264, 348));
    agentwm.expect_geometry("blue", (8, 364, 1264, 348));
    assert!(!agentwm.window("red").visible);
    agentwm.action("consume-or-expel-up");
    agentwm.expect_geometry("green", (8, 364, 628, 348));
    agentwm.expect_geometry("blue", (644, 364, 628, 348));
    agentwm.wait_for_pixels(&[((640, 180), RED), ((320, 540), GREEN), ((960, 540), BLUE)]);
}

#[test]
fn workspaces_come_and_go_and_keep_their_windows_and_layouts() {
    const META: u32 = 125;
    const SHIFT: u32 = 42;
    const KEY_1: u32 = 2;
    const KEY_2: u32 = 3;
    let agentwm = Agentwm::start(
        "workspaces",
        "[workspaces]\nlayouts = [\"scrolling\", \"master\"]\n",
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (644, 8, 628, 704));

    agentwm.chord(&[META, KEY_2]);
    agentwm.wait_for_pixels(&[((320, 360), CLEAR), ((960, 360), CLEAR)]);
    let red = agentwm.window("red");
    assert!(!red.visible && red.workspace == 1, "{red:?}");
    agentwm.spawn_client("blue", "0000ff");
    agentwm.expect_geometry("blue", (8, 8, 1264, 704));
    assert_eq!(agentwm.window("blue").workspace, 2);
    agentwm.wait_for_pixels(&[((320, 360), BLUE), ((960, 360), BLUE)]);

    agentwm.chord(&[META, SHIFT, KEY_1]);
    agentwm.wait_for_pixels(&[((640, 360), CLEAR)]);
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    let summary = |workspaces: &[agentwm_ipc::WorkspaceInfo]| -> Vec<_> {
        workspaces
            .iter()
            .map(|w| (w.number, w.layout.clone(), w.windows.len(), w.active))
            .collect()
    };
    let s = |n, l: &str, w, a| (n, l.to_string(), w, a);
    // The emptied workspace stays while it is shown; the last one is always empty.
    assert_eq!(
        summary(&workspaces),
        vec![
            s(1, "scrolling", 3, false),
            s(2, "master", 0, true),
            s(3, "scrolling", 0, false)
        ]
    );

    agentwm.action("focus-workspace-previous");
    let blue = agentwm.window("blue");
    assert!(
        blue.visible && blue.focused && blue.workspace == 1,
        "{blue:?}"
    );
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    assert_eq!(
        summary(&workspaces),
        vec![s(1, "scrolling", 3, true), s(2, "scrolling", 0, false)],
        "the empty one left behind went away"
    );
    // A number past the end shows the empty one at the end.
    agentwm.action("focus-workspace 9");
    assert_eq!(active_workspace(&agentwm), 2);
    assert!(!agentwm.window("blue").visible);
}

#[test]
fn the_floating_layout_lets_every_window_float() {
    let agentwm = Agentwm::start("floating-layout", "[animations]\nenabled = false\n");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (644, 8, 628, 704));

    // The windows float where they were tiled.
    agentwm.action("set-layout floating");
    agentwm.expect_geometry("green", (644, 8, 628, 704));
    assert!(agentwm.window("red").floating && agentwm.window("green").focused);

    // New windows open at the size their program picks, centred, then in a cascade.
    agentwm.spawn_client("blue", "0000ff");
    agentwm.expect_geometry("blue", (490, 260, 300, 200));
    agentwm.spawn_client("red2", "ff0000");
    agentwm.expect_geometry("red2", (530, 300, 300, 200));
    agentwm.wait_for_pixels(&[((500, 270), BLUE), ((700, 400), RED), ((900, 100), GREEN)]);
    agentwm.action("toggle-floating");
    assert!(agentwm.window("red2").floating, "nothing to tile here");

    // Back to tiling, every window takes part again; the view follows the focused one.
    agentwm.action("set-layout scrolling");
    agentwm.expect_geometry("red2", (644, 8, 628, 704));
    agentwm.expect_geometry("blue", (8, 8, 628, 704));
    let windows = [agentwm.window("blue"), agentwm.window("red2")];
    assert!(windows.iter().all(|w| !w.floating), "{windows:?}");
}

#[test]
fn floating_windows_rules_and_mouse() {
    const META: u32 = 125;
    const BTN_LEFT: u32 = 272;
    const BTN_RIGHT: u32 = 273;
    let agentwm = Agentwm::start(
        "floating",
        r#"
        [[rules]]
        app_id = "^calc$"
        floating = true
        width = 400
        height = 300

        [[rules]]
        app_id = "^picker$"
        floating = true

        [[rules]]
        app_id = "^mail$"
        workspace = 2
        "#,
    );
    let pointer = |x: f64, y: f64| {
        assert_eq!(agentwm.send(Request::PointerMotion { x, y }), Reply::Ok);
    };
    let button = |button: u32, pressed: bool| {
        assert_eq!(
            agentwm.send(Request::PointerButton { button, pressed }),
            Reply::Ok
        );
    };

    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.spawn_client("calc", "0000ff");
    agentwm.expect_geometry("calc", (440, 210, 400, 300));
    assert!(agentwm.window("calc").floating);
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id fixed --color 00ff00 --fixed 320x240"
    ));
    agentwm.expect_geometry("fixed", (480, 240, 320, 240));
    assert!(agentwm.window("fixed").floating && agentwm.window("fixed").focused);
    agentwm.wait_for_pixels(&[((640, 360), GREEN), ((460, 230), BLUE), ((100, 360), RED)]);
    agentwm.spawn_client("picker", "ffff00");
    agentwm.expect_geometry("picker", (490, 260, 300, 200));
    agentwm.spawn_client("mail", "ff00ff");
    agentwm.wait_for_window("mail");
    let mail = agentwm.window("mail");
    assert!(
        mail.workspace == 2 && !mail.visible && !mail.floating,
        "{mail:?}"
    );

    // Mod + left drag moves, Mod + right drag near a corner resizes from that corner.
    agentwm.key(META, true);
    pointer(640.0, 360.0);
    button(BTN_LEFT, true);
    pointer(740.0, 410.0);
    button(BTN_LEFT, false);
    agentwm.expect_geometry("picker", (590, 310, 300, 200));
    pointer(880.0, 500.0);
    button(BTN_RIGHT, true);
    pointer(930.0, 550.0);
    button(BTN_RIGHT, false);
    agentwm.key(META, false);
    agentwm.expect_geometry("picker", (590, 310, 350, 250));
    agentwm.wait_for_pixels(&[((900, 520), [255, 255, 0])]);

    agentwm.action("toggle-floating");
    agentwm.expect_geometry("picker", (644, 8, 628, 704));
    assert!(!agentwm.window("picker").floating);
    agentwm.action("switch-focus-floating");
    assert!(agentwm.window("fixed").focused);
}

#[test]
fn a_floating_window_is_not_pulled_smaller_than_its_client_accepts() {
    const META: u32 = 125;
    const BTN_RIGHT: u32 = 273;
    let agentwm = Agentwm::start(
        "floating-min",
        r#"
        [[rules]]
        app_id = "^small$"
        floating = true
        width = 400
        height = 300
        "#,
    );
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id small --color 0000ff --min 300x200"
    ));
    agentwm.expect_geometry("small", (440, 210, 400, 300));
    let pointer = |x: f64, y: f64| {
        assert_eq!(agentwm.send(Request::PointerMotion { x, y }), Reply::Ok);
    };
    let button = |pressed: bool| {
        assert_eq!(
            agentwm.send(Request::PointerButton {
                button: BTN_RIGHT,
                pressed
            }),
            Reply::Ok
        );
    };

    // Pulling the top left corner far past the other one stops at the smallest size, with the
    // bottom right corner where it was, as in Hyprland.
    agentwm.key(META, true);
    pointer(450.0, 220.0);
    button(true);
    pointer(800.0, 500.0);
    button(false);
    agentwm.key(META, false);
    agentwm.expect_geometry("small", (540, 310, 300, 200));
}

#[test]
fn floating_windows_snap_to_edges_and_corners() {
    const META: u32 = 125;
    const BTN_LEFT: u32 = 272;
    let agentwm = Agentwm::start(
        "snap",
        "[animations]\nenabled = false\n[[rules]]\napp_id = \"^blue$\"\nfloating = true\n",
    );
    let pointer = |x: f64, y: f64| {
        assert_eq!(agentwm.send(Request::PointerMotion { x, y }), Reply::Ok);
    };
    let button = |pressed: bool| {
        let button = BTN_LEFT;
        assert_eq!(
            agentwm.send(Request::PointerButton { button, pressed }),
            Reply::Ok
        );
    };
    agentwm.spawn_client("blue", "0000ff");
    agentwm.expect_geometry("blue", (490, 260, 300, 200));

    // Against the left edge the left half lights up, and the window takes it when dropped.
    agentwm.key(META, true);
    pointer(640.0, 360.0);
    button(true);
    pointer(0.0, 360.0);
    wait_for(PATIENCE, || {
        let [r, _, b] = agentwm.screenshot().rgb(400, 600);
        (b > r + 30 && b < 200).then_some(())
    })
    .expect("no snap preview under the window");
    assert!(close(agentwm.screenshot().rgb(900, 600), CLEAR));
    button(false);
    agentwm.expect_geometry("blue", (8, 8, 628, 704));
    agentwm.wait_for_pixels(&[((400, 600), BLUE), ((140, 130), BLUE), ((900, 600), CLEAR)]);

    // A corner takes a quarter, the top edge everything.
    pointer(300.0, 300.0);
    button(true);
    pointer(1279.0, 719.0);
    button(false);
    agentwm.expect_geometry("blue", (644, 364, 628, 348));
    pointer(900.0, 500.0);
    button(true);
    pointer(640.0, 0.0);
    button(false);
    agentwm.expect_geometry("blue", (8, 8, 1264, 704));
    agentwm.key(META, false);
    assert!(agentwm.window("blue").floating);
}

#[test]
fn tiled_windows_swap_and_resize_with_the_mouse() {
    const META: u32 = 125;
    const BTN_LEFT: u32 = 272;
    const BTN_RIGHT: u32 = 273;
    let agentwm = Agentwm::start("tiled-mouse", "");
    let pointer = |x: f64, y: f64| {
        assert_eq!(agentwm.send(Request::PointerMotion { x, y }), Reply::Ok);
    };
    let button = |button: u32, pressed: bool| {
        assert_eq!(
            agentwm.send(Request::PointerButton { button, pressed }),
            Reply::Ok
        );
    };
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (644, 8, 628, 704));

    // While dragged, the window follows the pointer above the others.
    agentwm.key(META, true);
    pointer(320.0, 360.0);
    button(BTN_LEFT, true);
    pointer(960.0, 380.0);
    agentwm.expect_geometry("red", (648, 28, 628, 704));
    agentwm.wait_for_pixels(&[((700, 360), RED)]);
    button(BTN_LEFT, false);
    agentwm.expect_geometry("red", (644, 8, 628, 704));
    agentwm.expect_geometry("green", (8, 8, 628, 704));
    assert!(agentwm.window("red").focused);

    // Grabbed by its right half, green widens as the pointer moves right.
    pointer(600.0, 360.0);
    button(BTN_RIGHT, true);
    pointer(700.0, 360.0);
    button(BTN_RIGHT, false);
    agentwm.key(META, false);
    let wide = wait_for(PATIENCE, || {
        let g = agentwm.window("green");
        (g.width > 700).then_some(g)
    })
    .expect("green did not widen");
    assert!((725..=731).contains(&wide.width), "{wide:?}");
    assert!(agentwm.window("green").focused);
}

#[test]
fn master_stack_heights_follow_the_mouse() {
    const META: u32 = 125;
    const BTN_RIGHT: u32 = 273;
    let agentwm = Agentwm::start("master-mouse", "[layout]\ndefault = \"master\"\n");
    for (id, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        agentwm.spawn_client(id, color);
        agentwm.wait_for_window(id);
    }
    agentwm.expect_geometry("green", (708, 8, 564, 348));
    agentwm.expect_geometry("blue", (708, 364, 564, 348));

    agentwm.key(META, true);
    for req in [
        Request::PointerMotion {
            x: 1100.0,
            y: 300.0,
        },
        Request::PointerButton {
            button: BTN_RIGHT,
            pressed: true,
        },
        Request::PointerMotion {
            x: 1100.0,
            y: 400.0,
        },
        Request::PointerButton {
            button: BTN_RIGHT,
            pressed: false,
        },
    ] {
        assert_eq!(agentwm.send(req), Reply::Ok);
    }
    agentwm.key(META, false);
    agentwm.expect_geometry("green", (708, 8, 564, 448));
    agentwm.expect_geometry("blue", (708, 464, 564, 248));
    agentwm.expect_geometry("red", (8, 8, 692, 704));
}

#[test]
fn undo_and_redo_from_the_keyboard() {
    const META: u32 = 125;
    const SHIFT: u32 = 42;
    const KEY_Z: u32 = 44;
    const BTN_LEFT: u32 = 272;
    let agentwm = Agentwm::start("undo", "");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (644, 8, 628, 704));

    agentwm.action("move-left");
    agentwm.expect_geometry("green", (8, 8, 628, 704));
    agentwm.chord(&[META, KEY_Z]);
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.expect_geometry("green", (644, 8, 628, 704));

    // A mouse swap is one step.
    agentwm.key(META, true);
    for req in [
        Request::PointerMotion { x: 320.0, y: 360.0 },
        Request::PointerButton {
            button: BTN_LEFT,
            pressed: true,
        },
        Request::PointerMotion { x: 700.0, y: 360.0 },
        Request::PointerMotion { x: 960.0, y: 360.0 },
        Request::PointerButton {
            button: BTN_LEFT,
            pressed: false,
        },
    ] {
        assert_eq!(agentwm.send(req), Reply::Ok);
    }
    agentwm.key(META, false);
    agentwm.expect_geometry("red", (644, 8, 628, 704));
    agentwm.chord(&[META, KEY_Z]);
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.chord(&[META, SHIFT, KEY_Z]);
    agentwm.expect_geometry("red", (644, 8, 628, 704));
    agentwm.expect_geometry("green", (8, 8, 628, 704));
}

#[test]
fn windows_glide_to_their_places() {
    let agentwm = Agentwm::start("anim", "");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (644, 8, 628, 704));
    agentwm.wait_for_pixels(&[((320, 360), RED), ((960, 360), GREEN)]);

    // Slowed down a thousand times, every animation is caught at its start.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        "[animations]\nslowdown = 1000\n",
    )
    .unwrap();
    agentwm.action("reload-config");
    agentwm.action("move-left");
    agentwm.expect_geometry("green", (8, 8, 628, 704));
    let shot = agentwm.screenshot();
    assert!(
        close(shot.rgb(320, 360), RED),
        "red is still on the left while it moves"
    );
    assert!(close(shot.rgb(960, 360), GREEN));

    agentwm.action("focus-workspace 2");
    let shot = agentwm.screenshot();
    assert!(
        close(shot.rgb(320, 360), RED),
        "workspace 1 still fills the view"
    );

    agentwm.spawn_client("blue", "0000ff");
    agentwm.expect_geometry("blue", (8, 8, 628, 704));
    std::thread::sleep(Duration::from_millis(200));
    let shot = agentwm.screenshot();
    assert!(!close(shot.rgb(320, 360), BLUE), "a new window fades in");
}

#[test]
fn closing_windows_and_animation_styles() {
    let agentwm = Agentwm::start("anim-styles", "");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (644, 8, 628, 704));
    agentwm.wait_for_pixels(&[((320, 360), RED), ((960, 360), GREEN)]);

    // Slowed down a thousand times, a closed window is still drawn from its last picture.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        "[animations]\nslowdown = 1000\n",
    )
    .unwrap();
    agentwm.action("reload-config");
    agentwm.action("close-window");
    wait_for(PATIENCE, || {
        agentwm
            .windows()
            .iter()
            .all(|w| w.app_id.as_deref() != Some("green"))
            .then_some(())
    })
    .expect("green did not close");
    assert!(
        close(agentwm.screenshot().rgb(960, 360), GREEN),
        "green fades out from its picture"
    );

    // A two second linear vertical slide, looked at part way: workspace 1 has moved up but
    // not sideways.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        "[animations.workspace_switch]\nstyle = \"slide-vertical\"\nduration_ms = 2000\ncurve = \"linear\"\n",
    )
    .unwrap();
    agentwm.action("reload-config");
    agentwm.action("focus-workspace 2");
    std::thread::sleep(Duration::from_millis(800));
    let shot = agentwm.screenshot();
    assert!(
        close(shot.rgb(320, 100), RED),
        "red still covers the top, so it did not go sideways"
    );
    assert!(close(shot.rgb(320, 650), CLEAR), "red has moved up");
}

fn reddish([r, g, b]: [u8; 3]) -> bool {
    r > 100 && g < 80 && b < 80
}

fn greenish([r, g, b]: [u8; 3]) -> bool {
    g > 80 && r < 60 && b < 90
}

/// Whether the notice at the top of the screen has an icon of `colour` (red for an error,
/// green for a note): enough such pixels where it lies.
fn notice_icon(shot: &Image, colour: fn([u8; 3]) -> bool) -> bool {
    let mut n = 0;
    for y in (16..320).step_by(2) {
        for x in (300..980).step_by(2) {
            n += usize::from(colour(shot.rgb(x, y)));
        }
    }
    n > 40
}

#[test]
fn config_reloads_by_itself_and_errors_show_on_screen() {
    let agentwm = Agentwm::start("hot-reload", "");
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    agentwm.spawn_client("blue", "0000ff");
    agentwm.expect_geometry("blue", (8, 8, 628, 704));

    // No reload command: agentwm notices the file changed.
    std::fs::write(&cfg, "[layout]\nouter_gap = 40\n").unwrap();
    agentwm.expect_geometry("blue", (40, 40, 596, 640));
    agentwm.wait_for(
        |shot| notice_icon(shot, greenish),
        "a green 'reloaded' notice",
    );

    // A broken file keeps the old settings and shows the error until it is fixed.
    std::fs::write(&cfg, "[layout]\nouter_gap = \"wide\"\n").unwrap();
    agentwm.wait_for(|shot| notice_icon(shot, reddish), "a red error notice");
    assert_eq!(
        agentwm.send(Request::Version),
        Reply::Version {
            version: env!("CARGO_PKG_VERSION").into()
        }
    );
    agentwm.expect_geometry("blue", (40, 40, 596, 640));
    std::thread::sleep(Duration::from_millis(3000));
    assert!(
        notice_icon(&agentwm.screenshot(), reddish),
        "errors stay up"
    );

    std::fs::write(&cfg, "[layout]\nouter_gap = 20\n").unwrap();
    agentwm.expect_geometry("blue", (20, 20, 616, 680));
    agentwm.wait_for(
        |shot| notice_icon(shot, greenish) && !notice_icon(shot, reddish),
        "the error replaced by 'reloaded'",
    );
}

#[test]
fn a_broken_config_at_start_falls_back_to_the_defaults() {
    let agentwm = Agentwm::start("broken-start", "[layout]\ngap = [1, 2]\n");
    agentwm.wait_for(|shot| notice_icon(shot, reddish), "a red error notice");
    agentwm.spawn_client("blue", "0000ff");
    agentwm.expect_geometry("blue", (8, 8, 628, 704));
}

fn outputs(agentwm: &Agentwm) -> Vec<(String, i32, i32, i32, i32, f64, bool)> {
    let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
        panic!("no output list");
    };
    outputs
        .into_iter()
        .filter(|o| o.agent.is_none())
        .map(|o| (o.name, o.x, o.y, o.width, o.height, o.scale, o.focused))
        .collect()
}

/// Screen, number, layout, window count and whether it is shown, for every workspace.
fn workspace_list(agentwm: &Agentwm) -> Vec<(String, usize, String, usize, bool)> {
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    workspaces
        .into_iter()
        .map(|w| (w.output, w.number, w.layout, w.windows.len(), w.active))
        .collect()
}

#[test]
fn every_screen_has_its_own_workspaces() {
    let config = "[animations]\nenabled = false\n[outputs.\"HEADLESS-2\"]\nscale = 2.0\n";
    let agentwm = Agentwm::start_full("screens", config, &[], "1280x720,1600x1200");
    let one = |focused| ("HEADLESS-1".to_string(), 0, 0, 1280, 720, 1.0, focused);
    let two = |x, focused| ("HEADLESS-2".to_string(), x, 0, 800, 600, 2.0, focused);
    assert_eq!(outputs(&agentwm), vec![one(true), two(1280, false)]);

    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.action("focus-output-right");
    assert_eq!(outputs(&agentwm), vec![one(false), two(1280, true)]);
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (1288, 8, 388, 584));
    let on = |output: &str, x, y, color| {
        wait_for(PATIENCE, || {
            close(agentwm.screenshot_of(Some(output)).rgb(x, y), color).then_some(())
        })
        .unwrap_or_else(|| {
            let got = agentwm.screenshot_of(Some(output)).rgb(x, y);
            panic!("{output} at {x},{y}: want {color:?}, got {got:?}")
        })
    };
    on("HEADLESS-2", 400, 600, GREEN);
    on("HEADLESS-1", 320, 360, RED);

    // A workspace switch changes only the focused screen.
    agentwm.action("focus-workspace 2");
    assert!(agentwm.window("red").visible && !agentwm.window("green").visible);
    on("HEADLESS-2", 400, 600, CLEAR);
    on("HEADLESS-1", 320, 360, RED);
    agentwm.action("focus-workspace 1");
    assert!(agentwm.window("green").focused);

    agentwm.action("set-layout master");
    let s = |o: &str, n, l: &str, w, a| (o.to_string(), n, l.to_string(), w, a);
    assert_eq!(
        workspace_list(&agentwm),
        vec![
            s("HEADLESS-1", 1, "scrolling", 1, true),
            s("HEADLESS-1", 2, "scrolling", 0, false),
            s("HEADLESS-2", 1, "master", 1, true),
            s("HEADLESS-2", 2, "scrolling", 0, false),
        ]
    );

    // The window follows when sent to the other screen.
    agentwm.action("move-to-output-left");
    agentwm.expect_geometry("green", (644, 8, 628, 704));
    assert!(agentwm.window("green").focused);
    assert_eq!(outputs(&agentwm), vec![one(true), two(1280, false)]);

    // Screens move when the config says so.
    let path = agentwm.dir.join("cfg/agentwm/config.toml");
    std::fs::write(&path, format!("{config}position = {{ x = -800, y = 0 }}\n")).unwrap();
    wait_for(PATIENCE, || {
        (outputs(&agentwm) == vec![one(true), two(-800, false)]).then_some(())
    })
    .unwrap_or_else(|| panic!("screens did not move: {:?}", outputs(&agentwm)));
    agentwm.expect_geometry("red", (8, 8, 628, 704));

    // A workspace moves to another screen whole, keeps its id and is shown there.
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    let id = workspaces
        .iter()
        .find(|w| w.active && w.output == "HEADLESS-1")
        .unwrap()
        .id;
    agentwm.action("move-workspace-to-output-left");
    agentwm.expect_geometry("red", (-792, 8, 388, 584));
    assert_eq!(outputs(&agentwm), vec![one(false), two(-800, true)]);
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    let moved = workspaces.iter().find(|w| w.id == id).unwrap();
    assert!(moved.output == "HEADLESS-2" && moved.active, "{moved:?}");
    assert!(agentwm.window("green").focused);
    on("HEADLESS-1", 320, 360, CLEAR);
}

/// A swipe of `steps` moves 20 ms apart, held still for `pause_ms` before the fingers lift.
fn swipe(agentwm: &Agentwm, fingers: u32, steps: u32, dx: f64) {
    swipe_paused(agentwm, fingers, steps, dx, 0);
}

fn swipe_paused(agentwm: &Agentwm, fingers: u32, steps: u32, dx: f64, pause_ms: u64) {
    use agentwm_ipc::SwipePhase::*;
    let send = |phase, dx, time_us| {
        assert_eq!(
            agentwm.send(Request::Swipe {
                phase,
                fingers,
                dx,
                dy: 0.0,
                time_us,
            }),
            Reply::Ok
        );
    };
    send(Begin, 0.0, 0);
    for i in 1..=steps {
        send(Update, dx, i as u64 * 20_000);
    }
    send(End, 0.0, steps as u64 * 20_000 + pause_ms * 1000);
}

fn active_workspace(agentwm: &Agentwm) -> usize {
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    workspaces.iter().find(|w| w.active).unwrap().number
}

#[test]
fn touchpad_swipes_scroll_the_view_and_switch_workspaces() {
    let agentwm = Agentwm::start("swipes", "[animations]\nenabled = false\n");
    for (app, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        agentwm.spawn_client(app, color);
        agentwm.wait_for_window(app);
    }
    agentwm.action("focus-first");
    agentwm.expect_geometry("red", (8, 8, 628, 704));

    // Three fingers to the left: the view follows and settles on the nearest snapping point,
    // here the next column centred, which gets the focus.
    swipe(&agentwm, 3, 15, -10.0);
    agentwm.expect_geometry("green", (326, 8, 628, 704));
    assert!(agentwm.window("green").focused);

    // Four fingers far enough to the left: the next workspace.
    swipe(&agentwm, 4, 25, -10.0);
    assert_eq!(active_workspace(&agentwm), 2);
    assert!(!agentwm.window("green").visible);
    // A short swipe back, held still before letting go, is not enough and stays.
    swipe_paused(&agentwm, 4, 5, 10.0, 300);
    assert_eq!(active_workspace(&agentwm), 2);
    swipe(&agentwm, 4, 25, 10.0);
    assert_eq!(active_workspace(&agentwm), 1);
    // Two fingers are left to the programs (scrolling).
    swipe(&agentwm, 2, 25, -10.0);
    assert_eq!(active_workspace(&agentwm), 1);
}

#[test]
fn a_held_workspace_swipe_shows_both_workspaces() {
    use agentwm_ipc::SwipePhase::*;
    let agentwm = Agentwm::start("held-swipe", "");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.action("focus-workspace 2");
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (8, 8, 628, 704));
    agentwm.action("focus-workspace 1");
    agentwm.wait_for_pixels(&[((320, 360), RED)]);

    let send = |phase, dx: f64, t: u64| {
        agentwm.send(Request::Swipe {
            phase,
            fingers: 4,
            dx,
            dy: 0.0,
            time_us: t * 20_000,
        })
    };
    send(Begin, 0.0, 0);
    for t in 1..=15 {
        send(Update, -10.0, t);
    }
    // Half way: the first workspace has slid half out to the left, the second half in.
    agentwm.wait_for_pixels(&[((320, 360), CLEAR), ((900, 360), GREEN)]);
    send(End, 0.0, 16);
    agentwm.wait_for_pixels(&[((320, 360), GREEN)]);
    assert_eq!(active_workspace(&agentwm), 2);
}

#[test]
fn an_agent_works_on_its_own_screen_without_touching_the_user() {
    const META: u32 = 125;
    const KEY_Q: u32 = 16;
    const KEY_A: u32 = 30;
    const BTN_LEFT: u32 = 272;
    let agentwm = Agentwm::start("agent", "[animations]\nenabled = false\n");
    let agents = match agentwm.send(Request::Agents) {
        Reply::Agents { agents } => agents,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(agents.len(), 1);
    assert_eq!(
        (agents[0].name.as_str(), agents[0].output.as_str()),
        ("claude", "AGENT-claude")
    );
    assert_eq!((agents[0].width, agents[0].height), (1280, 800));
    assert_eq!(agents[0].seat, "agent-claude");

    let input = |event: SeatEvent| {
        let agent = "claude".into();
        assert_eq!(
            agentwm.send(Request::AgentInput { agent, event }),
            Reply::Ok
        );
    };
    let key = |code: u32| {
        for pressed in [true, false] {
            input(SeatEvent::Key { code, pressed });
        }
    };
    let click = || {
        for pressed in [true, false] {
            input(SeatEvent::Button {
                button: BTN_LEFT,
                pressed,
            });
        }
    };
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let wait_line = |app: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(app).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{app} never got {line:?}; it got:\n{}", read(app)));
    };
    let launch = |app: &str, color: &str| {
        let command = [CLIENT, "--app-id", app, "--color", color, "--log-input"]
            .iter()
            .map(|s| s.to_string())
            .chain([log(app).display().to_string()])
            .collect();
        let reply = agentwm.send(Request::Launch {
            agent: "claude".into(),
            command,
        });
        assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
        agentwm.wait_for_window(app);
    };

    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    launch("target", "00ff00");
    let target = agentwm.window("target");
    assert_eq!(target.agent.as_deref(), Some("claude"));
    assert_eq!(target.output, "AGENT-claude");
    assert!(target.focused, "a new window gets the agent's focus");
    let user = agentwm.window("user");
    assert_eq!(
        (user.agent.as_deref(), user.output.as_str()),
        (None, "HEADLESS-1")
    );
    assert!(user.focused, "the user's focus stays");

    // Each side sees only its own seat and screen.
    wait_line("user", "seat seat0");
    wait_line("user", "output HEADLESS-1");
    wait_line("user", "seat0 focus");
    wait_line("target", "seat agent-claude");
    wait_line("target", "output AGENT-claude");
    wait_line("target", "agent-claude focus");
    assert!(
        !read("user").to_lowercase().contains("agent"),
        "{}",
        read("user")
    );
    assert!(!read("target").contains("seat0"), "{}", read("target"));
    assert!(!read("target").contains("HEADLESS"), "{}", read("target"));

    // The agent clicks, types and scrolls on its screen; the user's focus stays.
    input(SeatEvent::Motion { x: 300.0, y: 400.0 });
    click();
    key(KEY_A);
    input(SeatEvent::Wheel { dx: 0.0, dy: 1.0 });
    for line in [
        "agent-claude enter",
        "agent-claude button 272 true",
        "agent-claude key 30 true",
    ] {
        wait_line("target", line);
    }
    wait_for(PATIENCE, || {
        read("target").contains("agent-claude axis").then_some(())
    })
    .expect("no wheel");
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    wait_line("user", "seat0 key 30 true");
    assert!(agentwm.window("user").focused);

    // Its pointer cannot leave its screen.
    input(SeatEvent::Motion {
        x: -5000.0,
        y: 99999.0,
    });
    click();
    input(SeatEvent::Motion { x: 300.0, y: 400.0 });

    // Key bindings and window moves are the user's alone: Mod+Q and a Mod+drag from the agent
    // reach the program as plain input.
    let before = agentwm.window("target");
    input(SeatEvent::Key {
        code: META,
        pressed: true,
    });
    key(KEY_Q);
    input(SeatEvent::Button {
        button: BTN_LEFT,
        pressed: true,
    });
    input(SeatEvent::Motion { x: 100.0, y: 100.0 });
    input(SeatEvent::Button {
        button: BTN_LEFT,
        pressed: false,
    });
    input(SeatEvent::Key {
        code: META,
        pressed: false,
    });
    wait_line("target", "agent-claude key 16 true");
    assert_eq!(agentwm.windows().len(), 2);
    agentwm.expect_geometry("target", (before.x, before.y, before.width, before.height));

    // A second program opens beside the first and takes the agent's focus; the agent can give
    // it back, but cannot reach the user's window.
    launch("second", "0000ff");
    assert!(agentwm.window("second").focused);
    assert!(agentwm.window("user").focused);
    wait_line("target", "agent-claude unfocus");
    input(SeatEvent::Focus { window: target.id });
    assert!(agentwm.window("target").focused);
    let reply = agentwm.send(Request::AgentInput {
        agent: "claude".into(),
        event: SeatEvent::Focus { window: user.id },
    });
    assert!(matches!(reply, Reply::Error { .. }), "{reply:?}");
    assert!(agentwm.window("user").focused);

    // The user's focus cannot move to the agent's screen, nor can their windows.
    agentwm.action("focus-output-right");
    agentwm.action("move-to-output-right");
    agentwm.action("move-workspace-to-output-right");
    assert_eq!(agentwm.window("user").output, "HEADLESS-1");
    assert!(agentwm.window("user").focused);

    assert!(
        !read("user").to_lowercase().contains("agent"),
        "{}",
        read("user")
    );
    assert!(!read("target").contains("seat0"), "{}", read("target"));
    assert!(!read("second").contains("seat0"), "{}", read("second"));

    // The agent's screen is drawn only when asked for, and the user's screen never shows it.
    let agent_shot = agentwm.screenshot_of(Some("AGENT-claude"));
    let user_shot = agentwm.screenshot_of(Some("HEADLESS-1"));
    let (green, red) = (
        (0..1280)
            .step_by(16)
            .any(|x| close(agent_shot.rgb(x, 400), GREEN)),
        (0..1280)
            .step_by(16)
            .any(|x| close(user_shot.rgb(x, 360), RED)),
    );
    assert!(
        green && red,
        "agent screen green: {green}, user screen red: {red}"
    );
    assert!(
        !(0..1280)
            .step_by(16)
            .any(|x| close(user_shot.rgb(x, 360), GREEN))
    );

    for bad in [
        Request::AgentInput {
            agent: "nobody".into(),
            event: SeatEvent::Motion { x: 0.0, y: 0.0 },
        },
        Request::Launch {
            agent: "nobody".into(),
            command: vec![CLIENT.into()],
        },
        Request::Launch {
            agent: "claude".into(),
            command: vec![],
        },
    ] {
        assert!(matches!(agentwm.send(bad), Reply::Error { .. }));
    }
}

#[test]
fn an_agent_types_by_meaning_and_runs_layout_actions_on_its_screen_only() {
    const SHIFT: u32 = 42;
    const CTRL: u32 = 29;
    const ALTGR: u32 = 100;
    let agentwm = Agentwm::start(
        "agent-typing",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"tr\"\n",
    );
    let send = |event: SeatEvent| {
        agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event,
        })
    };
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let keys = |app: &str| -> Vec<String> {
        read(app)
            .lines()
            .filter_map(|l| l.strip_prefix("agent-claude key "))
            .map(str::to_string)
            .collect()
    };
    let wait_keys = |app: &str, want: &[&str]| {
        wait_for(PATIENCE, || (keys(app).len() >= want.len()).then_some(()));
        assert_eq!(keys(app), want);
    };
    let launch = |app: &str, color: &str| {
        let command = [CLIENT, "--app-id", app, "--color", color, "--log-input"]
            .iter()
            .map(|s| s.to_string())
            .chain([log(app).display().to_string()])
            .collect();
        let reply = agentwm.send(Request::Launch {
            agent: "claude".into(),
            command,
        });
        assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
        agentwm.wait_for_window(app);
    };

    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    launch("target", "00ff00");
    wait_for(PATIENCE, || {
        read("target").contains("agent-claude focus").then_some(())
    })
    .expect("the agent's window never got its keyboard");

    // Text goes by characters in the user's layout: İ is Shift+i, @ is AltGr+q on Turkish Q.
    assert_eq!(
        send(SeatEvent::Text {
            text: "ğİ@\n".into()
        }),
        Reply::Ok
    );
    wait_keys(
        "target",
        &[
            "26 true",
            "26 false",
            &format!("{SHIFT} true"),
            "40 true",
            "40 false",
            &format!("{SHIFT} false"),
            &format!("{ALTGR} true"),
            "16 true",
            "16 false",
            &format!("{ALTGR} false"),
            "28 true",
            "28 false",
        ],
    );

    // A character the layout lacks fails before anything is typed.
    let before = keys("target").len();
    let reply = send(SeatEvent::Text {
        text: "a中".into()
    });
    assert!(
        matches!(&reply, Reply::Error { message } if message.contains('中')),
        "{reply:?}"
    );
    let reply = send(SeatEvent::Keys {
        keys: vec!["Control_L".into(), "nonsense".into()],
    });
    assert!(matches!(reply, Reply::Error { .. }), "{reply:?}");
    assert_eq!(keys("target").len(), before);

    // A shortcut holds its keys in order and lets them go in reverse.
    assert_eq!(
        send(SeatEvent::Keys {
            keys: vec!["Control_L".into(), "s".into()],
        }),
        Reply::Ok
    );
    wait_for(PATIENCE, || {
        (keys("target").len() >= before + 4).then_some(())
    });
    let shortcut = keys("target").split_off(before);
    assert_eq!(
        shortcut,
        [
            format!("{CTRL} true"),
            "31 true".into(),
            "31 false".into(),
            format!("{CTRL} false")
        ]
    );

    // Layout actions work on the agent's screen and leave the user's alone; anything that
    // reaches beyond it is refused.
    launch("second", "0000ff");
    let action = |action: &str| {
        agentwm.send(Request::AgentAction {
            agent: "claude".into(),
            action: action.into(),
        })
    };
    assert_eq!(action("set-layout monocle"), Reply::Ok);
    let layouts = |output: &str| -> Vec<String> {
        match agentwm.send(Request::Workspaces) {
            Reply::Workspaces { workspaces } => workspaces
                .into_iter()
                .filter(|w| w.output == output && w.active)
                .map(|w| w.layout)
                .collect(),
            other => panic!("unexpected reply {other:?}"),
        }
    };
    assert_eq!(layouts("AGENT-claude"), ["monocle"]);
    assert_ne!(layouts("HEADLESS-1"), ["monocle"]);
    for refused in [
        "spawn foot",
        "quit",
        "focus-output-left",
        "move-to-output-left",
        "reload-config",
    ] {
        let reply = action(refused);
        assert!(matches!(reply, Reply::Error { .. }), "{refused}: {reply:?}");
    }
    assert!(matches!(action("not-an-action"), Reply::Error { .. }));

    // The agent closes its own windows, never the user's.
    let user = agentwm.window("user");
    let reply = agentwm.send(Request::AgentClose {
        agent: "claude".into(),
        window: user.id,
    });
    assert!(matches!(reply, Reply::Error { .. }), "{reply:?}");
    assert_eq!(action("close-window"), Reply::Ok);
    wait_for(PATIENCE, || (agentwm.windows().len() == 2).then_some(()))
        .expect("the agent's focused window never closed");
    let target = agentwm.window("target");
    assert_eq!(
        agentwm.send(Request::AgentClose {
            agent: "claude".into(),
            window: target.id,
        }),
        Reply::Ok
    );
    wait_for(PATIENCE, || (agentwm.windows().len() == 1).then_some(()))
        .expect("the agent's window never closed");
    assert!(agentwm.window("user").focused);
    assert!(
        !read("user").contains("key"),
        "the user's window got keys: {}",
        read("user")
    );
}

#[test]
fn no_agents_means_no_agent_screens() {
    let agentwm = Agentwm::start("noagent", "[agents]\nnames = []\n");
    assert_eq!(
        agentwm.send(Request::Agents),
        Reply::Agents { agents: vec![] }
    );
    match agentwm.send(Request::Outputs) {
        Reply::Outputs { outputs } => {
            assert_eq!(outputs.len(), 1);
            assert_eq!(outputs[0].agent, None);
        }
        other => panic!("unexpected reply {other:?}"),
    }
}

#[test]
fn a_window_asking_to_be_maximized_before_it_maps_still_opens() {
    let agentwm = Agentwm::start("maximized", "[animations]\nenabled = false\n");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id max --color ff0000 --maximized"
    ));
    agentwm.expect_geometry("max", (8, 8, 628, 704));
    agentwm.wait_for_pixels(&[((320, 360), RED)]);
}

#[test]
fn windows_keep_their_own_size_instead_of_being_stretched() {
    let agentwm = Agentwm::start("own-size", "[animations]\nenabled = false\n");
    // GTK 4 says a dialog has a fixed size only after its first configure; it floats then.
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id late --color 0000ff --fixed-late 300x200"
    ));
    agentwm.expect_geometry("late", (490, 260, 300, 200));
    assert!(agentwm.window("late").floating);

    // A tiled window that keeps another size than its place is drawn at that size.
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id stiff --color ff0000 --refuse 300x200"
    ));
    agentwm.expect_geometry("stiff", (8, 8, 300, 200));
    assert!(!agentwm.window("stiff").floating);
    agentwm.wait_for_pixels(&[((100, 100), RED), ((400, 600), CLEAR), ((640, 360), BLUE)]);
}

#[test]
fn windows_that_cannot_shrink_get_room_and_never_cover_their_neighbours() {
    let config = "[layout]\ndefault = \"master\"\n[animations]\nenabled = false\n";
    let spawn = |agentwm: &Agentwm, id: &str, color: &str, min: &str| {
        agentwm.action(&format!(
            "spawn {CLIENT} --app-id {id} --color {color} --min {min}"
        ));
        agentwm.wait_for_window(id);
    };
    let agentwm = Agentwm::start("min-size", config);
    spawn(&agentwm, "red", "ff0000", "0x0");
    // The stack is 704 high: the window that needs 500 gets it, the other the rest.
    spawn(&agentwm, "green", "00ff00", "0x500");
    spawn(&agentwm, "blue", "0000ff", "0x0");
    agentwm.expect_geometry("green", (708, 8, 564, 500));
    agentwm.expect_geometry("blue", (708, 516, 564, 196));

    // 500 and 300 do not fit in one column of 704: the stack takes two, side by side, and
    // both windows get the full height.
    drop(agentwm);
    let agentwm = Agentwm::start("min-size-columns", config);
    spawn(&agentwm, "red", "ff0000", "0x0");
    spawn(&agentwm, "green", "00ff00", "0x500");
    spawn(&agentwm, "blue", "0000ff", "0x300");
    wait_for(PATIENCE, || {
        let (g, b) = (agentwm.window("green"), agentwm.window("blue"));
        (g.y == 8 && b.y == 8 && g.height == 704 && b.height == 704 && g.x < b.x).then_some(())
    })
    .unwrap_or_else(|| panic!("the stack did not split: {:?}", agentwm.windows()));
    assert_eq!(agentwm.window("red").x, 8);

    // A window taller than the screen is cut at the edge gap.
    drop(agentwm);
    let agentwm = Agentwm::start("min-size-cut", config);
    spawn(&agentwm, "tall", "0000ff", "0x800");
    agentwm.expect_geometry("tall", (8, 8, 1264, 800));
    agentwm.wait_for_pixels(&[((640, 700), BLUE), ((640, 716), CLEAR)]);
}

#[test]
fn windows_get_rounded_corners_rings_and_shadows() {
    const MAGENTA: [u8; 3] = [255, 0, 255];
    const CYAN: [u8; 3] = [0, 255, 255];
    const BLACK: [u8; 3] = [0, 0, 0];
    let agentwm = Agentwm::start_with_env(
        "decoration",
        "[layout]\ndefault = \"master\"\ngap = 16\nouter_gap = 16\n\
         [animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 20\n\
         [decoration.border]\nwidth = 4\nactive = \"#ff00ff\"\ninactive = \"#00ffff\"\n\
         [decoration.shadow]\nsoftness = 0\nspread = 0\noffset = { x = 0, y = 12 }\n\
         color = \"#000000\"\ninactive_color = \"#000000\"\n\
         [[rules]]\napp_id = \"^float$\"\nfloating = true\nwidth = 300\nheight = 200\n\
         [[rules]]\napp_id = \"^plain$\"\nborder = false\nshadow = false\ncorner_radius = 0\n",
        // The island lies over the top corner of the right window.
        NO_ISLAND,
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.spawn_client("green", "00ff00");
    agentwm.wait_for_window("green");
    // The points below come from the size each window has once it shares the screen.
    agentwm.expect_geometry("red", (16, 16, 679, 688));
    agentwm.expect_geometry("green", (711, 16, 553, 688));
    let (r, g) = (agentwm.window("red"), agentwm.window("green"));
    let at = |w: &agentwm_ipc::WindowInfo, dx: i32, dy: i32| ((w.x + dx) as u32, (w.y + dy) as u32);
    agentwm.wait_for_pixels(&[
        // The focused window has the active ring, the other the inactive one, outside them.
        (at(&g, -2, 100), MAGENTA),
        (at(&r, -2, 100), CYAN),
        // Corners are cut round; the window shows a little further in.
        (at(&r, 1, 1), CLEAR),
        (at(&r, 20, 20), RED),
        (at(&r, r.width - 2, 1), CLEAR),
        // A tiled window's shadow falls only on the background, not on its neighbour.
        (at(&r, r.width - 3, 300), RED),
        (at(&r, 300, r.height + 10), BLACK),
    ]);

    // A floating window casts its shadow on the window under it.
    agentwm.spawn_client("float", "0000ff");
    agentwm.wait_for_window("float");
    wait_for(PATIENCE, || {
        let f = agentwm.window("float");
        ((f.width, f.height) == (300, 200)).then_some(())
    })
    .expect("the rule gives the float its size");
    let f = agentwm.window("float");
    assert!(f.floating);
    agentwm.wait_for_pixels(&[
        (at(&f, 150, 100), BLUE),
        (at(&f, 150, f.height + 8), BLACK),
        (at(&f, -2, 100), MAGENTA),
    ]);

    // A rule turns it all off for one program.
    agentwm.action("close-window");
    agentwm.spawn_client("plain", "0000ff");
    agentwm.wait_for_window("plain");
    let p = agentwm.window("plain");
    agentwm.wait_for_pixels(&[(at(&p, 0, 0), BLUE), (at(&p, -2, 100), CLEAR)]);
}

#[test]
fn windows_without_focus_dim_and_rules_make_windows_see_through() {
    let agentwm = Agentwm::start(
        "dim",
        "[layout]\ndefault = \"master\"\n[animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 0\ndim_inactive = 0.5\n\
         [decoration.border]\nwidth = 0\n[decoration.shadow]\noff = true\n\
         [[rules]]\napp_id = \"^glass$\"\nopacity = 0.5\n",
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.spawn_client("glass", "0000ff");
    agentwm.wait_for_window("glass");
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3);
    agentwm.wait_for(
        |shot| {
            // Red lost focus: half as bright. Glass has it, and shows the background through.
            near(shot.rgb(300, 300), [128, 0, 0]) && near(shot.rgb(1000, 300), [15, 15, 146])
        },
        "a dimmed red window and a see-through blue one",
    );
}

#[test]
fn a_wallpaper_shows_behind_windows_and_blurred_through_see_through_ones() {
    // Left half green, right half white, stretched over the screen.
    let wall = std::env::temp_dir().join(format!("agentwm-wall-{}.png", std::process::id()));
    {
        let file = std::fs::File::create(&wall).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 2, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[0, 255, 0, 255, 255, 255])
            .unwrap();
    }
    let agentwm = Agentwm::start(
        "wallpaper",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\nblur = 10\n\
             [animations]\nenabled = false\n\
             [decoration]\ncorner_radius = 0\nactive_opacity = 0.5\n\
             [decoration.border]\nwidth = 0\n[decoration.shadow]\noff = true\n",
            wall.display()
        ),
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 4);
    agentwm.wait_for(
        |shot| {
            near(shot.rgb(1000, 360), [255, 255, 255])
                && near(shot.rgb(4, 360), [0, 255, 0])
                && near(shot.rgb(300, 300), [128, 128, 0])
        },
        "the wallpaper, and green through the half see-through red window",
    );
    let _ = std::fs::remove_file(&wall);
}

#[test]
fn windows_open_through_shader_effects_built_in_or_written_by_the_user() {
    // A minute-long wipe: right after the window shows only its top rows are uncovered.
    let agentwm = Agentwm::start(
        "effect-wipe",
        "[animations.window_open]\nstyle = \"shader\"\nshader = \"wipe\"\n\
         duration_ms = 60000\ncurve = \"linear\"\n",
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.wait_for_pixels(&[((300, 9), RED), ((300, 400), CLEAR)]);
    drop(agentwm);

    // A shader of one's own, read from a file: this one paints the opening window blue.
    let file = std::env::temp_dir().join(format!("agentwm-effect-{}.frag", std::process::id()));
    std::fs::write(
        &file,
        "vec4 effect(vec4 color, vec2 coords, vec2 size, float progress) {\n\
         return vec4(0.0, 0.0, 1.0, 1.0);\n}\n",
    )
    .unwrap();
    let agentwm = Agentwm::start(
        "effect-own",
        &format!(
            "[animations.window_open]\nstyle = \"shader\"\nshader = \"{}\"\n\
             duration_ms = 60000\ncurve = \"linear\"\n",
            file.display()
        ),
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.wait_for_pixels(&[((300, 400), BLUE), ((1000, 400), CLEAR)]);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn an_agents_screenshot_never_writes_over_a_file() {
    let agentwm = Agentwm::start("agent-shot", "");
    let shot = |path: &std::path::Path| {
        Command::new(AGENTWM)
            .args(["msg", "screenshot", "--output", "AGENT-claude"])
            .arg(path)
            .env("AGENTWM_SOCKET", &agentwm.socket)
            .env("AGENTWM_AGENT", "claude")
            .output()
            .unwrap()
    };
    let precious = agentwm.dir.join("precious.txt");
    std::fs::write(&precious, "keep me").unwrap();
    let out = shot(&precious);
    assert!(!out.status.success(), "an agent wrote over a file");
    assert_eq!(std::fs::read_to_string(&precious).unwrap(), "keep me");

    // A new file is fine: that is how the MCP server takes the agent's screenshots.
    let fresh = agentwm.dir.join("fresh.png");
    let out = shot(&fresh);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(Image::read(&fresh).width > 0);
}

#[test]
fn a_theme_colours_the_background_and_rings_and_changes_live() {
    let agentwm = Agentwm::start(
        "theme",
        "[theme]\npreset = \"nord\"\n[animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 0\n[decoration.shadow]\noff = true\n",
    );
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    // Nord's background and its accent on the focused window's ring.
    agentwm.wait_for_pixels(&[((1000, 360), [46, 52, 64]), ((6, 300), [136, 192, 208])]);

    std::fs::write(
        &cfg,
        "[theme]\npreset = \"gruvbox-dark\"\naccent = \"#ff0000\"\n[animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 0\n[decoration.shadow]\noff = true\n",
    )
    .unwrap();
    agentwm.wait_for_pixels(&[((1000, 360), [40, 40, 40]), ((6, 300), RED)]);

    // The theme can live in a file of its own; editing that file applies it as well.
    let theme = agentwm.dir.join("cfg/agentwm/theme.toml");
    std::fs::write(&theme, "[theme]\npreset = \"nord\"\n").unwrap();
    std::fs::write(
        &cfg,
        "include = \"theme.toml\"\n[animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 0\n[decoration.shadow]\noff = true\n",
    )
    .unwrap();
    agentwm.wait_for_pixels(&[((1000, 360), [46, 52, 64]), ((6, 300), [136, 192, 208])]);
    std::thread::sleep(Duration::from_millis(1100));
    std::fs::write(
        &theme,
        "[theme]\npreset = \"gruvbox-dark\"\naccent = \"#ff0000\"\n",
    )
    .unwrap();
    agentwm.wait_for_pixels(&[((1000, 360), [40, 40, 40]), ((6, 300), RED)]);
}

/// Workspaces on the user's screens; every test run also has the default agent's screen.
fn without_agents(workspaces: Vec<agentwm_ipc::WorkspaceInfo>) -> Vec<agentwm_ipc::WorkspaceInfo> {
    workspaces
        .into_iter()
        .filter(|w| !w.output.starts_with("AGENT-"))
        .collect()
}

/// Speaks MCP to `agentwm mcp` over its stdin and stdout, one JSON-RPC message per line.
struct McpClient {
    child: Child,
    stdin: std::process::ChildStdin,
    lines: std::sync::mpsc::Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn start(agentwm: &Agentwm, agent: &str) -> McpClient {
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

    fn write(&mut self, message: serde_json::Value) {
        use std::io::Write;
        let mut line = message.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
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
    fn call(&mut self, tool: &str, args: serde_json::Value) -> (String, bool) {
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

    fn call_raw(&mut self, tool: &str, args: serde_json::Value) -> serde_json::Value {
        self.request(
            "tools/call",
            serde_json::json!({ "name": tool, "arguments": args }),
        )
    }

    fn ok(&mut self, tool: &str, args: serde_json::Value) -> String {
        let (text, failed) = self.call(tool, args.clone());
        assert!(!failed, "{tool} {args}: {text}");
        text
    }

    fn fails(&mut self, tool: &str, args: serde_json::Value) -> String {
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

#[test]
fn the_mcp_server_drives_only_the_agents_screen() {
    use serde_json::json;
    let agentwm = Agentwm::start(
        "mcp",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let wait_line = |app: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(app).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{app} never got {line:?}; it got:\n{}", read(app)));
    };
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");

    let mut mcp = McpClient::start(&agentwm, "claude");
    let tools = mcp.request("tools/list", json!({}));
    let mut names: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "choose_file",
            "click",
            "clipboard",
            "close",
            "double_click",
            "drag",
            "element_action",
            "events",
            "find_element",
            "focus",
            "hand_over",
            "key",
            "launch",
            "list_outputs",
            "list_windows",
            "list_workspaces",
            "move_pointer",
            "notify_user",
            "screen_changes",
            "screenshot",
            "scroll",
            "send_notification",
            "type_text",
            "ui_tree",
            "user_action",
            "user_clipboard",
            "user_desktop",
            "user_find_element",
            "user_input",
            "user_launch",
            "user_notifications",
            "user_screenshot",
            "user_ui_tree",
            "user_window",
            "wait_for_element",
            "wait_for_idle",
            "wait_for_window",
            "wm_action",
        ]
    );

    // Only the agent's screen is visible to it.
    let outputs: serde_json::Value =
        serde_json::from_str(&mcp.ok("list_outputs", json!({}))).unwrap();
    assert_eq!(
        outputs,
        json!([{ "name": "AGENT-claude", "width": 1280, "height": 800 }])
    );
    assert_eq!(mcp.ok("list_windows", json!({})), "[]");

    let started = mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00", "--log-input", log("target")] }),
    );
    let pid: i32 = started.rsplit(' ').next().unwrap().parse().unwrap();
    let found: serde_json::Value =
        serde_json::from_str(&mcp.ok("wait_for_window", json!({ "app_id": "TARGET", "pid": pid })))
            .unwrap();
    let id = found["id"].as_u64().unwrap();
    assert_eq!(
        (found["x"].as_i64(), found["y"].as_i64()),
        (Some(8), Some(8))
    );
    let windows: serde_json::Value =
        serde_json::from_str(&mcp.ok("list_windows", json!({}))).unwrap();
    assert_eq!(windows.as_array().unwrap().len(), 1, "{windows}");
    assert_eq!(windows[0]["id"].as_u64(), Some(id));
    mcp.fails(
        "wait_for_window",
        json!({ "app_id": "user", "timeout_ms": 300 }),
    );

    // Coordinates are relative to the window.
    mcp.ok("click", json!({ "window": id, "x": 30, "y": 40 }));
    wait_line("target", "agent-claude motion 30 40");
    wait_line("target", "agent-claude button 272 true");
    mcp.ok("drag", json!({ "window": id, "from_x": 50, "from_y": 60, "to_x": 150, "to_y": 160, "button": "right" }));
    wait_line("target", "agent-claude button 273 true");
    wait_line("target", "agent-claude motion 150 160");
    mcp.ok("type_text", json!({ "text": "Hi\n" }));
    mcp.ok("key", json!({ "keys": "ctrl+s" }));
    let keys: Vec<String> = wait_for(PATIENCE, || {
        let keys: Vec<String> = read("target")
            .lines()
            .filter_map(|l| l.strip_prefix("agent-claude key "))
            .filter(|l| l.ends_with("true"))
            .map(str::to_string)
            .collect();
        (keys.len() >= 6).then_some(keys)
    })
    .unwrap_or_else(|| panic!("keys missing:\n{}", read("target")));
    assert_eq!(
        keys,
        [
            "42 true", "35 true", "23 true", "28 true", "29 true", "31 true"
        ]
    );
    mcp.fails("key", json!({ "keys": "ctrl+" }));
    mcp.fails("type_text", json!({ "text": "中" }));

    // Screenshots come back as images with the mapping to tool coordinates.
    let shot = mcp.call_raw("screenshot", json!({ "window": id }));
    let content = shot["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    let text = content[1]["text"].as_str().unwrap();
    assert!(
        text.contains(&format!("window={id}")) && text.contains("by 1.000"),
        "{text}"
    );
    let (width, height, rgb) = decode_png(content[0]["data"].as_str().unwrap());
    let size = (found["width"].as_u64(), found["height"].as_u64());
    assert_eq!((Some(width as u64), Some(height as u64)), size);
    let i = (((height / 2) * width + width / 2) * 3) as usize;
    assert!(close([rgb[i], rgb[i + 1], rgb[i + 2]], GREEN));
    let shot = mcp.call_raw("screenshot", json!({ "max_width": 640 }));
    let text = shot["content"][1]["text"].as_str().unwrap();
    assert!(
        text.contains("Image 640x400") && text.contains("by 2.000"),
        "{text}"
    );

    // The user's windows and the compositor stay out of reach.
    let refused = mcp.fails("close", json!({ "window": user.id }));
    assert!(refused.contains("not on AGENT-claude"), "{refused}");
    mcp.fails("click", json!({ "window": user.id, "x": 1, "y": 1 }));
    mcp.fails("focus", json!({ "window": user.id }));
    mcp.fails("wm_action", json!({ "action": "spawn foot" }));
    mcp.ok("wm_action", json!({ "action": "set-layout monocle" }));
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 100 }));
    mcp.ok("notify_user", json!({ "text": "done" }));
    mcp.ok("close", json!({ "window": id }));
    wait_for(PATIENCE, || (agentwm.windows().len() == 1).then_some(()))
        .expect("the agent's window never closed");
    assert!(agentwm.window("user").focused);
    assert!(
        !read("user").contains("key") && !read("user").contains("button"),
        "{}",
        read("user")
    );
}

/// Width, height and RGB pixels of a base64 PNG.
fn decode_png(base64: &str) -> (u32, u32, Vec<u8>) {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64)
        .expect("base64");
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    data.truncate(info.buffer_size());
    (info.width, info.height, data)
}

#[test]
fn the_stop_key_cuts_agents_off_and_only_the_user_lets_them_go_on() {
    use serde_json::json;
    const META: u32 = 125;
    const ESC: u32 = 1;
    const KEY_A: u32 = 30;
    let agentwm = Agentwm::start(
        "stop",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let wait_line = |app: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(app).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{app} never got {line:?}; it got:\n{}", read(app)));
    };
    let input = |event: SeatEvent| {
        agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event,
        })
    };
    let stopped = || match agentwm.send(Request::Agents) {
        Reply::Agents { agents } => agents[0].stopped,
        other => panic!("unexpected reply {other:?}"),
    };
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00", "--log-input", log("target")] }),
    );
    mcp.ok("wait_for_window", json!({ "app_id": "target" }));
    wait_line("target", "agent-claude focus");

    // The agent's own Mod+Escape is plain input for its window.
    for (code, pressed) in [(META, true), (ESC, true), (ESC, false), (META, false)] {
        assert_eq!(input(SeatEvent::Key { code, pressed }), Reply::Ok);
    }
    wait_line("target", "agent-claude key 1 true");
    assert!(!stopped());

    // The agent holds a key and a button when the user presses the stop key; a wait it has
    // pending ends at once.
    assert_eq!(input(SeatEvent::Motion { x: 100.0, y: 100.0 }), Reply::Ok);
    for event in [
        SeatEvent::Button {
            button: 272,
            pressed: true,
        },
        SeatEvent::Key {
            code: KEY_A,
            pressed: true,
        },
    ] {
        assert_eq!(input(event), Reply::Ok);
    }
    let socket = agentwm.socket.clone();
    let presser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        for (code, pressed) in [(META, true), (ESC, true), (ESC, false), (META, false)] {
            agentwm_ipc::send(&socket, &Request::Key { code, pressed }).unwrap();
        }
    });
    let start = Instant::now();
    let waited = mcp.fails(
        "wait_for_window",
        json!({ "app_id": "never", "timeout_ms": 20000 }),
    );
    presser.join().unwrap();
    assert!(waited.contains("stop key"), "{waited}");
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert!(stopped());
    wait_line("target", "agent-claude key 30 false");
    wait_line("target", "agent-claude button 272 false");

    // Nothing an agent asks is done now, but the user's own input works.
    let refused = input(SeatEvent::Key {
        code: KEY_A,
        pressed: true,
    });
    assert!(
        matches!(&refused, Reply::Error { message } if message.contains("stop key")),
        "{refused:?}"
    );
    for request in [
        Request::Launch {
            agent: "claude".into(),
            command: vec![CLIENT.into()],
        },
        Request::AgentAction {
            agent: "claude".into(),
            action: "set-layout monocle".into(),
        },
        Request::AgentNotify {
            agent: "claude".into(),
            text: "hi".into(),
        },
    ] {
        let reply = agentwm.send(request.clone());
        assert!(
            matches!(reply, Reply::Error { .. }),
            "{request:?}: {reply:?}"
        );
    }
    mcp.fails("click", json!({ "x": 10, "y": 10 }));
    mcp.fails("list_windows", json!({}));
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    wait_line("user", "seat0 key 30 true");

    // Over IPC the stop key only stops; the user's own key lets agents go on.
    agentwm.action("stop-agents");
    assert!(stopped());
    agentwm.chord(&[META, ESC]);
    assert!(!stopped());
    assert_eq!(
        input(SeatEvent::Key {
            code: 48,
            pressed: true
        }),
        Reply::Ok
    );
    wait_line("target", "agent-claude key 48 true");
    mcp.ok("list_windows", json!({}));

    // Every tool call and the stop key are in the action log, also in its file.
    let entries = match agentwm.send(Request::AgentLog {
        agent: "claude".into(),
        limit: 100,
    }) {
        Reply::AgentLog { entries } => entries,
        other => panic!("unexpected reply {other:?}"),
    };
    let summary: Vec<(String, bool)> = entries.iter().map(|e| (e.tool.clone(), e.ok)).collect();
    let want: Vec<(String, bool)> = [
        ("launch", true),
        ("wait_for_window", true),
        ("stopped", true),
        ("wait_for_window", false),
        ("click", false),
        ("list_windows", false),
        ("resumed", true),
        ("list_windows", true),
    ]
    .iter()
    .map(|(t, ok)| (t.to_string(), *ok))
    .collect();
    assert_eq!(summary, want);
    assert!(entries.iter().all(|e| e.time_ms > 0));
    assert!(entries[3].result.contains("stop key"), "{:?}", entries[3]);
    assert!(entries[0].detail.contains("target"), "{:?}", entries[0]);
    let file =
        std::fs::read_to_string(agentwm.dir.join("state/agentwm/agents/claude.jsonl")).unwrap();
    assert_eq!(file.lines().count(), want.len());
    assert!(!read("user").contains("agent"), "{}", read("user"));
}

#[test]
fn the_user_watches_an_agent_and_can_take_its_screen_over() {
    use serde_json::json;
    const META: u32 = 125;
    const SHIFT: u32 = 42;
    const KEY_A: u32 = 30;
    const ORANGE: [u8; 3] = [242, 140, 26];
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3);
    let agentwm = Agentwm::start(
        "preview",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n[agents]\nlayout = \"scrolling\"\n",
    );
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let wait_line = |app: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(app).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{app} never got {line:?}; it got:\n{}", read(app)));
    };
    let taken_over = || match agentwm.send(Request::Agents) {
        Reply::Agents { agents } => agents[0].taken_over,
        other => panic!("unexpected reply {other:?}"),
    };
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00", "--log-input", log("target")] }),
    );
    mcp.ok("wait_for_window", json!({ "app_id": "target" }));

    // Nothing of the agent's shows until the user asks.
    let shot = agentwm.screenshot();
    assert!(close(shot.rgb(950, 580), CLEAR), "{:?}", shot.rgb(950, 580));

    // Mod+A: the agent's screen at 0.3 of its size in the lower right corner (880,464 384x240),
    // framed, its window drawn where it is on the agent's screen.
    agentwm.chord(&[META, KEY_A]);
    let shot = agentwm.screenshot();
    assert!(
        close(shot.rgb(950, 580), GREEN),
        "window: {:?}",
        shot.rgb(950, 580)
    );
    assert!(
        close(shot.rgb(1150, 580), CLEAR),
        "empty part: {:?}",
        shot.rgb(1150, 580)
    );
    assert!(
        near(shot.rgb(879, 580), ORANGE),
        "frame: {:?}",
        shot.rgb(879, 580)
    );
    assert!(
        close(shot.rgb(300, 360), RED),
        "the user's window: {:?}",
        shot.rgb(300, 360)
    );
    assert!(!taken_over());
    let agent_shot = agentwm.screenshot_of(Some("AGENT-claude"));
    assert!(
        !near(agent_shot.rgb(1270, 790), ORANGE),
        "no frame on the agent's own screen"
    );

    // Mod+Shift+A: shown at 0.86 in the middle (90,16 1101x688) over a dimmed screen; the
    // user's pointer, buttons and keys go to the agent's window, and the agent waits.
    agentwm.chord(&[META, SHIFT, KEY_A]);
    assert!(taken_over());
    let shot = agentwm.screenshot();
    assert!(close(shot.rgb(348, 360), GREEN), "{:?}", shot.rgb(348, 360));
    assert!(
        shot.rgb(5, 360).iter().all(|c| *c < 12),
        "dimmed: {:?}",
        shot.rgb(5, 360)
    );
    let user_before = read("user");
    assert_eq!(
        agentwm.send(Request::PointerMotion { x: 348.0, y: 360.0 }),
        Reply::Ok
    );
    wait_line("target", "agent-claude motion 292 392");
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    }
    wait_line("target", "agent-claude button 272 false");
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    wait_line("target", "agent-claude key 30 false");
    let user_now = read("user");
    let new_lines = &user_now[user_before.len()..];
    assert!(
        !new_lines.contains("key 30") && !new_lines.contains("button"),
        "the user's window got: {new_lines}"
    );
    let refused = agentwm.send(Request::AgentInput {
        agent: "claude".into(),
        event: SeatEvent::Key {
            code: KEY_A,
            pressed: true,
        },
    });
    assert!(
        matches!(&refused, Reply::Error { message } if message.contains("taken over")),
        "{refused:?}"
    );
    let failed = mcp.fails("type_text", json!({ "text": "x" }));
    assert!(failed.contains("taken over"), "{failed}");
    mcp.ok("list_windows", json!({}));

    // Over IPC the takeover cannot be ended; the user's key gives the screen back.
    agentwm.action("take-over-agent");
    assert!(taken_over());
    agentwm.chord(&[META, SHIFT, KEY_A]);
    assert!(!taken_over());
    mcp.ok("type_text", json!({ "text": "b" }));
    wait_line("target", "agent-claude key 48 true");
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    wait_line("user", "seat0 key 30 true");

    // Mod+A again: with one agent, the preview goes away.
    agentwm.chord(&[META, KEY_A]);
    let shot = agentwm.screenshot();
    assert!(close(shot.rgb(950, 580), CLEAR), "{:?}", shot.rgb(950, 580));
    assert!(!near(shot.rgb(879, 580), ORANGE));
}

#[test]
fn a_dialog_opened_from_an_agents_menu_gets_the_agents_keys() {
    let agentwm = Agentwm::start(
        "agent-menu",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let send = |event: SeatEvent| {
        let reply = agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event,
        });
        assert_eq!(reply, Reply::Ok);
    };
    let log = agentwm.dir.join("menu.log");
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    let wait_line = |line: &str| {
        wait_for(PATIENCE, || read().lines().any(|l| l == line).then_some(()))
            .unwrap_or_else(|| panic!("never got {line:?}; got:\n{}", read()));
    };
    let click = |x: f64, y: f64| {
        send(SeatEvent::Motion { x, y });
        for pressed in [true, false] {
            send(SeatEvent::Button {
                button: 272,
                pressed,
            });
        }
    };
    let command = [
        CLIENT,
        "--app-id",
        "menu",
        "--color",
        "00ff00",
        "--menu",
        "0000ff",
        "--log-input",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([log.display().to_string()])
    .collect();
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command,
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    agentwm.wait_for_window("menu");
    // Placed and focused before the first click: under load the window may still move.
    wait_line("agent-claude focus");
    std::thread::sleep(Duration::from_millis(300));
    let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
        panic!("no outputs");
    };
    let screen = outputs.iter().find(|o| o.agent.is_some()).unwrap();
    let window = agentwm.window("menu");
    let (x, y) = ((window.x - screen.x) as f64, (window.y - screen.y) as f64);

    // The menu grabs the agent's seat; picking its entry closes it and opens a dialog, as
    // Dolphin's "Create New > Folder" does. The agent's next keys must reach the dialog, not
    // the window the menu belonged to.
    click(x + 100.0, y + 200.0);
    wait_line("agent-claude button 272 false");
    // The menu is drawn before its entry is picked.
    let shown = wait_for(PATIENCE, || {
        let shot = agentwm.screenshot_of(Some(&screen.name));
        close(shot.rgb((x + 60.0) as u32, (y + 60.0) as u32), [0, 0, 255]).then_some(())
    });
    assert!(shown.is_some(), "the menu never showed");
    click(x + 60.0, y + 60.0);
    wait_for(PATIENCE, || {
        agentwm
            .windows()
            .iter()
            .any(|w| w.title.as_deref() == Some("dialog"))
            .then_some(())
    })
    .expect("the dialog never opened");
    wait_line("agent-claude focus dialog");
    send(SeatEvent::Text { text: "a".into() });
    wait_line("agent-claude key 30 true dialog");
    assert!(
        !read().lines().any(|l| l == "agent-claude key 30 true"),
        "{}",
        read()
    );
}

/// The id and the window-relative rectangle in a line of ui_tree or find_element.
fn element(line: &str) -> (u64, Option<(i32, i32, i32, i32)>) {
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

#[test]
fn the_agent_reads_and_presses_elements_through_accessibility() {
    use serde_json::json;
    let demo = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("gtk4-demo-application"))
        .find(|p| p.is_file())
        .expect("gtk4-demo-application is in the dev shell; run the tests in `nix develop`");
    let agentwm = Agentwm::start(
        "a11y",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"tr\"\n",
    );
    let home = agentwm.dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");

    let mut mcp = McpClient::start(&agentwm, "claude");
    let started = mcp.ok(
        "launch",
        json!({ "command": [
            "env",
            format!("HOME={}", home.display()),
            format!("XDG_CONFIG_HOME={}", home.join(".config").display()),
            "GSETTINGS_BACKEND=memory",
            "GSK_RENDERER=cairo",
            demo,
        ] }),
    );
    assert!(started.starts_with("started"), "{started}");
    let window: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "app_id": "org.gtk.Demo4.App", "timeout_ms": 20000 }),
    ))
    .unwrap();
    let id = window["id"].as_u64().unwrap();

    let tree = mcp.ok("ui_tree", json!({ "window": id }));
    assert!(tree.contains("menu bar \"Menu bar\""), "{tree}");
    let (root, rect) = element(tree.lines().nth(1).unwrap());
    assert_eq!(
        rect,
        Some((
            0,
            0,
            window["width"].as_i64().unwrap() as i32,
            window["height"].as_i64().unwrap() as i32
        )),
        "the window's element covers the window: {tree}"
    );

    // Focus through the tree, then read back what was typed.
    let field = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "role": "text box" }),
    );
    let (field, _) = element(&field);
    // GTK takes focus only from a click, which element_action then makes.
    let focused = mcp.ok(
        "element_action",
        json!({ "element": field, "action": "focus" }),
    );
    assert!(
        focused.starts_with("clicked the middle of element"),
        "{focused}"
    );
    mcp.ok("type_text", json!({ "text": "Çağrı erişilebilir" }));
    let found = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "role": "text box", "text": "çağrı erişilebilir" }),
    );
    assert!(found.contains("= \"Çağrı erişilebilir"), "{found}");

    // After an action the agent can read only what changed in the tree.
    let changed = mcp.ok("ui_tree", json!({ "window": id, "changes": true }));
    assert!(changed.contains("since your last look"), "{changed}");
    assert!(
        changed
            .lines()
            .any(|l| l.starts_with("~ ") && l.contains("Çağrı erişilebilir")),
        "{changed}"
    );
    assert!(
        !changed.contains("menu bar"),
        "unchanged parts stay out: {changed}"
    );
    assert!(changed.lines().count() < tree.lines().count(), "{changed}");
    let same = mcp.ok("ui_tree", json!({ "window": id, "changes": true }));
    assert!(same.contains("nothing changed"), "{same}");

    // A position from the tree is where click lands: the Edit menu opens, and its items,
    // in a popup of their own, are in the tree too.
    let edit = mcp.ok(
        "find_element",
        json!({ "window": id, "name": "Edit", "role": "menu item" }),
    );
    let (_, Some((x, y, w, h))) = element(&edit) else {
        panic!("no place for Edit: {edit}")
    };
    mcp.ok(
        "click",
        json!({ "window": id, "x": x + w / 2, "y": y + h / 2 }),
    );
    let item = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "name": "select all", "role": "menu item" }),
    );
    assert!(item.contains("menu item \"Select All\""), "{item}");
    mcp.ok("key", json!({ "keys": "Escape" }));
    mcp.ok(
        "wait_for_element",
        json!({ "window": id, "name": "select all", "gone": true }),
    );

    // An action runs without the pointer: the window's About action opens a dialog.
    let done = mcp.ok(
        "element_action",
        json!({ "element": root, "action": "win.about" }),
    );
    assert!(done.starts_with("win.about"), "{done}");
    let about: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "title": "about", "pid": window["pid"] }),
    ))
    .unwrap();
    assert_ne!(about["id"], window["id"]);
    let missing = mcp.fails(
        "element_action",
        json!({ "element": root, "action": "no-such-action" }),
    );
    assert!(
        missing.contains("win.about"),
        "lists what there is: {missing}"
    );

    // The user's windows stay out of reach.
    let refused = mcp.fails("ui_tree", json!({ "window": user.id }));
    assert!(refused.contains("no window"), "{refused}");
    assert!(
        mcp.fails("element_action", json!({ "element": 99999 }))
            .contains("no element")
    );
    let log = match agentwm.send(Request::AgentLog {
        agent: "claude".into(),
        limit: 100,
    }) {
        Reply::AgentLog { entries } => entries,
        other => panic!("{other:?}"),
    };
    assert!(log.iter().any(|e| e.tool == "element_action" && e.ok));
}

#[test]
fn agent_processes_cannot_reach_the_users_desktop_through_the_socket() {
    use serde_json::json;
    let agentwm = Agentwm::start("caller", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");
    let socket = agentwm.socket.display().to_string();
    let out = |name: &str| agentwm.dir.join(name);
    let read = |name: &str| {
        let path = out(name);
        for _ in 0..100 {
            if let Ok(text) = std::fs::read_to_string(&path)
                && text.contains("END")
            {
                return text;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("{} never finished", path.display());
    };
    // What a shell of the agent would try: switch the user's workspace, close their window,
    // type into it, look at their screen, act for another agent.
    let tries = format!(
        "export AGENTWM_SOCKET={socket}
         {AGENTWM} msg action 'focus-workspace 3' 2>&1
         {AGENTWM} msg action close-window 2>&1
         {AGENTWM} msg key 30 down 2>&1
         {AGENTWM} msg screenshot {shot} 2>&1
         {AGENTWM} msg launch codex true 2>&1
         {AGENTWM} msg --json windows 2>&1
         echo END",
        shot = out("stolen.png").display()
    );

    // A program the agent started, even with its marker variable taken away.
    let mut mcp = McpClient::start(&agentwm, "claude");
    let script = out("program.sh");
    std::fs::write(&script, format!("unset AGENTWM_AGENT\n{tries}\n")).unwrap();
    mcp.ok(
        "launch",
        json!({ "command": ["sh", "-c", format!("sh {} > {}", script.display(), out("program.txt").display())] }),
    );
    let program = read("program.txt");

    // A shell command of the MCP client, here the shell `agentwm mcp` runs under.
    let mut client = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "(printf '%s\\n' '{init}' '{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}' \
               '{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{{\"name\":\"list_windows\",\"arguments\":{{}}}}}}'; sleep 2) \
               | {AGENTWM} mcp --agent claude --socket {socket} > /dev/null
             ({tries}) > {result}",
            init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
            result = out("client.txt").display(),
        ))
        .env_remove("AGENTWM_AGENT")
        .spawn()
        .unwrap();
    let from_client = read("client.txt");
    client.wait().unwrap();

    for (who, said) in [("program", &program), ("client", &from_client)] {
        assert_eq!(
            said.matches("cannot reach the user's desktop").count(),
            5,
            "{who}: {said}"
        );
        assert!(
            !said.contains(&format!("\"id\":{}", user.id)),
            "{who} saw the user's window: {said}"
        );
        assert!(
            !said.contains("\"user\""),
            "{who} saw the user's window: {said}"
        );
        assert!(
            said.contains("\"windows\""),
            "{who} still lists windows: {said}"
        );
    }
    assert!(!out("stolen.png").exists());
    let after = agentwm.window("user");
    assert_eq!((after.workspace, after.focused), (user.workspace, true));

    // The test itself, the user's side here, still can do all of it.
    agentwm.action("focus-workspace 3");
    assert!(!agentwm.window("user").visible);
}

#[test]
fn agents_reach_the_users_desktop_only_after_the_user_says_yes() {
    use agentwm_ipc::{SeatEvent, UserOp};
    const KEY_ESC: u32 = 1;
    const KEY_1: u32 = 2;
    const KEY_2: u32 = 3;
    const KEY_3: u32 = 4;
    const KEY_4: u32 = 5;
    let agentwm = Agentwm::start("ask", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");
    let file = agentwm.dir.join("cfg/agentwm/permissions.toml");
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let ask = |op: UserOp, ticket: Option<u64>| {
        agentwm.send(Request::UserDesktop {
            agent: "claude".into(),
            op,
            reason: "the user asked me to tidy up".into(),
            ticket,
        })
    };
    let to_ws2 = || UserOp::Action {
        action: "focus-workspace 2".into(),
    };
    let asked = |reply: Reply| match reply {
        Reply::Asked { ticket } => ticket,
        other => panic!("expected a question, got {other:?}"),
    };
    let banner = |agentwm: &Agentwm| {
        let shot = agentwm.screenshot();
        // The question's list hangs from the island at the top: there it differs from the
        // window below it.
        let (a, b) = (shot.rgb(640, 200), shot.rgb(640, 680));
        a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 10)
    };

    // Asking shows the question and changes nothing yet.
    let ticket = asked(ask(to_ws2(), None));
    assert!(
        wait_for(PATIENCE, || banner(&agentwm).then_some(())).is_some(),
        "the question is on screen"
    );
    assert_eq!(asked(ask(to_ws2(), Some(ticket))), ticket, "still waiting");
    assert!(agentwm.window("user").visible);

    // The agent's own keys cannot answer it; its input waits meanwhile.
    let refused = agentwm.send(Request::AgentInput {
        agent: "claude".into(),
        event: SeatEvent::Key {
            code: KEY_1,
            pressed: true,
        },
    });
    assert!(
        matches!(&refused, Reply::Error { message } if message.contains("question")),
        "{refused:?}"
    );
    // A key the user pressed as the question came up answers nothing.
    tap(KEY_1);
    assert_eq!(asked(ask(to_ws2(), Some(ticket))), ticket);

    // "Once": this request goes through, the next one asks again.
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_1);
    assert_eq!(ask(to_ws2(), Some(ticket)), Reply::Ok);
    assert!(!agentwm.window("user").visible, "workspace 2 is shown");
    assert!(!banner(&agentwm));
    assert_eq!(
        ask(
            UserOp::Action {
                action: "focus-workspace 1".into()
            },
            Some(ticket)
        ),
        Reply::Asked { ticket: ticket + 1 },
        "a once answer is used up"
    );

    // "No".
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_ESC);
    assert_eq!(
        ask(
            UserOp::Action {
                action: "focus-workspace 1".into()
            },
            Some(ticket + 1)
        ),
        Reply::Error {
            message: "the user said no".into()
        }
    );
    assert!(!agentwm.window("user").visible);
    assert!(!file.exists());

    // What cannot be done is refused before the user is bothered.
    for op in [
        UserOp::Action {
            action: "spawn foot".into(),
        },
        UserOp::Action {
            action: "quit".into(),
        },
        UserOp::Action {
            action: "stop-agents".into(),
        },
        UserOp::Focus { window: 9999 },
    ] {
        assert!(
            matches!(ask(op.clone(), None), Reply::Error { .. }),
            "{op:?}"
        );
    }
    assert!(!banner(&agentwm));

    // "This session" for seeing: the agent sees the user's windows but not its own screen's.
    agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            CLIENT.into(),
            "--app-id".into(),
            "agents".into(),
            "--color".into(),
            "00ff00".into(),
        ],
    });
    agentwm.wait_for_window("agents");
    let t = asked(ask(UserOp::Desktop, None));
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_3);
    let Reply::Desktop {
        outputs,
        workspaces,
        windows,
    } = ask(UserOp::Desktop, Some(t))
    else {
        panic!("no desktop")
    };
    assert_eq!(windows.iter().map(|w| w.id).collect::<Vec<_>>(), [user.id]);
    assert!(outputs.iter().all(|o| o.agent.is_none()) && !outputs.is_empty());
    assert!(workspaces.iter().all(|w| !w.output.starts_with("AGENT")));
    assert!(
        matches!(ask(UserOp::Desktop, None), Reply::Desktop { .. }),
        "no new question"
    );
    assert!(!file.exists(), "this session only");

    // "Always": written to permissions.toml; touching includes seeing.
    let t = asked(ask(UserOp::Focus { window: user.id }, None));
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_4);
    assert_eq!(ask(UserOp::Focus { window: user.id }, Some(t)), Reply::Ok);
    let after = agentwm.window("user");
    assert!(after.visible && after.focused);
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(
        written.contains("agent = \"claude\"")
            && written.contains("access = \"touch\"")
            && written.contains("target = \"desktop\""),
        "{written}"
    );
    assert_eq!(ask(to_ws2(), None), Reply::Ok, "no question any more");

    // The user lists the grants and takes some back.
    let grants = |agentwm: &Agentwm| match agentwm.send(Request::Permissions) {
        Reply::Permissions { grants } => grants
            .into_iter()
            .map(|g| (g.access, g.target, g.lasts, g.seconds_left))
            .collect::<Vec<_>>(),
        other => panic!("unexpected reply {other:?}"),
    };
    let s = |v: &str| v.to_string();
    let listed = grants(&agentwm);
    assert!(
        listed.contains(&(s("touch"), s("desktop"), s("always"), None))
            && listed.contains(&(s("see"), s("desktop"), s("session"), None)),
        "{listed:?}"
    );
    let revoked = agentwm.send(Request::Revoke {
        agent: Some("claude".into()),
        target: Some("desktop".into()),
    });
    assert!(
        matches!(revoked, Reply::Revoked { count } if count >= 2),
        "{revoked:?}"
    );
    assert!(
        !std::fs::read_to_string(&file).unwrap().contains("claude"),
        "taken out of the file too"
    );
    let t = asked(ask(to_ws2(), None));

    // "10 minutes": allowed until the time is up, listed with the time it has left.
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_2);
    assert_eq!(ask(to_ws2(), Some(t)), Reply::Ok);
    let listed = grants(&agentwm);
    assert!(
        listed.iter().any(|(a, t, l, left)| a == "touch"
            && t == "desktop"
            && l == "timed"
            && left.is_some_and(|s| (590..=600).contains(&s))),
        "{listed:?}"
    );
    assert!(!std::fs::read_to_string(&file).unwrap().contains("claude"));
    agentwm.action("revoke-permissions");
    assert!(grants(&agentwm).is_empty());
    let t = asked(ask(to_ws2(), None));
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_4);
    assert_eq!(ask(to_ws2(), Some(t)), Reply::Ok);

    // The user takes it back by editing the file; the agent is asked again.
    std::thread::sleep(Duration::from_millis(1100));
    std::fs::write(&file, "").unwrap();
    asked(ask(to_ws2(), None));

    // Stopping agents drops their questions.
    agentwm.action("stop-agents");
    assert!(!banner(&agentwm));
}

#[test]
fn mcp_tools_on_the_users_desktop_wait_for_the_answer() {
    use serde_json::json;
    let agentwm = Agentwm::start("ask-mcp", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");
    let mcp = McpClient::start(&agentwm, "claude");
    let waiting = std::thread::spawn(move || {
        let mut mcp = mcp;
        let started = Instant::now();
        let desktop = mcp.ok("user_desktop", json!({ "reason": "to see your windows" }));
        let refused = mcp.fails("user_action", json!({ "action": "focus-workspace 4" }));
        (started.elapsed(), desktop, refused, mcp)
    });
    std::thread::sleep(Duration::from_millis(1500));
    agentwm.key(3, true);
    agentwm.key(3, false);
    std::thread::sleep(Duration::from_millis(1500));
    agentwm.key(1, true);
    agentwm.key(1, false);
    let (took, desktop, refused, mut mcp) = waiting.join().unwrap();
    assert!(
        took >= Duration::from_millis(1400),
        "it waited for the answer"
    );
    let desktop: serde_json::Value = serde_json::from_str(&desktop).unwrap();
    assert_eq!(desktop["windows"][0]["id"], user.id, "{desktop}");
    assert_eq!(desktop["windows"].as_array().unwrap().len(), 1);
    assert!(refused.contains("said no"), "{refused}");
    assert!(agentwm.window("user").visible);

    // Seeing was allowed for this session: a picture needs no new question.
    let shot = mcp.call_raw("user_screenshot", json!({}));
    assert_eq!(shot["content"][0]["type"], "image", "{shot}");
}

#[test]
fn agents_type_into_the_users_windows_with_permission_framed_and_without_key_bindings() {
    use agentwm_ipc::{SeatEvent, UserOp};
    let agentwm = Agentwm::start(
        "touch",
        "[animations]\nenabled = false\n[binds]\n\"Alt+X\" = \"focus-workspace 3\"\n",
    );
    let log = |name: &str| agentwm.dir.join(format!("{name}.log"));
    let read = |name: &str| std::fs::read_to_string(log(name)).unwrap_or_default();
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let send = |op: UserOp, ticket: Option<u64>| {
        agentwm.send(Request::UserDesktop {
            agent: "claude".into(),
            op,
            reason: String::new(),
            ticket,
        })
    };
    let answer = |op: UserOp, key: u32| {
        let Reply::Asked { ticket } = send(op.clone(), None) else {
            panic!("expected a question for {op:?}")
        };
        std::thread::sleep(Duration::from_millis(700));
        tap(key);
        send(op, Some(ticket))
    };
    let typing = UserOp::Input {
        window: user.id,
        events: vec![
            SeatEvent::Motion { x: 30.0, y: 40.0 },
            SeatEvent::Button {
                button: 0x110,
                pressed: true,
            },
            SeatEvent::Button {
                button: 0x110,
                pressed: false,
            },
            SeatEvent::Text { text: "a".into() },
            SeatEvent::Keys {
                keys: vec!["Alt_L".into(), "x".into()],
            },
        ],
    };

    // Asked for this app; "this session".
    assert_eq!(answer(typing.clone(), 4), Reply::Ok);
    let said = wait_for(PATIENCE, || {
        let l = read("user");
        l.contains("seat0 key 45 false").then_some(l)
    })
    .unwrap_or_else(|| read("user"));
    assert!(said.contains("seat0 motion 30 40"), "{said}");
    assert!(said.contains("seat0 button 272 true"), "{said}");
    assert!(
        said.contains("seat0 key 30 true"),
        "the text reached the window: {said}"
    );
    assert!(said.contains("seat0 key 45 true"), "so did Alt+X: {said}");
    let after = agentwm.window("user");
    assert!(after.visible && after.focused, "Alt+X ran no key binding");

    // The window is framed in the agent colour while the agent works in it.
    let shot = agentwm.screenshot();
    let [r, g, b] = shot.rgb((user.x + user.width / 2) as u32, (user.y - 2).max(0) as u32);
    assert!(
        r > 200 && (100..180).contains(&g) && b < 60,
        "frame colour {r},{g},{b}"
    );

    // Touching includes seeing this window: a picture of it needs no question.
    let path = agentwm.dir.join("window.png");
    let Reply::Desktop {
        windows, outputs, ..
    } = send(
        UserOp::Screenshot {
            path: path.clone(),
            output: None,
            window: Some(user.id),
        },
        None,
    )
    else {
        panic!("no picture")
    };
    assert_eq!(windows[0].id, user.id);
    assert_eq!(outputs[0].name, user.output);
    assert!(path.exists());

    // Another app is asked about on its own.
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id other --color 0000ff --log-input {}",
        log("other").display()
    ));
    agentwm.wait_for_window("other");
    let other = agentwm.window("other");
    let poke = UserOp::Input {
        window: other.id,
        events: vec![SeatEvent::Text { text: "b".into() }],
    };
    let Reply::Asked { ticket } = send(poke.clone(), None) else {
        panic!("other apps need their own yes")
    };
    // While a question is up, no input goes to any user window.
    assert!(
        matches!(send(typing.clone(), None), Reply::Error { message } if message.contains("question"))
    );
    std::thread::sleep(Duration::from_millis(700));
    tap(1);
    assert!(matches!(send(poke, Some(ticket)), Reply::Error { .. }));

    // A step handed over to the user: their keys go to the window meanwhile, the agent's wait,
    // and Super+Enter says it is done.
    let hand = || UserOp::HandOver {
        text: "Type your password".into(),
    };
    let Reply::Asked { ticket } = send(hand(), None) else {
        panic!("hand-over shows")
    };
    assert!(matches!(send(typing.clone(), None), Reply::Error { .. }));
    let typed = || {
        [read("user"), read("other")]
            .iter()
            .map(|l| l.matches("seat0 key 31 true").count())
            .sum::<usize>()
    };
    let before = typed();
    tap(31);
    assert!(
        wait_for(PATIENCE, || (typed() == before + 1).then_some(())).is_some(),
        "the user types on"
    );
    assert_eq!(send(hand(), Some(ticket)), Reply::Asked { ticket });
    agentwm.chord(&[125, 28]);
    assert_eq!(send(hand(), Some(ticket)), Reply::Ok);
    let Reply::Asked { ticket } = send(hand(), None) else {
        panic!()
    };
    agentwm.chord(&[125, 14]);
    assert!(
        matches!(send(hand(), Some(ticket)), Reply::Error { message } if message.contains("will not"))
    );
    assert_eq!(send(typing, None), Reply::Ok, "and the agent goes on");
    // The same keys from the user do run the binding.
    agentwm.chord(&[56, 45]);
    assert!(!agentwm.window("user").visible, "Alt+X is bound");
}

/// A D-Bus session of the test's own, standing in for the user's.
struct TestSession {
    child: std::process::Child,
    address: String,
}

impl TestSession {
    fn start(dir: &std::path::Path) -> TestSession {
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

#[test]
fn agents_read_and_press_the_users_windows_through_accessibility_with_permission() {
    use agentwm_ipc::UserOp;
    use serde_json::json;
    let demo = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("gtk4-demo-application"))
        .find(|p| p.is_file())
        .expect("gtk4-demo-application is in the dev shell; run the tests in `nix develop`");
    let scratch = std::env::temp_dir().join(format!("agentwm-user-session-{}", std::process::id()));
    let session = TestSession::start(&scratch.join("session"));
    let agentwm = Agentwm::start_with_env(
        "user-a11y",
        "[animations]\nenabled = false\n",
        &[("DBUS_SESSION_BUS_ADDRESS", &session.address)],
    );
    // agentwm put an accessibility bus of its own in the session, since it had none.
    let bus = wait_for(PATIENCE, || {
        let out = Command::new("busctl")
            .args(["--address", &session.address, "status", "org.a11y.Bus"])
            .output()
            .ok()?;
        out.status.success().then_some(())
    });
    assert!(bus.is_some(), "no accessibility bus in the session");
    std::thread::sleep(Duration::from_millis(500));

    let home = agentwm.dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    agentwm.action(&format!(
        "spawn env HOME={} XDG_CONFIG_HOME={} GSETTINGS_BACKEND=memory GSK_RENDERER=cairo {}",
        home.display(),
        home.join(".config").display(),
        demo.display()
    ));
    let window = wait_for(PATIENCE, || {
        agentwm
            .windows()
            .into_iter()
            .find(|w| w.app_id.as_deref() == Some("org.gtk.Demo4.App"))
    })
    .expect("the demo opened");
    assert_eq!(window.agent, None, "a window of the user's");

    // Without permission the agent is asked about; nothing is read.
    let reply = agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op: UserOp::A11y {
            window: window.id,
            touch: false,
        },
        reason: String::new(),
        ticket: None,
    });
    assert!(matches!(reply, Reply::Asked { .. }), "{reply:?}");
    std::thread::sleep(Duration::from_millis(700));
    agentwm.key(1, true);
    agentwm.key(1, false);

    let permissions = agentwm.dir.join("cfg/agentwm/permissions.toml");
    std::fs::write(
        &permissions,
        "[[allow]]\nagent = \"claude\"\naccess = \"see\"\ntarget = \"org.gtk.Demo4.App\"\n",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let mut mcp = McpClient::start(&agentwm, "claude");
    let tree = wait_for(PATIENCE, || {
        let answer = mcp.call_raw("user_ui_tree", json!({ "window": window.id }));
        let text = answer["content"][0]["text"].as_str()?.to_string();
        text.contains("menu bar").then_some(text)
    })
    .expect("the tree of the user's window");
    assert!(tree.starts_with(&format!("Window {}", window.id)), "{tree}");
    let found = mcp.ok(
        "user_find_element",
        json!({ "window": window.id, "role": "text box" }),
    );
    let (field, _) = element(found.lines().next().unwrap());

    // Seeing is not touching: acting on an element is asked about first.
    let reply = agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op: UserOp::A11y {
            window: window.id,
            touch: true,
        },
        reason: String::new(),
        ticket: None,
    });
    assert!(matches!(reply, Reply::Asked { .. }), "{reply:?}");
    std::thread::sleep(Duration::from_millis(700));
    agentwm.key(1, true);
    agentwm.key(1, false);
    std::fs::write(
        &permissions,
        "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"org.gtk.Demo4.App\"\n",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let done = mcp.ok(
        "element_action",
        json!({ "element": field, "action": "focus" }),
    );
    assert!(done.contains(&format!("element {field}")), "{done}");
    let shot = agentwm.screenshot();
    let [r, g, b] = shot.rgb(
        (window.x + window.width / 2) as u32,
        (window.y - 2).max(0) as u32,
    );
    assert!(
        r > 200 && (100..180).contains(&g) && b < 60,
        "framed: {r},{g},{b}"
    );
    drop(session);
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn games_lock_the_pointer_on_the_focused_window_and_read_relative_motion() {
    let agentwm = Agentwm::start("lock", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("game.log");
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id game --color 00ff00 --log-input {} --lock-pointer",
        log.display()
    ));
    agentwm.wait_for_window("game");
    let game = agentwm.window("game");
    let (cx, cy) = (
        (game.x + game.width / 2) as f64,
        (game.y + game.height / 2) as f64,
    );
    agentwm.send(Request::PointerMotion { x: cx, y: cy });
    agentwm.send(Request::PointerMove { dx: 1.0, dy: 0.0 });
    let locked = wait_for(PATIENCE, || read().contains("locked").then_some(()));
    assert!(locked.is_some(), "the lock took hold: {}", read());

    let motions = |l: &str| l.lines().filter(|l| l.starts_with("seat0 motion")).count();
    let before = motions(&read());
    for _ in 0..5 {
        agentwm.send(Request::PointerMove { dx: 40.0, dy: -7.0 });
    }
    let relative = wait_for(PATIENCE, || {
        let l = read();
        (l.matches("relative 40 -7").count() >= 5).then_some(l)
    })
    .unwrap_or_else(|| panic!("no relative motion: {}", read()));
    assert_eq!(motions(&relative), before, "the pointer stayed put");

    // Another window taking the keyboard lifts the lock.
    agentwm.spawn_client("other", "0000ff");
    agentwm.wait_for_window("other");
    let unlocked = wait_for(PATIENCE, || read().contains("unlocked").then_some(()));
    assert!(unlocked.is_some(), "{}", read());
}

#[test]
fn clipboard_managers_reach_only_the_users_clipboard_and_every_client_gets_wl_compositor_6() {
    let agentwm = Agentwm::start("globals", "[animations]\nenabled = false\n");
    let user = agentwm.dir.join("user-globals.txt");
    let agent = agentwm.dir.join("agent-globals.txt");
    agentwm.action(&format!("spawn sh -c 'wayland-info > {}'", user.display()));
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            format!("wayland-info > {}", agent.display()),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    let done = |p: &std::path::Path| {
        std::fs::read_to_string(p)
            .ok()
            .filter(|s| s.contains("wl_compositor"))
    };
    let user = wait_for(PATIENCE, || done(&user)).expect("user wayland-info");
    let agent = wait_for(PATIENCE, || done(&agent)).expect("agent wayland-info");
    // Clients built on Hyprland's toolkit (hyprpolkitagent, hyprlock) bind version 6 and stop
    // on anything older.
    for listing in [&user, &agent] {
        let line = listing
            .lines()
            .find(|l| l.contains("'wl_compositor'"))
            .unwrap();
        let version: u32 = line
            .split("version:")
            .nth(1)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap();
        assert!(version >= 6, "{line}");
    }
    for global in [
        "zwp_pointer_constraints_v1",
        "zwp_relative_pointer_manager_v1",
        "zxdg_exporter_v2",
        "wp_single_pixel_buffer_manager_v1",
        "ext_idle_notifier_v1",
        "zwp_idle_inhibit_manager_v1",
    ] {
        assert!(user.contains(global), "{global} for the user");
        assert!(agent.contains(global), "{global} for agents");
    }
    for global in [
        "ext_data_control_manager_v1",
        "zwlr_data_control_manager_v1",
        "ext_workspace_manager_v1",
        "zwlr_foreign_toplevel_manager_v1",
        "zwlr_output_manager_v1",
        "zwlr_gamma_control_manager_v1",
        "zwlr_screencopy_manager_v1",
    ] {
        assert!(user.contains(global), "{global} for the user");
        assert!(!agent.contains(global), "no {global} for agents");
    }
}

#[test]
fn a_locked_session_shows_only_the_locker_and_keeps_agents_out() {
    use agentwm_ipc::{SeatEvent, UserOp};
    let agentwm = Agentwm::start(
        "session-lock",
        "[animations]\nenabled = false\n[binds]\n\"Alt+X\" = \"focus-workspace 3\"\n",
    );
    let log = |name: &str| agentwm.dir.join(format!("{name}.log"));
    let read = |name: &str| std::fs::read_to_string(log(name)).unwrap_or_default();
    let wait_line = |name: &str, line: &str| {
        wait_for(PATIENCE, || read(name).contains(line).then_some(()))
            .unwrap_or_else(|| panic!("{name} never got {line:?}:\n{}", read(name)));
    };
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let desktop = || {
        agentwm.send(Request::UserDesktop {
            agent: "claude".into(),
            op: UserOp::Desktop,
            reason: String::new(),
            ticket: None,
        })
    };
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let w = agentwm.window("user");
    let (cx, cy) = ((w.x + w.width / 2) as u32, (w.y + w.height / 2) as u32);
    let center = |shot: &Image| shot.rgb(cx, cy);
    wait_line("user", "seat0 focus");
    let red = || {
        wait_for(PATIENCE, || {
            (center(&agentwm.screenshot()) == [255, 0, 0]).then_some(())
        })
    };
    assert!(
        red().is_some(),
        "the user's window shows: {:?}",
        center(&agentwm.screenshot())
    );

    agentwm.action(&format!(
        "spawn {CLIENT} --app-id locker --color 00ff00 --log-input {} --lock-session 0000ff",
        log("locker").display()
    ));
    wait_line("locker", "session locked");
    let blue = wait_for(PATIENCE, || {
        (center(&agentwm.screenshot()) == [0, 0, 255]).then_some(())
    });
    assert!(
        blue.is_some(),
        "only the lock surface shows: {:?}",
        center(&agentwm.screenshot())
    );

    // Keys go to the locker alone; no binding runs.
    let user_keys = read("user").matches(" key ").count();
    tap(30);
    agentwm.chord(&[56, 45]);
    wait_line("locker", "seat0 key 45 true");
    assert_eq!(read("user").matches(" key ").count(), user_keys);
    assert!(agentwm.window("user").visible, "Alt+X ran nothing");

    // Agents cannot reach the user's desktop, and are not even asked about; their own screen
    // still works.
    assert!(
        matches!(desktop(), Reply::Error { message } if message.contains("locked")),
        "refused while locked"
    );
    let reply = agentwm.send(Request::AgentInput {
        agent: "claude".into(),
        event: SeatEvent::Motion { x: 10.0, y: 10.0 },
    });
    assert_eq!(reply, Reply::Ok);
    assert_eq!(
        center(&agentwm.screenshot()),
        [0, 0, 255],
        "no question banner"
    );

    tap(28);
    wait_line("locker", "session unlocked");
    assert!(red().is_some(), "the desktop is back");
    assert!(matches!(desktop(), Reply::Asked { .. }));
}

/// A binary PPM picture: width, height and RGB rows.
fn read_ppm(path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    let bytes = std::fs::read(path).ok()?;
    let mut fields = Vec::new();
    let mut at = 0;
    while fields.len() < 4 {
        while bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        while !bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        fields.push(String::from_utf8_lossy(&bytes[start..at]).to_string());
    }
    let (w, h): (usize, usize) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    let data = bytes.get(at + 1..at + 1 + w * h * 3)?.to_vec();
    Some((w, h, data))
}

#[test]
fn screenshot_tools_copy_the_users_screens_and_windows_but_not_for_agents() {
    let agentwm = Agentwm::start("screencopy", "[animations]\nenabled = false\n");
    agentwm.spawn_client("left", "ff0000");
    agentwm.wait_for_window("left");
    agentwm.spawn_client("right", "0000ff");
    agentwm.wait_for_window("right");
    agentwm.wait_for(
        |shot| {
            let r = agentwm.window("right");
            shot.rgb((r.x + r.width / 2) as u32, (r.y + r.height / 2) as u32) == [0, 0, 255]
        },
        "both windows drawn",
    );
    let grim = |args: &str, name: &str| {
        let out = agentwm.dir.join(format!("{name}.ppm"));
        let _ = std::fs::remove_file(&out);
        agentwm.action(&format!(
            "spawn sh -c 'grim -t ppm {args} {}'",
            out.display()
        ));
        wait_for(PATIENCE, || read_ppm(&out))
    };

    // A whole screen, as it shows.
    let (w, h, rgb) = grim("", "screen").expect("grim took the screen");
    assert_eq!((w, h), (1280, 720));
    let left = agentwm.window("left");
    let at = |x: i32, y: i32| {
        let i = (y as usize * w + x as usize) * 3;
        [rgb[i], rgb[i + 1], rgb[i + 2]]
    };
    assert_eq!(at(left.x + 20, left.y + 20), [255, 0, 0]);

    // One window, by the identifier the window list gives it.
    let right = agentwm.window("right");
    let (w, h, rgb) =
        grim(&format!("-T agentwm-{}", right.id), "window").expect("grim took the window");
    assert_eq!((w as i32, h as i32), (right.width, right.height));
    assert!(rgb.chunks(3).all(|p| p == [0, 0, 255]), "only that window");

    // Agents' programs find nothing to copy.
    let out = agentwm.dir.join("agent.txt");
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            format!(
                "grim -t ppm {}.ppm; echo $? > {}",
                out.display(),
                out.display()
            ),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    let code = wait_for(PATIENCE, || {
        std::fs::read_to_string(&out).ok().filter(|s| !s.is_empty())
    })
    .expect("grim ran for the agent");
    assert_ne!(code.trim(), "0", "grim failed for the agent");
}

#[test]
fn as_the_login_session_agentwm_says_it_is_ready_and_starts_the_session_programs() {
    let dir = std::env::temp_dir().join(format!("agentwm-notify-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let notify = dir.join("notify");
    let socket = std::os::unix::net::UnixDatagram::bind(&notify).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let marks = dir.join("marks");
    let config = format!(
        "[animations]\nenabled = false\nstartup = [\"sh -c 'echo always >> {m}'\"]\n\
         session_startup = [\"sh -c 'echo session >> {m}'\"]\n",
        m = marks.display()
    );
    // The config's top-level keys go before any table.
    let config = config.replacen("[animations]\nenabled = false\n", "", 1)
        + "[animations]\nenabled = false\n";
    let agentwm = Agentwm::start_args(
        "session",
        &config,
        &[("NOTIFY_SOCKET", notify.to_str().unwrap())],
        "1280x720",
        &["--session"],
    );
    let mut buf = [0u8; 64];
    let n = socket
        .recv(&mut buf)
        .expect("agentwm told systemd it is ready");
    assert_eq!(&buf[..n], b"READY=1");
    let both = wait_for(PATIENCE, || {
        let m = std::fs::read_to_string(&marks).ok()?;
        (m.contains("always") && m.contains("session")).then_some(m)
    });
    assert!(both.is_some(), "startup and session_startup both ran");
    drop(agentwm);

    // Without --session only `startup` runs, and nothing is told to systemd.
    std::fs::remove_file(&marks).unwrap();
    let _plain = Agentwm::start_with_env(
        "no-session",
        &config,
        &[("NOTIFY_SOCKET", notify.to_str().unwrap())],
    );
    let always = wait_for(PATIENCE, || {
        std::fs::read_to_string(&marks)
            .ok()
            .filter(|m| m.contains("always"))
    })
    .expect("startup ran");
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !std::fs::read_to_string(&marks).unwrap().contains("session"),
        "{always}"
    );
    socket
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    assert!(socket.recv(&mut buf).is_err(), "no ready notice");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn panels_show_the_users_workspaces_and_windows_and_act_on_them() {
    let agentwm = Agentwm::start("panel", "[animations]\nenabled = false\n");
    agentwm.spawn_client("first", "ff0000");
    agentwm.wait_for_window("first");
    agentwm.spawn_client("second", "00ff00");
    agentwm.wait_for_window("second");
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: [CLIENT, "--app-id", "agentapp", "--color", "0000ff"]
            .map(String::from)
            .to_vec(),
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    std::thread::sleep(Duration::from_millis(700));

    let read = |log: &std::path::Path| std::fs::read_to_string(log).unwrap_or_default();
    let last_workspaces = |log: &std::path::Path| {
        read(log)
            .lines()
            .rfind(|l| l.starts_with("workspaces"))
            .map(str::to_string)
    };
    let wait_workspaces = |log: &std::path::Path, want: &str| {
        wait_for(PATIENCE, || {
            (last_workspaces(log).as_deref() == Some(want)).then_some(())
        })
        .unwrap_or_else(|| panic!("never got {want:?}; got:\n{}", read(log)));
    };

    // A task bar: the user's windows only; a click brings one forward, a middle click closes one.
    let log = agentwm.dir.join("panel.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id panel --color 333333 --panel {} --panel-raise first --panel-close second",
        log.display()
    ));
    wait_for(PATIENCE, || {
        let l = read(&log);
        (l.contains("task first active=true") && l.contains("task second closed")).then_some(())
    })
    .unwrap_or_else(|| panic!("raise and close never happened; got:\n{}", read(&log)));
    assert!(
        wait_for(PATIENCE, || {
            agentwm
                .windows()
                .iter()
                .all(|w| w.app_id.as_deref() != Some("second"))
                .then_some(())
        })
        .is_some(),
        "the closed window went away"
    );
    assert!(read(&log).contains("task panel"), "{}", read(&log));
    assert!(!read(&log).contains("agentapp"), "{}", read(&log));

    // Workspaces: the shown one is starred and follows switches.
    wait_workspaces(&log, "workspaces 1* 2");
    agentwm.action("focus-workspace 2");
    wait_workspaces(&log, "workspaces 1 2*");

    // A click on a workspace shows it.
    let log2 = agentwm.dir.join("panel2.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id panel2 --color 444444 --panel {} --panel-activate 1",
        log2.display()
    ));
    wait_workspaces(&log2, "workspaces 1* 2 3");
    wait_workspaces(&log, "workspaces 1* 2 3");
}

#[test]
fn screen_setting_programs_change_the_users_screens_until_the_config_is_reloaded() {
    let config_text = "[animations]\nenabled = false\n";
    let agentwm = Agentwm::start_full("randr", config_text, &[], "1280x720,1600x1200");
    let randr = |args: &str, name: &str| {
        let out = agentwm.dir.join(format!("{name}.txt"));
        agentwm.action(&format!(
            "spawn sh -c 'wlr-randr {args} > {o}.tmp 2>&1; echo $? >> {o}.tmp; mv {o}.tmp {o}'",
            o = out.display()
        ));
        wait_for(PATIENCE, || std::fs::read_to_string(&out).ok())
            .unwrap_or_else(|| panic!("wlr-randr {args} never finished"))
    };
    let screens = || {
        let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
            panic!("no outputs");
        };
        outputs
            .into_iter()
            .filter(|o| o.name.starts_with("HEADLESS"))
            .map(|o| (o.name, o.x, o.y, o.width, o.height, o.scale))
            .collect::<Vec<_>>()
    };

    let list = randr("", "list");
    assert!(
        list.contains("HEADLESS-1") && list.contains("HEADLESS-2"),
        "{list}"
    );
    assert!(list.contains("1600x1200"), "{list}");
    assert!(
        !list.contains("AGENT"),
        "agent screens are not listed: {list}"
    );
    assert_eq!(
        screens(),
        vec![
            ("HEADLESS-1".into(), 0, 0, 1280, 720, 1.0),
            ("HEADLESS-2".into(), 1280, 0, 1600, 1200, 1.0),
        ]
    );

    // Swap the screens and make the big one sharper.
    let out = randr(
        "--output HEADLESS-2 --pos 0,0 --scale 2 --output HEADLESS-1 --pos 800,0",
        "set",
    );
    assert_eq!(out.trim(), "0", "{out}");
    assert_eq!(
        screens(),
        vec![
            ("HEADLESS-1".into(), 800, 0, 1280, 720, 1.0),
            ("HEADLESS-2".into(), 0, 0, 800, 600, 2.0),
        ]
    );
    // The program hears the change too.
    let list = randr("", "after");
    assert!(list.contains("Scale: 2.0"), "{list}");

    // A mode the screen does not have is refused and changes nothing.
    let out = randr("--output HEADLESS-1 --mode 640x480", "bad");
    assert_ne!(out.trim().lines().last(), Some("0"), "{out}");
    assert_eq!(screens()[0].3, 1280);

    // Reloading the config puts the config's settings back.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        format!("{config_text}# reloaded\n"),
    )
    .unwrap();
    assert!(
        wait_for(PATIENCE, || {
            (screens()[1] == ("HEADLESS-2".into(), 1280, 0, 1600, 1200, 1.0)).then_some(())
        })
        .is_some(),
        "{:?}",
        screens()
    );
}

#[test]
fn night_light_programs_are_told_when_a_screen_has_no_colour_tables() {
    let agentwm = Agentwm::start("gamma", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("gamma.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id night --color 202020 --gamma {}",
        log.display()
    ));
    // The headless screens have none; real ones answer with their table size.
    let got = wait_for(PATIENCE, || {
        std::fs::read_to_string(&log).ok().filter(|l| !l.is_empty())
    })
    .expect("the program got an answer");
    assert_eq!(got.trim(), "gamma failed");
}

#[test]
fn agents_programs_cannot_start_the_users_password_stores() {
    let dir = std::env::temp_dir().join(format!("agentwm-wallet-services-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let services = dir.join("share/dbus-1/services");
    std::fs::create_dir_all(&services).unwrap();
    let service = |name: &str| {
        let mark = dir.join(format!("{name}.started"));
        std::fs::write(
            services.join(format!("{name}.service")),
            format!(
                "[D-BUS Service]\nName={name}\nExec=/bin/sh -c 'touch {}'\n",
                mark.display()
            ),
        )
        .unwrap();
        mark
    };
    let secrets = service("org.freedesktop.secrets");
    let wallet = service("org.kde.kwalletd6");
    let allowed = service("org.example.Allowed");
    let data_dirs = format!(
        "{}:{}",
        dir.join("share").display(),
        std::env::var("XDG_DATA_DIRS").unwrap_or_default()
    );
    let agentwm = Agentwm::start_with_env(
        "wallet",
        "[animations]\nenabled = false\n",
        &[("XDG_DATA_DIRS", &data_dirs)],
    );
    let done = dir.join("done");
    let ping = |name: &str| {
        format!(
            "dbus-send --session --print-reply --reply-timeout=2000 --dest={name} / org.freedesktop.DBus.Peer.Ping;"
        )
    };
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            format!(
                "{}{}{} touch {}",
                ping("org.freedesktop.secrets"),
                ping("org.kde.kwalletd6"),
                ping("org.example.Allowed"),
                done.display()
            ),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    wait_for(PATIENCE, || done.exists().then_some(())).expect("the agent's program finished");
    assert!(allowed.exists(), "other services still start");
    assert!(!secrets.exists(), "the secret service did not start");
    assert!(!wallet.exists(), "the wallet did not start");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn older_screen_copy_programs_copy_the_users_screen() {
    let agentwm = Agentwm::start(
        "wlr-copy",
        "[animations]\nenabled = false\n[layout]\ndefault = \"monocle\"\n",
    );
    agentwm.action(&format!("spawn {CLIENT} --app-id blue --color 2080c0"));
    agentwm.wait_for_window("blue");
    let log = agentwm.dir.join("copy.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id copier --color 2080c0 --screencopy {}",
        log.display()
    ));
    let got = wait_for(PATIENCE, || {
        std::fs::read_to_string(&log).ok().filter(|l| !l.is_empty())
    })
    .expect("the program got its copy");
    let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
        panic!("no outputs");
    };
    let screen = outputs.iter().find(|o| o.agent.is_none()).unwrap();
    assert_eq!(
        got.trim(),
        format!("screencopy {}x{} 2080c0", screen.width, screen.height)
    );
}

#[test]
fn programs_learn_when_their_frames_reach_the_screen_and_its_refresh_rate() {
    let agentwm = Agentwm::start("presentation", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("presented.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id timed --presentation {}",
        log.display()
    ));
    agentwm.wait_for_window("timed");
    let got = wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .ok()
            .filter(|l| l.contains("presented"))
    })
    .expect("the frame was presented");
    // The headless screen refreshes every 16 ms.
    assert!(got.contains("presented refresh=16000000"), "{got}");
}

/// Frame callbacks the `--frames` client logged within `period`.
fn frames_during(log: &std::path::Path, period: Duration) -> usize {
    let count = || {
        std::fs::read_to_string(log)
            .map(|l| l.lines().count())
            .unwrap_or(0)
    };
    let before = count();
    std::thread::sleep(period);
    count() - before
}

#[test]
fn shown_programs_get_a_frame_callback_each_refresh_and_hidden_ones_about_one_a_second() {
    let agentwm = Agentwm::start("frames", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("frames.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id ticking --frames {}",
        log.display()
    ));
    agentwm.wait_for_window("ticking");
    wait_for(PATIENCE, || {
        (frames_during(&log, Duration::from_millis(100)) > 0).then_some(())
    })
    .expect("frame callbacks started");

    // The headless screen refreshes every 16 ms: about 60 a second, and never more than one
    // per refresh although the program answers each with a commit.
    let shown = frames_during(&log, Duration::from_secs(1));
    assert!((30..=70).contains(&shown), "{shown} frames while shown");

    agentwm.action("focus-workspace 2");
    std::thread::sleep(Duration::from_millis(300));
    let hidden = frames_during(&log, Duration::from_secs(3));
    assert!(
        (1..=5).contains(&hidden),
        "{hidden} frames in 3 s while hidden"
    );

    agentwm.action("focus-workspace 1");
    std::thread::sleep(Duration::from_millis(300));
    let back = frames_during(&log, Duration::from_secs(1));
    assert!((30..=70).contains(&back), "{back} frames once shown again");
}

#[test]
fn windows_go_fullscreen_from_a_key_and_on_their_own_request() {
    let agentwm = Agentwm::start("fullscreen", "");
    for (id, color) in [("red", "ff0000"), ("green", "00ff00")] {
        agentwm.spawn_client(id, color);
        agentwm.wait_for_window(id);
    }
    let tiled = (644, 8, 628, 704);
    let whole = (0, 0, 1280, 720);
    agentwm.expect_geometry("green", tiled);

    agentwm.action("toggle-fullscreen");
    agentwm.expect_geometry("green", whole);
    assert!(
        wait_for(PATIENCE, || (!agentwm.window("red").visible).then_some(())).is_some(),
        "the other window is hidden under the fullscreen one"
    );
    assert!(
        wait_for(PATIENCE, || {
            close(agentwm.screenshot().rgb(2, 2), GREEN).then_some(())
        })
        .is_some(),
        "the fullscreen window reaches the corner of the screen"
    );
    agentwm.action("toggle-fullscreen");
    agentwm.expect_geometry("green", tiled);
    assert!(agentwm.window("red").visible);

    agentwm.action("toggle-fullscreen");
    agentwm.expect_geometry("green", whole);
    agentwm.action("focus-left");
    agentwm.expect_geometry("green", tiled);
    assert!(
        agentwm.window("red").focused,
        "focus leaving ends fullscreen"
    );

    agentwm.action(&format!(
        "spawn {CLIENT} --app-id game --color 0000ff --fullscreen"
    ));
    agentwm.wait_for_window("game");
    agentwm.expect_geometry("game", whole);
}

#[test]
fn two_agents_work_at_once_each_on_its_own_screen() {
    use serde_json::json;
    let agentwm = Agentwm::start(
        "twoagents",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n\
         [agents]\nnames = [\"claude\", \"codex\"]\n",
    );
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let mut a = McpClient::start(&agentwm, "claude");
    let mut b = McpClient::start(&agentwm, "codex");

    let screens = |mcp: &mut McpClient| -> serde_json::Value {
        serde_json::from_str(&mcp.ok("list_outputs", json!({}))).unwrap()
    };
    assert_eq!(screens(&mut a)[0]["name"], "AGENT-claude");
    assert_eq!(screens(&mut b)[0]["name"], "AGENT-codex");

    let launch = |mcp: &mut McpClient, app: &str, color: &str| -> u64 {
        let started = mcp.ok(
            "launch",
            json!({ "command": [CLIENT, "--app-id", app, "--color", color, "--log-input", log(app)] }),
        );
        let pid: i32 = started.rsplit(' ').next().unwrap().parse().unwrap();
        let found: serde_json::Value =
            serde_json::from_str(&mcp.ok("wait_for_window", json!({ "app_id": app, "pid": pid })))
                .unwrap();
        found["id"].as_u64().unwrap()
    };
    let wa = launch(&mut a, "first", "ff0000");
    let wb = launch(&mut b, "second", "00ff00");

    let ids = |mcp: &mut McpClient| -> Vec<u64> {
        let w: serde_json::Value =
            serde_json::from_str(&mcp.ok("list_windows", json!({}))).unwrap();
        w.as_array()
            .unwrap()
            .iter()
            .map(|w| w["id"].as_u64().unwrap())
            .collect()
    };
    assert_eq!(ids(&mut a), [wa]);
    assert_eq!(ids(&mut b), [wb]);
    assert!(
        a.fails("close", json!({ "window": wb }))
            .contains("not on AGENT-claude")
    );
    let refused = b.fails("click", json!({ "window": wa, "x": 1, "y": 1 }));
    assert!(refused.contains("no window"), "{refused}");

    // Both type at the same time; each window gets only its own agent's keys.
    a.ok("type_text", json!({ "text": "aaaa" }));
    b.ok("type_text", json!({ "text": "bbbb" }));
    let pressed = |app: &str, seat: &str| {
        read(app)
            .lines()
            .filter(|l| l.starts_with(&format!("{seat} key ")) && l.ends_with("true"))
            .count()
    };
    wait_for(PATIENCE, || {
        (pressed("first", "agent-claude") == 4 && pressed("second", "agent-codex") == 4)
            .then_some(())
    })
    .unwrap_or_else(|| panic!("first:\n{}\nsecond:\n{}", read("first"), read("second")));
    assert!(
        !read("first").contains("agent-codex key"),
        "{}",
        read("first")
    );
    assert!(
        !read("second").contains("agent-claude key"),
        "{}",
        read("second")
    );

    // One agent's layout action leaves the other's screen alone.
    a.ok("wm_action", json!({ "action": "set-layout floating" }));
    let shots = |mcp: &mut McpClient| mcp.call_raw("screenshot", json!({}));
    let (w, h, rgb) = decode_png(shots(&mut b)["content"][0]["data"].as_str().unwrap());
    let i = (((h / 2) * w + w / 2) * 3) as usize;
    assert!(
        close([rgb[i], rgb[i + 1], rgb[i + 2]], GREEN),
        "codex's screen shows its window"
    );

    // The stop key stops both.
    agentwm.action("stop-agents");
    assert!(
        a.fails("type_text", json!({ "text": "x" }))
            .contains("stop")
    );
    assert!(
        b.fails("type_text", json!({ "text": "x" }))
            .contains("stop")
    );
}

#[test]
fn screens_turn_off_until_the_user_moves() {
    let agentwm = Agentwm::start("monitorsoff", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("frames.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id ticking --frames {}",
        log.display()
    ));
    agentwm.wait_for_window("ticking");
    wait_for(PATIENCE, || {
        (frames_during(&log, Duration::from_millis(100)) > 0).then_some(())
    })
    .expect("frame callbacks started");

    agentwm.action("power-off-monitors");
    std::thread::sleep(Duration::from_millis(300));
    let off = frames_during(&log, Duration::from_secs(3));
    assert!((1..=5).contains(&off), "{off} frames in 3 s while off");

    agentwm.send(Request::PointerMove { dx: 5.0, dy: 5.0 });
    std::thread::sleep(Duration::from_millis(300));
    let back = frames_during(&log, Duration::from_secs(1));
    assert!((30..=70).contains(&back), "{back} frames once on again");
}

#[test]
fn screen_changes_give_the_agent_only_what_changed() {
    use serde_json::json;
    let agentwm = Agentwm::start("changes", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("target.log");
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    let mut mcp = McpClient::start(&agentwm, "claude");
    let started = mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00", "--menu", "0000ff", "--log-input", log] }),
    );
    let pid: i32 = started.rsplit(' ').next().unwrap().parse().unwrap();
    let found: serde_json::Value =
        serde_json::from_str(&mcp.ok("wait_for_window", json!({ "app_id": "target", "pid": pid })))
            .unwrap();
    let id = found["id"].as_u64().unwrap();
    wait_for(PATIENCE, || {
        read().contains("agent-claude focus").then_some(())
    })
    .expect("the window never got the agent's focus");
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));

    let first = mcp.call_raw("screen_changes", json!({}));
    let content = first["content"].as_array().unwrap();
    assert_eq!(content.len(), 2, "{first}");
    let (width, height, _) = decode_png(content[0]["data"].as_str().unwrap());
    assert_eq!((width, height), (1280, 800));
    assert!(
        content[1]["text"]
            .as_str()
            .unwrap()
            .contains("No earlier look")
    );
    let same = mcp.ok("screen_changes", json!({}));
    assert!(same.contains("Nothing changed"), "{same}");

    // The menu drawing counts as its window drawing.
    std::thread::sleep(Duration::from_millis(700));
    mcp.ok("click", json!({ "window": id, "x": 300, "y": 200 }));
    wait_for(PATIENCE, || {
        read()
            .contains("agent-claude button 272 false")
            .then_some(())
    })
    .expect("the click never arrived");
    std::thread::sleep(Duration::from_millis(200));
    let windows: serde_json::Value =
        serde_json::from_str(&mcp.ok("list_windows", json!({}))).unwrap();
    let idle = windows[0]["idle_ms"].as_u64().unwrap();
    assert!(
        idle < 600,
        "the window counts as idle for {idle} ms with a new menu"
    );
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));
    let changed = mcp.call_raw("screen_changes", json!({}));
    let content = changed["content"].as_array().unwrap();
    let text = content.last().unwrap()["text"].as_str().unwrap();
    assert!(text.contains("part(s) of your screen changed"), "{text}");
    assert!(
        text.contains(&format!("over window {id} (target)")),
        "{text}"
    );
    let images: Vec<_> = content
        .iter()
        .filter(|c| c["type"] == "image")
        .map(|c| decode_png(c["data"].as_str().unwrap()))
        .collect();
    assert!(!images.is_empty());
    let blue = images.iter().any(|(_, _, rgb)| {
        rgb.chunks(3)
            .any(|px| close([px[0], px[1], px[2]], [0, 0, 255]))
    });
    assert!(blue, "the opened menu is not in the changed parts: {text}");
    let pixels: u64 = images.iter().map(|(w, h, _)| *w as u64 * *h as u64).sum();
    assert!(
        pixels * 4 < 1280 * 800,
        "{pixels} pixels for a menu: {text}"
    );
    let again = mcp.ok("screen_changes", json!({}));
    assert!(again.contains("Nothing changed"), "{again}");
}

#[test]
fn an_agents_session_can_be_watched_afterwards() {
    use serde_json::json;
    let agentwm = Agentwm::start("replay", "[animations]\nenabled = false\n");
    let replay = || match agentwm.send(Request::AgentReplay {
        agent: "claude".into(),
    }) {
        Reply::AgentReplay { page } => page,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(replay(), None, "nothing done yet");
    let mut mcp = McpClient::start(&agentwm, "claude");
    let started = mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00"] }),
    );
    let pid: i32 = started.rsplit(' ').next().unwrap().parse().unwrap();
    mcp.ok("wait_for_window", json!({ "app_id": "target", "pid": pid }));
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 100 }));
    mcp.ok("click", json!({ "x": 100, "y": 100 }));
    mcp.fails("close", json!({ "window": 99999 }));

    let page = wait_for(PATIENCE, || {
        let page = replay()?;
        let text = std::fs::read_to_string(&page).ok()?;
        text.contains(r#""tool":"close""#).then_some((page, text))
    });
    let (page, text) = page.expect("the replay never got the last action");
    assert!(page.starts_with(agentwm.dir.join("state/agentwm/replays/claude")));
    for tool in ["launch", "wait_for_window", "wait_for_idle", "click"] {
        assert!(
            text.contains(&format!(r#""tool":"{tool}""#)),
            "{tool}: {text}"
        );
    }
    assert!(text.contains(r#""ok":false"#), "the failed close is marked");
    // The last picture shows the agent's window: a half-size picture of its 1280x800 screen.
    let last = text
        .rsplit(r#""frame":""#)
        .next()
        .and_then(|rest| rest.split('"').next())
        .unwrap();
    let file = std::fs::File::open(page.parent().unwrap().join(last)).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgb).unwrap();
    assert_eq!((info.width, info.height), (640, 400));
    let i = ((200 * 640 + 320) * 3) as usize;
    assert!(
        close([rgb[i], rgb[i + 1], rgb[i + 2]], [0, 255, 0]),
        "{last}"
    );
}

#[test]
fn a_tag_shows_who_shares_the_screen_and_a_key_stops_them() {
    let agentwm = Agentwm::start("casts", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "0000ff");
    agentwm.wait_for_window("user");
    let casts = |agentwm: &Agentwm| match agentwm.send(Request::Casts) {
        Reply::Casts { casts } => casts,
        other => panic!("unexpected reply {other:?}"),
    };
    let tagged = |agentwm: &Agentwm| island_red(&agentwm.screenshot()) > 8;
    assert!(casts(&agentwm).is_empty());
    assert!(!tagged(&agentwm));

    let log = agentwm.dir.join("cast.log");
    let before = Instant::now();
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id caster --cast {}",
        log.display()
    ));
    agentwm.wait_for_window("caster");
    let listed = wait_for(PATIENCE, || {
        let casts = casts(&agentwm);
        (!casts.is_empty()).then_some(casts)
    })
    .expect("the cast was never listed");
    // A screenshot's session is short; only one that lasts counts as sharing.
    assert!(
        before.elapsed() >= Duration::from_millis(1500),
        "too early to call it sharing"
    );
    assert_eq!(listed.len(), 1);
    assert!(listed[0].program.starts_with("agentwm-test"), "{listed:?}");
    assert!(listed[0].shares.starts_with("HEADLESS"), "{listed:?}");
    wait_for(PATIENCE, || tagged(&agentwm).then_some(())).expect("no red dot on the island");
    // What programs capture leaves the island out: the other side of a call does not see it.
    let out = agentwm.dir.join("shared.ppm");
    agentwm.action(&format!("spawn sh -c 'grim -t ppm {}'", out.display()));
    let (w, _, rgb) = wait_for(PATIENCE, || read_ppm(&out)).expect("grim ran");
    let shared = Image {
        width: w as u32,
        data: rgb
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
    };
    assert_eq!(
        island_red(&shared),
        0,
        "the island is in the shared picture"
    );
    assert!(
        (300..630).all(|x| close(shared.rgb(x, 24), [0, 0, 255])),
        "something of the island is in the shared picture"
    );

    agentwm.action("stop-casts");
    assert!(casts(&agentwm).is_empty());
    wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .contains("cast stopped")
            .then_some(())
    })
    .expect("the program never heard its cast stop");
    wait_for(PATIENCE, || (!tagged(&agentwm)).then_some(())).expect("the tag stayed");
}

/// Whether a colour is one of the test windows' own, untouched.
fn pure(c: [u8; 3]) -> bool {
    c.iter().all(|c| matches!(c, 0 | 170 | 255))
}

/// How many icons lie in the switcher's panel in the middle of the screen: runs along it, at
/// least half an icon wide, that look unlike the panel just above the icons. Thinner runs are
/// the panel's rim.
fn icons_in_row(shot: &Image) -> usize {
    let icon = |x: u32| {
        let (a, b) = (shot.rgb(x, 360), shot.rgb(x, 312));
        a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 40)
    };
    // Runs of such places closer than a few pixels count as one.
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in (0..shot.width).filter(|x| icon(*x)) {
        match runs.last_mut() {
            Some((_, end)) if x - *end <= 4 => *end = x,
            _ => runs.push((x, x)),
        }
    }
    runs.iter().filter(|(a, b)| b - a >= 24).count()
}

#[test]
fn alt_tab_goes_through_windows_in_the_order_they_were_used() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    const Q: u32 = 16;
    let agentwm = Agentwm::start(
        "switcher",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let focused = |agentwm: &Agentwm| {
        agentwm
            .windows()
            .into_iter()
            .find(|w| w.focused)
            .and_then(|w| w.app_id)
            .unwrap_or_default()
    };
    let wait_focus = |agentwm: &Agentwm, app: &str| {
        wait_for(PATIENCE, || (focused(agentwm) == app).then_some(()))
            .unwrap_or_else(|| panic!("{app} never got the focus; {} has it", focused(agentwm)));
    };
    for (app, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        agentwm.spawn_client(app, color);
        agentwm.wait_for_window(app);
        wait_focus(&agentwm, app);
    }

    // A quick Alt+Tab goes back to the window used before, and another one returns.
    agentwm.key(ALT, true);
    tap(TAB);
    agentwm.key(ALT, false);
    wait_focus(&agentwm, "green");
    agentwm.key(ALT, true);
    tap(TAB);
    agentwm.key(ALT, false);
    wait_focus(&agentwm, "blue");

    // Held, it shows a panel in the middle with an icon for each app; Tab twice selects the
    // oldest.
    agentwm.key(ALT, true);
    tap(TAB);
    tap(TAB);
    let band = |shot: &Image| (600..680).map(|x| shot.rgb(x, 360)).find(|c| !pure(*c));
    agentwm.wait_for(
        |s| band(s).is_some() && icons_in_row(s) == 3,
        "the panel over the windows with three icons",
    );
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            std::path::Path::new(&dir).join("switcher-test.png"),
        )
        .unwrap();
    }
    // Escape leaves it without switching.
    tap(ESC);
    agentwm.key(ALT, false);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(focused(&agentwm), "blue");
    agentwm.wait_for_pixels(&[((1270, 700), [0, 0, 255])]);

    // Letting go switches, also to a window on another workspace.
    agentwm.action("move-to-workspace 2");
    agentwm.action("focus-workspace 1");
    wait_for(PATIENCE, || (!agentwm.window("blue").visible).then_some(()))
        .expect("blue never left");
    std::thread::sleep(Duration::from_millis(900));
    let now = focused(&agentwm);
    agentwm.key(ALT, true);
    tap(TAB);
    agentwm.key(ALT, false);
    wait_focus(&agentwm, "blue");
    assert!(agentwm.window("blue").visible, "its workspace is shown");
    assert_ne!(now, "blue");

    // q closes the selected window and the switcher stays open on the rest.
    agentwm.key(ALT, true);
    tap(TAB);
    std::thread::sleep(Duration::from_millis(250));
    tap(Q);
    agentwm.key(ALT, false);
    wait_for(PATIENCE, || (agentwm.windows().len() == 2).then_some(())).expect("q closed nothing");
}

/// The switcher drawn by the compositor's own interface (a frosted panel, a glass selector): it
/// opens over light, dark and many-coloured windows, its selection moves to the next icon and it
/// goes again. Saves the frames under target/karsilastirma/l6/alttab7/.
#[test]
fn alt_tab_opens_moves_its_selection_and_closes_on_the_kits_glass() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/karsilastirma/l6/alttab7");
    std::fs::create_dir_all(&out).unwrap();
    let strip_of = |n: u64| {
        agentwm_layout::switcher::Switcher::new(
            (0..n)
                .map(|i| agentwm_layout::switcher::Candidate {
                    id: agentwm_layout::WindowId(i),
                    stamp: Some(10 - i),
                    app_id: Some(format!("app{i}")),
                    on_workspace: true,
                    on_output: true,
                    width: 1.,
                    height: 1.,
                })
                .collect(),
        )
        .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.))
    };
    let strip = strip_of(5);
    // The panel of n apps in the middle: an icon at each icon's centre, the windows just
    // beside it on the left and right.
    let panel = |shot: &Image, n: u64, rgb: [u8; 3], tone: &str| {
        let s = strip_of(n);
        let y = (s.band.y + s.band.h / 2.) as u32;
        for (_, r) in &s.icons {
            let c = shot.rgb((r.x + r.w / 2.) as u32, (r.y + r.h / 2.) as u32);
            assert_ne!(c, rgb, "{tone}: no icon at {r:?}");
        }
        assert_eq!(shot.rgb(s.band.x as u32 - 90, y), rgb, "{tone}: {n} apps");
        assert_eq!(
            shot.rgb(s.band.right() as u32 + 90, y),
            rgb,
            "{tone}: {n} apps"
        );
    };
    // Beside each icon, inside its selection's room: a few points down its left side.
    let beside = |i: usize| {
        let r = strip.icons[i].1;
        [0.03f64, 0.07, 0.11].into_iter().flat_map(move |k| {
            [0.25f64, 0.5, 0.75].map(|v| ((r.x - r.w * k) as u32, (r.y + r.h * v) as u32))
        })
    };
    for (tone, colour, rgb) in [
        ("light", "e8e8ee", [0xe8, 0xe8, 0xee]),
        ("dark", "1e1e22", [0x1e, 0x1e, 0x22]),
    ] {
        let agentwm = Agentwm::start(
            &format!("l6-alttab-{tone}"),
            &format!("[theme]\nappearance = \"{tone}\"\n[input.keyboard]\nlayout = \"us\"\n"),
        );
        let tap = |code: u32| {
            agentwm.key(code, true);
            agentwm.key(code, false);
        };
        let save = |name: &str| {
            let shot = agentwm.screenshot();
            std::fs::copy(
                agentwm.dir.join("shot.png"),
                out.join(format!("{tone}-{name}.png")),
            )
            .unwrap();
            shot
        };
        for app in ["red", "green"] {
            agentwm.spawn_client(app, colour);
            agentwm.wait_for_window(app);
        }
        std::thread::sleep(Duration::from_millis(800));
        agentwm.wait_for_pixels(&[((1270, 360), rgb)]);
        agentwm.key(ALT, true);
        tap(TAB);
        std::thread::sleep(Duration::from_millis(900));
        let two = save("open-2");
        panel(&two, 2, rgb, tone);
        assert_eq!(two.rgb(1270, 360), rgb, "{tone}: a panel, not a strip");
        tap(ESC);
        agentwm.key(ALT, false);
        std::thread::sleep(Duration::from_millis(400));

        for app in ["blue", "cyan", "pink"] {
            agentwm.spawn_client(app, colour);
            agentwm.wait_for_window(app);
        }
        std::thread::sleep(Duration::from_millis(800));
        agentwm.wait_for_pixels(&[((1270, 360), rgb)]);

        agentwm.key(ALT, true);
        tap(TAB);
        std::thread::sleep(Duration::from_millis(900));
        let open = save("open-5");
        assert_eq!(open.rgb(1270, 360), rgb, "{tone}: a panel, not a strip");
        panel(&open, 5, rgb, tone);
        // The frosted panel is a grey of the page's tone: neither black nor white.
        let side = open.rgb(
            strip.band.x as u32 + 8,
            (strip.band.y + strip.band.h / 2.) as u32,
        );
        let grey = side.iter().map(|c| *c as u32).sum::<u32>() / 3;
        let want = if tone == "dark" { 18..70 } else { 200..252 };
        assert!(want.contains(&grey), "{tone}: the panel is {side:?}");

        tap(TAB);
        std::thread::sleep(Duration::from_millis(60));
        save("moving");
        std::thread::sleep(Duration::from_millis(1000));
        let moved = save("moved");
        // The selection's glass bends the icon under it out to its rim, so beside the icon its
        // room looks different from the plain panel (a little, clear glass over frosted): it
        // left icon 1 and rests by icon 2.
        let differ = |a: &Image, b: &Image, i: usize| -> u32 {
            beside(i)
                .map(|(x, y)| {
                    let s = |shot: &Image| shot.rgb(x, y).iter().map(|c| *c as i32).sum::<i32>();
                    s(a).abs_diff(s(b))
                })
                .sum()
        };
        assert!(
            differ(&open, &moved, 1) > 12 && differ(&moved, &open, 2) > 12,
            "{tone}: the selection never moved from icon 1 to icon 2: {} {}",
            differ(&open, &moved, 1),
            differ(&moved, &open, 2)
        );
        // No spikes: just inside the selector's rim, the middle of each side looks like the
        // same side a quarter along (the icon is not drawn out to the rim there).
        let r = strip.icons[2].1;
        let pad = r.w * 0.14;
        let (x0, y0, x1, y1) = (
            r.x - pad + 3.,
            r.y - pad + 3.,
            r.right() + pad - 3.,
            r.bottom() + pad - 3.,
        );
        let (cx, cy) = ((x0 + x1) / 2., (y0 + y1) / 2.);
        let (qx, qy) = (x0 + (x1 - x0) / 4., y0 + (y1 - y0) / 4.);
        for (mid, quarter) in [
            ((cx, y0), (qx, y0)),
            ((cx, y1), (qx, y1)),
            ((x0, cy), (x0, qy)),
            ((x1, cy), (x1, qy)),
        ] {
            let a = moved.rgb(mid.0 as u32, mid.1 as u32);
            let b = moved.rgb(quarter.0 as u32, quarter.1 as u32);
            let diff: u32 = a.iter().zip(b).map(|(a, b)| a.abs_diff(b) as u32).sum();
            assert!(
                diff < 90,
                "{tone}: a spike at the selector's rim {mid:?}: {a:?} against {b:?}"
            );
        }

        // w shows only this workspace's windows and says so on a line of glass under the strip.
        tap(17);
        std::thread::sleep(Duration::from_millis(900));
        let label = save("label");
        let y = strip.band.bottom() as u32 + 35;
        assert!(
            (520..760).any(|x| label
                .rgb(x, y)
                .iter()
                .zip(moved.rgb(x, y))
                .any(|(a, b)| a.abs_diff(b) > 30)),
            "{tone}: no line under the strip"
        );

        tap(ESC);
        agentwm.key(ALT, false);
        agentwm.wait_for_pixels(&[((1270, 360), rgb), ((320, 360), rgb), ((960, 360), rgb)]);
        save("closed");
    }
}

/// The switcher over many-coloured windows with its motions slowed down eight times: the
/// panel blurs the windows behind it, and frames of its opening, a slide, a slide round from
/// the last icon to the first, its label and its closing are saved under
/// target/karsilastirma/l6/alttab7/.
#[test]
fn alt_tab_blurs_what_is_behind_it_and_its_motions_show_frame_by_frame() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/karsilastirma/l6/alttab7");
    std::fs::create_dir_all(&out).unwrap();
    let agentwm = Agentwm::start(
        "l6-alttab-busy",
        "[animations]\nslowdown = 8\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let save = |name: &str| {
        let shot = agentwm.screenshot();
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            out.join(format!("busy-{name}.png")),
        )
        .unwrap();
        shot
    };
    let wait = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
    for (app, colour) in [
        ("red", "ff2020"),
        ("green", "20c040"),
        ("blue", "2040ff"),
        ("yellow", "ffd020"),
        ("pink", "ff40c0"),
    ] {
        agentwm.spawn_client(app, colour);
        agentwm.wait_for_window(app);
    }
    wait(4000);
    let before = agentwm.screenshot();
    let strip = agentwm_layout::switcher::Switcher::new(
        (0..5)
            .map(|i| agentwm_layout::switcher::Candidate {
                id: agentwm_layout::WindowId(i),
                stamp: Some(10 - i),
                app_id: None,
                on_workspace: true,
                on_output: true,
                width: 1.,
                height: 1.,
            })
            .collect(),
    )
    .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.));
    let band = strip.band;

    agentwm.key(ALT, true);
    tap(TAB);
    wait(250);
    save("opening-1");
    wait(250);
    save("opening-2");
    wait(3500);
    let open = save("open-5");
    // Where two windows meet behind the panel's top room, the panel shows a soft blur of
    // both rather than a sharp edge or a flat colour.
    // The dark material lets about 38% of the backdrop through, 1.8 times saturated, so the
    // blurred edge keeps under a quarter of its step.
    let y_in = (band.y + 10.) as u32;
    let step_at = |shot: &Image, x: u32, y: u32| {
        let (a, b) = (shot.rgb(x - 2, y), shot.rgb(x + 2, y));
        a.iter()
            .zip(b)
            .map(|(a, b)| a.abs_diff(b) as u32)
            .sum::<u32>()
    };
    let edge = ((band.x as u32 + 40)..(band.right() as u32 - 40))
        .find(|x| step_at(&before, *x, y_in) > 120)
        .expect("no edge between windows behind the panel");
    let sharp = step_at(&before, edge, y_in);
    let soft = step_at(&open, edge, y_in);
    assert!(
        soft * 4 < sharp,
        "the edge is not blurred: {soft} against {sharp}"
    );
    let far = |x: u32| open.rgb(x, y_in);
    let (l, r) = (far(edge - 40), far(edge + 40));
    assert!(
        l.iter().zip(r).any(|(a, b)| a.abs_diff(b) > 6),
        "the windows do not show through: {l:?} {r:?}"
    );

    tap(TAB);
    for i in 1..=3 {
        wait(180);
        save(&format!("slide-{i}"));
    }
    wait(4000);
    tap(TAB);
    wait(4000);
    tap(TAB);
    wait(4000);
    save("last");
    tap(TAB);
    for i in 1..=4 {
        wait(220);
        save(&format!("wrap-{i}"));
    }
    wait(4000);
    tap(17);
    wait(4000);
    save("label");
    tap(ESC);
    agentwm.key(ALT, false);
    wait(250);
    save("closing-1");
    wait(400);
    save("closing-2");
    wait(3000);
    save("closed");
}

/// One frame of the switcher as the headless screen traced it (`AGENTWM_HEADLESS_TRACE`).
#[derive(Debug, Clone, Copy)]
struct TracedFrame {
    #[allow(dead_code, reason = "read from the trace, kept for printing")]
    refresh: u64,
    at: f64,
    took: f64,
    dt: f64,
    scale: f64,
    alpha: f64,
    paints: u64,
}

/// Opens Alt-Tab over windows of `colours` (one fills the screen when there is one) on a
/// headless screen refreshing at 144 Hz, closes it, and gives the frames it drew and the trace
/// directory. `env` adds to the compositor's environment.
fn alt_tab_at_144_hz(
    name: &str,
    colours: &[&str],
    env: &[(&str, &str)],
) -> (Vec<TracedFrame>, std::path::PathBuf) {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let dir = std::env::temp_dir().join(format!("agentwm-trace-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut all = vec![
        ("AGENTWM_HEADLESS_HZ", "144"),
        ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
    ];
    all.extend_from_slice(env);
    let agentwm = Agentwm::start_with_env(name, "[input.keyboard]\nlayout = \"us\"\n", &all);
    for (i, colour) in colours.iter().enumerate() {
        let app = format!("app{i}");
        agentwm.spawn_client(&app, colour);
        agentwm.wait_for_window(&app);
    }
    std::thread::sleep(Duration::from_millis(2500));
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let read = || -> Vec<TracedFrame> {
        let text = std::fs::read_to_string(dir.join("frames.txt")).unwrap_or_default();
        text.lines()
            .map(|l| {
                let v: Vec<f64> = l.split(' ').map(|w| w.parse().unwrap()).collect();
                TracedFrame {
                    refresh: v[0] as u64,
                    at: v[1],
                    took: v[2],
                    dt: v[3],
                    scale: v[4],
                    alpha: v[5],
                    paints: v[6] as u64,
                }
            })
            .collect()
    };
    // Waits (on the frames, as a stepped clock moves only as fast as frames are drawn) until
    // the switcher has opened all the way and rested a little, then closes it and waits until
    // it has gone.
    let once = |time: usize| {
        agentwm.key(ALT, true);
        tap(TAB);
        let opened = wait_for(Duration::from_secs(120), || {
            let runs = runs(&read());
            let run = runs.get(time - 1)?;
            let at = run
                .iter()
                .position(|f| f.alpha > 0.999 && f.scale > 0.999)?;
            (runs.len() == time && run.len() > at + 30).then_some(())
        });
        assert!(opened.is_some(), "the switcher never opened all the way");
        tap(ESC);
        agentwm.key(ALT, false);
        let gone = wait_for(Duration::from_secs(120), || {
            let frames = read();
            (frames.last()?.scale == 0.0).then_some(())
        });
        assert!(gone.is_some(), "the switcher never went");
    };
    once(1);
    std::thread::sleep(Duration::from_millis(500));
    // Again, as the switcher is used all day: everything it needs is made by now.
    once(2);
    (read(), dir)
}

/// The traced frames in runs, one per time the switcher showed: each ends with the frame
/// drawn just after it went.
fn runs(frames: &[TracedFrame]) -> Vec<Vec<TracedFrame>> {
    let mut out: Vec<Vec<TracedFrame>> = vec![Vec::new()];
    for f in frames {
        out.last_mut().unwrap().push(*f);
        if f.scale == 0.0 {
            out.push(Vec::new());
        }
    }
    out.retain(|r| !r.is_empty());
    out
}

#[test]
fn alt_tab_draws_a_new_evenly_moved_frame_on_every_refresh_while_it_opens() {
    const REFRESH: f64 = 1000.0 / 144.0;
    for (tone, colours) in [
        ("dark", vec!["1e1e22", "2a2a30", "141418"]),
        ("light", vec!["e8e8ee", "f6f6fa", "d8d8e0"]),
        (
            "busy",
            vec!["ff2020", "20c040", "2040ff", "ffd020", "ff40c0"],
        ),
    ] {
        let (frames, dir) = alt_tab_at_144_hz(&format!("pace-{tone}"), &colours, &[]);
        let _ = std::fs::remove_dir_all(&dir);
        let runs = runs(&frames);
        assert_eq!(runs.len(), 2, "{tone}: opened twice");
        for (i, run) in runs.iter().enumerate() {
            let opened = run
                .iter()
                .position(|f| f.alpha > 0.999 && f.scale > 0.999)
                .expect("never opened all the way");
            let closing = run.iter().rposition(|f| f.alpha > 0.999).unwrap() + 1;
            let took: Vec<f64> = run.iter().map(|f| f.took).collect();
            let gaps: Vec<f64> = run.windows(2).map(|w| w[1].at - w[0].at).collect();
            let worst = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
            eprintln!(
                "{tone} #{}: {} frames opening, {} closing; frame took mean {:.2} ms, max {:.2} ms (first {:.2}); gap max {:.2} ms; moved by {:?} ms",
                i + 1,
                opened + 1,
                run.len() - closing,
                took.iter().sum::<f64>() / took.len() as f64,
                worst(&took[1..]),
                took[0],
                worst(&gaps),
                run[..=opened]
                    .iter()
                    .map(|f| (f.dt * 100.0).round() / 100.0)
                    .collect::<Vec<_>>(),
            );
            let opening = &run[..=opened];
            assert!(opening.len() > 20, "{tone}: {} frames", opening.len());
            // The first time, the panel's pictures go to the GPU on its first frame; every
            // time after that, nothing waits.
            let from = if i == 0 { 1 } else { 0 };
            // Wall-clock pacing: a test machine busy with other compositors delays a few
            // frames, so allow some; before the fix every second refresh was missed.
            let late = opening[from..]
                .windows(2)
                .filter(|w| w[1].at - w[0].at > REFRESH * 1.5)
                .count();
            assert!(
                late * 7 <= opening.len(),
                "{tone} #{}: {late} refreshes without a frame while opening",
                i + 1
            );
            for w in opening[from..].windows(2) {
                assert!(
                    (w[1].dt - REFRESH * ((w[1].at - w[0].at) / REFRESH).round().max(1.0)).abs()
                        < 0.05,
                    "{tone} #{}: moved by {:.2} ms, not the refreshes that passed",
                    i + 1,
                    w[1].dt
                );
                assert!(
                    w[1].alpha >= w[0].alpha && w[1].scale >= w[0].scale,
                    "{tone}: went back"
                );
            }
            assert!(
                (opening[0].dt - REFRESH).abs() < 0.05 && opening[0].alpha > 0.0,
                "{tone}: the first frame already shows it coming in: {:?}",
                opening[0]
            );
            assert_eq!(
                opening.last().unwrap().paints,
                opening[0].paints,
                "{tone}: the panel was painted again on the CPU while opening"
            );
            // And closing goes over frames as evenly, to nothing.
            // (Its frames one by one are checked on a stepped clock in
            // alt_tab_fades_in_and_out_without_leaving_a_trail.)
            for w in run[closing..].windows(2) {
                assert!(w[1].alpha <= w[0].alpha, "{tone}: closing went back");
            }
        }
    }
}

/// Every frame of Alt-Tab opening and closing at 144 Hz on a stepped clock, over a dark, a light
/// and a colourful page. In each frame, outside the panel and its shadow the page is exactly as
/// it is without the switcher, and inside the panel it differs from the page by no more than
/// the panel's opacity lets it: nothing lingers as the panel fades. Saves the open switcher and
/// contact sheets of every second frame to target/karsilastirma/l6/alttab7/.
#[test]
fn alt_tab_fades_in_and_out_without_leaving_a_trail() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/karsilastirma/l6/alttab7");
    std::fs::create_dir_all(&out).unwrap();
    let tones = [
        ("dark", vec!["1e1e22", "2a2a30", "141418"]),
        ("light", vec!["e8e8ee", "f6f6fa", "d8d8e0"]),
        (
            "busy",
            vec!["ff2020", "20c040", "2040ff", "ffd020", "ff40c0"],
        ),
    ];
    side_by_side(3, &tones, |(tone, colours)| {
        let (frames, dir) = alt_tab_at_144_hz(
            &format!("trail-{tone}"),
            colours,
            &[
                ("AGENTWM_HEADLESS_STEPPED", "1"),
                ("AGENTWM_HEADLESS_DUMP", "1"),
                // Only what changed is drawn into the buffer as it was, as on a real screen:
                // what was not damaged and redrawn stays in the picture.
                ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ],
        );
        let strip = agentwm_layout::switcher::Switcher::new(
            (0..colours.len() as u64)
                .map(|i| agentwm_layout::switcher::Candidate {
                    id: agentwm_layout::WindowId(i),
                    stamp: Some(10 - i),
                    app_id: None,
                    on_workspace: true,
                    on_output: true,
                    width: 1.,
                    height: 1.,
                })
                .collect(),
        )
        .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.));
        let band = strip.band;
        let (cx, cy) = (band.x + band.w / 2., band.y + band.h / 2.);
        let load = |f: &TracedFrame| {
            image::open(dir.join(format!("{:06}.png", f.refresh)))
                .unwrap()
                .to_rgba8()
        };
        let runs = runs(&frames);
        // The page alone: the frame drawn just after the switcher went.
        let last = runs[0].last().unwrap();
        assert_eq!(
            last.alpha, 0.0,
            "{tone}: the last traced frame has no switcher"
        );
        let page = load(last);
        let mut sheets: Vec<(String, Vec<image::RgbaImage>)> = Vec::new();
        for (part, range) in [
            (
                "opening",
                0..runs[0].iter().position(|f| f.alpha > 0.999).unwrap() + 4,
            ),
            (
                "closing",
                runs[0].iter().rposition(|f| f.alpha > 0.999).unwrap()..runs[0].len(),
            ),
        ] {
            let mut tiles = Vec::new();
            for (k, f) in runs[0][range].iter().enumerate() {
                let shot = load(f);
                // The panel and its shadow room (72 px) as grown this frame.
                let s = f.scale;
                let grow = |x: f64, y: f64| (cx + (x - cx) * s, cy + (y - cy) * s);
                let (x0, y0) = grow(band.x - 72., band.y - 72.);
                let (x1, y1) = grow(band.right() + 72., band.y + band.h + 72.);
                let (bx0, by0) = grow(band.x, band.y);
                let (bx1, by1) = grow(band.right(), band.y + band.h);
                let mut inside = (0u64, 0u64, 0u32);
                for y in 0..720u32 {
                    for x in 0..1280u32 {
                        let (a, b) = (shot.get_pixel(x, y).0, page.get_pixel(x, y).0);
                        let d = (0..3).map(|i| a[i].abs_diff(b[i]) as u32).max().unwrap();
                        let (xf, yf) = (x as f64 + 0.5, y as f64 + 0.5);
                        // The label line under the panel is drawn too; leave its row out.
                        let label = yf > y1 && yf < y1 + 60.;
                        if (xf < x0 - 1. || xf > x1 + 1. || yf < y0 - 1. || yf > y1 + 1.) && !label
                        {
                            assert!(
                                d <= 1,
                                "{tone} {part} frame {k} (opacity {:.3}): ({x}, {y}) outside the panel is {:?}, the page is {:?}",
                                f.alpha,
                                a,
                                b
                            );
                        }
                        if xf > bx0 + 30. && xf < bx1 - 30. && yf > by0 + 4. && yf < by1 - 4. {
                            inside.0 += d as u64;
                            inside.1 += 1;
                            inside.2 = inside.2.max(d);
                        }
                    }
                }
                // Inside, the panel shows only as much as its opacity: each of its layers there
                // (frosted glass, selection, icon) is mixed with what is under it by that much, so
                // together they change the page by at most 1 - (1 - opacity)^3.
                let allowed = (1.0 - (1.0 - f.alpha).powi(3)) * 255.0 + 3.0;
                if (inside.2 as f64) > allowed {
                    shot.save(out.join(format!("failed-{tone}-{part}-{k}.png")))
                        .unwrap();
                    page.save(out.join(format!("failed-{tone}-page.png")))
                        .unwrap();
                }
                assert!(
                    (inside.2 as f64) <= allowed,
                    "{tone} {part} frame {k}: the panel at opacity {:.3} changes the page by up to {} (mean {:.1})",
                    f.alpha,
                    inside.2,
                    inside.0 as f64 / inside.1.max(1) as f64
                );
                if k % 2 == 0 {
                    tiles.push(shot);
                }
            }
            sheets.push((part.to_string(), tiles));
        }
        // The switcher open, full size.
        let open = runs[0]
            .iter()
            .find(|f| f.alpha > 0.999 && f.scale > 0.999)
            .unwrap();
        load(open)
            .save(out.join(format!("{tone}-open.png")))
            .unwrap();
        for (part, tiles) in sheets {
            let (tw, th, cols) = (320u32, 180u32, 6u32);
            let rows = (tiles.len() as u32).div_ceil(cols);
            let mut sheet =
                image::RgbaImage::from_pixel(cols * tw, rows * th, image::Rgba([0, 0, 0, 255]));
            for (i, tile) in tiles.iter().enumerate() {
                let small =
                    image::imageops::resize(tile, tw, th, image::imageops::FilterType::Triangle);
                image::imageops::overlay(
                    &mut sheet,
                    &small,
                    ((i as u32 % cols) * tw) as i64,
                    ((i as u32 / cols) * th) as i64,
                );
            }
            sheet
                .save(out.join(format!("{tone}-{part}-every-2nd-frame.png")))
                .unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    });
}

/// The Alt-Tab panel is frosted liquid glass with a gentle rim: over a page of thin
/// high-contrast lines the lines under its rim stay where they are (blurred, but not drawn out
/// into hooks or spikes along the edge), over light, dark and colourful pages, with 2 and 5
/// apps. Saves the shots and 4x crops of the rim to target/karsilastirma/l6/alttab7/.
#[test]
#[cfg(feature = "glass")]
fn alt_tab_is_frosted_glass_whose_rim_draws_no_hooks_over_sharp_lines() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/l6/alttab7");
    std::fs::create_dir_all(&out).unwrap();
    let strip_of = |n: u64| {
        agentwm_layout::switcher::Switcher::new(
            (0..n)
                .map(|i| agentwm_layout::switcher::Candidate {
                    id: agentwm_layout::WindowId(i),
                    stamp: Some(10 - i),
                    app_id: Some(format!("app{i}")),
                    on_workspace: true,
                    on_output: true,
                    width: 1.,
                    height: 1.,
                })
                .collect(),
        )
        .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.))
    };
    let lum = |c: [u8; 3]| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
    type Page = fn(u32, u32) -> [u8; 3];
    let pages: [(&str, Page); 3] = [
        ("light", |x, y| {
            if x % 40 < 2 || (359..361).contains(&y) {
                [10, 10, 14]
            } else {
                [228, 228, 234]
            }
        }),
        ("dark", |x, y| {
            if x % 40 < 2 || (359..361).contains(&y) {
                [245, 245, 250]
            } else {
                [28, 28, 32]
            }
        }),
        ("colour", |x, y| {
            const C: [[u8; 3]; 6] = [
                [230, 40, 40],
                [250, 200, 30],
                [40, 190, 80],
                [30, 170, 230],
                [60, 60, 220],
                [210, 50, 200],
            ];
            if x % 40 < 2 || (359..361).contains(&y) {
                [10, 10, 14]
            } else {
                C[((x + y) / 48) as usize % 6]
            }
        }),
    ];
    for (name, page) in pages {
        let file = wallpaper(&format!("alttab7-{name}"), page);
        let agentwm = Agentwm::start(
            &format!("alttab7-{name}"),
            &format!(
                "[theme]\nappearance = \"{}\"\n\
                 [background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n\
                 [input.keyboard]\nlayout = \"us\"\n",
                if name == "light" { "light" } else { "dark" },
                file.display()
            ),
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        agentwm.wait_for(|s| s.rgb(20, 20) == page(20, 20), "the wallpaper");
        let tap = |code: u32| {
            agentwm.key(code, true);
            agentwm.key(code, false);
        };
        // The windows live on workspace 1 and workspace 2 is shown, so the page itself lies
        // behind the panel.
        let mut spawned = 0;
        for n in [2u64, 5] {
            agentwm.action("focus-workspace 1");
            while spawned < n {
                let app = format!("app{spawned}");
                agentwm.spawn_client(&app, "808080");
                agentwm.wait_for_window(&app);
                spawned += 1;
            }
            agentwm.action("focus-workspace 2");
            agentwm.wait_for(
                |s| {
                    (100..1200)
                        .step_by(37)
                        .all(|x| s.rgb(x, 100) == page(x, 100))
                },
                "the empty workspace",
            );
            agentwm.key(ALT, true);
            tap(TAB);
            // Long past the probe's easing of the panel's tone.
            std::thread::sleep(Duration::from_millis(1500));
            let shot = agentwm.screenshot();
            let png = out.join(format!("{name}-{n}.png"));
            std::fs::copy(agentwm.dir.join("shot.png"), &png).unwrap();
            tap(ESC);
            agentwm.key(ALT, false);
            std::thread::sleep(Duration::from_millis(300));

            let band = strip_of(n).band;
            let (bx, by) = (band.x as u32, band.y as u32);
            let (br, bb) = (band.right() as u32, (band.y + band.h) as u32);
            // Frosted: inside, the lines are blurred away to a soft trace.
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for x in (bx + 30)..(bx + 30 + 80) {
                let l = lum(shot.rgb(x, by + 8));
                lo = lo.min(l);
                hi = hi.max(l);
            }
            let page_span = (lum(page(0, 0)) - lum(page(2, 1))).abs();
            assert!(
                name == "colour" || hi - lo < page_span * 0.5,
                "{name} {n}: the lines under the panel are not blurred ({lo:.0}..{hi:.0})"
            );
            // Where a line's trace is, row by row (or column by column) along the rim.
            let centre = |samples: &mut dyn Iterator<Item = (f64, f64)>| {
                let v: Vec<(f64, f64)> = samples.collect();
                let (top, bottom) = v.iter().fold((f64::MIN, f64::MAX), |(a, b), (_, l)| {
                    (a.max(*l), b.min(*l))
                });
                let far = if lum(page(0, 0)) > 128.0 { top } else { bottom };
                let w: Vec<(f64, f64)> = v.iter().map(|(p, l)| (*p, (far - l).abs())).collect();
                let sum: f64 = w.iter().map(|(_, w)| w).sum();
                let most = w.iter().map(|(_, w)| *w).fold(0.0, f64::max);
                (most >= 4.0).then(|| w.iter().map(|(p, w)| p * w).sum::<f64>() / sum)
            };
            let mut worst: (f64, String) = (0.0, String::new());
            let mut seen = 0;
            let mut check = |off: Option<f64>, want: f64, at: String| {
                if let Some(c) = off {
                    seen += 1;
                    let d = (c - want).abs();
                    if d > worst.0 {
                        worst = (d, at);
                    }
                }
            };
            if name != "colour" {
                // Vertical lines under the top and bottom rims, away from the corners.
                for line in (0..1280u32).step_by(40) {
                    if line < bx + 30 || line + 30 > br {
                        continue;
                    }
                    for y in (by + 1..by + 12).chain(bb - 12..bb - 1) {
                        let c = centre(
                            &mut (line - 18..line + 20)
                                .map(|x| (x as f64 + 0.5, lum(shot.rgb(x, y)))),
                        );
                        check(c, line as f64 + 1.0, format!("x {line} y {y}"));
                    }
                }
                // The horizontal line under the left and right rims.
                for x in (bx + 1..bx + 12).chain(br - 12..br - 1) {
                    let c =
                        centre(&mut (342..380u32).map(|y| (y as f64 + 0.5, lum(shot.rgb(x, y)))));
                    check(c, 360.0, format!("x {x} y 360"));
                }
                eprintln!(
                    "{name} {n}: {seen} rim samples, the lines moved by at most {:.1} px ({})",
                    worst.0, worst.1
                );
                // Light glass covers 70% of a line, so an icon edge nearby pulls the faint
                // line's centre a little more than on dark glass.
                assert!(seen > 20, "{name} {n}: the lines are not seen at the rim");
                assert!(
                    worst.0 <= 4.5,
                    "{name} {n}: the rim draws a line out by {:.1} px at {}",
                    worst.0,
                    worst.1
                );
            }

            // 4x crops of the rim: two corners, the top edge over a line, and the right edge
            // where the horizontal line goes under it.
            let full = image::open(&png).unwrap().to_rgba8();
            for (part, x, y, w, h) in [
                ("corner-tl", bx - 16, by - 16, 72, 56),
                ("top", bx + (br - bx) / 2 - 40, by - 14, 80, 40),
                ("right", br - 40, 340, 60, 40),
                ("corner-br", br - 56, bb - 40, 72, 56),
            ] {
                let crop = image::imageops::crop_imm(&full, x, y, w, h).to_image();
                image::imageops::resize(&crop, w * 4, h * 4, image::imageops::FilterType::Nearest)
                    .save(out.join(format!("rim-{name}-{n}-{part}.png")))
                    .unwrap();
            }
        }
    }
}
/// The Alt-Tab panel's material comes from `[theme] appearance`, not from the page under it, as
/// macOS's: dark glass in the dark appearance and light glass in the light one, over white,
/// light grey, dark grey, black and colourful pages. What is behind only nudges it: dark glass
/// is lighter over white than over black but stays dark, light glass is darker over black than
/// over white but stays light and never reaches white. The switcher was used just before over
/// windows of the other tone, then it opens over the page on an empty workspace on a 144 Hz
/// screen that draws only what changed, the pointer moving so frames keep coming; from 500 ms
/// (its fade-in over) to 2 s the panel stays within 3 of its colour at 2 s. Saves each shot
/// and a grid (rows: dark, light; columns: the pages) to target/karsilastirma/l6/alttab10/.
#[test]
#[cfg(feature = "glass")]
fn alt_tab_panel_material_follows_the_appearance_and_the_page_only_nudges_it() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/l6/alttab10");
    std::fs::create_dir_all(&out).unwrap();
    let n = 3u64;
    let band = agentwm_layout::switcher::Switcher::new(
        (0..n)
            .map(|i| agentwm_layout::switcher::Candidate {
                id: agentwm_layout::WindowId(i),
                stamp: Some(10 - i),
                app_id: Some(format!("app{i}")),
                on_workspace: true,
                on_output: true,
                width: 1.,
                height: 1.,
            })
            .collect(),
    )
    .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.))
    .band;
    let lum = |c: [u8; 3]| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
    type Page = fn(u32, u32) -> [u8; 3];
    let pages: [(&str, Page); 5] = [
        ("white", |_, _| [255, 255, 255]),
        ("lightgrey", |_, _| [200, 200, 204]),
        ("darkgrey", |_, _| [64, 64, 68]),
        ("black", |_, _| [0, 0, 0]),
        ("colour", |x, y| {
            const C: [[u8; 3]; 6] = [
                [230, 40, 40],
                [250, 200, 30],
                [40, 190, 80],
                [30, 170, 230],
                [60, 60, 220],
                [210, 50, 200],
            ];
            C[((x + y) / 48) as usize % 6]
        }),
    ];
    let (bx, by, br) = (band.x as u32, band.y as u32, band.right() as u32);
    let (cx, cy) = (band.x as u32 - 40, band.y as u32 - 40);
    let (cw, ch) = (band.w as u32 + 80, band.h as u32 + 80);
    let mut grid = image::RgbaImage::new((cw + 8) * pages.len() as u32, (ch + 8) * 2);
    let mut failures = Vec::new();
    let mut rest = std::collections::HashMap::new();
    let scenes: Vec<_> = ["dark", "light"]
        .into_iter()
        .flat_map(|appearance| pages.map(|(name, page)| (appearance, name, page)))
        .collect();
    let shots = side_by_side(4, &scenes, |(appearance, name, page)| {
        let tag = format!("alttab10-{appearance}-{name}");
        let file = wallpaper(&tag, page);
        let agentwm = Agentwm::start_with_env(
            &tag,
            &format!(
                "[theme]\nappearance = \"{appearance}\"\n[background]\nimage = \"{}\"\n\
                     fit = \"stretch\"\n[input.keyboard]\nlayout = \"us\"\n",
                file.display()
            ),
            &[
                ("AGENTWM_HEADLESS_HZ", "144"),
                ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ],
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        agentwm.wait_for(|s| s.rgb(20, 20) == page(20, 20), "the wallpaper");
        let tap = |code: u32| {
            agentwm.key(code, true);
            agentwm.key(code, false);
        };
        agentwm.action("focus-workspace 1");
        let other = if lum(page(20, 20)) > 128.0 {
            "202024"
        } else {
            "f4f4f6"
        };
        for i in 0..n {
            let app = format!("app{i}");
            agentwm.spawn_client(&app, other);
            agentwm.wait_for_window(&app);
        }
        std::thread::sleep(Duration::from_millis(500));
        agentwm.key(ALT, true);
        tap(TAB);
        std::thread::sleep(Duration::from_millis(800));
        tap(ESC);
        agentwm.key(ALT, false);
        std::thread::sleep(Duration::from_millis(500));
        agentwm.action("focus-workspace 2");
        agentwm.wait_for(
            |s| {
                (100..1200)
                    .step_by(37)
                    .all(|x| s.rgb(x, 100) == page(x, 100))
            },
            "the empty workspace",
        );
        std::thread::sleep(Duration::from_millis(500));
        agentwm.key(ALT, true);
        tap(TAB);
        let opened = std::time::Instant::now();
        let mut means = Vec::new();
        let mut tile = image::RgbaImage::new(0, 0);
        let mut max = 0.0f64;
        for ms in [300u64, 500, 1000, 2000] {
            let mut k = 0u32;
            while opened.elapsed() < Duration::from_millis(ms) {
                k += 1;
                agentwm.send(Request::PointerMotion {
                    x: 5.0 + (k % 40) as f64,
                    y: 700.0,
                });
                std::thread::sleep(Duration::from_millis(4));
            }
            let shot = agentwm.screenshot();
            let mut glass = Vec::new();
            for y in (by + 4)..(by + 14) {
                for x in (bx + 30)..(br - 30) {
                    glass.push(lum(shot.rgb(x, y)));
                }
            }
            let mean = glass.iter().sum::<f64>() / glass.len() as f64;
            max = glass.iter().cloned().fold(max, f64::max);
            means.push((ms, mean));
            if ms == 2000 {
                let path = out.join(format!("{appearance}-{name}.png"));
                std::fs::copy(agentwm.dir.join("shot.png"), &path).unwrap();
                let full = image::open(&path).unwrap().to_rgba8();
                tile = image::imageops::crop_imm(&full, cx, cy, cw, ch).to_image();
            }
        }
        tap(ESC);
        agentwm.key(ALT, false);
        drop(agentwm);
        let _ = std::fs::remove_file(&file);
        (means, max, tile)
    });
    for (i, ((appearance, name, _), (means, max, tile))) in scenes.iter().zip(shots).enumerate() {
        let (row, col) = (i / pages.len(), i % pages.len());
        image::imageops::replace(
            &mut grid,
            &tile,
            (col as u32 * (cw + 8)) as i64,
            (row as u32 * (ch + 8)) as i64,
        );
        let last = means.last().unwrap().1;
        eprintln!("{appearance} over {name}: panel lum {means:?}, max {max:.1}");
        for (ms, mean) in means.iter().filter(|m| m.0 >= 500) {
            if (mean - last).abs() > 3.0 {
                failures.push(format!(
                    "{appearance}/{name}: the panel is {mean:.1} at {ms} ms but {last:.1} at 2 s"
                ));
            }
        }
        if *appearance == "dark" && !(20.0..128.0).contains(&last) {
            failures.push(format!(
                "{appearance}/{name}: not dark grey glass ({last:.1})"
            ));
        }
        if *appearance == "light" && (last < 150.0 || max >= 249.0) {
            failures.push(format!(
                "{appearance}/{name}: not light glass short of white ({last:.1}, max {max:.1})"
            ));
        }
        rest.insert((*appearance, *name), last);
    }
    grid.save(out.join("grid.png")).unwrap();
    let at = |a: &str, p: &str| rest[&(a, p)];
    if at("dark", "white") <= at("dark", "black") + 10.0 {
        failures.push("dark glass is not lighter over white than over black".into());
    }
    if at("light", "black") >= at("light", "white") - 10.0 {
        failures.push("light glass is not darker over black than over white".into());
    }
    for (p, _) in pages {
        if at("dark", p) + 40.0 > at("light", p) {
            failures.push(format!("over {p} dark and light glass come too close"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn alt_tab_works_with_a_turkish_keyboard_that_switches_layouts_on_alt_shift() {
    const ALT: u32 = 56;
    const SHIFT: u32 = 42;
    const TAB: u32 = 15;
    const GRAVE: u32 = 41;
    let agentwm = Agentwm::start(
        "switcher-tr",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"tr,us\"\n\
         options = \"grp:alt_shift_toggle\"\n",
    );
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let focused = |agentwm: &Agentwm| {
        agentwm
            .windows()
            .into_iter()
            .find(|w| w.focused)
            .and_then(|w| w.app_id)
            .unwrap_or_default()
    };
    let wait_focus = |agentwm: &Agentwm, app: &str| {
        wait_for(PATIENCE, || (focused(agentwm) == app).then_some(()))
            .unwrap_or_else(|| panic!("{app} never got the focus; {} has it", focused(agentwm)));
    };
    for (app, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        agentwm.spawn_client(app, color);
        agentwm.wait_for_window(app);
        wait_focus(&agentwm, app);
    }
    // While the switcher shows, its icons lie in the middle.
    let dimmed = |agentwm: &Agentwm| icons_in_row(&agentwm.screenshot()) > 0;

    // Tab twice to the oldest, then Shift+Tab back one: Alt+Shift switching the layout must
    // not end the switcher, which stays until Alt is let go.
    agentwm.key(ALT, true);
    tap(TAB);
    tap(TAB);
    agentwm.key(SHIFT, true);
    tap(TAB);
    agentwm.key(SHIFT, false);
    std::thread::sleep(Duration::from_millis(300));
    assert!(dimmed(&agentwm), "the switcher closed while Alt was held");
    assert_eq!(focused(&agentwm), "blue");
    agentwm.key(ALT, false);
    wait_focus(&agentwm, "green");

    // The key above Tab (" on a Turkish keyboard) shows only the selected app's windows.
    agentwm.spawn_client("green", "00aa00");
    wait_for(PATIENCE, || (agentwm.windows().len() == 4).then_some(()))
        .expect("the second green window never came");
    std::thread::sleep(Duration::from_millis(200));
    agentwm.key(ALT, true);
    tap(GRAVE);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        icons_in_row(&agentwm.screenshot()),
        2,
        "both green windows and no other app"
    );
    agentwm.key(ALT, false);
    wait_for(PATIENCE, || (!dimmed(&agentwm)).then_some(())).expect("the switcher never closed");
}

#[test]
fn events_tell_what_changed_and_agents_hear_only_their_own_screen() {
    use serde_json::json;
    let agentwm = Agentwm::start("events", "[animations]\nenabled = false\n");
    let (tx, heard) = std::sync::mpsc::channel();
    let socket = agentwm.socket.clone();
    std::thread::spawn(move || {
        for line in agentwm_ipc::subscribe(&socket).expect("subscribe") {
            let Ok(line) = line else { break };
            if tx.send(line.event).is_err() {
                break;
            }
        }
    });
    let next = |want: &dyn Fn(&agentwm_ipc::Event) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match heard.recv_timeout(left) {
                Ok(e) if want(&e) => return e,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        panic!("the event never came");
    };
    std::thread::sleep(Duration::from_millis(300));

    // The user hears windows open and close and workspaces change.
    agentwm.spawn_client("user", "ff0000");
    let opened = next(
        &|e| matches!(e, agentwm_ipc::Event::WindowOpened { window } if window.app_id.as_deref() == Some("user")),
    );
    let agentwm_ipc::Event::WindowOpened { window } = opened else {
        unreachable!()
    };
    next(
        &|e| matches!(e, agentwm_ipc::Event::FocusChanged { window: Some(id), .. } if *id == window.id),
    );
    agentwm.action("focus-workspace 2");
    next(&|e| matches!(e, agentwm_ipc::Event::WorkspaceShown { number: 2, .. }));
    agentwm.action("focus-workspace 1");
    next(&|e| matches!(e, agentwm_ipc::Event::WorkspaceShown { number: 1, .. }));

    // The agent hears its own window open, and nothing of the user's.
    let mut mcp = McpClient::start(&agentwm, "claude");
    assert!(mcp.ok("events", json!({})).starts_with("[]"));
    let out = agentwm.dir.join("agent-events.txt");
    mcp.ok(
        "launch",
        json!({ "command": ["sh", "-c", format!("AGENTWM_SOCKET={} timeout 3 {AGENTWM} msg events > {}", agentwm.socket.display(), out.display())] }),
    );
    std::thread::sleep(Duration::from_millis(500));
    mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00"] }),
    );
    agentwm.spawn_client("user2", "0000ff");
    let said = mcp.ok(
        "events",
        json!({ "wait_ms": 5000, "kinds": ["window-opened"] }),
    );
    let events: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(events[0]["event"], "window-opened", "{said}");
    assert_eq!(events[0]["window"]["app_id"], "target", "{said}");
    assert_eq!(
        events[0]["window"]["x"], 8,
        "in the agent's own coordinates: {said}"
    );
    std::thread::sleep(Duration::from_millis(500));
    let later = mcp.ok("events", json!({ "wait_ms": 500 }));
    assert!(!later.contains("user2"), "{later}");
    next(
        &|e| matches!(e, agentwm_ipc::Event::WindowOpened { window } if window.app_id.as_deref() == Some("user2")),
    );
    let agent_heard = wait_for(PATIENCE, || {
        let text = std::fs::read_to_string(&out).ok()?;
        text.contains("target").then_some(text)
    })
    .expect("the agent's own program heard nothing");
    assert!(
        !agent_heard.contains("user2") && !agent_heard.contains("\"user\""),
        "an agent's program heard the user's windows: {agent_heard}"
    );
}

/// A session bus of the test's own, with a notification server that records what it gets.
struct TestBus {
    daemon: Child,
    socket: std::path::PathBuf,
    address: String,
    got: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    _server: zbus::blocking::Connection,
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
    fn start() -> TestBus {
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

#[test]
fn agents_send_notifications_and_read_the_users_with_permission() {
    use serde_json::json;
    let bus = TestBus::start();
    let agentwm = Agentwm::start_full(
        "notifications",
        "[animations]\nenabled = false\n",
        &[("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str())],
        "1280x720",
    );
    let (tx, heard) = std::sync::mpsc::channel();
    let socket = agentwm.socket.clone();
    std::thread::spawn(move || {
        for line in agentwm_ipc::subscribe(&socket).expect("subscribe") {
            let Ok(line) = line else { break };
            if tx.send(line.event).is_err() {
                break;
            }
        }
    });
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.ok("events", json!({}));
    std::thread::sleep(Duration::from_millis(500));

    // A program's notification reaches the user's events and is kept, not the agent's events.
    let sent = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.Notifications",
            "--object-path",
            "/org/freedesktop/Notifications",
            "--method",
            "org.freedesktop.Notifications.Notify",
            "--",
            "mail",
            "0",
            "",
            "Yeni posta",
            "Ayşe: toplantı 3'te",
            "[]",
            "{}",
            "-1",
        ])
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .output()
        .unwrap();
    assert!(
        sent.status.success(),
        "{}",
        String::from_utf8_lossy(&sent.stderr)
    );
    let event = heard
        .recv_timeout(Duration::from_secs(5))
        .expect("the user heard no notification");
    assert!(
        matches!(&event, agentwm_ipc::Event::Notification { notification } if notification.summary == "Yeni posta"),
        "{event:?}"
    );
    let agent_heard = mcp.ok("events", json!({ "wait_ms": 500 }));
    assert!(!agent_heard.contains("posta"), "{agent_heard}");

    // Reading them needs the user's yes; here an "always" answer in the file.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/permissions.toml"),
        "[[allow]]\nagent = \"claude\"\naccess = \"see\"\ntarget = \"notifications\"\n",
    )
    .unwrap();
    let read: serde_json::Value = serde_json::from_str(&mcp.ok(
        "user_notifications",
        json!({ "reason": "to see if the mail came" }),
    ))
    .unwrap();
    assert_eq!(read[0]["app"], "mail", "{read}");
    assert_eq!(read[0]["body"], "Ayşe: toplantı 3'te", "{read}");

    // The agent's own notification goes to the user's notification server under its name.
    mcp.ok(
        "send_notification",
        json!({ "summary": "Görev bitti", "body": "Rapor kaydedildi" }),
    );
    let got = wait_for(PATIENCE, || {
        let got = bus.got.lock().unwrap().clone();
        got.iter()
            .any(|(app, _, _)| app == "agentwm: claude")
            .then_some(got)
    })
    .expect("the agent's notification never came");
    assert!(got.contains(&(
        "agentwm: claude".into(),
        "Görev bitti".into(),
        "Rapor kaydedildi".into()
    )));
}

#[test]
fn the_agent_answers_a_file_window_with_a_path() {
    use serde_json::json;
    let demo = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("gtk4-print-editor"))
        .find(|p| p.is_file())
        .expect("gtk4-print-editor is in the dev shell; run the tests in `nix develop`");
    let agentwm = Agentwm::start(
        "choose-file",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let home = agentwm.dir.join("home");
    std::fs::create_dir_all(home.join("belgeler")).unwrap();
    let file = home.join("belgeler/not.txt");
    std::fs::write(&file, "agentwm dosya penceresi denemesi\n").unwrap();
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.ok(
        "launch",
        json!({ "command": [
            "env",
            format!("HOME={}", home.display()),
            format!("XDG_CONFIG_HOME={}", home.join(".config").display()),
            "GSETTINGS_BACKEND=memory",
            "GSK_RENDERER=cairo",
            format!("GSETTINGS_SCHEMA_DIR={}/glib-2.0/schemas", std::env::var("AGENTWM_GTK4_SCHEMAS").expect("run the tests in nix develop")),
            demo,
        ] }),
    );
    let window: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "app_id": "org.gtk.PrintEditor4", "timeout_ms": 20000 }),
    ))
    .unwrap();
    let id = window["id"].as_u64().unwrap();
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));
    mcp.ok("events", json!({}));
    // File, then Open: the print editor has no key for it.
    let file_menu = mcp.ok(
        "find_element",
        json!({ "window": id, "role": "menu item", "name": "file" }),
    );
    mcp.ok(
        "element_action",
        json!({ "element": element(file_menu.lines().next().unwrap()).0 }),
    );
    let open = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "role": "menu item", "name": "open" }),
    );
    mcp.ok(
        "element_action",
        json!({ "element": element(open.lines().next().unwrap()).0 }),
    );
    std::thread::sleep(Duration::from_secs(2));
    let opened = mcp.ok(
        "events",
        json!({ "wait_ms": 10000, "kinds": ["window-opened"] }),
    );
    assert!(opened.contains("window-opened"), "no file window: {opened}");
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 300 }));
    let chosen = mcp.ok("choose_file", json!({ "path": file.display().to_string() }));
    assert!(chosen.contains("closed"), "{chosen}");
    let shown = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "text": "dosya penceresi denemesi", "timeout_ms": 10000 }),
    );
    assert!(
        shown.contains("agentwm dosya penceresi denemesi"),
        "{shown}"
    );
    mcp.fails("choose_file", json!({ "path": "belgeler/not.txt" }));
}

#[test]
fn agents_have_a_clipboard_of_their_own_and_reach_the_users_with_permission() {
    use serde_json::json;
    let editor = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("gtk4-print-editor"))
        .find(|p| p.is_file())
        .expect("gtk4-print-editor is in the dev shell; run the tests in `nix develop`");
    let agentwm = Agentwm::start(
        "clipboard",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let home = agentwm.dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.fails("clipboard", json!({}));
    mcp.ok(
        "launch",
        json!({ "command": [
            "env",
            format!("HOME={}", home.display()),
            "GSETTINGS_BACKEND=memory",
            "GSK_RENDERER=cairo",
            format!(
                "GSETTINGS_SCHEMA_DIR={}/glib-2.0/schemas",
                std::env::var("AGENTWM_GTK4_SCHEMAS").expect("run the tests in nix develop")
            ),
            editor,
        ] }),
    );
    let window: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "app_id": "org.gtk.PrintEditor4", "timeout_ms": 20000 }),
    ))
    .unwrap();
    let id = window["id"].as_u64().unwrap();
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));
    mcp.ok("click", json!({ "window": id, "x": 400, "y": 300 }));

    // What the agent copies, a program on its screen pastes.
    mcp.ok("clipboard", json!({ "text": "ajanın panosu: çğış" }));
    assert_eq!(mcp.ok("clipboard", json!({})), "ajanın panosu: çğış");
    mcp.ok("key", json!({ "keys": "ctrl+v" }));
    let pasted = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "text": "ajanın panosu", "timeout_ms": 10000 }),
    );
    assert!(pasted.contains("çğış"), "{pasted}");

    // What a program on its screen copies, the agent reads.
    // Select everything with the cursor keys: the print editor gives ctrl+a no meaning.
    mcp.ok("key", json!({ "keys": "ctrl+End ctrl+shift+Home Delete" }));
    mcp.ok("type_text", json!({ "text": "copied by the editor" }));
    mcp.ok("key", json!({ "keys": "ctrl+End ctrl+shift+Home ctrl+c" }));
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));
    assert_eq!(mcp.ok("clipboard", json!({})), "copied by the editor");

    // The user's clipboard is another one, reached only with their yes.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/permissions.toml"),
        "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"clipboard\"\n",
    )
    .unwrap();
    let (users, _) = mcp.call("user_clipboard", json!({ "reason": "to check" }));
    assert!(!users.contains("copied by the editor"), "{users}");
    mcp.ok(
        "user_clipboard",
        json!({ "text": "for the user", "reason": "the link they asked for" }),
    );
    assert_eq!(
        mcp.ok("user_clipboard", json!({ "reason": "to check" })),
        "for the user"
    );
    assert_eq!(mcp.ok("clipboard", json!({})), "copied by the editor");
}

#[test]
fn launch_tells_the_agent_when_a_program_exits_at_once() {
    use serde_json::json;
    let agentwm = Agentwm::start("early-exit", "[animations]\nenabled = false\n");
    let mut mcp = McpClient::start(&agentwm, "claude");
    let gone = mcp.ok("launch", json!({ "command": ["true"] }));
    assert!(gone.contains("exited within a second"), "{gone}");
    let stays = mcp.ok("launch", json!({ "command": ["sleep", "5"] }));
    assert!(stays.starts_with("started, pid"), "{stays}");
}

#[test]
fn without_a_bus_of_their_own_agents_programs_never_reach_the_users() {
    let bus = TestBus::start();
    // A PATH without dbus-daemon: the agent's own bus cannot start.
    let bin = std::env::temp_dir().join(format!("agentwm-no-daemon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in ["sh", "touch", "dbus-send"] {
        let found = std::env::split_paths(&path)
            .map(|d| d.join(tool))
            .find(|p| p.is_file())
            .unwrap_or_else(|| panic!("{tool} is in the dev shell"));
        std::os::unix::fs::symlink(found, bin.join(tool)).unwrap();
    }
    let agentwm = Agentwm::start_with_env(
        "no-bus",
        "[animations]\nenabled = false\n",
        &[
            ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    let reached = agentwm.dir.join("reached");
    let done = agentwm.dir.join("done");
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            format!(
                "dbus-send --session --print-reply --reply-timeout=2000 \
                 --dest=org.freedesktop.Notifications /org/freedesktop/Notifications \
                 org.freedesktop.DBus.Peer.Ping && touch {}; touch {}",
                reached.display(),
                done.display()
            ),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    wait_for(PATIENCE, || done.exists().then_some(())).expect("the agent's program finished");
    assert!(
        !reached.exists(),
        "the agent's program reached the user's D-Bus session"
    );
    let _ = std::fs::remove_dir_all(&bin);
}

/// A wallpaper whose red counts x and green counts y (both wrapping at 256), so a pixel's
/// colour says where on the screen it came from.
fn coordinate_wallpaper(name: &str) -> std::path::PathBuf {
    wallpaper(name, |x, y| [(x % 256) as u8, (y % 256) as u8, 128])
}

fn wallpaper(name: &str, colour: impl Fn(u32, u32) -> [u8; 3]) -> std::path::PathBuf {
    let (w, h) = (1280u32, 720u32);
    let path = std::env::temp_dir().join(format!("agentwm-{name}-{}.png", std::process::id()));
    let file = std::fs::File::create(&path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut data = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            data.extend_from_slice(&colour(x, y));
        }
    }
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&data)
        .unwrap();
    path
}

#[test]
fn a_folder_of_wallpapers_is_shown_one_after_another_fading_between_them() {
    let folder = std::env::temp_dir().join(format!("agentwm-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, colour) in [("a", [200, 30, 30]), ("b", [30, 30, 200])] {
        let made = wallpaper(&format!("slide-{name}"), move |_, _| colour);
        std::fs::rename(made, folder.join(format!("{name}.png"))).unwrap();
    }
    std::fs::write(folder.join("notes.txt"), "not a picture").unwrap();
    let agentwm = Agentwm::start(
        "slides",
        &format!(
            "[background]\nimage = \"{}\"\ninterval = 5\n[animations]\nenabled = false\n",
            folder.display()
        ),
    );
    let colour = |agentwm: &Agentwm| agentwm.screenshot().rgb(5, 5);
    let (red, blue) = ([200, 30, 30], [30, 30, 200]);
    agentwm.wait_for(|s| [red, blue].contains(&s.rgb(5, 5)), "the first picture");
    let first = colour(&agentwm);
    let other = if first == red { blue } else { red };
    // Halfway through the fade both show.
    wait_for(PATIENCE, || {
        let c = colour(&agentwm);
        (c[0] > 60 && c[2] > 60).then_some(c)
    })
    .expect("no fade with both pictures showing");
    agentwm.wait_for(|s| s.rgb(5, 5) == other, "the second picture");
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn glass_turned_off_takes_islands_away_and_refuses_new_ones() {
    let agentwm = Agentwm::start("glass-off", "[animations]\nenabled = false\n");
    let island = || {
        agentwm.send(Request::DebugGlass {
            slow: None,
            output: None,
            groups: serde_json::from_value(serde_json::json!(
                [{ "shapes": [[200, 200, 300, 120, 60]] }]
            ))
            .unwrap(),
        })
    };
    let bare = agentwm.screenshot();
    assert_eq!(island(), Reply::Ok);
    agentwm.wait_for(|s| s.rgb(350, 260) != bare.rgb(350, 260), "the island");

    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        "[animations]\nenabled = false\n[glass]\nenabled = false\n",
    )
    .unwrap();
    agentwm.action("reload-config");
    agentwm.wait_for(
        |s| s.rgb(350, 260) == bare.rgb(350, 260),
        "the island to go",
    );
    assert_eq!(
        island(),
        Reply::Error {
            message: "glass is off".into()
        }
    );
}

#[test]
fn glass_on_a_screen_turned_on_its_side_shows_what_is_behind_it_upright() {
    // Dark along the top of the turned screen, light along the bottom, and coloured
    // squares in between so a turned copy would show the wrong colours.
    let wall = wallpaper("glass-turned", |x, y| match (y < 360, x < 640) {
        _ if y < 180 => [24, 24, 28],
        _ if y >= 540 => [235, 235, 238],
        (true, true) => [200, 40, 40],
        (true, false) => [40, 200, 40],
        (false, true) => [40, 40, 200],
        (false, false) => [200, 200, 40],
    });
    let agentwm = Agentwm::start(
        "glass-turned",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n[outputs.\"HEADLESS-1\"]\ntransform = \"90\"\n",
            wall.display()
        ),
    );
    agentwm.wait_for(
        |s| s.width == 720 && s.rgb(5, 5) == [24, 24, 28],
        "the turned wallpaper",
    );
    let before = agentwm.screenshot();
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            std::path::Path::new(&dir).join("turned-before.png"),
        )
        .unwrap();
    }
    assert_eq!(
        (before.width, before.rgb(5, 5)),
        (720, [24, 24, 28]),
        "the turned wallpaper"
    );
    // Over the dark top, the red, green, blue and yellow squares, and the light bottom.
    let spots = [
        (360, 160),
        (180, 450),
        (540, 450),
        (180, 830),
        (540, 830),
        (360, 1120),
    ];
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": spots.iter().map(|(x, y)| [x - 70, y - 50, 140, 100, 50]).collect::<Vec<_>>()[..4].to_vec(), "blend": 0, "tint": 0 },
         { "shapes": spots.iter().map(|(x, y)| [x - 70, y - 50, 140, 100, 50]).collect::<Vec<_>>()[4..].to_vec(), "blend": 0, "tint": 0 }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    for _ in 0..3 {
        agentwm.screenshot();
        std::thread::sleep(Duration::from_millis(400));
    }
    let shot = agentwm.screenshot();
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            std::path::Path::new(&dir).join("glass-turned.png"),
        )
        .unwrap();
    }
    for (x, y) in spots {
        let (was, now) = (before.rgb(x, y), shot.rgb(x, y));
        let off = was
            .iter()
            .zip(now)
            .map(|(a, b)| (*a as i32 - b as i32).abs())
            .max()
            .unwrap();
        assert!(off < 40, "glass at ({x}, {y}) shows {now:?} over {was:?}");
    }
    // Glass across where squares meet shows each on its own side.
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[290, 400, 140, 100, 50], [130, 570, 100, 140, 50]], "blend": 0, "tint": 0 }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    std::thread::sleep(Duration::from_millis(1200));
    let shot = agentwm.screenshot();
    for (x, y) in [(330, 450), (390, 450), (180, 610), (180, 670)] {
        let (was, now) = (before.rgb(x, y), shot.rgb(x, y));
        let off = was
            .iter()
            .zip(now)
            .map(|(a, b)| (*a as i32 - b as i32).abs())
            .max()
            .unwrap();
        assert!(off < 60, "glass at ({x}, {y}) shows {now:?} over {was:?}");
    }
    assert_eq!(
        before.rgb(0, 0),
        [24, 24, 28],
        "the turned screenshot reaches its corner"
    );
}

#[test]
fn glass_bends_its_rim_by_the_same_logical_amount_at_scale_one_and_two() {
    // A thin dark line on a light wallpaper, and glass whose left rim lies `k` logical px left
    // of it: how deep inside the glass the line shows (logical px from the rim). The rim bends
    // what lies further in towards its edge, so the line shows nearer the rim than it is; it
    // must do so by the same logical amount at scale 1 and 2.
    let seen = |scale: u32| {
        let wall = wallpaper(&format!("glass-scale-{scale}"), |x, _| {
            if (300..302).contains(&x) {
                [20, 20, 24]
            } else {
                [235, 235, 240]
            }
        });
        let agentwm = Agentwm::start_full(
            &format!("glass-scale-{scale}"),
            &format!(
                "[theme]\nappearance = \"light\"\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n\
                 [outputs.\"HEADLESS-1\"]\nscale = {scale}\n",
                wall.display()
            ),
            &[],
            &format!("{}x{}", 1280 * scale, 720 * scale),
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
        let row = 160 * scale;
        let darkest = |img: &Image, from: u32, to: u32| {
            (from..to)
                .min_by_key(|x| img.rgb(*x, row).iter().map(|c| *c as u32).sum::<u32>())
                .unwrap()
        };
        agentwm.wait_for(
            |s| s.rgb(5, row)[0] > 200 && s.rgb(darkest(s, 0, 1280 * scale), row)[0] < 100,
            "the wallpaper",
        );
        let base = agentwm.screenshot();
        let line = darkest(&base, 0, 1280 * scale) as f32 / scale as f32;
        let mut depths = Vec::new();
        for k in [3.0f32, 6.0, 10.0, 16.0, 24.0] {
            let left = (line - k).round();
            let groups = serde_json::from_value(serde_json::json!([{
                "shapes": [[left, 100, 300, 120, 40]],
                "thickness": 20, "bezel": 10, "frost": 0, "highlight": 0, "tint": 0
            }]))
            .unwrap();
            agentwm.send(Request::DebugGlass {
                slow: None,
                output: None,
                groups,
            });
            std::thread::sleep(Duration::from_millis(700));
            let shot = agentwm.screenshot();
            let at = darkest(
                &shot,
                (left * scale as f32) as u32,
                ((left + 60.0) * scale as f32) as u32,
            );
            // Where the bend squeezes it thinner than a pixel it fades out; then it is not read.
            let dark = shot.rgb(at, row).iter().map(|c| *c as u32).sum::<u32>();
            depths.push((dark < 620).then(|| (at as f32 + 0.5) / scale as f32 - left));
        }
        let _ = std::fs::remove_file(&wall);
        depths
    };
    let one = seen(1);
    let two = seen(2);
    let both: Vec<(f32, f32)> = one
        .iter()
        .zip(&two)
        .filter_map(|(a, b)| Some(((*a)?, (*b)?)))
        .collect();
    assert!(
        both.len() >= 2,
        "the line shows too rarely: {one:?} {two:?}"
    );
    for (a, b) in both {
        assert!(
            (a - b).abs() <= 1.5,
            "the rim bends differently at scale 2: {one:?} against {two:?}"
        );
    }
}

#[test]
fn the_rim_light_of_glass_starts_on_its_outline_with_no_darker_band_outside_it() {
    let wall = wallpaper("glass-rim", |_, _| [30, 32, 40]);
    let agentwm = Agentwm::start(
        "glass-rim",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [30, 32, 40], "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[490, 290, 300, 140, 70]], "blend": 0, "lens": true }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    std::thread::sleep(Duration::from_millis(800));
    let shot = agentwm.screenshot();
    // Inwards from the top edge, down the middle: the brightest pixel is the first or second
    // inside the outline, and none between it and the outline is darker than the glass further in.
    let light = |y: u32| shot.rgb(640, y).iter().map(|c| *c as u32).sum::<u32>();
    let column: Vec<u32> = (288..306).map(light).collect();
    let brightest = (0..column.len()).max_by_key(|i| column[*i]).unwrap();
    assert!(
        (2..=4).contains(&brightest),
        "the rim's brightest pixel lies {} px below the outline: {column:?}",
        brightest as i32 - 2
    );
    assert!(
        column[2..=brightest].iter().all(|v| *v >= column[12]),
        "a band darker than the glass between the rim light and the outline: {column:?}"
    );
}

#[test]
fn the_rim_light_of_glass_leans_toward_the_pointer() {
    let wall = wallpaper("glass-lamp", |_, _| [30, 32, 40]);
    let agentwm = Agentwm::start(
        "glass-lamp",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [30, 32, 40], "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[490, 290, 300, 140, 70]], "blend": 0, "lens": true }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    // How bright the glass is along its lower left and its upper right.
    let sides = |agentwm: &Agentwm| {
        std::thread::sleep(Duration::from_millis(800));
        let shot = agentwm.screenshot();
        if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
            let n = std::fs::read_dir(&dir).map_or(0, |d| d.count());
            std::fs::copy(
                agentwm.dir.join("shot.png"),
                std::path::Path::new(&dir).join(format!("lamp-{n}.png")),
            )
            .unwrap();
        }
        let sum = |x0: u32, y0: u32| -> u32 {
            let mut s = 0;
            for y in y0..y0 + 40 {
                for x in x0..x0 + 60 {
                    s += shot.rgb(x, y).iter().map(|c| *c as u32).sum::<u32>();
                }
            }
            s
        };
        (sum(500, 385), sum(720, 295))
    };
    let (low_left, up_right) = sides(&agentwm);
    agentwm.send(Request::PointerMotion { x: 380.0, y: 560.0 });
    let (low_left_lit, up_right_lit) = sides(&agentwm);
    assert!(
        low_left_lit as f64 / low_left as f64 > up_right_lit as f64 / up_right as f64 + 0.02,
        "the rim light leaned toward the pointer: lower left {low_left} -> {low_left_lit}, upper right {up_right} -> {up_right_lit}"
    );
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let (back_low, back_up) = sides(&agentwm);
    let near = |a: u32, b: u32| a.abs_diff(b) * 500 < b;
    assert!(
        near(back_low, low_left) && near(back_up, up_right),
        "and back once it went away: {back_low} {back_up}"
    );
}

#[test]
fn each_shape_of_an_island_takes_the_theme_tone_only_nudged_by_what_is_behind() {
    // Dark on the left half of the screen, light on the right.
    let wall = wallpaper("glass-halves", |x, _| {
        if x < 640 {
            [24, 24, 28]
        } else {
            [235, 235, 238]
        }
    });
    let agentwm = Agentwm::start(
        "glass-halves",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [24, 24, 28], "the wallpaper");
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[380, 300, 160, 120, 60], [740, 300, 160, 120, 60]], "blend": 40 }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    for _ in 0..3 {
        agentwm.screenshot();
        std::thread::sleep(Duration::from_millis(400));
    }
    let shot = agentwm.screenshot();
    let (left, right) = (shot.rgb(460, 360), shot.rgb(820, 360));
    // Dark appearance: both stay dark glass; the one over light is only a little lighter.
    assert!(left[0] < 60, "the shape over dark is {left:?}");
    assert!(
        right[0] < 150,
        "the shape over light turned light: {right:?}"
    );
    assert!(
        right[0] > left[0],
        "what is behind nudges it: {left:?} {right:?}"
    );
}

#[test]
fn moving_glass_over_lines_of_text_keeps_its_tint_instead_of_flickering() {
    // Bright lines on dark, as a terminal, at the brightness where the tint turns light.
    let wall = wallpaper("glass-lines", |_, y| {
        if y % 14 < 6 {
            [74, 222, 128]
        } else {
            [28, 28, 30]
        }
    });
    let agentwm = Agentwm::start(
        "glass-lines",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 1) == [74, 222, 128], "the wallpaper");
    let mean = |y: u32, tint: f64| {
        let groups = serde_json::from_value(serde_json::json!(
            [{ "shapes": [[300, y, 276, 140, 70]], "blend": 90, "tint": tint }]
        ))
        .unwrap();
        agentwm.send(Request::DebugGlass {
            slow: None,
            output: None,
            groups,
        });
        // The tint eases toward what is behind; let it settle.
        for _ in 0..3 {
            agentwm.screenshot();
            std::thread::sleep(Duration::from_millis(400));
        }
        let shot = agentwm.screenshot();
        let mut sum = 0u64;
        for py in y + 28..y + 112 {
            for px in 338..538 {
                sum += shot.rgb(px, py).iter().map(|c| u64::from(*c)).sum::<u64>();
            }
        }
        sum as f64 / (84.0 * 200.0 * 3.0)
    };
    // One line apart, what is under the glass is the same on the whole: so must its tint be.
    let tints: Vec<f64> = (150..164)
        .step_by(2)
        .map(|y| mean(y, 0.45) - mean(y, 0.0))
        .collect();
    let spread = tints.iter().cloned().fold(f64::MIN, f64::max)
        - tints.iter().cloned().fold(f64::MAX, f64::min);
    assert!(
        spread < 15.0,
        "the tint swings by {spread} as the glass moves: {tints:?}"
    );
}

#[test]
fn glass_shows_what_is_under_it_bent_at_its_rim_and_keeps_shapes_at_rest_as_they_are() {
    let wall = coordinate_wallpaper("glass-wall");
    let agentwm = Agentwm::start(
        "glass",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    let glass = |groups: serde_json::Value| {
        let groups = serde_json::from_value(groups).unwrap();
        assert_eq!(
            agentwm.send(Request::DebugGlass {
                slow: None,
                output: None,
                groups
            }),
            Reply::Ok
        );
    };
    agentwm.wait_for(|s| s.rgb(300, 250) == [44, 250, 128], "the wallpaper");
    let base = agentwm.screenshot();

    // Identity glass changes nothing: the copy of the screen under it lines up exactly.
    glass(serde_json::json!([{ "shapes": [[260, 200, 400, 120, 40]], "identity": true }]));
    let clear = agentwm.screenshot();
    for (x, y) in [(300, 250), (270, 260), (650, 210), (460, 315), (400, 205)] {
        assert_eq!(
            clear.rgb(x, y),
            base.rgb(x, y),
            "identity glass changed ({x}, {y})"
        );
    }

    // Real glass, clear: in the middle what is under it, a little brighter and more vivid as
    // rust-glass's clear glass is, and at its rim what lies further in.
    glass(serde_json::json!([{
        "shapes": [[260, 200, 400, 120, 40]],
        "thickness": 20, "bezel": 10, "frost": 0, "highlight": 0, "tint": 0
    }]));
    let shot = agentwm.screenshot();
    let middle = shot.rgb(460, 260);
    let under = base.rgb(460, 260);
    assert!(
        middle.iter().zip(under).all(|(a, b)| a.abs_diff(b) <= 40),
        "untinted glass changed its middle: {middle:?} over {under:?}"
    );
    // Two pixels inside the left edge, the red (x) comes from well over ten pixels further
    // right.
    let rim = shot.rgb(262, 260);
    let seen_x = rim[0] as f32;
    let at_x = base.rgb(262, 260)[0] as f32;
    assert!(
        seen_x > at_x + 12.0,
        "the rim shows x {seen_x}, not further in than {at_x}"
    );
    // Away from the glass and its shadow below nothing changed.
    assert_eq!(shot.rgb(230, 260), base.rgb(230, 260));
    assert_eq!(shot.rgb(460, 180), base.rgb(460, 180));

    // At rest, close pills keep their own outlines: no neck, nothing swollen.
    let pills = |gap: f64| {
        serde_json::json!([{
            "shapes": [[300, 400, 200, 60, 30], [500.0 + gap, 400, 200, 60, 30]],
            "blend": 60, "thickness": 0, "frost": 0, "highlight": 0, "tint": 0.3
        }])
    };
    glass(pills(14.0));
    let rest = agentwm.screenshot();
    assert_eq!(
        rest.rgb(507, 430),
        base.rgb(507, 430),
        "a neck between pills at rest"
    );
    assert_eq!(
        rest.rgb(400, 398),
        base.rgb(400, 398),
        "a pill at rest is swollen"
    );
    assert_ne!(rest.rgb(400, 402), base.rgb(400, 402), "no pill at all");

    glass(serde_json::json!([]));
    assert_eq!(agentwm.screenshot().rgb(460, 260), base.rgb(460, 260));
    let _ = std::fs::remove_file(&wall);
}

#[test]
fn moving_islands_reach_for_each_other_and_let_go_once_they_settle() {
    let wall = coordinate_wallpaper("glass-move");
    let agentwm = Agentwm::start(
        "glass-move",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nslowdown = 15.0\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(300, 250) == [44, 250, 128], "the wallpaper");
    let base = agentwm.screenshot();
    let glass = |second_x: f64| {
        let groups = serde_json::from_value(serde_json::json!([{
            "shapes": [[300, 400, 200, 60, 30], [second_x, 400, 200, 60, 30]],
            "blend": 60, "thickness": 0, "frost": 0, "highlight": 0, "tint": 0.3
        }]))
        .unwrap();
        agentwm.send(Request::DebugGlass {
            slow: None,
            output: None,
            groups,
        });
    };
    // The second pill starts hidden in the first and moves out to 14 pixels past it.
    glass(300.0);
    std::thread::sleep(Duration::from_millis(300));
    glass(514.0);
    let between = (507, 430);
    agentwm.wait_for(
        |s| s.rgb(between.0, between.1) != base.rgb(between.0, between.1),
        "a neck while the pill moves out",
    );
    agentwm.wait_for(
        |s| s.rgb(between.0, between.1) == base.rgb(between.0, between.1),
        "the neck letting go once the pill settles",
    );
    let _ = std::fs::remove_file(&wall);
}

/// Not a check: draws glass islands over a wallpaper and saves the frames of a popup leaving
/// its island and coming back, for showing the glass. Run with `--ignored` and
/// AGENTWM_DEMO_WALLPAPER and AGENTWM_DEMO_DIR set.
#[test]
#[ignore]
fn glass_demo() {
    let wall = std::env::var("AGENTWM_DEMO_WALLPAPER").expect("AGENTWM_DEMO_WALLPAPER");
    let out =
        std::path::PathBuf::from(std::env::var("AGENTWM_DEMO_DIR").expect("AGENTWM_DEMO_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let agentwm = Agentwm::start_full(
        "glass-demo",
        &format!(
            "[background]\nimage = \"{wall}\"\nfit = \"fill\"\n\
             [animations]\nslowdown = 12.0\n"
        ),
        &[],
        "1280x720",
    );
    agentwm.wait_for(|s| s.rgb(5, 5) != s.rgb(1270, 700), "the wallpaper");
    let set = |popup: [f64; 5]| {
        let groups = serde_json::from_value(serde_json::json!([
            { "shapes": [[12, 10, 240, 36, 18]] },
            { "shapes": [[540, 10, 200, 36, 18], popup], "blend": 60 },
            { "shapes": [[1000, 10, 268, 36, 18]] },
        ]))
        .unwrap();
        agentwm.send(Request::DebugGlass {
            slow: None,
            output: None,
            groups,
        });
    };
    let shoot = |path: std::path::PathBuf| {
        agentwm.send(Request::Screenshot { path, output: None });
    };
    let inside = [580.0, 12.0, 120.0, 32.0, 16.0];
    let open = [490.0, 80.0, 300.0, 150.0, 30.0];
    set(inside);
    std::thread::sleep(Duration::from_millis(500));
    shoot(out.join("closed.png"));
    let mut n = 0;
    for target in [open, inside] {
        set(target);
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(7000) {
            shoot(out.join(format!("frame{n:04}.png")));
            n += 1;
        }
    }
    set(open);
    std::thread::sleep(Duration::from_millis(9000));
    shoot(out.join("open.png"));
}

/// Not a check: draws glass from AGENTWM_SHOT_GLASS (debug-glass JSON) over the picture
/// AGENTWM_SHOT_WALL on a screen of AGENTWM_SHOT_SIZE and saves it to AGENTWM_SHOT_OUT, for
/// setting the glass side by side with a reference picture.
#[test]
#[ignore]
fn glass_shot() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
    let size = std::env::var("AGENTWM_SHOT_SIZE").unwrap_or_else(|_| "960x540".into());
    let agentwm = Agentwm::start_full(
        "glass-shot",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n{}",
            var("AGENTWM_SHOT_WALL"),
            // AGENTWM_SHOT_SCALE gives the screen that scale.
            std::env::var("AGENTWM_SHOT_SCALE").map_or(String::new(), |s| format!(
                "[outputs.\"HEADLESS-1\"]\nscale = {s}\n"
            ))
        ),
        &[],
        &size,
    );
    // The wallpaper loads on a thread of its own.
    std::thread::sleep(Duration::from_millis(4000));
    agentwm.send(Request::PointerMotion { x: 0.0, y: 0.0 });
    // AGENTWM_SHOT_SHELL runs the shell instead of glass islands, with these arguments
    // (none for "1").
    if let Ok(args) = std::env::var("AGENTWM_SHOT_SHELL") {
        let args = if args == "1" { String::new() } else { args };
        agentwm.action(&format!("spawn {SHELL} {args}"));
    } else {
        // AGENTWM_SHOT_CONTROLS="light" or "dark" shows the controls instead of glass islands.
        match std::env::var("AGENTWM_SHOT_CONTROLS") {
            Ok(theme) => agentwm.send(Request::DebugControls {
                output: None,
                dark: theme == "dark",
                off: false,
            }),
            Err(_) => agentwm.send(Request::DebugGlass {
                output: None,
                groups: serde_json::from_str(&var("AGENTWM_SHOT_GLASS")).unwrap(),
                slow: None,
            }),
        };
    }
    // The glass comes in and takes the colour under it over a few frames.
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(400));
        agentwm.screenshot();
    }
    // AGENTWM_SHOT_POINTER="x,y" moves the pointer there, "x,y,down" holds its button too, and
    // AGENTWM_SHOT_AFTER (ms) waits that long after.
    if let Ok(p) = std::env::var("AGENTWM_SHOT_POINTER") {
        let p: Vec<&str> = p.split(',').collect();
        agentwm.send(Request::PointerMotion {
            x: p[0].parse().unwrap(),
            y: p[1].parse().unwrap(),
        });
        if p.get(2) == Some(&"down") {
            agentwm.send(Request::PointerButton {
                button: 272,
                pressed: true,
            });
        }
        let wait = std::env::var("AGENTWM_SHOT_AFTER").map_or(1500, |v| v.parse().unwrap());
        std::thread::sleep(Duration::from_millis(wait));
        // AGENTWM_SHOT_UP (ms): lets go of the button, and waits that long.
        if let Ok(up) = std::env::var("AGENTWM_SHOT_UP") {
            agentwm.send(Request::PointerButton {
                button: 272,
                pressed: false,
            });
            std::thread::sleep(Duration::from_millis(up.parse().unwrap()));
        }
    }
    agentwm.send(Request::Screenshot {
        path: var("AGENTWM_SHOT_OUT").into(),
        output: None,
    });
}

/// Not a check: the switcher over four windows of real apps, with their icons, saved to
/// AGENTWM_SHOT_OUT; AGENTWM_SHOT_WALL picks the wallpaper.
#[test]
#[ignore]
fn glass_panels_shot() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    let wall = std::env::var("AGENTWM_SHOT_WALL")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| coordinate_wallpaper("glass-panels"));
    let agentwm = Agentwm::start(
        "glass-panels",
        &format!(
            "[background]\nimage = \"{}\"\n[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n[layout]\ngap = 12\nouter_gap = 24\n",
            wall.display()
        ),
    );
    for (app, color) in [
        ("org.gnome.Nautilus", "3d6fb4"),
        ("thunderbird", "e8e8ee"),
        ("org.gnome.Ptyxis", "1e1e22"),
        ("google-chrome", "f4f4f6"),
    ] {
        agentwm.spawn_client(app, color);
        agentwm.wait_for_window(app);
    }
    std::thread::sleep(Duration::from_millis(1500));
    agentwm.key(ALT, true);
    agentwm.key(TAB, true);
    agentwm.key(TAB, false);
    std::thread::sleep(Duration::from_millis(1500));
    agentwm.send(Request::Screenshot {
        path: std::env::var("AGENTWM_SHOT_OUT").unwrap().into(),
        output: None,
    });
    agentwm.key(ALT, false);
}

/// Not a check: records a glass change for setting it side by side with a reference video.
/// Puts AGENTWM_SHOT_GLASS, lets it settle, then changes to AGENTWM_SHOT_GLASS2 running
/// AGENTWM_SHOT_SLOW times slower, and saves frames to AGENTWM_SHOT_DIR with their times in
/// `times` (seconds of the change, unslowed) until AGENTWM_SHOT_SECONDS of it have passed.
#[test]
#[ignore]
fn glass_motion() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
    let size = std::env::var("AGENTWM_SHOT_SIZE").unwrap_or_else(|_| "960x540".into());
    let slow: f64 = var("AGENTWM_SHOT_SLOW").parse().unwrap();
    let seconds: f64 = var("AGENTWM_SHOT_SECONDS").parse().unwrap();
    let dir = std::path::PathBuf::from(var("AGENTWM_SHOT_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    let agentwm = Agentwm::start_full(
        "glass-motion",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n",
            var("AGENTWM_SHOT_WALL")
        ),
        &[],
        &size,
    );
    agentwm.wait_for(|s| s.rgb(2, 2) != [0, 0, 0], "the wallpaper");
    let set = |json: &str, slow: f64| {
        agentwm.send(Request::DebugGlass {
            output: None,
            groups: serde_json::from_str(json).unwrap(),
            slow: Some(slow),
        });
    };
    set(&var("AGENTWM_SHOT_GLASS"), 1.0);
    std::thread::sleep(Duration::from_secs(3));
    let start = std::time::Instant::now();
    set(&var("AGENTWM_SHOT_GLASS2"), slow);
    let mut times = String::new();
    let mut n = 0;
    loop {
        let t = start.elapsed().as_secs_f64() / slow;
        if t > seconds {
            break;
        }
        agentwm.send(Request::Screenshot {
            path: dir.join(format!("f{n:04}.png")),
            output: None,
        });
        times.push_str(&format!("{n} {t:.4}\n"));
        n += 1;
    }
    std::fs::write(dir.join("times"), times).unwrap();
}

#[test]
fn glass_swells_under_the_pointer_flashes_when_pressed_and_is_pulled_after_it() {
    let wall = wallpaper("glass-press", |_, _| [30, 32, 40]);
    let agentwm = Agentwm::start(
        "glass-press",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [30, 32, 40], "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[490, 290, 300, 140, 70]], "blend": 0, "tint": 0 }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    let settled = || {
        std::thread::sleep(Duration::from_millis(1500));
        agentwm.screenshot()
    };
    let light = |shot: &Image, x0: u32, x1: u32| -> u32 {
        (x0..x1)
            .flat_map(|x| (330..390).map(move |y| (x, y)))
            .map(|(x, y)| shot.rgb(x, y).iter().map(|c| *c as u32).sum::<u32>())
            .sum()
    };
    let rest = settled();
    assert_eq!(
        rest.rgb(483, 360),
        [30, 32, 40],
        "nothing beside the glass at rest"
    );

    agentwm.send(Request::PointerMotion { x: 640.0, y: 360.0 });
    let hovered = settled();
    assert_ne!(
        hovered.rgb(483, 360),
        [30, 32, 40],
        "the hovered glass swells past its edge"
    );

    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    std::thread::sleep(Duration::from_millis(120));
    let pressed = agentwm.screenshot();
    assert!(
        light(&pressed, 560, 720) > light(&hovered, 560, 720) * 21 / 20,
        "a press lights the glass: {} -> {}",
        light(&hovered, 560, 720),
        light(&pressed, 560, 720)
    );

    // Held and dragged far to the right, the glass follows a few pixels.
    let edge = |shot: &Image| (440..560).find(|x| shot.rgb(*x, 360) != [30, 32, 40]);
    let middle = |shot: &Image| {
        let right = (720..840u32)
            .rev()
            .find(|x| shot.rgb(*x, 360) != [30, 32, 40]);
        (edge(shot).unwrap() + right.unwrap()) as f32 / 2.0
    };
    let held = settled();
    agentwm.send(Request::PointerMotion {
        x: 1100.0,
        y: 360.0,
    });
    let pulled = settled();
    let (was, now) = (middle(&held), middle(&pulled));
    assert!(
        now >= was + 5.0,
        "pulled after the pointer: its middle {was} -> {now}"
    );

    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let back = settled();
    assert_eq!(edge(&back), edge(&rest), "and all of it settles back");
}

#[test]
fn the_pointer_works_liquid_glass_controls() {
    let wall = wallpaper("glass-controls", |_, _| [236, 236, 238]);
    let agentwm = Agentwm::start(
        "glass-controls",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [236, 236, 238], "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    agentwm.send(Request::DebugControls {
        output: None,
        dark: false,
        off: false,
    });
    let blue = |c: [u8; 3]| c[2] > 200 && c[0] < 120;
    let grey = |c: [u8; 3]| c[0] > 170 && c[0].abs_diff(c[2]) < 12;
    // The set lies in the middle of the 1280x720 screen: the switch on, the square box
    // checked, the round one not, the slider at 40 %.
    agentwm.wait_for(|s| blue(s.rgb(508, 294)), "the switch on");
    let shot = agentwm.screenshot();
    assert!(
        blue(shot.rgb(504, 342)),
        "the box checked: {:?}",
        shot.rgb(504, 342)
    );
    assert!(
        !blue(shot.rgb(561, 342)),
        "the round box not: {:?}",
        shot.rgb(561, 342)
    );
    assert!(
        grey(shot.rgb(720, 407)),
        "the slider's track: {:?}",
        shot.rgb(720, 407)
    );

    let click = |x: f64, y: f64| {
        agentwm.send(Request::PointerMotion { x, y });
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed: true,
        });
        std::thread::sleep(Duration::from_millis(150));
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed: false,
        });
    };
    click(532.0, 294.0);
    agentwm.wait_for(|s| grey(s.rgb(508, 294)), "the switch off");
    click(561.0, 349.0);
    agentwm.wait_for(|s| blue(s.rgb(561, 342)), "the round box checked");

    // The slider's thumb is dragged to 90 %.
    agentwm.send(Request::PointerMotion { x: 612.0, y: 407.0 });
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    for x in (612..=752).step_by(20) {
        agentwm.send(Request::PointerMotion {
            x: x as f64,
            y: 407.0,
        });
        std::thread::sleep(Duration::from_millis(30));
    }
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    agentwm.wait_for(|s| blue(s.rgb(720, 407)), "the slider filled further");

    agentwm.send(Request::DebugControls {
        output: None,
        dark: false,
        off: true,
    });
    agentwm.wait_for(|s| s.rgb(508, 294) == [236, 236, 238], "the controls gone");
}

#[test]
fn a_program_puts_glass_under_its_surface_and_agents_cannot() {
    const WALL: [u8; 3] = [40, 42, 50];
    let wall = wallpaper("glass-surface", |_, _| WALL);
    let config = format!(
        "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
        wall.display()
    );
    let agentwm = Agentwm::start_with_env("glass-surface", &config, NO_ISLAND);
    agentwm.wait_for(|s| s.rgb(5, 5) == WALL, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 300.0 });
    let file = |name: &str| agentwm.dir.join(format!("{name}.log"));
    let read = |name: &str| std::fs::read_to_string(file(name)).unwrap_or_default();
    let wait_line = |name: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(name).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{name} never got {line:?}; it got:\n{}", read(name)));
    };
    agentwm.action(&format!(
        "spawn {GLASS_CLIENT} --log {} --clicks {}",
        file("glass").display(),
        file("clicks").display()
    ));
    wait_line("glass", "state glass");
    // A 240x100 surface along the top, its button's body 160x48 in its middle: the glass
    // shows there over the wallpaper, and the surface itself draws nothing.
    agentwm.wait_for(|s| s.rgb(640, 50) != WALL, "the glass button");
    let rest = agentwm.screenshot();
    assert_eq!(
        rest.rgb(552, 50),
        WALL,
        "nothing past the button's edge at rest"
    );
    keep_shot(&agentwm, "surface-rest");

    // Held, it grows past its edge; let go over it, the program gets its click.
    agentwm.send(Request::PointerMotion { x: 640.0, y: 50.0 });
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    agentwm.wait_for(|s| s.rgb(552, 50) != WALL, "the pressed button grown");
    keep_shot(&agentwm, "surface-pressed");
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    wait_line("clicks", "click");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 300.0 });
    agentwm.wait_for(|s| s.rgb(552, 50) == WALL, "the button back at rest");

    // An agent's program does not see the glass global at all.
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            GLASS_CLIENT.into(),
            "--log".into(),
            file("agent").display().to_string(),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    wait_line("agent", "state none");

    // Glass turned off in the settings: the program is told to draw plainly, and no glass is
    // drawn under it.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        format!("{config}[glass]\nenabled = false\n"),
    )
    .unwrap();
    wait_line("glass", "state plain");
    agentwm.wait_for(|s| s.rgb(640, 50) == WALL, "no glass while it is off");
}

/// With AGENTWM_SHOT_DIR set, keeps the last screenshot there as NAME.png, to look at.
/// Glass drawn only where the screen changed (as a real screen draws it, into the buffer it
/// showed before) looks as glass drawn whole: moving the pointer over it and away leaves it as
/// it was, and it never goes missing on the way.
#[test]
#[cfg(feature = "glass")]
fn glass_drawn_only_where_the_screen_changed_stays_as_drawn_whole() {
    let wall = wallpaper("glass-damage", |x, y| {
        [(x / 3 % 256) as u8, (y / 3 % 256) as u8, 200]
    });
    let agentwm = Agentwm::start_with_env(
        "glass-damage",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n",
            wall.display()
        ),
        &[("AGENTWM_HEADLESS_DAMAGE", "1")],
    );
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    agentwm.send(Request::DebugControls {
        output: None,
        dark: false,
        off: false,
    });
    let blue = |c: [u8; 3]| c[2] > 200 && c[0] < 120 && c[1] < 160;
    agentwm.wait_for(|s| blue(s.rgb(508, 294)), "the switch on");
    std::thread::sleep(Duration::from_millis(1500));
    let rest = agentwm.screenshot();
    keep_shot(&agentwm, "damage-rest");
    let differs = |a: &Image, b: &Image| {
        let off: Vec<(u32, u32)> = a
            .data
            .chunks_exact(4)
            .zip(b.data.chunks_exact(4))
            .enumerate()
            .filter(|(_, (p, q))| (0..3).any(|i| p[i].abs_diff(q[i]) > 24))
            .map(|(i, _)| (i as u32 % a.width, i as u32 / a.width))
            .collect();
        let corner = |f: fn(u32, u32) -> u32, x: bool| {
            off.iter().map(|p| if x { p.0 } else { p.1 }).reduce(f)
        };
        (
            off.len(),
            [
                corner(u32::min, true),
                corner(u32::max, true),
                corner(u32::min, false),
                corner(u32::max, false),
            ],
        )
    };
    for (i, (x, y)) in [
        (470.0, 260.0),
        (508.0, 294.0),
        (540.0, 330.0),
        (561.0, 349.0),
        (640.0, 407.0),
        (700.0, 380.0),
    ]
    .into_iter()
    .enumerate()
    {
        agentwm.send(Request::PointerMotion { x, y });
        std::thread::sleep(Duration::from_millis(60));
        let shot = agentwm.screenshot();
        keep_shot(&agentwm, &format!("damage-{i}"));
        assert!(blue(shot.rgb(508, 294)), "the switch is there at step {i}");
    }
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    std::thread::sleep(Duration::from_millis(2500));
    let after = agentwm.screenshot();
    keep_shot(&agentwm, "damage-after");
    let (n, at) = differs(&rest, &after);
    assert!(n < 50, "{n} pixels are not as they were, in x, y {at:?}");
}

/// Measures how long frames take with the pointer moving away from the controls and over
/// them: `cargo test --test headless frame_cost -- --ignored --nocapture`.
#[test]
#[ignore]
#[cfg(feature = "glass")]
fn frame_cost() {
    let wall = wallpaper("frame-cost", |x, y| {
        [(x / 3 % 256) as u8, (y / 3 % 256) as u8, 200]
    });
    let agentwm = Agentwm::start_with_env(
        "frame-cost",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n",
            wall.display()
        ),
        &[("AGENTWM_HEADLESS_DAMAGE", "1")],
    );
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let with = std::env::var_os("FRAME_COST_BARE").is_none();
    if with {
        agentwm.send(Request::DebugControls {
            output: None,
            dark: false,
            off: false,
        });
    }
    std::thread::sleep(Duration::from_millis(1500));
    let run = |what: &str, x0: f64, y0: f64| {
        agentwm.send(Request::FrameStats { start: true });
        for i in 0..240 {
            let t = i as f64 / 240.0 * std::f64::consts::TAU * 3.0;
            agentwm.send(Request::PointerMotion {
                x: x0 + 120.0 * t.cos(),
                y: y0 + 60.0 * t.sin(),
            });
            std::thread::sleep(Duration::from_millis(8));
        }
        let Reply::FrameStats { screens } = agentwm.send(Request::FrameStats { start: false })
        else {
            panic!("no stats");
        };
        println!("{what}: {screens:?}");
    };
    run("away from the controls", 200.0, 150.0);
    run("over the controls", 620.0, 350.0);
}

/// Glass held and pulled into its neighbour melts into it, and comes apart again when it is
/// pulled back or let go, as on the kit's site.
#[test]
#[cfg(feature = "glass")]
fn held_glass_melts_into_its_neighbour_and_comes_apart_again() {
    const WALL: [u8; 3] = [200, 202, 210];
    let wall = wallpaper("shell-melt", |_, _| WALL);
    let agentwm = Agentwm::start(
        "shell-melt",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == WALL, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!(
        "spawn {SHELL} --gallery group 100,100 --log {}",
        log.display()
    ));
    // Between the Archive/Report group (ends at 356.4) and Snooze (begins at 364.4).
    let gap = |s: &Image| s.rgb(360, 121);
    agentwm.wait_for(|s| s.rgb(385, 121) != WALL, "the group");
    std::thread::sleep(Duration::from_millis(1500));
    let rest = agentwm.screenshot();
    keep_shot(&agentwm, "melt-rest");
    assert_eq!(gap(&rest), WALL, "apart at rest");
    let drag = |from: f64, to: f64| {
        for i in 0..=20 {
            let x = from + (to - from) * i as f64 / 20.0;
            agentwm.send(Request::PointerMotion { x, y: 121.0 });
            std::thread::sleep(Duration::from_millis(16));
        }
        std::thread::sleep(Duration::from_millis(600));
    };
    agentwm.send(Request::PointerMotion { x: 385.0, y: 121.0 });
    std::thread::sleep(Duration::from_millis(300));
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    drag(385.0, 330.0);
    let held = agentwm.screenshot();
    keep_shot(&agentwm, "melt-held");
    assert_ne!(gap(&held), WALL, "melted while pulled in");
    drag(330.0, 485.0);
    let back = agentwm.screenshot();
    keep_shot(&agentwm, "melt-back");
    // Still held, Snooze is swollen and opens its word, so the two nearly touch in the middle: the
    // wallpaper shows between them a little above it, where a bridge would fill the gap.
    assert!(
        (350..370).any(|x| back.rgb(x, 113)[0] < 225),
        "apart once pulled the other way: {:?}",
        (350..370).map(|x| back.rgb(x, 113)).collect::<Vec<_>>()
    );
    drag(485.0, 330.0);
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    std::thread::sleep(Duration::from_millis(1500));
    let gone = agentwm.screenshot();
    keep_shot(&agentwm, "melt-let-go");
    assert_eq!(gap(&gone), WALL, "apart once let go");
}

/// When what lies behind a program's glass turns from light to dark, the glass fades from white
/// to black over a few frames rather than in one.
#[test]
#[cfg(feature = "glass")]
fn glass_fades_between_light_and_dark_as_what_is_behind_turns() {
    const LIGHT: [u8; 3] = [230, 230, 235];
    const DARK: [u8; 3] = [30, 30, 36];
    let light = wallpaper("tone-light", |_, _| LIGHT);
    let dark = wallpaper("tone-dark", |_, _| DARK);
    let config = |wall: &Path| {
        format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        )
    };
    let agentwm = Agentwm::start_with_env("glass-tone", &config(&light), NO_ISLAND);
    agentwm.wait_for(|s| s.rgb(5, 5) == LIGHT, "the light wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    agentwm.action(&format!("spawn {SHELL} --clock"));
    // The island's glass, beside its text.
    let at = (604, 26);
    agentwm.wait_for(
        |s| s.rgb(at.0, at.1)[0] > 200,
        "white glass on the light page",
    );
    std::thread::sleep(Duration::from_millis(800));
    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config(&dark)).unwrap();
    let mut seen = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        let c = agentwm.screenshot().rgb(at.0, at.1)[0];
        seen.push(c);
        if c < 50 && seen.len() > 3 {
            break;
        }
    }
    assert!(
        seen.last().is_some_and(|c| *c < 50),
        "black glass at last: {seen:?}"
    );
    // White glass over the dark page first shows it through its tint (about 90); once agentwm
    // sees the page is dark, the glass goes on toward black (about 60, then darker) through the
    // shades between, not in one step.
    let between = seen.iter().filter(|c| (63..=84).contains(*c)).count();
    assert!(between >= 3, "a fade, not a jump: {seen:?}");
}

/// Two glasses of one program on pages of different lightness both take the theme's tone (dark
/// by default), and the program colours what it draws on both by it: light text on both.
#[test]
#[cfg(feature = "glass")]
fn every_glass_of_a_program_takes_the_themes_tone_whatever_its_page() {
    const DARK: [u8; 3] = [30, 30, 36];
    const LIGHT: [u8; 3] = [230, 230, 235];
    let wall = wallpaper("lens-tone", |x, _| if x < 286 { DARK } else { LIGHT });
    let agentwm = Agentwm::start(
        "lens-tone",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == DARK, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery cards 100,100"));
    // "Istanbul" on the weather card over the dark half, "Design review" on the calendar card
    // over the light half.
    let count =
        |s: &Image, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>, f: fn([u8; 3]) -> bool| {
            xs.flat_map(|x| ys.clone().map(move |y| (x, y)))
                .filter(|&(x, y)| f(s.rgb(x, y)))
                .count()
        };
    let light_text = |s: &Image| count(s, 117..170, 117..137, |c| c[0] > 220);
    let light_text_right = |s: &Image| count(s, 331..420, 182..197, |c| c[0] > 220);
    agentwm.wait_for(
        |s| light_text(s) > 20 && light_text_right(s) > 20,
        "light text on both cards, over the dark page and over the light one",
    );
    keep_shot(&agentwm, "lens-tone");
}

/// When the page behind a program's glasses turns dark, the glasses do not turn: in the light
/// appearance both cards stay light glass, only nudged a little toward the dark page.
#[test]
#[cfg(feature = "glass")]
fn a_page_turning_dark_does_not_turn_a_programs_glasses() {
    const LIGHT: [u8; 3] = [230, 230, 235];
    const GREY: [u8; 3] = [118, 118, 118];
    const DARK: [u8; 3] = [30, 30, 36];
    let light = wallpaper("together-light", |_, _| LIGHT);
    let dark = wallpaper("together-dark", |x, _| if x < 286 { GREY } else { DARK });
    let config = |wall: &Path| {
        format!(
            "[theme]\nappearance = \"light\"\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n\
             [animations]\nenabled = false\n",
            wall.display()
        )
    };
    let agentwm = Agentwm::start("glass-together", &config(&light));
    agentwm.wait_for(|s| s.rgb(5, 5) == LIGHT, "the light wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery cards 100,100"));
    let (left, right) = ((250, 230), (530, 250));
    agentwm.wait_for(
        |s| s.rgb(left.0, left.1)[0] > 220 && s.rgb(right.0, right.1)[0] > 220,
        "white cards on the light page",
    );
    std::thread::sleep(Duration::from_millis(800));
    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config(&dark)).unwrap();
    agentwm.wait_for(|s| s.rgb(5, 715) == GREY, "the dark wallpaper");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let shot = agentwm.screenshot();
        for at in [left, right] {
            let c = shot.rgb(at.0, at.1)[0];
            assert!(
                c > 150,
                "a card turned dark over the dark page: {c} at {at:?}"
            );
        }
    }
    keep_shot(&agentwm, "together");
}

/// Text on glass follows the appearance when the config changes it: dark text on light glass,
/// then white text on dark glass, over the same light page.
#[test]
#[cfg(feature = "glass")]
fn text_on_glass_follows_the_appearance() {
    const LIGHT: [u8; 3] = [230, 230, 235];
    let wall = wallpaper("text-fade-light", |_, _| LIGHT);
    let config = |appearance: &str| {
        format!(
            "[theme]\nappearance = \"{appearance}\"\n[background]\nimage = \"{}\"\n\
             fit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        )
    };
    let agentwm = Agentwm::start("text-fade", &config("light"));
    agentwm.wait_for(|s| s.rgb(5, 5) == LIGHT, "the light wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery cards 100,100"));
    // The darkest and lightest of "13" on the calendar card.
    let text = |s: &Image| {
        let cells: Vec<u8> = (500..530)
            .flat_map(|x| (122..152).map(move |y| (x, y)))
            .map(|(x, y)| s.rgb(x, y)[0])
            .collect();
        (*cells.iter().min().unwrap(), *cells.iter().max().unwrap())
    };
    agentwm.wait_for(|s| text(s).0 < 60, "dark text on white glass");
    std::thread::sleep(Duration::from_millis(800));
    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config("dark")).unwrap();
    let mut seen = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        let (lo, hi) = text(&agentwm.screenshot());
        seen.push((lo, hi));
        if hi > 215 && (60..130).contains(&lo) && seen.len() > 5 {
            break;
        }
    }
    let (lo, hi) = *seen.last().unwrap();
    assert!(
        hi > 215 && (60..130).contains(&lo),
        "white text on dark glass at the end: {seen:?}"
    );
}

fn keep_shot(agentwm: &Agentwm, name: &str) {
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            Path::new(&dir).join(format!("{name}.png")),
        )
        .unwrap();
    }
}

#[test]
fn the_shell_shows_the_time_on_a_glass_island_at_the_top() {
    const WALL: [u8; 3] = [40, 42, 50];
    let wall = wallpaper("shell-clock", |_, _| WALL);
    let agentwm = Agentwm::start_with_env(
        "shell-clock",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
        NO_ISLAND,
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == WALL, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 400.0 });
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!("spawn {SHELL} --clock --log {}", log.display()));
    // Over a dark wallpaper the glass comes out dark, agentwm says so, and the shell draws the
    // time in white on it.
    wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .ok()?
            .lines()
            .any(|l| l.contains("dark=true plain=false"))
            .then_some(())
    })
    .unwrap_or_else(|| {
        panic!(
            "the shell never drew on dark glass: {:?}",
            std::fs::read_to_string(&log)
        )
    });
    let white = |s: &Image| {
        (600..680)
            .flat_map(|x| (12..40).map(move |y| (x, y)))
            .filter(|&(x, y)| s.rgb(x, y).iter().all(|c| *c > 200))
            .count()
    };
    agentwm.wait_for(|s| white(s) > 20, "the time in white on the island");
    keep_shot(&agentwm, "shell-clock");
    let shot = agentwm.screenshot();
    assert_ne!(shot.rgb(612, 26), WALL, "glass under the time");
    assert_eq!(shot.rgb(500, 26), WALL, "nothing far beside the island");
}

/// A program turns the page behind Sweep's wave: agentwm takes the old page, then the new one,
/// draws the wave over the whole screen while it crosses, and nothing of it once it has gone.
#[test]
#[cfg(feature = "glass")]
fn a_sweep_turns_the_page_behind_a_wave_over_the_whole_screen() {
    let clock = std::env::temp_dir().join(format!("agentwm-sweep-clock-{}", std::process::id()));
    std::fs::write(&clock, "0").unwrap();
    let agentwm = Agentwm::start_with_env(
        "sweep",
        "[animations]\nenabled = false\n",
        &[
            ("AGENTWM_SWEEP_PLAY", "0,2"),
            ("AGENTWM_SWEEP_CLOCK", clock.to_str().unwrap()),
        ],
    );
    agentwm.action(&format!("spawn {SHELL} --gallery sweep 352,100"));
    let corner = |s: &Image| s.rgb(20, 10);
    agentwm.wait_for(|s| s.rgb(764, 272) != corner(s), "the demo");
    std::thread::sleep(Duration::from_millis(800));
    let page = corner(&agentwm.screenshot());
    std::fs::write(&clock, "0.3").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    std::fs::write(&clock, "1.05").unwrap();
    // The wave's front is mid-screen, coloured; the top corner, which it has passed, carries it.
    agentwm.wait_for(
        |s| {
            let c = corner(s);
            c.iter()
                .zip(page)
                .map(|(a, b)| (*a as i32 - b as i32).abs())
                .sum::<i32>()
                > 40
        },
        "the wave over the screen",
    );
    keep_shot(&agentwm, "sweep-mid");
    std::fs::write(&clock, "20").unwrap();
    agentwm.wait_for(|s| corner(s) == page, "the screen without the wave");
    keep_shot(&agentwm, "sweep-done");
    let _ = std::fs::remove_file(&clock);
}

/// The counter demo: picking another range rolls the figure's digits on their drums (blurred,
/// half-seen neighbours while they turn) and lands them on the new number, which then stays.
#[test]
#[cfg(feature = "glass")]
fn a_counter_rolls_its_digits_to_the_new_range() {
    const LIGHT: [u8; 3] = [235, 235, 238];
    let wall = wallpaper("counter", |_, _| LIGHT);
    let agentwm = Agentwm::start(
        "counter",
        &format!(
            "[theme]\nappearance = \"light\"\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == LIGHT, "the wallpaper");
    agentwm.action(&format!("spawn {SHELL} --gallery counter 100,100"));
    // The figure's row: 72 px tall from the top of the demo, centred in its 284 px.
    let figure = |s: &Image, f: fn([u8; 3]) -> bool| {
        (110..380u32)
            .flat_map(|x| (100..172u32).map(move |y| (x, y)))
            .filter(|&(x, y)| f(s.rgb(x, y)))
            .count()
    };
    let ink = |c: [u8; 3]| c[0] < 60;
    let haze = |c: [u8; 3]| (120..215).contains(&c[0]);
    agentwm.wait_for(|s| figure(s, ink) > 400, "52.1 km");
    std::thread::sleep(Duration::from_millis(300));
    let before = agentwm.screenshot();
    let rest_haze = figure(&before, haze);
    // "Year", the last tab.
    agentwm.send(Request::PointerMotion { x: 350.0, y: 256.0 });
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    }
    agentwm.wait_for(
        |s| figure(s, haze) > rest_haze + 300,
        "blurred digits turning",
    );
    keep_shot(&agentwm, "counter-rolling");
    let settled = wait_for(PATIENCE, || {
        let a = agentwm.screenshot();
        std::thread::sleep(Duration::from_millis(250));
        let b = agentwm.screenshot();
        let same = (110..380u32)
            .flat_map(|x| (100..172u32).map(move |y| (x, y)))
            .all(|(x, y)| a.rgb(x, y) == b.rgb(x, y));
        (same && figure(&b, haze) < rest_haze + 300).then_some(b)
    })
    .expect("the figure never came to rest");
    keep_shot(&agentwm, "counter-landed");
    assert!(figure(&settled, ink) > 400);
    let changed = (110..380u32)
        .flat_map(|x| (100..172u32).map(move |y| (x, y)))
        .filter(|&(x, y)| settled.rgb(x, y) != before.rgb(x, y))
        .count();
    assert!(changed > 500, "the figure did not change: {changed}");
}

/// A page's frames (each its phases by name) and how many frames it drew at rest before and after.
type BenchPage = (String, Vec<Vec<(String, f64)>>, usize, usize);

const BENCH_PAGES: &[&str] = &[
    "buttons",
    "group",
    "badge",
    "cards",
    "select",
    "menu",
    "tabs",
    "popover",
    "grow-menu",
    "controls",
    "input",
    "search",
    "dialog",
    "accordion",
    "toast",
    "action",
    "slide",
    "date-reel",
    "counter",
    "sweep",
];

/// Points over a gallery laid out from (100, 100) that most pages have something under.
const BENCH_POINTS: &[(f64, f64)] = &[(140.0, 125.0), (230.0, 140.0), (330.0, 160.0)];

fn bench_glide(agentwm: &Agentwm, from: (f64, f64), to: (f64, f64), steps: u32, pause: u64) {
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

fn bench_click(agentwm: &Agentwm) {
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    }
}

/// A click whose press and release reach the shell in different frames, so every run sees the
/// same press (both in one frame read as no press at all).
fn shots_click(agentwm: &Agentwm) {
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn bench_type(agentwm: &Agentwm) {
    // "a", then Escape.
    for code in [30, 1] {
        agentwm.key(code, true);
        agentwm.key(code, false);
    }
}

/// The shell's per-frame phase timings over every gallery page while it rests and while a
/// pointer glides, clicks and types over it. Run in release with `--ignored --nocapture`.
#[test]
#[ignore]
#[cfg(feature = "glass")]
fn shell_frame_bench() {
    const WALL: [u8; 3] = [200, 202, 210];
    let wall = wallpaper("shell-bench", |x, y| {
        [(x % 256) as u8, (y % 256) as u8, WALL[2]]
    });
    let only = std::env::var("AGENTWM_BENCH_PAGES").ok();
    let mut all: Vec<BenchPage> = Vec::new();
    for page in BENCH_PAGES {
        if only
            .as_ref()
            .is_some_and(|o| !o.split(',').any(|p| p == *page))
        {
            continue;
        }
        let agentwm = Agentwm::start(
            &format!("bench-{page}"),
            &format!(
                "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
                wall.display()
            ),
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        let log = agentwm.dir.join("shell.log");
        agentwm.action(&format!(
            "spawn {SHELL} --gallery {page} 100,100 --log {}",
            log.display()
        ));
        let lines = || {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        wait_for(PATIENCE, || (!lines().is_empty()).then_some(())).expect("the shell never drew");
        std::thread::sleep(Duration::from_millis(2500));
        let l0 = lines().len();
        std::thread::sleep(Duration::from_millis(1000));
        let rest_before = lines().len() - l0;
        let mut at = (5.0, 700.0);
        for &p in BENCH_POINTS {
            bench_glide(&agentwm, at, p, 20, 7);
            bench_click(&agentwm);
            std::thread::sleep(Duration::from_millis(400));
            at = p;
        }
        bench_type(&agentwm);
        bench_glide(&agentwm, at, (600.0, 200.0), 60, 7);
        bench_glide(&agentwm, (600.0, 200.0), (120.0, 150.0), 60, 7);
        bench_glide(&agentwm, (120.0, 150.0), (5.0, 700.0), 10, 7);
        std::thread::sleep(Duration::from_millis(3000));
        let l1 = lines().len();
        std::thread::sleep(Duration::from_millis(1000));
        let rest_after = lines().len() - l1;
        let frames = lines()[l0..]
            .iter()
            .filter_map(|l| {
                let total = l.split("paint=").nth(1)?.split("ms").next()?.parse().ok()?;
                let mut v = vec![("total".to_string(), total)];
                for kv in l.split(" phases ").nth(1)?.split(' ') {
                    if let Some((k, x)) = kv.split_once('=')
                        && let Ok(x) = x.parse::<f64>()
                    {
                        v.push((k.to_string(), x));
                    }
                }
                Some(v)
            })
            .collect::<Vec<_>>();
        // AGENTWM_BENCH_KEEP=dir keeps each page's shell log there, to look at frame by frame.
        if let Ok(k) = std::env::var("AGENTWM_BENCH_KEEP") {
            let _ = std::fs::copy(&log, format!("{k}/{page}.log"));
        }
        all.push((page.to_string(), frames, rest_before, rest_after));
    }
    println!(
        "{:<10} {:>5} {:>6} {:>6} | phase mean/p95/max (ms)",
        "page", "n", "restA", "restB"
    );
    for (page, frames, ra, rb) in &all {
        let mut out = format!("{page:<10} {:>5} {ra:>6} {rb:>6} |", frames.len());
        let Some(first) = frames.first() else {
            println!("{out} no frames");
            continue;
        };
        for (i, (name, _)) in first.iter().enumerate() {
            let mut xs: Vec<f64> = frames
                .iter()
                .filter_map(|f| f.get(i))
                .map(|p| p.1)
                .collect();
            xs.sort_by(f64::total_cmp);
            let mean = xs.iter().sum::<f64>() / xs.len() as f64;
            let p95 = xs[((xs.len() as f64 * 0.95) as usize).min(xs.len() - 1)];
            let max = xs[xs.len() - 1];
            if name == "total" || max >= 0.2 {
                out += &format!(" {name}={mean:.2}/{p95:.2}/{max:.2}");
            }
        }
        println!("{out}");
    }
}

/// Screenshots of every gallery page at rest and at fixed steps of a stepped clock after a
/// click, written to `AGENTWM_BENCH_OUT`, and compared with `AGENTWM_BENCH_REF` if given.
#[test]
#[ignore]
#[cfg(feature = "glass")]
fn shell_gallery_shots() {
    let wall = wallpaper("shell-shots", |x, y| {
        [(x % 256) as u8, (y % 256) as u8, 210]
    });
    let out = PathBuf::from(std::env::var("AGENTWM_BENCH_OUT").expect("AGENTWM_BENCH_OUT"));
    std::fs::create_dir_all(&out).unwrap();
    let reference = std::env::var("AGENTWM_BENCH_REF").ok().map(PathBuf::from);
    let only = std::env::var("AGENTWM_BENCH_PAGES").ok();
    let mut worst = Vec::new();
    for page in BENCH_PAGES {
        if only
            .as_ref()
            .is_some_and(|o| !o.split(',').any(|p| p == *page))
        {
            continue;
        }
        let clock =
            std::env::temp_dir().join(format!("agentwm-shots-clock-{page}-{}", std::process::id()));
        std::fs::write(&clock, "0").unwrap();
        let agentwm = Agentwm::start_with_env(
            &format!("shots-{page}"),
            &format!(
                "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
                wall.display()
            ),
            &[("AGENTWM_SHELL_CLOCK", clock.to_str().unwrap())],
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        let log = agentwm.dir.join("shell.log");
        agentwm.action(&format!(
            "spawn {SHELL} --gallery {page} 100,100 --log {}",
            log.display()
        ));
        wait_for(PATIENCE, || {
            std::fs::metadata(&log).ok().filter(|m| m.len() > 0)
        })
        .expect("the shell never drew");
        let mut t = 0.0f64;
        let mut advance = |dt: f64, settle: u64| {
            t += dt;
            // Written aside and renamed over, so the shell never reads a half-written clock.
            let next = clock.with_extension("next");
            std::fs::write(&next, format!("{t}")).unwrap();
            std::fs::rename(&next, &clock).unwrap();
            std::thread::sleep(Duration::from_millis(settle));
        };
        advance(5.0, 1500);
        let mut shots = vec![("rest".to_string(), agentwm.screenshot())];
        let mut at = (5.0, 700.0);
        for (i, &p) in BENCH_POINTS.iter().enumerate() {
            bench_glide(&agentwm, at, p, 1, 0);
            std::thread::sleep(Duration::from_millis(150));
            advance(0.05, 150);
            shots_click(&agentwm);
            std::thread::sleep(Duration::from_millis(150));
            for k in 1..=4 {
                advance(1.0 / 144.0 * k as f64, 200);
                shots.push((format!("p{i}-f{k}"), agentwm.screenshot()));
            }
            advance(0.3, 200);
            shots.push((format!("p{i}-mid"), agentwm.screenshot()));
            at = p;
        }
        bench_type(&agentwm);
        std::thread::sleep(Duration::from_millis(150));
        advance(0.1, 200);
        shots.push(("typed".into(), agentwm.screenshot()));
        bench_glide(&agentwm, at, (5.0, 700.0), 1, 0);
        std::thread::sleep(Duration::from_millis(150));
        advance(10.0, 1000);
        shots.push(("rest-end".into(), agentwm.screenshot()));
        for (name, img) in shots {
            let file = out.join(format!("{page}-{name}.rgba"));
            std::fs::write(&file, &img.data).unwrap();
            if let Some(r) = &reference {
                let old = std::fs::read(r.join(format!("{page}-{name}.rgba"))).unwrap();
                let (mut n, mut max) = (0usize, 0u8);
                for (a, b) in old.iter().zip(&img.data) {
                    let d = a.abs_diff(*b);
                    if d > 0 {
                        n += 1;
                        max = max.max(d);
                    }
                }
                println!("{page}-{name}: {n} differing channels, max {max}");
                if max > 1 {
                    worst.push(format!("{page}-{name} max {max} n {n}"));
                }
            }
        }
        let _ = std::fs::remove_file(&clock);
    }
    assert!(worst.is_empty(), "differences above 1/255: {worst:#?}");
}

/// Once nothing moves, the shell stops drawing: no frame is drawn or committed at rest, and a
/// pointer passing over it wakes it again.
#[test]
#[cfg(feature = "glass")]
fn the_shell_draws_nothing_at_rest() {
    let agentwm = Agentwm::start("shell-rest", "[animations]\nenabled = false\n");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!(
        "spawn {SHELL} --gallery buttons 100,100 --log {}",
        log.display()
    ));
    let drawn = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with("drawn"))
            .count()
    };
    let rested = wait_for(PATIENCE, || {
        let a = drawn();
        std::thread::sleep(Duration::from_millis(1000));
        (a > 0 && drawn() == a).then_some(a)
    })
    .expect("the shell never came to rest");
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(drawn(), rested, "frames drawn at rest");
    bench_glide(&agentwm, (5.0, 700.0), (140.0, 125.0), 10, 10);
    wait_for(PATIENCE, || (drawn() > rested).then_some(()))
        .expect("the pointer did not wake the shell");
}

/// The glass over one plain colour with a `[theme]` of its own: a shell gallery of buttons, then
/// Alt-Tab held open over two windows of the same colour. Saved under
/// target/karsilastirma/l6/tint/ as `NAME-buttons.png` and `NAME-alttab.png`.
#[cfg(feature = "glass")]
fn tint_shots(name: &str, wall: [u8; 3], theme: &str) -> (Image, Image) {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/l6/tint");
    std::fs::create_dir_all(&out).unwrap();
    let file = wallpaper(&format!("tint-{name}"), |_, _| wall);
    let agentwm = Agentwm::start(
        &format!("tint-{name}"),
        &format!(
            "[theme]\n{theme}\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n\
             [animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n\
             [decoration.shadow]\noff = true\n",
            file.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == wall, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery buttons 100,100"));
    agentwm.wait_for(|s| s.rgb(160, 130) != wall, "the buttons");
    // Long past the probe's easing.
    std::thread::sleep(Duration::from_millis(2500));
    let buttons = agentwm.screenshot();
    std::fs::copy(
        agentwm.dir.join("shot.png"),
        out.join(format!("{name}-buttons.png")),
    )
    .unwrap();
    let hex = format!("{:02x}{:02x}{:02x}", wall[0], wall[1], wall[2]);
    for app in ["one", "two"] {
        agentwm.spawn_client(app, &hex);
        agentwm.wait_for_window(app);
    }
    std::thread::sleep(Duration::from_millis(1000));
    agentwm.key(ALT, true);
    agentwm.key(TAB, true);
    agentwm.key(TAB, false);
    std::thread::sleep(Duration::from_millis(2500));
    let alttab = agentwm.screenshot();
    std::fs::copy(
        agentwm.dir.join("shot.png"),
        out.join(format!("{name}-alttab.png")),
    )
    .unwrap();
    agentwm.key(ALT, false);
    (buttons, alttab)
}

/// The glass's tint comes from `[theme] glass_tint`, and leans, faintly, toward the colour
/// behind it (`background_tint`, 0 = off), as macOS's wallpaper tinting does.
#[test]
#[cfg(feature = "glass")]
fn the_glass_takes_the_theme_tint_and_a_faint_hint_of_what_is_behind_it() {
    let walls = [
        ("red", [200u8, 40, 40]),
        ("blue", [40, 60, 200]),
        ("green", [40, 170, 70]),
        ("grey", [128, 128, 128]),
    ];
    // Per-pixel: the largest difference in any channel, and the mean difference of each channel.
    let compare = |a: &Image, b: &Image, area: (u32, u32, u32, u32)| {
        let (x0, y0, x1, y1) = area;
        let mut most = 0u8;
        let mut sum = [0i64; 3];
        let mut n = 0i64;
        for y in y0..y1 {
            for x in x0..x1 {
                let (p, q) = (a.rgb(x, y), b.rgb(x, y));
                for i in 0..3 {
                    most = most.max(p[i].abs_diff(q[i]));
                    sum[i] += p[i] as i64 - q[i] as i64;
                }
                n += 1;
            }
        }
        (most, sum.map(|s| s as f64 / n as f64))
    };
    let buttons_area = (100, 100, 400, 180);
    let alttab_area = (560, 300, 720, 320);
    let grey = walls[3].1;
    let mut scenes = Vec::new();
    for (name, wall) in walls {
        for (scene, theme) in [
            ("blue-NAME", "glass_tint = \"blue\""),
            (
                "blue-NAME-strength0",
                "glass_tint = \"blue\"\nbackground_tint = 0",
            ),
            ("pink-NAME", "glass_tint = \"pink\""),
        ] {
            scenes.push((scene.replace("NAME", name), wall, theme));
        }
    }
    for (scene, theme) in [
        (
            "theme-blue",
            "glass_tint = \"blue\"\nglass_tint_amount = 0.2",
        ),
        (
            "theme-pink",
            "glass_tint = \"pink\"\nglass_tint_amount = 0.2",
        ),
    ] {
        scenes.push((scene.to_string(), grey, theme));
    }
    let shots = side_by_side(4, &scenes, |(name, wall, theme)| {
        tint_shots(name, *wall, theme)
    });
    let mut hint = Vec::new();
    for ((name, _), shots) in walls.iter().zip(shots.chunks(3)) {
        let (on, off) = (&shots[0], &shots[1]);
        let b = compare(&on.0, &off.0, buttons_area);
        let t = compare(&on.1, &off.1, alttab_area);
        eprintln!("{name}: buttons {b:?}, alt-tab {t:?}");
        hint.push((*name, b, t));
    }
    for (name, (most, _), (most_t, _)) in &hint {
        // A hint: at most a few levels, never a colour change.
        assert!(*most <= 16, "{name}: the buttons moved by {most}");
        assert!(*most_t <= 16, "{name}: Alt-Tab moved by {most_t}");
    }
    let mean = |name: &str| hint.iter().find(|h| h.0 == name).unwrap().1.1;
    let (red, blue) = (mean("red"), mean("blue"));
    assert!(
        red[0] - red[2] > blue[0] - blue[2],
        "over red the glass leans redder than over blue: {red:?} {blue:?}"
    );
    // The theme's colour: blue and pink glass over the same grey differ.
    let (blue_glass, pink_glass) = (&shots[12], &shots[13]);
    let (most, d) = compare(&blue_glass.0, &pink_glass.0, buttons_area);
    eprintln!("blue - pink over grey: {most} {d:?}");
    assert!(
        d[2] > 0.3 && d[0] < -0.3,
        "blue glass is bluer, pink redder: {d:?}"
    );

    // Saving another tint in the config applies it live.
    let file = wallpaper("tint-reload", |_, _| grey);
    let config = |tint: &str| {
        format!(
            "[theme]\nglass_tint = \"{tint}\"\nglass_tint_amount = 0.2\n[background]\n\
             image = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            file.display()
        )
    };
    let agentwm = Agentwm::start("tint-reload", &config("blue"));
    agentwm.wait_for(|s| s.rgb(5, 5) == grey, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery buttons 100,100"));
    agentwm.wait_for(|s| s.rgb(160, 130) != grey, "the buttons");
    std::thread::sleep(Duration::from_millis(1500));
    let before = agentwm.screenshot();
    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config("pink")).unwrap();
    agentwm.wait_for(
        |s| compare(s, &before, buttons_area).1[0] > 0.3,
        "the glass turning pink after the config was saved",
    );
}

/// agentwm tells the shell its theme (agentwm-glass-v1 version 2) when the shell makes its
/// glass, and again with a newer serial each time the config changes the appearance.
#[test]
#[cfg(feature = "glass")]
fn the_shell_is_told_the_theme_on_bind_and_on_every_reload() {
    let config =
        |a: &str| format!("[theme]\nappearance = \"{a}\"\n[animations]\nenabled = false\n");
    let agentwm = Agentwm::start("theme-event", &config("dark"));
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!(
        "spawn {SHELL} --gallery buttons 100,100 --log {}",
        log.display()
    ));
    let themes = || -> Vec<(u32, bool)> {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let rest = l.strip_prefix("theme ")?;
                let (serial, light) = rest.split_once(" light=")?;
                Some((serial.parse().ok()?, light == "true"))
            })
            .collect()
    };
    let first = wait_for(PATIENCE, || themes().first().copied())
        .expect("the shell was never told the theme");
    assert!(!first.1, "dark appearance: {first:?}");
    for (n, a) in [(2, "light"), (3, "dark"), (4, "light")] {
        std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config(a)).unwrap();
        let got = wait_for(PATIENCE, || {
            let t = themes();
            (t.len() >= n).then_some(t)
        })
        .unwrap_or_else(|| panic!("no theme after saving {a}: {:?}", themes()));
        let last = got[n - 1];
        assert_eq!(last.1, a == "light", "{got:?}");
        assert!(
            got.windows(2).all(|w| w[1].0 > w[0].0),
            "serials grow: {got:?}"
        );
    }
    // Its text follows: the frames drawn after the last reload are drawn for light glass.
    wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .last()
            .filter(|l| l.contains("dark=false"))
            .map(|_| ())
    })
    .expect("the shell kept drawing for dark glass");
}

/// The backgrounds of the theme grids: name, wallpaper colour at (x, y).
#[cfg(feature = "glass")]
const THEME_BACKGROUNDS: &[&str] = &["white", "lightgrey", "darkgrey", "black", "colourful"];

#[cfg(feature = "glass")]
fn theme_background(name: &str, x: u32, y: u32) -> [u8; 3] {
    match name {
        "white" => [255; 3],
        "lightgrey" => [200; 3],
        "darkgrey" => [64; 3],
        "black" => [0; 3],
        _ => {
            // Hues across, lighter downward: every colour, light and dark parts.
            let h = x as f32 / 1280.0 * 6.0;
            let c = |o: f32| {
                let d = ((h - o).rem_euclid(6.0) - 3.0).abs();
                (d - 1.0).clamp(0.0, 1.0)
            };
            let l = 0.35 + 0.6 * y as f32 / 720.0;
            [c(0.0), c(2.0), c(4.0)].map(|v| ((v * 0.8 + 0.2) * l * 255.0) as u8)
        }
    }
}

/// Two windows' colours standing for each background under Alt-Tab.
#[cfg(feature = "glass")]
fn theme_windows(name: &str) -> [&'static str; 2] {
    match name {
        "white" => ["ffffff", "ffffff"],
        "lightgrey" => ["c8c8c8", "c8c8c8"],
        "darkgrey" => ["404040", "404040"],
        "black" => ["000000", "000000"],
        _ => ["e0409a", "30a0e0"],
    }
}

/// A part of `img`, `[x, y, w, h]`, halved.
#[cfg(feature = "glass")]
fn theme_crop(img: &Image, [x, y, w, h]: [u32; 4]) -> (u32, u32, Vec<u8>) {
    let (ow, oh) = (w / 2, h / 2);
    let mut out = Vec::with_capacity((ow * oh * 3) as usize);
    for j in 0..oh {
        for i in 0..ow {
            let mut sum = [0u32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = img.rgb(x + 2 * i + dx, y + 2 * j + dy);
                for k in 0..3 {
                    sum[k] += p[k] as u32;
                }
            }
            out.extend(sum.map(|s| (s / 4) as u8));
        }
    }
    (ow, oh, out)
}

#[cfg(feature = "glass")]
fn theme_write_png(path: &Path, w: u32, h: u32, rgb: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(rgb)
        .unwrap();
}

/// Rows of equal tiles, side by side, into one picture.
#[cfg(feature = "glass")]
fn theme_grid(path: &Path, rows: &[Vec<(u32, u32, Vec<u8>)>]) {
    let (tw, th) = (rows[0][0].0, rows[0][0].1);
    let cols = rows.iter().map(Vec::len).max().unwrap() as u32;
    let gap = 4;
    let (w, h) = (cols * (tw + gap), rows.len() as u32 * (th + gap));
    let mut out = vec![128u8; (w * h * 3) as usize];
    for (r, row) in rows.iter().enumerate() {
        for (c, (_, _, data)) in row.iter().enumerate() {
            for y in 0..th {
                let dst = (((r as u32 * (th + gap) + y) * w + c as u32 * (tw + gap)) * 3) as usize;
                let src = (y * tw * 3) as usize;
                out[dst..dst + (tw * 3) as usize]
                    .copy_from_slice(&data[src..src + (tw * 3) as usize]);
            }
        }
    }
    theme_write_png(path, w, h, &out);
}

#[cfg(feature = "glass")]
fn mean_luma(tile: &(u32, u32, Vec<u8>)) -> f64 {
    let px = tile.2.chunks(3);
    let n = px.len() as f64;
    px.map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64)
        .sum::<f64>()
        / n
}

/// One gallery page (or the clock island, "island") in `appearance` over each background, the
/// wallpaper changed by saving the config, so the shell stays the same one.
#[cfg(feature = "glass")]
fn theme_page_tiles(
    page: &str,
    appearance: &str,
    backgrounds: &[&str],
) -> Vec<(u32, u32, Vec<u8>)> {
    let crop = if page == "island" {
        [340, 0, 600, 160]
    } else {
        [40, 40, 800, 520]
    };
    let config = |bg: &str| {
        let wall = wallpaper(&format!("theme-{page}-{appearance}-{bg}"), |x, y| {
            theme_background(bg, x, y)
        });
        format!(
            "[theme]\nappearance = \"{appearance}\"\n[background]\nimage = \"{}\"\n\
             fit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        )
    };
    let agentwm = Agentwm::start(
        &format!("theme-{page}-{appearance}-{}", backgrounds.len()),
        &config(backgrounds[0]),
    );
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    if page == "island" {
        agentwm.action(&format!("spawn {SHELL} --clock"));
    } else {
        agentwm.action(&format!("spawn {SHELL} --gallery {page} 100,100"));
    }
    let mut tiles = Vec::new();
    for (i, bg) in backgrounds.iter().enumerate() {
        if i > 0 {
            std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config(bg)).unwrap();
        }
        let want = theme_background(bg, 5, 715);
        agentwm.wait_for(|s| close(s.rgb(5, 715), want), "the wallpaper");
        // Long past the probe's easing and the shell's text fade.
        std::thread::sleep(Duration::from_millis(2500));
        tiles.push(theme_crop(&agentwm.screenshot(), crop));
    }
    tiles
}

/// Alt-Tab held open over two windows of each background's colours, in `appearance`.
#[cfg(feature = "glass")]
fn theme_alttab_tile(appearance: &str, bg: &str) -> (u32, u32, Vec<u8>) {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    let agentwm = Agentwm::start(
        &format!("theme-alttab-{appearance}-{bg}"),
        &format!(
            "[theme]\nappearance = \"{appearance}\"\n[animations]\nenabled = false\n\
             [input.keyboard]\nlayout = \"us\"\n[decoration.shadow]\noff = true\n"
        ),
    );
    for (app, colour) in ["one", "two"].into_iter().zip(theme_windows(bg)) {
        agentwm.spawn_client(app, colour);
        agentwm.wait_for_window(app);
    }
    std::thread::sleep(Duration::from_millis(1000));
    agentwm.key(ALT, true);
    agentwm.key(TAB, true);
    agentwm.key(TAB, false);
    std::thread::sleep(Duration::from_millis(2500));
    let tile = theme_crop(&agentwm.screenshot(), [240, 200, 800, 320]);
    agentwm.key(ALT, false);
    tile
}

/// The appearance alone picks light or dark: for each page, the dark appearance comes out
/// darker than the light one over a white page and over a black one alike, and each moves
/// only a little between them where the glass covers the page.
#[cfg(feature = "glass")]
fn theme_assert_order(name: &str, dark: &[(u32, u32, Vec<u8>)], light: &[(u32, u32, Vec<u8>)]) {
    for (i, (d, l)) in dark.iter().zip(light).enumerate() {
        let (d, l) = (mean_luma(d), mean_luma(l));
        eprintln!("{name} background {i}: dark {d:.1} light {l:.1}");
        assert!(
            d + 0.5 < l,
            "{name} background {i}: dark {d:.1} is not darker than light {l:.1}"
        );
    }
}

/// The darkest and lightest luma in `[x, y, w, h]` of a tile.
#[cfg(feature = "glass")]
fn theme_extremes(tile: &(u32, u32, Vec<u8>), [x, y, w, h]: [u32; 4]) -> (f64, f64) {
    let (mut lo, mut hi) = (255.0f64, 0.0f64);
    for j in y..y + h {
        for i in x..x + w {
            let k = ((j * tile.0 + i) * 3) as usize;
            let p = &tile.2[k..k + 3];
            let l = 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
            lo = lo.min(l);
            hi = hi.max(l);
        }
    }
    (lo, hi)
}

/// Words straight on the page (the slide page's clock) and on clear glass (the frost 0 button)
/// take their ink from the page: dark on a white page in the dark appearance, light on a black
/// page in the light one. (Frosted glass keeping the appearance is the next test's.)
#[test]
#[cfg(feature = "glass")]
fn text_on_the_page_and_on_clear_glass_follows_the_page() {
    // In the halved tiles of `theme_page_tiles`: the clock "00:SS", and the "0" button's label.
    let clock = [18, 70, 100, 34];
    let label = [44, 81, 12, 10];
    for (page, region) in [("slide", clock), ("buttons", label)] {
        let dark = theme_page_tiles(page, "dark", &["white"]);
        let (lo, _) = theme_extremes(&dark[0], region);
        eprintln!("{page} dark over white: darkest {lo:.0}");
        assert!(lo < 90.0, "{page}: no dark ink on a white page ({lo:.0})");
        let light = theme_page_tiles(page, "light", &["black"]);
        let (_, hi) = theme_extremes(&light[0], region);
        eprintln!("{page} light over black: lightest {hi:.0}");
        assert!(hi > 170.0, "{page}: no light ink on a black page ({hi:.0})");
    }
}

/// A few pages and Alt-Tab over a white and a black page, in both appearances.
#[test]
#[cfg(feature = "glass")]
fn the_appearance_not_the_page_picks_light_or_dark() {
    let bgs = ["white", "black"];
    let pages = ["buttons", "cards", "controls", "island"];
    let scenes: Vec<_> = pages
        .into_iter()
        .flat_map(|page| [(page, "dark"), (page, "light")])
        .collect();
    let tiles = side_by_side(4, &scenes, |(page, look)| {
        theme_page_tiles(page, look, &bgs)
    });
    for (page, both) in pages.iter().zip(tiles.chunks(2)) {
        theme_assert_order(page, &both[0], &both[1]);
    }
    let scenes: Vec<_> = bgs
        .into_iter()
        .flat_map(|bg| [("dark", bg), ("light", bg)])
        .collect();
    let tiles = side_by_side(4, &scenes, |(look, bg)| vec![theme_alttab_tile(look, bg)]);
    for (bg, both) in bgs.iter().zip(tiles.chunks(2)) {
        theme_assert_order(&format!("alt-tab {bg}"), &both[0], &both[1]);
    }
}

/// Light cards that open over a white page read that page: their glass is near white, not the
/// grey of a read taken before the page was under them and never taken again.
#[test]
#[cfg(feature = "glass")]
fn glass_reads_the_page_it_opens_over() {
    let tile = theme_page_tiles("cards", "light", &["white"]).remove(0);
    let at = |x: u32, y: u32| {
        let i = ((y * tile.0 + x) * 3) as usize;
        [tile.2[i], tile.2[i + 1], tile.2[i + 2]]
    };
    for (x, y) in [(200, 112), (80, 112), (160, 40)] {
        let p = at(x, y);
        assert!(p.iter().all(|&c| c >= 245), "card at {x},{y} is {p:?}");
    }
}

/// Every gallery page, the clock island and Alt-Tab, in both appearances over five backgrounds:
/// one grid each under target/karsilastirma/l6/theme/ (rows: dark, light; columns: white, light
/// grey, dark grey, black, colourful) and each tile under its tiles/ folder (or
/// `AGENTWM_THEME_OUT`). With `AGENTWM_THEME_REF` (an earlier build's tiles) it prints how far
/// each tile moved where the appearance matches the page.
#[test]
#[ignore]
#[cfg(feature = "glass")]
fn theme_grids() {
    let base = grids_dir("l6/theme");
    let tiles_dir = std::env::var("AGENTWM_THEME_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| base.join("tiles"));
    std::fs::create_dir_all(&tiles_dir).unwrap();
    std::fs::create_dir_all(&base).unwrap();
    let reference = std::env::var("AGENTWM_THEME_REF").ok().map(PathBuf::from);
    let only = std::env::var("AGENTWM_BENCH_PAGES").ok();
    let mut pages: Vec<&str> = BENCH_PAGES.to_vec();
    pages.push("island");
    pages.push("alt-tab");
    let mut report = Vec::new();
    for page in pages {
        if only
            .as_ref()
            .is_some_and(|o| !o.split(',').any(|p| p == page))
        {
            continue;
        }
        let mut rows = Vec::new();
        for appearance in ["dark", "light"] {
            let row: Vec<_> = if page == "alt-tab" {
                THEME_BACKGROUNDS
                    .iter()
                    .map(|bg| theme_alttab_tile(appearance, bg))
                    .collect()
            } else {
                theme_page_tiles(page, appearance, THEME_BACKGROUNDS)
            };
            for (bg, tile) in THEME_BACKGROUNDS.iter().zip(&row) {
                let file = tiles_dir.join(format!("{page}-{appearance}-{bg}.png"));
                theme_write_png(&file, tile.0, tile.1, &tile.2);
                let matches = matches!(
                    (appearance, *bg),
                    ("dark", "black" | "darkgrey") | ("light", "white" | "lightgrey")
                );
                if let Some(r) = reference.as_ref().filter(|_| matches) {
                    let old = r.join(format!("{page}-{appearance}-{bg}.png"));
                    if let Ok(old) = std::fs::File::open(&old) {
                        let mut reader = png::Decoder::new(std::io::BufReader::new(old))
                            .read_info()
                            .unwrap();
                        let mut data = vec![0; reader.output_buffer_size().unwrap()];
                        reader.next_frame(&mut data).unwrap();
                        let (mut most, mut sum) = (0u8, 0u64);
                        for (a, b) in data.iter().zip(&tile.2) {
                            most = most.max(a.abs_diff(*b));
                            sum += a.abs_diff(*b) as u64;
                        }
                        let mean = sum as f64 / tile.2.len() as f64;
                        report.push(format!(
                            "{page} {appearance} over {bg}: max {most} mean {mean:.2}"
                        ));
                    }
                }
            }
            rows.push(row);
        }
        // Pages with little glass may come out alike; a page whose dark row is lighter is noted.
        for (i, (d, l)) in rows[0].iter().zip(&rows[1]).enumerate() {
            let (d, l) = (mean_luma(d), mean_luma(l));
            println!("{page} background {i}: dark {d:.1} light {l:.1}");
            if d > l + 0.5 {
                println!("NOTE {page} background {i}: dark comes out lighter overall");
            }
        }
        theme_grid(&base.join(format!("{page}.png")), &rows);
    }
    for line in report {
        println!("{line}");
    }
}

/// A compositor over `bg` in `appearance`, with the caster's log in its directory.
fn piece_agentwm(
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

fn piece_ask(agentwm: &Agentwm, ticket: Option<u64>) -> Reply {
    agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op: agentwm_ipc::UserOp::Action {
            action: "focus-workspace 3".into(),
        },
        reason: "the user asked me to tidy up".into(),
        ticket,
    })
}

fn piece_crop(shot: &Image, [x, y, w, h]: [u32; 4]) -> (u32, u32, Vec<u8>) {
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for j in y..y + h {
        for i in x..x + w {
            out.extend(shot.rgb(i, j));
        }
    }
    (w, h, out)
}

fn luma(p: [u8; 3]) -> f64 {
    0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64
}

/// The mean brightness of `[x, y, w, h]` of a screenshot.
fn luma_in(shot: &Image, [x, y, w, h]: [u32; 4]) -> f64 {
    let mut sum = 0.0;
    for j in y..y + h {
        for i in x..x + w {
            sum += luma(shot.rgb(i, j));
        }
    }
    sum / (w * h) as f64
}

/// Breaks the config file (the error keeps the old settings and stays on the island); gives
/// the good text back, to fix it with.
fn island_error(agentwm: &Agentwm) -> String {
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    let good = std::fs::read_to_string(&cfg).unwrap();
    std::fs::write(&cfg, format!("{good}\n[layout]\nouter_gap = \"wide\"\n")).unwrap();
    good
}

/// Touches the config file, so a short "reloaded" note comes and goes by itself.
fn island_note(agentwm: &Agentwm) {
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    let mut text = std::fs::read_to_string(&cfg).unwrap();
    text.push_str("\n# touched\n");
    std::fs::write(&cfg, text).unwrap();
}

/// A program sharing the screen from workspace 1, the user on workspace 2.
fn island_cast(agentwm: &Agentwm) {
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
    agentwm.action("focus-workspace 2");
}

fn casts_of(agentwm: &Agentwm) -> usize {
    match agentwm.send(Request::Casts) {
        Reply::Casts { casts } => casts.len(),
        other => panic!("unexpected reply {other:?}"),
    }
}

/// The user's own click at `(x, y)`.
fn user_click(agentwm: &Agentwm, x: f64, y: f64) {
    agentwm.send(Request::PointerMotion { x, y });
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 0x110,
            pressed,
        });
    }
}

fn user_tap(agentwm: &Agentwm, code: u32) {
    agentwm.key(code, true);
    agentwm.key(code, false);
}

/// How many red pixels lie in the band at the top of the screen where the island is.
fn island_red(shot: &Image) -> usize {
    let mut n = 0;
    for y in 8..48 {
        for x in 300..980 {
            n += usize::from(reddish(shot.rgb(x, y)));
        }
    }
    n
}

/// The red pixels of `[x, y, w, h]`.
fn red_in(shot: &Image, [x, y, w, h]: [u32; 4]) -> usize {
    let mut n = 0;
    for j in y..y + h {
        for i in x..x + w {
            n += usize::from(reddish(shot.rgb(i, j)));
        }
    }
    n
}

/// The runs of row `y` that differ from the page `bg`: the island's body and the islands
/// beside it, left to right (runs closer than 3 px are one).
fn island_runs(shot: &Image, y: u32, bg: [u8; 3]) -> Vec<(u32, u32)> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in 200..1080 {
        let p = shot.rgb(x, y);
        if p.iter().zip(bg).all(|(a, b)| a.abs_diff(b) <= 24) {
            continue;
        }
        match runs.last_mut() {
            Some((_, end)) if x - *end <= 3 => *end = x,
            _ => runs.push((x, x)),
        }
    }
    runs
}

/// How wide the island's body is, near its top (above any words), over a page `bg`.
fn island_width(shot: &Image, bg: [u8; 3]) -> u32 {
    island_runs(shot, 13, bg)
        .into_iter()
        .find(|(a, b)| *a <= 640 && *b >= 640)
        .map_or(0, |(a, b)| b - a + 1)
}

/// How far down the island reaches at `x`, over a page `bg`.
fn island_bottom(shot: &Image, x: u32, bg: [u8; 3]) -> u32 {
    (40..700)
        .find(|y| {
            shot.rgb(x, *y)
                .iter()
                .zip(bg)
                .all(|(a, b)| a.abs_diff(b) <= 6)
        })
        .unwrap_or(0)
}

/// The middle of row `i` of the question's list (five rows), from the island's bottom.
fn list_row(bottom: u32, i: u32) -> u32 {
    bottom - 12 - (5 - i) * 36 - (4 - i) * 2 + 18
}

/// The row of the five whose left end, where no words are, stands out most from the others:
/// the highlight (a neutral hover is lighter, the selection is far stronger).
fn highlighted_row(shot: &Image, bottom: u32) -> usize {
    let lumas: Vec<f64> = (0..5)
        .map(|i| luma_in(shot, [446, list_row(bottom, i) - 8, 10, 16]))
        .collect();
    let mut sorted = lumas.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[2];
    (0..5)
        .max_by(|a, b| {
            (lumas[*a] - median)
                .abs()
                .total_cmp(&(lumas[*b] - median).abs())
        })
        .unwrap()
}

/// At rest the island is a small pill: empty with no window, with a short title as small, and
/// a long title cut to its widest.
#[test]
#[cfg(feature = "glass")]
fn the_island_rests_as_a_pill_with_the_focused_windows_title_cut_short() {
    let off = "[animations]\nenabled = false\n";
    let agentwm = piece_agentwm("isl-rest", "dark", "white", off, &[]);
    let width = || {
        std::thread::sleep(Duration::from_millis(400));
        island_width(&agentwm.screenshot(), [255; 3])
    };
    let empty = width();
    assert!((86..=108).contains(&empty), "empty pill {empty} wide");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id short --title Kısa --color ffffff"
    ));
    agentwm.wait_for_window("short");
    let short = width();
    assert!((86..=108).contains(&short), "short title {short} wide");
    let long = "Çok uzun bir pencere başlığı ki hiçbir zaman bitmiyor ve bitmeyecek de";
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id long --title '{long}' --color ffffff"
    ));
    agentwm.wait_for_window("long");
    agentwm.action("set-layout monocle");
    let cut = width();
    assert!((255..=300).contains(&cut), "long title {cut} wide");
}

/// An error grows the island and stays until the user closes it, with Esc or its close
/// button; closed, it waits as a red "!" beside the island, which opens it again when
/// clicked; once the config is fixed the "!" goes.
#[test]
#[cfg(feature = "glass")]
fn an_error_stays_until_closed_and_waits_as_a_red_bang_until_fixed() {
    let off = "[animations]\nenabled = false\n";
    let agentwm = piece_agentwm("isl-err", "dark", "white", off, &[]);
    let white = [255; 3];
    let good = island_error(&agentwm);
    let open = |agentwm: &Agentwm| {
        let shot = agentwm.screenshot();
        island_width(&shot, white) >= 270 && island_red(&shot) > 40
    };
    // The "!" beside a rest pill 100 wide: its middle at 640 - 50 - 10 - 16.
    let bang = |agentwm: &Agentwm| {
        let shot = agentwm.screenshot();
        island_width(&shot, white) < 120 && red_in(&shot, [550, 12, 28, 24]) > 100
    };
    agentwm.wait_for(|_| open(&agentwm), "the error on the island");
    std::thread::sleep(Duration::from_millis(3000));
    assert!(open(&agentwm), "the error stays");

    user_tap(&agentwm, 1);
    agentwm.wait_for(|_| bang(&agentwm), "the error closed into a red \"!\"");
    user_click(&agentwm, 564.0, 24.0);
    agentwm.wait_for(|_| open(&agentwm), "the \"!\" clicked open again");

    // Its close button, at the right end of the island's first line.
    let runs = island_runs(&agentwm.screenshot(), 13, white);
    let (_, right) = runs.last().copied().unwrap();
    user_click(&agentwm, right as f64 - 14.0, 32.0);
    agentwm.wait_for(|_| bang(&agentwm), "the close button closed it");

    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), good).unwrap();
    agentwm.wait_for(
        |shot| island_red(shot) == 0 && red_in(shot, [530, 0, 80, 60]) == 0,
        "the \"!\" gone once fixed",
    );
}

/// An agent's question takes the island and grows it into a list: Hayır, Bir kez, 10 dakika,
/// Bu oturumda, Her zaman, the highlight on Bir kez. The user answers with a click on a row,
/// a number key, Up/Down and Enter, or Esc for no.
#[test]
#[cfg(feature = "glass")]
fn the_question_is_a_list_the_user_answers_by_click_key_or_arrows() {
    let off = "[animations]\nenabled = false\n";
    let agentwm = piece_agentwm("isl-ask", "dark", "white", off, &[]);
    let white = [255; 3];
    let ask = || -> (u64, u32) {
        let Reply::Asked { ticket } = piece_ask(&agentwm, None) else {
            panic!("no question")
        };
        let bottom = wait_for(PATIENCE, || {
            let b = island_bottom(&agentwm.screenshot(), 450, white);
            (b > 200).then_some(b)
        })
        .expect("no list");
        std::thread::sleep(Duration::from_millis(700));
        (ticket, bottom)
    };
    let granted = |ticket| piece_ask(&agentwm, Some(ticket)) == Reply::Ok;
    let gone = || {
        agentwm.wait_for(
            |shot| island_bottom(shot, 640, white) < 60,
            "the list gone back into the island",
        )
    };

    // Esc: no.
    let (ticket, bottom) = ask();
    let shot = agentwm.screenshot();
    assert_eq!(
        highlighted_row(&shot, bottom),
        1,
        "the highlight starts on Bir kez"
    );
    assert!((365..=404).contains(&island_width(&shot, white)));
    user_tap(&agentwm, 1);
    assert!(!granted(ticket), "Esc said no");
    gone();

    // Enter on the highlight: once.
    let (ticket, _) = ask();
    user_tap(&agentwm, 28);
    assert!(granted(ticket), "Enter on Bir kez");

    // Down, then Up twice: the highlight on Hayır; Enter says no.
    let (ticket, bottom) = ask();
    user_tap(&agentwm, 108);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(highlighted_row(&agentwm.screenshot(), bottom), 2);
    user_tap(&agentwm, 103);
    user_tap(&agentwm, 103);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(highlighted_row(&agentwm.screenshot(), bottom), 0);
    user_tap(&agentwm, 28);
    assert!(!granted(ticket), "Enter on Hayır");

    // The user's own pointer: the row under it lights neutral in place of the selection, the
    // highlight goes once the pointer leaves the list, and a key brings the selection back.
    let (ticket, bottom) = ask();
    let lumas = |shot: &Image| -> Vec<f64> {
        (0..5)
            .map(|i| luma_in(shot, [446, list_row(bottom, i) - 8, 10, 16]))
            .collect()
    };
    let start = lumas(&agentwm.screenshot());
    agentwm.send(Request::PointerMotion {
        x: 640.0,
        y: list_row(bottom, 3) as f64,
    });
    std::thread::sleep(Duration::from_millis(300));
    let hovered = lumas(&agentwm.screenshot());
    assert_eq!(highlighted_row(&agentwm.screenshot(), bottom), 3);
    assert!(
        (hovered[1] - hovered[0]).abs() < 2.0 && (start[1] - start[0]).abs() > 3.0,
        "the selection gave way: {start:?} {hovered:?}"
    );
    agentwm.send(Request::PointerMotion { x: 640.0, y: 700.0 });
    std::thread::sleep(Duration::from_millis(300));
    let left = lumas(&agentwm.screenshot());
    assert!(
        left.iter().all(|l| (l - left[0]).abs() < 2.0),
        "no row lit once the pointer left: {left:?}"
    );
    user_tap(&agentwm, 108);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        highlighted_row(&agentwm.screenshot(), bottom),
        4,
        "the key moves on from there"
    );
    user_tap(&agentwm, 1);
    assert!(!granted(ticket));
    gone();

    // A click on Hayır, then on Bir kez.
    let (ticket, bottom) = ask();
    user_click(&agentwm, 640.0, list_row(bottom, 0) as f64);
    assert!(!granted(ticket), "a click on Hayır");
    let (ticket, bottom) = ask();
    user_click(&agentwm, 640.0, list_row(bottom, 1) as f64);
    assert!(granted(ticket), "a click on Bir kez");

    // The number key 1: once.
    let (ticket, _) = ask();
    user_tap(&agentwm, 2);
    assert!(granted(ticket), "the key 1");

    // Down twice and Enter: 10 dakika, so the next ask needs no question.
    let (ticket, _) = ask();
    user_tap(&agentwm, 108);
    user_tap(&agentwm, 108);
    user_tap(&agentwm, 28);
    assert!(granted(ticket), "10 dakika");
    assert_eq!(piece_ask(&agentwm, None), Reply::Ok, "10 minutes allowed");
    gone();
}

/// While a program shares the screen the island widens to a red dot and who shares. When
/// something else needs the island the dot parts into a small island on the right, and melts
/// back once that ends. Neither is in the picture programs get.
#[test]
#[cfg(feature = "glass")]
fn sharing_widens_the_island_and_parts_beside_what_else_needs_it() {
    let off = "[animations]\nenabled = false\n";
    let agentwm = piece_agentwm("isl-share", "dark", "white", off, &[]);
    let white = [255; 3];
    island_cast(&agentwm);
    let merged = |shot: &Image| {
        let runs = island_runs(shot, 13, white);
        runs.len() == 1 && island_width(shot, white) > 200 && island_red(shot) > 20
    };
    agentwm.wait_for(merged, "the island widened with the red dot");
    // A question takes the island; the dot waits on the right, in a circle of its own.
    let Reply::Asked { ticket } = piece_ask(&agentwm, None) else {
        panic!("no question")
    };
    let apart = |shot: &Image| {
        let runs = island_runs(shot, 13, white);
        runs.len() == 2 && {
            let (a, b) = runs[1];
            (16..=40).contains(&(b - a + 1)) && red_in(shot, [a, 16, b - a + 1, 16]) > 20
        }
    };
    agentwm.wait_for(apart, "the dot apart on the right");
    let runs = island_runs(&agentwm.screenshot(), 13, white);
    assert!(runs[1].0 > 840 + 6, "beside the list, not on it: {runs:?}");

    // What programs capture has none of it.
    let out = agentwm.dir.join("shared.ppm");
    agentwm.action(&format!("spawn sh -c 'grim -t ppm {}'", out.display()));
    let (w, _, rgb) = wait_for(PATIENCE, || read_ppm(&out)).expect("grim ran");
    let shared = Image {
        width: w as u32,
        data: rgb
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
    };
    assert!(
        (0..400).all(|y| (300..980).all(|x| close(shared.rgb(x, y), white))),
        "the island is in the shared picture"
    );

    std::thread::sleep(Duration::from_millis(700));
    user_tap(&agentwm, 1);
    assert!(matches!(
        piece_ask(&agentwm, Some(ticket)),
        Reply::Error { .. }
    ));
    agentwm.wait_for(merged, "the dot melted back in once the question went");
    // A note: apart again, and back in once the note goes by itself.
    island_note(&agentwm);
    agentwm.wait_for(apart, "the dot apart beside the note");
    agentwm.wait_for(merged, "the dot back once the note went");
    // The stop key still stops it.
    agentwm.action("stop-casts");
    agentwm.wait_for(
        |shot| island_red(shot) == 0 && island_width(shot, white) < 120,
        "the island back at rest",
    );
}

/// Agent input reaches nothing of the island: neither the agent seat's keys and pointer sent
/// straight, nor the MCP tools click, key, type_text, element_action and wm_action, answer the
/// question or move its highlight, close or open the error, or stop the cast.
#[test]
#[cfg(feature = "glass")]
fn agent_input_cannot_answer_the_island_or_stop_the_share() {
    use agentwm_ipc::SeatEvent;
    use serde_json::json;
    let off = "[animations]\nenabled = false\n";
    let agentwm = piece_agentwm("isl-agent", "dark", "white", off, &[]);
    let white = [255; 3];
    island_cast(&agentwm);
    island_error(&agentwm);
    agentwm.wait_for(
        |shot| island_width(shot, white) >= 270,
        "the error on the island",
    );
    let Reply::Asked { ticket } = piece_ask(&agentwm, None) else {
        panic!("no question")
    };
    let bottom = wait_for(PATIENCE, || {
        let b = island_bottom(&agentwm.screenshot(), 450, white);
        (b > 200).then_some(b)
    })
    .expect("no list");
    std::thread::sleep(Duration::from_millis(700));
    let waiting = || matches!(piece_ask(&agentwm, Some(ticket)), Reply::Asked { .. });
    let unmoved = || highlighted_row(&agentwm.screenshot(), bottom) == 1;
    // The start row is the selection; an agent's pointer over the rows would turn it neutral (a
    // hover) or stronger (a press).
    let start_row = |shot: &Image| luma_in(shot, [446, list_row(bottom, 1) - 8, 10, 16]);
    let lit_at_start = start_row(&agentwm.screenshot());
    let unlit = || (start_row(&agentwm.screenshot()) - lit_at_start).abs() < 3.0;
    // Every row, the "!" on the left, the dot on the right and where the close button is.
    let mut places: Vec<(f64, f64)> = (0..5)
        .map(|i| (640.0, list_row(bottom, i) as f64))
        .collect();
    places.extend([(414.0, 24.0), (866.0, 24.0), (918.0, 32.0), (564.0, 24.0)]);

    let mut events = Vec::new();
    for (x, y) in &places {
        events.push(SeatEvent::Motion { x: *x, y: *y });
        for pressed in [true, false] {
            events.push(SeatEvent::Button {
                button: 0x110,
                pressed,
            });
        }
    }
    for code in [1, 2, 3, 4, 5, 28, 96, 14, 103, 108] {
        for pressed in [true, false] {
            events.push(SeatEvent::Key { code, pressed });
        }
    }
    events.push(SeatEvent::Text { text: "1".into() });
    for keys in [
        vec!["Escape"],
        vec!["Return"],
        vec!["Up"],
        vec!["Down"],
        vec!["Super_L", "Return"],
    ] {
        events.push(SeatEvent::Keys {
            keys: keys.into_iter().map(String::from).collect(),
        });
    }
    for event in events {
        let reply = agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event: event.clone(),
        });
        assert!(waiting(), "{event:?} ({reply:?}) answered the question");
    }
    assert!(unmoved(), "agent keys moved the highlight");
    assert!(unlit(), "agent pointer motion gave a hover or a press");

    let mut mcp = McpClient::start(&agentwm, "claude");
    let mut calls: Vec<(&str, serde_json::Value)> = places
        .iter()
        .map(|(x, y)| ("click", json!({ "x": x, "y": y })))
        .collect();
    for keys in ["1", "4", "esc", "enter", "up", "down", "super+enter"] {
        calls.push(("key", json!({ "keys": keys })));
    }
    calls.extend([
        ("type_text", json!({ "text": "1234\n" })),
        (
            "element_action",
            json!({ "window": 1, "element": "Bir kez" }),
        ),
        ("wm_action", json!({ "action": "stop-casts" })),
    ]);
    for (tool, args) in &calls {
        let _ = mcp.call_raw(tool, args.clone());
        assert!(waiting(), "{tool} {args} answered the question");
        assert_eq!(casts_of(&agentwm), 1, "{tool} {args} stopped the cast");
    }
    assert!(unmoved(), "MCP calls moved the highlight");
    assert!(unlit(), "MCP calls lit a row or the highlight");

    // The user's own key answers it; the error opens on the island, and agents can neither
    // close it nor, closed, open it again.
    user_tap(&agentwm, 2);
    assert_eq!(piece_ask(&agentwm, Some(ticket)), Reply::Ok);
    let open = |agentwm: &Agentwm| island_width(&agentwm.screenshot(), white) >= 270;
    agentwm.wait_for(|_| open(&agentwm), "the error open");
    let runs = island_runs(&agentwm.screenshot(), 13, white);
    let close_x = runs.iter().find(|(a, b)| *a <= 640 && *b >= 640).unwrap().1 as f64 - 14.0;
    let at_close = [
        SeatEvent::Motion {
            x: close_x,
            y: 32.0,
        },
        SeatEvent::Button {
            button: 0x110,
            pressed: true,
        },
        SeatEvent::Button {
            button: 0x110,
            pressed: false,
        },
        SeatEvent::Key {
            code: 1,
            pressed: true,
        },
        SeatEvent::Key {
            code: 1,
            pressed: false,
        },
    ];
    for event in at_close.iter().cloned() {
        agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event,
        });
    }
    let _ = mcp.call_raw("click", json!({ "x": close_x, "y": 32.0 }));
    let _ = mcp.call_raw("key", json!({ "keys": "esc" }));
    std::thread::sleep(Duration::from_millis(300));
    assert!(open(&agentwm), "agent input closed the error");
    user_tap(&agentwm, 1);
    // The "!" beside the island widened for the share: the first run of its top row, red.
    let bang_x = |agentwm: &Agentwm| {
        let shot = agentwm.screenshot();
        let runs = island_runs(&shot, 13, white);
        let (a, b) = *runs.first()?;
        (runs.len() >= 2 && red_in(&shot, [a, 12, b - a + 1, 24]) > 100)
            .then_some((a + b) as f64 / 2.0)
    };
    let bang = |agentwm: &Agentwm| bang_x(agentwm).is_some();
    agentwm.wait_for(|_| bang(&agentwm), "the user's Esc closed it");
    let bx = bang_x(&agentwm).unwrap();
    for event in [
        SeatEvent::Motion { x: bx, y: 24.0 },
        SeatEvent::Button {
            button: 0x110,
            pressed: true,
        },
        SeatEvent::Button {
            button: 0x110,
            pressed: false,
        },
    ] {
        agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event,
        });
    }
    let _ = mcp.call_raw("click", json!({ "x": bx, "y": 24.0 }));
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        bang(&agentwm) && island_runs(&agentwm.screenshot(), 13, white).len() == 2,
        "agent input opened the error"
    );
    assert_eq!(casts_of(&agentwm), 1);
    // Only the user's action stops the cast.
    agentwm.action("stop-casts");
    assert_eq!(casts_of(&agentwm), 0);
}

/// One frame of the island as the headless screen traced it (`island.txt`).
#[derive(Debug, Clone, Copy)]
struct IslandFrame {
    cycle: u64,
    took: f64,
    dt: f64,
    w: f64,
    h: f64,
    alpha: f64,
    left: f64,
    right: f64,
    paints: u64,
}

fn island_frames(dir: &Path) -> Vec<IslandFrame> {
    let text = std::fs::read_to_string(dir.join("island.txt")).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let v: Vec<f64> = l.split(' ').filter_map(|w| w.parse().ok()).collect();
            (v.len() == 10).then(|| IslandFrame {
                cycle: v[0] as u64,
                took: v[2],
                dt: v[3],
                w: v[4],
                h: v[5],
                alpha: v[6],
                left: v[7],
                right: v[8],
                paints: v[9] as u64,
            })
        })
        .collect()
}

/// The frames of the next motion of the island: what `act` set off, until it rests again.
/// Rest is counted in refreshes, not in time: a busy machine draws them more slowly.
fn island_motion(dir: &Path, act: impl FnOnce()) -> Vec<IslandFrame> {
    const REST: u64 = 86;
    let from = island_frames(dir).len();
    act();
    wait_for(Duration::from_secs(120), || {
        // Read before the island's frames, so a motion that goes on is never taken for rest.
        let refreshes = std::fs::read_to_string(dir.join("glass-HEADLESS-1.txt")).ok()?;
        let (complete, _) = refreshes.rsplit_once('\n')?;
        let now: u64 = complete.lines().last()?.split(' ').next()?.parse().ok()?;
        let frames = island_frames(dir).split_off(from);
        (now > frames.last()?.cycle + REST).then_some(frames)
    })
    .expect("the island never moved and came to rest")
}

/// On a stepped 144 Hz clock every motion of the island moves by exactly one refresh a frame
/// on every refresh, paints on the CPU only when its content changes (never while it morphs
/// nor at rest), and comes to rest. Each motion is saved as a contact sheet under
/// target/karsilastirma/l6/island/frames/: a note growing and shrinking back, an error closing
/// into the "!" and the "!" melting back, a question opening, and the share dot parting and
/// melting back.
#[test]
#[cfg(feature = "glass")]
fn the_island_moves_on_every_refresh_and_rests_without_painting() {
    const REFRESH: f64 = 1000.0 / 144.0;
    let out =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/l6/island/frames");
    std::fs::create_dir_all(&out).unwrap();
    // Four stories, each on a screen of its own.
    let scene = |part: &&str| {
        let name = format!("isl-pace-{part}");
        let dir = std::env::temp_dir().join(format!("agentwm-{name}-trace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let agentwm = piece_agentwm(
            &name,
            "dark",
            "colourful",
            "",
            &[
                ("AGENTWM_HEADLESS_HZ", "144"),
                ("AGENTWM_HEADLESS_STEPPED", "1"),
                ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
                ("AGENTWM_HEADLESS_DUMP", "1"),
            ],
        );
        std::thread::sleep(Duration::from_millis(1000));
        let check = |name: &str, frames: &[IslandFrame], region: [u32; 4]| {
            let moving: Vec<_> = frames.iter().filter(|f| f.dt > 0.0).collect();
            eprintln!(
                "{name}: {} frames, paints {:?}, took mean {:.2} ms max {:.2} ms",
                moving.len(),
                frames
                    .iter()
                    .map(|f| f.paints)
                    .collect::<std::collections::BTreeSet<_>>(),
                moving.iter().map(|f| f.took).sum::<f64>() / moving.len().max(1) as f64,
                moving.iter().map(|f| f.took).fold(0.0, f64::max),
            );
            assert!(moving.len() > 10, "{name}: {} frames", moving.len());
            for f in &moving {
                assert!(
                    (f.dt - REFRESH).abs() < 0.05,
                    "{name}: moved by {:.3} ms",
                    f.dt
                );
            }
            // (A long gap is the island resting between two motions.)
            for w in moving.windows(2).filter(|w| w[1].cycle < w[0].cycle + 50) {
                assert_eq!(
                    w[1].cycle,
                    w[0].cycle + 1,
                    "{name}: a refresh without a frame"
                );
            }
            let last = frames.last().unwrap();
            assert!(last.alpha > 0.999, "{name}: rests half shown: {last:?}");
            // Painted only on the frame its content changed (the error that is fixed is
            // followed by the note that it reloaded): the morph moves pictures, it paints nothing.
            let changes = 1 + u64::from(name == "error-fixed");
            let painted: std::collections::BTreeSet<_> = frames.iter().map(|f| f.paints).collect();
            assert!(
                painted.len() as u64 <= changes,
                "{name}: painted again while it moved: {painted:?}"
            );
            piece_sheet(
                &dir,
                &frames.iter().map(|f| f.cycle).collect::<Vec<_>>(),
                region,
                &out.join(format!("{name}.png")),
            );
        };
        let wide = [340, 0, 600, 100];

        match *part {
            "note" => {
                // A note grows the island and it shrinks back by itself.
                let grow = island_motion(&dir, || island_note(&agentwm));
                let peak = grow.iter().map(|f| f.w).fold(0.0, f64::max);
                assert!(peak > 200.0, "the note grew it to {peak}");
                let mut grow = grow;
                if grow.last().unwrap().w > 110.0 {
                    grow.extend(island_motion(&dir, || {}));
                }
                let rest = grow.last().unwrap();
                assert!(rest.w < 110.0 && rest.h < 33.0, "back at rest: {rest:?}");
                check("note-grow-shrink", &grow, wide);
            }
            "error" => {
                // An error, closed with Esc: the "!" parts on the left as a droplet.
                let mut good = String::new();
                let open = island_motion(&dir, || good = island_error(&agentwm));
                check("error-open", &open, wide);
                let split = island_motion(&dir, || user_tap(&agentwm, 1));
                let end = split.last().unwrap();
                assert!(end.left > 0.999, "the \"!\" apart: {end:?}");
                assert!(
                    split
                        .windows(2)
                        .any(|w| w[0].left < 0.5 && w[1].left >= 0.5),
                    "it parts over the motion"
                );
                check("bang-split", &split, [340, 0, 600, 100]);
                // Clicked, it melts back as the error opens again.
                // Held for some refreshes: the press alone paints nothing more.
                let merge = island_motion(&dir, || {
                    agentwm.send(Request::PointerMotion { x: 564.0, y: 24.0 });
                    for pressed in [true, false] {
                        agentwm.send(Request::PointerButton {
                            button: 0x110,
                            pressed,
                        });
                        std::thread::sleep(Duration::from_millis(100));
                    }
                });
                assert!(merge.last().unwrap().left < 0.002, "the \"!\" melted in");
                check("bang-merge", &merge, wide);

                // Fixed: the error goes and the note that it reloaded comes.
                let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
                let fixed = island_motion(&dir, || std::fs::write(&cfg, &good).unwrap());
                check("error-fixed", &fixed, wide);
                if fixed.last().unwrap().w > 110.0 {
                    let _ = island_motion(&dir, || {});
                }
            }
            "question" => {
                // A question opens the list downward.
                let mut ticket = 0;
                let ask = island_motion(&dir, || {
                    if let Reply::Asked { ticket: t } = piece_ask(&agentwm, None) {
                        ticket = t;
                    }
                });
                assert!(ask.last().unwrap().h > 250.0, "the list opened");
                check("question-open", &ask, [300, 0, 680, 340]);
                let answer = island_motion(&dir, || {
                    std::thread::sleep(Duration::from_millis(700));
                    user_tap(&agentwm, 1);
                });
                assert!(matches!(
                    piece_ask(&agentwm, Some(ticket)),
                    Reply::Error { .. }
                ));
                check("question-close", &answer, [300, 0, 680, 340]);
            }
            _ => {
                // Sharing: the island widens, and the dot parts beside a note and melts back.
                // (Casting changes workspaces and so the title too: only its sheet is kept.)
                let share = island_motion(&dir, || island_cast(&agentwm));
                piece_sheet(
                    &dir,
                    &share.iter().map(|f| f.cycle).collect::<Vec<_>>(),
                    wide,
                    &out.join("share-widen.png"),
                );
                std::thread::sleep(Duration::from_millis(1500));
                let part = island_motion(&dir, || island_note(&agentwm));
                assert!(
                    part.iter().any(|f| f.right > 0.999),
                    "the dot parted beside the note"
                );
                let mut both = part.clone();
                if both.last().unwrap().right > 0.002 {
                    both.extend(island_motion(&dir, || {}));
                }
                assert!(both.last().unwrap().right < 0.002, "the dot melted back");
                piece_sheet(
                    &dir,
                    &both.iter().map(|f| f.cycle).collect::<Vec<_>>(),
                    wide,
                    &out.join("share-split-merge.png"),
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    };
    side_by_side(4, &["note", "error", "question", "share"], scene);
}

/// Every second of the dumped frames `cycles`, cropped to `region`, in rows of six.
fn piece_sheet(dir: &Path, cycles: &[u64], [x, y, w, h]: [u32; 4], path: &Path) {
    let picked: Vec<u64> = cycles.iter().step_by(2).copied().collect();
    let cols = 6u32;
    let rows = (picked.len() as u32).div_ceil(cols).max(1);
    let (tw, th) = (w / 2, h / 2);
    let mut sheet = image::RgbaImage::from_pixel(
        cols * (tw + 4),
        rows * (th + 4),
        image::Rgba([128, 128, 128, 255]),
    );
    for (i, cycle) in picked.iter().enumerate() {
        let Ok(full) = image::open(dir.join(format!("p{cycle:06}.png"))) else {
            continue;
        };
        let tile = image::imageops::resize(
            &image::imageops::crop_imm(&full.to_rgba8(), x, y, w, h).to_image(),
            tw,
            th,
            image::imageops::FilterType::Triangle,
        );
        let (c, r) = (i as u32 % cols, i as u32 / cols);
        image::imageops::replace(
            &mut sheet,
            &tile,
            (c * (tw + 4)) as i64,
            (r * (th + 4)) as i64,
        );
    }
    sheet.save(path).unwrap();
}

/// Each state of the island in both appearances over five pages: one grid each under
/// target/karsilastirma/l6/island/ (rows: dark, light; columns: white, light grey, dark grey,
/// black, colourful).
#[test]
#[ignore]
#[cfg(feature = "glass")]
fn island_grids() {
    let base = grids_dir("l6/island");
    std::fs::create_dir_all(&base).unwrap();
    let states = [
        "rest",
        "note",
        "error",
        "bang",
        "question",
        "share",
        "share-beside",
    ];
    for (n, state) in states.iter().enumerate() {
        let region = match *state {
            "question" | "share-beside" => [300, 0, 680, 340],
            _ => [300, 0, 680, 110],
        };
        let rows: Vec<Vec<_>> = ["dark", "light"]
            .iter()
            .map(|appearance| {
                THEME_BACKGROUNDS
                    .iter()
                    .enumerate()
                    .map(|(i, bg)| {
                        let off = "[animations]\nenabled = false\n";
                        let name = format!("isg{n}{}{i}", &appearance[..1]);
                        let agentwm = piece_agentwm(&name, appearance, bg, off, &[]);
                        match *state {
                            "note" => island_note(&agentwm),
                            "error" => drop(island_error(&agentwm)),
                            "bang" => {
                                drop(island_error(&agentwm));
                                std::thread::sleep(Duration::from_millis(800));
                                user_tap(&agentwm, 1);
                            }
                            "question" => drop(piece_ask(&agentwm, None)),
                            "share" => island_cast(&agentwm),
                            "share-beside" => {
                                island_cast(&agentwm);
                                drop(piece_ask(&agentwm, None));
                            }
                            _ => {}
                        }
                        // Past the glass's first reads; a note is still up.
                        std::thread::sleep(Duration::from_millis(900));
                        piece_crop(&agentwm.screenshot(), region)
                    })
                    .collect()
            })
            .collect();
        theme_grid(&base.join(format!("{state}.png")), &rows);
    }
}
/// The glass copies and probe reads the headless screen counted so far (`glass-*.txt` in the
/// trace directory): `(cycle, copies, reads)` of the last frame drawn.
fn glass_counts(dir: &Path) -> Option<(u64, u64, u64)> {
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
fn glass_cost_agentwm(name: &str, dir: &Path, far: bool, cast: bool) -> Agentwm {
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

/// Resting glass is not copied again, nor read, while only a region far from it changes; with
/// a window changing under it, it is copied as often as it is drawn but read at most every
/// 100 ms.
#[test]
#[cfg(feature = "glass")]
fn resting_glass_is_copied_only_when_what_is_under_it_changes() {
    let dir = std::env::temp_dir().join(format!("agentwm-glass-copies-{}", std::process::id()));
    let agentwm = glass_cost_agentwm("glass-copies", &dir, true, false);
    std::thread::sleep(Duration::from_millis(2500));
    let (c0, copies0, reads0) = glass_counts(&dir).expect("no trace");
    std::thread::sleep(Duration::from_millis(1000));
    let (c1, copies1, reads1) = glass_counts(&dir).expect("no trace");
    eprintln!(
        "far away: {} frames, {} copies, {} reads",
        c1 - c0,
        copies1 - copies0,
        reads1 - reads0
    );
    assert!(
        c1 - c0 > 60,
        "the moving window drew only {} frames",
        c1 - c0
    );
    assert_eq!(copies1, copies0, "resting glass was copied again");
    assert_eq!(reads1, reads0, "resting glass was read again");
    // Now the moving window alone, under the glass.
    agentwm.action("set-layout monocle");
    std::thread::sleep(Duration::from_millis(1500));
    let (c0, copies0, reads0) = glass_counts(&dir).unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    let (c1, copies1, reads1) = glass_counts(&dir).unwrap();
    eprintln!(
        "under it: {} frames, {} copies, {} reads",
        c1 - c0,
        copies1 - copies0,
        reads1 - reads0
    );
    // Copied each time the window under it drew anew (as often as a loaded machine lets it).
    assert!(copies1 - copies0 >= 20, "not copied as it changed");
    assert!(reads1 > reads0, "never read what changed under it");
    assert!(
        reads1 - reads0 <= 12,
        "{} reads in a second",
        reads1 - reads0
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// What frames cost with glass resting, with a window animating far from it and under it, and
/// with the shell's glass: `cargo test --test headless glass_cost -- --ignored --nocapture`.
#[test]
#[ignore]
#[cfg(feature = "glass")]
fn glass_cost() {
    let dir = std::env::temp_dir().join(format!("agentwm-glass-cost-{}", std::process::id()));
    let stats = |agentwm: &Agentwm, what: &str| {
        std::thread::sleep(Duration::from_millis(1500));
        let before = glass_counts(&dir).unwrap_or_default();
        agentwm.send(Request::FrameStats { start: true });
        std::thread::sleep(Duration::from_millis(2000));
        let Reply::FrameStats { screens } = agentwm.send(Request::FrameStats { start: false })
        else {
            panic!("no stats");
        };
        let after = glass_counts(&dir).unwrap_or_default();
        for s in screens {
            println!(
                "{what}: {} frames, draw mean {:.3} ms p95 {:.3} ms max {:.3} ms; \
                 {} glass copies, {} probe reads",
                s.frames,
                s.draw_ms_mean,
                s.draw_ms_p95,
                s.draw_ms_max,
                after.1 - before.1,
                after.2 - before.2
            );
        }
    };
    let agentwm = glass_cost_agentwm("glass-cost", &dir, true, false);
    stats(&agentwm, "notice resting, window animating far from it");
    agentwm.action("set-layout monocle");
    stats(&agentwm, "notice resting, window animating under it");
    let _ = piece_ask(&agentwm, None);
    stats(
        &agentwm,
        "question and notice resting, window animating under them",
    );
    agentwm.action("close-window");
    stats(&agentwm, "question and notice resting, nothing moving");
    drop(agentwm);
    let shell = glass_cost_agentwm("glass-cost-shell", &dir, false, true);
    shell.action(&format!("spawn {SHELL} --clock"));
    stats(
        &shell,
        "screen shared and shell glass, window animating under them",
    );
    drop(shell);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The shell's gallery Island page (`--gallery island 100,100`), and its log.
#[cfg(feature = "glass")]
struct IslandPage {
    agentwm: Agentwm,
    log: PathBuf,
}

#[cfg(feature = "glass")]
impl IslandPage {
    fn open(agentwm: Agentwm) -> IslandPage {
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

    fn lines(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn drawn(&self) -> usize {
        self.lines()
            .iter()
            .filter(|l| l.starts_with("drawn"))
            .count()
    }

    fn line(&self) -> Option<String> {
        self.lines()
            .into_iter()
            .rev()
            .find(|l| l.starts_with("island "))
    }

    /// The values of `key=` in the last line, as numbers.
    fn nums(line: &str, key: &str) -> Option<Vec<f32>> {
        line.split(' ')
            .find_map(|w| w.strip_prefix(&format!("{key}=")))
            .map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect())
    }

    fn now(&self, key: &str) -> Option<Vec<f32>> {
        Self::nums(&self.line()?, key)
    }

    fn said(&self) -> String {
        self.line()
            .and_then(|l| {
                l.split(' ')
                    .find_map(|w| w.strip_prefix("said="))
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }

    /// A rect `[x, y, w, h]` from the log on the screen.
    fn screen(&self, r: &[f32]) -> [f64; 4] {
        let o = self.now("origin").unwrap();
        [
            (r[0] - o[0] + 100.0) as f64,
            (r[1] - o[1] + 100.0) as f64,
            r[2] as f64,
            r[3] as f64,
        ]
    }

    /// The rect of glass `id`, or of islet or row `key=id:…`, on the screen.
    fn rect_of(&self, key: &str, id: u32) -> Option<[f64; 4]> {
        let line = self.line()?;
        let r: Vec<f32> = line.split(' ').find_map(|w| {
            let v = w.strip_prefix(&format!("{key}={id}:"))?;
            let v = v.rsplit(':').next()?;
            Some(v.split(',').filter_map(|x| x.parse().ok()).collect())
        })?;
        Some(self.screen(&r))
    }

    fn islet(&self, id: u32) -> Option<f32> {
        Self::part(&self.line()?, id)
    }

    fn part(line: &str, id: u32) -> Option<f32> {
        line.split(' ').find_map(|w| {
            let v = w.strip_prefix(&format!("islet={id}:"))?;
            v.split(':').next()?.parse().ok()
        })
    }

    fn body(&self) -> [f64; 4] {
        self.screen(&self.now("body").unwrap())
    }

    fn point(&self, at: (f64, f64)) {
        self.agentwm
            .send(Request::PointerMotion { x: at.0, y: at.1 });
    }

    fn click(&self, at: (f64, f64)) {
        self.point(at);
        std::thread::sleep(Duration::from_millis(150));
        shots_click(&self.agentwm);
    }

    fn click_glass(&self, id: u32) {
        let r = self
            .rect_of("glass", id)
            .unwrap_or_else(|| panic!("no glass {id}"));
        self.click(centre_of(r));
    }

    fn until(&self, what: &str, ok: impl Fn(&IslandPage) -> bool) {
        wait_for(PATIENCE, || ok(self).then_some(()))
            .unwrap_or_else(|| panic!("never: {what}; last: {:?}", self.line()));
    }

    /// Waits until nothing moves: the shell says its last frame ends every motion, and no
    /// other follows for a while.
    fn rest(&self) {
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
    fn parts(&self, from: usize, id: u32) -> Vec<Option<f32>> {
        self.lines()[from..]
            .iter()
            .filter(|l| l.starts_with("island "))
            .map(|l| Self::part(l, id))
            .collect()
    }
}

#[cfg(feature = "glass")]
fn centre_of(r: [f64; 4]) -> (f64, f64) {
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// How much two screenshots differ inside `[x, y, w, h]`.
#[cfg(feature = "glass")]
fn shot_diff(a: &Image, b: &Image, r: [f64; 4]) -> u64 {
    let mut sum = 0u64;
    for y in r[1] as u32..(r[1] + r[3]) as u32 {
        for x in r[0] as u32..(r[0] + r[2]) as u32 {
            let (p, q) = (a.rgb(x, y), b.rgb(x, y));
            sum += (0..3).map(|k| p[k].abs_diff(q[k]) as u64).sum::<u64>();
        }
    }
    sum
}

/// The gallery's Island page: at rest it is the kit's button (its rim light follows the
/// pointer, a press lights it), it grows into a message with a close button and a Select list
/// answered by pointer and keys, it buds a red "!" islet and a share islet that part and melt
/// back, and it rests without drawing.
#[test]
#[cfg(feature = "glass")]
fn the_island_page_is_a_button_that_grows_lists_and_buds_islets() {
    const DOWN: u32 = 108;
    const ENTER: u32 = 28;
    const ESC: u32 = 1;
    const ONE: u32 = 2;
    let agentwm = piece_agentwm("islp", "dark", "lightgrey", "", &[]);
    let page = IslandPage::open(agentwm);
    page.rest();
    let rested = page.drawn();
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(page.drawn(), rested, "drawn at rest");
    // Rest: a pill 32 px high, the kit's button under the pointer.
    let rest = page.body();
    assert_eq!(rest[3], 32.0);
    page.point((rest[0] + 12.0, rest[1] + 16.0));
    page.until("hover", |p| p.now("feel").unwrap()[0] > 0.5);
    page.rest();
    let shot_left = page.agentwm.screenshot();
    page.point((rest[0] + rest[2] - 12.0, rest[1] + 16.0));
    let around = [rest[0] - 4.0, rest[1] - 4.0, rest[2] + 8.0, rest[3] + 8.0];
    page.agentwm.wait_for(
        |s| shot_diff(&shot_left, s, around) > 2000,
        "the rim light following the pointer",
    );
    page.rest();
    let shot_right = page.agentwm.screenshot();
    assert!(
        shot_diff(&shot_left, &shot_right, around) > 2000,
        "the rim light does not follow the pointer"
    );
    page.agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    page.until("the press light", |p| {
        let f = p.now("feel").unwrap();
        f[1] > 0.2 && f[2] > 0.3
    });
    page.agentwm.wait_for(
        |s| shot_diff(&shot_right, s, around) > 2000,
        "the press glow",
    );
    page.agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    page.until("the click", |p| p.said() == "island_pressed");
    // A message with a flat close button (no glass on glass) of its own.
    page.click_glass(601);
    page.until("grown", |p| {
        p.body()[2] > rest[2] + 30.0 && p.rect_of("icon", 620).is_some()
    });
    page.rest();
    let close = page.rect_of("icon", 620).unwrap();
    let grown = page.body();
    assert!(close[0] + close[2] <= grown[0] + grown[2] && close[0] >= grown[0]);
    page.point(centre_of(close));
    page.until("the close button's hover", |p| {
        p.line().unwrap().contains(" close=true,false")
            && p.now("feel").is_some_and(|f| f.iter().all(|&v| v == 0.0))
    });
    page.click(centre_of(close));
    page.until("back to rest", |p| (p.body()[2] - rest[2]).abs() < 0.5);
    // The list: hover a row, click it.
    page.click_glass(602);
    page.until("rows", |p| p.rect_of("row", 3).is_some());
    page.rest();
    assert!(
        page.line().unwrap().contains(" hl=1"),
        "starts on the second row"
    );
    let row = page.rect_of("row", 2).unwrap();
    page.point(centre_of(row));
    page.until("row hover", |p| p.line().unwrap().contains(" hl=2"));
    page.click(centre_of(row));
    page.until("chosen by click", |p| p.said() == "chose_For_10_minutes");
    page.until("the list closed", |p| p.rect_of("row", 0).is_none());
    // By keys: arrows and Enter, a number, Escape.
    for (keys, want) in [
        (&[DOWN, DOWN, ENTER][..], "chose_Always"),
        (&[ONE][..], "chose_Deny"),
        (&[ESC][..], "dismissed"),
    ] {
        page.click_glass(602);
        page.until("rows", |p| p.rect_of("row", 3).is_some());
        page.point((5.0, 700.0));
        page.rest();
        for &k in keys {
            page.agentwm.key(k, true);
            page.agentwm.key(k, false);
            std::thread::sleep(Duration::from_millis(60));
        }
        page.until(want, |p| p.said() == want);
    }
    // The "!" islet parts off on the left and the share islet on the right.
    let from = page.lines().len();
    page.click_glass(603);
    page.until("the ! islet apart", |p| p.islet(610) == Some(1.0));
    let parts = page.parts(from, 610);
    assert!(
        parts.iter().flatten().any(|&s| s > 0.05 && s < 0.95),
        "it jumped apart: {parts:?}"
    );
    let bang = page.rect_of("islet", 610).unwrap();
    assert!(bang[0] + bang[2] <= page.body()[0]);
    page.click_glass(604);
    page.until("the share islet", |p| p.islet(611) == Some(1.0));
    let dot = page.rect_of("islet", 611).unwrap();
    assert!(dot[0] >= page.body()[0] + page.body()[2]);
    // Both beside it while it is grown.
    page.click_glass(601);
    page.until("grown with both", |p| {
        p.body()[2] > rest[2] + 30.0 && p.islet(610) == Some(1.0) && p.islet(611) == Some(1.0)
    });
    page.rest();
    let bang = page.rect_of("islet", 610).unwrap();
    // A click on the "!" melts it back in.
    page.point(centre_of(bang));
    page.until("the islet's hover", |p| {
        p.now("feel610").is_some_and(|f| f[0] > 0.5)
    });
    let from = page.lines().len();
    page.click(centre_of(bang));
    page.until("the ! islet melted back", |p| p.islet(610).is_none());
    let back = page.parts(from, 610);
    assert!(
        back.iter().flatten().any(|&s| s > 0.05 && s < 0.95),
        "{back:?}"
    );
    // At rest again: nothing drawn.
    page.point((5.0, 700.0));
    page.rest();
    let rested = page.drawn();
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(page.drawn(), rested, "drawn at rest at the end");
}

/// Puts the Island page in `state` with clicks and the pointer.
#[cfg(feature = "glass")]
fn island_page_state(page: &IslandPage, state: &str) {
    let rest = page.body();
    match state {
        "hover" => page.point((rest[0] + 16.0, rest[1] + 10.0)),
        "press" => {
            page.point((rest[0] + 16.0, rest[1] + 10.0));
            std::thread::sleep(Duration::from_millis(400));
            page.agentwm.send(Request::PointerButton {
                button: 272,
                pressed: true,
            });
        }
        "message" => page.click_glass(601),
        "list" => {
            page.click_glass(602);
            page.until("rows", |p| p.rect_of("row", 3).is_some());
            page.rest();
            page.point(centre_of(page.rect_of("row", 3).unwrap()));
        }
        "islets" => {
            page.click_glass(603);
            page.click_glass(604);
            page.point((5.0, 700.0));
        }
        "islets-grown" => {
            page.click_glass(603);
            page.click_glass(604);
            page.click_glass(601);
            page.point((5.0, 700.0));
        }
        _ => page.point((5.0, 700.0)),
    }
}

/// The Island page in each state in both appearances over five pages: one grid each under
/// target/karsilastirma/l6/island-lib/ (rows: dark, light; columns: white, light grey, dark
/// grey, black, colourful).
#[test]
#[ignore]
#[cfg(feature = "glass")]
fn island_lib_grids() {
    let base = grids_dir("l6/island-lib");
    std::fs::create_dir_all(&base).unwrap();
    let states = [
        "rest",
        "hover",
        "press",
        "message",
        "list",
        "islets",
        "islets-grown",
    ];
    for (n, state) in states.iter().enumerate() {
        let rows: Vec<Vec<_>> = ["dark", "light"]
            .iter()
            .map(|appearance| {
                THEME_BACKGROUNDS
                    .iter()
                    .enumerate()
                    .map(|(i, bg)| {
                        let name = format!("ilg{n}{}{i}", &appearance[..1]);
                        let agentwm = piece_agentwm(&name, appearance, bg, "", &[]);
                        let page = IslandPage::open(agentwm);
                        page.rest();
                        island_page_state(&page, state);
                        std::thread::sleep(Duration::from_millis(1500));
                        piece_crop(&page.agentwm.screenshot(), [90, 84, 660, 260])
                    })
                    .collect()
            })
            .collect();
        theme_grid(&base.join(format!("{state}.png")), &rows);
    }
}

/// Frame by frame on a stepped clock (1/144 s a frame): growing into the message and
/// shrinking back, the "!" islet parting and melting back, hover and press. Sheets under
/// target/karsilastirma/l6/island-lib/frames/, one row of frames per motion.
#[test]
#[ignore]
#[cfg(feature = "glass")]
fn island_lib_frames() {
    let base = grids_dir("l6/island-lib").join("frames");
    std::fs::create_dir_all(&base).unwrap();
    for appearance in ["dark", "light"] {
        let clock =
            std::env::temp_dir().join(format!("agentwm-ilf-{appearance}-{}", std::process::id()));
        std::fs::write(&clock, "0").unwrap();
        let agentwm = piece_agentwm(
            &format!("ilf{}", &appearance[..1]),
            appearance,
            "colourful",
            "",
            &[("AGENTWM_SHELL_CLOCK", clock.to_str().unwrap())],
        );
        let page = IslandPage::open(agentwm);
        let mut t = 0.0f64;
        let mut advance = |dt: f64| {
            t += dt;
            let next = clock.with_extension("next");
            std::fs::write(&next, format!("{t}")).unwrap();
            std::fs::rename(&next, &clock).unwrap();
            std::thread::sleep(Duration::from_millis(120));
        };
        advance(3.0);
        let region = [100, 84, 640, 200];
        let frames = |advance: &mut dyn FnMut(f64), every: u32, n: u32| {
            let mut row = Vec::new();
            for _ in 0..n {
                advance(every as f64 / 144.0);
                row.push(theme_crop(&page.agentwm.screenshot(), region));
            }
            row
        };
        let settle = |advance: &mut dyn FnMut(f64)| advance(3.0);
        let sheet = |name: &str, rows: Vec<Vec<(u32, u32, Vec<u8>)>>| {
            theme_grid(&base.join(format!("{name}-{appearance}.png")), &rows);
        };
        // Grow and shrink: every 3 frames.
        page.click_glass(601);
        let grow = frames(&mut advance, 3, 10);
        settle(&mut advance);
        page.click(centre_of(
            page.rect_of("icon", 620).expect("the close button"),
        ));
        let shrink = frames(&mut advance, 3, 10);
        settle(&mut advance);
        sheet("grow-shrink", vec![grow, shrink]);
        // The "!" parts and melts back: every 4 frames.
        page.click_glass(603);
        let split = frames(&mut advance, 4, 10);
        settle(&mut advance);
        page.click(centre_of(page.rect_of("islet", 610).unwrap()));
        let merge = frames(&mut advance, 4, 10);
        settle(&mut advance);
        sheet("islet-split-merge", vec![split, merge]);
        // Hover, then a press held and let go: every 3 frames.
        let rest = page.body();
        page.point((rest[0] + 16.0, rest[1] + 10.0));
        std::thread::sleep(Duration::from_millis(150));
        let hover = frames(&mut advance, 3, 10);
        page.agentwm.send(Request::PointerButton {
            button: 272,
            pressed: true,
        });
        std::thread::sleep(Duration::from_millis(150));
        let press = frames(&mut advance, 3, 10);
        page.agentwm.send(Request::PointerButton {
            button: 272,
            pressed: false,
        });
        std::thread::sleep(Duration::from_millis(150));
        let release = frames(&mut advance, 3, 10);
        sheet("hover-press", vec![hover, press, release]);
        let _ = std::fs::remove_file(&clock);
    }
}

/// Where a grid test saves its sheets: target/karsilastirma/`default`, or under
/// `AGENTWM_GRIDS_DIR` (by the last part of `default`) to keep earlier sheets for comparison.
fn grids_dir(default: &str) -> PathBuf {
    match std::env::var_os("AGENTWM_GRIDS_DIR") {
        Some(d) => PathBuf::from(d).join(Path::new(default).file_name().unwrap()),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/karsilastirma")
            .join(default),
    }
}
