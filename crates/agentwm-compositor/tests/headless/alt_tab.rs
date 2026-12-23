//! The Alt-Tab switcher.

use std::time::Duration;

use crate::support::{Agentwm, Image, PATIENCE, island_rested, side_by_side, wait_for};
#[cfg(feature = "glass")]
use {crate::measure::wallpaper, agentwm_ipc::Request, std::path::Path};

/// Whether a colour is one of the test windows' own, untouched.
fn pure(c: [u8; 3]) -> bool {
    c.iter().all(|c| matches!(c, 0 | 170 | 255))
}

/// How many icons lie in the switcher's panel in the middle of the screen: runs along it, at
/// least half an icon wide, that look unlike the panel just above the icons. Thinner runs are
/// the panel's rim.
fn icons_in_row(shot: &Image) -> usize {
    let icon = |x: u32| {
        let (a, b) = (shot.rgb(x, 360), shot.rgb(x, 312));
        a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 40)
    };
    // Runs of such places closer than a few pixels count as one.
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in (0..shot.width).filter(|x| icon(*x)) {
        match runs.last_mut() {
            Some((_, end)) if x - *end <= 4 => *end = x,
            _ => runs.push((x, x)),
        }
    }
    runs.iter().filter(|(a, b)| b - a >= 24).count()
}

#[test]
fn alt_tab_goes_through_windows_in_the_order_they_were_used() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    const Q: u32 = 16;
    let agentwm = Agentwm::start(
        "switcher",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let focused = |agentwm: &Agentwm| {
        agentwm
            .windows()
            .into_iter()
            .find(|w| w.focused)
            .and_then(|w| w.app_id)
            .unwrap_or_default()
    };
    let wait_focus = |agentwm: &Agentwm, app: &str| {
        wait_for(PATIENCE, || (focused(agentwm) == app).then_some(()))
            .unwrap_or_else(|| panic!("{app} never got the focus; {} has it", focused(agentwm)));
    };
    for (app, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        agentwm.spawn_client(app, color);
        agentwm.wait_for_window(app);
        wait_focus(&agentwm, app);
    }

    // A quick Alt+Tab goes back to the window used before, and another one returns.
    agentwm.key(ALT, true);
    tap(TAB);
    agentwm.key(ALT, false);
    wait_focus(&agentwm, "green");
    agentwm.key(ALT, true);
    tap(TAB);
    agentwm.key(ALT, false);
    wait_focus(&agentwm, "blue");

    // Held, it shows a panel in the middle with an icon for each app; Tab twice selects the
    // oldest.
    agentwm.key(ALT, true);
    tap(TAB);
    tap(TAB);
    let band = |shot: &Image| (600..680).map(|x| shot.rgb(x, 360)).find(|c| !pure(*c));
    agentwm.wait_for(
        |s| band(s).is_some() && icons_in_row(s) == 3,
        "the panel over the windows with three icons",
    );
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            std::path::Path::new(&dir).join("switcher-test.png"),
        )
        .unwrap();
    }
    // Escape leaves it without switching.
    tap(ESC);
    agentwm.key(ALT, false);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(focused(&agentwm), "blue");
    agentwm.wait_for_pixels(&[((1270, 700), [0, 0, 255])]);

    // Letting go switches, also to a window on another workspace.
    agentwm.action("move-to-workspace 2");
    agentwm.action("focus-workspace 1");
    wait_for(PATIENCE, || (!agentwm.window("blue").visible).then_some(()))
        .expect("blue never left");
    std::thread::sleep(Duration::from_millis(900));
    let now = focused(&agentwm);
    agentwm.key(ALT, true);
    tap(TAB);
    agentwm.key(ALT, false);
    wait_focus(&agentwm, "blue");
    assert!(agentwm.window("blue").visible, "its workspace is shown");
    assert_ne!(now, "blue");

    // q closes the selected window and the switcher stays open on the rest.
    agentwm.key(ALT, true);
    tap(TAB);
    agentwm.wait_for(|s| icons_in_row(s) == 3, "the switcher open");
    tap(Q);
    agentwm.key(ALT, false);
    wait_for(PATIENCE, || (agentwm.windows().len() == 2).then_some(())).expect("q closed nothing");
}

