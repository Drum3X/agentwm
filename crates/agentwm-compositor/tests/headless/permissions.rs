//! What agents may reach of the user's desktop, and how the user says yes or stops them.

use std::process::Command;
use std::time::{Duration, Instant};

use agentwm_ipc::{Reply, Request, SeatEvent};

use crate::measure::{close, island_red, read_ppm};
use crate::support::{
    AGENTWM, Agentwm, CLIENT, Image, McpClient, PATIENCE, TestBus, TestSession, element, wait_for,
};

#[test]
fn the_stop_key_cuts_agents_off_and_only_the_user_lets_them_go_on() {
    use serde_json::json;
    const META: u32 = 125;
    const ESC: u32 = 1;
    const KEY_A: u32 = 30;
    let agentwm = Agentwm::start(
        "stop",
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
    let input = |event: SeatEvent| {
        agentwm.send(Request::AgentInput {
            agent: "claude".into(),
            event,
        })
    };
    let stopped = || match agentwm.send(Request::Agents) {
        Reply::Agents { agents } => agents[0].stopped,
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
    wait_line("target", "agent-claude focus");

    // The agent's own Mod+Escape is plain input for its window.
    for (code, pressed) in [(META, true), (ESC, true), (ESC, false), (META, false)] {
        assert_eq!(input(SeatEvent::Key { code, pressed }), Reply::Ok);
    }
    wait_line("target", "agent-claude key 1 true");
    assert!(!stopped());

    // The agent holds a key and a button when the user presses the stop key; a wait it has
    // pending ends at once.
    assert_eq!(input(SeatEvent::Motion { x: 100.0, y: 100.0 }), Reply::Ok);
    for event in [
        SeatEvent::Button {
            button: 272,
            pressed: true,
        },
        SeatEvent::Key {
            code: KEY_A,
            pressed: true,
        },
    ] {
        assert_eq!(input(event), Reply::Ok);
    }
    let socket = agentwm.socket.clone();
    let presser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        for (code, pressed) in [(META, true), (ESC, true), (ESC, false), (META, false)] {
            agentwm_ipc::send(&socket, &Request::Key { code, pressed }).unwrap();
        }
    });
    let start = Instant::now();
    let waited = mcp.fails(
        "wait_for_window",
        json!({ "app_id": "never", "timeout_ms": 20000 }),
    );
    presser.join().unwrap();
    assert!(waited.contains("stop key"), "{waited}");
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert!(stopped());
    wait_line("target", "agent-claude key 30 false");
    wait_line("target", "agent-claude button 272 false");

    // Nothing an agent asks is done now, but the user's own input works.
    let refused = input(SeatEvent::Key {
        code: KEY_A,
        pressed: true,
    });
    assert!(
        matches!(&refused, Reply::Error { message } if message.contains("stop key")),
        "{refused:?}"
    );
    for request in [
        Request::Launch {
            agent: "claude".into(),
            command: vec![CLIENT.into()],
        },
        Request::AgentAction {
            agent: "claude".into(),
            action: "set-layout monocle".into(),
        },
        Request::AgentNotify {
            agent: "claude".into(),
            text: "hi".into(),
        },
    ] {
        let reply = agentwm.send(request.clone());
        assert!(
            matches!(reply, Reply::Error { .. }),
            "{request:?}: {reply:?}"
        );
    }
    mcp.fails("click", json!({ "x": 10, "y": 10 }));
    mcp.fails("list_windows", json!({}));
    agentwm.key(KEY_A, true);
    agentwm.key(KEY_A, false);
    wait_line("user", "seat0 key 30 true");

    // Over IPC the stop key only stops; the user's own key lets agents go on.
    agentwm.action("stop-agents");
    assert!(stopped());
    agentwm.chord(&[META, ESC]);
    assert!(!stopped());
    assert_eq!(
        input(SeatEvent::Key {
            code: 48,
            pressed: true
        }),
        Reply::Ok
    );
    wait_line("target", "agent-claude key 48 true");
    mcp.ok("list_windows", json!({}));

    // Every tool call and the stop key are in the action log, also in its file.
    let entries = match agentwm.send(Request::AgentLog {
        agent: "claude".into(),
        limit: 100,
    }) {
        Reply::AgentLog { entries } => entries,
        other => panic!("unexpected reply {other:?}"),
    };
    let summary: Vec<(String, bool)> = entries.iter().map(|e| (e.tool.clone(), e.ok)).collect();
    let want: Vec<(String, bool)> = [
        ("launch", true),
        ("wait_for_window", true),
        ("stopped", true),
        ("wait_for_window", false),
        ("click", false),
        ("list_windows", false),
        ("resumed", true),
        ("list_windows", true),
    ]
    .iter()
    .map(|(t, ok)| (t.to_string(), *ok))
    .collect();
    assert_eq!(summary, want);
    assert!(entries.iter().all(|e| e.time_ms > 0));
    assert!(entries[3].result.contains("stop key"), "{:?}", entries[3]);
    assert!(entries[0].detail.contains("target"), "{:?}", entries[0]);
    let file =
        std::fs::read_to_string(agentwm.dir.join("state/agentwm/agents/claude.jsonl")).unwrap();
    assert_eq!(file.lines().count(), want.len());
    assert!(!read("user").contains("agent"), "{}", read("user"));
}

