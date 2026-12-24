//! Helpers only the glass tests use: the shell and its island page, theme pages, glass counts.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentwm_ipc::{Reply, Request};

use crate::measure::{close, wallpaper};
use crate::support::{Agentwm, CLIENT, Image, PATIENCE, wait_for};

pub(crate) const GLASS_CLIENT: &str = env!("CARGO_BIN_EXE_agentwm-glass-client");

pub(crate) const SHELL: &str = env!("CARGO_BIN_EXE_agentwm-shell");

/// The backgrounds of the theme grids and tests: `theme_background` and `piece_background`.
pub(crate) const THEME_BACKGROUNDS: &[&str] =
    &["white", "lightgrey", "darkgrey", "black", "colourful"];

fn theme_background(name: &str, x: u32, y: u32) -> [u8; 3] {
    match name {
        "white" => [255; 3],
        "lightgrey" => [200; 3],
        "darkgrey" => [64; 3],
        "black" => [0; 3],
        _ => {
            // Hues across, lighter downward: every colour, light and dark parts.
            let h = x as f32 / 1280.0 * 6.0;
            let c = |o: f32| {
                let d = ((h - o).rem_euclid(6.0) - 3.0).abs();
                (d - 1.0).clamp(0.0, 1.0)
            };
            let l = 0.35 + 0.6 * y as f32 / 720.0;
            [c(0.0), c(2.0), c(4.0)].map(|v| ((v * 0.8 + 0.2) * l * 255.0) as u8)
        }
    }
}

/// Two windows' colours standing for each background under Alt-Tab.
fn theme_windows(name: &str) -> [&'static str; 2] {
    match name {
        "white" => ["ffffff", "ffffff"],
        "lightgrey" => ["c8c8c8", "c8c8c8"],
        "darkgrey" => ["404040", "404040"],
        "black" => ["000000", "000000"],
        _ => ["e0409a", "30a0e0"],
    }
}

/// A part of `img`, `[x, y, w, h]`, halved.
pub(crate) fn theme_crop(img: &Image, [x, y, w, h]: [u32; 4]) -> (u32, u32, Vec<u8>) {
    let (ow, oh) = (w / 2, h / 2);
    let mut out = Vec::with_capacity((ow * oh * 3) as usize);
    for j in 0..oh {
        for i in 0..ow {
            let mut sum = [0u32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = img.rgb(x + 2 * i + dx, y + 2 * j + dy);
                for k in 0..3 {
                    sum[k] += p[k] as u32;
                }
            }
            out.extend(sum.map(|s| (s / 4) as u8));
        }
    }
    (ow, oh, out)
}

pub(crate) fn theme_write_png(path: &Path, w: u32, h: u32, rgb: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(rgb)
        .unwrap();
}

/// Rows of equal tiles, side by side, into one picture.
pub(crate) fn theme_grid(path: &Path, rows: &[Vec<(u32, u32, Vec<u8>)>]) {
    let (tw, th) = (rows[0][0].0, rows[0][0].1);
    let cols = rows.iter().map(Vec::len).max().unwrap() as u32;
    let gap = 4;
    let (w, h) = (cols * (tw + gap), rows.len() as u32 * (th + gap));
    let mut out = vec![128u8; (w * h * 3) as usize];
    for (r, row) in rows.iter().enumerate() {
        for (c, (_, _, data)) in row.iter().enumerate() {
            for y in 0..th {
                let dst = (((r as u32 * (th + gap) + y) * w + c as u32 * (tw + gap)) * 3) as usize;
                let src = (y * tw * 3) as usize;
                out[dst..dst + (tw * 3) as usize]
                    .copy_from_slice(&data[src..src + (tw * 3) as usize]);
            }
        }
    }
    theme_write_png(path, w, h, &out);
}

/// The part `[x, y, w, h]` of `shot` as a tile.
pub(crate) fn piece_crop(shot: &Image, [x, y, w, h]: [u32; 4]) -> (u32, u32, Vec<u8>) {
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for j in y..y + h {
        for i in x..x + w {
            out.extend(shot.rgb(i, j));
        }
    }
    (w, h, out)
}

