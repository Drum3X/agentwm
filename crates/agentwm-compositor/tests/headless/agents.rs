//! Agents on their own screens: the MCP server, input, element trees, events and recordings.

use std::process::Command;
use std::time::{Duration, Instant};

use agentwm_ipc::{Reply, Request, SeatEvent};

use crate::measure::close;
use crate::support::{
    AGENTWM, Agentwm, CLEAR, CLIENT, GREEN, Image, McpClient, PATIENCE, RED, element, wait_for,
};

#[test]
fn an_agent_works_on_its_own_screen_without_touching_the_user() {
    const META: u32 = 125;
    const KEY_Q: u32 = 16;
    const KEY_A: u32 = 30;
    const BTN_LEFT: u32 = 272;
    let agentwm = Agentwm::start("agent", "[animations]\nenabled = false\n");
    let agents = match agentwm.send(Request::Agents) {
        Reply::Agents { agents } => agents,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(agents.len(), 1);
    assert_eq!(
        (agents[0].name.as_str(), agents[0].output.as_str()),
        ("claude", "AGENT-claude")
    );
    assert_eq!((agents[0].width, agents[0].height), (1280, 800));
    assert_eq!(agents[0].seat, "agent-claude");

    let input = |event: SeatEvent| {
        let agent = "claude".into();
        assert_eq!(
            agentwm.send(Request::AgentInput { agent, event }),
            Reply::Ok
        );
    };
    let key = |code: u32| {
        for pressed in [true, false] {
            input(SeatEvent::Key { code, pressed });
        }
    };
    let click = || {
        for pressed in [true, false] {
            input(SeatEvent::Button {
                button: BTN_LEFT,
                pressed,
            });
        }
    };
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let wait_line = |app: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(app).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{app} never got {line:?}; it got:\n{}", read(app)));
    };
    let launch = |app: &str, color: &str| {
        let command = [CLIENT, "--app-id", app, "--color", color, "--log-input"]
            .iter()
            .map(|s| s.to_string())
            .chain([log(app).display().to_string()])
            .collect();
        let reply = agentwm.send(Request::Launch {
            agent: "claude".into(),
            command,
        });
        assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
        agentwm.wait_for_window(app);
    };

    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    launch("target", "00ff00");
    let target = agentwm.window("target");
    assert_eq!(target.agent.as_deref(), Some("claude"));
    assert_eq!(target.output, "AGENT-claude");
    assert!(target.focused, "a new window gets the agent's focus");
    let user = agentwm.window("user");
    assert_eq!(
        (user.agent.as_deref(), user.output.as_str()),
        (None, "HEADLESS-1")
    );
    assert!(user.focused, "the user's focus stays");

    // Each side sees only its own seat and screen.
    wait_line("user", "seat seat0");
    wait_line("user", "output HEADLESS-1");
    wait_line("user", "seat0 focus");
    wait_line("target", "seat agent-claude");
    wait_line("target", "output AGENT-claude");
    wait_line("target", "agent-claude focus");
    assert!(
        !read("user").to_lowercase().contains("agent"),
        "{}",
        read("user")
    );
    assert!(!read("target").contains("seat0"), "{}", read("target"));
    assert!(!read("target").contains("HEADLESS"), "{}", read("target"));

    // The agent clicks, types and scrolls on its screen; the user's focus stays.
    input(SeatEvent::Motion { x: 300.0, y: 400.0 });
    click();
    key(KEY_A);
    input(SeatEvent::Wheel { dx: 0.0, dy: 1.0 });
    for line in [
        "agent-claude enter",
        "agent-claude button 272 true",
        "agent-claude key 30 true",
    ] {
        wait_line("target", line);
    }
    wait_for(PATIENCE, || {
        read("target").contains("agent-claude axis").then_some(())
    })
    .expect("no wheel");
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    wait_line("user", "seat0 key 30 true");
    assert!(agentwm.window("user").focused);

    // Its pointer cannot leave its screen.
    input(SeatEvent::Motion {
        x: -5000.0,
        y: 99999.0,
    });
    click();
    input(SeatEvent::Motion { x: 300.0, y: 400.0 });

    // Key bindings and window moves are the user's alone: Mod+Q and a Mod+drag from the agent
    // reach the program as plain input.
    let before = agentwm.window("target");
    input(SeatEvent::Key {
        code: META,
        pressed: true,
    });
    key(KEY_Q);
    input(SeatEvent::Button {
        button: BTN_LEFT,
        pressed: true,
    });
    input(SeatEvent::Motion { x: 100.0, y: 100.0 });
    input(SeatEvent::Button {
        button: BTN_LEFT,
        pressed: false,
    });
    input(SeatEvent::Key {
        code: META,
        pressed: false,
    });
    wait_line("target", "agent-claude key 16 true");
    assert_eq!(agentwm.windows().len(), 2);
    agentwm.expect_geometry("target", (before.x, before.y, before.width, before.height));

    // A second program opens beside the first and takes the agent's focus; the agent can give
    // it back, but cannot reach the user's window.
    launch("second", "0000ff");
    assert!(agentwm.window("second").focused);
    assert!(agentwm.window("user").focused);
    wait_line("target", "agent-claude unfocus");
    input(SeatEvent::Focus { window: target.id });
    assert!(agentwm.window("target").focused);
    let reply = agentwm.send(Request::AgentInput {
        agent: "claude".into(),
        event: SeatEvent::Focus { window: user.id },
    });
    assert!(matches!(reply, Reply::Error { .. }), "{reply:?}");
    assert!(agentwm.window("user").focused);

    // The user's focus cannot move to the agent's screen, nor can their windows.
    agentwm.action("focus-output-right");
    agentwm.action("move-to-output-right");
    agentwm.action("move-workspace-to-output-right");
    assert_eq!(agentwm.window("user").output, "HEADLESS-1");
    assert!(agentwm.window("user").focused);

    assert!(
        !read("user").to_lowercase().contains("agent"),
        "{}",
        read("user")
    );
    assert!(!read("target").contains("seat0"), "{}", read("target"));
    assert!(!read("second").contains("seat0"), "{}", read("second"));

    // The agent's screen is drawn only when asked for, and the user's screen never shows it.
    let agent_shot = agentwm.screenshot_of(Some("AGENT-claude"));
    let user_shot = agentwm.screenshot_of(Some("HEADLESS-1"));
    let (green, red) = (
        (0..1280)
            .step_by(16)
            .any(|x| close(agent_shot.rgb(x, 400), GREEN)),
        (0..1280)
            .step_by(16)
            .any(|x| close(user_shot.rgb(x, 360), RED)),
    );
    assert!(
        green && red,
        "agent screen green: {green}, user screen red: {red}"
    );
    assert!(
        !(0..1280)
            .step_by(16)
            .any(|x| close(user_shot.rgb(x, 360), GREEN))
    );

    for bad in [
        Request::AgentInput {
            agent: "nobody".into(),
            event: SeatEvent::Motion { x: 0.0, y: 0.0 },
        },
        Request::Launch {
            agent: "nobody".into(),
            command: vec![CLIENT.into()],
        },
        Request::Launch {
            agent: "claude".into(),
            command: vec![],
        },
    ] {
        assert!(matches!(agentwm.send(bad), Reply::Error { .. }));
    }
}

