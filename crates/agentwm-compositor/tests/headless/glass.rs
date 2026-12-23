//! Liquid glass: its rim, light, motion and cost.

use std::path::Path;
use std::time::{Duration, Instant};

use agentwm_ipc::{Reply, Request};

use crate::measure::wallpaper;
use crate::support::{
    Agentwm, GLASS_CLIENT, Image, NO_ISLAND, PATIENCE, SHELL, coordinate_wallpaper,
    glass_cost_agentwm, glass_counts, keep_shot, wait_for,
};

#[test]
fn glass_turned_off_takes_islands_away_and_refuses_new_ones() {
    let agentwm = Agentwm::start("glass-off", "[animations]\nenabled = false\n");
    let island = || {
        agentwm.send(Request::DebugGlass {
            slow: None,
            output: None,
            groups: serde_json::from_value(serde_json::json!(
                [{ "shapes": [[200, 200, 300, 120, 60]] }]
            ))
            .unwrap(),
        })
    };
    let bare = agentwm.screenshot();
    assert_eq!(island(), Reply::Ok);
    agentwm.wait_for(|s| s.rgb(350, 260) != bare.rgb(350, 260), "the island");

    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        "[animations]\nenabled = false\n[glass]\nenabled = false\n",
    )
    .unwrap();
    agentwm.action("reload-config");
    agentwm.wait_for(
        |s| s.rgb(350, 260) == bare.rgb(350, 260),
        "the island to go",
    );
    assert_eq!(
        island(),
        Reply::Error {
            message: "glass is off".into()
        }
    );
}

#[test]
fn glass_on_a_screen_turned_on_its_side_shows_what_is_behind_it_upright() {
    // Dark along the top of the turned screen, light along the bottom, and coloured
    // squares in between so a turned copy would show the wrong colours.
    let wall = wallpaper("glass-turned", |x, y| match (y < 360, x < 640) {
        _ if y < 180 => [24, 24, 28],
        _ if y >= 540 => [235, 235, 238],
        (true, true) => [200, 40, 40],
        (true, false) => [40, 200, 40],
        (false, true) => [40, 40, 200],
        (false, false) => [200, 200, 40],
    });
    let agentwm = Agentwm::start(
        "glass-turned",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n[outputs.\"HEADLESS-1\"]\ntransform = \"90\"\n",
            wall.display()
        ),
    );
    agentwm.wait_for(
        |s| s.width == 720 && s.rgb(5, 5) == [24, 24, 28],
        "the turned wallpaper",
    );
    let before = agentwm.screenshot();
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            std::path::Path::new(&dir).join("turned-before.png"),
        )
        .unwrap();
    }
    assert_eq!(
        (before.width, before.rgb(5, 5)),
        (720, [24, 24, 28]),
        "the turned wallpaper"
    );
    // Over the dark top, the red, green, blue and yellow squares, and the light bottom.
    let spots = [
        (360, 160),
        (180, 450),
        (540, 450),
        (180, 830),
        (540, 830),
        (360, 1120),
    ];
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": spots.iter().map(|(x, y)| [x - 70, y - 50, 140, 100, 50]).collect::<Vec<_>>()[..4].to_vec(), "blend": 0, "tint": 0 },
         { "shapes": spots.iter().map(|(x, y)| [x - 70, y - 50, 140, 100, 50]).collect::<Vec<_>>()[4..].to_vec(), "blend": 0, "tint": 0 }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    for _ in 0..3 {
        agentwm.screenshot();
        std::thread::sleep(Duration::from_millis(400));
    }
    let shot = agentwm.screenshot();
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            std::path::Path::new(&dir).join("glass-turned.png"),
        )
        .unwrap();
    }
    for (x, y) in spots {
        let (was, now) = (before.rgb(x, y), shot.rgb(x, y));
        let off = was
            .iter()
            .zip(now)
            .map(|(a, b)| (*a as i32 - b as i32).abs())
            .max()
            .unwrap();
        assert!(off < 40, "glass at ({x}, {y}) shows {now:?} over {was:?}");
    }
    // Glass across where squares meet shows each on its own side.
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[290, 400, 140, 100, 50], [130, 570, 100, 140, 50]], "blend": 0, "tint": 0 }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    std::thread::sleep(Duration::from_millis(1200));
    let shot = agentwm.screenshot();
    for (x, y) in [(330, 450), (390, 450), (180, 610), (180, 670)] {
        let (was, now) = (before.rgb(x, y), shot.rgb(x, y));
        let off = was
            .iter()
            .zip(now)
            .map(|(a, b)| (*a as i32 - b as i32).abs())
            .max()
            .unwrap();
        assert!(off < 60, "glass at ({x}, {y}) shows {now:?} over {was:?}");
    }
    assert_eq!(
        before.rgb(0, 0),
        [24, 24, 28],
        "the turned screenshot reaches its corner"
    );
}

