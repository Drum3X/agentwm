//! A permission for one app's windows reaches only those windows: another program's window or
//! panel over one is neither in its picture nor gets the agent's input.

use std::time::Duration;

use agentwm_ipc::{Reply, Request, SeatEvent, UserOp};

use crate::measure::close;
use crate::support::{Agentwm, CLIENT, Image, McpClient, PATIENCE, wait_for};

const LEFT: u32 = 0x110;
const KEY_A: u32 = 30;
const KEY_B: u32 = 48;
const RED: [u8; 3] = [255, 0, 0];

fn motion(x: i32, y: i32) -> SeatEvent {
    SeatEvent::Motion {
        x: x as f64,
        y: y as f64,
    }
}

fn button(pressed: bool) -> SeatEvent {
    SeatEvent::Button {
        button: LEFT,
        pressed,
    }
}

fn click(x: i32, y: i32) -> Vec<SeatEvent> {
    vec![motion(x, y), button(true), button(false)]
}

struct Desk {
    agentwm: Agentwm,
}

impl Desk {
    /// The user's red window "user", with "over" floating in the middle of the screen when
    /// `over` gives its client's arguments, and leave for "claude" to touch "user".
    fn start(name: &str, over: Option<&str>) -> Desk {
        Desk::start_with(name, "", over)
    }

    fn start_with(name: &str, rules: &str, over: Option<&str>) -> Desk {
        let config = format!(
            "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n\
             [[rules]]\napp_id = \"^over$\"\nfloating = true\nwidth = 300\nheight = 200\n{rules}"
        );
        let agentwm = Agentwm::start(name, &config);
        let desk = Desk { agentwm };
        desk.spawn("user", "--color ff0000");
        if let Some(args) = over {
            desk.spawn("over", args);
        }
        let look = UserOp::Input {
            window: desk.agentwm.window("user").id,
            events: vec![],
        };
        let Reply::Asked { ticket } = desk.send(look.clone(), None) else {
            panic!("expected a question")
        };
        std::thread::sleep(Duration::from_millis(700));
        desk.tap(4); // 3: this session
        assert_eq!(desk.send(look, Some(ticket)), Reply::Ok);
        desk
    }

    fn spawn(&self, app: &str, args: &str) {
        let log = self.agentwm.dir.join(format!("{app}.log"));
        self.agentwm.action(&format!(
            "spawn {CLIENT} --app-id {app} {args} --log-input {}",
            log.display()
        ));
        self.agentwm.wait_for_window(app);
    }

    fn log(&self, app: &str) -> String {
        std::fs::read_to_string(self.agentwm.dir.join(format!("{app}.log"))).unwrap_or_default()
    }

    fn wait_log(&self, app: &str, line: &str) {
        wait_for(PATIENCE, || self.log(app).contains(line).then_some(()))
            .unwrap_or_else(|| panic!("{app} never got {line:?}; it got:\n{}", self.log(app)));
    }

    fn tap(&self, code: u32) {
        self.agentwm.key(code, true);
        self.agentwm.key(code, false);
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
        let window = self.agentwm.window("user").id;
        self.send(UserOp::Input { window, events }, None)
    }

    fn refused(&self, events: Vec<SeatEvent>, why: &str) {
        let reply = self.input(events.clone());
        assert!(
            matches!(&reply, Reply::Error { message } if message.contains(why)),
            "{events:?}: {reply:?}"
        );
    }

    /// What `app` was told of the pointer's buttons and wheel, and of keys pressed.
    fn acted(&self, app: &str) -> Vec<String> {
        self.log(app)
            .lines()
            .filter(|l| {
                ["button", "axis", "wheel", "scroll", "key"]
                    .iter()
                    .any(|k| l.contains(k))
            })
            .map(str::to_string)
            .collect()
    }

    /// A point where "over" covers "user", relative to "user".
    fn covered(&self) -> (i32, i32) {
        let (user, over) = (self.agentwm.window("user"), self.agentwm.window("over"));
        let (x, y) = (over.x + 60 - user.x, over.y + 60 - user.y);
        assert!(x < user.width && y < user.height, "{user:?} {over:?}");
        (x, y)
    }

    fn picture(&self, name: &str) -> Image {
        let path = self.agentwm.dir.join(name);
        let op = UserOp::Screenshot {
            path: path.clone(),
            output: None,
            window: Some(self.agentwm.window("user").id),
        };
        let reply = self.send(op, None);
        assert!(matches!(reply, Reply::Desktop { .. }), "{reply:?}");
        Image::read(&path)
    }
}

