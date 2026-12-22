use super::*;
use crate::state::{
    MENU_MIN_W, OVERLAY_TONE_BIT, REVEAL_DURATION, dialog_button_rects, dialog_pane_rect,
    reveal_ease,
};
use crate::widgets::action_button::{ActionButtonSpec, action_metrics};
use agentwm_gfx::liquid::Pointer;

fn ui() -> Ui {
    Ui::new(Fonts::from_env_dirs())
}

fn text(t: &str) -> Node {
    Node::Text {
        text: t.into(),
        style: text_style(ts::BODY, 500),
        colour: Colour::TEXT,
    }
}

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

#[test]
fn select_opens_picks_an_option_and_paints_within_144hz_budget() {
    let mut ui = ui();
    let node = select(
        60,
        "Delivery",
        "Choose a speed",
        vec![
            SelectOption {
                label: "Standard".into(),
                disabled: false,
                hint: None,
            },
            SelectOption {
                label: "Express".into(),
                disabled: false,
                hint: None,
            },
            SelectOption {
                label: "Same day".into(),
                disabled: false,
                hint: None,
            },
            SelectOption {
                label: "Pickup (closed today)".into(),
                disabled: true,
                hint: None,
            },
        ],
    );
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    let Item::Select { control, panel, .. } = &items[0] else {
        panic!("expected Select");
    };
    assert_eq!(control[2], 256.0);
    assert_eq!(control[3], 48.0);
    // Click and release on control to open.
    let click = Pointer {
        at: Some([control[0] + 60.0, control[1] + 24.0]),
        down: true,
    };
    ui.step(&items, click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click
        },
        1.0 / 144.0,
    );
    for _ in 0..200 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    let open_items = ui.layout(&node, [40.0, 40.0], 0.0);
    let lenses = ui.lenses_with_ids(&open_items, [1.0; 3]);
    assert_eq!(lenses.len(), 2, "parted select emits control + surface");
    assert_eq!(lenses[0].0, 60);
    assert_eq!(lenses[1].0, 60);
    assert_eq!(lenses[0].1.tone_of, Some(1));

    // Warm up glyph cache once, then measure steady-state CPU paint time on a 420x420 canvas.
    let (w, h) = (420usize, 420usize);
    let mut layer = vec![[0.0; 4]; w * h];
    ui.paint(&open_items, 1.0, &mut layer, w);
    layer.fill([0.0; 4]);
    let t0 = std::time::Instant::now();
    ui.paint(&open_items, 1.0, &mut layer, w);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let budget_ms = if cfg!(debug_assertions) { 25.0 } else { 2.5 };
    assert!(
        elapsed_ms < budget_ms,
        "select paint took {elapsed_ms:.2} ms (budget {budget_ms:.1} ms)"
    );

    // Clicking disabled option 3 does not select it; clicking option 1 selects "Express".
    let disabled_pt = Pointer {
        at: Some([panel[0] + 60.0, panel[1] + 6.0 + 3.0 * 40.0 + 20.0]),
        down: true,
    };
    ui.step(&open_items, disabled_pt, 1.0 / 144.0);
    ui.step(
        &open_items,
        Pointer {
            down: false,
            ..disabled_pt
        },
        1.0 / 144.0,
    );
    assert_eq!(ui.selects[&60].selected, None);

    let express_pt = Pointer {
        at: Some([panel[0] + 60.0, panel[1] + 6.0 + 40.0 + 20.0]),
        down: true,
    };
    ui.step(&open_items, express_pt, 1.0 / 144.0);
    assert_eq!(ui.selects[&60].selected, Some(1));
}

#[test]
fn dropdown_menu_centres_under_trigger_skips_separator_and_runs_destructive_action() {
    let mut ui = ui();
    let node = dropdown_menu(
        70,
        "Actions",
        vec![
            MenuEntry::Action {
                icon: Some(Icon::Pencil),
                label: "Rename".into(),
                destructive: false,
                disabled: false,
            },
            MenuEntry::Separator,
            MenuEntry::Action {
                icon: Some(Icon::Delete),
                label: "Delete".into(),
                destructive: true,
                disabled: false,
            },
        ],
    );
    let items = ui.layout(&node, [120.0, 40.0], 0.0);
    let Item::DropdownMenu {
        control,
        panel,
        rows,
        ..
    } = &items[0]
    else {
        panic!("expected DropdownMenu");
    };
    assert_eq!(control[3], 48.0);
    assert!(panel[2] >= MENU_MIN_W);
    let ctrl_cx = control[0] + control[2] / 2.0;
    let panel_cx = panel[0] + panel[2] / 2.0;
    assert!(
        (ctrl_cx - panel_cx).abs() < 0.01,
        "panel centred on trigger"
    );
    // Open on click + release.
    let on = Pointer {
        at: Some([ctrl_cx, control[1] + 24.0]),
        down: true,
    };
    ui.step(&items, on, 1.0 / 144.0);
    ui.step(&items, Pointer { down: false, ..on }, 1.0 / 144.0);
    for _ in 0..200 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    let open_items = ui.layout(&node, [120.0, 40.0], 0.0);
    let lenses = ui.lenses_with_ids(&open_items, [1.0; 3]);
    assert_eq!(lenses.len(), 2);
    assert_eq!(lenses[0].1.tone_of, Some(1));
    // Clicking the separator (row 1) does nothing.
    let MenuRow::Separator { rect: sep } = rows[1] else {
        panic!("expected separator");
    };
    let sep_pt = Pointer {
        at: Some([sep[0] + 20.0, sep[1] + 4.0]),
        down: true,
    };
    ui.step(&open_items, sep_pt, 1.0 / 144.0);
    ui.step(
        &open_items,
        Pointer {
            down: false,
            ..sep_pt
        },
        1.0 / 144.0,
    );
    assert_eq!(ui.menus[&70].last_action, None);
    assert!(ui.menus[&70].popup.goal, "separator click leaves menu open");
    // Clicking Delete (row 2) triggers action 2 and closes.
    let MenuRow::Action { rect: del, .. } = rows[2] else {
        panic!("expected Delete");
    };
    let del_pt = Pointer {
        at: Some([del[0] + 20.0, del[1] + 20.0]),
        down: true,
    };
    ui.step(&open_items, del_pt, 1.0 / 144.0);
    assert_eq!(ui.menus[&70].last_action, Some(2));
    assert!(!ui.menus[&70].popup.goal);
}