/// The switcher drawn by the compositor's own interface (a frosted panel, a glass selector): it
/// opens over light, dark and many-coloured windows, its selection moves to the next icon and it
/// goes again. Saves the frames under target/karsilastirma/l6/alttab7/.
#[test]
#[cfg(feature = "glass")]
fn alt_tab_opens_moves_its_selection_and_closes_on_the_kits_glass() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/karsilastirma/l6/alttab7");
    std::fs::create_dir_all(&out).unwrap();
    let strip_of = |n: u64| {
        agentwm_layout::switcher::Switcher::new(
            (0..n)
                .map(|i| agentwm_layout::switcher::Candidate {
                    id: agentwm_layout::WindowId(i),
                    stamp: Some(10 - i),
                    app_id: Some(format!("app{i}")),
                    on_workspace: true,
                    on_output: true,
                    width: 1.,
                    height: 1.,
                })
                .collect(),
        )
        .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.))
    };
    let strip = strip_of(5);
    // The panel of n apps in the middle: an icon at each icon's centre, the windows just
    // beside it on the left and right.
    let panel = |shot: &Image, n: u64, rgb: [u8; 3], tone: &str| {
        let s = strip_of(n);
        let y = (s.band.y + s.band.h / 2.) as u32;
        for (_, r) in &s.icons {
            let c = shot.rgb((r.x + r.w / 2.) as u32, (r.y + r.h / 2.) as u32);
            assert_ne!(c, rgb, "{tone}: no icon at {r:?}");
        }
        assert_eq!(shot.rgb(s.band.x as u32 - 90, y), rgb, "{tone}: {n} apps");
        assert_eq!(
            shot.rgb(s.band.right() as u32 + 90, y),
            rgb,
            "{tone}: {n} apps"
        );
    };
    // Beside each icon, inside its selection's room: a few points down its left side.
    let beside = |i: usize| {
        let r = strip.icons[i].1;
        [0.03f64, 0.07, 0.11].into_iter().flat_map(move |k| {
            [0.25f64, 0.5, 0.75].map(|v| ((r.x - r.w * k) as u32, (r.y + r.h * v) as u32))
        })
    };
    let tones = [
        ("light", "e8e8ee", [0xe8, 0xe8, 0xee]),
        ("dark", "1e1e22", [0x1e, 0x1e, 0x22]),
    ];
    side_by_side(2, &tones, |&(tone, colour, rgb)| {
        let agentwm = Agentwm::start(
            &format!("l6-alttab-{tone}"),
            &format!("[theme]\nappearance = \"{tone}\"\n[input.keyboard]\nlayout = \"us\"\n"),
        );
        let tap = |code: u32| {
            agentwm.key(code, true);
            agentwm.key(code, false);
        };
        let save = |name: &str| {
            let shot = agentwm.screenshot();
            std::fs::copy(
                agentwm.dir.join("shot.png"),
                out.join(format!("{tone}-{name}.png")),
            )
            .unwrap();
            shot
        };
        for app in ["red", "green"] {
            agentwm.spawn_client(app, colour);
            agentwm.wait_for_window(app);
        }
        agentwm.still();
        agentwm.wait_for_pixels(&[((1270, 360), rgb)]);
        agentwm.key(ALT, true);
        tap(TAB);
        agentwm.still();
        let two = save("open-2");
        panel(&two, 2, rgb, tone);
        assert_eq!(two.rgb(1270, 360), rgb, "{tone}: a panel, not a strip");
        tap(ESC);
        agentwm.key(ALT, false);
        agentwm.still();

        for app in ["blue", "cyan", "pink"] {
            agentwm.spawn_client(app, colour);
            agentwm.wait_for_window(app);
        }
        agentwm.still();
        agentwm.wait_for_pixels(&[((1270, 360), rgb)]);

        agentwm.key(ALT, true);
        tap(TAB);
        agentwm.still();
        let open = save("open-5");
        assert_eq!(open.rgb(1270, 360), rgb, "{tone}: a panel, not a strip");
        panel(&open, 5, rgb, tone);
        // The frosted panel is a grey of the page's tone: neither black nor white.
        let side = open.rgb(
            strip.band.x as u32 + 8,
            (strip.band.y + strip.band.h / 2.) as u32,
        );
        let grey = side.iter().map(|c| *c as u32).sum::<u32>() / 3;
        let want = if tone == "dark" { 18..70 } else { 200..252 };
        assert!(want.contains(&grey), "{tone}: the panel is {side:?}");

        tap(TAB);
        std::thread::sleep(Duration::from_millis(60));
        save("moving");
        agentwm.still();
        let moved = save("moved");
        // The selection's glass bends the icon under it out to its rim, so beside the icon its
        // room looks different from the plain panel (a little, clear glass over frosted): it
        // left icon 1 and rests by icon 2.
        let differ = |a: &Image, b: &Image, i: usize| -> u32 {
            beside(i)
                .map(|(x, y)| {
                    let s = |shot: &Image| shot.rgb(x, y).iter().map(|c| *c as i32).sum::<i32>();
                    s(a).abs_diff(s(b))
                })
                .sum()
        };
        assert!(
            differ(&open, &moved, 1) > 12 && differ(&moved, &open, 2) > 12,
            "{tone}: the selection never moved from icon 1 to icon 2: {} {}",
            differ(&open, &moved, 1),
            differ(&moved, &open, 2)
        );
        // No spikes: just inside the selector's rim, the middle of each side looks like the
        // same side a quarter along (the icon is not drawn out to the rim there).
        let r = strip.icons[2].1;
        let pad = r.w * 0.14;
        let (x0, y0, x1, y1) = (
            r.x - pad + 3.,
            r.y - pad + 3.,
            r.right() + pad - 3.,
            r.bottom() + pad - 3.,
        );
        let (cx, cy) = ((x0 + x1) / 2., (y0 + y1) / 2.);
        let (qx, qy) = (x0 + (x1 - x0) / 4., y0 + (y1 - y0) / 4.);
        for (mid, quarter) in [
            ((cx, y0), (qx, y0)),
            ((cx, y1), (qx, y1)),
            ((x0, cy), (x0, qy)),
            ((x1, cy), (x1, qy)),
        ] {
            let a = moved.rgb(mid.0 as u32, mid.1 as u32);
            let b = moved.rgb(quarter.0 as u32, quarter.1 as u32);
            let diff: u32 = a.iter().zip(b).map(|(a, b)| a.abs_diff(b) as u32).sum();
            assert!(
                diff < 90,
                "{tone}: a spike at the selector's rim {mid:?}: {a:?} against {b:?}"
            );
        }

        // w shows only this workspace's windows and says so on a line of glass under the strip.
        tap(17);
        agentwm.still();
        let label = save("label");
        let y = strip.band.bottom() as u32 + 35;
        assert!(
            (520..760).any(|x| label
                .rgb(x, y)
                .iter()
                .zip(moved.rgb(x, y))
                .any(|(a, b)| a.abs_diff(b) > 30)),
            "{tone}: no line under the strip"
        );

        tap(ESC);
        agentwm.key(ALT, false);
        agentwm.wait_for_pixels(&[((1270, 360), rgb), ((320, 360), rgb), ((960, 360), rgb)]);
        save("closed");
    });
}

