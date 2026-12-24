use super::*;

const DT: f32 = 1.0 / 144.0;
const AT: [f32; 2] = [400.0, 8.0];
const REST: [f32; 2] = [160.0, 32.0];
const BIG: Option<(u64, [f32; 2])> = Some((1, [360.0, 180.0]));
const BANG: IsletWant = IsletWant {
    id: 10,
    side: Side::Left,
    tint: Some([0.9, 0.1, 0.1]),
};
const DOT: IsletWant = IsletWant {
    id: 11,
    side: Side::Right,
    tint: None,
};

type Seen = (IslandFrame, IslandFades, Vec<(Option<u32>, Lens)>, bool);

fn seen(m: &IslandMotion) -> Seen {
    let frame = m.frame(AT);
    let lenses = m.lenses(&frame, Material::CLEAR, [0.5; 3]);
    (frame, m.fades(), lenses, m.moving())
}

fn step(m: &mut IslandMotion, pointer: Pointer, dt: f32) -> bool {
    let frame = m.frame(AT);
    m.step(&frame, |_| pointer, dt)
}

#[test]
fn a_second_picture_of_a_frame_moves_nothing() {
    let mut m = IslandMotion::new(REST, None, &[]);
    let over = Pointer {
        at: Some([400.0, 20.0]),
        down: true,
    };
    let islets = [BANG, DOT];
    for (content, islets, frames) in [
        (None, &islets[..0], 10),
        (None, &islets[..], 90),
        (BIG, &islets[..], 90),
        (Some((2, [300.0, 60.0])), &islets[1..], 300),
        (None, &islets[..0], 300),
    ] {
        for frame in 0..frames {
            m.want(REST, content, islets);
            step(&mut m, over, DT);
            let before = seen(&m);
            assert_eq!(step(&mut m, over, 0.0), before.3, "frame {frame}");
            m.want(REST, content, islets);
            assert_eq!(seen(&m), before, "frame {frame}");
        }
    }
}

#[test]
fn a_press_within_one_frame_is_not_lost() {
    let mut m = IslandMotion::new(REST, None, &[]);
    let p = |down| Pointer {
        at: Some([400.0, 20.0]),
        down,
    };
    // (The very first step may be one of no time: a host waking from rest.)
    assert!(step(&mut m, p(false), 0.0));
    assert!(step(&mut m, p(true), 0.0));
    step(&mut m, p(true), DT);
    assert!(m.button(None).unwrap().feel()[1] > 0.0);
}

#[test]
fn the_jump_lands_on_what_is_wanted_and_rests() {
    let mut m = IslandMotion::new(REST, None, &[BANG]);
    assert!(!m.moving());
    m.want(REST, BIG, &[DOT]);
    assert!(m.moving());
    step(&mut m, Pointer::default(), DT);
    m.jump();
    assert!(!m.moving());
    let (frame, fades, lenses, ..) = seen(&m);
    assert_eq!(frame.body, [220.0, 8.0, 360.0, 180.0]);
    assert_eq!((frame.grown, frame.resting), (1.0, false));
    assert_eq!(
        fades,
        IslandFades {
            label: 0.0,
            old_label: 0.0,
            content: Some((1, 1.0)),
            leaving: None
        }
    );
    assert_eq!(frame.islets.len(), 1);
    assert!(frame.islets[0].apart && frame.islets[0].id == DOT.id);
    assert_eq!(lenses.len(), 2);
    assert!(!step(&mut m, Pointer::default(), DT));
    assert_eq!(seen(&m).0, frame);
}

#[test]
fn it_comes_to_rest_where_the_jump_lands() {
    let mut m = IslandMotion::new(REST, None, &[]);
    for (content, islets) in [(BIG, vec![BANG, DOT]), (None, vec![DOT]), (None, vec![])] {
        m.want(REST, content, &islets);
        assert!(m.moving());
        let frames = (0..600)
            .take_while(|_| step(&mut m, Pointer::default(), DT))
            .count();
        assert!(frames > 5 && frames < 600, "{frames}");
        assert!(!m.moving());
        let want = seen(&IslandMotion::new(REST, content, &islets));
        let got = seen(&m);
        assert_eq!((got.0, got.1, got.2), (want.0, want.1, want.2));
    }
}