#[test]
fn agent_processes_cannot_reach_the_users_desktop_through_the_socket() {
    use serde_json::json;
    let agentwm = Agentwm::start("caller", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");
    let socket = agentwm.socket.display().to_string();
    let out = |name: &str| agentwm.dir.join(name);
    let read = |name: &str| {
        let path = out(name);
        wait_for(PATIENCE, || {
            std::fs::read_to_string(&path)
                .ok()
                .filter(|text| text.contains("END"))
        })
        .unwrap_or_else(|| panic!("{} never finished", path.display()))
    };
    // What a shell of the agent would try: switch the user's workspace, close their window,
    // type into it, look at their screen, act for another agent.
    let tries = format!(
        "export AGENTWM_SOCKET={socket}
         {AGENTWM} msg action 'focus-workspace 3' 2>&1
         {AGENTWM} msg action close-window 2>&1
         {AGENTWM} msg key 30 down 2>&1
         {AGENTWM} msg screenshot {shot} 2>&1
         {AGENTWM} msg launch codex true 2>&1
         {AGENTWM} msg --json windows 2>&1
         echo END",
        shot = out("stolen.png").display()
    );

    // A program the agent started, even with its marker variable taken away.
    let mut mcp = McpClient::start(&agentwm, "claude");
    let script = out("program.sh");
    std::fs::write(&script, format!("unset AGENTWM_AGENT\n{tries}\n")).unwrap();
    mcp.ok(
        "launch",
        json!({ "command": ["sh", "-c", format!("sh {} > {}", script.display(), out("program.txt").display())] }),
    );
    let program = read("program.txt");

    // A shell command of the MCP client, here the shell `agentwm mcp` runs under.
    let mut client = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "(printf '%s\\n' '{init}' '{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}' \
               '{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{{\"name\":\"list_windows\",\"arguments\":{{}}}}}}'; sleep 2) \
               | {AGENTWM} mcp --agent claude --socket {socket} > /dev/null
             ({tries}) > {result}",
            init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
            result = out("client.txt").display(),
        ))
        .env_remove("AGENTWM_AGENT")
        .spawn()
        .unwrap();
    let from_client = read("client.txt");
    client.wait().unwrap();

    for (who, said) in [("program", &program), ("client", &from_client)] {
        assert_eq!(
            said.matches("cannot reach the user's desktop").count(),
            5,
            "{who}: {said}"
        );
        assert!(
            !said.contains(&format!("\"id\":{}", user.id)),
            "{who} saw the user's window: {said}"
        );
        assert!(
            !said.contains("\"user\""),
            "{who} saw the user's window: {said}"
        );
        assert!(
            said.contains("\"windows\""),
            "{who} still lists windows: {said}"
        );
    }
    assert!(!out("stolen.png").exists());
    let after = agentwm.window("user");
    assert_eq!((after.workspace, after.focused), (user.workspace, true));

    // The test itself, the user's side here, still can do all of it.
    agentwm.action("focus-workspace 3");
    assert!(!agentwm.window("user").visible);
}

