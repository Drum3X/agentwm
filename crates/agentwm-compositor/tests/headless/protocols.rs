//! Wayland protocols, screen sharing, the session and the screens' power.

use std::time::Duration;

use agentwm_ipc::{Reply, Request};

use crate::measure::{close, read_ppm};
use crate::support::{Agentwm, CLIENT, GREEN, Image, PATIENCE, wait_for};

#[test]
fn clipboard_managers_reach_only_the_users_clipboard_and_every_client_gets_wl_compositor_6() {
    let agentwm = Agentwm::start("globals", "[animations]\nenabled = false\n");
    let user = agentwm.dir.join("user-globals.txt");
    let agent = agentwm.dir.join("agent-globals.txt");
    agentwm.action(&format!("spawn sh -c 'wayland-info > {}'", user.display()));
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            format!("wayland-info > {}", agent.display()),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    let done = |p: &std::path::Path| {
        std::fs::read_to_string(p)
            .ok()
            .filter(|s| s.contains("wl_compositor"))
    };
    let user = wait_for(PATIENCE, || done(&user)).expect("user wayland-info");
    let agent = wait_for(PATIENCE, || done(&agent)).expect("agent wayland-info");
    // Clients built on Hyprland's toolkit (hyprpolkitagent, hyprlock) bind version 6 and stop
    // on anything older.
    for listing in [&user, &agent] {
        let line = listing
            .lines()
            .find(|l| l.contains("'wl_compositor'"))
            .unwrap();
        let version: u32 = line
            .split("version:")
            .nth(1)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap();
        assert!(version >= 6, "{line}");
    }
    for global in [
        "zwp_pointer_constraints_v1",
        "zwp_relative_pointer_manager_v1",
        "zxdg_exporter_v2",
        "wp_single_pixel_buffer_manager_v1",
        "ext_idle_notifier_v1",
        "zwp_idle_inhibit_manager_v1",
    ] {
        assert!(user.contains(global), "{global} for the user");
        assert!(agent.contains(global), "{global} for agents");
    }
    for global in [
        "ext_data_control_manager_v1",
        "zwlr_data_control_manager_v1",
        "ext_workspace_manager_v1",
        "zwlr_foreign_toplevel_manager_v1",
        "zwlr_output_manager_v1",
        "zwlr_gamma_control_manager_v1",
        "zwlr_screencopy_manager_v1",
    ] {
        assert!(user.contains(global), "{global} for the user");
        assert!(!agent.contains(global), "no {global} for agents");
    }
}

#[test]
fn a_locked_session_shows_only_the_locker_and_keeps_agents_out() {
    use agentwm_ipc::{SeatEvent, UserOp};
    let agentwm = Agentwm::start(
        "session-lock",
        "[animations]\nenabled = false\n[binds]\n\"Alt+X\" = \"focus-workspace 3\"\n",
    );
    let log = |name: &str| agentwm.dir.join(format!("{name}.log"));
    let read = |name: &str| std::fs::read_to_string(log(name)).unwrap_or_default();
    let wait_line = |name: &str, line: &str| {
        wait_for(PATIENCE, || read(name).contains(line).then_some(()))
            .unwrap_or_else(|| panic!("{name} never got {line:?}:\n{}", read(name)));
    };
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let desktop = || {
        agentwm.send(Request::UserDesktop {
            agent: "claude".into(),
            op: UserOp::Desktop,
            reason: String::new(),
            ticket: None,
        })
    };
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id user --color ff0000 --log-input {}",
        log("user").display()
    ));
    agentwm.wait_for_window("user");
    let w = agentwm.window("user");
    let (cx, cy) = ((w.x + w.width / 2) as u32, (w.y + w.height / 2) as u32);
    let center = |shot: &Image| shot.rgb(cx, cy);
    wait_line("user", "seat0 focus");
    let red = || {
        wait_for(PATIENCE, || {
            (center(&agentwm.screenshot()) == [255, 0, 0]).then_some(())
        })
    };
    assert!(
        red().is_some(),
        "the user's window shows: {:?}",
        center(&agentwm.screenshot())
    );

    agentwm.action(&format!(
        "spawn {CLIENT} --app-id locker --color 00ff00 --log-input {} --lock-session 0000ff",
        log("locker").display()
    ));
    wait_line("locker", "session locked");
    let blue = wait_for(PATIENCE, || {
        (center(&agentwm.screenshot()) == [0, 0, 255]).then_some(())
    });
    assert!(
        blue.is_some(),
        "only the lock surface shows: {:?}",
        center(&agentwm.screenshot())
    );

    // Keys go to the locker alone; no binding runs.
    let user_keys = read("user").matches(" key ").count();
    tap(30);
    agentwm.chord(&[56, 45]);
    wait_line("locker", "seat0 key 45 true");
    assert_eq!(read("user").matches(" key ").count(), user_keys);
    assert!(agentwm.window("user").visible, "Alt+X ran nothing");

    // Agents cannot reach the user's desktop, and are not even asked about; their own screen
    // still works.
    assert!(
        matches!(desktop(), Reply::Error { message } if message.contains("locked")),
        "refused while locked"
    );
    let reply = agentwm.send(Request::AgentInput {
        agent: "claude".into(),
        event: SeatEvent::Motion { x: 10.0, y: 10.0 },
    });
    assert_eq!(reply, Reply::Ok);
    assert_eq!(
        center(&agentwm.screenshot()),
        [0, 0, 255],
        "no question banner"
    );

    tap(28);
    wait_line("locker", "session unlocked");
    assert!(red().is_some(), "the desktop is back");
    assert!(matches!(desktop(), Reply::Asked { .. }));
}

