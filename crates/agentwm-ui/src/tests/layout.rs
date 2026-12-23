use super::*;

#[test]
fn a_row_lays_its_children_side_by_side_with_their_gap_and_room() {
    let mut ui = ui();
    let a = ui.measure(&text("Saat"));
    let b = ui.measure(&text("14:32"));
    let row = Node::Row {
        children: vec![text("Saat"), text("14:32")],
        gap: 8.0,
        pad: [4.0, 10.0, 4.0, 10.0],
        align: Align::Center,
    };
    let size = ui.measure(&row);
    assert!((size[0] - (a[0] + b[0] + 8.0 + 20.0)).abs() < 1e-3);
    assert!((size[1] - (a[1].max(b[1]) + 8.0)).abs() < 1e-3);
    let items = ui.layout(&row, [100.0, 50.0], 0.0);
    let xs: Vec<f32> = items
        .iter()
        .map(|i| match i {
            Item::Text { x, .. } => *x,
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(xs[0], 110.0);
    assert!((xs[1] - (110.0 + a[0] + 8.0)).abs() < 1e-3);
}

#[test]
fn glass_lies_under_its_content_centred_and_the_content_takes_its_tone() {
    let mut ui = ui();
    let node = Node::Glass {
        id: 7,
        child: Box::new(text("14:32")),
        radius: None,
        min: [120.0, 44.0],
        material: Material::CLEAR,
    };
    let t = ui.measure(&text("14:32"));
    let items = ui.layout(&node, [0.0, 0.0], 1.0);
    assert_eq!(
        items[0],
        Item::Glass {
            id: 7,
            body: [0.0, 0.0, 120.0, 44.0],
            radius: None,
            material: Material::CLEAR,
            children: 1,
        }
    );
    let Item::Text { x, colour, .. } = &items[1] else {
        panic!("{items:?}");
    };
    assert!((x - (120.0 - t[0]) / 2.0).abs() < 1e-3);
    assert_eq!(*colour, [1.0; 3], "white on dark glass");
    assert_eq!(Ui::glass_at(&items, [60.0, 22.0]), Some(7));
    assert_eq!(
        Ui::glass_at(&items, [2.0, 2.0]),
        None,
        "outside its round end"
    );
}

#[test]
fn buttons_are_as_wide_and_tall_as_the_kit_lays_them_out() {
    let mut ui = ui();
    let white = Colour::Fixed([1.0; 3]);
    let tinted = Material::Tinted {
        fill: [0.0; 3],
        border: None,
    };
    let bordered = Material::Tinted {
        fill: [1.0; 3],
        border: Some([0.0, 0.0, 0.0, 0.15]),
    };
    // As the site lays out the props demo (px, from the browser), with the labels on the type
    // scale of docs/TASARIM.md (sm 12, md 13, lg 15, xl 17).
    let cases = [
        ("Clear", Size::Large, Material::CLEAR, [88.67, 48.0]),
        ("Save", Size::Large, tinted, [83.56, 48.0]),
        ("Delete", Size::Large, tinted, [95.39, 48.0]),
        ("Share", Size::Large, bordered, [92.08, 48.0]),
        ("sm", Size::Small, tinted, [49.22, 32.0]),
        ("md", Size::Medium, tinted, [59.5, 40.0]),
        ("lg", Size::Large, tinted, [61.64, 48.0]),
        ("xl", Size::ExtraLarge, tinted, [78.96, 64.0]),
    ];
    for (label, size, material, want) in cases {
        let got = ui.measure(&button(1, label, size, material, white, None));
        assert!(
            (got[0] - want[0]).abs() < 0.05 && got[1] == want[1],
            "{label}: {got:?} not {want:?}"
        );
    }
    assert_eq!(
        ui.measure(&button(
            1,
            "0.25",
            Size::Large,
            Material::CLEAR,
            white,
            Some(80.0)
        )),
        [80.0, 48.0]
    );
}

#[test]
fn a_button_group_is_as_wide_as_the_kit_lays_it_out() {
    let mut ui = ui();
    let md = Size::Medium;
    let ink = Colour::Fixed([0.0; 3]);
    let white = Material::Tinted {
        fill: [1.0; 3],
        border: None,
    };
    // The site's Button Group demo, from the browser: each group's width.
    let groups = [
        (
            group(
                1,
                white,
                md,
                vec![item(2, Icon::ArrowLeft, "Back", Open::Hover, md, ink)],
            ),
            40.0,
        ),
        (
            group(
                3,
                white,
                md,
                vec![
                    item(4, Icon::Archive, "Archive", Open::Always, md, ink),
                    item(5, Icon::Flag, "Report", Open::Always, md, ink),
                ],
            ),
            208.41,
        ),
        (
            group(
                6,
                Material::CLEAR,
                md,
                vec![item(7, Icon::Clock, "Snooze", Open::Hover, md, ink)],
            ),
            42.0,
        ),
        (
            group(
                8,
                white,
                md,
                vec![item(9, Icon::Ellipsis, "", Open::Always, md, ink)],
            ),
            52.0,
        ),
    ];
    for (node, want) in groups {
        let got = ui.measure(&node)[0];
        assert!((got - want).abs() < 0.05, "{got} not {want}");
    }
    assert_eq!(
        ui.measure(&badge(10, "New", [1.0; 3], [1.0; 3])),
        [64.0, 22.0]
    );
}

#[test]
fn apart_spreads_its_children_and_rows_line_up_baselines_and_stretch_fills() {
    let mut ui = ui();
    let ink = Colour::Fixed([0.0; 3]);
    let line = |text: &str, size: f32, height: f32| Node::Line {
        text: text.into(),
        style: Style::new(size, 600),
        colour: ink,
        height,
    };
    let node = Node::Apart {
        children: vec![line("Sunday", 14.0, 21.0), line("13", 34.0, 34.0)],
        length: 214.0,
        vertical: false,
        align: Align::Baseline,
    };
    assert_eq!(ui.measure(&node)[0], 214.0);
    let items = ui.layout(&node, [0.0, 0.0], 0.0);
    let (
        Item::Text { baseline: a, .. },
        Item::Text {
            x,
            baseline: b,
            run,
            ..
        },
    ) = (&items[0], &items[1])
    else {
        panic!("two lines");
    };
    assert!((a - b).abs() < 0.01, "one baseline: {a} {b}");
    assert!((x + run.width - 214.0).abs() < 0.01, "the last at the end");
    let row = Node::Row {
        children: vec![
            Node::Fill {
                size: [4.0, 0.0],
                radius: 2.0,
                colour: [1.0, 0.0, 0.0],
            },
            Node::Dim {
                alpha: 0.6,
                child: Box::new(Node::Column {
                    children: vec![
                        line("Design review", 13.0, 16.25),
                        line("10:00", 11.0, 16.5),
                    ],
                    gap: 0.0,
                    pad: [0.0; 4],
                    align: Align::Start,
                }),
            },
        ],
        gap: 10.0,
        pad: [0.0; 4],
        align: Align::Start,
    };
    let items = ui.layout(&row, [0.0, 0.0], 0.0);
    let Item::Fill { rect, .. } = items[0] else {
        panic!("a fill first");
    };
    assert_eq!(rect, [0.0, 0.0, 4.0, 32.75], "as tall as the row");
    assert!(items[1..].iter().all(
        |i| matches!(i, Item::Text { alpha, x, .. } if (*alpha - 0.6).abs() < 1e-6 && *x == 14.0)
    ));
}

#[test]
fn an_item_opens_under_the_pointer_and_closes_after_it() {
    let mut ui = ui();
    let md = Size::Medium;
    let node = group(
        1,
        Material::CLEAR,
        md,
        vec![item(
            2,
            Icon::Clock,
            "Snooze",
            Open::Hover,
            md,
            Colour::TEXT,
        )],
    );
    let closed = ui.measure(&node)[0];
    let items = ui.layout(&node, [0.0, 0.0], 0.0);
    let over = Pointer {
        at: Some([20.0, 20.0]),
        down: false,
    };
    for _ in 0..60 {
        ui.step(&items, over, 1.0 / 60.0);
    }
    assert!(ui.measure(&node)[0] > closed + 50.0, "its word came in");
    for _ in 0..60 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.measure(&node)[0], closed);
}

#[test]
fn the_pointer_swells_glass_it_is_over_and_lets_it_settle() {
    let mut ui = ui();
    let node = Node::Glass {
        id: 1,
        child: Box::new(text("Saat")),
        radius: None,
        min: [120.0, 44.0],
        material: Material::CLEAR,
    };
    let items = ui.layout(&node, [0.0, 0.0], 0.0);
    let rest = ui.lenses(&items, [1.0; 3])[0].hx;
    let over = Pointer {
        at: Some([60.0, 22.0]),
        down: false,
    };
    for _ in 0..120 {
        ui.step(&items, over, 1.0 / 120.0);
    }
    assert!(ui.lenses(&items, [1.0; 3])[0].hx > rest + 3.0);
    while ui.step(&items, Pointer::default(), 1.0 / 120.0) {}
    assert_eq!(ui.lenses(&items, [1.0; 3])[0].hx, rest);
}

#[test]
fn reveal_uses_symmetric_320ms_cubic_bezier() {
    assert_eq!(reveal_ease(0.0), 0.0);
    assert_eq!(reveal_ease(1.0), 1.0);
    assert!((reveal_ease(0.5) - 0.5).abs() < 1e-4);
    // At 120 ms (37.5% of 320 ms) cubic-bezier(0.4, 0, 0.6, 1) is gentle (~0.32),
    // unlike an ease-out that is already 80% done.
    let at_120ms = reveal_ease(0.12 / REVEAL_DURATION);
    assert!((0.25..0.40).contains(&at_120ms), "at 120ms: {at_120ms}");
}

#[test]
fn button_content_moves_with_a_pulled_glass() {
    let mut ui = ui();
    let node = button(
        1,
        "Save",
        Size::Large,
        Material::CLEAR,
        Colour::Fixed([0.0; 3]),
        None,
    );
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    let center_x = |layer: &[[f32; 4]], w: usize| -> f32 {
        let (mut sum_x, mut sum_a) = (0.0f32, 0.0f32);
        for (i, p) in layer.iter().enumerate() {
            if p[3] > 0.01 {
                sum_x += (i % w) as f32 * p[3];
                sum_a += p[3];
            }
        }
        sum_x / sum_a.max(1e-6)
    };
    let (w, h) = (200usize, 140usize);
    let mut rest_layer = vec![[0.0; 4]; w * h];
    ui.paint(&items, 1.0, &mut rest_layer, w);
    let rest_cx = center_x(&rest_layer, w);
    // Press and drag far to the right so the button pulls right.
    ui.step(
        &items,
        Pointer {
            at: Some([80.0, 64.0]),
            down: true,
        },
        1.0 / 144.0,
    );
    for _ in 0..60 {
        ui.step(
            &items,
            Pointer {
                at: Some([260.0, 64.0]),
                down: true,
            },
            1.0 / 144.0,
        );
    }
    let mut pulled_layer = vec![[0.0; 4]; w * h];
    ui.paint(&items, 1.0, &mut pulled_layer, w);
    let pulled_cx = center_x(&pulled_layer, w);
    assert!(
        pulled_cx > rest_cx + 3.0,
        "label should follow pull right: rest={rest_cx}, pulled={pulled_cx}"
    );
}

#[test]
fn badge_lens_is_a_surface_not_a_button() {
    let mut ui = ui();
    let items = ui.layout(&badge(1, "New", [0.2, 0.5, 1.0], [1.0; 3]), [0.0, 0.0], 0.0);
    let lenses = ui.lenses(&items, [1.0; 3]);
    assert_eq!(lenses[0].kind, agentwm_gfx::liquid::Kind::Surface);
}