#[test]
fn an_agent_types_by_meaning_and_runs_layout_actions_on_its_screen_only() {
    const SHIFT: u32 = 42;
    const CTRL: u32 = 29;
    const ALTGR: u32 = 100;
    let agentwm = Agentwm::start(
        "agent-typing",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"tr\"\n",
    );
    let send = |event: SeatEvent| {
        agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event,
        })
    };
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let keys = |app: &str| -> Vec<String> {
        read(app)
            .lines()
            .filter_map(|l| l.strip_prefix("agent-claude key "))
            .map(str::to_string)
            .collect()
    };
    let wait_keys = |app: &str, want: &[&str]| {
        wait_for(PATIENCE, || (keys(app).len() >= want.len()).then_some(()));
        assert_eq!(keys(app), want);
    };
    let launch = |app: &str, color: &str| {
        let command = [CLIENT, "--app-id", app, "--color", color, "--log-input"]
            .iter()
            .map(|s| s.to_string())
            .chain([log(app).display().to_string()])
            .collect();
        let reply = agentwm.send(Request::Launch {
            agent: "claude".into(),
            command,
        });
        assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
        agentwm.wait_for_window(app);
    };

    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    launch("target", "00ff00");
    wait_for(PATIENCE, || {
        read("target").contains("agent-claude focus").then_some(())
    })
    .expect("the agent's window never got its keyboard");

    // Text goes by characters in the user's layout: İ is Shift+i, @ is AltGr+q on Turkish Q.
    assert_eq!(
        send(SeatEvent::Text {
            text: "ğİ@\n".into()
        }),
        Reply::Ok
    );
    wait_keys(
        "target",
        &[
            "26 true",
            "26 false",
            &format!("{SHIFT} true"),
            "40 true",
            "40 false",
            &format!("{SHIFT} false"),
            &format!("{ALTGR} true"),
            "16 true",
            "16 false",
            &format!("{ALTGR} false"),
            "28 true",
            "28 false",
        ],
    );

    // A character the layout lacks fails before anything is typed.
    let before = keys("target").len();
    let reply = send(SeatEvent::Text {
        text: "a中".into()
    });
    assert!(
        matches!(&reply, Reply::Error { message } if message.contains('中')),
        "{reply:?}"
    );
    let reply = send(SeatEvent::Keys {
        keys: vec!["Control_L".into(), "nonsense".into()],
    });
    assert!(matches!(reply, Reply::Error { .. }), "{reply:?}");
    assert_eq!(keys("target").len(), before);

    // A shortcut holds its keys in order and lets them go in reverse.
    assert_eq!(
        send(SeatEvent::Keys {
            keys: vec!["Control_L".into(), "s".into()],
        }),
        Reply::Ok
    );
    wait_for(PATIENCE, || {
        (keys("target").len() >= before + 4).then_some(())
    });
    let shortcut = keys("target").split_off(before);
    assert_eq!(
        shortcut,
        [
            format!("{CTRL} true"),
            "31 true".into(),
            "31 false".into(),
            format!("{CTRL} false")
        ]
    );

    // Layout actions work on the agent's screen and leave the user's alone; anything that
    // reaches beyond it is refused.
    launch("second", "0000ff");
    let action = |action: &str| {
        agentwm.send(Request::AgentAction {
            agent: "claude".into(),
            action: action.into(),
        })
    };
    assert_eq!(action("set-layout monocle"), Reply::Ok);
    let layouts = |output: &str| -> Vec<String> {
        match agentwm.send(Request::Workspaces) {
            Reply::Workspaces { workspaces } => workspaces
                .into_iter()
                .filter(|w| w.output == output && w.active)
                .map(|w| w.layout)
                .collect(),
            other => panic!("unexpected reply {other:?}"),
        }
    };
    assert_eq!(layouts("AGENT-claude"), ["monocle"]);
    assert_ne!(layouts("HEADLESS-1"), ["monocle"]);
    for refused in [
        "spawn foot",
        "quit",
        "focus-output-left",
        "move-to-output-left",
        "reload-config",
    ] {
        let reply = action(refused);
        assert!(matches!(reply, Reply::Error { .. }), "{refused}: {reply:?}");
    }
    assert!(matches!(action("not-an-action"), Reply::Error { .. }));

    // The agent closes its own windows, never the user's.
    let user = agentwm.window("user");
    let reply = agentwm.send(Request::AgentClose {
        agent: "claude".into(),
        window: user.id,
    });
    assert!(matches!(reply, Reply::Error { .. }), "{reply:?}");
    assert_eq!(action("close-window"), Reply::Ok);
    wait_for(PATIENCE, || (agentwm.windows().len() == 2).then_some(()))
        .expect("the agent's focused window never closed");
    let target = agentwm.window("target");
    assert_eq!(
        agentwm.send(Request::AgentClose {
            agent: "claude".into(),
            window: target.id,
        }),
        Reply::Ok
    );
    wait_for(PATIENCE, || (agentwm.windows().len() == 1).then_some(()))
        .expect("the agent's window never closed");
    assert!(agentwm.window("user").focused);
    assert!(
        !read("user").contains("key"),
        "the user's window got keys: {}",
        read("user")
    );
}