#[test]
fn screenshot_tools_copy_the_users_screens_and_windows_but_not_for_agents() {
    let agentwm = Agentwm::start("screencopy", "[animations]\nenabled = false\n");
    agentwm.spawn_client("left", "ff0000");
    agentwm.wait_for_window("left");
    agentwm.spawn_client("right", "0000ff");
    agentwm.wait_for_window("right");
    agentwm.wait_for(
        |shot| {
            let r = agentwm.window("right");
            shot.rgb((r.x + r.width / 2) as u32, (r.y + r.height / 2) as u32) == [0, 0, 255]
        },
        "both windows drawn",
    );
    let grim = |args: &str, name: &str| {
        let out = agentwm.dir.join(format!("{name}.ppm"));
        let _ = std::fs::remove_file(&out);
        agentwm.action(&format!(
            "spawn sh -c 'grim -t ppm {args} {}'",
            out.display()
        ));
        wait_for(PATIENCE, || read_ppm(&out))
    };

    // A whole screen, as it shows.
    let (w, h, rgb) = grim("", "screen").expect("grim took the screen");
    assert_eq!((w, h), (1280, 720));
    let left = agentwm.window("left");
    let at = |x: i32, y: i32| {
        let i = (y as usize * w + x as usize) * 3;
        [rgb[i], rgb[i + 1], rgb[i + 2]]
    };
    assert_eq!(at(left.x + 20, left.y + 20), [255, 0, 0]);

    // One window, by the identifier the window list gives it.
    let right = agentwm.window("right");
    let (w, h, rgb) =
        grim(&format!("-T agentwm-{}", right.id), "window").expect("grim took the window");
    assert_eq!((w as i32, h as i32), (right.width, right.height));
    assert!(rgb.chunks(3).all(|p| p == [0, 0, 255]), "only that window");

    // Agents' programs find nothing to copy.
    let out = agentwm.dir.join("agent.txt");
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            format!(
                "grim -t ppm {}.ppm; echo $? > {}",
                out.display(),
                out.display()
            ),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    let code = wait_for(PATIENCE, || {
        std::fs::read_to_string(&out).ok().filter(|s| !s.is_empty())
    })
    .expect("grim ran for the agent");
    assert_ne!(code.trim(), "0", "grim failed for the agent");
}

