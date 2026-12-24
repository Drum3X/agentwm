//! The panels' edge (docs/TASARIM.md §5) as rendered: a quiet, even line, a glint by the user's own
//! pointer alone, a close shadow outside, and what it costs.

use std::time::Duration;

use agentwm_ipc::{Request, SeatEvent};

use crate::benches::grids_dir;
use crate::glass_support::{
    SHELL, frames_drawn, glass_counts, piece_agentwm, piece_ask, piece_crop, shots_click,
    theme_grid, trace_dir, user_tap,
};
use crate::support::{Agentwm, Image, side_by_side, wait_for};

const OFF: &str = "[animations]\nenabled = false\n";
const PATIENCE: Duration = Duration::from_secs(20);

fn point(agentwm: &Agentwm, [x, y]: [f64; 2]) {
    agentwm.send(Request::PointerMotion { x, y });
}

fn luma(shot: &Image, x: u32, y: u32) -> f64 {
    let [r, g, b] = shot.rgb(x, y).map(f64::from);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// The open question's panel, `[left, top, right, bottom]`: its first and last pixels, found
/// against the plain page it is on.
fn question_box(shot: &Image, page: f64) -> [u32; 4] {
    let on = |x: u32, y: u32| (luma(shot, x, y) - page).abs() > 0.13 * (255.0 - page).max(60.0);
    let left = (300..640).find(|&x| on(x, 170)).unwrap();
    let right = (640..980).rev().find(|&x| on(x, 170)).unwrap();
    let top = (0..60).find(|&y| on(640, y)).unwrap();
    let bottom = (200..420).rev().find(|&y| on(640, y)).unwrap();
    [left, top, right, bottom]
}

/// A question open over a plain page, at rest, the pointer far away.
fn question(name: &str, look: &str, bg: &str, extra: &str, env: &[(&str, &str)]) -> Agentwm {
    let agentwm = piece_agentwm(name, look, bg, extra, env);
    let page = agentwm.screenshot();
    let _ = piece_ask(&agentwm, None);
    let opened = |s: &Image| {
        let mut row = (460..820).map(|x| (x, 318));
        row.all(|(x, y)| (0..3).any(|c| s.rgb(x, y)[c].abs_diff(page.rgb(x, y)[c]) > 5))
    };
    agentwm.wait_for(opened, "the question");
    agentwm.still();
    agentwm
}

#[test]
fn a_panels_edge_is_a_quiet_even_line_with_no_glow_along_the_bottom() {
    let agentwm = question("edge-rest", "dark", "black", OFF, &[]);
    let shot = agentwm.still();
    let [l, t, r, b] = question_box(&shot, 0.0);
    eprintln!("panel {l},{t} to {r},{b}");
    // From the outermost pixel in, at the middle of each side.
    let side = |x: u32, y: u32, dx: i32, dy: i32| -> Vec<f64> {
        (0..14)
            .map(|i| {
                luma(
                    &shot,
                    (x as i32 + i * dx) as u32,
                    (y as i32 + i * dy) as u32,
                )
            })
            .collect()
    };
    let (mx, my) = (600, (t + b) / 2 + 40);
    let sides = [
        side(l, my, 1, 0),
        side(r, my, -1, 0),
        side(mx, t, 0, 1),
        side(mx, b, 0, -1),
    ];
    for s in &sides {
        eprintln!("{s:.0?}");
        let glass = s[5];
        // The line: 15% white on the outermost pixel (a little less where it is half covered).
        assert!(s[0] > glass + 15.0 && s[0] < glass + 45.0, "{s:?}");
        assert!(s[2..6].iter().all(|v| (v - glass).abs() < 3.0), "{s:?}");
    }
    let lines = sides.iter().map(|s| s[0]);
    let (lo, hi) = lines.fold((f64::MAX, f64::MIN), |(a, z), v| (a.min(v), z.max(v)));
    assert!(hi - lo < 8.0, "the line is uneven: {lo} to {hi}");
    // The glass inside the bottom edge is as inside the top one.
    for (i, (top, bottom)) in sides[2].iter().zip(&sides[3]).enumerate().skip(2) {
        assert!((top - bottom).abs() < 4.0, "{i} px in: {top} {bottom}");
    }
}

#[test]
fn the_glint_follows_only_the_users_pointer() {
    let agentwm = question("edge-glint", "dark", "black", OFF, &[]);
    let base = agentwm.still();
    let [l, t, r, b] = question_box(&base, 0.0);
    let at = t + 170;
    let differs = |shot: &Image| {
        let all = (0..420).flat_map(|y| (380..900).map(move |x| (x, y)));
        all.filter(|&(x, y)| shot.rgb(x, y) != base.rgb(x, y))
            .collect::<Vec<_>>()
    };
    // An agent's pointer, on its own seat and through its tools.
    for x in [r as f64 - 1.0, l as f64 + 1.0] {
        agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event: SeatEvent::Motion { x, y: at as f64 },
        });
        agentwm.refreshes(20);
        assert_eq!(differs(&agentwm.still()), [], "an agent's pointer lit it");
    }
    // The user's: strongest beside it, weaker along the edge, gone past its reach.
    point(&agentwm, [r as f64 - 1.0, at as f64]);
    let lit = agentwm.still();
    let gain = |shot: &Image, x: u32, y: u32| luma(shot, x, y) - luma(&base, x, y);
    let near = gain(&lit, r, at - 3);
    let along = gain(&lit, r, at - 90);
    eprintln!("glint {near:.1}, 90 px along {along:.1}");
    assert!(near > 25.0 && near < 50.0, "{near}");
    assert!(along > 5.0 && along < 0.75 * near, "{along} of {near}");
    assert!(gain(&lit, l, at).abs() < 1.0, "the far edge is lit");
    let inside = gain(&lit, r - 4, at - 3);
    assert!(
        inside > 3.0 && inside < near,
        "no soft inner side: {inside}"
    );
    // In the middle, far from every edge, the edge stays as it was (the row there is hovered).
    point(&agentwm, [640.0, at as f64 - 10.0]);
    let edge = |shot: &Image| {
        differs(shot)
            .iter()
            .filter(|p| p.0 <= l + 6 || p.0 >= r - 6 || p.1 <= t + 6 || p.1 >= b - 6)
            .count()
    };
    assert_eq!(edge(&agentwm.still()), 0, "the middle lights the edge");
    point(&agentwm, [5.0, 700.0]);
    assert_eq!(edge(&agentwm.still()), 0, "it did not go out");
}

