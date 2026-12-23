//! Screens and their workspaces.

use agentwm_ipc::{Reply, Request};

use crate::measure::close;
use crate::support::{Agentwm, CLEAR, GREEN, PATIENCE, RED, outputs, wait_for, without_agents};

/// Screen, number, layout, window count and whether it is shown, for every workspace.
fn workspace_list(agentwm: &Agentwm) -> Vec<(String, usize, String, usize, bool)> {
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    workspaces
        .into_iter()
        .map(|w| (w.output, w.number, w.layout, w.windows.len(), w.active))
        .collect()
}

#[test]
fn every_screen_has_its_own_workspaces() {
    let config = "[animations]\nenabled = false\n[outputs.\"HEADLESS-2\"]\nscale = 2.0\n";
    let agentwm = Agentwm::start_full("screens", config, &[], "1280x720,1600x1200");
    let one = |focused| ("HEADLESS-1".to_string(), 0, 0, 1280, 720, 1.0, focused);
    let two = |x, focused| ("HEADLESS-2".to_string(), x, 0, 800, 600, 2.0, focused);
    assert_eq!(outputs(&agentwm), vec![one(true), two(1280, false)]);

    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    agentwm.action("focus-output-right");
    assert_eq!(outputs(&agentwm), vec![one(false), two(1280, true)]);
    agentwm.spawn_client("green", "00ff00");
    agentwm.expect_geometry("green", (1288, 8, 388, 584));
    let on = |output: &str, x, y, color| {
        wait_for(PATIENCE, || {
            close(agentwm.screenshot_of(Some(output)).rgb(x, y), color).then_some(())
        })
        .unwrap_or_else(|| {
            let got = agentwm.screenshot_of(Some(output)).rgb(x, y);
            panic!("{output} at {x},{y}: want {color:?}, got {got:?}")
        })
    };
    on("HEADLESS-2", 400, 600, GREEN);
    on("HEADLESS-1", 320, 360, RED);

    // A workspace switch changes only the focused screen.
    agentwm.action("focus-workspace 2");
    assert!(agentwm.window("red").visible && !agentwm.window("green").visible);
    on("HEADLESS-2", 400, 600, CLEAR);
    on("HEADLESS-1", 320, 360, RED);
    agentwm.action("focus-workspace 1");
    assert!(agentwm.window("green").focused);

    agentwm.action("set-layout master");
    let s = |o: &str, n, l: &str, w, a| (o.to_string(), n, l.to_string(), w, a);
    assert_eq!(
        workspace_list(&agentwm),
        vec![
            s("HEADLESS-1", 1, "scrolling", 1, true),
            s("HEADLESS-1", 2, "scrolling", 0, false),
            s("HEADLESS-2", 1, "master", 1, true),
            s("HEADLESS-2", 2, "scrolling", 0, false),
        ]
    );

    // The window follows when sent to the other screen.
    agentwm.action("move-to-output-left");
    agentwm.expect_geometry("green", (644, 8, 628, 704));
    assert!(agentwm.window("green").focused);
    assert_eq!(outputs(&agentwm), vec![one(true), two(1280, false)]);

    // Screens move when the config says so.
    let path = agentwm.dir.join("cfg/agentwm/config.toml");
    std::fs::write(&path, format!("{config}position = {{ x = -800, y = 0 }}\n")).unwrap();
    wait_for(PATIENCE, || {
        (outputs(&agentwm) == vec![one(true), two(-800, false)]).then_some(())
    })
    .unwrap_or_else(|| panic!("screens did not move: {:?}", outputs(&agentwm)));
    agentwm.expect_geometry("red", (8, 8, 628, 704));

    // A workspace moves to another screen whole, keeps its id and is shown there.
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    let id = workspaces
        .iter()
        .find(|w| w.active && w.output == "HEADLESS-1")
        .unwrap()
        .id;
    agentwm.action("move-workspace-to-output-left");
    agentwm.expect_geometry("red", (-792, 8, 388, 584));
    assert_eq!(outputs(&agentwm), vec![one(false), two(-800, true)]);
    let Reply::Workspaces { workspaces } = agentwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let workspaces = without_agents(workspaces);
    let moved = workspaces.iter().find(|w| w.id == id).unwrap();
    assert!(moved.output == "HEADLESS-2" && moved.active, "{moved:?}");
    assert!(agentwm.window("green").focused);
    on("HEADLESS-1", 320, 360, CLEAR);
}
