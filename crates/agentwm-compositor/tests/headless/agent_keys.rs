//! What an agent presses in the user's windows stays apart from what the user holds down.

use std::time::Duration;

use agentwm_ipc::{Reply, Request, SeatEvent, UserOp};

use crate::support::{Agentwm, CLIENT, PATIENCE, wait_for};

const ESC: u32 = 1;
const KEY_4: u32 = 5;
const KEY_A: u32 = 30;
const KEY_B: u32 = 48;
const KEY_C: u32 = 46;
const CTRL: u32 = 29;
const SHIFT: u32 = 42;
const CAPS: u32 = 58;
const SUPER: u32 = 125;
const LEFT: u32 = 0x110;
/// A little more than the time a question takes no answer.
const SETTLED: Duration = Duration::from_millis(700);

struct Desk {
    agentwm: Agentwm,
    window: u64,
}

fn key(code: u32, pressed: bool) -> SeatEvent {
    SeatEvent::Key { code, pressed }
}

fn text(text: &str) -> SeatEvent {
    SeatEvent::Text { text: text.into() }
}

fn button(pressed: bool) -> SeatEvent {
    SeatEvent::Button {
        button: LEFT,
        pressed,
    }
}

impl Desk {
    /// The user's window "user", which claude may touch without being asked about.
    fn start(name: &str) -> Desk {
        let agentwm = Agentwm::start(
            name,
            "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n\
             [binds]\n\"Mod+4\" = \"focus-workspace 4\"\n\"Mod+Escape\" = \"stop-agents\"\n",
        );
        std::fs::write(
            agentwm.dir.join("cfg/agentwm/permissions.toml"),
            "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"app:user\"\n",
        )
        .unwrap();
        agentwm.action(&format!(
            "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
            agentwm.dir.join("user.log").display()
        ));
        agentwm.wait_for_window("user");
        let window = agentwm.window("user").id;
        let desk = Desk { agentwm, window };
        desk.wait("seat0 focus", 1);
        desk
    }

    fn send(&self, op: UserOp, ticket: Option<u64>) -> Reply {
        self.agentwm.send(Request::UserDesktop {
            agent: "claude".into(),
            op,
            reason: String::new(),
            ticket,
        })
    }

    fn input(&self, events: Vec<SeatEvent>) -> Reply {
        let window = self.window;
        self.send(UserOp::Input { window, events }, None)
    }

    fn refused(&self, events: Vec<SeatEvent>, why: &str) {
        let reply = self.input(events.clone());
        assert!(
            matches!(&reply, Reply::Error { message } if message.contains(why)),
            "{events:?}: {reply:?}"
        );
    }

    /// Puts a question up that has settled; its ticket.
    fn ask(&self) -> u64 {
        let Reply::Asked { ticket } = self.send(UserOp::Desktop, None) else {
            panic!("no question")
        };
        std::thread::sleep(SETTLED);
        ticket
    }

    fn tap(&self, code: u32) {
        self.agentwm.chord(&[code]);
    }

    fn mouse(&self, pressed: bool) {
        let click = Request::PointerButton {
            button: LEFT,
            pressed,
        };
        assert_eq!(self.agentwm.send(click), Reply::Ok);
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.agentwm.dir.join("user.log")).unwrap_or_default()
    }

    fn count(&self, line: &str) -> usize {
        self.log().lines().filter(|l| *l == line).count()
    }

    fn wait(&self, line: &str, times: usize) {
        wait_for(PATIENCE, || (self.count(line) >= times).then_some(()))
            .unwrap_or_else(|| panic!("not {times} times {line:?}:\n{}", self.log()));
        assert_eq!(self.count(line), times, "{line:?}:\n{}", self.log());
    }

    /// The modifiers the window was last told, held and locked.
    fn mods(&self) -> String {
        let log = self.log();
        let last = log.lines().rfind(|l| l.starts_with("seat0 mods "));
        last.unwrap_or("seat0 mods 0 0").to_string()
    }

    /// The user's next key reaches the window with no modifier.
    fn next_key_is_plain(&self) {
        let line = format!("seat0 key {KEY_C} true");
        let before = self.count(&line);
        self.tap(KEY_C);
        self.wait(&line, before + 1);
        assert_eq!(self.mods(), "seat0 mods 0 0", "{}", self.log());
    }
}

#[test]
fn a_modifier_an_agent_leaves_down_does_not_outlive_its_request() {
    let desk = Desk::start("ak-left-down");
    assert_eq!(desk.input(vec![key(CTRL, true)]), Reply::Ok);
    desk.wait(&format!("seat0 key {CTRL} true"), 1);
    desk.wait(&format!("seat0 key {CTRL} false"), 1);
    desk.next_key_is_plain();
}

