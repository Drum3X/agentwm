//! A yes counts only for what the user was asked: tickets tried with other requests, and after
//! the grant they came with is gone.

use std::time::Duration;

use agentwm_ipc::{Reply, Request, SeatEvent, UserOp};

use crate::support::{Agentwm, CLIENT, PATIENCE, after_the_no, wait_for};

const KEY_ESC: u32 = 1;
const KEY_1: u32 = 2;
const KEY_3: u32 = 4;
const KEY_4: u32 = 5;
const KEY_A: u32 = 30;

fn send(agentwm: &Agentwm, op: UserOp, ticket: Option<u64>) -> Reply {
    agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op,
        reason: "a test".into(),
        ticket,
    })
}

fn asked(reply: Reply) -> u64 {
    match reply {
        Reply::Asked { ticket } => ticket,
        other => panic!("expected a question, got {other:?}"),
    }
}

/// Answers the question on screen as the user, once it takes answers.
fn answer(agentwm: &Agentwm, code: u32) {
    std::thread::sleep(Duration::from_millis(700));
    agentwm.key(code, true);
    agentwm.key(code, false);
}

#[test]
fn a_yes_to_looking_is_no_yes_to_typing_and_ends_with_its_grant() {
    let agentwm = Agentwm::start(
        "tickets",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let log = agentwm.dir.join("user.log");
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log.display()
    ));
    agentwm.wait_for_window("user");
    let window = agentwm.window("user").id;
    let typing = |code: u32| UserOp::Input {
        window,
        events: [true, false]
            .map(|pressed| SeatEvent::Key { code, pressed })
            .to_vec(),
    };

    // "Once" for seeing the desktop, tried for typing: a new question, and the yes stays good
    // for exactly one look.
    let look = asked(after_the_no(|| send(&agentwm, UserOp::Desktop, None)));
    answer(&agentwm, KEY_1);
    let typed = asked(send(&agentwm, typing(KEY_A), Some(look)));
    assert_ne!(typed, look);
    answer(&agentwm, KEY_ESC);
    assert!(matches!(
        send(&agentwm, typing(KEY_A), Some(typed)),
        Reply::Error { message } if message == "the user said no"
    ));
    assert!(matches!(
        send(&agentwm, UserOp::Desktop, Some(look)),
        Reply::Desktop { .. }
    ));
    let again = asked(send(&agentwm, UserOp::Desktop, Some(look)));
    assert_ne!(again, look, "used up");

    // "This session", never collected: no pass for typing, and none for looking either once
    // the user took it back.
    answer(&agentwm, KEY_3);
    let typed = asked(after_the_no(|| send(&agentwm, typing(KEY_A), Some(again))));
    assert_ne!(typed, again);
    answer(&agentwm, KEY_ESC);
    agentwm.action("revoke-permissions");
    let after = asked(after_the_no(|| {
        send(&agentwm, UserOp::Desktop, Some(again))
    }));
    assert_ne!(after, again);
    answer(&agentwm, KEY_ESC);

    // An unused "once" goes with everything else that is taken back.
    let once = asked(after_the_no(|| send(&agentwm, UserOp::Desktop, None)));
    answer(&agentwm, KEY_1);
    agentwm.action("revoke-permissions");
    let after = asked(after_the_no(|| send(&agentwm, UserOp::Desktop, Some(once))));
    assert_ne!(after, once);
    answer(&agentwm, KEY_ESC);

    // "Always", taken out of the file by the user before the ticket was used.
    let always = asked(after_the_no(|| send(&agentwm, UserOp::Desktop, None)));
    answer(&agentwm, KEY_4);
    let file = agentwm.dir.join("cfg/agentwm/permissions.toml");
    assert!(std::fs::read_to_string(&file).unwrap().contains("claude"));
    std::fs::write(&file, "").unwrap();
    let after = asked(after_the_no(|| {
        send(&agentwm, UserOp::Desktop, Some(always))
    }));
    assert_ne!(after, always);
    answer(&agentwm, KEY_ESC);

    // The user's own key arrives, so an agent's would have shown up before it.
    let users = 48;
    agentwm.key(users, true);
    agentwm.key(users, false);
    wait_for(PATIENCE, || {
        read().contains(&format!("key {users} true")).then_some(())
    })
    .expect("the user's key never arrived");
    assert!(!read().contains(&format!("key {KEY_A} ")), "{}", read());
}

#[test]
fn a_single_yes_is_good_only_for_the_action_it_was_asked_for() {
    let agentwm = Agentwm::start("tickets-act", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let window = agentwm.window("user").id;
    let (focus, close) = (UserOp::Focus { window }, UserOp::Close { window });
    let made = agentwm.dir.join("made");
    let launch = UserOp::Launch {
        command: vec!["touch".into(), made.display().to_string()],
    };

    // Two at once are two questions, the second one behind the first.
    let to_focus = asked(send(&agentwm, focus.clone(), None));
    let to_close = asked(send(&agentwm, close.clone(), None));
    assert_ne!(to_focus, to_close);
    answer(&agentwm, KEY_1);
    let waits = send(&agentwm, close.clone(), Some(to_close));
    assert_eq!(waits, Reply::Asked { ticket: to_close });
    answer(&agentwm, KEY_1);

    // Neither yes, unused, starts a program: that is asked, and refused.
    let to_launch = asked(send(&agentwm, launch.clone(), Some(to_focus)));
    assert!(![to_focus, to_close].contains(&to_launch));
    answer(&agentwm, KEY_ESC);
    let no = send(&agentwm, launch, Some(to_launch));
    assert!(
        matches!(&no, Reply::Error { message } if message == "the user said no"),
        "{no:?}"
    );
    assert!(!made.exists());

    // Both are still good for their own, once.
    assert_eq!(send(&agentwm, focus.clone(), Some(to_focus)), Reply::Ok);
    let again = send(&agentwm, focus, Some(to_focus));
    assert!(crate::support::refused_before(&again), "{again:?}");
    assert_eq!(agentwm.window("user").id, window);
    assert_eq!(send(&agentwm, close, Some(to_close)), Reply::Ok);
    wait_for(PATIENCE, || agentwm.windows().is_empty().then_some(())).expect("not closed");
}
