//! Tiling layouts and how windows are placed in them.

use std::time::Duration;

use agentwm_ipc::{Reply, Request};

use crate::measure::close;
use crate::support::{
    Agentwm, BLUE, CLEAR, CLIENT, GREEN, PATIENCE, RED, active_workspace, wait_for, without_agents,
};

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

    // A slow linear vertical slide, looked at once it is under way: workspace 1 has moved up but
    // not sideways.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        "[animations.workspace_switch]\nstyle = \"slide-vertical\"\nduration_ms = 20000\ncurve = \"linear\"\n",
    )
    .unwrap();
    agentwm.action("reload-config");
    agentwm.action("focus-workspace 2");
    let mut shot = agentwm.screenshot();
    wait_for(PATIENCE, || {
        shot = agentwm.screenshot();
        close(shot.rgb(320, 650), CLEAR).then_some(())
    })
    .expect("red never moved up");
    assert!(
        close(shot.rgb(320, 100), RED),
        "red still covers the top, so it did not go sideways"
    );
    assert!(close(shot.rgb(320, 650), CLEAR), "red has moved up");
}