#[test]
fn no_agents_means_no_agent_screens() {
    let agentwm = Agentwm::start("noagent", "[agents]\nnames = []\n");
    assert_eq!(
        agentwm.send(Request::Agents),
        Reply::Agents { agents: vec![] }
    );
    match agentwm.send(Request::Outputs) {
        Reply::Outputs { outputs } => {
            assert_eq!(outputs.len(), 1);
            assert_eq!(outputs[0].agent, None);
        }
        other => panic!("unexpected reply {other:?}"),
    }
}

#[test]
fn an_agents_screenshot_never_writes_over_a_file() {
    let agentwm = Agentwm::start("agent-shot", "");
    let shot = |path: &std::path::Path| {
        Command::new(AGENTWM)
            .args(["msg", "screenshot", "--output", "AGENT-claude"])
            .arg(path)
            .env("AGENTWM_SOCKET", &agentwm.socket)
            .env("AGENTWM_AGENT", "claude")
            .output()
            .unwrap()
    };
    let precious = agentwm.dir.join("precious.txt");
    std::fs::write(&precious, "keep me").unwrap();
    let out = shot(&precious);
    assert!(!out.status.success(), "an agent wrote over a file");
    assert_eq!(std::fs::read_to_string(&precious).unwrap(), "keep me");

    // A new file is fine: that is how the MCP server takes the agent's screenshots.
    let fresh = agentwm.dir.join("fresh.png");
    let out = shot(&fresh);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(Image::read(&fresh).width > 0);
}

#[test]
fn the_mcp_server_drives_only_the_agents_screen() {
    use serde_json::json;
    let agentwm = Agentwm::start(
        "mcp",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let wait_line = |app: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(app).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{app} never got {line:?}; it got:\n{}", read(app)));
    };
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");

    let mut mcp = McpClient::start(&agentwm, "claude");
    let tools = mcp.request("tools/list", json!({}));
    let mut names: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "choose_file",
            "click",
            "clipboard",
            "close",
            "double_click",
            "drag",
            "element_action",
            "events",
            "find_element",
            "focus",
            "hand_over",
            "key",
            "launch",
            "list_outputs",
            "list_windows",
            "list_workspaces",
            "move_pointer",
            "notify_user",
            "screen_changes",
            "screenshot",
            "scroll",
            "send_notification",
            "type_text",
            "ui_tree",
            "user_action",
            "user_clipboard",
            "user_desktop",
            "user_find_element",
            "user_input",
            "user_launch",
            "user_notifications",
            "user_screenshot",
            "user_ui_tree",
            "user_window",
            "wait_for_element",
            "wait_for_idle",
            "wait_for_window",
            "wm_action",
        ]
    );

    // Only the agent's screen is visible to it.
    let outputs: serde_json::Value =
        serde_json::from_str(&mcp.ok("list_outputs", json!({}))).unwrap();
    assert_eq!(
        outputs,
        json!([{ "name": "AGENT-claude", "width": 1280, "height": 800 }])
    );
    assert_eq!(mcp.ok("list_windows", json!({})), "[]");

    let started = mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00", "--log-input", log("target")] }),
    );
    let pid: i32 = started.rsplit(' ').next().unwrap().parse().unwrap();
    let found: serde_json::Value =
        serde_json::from_str(&mcp.ok("wait_for_window", json!({ "app_id": "TARGET", "pid": pid })))
            .unwrap();
    let id = found["id"].as_u64().unwrap();
    assert_eq!(
        (found["x"].as_i64(), found["y"].as_i64()),
        (Some(8), Some(8))
    );
    let windows: serde_json::Value =
        serde_json::from_str(&mcp.ok("list_windows", json!({}))).unwrap();
    assert_eq!(windows.as_array().unwrap().len(), 1, "{windows}");
    assert_eq!(windows[0]["id"].as_u64(), Some(id));
    mcp.fails(
        "wait_for_window",
        json!({ "app_id": "user", "timeout_ms": 300 }),
    );

    // Coordinates are relative to the window.
    mcp.ok("click", json!({ "window": id, "x": 30, "y": 40 }));
    wait_line("target", "agent-claude motion 30 40");
    wait_line("target", "agent-claude button 272 true");
    mcp.ok("drag", json!({ "window": id, "from_x": 50, "from_y": 60, "to_x": 150, "to_y": 160, "button": "right" }));
    wait_line("target", "agent-claude button 273 true");
    wait_line("target", "agent-claude motion 150 160");
    mcp.ok("type_text", json!({ "text": "Hi\n" }));
    mcp.ok("key", json!({ "keys": "ctrl+s" }));
    let keys: Vec<String> = wait_for(PATIENCE, || {
        let keys: Vec<String> = read("target")
            .lines()
            .filter_map(|l| l.strip_prefix("agent-claude key "))
            .filter(|l| l.ends_with("true"))
            .map(str::to_string)
            .collect();
        (keys.len() >= 6).then_some(keys)
    })
    .unwrap_or_else(|| panic!("keys missing:\n{}", read("target")));
    assert_eq!(
        keys,
        [
            "42 true", "35 true", "23 true", "28 true", "29 true", "31 true"
        ]
    );
    mcp.fails("key", json!({ "keys": "ctrl+" }));
    mcp.fails("type_text", json!({ "text": "中" }));

    // Screenshots come back as images with the mapping to tool coordinates.
    let shot = mcp.call_raw("screenshot", json!({ "window": id }));
    let content = shot["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    let text = content[1]["text"].as_str().unwrap();
    assert!(
        text.contains(&format!("window={id}")) && text.contains("by 1.000"),
        "{text}"
    );
    let (width, height, rgb) = decode_png(content[0]["data"].as_str().unwrap());
    let size = (found["width"].as_u64(), found["height"].as_u64());
    assert_eq!((Some(width as u64), Some(height as u64)), size);
    let i = (((height / 2) * width + width / 2) * 3) as usize;
    assert!(close([rgb[i], rgb[i + 1], rgb[i + 2]], GREEN));
    let shot = mcp.call_raw("screenshot", json!({ "max_width": 640 }));
    let text = shot["content"][1]["text"].as_str().unwrap();
    assert!(
        text.contains("Image 640x400") && text.contains("by 2.000"),
        "{text}"
    );

    // The user's windows and the compositor stay out of reach.
    let refused = mcp.fails("close", json!({ "window": user.id }));
    assert!(refused.contains("not on AGENT-claude"), "{refused}");
    mcp.fails("click", json!({ "window": user.id, "x": 1, "y": 1 }));
    mcp.fails("focus", json!({ "window": user.id }));
    mcp.fails("wm_action", json!({ "action": "spawn foot" }));
    mcp.ok("wm_action", json!({ "action": "set-layout monocle" }));
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 100 }));
    mcp.ok("notify_user", json!({ "text": "done" }));
    mcp.ok("close", json!({ "window": id }));
    wait_for(PATIENCE, || (agentwm.windows().len() == 1).then_some(()))
        .expect("the agent's window never closed");
    assert!(agentwm.window("user").focused);
    assert!(
        !read("user").contains("key") && !read("user").contains("button"),
        "{}",
        read("user")
    );
}

