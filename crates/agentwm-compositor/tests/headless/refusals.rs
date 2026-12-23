//! What the user refused is not put to them again for a while, and a single yes lasts until the
//! request it was given for is really done.

use std::time::Duration;

use agentwm_ipc::{Reply, Request, SeatEvent, UserOp};

use crate::support::{Agentwm, CLIENT, PATIENCE, refused_before, wait_for};

const KEY_ESC: u32 = 1;
const KEY_1: u32 = 2;
const SUPER: u32 = 125;
const DOWN: u32 = 108;
const KEY_A: u32 = 30;
const SETTLED: Duration = Duration::from_millis(700);

fn start(name: &str, env: &[(&str, &str)]) -> Agentwm {
    let agentwm = Agentwm::start_with_env(
        name,
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n\
         [agents]\nnames = [\"claude\", \"codex\"]\n",
        env,
    );
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        agentwm.dir.join("user.log").display()
    ));
    agentwm.wait_for_window("user");
    agentwm
}

fn send(agentwm: &Agentwm, agent: &str, op: &UserOp, ticket: Option<u64>) -> Reply {
    agentwm.send(Request::UserDesktop {
        agent: agent.into(),
        op: op.clone(),
        reason: String::new(),
        ticket,
    })
}

fn asked(reply: Reply) -> u64 {
    match reply {
        Reply::Asked { ticket } => ticket,
        other => panic!("expected a question, got {other:?}"),
    }
}

fn answer(agentwm: &Agentwm, code: u32) {
    std::thread::sleep(SETTLED);
    agentwm.key(code, true);
    agentwm.key(code, false);
}

fn text(window: u64, text: &str) -> UserOp {
    let events = vec![SeatEvent::Text { text: text.into() }];
    UserOp::Input { window, events }
}

#[test]
fn what_the_user_refused_is_not_asked_again() {
    let agentwm = start("rf-no", &[("AGENTWM_HEADLESS_REFUSAL_MS", "300000")]);
    let window = agentwm.window("user").id;
    let desktop = UserOp::Desktop;
    let ticket = asked(send(&agentwm, "claude", &desktop, None));
    answer(&agentwm, KEY_ESC);
    let said = send(&agentwm, "claude", &desktop, Some(ticket));
    assert!(
        matches!(&said, Reply::Error { message } if message == "the user said no"),
        "{said:?}"
    );
    for ticket in [None, Some(ticket)] {
        let again = send(&agentwm, "claude", &desktop, ticket);
        assert!(refused_before(&again), "{again:?}");
    }
    // Nothing is on screen: the user's keys are the window's.
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    let log = || std::fs::read_to_string(agentwm.dir.join("user.log")).unwrap_or_default();
    wait_for(PATIENCE, || {
        log().contains("seat0 key 30 true").then_some(())
    })
    .expect("a question took the user's key");

    // Another agent may ask for it, and this one for something else. Behind a question too the
    // refused one learns at once that it is.
    let typing = text(window, "b");
    let ticket = asked(send(&agentwm, "claude", &typing, None));
    answer(&agentwm, KEY_ESC);
    send(&agentwm, "claude", &typing, Some(ticket));
    asked(send(&agentwm, "codex", &desktop, None));
    let again = send(&agentwm, "claude", &typing, None);
    assert!(refused_before(&again), "{again:?}");

    // The right given otherwise works at once.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/permissions.toml"),
        "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"desktop\"\n",
    )
    .unwrap();
    let seen = send(&agentwm, "claude", &desktop, None);
    assert!(matches!(seen, Reply::Desktop { .. }), "{seen:?}");
}

