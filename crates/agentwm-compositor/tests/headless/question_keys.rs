//! Which input of the user's answers an agent's question or handed-over step, and when.

use std::time::Duration;

use agentwm_ipc::{Reply, Request, UserOp};

use crate::support::{Agentwm, CLIENT, McpClient, PATIENCE, after_the_no, wait_for};

const ESC: u32 = 1;
const KEY_1: u32 = 2;
const KEY_4: u32 = 5;
const KEY_A: u32 = 30;
const ENTER: u32 = 28;
const KEY_B: u32 = 48;
const UP: u32 = 103;
const DOWN: u32 = 108;
const CTRL: u32 = 29;
const SHIFT: u32 = 42;
const ALT: u32 = 56;
const RIGHT_ALT: u32 = 100;
const CAPS: u32 = 58;
const SUPER: u32 = 125;
/// A little more than the time a question takes no answer.
const SETTLED: Duration = Duration::from_millis(700);

/// A compositor with agent claude and the user's window `user`, which logs its input.
fn start(name: &str, binds: &str) -> Agentwm {
    let agentwm = Agentwm::start(
        name,
        &format!(
            "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n[binds]\n{binds}"
        ),
    );
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        agentwm.dir.join("user.log").display()
    ));
    agentwm.wait_for_window("user");
    agentwm
}

fn typed(agentwm: &Agentwm) -> String {
    std::fs::read_to_string(agentwm.dir.join("user.log")).unwrap_or_default()
}

fn tap(agentwm: &Agentwm, code: u32) {
    agentwm.key(code, true);
    agentwm.key(code, false);
}

fn send(agentwm: &Agentwm, op: UserOp, ticket: Option<u64>) -> Reply {
    agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op,
        reason: String::new(),
        ticket,
    })
}

fn see(agentwm: &Agentwm, ticket: Option<u64>) -> Reply {
    send(agentwm, UserOp::Desktop, ticket)
}

/// Puts a question up; its ticket.
fn ask(agentwm: &Agentwm) -> u64 {
    match after_the_no(|| see(agentwm, None)) {
        Reply::Asked { ticket } => ticket,
        other => panic!("expected a question, got {other:?}"),
    }
}

#[test]
fn a_key_with_a_modifier_held_answers_no_question() {
    let agentwm = start("qk-mods", "\"Mod+4\" = \"focus-workspace 4\"\n");
    let ticket = ask(&agentwm);
    std::thread::sleep(SETTLED);
    for held in [CTRL, SHIFT, ALT, SUPER] {
        for code in [KEY_4, KEY_1, ENTER, 96, DOWN, ESC] {
            // Mod+Escape is the stop key.
            if (held, code) != (SUPER, ESC) {
                agentwm.chord(&[held, code]);
                assert_eq!(
                    see(&agentwm, Some(ticket)),
                    Reply::Asked { ticket },
                    "{held}+{code} answered"
                );
            }
        }
    }
    assert!(agentwm.window("user").visible, "Mod+4 ran its binding");
    // Caps Lock does not count, and no arrow above moved the highlight off "Bir kez". (The
    // keys above were typing: it takes no answer for a moment after them.)
    std::thread::sleep(SETTLED);
    tap(&agentwm, CAPS);
    tap(&agentwm, DOWN);
    tap(&agentwm, ENTER);
    assert!(matches!(see(&agentwm, Some(ticket)), Reply::Desktop { .. }));
    let ticket = ask(&agentwm);
    assert!(!agentwm.dir.join("cfg/agentwm/permissions.toml").exists());
    std::thread::sleep(SETTLED);
    tap(&agentwm, ESC);
    assert!(matches!(see(&agentwm, Some(ticket)), Reply::Error { .. }));
    // Nothing of it reached the window; the next key does.
    tap(&agentwm, KEY_A);
    wait_for(PATIENCE, || {
        typed(&agentwm).contains("seat0 key 30 true").then_some(())
    })
    .expect("the keyboard is the user's again");
    for code in [KEY_4, KEY_1, ENTER, 96, DOWN, ESC] {
        let line = format!("seat0 key {code} true");
        assert!(!typed(&agentwm).contains(&line), "{line}");
    }
}