#[test]
fn agents_reach_the_users_desktop_only_after_the_user_says_yes() {
    use agentwm_ipc::{SeatEvent, UserOp};
    const KEY_ESC: u32 = 1;
    const KEY_1: u32 = 2;
    const KEY_2: u32 = 3;
    const KEY_3: u32 = 4;
    const KEY_4: u32 = 5;
    let agentwm = Agentwm::start("ask", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");
    let file = agentwm.dir.join("cfg/agentwm/permissions.toml");
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let ask = |op: UserOp, ticket: Option<u64>| {
        agentwm.send(Request::UserDesktop {
            agent: "claude".into(),
            op,
            reason: "the user asked me to tidy up".into(),
            ticket,
        })
    };
    let to_ws2 = || UserOp::Action {
        action: "focus-workspace 2".into(),
    };
    let asked = |reply: Reply| match reply {
        Reply::Asked { ticket } => ticket,
        other => panic!("expected a question, got {other:?}"),
    };
    let banner = |agentwm: &Agentwm| {
        let shot = agentwm.screenshot();
        // The question's list hangs from the island at the top: there it differs from the
        // window below it.
        let (a, b) = (shot.rgb(640, 200), shot.rgb(640, 680));
        a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 10)
    };

    // Asking shows the question and changes nothing yet.
    let ticket = asked(ask(to_ws2(), None));
    assert!(
        wait_for(PATIENCE, || banner(&agentwm).then_some(())).is_some(),
        "the question is on screen"
    );
    assert_eq!(asked(ask(to_ws2(), Some(ticket))), ticket, "still waiting");
    assert!(agentwm.window("user").visible);

    // The agent's own keys cannot answer it; its input waits meanwhile.
    let refused = agentwm.send(Request::AgentInput {
        agent: "claude".into(),
        event: SeatEvent::Key {
            code: KEY_1,
            pressed: true,
        },
    });
    assert!(
        matches!(&refused, Reply::Error { message } if message.contains("question")),
        "{refused:?}"
    );
    // A key the user pressed as the question came up answers nothing.
    tap(KEY_1);
    assert_eq!(asked(ask(to_ws2(), Some(ticket))), ticket);

    // "Once": this request goes through, the next one asks again.
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_1);
    assert_eq!(ask(to_ws2(), Some(ticket)), Reply::Ok);
    assert!(!agentwm.window("user").visible, "workspace 2 is shown");
    assert!(!banner(&agentwm));
    assert_eq!(
        ask(
            UserOp::Action {
                action: "focus-workspace 1".into()
            },
            Some(ticket)
        ),
        Reply::Asked { ticket: ticket + 1 },
        "a once answer is used up"
    );

    // "No".
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_ESC);
    assert_eq!(
        ask(
            UserOp::Action {
                action: "focus-workspace 1".into()
            },
            Some(ticket + 1)
        ),
        Reply::Error {
            message: "the user said no".into()
        }
    );
    assert!(!agentwm.window("user").visible);
    assert!(!file.exists());

    // What cannot be done is refused before the user is bothered.
    for op in [
        UserOp::Action {
            action: "spawn foot".into(),
        },
        UserOp::Action {
            action: "quit".into(),
        },
        UserOp::Action {
            action: "stop-agents".into(),
        },
        UserOp::Focus { window: 9999 },
    ] {
        assert!(
            matches!(ask(op.clone(), None), Reply::Error { .. }),
            "{op:?}"
        );
    }
    assert!(!banner(&agentwm));

    // "This session" for seeing: the agent sees the user's windows but not its own screen's.
    agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            CLIENT.into(),
            "--app-id".into(),
            "agents".into(),
            "--color".into(),
            "00ff00".into(),
        ],
    });
    agentwm.wait_for_window("agents");
    let t = asked(ask(UserOp::Desktop, None));
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_3);
    let Reply::Desktop {
        outputs,
        workspaces,
        windows,
    } = ask(UserOp::Desktop, Some(t))
    else {
        panic!("no desktop")
    };
    assert_eq!(windows.iter().map(|w| w.id).collect::<Vec<_>>(), [user.id]);
    assert!(outputs.iter().all(|o| o.agent.is_none()) && !outputs.is_empty());
    assert!(workspaces.iter().all(|w| !w.output.starts_with("AGENT")));
    assert!(
        matches!(ask(UserOp::Desktop, None), Reply::Desktop { .. }),
        "no new question"
    );
    assert!(!file.exists(), "this session only");

    // "Always": written to permissions.toml; touching includes seeing.
    let t = asked(ask(UserOp::Focus { window: user.id }, None));
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_4);
    assert_eq!(ask(UserOp::Focus { window: user.id }, Some(t)), Reply::Ok);
    let after = agentwm.window("user");
    assert!(after.visible && after.focused);
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(
        written.contains("agent = \"claude\"")
            && written.contains("access = \"touch\"")
            && written.contains("target = \"desktop\""),
        "{written}"
    );
    assert_eq!(ask(to_ws2(), None), Reply::Ok, "no question any more");

    // The user lists the grants and takes some back.
    let grants = |agentwm: &Agentwm| match agentwm.send(Request::Permissions) {
        Reply::Permissions { grants } => grants
            .into_iter()
            .map(|g| (g.access, g.target, g.lasts, g.seconds_left))
            .collect::<Vec<_>>(),
        other => panic!("unexpected reply {other:?}"),
    };
    let s = |v: &str| v.to_string();
    let listed = grants(&agentwm);
    assert!(
        listed.contains(&(s("touch"), s("desktop"), s("always"), None))
            && listed.contains(&(s("see"), s("desktop"), s("session"), None)),
        "{listed:?}"
    );
    let revoked = agentwm.send(Request::Revoke {
        agent: Some("claude".into()),
        target: Some("desktop".into()),
    });
    assert!(
        matches!(revoked, Reply::Revoked { count } if count >= 2),
        "{revoked:?}"
    );
    assert!(
        !std::fs::read_to_string(&file).unwrap().contains("claude"),
        "taken out of the file too"
    );
    let t = asked(ask(to_ws2(), None));

    // "10 minutes": allowed until the time is up, listed with the time it has left.
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_2);
    assert_eq!(ask(to_ws2(), Some(t)), Reply::Ok);
    let listed = grants(&agentwm);
    assert!(
        listed.iter().any(|(a, t, l, left)| a == "touch"
            && t == "desktop"
            && l == "timed"
            && left.is_some_and(|s| (590..=600).contains(&s))),
        "{listed:?}"
    );
    assert!(!std::fs::read_to_string(&file).unwrap().contains("claude"));
    agentwm.action("revoke-permissions");
    assert!(grants(&agentwm).is_empty());
    let t = asked(ask(to_ws2(), None));
    std::thread::sleep(Duration::from_millis(700));
    tap(KEY_4);
    assert_eq!(ask(to_ws2(), Some(t)), Reply::Ok);

    // The user takes it back by editing the file; the agent is asked again.
    std::thread::sleep(Duration::from_millis(1100));
    std::fs::write(&file, "").unwrap();
    asked(ask(to_ws2(), None));

    // Stopping agents drops their questions.
    agentwm.action("stop-agents");
    assert!(!banner(&agentwm));
}

#[test]
fn mcp_tools_on_the_users_desktop_wait_for_the_answer() {
    use serde_json::json;
    let agentwm = Agentwm::start("ask-mcp", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "ff0000");
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");
    let mcp = McpClient::start(&agentwm, "claude");
    let (seen, first_answered) = std::sync::mpsc::channel();
    let waiting = std::thread::spawn(move || {
        let mut mcp = mcp;
        let started = Instant::now();
        let desktop = mcp.ok("user_desktop", json!({ "reason": "to see your windows" }));
        seen.send(()).unwrap();
        let refused = mcp.fails("user_action", json!({ "action": "focus-workspace 4" }));
        (started.elapsed(), desktop, refused, mcp)
    });
    std::thread::sleep(Duration::from_millis(1500));
    // A key answers only once its question has been up for a moment.
    let press_until = |code: u32, answered: &dyn Fn() -> bool| {
        wait_for(PATIENCE, || {
            if answered() {
                return Some(());
            }
            agentwm.key(code, true);
            agentwm.key(code, false);
            None
        })
        .expect("the question was never answered");
    };
    press_until(3, &|| first_answered.try_recv().is_ok());
    press_until(1, &|| waiting.is_finished());
    let (took, desktop, refused, mut mcp) = waiting.join().unwrap();
    assert!(
        took >= Duration::from_millis(1400),
        "it waited for the answer"
    );
    let desktop: serde_json::Value = serde_json::from_str(&desktop).unwrap();
    assert_eq!(desktop["windows"][0]["id"], user.id, "{desktop}");
    assert_eq!(desktop["windows"].as_array().unwrap().len(), 1);
    assert!(refused.contains("said no"), "{refused}");
    assert!(agentwm.window("user").visible);

    // Seeing was allowed for this session: a picture needs no new question.
    let shot = mcp.call_raw("user_screenshot", json!({}));
    assert_eq!(shot["content"][0]["type"], "image", "{shot}");
}

