//! How windows look: decorations, effects, wallpaper; and their own sizes.

use std::time::Duration;

use crate::measure::wallpaper;
use crate::support::{Agentwm, BLUE, CLEAR, CLIENT, NO_ISLAND, PATIENCE, RED, wait_for};

#[test]
fn a_window_asking_to_be_maximized_before_it_maps_still_opens() {
    let agentwm = Agentwm::start("maximized", "[animations]\nenabled = false\n");
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id max --color ff0000 --maximized"
    ));
    agentwm.expect_geometry("max", (8, 8, 628, 704));
    agentwm.wait_for_pixels(&[((320, 360), RED)]);
}

#[test]
fn windows_keep_their_own_size_instead_of_being_stretched() {
    let agentwm = Agentwm::start("own-size", "[animations]\nenabled = false\n");
    // GTK 4 says a dialog has a fixed size only after its first configure; it floats then.
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id late --color 0000ff --fixed-late 300x200"
    ));
    agentwm.expect_geometry("late", (490, 260, 300, 200));
    assert!(agentwm.window("late").floating);

    // A tiled window that keeps another size than its place is drawn at that size.
    agentwm.action(&format!(
        "spawn {CLIENT} --app-id stiff --color ff0000 --refuse 300x200"
    ));
    agentwm.expect_geometry("stiff", (8, 8, 300, 200));
    assert!(!agentwm.window("stiff").floating);
    agentwm.wait_for_pixels(&[((100, 100), RED), ((400, 600), CLEAR), ((640, 360), BLUE)]);
}

#[test]
fn windows_that_cannot_shrink_get_room_and_never_cover_their_neighbours() {
    let config = "[layout]\ndefault = \"master\"\n[animations]\nenabled = false\n";
    let spawn = |agentwm: &Agentwm, id: &str, color: &str, min: &str| {
        agentwm.action(&format!(
            "spawn {CLIENT} --app-id {id} --color {color} --min {min}"
        ));
        agentwm.wait_for_window(id);
    };
    let agentwm = Agentwm::start("min-size", config);
    spawn(&agentwm, "red", "ff0000", "0x0");
    // The stack is 704 high: the window that needs 500 gets it, the other the rest.
    spawn(&agentwm, "green", "00ff00", "0x500");
    spawn(&agentwm, "blue", "0000ff", "0x0");
    agentwm.expect_geometry("green", (708, 8, 564, 500));
    agentwm.expect_geometry("blue", (708, 516, 564, 196));

    // 500 and 300 do not fit in one column of 704: the stack takes two, side by side, and
    // both windows get the full height.
    drop(agentwm);
    let agentwm = Agentwm::start("min-size-columns", config);
    spawn(&agentwm, "red", "ff0000", "0x0");
    spawn(&agentwm, "green", "00ff00", "0x500");
    spawn(&agentwm, "blue", "0000ff", "0x300");
    wait_for(PATIENCE, || {
        let (g, b) = (agentwm.window("green"), agentwm.window("blue"));
        (g.y == 8 && b.y == 8 && g.height == 704 && b.height == 704 && g.x < b.x).then_some(())
    })
    .unwrap_or_else(|| panic!("the stack did not split: {:?}", agentwm.windows()));
    assert_eq!(agentwm.window("red").x, 8);

    // A window taller than the screen is cut at the edge gap.
    drop(agentwm);
    let agentwm = Agentwm::start("min-size-cut", config);
    spawn(&agentwm, "tall", "0000ff", "0x800");
    agentwm.expect_geometry("tall", (8, 8, 1264, 800));
    agentwm.wait_for_pixels(&[((640, 700), BLUE), ((640, 716), CLEAR)]);
}