/// The switcher over many-coloured windows with its motions slowed down eight times: the
/// panel blurs the windows behind it, and frames of its opening, a slide, a slide round from
/// the last icon to the first, its label and its closing are saved under
/// target/karsilastirma/l6/alttab7/.
#[test]
#[cfg(feature = "glass")]
fn alt_tab_blurs_what_is_behind_it_and_its_motions_show_frame_by_frame() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/karsilastirma/l6/alttab7");
    std::fs::create_dir_all(&out).unwrap();
    let agentwm = Agentwm::start(
        "l6-alttab-busy",
        "[animations]\nslowdown = 8\n[input.keyboard]\nlayout = \"us\"\n",
    );
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let save = |name: &str| {
        let shot = agentwm.screenshot();
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            out.join(format!("busy-{name}.png")),
        )
        .unwrap();
        shot
    };
    let wait = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
    for (app, colour) in [
        ("red", "ff2020"),
        ("green", "20c040"),
        ("blue", "2040ff"),
        ("yellow", "ffd020"),
        ("pink", "ff40c0"),
    ] {
        agentwm.spawn_client(app, colour);
        agentwm.wait_for_window(app);
    }
    let before = agentwm.still();
    let strip = agentwm_layout::switcher::Switcher::new(
        (0..5)
            .map(|i| agentwm_layout::switcher::Candidate {
                id: agentwm_layout::WindowId(i),
                stamp: Some(10 - i),
                app_id: None,
                on_workspace: true,
                on_output: true,
                width: 1.,
                height: 1.,
            })
            .collect(),
    )
    .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.));
    let band = strip.band;

    agentwm.key(ALT, true);
    tap(TAB);
    wait(250);
    save("opening-1");
    wait(250);
    save("opening-2");
    agentwm.still();
    let open = save("open-5");
    // Where two windows meet behind the panel's top room, the panel shows a soft blur of
    // both rather than a sharp edge or a flat colour.
    // The dark material lets about 38% of the backdrop through, 1.8 times saturated, so the
    // blurred edge keeps under a quarter of its step.
    let y_in = (band.y + 10.) as u32;
    let step_at = |shot: &Image, x: u32, y: u32| {
        let (a, b) = (shot.rgb(x - 2, y), shot.rgb(x + 2, y));
        a.iter()
            .zip(b)
            .map(|(a, b)| a.abs_diff(b) as u32)
            .sum::<u32>()
    };
    let edge = ((band.x as u32 + 40)..(band.right() as u32 - 40))
        .find(|x| step_at(&before, *x, y_in) > 120)
        .expect("no edge between windows behind the panel");
    let sharp = step_at(&before, edge, y_in);
    let soft = step_at(&open, edge, y_in);
    assert!(
        soft * 4 < sharp,
        "the edge is not blurred: {soft} against {sharp}"
    );
    let far = |x: u32| open.rgb(x, y_in);
    let (l, r) = (far(edge - 40), far(edge + 40));
    assert!(
        l.iter().zip(r).any(|(a, b)| a.abs_diff(b) > 6),
        "the windows do not show through: {l:?} {r:?}"
    );

    tap(TAB);
    for i in 1..=3 {
        wait(180);
        save(&format!("slide-{i}"));
    }
    agentwm.still();
    tap(TAB);
    agentwm.still();
    tap(TAB);
    agentwm.still();
    save("last");
    tap(TAB);
    for i in 1..=4 {
        wait(220);
        save(&format!("wrap-{i}"));
    }
    agentwm.still();
    tap(17);
    agentwm.still();
    save("label");
    tap(ESC);
    agentwm.key(ALT, false);
    wait(250);
    save("closing-1");
    wait(400);
    save("closing-2");
    agentwm.still();
    save("closed");
}

/// One frame of the switcher as the headless screen traced it (`AGENTWM_HEADLESS_TRACE`).
#[derive(Debug, Clone, Copy)]
struct TracedFrame {
    #[allow(dead_code, reason = "read from the trace, kept for printing")]
    refresh: u64,
    at: f64,
    took: f64,
    dt: f64,
    scale: f64,
    alpha: f64,
    paints: u64,
    /// The compositor's animation clock (ms) the switcher moved by, read some way into the frame.
    clock: f64,
}