#[test]
fn tabs_slides_its_lens_and_paints_front_layer_as_it_frosts() {
    let mut ui = ui();
    let node = tabs(80, vec!["Day", "Week", "Month", "Year"], 1, Size::Large);
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    let Item::Tabs { options, .. } = &items[0] else {
        panic!("expected Tabs");
    };
    assert_eq!(options.len(), 4);
    assert!(
        ui.lenses(&items, [1.0; 3]).is_empty(),
        "rests with flat highlight"
    );
    // Click Month (index 2).
    let r2 = options[2].1;
    let pt = Pointer {
        at: Some([r2[0] + r2[2] / 2.0, r2[1] + r2[3] / 2.0]),
        down: true,
    };
    ui.step(&items, pt, 1.0 / 144.0);
    ui.step(&items, Pointer { down: false, ..pt }, 1.0 / 144.0);
    let mut saw_lens = false;
    let mut saw_front = false;
    let (w, h) = (400usize, 140usize);
    let mut front = vec![[0.0; 4]; w * h];
    for _ in 0..300 {
        let moving = ui.step(&items, Pointer::default(), 1.0 / 144.0);
        let cur = ui.layout(&node, [40.0, 40.0], 0.0);
        if !ui.lenses(&cur, [1.0; 3]).is_empty() {
            saw_lens = true;
        }
        front.fill([0.0; 4]);
        if ui.paint_front(&cur, 1.0, &mut front, w) {
            saw_front = true;
        }
        if !moving {
            break;
        }
    }
    assert!(saw_lens, "emitted sliding over-lens");
    assert!(saw_front, "painted front layer as lens frosted");
    assert_eq!(ui.tabs[&80].selected, 2);
}

#[test]
fn popover_morphs_picks_an_action_updates_trigger_and_paints_fast() {
    let mut ui = ui();
    let node = popover(
        90,
        Icon::AlarmClock,
        "Remind me",
        "Remind me",
        "We will send one notification, then leave you alone.",
        vec![
            PopoverAction {
                icon: Icon::AlarmClock,
                label: "In an hour".into(),
            },
            PopoverAction {
                icon: Icon::Moon,
                label: "Tonight at 8".into(),
            },
            PopoverAction {
                icon: Icon::Sunrise,
                label: "Tomorrow morning".into(),
            },
        ],
    );
    let items = ui.layout(&node, [150.0, 200.0], 0.0);
    let Item::Popover {
        control, actions, ..
    } = &items[0]
    else {
        panic!("expected Popover");
    };
    assert_eq!(actions.len(), 3);
    let pt = Pointer {
        at: Some([control[0] + control[2] / 2.0, control[1] + control[3] / 2.0]),
        down: true,
    };
    ui.step(&items, pt, 1.0 / 144.0);
    ui.step(&items, Pointer { down: false, ..pt }, 1.0 / 144.0);
    let (w, h) = (440usize, 440usize);
    let mut layer = vec![[0.0; 4]; w * h];
    // Warm up glyph & icon cache, then step mid-morph and paint.
    for _ in 0..35 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    let open_items = ui.layout(&node, [150.0, 200.0], 0.0);
    ui.paint(&open_items, 1.0, &mut layer, w);
    layer.fill([0.0; 4]);
    let start = std::time::Instant::now();
    ui.paint(&open_items, 1.0, &mut layer, w);
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let budget_ms = if cfg!(debug_assertions) { 40.0 } else { 3.5 };
    assert!(
        elapsed_ms < budget_ms,
        "popover mid-morph paint took {elapsed_ms:.2} ms (budget {budget_ms} ms)"
    );
    // Settle and pick action 1 ("Tonight at 8").
    for _ in 0..200 {
        ui.step(&open_items, Pointer::default(), 1.0 / 144.0);
    }
    let act1 = actions[1].2;
    let pick_pt = Pointer {
        at: Some([act1[0] + 20.0, act1[1] + 20.0]),
        down: true,
    };
    ui.step(&open_items, pick_pt, 1.0 / 144.0);
    assert_eq!(ui.popovers[&90].picked, Some(1));
    assert!(!ui.popovers[&90].popup.goal);
}

#[test]
fn grow_menu_opens_picks_action_and_closes_cleanly() {
    let mut ui = ui();
    let node = menu(
        95,
        Icon::Ellipsis,
        vec![
            MenuEntry::Action {
                icon: Some(Icon::Heart),
                label: "Save to library".into(),
                destructive: false,
                disabled: false,
            },
            MenuEntry::Action {
                icon: Some(Icon::Share),
                label: "Share".into(),
                destructive: false,
                disabled: false,
            },
            MenuEntry::Separator,
            MenuEntry::Action {
                icon: Some(Icon::Delete),
                label: "Delete".into(),
                destructive: true,
                disabled: false,
            },
        ],
    );
    let items = ui.layout(&node, [180.0, 40.0], 0.0);
    let Item::Menu { control, rows, .. } = &items[0] else {
        panic!("expected Menu");
    };
    assert_eq!(control[2], 48.0);
    assert_eq!(control[3], 48.0);
    let pt = Pointer {
        at: Some([control[0] + 24.0, control[1] + 24.0]),
        down: true,
    };
    ui.step(&items, pt, 1.0 / 144.0);
    ui.step(&items, Pointer { down: false, ..pt }, 1.0 / 144.0);
    for _ in 0..200 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    let open_items = ui.layout(&node, [180.0, 40.0], 0.0);
    assert_eq!(ui.lenses(&open_items, [1.0; 3]).len(), 1);
    let MenuRow::Action { rect: del, .. } = rows[3] else {
        panic!("expected Delete");
    };
    let del_pt = Pointer {
        at: Some([del[0] + 20.0, del[1] + 18.0]),
        down: true,
    };
    ui.step(&open_items, del_pt, 1.0 / 144.0);
    assert_eq!(ui.grow_menus[&95].last_action, Some(3));
    assert!(!ui.grow_menus[&95].popup.goal);
}