#[test]
fn a_no_wears_off_and_only_the_users_own_no_counts() {
    let env = [
        ("AGENTWM_HEADLESS_REFUSAL_MS", "2000"),
        ("AGENTWM_HEADLESS_ASK_WAIT_MS", "1500"),
    ];
    let agentwm = start("rf-end", &env);
    let desktop = UserOp::Desktop;
    // Run out, then dropped by the stop key: asked again each time.
    let first = asked(send(&agentwm, "claude", &desktop, None));
    let second = wait_for(PATIENCE, || {
        let ticket = asked(send(&agentwm, "claude", &desktop, Some(first)));
        (ticket != first).then_some(ticket)
    })
    .expect("the question never ran out");
    for _ in 0..2 {
        agentwm.chord(&[SUPER, KEY_ESC]);
    }
    let third = asked(send(&agentwm, "claude", &desktop, Some(second)));
    assert_ne!(third, second);
    answer(&agentwm, KEY_ESC);
    let no = std::time::Instant::now();
    send(&agentwm, "claude", &desktop, Some(third));
    // Asking all along does not prolong it.
    wait_for(PATIENCE, || {
        let reply = send(&agentwm, "claude", &desktop, None);
        (!refused_before(&reply)).then(|| asked(reply))
    })
    .expect("never asked again");
    let held = no.elapsed();
    assert!(held > Duration::from_millis(1500), "{held:?}");
}

#[test]
fn a_single_yes_waits_until_the_user_lets_go_and_is_used_once() {
    let agentwm = start("rf-held", &[]);
    let window = agentwm.window("user").id;
    let log = || std::fs::read_to_string(agentwm.dir.join("user.log")).unwrap_or_default();
    let presses = |code: u32| log().matches(&format!("seat0 key {code} true")).count();
    agentwm.send(Request::PointerMotion { x: 300.0, y: 600.0 });
    let mouse = |pressed| {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    };
    let shift = |pressed| agentwm.key(42, pressed);
    let press_a = |pressed| agentwm.key(KEY_A, pressed);
    let click = UserOp::Input {
        window,
        events: vec![SeatEvent::Wheel { dx: 0.0, dy: 1.0 }],
    };
    // The key held before counts as typing: an arrow comes first.
    let yes = || {
        answer(&agentwm, DOWN);
        agentwm.key(KEY_1, true);
        agentwm.key(KEY_1, false);
    };
    let holds: [(&dyn Fn(bool), UserOp); 3] = [
        (&shift, text(window, "b")),
        (&press_a, text(window, "ab")),
        (&mouse, click),
    ];
    for (i, (hold, op)) in holds.iter().enumerate() {
        let ticket = asked(send(&agentwm, "claude", op, None));
        yes();
        hold(true);
        for _ in 0..3 {
            let reply = send(&agentwm, "claude", op, Some(ticket));
            assert_eq!(reply, Reply::Asked { ticket }, "{i}");
        }
        hold(false);
        assert_eq!(send(&agentwm, "claude", op, Some(ticket)), Reply::Ok, "{i}");
        // Used: the same ticket, and none, only ask again.
        let next = asked(send(&agentwm, "claude", op, Some(ticket)));
        assert_ne!(next, ticket, "{i}: used twice");
        yes();
        assert_eq!(send(&agentwm, "claude", op, Some(next)), Reply::Ok);
    }
    wait_for(PATIENCE, || (presses(48) == 4).then_some(())).expect("not typed twice each");
    // Once by the user, twice by the agent.
    assert_eq!(presses(KEY_A), 3, "{}", log());
}