#[test]
fn glass_bends_its_rim_by_the_same_logical_amount_at_scale_one_and_two() {
    // A thin dark line on a light wallpaper, and glass whose left rim lies `k` logical px left
    // of it: how deep inside the glass the line shows (logical px from the rim). The rim bends
    // what lies further in towards its edge, so the line shows nearer the rim than it is; it
    // must do so by the same logical amount at scale 1 and 2.
    let seen = |scale: u32| {
        let wall = wallpaper(&format!("glass-scale-{scale}"), |x, _| {
            if (300..302).contains(&x) {
                [20, 20, 24]
            } else {
                [235, 235, 240]
            }
        });
        let agentwm = Agentwm::start_full(
            &format!("glass-scale-{scale}"),
            &format!(
                "[theme]\nappearance = \"light\"\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n\
                 [outputs.\"HEADLESS-1\"]\nscale = {scale}\n",
                wall.display()
            ),
            &[],
            &format!("{}x{}", 1280 * scale, 720 * scale),
        );
        agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
        let row = 160 * scale;
        let darkest = |img: &Image, from: u32, to: u32| {
            (from..to)
                .min_by_key(|x| img.rgb(*x, row).iter().map(|c| *c as u32).sum::<u32>())
                .unwrap()
        };
        agentwm.wait_for(
            |s| s.rgb(5, row)[0] > 200 && s.rgb(darkest(s, 0, 1280 * scale), row)[0] < 100,
            "the wallpaper",
        );
        let base = agentwm.screenshot();
        let line = darkest(&base, 0, 1280 * scale) as f32 / scale as f32;
        let mut depths = Vec::new();
        for k in [3.0f32, 6.0, 10.0, 16.0, 24.0] {
            let left = (line - k).round();
            let groups = serde_json::from_value(serde_json::json!([{
                "shapes": [[left, 100, 300, 120, 40]],
                "thickness": 20, "bezel": 10, "frost": 0, "highlight": 0, "tint": 0
            }]))
            .unwrap();
            agentwm.send(Request::DebugGlass {
                slow: None,
                output: None,
                groups,
            });
            std::thread::sleep(Duration::from_millis(700));
            let shot = agentwm.screenshot();
            let at = darkest(
                &shot,
                (left * scale as f32) as u32,
                ((left + 60.0) * scale as f32) as u32,
            );
            // Where the bend squeezes it thinner than a pixel it fades out; then it is not read.
            let dark = shot.rgb(at, row).iter().map(|c| *c as u32).sum::<u32>();
            depths.push((dark < 620).then(|| (at as f32 + 0.5) / scale as f32 - left));
        }
        let _ = std::fs::remove_file(&wall);
        depths
    };
    let one = seen(1);
    let two = seen(2);
    let both: Vec<(f32, f32)> = one
        .iter()
        .zip(&two)
        .filter_map(|(a, b)| Some(((*a)?, (*b)?)))
        .collect();
    assert!(
        both.len() >= 2,
        "the line shows too rarely: {one:?} {two:?}"
    );
    for (a, b) in both {
        assert!(
            (a - b).abs() <= 1.5,
            "the rim bends differently at scale 2: {one:?} against {two:?}"
        );
    }
}

