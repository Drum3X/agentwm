//! Theme, appearance and tint.

use std::path::Path;
use std::time::Duration;

use agentwm_ipc::Request;

use crate::measure::{mean_luma, theme_alttab_tile, theme_page_tiles, wallpaper};
use crate::support::{Agentwm, Image, PATIENCE, SHELL, side_by_side, wait_for};

/// The glass over one plain colour with a `[theme]` of its own: a shell gallery of buttons, then
/// Alt-Tab held open over two windows of the same colour. Saved under
/// target/karsilastirma/l6/tint/ as `NAME-buttons.png` and `NAME-alttab.png`.
#[cfg(feature = "glass")]
fn tint_shots(name: &str, wall: [u8; 3], theme: &str) -> (Image, Image) {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/karsilastirma/l6/tint");
    std::fs::create_dir_all(&out).unwrap();
    let file = wallpaper(&format!("tint-{name}"), |_, _| wall);
    let agentwm = Agentwm::start(
        &format!("tint-{name}"),
        &format!(
            "[theme]\n{theme}\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n\
             [animations]\nenabled = false\n[input.keyboard]\nlayout = \"us\"\n\
             [decoration.shadow]\noff = true\n",
            file.display()
        ),
    );
    agentwm.wait_for(|s| s.rgb(5, 5) == wall, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery buttons 100,100"));
    agentwm.wait_for(|s| s.rgb(160, 130) != wall, "the buttons");
    // Long past the probe's easing.
    std::thread::sleep(Duration::from_millis(2500));
    let buttons = agentwm.screenshot();
    std::fs::copy(
        agentwm.dir.join("shot.png"),
        out.join(format!("{name}-buttons.png")),
    )
    .unwrap();
    let hex = format!("{:02x}{:02x}{:02x}", wall[0], wall[1], wall[2]);
    for app in ["one", "two"] {
        agentwm.spawn_client(app, &hex);
        agentwm.wait_for_window(app);
    }
    std::thread::sleep(Duration::from_millis(1000));
    agentwm.key(ALT, true);
    agentwm.key(TAB, true);
    agentwm.key(TAB, false);
    std::thread::sleep(Duration::from_millis(2500));
    let alttab = agentwm.screenshot();
    std::fs::copy(
        agentwm.dir.join("shot.png"),
        out.join(format!("{name}-alttab.png")),
    )
    .unwrap();
    agentwm.key(ALT, false);
    (buttons, alttab)
}

/// The glass's tint comes from `[theme] glass_tint`, and leans, faintly, toward the colour
/// behind it (`background_tint`, 0 = off), as macOS's wallpaper tinting does.
#[test]
#[cfg(feature = "glass")]
fn the_glass_takes_the_theme_tint_and_a_faint_hint_of_what_is_behind_it() {
    let walls = [
        ("red", [200u8, 40, 40]),
        ("blue", [40, 60, 200]),
        ("green", [40, 170, 70]),
        ("grey", [128, 128, 128]),
    ];
    // Per-pixel: the largest difference in any channel, and the mean difference of each channel.
    let compare = |a: &Image, b: &Image, area: (u32, u32, u32, u32)| {
        let (x0, y0, x1, y1) = area;
        let mut most = 0u8;
        let mut sum = [0i64; 3];
        let mut n = 0i64;
        for y in y0..y1 {
            for x in x0..x1 {
                let (p, q) = (a.rgb(x, y), b.rgb(x, y));
                for i in 0..3 {
                    most = most.max(p[i].abs_diff(q[i]));
                    sum[i] += p[i] as i64 - q[i] as i64;
                }
                n += 1;
            }
        }
        (most, sum.map(|s| s as f64 / n as f64))
    };
    let buttons_area = (100, 100, 400, 180);
    let alttab_area = (560, 300, 720, 320);
    let grey = walls[3].1;
    let mut scenes = Vec::new();
    for (name, wall) in walls {
        for (scene, theme) in [
            ("blue-NAME", "glass_tint = \"blue\""),
            (
                "blue-NAME-strength0",
                "glass_tint = \"blue\"\nbackground_tint = 0",
            ),
            ("pink-NAME", "glass_tint = \"pink\""),
        ] {
            scenes.push((scene.replace("NAME", name), wall, theme));
        }
    }
    for (scene, theme) in [
        (
            "theme-blue",
            "glass_tint = \"blue\"\nglass_tint_amount = 0.2",
        ),
        (
            "theme-pink",
            "glass_tint = \"pink\"\nglass_tint_amount = 0.2",
        ),
    ] {
        scenes.push((scene.to_string(), grey, theme));
    }
    let shots = side_by_side(4, &scenes, |(name, wall, theme)| {
        tint_shots(name, *wall, theme)
    });
    let mut hint = Vec::new();
    for ((name, _), shots) in walls.iter().zip(shots.chunks(3)) {
        let (on, off) = (&shots[0], &shots[1]);
        let b = compare(&on.0, &off.0, buttons_area);
        let t = compare(&on.1, &off.1, alttab_area);
        eprintln!("{name}: buttons {b:?}, alt-tab {t:?}");
        hint.push((*name, b, t));
    }
    for (name, (most, _), (most_t, _)) in &hint {
        // A hint: at most a few levels, never a colour change.
        assert!(*most <= 16, "{name}: the buttons moved by {most}");
        assert!(*most_t <= 16, "{name}: Alt-Tab moved by {most_t}");
    }
    let mean = |name: &str| hint.iter().find(|h| h.0 == name).unwrap().1.1;
    let (red, blue) = (mean("red"), mean("blue"));
    assert!(
        red[0] - red[2] > blue[0] - blue[2],
        "over red the glass leans redder than over blue: {red:?} {blue:?}"
    );
    // The theme's colour: blue and pink glass over the same grey differ.
    let (blue_glass, pink_glass) = (&shots[12], &shots[13]);
    let (most, d) = compare(&blue_glass.0, &pink_glass.0, buttons_area);
    eprintln!("blue - pink over grey: {most} {d:?}");
    assert!(
        d[2] > 0.3 && d[0] < -0.3,
        "blue glass is bluer, pink redder: {d:?}"
    );

    // Saving another tint in the config applies it live.
    let file = wallpaper("tint-reload", |_, _| grey);
    let config = |tint: &str| {
        format!(
            "[theme]\nglass_tint = \"{tint}\"\nglass_tint_amount = 0.2\n[background]\n\
             image = \"{}\"\nfit = \"stretch\"\n[animations]\nenabled = false\n",
            file.display()
        )
    };
    let agentwm = Agentwm::start("tint-reload", &config("blue"));
    agentwm.wait_for(|s| s.rgb(5, 5) == grey, "the wallpaper");
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    agentwm.action(&format!("spawn {SHELL} --gallery buttons 100,100"));
    agentwm.wait_for(|s| s.rgb(160, 130) != grey, "the buttons");
    std::thread::sleep(Duration::from_millis(1500));
    let before = agentwm.screenshot();
    std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config("pink")).unwrap();
    agentwm.wait_for(
        |s| compare(s, &before, buttons_area).1[0] > 0.3,
        "the glass turning pink after the config was saved",
    );
}