pub(crate) fn mean_luma(tile: &(u32, u32, Vec<u8>)) -> f64 {
    let px = tile.2.chunks(3);
    let n = px.len() as f64;
    px.map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64)
        .sum::<f64>()
        / n
}

/// One gallery page (or the clock island, "island") in `appearance` over each background, the
/// wallpaper changed by saving the config, so the shell stays the same one.
pub(crate) fn theme_page_tiles(
    page: &str,
    appearance: &str,
    backgrounds: &[&str],
) -> Vec<(u32, u32, Vec<u8>)> {
    let crop = if page == "island" {
        [340, 0, 600, 160]
    } else {
        [40, 40, 800, 520]
    };
    let config = |bg: &str| {
        let wall = wallpaper(&format!("theme-{page}-{appearance}-{bg}"), |x, y| {
            theme_background(bg, x, y)
        });
        format!(
            "[theme]\nappearance = \"{appearance}\"\n[background]\nimage = \"{}\"\n\
             fit = \"stretch\"\n[animations]\nenabled = false\n",
            wall.display()
        )
    };
    let agentwm = Agentwm::start(
        &format!("theme-{page}-{appearance}-{}", backgrounds.len()),
        &config(backgrounds[0]),
    );
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    if page == "island" {
        agentwm.action(&format!("spawn {SHELL} --clock"));
    } else {
        agentwm.action(&format!("spawn {SHELL} --gallery {page} 100,100"));
    }
    let mut tiles = Vec::new();
    for (i, bg) in backgrounds.iter().enumerate() {
        if i > 0 {
            std::fs::write(agentwm.dir.join("cfg/agentwm/config.toml"), config(bg)).unwrap();
        }
        let want = theme_background(bg, 5, 715);
        agentwm.wait_for(|s| close(s.rgb(5, 715), want), "the wallpaper");
        let shot = if page == "slide" {
            // Its clock runs, so it is never still: long past the probe's easing and the fade.
            agentwm.refreshes(150);
            agentwm.screenshot()
        } else {
            agentwm.still()
        };
        tiles.push(theme_crop(&shot, crop));
    }
    tiles
}

/// Alt-Tab held open over two windows of each background's colours, in `appearance`.
pub(crate) fn theme_alttab_tile(appearance: &str, bg: &str) -> (u32, u32, Vec<u8>) {
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    let agentwm = Agentwm::start(
        &format!("theme-alttab-{appearance}-{bg}"),
        &format!(
            "[theme]\nappearance = \"{appearance}\"\n[animations]\nenabled = false\n\
             [input.keyboard]\nlayout = \"us\"\n[decoration.shadow]\noff = true\n"
        ),
    );
    for (app, colour) in ["one", "two"].into_iter().zip(theme_windows(bg)) {
        agentwm.spawn_client(app, colour);
        agentwm.wait_for_window(app);
    }
    agentwm.still();
    agentwm.key(ALT, true);
    agentwm.key(TAB, true);
    agentwm.key(TAB, false);
    let tile = theme_crop(&agentwm.still(), [240, 200, 800, 320]);
    agentwm.key(ALT, false);
    tile
}

/// Breaks the config file (the error keeps the old settings and stays on the island); gives
/// the good text back, to fix it with.
pub(crate) fn island_error(agentwm: &Agentwm) -> String {
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    let good = std::fs::read_to_string(&cfg).unwrap();
    std::fs::write(&cfg, format!("{good}\n[layout]\nouter_gap = \"wide\"\n")).unwrap();
    good
}