#[test]
fn the_rim_light_of_glass_starts_on_its_outline_with_no_darker_band_outside_it() {
    let wall = wallpaper("glass-rim", |_, _| [30, 32, 40]);
    let agentwm = Agentwm::start(
        "glass-rim",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [30, 32, 40], "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[490, 290, 300, 140, 70]], "blend": 0, "lens": true }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    std::thread::sleep(Duration::from_millis(800));
    let shot = agentwm.screenshot();
    // Inwards from the top edge, down the middle: the brightest pixel is the first or second
    // inside the outline, and none between it and the outline is darker than the glass further in.
    let light = |y: u32| shot.rgb(640, y).iter().map(|c| *c as u32).sum::<u32>();
    let column: Vec<u32> = (288..306).map(light).collect();
    let brightest = (0..column.len()).max_by_key(|i| column[*i]).unwrap();
    assert!(
        (2..=4).contains(&brightest),
        "the rim's brightest pixel lies {} px below the outline: {column:?}",
        brightest as i32 - 2
    );
    assert!(
        column[2..=brightest].iter().all(|v| *v >= column[12]),
        "a band darker than the glass between the rim light and the outline: {column:?}"
    );
}

#[test]
fn the_rim_light_of_glass_leans_toward_the_pointer() {
    let wall = wallpaper("glass-lamp", |_, _| [30, 32, 40]);
    let agentwm = Agentwm::start(
        "glass-lamp",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [30, 32, 40], "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[490, 290, 300, 140, 70]], "blend": 0, "lens": true }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    // How bright the glass is along its lower left and its upper right.
    let sides = |agentwm: &Agentwm| {
        std::thread::sleep(Duration::from_millis(800));
        let shot = agentwm.screenshot();
        if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
            let n = std::fs::read_dir(&dir).map_or(0, |d| d.count());
            std::fs::copy(
                agentwm.dir.join("shot.png"),
                std::path::Path::new(&dir).join(format!("lamp-{n}.png")),
            )
            .unwrap();
        }
        let sum = |x0: u32, y0: u32| -> u32 {
            let mut s = 0;
            for y in y0..y0 + 40 {
                for x in x0..x0 + 60 {
                    s += shot.rgb(x, y).iter().map(|c| *c as u32).sum::<u32>();
                }
            }
            s
        };
        (sum(500, 385), sum(720, 295))
    };
    let (low_left, up_right) = sides(&agentwm);
    agentwm.send(Request::PointerMotion { x: 380.0, y: 560.0 });
    let (low_left_lit, up_right_lit) = sides(&agentwm);
    assert!(
        low_left_lit as f64 / low_left as f64 > up_right_lit as f64 / up_right as f64 + 0.02,
        "the rim light leaned toward the pointer: lower left {low_left} -> {low_left_lit}, upper right {up_right} -> {up_right_lit}"
    );
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let (back_low, back_up) = sides(&agentwm);
    let near = |a: u32, b: u32| a.abs_diff(b) * 500 < b;
    assert!(
        near(back_low, low_left) && near(back_up, up_right),
        "and back once it went away: {back_low} {back_up}"
    );
}

#[test]
fn each_shape_of_an_island_takes_the_theme_tone_only_nudged_by_what_is_behind() {
    // Dark on the left half of the screen, light on the right.
    let wall = wallpaper("glass-halves", |x, _| {
        if x < 640 {
            [24, 24, 28]
        } else {
            [235, 235, 238]
        }
    });
    let agentwm = Agentwm::start(
        "glass-halves",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [24, 24, 28], "the wallpaper");
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[380, 300, 160, 120, 60], [740, 300, 160, 120, 60]], "blend": 40 }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    for _ in 0..3 {
        agentwm.screenshot();
        std::thread::sleep(Duration::from_millis(400));
    }
    let shot = agentwm.screenshot();
    let (left, right) = (shot.rgb(460, 360), shot.rgb(820, 360));
    // Dark appearance: both stay dark glass; the one over light is only a little lighter.
    assert!(left[0] < 60, "the shape over dark is {left:?}");
    assert!(
        right[0] < 150,
        "the shape over light turned light: {right:?}"
    );
    assert!(
        right[0] > left[0],
        "what is behind nudges it: {left:?} {right:?}"
    );
}

#[test]
fn moving_glass_over_lines_of_text_keeps_its_tint_instead_of_flickering() {
    // Bright lines on dark, as a terminal, at the brightness where the tint turns light.
    let wall = wallpaper("glass-lines", |_, y| {
        if y % 14 < 6 {
            [74, 222, 128]
        } else {
            [28, 28, 30]
        }
    });
    let agentwm = Agentwm::start(
        "glass-lines",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 1) == [74, 222, 128], "the wallpaper");
    let mean = |y: u32, tint: f64| {
        let groups = serde_json::from_value(serde_json::json!(
            [{ "shapes": [[300, y, 276, 140, 70]], "blend": 90, "tint": tint }]
        ))
        .unwrap();
        agentwm.send(Request::DebugGlass {
            slow: None,
            output: None,
            groups,
        });
        // The tint eases toward what is behind; let it settle.
        for _ in 0..3 {
            agentwm.screenshot();
            std::thread::sleep(Duration::from_millis(400));
        }
        let shot = agentwm.screenshot();
        let mut sum = 0u64;
        for py in y + 28..y + 112 {
            for px in 338..538 {
                sum += shot.rgb(px, py).iter().map(|c| u64::from(*c)).sum::<u64>();
            }
        }
        sum as f64 / (84.0 * 200.0 * 3.0)
    };
    // One line apart, what is under the glass is the same on the whole: so must its tint be.
    let tints: Vec<f64> = (150..164)
        .step_by(2)
        .map(|y| mean(y, 0.45) - mean(y, 0.0))
        .collect();
    let spread = tints.iter().cloned().fold(f64::MIN, f64::max)
        - tints.iter().cloned().fold(f64::MAX, f64::min);
    assert!(
        spread < 15.0,
        "the tint swings by {spread} as the glass moves: {tints:?}"
    );
}