/// agentwm tells the shell its theme (agentwm-glass-v1 version 2) when the shell makes its
/// glass, and again with a newer serial each time the config changes the appearance.
#[test]
#[cfg(feature = "glass")]
fn the_shell_is_told_the_theme_on_bind_and_on_every_reload() {
    let config =
        |a: &str| format!("[theme]\nappearance = \"{a}\"\n[animations]\nenabled = false\n");
    let agentwm = Agentwm::start("theme-event", &config("dark"));
    let log = agentwm.dir.join("shell.log");
    agentwm.action(&format!(
        "spawn {SHELL} --gallery buttons 100,100 --log {}",
        log.display()
    ));
    let themes = || -> Vec<(u32, bool)> {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let rest = l.strip_prefix("theme ")?;
                let (serial, light) = rest.split_once(" light=")?;
                Some((serial.parse().ok()?, light == "true"))
            })
            .collect()
    };
    let first = wait_for(PATIENCE, || themes().first().copied())
        .expect("the shell was never told the theme");
    assert!(!first.1, "dark appearance: {first:?}");
    for (n, a) in [(2, "light"), (3, "dark"), (4, "light")] {
        std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config(a)).unwrap();
        let got = wait_for(PATIENCE, || {
            let t = themes();
            (t.len() >= n).then_some(t)
        })
        .unwrap_or_else(|| panic!("no theme after saving {a}: {:?}", themes()));
        let last = got[n - 1];
        assert_eq!(last.1, a == "light", "{got:?}");
        assert!(
            got.windows(2).all(|w| w[1].0 > w[0].0),
            "serials grow: {got:?}"
        );
    }
    // Its text follows: the frames drawn after the last reload are drawn for light glass.
    wait_for(PATIENCE, || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .last()
            .filter(|l| l.contains("dark=false"))
            .map(|_| ())
    })
    .expect("the shell kept drawing for dark glass");
}