/// An empty place for the frame trace of the scene `name`.
pub(crate) fn trace_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("agentwm-{name}-trace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// How many frames were drawn, by the trace in `dir`, a line each: a picture over IPC would
/// draw one itself.
pub(crate) fn frames_drawn(dir: &std::path::Path) -> usize {
    let text = std::fs::read_to_string(dir.join("glass-HEADLESS-1.txt"));
    text.unwrap_or_default().lines().count()
}

/// Touches the config file, so a short "reloaded" note comes and goes by itself.
pub(crate) fn island_note(agentwm: &Agentwm) {
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    let mut text = std::fs::read_to_string(&cfg).unwrap();
    text.push_str("\n# touched\n");
    std::fs::write(&cfg, text).unwrap();
}

/// A program sharing the screen from workspace 1, the user on workspace 2.
pub(crate) fn island_cast(agentwm: &Agentwm) {
    let log = agentwm.dir.join("cast.log");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id caster --color 808080 --cast {}",
        log.display()
    ));
    agentwm.wait_for_window("caster");
    wait_for(PATIENCE, || {
        matches!(agentwm.send(Request::Casts), Reply::Casts { casts } if !casts.is_empty())
            .then_some(())
    })
    .expect("the cast was never listed");
    agentwm.action("focus-workspace 2");
}

/// A wallpaper whose red counts x and green counts y (both wrapping at 256), so a pixel's
/// colour says where on the screen it came from.
pub(crate) fn coordinate_wallpaper(name: &str) -> std::path::PathBuf {
    wallpaper(name, |x, y| [(x % 256) as u8, (y % 256) as u8, 128])
}

pub(crate) fn keep_shot(agentwm: &Agentwm, name: &str) {
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        std::fs::copy(
            agentwm.dir.join("shot.png"),
            Path::new(&dir).join(format!("{name}.png")),
        )
        .unwrap();
    }
}

pub(crate) fn bench_glide(
    agentwm: &Agentwm,
    from: (f64, f64),
    to: (f64, f64),
    steps: u32,
    pause: u64,
) {
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        agentwm.send(Request::PointerMotion {
            x: from.0 + (to.0 - from.0) * t,
            y: from.1 + (to.1 - from.1) * t,
        });
        if pause > 0 {
            std::thread::sleep(Duration::from_millis(pause));
        }
    }
}

/// A click whose press and release reach the shell in different frames, so every run sees the
/// same press (both in one frame read as no press at all).
pub(crate) fn shots_click(agentwm: &Agentwm) {
    for pressed in [true, false] {
        agentwm.send(Request::PointerButton {
            button: 272,
            pressed,
        });
        agentwm.refreshes(6);
    }
}

/// A compositor over `bg` in `appearance`, with the caster's log in its directory.
pub(crate) fn piece_agentwm(
    name: &str,
    appearance: &str,
    bg: &str,
    extra: &str,
    env: &[(&str, &str)],
) -> Agentwm {
    let wall = wallpaper(&format!("{name}-wall"), |x, y| piece_background(bg, x, y));
    let config = format!(
        "[theme]\nappearance = \"{appearance}\"\n[background]\nimage = \"{}\"\nfit = \"stretch\"\n\
         [input.keyboard]\nlayout = \"us\"\n{extra}",
        wall.display()
    );
    let agentwm = Agentwm::start_with_env(name, &config, env);
    agentwm.send(Request::PointerMotion { x: 5.0, y: 700.0 });
    let want = piece_background(bg, 5, 715);
    agentwm.wait_for(|s| close(s.rgb(5, 715), want), "the wallpaper");
    agentwm
}

fn piece_background(name: &str, x: u32, y: u32) -> [u8; 3] {
    match name {
        "white" => [255; 3],
        "lightgrey" => [200; 3],
        "darkgrey" => [64; 3],
        "black" => [0; 3],
        hex if u32::from_str_radix(hex, 16).is_ok() => {
            let [_, rgb @ ..] = u32::from_str_radix(hex, 16).unwrap().to_be_bytes();
            rgb
        }
        _ => {
            let h = x as f32 / 1280.0 * 6.0;
            let c = |o: f32| {
                let d = ((h - o).rem_euclid(6.0) - 3.0).abs();
                (d - 1.0).clamp(0.0, 1.0)
            };
            let l = 0.35 + 0.5 * y as f32 / 720.0;
            [c(0.0), c(2.0), c(4.0)].map(|v| ((v * 0.8 + 0.2) * l * 255.0).min(255.0) as u8)
        }
    }
}