/// Width, height and RGB pixels of a base64 PNG.
fn decode_png(base64: &str) -> (u32, u32, Vec<u8>) {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64)
        .expect("base64");
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    data.truncate(info.buffer_size());
    (info.width, info.height, data)
}

#[test]
fn the_user_watches_an_agent_and_can_take_its_screen_over() {
    use serde_json::json;
    const META: u32 = 125;
    const SHIFT: u32 = 42;
    const KEY_A: u32 = 30;
    const ORANGE: [u8; 3] = [242, 140, 26];
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3);
    let agentwm = Agentwm::start(
        "preview",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n[agents]\nlayout = \"scrolling\"\n",
    );
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let wait_line = |app: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(app).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{app} never got {line:?}; it got:\n{}", read(app)));
    };
    let taken_over = || match agentwm.send(Request::Agents) {
        Reply::Agents { agents } => agents[0].taken_over,
        other => panic!("unexpected reply {other:?}"),
    };
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00", "--log-input", log("target")] }),
    );
    mcp.ok("wait_for_window", json!({ "app_id": "target" }));

    // Nothing of the agent's shows until the user asks.
    let shot = agentwm.screenshot();
    assert!(close(shot.rgb(950, 580), CLEAR), "{:?}", shot.rgb(950, 580));

    // Mod+A: the agent's screen at 0.3 of its size in the lower right corner (880,464 384x240),
    // framed, its window drawn where it is on the agent's screen.
    agentwm.chord(&[META, KEY_A]);
    let shot = agentwm.screenshot();
    assert!(
        close(shot.rgb(950, 580), GREEN),
        "window: {:?}",
        shot.rgb(950, 580)
    );
    assert!(
        close(shot.rgb(1150, 580), CLEAR),
        "empty part: {:?}",
        shot.rgb(1150, 580)
    );
    assert!(
        near(shot.rgb(879, 580), ORANGE),
        "frame: {:?}",
        shot.rgb(879, 580)
    );
    assert!(
        close(shot.rgb(300, 360), RED),
        "the user's window: {:?}",
        shot.rgb(300, 360)
    );
    assert!(!taken_over());
    let agent_shot = agentwm.screenshot_of(Some("AGENT-claude"));
    assert!(
        !near(agent_shot.rgb(1270, 790), ORANGE),
        "no frame on the agent's own screen"
    );

    // Mod+Shift+A: shown at 0.86 in the middle (90,16 1101x688) over a dimmed screen; the
    // user's pointer, buttons and keys go to the agent's window, and the agent waits.
    agentwm.chord(&[META, SHIFT, KEY_A]);
    assert!(taken_over());
    let shot = agentwm.screenshot();
    assert!(close(shot.rgb(348, 360), GREEN), "{:?}", shot.rgb(348, 360));
    assert!(
        shot.rgb(5, 360).iter().all(|c| *c < 12),
        "dimmed: {:?}",
        shot.rgb(5, 360)
    );
    let user_before = read("user");
    assert_eq!(
        agentwm.send(Request::PointerMotion { x: 348.0, y: 360.0 }),
        Reply::Ok
    );
    wait_line("target", "agent-claude motion 292 392");
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    }
    wait_line("target", "agent-claude button 272 false");
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    wait_line("target", "agent-claude key 30 false");
    let user_now = read("user");
    let new_lines = &user_now[user_before.len()..];
    assert!(
        !new_lines.contains("key 30") && !new_lines.contains("button"),
        "the user's window got: {new_lines}"
    );
    let refused = agentwm.send(Request::AgentInput {
        agent: "claude".into(),
        event: SeatEvent::Key {
            code: KEY_A,
            pressed: true,
        },
    });
    assert!(
        matches!(&refused, Reply::Error { message } if message.contains("taken over")),
        "{refused:?}"
    );
    let failed = mcp.fails("type_text", json!({ "text": "x" }));
    assert!(failed.contains("taken over"), "{failed}");
    mcp.ok("list_windows", json!({}));

    // Over IPC the takeover cannot be ended; the user's key gives the screen back.
    agentwm.action("take-over-agent");
    assert!(taken_over());
    agentwm.chord(&[META, SHIFT, KEY_A]);
    assert!(!taken_over());
    mcp.ok("type_text", json!({ "text": "b" }));
    wait_line("target", "agent-claude key 48 true");
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    wait_line("user", "seat0 key 30 true");

    // Mod+A again: with one agent, the preview goes away.
    agentwm.chord(&[META, KEY_A]);
    let shot = agentwm.screenshot();
    assert!(close(shot.rgb(950, 580), CLEAR), "{:?}", shot.rgb(950, 580));
    assert!(!near(shot.rgb(879, 580), ORANGE));
}