/// Opens Alt-Tab over windows of `colours` (one fills the screen when there is one) on a
/// headless screen refreshing at 144 Hz, closes it, and gives the frames it drew and the trace
/// directory. `env` adds to the compositor's environment.
fn alt_tab_at_144_hz(
    name: &str,
    colours: &[&str],
    env: &[(&str, &str)],
) -> (Vec<TracedFrame>, std::path::PathBuf) {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let dir = std::env::temp_dir().join(format!("agentwm-trace-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut all = vec![
        ("AGENTWM_HEADLESS_HZ", "144"),
        ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
    ];
    all.extend_from_slice(env);
    let agentwm = Agentwm::start_with_env(name, "[input.keyboard]\nlayout = \"us\"\n", &all);
    for (i, colour) in colours.iter().enumerate() {
        let app = format!("app{i}");
        agentwm.spawn_client(&app, colour);
        agentwm.wait_for_window(&app);
    }
    std::thread::sleep(Duration::from_millis(2500));
    // On a busy machine few frames were drawn in that time.
    island_rested(&dir);
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let read = || -> Vec<TracedFrame> {
        let text = std::fs::read_to_string(dir.join("frames.txt")).unwrap_or_default();
        text.lines()
            .map(|l| {
                let v: Vec<f64> = l.split(' ').map(|w| w.parse().unwrap()).collect();
                TracedFrame {
                    refresh: v[0] as u64,
                    at: v[1],
                    took: v[2],
                    dt: v[3],
                    scale: v[4],
                    alpha: v[5],
                    paints: v[6] as u64,
                    clock: v[7],
                }
            })
            .collect()
    };
    // Waits (on the frames, as a stepped clock moves only as fast as frames are drawn) until
    // the switcher has opened all the way and rested a little, then closes it and waits until
    // it has gone.
    let once = |time: usize| {
        agentwm.key(ALT, true);
        tap(TAB);
        let opened = wait_for(Duration::from_secs(120), || {
            let runs = runs(&read());
            let run = runs.get(time - 1)?;
            let at = run
                .iter()
                .position(|f| f.alpha > 0.999 && f.scale > 0.999)?;
            (runs.len() == time && run.len() > at + 30).then_some(())
        });
        assert!(opened.is_some(), "the switcher never opened all the way");
        tap(ESC);
        agentwm.key(ALT, false);
        let gone = wait_for(Duration::from_secs(120), || {
            let frames = read();
            (frames.last()?.scale == 0.0).then_some(())
        });
        assert!(gone.is_some(), "the switcher never went");
    };
    once(1);
    std::thread::sleep(Duration::from_millis(500));
    // Again, as the switcher is used all day: everything it needs is made by now.
    once(2);
    (read(), dir)
}

/// The traced frames in runs, one per time the switcher showed: each ends with the frame
/// drawn just after it went.
fn runs(frames: &[TracedFrame]) -> Vec<Vec<TracedFrame>> {
    let mut out: Vec<Vec<TracedFrame>> = vec![Vec::new()];
    for f in frames {
        out.last_mut().unwrap().push(*f);
        if f.scale == 0.0 {
            out.push(Vec::new());
        }
    }
    out.retain(|r| !r.is_empty());
    out
}

/// How far (ms) a frame whose clock reads `gap` ms after the last one's moves the switcher: the
/// whole refreshes that passed, but never more than the compositor's longest step (`MAX_DT` in
/// switcher.rs).
fn expected_step(gap: f64, refresh: f64) -> f64 {
    const LONGEST: f64 = 1000.0 / 30.0;
    (refresh * (gap / refresh).round().max(1.0)).min(LONGEST)
}

#[test]
fn a_frame_is_expected_to_move_by_the_refreshes_that_passed_up_to_the_longest_step() {
    let refresh = 1000.0 / 144.0;
    let holds = |gap: f64, dt: f64| (dt - expected_step(gap, refresh)).abs() < 0.05;
    // A frame that took 31 ms: five refreshes passed, more than one step may cover.
    assert!(holds(34.60, 33.33));
    assert!(!holds(34.60, 6.94));
    assert!(!holds(34.60, 34.72));
    // Below the limit, exactly the refreshes that passed.
    for n in 1..=4 {
        let passed = refresh * f64::from(n);
        assert!(holds(passed + 1.0, passed));
        assert!(!holds(passed, passed + refresh));
        assert!(!holds(passed, passed - refresh));
    }
}

#[test]
fn alt_tab_draws_a_new_evenly_moved_frame_on_every_refresh_while_it_opens() {
    const REFRESH: f64 = 1000.0 / 144.0;
    for (tone, colours) in [
        ("dark", vec!["1e1e22", "2a2a30", "141418"]),
        ("light", vec!["e8e8ee", "f6f6fa", "d8d8e0"]),
        (
            "busy",
            vec!["ff2020", "20c040", "2040ff", "ffd020", "ff40c0"],
        ),
    ] {
        let (frames, dir) = alt_tab_at_144_hz(&format!("pace-{tone}"), &colours, &[]);
        let _ = std::fs::remove_dir_all(&dir);
        let runs = runs(&frames);
        assert_eq!(runs.len(), 2, "{tone}: opened twice");
        for (i, run) in runs.iter().enumerate() {
            let opened = run
                .iter()
                .position(|f| f.alpha > 0.999 && f.scale > 0.999)
                .expect("never opened all the way");
            let closing = run.iter().rposition(|f| f.alpha > 0.999).unwrap() + 1;
            let took: Vec<f64> = run.iter().map(|f| f.took).collect();
            let gaps: Vec<f64> = run.windows(2).map(|w| w[1].at - w[0].at).collect();
            let worst = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
            eprintln!(
                "{tone} #{}: {} frames opening, {} closing; frame took mean {:.2} ms, max {:.2} ms (first {:.2}); gap max {:.2} ms; moved by {:?} ms",
                i + 1,
                opened + 1,
                run.len() - closing,
                took.iter().sum::<f64>() / took.len() as f64,
                worst(&took[1..]),
                took[0],
                worst(&gaps),
                run[..=opened]
                    .iter()
                    .map(|f| (f.dt * 100.0).round() / 100.0)
                    .collect::<Vec<_>>(),
            );
            let opening = &run[..=opened];
            assert!(opening.len() > 20, "{tone}: {} frames", opening.len());
            // The first time, the panel's pictures go to the GPU on its first frame; every
            // time after that, nothing waits.
            let from = if i == 0 { 1 } else { 0 };
            // Wall-clock pacing: a test machine busy with other compositors delays a few
            // frames, so allow some; before the fix every second refresh was missed.
            let late = opening[from..]
                .windows(2)
                .filter(|w| w[1].at - w[0].at > REFRESH * 1.5)
                .count();
            assert!(
                late * 7 <= opening.len(),
                "{tone} #{}: {late} refreshes without a frame while opening",
                i + 1
            );
            // The refreshes that passed are counted on the clock the switcher read: it reads it
            // some way into the frame, so near half a refresh `at` can round the other way.
            // That clock is the real one: one offset puts every reading inside its own frame.
            let after = opening.iter().map(|f| f.clock - f.at - f.took);
            let before = opening.iter().map(|f| f.clock - f.at);
            let (after, before) = (
                after.fold(f64::MIN, f64::max),
                before.fold(f64::MAX, f64::min),
            );
            assert!(
                after <= before + 0.01,
                "{tone} #{}: the switcher's clock was not read during its frames",
                i + 1
            );
            for w in opening[from..].windows(2) {
                assert!(
                    (w[1].dt - expected_step(w[1].clock - w[0].clock, REFRESH)).abs() < 0.05,
                    "{tone} #{}: moved by {:.2} ms, not the refreshes that passed",
                    i + 1,
                    w[1].dt
                );
                assert!(
                    w[1].alpha >= w[0].alpha && w[1].scale >= w[0].scale,
                    "{tone}: went back"
                );
            }
            assert!(
                (opening[0].dt - REFRESH).abs() < 0.05 && opening[0].alpha > 0.0,
                "{tone}: the first frame already shows it coming in: {:?}",
                opening[0]
            );
            assert_eq!(
                opening.last().unwrap().paints,
                opening[0].paints,
                "{tone}: the panel was painted again on the CPU while opening"
            );
            // And closing goes over frames as evenly, to nothing.
            // (Its frames one by one are checked on a stepped clock in
            // alt_tab_fades_in_and_out_without_leaving_a_trail.)
            for w in run[closing..].windows(2) {
                assert!(w[1].alpha <= w[0].alpha, "{tone}: closing went back");
            }
        }
    }
}

/// Every frame of Alt-Tab opening and closing at 144 Hz on a stepped clock, over a dark, a light
/// and a colourful page. In each frame, outside the panel and its shadow the page is exactly as
/// it is without the switcher, and inside the panel it differs from the page by no more than
/// the panel's opacity lets it: nothing lingers as the panel fades. Saves the open switcher and
/// contact sheets of every second frame to target/karsilastirma/l6/alttab7/.
#[test]
fn alt_tab_fades_in_and_out_without_leaving_a_trail() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/karsilastirma/l6/alttab7");
    std::fs::create_dir_all(&out).unwrap();
    let tones = [
        ("dark", vec!["1e1e22", "2a2a30", "141418"]),
        ("light", vec!["e8e8ee", "f6f6fa", "d8d8e0"]),
        (
            "busy",
            vec!["ff2020", "20c040", "2040ff", "ffd020", "ff40c0"],
        ),
    ];
    side_by_side(3, &tones, |(tone, colours)| {
        let (frames, dir) = alt_tab_at_144_hz(
            &format!("trail-{tone}"),
            colours,
            &[
                ("AGENTWM_HEADLESS_STEPPED", "1"),
                ("AGENTWM_HEADLESS_DUMP", "1"),
                // Only what changed is drawn into the buffer as it was, as on a real screen:
                // what was not damaged and redrawn stays in the picture.
                ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ],
        );
        let strip = agentwm_layout::switcher::Switcher::new(
            (0..colours.len() as u64)
                .map(|i| agentwm_layout::switcher::Candidate {
                    id: agentwm_layout::WindowId(i),
                    stamp: Some(10 - i),
                    app_id: None,
                    on_workspace: true,
                    on_output: true,
                    width: 1.,
                    height: 1.,
                })
                .collect(),
        )
        .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.));
        let band = strip.band;
        let (cx, cy) = (band.x + band.w / 2., band.y + band.h / 2.);
        let load = |f: &TracedFrame| {
            image::open(dir.join(format!("{:06}.png", f.refresh)))
                .unwrap()
                .to_rgba8()
        };
        let runs = runs(&frames);
        // The page alone: the frame drawn just after the switcher went.
        let last = runs[0].last().unwrap();
        assert_eq!(
            last.alpha, 0.0,
            "{tone}: the last traced frame has no switcher"
        );
        let page = load(last);
        let mut sheets: Vec<(String, Vec<image::RgbaImage>)> = Vec::new();
        for (part, range) in [
            (
                "opening",
                0..runs[0].iter().position(|f| f.alpha > 0.999).unwrap() + 4,
            ),
            (
                "closing",
                runs[0].iter().rposition(|f| f.alpha > 0.999).unwrap()..runs[0].len(),
            ),
        ] {
            let mut tiles = Vec::new();
            for (k, f) in runs[0][range].iter().enumerate() {
                let shot = load(f);
                // The panel and its shadow room (72 px) as grown this frame.
                let s = f.scale;
                let grow = |x: f64, y: f64| (cx + (x - cx) * s, cy + (y - cy) * s);
                let (x0, y0) = grow(band.x - 72., band.y - 72.);
                let (x1, y1) = grow(band.right() + 72., band.y + band.h + 72.);
                let (bx0, by0) = grow(band.x, band.y);
                let (bx1, by1) = grow(band.right(), band.y + band.h);
                let mut inside = (0u64, 0u64, 0u32);
                for y in 0..720u32 {
                    for x in 0..1280u32 {
                        let (a, b) = (shot.get_pixel(x, y).0, page.get_pixel(x, y).0);
                        let d = (0..3).map(|i| a[i].abs_diff(b[i]) as u32).max().unwrap();
                        let (xf, yf) = (x as f64 + 0.5, y as f64 + 0.5);
                        // The label line under the panel is drawn too; leave its row out.
                        let label = yf > y1 && yf < y1 + 60.;
                        if (xf < x0 - 1. || xf > x1 + 1. || yf < y0 - 1. || yf > y1 + 1.) && !label
                        {
                            assert!(
                                d <= 1,
                                "{tone} {part} frame {k} (opacity {:.3}): ({x}, {y}) outside the panel is {:?}, the page is {:?}",
                                f.alpha,
                                a,
                                b
                            );
                        }
                        if xf > bx0 + 30. && xf < bx1 - 30. && yf > by0 + 4. && yf < by1 - 4. {
                            inside.0 += d as u64;
                            inside.1 += 1;
                            inside.2 = inside.2.max(d);
                        }
                    }
                }
                // Inside, the panel shows only as much as its opacity: each of its layers there
                // (frosted glass, selection, icon) is mixed with what is under it by that much, so
                // together they change the page by at most 1 - (1 - opacity)^3.
                let allowed = (1.0 - (1.0 - f.alpha).powi(3)) * 255.0 + 3.0;
                if (inside.2 as f64) > allowed {
                    shot.save(out.join(format!("failed-{tone}-{part}-{k}.png")))
                        .unwrap();
                    page.save(out.join(format!("failed-{tone}-page.png")))
                        .unwrap();
                }
                assert!(
                    (inside.2 as f64) <= allowed,
                    "{tone} {part} frame {k}: the panel at opacity {:.3} changes the page by up to {} (mean {:.1})",
                    f.alpha,
                    inside.2,
                    inside.0 as f64 / inside.1.max(1) as f64
                );
                if k % 2 == 0 {
                    tiles.push(shot);
                }
            }
            sheets.push((part.to_string(), tiles));
        }
        // The switcher open, full size.
        let open = runs[0]
            .iter()
            .find(|f| f.alpha > 0.999 && f.scale > 0.999)
            .unwrap();
        load(open)
            .save(out.join(format!("{tone}-open.png")))
            .unwrap();
        for (part, tiles) in sheets {
            let (tw, th, cols) = (320u32, 180u32, 6u32);
            let rows = (tiles.len() as u32).div_ceil(cols);
            let mut sheet =
                image::RgbaImage::from_pixel(cols * tw, rows * th, image::Rgba([0, 0, 0, 255]));
            for (i, tile) in tiles.iter().enumerate() {
                let small =
                    image::imageops::resize(tile, tw, th, image::imageops::FilterType::Triangle);
                image::imageops::overlay(
                    &mut sheet,
                    &small,
                    ((i as u32 % cols) * tw) as i64,
                    ((i as u32 / cols) * th) as i64,
                );
            }
            sheet
                .save(out.join(format!("{tone}-{part}-every-2nd-frame.png")))
                .unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    });
}