#[test]
fn switch_checkbox_and_slider_respond_to_pointer_and_emit_snapshots() {
    let mut ui = ui();
    let tree = Node::Column {
        children: vec![
            switch(101, false, Size::Medium, None),
            checkbox(102, false, Size::Medium, false, None),
            slider(103, 0.25, 240.0, Size::Medium, None),
        ],
        gap: 16.0,
        pad: [20.0; 4],
        align: Align::Start,
    };
    let items = ui.layout(&tree, [0.0, 0.0], 0.0);
    assert_eq!(ui.controls(&items).len(), 3);
    let rects: Vec<[f32; 4]> = items
        .iter()
        .filter_map(|i| match i {
            Item::Control { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    // Click Switch (101) -> toggles on.
    let s_pt = Pointer {
        at: Some([rects[0][0] + 10.0, rects[0][1] + rects[0][3] / 2.0]),
        down: true,
    };
    ui.step(&items, s_pt, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..s_pt
        },
        1.0 / 144.0,
    );
    assert_eq!(ui.control_value(101), Some(1.0));
    // Click Checkbox (102) -> toggles on.
    let c_pt = Pointer {
        at: Some([rects[1][0] + 10.0, rects[1][1] + 10.0]),
        down: true,
    };
    ui.step(&items, c_pt, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..c_pt
        },
        1.0 / 144.0,
    );
    assert_eq!(ui.control_value(102), Some(1.0));
    // Click Slider (103) at 75% -> jumps to 0.75.
    let sl_pt = Pointer {
        at: Some([
            rects[2][0] + rects[2][2] * 0.75,
            rects[2][1] + rects[2][3] / 2.0,
        ]),
        down: true,
    };
    ui.step(&items, sl_pt, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..sl_pt
        },
        1.0 / 144.0,
    );
    let v = ui.control_value(103).expect("slider value");
    assert!((v - 0.75).abs() < 0.02, "slider moved to {v}");
}

#[test]
fn input_types_pinches_clear_droplet_and_clears_on_droplet_click() {
    let mut ui = ui();
    let node = input(110, "Email", Some(Icon::MailOpen), true, Size::Large, 320.0);
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    // Click inside field to focus.
    let click = Pointer {
        at: Some([100.0, 64.0]),
        down: true,
    };
    ui.step(&items, click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click
        },
        1.0 / 144.0,
    );
    for c in "hi@a.io".chars() {
        assert!(ui.key(&items, Key::Char(c)));
    }
    assert_eq!(ui.input_value(110), Some("hi@a.io"));
    for _ in 0..300 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    let lenses = ui.lenses(&items, [1.0; 3]);
    assert_eq!(lenses.len(), 1);
    assert!(lenses[0].droplet.is_some(), "clear droplet pinched off");
    // Click the clear droplet on the right end (x = 40 + 320 - 24 = 336).
    let clear_pt = Pointer {
        at: Some([336.0, 64.0]),
        down: true,
    };
    ui.step(&items, clear_pt, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..clear_pt
        },
        1.0 / 144.0,
    );
    assert_eq!(ui.input_value(110), Some(""));
    // Ctrl+Backspace deletes the last word; Ctrl+A + typing replaces everything.
    for c in "hello world".chars() {
        ui.key(&items, Key::Char(c));
    }
    assert!(ui.key(&items, Key::DeleteWord));
    assert_eq!(ui.input_value(110), Some("hello "));
    assert!(ui.key(&items, Key::SelectAll));
    assert!(ui.key(&items, Key::Char('x')));
    assert_eq!(ui.input_value(110), Some("x"));
}

#[test]
fn search_buds_droplets_ranks_results_and_opens_on_enter() {
    let mut ui = ui();
    let layers = vec![
        SearchLayer {
            label: "Apps".into(),
            icon: Icon::Grid,
            items: vec![
                SearchItem {
                    label: "Notes".into(),
                    description: None,
                    keywords: vec![],
                },
                SearchItem {
                    label: "Calendar".into(),
                    description: None,
                    keywords: vec!["hijri".into()],
                },
            ],
        },
        SearchLayer {
            label: "Files".into(),
            icon: Icon::Folder,
            items: vec![SearchItem {
                label: "Ramadan plan.md".into(),
                description: Some("Documents".into()),
                keywords: vec![],
            }],
        },
    ];
    let node = search(120, "Search", layers, 400.0, 4);
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    let click = Pointer {
        at: Some([100.0, 64.0]),
        down: true,
    };
    ui.step(&items, click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click
        },
        1.0 / 144.0,
    );
    // Wait > 2.0s so droplets bud off.
    for _ in 0..450 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    assert_eq!(ui.lenses(&items, [1.0; 3])[0].droplets.len(), 2);
    // Type "no" -> melts droplets and expands into "Notes".
    assert!(ui.key(&items, Key::Char('n')));
    assert!(ui.key(&items, Key::Char('o')));
    for _ in 0..350 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    let l = &ui.lenses(&items, [1.0; 3])[0];
    assert!(l.droplets.is_empty());
    assert!(l.hy * 2.0 > 70.0, "search expanded into results");
    // Enter opens "Notes" and clears query.
    assert!(ui.key(&items, Key::Enter));
    assert_eq!(ui.search_opened(120), Some("Notes"));
}

