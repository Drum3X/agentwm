use super::*;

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
