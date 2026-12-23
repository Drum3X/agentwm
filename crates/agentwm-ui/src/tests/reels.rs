use super::*;

#[test]
fn date_reel_layout_columns_zero_lenses_and_interaction() {
    let mut ui = ui();
    let en = date_reel(
        700,
        DateReelMode::DateTime,
        Some("2026-12-18T09:00"),
        None,
        None,
        None,
        DateReelLocale::EnUs,
        MinuteStep::Five,
        Vec::new(),
        false,
        false,
        false,
    );
    let size_en = ui.measure(&en);
    assert!((size_en[1] - 241.92).abs() < 1e-3);
    let items_en = ui.layout(&en, [20.0, 20.0], 0.0);
    let Item::DateReel { rect, columns, .. } = &items_en[0] else {
        panic!("expected DateReel");
    };
    assert_eq!(columns.len(), 6);
    assert!((rect[3] - 241.92).abs() < 1e-3);
    assert!(
        ui.lenses(&items_en, [1.0; 3]).is_empty(),
        "DateReel emits zero lenses"
    );

    // tr-TR DateTime defaults to 5 columns (24h).
    let tr = date_reel(
        701,
        DateReelMode::DateTime,
        Some("2026-12-18T09:00"),
        None,
        None,
        None,
        DateReelLocale::TrTr,
        MinuteStep::Five,
        Vec::new(),
        false,
        false,
        false,
    );
    let items_tr = ui.layout(&tr, [20.0, 20.0], 0.0);
    let Item::DateReel {
        columns: cols_tr, ..
    } = &items_tr[0]
    else {
        panic!("expected DateReel");
    };
    assert_eq!(cols_tr.len(), 5);

    // Readout is empty initially, then populates on tap / wheel / drag / preset.
    assert_eq!(ui.date_reel_readout(700), None);
    // Discrete mouse-wheel notch on minute column (col 4): exactly 1 row (+5 minutes).
    let min_x = rect[0] + columns[..4].iter().sum::<f32>() + columns[4] * 0.5;
    let center_y = rect[1] + rect[3] / 2.0;
    assert!(ui.wheel(&items_en, [min_x, center_y], 60.0, true));
    for _ in 0..180 {
        ui.step(&items_en, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.date_reel_value(700).as_deref(), Some("2026-12-18T09:05"));
    assert_eq!(
        ui.date_reel_readout(700).as_deref(),
        Some("Friday, December 18 at 9:05 AM")
    );

    // Drag Month (col 0) even outside column rect (grabbed pointer capture).
    let mon_x = rect[0] + columns[0] * 0.5;
    ui.step(
        &items_en,
        Pointer {
            at: Some([mon_x, center_y]),
            down: true,
        },
        1.0 / 60.0,
    );
    ui.step(
        &items_en,
        Pointer {
            at: Some([mon_x + 200.0, center_y - 42.0]),
            down: true,
        },
        1.0 / 60.0,
    );
    // Pause briefly while held so velocity decays past FLICK_WINDOW (clean drag, not flick).
    for _ in 0..5 {
        ui.step(
            &items_en,
            Pointer {
                at: Some([mon_x + 200.0, center_y - 42.0]),
                down: true,
            },
            1.0 / 60.0,
        );
    }
    ui.step(
        &items_en,
        Pointer {
            at: Some([mon_x + 200.0, center_y - 42.0]),
            down: false,
        },
        1.0 / 60.0,
    );
    for _ in 0..180 {
        ui.step(&items_en, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.date_reel_value(700).as_deref(), Some("2026-01-18T09:05"));

    // Tap 1 row below center on Day (col 1) -> Jan 19.
    let day_x = rect[0] + columns[0] + columns[1] * 0.5;
    let tap_y = center_y + 120.96 * (20.0 * std::f32::consts::PI / 180.0).sin();
    ui.step(
        &items_en,
        Pointer {
            at: Some([day_x, tap_y]),
            down: true,
        },
        1.0 / 60.0,
    );
    ui.step(
        &items_en,
        Pointer {
            at: Some([day_x, tap_y]),
            down: false,
        },
        1.0 / 60.0,
    );
    for _ in 0..180 {
        ui.step(&items_en, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.date_reel_value(700).as_deref(), Some("2026-01-19T09:05"));
}

#[test]
fn date_reel_focus_ring_pressed_suppression_presets_and_invalid_color() {
    let mut ui = ui();
    let tree = Node::Column {
        children: vec![
            date_reel(
                710,
                DateReelMode::DateTime,
                Some("2026-12-18T09:00"),
                Some("2026-12-18T09:00"),
                Some("2026-12-20T23:59"),
                None,
                DateReelLocale::EnUs,
                MinuteStep::Five,
                Vec::new(),
                false,
                false,
                false,
            ),
            button(
                711,
                "Tomorrow, 9:00",
                Size::Small,
                Material::CLEAR,
                Colour::TEXT,
                None,
            ),
        ],
        gap: 20.0,
        pad: [0.0; 4],
        align: Align::Center,
    };
    let items = ui.layout(&tree, [40.0, 20.0], 0.0);
    let Item::DateReel { rect, columns, .. } = &items[0] else {
        panic!("expected DateReel");
    };
    let Item::Glass { body: btn_body, .. } = &items[1] else {
        panic!("expected GlassButton");
    };

    // Pointer press focuses DateReel without drawing the #3291FF focus ring (`pressed = true`).
    let col0_pt = [rect[0] + columns[0] * 0.5, rect[1] + rect[3] / 2.0];
    ui.step(
        &items,
        Pointer {
            at: Some(col0_pt),
            down: true,
        },
        1.0 / 60.0,
    );
    ui.step(
        &items,
        Pointer {
            at: Some(col0_pt),
            down: false,
        },
        1.0 / 60.0,
    );
    assert_eq!(ui.focused(), Some(710));
    let (w, h) = (440usize, 360usize);
    let mut pressed_layer = vec![[0.0f32; 4]; w * h];
    ui.paint(&items, 1.0, &mut pressed_layer, w);
    let has_ring = |buf: &[[f32; 4]]| {
        buf.iter()
            .any(|p| p[3] > 0.3 && p[2] > 0.7 && p[0] < 0.35 && p[1] > 0.35)
    };
    assert!(!has_ring(&pressed_layer), "pressed suppresses focus ring");

    // Any non-Shift keydown (e.g. Right) clears `pressed` and shows the blue focus ring.
    assert!(ui.key(&items, Key::Right));
    let mut key_layer = vec![[0.0f32; 4]; w * h];
    ui.paint(&items, 1.0, &mut key_layer, w);
    assert!(
        has_ring(&key_layer),
        "keyboard focus ring must paint in #3291FF"
    );

    // ShiftTab moves back to col 0; Down changes Day to Dec 19; Up below min triggers invalid red.
    assert!(ui.key(&items, Key::ShiftTab));
    assert_eq!(ui.date_reels.get(&710).unwrap().focused_col, Some(0));
    assert!(ui.key(&items, Key::Right));
    assert!(ui.key(&items, Key::Up)); // Dec 17 < min Dec 18 -> invalid
    for _ in 0..120 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    let mut invalid_layer = vec![[0.0f32; 4]; w * h];
    ui.paint(&items, 1.0, &mut invalid_layer, w);
    let has_red = invalid_layer
        .iter()
        .any(|p| p[3] > 0.4 && p[0] > 0.8 && p[1] < 0.3 && p[2] < 0.3);
    assert!(has_red, "invalid value must draw sharp window in #FF3B30");

    // Clicking GlassButton emits clicked button id, drives set_date_reel_value & readout.
    let btn_pt = [
        btn_body[0] + btn_body[2] / 2.0,
        btn_body[1] + btn_body[3] / 2.0,
    ];
    ui.step(
        &items,
        Pointer {
            at: Some(btn_pt),
            down: true,
        },
        1.0 / 60.0,
    );
    ui.step(
        &items,
        Pointer {
            at: Some(btn_pt),
            down: false,
        },
        1.0 / 60.0,
    );
    assert_eq!(ui.take_clicked_buttons(), vec![711]);
    assert!(ui.set_date_reel_value(710, "2026-12-18T09:00"));
    assert_eq!(
        ui.date_reel_readout(710).as_deref(),
        Some("Friday, December 18 at 9:00 AM")
    );
}

fn counter_demo(value: f64) -> Node {
    let mut style = text_style(ts::DISPLAY, 600);
    style.tabular_nums = true;
    style.tracking = -0.025;
    crate::counter(7, value, false, style, Colour::TEXT)
}

/// A new value starts the drums at the frame it is laid out, they keep the interface moving
/// while they turn, and the number takes the width of its new text at once.
#[test]
fn a_counter_rolls_to_a_new_value_and_comes_to_rest() {
    let mut ui = ui();
    let w52 = ui.measure(&counter_demo(52.1))[0];
    let w2480 = ui.measure(&counter_demo(2480.0))[0];
    assert!(w2480 > w52);
    assert_eq!(ui.measure(&counter_demo(52.1))[1], 72.0);
    let items = ui.layout(&counter_demo(52.1), [10.0, 10.0], 0.0);
    assert!(!ui.step(&items, Pointer::default(), 1.0 / 144.0));
    let items = ui.layout(&counter_demo(2480.0), [10.0, 10.0], 0.0);
    let (w, h) = (360, 100);
    let mut frames = 0;
    let mut inked = Vec::new();
    while ui.step(&items, Pointer::default(), 1.0 / 144.0) {
        frames += 1;
        let mut layer = vec![[0.0f32; 4]; w * h];
        ui.paint(&items, 1.0, &mut layer, w);
        inked.push(layer.iter().filter(|p| p[3] > 0.1).count());
        assert!(frames < 144 * 4, "still rolling after 4 s");
    }
    // 4 columns, 90 ms apart; the last turns up to 9 numbers: under 3 s at 144 Hz.
    assert!(frames > 144, "{frames}");
    assert!(inked.iter().all(|&n| n > 0));
}

/// How long painting the counter takes mid-roll (release build, --ignored --nocapture).
#[test]
#[ignore]
fn counter_paint_time() {
    let mut ui = ui();
    let items = ui.layout(&counter_demo(52.1), [10.0, 10.0], 0.0);
    ui.step(&items, Pointer::default(), 0.0);
    let items = ui.layout(&counter_demo(2480.0), [10.0, 10.0], 0.0);
    let (w, h) = (360, 100);
    let mut worst = 0.0f64;
    let mut total = 0.0;
    let mut n = 0;
    while ui.step(&items, Pointer::default(), 1.0 / 144.0) {
        let mut layer = vec![[0.0f32; 4]; w * h];
        let t = std::time::Instant::now();
        ui.paint(&items, 1.0, &mut layer, w);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if n > 0 {
            worst = worst.max(ms);
        }
        total += ms;
        n += 1;
    }
    eprintln!(
        "frames {n} mean {:.3} ms worst {worst:.3} ms",
        total / n as f64
    );
}

#[test]
fn corner_len_is_hypot() {
    let xs = [0.0f32, 1e-30, 0.3, 1.0, 7.25, 1e4];
    for a in xs {
        for b in xs {
            assert_eq!(
                crate::paint::corner_len(a, b).to_bits(),
                a.hypot(b).to_bits()
            );
        }
    }
    // Random lengths: any bits (finite or infinite), and the sizes a screen has.
    let mut s = 12_345u64;
    for i in 0..2_000_000u64 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let (a, b) = if i % 2 == 0 {
            (
                f32::from_bits(s as u32 & 0x7f80_0000 | (s as u32 >> 9) & 0x007f_ffff),
                f32::from_bits((s >> 32) as u32 & 0x7fff_ffff),
            )
        } else {
            (
                (s as u32 % 2_000_000) as f32 / 1000.0,
                ((s >> 32) as u32 % 2_000_000) as f32 / 777.0,
            )
        };
        if a.is_nan() || b.is_nan() {
            continue;
        }
        let got = crate::paint::corner_len(a, b);
        assert_eq!(got.to_bits(), a.hypot(b).to_bits(), "{a} {b}");
    }
}

#[test]
fn date_reel_rows_drawn_from_kept_pictures_match_rows_drawn_afresh() {
    let mut ui = ui();
    let node = date_reel(
        702,
        DateReelMode::DateTime,
        Some("2026-12-18T09:00"),
        None,
        None,
        None,
        DateReelLocale::EnUs,
        MinuteStep::Five,
        Vec::new(),
        false,
        false,
        false,
    );
    let items = ui.layout(&node, [20.0, 20.0], 0.0);
    let Item::DateReel { rect, columns, .. } = &items[0] else {
        panic!("expected DateReel");
    };
    let x = rect[0] + columns[..4].iter().sum::<f32>() + columns[4] * 0.5;
    assert!(ui.wheel(&items, [x, rect[1] + rect[3] / 2.0], 240.0, true));
    let (w, h) = (900, 600);
    for scale in [1.0f32, 2.0] {
        for _ in 0..4 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
            let (lw, lh) = ((w as f32 * scale) as usize, (h as f32 * scale) as usize);
            let mut fresh = vec![[0.0f32; 4]; lw * lh];
            let mut kept = fresh.clone();
            ui.date_reels.get_mut(&702).unwrap().forget_pictures();
            ui.paint(&items, scale, &mut fresh, lw);
            ui.paint(&items, scale, &mut kept, lw);
            let bits = |l: &[[f32; 4]]| l.iter().map(|p| p.map(f32::to_bits)).collect::<Vec<_>>();
            assert!(bits(&fresh) == bits(&kept));
            assert!(fresh.iter().any(|p| p[3] > 0.0));
        }
    }
}
