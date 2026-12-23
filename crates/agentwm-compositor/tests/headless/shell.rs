//! The shell's surfaces.

use std::time::Duration;

use agentwm_ipc::Request;

use crate::glass_support::{SHELL, bench_glide, keep_shot};
use crate::measure::wallpaper;
use crate::support::{Agentwm, Image, NO_ISLAND, PATIENCE, wait_for};

#[test]
fn the_shell_shows_the_time_on_a_glass_island_at_the_top() {
    const WALL: [u8; 3] = [40, 42, 50];
    let wall = wallpaper("shell-clock", |_, _| WALL);
    let agentwm = Agentwm::start_with_env(
        "shell-clock",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
        NO_ISLAND,
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == WALL, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 400.0 });
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!("spawn {SHELL} --clock --log {}", log.display()));
    // Over a dark wallpaper the glass comes out dark, agentwm says so, and the shell draws the
    // time in white on it.
    wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .ok()?
            .lines()
            .any(|l| l.contains("dark=true plain=false"))
            .then_some(())
    })
    .unwrap_or_else(|| {
        panic!(
            "the shell never drew on dark glass: {:?}",
            std::fs::read_to_string(&log)
        )
    });
    let white = |s: &Image| {
        (600..680)
            .flat_map(|x| (12..40).map(move |y| (x, y)))
            .filter(|&(x, y)| s.rgb(x, y).iter().all(|c| *c > 200))
            .count()
    };
    agentwm.wait_for(|s| white(s) > 20, "the time in white on the island");
    keep_shot(&agentwm, "shell-clock");
    let shot = agentwm.screenshot();
    assert_ne!(shot.rgb(612, 26), WALL, "glass under the time");
    assert_eq!(shot.rgb(500, 26), WALL, "nothing far beside the island");
}

/// A program turns the page behind Sweep's wave: agentwm takes the old page, then the new one,
/// draws the wave over the whole screen while it crosses, and nothing of it once it has gone.
#[test]
fn a_sweep_turns_the_page_behind_a_wave_over_the_whole_screen() {
    let clock = std::env::temp_dir().join(format!("agentwm-sweep-clock-{}", std::process::id()));
    std::fs::write(&clock, "0").unwrap();
    let agentwm = Agentwm::start_with_env(
        "sweep",
        "[animations]\nenabled = false\n",
        &[
            ("AGENTWM_SWEEP_PLAY", "0,2"),
            ("AGENTWM_SWEEP_CLOCK", clock.to_str().unwrap()),
        ],
    );
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!(
        "spawn {SHELL} --gallery sweep 352,100 --log {}",
        log.display()
    ));
    let corner = |s: &Image| s.rgb(20, 10);
    agentwm.wait_for(|s| s.rgb(764, 272) != corner(s), "the demo");
    let page = corner(&agentwm.still());
    let set_clock = |t: &str| {
        let next = clock.with_extension("next");
        std::fs::write(&next, t).unwrap();
        std::fs::rename(&next, &clock).unwrap();
    };
    set_clock("0.3");
    // The turn has begun, and the old page is taken, before the clock goes past its work.
    wait_for(PATIENCE, || {
        let drawn = std::fs::read_to_string(&log).ok()?;
        (drawn
            .lines()
            .filter(|l| l.starts_with("drawn sweep"))
            .count()
            >= 3)
            .then_some(())
    })
    .expect("the turn never began");
    set_clock("1.05");
    // The wave's front is mid-screen, coloured; the top corner, which it has passed, carries it.
    agentwm.wait_for(
        |s| {
            let c = corner(s);
            c.iter()
                .zip(page)
                .map(|(a, b)| (*a as i32 - b as i32).abs())
                .sum::<i32>()
                > 40
        },
        "the wave over the screen",
    );
    keep_shot(&agentwm, "sweep-mid");
    set_clock("20");
    agentwm.wait_for(|s| corner(s) == page, "the screen without the wave");
    keep_shot(&agentwm, "sweep-done");
    let _ = std::fs::remove_file(&clock);
}

/// The counter demo: picking another range rolls the figure's digits on their drums (blurred,
/// half-seen neighbours while they turn) and lands them on the new number, which then stays.
#[test]
fn a_counter_rolls_its_digits_to_the_new_range() {
    const LIGHT: [u8; 3] = [235, 235, 238];
    let wall = wallpaper("counter", |_, _| LIGHT);
    let agentwm = Agentwm::start(
        "counter",
        &format!(
            "[theme]\nappearance = \"light\"\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == LIGHT, "the wallpaper");
    agentwm.action(&format!("spawn {SHELL} --gallery counter 100,100"));
    // The figure's row: 72 px tall from the top of the demo, centred in its 284 px.
    let figure = |s: &Image, f: fn([u8; 3]) -> bool| {
        (110..380u32)
            .flat_map(|x| (100..172u32).map(move |y| (x, y)))
            .filter(|&(x, y)| f(s.rgb(x, y)))
            .count()
    };
    let ink = |c: [u8; 3]| c[0] < 60;
    let haze = |c: [u8; 3]| (120..215).contains(&c[0]);
    agentwm.wait_for(|s| figure(s, ink) > 400, "52.1 km");
    let before = agentwm.still();
    let rest_haze = figure(&before, haze);
    // "Year", the last tab.
    agentwm.send(Request::PointerMotion { x: 350.0, y: 256.0 });
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    }
    agentwm.wait_for(
        |s| figure(s, haze) > rest_haze + 300,
        "blurred digits turning",
    );
    keep_shot(&agentwm, "counter-rolling");
    let settled = wait_for(PATIENCE, || {
        let a = agentwm.screenshot();
        std::thread::sleep(Duration::from_millis(250));
        let b = agentwm.screenshot();
        let same = (110..380u32)
            .flat_map(|x| (100..172u32).map(move |y| (x, y)))
            .all(|(x, y)| a.rgb(x, y) == b.rgb(x, y));
        (same && figure(&b, haze) < rest_haze + 300).then_some(b)
    })
    .expect("the figure never came to rest");
    keep_shot(&agentwm, "counter-landed");
    assert!(figure(&settled, ink) > 400);
    let changed = (110..380u32)
        .flat_map(|x| (100..172u32).map(move |y| (x, y)))
        .filter(|&(x, y)| settled.rgb(x, y) != before.rgb(x, y))
        .count();
    assert!(changed > 500, "the figure did not change: {changed}");
}

/// Once nothing moves, the shell stops drawing: no frame is drawn or committed at rest, and a
/// pointer passing over it wakes it again.
#[test]
fn the_shell_draws_nothing_at_rest() {
    let agentwm = Agentwm::start("shell-rest", "[animations]\nenabled = false\n");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!(
        "spawn {SHELL} --gallery buttons 100,100 --log {}",
        log.display()
    ));
    let drawn = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with("drawn"))
            .count()
    };
    let rested = wait_for(PATIENCE, || {
        let a = drawn();
        std::thread::sleep(Duration::from_millis(1000));
        (a > 0 && drawn() == a).then_some(a)
    })
    .expect("the shell never came to rest");
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(
        drawn(),
        rested,
        "frames drawn at rest: {}",
        std::fs::read_to_string(&log).unwrap_or_default()
    );
    bench_glide(&agentwm, (5.0, 700.0), (140.0, 125.0), 10, 10);
    wait_for(PATIENCE, || (drawn() > rested).then_some(()))
        .expect("the pointer did not wake the shell");
}