#[test]
fn dialog_opens_edits_saves_and_closes() {
    let mut ui = ui();
    let node = dialog(
        130,
        Some(Icon::Pencil),
        "Spring launch",
        "Rename Board",
        "Everyone on the team will see the new name.",
        Some("Spring launch"),
        "Cancel",
        "Save",
        false,
        448.0,
        [640.0, 400.0],
    );
    let items = ui.layout(&node, [220.0, 176.0], 0.0);
    assert!(!ui.dialog_open(130));
    assert_eq!(ui.lenses(&items, [1.0; 3]).len(), 1);

    // Click trigger to open dialog.
    let click = Pointer {
        at: Some([260.0, 200.0]),
        down: true,
    };
    ui.step(&items, click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click
        },
        1.0 / 144.0,
    );
    assert!(ui.dialog_open(130));
    for _ in 0..80 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    assert_eq!(ui.lenses(&items, [1.0; 3]).len(), 2);

    // Select all, type new board name, press Enter to save.
    assert!(ui.key(&items, Key::SelectAll));
    for ch in "Autumn".chars() {
        assert!(ui.key(&items, Key::Char(ch)));
    }
    assert!(ui.key(&items, Key::Enter));
    assert!(!ui.dialog_open(130));
    assert_eq!(ui.dialog_value(130), Some("Autumn"));
    assert_eq!(ui.dialog_confirmed_count(130), 1);
}

#[test]
fn accordion_toggles_tiles_and_emits_parted_lenses() {
    let mut ui = ui();
    let node = accordion(
        131,
        vec![
            AccordionItem {
                question: "When does the fast begin?".into(),
                answer: "At dawn, with the call to fajr.".into(),
            },
            AccordionItem {
                question: "Who may leave the fast?".into(),
                answer: "The sick and the traveller may make it up later.".into(),
            },
        ],
        Some(0),
        448.0,
    );
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    assert_eq!(ui.accordion_active(131), Some(0));
    let lenses = ui.lenses(&items, [1.0; 3]);
    assert_eq!(lenses.len(), 2);
    assert!(lenses[0].corners.is_some());

    // Click second tile header (below tile 0 + 10 px gap).
    let y2 = lenses[1].top + 12.0 + 20.0;
    let click = Pointer {
        at: Some([120.0, y2]),
        down: true,
    };
    ui.step(&items, click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click
        },
        1.0 / 144.0,
    );
    assert_eq!(ui.accordion_active(131), Some(1));
    for _ in 0..200 {
        ui.step(&items, Pointer::default(), 1.0 / 144.0);
    }
    let lenses = ui.lenses(&items, [1.0; 3]);
    assert!(lenses[1].hy > lenses[0].hy);
}

#[test]
fn toaster_pushes_expands_and_dismisses() {
    let mut ui = ui();
    let node = toaster(
        132,
        Some(Icon::Bell),
        "Notify",
        "Notifications",
        vec![
            ToastSpec {
                title: "Event created".into(),
                description: "Friday, June 12 at 10:00".into(),
                action: Some("Undo".into()),
            },
            ToastSpec {
                title: "Message sent".into(),
                description: "To the whole design team".into(),
                action: Some("Open".into()),
            },
        ],
        [640.0, 400.0],
    );
    let items = ui.layout(&node, [260.0, 260.0], 0.0);
    let click_trig = Pointer {
        at: Some([300.0, 280.0]),
        down: true,
    };
    // Push 2 toasts.
    for _ in 0..2 {
        ui.step(&items, click_trig, 1.0 / 144.0);
        ui.step(
            &items,
            Pointer {
                down: false,
                ..click_trig
            },
            1.0 / 144.0,
        );
        for _ in 0..80 {
            ui.step(&items, Pointer::default(), 1.0 / 144.0);
        }
    }
    assert_eq!(ui.toaster_count(132), 2);
    // Trigger + 2 toast lenses.
    assert_eq!(ui.lenses(&items, [1.0; 3]).len(), 3);

    // Click on top toast body (top-right stack) to expand.
    let click_stack = Pointer {
        at: Some([400.0, 50.0]),
        down: true,
    };
    ui.step(&items, click_stack, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click_stack
        },
        1.0 / 144.0,
    );
    assert!(ui.toaster_expanded(132));
}

#[test]
fn open_dialog_blocks_clicks_on_background_widgets() {
    let mut ui = ui();
    let node = Node::Column {
        gap: 16.0,
        pad: [0.0; 4],
        align: Align::Start,
        children: vec![
            dialog(
                201,
                None,
                "Open",
                "Confirm",
                "Are you sure?",
                None,
                "Cancel",
                "OK",
                false,
                320.0,
                [640.0, 400.0],
            ),
            accordion(
                202,
                vec![
                    AccordionItem {
                        question: "Q1".into(),
                        answer: "A1".into(),
                    },
                    AccordionItem {
                        question: "Q2".into(),
                        answer: "A2".into(),
                    },
                ],
                Some(0),
                320.0,
            ),
        ],
    };
    let items = ui.layout(&node, [20.0, 20.0], 0.0);
    // Open the dialog by clicking its trigger at (50, 40).
    let open_click = Pointer {
        at: Some([50.0, 40.0]),
        down: true,
    };
    ui.step(&items, open_click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..open_click
        },
        1.0 / 144.0,
    );
    assert!(ui.dialog_open(201));

    // Find the second accordion tile header and click it while the dialog is open.
    let acc_lenses = ui.lenses_with_ids(&items, [1.0; 3]);
    let tile1 = acc_lenses
        .iter()
        .filter(|(id, _)| *id == 202)
        .nth(1)
        .map(|(_, l)| l.top + 10.0)
        .expect("second accordion tile");
    let bg_click = Pointer {
        at: Some([80.0, tile1]),
        down: true,
    };
    ui.step(&items, bg_click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..bg_click
        },
        1.0 / 144.0,
    );
    // Clicking outside the dialog closes the dialog, and must NOT toggle the accordion behind it.
    assert!(!ui.dialog_open(201));
    assert_eq!(ui.accordion_active(202), Some(0));
}