#[test]
fn agents_type_into_the_users_windows_with_permission_framed_and_without_key_bindings() {
    use agentwm_ipc::{SeatEvent, UserOp};
    let agentwm = Agentwm::start(
        "touch",
        "[animations]\nenabled = false\n[binds]\n\"Alt+X\" = \"focus-workspace 3\"\n",
    );
    let log = |name: &str| agentwm.dir.join(format!("{name}.log"));
    let read = |name: &str| std::fs::read_to_string(log(name)).unwrap_or_default();
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let user = agentwm.window("user");
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let send = |op: UserOp, ticket: Option<u64>| {
        agentwm.send(Request::UserDesktop {
            agent: "claude".into(),
            op,
            reason: String::new(),
            ticket,
        })
    };
    let answer = |op: UserOp, key: u32| {
        let Reply::Asked { ticket } = send(op.clone(), None) else {
            panic!("expected a question for {op:?}")
        };
        std::thread::sleep(Duration::from_millis(700));
        tap(key);
        send(op, Some(ticket))
    };
    let typing = UserOp::Input {
        window: user.id,
        events: vec![
            SeatEvent::Motion { x: 30.0, y: 40.0 },
            SeatEvent::Button {
                button: 0x110,
                pressed: true,
            },
            SeatEvent::Button {
                button: 0x110,
                pressed: false,
            },
            SeatEvent::Text { text: "a".into() },
            SeatEvent::Keys {
                keys: vec!["Alt_L".into(), "x".into()],
            },
        ],
    };

    // Asked for this app; "this session".
    assert_eq!(answer(typing.clone(), 4), Reply::Ok);
    let said = wait_for(PATIENCE, || {
        let l = read("user");
        l.contains("seat0 key 45 false").then_some(l)
    })
    .unwrap_or_else(|| read("user"));
    assert!(said.contains("seat0 motion 30 40"), "{said}");
    assert!(said.contains("seat0 button 272 true"), "{said}");
    assert!(
        said.contains("seat0 key 30 true"),
        "the text reached the window: {said}"
    );
    assert!(said.contains("seat0 key 45 true"), "so did Alt+X: {said}");
    let after = agentwm.window("user");
    assert!(after.visible && after.focused, "Alt+X ran no key binding");

    // The window is framed in the agent colour while the agent works in it.
    let shot = agentwm.screenshot();
    let [r, g, b] = shot.rgb((user.x + user.width / 2) as u32, (user.y - 2).max(0) as u32);
    assert!(
        r > 200 && (100..180).contains(&g) && b < 60,
        "frame colour {r},{g},{b}"
    );

    // Touching includes seeing this window: a picture of it needs no question.
    let path = agentwm.dir.join("window.png");
    let Reply::Desktop {
        windows, outputs, ..
    } = send(
        UserOp::Screenshot {
            path: path.clone(),
            output: None,
            window: Some(user.id),
        },
        None,
    )
    else {
        panic!("no picture")
    };
    assert_eq!(windows[0].id, user.id);
    assert_eq!(outputs[0].name, user.output);
    assert!(path.exists());

    // Another app is asked about on its own.
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id other --color 0000ff --log-input {}",
        log("other").display()
    ));
    agentwm.wait_for_window("other");
    let other = agentwm.window("other");
    let poke = UserOp::Input {
        window: other.id,
        events: vec![SeatEvent::Text { text: "b".into() }],
    };
    let Reply::Asked { ticket } = send(poke.clone(), None) else {
        panic!("other apps need their own yes")
    };
    // While a question is up, no input goes to any user window.
    assert!(
        matches!(send(typing.clone(), None), Reply::Error { message } if message.contains("question"))
    );
    std::thread::sleep(Duration::from_millis(700));
    tap(1);
    assert!(matches!(send(poke, Some(ticket)), Reply::Error { .. }));

    // A step handed over to the user: their keys go to the window meanwhile, the agent's wait,
    // and Super+Enter says it is done.
    let hand = || UserOp::HandOver {
        text: "Type your password".into(),
    };
    let Reply::Asked { ticket } = send(hand(), None) else {
        panic!("hand-over shows")
    };
    assert!(matches!(send(typing.clone(), None), Reply::Error { .. }));
    let typed = || {
        [read("user"), read("other")]
            .iter()
            .map(|l| l.matches("seat0 key 31 true").count())
            .sum::<usize>()
    };
    let before = typed();
    tap(31);
    assert!(
        wait_for(PATIENCE, || (typed() == before + 1).then_some(())).is_some(),
        "the user types on"
    );
    assert_eq!(send(hand(), Some(ticket)), Reply::Asked { ticket });
    std::thread::sleep(Duration::from_millis(700));
    agentwm.chord(&[125, 28]);
    assert_eq!(send(hand(), Some(ticket)), Reply::Ok);
    let Reply::Asked { ticket } = send(hand(), None) else {
        panic!()
    };
    std::thread::sleep(Duration::from_millis(700));
    agentwm.chord(&[125, 14]);
    assert!(
        matches!(send(hand(), Some(ticket)), Reply::Error { message } if message.contains("will not"))
    );
    assert_eq!(send(typing, None), Reply::Ok, "and the agent goes on");
    // The same keys from the user do run the binding.
    agentwm.chord(&[56, 45]);
    assert!(!agentwm.window("user").visible, "Alt+X is bound");
}