#[test]
fn glass_shows_what_is_under_it_bent_at_its_rim_and_keeps_shapes_at_rest_as_they_are() {
    let wall = coordinate_wallpaper("glass-wall");
    let agentwm = Agentwm::start(
        "glass",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    let glass = |groups: serde_json::Value| {
        let groups = serde_json::from_value(groups).unwrap();
        assert_eq!(
            agentwm.send(Request::DebugGlass {
                slow: None,
                output: None,
                groups
            }),
            Reply::Ok
        );
    };
    agentwm.wait_for(|s| s.rgb(300, 250) == [44, 250, 128], "the wallpaper");
    let base = agentwm.screenshot();

    // Identity glass changes nothing: the copy of the screen under it lines up exactly.
    glass(serde_json::json!([{ "shapes": [[260, 200, 400, 120, 40]], "identity": true }]));
    let clear = agentwm.screenshot();
    for (x, y) in [(300, 250), (270, 260), (650, 210), (460, 315), (400, 205)] {
        assert_eq!(
            clear.rgb(x, y),
            base.rgb(x, y),
            "identity glass changed ({x}, {y})"
        );
    }

    // Real glass, clear: in the middle what is under it, a little brighter and more vivid as
    // rust-glass's clear glass is, and at its rim what lies further in.
    glass(serde_json::json!([{
        "shapes": [[260, 200, 400, 120, 40]],
        "thickness": 20, "bezel": 10, "frost": 0, "highlight": 0, "tint": 0
    }]));
    let shot = agentwm.screenshot();
    let middle = shot.rgb(460, 260);
    let under = base.rgb(460, 260);
    assert!(
        middle.iter().zip(under).all(|(a, b)| a.abs_diff(b) <= 40),
        "untinted glass changed its middle: {middle:?} over {under:?}"
    );
    // Two pixels inside the left edge, the red (x) comes from well over ten pixels further
    // right.
    let rim = shot.rgb(262, 260);
    let seen_x = rim[0] as f32;
    let at_x = base.rgb(262, 260)[0] as f32;
    assert!(
        seen_x > at_x + 12.0,
        "the rim shows x {seen_x}, not further in than {at_x}"
    );
    // Away from the glass and its shadow below nothing changed.
    assert_eq!(shot.rgb(230, 260), base.rgb(230, 260));
    assert_eq!(shot.rgb(460, 180), base.rgb(460, 180));

    // At rest, close pills keep their own outlines: no neck, nothing swollen.
    let pills = |gap: f64| {
        serde_json::json!([{
            "shapes": [[300, 400, 200, 60, 30], [500.0 + gap, 400, 200, 60, 30]],
            "blend": 60, "thickness": 0, "frost": 0, "highlight": 0, "tint": 0.3
        }])
    };
    glass(pills(14.0));
    let rest = agentwm.screenshot();
    assert_eq!(
        rest.rgb(507, 430),
        base.rgb(507, 430),
        "a neck between pills at rest"
    );
    assert_eq!(
        rest.rgb(400, 398),
        base.rgb(400, 398),
        "a pill at rest is swollen"
    );
    assert_ne!(rest.rgb(400, 402), base.rgb(400, 402), "no pill at all");

    glass(serde_json::json!([]));
    assert_eq!(agentwm.screenshot().rgb(460, 260), base.rgb(460, 260));
    let _ = std::fs::remove_file(&wall);
}

#[test]
fn moving_islands_reach_for_each_other_and_let_go_once_they_settle() {
    let wall = coordinate_wallpaper("glass-move");
    let agentwm = Agentwm::start(
        "glass-move",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nslowdown = 15.0\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(300, 250) == [44, 250, 128], "the wallpaper");
    let base = agentwm.screenshot();
    let glass = |second_x: f64| {
        let groups = serde_json::from_value(serde_json::json!([{
            "shapes": [[300, 400, 200, 60, 30], [second_x, 400, 200, 60, 30]],
            "blend": 60, "thickness": 0, "frost": 0, "highlight": 0, "tint": 0.3
        }]))
        .unwrap();
        agentwm.send(Request::DebugGlass {
            slow: None,
            output: None,
            groups,
        });
    };
    // The second pill starts hidden in the first and moves out to 14 pixels past it.
    glass(300.0);
    std::thread::sleep(Duration::from_millis(300));
    glass(514.0);
    let between = (507, 430);
    agentwm.wait_for(
        |s| s.rgb(between.0, between.1) != base.rgb(between.0, between.1),
        "a neck while the pill moves out",
    );
    agentwm.wait_for(
        |s| s.rgb(between.0, between.1) == base.rgb(between.0, between.1),
        "the neck letting go once the pill settles",
    );
    let _ = std::fs::remove_file(&wall);
}

#[test]
fn glass_swells_under_the_pointer_flashes_when_pressed_and_is_pulled_after_it() {
    let wall = wallpaper("glass-press", |_, _| [30, 32, 40]);
    let agentwm = Agentwm::start(
        "glass-press",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [30, 32, 40], "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let groups = serde_json::from_value(serde_json::json!(
        [{ "shapes": [[490, 290, 300, 140, 70]], "blend": 0, "tint": 0 }]
    ))
    .unwrap();
    agentwm.send(Request::DebugGlass {
        slow: None,
        output: None,
        groups,
    });
    let settled = || {
        std::thread::sleep(Duration::from_millis(1500));
        agentwm.screenshot()
    };
    let light = |shot: &Image, x0: u32, x1: u32| -> u32 {
        (x0..x1)
            .flat_map(|x| (330..390).map(move |y| (x, y)))
            .map(|(x, y)| shot.rgb(x, y).iter().map(|c| *c as u32).sum::<u32>())
            .sum()
    };
    let rest = settled();
    assert_eq!(
        rest.rgb(483, 360),
        [30, 32, 40],
        "nothing beside the glass at rest"
    );

    agentwm.send(Request::PointerMotion { x: 640.0, y: 360.0 });
    let hovered = settled();
    assert_ne!(
        hovered.rgb(483, 360),
        [30, 32, 40],
        "the hovered glass swells past its edge"
    );

    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    std::thread::sleep(Duration::from_millis(120));
    let pressed = agentwm.screenshot();
    assert!(
        light(&pressed, 560, 720) > light(&hovered, 560, 720) * 21 / 20,
        "a press lights the glass: {} -> {}",
        light(&hovered, 560, 720),
        light(&pressed, 560, 720)
    );

    // Held and dragged far to the right, the glass follows a few pixels.
    let edge = |shot: &Image| (440..560).find(|x| shot.rgb(*x, 360) != [30, 32, 40]);
    let middle = |shot: &Image| {
        let right = (720..840u32)
            .rev()
            .find(|x| shot.rgb(*x, 360) != [30, 32, 40]);
        (edge(shot).unwrap() + right.unwrap()) as f32 / 2.0
    };
    let held = settled();
    agentwm.send(Request::PointerMotion {
        x: 1100.0,
        y: 360.0,
    });
    let pulled = settled();
    let (was, now) = (middle(&held), middle(&pulled));
    assert!(
        now >= was + 5.0,
        "pulled after the pointer: its middle {was} -> {now}"
    );

    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    let back = settled();
    assert_eq!(edge(&back), edge(&rest), "and all of it settles back");
}