#[test]
fn search_ghost_completion_handles_multibyte_turkish_i_without_panicking() {
    let mut ui = ui();
    let node = search(
        203,
        "Search",
        vec![SearchLayer {
            label: "Cities".into(),
            icon: Icon::Search,
            items: vec![SearchItem {
                label: "İstanbul".into(),
                description: Some("City".into()),
                keywords: vec![],
            }],
        }],
        320.0,
        5,
    );
    let items = ui.layout(&node, [20.0, 20.0], 0.0);
    // Focus the search field and type uppercase Turkish 'İ' (2 UTF-8 bytes; lowercases to 3 bytes).
    let click = Pointer {
        at: Some([60.0, 40.0]),
        down: true,
    };
    ui.step(&items, click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click
        },
        1.0 / 144.0,
    );
    assert!(ui.key(&items, Key::Char('İ')));
    ui.step(&items, Pointer::default(), 1.0 / 144.0);
    let mut layer = vec![[0.0f32; 4]; 400 * 200];
    ui.paint_front(&items, 1.0, &mut layer, 400);
}

#[test]
fn overlay_lenses_hoist_above_earlier_widgets_and_preserve_tone_of() {
    let mut ui = ui();
    let node = Node::Column {
        gap: 16.0,
        pad: [0.0; 4],
        align: Align::Start,
        children: vec![
            select(
                210,
                "Pick",
                "Choose",
                vec![
                    SelectOption {
                        label: "One".into(),
                        disabled: false,
                        hint: None,
                    },
                    SelectOption {
                        label: "Two".into(),
                        disabled: false,
                        hint: None,
                    },
                ],
            ),
            dialog(
                211,
                None,
                "Open",
                "Longer title",
                "Line one of a much longer description that wraps across several lines inside the dialog pane so its height must grow dynamically without overlapping the buttons.",
                None,
                "Cancel",
                "Delete",
                true,
                280.0,
                [640.0, 400.0],
            ),
        ],
    };
    let items = ui.layout(&node, [20.0, 20.0], 0.0);
    // Verify C4: multi-line description grew pane_height above the old 164 px constant.
    let pane_h = items
        .iter()
        .find_map(|it| match it {
            Item::Dialog { pane_height, .. } => Some(*pane_height),
            _ => None,
        })
        .expect("dialog item");
    assert!(
        pane_h > 180.0,
        "expected dynamic pane height > 180, got {pane_h}"
    );

    // Open the dialog by clicking its trigger.
    let trig = items
        .iter()
        .find_map(|it| match it {
            Item::Dialog { trigger_rect, .. } => Some(*trigger_rect),
            _ => None,
        })
        .expect("dialog trigger");
    let open_click = Pointer {
        at: Some([trig[0] + 10.0, trig[1] + 10.0]),
        down: true,
    };
    ui.step(&items, open_click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..open_click
        },
        1.0 / 144.0,
    );
    assert!(ui.dialog_open(211));
    // C2 & C3: dialog pane lens (tagged with OVERLAY_TONE_BIT) must be emitted BEFORE
    // the earlier Select lens (id 210) and keep an independent tone id from its trigger (211).
    let lenses = ui.lenses_with_ids(&items, [1.0; 3]);
    assert_eq!(
        lenses[0].0,
        211 | OVERLAY_TONE_BIT,
        "open dialog pane must be topmost lens with independent tone id"
    );
    // M6: destructive/alert dialog must NOT close on outside click.
    let outside = Pointer {
        at: Some([5.0, 5.0]),
        down: true,
    };
    ui.step(&items, outside, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..outside
        },
        1.0 / 144.0,
    );
    assert!(
        ui.dialog_open(211),
        "destructive alert dialog should ignore outside clicks"
    );
}

#[test]
fn search_escape_clears_query_then_layer_and_right_arrow_completes() {
    let mut ui = ui();
    let node = search(
        212,
        "Search",
        vec![
            SearchLayer {
                label: "Cities".into(),
                icon: Icon::Search,
                items: vec![SearchItem {
                    label: "İstanbul".into(),
                    description: None,
                    keywords: vec![],
                }],
            },
            SearchLayer {
                label: "Docs".into(),
                icon: Icon::Folder,
                items: vec![],
            },
        ],
        320.0,
        5,
    );
    let items = ui.layout(&node, [20.0, 20.0], 0.0);
    let click = Pointer {
        at: Some([60.0, 40.0]),
        down: true,
    };
    ui.step(&items, click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click
        },
        1.0 / 144.0,
    );
    // Select layer 0 directly in state and type Turkish 'İ' (2 UTF-8 bytes) -> Right arrow
    // must still recognize end-of-input (char index == len_chars) and complete to "İstanbul".
    ui.searches.get_mut(&212).unwrap().active_layer = Some(0);
    assert!(ui.key(&items, Key::Char('İ')));
    assert!(ui.key(&items, Key::Right));
    assert_eq!(ui.searches.get(&212).unwrap().buf.text, "İstanbul");
    // First Escape clears query only, keeping active_layer.
    assert!(ui.key(&items, Key::Escape));
    assert!(ui.searches.get(&212).unwrap().buf.text.is_empty());
    assert_eq!(ui.searches.get(&212).unwrap().active_layer, Some(0));
    // Second Escape clears active_layer.
    assert!(ui.key(&items, Key::Escape));
    assert_eq!(ui.searches.get(&212).unwrap().active_layer, None);
}