#[test]
fn a_single_yes_outlives_a_request_that_was_refused() {
    let agentwm = start("rf-undone", &[]);
    let window = agentwm.window("user").id;
    let good = text(window, "b");
    // No such character on the layout; then a place something else lies over: the pointer is
    // far from the window.
    let ticket = asked(send(&agentwm, "claude", &text(window, "字"), None));
    answer(&agentwm, KEY_1);
    let off = send(&agentwm, "claude", &text(window, "字"), Some(ticket));
    assert!(
        matches!(&off, Reply::Error { message } if message.contains("keyboard layout")),
        "{off:?}"
    );
    agentwm.send(Request::PointerMotion {
        x: 1200.0,
        y: 600.0,
    });
    let wheel = UserOp::Input {
        window,
        events: vec![SeatEvent::Wheel { dx: 0.0, dy: 1.0 }],
    };
    let off = send(&agentwm, "claude", &wheel, Some(ticket));
    assert!(
        matches!(&off, Reply::Error { message } if message.contains("not over window")),
        "{off:?}"
    );
    // For exactly that right only, and no other agent's.
    let other = asked(send(&agentwm, "claude", &UserOp::Desktop, Some(ticket)));
    assert_ne!(other, ticket);
    answer(&agentwm, KEY_ESC);
    let other = asked(send(&agentwm, "codex", &good, Some(ticket)));
    assert_ne!(other, ticket);
    answer(&agentwm, KEY_ESC);
    // An agent that starts over (its tool call ended with the error) is not asked about again.
    assert_eq!(asked(send(&agentwm, "claude", &good, None)), ticket);
    assert_eq!(send(&agentwm, "claude", &good, Some(ticket)), Reply::Ok);
    assert_ne!(asked(send(&agentwm, "claude", &good, None)), ticket);
    answer(&agentwm, KEY_ESC);

    // A picture of a window that is not shown is none.
    let picture = |window| UserOp::Screenshot {
        path: agentwm.dir.join("window.png"),
        output: None,
        window,
    };
    agentwm.action("focus-workspace 3");
    let ticket = asked(send(&agentwm, "claude", &picture(Some(window)), None));
    answer(&agentwm, KEY_1);
    let off = send(&agentwm, "claude", &picture(Some(window)), Some(ticket));
    assert!(
        matches!(&off, Reply::Error { message } if message.contains("not shown now")),
        "{off:?}"
    );
    agentwm.action("focus-workspace 1");
    let taken = send(&agentwm, "claude", &picture(Some(window)), Some(ticket));
    assert!(matches!(taken, Reply::Desktop { .. }), "{taken:?}");
    let next = asked(send(
        &agentwm,
        "claude",
        &picture(Some(window)),
        Some(ticket),
    ));
    assert_ne!(next, ticket, "used twice");
}

/// Asked again and again while the user drags something, it must not take their window's focus.
#[test]
fn input_that_waits_for_the_user_leaves_their_focus_alone() {
    let agentwm = start("rf-focus", &[]);
    let window = agentwm.window("user").id;
    agentwm.spawn_client("other", "00ff00");
    agentwm.wait_for_window("other");
    let op = text(window, "b");
    let ticket = asked(send(&agentwm, "claude", &op, None));
    answer(&agentwm, KEY_1);
    agentwm.key(42, true);
    let reply = send(&agentwm, "claude", &op, Some(ticket));
    assert_eq!(reply, Reply::Asked { ticket });
    assert!(agentwm.window("other").focused);
    agentwm.key(42, false);
    assert_eq!(send(&agentwm, "claude", &op, Some(ticket)), Reply::Ok);
}

/// Whether the pointer is over the window is known only once it is up: by then the user's focus
/// has moved, so the yes is used and it cannot be done over and over.
#[test]
fn a_refusal_that_took_the_focus_uses_the_yes_up() {
    let agentwm = start("rf-moved", &[]);
    let window = agentwm.window("user").id;
    agentwm.spawn_client("other", "00ff00");
    agentwm.wait_for_window("other");
    let other = agentwm.window("other");
    let (x, y) = ((other.x + 300) as f64, (other.y + 300) as f64);
    agentwm.send(Request::PointerMotion { x, y });
    let events = vec![SeatEvent::Wheel { dx: 0.0, dy: 1.0 }];
    let wheel = UserOp::Input { window, events };
    let ticket = asked(send(&agentwm, "claude", &wheel, None));
    answer(&agentwm, KEY_1);
    let off = send(&agentwm, "claude", &wheel, Some(ticket));
    assert!(
        matches!(&off, Reply::Error { message } if message.contains("window")),
        "{off:?}"
    );
    assert!(agentwm.window("user").focused);
    // The user goes back to their own.
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    }
    assert!(agentwm.window("other").focused);
    let next = asked(send(&agentwm, "claude", &wheel, Some(ticket)));
    assert_ne!(next, ticket, "good for taking the focus again");
    assert!(agentwm.window("other").focused);
}