#[test]
fn esc_answers_after_an_agent_left_ctrl_down() {
    let desk = Desk::start("ak-esc");
    assert_eq!(desk.input(vec![key(CTRL, true)]), Reply::Ok);
    let ticket = desk.ask();
    desk.tap(ESC);
    let reply = desk.send(UserOp::Desktop, Some(ticket));
    assert!(matches!(reply, Reply::Error { .. }), "Esc: {reply:?}");
    desk.next_key_is_plain();
}

#[test]
fn the_stop_key_works_after_an_agent_left_modifiers_down() {
    let desk = Desk::start("ak-stop");
    let all = [CTRL, SHIFT, 56].map(|c| key(c, true)).to_vec();
    assert_eq!(desk.input(all), Reply::Ok);
    desk.agentwm.chord(&[SUPER, ESC]);
    let Reply::Agents { agents } = desk.agentwm.send(Request::Agents) else {
        panic!("no agents")
    };
    assert!(agents[0].stopped, "the stop key did nothing");
    desk.next_key_is_plain();
}

#[test]
fn a_locker_gets_the_users_keys_without_an_agents_modifiers() {
    let desk = Desk::start("ak-locker");
    let events = vec![key(CTRL, true), key(CAPS, true)];
    assert_eq!(desk.input(events), Reply::Ok);
    let log = desk.agentwm.dir.join("locker.log");
    desk.agentwm.action(&format!(
        "spawn {CLIENT} --app-id locker --color 00ff00 --log-input {} --lock-session 0000ff",
        log.display()
    ));
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    let has = |line: &str| {
        wait_for(PATIENCE, || read().contains(line).then_some(()))
            .unwrap_or_else(|| panic!("never {line:?}:\n{}", read()));
    };
    has("session locked");
    desk.tap(KEY_A);
    has(&format!("seat0 key {KEY_A} true"));
    let log = read();
    let mods: Vec<_> = log.lines().filter(|l| l.contains(" mods ")).collect();
    assert!(!mods.is_empty(), "{log}");
    assert!(mods.iter().all(|l| *l == "seat0 mods 0 0"), "{log}");
}

#[test]
fn an_agent_cannot_let_go_of_the_users_super() {
    let desk = Desk::start("ak-super");
    desk.agentwm.key(SUPER, true);
    desk.wait(&format!("seat0 key {SUPER} true"), 1);
    assert_eq!(desk.input(vec![key(SUPER, false)]), Reply::Ok);
    let ticket = desk.ask();
    desk.tap(KEY_4);
    assert_eq!(
        desk.send(UserOp::Desktop, Some(ticket)),
        Reply::Asked { ticket },
        "Mod+4 answered"
    );
    assert_eq!(desk.count(&format!("seat0 key {SUPER} false")), 0);
    desk.agentwm.key(SUPER, false);
    desk.wait(&format!("seat0 key {SUPER} false"), 1);
    // A key that answers nothing starts the question's time anew.
    std::thread::sleep(SETTLED);
    desk.tap(ESC);
    // Pressing it as well does not get around that.
    desk.agentwm.key(SUPER, true);
    desk.refused(vec![key(SUPER, true), key(SUPER, false)], "modifier key");
    desk.agentwm.key(SUPER, false);
    desk.wait(&format!("seat0 key {SUPER} false"), 2);
    desk.next_key_is_plain();
}