#[test]
fn a_window_picture_holds_nothing_of_what_lies_over_it() {
    let desk = Desk::start("alone", Some("--color 0000ff"));
    let user = desk.agentwm.window("user");
    let (x, y) = desk.covered();
    let on_screen = ((user.x + x) as u32, (user.y + y) as u32);
    desk.agentwm.wait_for_pixels(&[(on_screen, [0, 0, 255])]);

    let picture = desk.picture("window.png");
    let height = picture.data.len() as u32 / picture.width / 4;
    assert_eq!(
        (picture.width as i32, height as i32),
        (user.width, user.height),
        "the file holds the window alone"
    );
    for y in (0..height).step_by(7) {
        for x in (0..picture.width).step_by(7) {
            assert!(
                close(picture.rgb(x, y), RED),
                "{:?} at {x},{y}",
                picture.rgb(x, y)
            );
        }
    }

    // What the tool answers is as before: the window's size, and coordinates one to one.
    let mut mcp = McpClient::start(&desk.agentwm, "claude");
    let shot = mcp.call_raw("user_screenshot", serde_json::json!({ "window": user.id }));
    let text = shot["content"][1]["text"].as_str().unwrap_or_default();
    let size = format!("{}x{}", user.width, user.height);
    assert!(
        text.contains(&format!("{size} logical pixels"))
            && text.contains("by 1.000 for the x and y")
            && text.contains(&format!("image {size}.")),
        "{shot}"
    );
    desk.agentwm.action("stop-agents");
}

#[test]
fn input_for_a_window_never_reaches_a_window_over_it() {
    let desk = Desk::start("covered", Some("--color 0000ff"));
    let (x, y) = desk.covered();
    let before = desk.acted("over");
    let covered = "something else lies over window";
    let wheel = SeatEvent::Wheel { dx: 0.0, dy: 1.0 };

    desk.refused(click(x, y), covered);
    desk.refused(vec![motion(x, y), wheel.clone()], covered);
    // A drag that starts on the window and ends, or only passes, over the other one.
    let drag = vec![motion(20, 20), button(true), motion(x, y), button(false)];
    desk.refused(drag, covered);
    let past = vec![
        motion(20, 20),
        button(true),
        motion(x, y),
        motion(30, 20),
        button(false),
    ];
    desk.refused(past, covered);
    assert!(
        !desk.log("user").contains("button 272"),
        "a refused drag does not even start: {}",
        desk.log("user")
    );

    // Over two requests: the button is held on the window, the way over the other is refused,
    // and letting go still works.
    assert_eq!(desk.input(vec![motion(20, 20), button(true)]), Reply::Ok);
    desk.refused(vec![motion(x, y)], covered);
    assert_eq!(desk.input(vec![button(false)]), Reply::Ok);
    desk.wait_log("user", "seat0 button 272 false");

    // The user's pointer is over the other window: no scrolling or clicking where it is.
    let user = desk.agentwm.window("user");
    let to = |x: i32, y: i32| Request::PointerMotion {
        x: (user.x + x) as f64,
        y: (user.y + y) as f64,
    };
    assert_eq!(desk.agentwm.send(to(x, y)), Reply::Ok);
    desk.refused(vec![wheel.clone()], covered);
    desk.refused(vec![button(true), button(false)], covered);

    // The part that is not covered works as before.
    assert_eq!(desk.input(click(40, 50)), Reply::Ok);
    assert_eq!(desk.input(vec![motion(41, 51), wheel]), Reply::Ok);
    desk.wait_log("user", "seat0 motion 41 51");

    // The other program got nothing but the user's own pointer; its next click still arrives.
    assert_eq!(desk.acted("over"), before);
    assert_eq!(desk.agentwm.send(to(x, y)), Reply::Ok);
    for pressed in [true, false] {
        let click = Request::PointerButton {
            button: LEFT,
            pressed,
        };
        assert_eq!(desk.agentwm.send(click), Reply::Ok);
    }
    desk.wait_log("over", "seat0 button 272 true");
}