#[test]
fn a_dialog_opened_from_an_agents_menu_gets_the_agents_keys() {
    let agentwm = Agentwm::start(
        "agent-menu",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let send = |event: SeatEvent| {
        let reply = agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event,
        });
        assert_eq!(reply, Reply::Ok);
    };
    let log = agentwm.dir.join("menu.log");
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    let wait_line = |line: &str| {
        wait_for(PATIENCE, || read().lines().any(|l| l == line).then_some(()))
            .unwrap_or_else(|| panic!("never got {line:?}; got:\n{}", read()));
    };
    let click = |x: f64, y: f64| {
        send(SeatEvent::Motion { x, y });
        for pressed in [true, false] {
            send(SeatEvent::Button {
                button: 272,
                pressed,
            });
        }
    };
    let command = [
        CLIENT,
        "--app-id",
        "menu",
        "--color",
        "00ff00",
        "--menu",
        "0000ff",
        "--log-input",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([log.display().to_string()])
    .collect();
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command,
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    agentwm.wait_for_window("menu");
    // Placed and focused before the first click: under load the window may still move.
    wait_line("agent-claude focus");
    let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
        panic!("no outputs");
    };
    let screen = outputs.iter().find(|o| o.agent.is_some()).unwrap();
    let window = wait_for(PATIENCE, || {
        let w = agentwm.window("menu");
        ((w.x, w.width) == (screen.x + 8, screen.width - 16)).then_some(w)
    })
    .expect("the window never filled the agent's screen");
    let (x, y) = ((window.x - screen.x) as f64, (window.y - screen.y) as f64);

    // The menu grabs the agent's seat; picking its entry closes it and opens a dialog, as
    // Dolphin's "Create New > Folder" does. The agent's next keys must reach the dialog, not
    // the window the menu belonged to.
    click(x + 100.0, y + 200.0);
    wait_line("agent-claude button 272 false");
    // The menu is drawn before its entry is picked.
    let shown = wait_for(PATIENCE, || {
        let shot = agentwm.screenshot_of(Some(&screen.name));
        close(shot.rgb((x + 60.0) as u32, (y + 60.0) as u32), [0, 0, 255]).then_some(())
    });
    assert!(shown.is_some(), "the menu never showed");
    click(x + 60.0, y + 60.0);
    wait_for(PATIENCE, || {
        agentwm
            .windows()
            .iter()
            .any(|w| w.title.as_deref() == Some("dialog"))
            .then_some(())
    })
    .expect("the dialog never opened");
    wait_line("agent-claude focus dialog");
    send(SeatEvent::Text { text: "a".into() });
    wait_line("agent-claude key 30 true dialog");
    assert!(
        !read().lines().any(|l| l == "agent-claude key 30 true"),
        "{}",
        read()
    );
}

#[test]
fn the_agent_reads_and_presses_elements_through_accessibility() {
    use serde_json::json;
    let demo = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("gtk4-demo-application"))
        .find(|p| p.is_file())
        .expect("gtk4-demo-application is in the dev shell; run the tests in `nix develop`");
    let agentwm = Agentwm::start(
        "a11y",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"tr\"\n",
    );
    let home = agentwm.dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");

    let mut mcp = McpClient::start(&agentwm, "claude");
    let started = mcp.ok(
        "launch",
        json!({ "command": [
            "env",
            format!("HOME={}", home.display()),
            format!("XDG_CONFIG_HOME={}", home.join(".config").display()),
            "GSETTINGS_BACKEND=memory",
            "GSK_RENDERER=cairo",
            demo,
        ] }),
    );
    assert!(started.starts_with("started"), "{started}");
    let window: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "app_id": "org.gtk.Demo4.App", "timeout_ms": 20000 }),
    ))
    .unwrap();
    let id = window["id"].as_u64().unwrap();

    let tree = mcp.ok("ui_tree", json!({ "window": id }));
    assert!(tree.contains("menu bar \"Menu bar\""), "{tree}");
    let (root, rect) = element(tree.lines().nth(1).unwrap());
    assert_eq!(
        rect,
        Some((
            0,
            0,
            window["width"].as_i64().unwrap() as i32,
            window["height"].as_i64().unwrap() as i32
        )),
        "the window's element covers the window: {tree}"
    );

    // Focus through the tree, then read back what was typed.
    let field = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "role": "text box" }),
    );
    let (field, _) = element(&field);
    // GTK takes focus only from a click, which element_action then makes.
    let focused = mcp.ok(
        "element_action",
        json!({ "element": field, "action": "focus" }),
    );
    assert!(
        focused.starts_with("clicked the middle of element"),
        "{focused}"
    );
    mcp.ok("type_text", json!({ "text": "Çağrı erişilebilir" }));
    let found = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "role": "text box", "text": "çağrı erişilebilir" }),
    );
    assert!(found.contains("= \"Çağrı erişilebilir"), "{found}");

    // After an action the agent can read only what changed in the tree.
    let changed = mcp.ok("ui_tree", json!({ "window": id, "changes": true }));
    assert!(changed.contains("since your last look"), "{changed}");
    assert!(
        changed
            .lines()
            .any(|l| l.starts_with("~ ") && l.contains("Çağrı erişilebilir")),
        "{changed}"
    );
    assert!(
        !changed.contains("menu bar"),
        "unchanged parts stay out: {changed}"
    );
    assert!(changed.lines().count() < tree.lines().count(), "{changed}");
    let same = mcp.ok("ui_tree", json!({ "window": id, "changes": true }));
    assert!(same.contains("nothing changed"), "{same}");

    // A position from the tree is where click lands: the Edit menu opens, and its items,
    // in a popup of their own, are in the tree too.
    let edit = mcp.ok(
        "find_element",
        json!({ "window": id, "name": "Edit", "role": "menu item" }),
    );
    let (_, Some((x, y, w, h))) = element(&edit) else {
        panic!("no place for Edit: {edit}")
    };
    mcp.ok(
        "click",
        json!({ "window": id, "x": x + w / 2, "y": y + h / 2 }),
    );
    let item = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "name": "select all", "role": "menu item" }),
    );
    assert!(item.contains("menu item \"Select All\""), "{item}");
    mcp.ok("key", json!({ "keys": "Escape" }));
    mcp.ok(
        "wait_for_element",
        json!({ "window": id, "name": "select all", "gone": true }),
    );

    // An action runs without the pointer: the window's About action opens a dialog.
    let done = mcp.ok(
        "element_action",
        json!({ "element": root, "action": "win.about" }),
    );
    assert!(done.starts_with("win.about"), "{done}");
    let about: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "title": "about", "pid": window["pid"] }),
    ))
    .unwrap();
    assert_ne!(about["id"], window["id"]);
    let missing = mcp.fails(
        "element_action",
        json!({ "element": root, "action": "no-such-action" }),
    );
    assert!(
        missing.contains("win.about"),
        "lists what there is: {missing}"
    );

    // The user's windows stay out of reach.
    let refused = mcp.fails("ui_tree", json!({ "window": user.id }));
    assert!(refused.contains("no window"), "{refused}");
    assert!(
        mcp.fails("element_action", json!({ "element": 99999 }))
            .contains("no element")
    );
    let log = match agentwm.send(Request::AgentLog {
        agent: "claude".into(),
        limit: 100,
    }) {
        Reply::AgentLog { entries } => entries,
        other => panic!("{other:?}"),
    };
    assert!(log.iter().any(|e| e.tool == "element_action" && e.ok));
}

