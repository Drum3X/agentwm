//! Helpers that measure screenshots and frames.

use std::path::Path;

use agentwm_ipc::{Reply, Request};

use crate::support::{Agentwm, CLIENT, Image, PATIENCE, SHELL, wait_for};

pub(crate) fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

pub(crate) fn reddish([r, g, b]: [u8; 3]) -> bool {
    r > 100 && g < 80 && b < 80
}

/// A binary PPM picture: width, height and RGB rows.
pub(crate) fn read_ppm(path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    let bytes = std::fs::read(path).ok()?;
    let mut fields = Vec::new();
    let mut at = 0;
    while fields.len() < 4 {
        while bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        while !bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        fields.push(String::from_utf8_lossy(&bytes[start..at]).to_string());
    }
    let (w, h): (usize, usize) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    let data = bytes.get(at + 1..at + 1 + w * h * 3)?.to_vec();
    Some((w, h, data))
}

pub(crate) fn wallpaper(name: &str, colour: impl Fn(u32, u32) -> [u8; 3]) -> std::path::PathBuf {
    let (w, h) = (1280u32, 720u32);
    let path = std::env::temp_dir().join(format!("agentwm-{name}-{}.png", std::process::id()));
    let file = std::fs::File::create(&path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut data = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            data.extend_from_slice(&colour(x, y));
        }
    }
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&data)
        .unwrap();
    path
}

#[cfg(feature = "glass")]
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
#[cfg(feature = "glass")]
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
#[cfg(feature = "glass")]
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

#[cfg(feature = "glass")]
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

#[cfg(feature = "glass")]
pub(crate) fn mean_luma(tile: &(u32, u32, Vec<u8>)) -> f64 {
    let px = tile.2.chunks(3);
    let n = px.len() as f64;
    px.map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64)
        .sum::<f64>()
        / n
}

/// One gallery page (or the clock island, "island") in `appearance` over each background, the
/// wallpaper changed by saving the config, so the shell stays the same one.
#[cfg(feature = "glass")]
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
#[cfg(feature = "glass")]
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

/// How many red pixels lie in the band at the top of the screen where the island is.
pub(crate) fn island_red(shot: &Image) -> usize {
    let mut n = 0;
    for y in 8..48 {
        for x in 300..980 {
            n += usize::from(reddish(shot.rgb(x, y)));
        }
    }
    n
}