#[test]
fn dialog_buttons_scale_while_pressed_and_activate_on_release() {
    let mut ui = ui();
    let node = dialog(
        213,
        None,
        "Open",
        "Confirm",
        "Proceed?",
        None,
        "Cancel",
        "OK",
        false,
        320.0,
        [640.0, 400.0],
    );
    let items = ui.layout(&node, [20.0, 20.0], 0.0);
    let trig_click = Pointer {
        at: Some([50.0, 40.0]),
        down: true,
    };
    ui.step(&items, trig_click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..trig_click
        },
        1.0 / 144.0,
    );
    assert!(ui.dialog_open(213));

    let (trigger_rect, pane_width, pane_height, canvas) = items
        .iter()
        .find_map(|it| match it {
            Item::Dialog {
                trigger_rect,
                pane_width,
                pane_height,
                canvas,
                ..
            } => Some((*trigger_rect, *pane_width, *pane_height, *canvas)),
            _ => None,
        })
        .expect("dialog item");
    let pane = dialog_pane_rect(trigger_rect, pane_width, pane_height, canvas);
    let (_, confirm_r) = dialog_button_rects(pane, 1.0);
    let on_confirm = [confirm_r[0] + 10.0, confirm_r[1] + 10.0];

    // Pointer down arms confirm button (for active:scale-[0.97]) without closing yet.
    ui.step(
        &items,
        Pointer {
            at: Some(on_confirm),
            down: true,
        },
        1.0 / 144.0,
    );
    assert!(ui.dialog_open(213));
    assert_eq!(ui.dialogs.get(&213).unwrap().pressed_btn, Some(1));

    // Pointer release inside confirm activates and closes.
    ui.step(
        &items,
        Pointer {
            at: Some(on_confirm),
            down: false,
        },
        1.0 / 144.0,
    );
    assert!(!ui.dialog_open(213));
    assert_eq!(ui.dialog_confirmed_count(213), 1);
}

#[test]
fn action_button_sizes_and_touched_mount_guard() {
    let mut ui = ui();
    for (sz, exp_h, exp_pl, exp_apart, exp_merged) in [
        (Size::Small, 32.0, 16.0, 52.0, 30.0),
        (Size::Medium, 40.0, 20.0, 65.0, 36.0),
        (Size::Large, 48.0, 24.0, 78.0, 42.0),
    ] {
        let id = 500 + exp_h as u32;
        let node = action_button(
            id,
            "Deploy",
            Some("Deploying"),
            Some("Deployed"),
            None,
            None,
            sz,
            Material::CLEAR,
            Colour::TEXT,
            None,
            false,
            ActionWork::Manual,
        );
        let m = action_metrics(sz);
        assert_eq!(m.h, exp_h);
        assert_eq!(m.pl, exp_pl);
        assert_eq!(m.apart, exp_apart);
        assert_eq!(m.merged, exp_merged);
        assert_eq!(m.spacer, exp_apart - exp_merged);

        let items = ui.layout(&node, [20.0, 20.0], 0.0);
        let st = ui.actions.get(&id).unwrap();
        assert_eq!(st.state, ActionState::Idle);
        assert!(!st.touched, "animations must stay off on initial mount");
        assert_eq!(st.motion.drop_x(), 1.0, "droplet mounts apart");
        assert_eq!(items.len(), 1);
        let label_w = ui.fonts.shape("Deploy", &Style::new(m.font, 600)).width;
        let measured = ui.measure(&node);
        assert!((measured[0] - (exp_pl + label_w + exp_apart)).abs() < 0.01);
        assert_eq!(measured[1], exp_h);
    }
}

