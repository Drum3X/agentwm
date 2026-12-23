//! What lies under the island gets nothing of the user's pointer.

use std::time::Duration;

use agentwm_ipc::{Reply, Request};

use crate::glass_support::{island_error, piece_agentwm, piece_ask, user_tap};
use crate::island::{island_bottom, red_in};
use crate::support::{Agentwm, CLIENT, PATIENCE, after_the_no, wait_for};

const OFF: &str = "[animations]\nenabled = false\n";
/// Beside the open question, on the window.
const BESIDE: (f64, f64) = (300.0, 200.0);

struct Desk {
    agentwm: Agentwm,
}

impl Desk {
    /// One white window over the whole screen that logs its input.
    fn start(name: &str) -> Desk {
        let agentwm = piece_agentwm(name, "dark", "white", OFF, &[]);
        let log = agentwm.dir.join("under.log");
        agentwm.action(&format!(
            "spawn {CLIENT} --app-id under --title t --color ffffff --log-input {}",
            log.display()
        ));
        agentwm.wait_for_window("under");
        agentwm.action("set-layout monocle");
        wait_for(PATIENCE, || {
            let w = agentwm.window("under");
            (w.x < 100 && w.x + w.width > 1000 && w.y < 20).then_some(())
        })
        .expect("the window never filled the screen");
        Desk { agentwm }
    }

    /// What the window was told of the pointer, without the seat's name.
    fn told(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.agentwm.dir.join("under.log")).unwrap_or_default();
        log.lines()
            .filter_map(|l| l.split_once(' ').map(|(_, what)| what.to_string()))
            .filter(|l| {
                ["enter", "leave", "motion", "axis", "button"]
                    .iter()
                    .any(|k| l.starts_with(k))
            })
            .collect()
    }

    fn told_from(&self, from: usize) -> Vec<String> {
        self.told().split_off(from)
    }

    fn wait_told(&self, from: usize, what: &str, ok: impl Fn(&[String]) -> bool) -> Vec<String> {
        wait_for(PATIENCE, || {
            let told = self.told_from(from);
            ok(&told).then_some(told)
        })
        .unwrap_or_else(|| panic!("{what}: the window got {:?}", self.told_from(from)))
    }

    fn point(&self, (x, y): (f64, f64)) {
        self.agentwm.send(Request::PointerMotion { x, y });
    }

    fn wheel(&self) {
        self.agentwm
            .send(Request::PointerWheel { dx: 0.0, dy: 1.0 });
    }

    fn button(&self, pressed: bool) {
        self.agentwm.send(Request::PointerButton {
            button: 0x110,
            pressed,
        });
    }

    /// The pointer goes beside the island, and the window knows it.
    fn beside(&self) -> usize {
        let from = self.told().len();
        self.point((BESIDE.0 - 9.0, BESIDE.1));
        self.point(BESIDE);
        let x = self.local(BESIDE);
        self.wait_told(from, "beside", |t| t.contains(&x));
        self.told().len()
    }

    /// The line for a motion to `at`.
    fn local(&self, at: (f64, f64)) -> String {
        let w = self.agentwm.window("under");
        format!("motion {:.0} {:.0}", at.0 - w.x as f64, at.1 - w.y as f64)
    }

    /// Opens the question; how far down it reaches.
    fn ask(&self) -> u32 {
        let reply = after_the_no(|| piece_ask(&self.agentwm, None));
        assert!(matches!(reply, Reply::Asked { .. }), "{reply:?}");
        wait_for(PATIENCE, || {
            let b = island_bottom(&self.agentwm.screenshot(), 450, [255; 3]);
            (b > 200).then_some(b)
        })
        .expect("no question on the island")
    }

    /// The user's no, once the question takes answers (0.6 s after it came up).
    fn say_no(&self) {
        std::thread::sleep(Duration::from_millis(700));
        user_tap(&self.agentwm, 1);
    }

    /// From beside onto `at`, a scroll there and back beside: the window sees the pointer leave
    /// and come back, and nothing in between.
    fn takes_all(&self, at: (f64, f64)) {
        let from = self.beside();
        self.point(at);
        self.point((at.0 + 1.0, at.1));
        self.wheel();
        self.point(BESIDE);
        self.wheel();
        let told = self.wait_told(from, "back beside", |t| {
            t.last().is_some_and(|l| l.starts_with("axis"))
        });
        assert_eq!(told[..3], ["leave", "enter", &self.local(BESIDE)], "{at:?}");
        assert!(told[3].starts_with("axis"), "{told:?}");
        assert_eq!(told.len(), 4, "{at:?}: {told:?}");
    }
}