#[test]
fn a_light_panel_on_a_white_page_has_a_close_shadow() {
    let agentwm = question("edge-shadow", "light", "white", OFF, &[]);
    let shot = agentwm.still();
    // The question is as wide and as high as on any page: 400 px about the middle.
    let row: Vec<f64> = (422..446).map(|x| luma(&shot, x, 220)).collect();
    eprintln!("{row:.0?}");
    let darkest = row.iter().copied().fold(f64::MAX, f64::min);
    let place = row.iter().position(|v| *v == darkest).unwrap();
    assert!(darkest < row[place - 9] - 20.0, "no close shadow: {row:?}");
}

/// At rest an open panel draws nothing. The user's pointer along its edge has frames drawn, and
/// over its middle too (its cursor), but what is behind is not copied again.
#[test]
fn the_glint_moves_without_copying_what_is_behind() {
    let dir = trace_dir("edge-cost");
    let env = [
        ("AGENTWM_HEADLESS_DAMAGE", "1"),
        ("AGENTWM_HEADLESS_ON_DEMAND", "1"),
        ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
    ];
    // (Screens drawn on demand have no refreshes to count, so no `still`.)
    let agentwm = piece_agentwm("edge-cost", "dark", "colourful", "", &env);
    let _ = piece_ask(&agentwm, None);
    let quiet = || {
        wait_for(PATIENCE, || {
            let before = frames_drawn(&dir);
            std::thread::sleep(Duration::from_millis(700));
            (frames_drawn(&dir) == before).then_some(())
        })
        .expect("the open panel keeps drawing at rest")
    };
    std::thread::sleep(Duration::from_millis(1500));
    quiet();
    let copies = || glass_counts(&dir).unwrap().1;
    // Moves far from the panel, until the last look at the page it opened over is taken in.
    let mut y = 690.0;
    let calm = wait_for(PATIENCE, || {
        let was = copies();
        for _ in 0..3 {
            y -= 1.0;
            point(&agentwm, [5.0, y]);
            std::thread::sleep(Duration::from_millis(150));
        }
        eprintln!("moves far away: {} copies", copies() - was);
        (copies() == was).then_some(())
    });
    calm.expect("a pointer far away has the glass copied");
    // Down the right edge; then across one row of the list, in the middle, far from every edge
    // (the row's highlight is there already).
    let along = |i: i32| [838.0, 130.0 + f64::from(i)];
    let across = |i: i32| [600.0 + f64::from(i), 175.0];
    for (what, path) in [
        ("edge", &along as &dyn Fn(i32) -> [f64; 2]),
        ("middle", &across),
    ] {
        if what == "middle" {
            point(&agentwm, path(0));
            std::thread::sleep(Duration::from_millis(1000));
            quiet();
            point(&agentwm, path(1));
            quiet();
        }
        let (frames, before) = (frames_drawn(&dir), copies());
        for i in 2..60 {
            point(&agentwm, path(i));
            std::thread::sleep(Duration::from_millis(8));
        }
        quiet();
        let (frames, copied) = (frames_drawn(&dir) - frames, copies() - before);
        eprintln!("{what}: {frames} frames, {copied} copies");
        assert!(frames > 10, "{what}: nothing drawn");
        assert_eq!(copied, 0, "{what}: copied what is behind");
    }
    point(&agentwm, [5.0, 700.0]);
    std::thread::sleep(Duration::from_millis(1000));
    quiet();
    // Drawn piece by piece, the edge and its shadow are as drawn whole. (The list inside is not: the
    // pointer took its highlight along.)
    let left = agentwm.screenshot();
    let whole = question("edge-whole", "dark", "colourful", "", &[]).still();
    let off = (0..420)
        .flat_map(|y| (380..900).map(move |x| (x, y)))
        .filter(|&(x, y)| !((446..834).contains(&x) && (14..316).contains(&y)))
        .filter(|&(x, y)| (0..3).any(|i| left.rgb(x, y)[i].abs_diff(whole.rgb(x, y)[i]) > 3))
        .count();
    assert_eq!(off, 0, "the glint left traces");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `scene` over the page `bg` in `look`, the pointer on the island's right edge, else far away.
fn shoot(scene: &str, look: &str, bg: &str) -> (u32, u32, Vec<u8>) {
    let name = format!("ep-{scene}-{look}-{bg}");
    if scene == "island" {
        let agentwm = question(&name, look, bg, OFF, &[]);
        point(&agentwm, [838.0, 170.0]);
        return piece_crop(&agentwm.still(), [420, 0, 440, 350]);
    }
    let agentwm = piece_agentwm(&name, look, bg, OFF, &[]);
    let open = |page: &str, button: [f64; 2]| {
        agentwm.action(&format!("spawn {SHELL} --gallery {page}"));
        agentwm.refreshes(200);
        point(&agentwm, button);
        shots_click(&agentwm);
        agentwm.refreshes(20);
        point(&agentwm, [5.0, 700.0]);
        // (A dialog's field has a caret that blinks, so it is never still.)
        agentwm.refreshes(200);
        agentwm.screenshot()
    };
    match scene {
        "alttab" => {
            for (app, colour) in [("one", "3060a0"), ("two", "e0b040")] {
                agentwm.spawn_client(app, colour);
                agentwm.wait_for_window(app);
            }
            agentwm.still();
            agentwm.key(56, true);
            user_tap(&agentwm, 15);
            piece_crop(&agentwm.still(), [420, 190, 440, 350])
        }
        "menu" => piece_crop(&open("select 100,100", [160.0, 145.0]), [30, 60, 440, 350]),
        _ => piece_crop(&open("dialog 300,200", [340.0, 220.0]), [160, 60, 440, 350]),
    }
}

/// The open island, Alt-Tab, a menu and a dialog, dark and light on a colourful page and light on a
/// white one (a row each): into target/karsilastirma/d3/`AGENTWM_EDGE_NAME`.png.
#[test]
#[ignore]
fn edge_pictures() {
    let looks = [
        ("dark", "colourful"),
        ("light", "colourful"),
        ("light", "white"),
    ];
    let scenes: Vec<_> = looks
        .iter()
        .flat_map(|l| ["island", "alttab", "menu", "dialog"].map(|s| (s, l.0, l.1)))
        .collect();
    let tiles = side_by_side(3, &scenes, |(scene, look, bg)| shoot(scene, look, bg));
    let rows: Vec<Vec<_>> = tiles.chunks(4).map(<[_]>::to_vec).collect();
    let name = std::env::var("AGENTWM_EDGE_NAME").unwrap_or("kenar-now".into());
    theme_grid(&grids_dir("d3").join(format!("{name}.png")), &rows);
}
