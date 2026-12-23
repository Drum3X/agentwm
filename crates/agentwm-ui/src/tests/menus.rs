use super::*;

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