pub(crate) fn piece_ask(agentwm: &Agentwm, ticket: Option<u64>) -> Reply {
    agentwm.send(Request::UserDesktop {
        agent: "claude".into(),
        op: agentwm_ipc::UserOp::Action {
            action: "focus-workspace 3".into(),
        },
        reason: "the user asked me to tidy up".into(),
        ticket,
    })
}

pub(crate) fn user_tap(agentwm: &Agentwm, code: u32) {
    agentwm.key(code, true);
    agentwm.key(code, false);
}

/// The glass copies and probe reads the headless screen counted so far (`glass-*.txt` in the
/// trace directory): `(cycle, copies, reads)` of the last frame drawn.
pub(crate) fn glass_counts(dir: &Path) -> Option<(u64, u64, u64)> {
    let file = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("glass-"))?;
    let text = std::fs::read_to_string(file.path()).ok()?;
    let v: Vec<u64> = text
        .lines()
        .last()?
        .split(' ')
        .map(|w| w.parse().unwrap())
        .collect();
    Some((v[0], v[1], v[2]))
}

/// A compositor drawing only what changed at 144 Hz, tracing its glass, with an animating
/// window: alone, or with `far` the last of three in a dwindle layout (the bottom right
/// quarter, far from the top of the screen). The glass resting at the top is a config error
/// that stays, or with `cast` the screen shared by a program from workspace 2.
pub(crate) fn glass_cost_agentwm(name: &str, dir: &Path, far: bool, cast: bool) -> Agentwm {
    let _ = std::fs::remove_dir_all(dir);
    let agentwm = piece_agentwm(
        name,
        "dark",
        "colourful",
        "",
        &[
            ("AGENTWM_HEADLESS_DAMAGE", "1"),
            ("AGENTWM_HEADLESS_HZ", "144"),
            ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
        ],
    );
    if cast {
        agentwm.action("focus-workspace 2");
        let log = agentwm.dir.join("cast.log");
        agentwm.action(&format!(
            "spawn {CLIENT} --app-id caster --color 808080 --cast {}",
            log.display()
        ));
        agentwm.wait_for_window("caster");
        wait_for(PATIENCE, || {
            matches!(agentwm.send(Request::Casts), Reply::Casts { casts } if !casts.is_empty())
                .then_some(())
        })
        .expect("the cast was never listed");
        agentwm.action("focus-workspace 1");
    } else {
        drop(island_error(&agentwm));
    }
    if far {
        agentwm.action("set-layout dwindle");
        for (id, colour) in [("still-a", "e0e0e0"), ("still-b", "c0c0c0")] {
            agentwm.spawn_client(id, colour);
            agentwm.wait_for_window(id);
        }
    }
    agentwm.action(&format!("spawn {CLIENT} --app-id moving --animate"));
    agentwm.wait_for_window("moving");
    agentwm
}

/// The shell's gallery Island page (`--gallery island 100,100`), and its log.
pub(crate) struct IslandPage {
    pub(crate) agentwm: Agentwm,
    pub(crate) log: PathBuf,
}

impl IslandPage {
    pub(crate) fn open(agentwm: Agentwm) -> IslandPage {
        let log = agentwm.dir.join("shell.log");
        agentwm.action(&format!(
            "spawn {SHELL} --gallery island 100,100 --log {}",
            log.display()
        ));
        let page = IslandPage { agentwm, log };
        wait_for(PATIENCE, || page.line()).expect("the island page never drew");
        page.until("the light under every glass", |p| {
            p.lines().iter().any(|l| {
                l.strip_prefix("light ")
                    .and_then(|l| l.split_once(" of "))
                    .is_some_and(|(known, of)| known == of)
            })
        });
        page
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    pub(crate) fn drawn(&self) -> usize {
        self.lines()
            .iter()
            .filter(|l| l.starts_with("drawn"))
            .count()
    }

    pub(crate) fn line(&self) -> Option<String> {
        self.lines()
            .into_iter()
            .rev()
            .find(|l| l.starts_with("island "))
    }

    /// The values of `key=` in the last line, as numbers.
    pub(crate) fn nums(line: &str, key: &str) -> Option<Vec<f32>> {
        line.split(' ')
            .find_map(|w| w.strip_prefix(&format!("{key}=")))
            .map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect())
    }

