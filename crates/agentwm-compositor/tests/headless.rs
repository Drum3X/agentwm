//! Runs the real compositor on the headless backend with real Wayland clients, drives it over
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
        let dir = std::env::temp_dir().join(format!("agentwm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("cfg/agentwm")).unwrap();
        std::fs::write(dir.join("cfg/agentwm/config.toml"), config).unwrap();
        let child = Command::new(AGENTWM)
            .args(["--backend", "headless", "--size", sizes])
            .env("XDG_RUNTIME_DIR", &dir)
            .env("XDG_CONFIG_HOME", dir.join("cfg"))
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
            .envs(env.iter().copied())
            .spawn()
            .expect("start agentwm");
        let socket = wait_for(Duration::from_secs(10), || {
            std::fs::read_dir(&dir)
                .ok()?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "sock"))
        })
        .expect("agentwm did not open its IPC socket");
        Agentwm { child, dir, socket }
    }

    fn send(&self, req: Request) -> Reply {
        agentwm_ipc::send(&self.socket, &req).expect("IPC")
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
        if wait_for(Duration::from_secs(10), || {
            (got() == Some(want)).then_some(())
        })
        .is_none()
        {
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
        wait_for(Duration::from_secs(10), || {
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
        if wait_for(Duration::from_secs(10), || {
            ok(&self.screenshot()).then_some(())
        })
        .is_none()
        {
            panic!("never saw {what}");
        }
    }

    /// Waits until the rendered output shows `want` at each point.
    fn wait_for_pixels(&self, want: &[((u32, u32), [u8; 3])]) {
        let ok = wait_for(Duration::from_secs(10), || {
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

fn wait_for<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if start.elapsed() > timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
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
        wait_for(Duration::from_secs(10), || {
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
    wait_for(Duration::from_secs(10), || {
        (agentwm.windows().len() == 2).then_some(())
    })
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
        "mod_key = \"alt\"\n",
        &[
            ("XKB_DEFAULT_LAYOUT", "tr,us"),
            ("XKB_DEFAULT_OPTIONS", "grp:alt_shift_toggle"),
        ],
    );
    const ALT: u32 = 56;
    const SHIFT: u32 = 42;
    const KEY_H: u32 = 35;
    const KEY_S: u32 = 31;
    const KEY_T: u32 = 20;
    for (id, color) in [("red", "ff0000"), ("green", "00ff00")] {
        agentwm.spawn_client(id, color);
        agentwm.wait_for_window(id);
    }
    agentwm.expect_geometry("green", (644, 8, 628, 704));

    agentwm.chord(&[ALT, SHIFT, KEY_H]);
    agentwm.expect_geometry("green", (8, 8, 628, 704));
    agentwm.expect_geometry("red", (644, 8, 628, 704));

    agentwm.chord(&[SHIFT, ALT, KEY_H]);
    agentwm.chord(&[ALT, KEY_T]);
    // Master with the default ratio of 0.55.
    agentwm.expect_geometry("green", (8, 8, 692, 704));
    agentwm.expect_geometry("red", (708, 8, 564, 704));
    agentwm.chord(&[ALT, KEY_S]);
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
    wait_for(Duration::from_secs(5), || {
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
    let wide = wait_for(Duration::from_secs(10), || {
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
    wait_for(Duration::from_secs(10), || {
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

#[test]
fn config_reloads_by_itself_and_errors_show_on_screen() {
    let agentwm = Agentwm::start("hot-reload", "");
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));

    // No reload command: agentwm notices the file changed.
    std::fs::write(&cfg, "[layout]\nouter_gap = 40\n").unwrap();
    agentwm.expect_geometry("red", (40, 40, 596, 640));
    agentwm.wait_for(
        |shot| greenish(shot.rgb(640, 30)),
        "a green 'reloaded' banner",
    );

    // A broken file keeps the old settings and shows the error until it is fixed.
    std::fs::write(&cfg, "[layout]\nouter_gap = \"wide\"\n").unwrap();
    agentwm.wait_for(|shot| reddish(shot.rgb(640, 30)), "a red error banner");
    assert_eq!(
        agentwm.send(Request::Version),
        Reply::Version {
            version: env!("CARGO_PKG_VERSION").into()
        }
    );
    agentwm.expect_geometry("red", (40, 40, 596, 640));
    std::thread::sleep(Duration::from_millis(3000));
    assert!(reddish(agentwm.screenshot().rgb(640, 30)), "errors stay up");

    std::fs::write(&cfg, "[layout]\nouter_gap = 20\n").unwrap();
    agentwm.expect_geometry("red", (20, 20, 616, 680));
    agentwm.wait_for(
        |shot| greenish(shot.rgb(640, 30)),
        "the error replaced by 'reloaded'",
    );
}

#[test]
fn a_broken_config_at_start_falls_back_to_the_defaults() {
    let agentwm = Agentwm::start("broken-start", "[layout]\ngap = [1, 2]\n");
    agentwm.wait_for(|shot| reddish(shot.rgb(640, 30)), "a red error banner");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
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
        wait_for(Duration::from_secs(5), || {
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
    wait_for(Duration::from_secs(5), || {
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
        wait_for(Duration::from_secs(5), || {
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
    wait_for(Duration::from_secs(5), || {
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

/// Workspaces on the user's screens; every test run also has the default agent's screen.
fn without_agents(workspaces: Vec<agentwm_ipc::WorkspaceInfo>) -> Vec<agentwm_ipc::WorkspaceInfo> {
    workspaces
        .into_iter()
        .filter(|w| !w.output.starts_with("AGENT-"))
        .collect()
}