#[test]
fn the_stop_key_stops_the_agents_over_a_question_that_just_came_up() {
    let agentwm = start("qk-stop", "\"Mod+4\" = \"stop-agents\"\n");
    let stopped = || match agentwm.send(Request::Agents) {
        Reply::Agents { agents } => agents[0].stopped,
        other => panic!("unexpected reply {other:?}"),
    };
    let ticket = ask(&agentwm);
    agentwm.chord(&[SUPER, KEY_4]);
    assert!(stopped());
    assert!(matches!(see(&agentwm, Some(ticket)), Reply::Error { .. }));
    // The question went with them: keys are the window's again.
    tap(&agentwm, KEY_A);
    wait_for(PATIENCE, || {
        typed(&agentwm).contains("seat0 key 30 true").then_some(())
    })
    .expect("the question is still up");
    agentwm.chord(&[SUPER, KEY_4]);
    assert!(!stopped());
    ask(&agentwm);
}

#[test]
fn input_that_wakes_the_monitors_answers_nothing() {
    let agentwm = start("qk-wake", "");
    let off = || agentwm.action("power-off-monitors");
    let asked = |ticket, what: &str| {
        assert_eq!(
            see(&agentwm, Some(ticket)),
            Reply::Asked { ticket },
            "{what} answered"
        );
    };
    let ticket = ask(&agentwm);
    std::thread::sleep(SETTLED);
    off();
    tap(&agentwm, KEY_1);
    asked(ticket, "the waking key");
    tap(&agentwm, KEY_1);
    asked(ticket, "a key right after waking");
    std::thread::sleep(SETTLED);
    tap(&agentwm, DOWN);
    tap(&agentwm, KEY_1);
    assert!(matches!(see(&agentwm, Some(ticket)), Reply::Desktop { .. }));

    // A click: the pointer rests on the list when the monitors go off. The rows lie one below
    // the other around the middle of the screen's top; every place there is tried.
    let click = || {
        for pressed in [true, false] {
            agentwm.send(Request::PointerButton {
                button: 272,
                pressed,
            });
        }
    };
    let ticket = ask(&agentwm);
    std::thread::sleep(SETTLED);
    // The last one is beside the island, over the window.
    let rows = (60..320).step_by(20).map(|y| (640.0, f64::from(y)));
    for (x, y) in rows.chain([(300.0, 600.0)]) {
        agentwm.send(Request::PointerMotion { x, y });
        off();
        click();
        asked(ticket, "the waking click");
    }
    // The same click with the monitors on does answer.
    std::thread::sleep(SETTLED);
    let answered = (60..320).step_by(20).any(|y| {
        let y = f64::from(y);
        agentwm.send(Request::PointerMotion { x: 640.0, y });
        click();
        see(&agentwm, Some(ticket)) != Reply::Asked { ticket }
    });
    assert!(answered, "no row was ever under the pointer");

    // A handed-over step: the waking Enter, with Super held since before, is not "done".
    let hand = |ticket| {
        let text = "Type your password".into();
        send(&agentwm, UserOp::HandOver { text }, ticket)
    };
    let Reply::Asked { ticket } = hand(None) else {
        panic!("no step")
    };
    std::thread::sleep(SETTLED);
    agentwm.key(SUPER, true);
    off();
    tap(&agentwm, ENTER);
    assert_eq!(hand(Some(ticket)), Reply::Asked { ticket });
    std::thread::sleep(SETTLED);
    tap(&agentwm, ENTER);
    agentwm.key(SUPER, false);
    assert_eq!(hand(Some(ticket)), Reply::Ok);

    // With nothing up the waking key is typed, as ever.
    off();
    tap(&agentwm, KEY_A);
    wait_for(PATIENCE, || {
        typed(&agentwm).contains("seat0 key 30 true").then_some(())
    })
    .expect("the waking key was lost");
    // The waking click over the window went nowhere.
    let log = typed(&agentwm);
    assert!(!log.contains("seat0 button"), "{log}");
}

fn click(agentwm: &Agentwm, y: f64) {
    agentwm.send(Request::PointerMotion { x: 640.0, y });
    click_here(agentwm);
}

fn click_here(agentwm: &Agentwm) {
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    }
}

fn hand(agentwm: &Agentwm, ticket: Option<u64>) -> Reply {
    let text = "Type your password".into();
    send(agentwm, UserOp::HandOver { text }, ticket)
}

fn start_step(agentwm: &Agentwm) -> u64 {
    match hand(agentwm, None) {
        Reply::Asked { ticket } => ticket,
        other => panic!("no step: {other:?}"),
    }
}

/// Clicks down the screen's middle until `done`; where that was.
fn click_until(agentwm: &Agentwm, mut done: impl FnMut() -> bool) -> f64 {
    (60..400)
        .step_by(10)
        .map(f64::from)
        .find(|y| {
            click(agentwm, *y);
            done()
        })
        .expect("no row was ever under the pointer")
}

