//! Screens and their workspaces.

use agentwm_ipc::{Reply, Request, SwipePhase};

use crate::measure::close;
use crate::support::{
    Agentwm, CLEAR, GREEN, Image, NO_ISLAND, PATIENCE, RED, active_workspace, outputs, wait_for,
    without_agents,
};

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

/// Rings, shadows and rounded corners that look the same with and without the focus, so a
/// workspace at rest can be compared with itself while it slides.
const DECORATED: &str = "[decoration]\ncorner_radius = 12\n\
    [decoration.border]\nwidth = 3\nactive = \"#ffcc00\"\ninactive = \"#ffcc00\"\n\
    [decoration.shadow]\nsoftness = 30\ncolor = \"#000000a0\"\ninactive_color = \"#000000a0\"\n";

/// What a workspace holds: one window over its whole width, or a wide one with a popup beside a
/// focused half one and scrolled half out of view.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    Wide,
    Fullscreen,
    OutLeft,
    OutRight,
}

fn fill_workspace(agentwm: &Agentwm, number: usize, holds: Holds) {
    agentwm.action(&format!("focus-workspace {number}"));
    let app = |name: &str| format!("{name}{number}");
    let wide = |color: &str, popup: &str| {
        let name = app("wide");
        agentwm.action(&format!(
            "spawn {} --app-id {name} --color {color}{popup}",
            crate::support::CLIENT
        ));
        agentwm.wait_for_window(&name);
    };
    let half = || {
        agentwm.spawn_client(&app("half"), "0000ff");
        agentwm.wait_for_window(&app("half"));
    };
    let place = |name: &str, x| agentwm.expect_geometry(&app(name), x);
    match holds {
        Holds::Wide => {
            wide("ff0000", "");
            agentwm.action("toggle-full-width");
            place("wide", (8, 8, 1264, 704));
        }
        Holds::Fullscreen => {
            wide("ff0000", "");
            agentwm.action("toggle-fullscreen");
            place("wide", (0, 0, 1280, 720));
        }
        Holds::OutLeft => {
            wide("00ff00", " --popup ff00ff");
            agentwm.action("toggle-full-width");
            half();
            place("half", (644, 8, 628, 704));
            place("wide", (-628, 8, 1264, 704));
        }
        Holds::OutRight => {
            half();
            wide("00ff00", " --popup ff00ff");
            agentwm.action("toggle-full-width");
            agentwm.action("focus-first");
            place("half", (8, 8, 628, 704));
            place("wide", (644, 8, 1264, 704));
        }
    }
}

/// How many pixels of `got` differ from the first workspace's picture at rest moved out by
/// `gone` pixels with the second's right behind it; only those of `only` (1 or 2) if given.
fn differing(
    got: &Image,
    [first, second]: [&Image; 2],
    gone: u32,
    vertical: bool,
    only: Option<usize>,
) -> usize {
    let (w, h) = (got.width, got.data.len() as u32 / 4 / got.width);
    let size = if vertical { h } else { w };
    let mut count = 0;
    for y in 0..h {
        for x in 0..w {
            let at = if vertical { y } else { x };
            let (number, rest, from) = if at < size - gone {
                (1, first, at + gone)
            } else {
                (2, second, at + gone - size)
            };
            let want = if vertical {
                rest.rgb(x, from)
            } else {
                rest.rgb(from, y)
            };
            let off = got
                .rgb(x, y)
                .iter()
                .zip(want)
                .any(|(a, b)| a.abs_diff(b) > 3);
            count += usize::from(off && only.is_none_or(|n| n == number));
        }
    }
    count
}

fn swipe(agentwm: &Agentwm, phase: SwipePhase, dx: f64, time: u64) {
    let reply = agentwm.send(Request::Swipe {
        phase,
        fingers: 4,
        dx,
        dy: 0.0,
        time_us: time * 20_000,
    });
    assert_eq!(reply, Reply::Ok);
}

/// Waits for the picture `ok` says is right; a wrong one is saved.
fn expect_picture(agentwm: &Agentwm, what: &str, off: impl Fn(&Image) -> usize) {
    if wait_for(PATIENCE / 6, || {
        (off(&agentwm.screenshot()) == 0).then_some(())
    })
    .is_none()
    {
        let got = agentwm.screenshot();
        let n = off(&got);
        let path = save(&got, what);
        panic!("{what}: {n} pixels are not their own workspace's ({path})");
    }
}