#[test]
fn the_pointer_works_liquid_glass_controls() {
    let wall = wallpaper("glass-controls", |_, _| [236, 236, 238]);
    let agentwm = Agentwm::start(
        "glass-controls",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == [236, 236, 238], "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    agentwm.send(Request::DebugControls {
        output: None,
        dark: false,
        off: false,
    });
    let blue = |c: [u8; 3]| c[2] > 200 && c[0] < 120;
    let grey = |c: [u8; 3]| c[0] > 170 && c[0].abs_diff(c[2]) < 12;
    // The set lies in the middle of the 1280x720 screen: the switch on, the square box
    // checked, the round one not, the slider at 40 %.
    agentwm.wait_for(|s| blue(s.rgb(508, 294)), "the switch on");
    let shot = agentwm.screenshot();
    assert!(
        blue(shot.rgb(504, 342)),
        "the box checked: {:?}",
        shot.rgb(504, 342)
    );
    assert!(
        !blue(shot.rgb(561, 342)),
        "the round box not: {:?}",
        shot.rgb(561, 342)
    );
    assert!(
        grey(shot.rgb(720, 407)),
        "the slider's track: {:?}",
        shot.rgb(720, 407)
    );

    let click = |x: f64, y: f64| {
        agentwm.send(Request::PointerMotion { x, y });
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed: true,
        });
        std::thread::sleep(Duration::from_millis(150));
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed: false,
        });
    };
    click(532.0, 294.0);
    agentwm.wait_for(|s| grey(s.rgb(508, 294)), "the switch off");
    click(561.0, 349.0);
    agentwm.wait_for(|s| blue(s.rgb(561, 342)), "the round box checked");

    // The slider's thumb is dragged to 90 %.
    agentwm.send(Request::PointerMotion { x: 612.0, y: 407.0 });
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    for x in (612..=752).step_by(20) {
        agentwm.send(Request::PointerMotion {
            x: x as f64,
            y: 407.0,
        });
        std::thread::sleep(Duration::from_millis(30));
    }
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    agentwm.wait_for(|s| blue(s.rgb(720, 407)), "the slider filled further");

    agentwm.send(Request::DebugControls {
        output: None,
        dark: false,
        off: true,
    });
    agentwm.wait_for(|s| s.rgb(508, 294) == [236, 236, 238], "the controls gone");
}

#[test]
fn a_program_puts_glass_under_its_surface_and_agents_cannot() {
    const WALL: [u8; 3] = [40, 42, 50];
    let wall = wallpaper("glass-surface", |_, _| WALL);
    let config = format!(
        "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
        wall.display()
    );
    let agentwm = Agentwm::start_with_env("glass-surface", &config, NO_ISLAND);
    agentwm.wait_for(|s| s.rgb(5, 5) == WALL, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 300.0 });
    let file = |name: &str| agentwm.dir.join(format!("{name}.log"));
    let read = |name: &str| std::fs::read_to_string(file(name)).unwrap_or_default();
    let wait_line = |name: &str, line: &str| {
        wait_for(PATIENCE, || {
            read(name).lines().any(|l| l == line).then_some(())
        })
        .unwrap_or_else(|| panic!("{name} never got {line:?}; it got:\n{}", read(name)));
    };
    agentwm.action(&format!(
        "spawn {GLASS_CLIENT} --log {} --clicks {}",
        file("glass").display(),
        file("clicks").display()
    ));
    wait_line("glass", "state glass");
    // A 240x100 surface along the top, its button's body 160x48 in its middle: the glass
    // shows there over the wallpaper, and the surface itself draws nothing.
    agentwm.wait_for(|s| s.rgb(640, 50) != WALL, "the glass button");
    let rest = agentwm.screenshot();
    assert_eq!(
        rest.rgb(552, 50),
        WALL,
        "nothing past the button's edge at rest"
    );
    keep_shot(&agentwm, "surface-rest");

    // Held, it grows past its edge; let go over it, the program gets its click.
    agentwm.send(Request::PointerMotion { x: 640.0, y: 50.0 });
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    agentwm.wait_for(|s| s.rgb(552, 50) != WALL, "the pressed button grown");
    keep_shot(&agentwm, "surface-pressed");
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    wait_line("clicks", "click");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 300.0 });
    agentwm.wait_for(|s| s.rgb(552, 50) == WALL, "the button back at rest");

    // An agent's program does not see the glass global at all.
    let reply = agentwm.send(Request::Launch {
        agent: "claude".into(),
        command: vec![
            GLASS_CLIENT.into(),
            "--log".into(),
            file("agent").display().to_string(),
        ],
    });
    assert!(matches!(reply, Reply::Launched { .. }), "{reply:?}");
    wait_line("agent", "state none");

    // Glass turned off in the settings: the program is told to draw plainly, and no glass is
    // drawn under it.
    std::fs::write(
        agentwm.dir.join("cfg/agentwm/config.toml"),
        format!("{config}[glass]\nenabled = false\n"),
    )
    .unwrap();
    wait_line("glass", "state plain");
    agentwm.wait_for(|s| s.rgb(640, 50) == WALL, "no glass while it is off");
}