#[test]
fn a_step_that_came_up_or_back_takes_no_answer_yet() {
    let agentwm = start("qk-step", "");
    // Where the step has a row, found by answering one.
    let step = start_step(&agentwm);
    agentwm.refreshes(2);
    std::thread::sleep(SETTLED);
    let mut answer = Reply::Ok;
    let row = click_until(&agentwm, || {
        answer = hand(&agentwm, Some(step));
        answer != Reply::Asked { ticket: step }
    });
    // A click on that row once the list is drawn, but before the step has settled.
    let early = |step, came: std::time::Instant, what: &str| {
        agentwm.refreshes(2);
        click(&agentwm, row);
        assert!(came.elapsed() < Duration::from_millis(550), "too slow");
        assert_eq!(
            hand(&agentwm, Some(step)),
            Reply::Asked { ticket: step },
            "{what} answered the step"
        );
    };
    let came = std::time::Instant::now();
    let step = start_step(&agentwm);
    early(step, came, "a click on a step that just came up");
    ask(&agentwm);
    std::thread::sleep(SETTLED);
    let came = std::time::Instant::now();
    tap(&agentwm, ESC);
    early(step, came, "a click as the question went");
    // Settled, the same click does answer.
    std::thread::sleep(SETTLED);
    click(&agentwm, row);
    assert_eq!(hand(&agentwm, Some(step)), answer);
    drop(agentwm);
    // A chord already on its way as the step came up.
    let agentwm = start("qk-step-keys", "");
    let step = start_step(&agentwm);
    let waiting = |what: &str| {
        assert_eq!(
            hand(&agentwm, Some(step)),
            Reply::Asked { ticket: step },
            "{what} answered the step"
        );
    };
    for answer in [28, 14] {
        agentwm.chord(&[SUPER, answer]);
        waiting("a key on a step that just came up");
    }
    for answer in [28, 14] {
        let ticket = ask(&agentwm);
        std::thread::sleep(SETTLED);
        tap(&agentwm, ESC);
        agentwm.chord(&[SUPER, answer]);
        waiting("a key as the question went");
        assert!(matches!(see(&agentwm, Some(ticket)), Reply::Error { .. }));
    }
}

/// One refresh a second: the question's rows are still drawn when the step has settled.
#[test]
fn a_click_counts_only_for_the_list_that_is_drawn() {
    let agentwm = Agentwm::start_with_env(
        "qk-drawn",
        "[animations]\nenabled = false\n",
        &[("AGENTWM_HEADLESS_HZ", "1")],
    );
    let step = start_step(&agentwm);
    let refresh = || {
        agentwm.send(Request::FrameStats { start: true });
        wait_for(PATIENCE, || {
            let Reply::FrameStats { screens } = agentwm.send(Request::FrameStats { start: false })
            else {
                panic!("no frame stats")
            };
            agentwm.send(Request::FrameStats { start: true });
            screens.iter().any(|s| s.frames > 0).then_some(())
        })
        .expect("no refresh")
    };
    let waiting = || hand(&agentwm, Some(step)) == Reply::Asked { ticket: step };
    // Where the question's list has a row, found by answering one.
    let ticket = ask(&agentwm);
    refresh();
    refresh();
    let row = click_until(&agentwm, || {
        see(&agentwm, Some(ticket)) != Reply::Asked { ticket }
    });
    ask(&agentwm);
    refresh();
    refresh();
    let began = std::time::Instant::now();
    tap(&agentwm, ESC);
    std::thread::sleep(Duration::from_millis(650));
    click(&agentwm, row);
    assert!(
        began.elapsed() < Duration::from_millis(950),
        "too slow to tell"
    );
    assert!(waiting(), "a click on the question's row answered the step");
    refresh();
    refresh();
    click_until(&agentwm, || !waiting());
}