#[test]
fn action_button_state_machine_pulse_reset_after_and_paint() {
    let mut ui = ui();
    let node = action_button(
        550,
        "Add to cart",
        Some("Adding"),
        Some("Added"),
        None,
        Some(Icon::Plus),
        Size::Large,
        Material::Tinted {
            fill: [0.1, 0.4, 0.9],
            border: None,
        },
        Colour::Fixed([1.0; 3]),
        Some(2.4),
        false,
        ActionWork::SucceedAfter(0.9),
    );
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    let Item::ActionButton { rect, .. } = items[0] else {
        panic!("expected ActionButton item");
    };
    let center = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];

    // Pointer down melts droplet immediately; release inside activates Pending.
    ui.step(
        &items,
        Pointer {
            at: Some(center),
            down: true,
        },
        1.0 / 60.0,
    );
    assert_eq!(ui.action_state(550), Some(ActionState::Idle));
    ui.step(
        &items,
        Pointer {
            at: Some(center),
            down: false,
        },
        1.0 / 60.0,
    );
    assert_eq!(ui.action_state(550), Some(ActionState::Pending));
    assert!(ui.actions.get(&550).unwrap().touched);
    assert_eq!(ui.action_run_id(550), Some(1));

    // Step 0.95 s -> transitions to Success and triggers pulse.
    for _ in 0..60 {
        let cur = ui.layout(&node, [40.0, 40.0], 0.0);
        ui.step(&cur, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.action_state(550), Some(ActionState::Success));
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    let lenses = ui.lenses_with_ids(&items, [1.0; 3]);
    assert_eq!(lenses.len(), 1);
    assert!(
        lenses[0].1.glow.is_some(),
        "success pulse lights center flash"
    );

    // Paint during entrance animation exercises letter blur, check draw, and bend_scale.
    let cur = ui.layout(&node, [40.0, 40.0], 0.0);
    let mut layer = vec![[0.0f32; 4]; 320 * 120];
    ui.paint(&cur, 1.0, &mut layer, 320);
    assert!(layer.iter().any(|p| p[3] > 0.1));

    // Wait past resetAfter = 2.4 s and allow DROPLET_OUT (omega = 5) to settle back to 1.0.
    for _ in 0..240 {
        let cur = ui.layout(&node, [40.0, 40.0], 0.0);
        ui.step(&cur, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.action_state(550), Some(ActionState::Idle));
    assert!((ui.actions.get(&550).unwrap().motion.drop_x() - 1.0).abs() < 0.02);
}

#[test]
fn action_button_error_recovery_and_stale_completion_drop_and_reset_action() {
    let mut ui = ui();
    let node = action_button(
        560,
        "Deploy to production",
        Some("Deploying"),
        Some("Deployed"),
        Some("Not sent, retry"),
        None,
        Size::Large,
        Material::CLEAR,
        Colour::TEXT,
        None,
        false,
        ActionWork::Manual,
    );
    let reset_node = action_reset(561, 560, "Start over");
    let tree = Node::Column {
        children: vec![node.clone(), reset_node],
        gap: 24.0,
        pad: [0.0; 4],
        align: Align::Center,
    };

    let items = ui.layout(&tree, [40.0, 40.0], 0.0);
    let (btn_rect, reset_rect) = match (&items[0], &items[1]) {
        (Item::ActionButton { rect: b, .. }, Item::ActionReset { rect: r, .. }) => (*b, *r),
        _ => panic!("unexpected layout"),
    };

    // Focus via Tab and activate via Space.
    assert!(ui.key(&items, Key::Tab));
    assert_eq!(ui.focused(), Some(560));
    assert!(ui.key(&items, Key::Char(' ')));
    assert_eq!(ui.action_state(560), Some(ActionState::Pending));
    let run1 = ui.action_run_id(560).unwrap();

    // Click "Start over" -> resets immediately, bumps run_id, drops stale completion.
    let r_pt = [reset_rect[0] + 5.0, reset_rect[1] + 5.0];
    ui.step(
        &items,
        Pointer {
            at: Some(r_pt),
            down: true,
        },
        1.0 / 60.0,
    );
    ui.step(
        &items,
        Pointer {
            at: Some(r_pt),
            down: false,
        },
        1.0 / 60.0,
    );
    assert_eq!(ui.action_state(560), Some(ActionState::Idle));
    assert!(
        !ui.complete_action(560, run1),
        "stale run1 completion must be dropped"
    );
    assert_eq!(ui.action_state(560), Some(ActionState::Idle));

    // Activate again with Enter and fail it -> shows error_label until next press.
    let items = ui.layout(&tree, [40.0, 40.0], 0.0);
    ui.set_focus(Some(560));
    assert!(ui.key(&items, Key::Enter));
    let run2 = ui.action_run_id(560).unwrap();
    assert_ne!(run2, run1);
    assert!(ui.fail_action(560, run2));
    assert_eq!(ui.action_state(560), Some(ActionState::Idle));
    assert!(ui.action_failed(560));
    let st = ui.actions.get(&560).unwrap();
    let spec = ActionButtonSpec {
        label: "Deploy to production".into(),
        pending_label: Some("Deploying".into()),
        success_label: Some("Deployed".into()),
        error_label: Some("Not sent, retry".into()),
        icon: None,
        size: Size::Large,
        material: Material::CLEAR,
        text: Colour::TEXT,
        reset_after: None,
        disabled: false,
        work: ActionWork::Manual,
    };
    assert_eq!(st.displayed_label(&spec), "Not sent, retry");

    // Next press clears `failed`.
    let b_pt = [btn_rect[0] + 10.0, btn_rect[1] + 10.0];
    let items = ui.layout(&tree, [40.0, 40.0], 0.0);
    ui.step(
        &items,
        Pointer {
            at: Some(b_pt),
            down: true,
        },
        1.0 / 60.0,
    );
    ui.step(
        &items,
        Pointer {
            at: Some(b_pt),
            down: false,
        },
        1.0 / 60.0,
    );
    assert_eq!(ui.action_state(560), Some(ActionState::Pending));
    assert!(!ui.action_failed(560));
}

#[test]
fn slide_to_confirm_sizes_match_reference_heights() {
    let mut ui = ui();
    let cases = [
        (SlideSize::Small, 40.0),
        (SlideSize::Medium, 48.0),
        (SlideSize::Large, 56.0),
        (SlideSize::ExtraLarge, 96.0),
    ];
    for (size, expected_h) in cases {
        let node = slide_to_confirm(
            600,
            "Slide",
            None,
            None,
            None,
            SlideIcon::Chevron,
            size,
            256.0,
            true,
            false,
            false,
            true,
            0.9,
            None,
            Colour::Fixed([0.2, 0.57, 1.0]),
            Colour::Fixed([1.0; 3]),
            false,
            ActionWork::Manual,
        );
        assert_eq!(ui.measure(&node), [256.0, expected_h]);
    }
}

#[test]
fn slide_to_confirm_drag_outside_bounds_async_reset_and_paint_layers() {
    let mut ui = ui();
    let node = slide_to_confirm(
        610,
        "Send",
        Some("Sending"),
        Some("Sent"),
        Some("Failed"),
        SlideIcon::Chevron,
        SlideSize::ExtraLarge,
        256.0,
        true,
        true,
        false,
        true,
        0.9,
        Some(2.6),
        Colour::Fixed([0x32 as f32 / 255.0, 0x91 as f32 / 255.0, 1.0]),
        Colour::Fixed([1.0; 3]),
        false,
        ActionWork::SucceedAfter(0.5),
    );
    let items = ui.layout(&node, [120.0, 40.0], 0.0);
    let Item::SlideToConfirm { rect, .. } = items[0] else {
        panic!("expected SlideToConfirm item");
    };
    assert_eq!(rect, [120.0, 40.0, 256.0, 96.0]);

    // Initial lens is over=true, fixed_color=true, Kind::Surface, reflection=Some(88.0).
    let lenses = ui.lenses_with_ids(&items, [1.0; 3]);
    assert_eq!(lenses.len(), 1);
    assert!(lenses[0].1.over);
    assert!(lenses[0].1.fixed_color);
    assert_eq!(lenses[0].1.reflection, Some(88.0));

    // Grab thumb (center x = 120 + 4 + 44 = 168, y = 88) and drag slightly,
    // even leaving the vertical track bounds, to verify drag grab capture.
    ui.step(
        &items,
        Pointer {
            at: Some([168.0, 88.0]),
            down: true,
        },
        1.0 / 60.0,
    );
    assert!(ui.slides.get(&610).unwrap().is_dragging());
    ui.step(
        &items,
        Pointer {
            at: Some([220.0, 10.0]),
            down: true,
        },
        1.0 / 60.0,
    );
    assert!(ui.slides.get(&610).unwrap().is_dragging());
    // Release early -> springs back, remains Idle.
    ui.step(
        &items,
        Pointer {
            at: Some([220.0, 10.0]),
            down: false,
        },
        1.0 / 60.0,
    );
    assert_eq!(ui.slide_state(610), Some(SlideState::Idle));

    // Settle back, then drag to end (travel = 160 px -> x >= 328) -> Pending.
    for _ in 0..90 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    ui.step(
        &items,
        Pointer {
            at: Some([168.0, 88.0]),
            down: true,
        },
        1.0 / 60.0,
    );
    for i in 1..=20 {
        let px = (168.0 + i as f32 * 18.0).min(168.0 + 180.0);
        ui.step(
            &items,
            Pointer {
                at: Some([px, 88.0]),
                down: true,
            },
            1.0 / 60.0,
        );
    }
    ui.step(&items, Pointer::default(), 1.0 / 60.0);
    assert_eq!(ui.slide_state(610), Some(SlideState::Pending));

    // Paint during pending/shimmer exercises bed, label/fill, status, and front glyph.
    let mut base = vec![[0.0f32; 4]; 440 * 200];
    let mut front = vec![[0.0f32; 4]; 440 * 200];
    ui.paint(&items, 1.0, &mut base, 440);
    assert!(ui.paint_front(&items, 1.0, &mut front, 440));
    assert!(base.iter().any(|p| p[3] > 0.1));
    assert!(front.iter().any(|p| p[3] > 0.1));

    // Advance past 0.5 s -> Success.
    for _ in 0..40 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.slide_state(610), Some(SlideState::Success));

    // Advance past resetAfter = 2.6 s -> returns to Idle.
    for _ in 0..170 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.slide_state(610), Some(SlideState::Idle));
}