#[test]
fn as_the_login_session_agentwm_says_it_is_ready_and_starts_the_session_programs() {
    let dir = std::env::temp_dir().join(format!("agentwm-notify-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let notify = dir.join("notify");
    let socket = std::os::unix::net::UnixDatagram::bind(&notify).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let marks = dir.join("marks");
    let config = format!(
        "[animations]\nenabled = false\nstartup = [\"sh -c 'echo always >> {m}'\"]\n\
         session_startup = [\"sh -c 'echo session >> {m}'\"]\n",
        m = marks.display()
    );
    // The config's top-level keys go before any table.
    let config = config.replacen("[animations]\nenabled = false\n", "", 1)
        + "[animations]\nenabled = false\n";
    let agentwm = Agentwm::start_args(
        "session",
        &config,
        &[("NOTIFY_SOCKET", notify.to_str().unwrap())],
        "1280x720",
        &["--session"],
    );
    let mut buf = [0u8; 64];
    let n = socket
        .recv(&mut buf)
        .expect("agentwm told systemd it is ready");
    assert_eq!(&buf[..n], b"READY=1");
    let both = wait_for(PATIENCE, || {
        let m = std::fs::read_to_string(&marks).ok()?;
        (m.contains("always") && m.contains("session")).then_some(m)
    });
    assert!(both.is_some(), "startup and session_startup both ran");
    drop(agentwm);

    // Without --session only `startup` runs, and nothing is told to systemd.
    std::fs::remove_file(&marks).unwrap();
    let _plain = Agentwm::start_with_env(
        "no-session",
        &config,
        &[("NOTIFY_SOCKET", notify.to_str().unwrap())],
    );
    let always = wait_for(PATIENCE, || {
        std::fs::read_to_string(&marks)
            .ok()
            .filter(|m| m.contains("always"))
    })
    .expect("startup ran");
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !std::fs::read_to_string(&marks).unwrap().contains("session"),
        "{always}"
    );
    socket
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    assert!(socket.recv(&mut buf).is_err(), "no ready notice");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn panels_show_the_users_workspaces_and_windows_and_act_on_them() {
    let agentwm = Agentwm::start("panel", "[animations]\nenabled = false\n");
    agentwm.spawn_client("first", "ff0000");
    agentwm.wait_for_window("first");
    agentwm.spawn_client("second", "00ff00");
    agentwm.wait_for_window("second");
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: [CLIENT, "--app-id", "agentapp", "--color", "0000ff"]
            .map(String::from)
            .to_vec(),
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    agentwm.wait_for_window("agentapp");

    let read = |log: &std::path::Path| std::fs::read_to_string(log).unwrap_or_default();
    let last_workspaces = |log: &std::path::Path| {
        read(log)
            .lines()
            .rfind(|l| l.starts_with("workspaces"))
            .map(str::to_string)
    };
    let wait_workspaces = |log: &std::path::Path, want: &str| {
        wait_for(PATIENCE, || {
            (last_workspaces(log).as_deref() == Some(want)).then_some(())
        })
        .unwrap_or_else(|| panic!("never got {want:?}; got:\n{}", read(log)));
    };

    // A task bar: the user's windows only; a click brings one forward, a middle click closes one.
    let log = agentwm.dir.join("panel.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id panel --color 333333 --panel {} --panel-raise first --panel-close second",
        log.display()
    ));
    wait_for(PATIENCE, || {
        let l = read(&log);
        (l.contains("task first active=true") && l.contains("task second closed")).then_some(())
    })
    .unwrap_or_else(|| panic!("raise and close never happened; got:\n{}", read(&log)));
    assert!(
        wait_for(PATIENCE, || {
            agentwm
                .windows()
                .iter()
                .all(|w| w.app_id.as_deref() != Some("second"))
                .then_some(())
        })
        .is_some(),
        "the closed window went away"
    );
    assert!(read(&log).contains("task panel"), "{}", read(&log));
    assert!(!read(&log).contains("agentapp"), "{}", read(&log));

    // Workspaces: the shown one is starred and follows switches.
    wait_workspaces(&log, "workspaces 1* 2");
    agentwm.action("focus-workspace 2");
    wait_workspaces(&log, "workspaces 1 2*");

    // A click on a workspace shows it.
    let log2 = agentwm.dir.join("panel2.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id panel2 --color 444444 --panel {} --panel-activate 1",
        log2.display()
    ));
    wait_workspaces(&log2, "workspaces 1* 2 3");
    wait_workspaces(&log, "workspaces 1* 2 3");
}