#[test]
fn what_the_user_holds_is_let_go_by_the_user_only() {
    let desk = Desk::start("ak-held");
    let (down, up) = (
        format!("seat0 key {KEY_A} true"),
        format!("seat0 key {KEY_A} false"),
    );
    desk.agentwm.key(KEY_A, true);
    desk.wait(&down, 1);
    assert_eq!(desk.input(vec![key(KEY_A, false)]), Reply::Ok);
    // Text without that key is typed.
    assert_eq!(desk.input(vec![text("b")]), Reply::Ok);
    desk.wait(&format!("seat0 key {KEY_B} false"), 1);
    assert_eq!(desk.count(&up), 0, "{}", desk.log());
    desk.refused(vec![text("cab")], "holding down a key");
    assert_eq!(desk.count(&format!("seat0 key {KEY_C} true")), 0);
    desk.agentwm.key(KEY_A, false);
    desk.wait(&up, 1);

    // With Shift or Ctrl held the text would be another: nothing is typed.
    for held in [SHIFT, CTRL] {
        desk.agentwm.key(held, true);
        desk.refused(vec![text("a")], "modifier key");
        let keys = vec!["a".into()];
        desk.refused(vec![SeatEvent::Keys { keys }], "modifier key");
        desk.agentwm.key(held, false);
        desk.wait(&format!("seat0 key {held} false"), 1);
    }
    assert_eq!(desk.count(&down), 1);

    // The same for a mouse button.
    let user = desk.agentwm.window("user");
    let (x, y) = ((user.x + 300) as f64, (user.y + 400) as f64);
    desk.agentwm.send(Request::PointerMotion { x, y });
    desk.mouse(true);
    desk.wait("seat0 button 272 true", 1);
    assert_eq!(desk.input(vec![button(false)]), Reply::Ok);
    desk.refused(vec![button(true), button(false)], "holding a mouse button");
    desk.refused(
        vec![SeatEvent::Motion { x: 5.0, y: 5.0 }],
        "holding a mouse button",
    );
    assert_eq!(desk.input(vec![text("b")]), Reply::Ok);
    desk.wait(&format!("seat0 key {KEY_B} false"), 2);
    assert_eq!(desk.count("seat0 button 272 false"), 0, "{}", desk.log());
    desk.mouse(false);
    desk.wait("seat0 button 272 false", 1);
}

/// The key that answered is often still down when the agent's input comes.
#[test]
fn a_key_that_answered_and_is_still_down_does_not_swallow_the_agents() {
    let desk = Desk::start("ak-answer");
    let ticket = desk.ask();
    desk.agentwm.key(ESC, true);
    let reply = desk.send(UserOp::Desktop, Some(ticket));
    assert!(matches!(reply, Reply::Error { .. }), "{reply:?}");
    let keys = vec!["Escape".into()];
    assert_eq!(desk.input(vec![SeatEvent::Keys { keys }]), Reply::Ok);
    desk.wait(&format!("seat0 key {ESC} false"), 1);
    desk.agentwm.key(ESC, false);
    desk.next_key_is_plain();
    desk.wait(&format!("seat0 key {ESC} true"), 1);
    desk.wait(&format!("seat0 key {ESC} false"), 1);
}

#[test]
fn typing_shortcuts_and_drags_of_an_agent_work_as_before() {
    let desk = Desk::start("ak-normal");
    let lines = |from: usize| -> Vec<String> {
        let log = desk.log();
        let of = |l: &&str| l.contains(" key ") || l.contains(" button ") || l.contains(" motion ");
        log.lines()
            .skip(from)
            .filter(of)
            .map(|l| l.trim_start_matches("seat0 ").to_string())
            .collect()
    };
    let from = desk.log().lines().count();
    let keys = vec!["Control_L".into(), "c".into()];
    let events = vec![text("Ab"), SeatEvent::Keys { keys }];
    assert_eq!(desk.input(events), Reply::Ok);
    desk.wait(&format!("seat0 key {CTRL} false"), 1);
    assert_eq!(
        lines(from),
        [
            "key 42 true",
            "key 30 true",
            "key 30 false",
            "key 42 false",
            "key 48 true",
            "key 48 false",
            "key 29 true",
            "key 46 true",
            "key 46 false",
            "key 29 false",
        ]
    );
    let from = desk.log().lines().count();
    let to = |x: f64| SeatEvent::Motion { x, y: 400.0 };
    let drag = vec![to(300.0), button(true), to(320.0), to(340.0), button(false)];
    assert_eq!(desk.input(drag), Reply::Ok);
    desk.wait("seat0 button 272 false", 1);
    let drag = lines(from);
    let at = |line: &str| drag.iter().position(|l| l == line).expect(line);
    assert!(at("motion 300 400") < at("button 272 true"), "{drag:?}");
    assert!(at("button 272 true") < at("motion 320 400"), "{drag:?}");
    assert!(at("motion 340 400") < at("button 272 false"), "{drag:?}");

    // A button left down is let go, and input refused halfway leaves nothing down.
    assert_eq!(desk.input(vec![to(300.0), button(true)]), Reply::Ok);
    desk.wait("seat0 button 272 false", 2);
    desk.refused(vec![key(CTRL, true), text("中")], "not in the keyboard");
    desk.next_key_is_plain();
}