#[test]
fn windows_get_rounded_corners_rings_and_shadows() {
    const MAGENTA: [u8; 3] = [255, 0, 255];
    const CYAN: [u8; 3] = [0, 255, 255];
    const BLACK: [u8; 3] = [0, 0, 0];
    let agentwm = Agentwm::start_with_env(
        "decoration",
        "[layout]\ndefault = \"master\"\ngap = 16\nouter_gap = 16\n\
         [animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 20\n\
         [decoration.border]\nwidth = 4\nactive = \"#ff00ff\"\ninactive = \"#00ffff\"\n\
         [decoration.shadow]\nsoftness = 0\nspread = 0\noffset = { x = 0, y = 12 }\n\
         color = \"#000000\"\ninactive_color = \"#000000\"\n\
         [[rules]]\napp_id = \"^float$\"\nfloating = true\nwidth = 300\nheight = 200\n\
         [[rules]]\napp_id = \"^plain$\"\nborder = false\nshadow = false\ncorner_radius = 0\n",
        // The island lies over the top corner of the right window.
        NO_ISLAND,
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.spawn_client("green", "00ff00");
    agentwm.wait_for_window("green");
    // The points below come from the size each window has once it shares the screen.
    agentwm.expect_geometry("red", (16, 16, 679, 688));
    agentwm.expect_geometry("green", (711, 16, 553, 688));
    let (r, g) = (agentwm.window("red"), agentwm.window("green"));
    let at = |w: &agentwm_ipc::WindowInfo, dx: i32, dy: i32| ((w.x + dx) as u32, (w.y + dy) as u32);
    agentwm.wait_for_pixels(&[
        // The focused window has the active ring, the other the inactive one, outside them.
        (at(&g, -2, 100), MAGENTA),
        (at(&r, -2, 100), CYAN),
        // Corners are cut round; the window shows a little further in.
        (at(&r, 1, 1), CLEAR),
        (at(&r, 20, 20), RED),
        (at(&r, r.width - 2, 1), CLEAR),
        // A tiled window's shadow falls only on the background, not on its neighbour.
        (at(&r, r.width - 3, 300), RED),
        (at(&r, 300, r.height + 10), BLACK),
    ]);

    // A floating window casts its shadow on the window under it.
    agentwm.spawn_client("float", "0000ff");
    agentwm.wait_for_window("float");
    wait_for(PATIENCE, || {
        let f = agentwm.window("float");
        ((f.width, f.height) == (300, 200)).then_some(())
    })
    .expect("the rule gives the float its size");
    let f = agentwm.window("float");
    assert!(f.floating);
    agentwm.wait_for_pixels(&[
        (at(&f, 150, 100), BLUE),
        (at(&f, 150, f.height + 8), BLACK),
        (at(&f, -2, 100), MAGENTA),
    ]);

    // A rule turns it all off for one program.
    agentwm.action("close-window");
    agentwm.spawn_client("plain", "0000ff");
    agentwm.wait_for_window("plain");
    let p = agentwm.window("plain");
    agentwm.wait_for_pixels(&[(at(&p, 0, 0), BLUE), (at(&p, -2, 100), CLEAR)]);
}

#[test]
fn windows_without_focus_dim_and_rules_make_windows_see_through() {
    let agentwm = Agentwm::start(
        "dim",
        "[layout]\ndefault = \"master\"\n[animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 0\ndim_inactive = 0.5\n\
         [decoration.border]\nwidth = 0\n[decoration.shadow]\noff = true\n\
         [[rules]]\napp_id = \"^glass$\"\nopacity = 0.5\n",
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.spawn_client("glass", "0000ff");
    agentwm.wait_for_window("glass");
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3);
    agentwm.wait_for(
        |shot| {
            // Red lost focus: half as bright. Glass has it, and shows the background through.
            near(shot.rgb(300, 300), [128, 0, 0]) && near(shot.rgb(1000, 300), [15, 15, 146])
        },
        "a dimmed red window and a see-through blue one",
    );
}

#[test]
fn a_wallpaper_shows_behind_windows_and_blurred_through_see_through_ones() {
    // Left half green, right half white, stretched over the screen.
    let wall = std::env::temp_dir().join(format!("agentwm-wall-{}.png", std::process::id()));
    {
        let file = std::fs::File::create(&wall).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 2, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[0, 255, 0, 255, 255, 255])
            .unwrap();
    }
    let agentwm = Agentwm::start(
        "wallpaper",
        &format!(
            "[background]\nimage = \"{}\"\nfit = \"stretch\"\nblur = 10\n\
             [animations]\nenabled = false\n\
             [decoration]\ncorner_radius = 0\nactive_opacity = 0.5\n\
             [decoration.border]\nwidth = 0\n[decoration.shadow]\noff = true\n",
            wall.display()
        ),
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 4);
    agentwm.wait_for(
        |shot| {
            near(shot.rgb(1000, 360), [255, 255, 255])
                && near(shot.rgb(4, 360), [0, 255, 0])
                && near(shot.rgb(300, 300), [128, 128, 0])
        },
        "the wallpaper, and green through the half see-through red window",
    );
    let _ = std::fs::remove_file(&wall);
}

