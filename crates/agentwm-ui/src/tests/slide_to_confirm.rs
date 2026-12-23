use super::*;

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