/// The Alt-Tab panel is frosted liquid glass with a gentle rim: over a page of thin
/// high-contrast lines the lines under its rim stay where they are (blurred, but not drawn out
/// into hooks or spikes along the edge), over light, dark and colourful pages, with 2 and 5
/// apps. Saves the shots and 4x crops of the rim to target/karsilastirma/l6/alttab7/.
#[test]
#[cfg(feature = "glass")]
fn alt_tab_is_frosted_glass_whose_rim_draws_no_hooks_over_sharp_lines() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/l6/alttab7");
    std::fs::create_dir_all(&out).unwrap();
    let strip_of = |n: u64| {
        agentwm_layout::switcher::Switcher::new(
            (0..n)
                .map(|i| agentwm_layout::switcher::Candidate {
                    id: agentwm_layout::WindowId(i),
                    stamp: Some(10 - i),
                    app_id: Some(format!("app{i}")),
                    on_workspace: true,
                    on_output: true,
                    width: 1.,
                    height: 1.,
                })
                .collect(),
        )
        .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.))
    };
    let lum = |c: [u8; 3]| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
    type Page = fn(u32, u32) -> [u8; 3];
    let pages: [(&str, Page); 3] = [
        ("light", |x, y| {
            if x % 40 < 2 || (359..361).contains(&y) {
                [10, 10, 14]
            } else {
                [228, 228, 234]
            }
        }),
        ("dark", |x, y| {
            if x % 40 < 2 || (359..361).contains(&y) {
                [245, 245, 250]
            } else {
                [28, 28, 32]
            }
        }),
        ("colour", |x, y| {
            const C: [[u8; 3]; 6] = [
                [230, 40, 40],
                [250, 200, 30],
                [40, 190, 80],
                [30, 170, 230],
                [60, 60, 220],
                [210, 50, 200],
            ];
            if x % 40 < 2 || (359..361).contains(&y) {
                [10, 10, 14]
            } else {
                C[((x + y) / 48) as usize % 6]
            }
        }),
    ];
    side_by_side(3, &pages, |&(name, page)| {
        let file = wallpaper(&format!("alttab7-{name}"), page);
        let agentwm = Agentwm::start(
            &format!("alttab7-{name}"),
            &format!(
                "[theme]\nappearance = \"{}\"\n\
                 [background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n\
                 [input.keyboard]\nlayout = \"us\"\n",
                if name == "light" { "light" } else { "dark" },
                file.display()
            ),
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        agentwm.wait_for(|s| s.rgb(20, 20) == page(20, 20), "the wallpaper");
        let tap = |code: u32| {
            agentwm.key(code, true);
            agentwm.key(code, false);
        };
        // The windows live on workspace 1 and workspace 2 is shown, so the page itself lies
        // behind the panel.
        let mut spawned = 0;
        for n in [2u64, 5] {
            agentwm.action("focus-workspace 1");
            while spawned < n {
                let app = format!("app{spawned}");
                agentwm.spawn_client(&app, "808080");
                agentwm.wait_for_window(&app);
                spawned += 1;
            }
            agentwm.action("focus-workspace 2");
            agentwm.wait_for(
                |s| {
                    (100..1200)
                        .step_by(37)
                        .all(|x| s.rgb(x, 100) == page(x, 100))
                },
                "the empty workspace",
            );
            agentwm.key(ALT, true);
            tap(TAB);
            // Long past the probe's easing of the panel's tone.
            agentwm.still();
            let shot = agentwm.screenshot();
            let png = out.join(format!("{name}-{n}.png"));
            std::fs::copy(agentwm.dir.join("shot.png"), &png).unwrap();
            tap(ESC);
            agentwm.key(ALT, false);
            agentwm.still();

            let band = strip_of(n).band;
            let (bx, by) = (band.x as u32, band.y as u32);
            let (br, bb) = (band.right() as u32, (band.y + band.h) as u32);
            // Frosted: inside, the lines are blurred away to a soft trace.
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for x in (bx + 30)..(bx + 30 + 80) {
                let l = lum(shot.rgb(x, by + 8));
                lo = lo.min(l);
                hi = hi.max(l);
            }
            let page_span = (lum(page(0, 0)) - lum(page(2, 1))).abs();
            assert!(
                name == "colour" || hi - lo < page_span * 0.5,
                "{name} {n}: the lines under the panel are not blurred ({lo:.0}..{hi:.0})"
            );
            // Where a line's trace is, row by row (or column by column) along the rim.
            let centre = |samples: &mut dyn Iterator<Item = (f64, f64)>| {
                let v: Vec<(f64, f64)> = samples.collect();
                let (top, bottom) = v.iter().fold((f64::MIN, f64::MAX), |(a, b), (_, l)| {
                    (a.max(*l), b.min(*l))
                });
                let far = if lum(page(0, 0)) > 128.0 { top } else { bottom };
                let w: Vec<(f64, f64)> = v.iter().map(|(p, l)| (*p, (far - l).abs())).collect();
                let sum: f64 = w.iter().map(|(_, w)| w).sum();
                let most = w.iter().map(|(_, w)| *w).fold(0.0, f64::max);
                (most >= 4.0).then(|| w.iter().map(|(p, w)| p * w).sum::<f64>() / sum)
            };
            let mut worst: (f64, String) = (0.0, String::new());
            let mut seen = 0;
            let mut check = |off: Option<f64>, want: f64, at: String| {
                if let Some(c) = off {
                    seen += 1;
                    let d = (c - want).abs();
                    if d > worst.0 {
                        worst = (d, at);
                    }
                }
            };
            if name != "colour" {
                // Vertical lines under the top and bottom rims, away from the corners.
                for line in (0..1280u32).step_by(40) {
                    if line < bx + 30 || line + 30 > br {
                        continue;
                    }
                    for y in (by + 1..by + 12).chain(bb - 12..bb - 1) {
                        let c = centre(
                            &mut (line - 18..line + 20)
                                .map(|x| (x as f64 + 0.5, lum(shot.rgb(x, y)))),
                        );
                        check(c, line as f64 + 1.0, format!("x {line} y {y}"));
                    }
                }
                // The horizontal line under the left and right rims.
                for x in (bx + 1..bx + 12).chain(br - 12..br - 1) {
                    let c =
                        centre(&mut (342..380u32).map(|y| (y as f64 + 0.5, lum(shot.rgb(x, y)))));
                    check(c, 360.0, format!("x {x} y 360"));
                }
                eprintln!(
                    "{name} {n}: {seen} rim samples, the lines moved by at most {:.1} px ({})",
                    worst.0, worst.1
                );
                // Light glass covers 70% of a line, so an icon edge nearby pulls the faint
                // line's centre a little more than on dark glass.
                assert!(seen > 20, "{name} {n}: the lines are not seen at the rim");
                assert!(
                    worst.0 <= 4.5,
                    "{name} {n}: the rim draws a line out by {:.1} px at {}",
                    worst.0,
                    worst.1
                );
            }

            // 4x crops of the rim: two corners, the top edge over a line, and the right edge
            // where the horizontal line goes under it.
            let full = image::open(&png).unwrap().to_rgba8();
            for (part, x, y, w, h) in [
                ("corner-tl", bx - 16, by - 16, 72, 56),
                ("top", bx + (br - bx) / 2 - 40, by - 14, 80, 40),
                ("right", br - 40, 340, 60, 40),
                ("corner-br", br - 56, bb - 40, 72, 56),
            ] {
                let crop = image::imageops::crop_imm(&full, x, y, w, h).to_image();
                image::imageops::resize(&crop, w * 4, h * 4, image::imageops::FilterType::Nearest)
                    .save(out.join(format!("rim-{name}-{n}-{part}.png")))
                    .unwrap();
            }
        }
    });
}