fn crossings(told: &[String]) -> Vec<&str> {
    let crosses = |l: &&str| ["enter", "leave"].contains(l);
    told.iter().map(String::as_str).filter(crosses).collect()
}

/// Neither motion nor scroll over the open question, a row, the gap between two, the island at
/// rest or its red "!" reaches the window there; beside them both do.
#[test]
fn motion_and_scroll_over_the_island_do_not_reach_the_window_under_it() {
    let desk = Desk::start("isl-under");
    desk.takes_all((640.0, 24.0));
    let bottom = desk.ask();
    // Down over the words, the rows and the gaps between them.
    for y in (14..bottom - 6).step_by(12) {
        desk.takes_all((640.0, y as f64));
    }
    desk.say_no();
    desk.agentwm.wait_for(
        |s| island_bottom(s, 640, [255; 3]) < 60,
        "the question gone",
    );

    island_error(&desk.agentwm);
    let wide = |b| (b, island_bottom(&desk.agentwm.screenshot(), 560, [255; 3]));
    wait_for(PATIENCE, || (wide(0).1 > 45).then_some(())).expect("no error on the island");
    user_tap(&desk.agentwm, 1);
    desk.agentwm.wait_for(
        |s| red_in(s, [550, 12, 28, 24]) > 100 && red_in(s, [600, 0, 80, 60]) == 0,
        "the error closed into a red \"!\"",
    );
    desk.takes_all((564.0, 24.0));
}

/// The question opens under a pointer at rest: the window sees it leave, and enter again once
/// the question is gone.
#[test]
fn a_question_over_a_resting_pointer_takes_it_and_gives_it_back() {
    let desk = Desk::start("isl-rest-under");
    let at = (640.0, 120.0);
    let from = desk.beside();
    desk.point(at);
    let there = desk.local(at);
    desk.wait_told(from, "on the window", |t| t.contains(&there));
    let from = desk.told().len();
    desk.ask();
    desk.wait_told(from, "the question over it", |t| t == ["leave"]);
    desk.say_no();
    let told = desk.wait_told(from, "the question gone", |t| t.len() >= 3);
    assert_eq!(told, ["leave", "enter", &there]);
}

/// A button held since the window keeps the pointer the window's over the island, also when the
/// question opens meanwhile; let go there, the pointer leaves it.
#[test]
fn a_button_held_from_the_window_goes_on_over_the_island() {
    let desk = Desk::start("isl-held");
    let from = desk.beside();
    desk.button(true);
    let at = (640.0, 120.0);
    desk.point(at);
    desk.ask();
    let over = (650.0, 130.0);
    desk.point(over);
    desk.wheel();
    let there = desk.local(over);
    let told = desk.wait_told(from, "held over the island", |t| {
        t.last().is_some_and(|l| l.starts_with("axis"))
    });
    assert!(told.contains(&there), "{told:?}");
    assert!(crossings(&told).is_empty(), "{told:?}");
    desk.button(false);
    let told = desk.wait_told(from, "let go over the island", |t| {
        t.last().is_some_and(|l| l == "leave")
    });
    assert_eq!(crossings(&told), ["leave"], "{told:?}");
    assert!(told[told.len() - 2].ends_with("false"), "{told:?}");
}