/// The appearance alone picks light or dark: for each page, the dark appearance comes out
/// darker than the light one over a white page and over a black one alike, and each moves
/// only a little between them where the glass covers the page.
#[cfg(feature = "glass")]
fn theme_assert_order(name: &str, dark: &[(u32, u32, Vec<u8>)], light: &[(u32, u32, Vec<u8>)]) {
    for (i, (d, l)) in dark.iter().zip(light).enumerate() {
        let (d, l) = (mean_luma(d), mean_luma(l));
        eprintln!("{name} background {i}: dark {d:.1} light {l:.1}");
        assert!(
            d + 0.5 < l,
            "{name} background {i}: dark {d:.1} is not darker than light {l:.1}"
        );
    }
}

/// The darkest and lightest luma in `[x, y, w, h]` of a tile.
#[cfg(feature = "glass")]
fn theme_extremes(tile: &(u32, u32, Vec<u8>), [x, y, w, h]: [u32; 4]) -> (f64, f64) {
    let (mut lo, mut hi) = (255.0f64, 0.0f64);
    for j in y..y + h {
        for i in x..x + w {
            let k = ((j * tile.0 + i) * 3) as usize;
            let p = &tile.2[k..k + 3];
            let l = 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
            lo = lo.min(l);
            hi = hi.max(l);
        }
    }
    (lo, hi)
}

/// Words straight on the page (the slide page's clock) and on clear glass (the frost 0 button)
/// take their ink from the page: dark on a white page in the dark appearance, light on a black
/// page in the light one. (Frosted glass keeping the appearance is the next test's.)
#[test]
#[cfg(feature = "glass")]
fn text_on_the_page_and_on_clear_glass_follows_the_page() {
    // In the halved tiles of `theme_page_tiles`: the clock "00:SS", and the "0" button's label.
    let clock = [18, 70, 100, 34];
    let label = [44, 81, 12, 10];
    for (page, region) in [("slide", clock), ("buttons", label)] {
        let dark = theme_page_tiles(page, "dark", &["white"]);
        let (lo, _) = theme_extremes(&dark[0], region);
        eprintln!("{page} dark over white: darkest {lo:.0}");
        assert!(lo < 90.0, "{page}: no dark ink on a white page ({lo:.0})");
        let light = theme_page_tiles(page, "light", &["black"]);
        let (_, hi) = theme_extremes(&light[0], region);
        eprintln!("{page} light over black: lightest {hi:.0}");
        assert!(hi > 170.0, "{page}: no light ink on a black page ({hi:.0})");
    }
}

/// A few pages and Alt-Tab over a white and a black page, in both appearances.
#[test]
#[cfg(feature = "glass")]
fn the_appearance_not_the_page_picks_light_or_dark() {
    let bgs = ["white", "black"];
    let pages = ["buttons", "cards", "controls", "island"];
    let scenes: Vec<_> = pages
        .into_iter()
        .flat_map(|page| [(page, "dark"), (page, "light")])
        .collect();
    let tiles = side_by_side(4, &scenes, |(page, look)| {
        theme_page_tiles(page, look, &bgs)
    });
    for (page, both) in pages.iter().zip(tiles.chunks(2)) {
        theme_assert_order(page, &both[0], &both[1]);
    }
    let scenes: Vec<_> = bgs
        .into_iter()
        .flat_map(|bg| [("dark", bg), ("light", bg)])
        .collect();
    let tiles = side_by_side(4, &scenes, |(look, bg)| vec![theme_alttab_tile(look, bg)]);
    for (bg, both) in bgs.iter().zip(tiles.chunks(2)) {
        theme_assert_order(&format!("alt-tab {bg}"), &both[0], &both[1]);
    }
}

/// Light cards that open over a white page read that page: their glass is near white, not the
/// grey of a read taken before the page was under them and never taken again.
#[test]
#[cfg(feature = "glass")]
fn glass_reads_the_page_it_opens_over() {
    let tile = theme_page_tiles("cards", "light", &["white"]).remove(0);
    let at = |x: u32, y: u32| {
        let i = ((y * tile.0 + x) * 3) as usize;
        [tile.2[i], tile.2[i + 1], tile.2[i + 2]]
    };
    for (x, y) in [(200, 112), (80, 112), (160, 40)] {
        let p = at(x, y);
        assert!(p.iter().all(|&c| c >= 245), "card at {x},{y} is {p:?}");
    }
}