#[test]
fn an_agent_cannot_move_the_focus_and_a_question_stays_on_its_screen() {
    let agentwm = Agentwm::start_full(
        "qk-move",
        "[animations]\nenabled = false\n[agents]\nnames = [\"claude\", \"codex\"]\n",
        &[],
        "1280x720,1280x720",
    );
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/permissions.toml"),
        "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"desktop\"\n",
    )
    .unwrap();
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let window = agentwm.window("user").id;
    let codex = |ticket| {
        agentwm.send(Request::UserDesktop {
            agent: "codex".into(),
            op: UserOp::Desktop,
            reason: String::new(),
            ticket,
        })
    };
    let Reply::Asked { ticket } = codex(None) else {
        panic!("no question")
    };
    let moves = [
        UserOp::Action {
            action: "focus-output-right".into(),
        },
        UserOp::Focus { window },
        UserOp::Launch {
            command: vec!["true".into()],
        },
    ];
    for op in &moves {
        let reply = send(&agentwm, op.clone(), None);
        assert!(
            matches!(&reply, Reply::Error { message } if message.contains("question on screen")),
            "{op:?}: {reply:?}"
        );
    }
    // The focus going back and forth (a program can do that by activating its windows) neither
    // takes the question along nor keeps it from settling.
    let began = std::time::Instant::now();
    while began.elapsed() < SETTLED {
        agentwm.action("focus-output-right");
        agentwm.action("focus-output-left");
        std::thread::sleep(Duration::from_millis(50));
    }
    agentwm.action("focus-output-right");
    agentwm.refreshes(2);
    // Its rows are on the first screen still, and take an answer there.
    click_until(&agentwm, || codex(Some(ticket)) != Reply::Asked { ticket });
    for op in moves {
        let reply = send(&agentwm, op.clone(), None);
        assert!(!matches!(reply, Reply::Error { .. }), "{op:?}: {reply:?}");
    }
}

/// An answer its agent never collects is forgotten after the time a step stays unasked for.
#[test]
fn an_answered_step_nobody_asks_about_is_forgotten() {
    let agentwm = Agentwm::start_with_env(
        "qk-forgotten",
        "[animations]\nenabled = false\n",
        &[("AGENTWM_HEADLESS_HAND_OVER_WAIT_MS", "1500")],
    );
    for (wait, collected) in [(0, true), (2000, false)] {
        let step = start_step(&agentwm);
        std::thread::sleep(SETTLED);
        agentwm.chord(&[SUPER, ENTER]);
        std::thread::sleep(Duration::from_millis(wait));
        let reply = hand(&agentwm, Some(step));
        assert_eq!(reply == Reply::Ok, collected, "after {wait} ms: {reply:?}");
    }
}

#[test]
fn the_stop_key_comes_before_an_open_error_and_only_a_plain_esc_closes_it() {
    let agentwm = start("qk-error", "");
    let island = || agentwm.screenshot().rgb(520, 24);
    let before = island();
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    let good = std::fs::read_to_string(&cfg).unwrap();
    std::fs::write(&cfg, format!("{good}\n[layout]\nouter_gap = \"wide\"\n")).unwrap();
    wait_for(PATIENCE, || (island() != before).then_some(())).expect("no error on the island");
    let escapes = || typed(&agentwm).matches("seat0 key 1 true").count();
    agentwm.chord(&[SHIFT, ESC]);
    wait_for(PATIENCE, || (escapes() == 1).then_some(())).expect("Shift+Esc is the window's");
    assert_ne!(island(), before, "Shift+Esc closed the error");
    agentwm.chord(&[SUPER, ESC]);
    let Reply::Agents { agents } = agentwm.send(Request::Agents) else {
        panic!("no agents")
    };
    assert!(agents[0].stopped, "the stop key only closed the error");
}

/// The agent's side is `agentwm mcp` itself, asking for the answer again and again.
#[test]
fn an_agents_input_waits_for_the_answer_and_goes_through_once() {
    use serde_json::json;
    let agentwm = start("qk-input", "");
    let window = agentwm.window("user").id;
    let presses = || typed(&agentwm).matches("seat0 key 30 true").count();
    let mut mcp = McpClient::start(&agentwm, "claude");
    let waiting = std::thread::spawn(move || {
        let input = json!({ "window": window, "action": "type", "text": "a" });
        mcp.ok("user_input", input)
    });
    // Long enough for several polls; nothing is typed meanwhile.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(presses(), 0, "typed before the answer");
    wait_for(PATIENCE, || {
        if waiting.is_finished() {
            return Some(());
        }
        tap(&agentwm, DOWN);
        tap(&agentwm, KEY_1);
        // Keys without a pause are typing.
        std::thread::sleep(SETTLED);
        None
    })
    .expect("the question was never answered");
    waiting.join().expect("user_input failed");
    wait_for(PATIENCE, || (presses() > 0).then_some(())).expect("nothing typed");
    assert_eq!(presses(), 1);
}