#[test]
fn agents_read_and_press_the_users_windows_through_accessibility_with_permission() {
    use agentwm_ipc::UserOp;
    use serde_json::json;
    let demo = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("gtk4-demo-application"))
        .find(|p| p.is_file())
        .expect("gtk4-demo-application is in the dev shell; run the tests in `nix develop`");
    let scratch = std::env::temp_dir().join(format!("agentwm-user-session-{}", std::process::id()));
    let session = TestSession::start(&scratch.join("session"));
    let agentwm = Agentwm::start_with_env(
        "user-a11y",
        "[animations]\nenabled = false\n",
        &[("DBUS_SESSION_BUS_ADDRESS", &session.address)],
    );
    // agentwm put an accessibility bus of its own in the session, since it had none.
    let bus = wait_for(PATIENCE, || {
        let out = Command::new("busctl")
            .args(["--address", &session.address, "call", "org.a11y.Bus"])
            .args(["/org/a11y/bus", "org.a11y.Bus", "GetAddress"])
            .output()
            .ok()?;
        out.status.success().then_some(())
    });
    assert!(bus.is_some(), "no accessibility bus in the session");

    let home = agentwm.dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    agentwm.action(&format!(
        "spawn env HOME={} XDG_CONFIG_HOME={} GSETTINGS_BACKEND=memory GSK_RENDERER=cairo {}",
        home.display(),
        home.join(".config").display(),
        demo.display()
    ));
    let window = wait_for(PATIENCE, || {
        agentwm
            .windows()
            .into_iter()
            .find(|w| w.app_id.as_deref() == Some("org.gtk.Demo4.App"))
    })
    .expect("the demo opened");
    assert_eq!(window.agent, None, "a window of the user's");

    // Without permission the agent is asked about; nothing is read.
    let reply = agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op: UserOp::A11y {
            window: window.id,
            touch: false,
        },
        reason: String::new(),
        ticket: None,
    });
    assert!(matches!(reply, Reply::Asked { .. }), "{reply:?}");
    std::thread::sleep(Duration::from_millis(700));
    agentwm.key(1, true);
    agentwm.key(1, false);

    let permissions = agentwm.dir.join("cfg/agentwm/permissions.toml");
    std::fs::write(
        &permissions,
        "[[allow]]\nagent = \"claude\"\naccess = \"see\"\ntarget = \"org.gtk.Demo4.App\"\n",
    )
    .unwrap();
    let mut mcp = McpClient::start(&agentwm, "claude");
    let tree = wait_for(PATIENCE, || {
        let answer = mcp.call_raw("user_ui_tree", json!({ "window": window.id }));
        let text = answer["content"][0]["text"].as_str()?.to_string();
        text.contains("menu bar").then_some(text)
    })
    .expect("the tree of the user's window");
    assert!(tree.starts_with(&format!("Window {}", window.id)), "{tree}");
    let found = mcp.ok(
        "user_find_element",
        json!({ "window": window.id, "role": "text box" }),
    );
    let (field, _) = element(found.lines().next().unwrap());

    // Seeing is not touching: acting on an element is asked about first.
    let reply = agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op: UserOp::A11y {
            window: window.id,
            touch: true,
        },
        reason: String::new(),
        ticket: None,
    });
    assert!(matches!(reply, Reply::Asked { .. }), "{reply:?}");
    std::thread::sleep(Duration::from_millis(700));
    agentwm.key(1, true);
    agentwm.key(1, false);
    std::fs::write(
        &permissions,
        "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"org.gtk.Demo4.App\"\n",
    )
    .unwrap();
    let done = mcp.ok(
        "element_action",
        json!({ "element": field, "action": "focus" }),
    );
    assert!(done.contains(&format!("element {field}")), "{done}");
    let shot = agentwm.screenshot();
    let [r, g, b] = shot.rgb(
        (window.x + window.width / 2) as u32,
        (window.y - 2).max(0) as u32,
    );
    assert!(
        r > 200 && (100..180).contains(&g) && b < 60,
        "framed: {r},{g},{b}"
    );
    drop(session);
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn agents_programs_cannot_start_the_users_password_stores() {
    let dir = std::env::temp_dir().join(format!("agentwm-wallet-services-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let services = dir.join("share/dbus-1/services");
    std::fs::create_dir_all(&services).unwrap();
    let service = |name: &str| {
        let mark = dir.join(format!("{name}.started"));
        std::fs::write(
            services.join(format!("{name}.service")),
            format!(
                "[D-BUS Service]\nName={name}\nExec=/bin/sh -c 'touch {}'\n",
                mark.display()
            ),
        )
        .unwrap();
        mark
    };
    let secrets = service("org.freedesktop.secrets");
    let wallet = service("org.kde.kwalletd6");
    let allowed = service("org.example.Allowed");
    let data_dirs = format!(
        "{}:{}",
        dir.join("share").display(),
        std::env::var("XDG_DATA_DIRS").unwrap_or_default()
    );
    let agentwm = Agentwm::start_with_env(
        "wallet",
        "[animations]\nenabled = false\n",
        &[("XDG_DATA_DIRS", &data_dirs)],
    );
    let done = dir.join("done");
    let ping = |name: &str| {
        format!(
            "dbus-send --session --print-reply --reply-timeout=2000 --dest={name} / org.freedesktop.DBus.Peer.Ping;"
        )
    };
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            format!(
                "{}{}{} touch {}",
                ping("org.freedesktop.secrets"),
                ping("org.kde.kwalletd6"),
                ping("org.example.Allowed"),
                done.display()
            ),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    wait_for(PATIENCE, || done.exists().then_some(())).expect("the agent's program finished");
    assert!(allowed.exists(), "other services still start");
    assert!(!secrets.exists(), "the secret service did not start");
    assert!(!wallet.exists(), "the wallet did not start");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tag_shows_who_shares_the_screen_and_a_key_stops_them() {
    let agentwm = Agentwm::start("casts", "[animations]\nenabled = false\n");
    agentwm.spawn_client("user", "0000ff");
    agentwm.wait_for_window("user");
    let casts = |agentwm: &Agentwm| match agentwm.send(Request::Casts) {
        Reply::Casts { casts } => casts,
        other => panic!("unexpected reply {other:?}"),
    };
    let tagged = |agentwm: &Agentwm| island_red(&agentwm.screenshot()) > 8;
    assert!(casts(&agentwm).is_empty());
    assert!(!tagged(&agentwm));

    let log = agentwm.dir.join("cast.log");
    let before = Instant::now();
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id caster --cast {}",
        log.display()
    ));
    agentwm.wait_for_window("caster");
    let listed = wait_for(PATIENCE, || {
        let casts = casts(&agentwm);
        (!casts.is_empty()).then_some(casts)
    })
    .expect("the cast was never listed");
    // A screenshot's session is short; only one that lasts counts as sharing.
    assert!(
        before.elapsed() >= Duration::from_millis(1500),
        "too early to call it sharing"
    );
    assert_eq!(listed.len(), 1);
    assert!(listed[0].program.starts_with("agentwm-test"), "{listed:?}");
    assert!(listed[0].shares.starts_with("HEADLESS"), "{listed:?}");
    wait_for(PATIENCE, || tagged(&agentwm).then_some(())).expect("no red dot on the island");
    // What programs capture leaves the island out: the other side of a call does not see it.
    let out = agentwm.dir.join("shared.ppm");
    agentwm.action(&format!("spawn sh -c 'grim -t ppm {}'", out.display()));
    let (w, _, rgb) = wait_for(PATIENCE, || read_ppm(&out)).expect("grim ran");
    let shared = Image {
        width: w as u32,
        data: rgb
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
    };
    assert_eq!(
        island_red(&shared),
        0,
        "the island is in the shared picture"
    );
    assert!(
        (300..630).all(|x| close(shared.rgb(x, 24), [0, 0, 255])),
        "something of the island is in the shared picture"
    );

    agentwm.action("stop-casts");
    assert!(casts(&agentwm).is_empty());
    wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .contains("cast stopped")
            .then_some(())
    })
    .expect("the program never heard its cast stop");
    wait_for(PATIENCE, || (!tagged(&agentwm)).then_some(())).expect("the tag stayed");
}