/// With AGENTWM_SHOT_DIR set, keeps the last screenshot there as NAME.png, to look at.
/// Glass drawn only where the screen changed (as a real screen draws it, into the buffer it
/// showed before) looks as glass drawn whole: moving the pointer over it and away leaves it as
/// it was, and it never goes missing on the way.
#[test]
#[cfg(feature = "glass")]
fn glass_drawn_only_where_the_screen_changed_stays_as_drawn_whole() {
    let wall = wallpaper("glass-damage", |x, y| {
        [(x / 3 % 256) as u8, (y / 3 % 256) as u8, 200]
    });
    let agentwm = Agentwm::start_with_env(
        "glass-damage",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n",
            wall.display()
        ),
        &[("AGENTWM_HEADLESS_DAMAGE", "1")],
    );
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    agentwm.send(Request::DebugControls {
        output: None,
        dark: false,
        off: false,
    });
    let blue = |c: [u8; 3]| c[2] > 200 && c[0] < 120 && c[1] < 160;
    agentwm.wait_for(|s| blue(s.rgb(508, 294)), "the switch on");
    std::thread::sleep(Duration::from_millis(1500));
    let rest = agentwm.screenshot();
    keep_shot(&agentwm, "damage-rest");
    let differs = |a: &Image, b: &Image| {
        let off: Vec<(u32, u32)> = a
            .data
            .chunks_exact(4)
            .zip(b.data.chunks_exact(4))
            .enumerate()
            .filter(|(_, (p, q))| (0..3).any(|i| p[i].abs_diff(q[i]) > 24))
            .map(|(i, _)| (i as u32 % a.width, i as u32 / a.width))
            .collect();
        let corner = |f: fn(u32, u32) -> u32, x: bool| {
            off.iter().map(|p| if x { p.0 } else { p.1 }).reduce(f)
        };
        (
            off.len(),
            [
                corner(u32::min, true),
                corner(u32::max, true),
                corner(u32::min, false),
                corner(u32::max, false),
            ],
        )
    };
    for (i, (x, y)) in [
        (470.0, 260.0),
        (508.0, 294.0),
        (540.0, 330.0),
        (561.0, 349.0),
        (640.0, 407.0),
        (700.0, 380.0),
    ]
    .into_iter()
    .enumerate()
    {
        agentwm.send(Request::PointerMotion { x, y });
        std::thread::sleep(Duration::from_millis(60));
        let shot = agentwm.screenshot();
        keep_shot(&agentwm, &format!("damage-{i}"));
        assert!(blue(shot.rgb(508, 294)), "the switch is there at step {i}");
    }
    agentwm.send(Request::PointerMotion { x: 5.0, y: 5.0 });
    std::thread::sleep(Duration::from_millis(2500));
    let after = agentwm.screenshot();
    keep_shot(&agentwm, "damage-after");
    let (n, at) = differs(&rest, &after);
    assert!(n < 50, "{n} pixels are not as they were, in x, y {at:?}");
}