#[test]
fn screen_setting_programs_change_the_users_screens_until_the_config_is_reloaded() {
    let config_text = "[animations]\nenabled = false\n";
    let agentwm = Agentwm::start_full("randr", config_text, &[], "1280x720,1600x1200");
    let randr = |args: &str, name: &str| {
        let out = agentwm.dir.join(format!("{name}.txt"));
        agentwm.action(&format!(
            "spawn sh -c 'wlr-randr {args} > {o}.tmp 2>&1; echo $? >> {o}.tmp; mv {o}.tmp {o}'",
            o = out.display()
        ));
        wait_for(PATIENCE, || std::fs::read_to_string(&out).ok())
            .unwrap_or_else(|| panic!("wlr-randr {args} never finished"))
    };
    let screens = || {
        let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
            panic!("no outputs");
        };
        outputs
            .into_iter()
            .filter(|o| o.name.starts_with("HEADLESS"))
            .map(|o| (o.name, o.x, o.y, o.width, o.height, o.scale))
            .collect::<Vec<_>>()
    };

    let list = randr("", "list");
    assert!(
        list.contains("HEADLESS-1") && list.contains("HEADLESS-2"),
        "{list}"
    );
    assert!(list.contains("1600x1200"), "{list}");
    assert!(
        !list.contains("AGENT"),
        "agent screens are not listed: {list}"
    );
    assert_eq!(
        screens(),
        vec![
            ("HEADLESS-1".into(), 0, 0, 1280, 720, 1.0),
            ("HEADLESS-2".into(), 1280, 0, 1600, 1200, 1.0),
        ]
    );

    // Swap the screens and make the big one sharper.
    let out = randr(
        "--output HEADLESS-2 --pos 0,0 --scale 2 --output HEADLESS-1 --pos 800,0",
        "set",
    );
    assert_eq!(out.trim(), "0", "{out}");
    assert_eq!(
        screens(),
        vec![
            ("HEADLESS-1".into(), 800, 0, 1280, 720, 1.0),
            ("HEADLESS-2".into(), 0, 0, 800, 600, 2.0),
        ]
    );
    // The program hears the change too.
    let list = randr("", "after");
    assert!(list.contains("Scale: 2.0"), "{list}");

    // A mode the screen does not have is refused and changes nothing.
    let out = randr("--output HEADLESS-1 --mode 640x480", "bad");
    assert_ne!(out.trim().lines().last(), Some("0"), "{out}");
    assert_eq!(screens()[0].3, 1280);

    // Reloading the config puts the config's settings back.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        format!("{config_text}# reloaded\n"),
    )
    .unwrap();
    assert!(
        wait_for(PATIENCE, || {
            (screens()[1] == ("HEADLESS-2".into(), 1280, 0, 1600, 1200, 1.0)).then_some(())
        })
        .is_some(),
        "{:?}",
        screens()
    );
}

#[test]
fn night_light_programs_are_told_when_a_screen_has_no_colour_tables() {
    let agentwm = Agentwm::start("gamma", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("gamma.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id night --color 202020 --gamma {}",
        log.display()
    ));
    // The headless screens have none; real ones answer with their table size.
    let got = wait_for(PATIENCE, || {
        std::fs::read_to_string(&log).ok().filter(|l| !l.is_empty())
    })
    .expect("the program got an answer");
    assert_eq!(got.trim(), "gamma failed");
}

#[test]
fn older_screen_copy_programs_copy_the_users_screen() {
    let agentwm = Agentwm::start(
        "wlr-copy",
        "[animations]\nenabled = false\n[layout]\ndefault = \"monocle\"\n",
    );
    agentwm.action(&format!("spawn {CLIENT} --app-id blue --color 2080c0"));
    agentwm.wait_for_window("blue");
    let log = agentwm.dir.join("copy.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id copier --color 2080c0 --screencopy {}",
        log.display()
    ));
    let got = wait_for(PATIENCE, || {
        std::fs::read_to_string(&log).ok().filter(|l| !l.is_empty())
    })
    .expect("the program got its copy");
    let Reply::Outputs { outputs } = agentwm.send(Request::Outputs) else {
        panic!("no outputs");
    };
    let screen = outputs.iter().find(|o| o.agent.is_none()).unwrap();
    assert_eq!(
        got.trim(),
        format!("screencopy {}x{} 2080c0", screen.width, screen.height)
    );
}

#[test]
fn programs_learn_when_their_frames_reach_the_screen_and_its_refresh_rate() {
    let agentwm = Agentwm::start("presentation", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("presented.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id timed --presentation {}",
        log.display()
    ));
    agentwm.wait_for_window("timed");
    let got = wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .ok()
            .filter(|l| l.contains("presented"))
    })
    .expect("the frame was presented");
    // The headless screen refreshes every 16 ms.
    assert!(got.contains("presented refresh=16000000"), "{got}");
}

/// Frame callbacks the `--frames` client has logged.
fn frames_logged(log: &std::path::Path) -> usize {
    std::fs::read_to_string(log)
        .map(|l| l.lines().count())
        .unwrap_or(0)
}

/// Those it logs within `period`.
fn frames_during(log: &std::path::Path, period: Duration) -> usize {
    let before = frames_logged(log);
    std::thread::sleep(period);
    frames_logged(log) - before
}