#[test]
fn an_agents_click_or_drag_does_not_mix_with_the_users_modifier_or_window_drag() {
    let desk = Desk::start("ak-mods");
    let user = desk.agentwm.window("user");
    let (x, y) = ((user.x + 300) as f64, (user.y + 400) as f64);
    desk.agentwm.send(Request::PointerMotion { x, y });
    let wheel = SeatEvent::Wheel { dx: 0.0, dy: 1.0 };
    for held in [SHIFT, CTRL] {
        desk.agentwm.key(held, true);
        desk.refused(vec![button(true), button(false)], "modifier key");
        desk.refused(vec![wheel.clone()], "modifier key");
        desk.agentwm.key(held, false);
    }
    // The user drags the window with Mod, and lets go of Mod first.
    desk.agentwm.key(SUPER, true);
    desk.mouse(true);
    desk.agentwm.key(SUPER, false);
    let motion = SeatEvent::Motion { x: 5.0, y: 5.0 };
    for event in [motion.clone(), wheel, button(true)] {
        desk.refused(vec![event], "holding a mouse button");
    }
    desk.mouse(false);
    assert_eq!(desk.count("seat0 button 272 true"), 0, "{}", desk.log());
    assert_eq!(desk.input(vec![motion]), Reply::Ok);
}

/// The takeover and the switcher keep clicks from the windows, but not the end of one that
/// began in a window.
#[test]
fn a_button_let_go_during_a_takeover_or_the_switcher_is_let_go() {
    const TAB: u32 = 15;
    const ALT: u32 = 56;
    let desk = Desk::start("ak-release");
    desk.agentwm.spawn_client("other", "00ff00");
    desk.agentwm.wait_for_window("other");
    let user = desk.agentwm.window("user");
    let (x, y) = ((user.x + 300) as f64, (user.y + 400) as f64);
    desk.agentwm.send(Request::PointerMotion { x, y });
    let moved = || desk.input(vec![SeatEvent::Motion { x: 300.0, y: 400.0 }]);

    desk.mouse(true);
    desk.wait("seat0 button 272 true", 1);
    desk.agentwm.key(ALT, true);
    desk.tap(TAB);
    // It shows only after a moment.
    std::thread::sleep(Duration::from_millis(250));
    desk.mouse(false);
    desk.agentwm.key(ALT, false);
    desk.wait("seat0 button 272 false", 1);
    assert_eq!(moved(), Reply::Ok);

    desk.mouse(true);
    desk.wait("seat0 button 272 true", 2);
    desk.agentwm.action("take-over-agent");
    desk.mouse(false);
    desk.wait("seat0 button 272 false", 2);
    desk.agentwm.chord(&[SUPER, SHIFT, KEY_A]);
    assert_eq!(moved(), Reply::Ok);
}

#[test]
fn an_agents_programs_neither_take_the_users_keyboard_nor_end_their_launcher() {
    let desk = Desk::start("ak-launcher");
    let path = |name: &str| desk.agentwm.dir.join(name).display().to_string();
    let read = |name: &str| std::fs::read_to_string(path(name)).unwrap_or_default();
    let has = |name: &str, line: &str| {
        wait_for(PATIENCE, || read(name).contains(line).then_some(()))
            .unwrap_or_else(|| panic!("never {line:?} in {name}:\n{}", read(name)));
    };
    let launch = |args: &[&str]| {
        let command = [&[CLIENT], args].concat();
        let reply = desk.agentwm.send(Request::Launch {
            agent: "claude".into(),
            command: command.iter().map(|a| a.to_string()).collect(),
        });
        assert!(!matches!(reply, Reply::Error { .. }), "{reply:?}");
    };
    let log = path("agents.log");
    launch(&["--launcher", "0000ff", "--log-input", &log]);
    has("agents.log", "launcher shown");
    desk.next_key_is_plain();
    assert_eq!(desk.count("seat0 unfocus"), 0, "{}", desk.log());

    // The user's own launcher does get it, and keeps it when an agent's window comes forward.
    desk.agentwm.action(&format!(
        "spawn {CLIENT} --app-id menu --launcher 0000ff --log-input {}",
        path("menu.log")
    ));
    has("menu.log", "seat0 focus launcher");
    launch(&["--app-id", "eager", "--activate"]);
    wait_for(PATIENCE, || {
        let windows = desk.agentwm.windows();
        let done = |w: &agentwm_ipc::WindowInfo| w.title.as_deref() == Some("activated");
        windows.iter().any(done).then_some(())
    })
    .expect("never activated");
    desk.tap(KEY_B);
    has("menu.log", &format!("seat0 key {KEY_B} true"));
    let menu = read("menu.log");
    let (_, since) = menu.rsplit_once("seat0 focus launcher").unwrap();
    assert!(!since.contains("focus"), "{menu}");
    assert_eq!(desk.count(&format!("seat0 key {KEY_B} true")), 0);
}