#[test]
fn an_allowed_input_waits_behind_the_next_question_and_a_step() {
    let agentwm = Agentwm::start(
        "qk-behind",
        "[animations]\nenabled = false\n[agents]\nnames = [\"claude\", \"codex\"]\n",
    );
    let log = agentwm.dir.join("user.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log.display()
    ));
    agentwm.wait_for_window("user");
    let window = agentwm.window("user").id;
    let input = |ticket| {
        let events = vec![agentwm_ipc::SeatEvent::Text { text: "a".into() }];
        send(&agentwm, UserOp::Input { window, events }, ticket)
    };
    let codex = |op, ticket| {
        agentwm.send(Request::UserDesktop {
            agent: "codex".into(),
            op,
            reason: String::new(),
            ticket,
        })
    };
    let presses = || typed(&agentwm).matches("seat0 key 30 true").count();
    let Reply::Asked { ticket } = input(None) else {
        panic!("no question")
    };
    let waits = |what: &str| {
        assert_eq!(input(Some(ticket)), Reply::Asked { ticket }, "{what}");
        assert_eq!(presses(), 0, "{what}: typed");
    };
    waits("its own question is up");
    let text = "Type your password".into();
    let step = UserOp::HandOver { text };
    let Reply::Asked { ticket: handed } = codex(step.clone(), None) else {
        panic!("no step")
    };
    assert!(matches!(codex(UserOp::Desktop, None), Reply::Asked { .. }));
    std::thread::sleep(SETTLED);
    tap(&agentwm, KEY_1);
    waits("allowed, but the next question is up");
    std::thread::sleep(SETTLED);
    tap(&agentwm, ESC);
    waits("allowed, but a step is up");
    // Without a ticket it is refused as ever.
    assert!(matches!(input(None), Reply::Error { .. }));
    std::thread::sleep(SETTLED);
    agentwm.chord(&[SUPER, ENTER]);
    assert_eq!(codex(step, Some(handed)), Reply::Ok);
    assert_eq!(input(Some(ticket)), Reply::Ok);
    wait_for(PATIENCE, || (presses() == 1).then_some(())).expect("nothing typed");
    // "Bir kez" was that one time.
    assert!(matches!(input(Some(ticket)), Reply::Asked { .. }));
    assert_eq!(presses(), 1);
}

#[test]
fn typing_on_without_looking_up_answers_nothing() {
    let agentwm = start("qk-typing", "\"Mod+4\" = \"focus-workspace 4\"\n");
    // Longer than the question needs to settle, never still for as long as that.
    let type_on = |keys: &[u32]| {
        for _ in 0..6 {
            agentwm.chord(keys);
            std::thread::sleep(Duration::from_millis(150));
        }
    };
    let ticket = ask(&agentwm);
    let asked = |what: &str| {
        assert_eq!(
            see(&agentwm, Some(ticket)),
            Reply::Asked { ticket },
            "{what}"
        );
    };
    type_on(&[KEY_A]);
    tap(&agentwm, KEY_4);
    asked("a digit in a sentence");
    type_on(&[KEY_4]);
    asked("digits all along");
    std::thread::sleep(SETTLED);
    for typed in [&[KEY_A][..], &[SHIFT, KEY_4]] {
        agentwm.chord(typed);
        tap(&agentwm, ENTER);
        asked("Enter at the end of a sentence");
        std::thread::sleep(SETTLED);
    }
    // Someone who answers is as quick as ever: a bare modifier is not typing, nor are arrows.
    // (The first arrow only brings the highlight back.)
    for code in [SHIFT, DOWN, DOWN, UP, ENTER] {
        tap(&agentwm, code);
    }
    assert!(matches!(see(&agentwm, Some(ticket)), Reply::Desktop { .. }));

    // A step takes no chord of someone in the middle of others.
    let step = start_step(&agentwm);
    type_on(&[SUPER, KEY_4]);
    agentwm.chord(&[SUPER, ENTER]);
    assert_eq!(hand(&agentwm, Some(step)), Reply::Asked { ticket: step });
    std::thread::sleep(SETTLED);
    agentwm.chord(&[SUPER, ENTER]);
    assert_eq!(hand(&agentwm, Some(step)), Reply::Ok);
}

/// AltGr+4 is "$" on the Turkish layout; right Alt may also be the key that changes layouts.
#[test]
fn a_key_with_right_alt_held_answers_no_question() {
    for (name, layout) in [
        ("qk-altgr", "layout = \"tr\""),
        ("qk-ralt", "layout = \"us,de\"\noptions = \"grp:toggle\""),
    ] {
        let agentwm = Agentwm::start(
            name,
            &format!("[animations]\nenabled = false\n[input.keyboard]\n{layout}\n"),
        );
        let ticket = ask(&agentwm);
        for code in [KEY_4, ENTER] {
            std::thread::sleep(SETTLED);
            agentwm.chord(&[RIGHT_ALT, code]);
            assert_eq!(
                see(&agentwm, Some(ticket)),
                Reply::Asked { ticket },
                "{layout}: AltGr+{code} answered"
            );
        }
        std::thread::sleep(SETTLED);
        tap(&agentwm, DOWN);
        tap(&agentwm, KEY_1);
        assert!(matches!(see(&agentwm, Some(ticket)), Reply::Desktop { .. }));
    }
}

