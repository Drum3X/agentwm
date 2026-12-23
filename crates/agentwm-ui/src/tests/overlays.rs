use super::*;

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