#[test]
fn agents_send_notifications_and_read_the_users_with_permission() {
    use serde_json::json;
    let bus = TestBus::start();
    let agentwm = Agentwm::start_full(
        "notifications",
        "[animations]\nenabled = false\n",
        &[("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str())],
        "1280x720",
    );
    let heard = agentwm.events();
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.ok("events", json!({}));

    let notify = |app: &str, summary: &str, body: &str| {
        let sent = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
                "--method",
                "org.freedesktop.Notifications.Notify",
                "--",
                app,
                "0",
                "",
                summary,
                body,
                "[]",
                "{}",
                "-1",
            ])
            .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
            .output()
            .unwrap();
        assert!(
            sent.status.success(),
            "{}",
            String::from_utf8_lossy(&sent.stderr)
        );
    };
    // agentwm watches the bus from some moment after its start.
    let probe = |e: &agentwm_ipc::Event| matches!(e, agentwm_ipc::Event::Notification { notification } if notification.app == "probe");
    wait_for(PATIENCE, || {
        notify("probe", "probe", "");
        heard
            .recv_timeout(Duration::from_millis(500))
            .ok()
            .filter(probe)
    })
    .expect("agentwm never watched the bus");

    // A program's notification reaches the user's events and is kept, not the agent's events.
    notify("mail", "Yeni posta", "Ayşe: toplantı 3'te");
    let event = wait_for(PATIENCE, || {
        heard.recv_timeout(PATIENCE).ok().filter(|e| !probe(e))
    })
    .expect("the user heard no notification");
    assert!(
        matches!(&event, agentwm_ipc::Event::Notification { notification } if notification.summary == "Yeni posta"),
        "{event:?}"
    );
    let agent_heard = mcp.ok("events", json!({ "wait_ms": 500 }));
    assert!(!agent_heard.contains("posta"), "{agent_heard}");

    // Reading them needs the user's yes; here an "always" answer in the file.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/permissions.toml"),
        "[[allow]]\nagent = \"claude\"\naccess = \"see\"\ntarget = \"notifications\"\n",
    )
    .unwrap();
    let read: serde_json::Value = serde_json::from_str(&mcp.ok(
        "user_notifications",
        json!({ "reason": "to see if the mail came" }),
    ))
    .unwrap();
    let last = read.as_array().unwrap().last().unwrap();
    assert_eq!(last["app"], "mail", "{read}");
    assert_eq!(last["body"], "Ayşe: toplantı 3'te", "{read}");

    // The agent's own notification goes to the user's notification server under its name.
    mcp.ok(
        "send_notification",
        json!({ "summary": "Görev bitti", "body": "Rapor kaydedildi" }),
    );
    let got = wait_for(PATIENCE, || {
        let got = bus.got.lock().unwrap().clone();
        got.iter()
            .any(|(app, _, _)| app == "agentwm: claude")
            .then_some(got)
    })
    .expect("the agent's notification never came");
    assert!(got.contains(&(
        "agentwm: claude".into(),
        "Görev bitti".into(),
        "Rapor kaydedildi".into()
    )));
}