#[test]
fn a_pointer_that_rests_where_a_row_appears_does_not_answer() {
    let agentwm = start("qk-rest", "");
    let ticket = ask(&agentwm);
    agentwm.refreshes(2);
    std::thread::sleep(SETTLED);
    let asked = |ticket| see(&agentwm, Some(ticket)) == Reply::Asked { ticket };
    let row = click_until(&agentwm, || !asked(ticket));
    let ticket = ask(&agentwm);
    agentwm.refreshes(2);
    std::thread::sleep(SETTLED);
    click_here(&agentwm);
    assert!(asked(ticket), "a click where the pointer rested answered");
    click(&agentwm, row + 1.0);
    assert!(!asked(ticket), "the pointer moved onto the row");
}

#[test]
fn a_question_takes_no_answer_without_a_screen_and_settles_on_the_one_that_is_back() {
    let name = "qk-unplug";
    let dir = std::env::temp_dir().join(format!("agentwm-{name}-{}", std::process::id()));
    let unplug = dir.join("unplug");
    let agentwm = Agentwm::start_with_env(
        name,
        "[animations]\nenabled = false\n",
        &[("AGENTWM_HEADLESS_UNPLUG", unplug.to_str().unwrap())],
    );
    let screens = |there: bool| {
        wait_for(PATIENCE, || {
            let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
                panic!("no outputs")
            };
            (outputs.iter().any(|o| o.name == "HEADLESS-1") == there).then_some(())
        })
        .expect("the screen did not come or go")
    };
    let ticket = ask(&agentwm);
    let step = |ticket| hand(&agentwm, ticket);
    for up in ["question", "step"] {
        let (ticket, answer): (u64, &[u32]) = if up == "step" {
            (start_step(&agentwm), &[SUPER, ENTER])
        } else {
            (ticket, &[KEY_1])
        };
        let state = || match up {
            "step" => step(Some(ticket)),
            _ => see(&agentwm, Some(ticket)),
        };
        let asked = |what: &str| assert_eq!(state(), Reply::Asked { ticket }, "{up}: {what}");
        std::thread::sleep(SETTLED);
        std::fs::write(&unplug, "").unwrap();
        screens(false);
        agentwm.chord(answer);
        asked("answered as the screen went");
        std::thread::sleep(SETTLED);
        agentwm.chord(answer);
        asked("answered without a screen");
        std::thread::sleep(SETTLED);
        std::fs::remove_file(&unplug).unwrap();
        screens(true);
        agentwm.chord(answer);
        asked("answered as the screen came back");
        std::thread::sleep(SETTLED);
        if up == "question" {
            tap(&agentwm, DOWN);
        }
        agentwm.chord(answer);
        assert_ne!(state(), Reply::Asked { ticket }, "{up}: never answered");
    }
}

/// A press whose release never comes (its keyboard went) leaves nothing behind for the next.
#[test]
fn a_press_that_reaches_a_window_is_followed_by_its_release() {
    let agentwm = start("qk-release", "");
    let ticket = ask(&agentwm);
    agentwm.send(Request::PointerMotion { x: 300.0, y: 600.0 });
    let button = |pressed| {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        })
    };
    agentwm.action("power-off-monitors");
    button(true);
    agentwm.key(KEY_A, true);
    std::thread::sleep(SETTLED);
    tap(&agentwm, DOWN);
    tap(&agentwm, KEY_1);
    assert!(matches!(see(&agentwm, Some(ticket)), Reply::Desktop { .. }));
    agentwm.send(Request::PointerMotion { x: 300.0, y: 601.0 });
    for pressed in [true, false] {
        button(pressed);
        agentwm.key(KEY_A, pressed);
    }
    // What the window gets after both.
    tap(&agentwm, KEY_B);
    let log = wait_for(PATIENCE, || {
        Some(typed(&agentwm)).filter(|t| t.contains("seat0 key 48 false"))
    })
    .expect("the window gets no keys");
    let count = |line: &str| log.matches(line).count();
    assert_eq!(count("seat0 button 272 true"), 1, "{log}");
    assert_eq!(count("seat0 button 272 false"), 1, "{log}");
    // Smithay drops the second press of a key that never came up, so neither half arrives.
    let halves = ["true", "false"].map(|p| count(&format!("seat0 key 30 {p}")));
    assert_eq!(halves[0], halves[1], "{log}");
}

