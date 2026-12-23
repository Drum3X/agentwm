//! The island while a program shares the screen: a side islet with the red dot, for as long as
//! it does, beside whatever the island shows.

use std::path::Path;
use std::time::Duration;

use agentwm_ipc::Reply;

use crate::glass_support::{
    island_cast, island_error, island_note, piece_agentwm, piece_ask, user_tap,
};
use crate::island::{
    IslandFrame, island_frames, island_motion, island_runs, island_width, piece_sheet, red_in,
};
use crate::measure::{close, island_red, read_ppm};
use crate::support::{Agentwm, CLIENT, Image, PATIENCE, island_rested, side_by_side, wait_for};

const OFF: &str = "[animations]\nenabled = false\n";

/// A focused window with a title below the island, sharing the screen if `cast`.
fn titled(agentwm: &Agentwm, id: &str, cast: bool) {
    let cast = match cast {
        true => format!("--cast {}", agentwm.dir.join("cast.log").display()),
        false => String::new(),
    };
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id {id} --title 'agentwm — a title' --fixed 300x200 {cast}"
    ));
    agentwm.wait_for_window(id);
}

/// While a program shares the screen the red dot is in a small island on the right, beside the
/// title, a question and a note alike; the island itself stays as it was. Neither is in the
/// picture programs get, and the stop key ends it.
#[test]
fn sharing_puts_the_dot_beside_the_island_whatever_it_shows() {
    let agentwm = piece_agentwm("isl-share", "dark", "white", OFF, &[]);
    let white = [255; 3];
    let empty = island_width(&agentwm.screenshot(), white);
    // The dot in a circle of its own, the one thing beside an island `ok` wide.
    let beside = |shot: &Image, ok: &dyn Fn(u32) -> bool| {
        let runs = island_runs(shot, 13, white);
        runs.len() == 2 && ok(island_width(shot, white)) && {
            let (a, b) = runs[1];
            (16..=40).contains(&(b - a + 1)) && red_in(shot, [a, 16, b - a + 1, 16]) > 20
        }
    };
    let at_rest = |shot: &Image| beside(shot, &|w| w == empty);
    let grown = |shot: &Image| beside(shot, &|w| w > 200);
    island_cast(&agentwm);
    agentwm.wait_for(at_rest, "the dot beside the resting island");
    let Reply::Asked { ticket } = piece_ask(&agentwm, None) else {
        panic!("no question")
    };
    agentwm.wait_for(grown, "the dot beside the question");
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
    agentwm.wait_for(at_rest, "the dot still there once the question went");
    island_note(&agentwm);
    agentwm.wait_for(grown, "the dot beside the note");
    agentwm.wait_for(at_rest, "the dot still there once the note went");
    // The stop key still stops it.
    agentwm.action("stop-casts");
    agentwm.wait_for(
        |shot| {
            island_red(shot) == 0
                && island_runs(shot, 13, white).len() == 1
                && island_width(shot, white) == empty
        },
        "the island alone again",
    );
}

/// On a stepped 144 Hz clock: the share going on and off at rest and beside a question leaves
/// the island's content alone, and the islet is never without its dot. No frame of any motion
/// shows the body without content. What opens and closes
/// beside the dot moves exactly as it does without it. The dot is painted once. A sheet of each
/// motion goes to target/karsilastirma/b3/frames/.
#[test]
fn the_share_dot_parts_and_melts_and_the_island_keeps_its_content() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/b3/frames");
    std::fs::create_dir_all(&out).unwrap();
    let stories = [
        ("rest", true),
        ("asked", true),
        ("question", true),
        ("question", false),
        ("note", true),
        ("note", false),
        ("error", true),
        ("error", false),
    ];
    let moved = side_by_side(4, &stories, |&(part, shared)| {
        let name = format!("isl-dot-{part}-{shared}");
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
                ("AGENTWM_HEADLESS_DUMP", "300,0,680,340"),
            ],
        );
        titled(&agentwm, "first", false);
        island_rested(&dir);
        // The motion `act` sets off, up to the rest that is `ok`: its frames counted,
        // none of them with nothing on the island, and how many paints it took.
        let motion = |what: &str, act: &dyn Fn(), ok: &dyn Fn(&IslandFrame) -> bool| {
            let before = island_frames(&dir).last().unwrap().paints;
            let mut frames = island_motion(&dir, act);
            while !ok(frames.last().unwrap()) {
                frames.extend(island_motion(&dir, || {}));
            }
            let empty: Vec<_> = frames.iter().filter(|f| f.shown <= 0.004).collect();
            let faintest = frames.iter().map(|f| f.shown).fold(1.0, f64::min);
            let paints = frames.last().unwrap().paints - before;
            eprintln!(
                "{part}, shared {shared}, {what}: {} frames, {} empty, strongest at least \
                 {faintest:.2}, {paints} paints",
                frames.len(),
                empty.len(),
            );
            for f in &frames {
                assert!(
                    f.right < 0.999 || f.dot > 0.99,
                    "{part} {what}: no dot: {f:?}"
                );
            }
            let cycles: Vec<_> = frames.iter().map(|f| f.cycle).collect();
            let region = match part {
                "asked" | "question" => [300, 0, 680, 340],
                _ => [340, 0, 600, 100],
            };
            if shared {
                piece_sheet(
                    &dir,
                    &cycles,
                    region,
                    &out.join(format!("{part}-{what}.png")),
                );
            }
            assert_eq!(
                empty.len(),
                0,
                "{part}, shared {shared}, {what}: empty frames"
            );
            (frames.len(), paints)
        };
        let share = |on: bool| {
            if on {
                let cast = || titled(&agentwm, "caster", true);
                motion("on", &cast, &|f| f.right > 0.999)
            } else {
                let stop = || {
                    agentwm.action("stop-casts");
                };
                motion("off", &stop, &|f| f.right < 0.002)
            }
        };
        let ask = || drop(piece_ask(&agentwm, None));
        let mut moved = Vec::new();
        match part {
            "rest" => {
                assert_eq!(share(true).1, 1, "only the dot painted");
                share(false);
            }
            "asked" => {
                motion("open", &ask, &|f| f.h > 250.0);
                assert_eq!(share(true).1, 1, "only the dot painted");
                share(false);
            }
            _ if shared => assert_eq!(share(true).1, 1, "only the dot painted"),
            _ => {}
        }
        let low = |f: &IslandFrame| f.h < 33.0;
        let mut opens = |what, act: &dyn Fn(), ok: &dyn Fn(&IslandFrame) -> bool| {
            moved.push((motion(what, act, ok), what));
        };
        match part {
            "question" => {
                opens("open", &ask, &|f| f.h > 250.0);
                // (A question takes no answer this early.)
                std::thread::sleep(Duration::from_millis(700));
                opens("close", &|| user_tap(&agentwm, 1), &low);
            }
            "note" => opens("open-close", &|| island_note(&agentwm), &low),
            "error" => {
                opens("open", &|| drop(island_error(&agentwm)), &|f| f.h > 40.0);
                opens("close", &|| user_tap(&agentwm, 1), &low);
            }
            _ => {}
        }
        let _ = std::fs::remove_dir_all(&dir);
        moved
    });
    for i in [2, 4, 6] {
        assert_eq!(
            moved[i],
            moved[i + 1],
            "{}: the dot changed it",
            stories[i].0
        );
    }
}