/// Glass held and pulled into its neighbour melts into it, and comes apart again when it is
/// pulled back or let go, as on the kit's site.
#[test]
#[cfg(feature = "glass")]
fn held_glass_melts_into_its_neighbour_and_comes_apart_again() {
    const WALL: [u8; 3] = [200, 202, 210];
    let wall = wallpaper("shell-melt", |_, _| WALL);
    let agentwm = Agentwm::start(
        "shell-melt",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == WALL, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!(
        "spawn {SHELL} --gallery group 100,100 --log {}",
        log.display()
    ));
    // Between the Archive/Report group (ends at 356.4) and Snooze (begins at 364.4).
    let gap = |s: &Image| s.rgb(360, 121);
    agentwm.wait_for(|s| s.rgb(385, 121) != WALL, "the group");
    std::thread::sleep(Duration::from_millis(1500));
    let rest = agentwm.screenshot();
    keep_shot(&agentwm, "melt-rest");
    assert_eq!(gap(&rest), WALL, "apart at rest");
    let drag = |from: f64, to: f64| {
        for i in 0..=20 {
            let x = from + (to - from) * i as f64 / 20.0;
            agentwm.send(Request::PointerMotion { x, y: 121.0 });
            std::thread::sleep(Duration::from_millis(16));
        }
        std::thread::sleep(Duration::from_millis(600));
    };
    agentwm.send(Request::PointerMotion { x: 385.0, y: 121.0 });
    std::thread::sleep(Duration::from_millis(300));
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: true,
    });
    drag(385.0, 330.0);
    let held = agentwm.screenshot();
    keep_shot(&agentwm, "melt-held");
    assert_ne!(gap(&held), WALL, "melted while pulled in");
    drag(330.0, 485.0);
    let back = agentwm.screenshot();
    keep_shot(&agentwm, "melt-back");
    // Still held, Snooze is swollen and opens its word, so the two nearly touch in the middle: the
    // wallpaper shows between them a little above it, where a bridge would fill the gap.
    assert!(
        (350..370).any(|x| back.rgb(x, 113)[0] < 225),
        "apart once pulled the other way: {:?}",
        (350..370).map(|x| back.rgb(x, 113)).collect::<Vec<_>>()
    );
    drag(485.0, 330.0);
    agentwm.send(Request::PointerButton {
        button: 272,
        pressed: false,
    });
    std::thread::sleep(Duration::from_millis(1500));
    let gone = agentwm.screenshot();
    keep_shot(&agentwm, "melt-let-go");
    assert_eq!(gap(&gone), WALL, "apart once let go");
}

/// When what lies behind a program's glass turns from light to dark, the glass fades from white
/// to black over a few frames rather than in one.
#[test]
#[cfg(feature = "glass")]
fn glass_fades_between_light_and_dark_as_what_is_behind_turns() {
    const LIGHT: [u8; 3] = [230, 230, 235];
    const DARK: [u8; 3] = [30, 30, 36];
    let light = wallpaper("tone-light", |_, _| LIGHT);
    let dark = wallpaper("tone-dark", |_, _| DARK);
    let config = |wall: &Path| {
        format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        )
    };
    let agentwm = Agentwm::start_with_env("glass-tone", &config(&light), NO_ISLAND);
    agentwm.wait_for(|s| s.rgb(5, 5) == LIGHT, "the light wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    agentwm.action(&format!("spawn {SHELL} --clock"));
    // The island's glass, beside its text.
    let at = (604, 26);
    agentwm.wait_for(
        |s| s.rgb(at.0, at.1)[0] > 200,
        "white glass on the light page",
    );
    std::thread::sleep(Duration::from_millis(800));
    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config(&dark)).unwrap();
    let mut seen = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        let c = agentwm.screenshot().rgb(at.0, at.1)[0];
        seen.push(c);
        if c < 50 && seen.len() > 3 {
            break;
        }
    }
    assert!(
        seen.last().is_some_and(|c| *c < 50),
        "black glass at last: {seen:?}"
    );
    // White glass over the dark page first shows it through its tint (about 90); once agentwm
    // sees the page is dark, the glass goes on toward black (about 60, then darker) through the
    // shades between, not in one step.
    let between = seen.iter().filter(|c| (63..=84).contains(*c)).count();
    assert!(between >= 3, "a fade, not a jump: {seen:?}");
}

/// Two glasses of one program on pages of different lightness both take the theme's tone (dark
/// by default), and the program colours what it draws on both by it: light text on both.
#[test]
#[cfg(feature = "glass")]
fn every_glass_of_a_program_takes_the_themes_tone_whatever_its_page() {
    const DARK: [u8; 3] = [30, 30, 36];
    const LIGHT: [u8; 3] = [230, 230, 235];
    let wall = wallpaper("lens-tone", |x, _| if x < 286 { DARK } else { LIGHT });
    let agentwm = Agentwm::start(
        "lens-tone",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == DARK, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery cards 100,100"));
    // "Istanbul" on the weather card over the dark half, "Design review" on the calendar card
    // over the light half.
    let count =
        |s: &Image, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>, f: fn([u8; 3]) -> bool| {
            xs.flat_map(|x| ys.clone().map(move |y| (x, y)))
                .filter(|&(x, y)| f(s.rgb(x, y)))
                .count()
        };
    let light_text = |s: &Image| count(s, 117..170, 117..137, |c| c[0] > 220);
    let light_text_right = |s: &Image| count(s, 331..420, 182..197, |c| c[0] > 220);
    agentwm.wait_for(
        |s| light_text(s) > 20 && light_text_right(s) > 20,
        "light text on both cards, over the dark page and over the light one",
    );
    keep_shot(&agentwm, "lens-tone");
}

/// When the page behind a program's glasses turns dark, the glasses do not turn: in the light
/// appearance both cards stay light glass, only nudged a little toward the dark page.
#[test]
#[cfg(feature = "glass")]
fn a_page_turning_dark_does_not_turn_a_programs_glasses() {
    const LIGHT: [u8; 3] = [230, 230, 235];
    const GREY: [u8; 3] = [118, 118, 118];
    const DARK: [u8; 3] = [30, 30, 36];
    let light = wallpaper("together-light", |_, _| LIGHT);
    let dark = wallpaper("together-dark", |x, _| if x < 286 { GREY } else { DARK });
    let config = |wall: &Path| {
        format!(
            "[theme]\nappearance = \"light\"\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n\
             [animations]\nenabled = false\n",
            wall.display()
        )
    };
    let agentwm = Agentwm::start("glass-together", &config(&light));
    agentwm.wait_for(|s| s.rgb(5, 5) == LIGHT, "the light wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery cards 100,100"));
    let (left, right) = ((250, 230), (530, 250));
    agentwm.wait_for(
        |s| s.rgb(left.0, left.1)[0] > 220 && s.rgb(right.0, right.1)[0] > 220,
        "white cards on the light page",
    );
    std::thread::sleep(Duration::from_millis(800));
    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config(&dark)).unwrap();
    agentwm.wait_for(|s| s.rgb(5, 715) == GREY, "the dark wallpaper");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let shot = agentwm.screenshot();
        for at in [left, right] {
            let c = shot.rgb(at.0, at.1)[0];
            assert!(
                c > 150,
                "a card turned dark over the dark page: {c} at {at:?}"
            );
        }
    }
    keep_shot(&agentwm, "together");
}

