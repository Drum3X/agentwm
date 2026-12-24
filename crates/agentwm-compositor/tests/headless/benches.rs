//! Ignored by default: demos, screenshot grids and cost measurements to run by hand.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentwm_ipc::{Reply, Request};

use crate::glass_support::{
    IslandPage, SHELL, THEME_BACKGROUNDS, bench_glide, centre_of, coordinate_wallpaper,
    glass_cost_agentwm, glass_counts, island_cast, island_error, island_note, mean_luma,
    piece_agentwm, piece_ask, piece_crop, shots_click, theme_alttab_tile, theme_crop, theme_grid,
    theme_page_tiles, theme_write_png, user_tap,
};
use crate::measure::wallpaper;
use crate::support::{Agentwm, CLIENT, PATIENCE, side_by_side, wait_for};

/// Not a check: draws glass islands over a wallpaper and saves the frames of a popup leaving
/// its island and coming back, for showing the glass. Run with `--ignored` and
/// AGENTWM_DEMO_WALLPAPER and AGENTWM_DEMO_DIR set.
#[test]
#[ignore]
fn glass_demo() {
    let wall = std::env::var("AGENTWM_DEMO_WALLPAPER").expect("AGENTWM_DEMO_WALLPAPER");
    let out =
        std::path::PathBuf::from(std::env::var("AGENTWM_DEMO_DIR").expect("AGENTWM_DEMO_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let agentwm = Agentwm::start_full(
        "glass-demo",
        &format!(
            "[background]\nimage = \"{wall}\"\nfit = \"fill\"\n\
             [animations]\nslowdown = 12.0\n"
        ),
        &[],
        "1280x720",
    );
    agentwm.wait_for(|s| s.rgb(5, 5) != s.rgb(1270, 700), "the wallpaper");
    let set = |popup: [f64; 5]| {
        let groups = serde_json::from_value(serde_json::json!([
            { "shapes": [[12, 10, 240, 36, 18]] },
            { "shapes": [[540, 10, 200, 36, 18], popup], "blend": 60 },
            { "shapes": [[1000, 10, 268, 36, 18]] },
        ]))
        .unwrap();
        agentwm.send(Request::DebugGlass {
            slow: None,
            output: None,
            groups,
        });
    };
    let shoot = |path: std::path::PathBuf| {
        agentwm.send(Request::Screenshot { path, output: None });
    };
    let inside = [580.0, 12.0, 120.0, 32.0, 16.0];
    let open = [490.0, 80.0, 300.0, 150.0, 30.0];
    set(inside);
    std::thread::sleep(Duration::from_millis(500));
    shoot(out.join("closed.png"));
    let mut n = 0;
    for target in [open, inside] {
        set(target);
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(7000) {
            shoot(out.join(format!("frame{n:04}.png")));
            n += 1;
        }
    }
    set(open);
    std::thread::sleep(Duration::from_millis(9000));
    shoot(out.join("open.png"));
}

/// Not a check: draws glass from AGENTWM_SHOT_GLASS (debug-glass JSON) over the picture
/// AGENTWM_SHOT_WALL on a screen of AGENTWM_SHOT_SIZE and saves it to AGENTWM_SHOT_OUT, for
/// setting the glass side by side with a reference picture.
#[test]
#[ignore]
fn glass_shot() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
    let size = std::env::var("AGENTWM_SHOT_SIZE").unwrap_or_else(|_| "960x540".into());
    let agentwm = Agentwm::start_full(
        "glass-shot",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n{}",
            var("AGENTWM_SHOT_WALL"),
            // AGENTWM_SHOT_SCALE gives the screen that scale.
            std::env::var("AGENTWM_SHOT_SCALE").map_or(String::new(), |s| format!(
                "[outputs.\"HEADLESS-1\"]\nscale = {s}\n"
            ))
        ),
        &[],
        &size,
    );
    // The wallpaper loads on a thread of its own.
    std::thread::sleep(Duration::from_millis(4000));
    agentwm.send(Request::PointerMotion { x: 0.0, y: 0.0 });
    // AGENTWM_SHOT_SHELL runs the shell instead of glass islands, with these arguments
    // (none for "1").
    if let Ok(args) = std::env::var("AGENTWM_SHOT_SHELL") {
        let args = if args == "1" { String::new() } else { args };
        agentwm.action(&format!("spawn {SHELL} {args}"));
    } else {
        // AGENTWM_SHOT_CONTROLS="light" or "dark" shows the controls instead of glass islands.
        match std::env::var("AGENTWM_SHOT_CONTROLS") {
            Ok(theme) => agentwm.send(Request::DebugControls {
                output: None,
                dark: theme == "dark",
                off: false,
            }),
            Err(_) => agentwm.send(Request::DebugGlass {
                output: None,
                groups: serde_json::from_str(&var("AGENTWM_SHOT_GLASS")).unwrap(),
                slow: None,
            }),
        };
    }
    // The glass comes in and takes the colour under it over a few frames.
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(400));
        agentwm.screenshot();
    }
    // AGENTWM_SHOT_POINTER="x,y" moves the pointer there, "x,y,down" holds its button too, and
    // AGENTWM_SHOT_AFTER (ms) waits that long after.
    if let Ok(p) = std::env::var("AGENTWM_SHOT_POINTER") {
        let p: Vec<&str> = p.split(',').collect();
        agentwm.send(Request::PointerMotion {
            x: p[0].parse().unwrap(),
            y: p[1].parse().unwrap(),
        });
        if p.get(2) == Some(&"down") {
            agentwm.send(Request::PointerButton {
                button: 272,
                pressed: true,
            });
        }
        let wait = std::env::var("AGENTWM_SHOT_AFTER").map_or(1500, |v| v.parse().unwrap());
        std::thread::sleep(Duration::from_millis(wait));
        // AGENTWM_SHOT_UP (ms): lets go of the button, and waits that long.
        if let Ok(up) = std::env::var("AGENTWM_SHOT_UP") {
            agentwm.send(Request::PointerButton {
                button: 272,
                pressed: false,
            });
            std::thread::sleep(Duration::from_millis(up.parse().unwrap()));
        }
    }
    agentwm.send(Request::Screenshot {
        path: var("AGENTWM_SHOT_OUT").into(),
        output: None,
    });
}