#[test]
fn agents_have_a_clipboard_of_their_own_and_reach_the_users_with_permission() {
    use serde_json::json;
    let editor = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("gtk4-print-editor"))
        .find(|p| p.is_file())
        .expect("gtk4-print-editor is in the dev shell; run the tests in `nix develop`");
    let agentwm = Agentwm::start(
        "clipboard",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let home = agentwm.dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut mcp = McpClient::start(&agentwm, "claude");
    mcp.fails("clipboard", json!({}));
    mcp.ok(
        "launch",
        json!({ "command": [
            "env",
            format!("HOME={}", home.display()),
            "GSETTINGS_BACKEND=memory",
            "GSK_RENDERER=cairo",
            format!(
                "GSETTINGS_SCHEMA_DIR={}/glib-2.0/schemas",
                std::env::var("AGENTWM_GTK4_SCHEMAS").expect("run the tests in nix develop")
            ),
            editor,
        ] }),
    );
    let window: serde_json::Value = serde_json::from_str(&mcp.ok(
        "wait_for_window",
        json!({ "app_id": "org.gtk.PrintEditor4", "timeout_ms": 20000 }),
    ))
    .unwrap();
    let id = window["id"].as_u64().unwrap();
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));
    mcp.ok("click", json!({ "window": id, "x": 400, "y": 300 }));

    // What the agent copies, a program on its screen pastes.
    mcp.ok("clipboard", json!({ "text": "ajanın panosu: çğış" }));
    assert_eq!(mcp.ok("clipboard", json!({})), "ajanın panosu: çğış");
    mcp.ok("key", json!({ "keys": "ctrl+v" }));
    let pasted = mcp.ok(
        "wait_for_element",
        json!({ "window": id, "text": "ajanın panosu", "timeout_ms": 10000 }),
    );
    assert!(pasted.contains("çğış"), "{pasted}");

    // What a program on its screen copies, the agent reads.
    // Select everything with the cursor keys: the print editor gives ctrl+a no meaning.
    mcp.ok("key", json!({ "keys": "ctrl+End ctrl+shift+Home Delete" }));
    mcp.ok("type_text", json!({ "text": "copied by the editor" }));
    mcp.ok("key", json!({ "keys": "ctrl+End ctrl+shift+Home ctrl+c" }));
    mcp.ok("wait_for_idle", json!({ "quiet_ms": 200 }));
    assert_eq!(mcp.ok("clipboard", json!({})), "copied by the editor");

    // The user's clipboard is another one, reached only with their yes.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/permissions.toml"),
        "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"clipboard\"\n",
    )
    .unwrap();
    let (users, _) = mcp.call("user_clipboard", json!({ "reason": "to check" }));
    assert!(!users.contains("copied by the editor"), "{users}");
    mcp.ok(
        "user_clipboard",
        json!({ "text": "for the user", "reason": "the link they asked for" }),
    );
    assert_eq!(
        mcp.ok("user_clipboard", json!({ "reason": "to check" })),
        "for the user"
    );
    assert_eq!(mcp.ok("clipboard", json!({})), "copied by the editor");
}