#[test]
fn two_agents_work_at_once_each_on_its_own_screen() {
    use serde_json::json;
    let agentwm = Agentwm::start(
        "twoagents",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n\
         [agents]\nnames = [\"claude\", \"codex\"]\n",
    );
    let log = |app: &str| agentwm.dir.join(format!("{app}.log"));
    let read = |app: &str| std::fs::read_to_string(log(app)).unwrap_or_default();
    let mut a = McpClient::start(&agentwm, "claude");
    let mut b = McpClient::start(&agentwm, "codex");

    let screens = |mcp: &mut McpClient| -> serde_json::Value {
        serde_json::from_str(&mcp.ok("list_outputs", json!({}))).unwrap()
    };
    assert_eq!(screens(&mut a)[0]["name"], "AGENT-claude");
    assert_eq!(screens(&mut b)[0]["name"], "AGENT-codex");

    let launch = |mcp: &mut McpClient, app: &str, color: &str| -> u64 {
        let started = mcp.ok(
            "launch",
            json!({ "command": [CLIENT, "--app-id", app, "--color", color, "--log-input", log(app)] }),
        );
        let pid: i32 = started.rsplit(' ').next().unwrap().parse().unwrap();
        let found: serde_json::Value =
            serde_json::from_str(&mcp.ok("wait_for_window", json!({ "app_id": app, "pid": pid })))
                .unwrap();
        found["id"].as_u64().unwrap()
    };
    let wa = launch(&mut a, "first", "ff0000");
    let wb = launch(&mut b, "second", "00ff00");

    let ids = |mcp: &mut McpClient| -> Vec<u64> {
        let w: serde_json::Value =
            serde_json::from_str(&mcp.ok("list_windows", json!({}))).unwrap();
        w.as_array()
            .unwrap()
            .iter()
            .map(|w| w["id"].as_u64().unwrap())
            .collect()
    };
    assert_eq!(ids(&mut a), [wa]);
    assert_eq!(ids(&mut b), [wb]);
    assert!(
        a.fails("close", json!({ "window": wb }))
            .contains("not on AGENT-claude")
    );
    let refused = b.fails("click", json!({ "window": wa, "x": 1, "y": 1 }));
    assert!(refused.contains("no window"), "{refused}");

    // Both type at the same time; each window gets only its own agent's keys.
    a.ok("type_text", json!({ "text": "aaaa" }));
    b.ok("type_text", json!({ "text": "bbbb" }));
    let pressed = |app: &str, seat: &str| {
        read(app)
            .lines()
            .filter(|l| l.starts_with(&format!("{seat} key ")) && l.ends_with("true"))
            .count()
    };
    wait_for(PATIENCE, || {
        (pressed("first", "agent-claude") == 4 && pressed("second", "agent-codex") == 4)
            .then_some(())
    })
    .unwrap_or_else(|| panic!("first:\n{}\nsecond:\n{}", read("first"), read("second")));
    assert!(
        !read("first").contains("agent-codex key"),
        "{}",
        read("first")
    );
    assert!(
        !read("second").contains("agent-claude key"),
        "{}",
        read("second")
    );

    // One agent's layout action leaves the other's screen alone.
    a.ok("wm_action", json!({ "action": "set-layout floating" }));
    let shots = |mcp: &mut McpClient| mcp.call_raw("screenshot", json!({}));
    let (w, h, rgb) = decode_png(shots(&mut b)["content"][0]["data"].as_str().unwrap());
    let i = (((h / 2) * w + w / 2) * 3) as usize;
    assert!(
        close([rgb[i], rgb[i + 1], rgb[i + 2]], GREEN),
        "codex's screen shows its window"
    );

    // The stop key stops both.
    agentwm.action("stop-agents");
    assert!(
        a.fails("type_text", json!({ "text": "x" }))
            .contains("stop")
    );
    assert!(
        b.fails("type_text", json!({ "text": "x" }))
            .contains("stop")
    );
}

#[test]
fn screen_changes_give_the_agent_only_what_changed() {
    use serde_json::json;
    let agentwm = Agentwm::start("changes", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("target.log");
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    let mut mcp = McpClient::start(&agentwm, "claude");
    let started = mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00", "--menu", "0000ff", "--log-input", log] }),
    );
    let pid: i32 = started.rsplit(' ').next().unwrap().parse().unwrap();
    let found: serde_json::Value =
        serde_json::from_str(&mcp.ok("wait_for_window", json!({ "app_id": "target", "pid": pid })))
            .unwrap();
    let id = found["id"].as_u64().unwrap();
    wait_for(PATIENCE, || {
        read().contains("agent-claude focus").then_some(())
    })
    .expect("the window never got the agent's focus");
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));

    let first = mcp.call_raw("screen_changes", json!({}));
    let content = first["content"].as_array().unwrap();
    assert_eq!(content.len(), 2, "{first}");
    let (width, height, _) = decode_png(content[0]["data"].as_str().unwrap());
    assert_eq!((width, height), (1280, 800));
    assert!(
        content[1]["text"]
            .as_str()
            .unwrap()
            .contains("No earlier look")
    );
    let same = mcp.ok("screen_changes", json!({}));
    assert!(same.contains("Nothing changed"), "{same}");

    // The menu drawing counts as its window drawing.
    std::thread::sleep(Duration::from_millis(700));
    let clicked = Instant::now();
    mcp.ok("click", json!({ "window": id, "x": 300, "y": 200 }));
    wait_for(PATIENCE, || {
        read()
            .contains("agent-claude button 272 false")
            .then_some(())
    })
    .expect("the click never arrived");
    wait_for(PATIENCE, || {
        let windows: serde_json::Value =
            serde_json::from_str(&mcp.ok("list_windows", json!({}))).unwrap();
        let idle = windows[0]["idle_ms"].as_u64().unwrap();
        (u128::from(idle) < clicked.elapsed().as_millis()).then_some(())
    })
    .expect("the window counts as idle since before its new menu");
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));
    let changed = mcp.call_raw("screen_changes", json!({}));
    let content = changed["content"].as_array().unwrap();
    let text = content.last().unwrap()["text"].as_str().unwrap();
    assert!(text.contains("part(s) of your screen changed"), "{text}");
    assert!(
        text.contains(&format!("over window {id} (target)")),
        "{text}"
    );
    let images: Vec<_> = content
        .iter()
        .filter(|c| c["type"] == "image")
        .map(|c| decode_png(c["data"].as_str().unwrap()))
        .collect();
    assert!(!images.is_empty());
    let blue = images.iter().any(|(_, _, rgb)| {
        rgb.chunks(3)
            .any(|px| close([px[0], px[1], px[2]], [0, 0, 255]))
    });
    assert!(blue, "the opened menu is not in the changed parts: {text}");
    let pixels: u64 = images.iter().map(|(w, h, _)| *w as u64 * *h as u64).sum();
    assert!(
        pixels * 4 < 1280 * 800,
        "{pixels} pixels for a menu: {text}"
    );
    let again = mcp.ok("screen_changes", json!({}));
    assert!(again.contains("Nothing changed"), "{again}");
}