fn from(agentwm: &Agentwm, agent: &str, op: UserOp, ticket: Option<u64>) -> Reply {
    agentwm.send(Request::UserDesktop {
        agent: agent.into(),
        op,
        reason: String::new(),
        ticket,
    })
}

/// Agents claude, who may touch the desktop, and codex.
fn two_agents(name: &str) -> Agentwm {
    let agentwm = Agentwm::start(
        name,
        "[animations]\nenabled = false\n[agents]\nnames = [\"claude\", \"codex\"]\n",
    );
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/permissions.toml"),
        "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"desktop\"\n",
    )
    .unwrap();
    agentwm
}

#[test]
fn an_allowed_agent_moves_no_focus_while_a_step_is_up() {
    let agentwm = two_agents("qk-focus");
    for app in ["one", "two"] {
        agentwm.spawn_client(app, "ff0000");
        agentwm.wait_for_window(app);
    }
    let window = agentwm.window("one").id;
    let text = "Type your password".to_string();
    let Reply::Asked { ticket: step } = from(
        &agentwm,
        "codex",
        UserOp::HandOver { text: text.clone() },
        None,
    ) else {
        panic!("no step")
    };
    let moves = [
        UserOp::Focus { window },
        UserOp::Close { window },
        UserOp::Action {
            action: "focus-workspace 3".into(),
        },
        UserOp::Launch {
            command: vec!["true".into()],
        },
    ];
    for op in &moves {
        let reply = send(&agentwm, op.clone(), None);
        assert!(
            matches!(&reply, Reply::Error { message } if message.contains("on screen")),
            "{op:?}: {reply:?}"
        );
        assert!(agentwm.window("two").focused, "{op:?}");
    }
    std::thread::sleep(SETTLED);
    agentwm.chord(&[SUPER, ENTER]);
    let done = from(&agentwm, "codex", UserOp::HandOver { text }, Some(step));
    assert_eq!(done, Reply::Ok);
    for op in moves {
        assert_eq!(send(&agentwm, op.clone(), None), Reply::Ok, "{op:?}");
    }
}

#[test]
fn a_step_done_on_the_agents_own_screen_reaches_the_agent() {
    let agentwm = start("qk-takeover", "");
    let step = start_step(&agentwm);
    agentwm.action("take-over-agent");
    let refused = see(&agentwm, None);
    assert!(
        matches!(refused, Reply::Error { .. }),
        "not taken over: {refused:?}"
    );
    assert_eq!(hand(&agentwm, Some(step)), Reply::Asked { ticket: step });
    std::thread::sleep(SETTLED);
    agentwm.chord(&[SUPER, ENTER]);
    assert_eq!(hand(&agentwm, Some(step)), Reply::Ok);
    // Stopped agents hand nothing over.
    agentwm.action("stop-agents");
    assert!(matches!(hand(&agentwm, None), Reply::Error { .. }));
}

#[test]
fn a_request_with_a_lasting_yes_waits_behind_a_step_too() {
    let agentwm = two_agents("qk-lasting");
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let window = agentwm.window("user").id;
    let input = |ticket| {
        let events = vec![agentwm_ipc::SeatEvent::Text { text: "a".into() }];
        send(&agentwm, UserOp::Input { window, events }, ticket)
    };
    let Reply::Asked { ticket } = input(None) else {
        panic!("no question")
    };
    let text = "Type your password".to_string();
    let step = UserOp::HandOver { text };
    let Reply::Asked { ticket: handed } = from(&agentwm, "codex", step.clone(), None) else {
        panic!("no step")
    };
    std::thread::sleep(SETTLED);
    tap(&agentwm, KEY_4);
    assert_eq!(input(Some(ticket)), Reply::Asked { ticket });
    assert!(matches!(input(None), Reply::Error { .. }));
    std::thread::sleep(SETTLED);
    agentwm.chord(&[SUPER, ENTER]);
    // Answered, but codex has not heard yet: claude's step may not take its place.
    let busy = hand(&agentwm, None);
    assert!(
        matches!(&busy, Reply::Error { message } if message.contains("busy")),
        "{busy:?}"
    );
    assert_eq!(from(&agentwm, "codex", step, Some(handed)), Reply::Ok);
    assert_eq!(input(Some(ticket)), Reply::Ok);
    start_step(&agentwm);
}