/// Waits until callbacks come again, then compares a second of them with the screen's
/// refreshes in it: one each (a busy client may miss some), never more.
fn expect_a_frame_each_refresh(agentwm: &Agentwm, log: &std::path::Path, when: &str) {
    let before = frames_logged(log);
    wait_for(PATIENCE, || (frames_logged(log) > before + 1).then_some(()))
        .unwrap_or_else(|| panic!("no frame callbacks {when}"));
    let began = std::time::Instant::now();
    agentwm.send(Request::FrameStats { start: true });
    let frames = frames_during(log, Duration::from_secs(1));
    let refreshes = agentwm.frames_counted();
    // The headless screen refreshes every 16 ms: about 60 a second.
    let most = began.elapsed().as_millis() as usize / 16 + 8;
    assert!(
        refreshes <= most,
        "{refreshes} refreshes {when}, at most {most}"
    );
    assert!(
        frames * 2 >= refreshes && frames <= refreshes + 8,
        "{frames} frames in {refreshes} refreshes {when}"
    );
}

#[test]
fn shown_programs_get_a_frame_callback_each_refresh_and_hidden_ones_about_one_a_second() {
    let agentwm = Agentwm::start("frames", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("frames.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id ticking --frames {}",
        log.display()
    ));
    agentwm.wait_for_window("ticking");
    wait_for(PATIENCE, || {
        (frames_during(&log, Duration::from_millis(100)) > 0).then_some(())
    })
    .expect("frame callbacks started");

    // The headless screen refreshes every 16 ms: about 60 a second, and never more than one
    // per refresh although the program answers each with a commit.
    expect_a_frame_each_refresh(&agentwm, &log, "while shown");

    agentwm.action("focus-workspace 2");
    std::thread::sleep(Duration::from_millis(300));
    let hidden = frames_during(&log, Duration::from_secs(3));
    assert!(
        (1..=5).contains(&hidden),
        "{hidden} frames in 3 s while hidden"
    );

    agentwm.action("focus-workspace 1");
    expect_a_frame_each_refresh(&agentwm, &log, "once shown again");
}

#[test]
fn windows_go_fullscreen_from_a_key_and_on_their_own_request() {
    let agentwm = Agentwm::start("fullscreen", "");
    for (id, color) in [("red", "ff0000"), ("green", "00ff00")] {
        agentwm.spawn_client(id, color);
        agentwm.wait_for_window(id);
    }
    let tiled = (644, 8, 628, 704);
    let whole = (0, 0, 1280, 720);
    agentwm.expect_geometry("green", tiled);

    agentwm.action("toggle-fullscreen");
    agentwm.expect_geometry("green", whole);
    assert!(
        wait_for(PATIENCE, || (!agentwm.window("red").visible).then_some(())).is_some(),
        "the other window is hidden under the fullscreen one"
    );
    assert!(
        wait_for(PATIENCE, || {
            close(agentwm.screenshot().rgb(2, 2), GREEN).then_some(())
        })
        .is_some(),
        "the fullscreen window reaches the corner of the screen"
    );
    agentwm.action("toggle-fullscreen");
    agentwm.expect_geometry("green", tiled);
    assert!(agentwm.window("red").visible);

    agentwm.action("toggle-fullscreen");
    agentwm.expect_geometry("green", whole);
    agentwm.action("focus-left");
    agentwm.expect_geometry("green", tiled);
    assert!(
        agentwm.window("red").focused,
        "focus leaving ends fullscreen"
    );

    agentwm.action(&format!(
        "spawn {CLIENT} --app-id game --color 0000ff --fullscreen"
    ));
    agentwm.wait_for_window("game");
    agentwm.expect_geometry("game", whole);
}

#[test]
fn screens_turn_off_until_the_user_moves() {
    let agentwm = Agentwm::start("monitorsoff", "[animations]\nenabled = false\n");
    let log = agentwm.dir.join("frames.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id ticking --frames {}",
        log.display()
    ));
    agentwm.wait_for_window("ticking");
    wait_for(PATIENCE, || {
        (frames_during(&log, Duration::from_millis(100)) > 0).then_some(())
    })
    .expect("frame callbacks started");

    agentwm.action("power-off-monitors");
    std::thread::sleep(Duration::from_millis(300));
    let off = frames_during(&log, Duration::from_secs(3));
    assert!((1..=5).contains(&off), "{off} frames in 3 s while off");

    agentwm.send(Request::PointerMove { dx: 5.0, dy: 5.0 });
    expect_a_frame_each_refresh(&agentwm, &log, "once on again");
}