#[test]
fn an_agents_session_can_be_watched_afterwards() {
    use serde_json::json;
    let agentwm = Agentwm::start("replay", "[animations]\nenabled = false\n");
    let replay = || match agentwm.send(Request::AgentReplay {
        agent: "claude".into(),
    }) {
        Reply::AgentReplay { page } => page,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(replay(), None, "nothing done yet");
    let mut mcp = McpClient::start(&agentwm, "claude");
    let started = mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00"] }),
    );
    let pid: i32 = started.rsplit(' ').next().unwrap().parse().unwrap();
    mcp.ok("wait_for_window", json!({ "app_id": "target", "pid": pid }));
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 100 }));
    mcp.ok("click", json!({ "x": 100, "y": 100 }));
    mcp.fails("close", json!({ "window": 99999 }));

    let page = wait_for(PATIENCE, || {
        let page = replay()?;
        let text = std::fs::read_to_string(&page).ok()?;
        text.contains(r#""tool":"close""#).then_some((page, text))
    });
    let (page, text) = page.expect("the replay never got the last action");
    assert!(page.starts_with(agentwm.dir.join("state/agentwm/replays/claude")));
    for tool in ["launch", "wait_for_window", "wait_for_idle", "click"] {
        assert!(
            text.contains(&format!(r#""tool":"{tool}""#)),
            "{tool}: {text}"
        );
    }
    assert!(text.contains(r#""ok":false"#), "the failed close is marked");
    // The last picture shows the agent's window: a half-size picture of its 1280x800 screen.
    let last = text
        .rsplit(r#""frame":""#)
        .next()
        .and_then(|rest| rest.split('"').next())
        .unwrap();
    let file = std::fs::File::open(page.parent().unwrap().join(last)).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgb).unwrap();
    assert_eq!((info.width, info.height), (640, 400));
    let i = ((200 * 640 + 320) * 3) as usize;
    assert!(
        close([rgb[i], rgb[i + 1], rgb[i + 2]], [0, 255, 0]),
        "{last}"
    );
}

#[test]
fn events_tell_what_changed_and_agents_hear_only_their_own_screen() {
    use serde_json::json;
    let agentwm = Agentwm::start("events", "[animations]\nenabled = false\n");
    let heard = agentwm.events();
    let next = |want: &dyn Fn(&agentwm_ipc::Event) -> bool| {
        let deadline = Instant::now() + PATIENCE;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match heard.recv_timeout(left) {
                Ok(e) if want(&e) => return e,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        panic!("the event never came");
    };

    // The user hears windows open and close and workspaces change.
    agentwm.spawn_client("user", "ff0000");
    let opened = next(
        &|e| matches!(e, agentwm_ipc::Event::WindowOpened { window } if window.app_id.as_deref() == Some("user")),
    );
    let agentwm_ipc::Event::WindowOpened { window } = opened else {
        unreachable!()
    };
    next(
        &|e| matches!(e, agentwm_ipc::Event::FocusChanged { window: Some(id), .. } if *id == window.id),
    );
    agentwm.action("focus-workspace 2");
    next(&|e| matches!(e, agentwm_ipc::Event::WorkspaceShown { number: 2, .. }));
    agentwm.action("focus-workspace 1");
    next(&|e| matches!(e, agentwm_ipc::Event::WorkspaceShown { number: 1, .. }));

    // The agent hears its own window open, and nothing of the user's.
    let mut mcp = McpClient::start(&agentwm, "claude");
    assert!(mcp.ok("events", json!({})).starts_with("[]"));
    let out = agentwm.dir.join("agent-events.txt");
    mcp.ok(
        "launch",
        json!({ "command": ["sh", "-c", format!("AGENTWM_SOCKET={} timeout 120 {AGENTWM} msg events > {}", agentwm.socket.display(), out.display())] }),
    );
    // It listens once it says what changes on the agent's screen. (With no window there is no
    // second workspace to go to.)
    let probe = mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "probe", "--color", "ffffff"] }),
    );
    let probe: i32 = probe.rsplit(' ').next().unwrap().parse().unwrap();
    let found: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "app_id": "probe", "pid": probe }),
    ))
    .unwrap();
    let mut workspace = 1;
    wait_for(PATIENCE, || {
        workspace = 3 - workspace;
        mcp.ok(
            "wm_action",
            json!({ "action": format!("focus-workspace {workspace}") }),
        );
        // Longer than events take to go out, or a change back within that time is none.
        std::thread::sleep(Duration::from_millis(150));
        std::fs::read_to_string(&out).ok().filter(|t| !t.is_empty())
    })
    .expect("the agent's own program never listened");
    mcp.ok("wm_action", json!({ "action": "focus-workspace 1" }));
    mcp.ok("close", json!({ "window": found["id"] }));
    wait_for(PATIENCE, || {
        agentwm
            .windows()
            .iter()
            .all(|w| w.app_id.as_deref() != Some("probe"))
            .then_some(())
    })
    .expect("the probe never closed");
    mcp.ok("events", json!({ "wait_ms": 300 }));
    mcp.ok(
        "launch",
        json!({ "command": [CLIENT, "--app-id", "target", "--color", "00ff00"] }),
    );
    agentwm.spawn_client("user2", "0000ff");
    let said = mcp.ok(
        "events",
        json!({ "wait_ms": 60000, "kinds": ["window-opened"] }),
    );
    let events: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(events[0]["event"], "window-opened", "{said}");
    assert_eq!(events[0]["window"]["app_id"], "target", "{said}");
    assert_eq!(
        events[0]["window"]["x"], 8,
        "in the agent's own coordinates: {said}"
    );
    next(
        &|e| matches!(e, agentwm_ipc::Event::WindowOpened { window } if window.app_id.as_deref() == Some("user2")),
    );
    let later = mcp.ok("events", json!({ "wait_ms": 500 }));
    assert!(!later.contains("user2"), "{later}");
    let agent_heard = wait_for(PATIENCE, || {
        let text = std::fs::read_to_string(&out).ok()?;
        text.contains("target").then_some(text)
    })
    .expect("the agent's own program heard nothing");
    assert!(
        !agent_heard.contains("user2") && !agent_heard.contains("\"user\""),
        "an agent's program heard the user's windows: {agent_heard}"
    );
}

