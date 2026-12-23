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
    let lenses = m.lenses(&frame, Material::CLEAR, 1.0, [0.5; 3]);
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
        for (part, mut lens) in m.lenses(&m.frame(AT), Material::CLEAR, 1.0, [0.0; 3]) {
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
