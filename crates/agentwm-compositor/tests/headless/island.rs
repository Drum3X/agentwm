//! The Dynamic Island.

use std::path::Path;
use std::time::Duration;

use agentwm_gfx::design::contrast;
use agentwm_ipc::{Reply, Request};

use crate::glass_support::{
    IslandPage, SHELL, THEME_BACKGROUNDS, centre_of, frames_drawn, island_cast, island_error,
    island_note, keep_shot, piece_agentwm, piece_ask, trace_dir, user_tap,
};
use crate::measure::{close, island_red, reddish};
use crate::support::{
    Agentwm, CLIENT, Image, McpClient, PATIENCE, after_the_no, island_rested, side_by_side,
    wait_for,
};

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

/// The red pixels of `[x, y, w, h]`.
pub(crate) fn red_in(shot: &Image, [x, y, w, h]: [u32; 4]) -> usize {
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
pub(crate) fn island_runs(shot: &Image, y: u32, bg: [u8; 3]) -> Vec<(u32, u32)> {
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
pub(crate) fn island_width(shot: &Image, bg: [u8; 3]) -> u32 {
    island_runs(shot, 13, bg)
        .into_iter()
        .find(|(a, b)| *a <= 640 && *b >= 640)
        .map_or(0, |(a, b)| b - a + 1)
}

/// How far down the island reaches at `x`, over a page `bg` (its soft wide shadow left out).
pub(crate) fn island_bottom(shot: &Image, x: u32, bg: [u8; 3]) -> u32 {
    (40..700)
        .find(|y| {
            shot.rgb(x, *y)
                .iter()
                .zip(bg)
                .all(|(a, b)| a.abs_diff(b) <= 14)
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
fn the_island_rests_as_a_pill_with_the_focused_windows_title_cut_short() {
    let off = "[animations]\nenabled = false\n";
    let agentwm = piece_agentwm("isl-rest", "dark", "white", off, &[]);
    let width = || island_width(&agentwm.still(), [255; 3]);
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
fn the_question_is_a_list_the_user_answers_by_click_key_or_arrows() {
    let off = "[animations]\nenabled = false\n";
    let agentwm = piece_agentwm("isl-ask", "dark", "white", off, &[]);
    let white = [255; 3];
    let ask = || -> (u64, u32) {
        let Reply::Asked { ticket } = after_the_no(|| piece_ask(&agentwm, None)) else {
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
    agentwm.refreshes(18);
    assert_eq!(highlighted_row(&agentwm.screenshot(), bottom), 2);
    user_tap(&agentwm, 103);
    user_tap(&agentwm, 103);
    agentwm.refreshes(18);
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
    agentwm.refreshes(18);
    let hovered = lumas(&agentwm.screenshot());
    assert_eq!(highlighted_row(&agentwm.screenshot(), bottom), 3);
    assert!(
        (hovered[1] - hovered[0]).abs() < 2.0 && (start[1] - start[0]).abs() > 3.0,
        "the selection gave way: {start:?} {hovered:?}"
    );
    agentwm.send(Request::PointerMotion { x: 640.0, y: 700.0 });
    agentwm.refreshes(18);
    let left = lumas(&agentwm.screenshot());
    assert!(
        left.iter().all(|l| (l - left[0]).abs() < 2.0),
        "no row lit once the pointer left: {left:?}"
    );
    let asked = Reply::Asked { ticket };
    let lit = || {
        agentwm.refreshes(18);
        highlighted_row(&agentwm.screenshot(), bottom)
    };
    user_tap(&agentwm, 108);
    assert_eq!(lit(), 3, "the first key shows it where it was");
    user_tap(&agentwm, 108);
    assert_eq!(lit(), 4, "the next one moves it");

    // Enter answers no row the user cannot see: the first one after the pointer left, also
    // while the highlight still fades, only shows the row.
    let leave = |row| {
        for y in [list_row(bottom, row) as f64, 700.0] {
            agentwm.send(Request::PointerMotion { x: 640.0, y });
        }
    };
    leave(4);
    user_tap(&agentwm, 28);
    assert_eq!(piece_ask(&agentwm, Some(ticket)), asked, "granted unseen");
    assert_eq!(lit(), 4, "Enter shows Her zaman");
    leave(1);
    agentwm.refreshes(18);
    user_tap(&agentwm, 28);
    assert_eq!(piece_ask(&agentwm, Some(ticket)), asked, "granted unseen");
    assert_eq!(lit(), 1, "Enter shows Bir kez");
    user_tap(&agentwm, 28);
    assert!(granted(ticket), "the second Enter answers");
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

/// Agent input reaches nothing of the island: neither the agent seat's keys and pointer sent
/// straight, nor the MCP tools click, key, type_text, element_action and wm_action, answer the
/// question or move its highlight, close or open the error, or stop the cast.
#[test]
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
    // The "!", the island and the share dot: the first run of the top row, red.
    let bang_x = |agentwm: &Agentwm| {
        let shot = agentwm.screenshot();
        let runs = island_runs(&shot, 13, white);
        let (a, b) = *runs.first()?;
        (runs.len() == 3 && red_in(&shot, [a, 12, b - a + 1, 24]) > 100)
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
        bang(&agentwm) && island_runs(&agentwm.screenshot(), 13, white).len() == 3,
        "agent input opened the error"
    );
    assert_eq!(casts_of(&agentwm), 1);
    // Only the user's action stops the cast.
    agentwm.action("stop-casts");
    assert_eq!(casts_of(&agentwm), 0);
}

/// An agent's pointer over the resting island and over the "!" beside it, moving and pressing,
/// changes nothing drawn there; the user's own swells and lights both.
#[test]
fn only_the_users_own_pointer_moves_or_lights_the_islands_glass() {
    use agentwm_ipc::SeatEvent;
    use serde_json::json;
    let agentwm = piece_agentwm("isl-feel", "dark", "colourful", "", &[]);
    // Closed, the error waits as the "!".
    island_error(&agentwm);
    agentwm.wait_for(|shot| island_red(shot) > 40, "the error on the island");
    std::thread::sleep(Duration::from_millis(800));
    user_tap(&agentwm, 1);
    std::thread::sleep(Duration::from_millis(2000));
    let base = agentwm.still();
    assert!(red_in(&base, [550, 12, 28, 24]) > 100, "no \"!\" apart");
    // How many pixels of `[x, y, w, h]` differ from the island at rest.
    let changed = |[x, y, w, h]: [u32; 4]| {
        std::thread::sleep(Duration::from_millis(600));
        let shot = agentwm.screenshot();
        let at = (y..y + h).flat_map(|j| (x..x + w).map(move |i| (i, j)));
        at.filter(|&(i, j)| !close(shot.rgb(i, j), base.rgb(i, j)))
            .count()
    };
    let all = [530, 0, 220, 60];
    // Parts of the body's and the "!"'s edge that the user's cursor does not cover.
    let (body, bang) = ([660, 0, 40, 60], [540, 0, 22, 23]);
    let mut mcp = McpClient::start(&agentwm, "claude");
    for (x, y) in [(610.0, 20.0), (564.0, 24.0)] {
        let button = |pressed| SeatEvent::Button {
            button: 0x110,
            pressed,
        };
        for event in [SeatEvent::Motion { x, y }, button(true), button(false)] {
            agentwm.send(Request::AgentInput {
                agent: "claude".into(),
                event: event.clone(),
            });
            assert_eq!(changed(all), 0, "agent {event:?} at {x},{y} changed it");
        }
        for tool in ["move_pointer", "click"] {
            let _ = mcp.call_raw(tool, json!({ "x": x, "y": y }));
            assert_eq!(changed(all), 0, "{tool} at {x},{y} changed the island");
        }
    }
    // The user's own: hover and press on the body, hover on the "!", and all of it goes back.
    let point = |x, y| agentwm.send(Request::PointerMotion { x, y });
    let press = |pressed| {
        agentwm.send(Request::PointerButton {
            button: 0x110,
            pressed,
        })
    };
    point(610.0, 20.0);
    let hovered = changed(body);
    assert!(hovered > 10, "hover changed {hovered} pixels");
    press(true);
    let pressed = changed(body);
    assert!(pressed > hovered, "press {pressed}, hover {hovered}");
    press(false);
    point(564.0, 24.0);
    let bang = changed(bang);
    assert!(bang > 5, "hover on the \"!\" changed {bang} pixels");
    point(5.0, 700.0);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(changed(all), 0, "back at rest");
}

/// How a glass button reads: the WCAG contrast of its white words (the lightest pixel in
/// `[x, y, w, h]`) against the lightest of the glass right above and below them (that box's
/// first and last rows), and the mean luma of that glass.
fn press_contrast(shot: &Image, [x, y, w, h]: [u32; 4]) -> (f32, f64) {
    let of = |p: [u8; 3]| p.map(|c| c as f32 / 255.0);
    let lightest = |at: &mut dyn Iterator<Item = (u32, u32)>| {
        at.map(|(i, j)| shot.rgb(i, j))
            .max_by(|a, b| luma(*a).total_cmp(&luma(*b)))
            .unwrap()
    };
    let words = lightest(&mut (y..y + h).flat_map(|j| (x..x + w).map(move |i| (i, j))));
    let rows = || (x..x + w).flat_map(|i| [(i, y), (i, y + h - 1)]);
    let face = lightest(&mut rows());
    let mean = rows().map(|(i, j)| luma(shot.rgb(i, j))).sum::<f64>() / (2 * w) as f64;
    (contrast(of(words), of(face)), mean)
}

/// Held down in the dark appearance, a clear glass button lights up, but only as far as its
/// white words stay readable (4.5:1) over any page, from the flash just after the press on: the
/// island (its motion slowed down to be seen in full) and a button of the shell's gallery.
#[test]
fn a_pressed_dark_glass_button_lights_up_but_its_words_stay_readable() {
    // Where the pointer goes, beside the words, so the cursor does not cover them; the words.
    let island = ([574.0, 20.0], [592, 13, 98, 21]);
    let button = ([112.0, 122.0], [124, 112, 38, 21]);
    let scenes: Vec<_> = [("island", island), ("button", button)]
        .into_iter()
        .flat_map(|what| THEME_BACKGROUNDS.iter().map(move |bg| (what, *bg)))
        .collect();
    let seen = side_by_side(5, &scenes, |((what, ([x, y], words)), bg)| {
        let name = format!("press-{what}-{bg}");
        let slow = "[animations]\nslowdown = 4.0\n";
        let agentwm = piece_agentwm(&name, "dark", bg, slow, &[]);
        if *what == "island" {
            agentwm.action(&format!(
                "spawn {CLIENT} --app-id t --title 'agentwm — a title' --fixed 300x200"
            ));
            agentwm.wait_for_window("t");
        } else {
            agentwm.action(&format!("spawn {SHELL} --gallery buttons 100,100"));
        }
        agentwm.still();
        agentwm.send(Request::PointerMotion { x: *x, y: *y });
        let shot = agentwm.still();
        let hover = press_contrast(&shot, *words);
        agentwm.send(Request::PointerButton {
            button: 0x110,
            pressed: true,
        });
        // Every picture on the way, until it is lit and has stood still for 600 ms.
        let (mut before, mut least, mut shots) = (shot.data, f32::MAX, 0);
        let mut since = std::time::Instant::now();
        let held = wait_for(PATIENCE, || {
            let shot = agentwm.screenshot();
            let now = press_contrast(&shot, *words);
            least = least.min(now.0);
            if shot.data != before {
                (before, since) = (shot.data, std::time::Instant::now());
                shots += 1;
            }
            (shots > 0 && since.elapsed() > Duration::from_millis(600)).then_some(now)
        })
        .expect("the held button never came to rest");
        keep_shot(&agentwm, &name);
        eprintln!(
            "{what} on {bg}: hover {:.2} luma {:.0}; held {:.2} luma {:.0}; least of {shots} {least:.2}",
            hover.0, hover.1, held.0, held.1
        );
        (least, held.1 - hover.1)
    });
    for (((what, _), bg), (least, brighter)) in scenes.iter().zip(seen) {
        assert!(
            least >= 4.5,
            "{what} on {bg}: its words fall to {least:.2}:1"
        );
        assert!(
            brighter > 8.0,
            "{what} on {bg}: only {brighter:.0} brighter"
        );
    }
}

/// One frame of the island as the headless screen traced it (`island.txt`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct IslandFrame {
    pub(crate) cycle: u64,
    pub(crate) took: f64,
    pub(crate) dt: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
    pub(crate) alpha: f64,
    pub(crate) left: f64,
    pub(crate) right: f64,
    pub(crate) paints: u64,
    /// The opacity of the strongest picture on the body, and of the share dot.
    pub(crate) shown: f64,
    pub(crate) dot: f64,
}

pub(crate) fn island_frames(dir: &Path) -> Vec<IslandFrame> {
    let text = std::fs::read_to_string(dir.join("island.txt")).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let v: Vec<f64> = l.split(' ').filter_map(|w| w.parse().ok()).collect();
            (v.len() == 12).then(|| IslandFrame {
                cycle: v[0] as u64,
                took: v[2],
                dt: v[3],
                w: v[4],
                h: v[5],
                alpha: v[6],
                left: v[7],
                right: v[8],
                paints: v[9] as u64,
                shown: v[10],
                dot: v[11],
            })
        })
        .collect()
}

/// The frames of the next motion of the island: what `act` set off, until it rests again.
/// Rest is counted in refreshes, not in time: a busy machine draws them more slowly.
pub(crate) fn island_motion(dir: &Path, act: impl FnOnce()) -> Vec<IslandFrame> {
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
/// into the "!" and the "!" melting back, and a question opening. (The share dot's: `share.rs`.)
#[test]
fn the_island_moves_on_every_refresh_and_rests_without_painting() {
    const REFRESH: f64 = 1000.0 / 144.0;
    let out =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/l6/island/frames");
    std::fs::create_dir_all(&out).unwrap();
    // Three stories, each on a screen of its own.
    let scene = |part: &&str| {
        let name = format!("isl-pace-{part}");
        let dir = trace_dir(&name);
        let agentwm = piece_agentwm(
            &name,
            "dark",
            "colourful",
            "",
            &[
                ("AGENTWM_HEADLESS_HZ", "144"),
                ("AGENTWM_HEADLESS_STEPPED", "1"),
                ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
                ("AGENTWM_HEADLESS_DUMP", "300,0,680,340"),
            ],
        );
        island_rested(&dir);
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
                bang_keeps_its_colour(&dir, "split", &split);
                check("bang-split", &split, [340, 0, 600, 100]);
                // It swells under the pointer, a motion of its own that paints nothing: the click is
                // measured from its rest, or a refresh between the two inputs would count as part of it.
                let hover = island_motion(&dir, || {
                    agentwm.send(Request::PointerMotion { x: 564.0, y: 24.0 });
                });
                let before = split.last().unwrap().paints;
                assert!(hover.iter().all(|f| f.paints == before), "hover painted");
                // Clicked, it melts back as the error opens again.
                // Held for some refreshes: the press alone paints nothing more.
                let merge = island_motion(&dir, || {
                    for pressed in [true, false] {
                        agentwm.send(Request::PointerButton {
                            button: 0x110,
                            pressed,
                        });
                        agentwm.refreshes(14);
                    }
                });
                assert!(merge.last().unwrap().left < 0.002, "the \"!\" melted in");
                check("bang-merge", &merge, wide);

                // Closed again, and another error: it melts back without the pointer
                // swelling or lighting it.
                agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
                let _ = island_motion(&dir, || user_tap(&agentwm, 1));
                let other = format!("{good}\n[layout]\nouter_gap = \"wider\"\n");
                let merge = island_motion(&dir, || {
                    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), other).unwrap()
                });
                assert!(merge.last().unwrap().left < 0.002, "the \"!\" melted in");
                bang_keeps_its_colour(&dir, "merge", &merge);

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
                // The highlight the pointer leaves fades over 0.15 s, 22 refreshes, painting
                // nothing; then the island rests. A key brings the selection back.
                let row = list_row(ask.last().unwrap().h as u32 + 8, 0) as f64;
                agentwm.send(Request::PointerMotion { x: 640.0, y: row });
                agentwm.refreshes(4);
                let fade = island_motion(&dir, || {
                    agentwm.send(Request::PointerMotion { x: 640.0, y: 700.0 });
                });
                eprintln!("highlight-fade: {} frames", fade.len());
                assert!((20..=24).contains(&fade.len()), "{} frames", fade.len());
                assert_eq!(fade[0].paints, fade.last().unwrap().paints, "it painted");
                std::thread::sleep(Duration::from_millis(700));
                user_tap(&agentwm, 108);
                agentwm.refreshes(4);
                let answer = island_motion(&dir, || {
                    std::thread::sleep(Duration::from_millis(700));
                    user_tap(&agentwm, 1);
                });
                assert!(matches!(
                    piece_ask(&agentwm, Some(ticket)),
                    Reply::Error { .. }
                ));
                // The row that was selected keeps its words, now without the selection under them.
                let first = answer.iter().find(|f| f.dt > 0.0).unwrap();
                let shot = dumped(&dir, first.cycle).unwrap();
                let bright = |row: u32| {
                    let y = list_row(first.h as u32 + 8, row);
                    let near = (y - 8..y + 8).flat_map(|y| (455..520).map(move |x| (x, y)));
                    near.filter(|&(x, y)| luma(shot.get_pixel(x - DUMP_X, y).0) > 150.0)
                        .count()
                };
                let rows: Vec<usize> = (0..5).map(bright).collect();
                eprintln!("question-close: bright pixels by row {rows:?}");
                assert!(rows.iter().all(|n| (20..400).contains(n)), "{rows:?}");
                check("question-close", &answer, [300, 0, 680, 340]);
                title_comes_late(&answer);
            }
            other => unreachable!("{other}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    };
    side_by_side(3, &["note", "error", "question"], scene);
}

/// The closing of a question: its words stay whole for the first 60% of the way to the pill, the
/// title (`alpha`, once the content is let go) comes from 80% on and is in at 98%, and the glass
/// is never empty.
fn title_comes_late(frames: &[IslandFrame]) {
    let (from, rest) = (&frames[0], frames.last().unwrap());
    let left = |f: &IslandFrame| {
        let of = |now: f64, from: f64, rest: f64| (now - rest) / (from - rest);
        of(f.w, from.w, rest.w).max(of(f.h, from.h, rest.h))
    };
    let mut seen = [0; 3];
    for f in frames.iter().filter(|f| f.dt > 0.0) {
        let way = 1.0 - left(f);
        assert!(f.shown > 0.1, "empty at {way:.2}: {f:?}");
        if way < 0.58 {
            assert!(f.alpha < 0.001 && f.shown > 0.999, "{way:.2}: {f:?}");
            seen[0] += 1;
        } else if way < 0.78 {
            assert!(f.alpha < 0.001, "the title at {way:.2}: {f:?}");
            seen[1] += 1;
        } else if way > 0.99 {
            assert!(f.alpha > 0.999, "no title at {way:.2}: {f:?}");
            seen[2] += 1;
        }
    }
    eprintln!("question-close: {seen:?} frames before 58%, to 78%, past 99%");
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
}

/// Where the part of the screen that `AGENTWM_HEADLESS_DUMP` saves begins (set above).
const DUMP_X: u32 = 300;

/// The dumped frame of refresh `cycle`: the screen from (`DUMP_X`, 0) on.
fn dumped(dir: &Path, cycle: u64) -> Option<image::RgbImage> {
    let frame = image::open(dir.join(format!("p{cycle:06}.png"))).ok()?;
    Some(frame.to_rgb8())
}

/// The "!" as drawn in `frames`, from where its own glass starts to show to where it is apart (or
/// back): neither its face nor its rim changes colour at once between two frames.
fn bang_keeps_its_colour(dir: &Path, what: &str, frames: &[IslandFrame]) {
    let mut last: Option<(u64, [[f64; 3]; 2])> = None;
    let (mut most, mut seen) = ([0.0f64; 2], 0);
    for f in frames.iter().filter(|f| f.left > 0.7) {
        let shot = dumped(dir, f.cycle).unwrap();
        let (cx, cy) = (640.0 - f.w / 2.0 + 16.0 - 42.0 * f.left, 24.0);
        // The mean of the face around the mark, and of the rim (it grows as it parts).
        let ring = |from: f64, to: f64| {
            let (mut sum, mut n) = ([0.0; 3], 0.0);
            for y in 0..60 {
                for x in (cx as u32 - 24)..(cx as u32 + 24) {
                    let d = (x as f64 + 0.5 - cx).hypot(y as f64 + 0.5 - cy);
                    if d >= from && d < to {
                        let p = shot.get_pixel(x - DUMP_X, y).0;
                        (0..3).for_each(|i| sum[i] += p[i] as f64);
                        n += 1.0;
                    }
                }
            }
            sum.map(|s| s / n)
        };
        let r = 8.0 + 8.0 * f.left.min(1.0);
        let now = [ring(9.0, r - 3.0), ring(r - 3.0, r - 0.5)];
        if let Some((cycle, was)) = last
            && f.cycle == cycle + 1
        {
            for (m, (a, b)) in most.iter_mut().zip(now.iter().zip(&was)) {
                *m = (0..3).fold(*m, |m, i| m.max((a[i] - b[i]).abs()));
            }
            seen += 1;
        }
        last = Some((f.cycle, now));
    }
    eprintln!(
        "bang {what}: over {seen} frames the face steps by {:.1}, the rim by {:.1}",
        most[0], most[1]
    );
    assert!(seen > 2, "{what}: {seen} frames");
    assert!(
        most[0] < 8.0 && most[1] < 12.0,
        "{what}: a jump of {most:?}"
    );
}

/// When the user takes over an agent's screen, or locks theirs, with the pointer on the island
/// and its button held, the glass lets go; the release then goes nowhere, and the next click is
/// a whole one.
#[test]
fn a_takeover_and_a_lock_let_go_of_the_islands_glass() {
    side_by_side(2, &["takeover", "lock"], |part| {
        let agentwm = piece_agentwm(&format!("isl-letgo-{part}"), "dark", "colourful", "", &[]);
        let log = |name: &str| agentwm.dir.join(format!("{name}.log"));
        let read = |name: &str| std::fs::read_to_string(log(name)).unwrap_or_default();
        agentwm.action(&format!(
            "spawn {CLIENT} --app-id user --title t --fixed 300x200 --log-input {}",
            log("user").display()
        ));
        agentwm.wait_for_window("user");
        let button = |pressed| {
            agentwm.send(Request::PointerButton {
                button: 0x110,
                pressed,
            })
        };
        let pill = || {
            let shot = agentwm.screenshot();
            (0..14)
                .flat_map(|y| (560..720).map(move |x| (x, y)))
                .map(|(x, y)| shot.rgb(x, y))
                .collect::<Vec<_>>()
        };
        let same = |a: &[[u8; 3]], b: &[[u8; 3]]| a.iter().zip(b).all(|(a, b)| close(*a, *b));
        let settle = || std::thread::sleep(Duration::from_millis(4500));
        let take_over = || agentwm.action("take-over-agent");
        let give_back = || agentwm.chord(&[125, 42, 30]);
        if *part == "takeover" {
            let _mcp = McpClient::start(&agentwm, "claude");
            agentwm.send(Request::AgentInput {
                agent: "claude".into(),
                event: agentwm_ipc::SeatEvent::Motion { x: 10.0, y: 10.0 },
            });
            // How the island rests during a takeover (its note gone) and on the user's own desktop.
            settle();
            let own = pill();
            take_over();
            settle();
            let taken = pill();
            give_back();
            settle();
            assert!(same(&own, &pill()), "the desktop is back");

            let hold = || {
                agentwm.send(Request::PointerMotion { x: 610.0, y: 20.0 });
                button(true);
                std::thread::sleep(Duration::from_millis(500));
                assert!(!same(&own, &pill()), "the press shows");
            };
            hold();
            take_over();
            settle();
            assert!(same(&taken, &pill()), "still lit during the takeover");
            button(false);
            give_back();
            settle();
            assert!(same(&own, &pill()), "still lit after the takeover");
            let w = agentwm.window("user");
            let middle = ((w.x + w.width / 2) as f64, (w.y + w.height / 2) as f64);
            user_click(&agentwm, middle.0, middle.1);
            wait_for(PATIENCE, || {
                read("user").contains("button 272 false").then_some(())
            })
            .expect("the window got a whole click");
            assert_eq!(read("user").matches(" button ").count(), 2);
            return;
        }

        agentwm.send(Request::PointerMotion { x: 610.0, y: 20.0 });
        button(true);
        agentwm.action(&format!(
            "spawn {CLIENT} --app-id locker --log-input {} --lock-session 0000ff",
            log("locker").display()
        ));
        let locker = |line: &str| {
            wait_for(PATIENCE, || read("locker").contains(line).then_some(()))
                .unwrap_or_else(|| panic!("never {line}: {}", read("locker")));
        };
        locker("session locked");
        button(false);
        for pressed in [true, false] {
            agentwm.key(28, pressed);
        }
        locker("session unlocked");
        settle();
        // The locker stays as a window with a title of its own: the pointer leaving changes nothing.
        let unlocked = pill();
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        settle();
        assert!(same(&unlocked, &pill()), "still lit after the lock");
    });
}

/// Every second of the dumped frames `cycles`, cropped to `region`, in rows of six.
pub(crate) fn piece_sheet(dir: &Path, cycles: &[u64], [x, y, w, h]: [u32; 4], path: &Path) {
    let picked: Vec<u64> = cycles.iter().step_by(2).copied().collect();
    let cols = 6u32;
    let rows = (picked.len() as u32).div_ceil(cols).max(1);
    let (tw, th) = (w / 2, h / 2);
    let mut sheet = image::RgbImage::from_pixel(
        cols * (tw + 4),
        rows * (th + 4),
        image::Rgb([128, 128, 128]),
    );
    for (i, cycle) in picked.iter().enumerate() {
        let Some(full) = dumped(dir, *cycle) else {
            continue;
        };
        let tile = image::imageops::resize(
            &image::imageops::crop_imm(&full, x - DUMP_X, y, w, h).to_image(),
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

/// How much two screenshots differ inside `[x, y, w, h]`.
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
    assert_eq!(page.drawn(), rested, "drawn at rest: {:#?}", page.lines());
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
            page.agentwm.refreshes(4);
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
    assert_eq!(
        page.drawn(),
        rested,
        "drawn at rest at the end: {:#?}",
        page.lines()
    );
}

/// A question and a notice open together, and each piece of the island alone, rest without a
/// frame drawn, on a screen that draws by a real screen's rule. A key, and a note's own
/// timeout, still draw.
#[test]
fn the_resting_island_draws_no_frames() {
    let scene = |part: &&str| {
        let name = format!("isl-idle-{part}");
        let dir = trace_dir(&name);
        let agentwm = piece_agentwm(
            &name,
            "dark",
            "colourful",
            "",
            &[
                ("AGENTWM_HEADLESS_DAMAGE", "1"),
                ("AGENTWM_HEADLESS_HZ", "144"),
                ("AGENTWM_HEADLESS_ON_DEMAND", "1"),
                ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
            ],
        );
        let drawn = || frames_drawn(&dir);
        let quiet_after = |what: &str| {
            wait_for(PATIENCE, || {
                let before = drawn();
                std::thread::sleep(Duration::from_millis(400));
                (drawn() == before).then_some(before)
            })
            .unwrap_or_else(|| panic!("{what}: never stops drawing"))
        };
        let rest = |what: &str| {
            let before = quiet_after(what);
            std::thread::sleep(Duration::from_secs(1));
            assert_eq!(drawn() - before, 0, "{what}: drawn at rest");
        };
        let until = |what: &str, ok: &dyn Fn(IslandFrame) -> bool| {
            wait_for(PATIENCE, || ok(*island_frames(&dir).last()?).then_some(()))
                .unwrap_or_else(|| panic!("{part}: {what}"));
        };
        let ask = || {
            assert!(matches!(piece_ask(&agentwm, None), Reply::Asked { .. }));
            until("the list never opened", &|f| f.h > 250.0 && f.alpha > 0.99);
        };
        match *part {
            "both" => {
                drop(island_error(&agentwm));
                until("the error never opened", &|f| f.w > 250.0);
                ask();
                until("the \"!\" never parted", &|f| f.left > 0.99);
                rest("question and notice");
                let before = drawn();
                user_tap(&agentwm, 108);
                wait_for(PATIENCE, || (drawn() > before).then_some(()))
                    .expect("a key moved the highlight without a frame");
                rest("question and notice after a key");
            }
            "question" => {
                ask();
                rest("question");
            }
            "note" => {
                // It goes by itself: counted up to the first frame of its going, by the trace.
                // Gone before this test saw it rest, nothing was counted: another note.
                let frames = wait_for(PATIENCE, || {
                    let n = island_frames(&dir).len();
                    island_note(&agentwm);
                    let opened = |_| island_frames(&dir)[n..].iter().any(|f| f.w > 200.0);
                    until("the note never opened", &opened);
                    let before = quiet_after("note") as u64;
                    until("the note never went by itself", &|f| f.w < 110.0);
                    let trace = island_frames(&dir);
                    let up = trace.iter().rfind(|f| f.cycle <= before)?.w > 200.0;
                    let going = trace.iter().find(|f| f.cycle > before)?;
                    up.then_some(going.cycle - before - 1)
                });
                assert_eq!(frames, Some(0), "note: drawn at rest");
                rest("after the note");
            }
            "error" => {
                drop(island_error(&agentwm));
                until("the error never opened", &|f| f.w > 250.0);
                rest("error");
            }
            _ => {
                island_cast(&agentwm);
                until("the share never showed", &|f| f.right > 0.99);
                rest("share");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    };
    side_by_side(5, &["both", "question", "note", "error", "share"], scene);
}

/// An agent waiting for the user asks for the answer every 250 ms, as `agentwm mcp` does: that
/// draws nothing, while a question or a step still comes and goes on a resting screen.
#[test]
fn an_agent_waiting_for_an_answer_draws_no_frames() {
    side_by_side(2, &["question", "step"], |what| {
        let name = format!("isl-wait-{what}");
        let dir = trace_dir(&name);
        let env = [
            ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ("AGENTWM_HEADLESS_ON_DEMAND", "1"),
            ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
        ];
        let agentwm = piece_agentwm(&name, "dark", "white", "", &env);
        let step = |ticket| {
            let text = "type your password".into();
            agentwm.send(Request::UserDesktop {
                agent: "claude".into(),
                op: agentwm_ipc::UserOp::HandOver { text },
                reason: String::new(),
                ticket,
            })
        };
        let ask = |ticket| match *what {
            "step" => step(ticket),
            _ => piece_ask(&agentwm, ticket),
        };
        let drawn = || frames_drawn(&dir);
        // Waits until the list is open, or gone, and the screen rests.
        let shows = |open: bool| {
            wait_for(PATIENCE, || {
                let h = island_frames(&dir).last().map_or(0.0, |f| f.h);
                let before = drawn();
                std::thread::sleep(Duration::from_millis(400));
                ((if open { h > 100.0 } else { h < 60.0 }) && drawn() == before).then_some(())
            })
            .unwrap_or_else(|| panic!("{what}: open {open} never drawn"));
        };
        let start = || {
            shows(false);
            let Reply::Asked { ticket } = after_the_no(|| ask(None)) else {
                panic!("{what}: not asked")
            };
            shows(true);
            ticket
        };

        let ticket = start();
        let before = drawn();
        for _ in 0..8 {
            assert_eq!(ask(Some(ticket)), Reply::Asked { ticket }, "{what}");
            std::thread::sleep(Duration::from_millis(250));
        }
        assert_eq!(drawn() - before, 0, "{what}: drawn while waiting");
        if *what == "step" {
            agentwm.key(125, true);
            user_tap(&agentwm, 28);
            agentwm.key(125, false);
        } else {
            user_tap(&agentwm, 1);
        }
        shows(false);
        let done = ask(Some(ticket));
        assert_eq!(done == Reply::Ok, *what == "step", "{done:?}");

        // Withdrawn: the user stops the agents.
        start();
        let action = "stop-agents".into();
        agentwm.send(Request::Action { action });
        shows(false);
        let _ = std::fs::remove_dir_all(&dir);
    });
}

/// A screen that is locked or unplugged while its island moves stops drawing: a motion nobody
/// sees keeps no other screen awake, and an unplugged screen's island comes back at rest.
#[test]
fn a_motion_cut_short_by_a_lock_or_an_unplug_draws_no_frames() {
    side_by_side(2, &["lock", "unplug"], |how| {
        let unplug =
            std::env::temp_dir().join(format!("agentwm-isl-unplug-{how}-{}", std::process::id()));
        let _ = std::fs::remove_file(&unplug);
        // At ten refreshes a second a motion takes some seconds.
        let agentwm = piece_agentwm(
            &format!("isl-cut-{how}"),
            "dark",
            "white",
            "",
            &[
                ("AGENTWM_HEADLESS_HZ", "10"),
                ("AGENTWM_HEADLESS_ON_DEMAND", "1"),
                ("AGENTWM_HEADLESS_UNPLUG", unplug.to_str().unwrap()),
            ],
        );
        let drawn_in = |seconds: f32| {
            agentwm.send(Request::FrameStats { start: true });
            std::thread::sleep(Duration::from_secs_f32(seconds));
            agentwm.frames_counted()
        };
        wait_for(PATIENCE, || (drawn_in(0.5) == 0).then_some(())).expect("never at rest");
        let log = agentwm.dir.join("locker.log");
        assert!(matches!(piece_ask(&agentwm, None), Reply::Asked { .. }));
        assert!(drawn_in(0.3) > 0, "the question moves nothing");
        if *how == "lock" {
            agentwm.action(&format!(
                "spawn {CLIENT} --app-id locker --log-input {} --lock-session 0000ff",
                log.display()
            ));
            wait_for(PATIENCE, || {
                let text = std::fs::read_to_string(&log).unwrap_or_default();
                text.contains("session locked").then_some(())
            })
            .expect("never locked");
        } else {
            std::fs::write(&unplug, "").unwrap();
            std::thread::sleep(Duration::from_millis(300));
            std::fs::remove_file(&unplug).unwrap();
        }
        // (The screen's own change takes a few frames.)
        std::thread::sleep(Duration::from_millis(500));
        let frames = drawn_in(1.0);
        assert!(frames <= 1, "{how}: {frames} frames drawn");
    });
}
