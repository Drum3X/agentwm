//! Secondary text on glass as rendered: key hints, a question's description, an error's body.

use agentwm_gfx::design::contrast;
use agentwm_gfx::theme::{Appearance, SECONDARY_DIM, Tokens, pick, shade};
use agentwm_gfx::tint::{Rgb, Tint, luma};
use agentwm_ipc::Request;

use crate::glass_support::{
    SHELL, THEME_BACKGROUNDS, island_error, piece_agentwm, piece_ask, piece_crop, shots_click,
    theme_grid, user_tap,
};
use crate::support::{Agentwm, Image, PATIENCE, side_by_side, wait_for};

const OFF: &str = "[animations]\nenabled = false\n";

/// Plain and vivid pages.
const PAGES: [&str; 7] = [
    "ffffff", "000000", "ffe000", "e01030", "1030ff", "00d040", "808080",
];

/// What a kind of secondary text is drawn with.
#[derive(Clone, Copy)]
enum Ink {
    Hint,
    LitHint,
    Dimmed,
}

/// A kind of secondary text: its name, its ink and boxes of its glass with no words in them.
type Kind = (&'static str, Ink, Vec<[u32; 4]>);

fn kinds(scene: &str) -> Vec<Kind> {
    let hint = |row: u32| {
        let y = 128 + 40 * row;
        [[780, y, 16, 15], [821, y, 8, 15]]
    };
    let menu = |row: u32| [200, 206 + 40 * row, 90, 15];
    let plain = || [0, 1, 3, 4].into_iter().flat_map(hint).collect();
    match scene {
        "question" => vec![
            ("hint", Ink::Hint, plain()),
            ("hint, hovered", Ink::LitHint, hint(2).to_vec()),
            (
                "description",
                Ink::Dimmed,
                vec![[710, 68, 110, 36], [448, 50, 6, 52]],
            ),
        ],
        "pressed" => vec![("hint, pressed", Ink::LitHint, hint(2).to_vec())],
        "error" => vec![("error", Ink::Dimmed, vec![[340, 50, 26, 76]])],
        "long error" => vec![("long error", Ink::Dimmed, vec![[340, 50, 26, 150]])],
        _ => vec![
            ("menu", Ink::Hint, vec![menu(0), menu(2)]),
            ("menu, hovered", Ink::LitHint, vec![menu(1)]),
        ],
    }
}

/// The pixel in `boxes` that `text` reads worst against.
fn worst(shot: &Image, boxes: &[[u32; 4]], text: Rgb) -> Rgb {
    boxes
        .iter()
        .flat_map(|&[x, y, w, h]| (y..y + h).flat_map(move |j| (x..x + w).map(move |i| (i, j))))
        .map(|(i, j)| shot.rgb(i, j).map(|c| c as f32 / 255.0))
        .min_by(|a, b| contrast(text, *a).total_cmp(&contrast(text, *b)))
        .unwrap()
}

fn shoot(scene: &str, look: &str, bg: &str) -> Image {
    let name = format!("sec-{}-{look}-{bg}", scene.replace(' ', "-"));
    let agentwm = piece_agentwm(&name, look, bg, OFF, &[]);
    let point = |x, y| agentwm.send(Request::PointerMotion { x, y });
    let before = agentwm.screenshot();
    // Below the resting island, where only what it opens to has words.
    let words = |shot: &Image| {
        let at = (60..150).flat_map(|y| (440..840).map(move |x| (x, y)));
        at.filter(|&(x, y)| shot.rgb(x, y)[1].abs_diff(before.rgb(x, y)[1]) > 60)
            .count()
            > 50
    };
    // The menu's second row carries the highlight, its first does not.
    let hovered = |shot: &Image| shot.rgb(205, 210)[1].abs_diff(shot.rgb(205, 250)[1]) > 10;
    match scene {
        "error" => drop(island_error(&agentwm)),
        "long error" => {
            let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
            let good = std::fs::read_to_string(&cfg).unwrap();
            let long = "wide ".repeat(200);
            let bad = format!("{good}\n[layout]\nouter_gap = \"{long}\"\n");
            std::fs::write(&cfg, bad).unwrap();
        }
        "menu" => {
            agentwm.action(&format!("spawn {SHELL} --gallery select 100,100"));
            let button = |shot: &Image| {
                let mut at = (120..240).map(|x| (x, 145));
                at.any(|(x, y)| shot.rgb(x, y)[1].abs_diff(before.rgb(x, y)[1]) > 60)
            };
            agentwm.wait_for(button, "the button to click");
            assert!(!hovered(&agentwm.still()), "no menu yet");
            point(160.0, 145.0);
            shots_click(&agentwm);
            agentwm.refreshes(20);
            point(220.0, 253.0);
        }
        _ => {
            drop(piece_ask(&agentwm, None));
            // The list has places once it is drawn.
            agentwm.screenshot();
            point(640.0, 215.0);
            // (A question ignores a press this early, so it stays up.)
            if scene == "pressed" {
                agentwm.send(Request::PointerButton {
                    button: 0x110,
                    pressed: true,
                });
            }
        }
    }
    // A program draws at its own pace, slowly on a busy machine: first what is asked for is
    // there, then it has opened and its glass has taken the page's tone.
    match scene {
        "menu" => agentwm.wait_for(hovered, "the menu with its row hovered"),
        _ => agentwm.wait_for(words, "the words on the island"),
    }
    agentwm.still()
}

/// Key hints (also on a hovered and a pressed row), a question's description and an error's
/// body keep 4.5:1 against the lightest or darkest glass beside them, in both appearances over
/// every page, and are paler than the main text. With `AGENTWM_SHOT_DIR` the pressed question
/// and the menu go there as a sheet each (rows: dark, light; columns: the pages).
#[test]
fn secondary_text_stays_readable_and_paler_on_glass_over_any_page() {
    let looks = [("dark", Tokens::DARK), ("light", Tokens::LIGHT)];
    let scenes: Vec<_> = ["question", "pressed", "error", "long error", "menu"]
        .into_iter()
        .flat_map(|s| looks.iter().map(move |l| (s, *l)))
        .flat_map(|(s, l)| THEME_BACKGROUNDS.iter().map(move |bg| (s, l, *bg)))
        .collect();
    let shots = side_by_side(5, &scenes, |(s, (look, _), bg)| shoot(s, look, bg));
    if let Ok(dir) = std::env::var("AGENTWM_SHOT_DIR") {
        let sheets = [
            ("pressed", "question", [432, 0, 416, 330]),
            ("menu", "menu", [90, 95, 276, 276]),
        ];
        for (scene, file, crop) in sheets {
            let of = scenes.iter().zip(&shots).filter(|(s, _)| s.0 == scene);
            let tiles: Vec<_> = of.map(|(_, shot)| piece_crop(shot, crop)).collect();
            let rows: Vec<_> = tiles.chunks(5).map(<[_]>::to_vec).collect();
            theme_grid(
                &std::path::Path::new(&dir).join(format!("{file}.png")),
                &rows,
            );
        }
    }
    let mut low = Vec::new();
    for ((scene, (look, t), bg), shot) in scenes.iter().zip(&shots) {
        for (kind, ink, boxes) in kinds(scene) {
            let under = worst(shot, &boxes, t.text);
            // In a program the page moves the inks a little toward its own side: the most
            // that takes from them. The compositor's own inks stay.
            let dark = match (*scene, t.appearance) {
                ("menu", Appearance::Dark) => 1.0 - shade(t.appearance, Some(1.0)),
                ("menu", Appearance::Light) => 1.0 - shade(t.appearance, Some(0.0)),
                (_, look) => look.dark(),
            };
            let text = pick(Tokens::LIGHT.text, Tokens::DARK.text, dark);
            let ink = match ink {
                Ink::Hint => pick(
                    Tokens::LIGHT.text_secondary,
                    Tokens::DARK.text_secondary,
                    dark,
                ),
                // Never stronger than the word beside it.
                Ink::LitHint if contrast(text, under) < contrast(t.text_secondary_lit, under) => {
                    text
                }
                Ink::LitHint => t.text_secondary_lit,
                Ink::Dimmed => {
                    std::array::from_fn(|i| under[i] + (t.text[i] - under[i]) * SECONDARY_DIM)
                }
            };
            let (main, own) = (contrast(text, under), contrast(ink, under));
            let tertiary = contrast(t.text_tertiary, under);
            let line = format!(
                "{look} {kind} on {bg}: {own:.2}, main {main:.2}, tertiary {tertiary:.2}, glass {:?}",
                under.map(|c| (c * 255.0).round() as u8)
            );
            eprintln!("{line}");
            if own < 4.5 || own > main || (own == main && kind != "menu, hovered") {
                low.push(line);
            }
        }
    }
    assert!(low.is_empty(), "{low:#?}");
}

/// The open island and Alt-Tab, over plain pages, are the theme's one panel glass as
/// `Material::over` works it out (so the shader and it agree), their words (the question's title,
/// description and hints, the picked row's too; the line under Alt-Tab's strip) read 4.5:1 on it, and it shows the page
/// a little: light glass is darker over black than over white, dark glass lighter over white.
#[test]
fn panels_are_one_glass_whose_text_reads_over_plain_and_vivid_pages() {
    let mut scenes = Vec::new();
    for scene in ["question", "alttab"] {
        for look in [Appearance::Dark, Appearance::Light] {
            scenes.extend(PAGES.map(|page| (scene, look, page)));
        }
    }
    let shots = side_by_side(4, &scenes, |&(scene, look, page)| {
        let name = match look {
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        };
        let extra = format!("{OFF}[decoration.shadow]\noff = true\n");
        let agentwm = piece_agentwm(
            &format!("one-{scene}-{name}-{page}"),
            name,
            page,
            &extra,
            &[],
        );
        if scene == "question" {
            drop(piece_ask(&agentwm, None));
            agentwm.screenshot();
            return agentwm.still();
        }
        for app in ["one", "two"] {
            agentwm.spawn_client(app, page);
            agentwm.wait_for_window(app);
        }
        agentwm.still();
        agentwm.key(56, true);
        user_tap(&agentwm, 15);
        // W: only this workspace's windows, which the line under the strip says.
        user_tap(&agentwm, 17);
        let shot = agentwm.still();
        agentwm.key(56, false);
        shot
    });
    let mut bad = Vec::new();
    let mut seen = std::collections::HashMap::new();
    for (&(scene, look, page), shot) in scenes.iter().zip(&shots) {
        let t = Tokens::of(look);
        let [_, rgb @ ..] = u32::from_str_radix(page, 16).unwrap().to_be_bytes();
        let behind = rgb.map(|c| c as f32 / 255.0);
        let hint = Tint {
            background: agentwm_config::BACKGROUND_TINT,
            ..Tint::default()
        };
        let want = t.panel.over(behind, hint.shift(Some(behind)), look.dark());
        // Glass with no words on it: beside them, and in the middle, where no rim light is.
        let (words, middle) = if scene == "question" {
            let beside = vec![[660, 26, 150, 14], [710, 68, 110, 36], [821, 208, 8, 95]];
            (beside, [640, 248, 100, 15])
        } else {
            (vec![[600, 436, 80, 4]], [562, 312, 36, 6])
        };
        let under = worst(shot, &words, t.text);
        let dimmed = std::array::from_fn(|i| under[i] + (t.text[i] - under[i]) * SECONDARY_DIM);
        let mut inks = vec![("text", t.text)];
        if scene == "question" {
            inks.extend([("hint", t.text_secondary), ("description", dimmed)]);
        }
        let mut inks: Vec<_> = inks.into_iter().map(|(w, ink)| (w, ink, under)).collect();
        if scene == "question" {
            // Bir kez is picked: its word and its hint are both in the text's colour.
            let row = worst(shot, &[[780, 168, 16, 15], [821, 168, 8, 15]], t.text);
            inks.push(("picked row", t.text, row));
        }
        let name = format!("{scene} {look:?} on {page}");
        for (what, ink, under) in inks {
            let c = contrast(ink, under);
            eprintln!("{name}: {what} {c:.2}");
            if c < 4.5 {
                bad.push(format!("{name}: {what} {c:.2}"));
            }
        }
        let got = worst(shot, &[middle], t.text);
        let level = |c: Rgb| c.map(|v| (v * 255.0).round() as i32);
        eprintln!("{name}: {:?}, by the theme {:?}", level(got), level(want));
        if (0..3).any(|i| (got[i] - want[i]).abs() > 5.0 / 255.0) {
            bad.push(format!("{name}: {:?}, not {:?}", level(got), level(want)));
        }
        seen.insert((scene, look == Appearance::Dark, page), luma(got));
    }
    for scene in ["question", "alttab"] {
        for dark in [true, false] {
            let [white, black] = ["ffffff", "000000"].map(|page| seen[&(scene, dark, page)]);
            if white < black + 0.1 {
                bad.push(format!(
                    "{scene} dark {dark}: {white} on white, {black} on black"
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The first hover paints the list's words once more, in the lit rows' ink; from then on the
/// highlight and that ink move from row to row, press and leave without painting.
#[test]
fn the_highlight_and_its_hints_ink_move_without_painting() {
    let dir = std::env::temp_dir().join(format!("agentwm-sec-paint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let trace = [
        ("AGENTWM_HEADLESS_DAMAGE", "1"),
        ("AGENTWM_HEADLESS_TRACE", dir.to_str().unwrap()),
    ];
    let agentwm = piece_agentwm("sec-paint", "dark", "black", "", &trace);
    drop(piece_ask(&agentwm, None));
    agentwm.still();
    let point = |y: f64| {
        agentwm.send(Request::PointerMotion { x: 640.0, y });
        agentwm.still()
    };
    // The paints so far, traced while the highlight the pointer left fades.
    let traced = || std::fs::read_to_string(dir.join("island.txt")).unwrap_or_default();
    let leave = || -> u64 {
        let before = traced().len();
        point(700.0);
        let text = wait_for(PATIENCE, || {
            Some(traced()).filter(|t| t.len() > before && t.ends_with('\n'))
        })
        .expect("the highlight never faded");
        let last = text.lines().last().unwrap();
        // (Column 9 of the trace: `backend/headless.rs`.)
        last.split(' ').nth(9).unwrap().parse().unwrap()
    };
    // The lightest pixel of row `row`'s number: its ink.
    let ink = |shot: &Image, row: u32| {
        let at = (128 + 40 * row..143 + 40 * row).flat_map(|y| (808..822).map(move |x| (x, y)));
        at.map(|(x, y)| shot.rgb(x, y)[0]).max().unwrap()
    };
    let first = point(215.0);
    let (lit, plain) = (ink(&first, 2), ink(&first, 3));
    assert!(lit > plain + 10, "row 2 lit {lit}, row 3 {plain}");
    let painted = leave();
    let moved = point(255.0);
    let (left, lit) = (ink(&moved, 2), ink(&moved, 3));
    assert!(lit > left + 10, "the ink went along: {left} {lit}");
    point(175.0);
    let back = point(215.0);
    let same = first.data.iter().zip(&back.data);
    assert!(
        same.into_iter().all(|(a, b)| a.abs_diff(*b) <= 1),
        "the same row looks as it did"
    );
    assert_eq!(leave(), painted, "moving the highlight painted");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Opens the gallery's popover or dialog and gives its screenshot once the glass in `beside` has
/// settled (the dialog's caret blinks, so the whole screen never does).
fn open_card(agentwm: &Agentwm, card: &str, beside: [u32; 4]) -> Image {
    let before = piece_crop(&agentwm.screenshot(), beside).2;
    agentwm.action(&format!("spawn {SHELL} --gallery {card} 100,100"));
    let changed = |shot: &Image, [x, y, w, h]: [u32; 4]| {
        let mut at = (x..x + w).flat_map(|i| (y..y + h).map(move |j| (i, j)));
        let first = shot.rgb(x, y)[1];
        at.any(|(i, j)| shot.rgb(i, j)[1].abs_diff(first) > 60)
    };
    agentwm.wait_for(|shot| changed(shot, [115, 110, 100, 36]), "the button");
    agentwm.send(Request::PointerMotion { x: 160.0, y: 128.0 });
    shots_click(agentwm);
    let mut last = before.clone();
    wait_for(PATIENCE, || {
        agentwm.refreshes(20);
        let shot = agentwm.screenshot();
        let now = piece_crop(&shot, beside).2;
        let settled = now == last && now != before;
        last = now;
        settled.then_some(shot)
    })
    .expect("the card never opened and settled")
}

/// The description in a popover and a dialog reads 4.5:1 over plain and vivid pages, and stays
/// paler than the title.
#[test]
fn descriptions_in_cards_read_over_plain_and_vivid_pages() {
    let mut scenes = Vec::new();
    // Glass beside the description's last line.
    for (card, beside) in [
        ("popover", [120, 64, 150, 12]),
        ("dialog", [430, 182, 120, 14]),
    ] {
        for look in [Appearance::Dark, Appearance::Light] {
            scenes.extend(PAGES.map(|page| (card, beside, look, page)));
        }
    }
    let shots = side_by_side(4, &scenes, |&(card, beside, look, page)| {
        let name = if look == Appearance::Dark {
            "dark"
        } else {
            "light"
        };
        let agentwm = piece_agentwm(&format!("card-{card}-{name}-{page}"), name, page, OFF, &[]);
        open_card(&agentwm, card, beside)
    });
    let mut bad = Vec::new();
    for (&(card, beside, look, page), shot) in scenes.iter().zip(&shots) {
        // The most the page takes from a program's words.
        let far = f32::from(look == Appearance::Dark);
        let text = pick(
            Tokens::LIGHT.text,
            Tokens::DARK.text,
            1.0 - shade(look, Some(far)),
        );
        let under = worst(shot, &[beside], text);
        let ink = std::array::from_fn(|i| under[i] + (text[i] - under[i]) * SECONDARY_DIM);
        let (own, main) = (contrast(ink, under), contrast(text, under));
        let line = format!("{card} {look:?} on {page}: {own:.2}, title {main:.2}");
        eprintln!("{line}");
        if own < 4.5 || own > main - 0.3 {
            bad.push(line);
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