#[test]
fn without_a_bus_of_their_own_agents_programs_never_reach_the_users() {
    let bus = TestBus::start();
    // A PATH without dbus-daemon: the agent's own bus cannot start.
    let bin = std::env::temp_dir().join(format!("agentwm-no-daemon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in ["sh", "touch", "dbus-send"] {
        let found = std::env::split_paths(&path)
            .map(|d| d.join(tool))
            .find(|p| p.is_file())
            .unwrap_or_else(|| panic!("{tool} is in the dev shell"));
        std::os::unix::fs::symlink(found, bin.join(tool)).unwrap();
    }
    let agentwm = Agentwm::start_with_env(
        "no-bus",
        "[animations]\nenabled = false\n",
        &[
            ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    let reached = agentwm.dir.join("reached");
    let done = agentwm.dir.join("done");
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            format!(
                "dbus-send --session --print-reply --reply-timeout=2000 \
                 --dest=org.freedesktop.Notifications /org/freedesktop/Notifications \
                 org.freedesktop.DBus.Peer.Ping && touch {}; touch {}",
                reached.display(),
                done.display()
            ),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    wait_for(PATIENCE, || done.exists().then_some(())).expect("the agent's program finished");
    assert!(
        !reached.exists(),
        "the agent's program reached the user's D-Bus session"
    );
    let _ = std::fs::remove_dir_all(&bin);
}

/// Agents that ask and are never heard of again: each question leaves when its time is over,
/// the next one takes its place, and the user has their keyboard back. Between the asking and
/// the end only the trace files are read, so no request can be what takes a question away.
#[test]
fn a_question_whose_agent_is_gone_leaves_by_itself() {
    const KEY_4: u32 = 5;
    const KEY_A: u32 = 30;
    let dir = std::env::temp_dir().join(format!("agentwm-ask-end-trace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let agentwm = Agentwm::start_with_env(
        "ask-end",
        "[agents]\nnames = [\"claude\", \"codex\"]\n",
        &[
            ("AGENTWM_HEADLESS_ASK_WAIT_MS", "4000"),
            ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ("AGENTWM_HEADLESS_ON_DEMAND", "1"),
            ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
        ],
    );
    let log = agentwm.dir.join("user.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log.display()
    ));
    agentwm.wait_for_window("user");
    let ask = |agent: &str, reason: &str, ticket: Option<u64>| {
        let reply = agentwm.send(Request::UserDesktop {
            agent: agent.into(),
            op: agentwm_ipc::UserOp::Desktop,
            reason: reason.into(),
            ticket,
        });
        match reply {
            Reply::Asked { ticket } => ticket,
            other => panic!("expected a question, got {other:?}"),
        }
    };
    // The island's height in the last frame it moved in.
    let height = || {
        let text = std::fs::read_to_string(dir.join("island.txt")).unwrap_or_default();
        let (whole, _) = text.rsplit_once('\n')?;
        whole.lines().last()?.split(' ').nth(5)?.parse::<f64>().ok()
    };
    let drawn = || {
        let text = std::fs::read_to_string(dir.join("glass-HEADLESS-1.txt"));
        text.unwrap_or_default().lines().count()
    };
    // The height the island rests at, once `ok` holds for it and nothing is drawn any more.
    let rests = |what: &str, ok: &dyn Fn(f64) -> bool| {
        let mut last = (0, Instant::now());
        wait_for(PATIENCE, || {
            let now = drawn();
            if now != last.0 {
                last = (now, Instant::now());
            }
            let h = height()?;
            (ok(h) && last.1.elapsed() > Duration::from_millis(300)).then_some(h)
        })
        .unwrap_or_else(|| panic!("{what}: {:?}", height()))
    };

    // The first question's reason makes it taller than the second.
    let asked = Instant::now();
    let first = ask("claude", "to tidy up the windows", None);
    let tall = rests("the first question never came", &|h| h > 100.0);
    // Asked halfway through the first one's time, so it is up for as long after it.
    wait_for(PATIENCE, || {
        (asked.elapsed() >= Duration::from_secs(2)).then_some(())
    });
    let second = ask("codex", "", None);
    rests("the second never took its place", &|h| {
        h > 100.0 && h < tall - 5.0
    });
    assert!(asked.elapsed() >= Duration::from_secs(4), "it ended early");
    rests("the second never left", &|h| h < 60.0);

    // The keyboard is the user's again, and what they type answers nothing.
    for code in [KEY_4, KEY_A] {
        agentwm.key(code, true);
        agentwm.key(code, false);
    }
    wait_for(PATIENCE, || {
        let got = std::fs::read_to_string(&log).unwrap_or_default();
        got.contains("seat0 key 30 true").then_some(())
    })
    .expect("the user's keys never reached their window");
    assert!(!agentwm.dir.join("cfg/agentwm/permissions.toml").exists());
    // Their old tickets are worth nothing: both have to ask again.
    assert!(ask("claude", "", Some(first)) > second);
    assert!(ask("codex", "", Some(second)) > second);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A step whose agent is never heard of again leaves by itself, counted as neither done nor
/// refused; only that agent asking about that very step keeps it.
#[test]
fn a_handed_over_step_whose_agent_is_gone_leaves_by_itself() {
    use agentwm_ipc::UserOp;
    const WAIT: Duration = Duration::from_millis(2000);
    let dir = std::env::temp_dir().join(format!("agentwm-hand-end-trace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let agentwm = Agentwm::start_with_env(
        "hand-end",
        "[agents]\nnames = [\"claude\", \"codex\"]\n",
        &[
            ("AGENTWM_HEADLESS_HAND_OVER_WAIT_MS", "2000"),
            ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ("AGENTWM_HEADLESS_ON_DEMAND", "1"),
            ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
        ],
    );
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/permissions.toml"),
        "[[allow]]\nagent = \"claude\"\naccess = \"touch\"\ntarget = \"user\"\n",
    )
    .unwrap();
    agentwm.action(&format!("spawn {CLIENT} --app-id user --color ff0000"));
    agentwm.wait_for_window("user");
    let window = agentwm.window("user").id;
    let send = |agent: &str, op: UserOp, ticket: Option<u64>| {
        agentwm.send(Request::UserDesktop {
            agent: agent.into(),
            op,
            reason: String::new(),
            ticket,
        })
    };
    let hand = |agent: &str, ticket: Option<u64>| {
        let text = "Type your password".into();
        send(agent, UserOp::HandOver { text }, ticket)
    };
    let start = |agent: &str| match hand(agent, None) {
        Reply::Asked { ticket } => ticket,
        other => panic!("{agent}'s step was not taken: {other:?}"),
    };
    let withdrawn = |agent: &str, ticket: u64| {
        let reply = hand(agent, Some(ticket));
        assert!(
            matches!(&reply, Reply::Error { message } if message.contains("withdrawn")),
            "{reply:?}"
        );
    };
    let typing = || {
        let events = vec![SeatEvent::Text { text: "a".into() }];
        send("claude", UserOp::Input { window, events }, None)
    };
    // Whether the list is open, from the trace alone: no request can be what ends the step.
    let open = || {
        let text = std::fs::read_to_string(dir.join("island.txt")).unwrap_or_default();
        let whole = text.rsplit_once('\n').map_or("", |(whole, _)| whole);
        let height = whole.lines().last().and_then(|l| l.split(' ').nth(5));
        let h: f64 = height.map_or(0.0, |h| h.parse().unwrap());
        (h > 100.0, h < 60.0)
    };
    let shows = |what: &str| {
        wait_for(PATIENCE, || open().0.then_some(())).unwrap_or_else(|| panic!("{what}: not shown"))
    };
    let leaves = |what: &str| {
        wait_for(PATIENCE, || open().1.then_some(())).unwrap_or_else(|| panic!("{what}: stayed"))
    };

    // Never asked about: it goes, and agents reach the user's windows again.
    let asked = Instant::now();
    let first = start("claude");
    assert!(matches!(typing(), Reply::Error { message } if message.contains("on screen")));
    shows("the first step");
    leaves("the first step");
    assert!(asked.elapsed() >= WAIT, "it left early");
    assert_eq!(typing(), Reply::Ok);
    withdrawn("claude", first);

    // Asked about, it stays past its time.
    let second = start("codex");
    let asked = Instant::now();
    let mut last = asked;
    while asked.elapsed() < WAIT * 2 {
        last = Instant::now();
        assert_eq!(
            hand("codex", Some(second)),
            Reply::Asked { ticket: second },
            "withdrawn while its agent asks"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    // Its agent stops asking: another one's asking, about this step or its own, neither keeps
    // it nor takes it away, and a new step is taken once it has gone.
    let third = wait_for(PATIENCE, || {
        assert!(matches!(hand("claude", Some(second)), Reply::Error { .. }));
        match hand("claude", None) {
            Reply::Asked { ticket } => Some(ticket),
            _ => None,
        }
    })
    .expect("another agent's asking kept the step");
    assert!(last.elapsed() >= WAIT, "another agent ended the step");
    withdrawn("codex", second);

    // Answered but never collected: the answer is forgotten after the same time.
    let asked = Instant::now();
    agentwm.chord(&[125, 28]);
    wait_for(PATIENCE, || {
        (asked.elapsed() > WAIT + Duration::from_millis(500)).then_some(())
    });
    withdrawn("claude", third);

    // A question over the step stays when the step's time is over, and nothing comes back
    // after it.
    leaves("the third step");
    let asked = Instant::now();
    let fourth = start("claude");
    assert!(matches!(
        send("codex", UserOp::Desktop, None),
        Reply::Asked { .. }
    ));
    shows("the question");
    wait_for(PATIENCE, || {
        (asked.elapsed() > WAIT + Duration::from_millis(500)).then_some(())
    });
    assert!(open().0, "the question left with the step");
    withdrawn("claude", fourth);
    agentwm.key(1, true);
    agentwm.key(1, false);
    leaves("the question");
    let _ = std::fs::remove_dir_all(&dir);
}