/// Not a check: the switcher over four windows of real apps, with their icons, saved to
/// AGENTWM_SHOT_OUT; AGENTWM_SHOT_WALL picks the wallpaper.
#[test]
#[ignore]
fn glass_panels_shot() {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    let wall = std::env::var("AGENTWM_SHOT_WALL")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| coordinate_wallpaper("glass-panels"));
    let agentwm = Agentwm::start(
        "glass-panels",
        &format!(
            "[background]\nimage = \"{}\"\n[animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n[layout]\ngap = 12\nouter_gap = 24\n",
            wall.display()
        ),
    );
    for (app, color) in [
        ("org.gnome.Nautilus", "3d6fb4"),
        ("thunderbird", "e8e8ee"),
        ("org.gnome.Ptyxis", "1e1e22"),
        ("google-chrome", "f4f4f6"),
    ] {
        agentwm.spawn_client(app, color);
        agentwm.wait_for_window(app);
    }
    std::thread::sleep(Duration::from_millis(1500));
    agentwm.key(ALT, true);
    agentwm.key(TAB, true);
    agentwm.key(TAB, false);
    std::thread::sleep(Duration::from_millis(1500));
    agentwm.send(Request::Screenshot {
        path: std::env::var("AGENTWM_SHOT_OUT").unwrap().into(),
        output: None,
    });
    agentwm.key(ALT, false);
}

/// Not a check: records a glass change for setting it side by side with a reference video.
/// Puts AGENTWM_SHOT_GLASS, lets it settle, then changes to AGENTWM_SHOT_GLASS2 running
/// AGENTWM_SHOT_SLOW times slower, and saves frames to AGENTWM_SHOT_DIR with their times in
/// `times` (seconds of the change, unslowed) until AGENTWM_SHOT_SECONDS of it have passed.
#[test]
#[ignore]
fn glass_motion() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
    let size = std::env::var("AGENTWM_SHOT_SIZE").unwrap_or_else(|_| "960x540".into());
    let slow: f64 = var("AGENTWM_SHOT_SLOW").parse().unwrap();
    let seconds: f64 = var("AGENTWM_SHOT_SECONDS").parse().unwrap();
    let dir = std::path::PathBuf::from(var("AGENTWM_SHOT_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    let agentwm = Agentwm::start_full(
        "glass-motion",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n",
            var("AGENTWM_SHOT_WALL")
        ),
        &[],
        &size,
    );
    agentwm.wait_for(|s| s.rgb(2, 2) != [0, 0, 0], "the wallpaper");
    let set = |json: &str, slow: f64| {
        agentwm.send(Request::DebugGlass {
            output: None,
            groups: serde_json::from_str(json).unwrap(),
            slow: Some(slow),
        });
    };
    set(&var("AGENTWM_SHOT_GLASS"), 1.0);
    std::thread::sleep(Duration::from_secs(3));
    let start = std::time::Instant::now();
    set(&var("AGENTWM_SHOT_GLASS2"), slow);
    let mut times = String::new();
    let mut n = 0;
    loop {
        let t = start.elapsed().as_secs_f64() / slow;
        if t > seconds {
            break;
        }
        agentwm.send(Request::Screenshot {
            path: dir.join(format!("f{n:04}.png")),
            output: None,
        });
        times.push_str(&format!("{n} {t:.4}\n"));
        n += 1;
    }
    std::fs::write(dir.join("times"), times).unwrap();
}