/// Saves a picture under target/karsilastirma/d4/.
fn save(shot: &Image, name: &str) -> String {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/d4");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.png"));
    let height = shot.data.len() as u32 / 4 / shot.width;
    image::RgbaImage::from_raw(shot.width, height, shot.data.clone())
        .unwrap()
        .save(&path)
        .unwrap();
    path.display().to_string()
}

/// Every pixel of a held swipe is that of the workspace whose screen area it lies in, as it is
/// at rest: nothing scrolled out of view on one shows over the other. In both directions, drawn
/// whole (as screenshots and screen shares are) and only where it changed (as a screen is).
#[test]
fn a_swiped_workspace_stays_within_its_own_screen() {
    use Holds::*;
    let scenes = [
        ("out-left", Wide, OutLeft, false, "1"),
        ("out-left-whole", Wide, OutLeft, false, ""),
        ("out-right", OutRight, Wide, false, "1"),
        ("fullscreen", Fullscreen, OutLeft, false, "1"),
        ("vertical", Wide, OutLeft, true, "1"),
        ("vertical-out-right", OutRight, Wide, true, ""),
    ];
    crate::support::side_by_side(2, &scenes, |&(name, one, two, vertical, damage)| {
        let style = if vertical { "slide-vertical" } else { "slide" };
        let agentwm = Agentwm::start_with_env(
            &format!("cut-{name}"),
            &format!("[animations.workspace_switch]\nstyle = \"{style}\"\n{DECORATED}"),
            &[NO_ISLAND[0], ("AGENTWM_HEADLESS_DAMAGE", damage)],
        );
        fill_workspace(&agentwm, 1, one);
        fill_workspace(&agentwm, 2, two);
        let second = agentwm.still();
        agentwm.action("focus-workspace 1");
        let first = agentwm.still();
        let size = if vertical { 720 } else { 1280 };
        let rest = [&first, &second];
        // To the second workspace, and from there back to the first.
        for (dx, from, to) in [(-10.0, 1, 2), (10.0, 2, 1)] {
            assert_eq!(active_workspace(&agentwm), from);
            swipe(&agentwm, SwipePhase::Begin, 0.0, 0);
            for t in 1..=27 {
                swipe(&agentwm, SwipePhase::Update, dx, t);
                if t % 9 == 0 {
                    let part = size * t as u32 / 30;
                    let gone = if to == 2 { part } else { size - part };
                    let what = format!("{name}-to-{to}-{}", t * 10 / 3);
                    expect_picture(&agentwm, &what, |shot| {
                        differing(shot, rest, gone, vertical, None)
                    });
                }
            }
            swipe(&agentwm, SwipePhase::End, 0.0, 28);
            let after = agentwm.still();
            let off = differing(&after, [rest[to - 1]; 2], 0, false, None);
            assert_eq!(off, 0, "{name}: workspace {to} after the switch");
        }
    });
}

/// The same for the animation the keys start, at moments of a stepped clock.
#[test]
fn a_workspace_switched_by_key_stays_within_its_own_screen() {
    let agentwm = Agentwm::start_with_env(
        "cut-keys",
        "[animations.workspace_switch]\nduration_ms = 4000\ncurve = \"linear\"\n",
        &[NO_ISLAND[0], ("AGENTWM_HEADLESS_STEPPED", "1")],
    );
    fill_workspace(&agentwm, 1, Holds::Wide);
    fill_workspace(&agentwm, 2, Holds::OutLeft);
    let second = agentwm.still();
    agentwm.action("focus-workspace 1");
    let first = agentwm.still();
    let rest = [&first, &second];
    for to in [2, 1] {
        agentwm.action(&format!("focus-workspace {to}"));
        let mut moments = Vec::new();
        wait_for(PATIENCE, || {
            let shot = agentwm.screenshot();
            let at_rest = |r| differing(&shot, [r; 2], 0, false, None) == 0;
            if at_rest(rest[to - 1]) {
                return Some(());
            }
            if !at_rest(rest[2 - to]) {
                moments.push(shot);
            }
            None
        })
        .expect("the switch never ended");
        assert!(moments.len() > 2, "only {} moments seen", moments.len());
        for shot in [&moments[moments.len() / 3], &moments[moments.len() * 2 / 3]] {
            // How far it is, by the one place where every pixel fits.
            let row = |gone: u32| {
                (0..1280).all(|x| {
                    let want = if x < 1280 - gone {
                        first.rgb(x + gone, 360)
                    } else {
                        second.rgb(x + gone - 1280, 360)
                    };
                    close(shot.rgb(x, 360), want)
                })
            };
            let fits = (1..1280)
                .filter(|gone| row(*gone))
                .any(|gone| differing(shot, rest, gone, false, None) == 0);
            assert!(fits, "to {to}: mixed up, see {}", save(shot, "keys"));
        }
    }
}