/// Enter and digits after a pause may still be more of what was typed.
#[test]
fn a_question_typed_over_needs_an_arrow_or_the_pointer_first() {
    let agentwm = start("qk-over", "");
    let asked = |ticket, what: &str| {
        let reply = see(&agentwm, Some(ticket));
        assert_eq!(reply, Reply::Asked { ticket }, "{what}");
    };
    let answered = |ticket| {
        let reply = see(&agentwm, Some(ticket));
        assert!(matches!(reply, Reply::Desktop { .. }), "{reply:?}");
    };
    let answers_nothing = |ticket, what: &str| {
        for code in [ENTER, 96, KEY_4] {
            std::thread::sleep(SETTLED);
            tap(&agentwm, code);
            asked(ticket, &format!("{what}, then {code}"));
        }
        std::thread::sleep(SETTLED);
    };

    let ticket = ask(&agentwm);
    std::thread::sleep(SETTLED);
    tap(&agentwm, KEY_A);
    answers_nothing(ticket, "typed while it was up");
    tap(&agentwm, DOWN);
    // Typing on takes it back.
    tap(&agentwm, KEY_A);
    answers_nothing(ticket, "typed after an arrow");
    tap(&agentwm, DOWN);
    tap(&agentwm, ENTER);
    answered(ticket);

    // Just before it came up, Shift included; a shortcut is no typing.
    for typed in [&[KEY_A][..], &[SHIFT, KEY_B]] {
        std::thread::sleep(Duration::from_millis(1100));
        agentwm.chord(typed);
        let ticket = ask(&agentwm);
        answers_nothing(ticket, "typed before it came up");
        tap(&agentwm, UP);
        tap(&agentwm, KEY_1);
        answered(ticket);
    }
    std::thread::sleep(Duration::from_millis(1100));
    for held in [CTRL, ALT, SUPER] {
        agentwm.chord(&[held, KEY_B]);
    }
    let ticket = ask(&agentwm);
    std::thread::sleep(SETTLED);
    tap(&agentwm, ENTER);
    answered(ticket);

    // Esc says no all the same.
    let ticket = ask(&agentwm);
    tap(&agentwm, KEY_A);
    std::thread::sleep(SETTLED);
    tap(&agentwm, ESC);
    assert!(matches!(see(&agentwm, Some(ticket)), Reply::Error { .. }));
}

#[test]
fn the_pointer_on_a_row_picks_it_also_after_typing() {
    let agentwm = start("qk-over-pointer", "");
    let ticket = ask(&agentwm);
    agentwm.refreshes(2);
    std::thread::sleep(SETTLED);
    let asked = |ticket| see(&agentwm, Some(ticket)) == Reply::Asked { ticket };
    let row = click_until(&agentwm, || !asked(ticket));
    agentwm.send(Request::PointerMotion { x: 300.0, y: 600.0 });

    let ticket = ask(&agentwm);
    agentwm.refreshes(2);
    tap(&agentwm, KEY_A);
    std::thread::sleep(SETTLED);
    agentwm.send(Request::PointerMotion { x: 640.0, y: 600.0 });
    tap(&agentwm, ENTER);
    assert!(asked(ticket), "the pointer was on no row");
    std::thread::sleep(SETTLED);
    agentwm.send(Request::PointerMotion { x: 640.0, y: row });
    tap(&agentwm, ENTER);
    assert!(!asked(ticket), "Enter on the row the pointer picked");
}

/// Neither on its own screen nor, allowed to, in the user's window.
#[test]
fn an_agents_keys_are_not_the_users_typing() {
    use agentwm_ipc::SeatEvent;
    let agentwm = two_agents("qk-over-agent");
    let file = agentwm.dir.join("cfg/agentwm/permissions.toml");
    let rule = "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"app:user\"\n";
    std::fs::write(file, rule).unwrap();
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let window = agentwm.window("user").id;
    let text = || SeatEvent::Text { text: "a".into() };
    let own = || {
        agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event: text(),
        })
    };
    let events = vec![text()];
    let typed = send(&agentwm, UserOp::Input { window, events }, None);
    assert_eq!(typed, Reply::Ok);
    assert_eq!(own(), Reply::Ok);
    let Reply::Asked { ticket } = from(&agentwm, "codex", UserOp::Desktop, None) else {
        panic!("no question")
    };
    std::thread::sleep(SETTLED);
    // Turned away while the question is up.
    assert!(matches!(own(), Reply::Error { .. }));
    tap(&agentwm, KEY_1);
    let seen = from(&agentwm, "codex", UserOp::Desktop, Some(ticket));
    assert!(matches!(seen, Reply::Desktop { .. }), "{seen:?}");
}