/// Measures how long frames take with the pointer moving away from the controls and over
/// them: `cargo test --test headless frame_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn frame_cost() {
    let wall = wallpaper("frame-cost", |x, y| {
        [(x / 3 % 256) as u8, (y / 3 % 256) as u8, 200]
    });
    let agentwm = Agentwm::start_with_env(
        "frame-cost",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n",
            wall.display()
        ),
        &[("AGENTWM_HEADLESS_DAMAGE", "1")],
    );
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let with = std::env::var_os("FRAME_COST_BARE").is_none();
    if with {
        agentwm.send(Request::DebugControls {
            output: None,
            dark: false,
            off: false,
        });
    }
    std::thread::sleep(Duration::from_millis(1500));
    let run = |what: &str, x0: f64, y0: f64| {
        agentwm.send(Request::FrameStats { start: true });
        for i in 0..240 {
            let t = i as f64 / 240.0 * std::f64::consts::TAU * 3.0;
            agentwm.send(Request::PointerMotion {
                x: x0 + 120.0 * t.cos(),
                y: y0 + 60.0 * t.sin(),
            });
            std::thread::sleep(Duration::from_millis(8));
        }
        let Reply::FrameStats { screens } = agentwm.send(Request::FrameStats { start: false })
        else {
            panic!("no stats");
        };
        println!("{what}: {screens:?}");
    };
    run("away from the controls", 200.0, 150.0);
    run("over the controls", 620.0, 350.0);
}

/// A page's frames (each its phases by name) and how many frames it drew at rest before and after.
type BenchPage = (String, Vec<Vec<(String, f64)>>, usize, usize);

const BENCH_PAGES: &[&str] = &[
    "buttons",
    "group",
    "badge",
    "cards",
    "select",
    "menu",
    "tabs",
    "popover",
    "grow-menu",
    "controls",
    "input",
    "search",
    "dialog",
    "accordion",
    "toast",
    "action",
    "slide",
    "date-reel",
    "counter",
    "sweep",
];

/// Points over a gallery laid out from (100, 100) that most pages have something under.
const BENCH_POINTS: &[(f64, f64)] = &[(140.0, 125.0), (230.0, 140.0), (330.0, 160.0)];

fn bench_click(agentwm: &Agentwm) {
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
    }
}

fn bench_type(agentwm: &Agentwm) {
    // "a", then Escape.
    for code in [30, 1] {
        agentwm.key(code, true);
        agentwm.key(code, false);
    }
}