/// The Alt-Tab panel's material comes from `[theme] appearance`, not from the page under it, as
/// macOS's: dark glass in the dark appearance and light glass in the light one, over white,
/// light grey, dark grey, black and colourful pages. What is behind only nudges it: dark glass
/// is lighter over white than over black but stays dark, light glass is darker over black than
/// over white but stays light and never reaches white. The switcher was used just before over
/// windows of the other tone, then it opens over the page on an empty workspace on a 144 Hz
/// screen that draws only what changed, the pointer moving so frames keep coming; from 500 ms
/// (its fade-in over) to 2 s the panel stays within 3 of its colour at 2 s. Saves each shot
/// and a grid (rows: dark, light; columns: the pages) to target/karsilastirma/l6/alttab10/.
#[test]
#[cfg(feature = "glass")]
fn alt_tab_panel_material_follows_the_appearance_and_the_page_only_nudges_it() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    const ESC: u32 = 1;
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/l6/alttab10");
    std::fs::create_dir_all(&out).unwrap();
    let n = 3u64;
    let band = agentwm_layout::switcher::Switcher::new(
        (0..n)
            .map(|i| agentwm_layout::switcher::Candidate {
                id: agentwm_layout::WindowId(i),
                stamp: Some(10 - i),
                app_id: Some(format!("app{i}")),
                on_workspace: true,
                on_output: true,
                width: 1.,
                height: 1.,
            })
            .collect(),
    )
    .strip(agentwm_layout::Rect::new(0., 0., 1280., 720.))
    .band;
    let lum = |c: [u8; 3]| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
    type Page = fn(u32, u32) -> [u8; 3];
    let pages: [(&str, Page); 5] = [
        ("white", |_, _| [255, 255, 255]),
        ("lightgrey", |_, _| [200, 200, 204]),
        ("darkgrey", |_, _| [64, 64, 68]),
        ("black", |_, _| [0, 0, 0]),
        ("colour", |x, y| {
            const C: [[u8; 3]; 6] = [
                [230, 40, 40],
                [250, 200, 30],
                [40, 190, 80],
                [30, 170, 230],
                [60, 60, 220],
                [210, 50, 200],
            ];
            C[((x + y) / 48) as usize % 6]
        }),
    ];
    let (bx, by, br) = (band.x as u32, band.y as u32, band.right() as u32);
    let (cx, cy) = (band.x as u32 - 40, band.y as u32 - 40);
    let (cw, ch) = (band.w as u32 + 80, band.h as u32 + 80);
    let mut grid = image::RgbaImage::new((cw + 8) * pages.len() as u32, (ch + 8) * 2);
    let mut failures = Vec::new();
    let mut rest = std::collections::HashMap::new();
    let scenes: Vec<_> = ["dark", "light"]
        .into_iter()
        .flat_map(|appearance| pages.map(|(name, page)| (appearance, name, page)))
        .collect();
    let shots = side_by_side(5, &scenes, |(appearance, name, page)| {
        let tag = format!("alttab10-{appearance}-{name}");
        let file = wallpaper(&tag, page);
        let agentwm = Agentwm::start_with_env(
            &tag,
            &format!(
                "[theme]\nappearance = \"{appearance}\"\n[background]\nimage = \"{}\"\n\
                     fit = \"stretch\"\n[input.keyboard]\nlayout = \"us\"\n",
                file.display()
            ),
            &[
                ("AGENTWM_HEADLESS_HZ", "144"),
                ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ],
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        agentwm.wait_for(|s| s.rgb(20, 20) == page(20, 20), "the wallpaper");
        let tap = |code: u32| {
            agentwm.key(code, true);
            agentwm.key(code, false);
        };
        agentwm.action("focus-workspace 1");
        let other = if lum(page(20, 20)) > 128.0 {
            "202024"
        } else {
            "f4f4f6"
        };
        for i in 0..n {
            let app = format!("app{i}");
            agentwm.spawn_client(&app, other);
            agentwm.wait_for_window(&app);
        }
        agentwm.still();
        agentwm.key(ALT, true);
        tap(TAB);
        agentwm.still();
        tap(ESC);
        agentwm.key(ALT, false);
        agentwm.still();
        agentwm.action("focus-workspace 2");
        agentwm.wait_for(
            |s| {
                (100..1200)
                    .step_by(37)
                    .all(|x| s.rgb(x, 100) == page(x, 100))
            },
            "the empty workspace",
        );
        agentwm.still();
        agentwm.key(ALT, true);
        tap(TAB);
        let opened = std::time::Instant::now();
        let mut refreshes = 0;
        let mut means = Vec::new();
        let mut tile = image::RgbaImage::new(0, 0);
        let mut max = 0.0f64;
        for ms in [300u64, 500, 1000, 2000] {
            let mut k = 0u32;
            // A machine too busy to draw even half the refreshes gets longer.
            while opened.elapsed() < Duration::from_millis(ms)
                || (refreshes as u64) < ms * 72 / 1000
            {
                k += 1;
                agentwm.send(Request::PointerMotion {
                    x: 5.0 + (k % 40) as f64,
                    y: 700.0,
                });
                refreshes += agentwm.refreshes(1);
            }
            let shot = agentwm.screenshot();
            let mut glass = Vec::new();
            for y in (by + 4)..(by + 14) {
                for x in (bx + 30)..(br - 30) {
                    glass.push(lum(shot.rgb(x, y)));
                }
            }
            let mean = glass.iter().sum::<f64>() / glass.len() as f64;
            max = glass.iter().cloned().fold(max, f64::max);
            means.push((ms, mean));
            if ms == 2000 {
                let path = out.join(format!("{appearance}-{name}.png"));
                std::fs::copy(agentwm.dir.join("shot.png"), &path).unwrap();
                let full = image::open(&path).unwrap().to_rgba8();
                tile = image::imageops::crop_imm(&full, cx, cy, cw, ch).to_image();
            }
        }
        tap(ESC);
        agentwm.key(ALT, false);
        drop(agentwm);
        let _ = std::fs::remove_file(&file);
        (means, max, tile)
    });
    for (i, ((appearance, name, _), (means, max, tile))) in scenes.iter().zip(shots).enumerate() {
        let (row, col) = (i / pages.len(), i % pages.len());
        image::imageops::replace(
            &mut grid,
            &tile,
            (col as u32 * (cw + 8)) as i64,
            (row as u32 * (ch + 8)) as i64,
        );
        let last = means.last().unwrap().1;
        eprintln!("{appearance} over {name}: panel lum {means:?}, max {max:.1}");
        for (ms, mean) in means.iter().filter(|m| m.0 >= 500) {
            if (mean - last).abs() > 3.0 {
                failures.push(format!(
                    "{appearance}/{name}: the panel is {mean:.1} at {ms} ms but {last:.1} at 2 s"
                ));
            }
        }
        if *appearance == "dark" && !(20.0..128.0).contains(&last) {
            failures.push(format!(
                "{appearance}/{name}: not dark grey glass ({last:.1})"
            ));
        }
        if *appearance == "light" && (last < 150.0 || max >= 249.0) {
            failures.push(format!(
                "{appearance}/{name}: not light glass short of white ({last:.1}, max {max:.1})"
            ));
        }
        rest.insert((*appearance, *name), last);
    }
    grid.save(out.join("grid.png")).unwrap();
    let at = |a: &str, p: &str| rest[&(a, p)];
    if at("dark", "white") <= at("dark", "black") + 10.0 {
        failures.push("dark glass is not lighter over white than over black".into());
    }
    if at("light", "black") >= at("light", "white") - 10.0 {
        failures.push("light glass is not darker over black than over white".into());
    }
    for (p, _) in pages {
        if at("dark", p) + 40.0 > at("light", p) {
            failures.push(format!("over {p} dark and light glass come too close"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn alt_tab_works_with_a_turkish_keyboard_that_switches_layouts_on_alt_shift() {
    const ALT: u32 = 56;
    const SHIFT: u32 = 42;
    const TAB: u32 = 15;
    const GRAVE: u32 = 41;
    let agentwm = Agentwm::start(
        "switcher-tr",
        "[animations]\nenabled = false\n[input.keyboard]\nlayout = \"tr,us\"\n\
         options = \"grp:alt_shift_toggle\"\n",
    );
    let tap = |code: u32| {
        agentwm.key(code, true);
        agentwm.key(code, false);
    };
    let focused = |agentwm: &Agentwm| {
        agentwm
            .windows()
            .into_iter()
            .find(|w| w.focused)
            .and_then(|w| w.app_id)
            .unwrap_or_default()
    };
    let wait_focus = |agentwm: &Agentwm, app: &str| {
        wait_for(PATIENCE, || (focused(agentwm) == app).then_some(()))
            .unwrap_or_else(|| panic!("{app} never got the focus; {} has it", focused(agentwm)));
    };
    for (app, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        agentwm.spawn_client(app, color);
        agentwm.wait_for_window(app);
        wait_focus(&agentwm, app);
    }
    // While the switcher shows, its icons lie in the middle.
    let dimmed = |agentwm: &Agentwm| icons_in_row(&agentwm.screenshot()) > 0;

    // Tab twice to the oldest, then Shift+Tab back one: Alt+Shift switching the layout must
    // not end the switcher, which stays until Alt is let go.
    agentwm.key(ALT, true);
    tap(TAB);
    tap(TAB);
    agentwm.key(SHIFT, true);
    tap(TAB);
    agentwm.key(SHIFT, false);
    agentwm.wait_for(|s| icons_in_row(s) > 0, "the switcher open");
    agentwm.refreshes(18);
    assert!(dimmed(&agentwm), "the switcher closed while Alt was held");
    assert_eq!(focused(&agentwm), "blue");
    agentwm.key(ALT, false);
    wait_focus(&agentwm, "green");

    // The key above Tab (" on a Turkish keyboard) shows only the selected app's windows.
    agentwm.spawn_client("green", "00aa00");
    wait_for(PATIENCE, || (agentwm.windows().len() == 4).then_some(()))
        .expect("the second green window never came");
    agentwm.still();
    agentwm.key(ALT, true);
    tap(GRAVE);
    agentwm.wait_for(|s| icons_in_row(s) > 0, "the switcher open");
    agentwm.still();
    assert_eq!(
        icons_in_row(&agentwm.screenshot()),
        2,
        "both green windows and no other app"
    );
    agentwm.key(ALT, false);
    wait_for(PATIENCE, || (!dimmed(&agentwm)).then_some(())).expect("the switcher never closed");
}