#[test]
fn only_parts_that_are_buttons_ask_for_a_pointer() {
    let mut m = IslandMotion::new(REST, BIG, &[BANG]);
    m.want(REST, BIG, &[BANG, DOT]);
    let mut asked = Vec::new();
    let frame = m.frame(AT);
    m.step(
        &frame,
        |part| {
            asked.push(part);
            Pointer::default()
        },
        DT,
    );
    assert_eq!(asked, vec![Some(BANG.id)]);
}

#[test]
fn a_tinted_islet_keeps_its_colour_on_every_page_while_melted_in_and_apart() {
    let mut m = IslandMotion::new(REST, None, &[]);
    m.want(REST, None, &[BANG]);
    let (mut melted, mut apart) = (0, 0);
    for _ in 0..300 {
        step(&mut m, Pointer::default(), DT);
        for (part, mut lens) in m.lenses(&m.frame(AT), Material::CLEAR, [0.0; 3]) {
            lens.on_page_eased([1.0; 3], 1.0);
            if let Some(glass) = lens.blob.and_then(|b| b.material) {
                assert_eq!(glass.color, BANG.tint);
                melted += 1;
            } else if part == Some(BANG.id) {
                assert_eq!(Some(lens.color), BANG.tint);
                apart += 1;
            }
        }
    }
    assert!(melted > 5 && apart > 5, "{melted} {apart}");
}

#[test]
fn content_as_low_as_the_resting_pill_frosts_it_too() {
    let mut m = IslandMotion::new(REST, None, &[]);
    assert_eq!(m.frame(AT).grown, 0.0);
    m.want(REST, Some((1, [260.0, REST[1]])), &[]);
    let mut last = 0.0;
    while step(&mut m, Pointer::default(), DT) {
        let grown = m.frame(AT).grown;
        assert!((grown - last).abs() < 0.3, "from {last} to {grown}");
        last = grown;
    }
    assert_eq!(m.frame(AT).grown, 1.0);
}

/// The two strongest opacities of what the body holds.
fn strongest(m: &IslandMotion) -> [f32; 2] {
    let f = m.fades();
    let of = |c: Option<(u64, f32)>| c.map_or(0.0, |c| c.1);
    let mut all = [f.label, f.old_label, of(f.content), of(f.leaving)];
    all.sort_by(|a, b| b.total_cmp(a));
    [all[0], all[1]]
}