/// Text on glass follows the appearance when the config changes it: dark text on light glass,
/// then white text on dark glass, over the same light page.
#[test]
#[cfg(feature = "glass")]
fn text_on_glass_follows_the_appearance() {
    const LIGHT: [u8; 3] = [230, 230, 235];
    let wall = wallpaper("text-fade-light", |_, _| LIGHT);
    let config = |appearance: &str| {
        format!(
            "[theme]\nappearance = \"{appearance}\"\n[background]\nimage = \"{}\"\n\
             fit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        )
    };
    let agentwm = Agentwm::start("text-fade", &config("light"));
    agentwm.wait_for(|s| s.rgb(5, 5) == LIGHT, "the light wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 600.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery cards 100,100"));
    // The darkest and lightest of "13" on the calendar card.
    let text = |s: &Image| {
        let cells: Vec<u8> = (500..530)
            .flat_map(|x| (122..152).map(move |y| (x, y)))
            .map(|(x, y)| s.rgb(x, y)[0])
            .collect();
        (*cells.iter().min().unwrap(), *cells.iter().max().unwrap())
    };
    agentwm.wait_for(|s| text(s).0 < 60, "dark text on white glass");
    std::thread::sleep(Duration::from_millis(800));
    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config("dark")).unwrap();
    let mut seen = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        let (lo, hi) = text(&agentwm.screenshot());
        seen.push((lo, hi));
        if hi > 215 && (60..130).contains(&lo) && seen.len() > 5 {
            break;
        }
    }
    let (lo, hi) = *seen.last().unwrap();
    assert!(
        hi > 215 && (60..130).contains(&lo),
        "white text on dark glass at the end: {seen:?}"
    );
}

/// Resting glass is not copied again, nor read, while only a region far from it changes; with
/// a window changing under it, it is copied as often as it is drawn but read at most every
/// 100 ms.
#[test]
#[cfg(feature = "glass")]
fn resting_glass_is_copied_only_when_what_is_under_it_changes() {
    let dir = std::env::temp_dir().join(format!("agentwm-glass-copies-{}", std::process::id()));
    let agentwm = glass_cost_agentwm("glass-copies", &dir, true, false);
    std::thread::sleep(Duration::from_millis(2500));
    let (c0, copies0, reads0) = glass_counts(&dir).expect("no trace");
    std::thread::sleep(Duration::from_millis(1000));
    let (c1, copies1, reads1) = glass_counts(&dir).expect("no trace");
    eprintln!(
        "far away: {} frames, {} copies, {} reads",
        c1 - c0,
        copies1 - copies0,
        reads1 - reads0
    );
    assert!(
        c1 - c0 > 60,
        "the moving window drew only {} frames",
        c1 - c0
    );
    assert_eq!(copies1, copies0, "resting glass was copied again");
    assert_eq!(reads1, reads0, "resting glass was read again");
    // Now the moving window alone, under the glass.
    agentwm.action("set-layout monocle");
    std::thread::sleep(Duration::from_millis(1500));
    let (c0, copies0, reads0) = glass_counts(&dir).unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    let (c1, copies1, reads1) = glass_counts(&dir).unwrap();
    eprintln!(
        "under it: {} frames, {} copies, {} reads",
        c1 - c0,
        copies1 - copies0,
        reads1 - reads0
    );
    // Copied each time the window under it drew anew (as often as a loaded machine lets it).
    assert!(copies1 - copies0 >= 20, "not copied as it changed");
    assert!(reads1 > reads0, "never read what changed under it");
    assert!(
        reads1 - reads0 <= 12,
        "{} reads in a second",
        reads1 - reads0
    );
    let _ = std::fs::remove_dir_all(&dir);
}
