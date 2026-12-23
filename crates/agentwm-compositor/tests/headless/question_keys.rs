//! Which input of the user's answers an agent's question or handed-over step, and when.

use std::time::Duration;

use agentwm_ipc::{Reply, Request, UserOp};

use crate::support::{Agentwm, CLIENT, PATIENCE, wait_for};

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