/// Whatever the island is asked to show, and however soon it changes its mind, one text is
/// always at least at 0.39 and no second one above 0.4; the glass neither jumps nor flickers.
/// Closing is the exception (the owner's choice): between the content and the title the glass is
/// faint, but never for longer than `FAINT` seconds and never empty.
#[test]
fn the_body_is_never_empty_and_never_shows_two_texts_alike() {
    const LEAST: f32 = 0.39;
    const MOST_SECOND: f32 = 0.4;
    const FAINT: f32 = 0.1;
    const FAINTEST: f32 = 0.1;
    let other: Option<(u64, [f32; 2])> = Some((2, [300.0, 60.0]));
    let low: Option<(u64, [f32; 2])> = Some((3, [260.0, REST[1]]));
    let long = 2.0;
    // What is wanted, and for how long; no content twice is the title changing.
    let mut stories = vec![
        vec![(BIG, long), (None, long)],
        vec![(BIG, long), (other, long), (None, long)],
        vec![
            (low, long),
            (Some((4, [240.0, REST[1]])), long),
            (None, long),
        ],
        vec![(None, long), (None, long)],
    ];
    for part in 1..=14 {
        let soon = part as f32 * 0.01;
        stories.push(vec![(BIG, soon), (None, long)]);
        stories.push(vec![(BIG, long), (None, soon), (BIG, long)]);
        stories.push(vec![(BIG, long), (other, soon), (BIG, long)]);
        stories.push(vec![(BIG, soon), (other, soon), (low, soon), (None, long)]);
        stories.push(vec![(BIG, long), (other, soon), (None, soon), (low, long)]);
        stories.push(vec![(None, soon), (None, soon), (BIG, soon), (None, long)]);
    }
    let (mut least, mut second, mut sum) = (1.0f32, 0.0f32, [1.0f32, 1.0]);
    let (mut faintest, mut longest) = (1.0f32, 0.0f32);
    for hz in [60.0, 144.0, 240.0] {
        for (n, story) in stories.iter().enumerate() {
            let mut m = IslandMotion::new(REST, None, &[]);
            let mut last: Option<(u64, [f32; 2])> = None;
            // Since it began to close, until a text leads again.
            let (mut closing, mut faint) = (false, 0.0);
            for (k, &(content, time)) in story.iter().enumerate() {
                if content.is_none() && last.is_none() {
                    m.relabel();
                }
                // A key is used once.
                let content = content.map(|(key, size)| (key + 10 * k as u64, size));
                closing |= content.is_none() && last.is_some();
                last = content;
                let quick = time < long || story.iter().any(|s| s.1 < long);
                let mut grown = m.frame(AT).grown;
                let (from, up) = (grown, content.is_some());
                for _ in 0..(time * hz) as usize {
                    m.want(REST, content, &[]);
                    step(&mut m, Pointer::default(), 1.0 / hz);
                    let [a, b] = strongest(&m);
                    let at = format!("{hz} Hz, story {n}, part {k}: {a} {b}");
                    if closing {
                        faint = if a < LEAST { faint + 1.0 / hz } else { 0.0 };
                        (faintest, longest) = (faintest.min(a), longest.max(faint));
                        assert!(a >= FAINTEST && faint <= FAINT, "{at}, faint for {faint} s");
                        closing = a < 1.0 || content.is_none() && m.moving();
                    } else {
                        assert!(a >= LEAST, "{at}");
                        least = least.min(a);
                    }
                    assert!(b <= MOST_SECOND, "{at}");
                    second = second.max(b);
                    sum = [sum[0].min(a + b), sum[1].max(a + b)];
                    let now = m.frame(AT).grown;
                    if !quick {
                        let turned = if up { now < grown } else { now > grown };
                        assert!(!turned || (now - grown).abs() < 1e-3, "{at}: {grown} {now}");
                        assert!(
                            from < 1.0 || !up || now > 0.999,
                            "{at}: the frost dips: {now}"
                        );
                    }
                    grown = now;
                }
            }
            assert_eq!(strongest(&m), [1.0, 0.0], "story {n}");
        }
    }
    eprintln!("strongest >= {least}, second <= {second}, sum {sum:?}");
    eprintln!("closing: strongest >= {faintest}, under {LEAST} for {longest} s at most");
}

/// How far the body is from `BIG` to its pill, by the side that has further to go.
fn way(m: &IslandMotion) -> f32 {
    let [w, h] = m.size();
    let big = BIG.unwrap().1;
    1.0 - ((w - REST[0]) / (big[0] - REST[0])).max((h - REST[1]) / (big[1] - REST[1]))
}

#[test]
fn the_title_comes_as_the_island_has_nearly_shrunk() {
    for hz in [60.0, 144.0, 240.0] {
        let mut m = IslandMotion::new(REST, BIG, &[]);
        m.want(REST, None, &[]);
        let mut last = m.fades();
        let (mut full, mut between, mut titled) = (0, 0, 0);
        while step(&mut m, Pointer::default(), 1.0 / hz) {
            let (now, way) = (m.fades(), way(&m));
            let old = now.leaving.map_or(0.0, |l| l.1);
            let at = format!("{hz} Hz, {way}: {now:?}");
            if way < 0.59 {
                assert_eq!((old, now.label), (1.0, 0.0), "{at}");
                full += 1;
            } else if way < 0.79 {
                assert!(old > 0.1 && now.label == 0.0, "{at}");
                between += 1;
            } else if way > 0.99 {
                assert_eq!((old, now.label), (0.0, 1.0), "{at}");
                titled += 1;
            }
            assert!(now.label >= last.label, "{at}");
            assert!(old <= last.leaving.map_or(0.0, |l| l.1), "{at}");
            last = now;
        }
        assert!(
            full > 1 && between > 0 && titled > 0,
            "{full} {between} {titled}"
        );
        assert_eq!((last.label, last.leaving), (1.0, None));
    }
}