/// The shell's per-frame phase timings over every gallery page while it rests and while a
/// pointer glides, clicks and types over it. Run in release with `--ignored --nocapture`.
#[test]
#[ignore]
fn shell_frame_bench() {
    const WALL: [u8; 3] = [200, 202, 210];
    let wall = wallpaper("shell-bench", |x, y| {
        [(x % 256) as u8, (y % 256) as u8, WALL[2]]
    });
    let only = std::env::var("AGENTWM_BENCH_PAGES").ok();
    let mut all: Vec<BenchPage> = Vec::new();
    for page in BENCH_PAGES {
        if only
            .as_ref()
            .is_some_and(|o| !o.split(',').any(|p| p == *page))
        {
            continue;
        }
        let agentwm = Agentwm::start(
            &format!("bench-{page}"),
            &format!(
                "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
                wall.display()
            ),
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        let log = agentwm.dir.join("shell.log");
        agentwm.action(&format!(
            "spawn {SHELL} --gallery {page} 100,100 --log {}",
            log.display()
        ));
        let lines = || {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        wait_for(PATIENCE, || (!lines().is_empty()).then_some(())).expect("the shell never drew");
        std::thread::sleep(Duration::from_millis(2500));
        let l0 = lines().len();
        std::thread::sleep(Duration::from_millis(1000));
        let rest_before = lines().len() - l0;
        let mut at = (5.0, 700.0);
        for &p in BENCH_POINTS {
            bench_glide(&agentwm, at, p, 20, 7);
            bench_click(&agentwm);
            std::thread::sleep(Duration::from_millis(400));
            at = p;
        }
        bench_type(&agentwm);
        bench_glide(&agentwm, at, (600.0, 200.0), 60, 7);
        bench_glide(&agentwm, (600.0, 200.0), (120.0, 150.0), 60, 7);
        bench_glide(&agentwm, (120.0, 150.0), (5.0, 700.0), 10, 7);
        std::thread::sleep(Duration::from_millis(3000));
        let l1 = lines().len();
        std::thread::sleep(Duration::from_millis(1000));
        let rest_after = lines().len() - l1;
        let frames = lines()[l0..]
            .iter()
            .filter_map(|l| {
                let total = l.split("paint=").nth(1)?.split("ms").next()?.parse().ok()?;
                let mut v = vec![("total".to_string(), total)];
                for kv in l.split(" phases ").nth(1)?.split(' ') {
                    if let Some((k, x)) = kv.split_once('=')
                        && let Ok(x) = x.parse::<f64>()
                    {
                        v.push((k.to_string(), x));
                    }
                }
                Some(v)
            })
            .collect::<Vec<_>>();
        // AGENTWM_BENCH_KEEP=dir keeps each page's shell log there, to look at frame by frame.
        if let Ok(k) = std::env::var("AGENTWM_BENCH_KEEP") {
            let _ = std::fs::copy(&log, format!("{k}/{page}.log"));
        }
        all.push((page.to_string(), frames, rest_before, rest_after));
    }
    println!(
        "{:<10} {:>5} {:>6} {:>6} | phase mean/p95/max (ms)",
        "page", "n", "restA", "restB"
    );
    for (page, frames, ra, rb) in &all {
        let mut out = format!("{page:<10} {:>5} {ra:>6} {rb:>6} |", frames.len());
        let Some(first) = frames.first() else {
            println!("{out} no frames");
            continue;
        };
        for (i, (name, _)) in first.iter().enumerate() {
            let mut xs: Vec<f64> = frames
                .iter()
                .filter_map(|f| f.get(i))
                .map(|p| p.1)
                .collect();
            xs.sort_by(f64::total_cmp);
            let mean = xs.iter().sum::<f64>() / xs.len() as f64;
            let p95 = xs[((xs.len() as f64 * 0.95) as usize).min(xs.len() - 1)];
            let max = xs[xs.len() - 1];
            if name == "total" || max >= 0.2 {
                out += &format!(" {name}={mean:.2}/{p95:.2}/{max:.2}");
            }
        }
        println!("{out}");
    }
}

/// Screenshots of every gallery page at rest and at fixed steps of a stepped clock after a
/// click, written to `AGENTWM_BENCH_OUT`, and compared with `AGENTWM_BENCH_REF` if given.
#[test]
#[ignore]
fn shell_gallery_shots() {
    let wall = wallpaper("shell-shots", |x, y| {
        [(x % 256) as u8, (y % 256) as u8, 210]
    });
    let out = PathBuf::from(std::env::var("AGENTWM_BENCH_OUT").expect("AGENTWM_BENCH_OUT"));
    std::fs::create_dir_all(&out).unwrap();
    let reference = std::env::var("AGENTWM_BENCH_REF").ok().map(PathBuf::from);
    let only = std::env::var("AGENTWM_BENCH_PAGES").ok();
    let mut worst = Vec::new();
    for page in BENCH_PAGES {
        if only
            .as_ref()
            .is_some_and(|o| !o.split(',').any(|p| p == *page))
        {
            continue;
        }
        let clock =
            std::env::temp_dir().join(format!("agentwm-shots-clock-{page}-{}", std::process::id()));
        std::fs::write(&clock, "0").unwrap();
        let agentwm = Agentwm::start_with_env(
            &format!("shots-{page}"),
            &format!(
                "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
                wall.display()
            ),
            &[("AGENTWM_SHELL_CLOCK", clock.to_str().unwrap())],
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
        let log = agentwm.dir.join("shell.log");
        agentwm.action(&format!(
            "spawn {SHELL} --gallery {page} 100,100 --log {}",
            log.display()
        ));
        wait_for(PATIENCE, || {
            std::fs::metadata(&log).ok().filter(|m| m.len() > 0)
        })
        .expect("the shell never drew");
        let mut t = 0.0f64;
        let mut advance = |dt: f64, settle: u64| {
            t += dt;
            // Written aside and renamed over, so the shell never reads a half-written clock.
            let next = clock.with_extension("next");
            std::fs::write(&next, format!("{t}")).unwrap();
            std::fs::rename(&next, &clock).unwrap();
            std::thread::sleep(Duration::from_millis(settle));
        };
        advance(5.0, 1500);
        let mut shots = vec![("rest".to_string(), agentwm.screenshot())];
        let mut at = (5.0, 700.0);
        for (i, &p) in BENCH_POINTS.iter().enumerate() {
            bench_glide(&agentwm, at, p, 1, 0);
            std::thread::sleep(Duration::from_millis(150));
            advance(0.05, 150);
            shots_click(&agentwm);
            std::thread::sleep(Duration::from_millis(150));
            for k in 1..=4 {
                advance(1.0 / 144.0 * k as f64, 200);
                shots.push((format!("p{i}-f{k}"), agentwm.screenshot()));
            }
            advance(0.3, 200);
            shots.push((format!("p{i}-mid"), agentwm.screenshot()));
            at = p;
        }
        bench_type(&agentwm);
        std::thread::sleep(Duration::from_millis(150));
        advance(0.1, 200);
        shots.push(("typed".into(), agentwm.screenshot()));
        bench_glide(&agentwm, at, (5.0, 700.0), 1, 0);
        std::thread::sleep(Duration::from_millis(150));
        advance(10.0, 1000);
        shots.push(("rest-end".into(), agentwm.screenshot()));
        for (name, img) in shots {
            let file = out.join(format!("{page}-{name}.rgba"));
            std::fs::write(&file, &img.data).unwrap();
            if let Some(r) = &reference {
                let old = std::fs::read(r.join(format!("{page}-{name}.rgba"))).unwrap();
                let (mut n, mut max) = (0usize, 0u8);
                for (a, b) in old.iter().zip(&img.data) {
                    let d = a.abs_diff(*b);
                    if d > 0 {
                        n += 1;
                        max = max.max(d);
                    }
                }
                println!("{page}-{name}: {n} differing channels, max {max}");
                if max > 1 {
                    worst.push(format!("{page}-{name} max {max} n {n}"));
                }
            }
        }
        let _ = std::fs::remove_file(&clock);
    }
    assert!(worst.is_empty(), "differences above 1/255: {worst:#?}");
}

/// Every gallery page, the clock island and Alt-Tab, in both appearances over five backgrounds:
/// one grid each under target/karsilastirma/l6/theme/ (rows: dark, light; columns: white, light
/// grey, dark grey, black, colourful) and each tile under its tiles/ folder (or
/// `AGENTWM_THEME_OUT`). With `AGENTWM_THEME_REF` (an earlier build's tiles) it prints how far
/// each tile moved where the appearance matches the page.
#[test]
#[ignore]
fn theme_grids() {
    let base = grids_dir("l6/theme");
    let tiles_dir = std::env::var("AGENTWM_THEME_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| base.join("tiles"));
    std::fs::create_dir_all(&tiles_dir).unwrap();
    std::fs::create_dir_all(&base).unwrap();
    let reference = std::env::var("AGENTWM_THEME_REF").ok().map(PathBuf::from);
    let only = std::env::var("AGENTWM_BENCH_PAGES").ok();
    let mut pages: Vec<&str> = BENCH_PAGES.to_vec();
    pages.push("island");
    pages.push("alt-tab");
    let mut report = Vec::new();
    for page in pages {
        if only
            .as_ref()
            .is_some_and(|o| !o.split(',').any(|p| p == page))
        {
            continue;
        }
        let mut rows = Vec::new();
        for appearance in ["dark", "light"] {
            let row: Vec<_> = if page == "alt-tab" {
                THEME_BACKGROUNDS
                    .iter()
                    .map(|bg| theme_alttab_tile(appearance, bg))
                    .collect()
            } else {
                theme_page_tiles(page, appearance, THEME_BACKGROUNDS)
            };
            for (bg, tile) in THEME_BACKGROUNDS.iter().zip(&row) {
                let file = tiles_dir.join(format!("{page}-{appearance}-{bg}.png"));
                theme_write_png(&file, tile.0, tile.1, &tile.2);
                let matches = matches!(
                    (appearance, *bg),
                    ("dark", "black" | "darkgrey") | ("light", "white" | "lightgrey")
                );
                if let Some(r) = reference.as_ref().filter(|_| matches) {
                    let old = r.join(format!("{page}-{appearance}-{bg}.png"));
                    if let Ok(old) = std::fs::File::open(&old) {
                        let mut reader = png::Decoder::new(std::io::BufReader::new(old))
                            .read_info()
                            .unwrap();
                        let mut data = vec![0; reader.output_buffer_size().unwrap()];
                        reader.next_frame(&mut data).unwrap();
                        let (mut most, mut sum) = (0u8, 0u64);
                        for (a, b) in data.iter().zip(&tile.2) {
                            most = most.max(a.abs_diff(*b));
                            sum += a.abs_diff(*b) as u64;
                        }
                        let mean = sum as f64 / tile.2.len() as f64;
                        report.push(format!(
                            "{page} {appearance} over {bg}: max {most} mean {mean:.2}"
                        ));
                    }
                }
            }
            rows.push(row);
        }
        // Pages with little glass may come out alike; a page whose dark row is lighter is noted.
        for (i, (d, l)) in rows[0].iter().zip(&rows[1]).enumerate() {
            let (d, l) = (mean_luma(d), mean_luma(l));
            println!("{page} background {i}: dark {d:.1} light {l:.1}");
            if d > l + 0.5 {
                println!("NOTE {page} background {i}: dark comes out lighter overall");
            }
        }
        theme_grid(&base.join(format!("{page}.png")), &rows);
    }
    for line in report {
        println!("{line}");
    }
}

/// Each state of the island in both appearances over five pages: one grid each under
/// target/karsilastirma/l6/island/ (rows: dark, light; columns: white, light grey, dark grey,
/// black, colourful).
#[test]
#[ignore]
fn island_grids() {
    let base = grids_dir("l6/island");
    std::fs::create_dir_all(&base).unwrap();
    let states = [
        "rest",
        "hover",
        "press",
        "note",
        "error",
        "bang",
        "question",
        "question-hover",
        "question-press",
        "hand-over",
        "share",
        "share-note",
        "share-beside",
    ];
    // `AGENTWM_GRIDS_STATES=question,hand-over` draws only those.
    let only = std::env::var("AGENTWM_GRIDS_STATES").unwrap_or_default();
    let wanted = |s: &str| only.is_empty() || only.split(',').any(|o| o == s);
    for (n, state) in states.iter().enumerate().filter(|(_, s)| wanted(s)) {
        let region = match *state {
            "question" | "question-hover" | "question-press" | "hand-over" | "share-beside" => {
                [300, 0, 680, 340]
            }
            _ => [300, 0, 680, 110],
        };
        let rows: Vec<Vec<_>> = ["dark", "light"]
            .iter()
            .map(|appearance| {
                THEME_BACKGROUNDS
                    .iter()
                    .enumerate()
                    .map(|(i, bg)| {
                        // Only a moving island feels the pointer.
                        let off = match *state {
                            "hover" | "press" => "",
                            _ => "[animations]\nenabled = false\n",
                        };
                        let name = format!("isg{n}{}{i}", &appearance[..1]);
                        let agentwm = piece_agentwm(&name, appearance, bg, off, &[]);
                        // A window below the picture gives the title.
                        agentwm.action(&format!(
                            "spawn {CLIENT} --app-id t --title 'agentwm — a title' --fixed 300x200"
                        ));
                        agentwm.wait_for_window("t");
                        match *state {
                            "hover" | "press" => {
                                agentwm.send(Request::PointerMotion { x: 600.0, y: 20.0 });
                                std::thread::sleep(Duration::from_millis(400));
                                if *state == "press" {
                                    agentwm.send(Request::PointerButton {
                                        button: 0x110,
                                        pressed: true,
                                    });
                                }
                            }
                            "note" => island_note(&agentwm),
                            "error" => drop(island_error(&agentwm)),
                            "bang" => {
                                drop(island_error(&agentwm));
                                std::thread::sleep(Duration::from_millis(800));
                                user_tap(&agentwm, 1);
                            }
                            "question" => drop(piece_ask(&agentwm, None)),
                            "question-hover" | "question-press" => {
                                drop(piece_ask(&agentwm, None));
                                // The list has places once it is drawn.
                                agentwm.screenshot();
                                agentwm.send(Request::PointerMotion { x: 640.0, y: 215.0 });
                                // (A question ignores a press this early, so it stays up.)
                                if *state == "question-press" {
                                    agentwm.send(Request::PointerButton {
                                        button: 0x110,
                                        pressed: true,
                                    });
                                }
                            }
                            "hand-over" => drop(agentwm.send(Request::UserDesktop {
                                agent: "claude".into(),
                                op: agentwm_ipc::UserOp::HandOver {
                                    text: "Parolanı yaz".into(),
                                },
                                reason: String::new(),
                                ticket: None,
                            })),
                            "share" => island_cast(&agentwm),
                            "share-note" => {
                                island_cast(&agentwm);
                                island_note(&agentwm);
                            }
                            "share-beside" => {
                                island_cast(&agentwm);
                                drop(piece_ask(&agentwm, None));
                            }
                            _ => {}
                        }
                        // Past the glass's first reads; a note is still up.
                        std::thread::sleep(Duration::from_millis(900));
                        piece_crop(&agentwm.screenshot(), region)
                    })
                    .collect()
            })
            .collect();
        theme_grid(&base.join(format!("{state}.png")), &rows);
    }
}

/// The gallery's buttons held down one at a time, and only hovered, in both appearances over
/// five pages: one grid each under target/karsilastirma/l6/buttons-press/ (rows and columns as
/// `island_grids`).
#[test]
#[ignore]
fn button_press_grids() {
    let base = grids_dir("l6/buttons-press");
    std::fs::create_dir_all(&base).unwrap();
    // Default clear glass, no frost, much frost, and one tinted blue.
    let buttons = [
        ("clear", 112.0, 122.0),
        ("frost0", 112.0, 212.0),
        ("frost1", 472.0, 212.0),
        ("tinted", 212.0, 122.0),
    ];
    for held in [false, true] {
        for (name, x, y) in buttons {
            let scenes: Vec<_> = ["dark", "light"]
                .into_iter()
                .flat_map(|look| THEME_BACKGROUNDS.iter().map(move |bg| (look, *bg)))
                .collect();
            let tiles = side_by_side(4, &scenes, |(look, bg)| {
                let agentwm = piece_agentwm(&format!("bp-{name}-{look}-{bg}"), look, bg, "", &[]);
                agentwm.action(&format!("spawn {SHELL} --gallery buttons 100,100"));
                agentwm.still();
                agentwm.send(Request::PointerMotion { x, y });
                agentwm.still();
                if held {
                    agentwm.send(Request::PointerButton {
                        button: 0x110,
                        pressed: true,
                    });
                }
                piece_crop(&agentwm.still(), [80, 80, 500, 180])
            });
            let rows: Vec<_> = tiles.chunks(5).map(<[_]>::to_vec).collect();
            let state = if held { "press" } else { "hover" };
            theme_grid(&base.join(format!("{name}-{state}.png")), &rows);
        }
    }
}

/// What frames cost with glass resting, with a window animating far from it and under it, and
/// with the shell's glass: `cargo test --test headless glass_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn glass_cost() {
    let dir = std::env::temp_dir().join(format!("agentwm-glass-cost-{}", std::process::id()));
    let stats = |agentwm: &Agentwm, what: &str| {
        std::thread::sleep(Duration::from_millis(1500));
        let before = glass_counts(&dir).unwrap_or_default();
        agentwm.send(Request::FrameStats { start: true });
        std::thread::sleep(Duration::from_millis(2000));
        let Reply::FrameStats { screens } = agentwm.send(Request::FrameStats { start: false })
        else {
            panic!("no stats");
        };
        let after = glass_counts(&dir).unwrap_or_default();
        for s in screens {
            println!(
                "{what}: {} frames, draw mean {:.3} ms p95 {:.3} ms max {:.3} ms; \
                 {} glass copies, {} probe reads",
                s.frames,
                s.draw_ms_mean,
                s.draw_ms_p95,
                s.draw_ms_max,
                after.1 - before.1,
                after.2 - before.2
            );
        }
    };
    let agentwm = glass_cost_agentwm("glass-cost", &dir, true, false);
    stats(&agentwm, "notice resting, window animating far from it");
    agentwm.action("set-layout monocle");
    stats(&agentwm, "notice resting, window animating under it");
    let _ = piece_ask(&agentwm, None);
    stats(
        &agentwm,
        "question and notice resting, window animating under them",
    );
    agentwm.action("close-window");
    stats(&agentwm, "question and notice resting, nothing moving");
    // The user's pointer going up and down the question's right edge, and over its middle.
    for (what, x) in [
        ("along the open panel's edge", 838.0),
        ("over its middle", 640.0),
    ] {
        for run in 1..=3 {
            let done = std::sync::atomic::AtomicBool::new(false);
            std::thread::scope(|s| {
                s.spawn(|| {
                    let mut i = 0;
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        let y = 140.0 + f64::from((i % 120i32 - 60).abs());
                        agentwm.send(Request::PointerMotion { x, y });
                        std::thread::sleep(Duration::from_millis(5));
                        i += 1;
                    }
                });
                stats(&agentwm, &format!("pointer moving {what}, run {run}"));
                done.store(true, std::sync::atomic::Ordering::Relaxed);
            });
        }
    }
    drop(agentwm);
    let shell = glass_cost_agentwm("glass-cost-shell", &dir, false, true);
    shell.action(&format!("spawn {SHELL} --clock"));
    stats(
        &shell,
        "screen shared and shell glass, window animating under them",
    );
    drop(shell);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Puts the Island page in `state` with clicks and the pointer.
fn island_page_state(page: &IslandPage, state: &str) {
    let rest = page.body();
    match state {
        "hover" => page.point((rest[0] + 16.0, rest[1] + 10.0)),
        "press" => {
            page.point((rest[0] + 16.0, rest[1] + 10.0));
            std::thread::sleep(Duration::from_millis(400));
            page.agentwm.send(Request::PointerButton {
                button: 272,
                pressed: true,
            });
        }
        "message" => page.click_glass(601),
        "list" => {
            page.click_glass(602);
            page.until("rows", |p| p.rect_of("row", 3).is_some());
            page.rest();
            page.point(centre_of(page.rect_of("row", 3).unwrap()));
        }
        "islets" => {
            page.click_glass(603);
            page.click_glass(604);
            page.point((5.0, 700.0));
        }
        "islets-grown" => {
            page.click_glass(603);
            page.click_glass(604);
            page.click_glass(601);
            page.point((5.0, 700.0));
        }
        _ => page.point((5.0, 700.0)),
    }
}

/// The Island page in each state in both appearances over five pages: one grid each under
/// target/karsilastirma/l6/island-lib/ (rows: dark, light; columns: white, light grey, dark
/// grey, black, colourful).
#[test]
#[ignore]
fn island_lib_grids() {
    let base = grids_dir("l6/island-lib");
    std::fs::create_dir_all(&base).unwrap();
    let states = [
        "rest",
        "hover",
        "press",
        "message",
        "list",
        "islets",
        "islets-grown",
    ];
    for (n, state) in states.iter().enumerate() {
        let rows: Vec<Vec<_>> = ["dark", "light"]
            .iter()
            .map(|appearance| {
                THEME_BACKGROUNDS
                    .iter()
                    .enumerate()
                    .map(|(i, bg)| {
                        let name = format!("ilg{n}{}{i}", &appearance[..1]);
                        let agentwm = piece_agentwm(&name, appearance, bg, "", &[]);
                        let page = IslandPage::open(agentwm);
                        page.rest();
                        island_page_state(&page, state);
                        std::thread::sleep(Duration::from_millis(1500));
                        piece_crop(&page.agentwm.screenshot(), [90, 84, 660, 260])
                    })
                    .collect()
            })
            .collect();
        theme_grid(&base.join(format!("{state}.png")), &rows);
    }
}

/// Frame by frame on a stepped clock (1/144 s a frame): growing into the message and
/// shrinking back, the "!" islet parting and melting back, hover and press. Sheets under
/// target/karsilastirma/l6/island-lib/frames/, one row of frames per motion.
#[test]
#[ignore]
fn island_lib_frames() {
    let base = grids_dir("l6/island-lib").join("frames");
    std::fs::create_dir_all(&base).unwrap();
    for appearance in ["dark", "light"] {
        let clock =
            std::env::temp_dir().join(format!("agentwm-ilf-{appearance}-{}", std::process::id()));
        std::fs::write(&clock, "0").unwrap();
        let agentwm = piece_agentwm(
            &format!("ilf{}", &appearance[..1]),
            appearance,
            "colourful",
            "",
            &[("AGENTWM_SHELL_CLOCK", clock.to_str().unwrap())],
        );
        let page = IslandPage::open(agentwm);
        let mut t = 0.0f64;
        let mut advance = |dt: f64| {
            t += dt;
            let next = clock.with_extension("next");
            std::fs::write(&next, format!("{t}")).unwrap();
            std::fs::rename(&next, &clock).unwrap();
            std::thread::sleep(Duration::from_millis(120));
        };
        advance(3.0);
        let region = [100, 84, 640, 200];
        let frames = |advance: &mut dyn FnMut(f64), every: u32, n: u32| {
            let mut row = Vec::new();
            for _ in 0..n {
                advance(every as f64 / 144.0);
                row.push(theme_crop(&page.agentwm.screenshot(), region));
            }
            row
        };
        let settle = |advance: &mut dyn FnMut(f64)| advance(3.0);
        let sheet = |name: &str, rows: Vec<Vec<(u32, u32, Vec<u8>)>>| {
            theme_grid(&base.join(format!("{name}-{appearance}.png")), &rows);
        };
        // Grow and shrink: every 3 frames.
        page.click_glass(601);
        let grow = frames(&mut advance, 3, 10);
        settle(&mut advance);
        page.click(centre_of(
            page.rect_of("icon", 620).expect("the close button"),
        ));
        let shrink = frames(&mut advance, 3, 10);
        settle(&mut advance);
        sheet("grow-shrink", vec![grow, shrink]);
        // The "!" parts and melts back: every 4 frames.
        page.click_glass(603);
        let split = frames(&mut advance, 4, 10);
        settle(&mut advance);
        page.click(centre_of(page.rect_of("islet", 610).unwrap()));
        let merge = frames(&mut advance, 4, 10);
        settle(&mut advance);
        sheet("islet-split-merge", vec![split, merge]);
        // Hover, then a press held and let go: every 3 frames.
        let rest = page.body();
        page.point((rest[0] + 16.0, rest[1] + 10.0));
        std::thread::sleep(Duration::from_millis(150));
        let hover = frames(&mut advance, 3, 10);
        page.agentwm.send(Request::PointerButton {
            button: 272,
            pressed: true,
        });
        std::thread::sleep(Duration::from_millis(150));
        let press = frames(&mut advance, 3, 10);
        page.agentwm.send(Request::PointerButton {
            button: 272,
            pressed: false,
        });
        std::thread::sleep(Duration::from_millis(150));
        let release = frames(&mut advance, 3, 10);
        sheet("hover-press", vec![hover, press, release]);
        let _ = std::fs::remove_file(&clock);
    }
}

/// Where a grid test saves its sheets: target/karsilastirma/`default`, or under
/// `AGENTWM_GRIDS_DIR` (by the last part of `default`) to keep earlier sheets for comparison.
pub(crate) fn grids_dir(default: &str) -> PathBuf {
    match std::env::var_os("AGENTWM_GRIDS_DIR") {
        Some(d) => PathBuf::from(d).join(Path::new(default).file_name().unwrap()),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/karsilastirma")
            .join(default),
    }
}