#[test]
fn keys_for_a_window_never_reach_another_programs_open_menu() {
    let desk = Desk::start("menu", Some("--color 0000ff --menu 00ff00"));
    // The user opens the other program's menu, which takes the keyboard, once the answered
    // question's list no longer lies over the window.
    let over = desk.agentwm.window("over");
    let corner = ((over.x + 20) as u32, (over.y + 20) as u32);
    desk.agentwm.wait_for_pixels(&[(corner, [0, 0, 255])]);
    let at = Request::PointerMotion {
        x: (over.x + 20) as f64,
        y: (over.y + 20) as f64,
    };
    assert_eq!(desk.agentwm.send(at), Reply::Ok);
    for pressed in [true, false] {
        let click = Request::PointerButton {
            button: LEFT,
            pressed,
        };
        assert_eq!(desk.agentwm.send(click), Reply::Ok);
    }
    desk.wait_log("over", "seat0 button 272 false");
    desk.agentwm.wait_for(
        |shot| {
            (0..720).step_by(10).any(|y| {
                (0..1280)
                    .step_by(10)
                    .any(|x| close(shot.rgb(x, y), [0, 255, 0]))
            })
        },
        "the menu",
    );
    let held = "the keyboard is held by something else";
    desk.refused(vec![SeatEvent::Text { text: "a".into() }], held);
    let keys = vec!["a".to_string()];
    desk.refused(vec![SeatEvent::Keys { keys }], held);
    let press = |pressed| SeatEvent::Key {
        code: KEY_A,
        pressed,
    };
    desk.refused(vec![press(true), press(false)], held);
    // The user's own key still goes to the menu, after which the agent's would have shown.
    desk.tap(KEY_B);
    desk.wait_log("over", &format!("key {KEY_B} true"));
    for app in ["over", "user"] {
        let log = desk.log(app);
        assert!(!log.contains(&format!("key {KEY_A} ")), "{app}: {log}");
    }
}

/// A panel's surface lies over the windows: a click for the window under it is no click on it.
#[cfg(feature = "glass")]
#[test]
fn a_panel_over_the_window_gets_no_click_and_is_not_in_its_picture() {
    const PANEL: &str = env!("CARGO_BIN_EXE_agentwm-glass-client");
    let desk = Desk::start_with(
        "under-panel",
        // Windows make room for a panel; a floating one can be dragged under it.
        "[[rules]]\napp_id = \"^user$\"\nfloating = true\nwidth = 600\nheight = 400\n",
        None,
    );
    let clicks = desk.agentwm.dir.join("clicks");
    let log = desk.agentwm.dir.join("panel.log");
    desk.agentwm.action(&format!(
        "spawn {PANEL} --log {} --clicks {}",
        log.display(),
        clicks.display()
    ));
    wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .is_ok_and(|l| l.contains("state"))
            .then_some(())
    })
    .expect("the panel never came up");
    // The user drags the window up under it, held in its middle with Super.
    let user = wait_for(PATIENCE, || {
        let w = desk.agentwm.window("user");
        (w.y > 150).then_some(w)
    })
    .expect("the window never made room for the panel");
    let mouse = |x: i32, y: i32| {
        let (x, y) = (x as f64, y as f64);
        let reply = desk.agentwm.send(Request::PointerMotion { x, y });
        assert_eq!(reply, Reply::Ok);
    };
    let press = |pressed| {
        let button = LEFT;
        let reply = desk
            .agentwm
            .send(Request::PointerButton { button, pressed });
        assert_eq!(reply, Reply::Ok);
    };
    let middle = user.y + user.height / 2;
    desk.agentwm.key(125, true);
    mouse(640, middle);
    press(true);
    mouse(640, middle - 90);
    mouse(640, middle + 20 - user.y);
    press(false);
    desk.agentwm.key(125, false);
    let user = desk.agentwm.window("user");
    assert!(user.y < 40, "dragged under the panel: {user:?}");
    // The panel is 240 wide in the middle of the top edge, its button 40..200 by 26..74.
    let at = (640 - user.x, 50 - user.y);
    wait_for(PATIENCE, || {
        matches!(desk.input(vec![motion(at.0, at.1)]), Reply::Error { .. }).then_some(())
    })
    .expect("the panel never lay over the window");
    desk.refused(click(at.0, at.1), "something else lies over window");
    let picture = desk.picture("under.png");
    assert!(close(picture.rgb(at.0 as u32, at.1 as u32), RED));
    assert_eq!(desk.input(click(at.0, at.1 + 300)), Reply::Ok);
    desk.wait_log("user", "seat0 button 272 true");
    assert!(
        !std::fs::read_to_string(&clicks)
            .unwrap_or_default()
            .contains("click")
    );
}