#[test]
fn the_agent_answers_a_file_window_with_a_path() {
    use serde_json::json;
    let demo = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("gtk4-print-editor"))
        .find(|p| p.is_file())
        .expect("gtk4-print-editor is in the dev shell; run the tests in `nix develop`");
    let agentwm = Agentwm::start(
        "choose-file",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let home = agentwm.dir.join("home");
    std::fs::create_dir_all(home.join("belgeler")).unwrap();
    let file = home.join("belgeler/not.txt");
    std::fs::write(&file, "agentwm dosya penceresi denemesi\n").unwrap();
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.ok(
        "launch",
        json!({ "command": [
            "env",
            format!("HOME={}", home.display()),
            format!("XDG_CONFIG_HOME={}", home.join(".config").display()),
            "GSETTINGS_BACKEND=memory",
            "GSK_RENDERER=cairo",
            format!("GSETTINGS_SCHEMA_DIR={}/glib-2.0/schemas", std::env::var("AGENTWM_GTK4_SCHEMAS").expect("run the tests in nix develop")),
            demo,
        ] }),
    );
    let window: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "app_id": "org.gtk.PrintEditor4", "timeout_ms": 20000 }),
    ))
    .unwrap();
    let id = window["id"].as_u64().unwrap();
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));
    mcp.ok("events", json!({}));
    // File, then Open: the print editor has no key for it.
    let file_menu = mcp.ok(
        "find_element",
        json!({ "window": id, "role": "menu item", "name": "file" }),
    );
    mcp.ok(
        "element_action",
        json!({ "element": element(file_menu.lines().next().unwrap()).0 }),
    );
    let open = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "role": "menu item", "name": "open" }),
    );
    mcp.ok(
        "element_action",
        json!({ "element": element(open.lines().next().unwrap()).0 }),
    );
    let opened = mcp.ok(
        "events",
        json!({ "wait_ms": 60000, "kinds": ["window-opened"] }),
    );
    assert!(opened.contains("window-opened"), "no file window: {opened}");
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 300 }));
    let chosen = mcp.ok("choose_file", json!({ "path": file.display().to_string() }));
    assert!(chosen.contains("closed"), "{chosen}");
    let shown = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "text": "dosya penceresi denemesi", "timeout_ms": 10000 }),
    );
    assert!(
        shown.contains("agentwm dosya penceresi denemesi"),
        "{shown}"
    );
    mcp.fails("choose_file", json!({ "path": "belgeler/not.txt" }));
}

#[test]
fn launch_tells_the_agent_when_a_program_exits_at_once() {
    use serde_json::json;
    let agentwm = Agentwm::start("early-exit", "[animations]\nenabled = false\n");
    let mut mcp = McpClient::start(&agentwm, "claude");
    let gone = mcp.ok("launch", json!({ "command": ["true"] }));
    assert!(gone.contains("exited within a second"), "{gone}");
    let stays = mcp.ok("launch", json!({ "command": ["sleep", "5"] }));
    assert!(stays.starts_with("started, pid"), "{stays}");
}
