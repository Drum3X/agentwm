use super::*;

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