#[test]
fn windows_open_through_shader_effects_built_in_or_written_by_the_user() {
    // A minute-long wipe: right after the window shows only its top rows are uncovered.
    let agentwm = Agentwm::start(
        "effect-wipe",
        "[animations.window_open]\nstyle = \"shader\"\nshader = \"wipe\"\n\
         duration_ms = 60000\ncurve = \"linear\"\n",
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.wait_for_pixels(&[((300, 9), RED), ((300, 400), CLEAR)]);
    drop(agentwm);

    // A shader of one's own, read from a file: this one paints the opening window blue.
    let file = std::env::temp_dir().join(format!("agentwm-effect-{}.frag", std::process::id()));
    std::fs::write(
        &file,
        "vec4 effect(vec4 color, vec2 coords, vec2 size, float progress) {\n\
         return vec4(0.0, 0.0, 1.0, 1.0);\n}\n",
    )
    .unwrap();
    let agentwm = Agentwm::start(
        "effect-own",
        &format!(
            "[animations.window_open]\nstyle = \"shader\"\nshader = \"{}\"\n\
             duration_ms = 60000\ncurve = \"linear\"\n",
            file.display()
        ),
    );
    agentwm.spawn_client("red", "ff0000");
    agentwm.wait_for_window("red");
    agentwm.wait_for_pixels(&[((300, 400), BLUE), ((1000, 400), CLEAR)]);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn a_theme_colours_the_background_and_rings_and_changes_live() {
    let agentwm = Agentwm::start(
        "theme",
        "[theme]\npreset = \"nord\"\n[animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 0\n[decoration.shadow]\noff = true\n",
    );
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    agentwm.spawn_client("red", "ff0000");
    agentwm.expect_geometry("red", (8, 8, 628, 704));
    // Nord's background and its accent on the focused window's ring.
    agentwm.wait_for_pixels(&[((1000, 360), [46, 52, 64]), ((6, 300), [136, 192, 208])]);

    std::fs::write(
        &cfg,
        "[theme]\npreset = \"gruvbox-dark\"\naccent = \"#ff0000\"\n[animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 0\n[decoration.shadow]\noff = true\n",
    )
    .unwrap();
    agentwm.wait_for_pixels(&[((1000, 360), [40, 40, 40]), ((6, 300), RED)]);

    // The theme can live in a file of its own; editing that file applies it as well.
    let theme = agentwm.dir.join("cfg/agentwm/theme.toml");
    std::fs::write(&theme, "[theme]\npreset = \"nord\"\n").unwrap();
    std::fs::write(
        &cfg,
        "include = \"theme.toml\"\n[animations]\nenabled = false\n\
         [decoration]\ncorner_radius = 0\n[decoration.shadow]\noff = true\n",
    )
    .unwrap();
    agentwm.wait_for_pixels(&[((1000, 360), [46, 52, 64]), ((6, 300), [136, 192, 208])]);
    std::thread::sleep(Duration::from_millis(1100));
    std::fs::write(
        &theme,
        "[theme]\npreset = \"gruvbox-dark\"\naccent = \"#ff0000\"\n",
    )
    .unwrap();
    agentwm.wait_for_pixels(&[((1000, 360), [40, 40, 40]), ((6, 300), RED)]);
}

#[test]
fn a_folder_of_wallpapers_is_shown_one_after_another_fading_between_them() {
    let folder = std::env::temp_dir().join(format!("agentwm-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, colour) in [("a", [200, 30, 30]), ("b", [30, 30, 200])] {
        let made = wallpaper(&format!("slide-{name}"), move |_, _| colour);
        std::fs::rename(made, folder.join(format!("{name}.png"))).unwrap();
    }
    std::fs::write(folder.join("notes.txt"), "not a picture").unwrap();
    let agentwm = Agentwm::start(
        "slides",
        &format!(
            "[background]\nimage = \"{}\"\ninterval = 5\n[animations]\nenabled = false\n",
            folder.display()
        ),
    );
    let colour = |agentwm: &Agentwm| agentwm.screenshot().rgb(5, 5);
    let (red, blue) = ([200, 30, 30], [30, 30, 200]);
    agentwm.wait_for(|s| [red, blue].contains(&s.rgb(5, 5)), "the first picture");
    let first = colour(&agentwm);
    let other = if first == red { blue } else { red };
    // Halfway through the fade both show.
    wait_for(PATIENCE, || {
        let c = colour(&agentwm);
        (c[0] > 60 && c[2] > 60).then_some(c)
    })
    .expect("no fade with both pictures showing");
    agentwm.wait_for(|s| s.rgb(5, 5) == other, "the second picture");
    std::fs::remove_dir_all(&folder).ok();
}