    pub(crate) fn now(&self, key: &str) -> Option<Vec<f32>> {
        Self::nums(&self.line()?, key)
    }

    pub(crate) fn said(&self) -> String {
        self.line()
            .and_then(|l| {
                l.split(' ')
                    .find_map(|w| w.strip_prefix("said="))
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }

    /// A rect `[x, y, w, h]` from the log on the screen.
    pub(crate) fn screen(&self, r: &[f32]) -> [f64; 4] {
        let o = self.now("origin").unwrap();
        [
            (r[0] - o[0] + 100.0) as f64,
            (r[1] - o[1] + 100.0) as f64,
            r[2] as f64,
            r[3] as f64,
        ]
    }

    /// The rect of glass `id`, or of islet or row `key=id:…`, on the screen.
    pub(crate) fn rect_of(&self, key: &str, id: u32) -> Option<[f64; 4]> {
        let line = self.line()?;
        let r: Vec<f32> = line.split(' ').find_map(|w| {
            let v = w.strip_prefix(&format!("{key}={id}:"))?;
            let v = v.rsplit(':').next()?;
            Some(v.split(',').filter_map(|x| x.parse().ok()).collect())
        })?;
        Some(self.screen(&r))
    }

    pub(crate) fn islet(&self, id: u32) -> Option<f32> {
        Self::part(&self.line()?, id)
    }

    pub(crate) fn part(line: &str, id: u32) -> Option<f32> {
        line.split(' ').find_map(|w| {
            let v = w.strip_prefix(&format!("islet={id}:"))?;
            v.split(':').next()?.parse().ok()
        })
    }

    pub(crate) fn body(&self) -> [f64; 4] {
        self.screen(&self.now("body").unwrap())
    }

    pub(crate) fn point(&self, at: (f64, f64)) {
        self.agentwm
            .send(Request::PointerMotion { x: at.0, y: at.1 });
    }

    pub(crate) fn click(&self, at: (f64, f64)) {
        self.point(at);
        self.agentwm.refreshes(9);
        for pressed in [true, false] {
            let before = self.drawn();
            self.agentwm.send(Request::PointerButton {
                button: 272,
                pressed,
            });
            // The frame after the one that may have been under way has seen it.
            self.until("a press drawn", |p| p.drawn() >= before + 2);
        }
    }

    pub(crate) fn click_glass(&self, id: u32) {
        let r = self
            .rect_of("glass", id)
            .unwrap_or_else(|| panic!("no glass {id}"));
        self.click(centre_of(r));
    }

    pub(crate) fn until(&self, what: &str, ok: impl Fn(&IslandPage) -> bool) {
        wait_for(PATIENCE, || ok(self).then_some(()))
            .unwrap_or_else(|| panic!("never: {what}; last: {:?}", self.line()));
    }

    /// Waits until nothing moves: the shell says its last frame ends every motion, and no
    /// other follows for a while.
    pub(crate) fn rest(&self) {
        let still = || {
            let lines = self.lines();
            let drawn: Vec<_> = lines.iter().filter(|l| l.starts_with("drawn")).collect();
            drawn
                .last()
                .is_some_and(|l| l.ends_with("moving=false"))
                .then_some(drawn.len())
        };
        wait_for(PATIENCE, || {
            let before = still()?;
            std::thread::sleep(Duration::from_millis(500));
            (still() == Some(before)).then_some(())
        })
        .expect("the island page never came to rest");
    }

    /// How far islet `id` was apart in each frame drawn since line `from` of the log (None:
    /// not there).
    pub(crate) fn parts(&self, from: usize, id: u32) -> Vec<Option<f32>> {
        self.lines()[from..]
            .iter()
            .filter(|l| l.starts_with("island "))
            .map(|l| Self::part(l, id))
            .collect()
    }
}

pub(crate) fn centre_of(r: [f64; 4]) -> (f64, f64) {
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}