#[test]
fn slide_to_confirm_keyboard_step_hold_and_error_recovery() {
    let mut ui = ui();
    let node = slide_to_confirm(
        620,
        "Slide to stop",
        None,
        Some("Stopped"),
        Some("Try again"),
        SlideIcon::RoundedSquare,
        SlideSize::ExtraLarge,
        288.0,
        false,
        true,
        false,
        true,
        0.9,
        None,
        Colour::Fixed([23.0 / 255.0; 3]),
        Colour::Fixed([1.0; 3]),
        false,
        ActionWork::Manual,
    );
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    assert!(ui.key(&items, Key::Tab));
    assert_eq!(ui.focused(), Some(620));

    // PageUp steps +25%, key_up releases hold.
    assert!(ui.key(&items, Key::PageUp));
    for _ in 0..30 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    assert!((ui.slides.get(&620).unwrap().motion.thumb_x() - 48.0).abs() < 2.0);

    // Hold Space briefly then key_up cancels; then hold for 0.9s commits.
    assert!(ui.key(&items, Key::Char(' ')));
    for _ in 0..15 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    assert!(ui.key_up(&items, Key::Char(' ')));
    assert_eq!(ui.slide_state(620), Some(SlideState::Idle));

    // Hold Enter, then blur cancels active hold and clears focus.
    assert!(ui.key(&items, Key::Enter));
    for _ in 0..20 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    assert!(ui.blur(&items));
    assert_eq!(ui.focused(), None);
    for _ in 0..60 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.slide_state(620), Some(SlideState::Idle));

    assert!(ui.key(&items, Key::Tab));
    assert!(ui.key(&items, Key::Enter));
    for _ in 0..70 {
        ui.step(&items, Pointer::default(), 1.0 / 60.0);
    }
    assert_eq!(ui.slide_state(620), Some(SlideState::Pending));
    let run1 = ui.slide_run_id(620).unwrap();
    assert!(ui.fail_slide(620, run1));
    assert_eq!(ui.slide_state(620), Some(SlideState::Idle));
    assert!(ui.slide_failed(620));
    assert!(!ui.complete_slide(620, run1));
}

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

#[test]
fn a_selects_highlight_stays_inside_its_panel_on_one_row_while_it_opens() {
    let mut ui = ui();
    let opt = |l: &str| SelectOption {
        label: l.into(),
        disabled: false,
        hint: None,
    };
    let node = select(
        61,
        "Delivery",
        "Choose",
        vec![opt("Standard"), opt("Express"), opt("Same day")],
    );
    let items = ui.layout(&node, [40.0, 40.0], 0.0);
    let Item::Select { control, panel, .. } = items[0].clone() else {
        panic!("expected Select");
    };
    // The panel's corner is concentric with its rows, LIST_INSET in.
    assert_eq!(
        SELECT_PANEL_RADIUS,
        design::concentric(SELECT_OPTION_RADIUS, design::LIST_INSET)
    );
    let rows = select_option_rects(panel, 3);
    assert_eq!(rows[0][0] - panel[0], design::LIST_INSET);
    assert_eq!(rows[0][1] + rows[0][3], rows[1][1], "rows touch");
    let click = Pointer {
        at: Some([control[0] + 60.0, control[1] + 24.0]),
        down: true,
    };
    ui.step(&items, click, 1.0 / 144.0);
    ui.step(
        &items,
        Pointer {
            down: false,
            ..click
        },
        1.0 / 144.0,
    );
    let (w, h) = (420usize, 420usize);
    let mut seen = 0;
    for f in 0..200 {
        // The pointer waits on the second row while the list rises in, then walks the rows.
        let row = if f < 60 { 1 } else { (f / 5) % 3 };
        let r = rows[row];
        let p = Pointer {
            at: Some([r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]),
            down: false,
        };
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        ui.step(&items, p, 1.0 / 144.0);
        let items = ui.layout(&node, [40.0, 40.0], 0.0);
        let mut layer = vec![[0.0; 4]; w * h];
        ui.paint(&items, 1.0, &mut layer, w);
        ui.paint_front(&items, 1.0, &mut layer, w);
        let painted = ui.painted_highlights();
        assert!(painted.len() <= 1, "frame {f}");
        for hl in painted {
            let inside = |a: [f32; 4], b: [f32; 4]| {
                a[0] >= b[0] - 1e-3
                    && a[1] >= b[1] - 1e-3
                    && a[0] + a[2] <= b[0] + b[2] + 1e-3
                    && a[1] + a[3] <= b[1] + b[3] + 1e-3
            };
            assert!(inside(hl.rect, hl.inner), "frame {f}: {hl:?}");
            assert!(inside(hl.rect, hl.slot), "frame {f}: {hl:?}");
            seen += 1;
        }
    }
    assert!(seen > 100, "{seen}");
}