/// A window closing half out of view is cut as well, and a fade, where nothing moves, still
/// shows both workspaces over the whole screen.
#[test]
fn closing_windows_are_cut_and_a_fade_is_not() {
    let agentwm = Agentwm::start_with_env("cut-closing", "", NO_ISLAND);
    fill_workspace(&agentwm, 1, Holds::Wide);
    let first = agentwm.still();
    fill_workspace(&agentwm, 2, Holds::OutLeft);
    agentwm.still();
    let path = agentwm.dir.join("cfg/agentwm/config.toml");
    let plain = std::fs::read_to_string(&path).unwrap();
    let slow = "duration_ms = 600000\ncurve = \"linear\"\n";
    std::fs::write(
        &path,
        format!(
            "{plain}[animations.window_close]\nstyle = \"fade\"\n{slow}\
             [animations.window_movement]\n{slow}"
        ),
    )
    .unwrap();
    agentwm.action("reload-config");
    // The wide window gets the focus and is closed before it has come into view.
    agentwm.action("focus-left");
    agentwm.action("close-window");
    wait_for(PATIENCE, || {
        let gone = |w: &agentwm_ipc::WindowInfo| w.app_id.as_deref() != Some("wide2");
        agentwm.windows().iter().all(gone).then_some(())
    })
    .expect("the window never closed");
    assert!(
        close(agentwm.screenshot().rgb(320, 600), GREEN),
        "still fading"
    );
    // Seen from the first workspace, the second comes in on top with it.
    agentwm.action("focus-workspace 1");
    agentwm.still();
    swipe(&agentwm, SwipePhase::Begin, 0.0, 0);
    for t in 1..=9 {
        swipe(&agentwm, SwipePhase::Update, -10.0, t);
    }
    expect_picture(&agentwm, "closing", |shot| {
        differing(shot, [&first; 2], 384, false, Some(1))
    });
    swipe(&agentwm, SwipePhase::Cancel, 0.0, 10);
    drop(agentwm);

    let fade = "[animations.workspace_switch]\nstyle = \"fade\"\n";
    let agentwm = Agentwm::start_with_env("cut-fade", fade, NO_ISLAND);
    fill_workspace(&agentwm, 1, Holds::Wide);
    fill_workspace(&agentwm, 2, Holds::OutLeft);
    let second = agentwm.still();
    agentwm.action("focus-workspace 1");
    agentwm.still();
    swipe(&agentwm, SwipePhase::Begin, 0.0, 0);
    for t in 1..=9 {
        swipe(&agentwm, SwipePhase::Update, -10.0, t);
    }
    // 0.3 of the second over 0.7 of the first over the background.
    let mix = |top: [u8; 3]| {
        std::array::from_fn(|i| {
            let under = 0.7 * f64::from(RED[i]) + 0.3 * f64::from(CLEAR[i]);
            (0.3 * f64::from(top[i]) + 0.7 * under).round() as u8
        })
    };
    agentwm.wait_for_pixels(&[
        ((320, 600), mix(GREEN)),
        ((900, 600), mix(second.rgb(900, 600))),
    ]);
    swipe(&agentwm, SwipePhase::End, 0.0, 10);
    agentwm.action("focus-workspace 2");
    let off = differing(&agentwm.still(), [&second; 2], 0, false, None);
    assert_eq!(off, 0, "the second workspace after the fade");
}
