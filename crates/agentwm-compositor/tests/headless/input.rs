//! Keyboard bindings, mouse dragging, touchpad gestures and pointer locks.

use agentwm_ipc::{Reply, Request};

use crate::measure::close;
use crate::support::{
    Agentwm, BLUE, CLEAR, CLIENT, GREEN, PATIENCE, RED, active_workspace, wait_for,
};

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
fn games_lock_the_pointer_on_the_focused_window_and_read_relative_motion() {
    let agentwm = Agentwm::start("lock", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("game.log");
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    // The pointer rests where the game's window opens: the game locks it once it is on screen,
    // before the mouse has moved over it.
    agentwm.send(Request::PointerMotion { x: 320.0, y: 360.0 });
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id game --color 00ff00 --log-input {} --lock-pointer",
        log.display()
    ));
    agentwm.wait_for_window("game");
    let locked = wait_for(PATIENCE, || read().contains("locked").then_some(()));
    assert!(locked.is_some(), "the lock took hold: {}", read());
    assert!(
        read().contains("seat0 enter"),
        "locked without having entered: {}",
        read()
    );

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
