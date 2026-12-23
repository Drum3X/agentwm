//! What the user refused is not put to them again for a while, and a single yes lasts until the
//! request it was given for is really done.

use std::time::Duration;

use agentwm_ipc::{Reply, Request, SeatEvent, UserOp};

use crate::support::{Agentwm, CLIENT, PATIENCE, refused_before, wait_for};

const KEY_ESC: u32 = 1;
const SUPER: u32 = 125;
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
