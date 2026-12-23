//! Which input of the user's answers an agent's question or handed-over step, and when.

use std::time::Duration;

use agentwm_ipc::{Reply, Request, UserOp};

use crate::support::{Agentwm, CLIENT, McpClient, PATIENCE, wait_for};

const ESC: u32 = 1;
const KEY_1: u32 = 2;
const KEY_4: u32 = 5;
const KEY_A: u32 = 30;
const ENTER: u32 = 28;
const DOWN: u32 = 108;
const CTRL: u32 = 29;
const SHIFT: u32 = 42;
const ALT: u32 = 56;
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
    match see(agentwm, None) {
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
    // Caps Lock does not count, and no arrow above moved the highlight off "Bir kez".
    tap(&agentwm, CAPS);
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
    for y in (60..320).step_by(20) {
        let y = f64::from(y);
        agentwm.send(Request::PointerMotion { x: 640.0, y });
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
}

fn click(agentwm: &Agentwm, y: f64) {
    agentwm.send(Request::PointerMotion { x: 640.0, y });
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
fn click_until(agentwm: &Agentwm, done: impl Fn() -> bool) -> f64 {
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
    let step = start_step(&agentwm);
    let waiting = |what: &str| {
        assert_eq!(
            hand(&agentwm, Some(step)),
            Reply::Asked { ticket: step },
            "{what} answered the step"
        );
    };
    for y in (60..400).step_by(10) {
        click(&agentwm, f64::from(y));
    }
    waiting("a click on a step that just came up");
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
    // Clicks all over the island right after the question went.
    let ticket = ask(&agentwm);
    std::thread::sleep(SETTLED);
    tap(&agentwm, ESC);
    for y in (60..400).step_by(10) {
        click(&agentwm, f64::from(y));
    }
    waiting("a click as the question went");
    assert!(matches!(see(&agentwm, Some(ticket)), Reply::Error { .. }));
    // Settled, the same clicks do answer.
    std::thread::sleep(SETTLED);
    click_until(&agentwm, || {
        hand(&agentwm, Some(step)) != Reply::Asked { ticket: step }
    });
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
fn an_agent_cannot_move_a_question_and_a_moved_one_settles_again() {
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
    // The user takes it to the other screen: no answer yet, then one.
    std::thread::sleep(SETTLED);
    agentwm.action("focus-output-right");
    tap(&agentwm, KEY_1);
    assert_eq!(
        codex(Some(ticket)),
        Reply::Asked { ticket },
        "answered unseen"
    );
    std::thread::sleep(SETTLED);
    tap(&agentwm, KEY_1);
    assert!(matches!(codex(Some(ticket)), Reply::Desktop { .. }));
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
        tap(&agentwm, KEY_1);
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