/// Opened again at any moment of its closing, no text jumps, and it ends fully open; closed
/// again before it had opened, it ends at the title.
#[test]
fn a_closing_turned_round_goes_on_from_where_it_is() {
    const FRAME: f32 = 1.0 / 240.0;
    let of = |m: &IslandMotion| {
        let (f, share) = (m.fades(), |c: Option<(u64, f32)>| c.map_or(0.0, |c| c.1));
        [f.label, share(f.content), share(f.leaving)]
    };
    for turn in 0..60 {
        let mut m = IslandMotion::new(REST, BIG, &[]);
        let again = Some((2, BIG.unwrap().1));
        for (content, frames) in [(None, turn), (again, turn), (None, turn), (again, 600)] {
            let before = of(&m);
            m.want(REST, content, &[]);
            let now = of(&m);
            // The content now on its way out is the one that was in, or was already going.
            assert_eq!(now[0], before[0], "turn {turn}");
            for _ in 0..frames {
                let last = of(&m);
                step(&mut m, Pointer::default(), FRAME);
                for (a, b) in last.iter().zip(of(&m)) {
                    assert!((a - b).abs() < 0.2, "turn {turn}: from {a} to {b}");
                }
            }
        }
        assert_eq!(of(&m), [0.0, 1.0, 0.0], "turn {turn}");
        m.want(REST, None, &[]);
        while step(&mut m, Pointer::default(), FRAME) {}
        assert_eq!(of(&m), [1.0, 0.0, 0.0], "turn {turn}");
    }
}

/// How much of the body's glass and edge is the panel's.
fn glass(m: &IslandMotion) -> f32 {
    let (_, _, lenses, _) = seen(m);
    let body = lenses.iter().find(|l| l.0.is_none()).unwrap();
    assert_eq!(body.1.quiet_edge()[0], body.1.panel);
    body.1.panel
}

/// Closing, the glass and its edge only ever turn towards the pill's, a little each frame, and are
/// the pill's by the time the size is.
#[test]
fn the_closing_glass_settles_with_its_shape() {
    for size in [[360.0, 180.0], [400.0, 314.0], [300.0, 44.0], [220.0, 32.0]] {
        let mut m = IslandMotion::new(REST, Some((1, size)), &[]);
        assert_eq!(glass(&m), 1.0, "{size:?}");
        m.want(REST, None, &[]);
        assert_eq!(glass(&m), 1.0, "{size:?}: it jumps as it starts");
        let (mut last, mut settled) = (1.0, false);
        while step(&mut m, Pointer::default(), DT) {
            let (now, [w, h]) = (glass(&m), m.size());
            let at = format!("{size:?} at {w} x {h}: from {last} to {now}");
            assert!(now <= last + 1e-6 && last - now < 0.16, "{at}");
            let there = (w - REST[0]).abs().max((h - REST[1]).abs()) <= 1.0;
            if there && size[1] > REST[1] + CLOSING_LEAST {
                assert_eq!(now, 0.0, "{at}");
                settled = true;
            }
            last = now;
        }
        assert_eq!(last, 0.0);
        assert!(settled || size[1] <= REST[1] + CLOSING_LEAST);
    }
}

/// Turned round at any moment, by the same content or a lower one, it goes on from where it is.
#[test]
fn the_glass_turned_round_goes_on_from_where_it_is() {
    for size in [BIG.unwrap().1, [300.0, 44.0]] {
        for turn in 0..90 {
            let mut m = IslandMotion::new(REST, BIG, &[]);
            for (content, frames) in [(None, turn), (Some((2, size)), 200)] {
                let before = glass(&m);
                m.want(REST, content, &[]);
                assert!(
                    (glass(&m) - before).abs() < 0.02,
                    "turn {turn}: at the turn"
                );
                for _ in 0..frames {
                    let last = glass(&m);
                    step(&mut m, Pointer::default(), DT);
                    let now = glass(&m);
                    assert!(
                        (now - last).abs() < 0.25,
                        "turn {turn}: from {last} to {now}"
                    );
                }
            }
            assert_eq!(glass(&m), 1.0, "turn {turn}");
        }
    }
}
