//! Unit tests of the island: what it shows, its texts, and its list against the library's.

use agentwm_gfx::design;
use agentwm_ui::{Node, SelectOption, highlight_fill, select_list, text_style, ts};

use super::{content::*, *};
use crate::own_ui::OwnUi;

fn question() -> Content {
    Content::Question {
        agent: "claude".into(),
        what: "x".into(),
        reason: String::new(),
    }
}

#[test]
fn a_question_takes_the_island_first_and_the_rest_waits_beside_it() {
    let q = question();
    let w = wants(true, Some(&q), Some("bad"), None, None, true, None);
    assert_eq!(w.main, q);
    assert!(w.bang, "the error waits as the \"!\"");
    assert!(w.share);
    // An open error, then a closed one.
    let w = wants(true, None, Some("bad"), None, None, false, None);
    assert!(matches!(w.main, Content::Error { .. }) && !w.bang);
    let w = wants(
        true,
        None,
        Some("bad"),
        Some("bad"),
        None,
        false,
        Some("t".into()),
    );
    assert_eq!(
        w.main,
        Content::Rest {
            title: Some("t".into())
        }
    );
    assert!(w.bang);
    // A different error opens again.
    let w = wants(true, None, Some("worse"), Some("bad"), None, false, None);
    assert!(matches!(w.main, Content::Error { .. }));
    // Sharing changes nothing the island shows: the dot is beside it.
    for (error, info) in [(None, None), (None, Some("ok")), (Some("bad"), None)] {
        let title = || Some("t".to_string());
        let with = wants(true, None, error, None, info, true, title());
        let without = wants(true, None, error, None, info, false, title());
        assert_eq!(with.main, without.main);
        assert!(with.share && !without.share);
    }
    // Another screen: only the title and the dot.
    let w = wants(
        false,
        Some(&q),
        Some("bad"),
        None,
        None,
        false,
        Some("t".into()),
    );
    assert!(matches!(w.main, Content::Rest { .. }) && !w.bang);
    let w = wants(false, Some(&q), None, None, None, true, None);
    assert!(matches!(w.main, Content::Rest { .. }) && w.share);
}

#[test]
fn long_titles_are_cut_with_an_ellipsis_and_short_ones_kept() {
    let mut own = OwnUi::default();
    let style = text_style(ts::CALLOUT, 600);
    assert_eq!(truncate(&mut own, "Terminal", &style, 260.0), "Terminal");
    let long = "a very long window title that goes on and on and on and never ends at all";
    let cut = truncate(&mut own, long, &style, 260.0);
    assert!(cut.ends_with('…') && cut.len() < long.len(), "{cut}");
    assert!(own.fonts().shape(&cut, &style).width <= 260.0);
    let (_, _, size) = node(
        &mut own,
        &Content::Rest {
            title: Some(long.into()),
        },
        1000.0,
    );
    assert!(
        size[0] <= TITLE_MAX + 2.0 * TITLE_PAD + 1.0 && size[1] == REST_H,
        "{size:?}"
    );
    let (_, _, empty) = node(&mut own, &Content::Rest { title: None }, 1000.0);
    assert_eq!(empty, [EMPTY_W, REST_H]);
}

#[test]
fn the_question_lists_its_answers_as_rows_with_their_keys() {
    let mut own = OwnUi::default();
    let (_, hits, size) = node(&mut own, &question(), 1000.0);
    let rows: Vec<_> = hits
        .iter()
        .filter(|(h, _)| matches!(h, Hit::Row(_)))
        .collect();
    assert_eq!(rows.len(), 5);
    assert_eq!(QUESTION_ROWS[QUESTION_START].0, "Bir kez");
    for w in rows.windows(2) {
        assert!(w[1].1[1] > w[0].1[1], "top to bottom");
    }
    let last = rows.last().unwrap().1;
    assert!(last[1] + last[3] <= size[1], "{last:?} in {size:?}");
    assert_eq!(size[0], LIST_W);
}

/// The island's rows (words, with the highlight's own picture under them) are, pixel for
/// pixel, what a program's select list of the same options paints in the same place: the
/// start row, a hovered and a pressed one, in both appearances.
#[test]
fn the_answers_are_drawn_as_every_other_select_list() {
    let step = Content::HandOver {
        agent: "claude".into(),
        text: "x".into(),
    };
    let cases = [
        (question(), &QUESTION_ROWS[..], 3),
        (step, &HAND_OVER_ROWS[..], 1),
    ];
    for (content, answers, other) in cases {
        for (ink, how) in [0, 1]
            .into_iter()
            .flat_map(|i| ["keyed", "hover", "press"].map(|h| (i, h)))
        {
            let tone = f32::from(ink);
            let row = if how == "keyed" { 1 } else { other };
            let mut hl = Highlight::on(Some(row));
            if how != "keyed" {
                hl.pointer(Some(row));
                hl.pressed = how == "press";
            }
            let mut own = OwnUi::default();
            let keyed = (how == "keyed").then_some(row);
            let key = (content.clone(), ink, 1000);
            let built = build(&mut own, "words", key, 1000.0, 1, keyed, (false, false));
            let place = |i: usize| built.hits.iter().find(|h| h.0 == Hit::Row(i)).unwrap().1;
            let rect = place(row);
            let (shown, colour, alpha, _) =
                highlight_fill(&hl, rect, rect, rect, tone, 1.0).unwrap();
            assert_eq!(shown, rect);
            let fill = Node::Fill {
                size: [rect[2], rect[3]],
                radius: design::ROW_RADIUS,
                colour,
            };
            own.paint("fill", &fill, 1, tone);

            // The library's own, moved by its own pointer.
            let mut ui = agentwm_ui::Ui::new(agentwm_ui::Fonts::system());
            let options = answers.iter().map(|(label, hint)| SelectOption {
                label: label.to_string(),
                disabled: false,
                hint: Some(hint.to_string()),
            });
            let first = place(0);
            let list = select_list(9, options.collect(), LIST_W - 2.0 * LIST_PAD, 1, false);
            let lay = |ui: &mut agentwm_ui::Ui| ui.layout(&list, [first[0], first[1]], tone);
            if how != "keyed" {
                for down in [false, how == "press"] {
                    let items = lay(&mut ui);
                    let at = Some([rect[0] + 40.0, rect[1] + 20.0]);
                    ui.step(&items, Pointer { at, down }, 0.01);
                }
            }
            let items = lay(&mut ui);
            // The row under the pointer shows the lit words.
            let lit = how != "keyed" && build_lit(&mut own, "lit", &built, 1000.0, 1).is_some();
            let (words, w) = own.pixels("words");
            let lit = if lit { own.pixels("lit").0 } else { words };
            let mut want = vec![[0.0; 4]; words.len()];
            ui.paint(&items, 1.0, &mut want, w);

            let (fill, fill_w) = own.pixels("fill");
            let corner = [rect[0].round() as usize, rect[1].round() as usize];
            let (mut most, mut inked) = (0.0f32, 0);
            for y in first[1] as usize..built.size[1] as usize {
                for x in 0..w {
                    let on_row = (rect[1]..rect[1] + rect[3]).contains(&(y as f32));
                    let mut p = if on_row { lit } else { words }[y * w + x];
                    let (fx, fy) = (x.wrapping_sub(corner[0]), y.wrapping_sub(corner[1]));
                    if fx < fill_w && fy < fill.len() / fill_w {
                        let under = 1.0 - p[3];
                        let f = fill[fy * fill_w + fx];
                        (0..4).for_each(|i| p[i] += f[i] * alpha * under);
                    }
                    let q = want[y * w + x];
                    inked += usize::from(q[3] > 0.3);
                    (0..4).for_each(|i| most = most.max((p[i] - q[i]).abs()));
                }
            }
            assert!(inked > 200, "{how} {ink}: {inked} pixels inked");
            assert!(
                most < 1.5 / 255.0,
                "{how} {ink}: off by {most}, rows at {first:?}"
            );
        }
    }
}

#[test]
fn the_list_highlight_stays_in_one_row_and_inside_the_body_as_it_grows() {
    let mut own = OwnUi::default();
    let (_, hits, size) = node(&mut own, &question(), 1000.0);
    let rows: Vec<[f32; 4]> = hits
        .iter()
        .filter_map(|(h, r)| matches!(h, Hit::Row(_)).then_some(*r))
        .collect();
    // Rows touch, LIST_PAD in from the sides, and the corner is concentric with theirs.
    for w in rows.windows(2) {
        assert_eq!(w[0][1] + w[0][3], w[1][1]);
    }
    assert_eq!(rows[0][0], LIST_PAD);
    assert_eq!(rows[0][0] + rows[0][2], size[0] - LIST_PAD);
    assert_eq!(
        design::LIST_RADIUS,
        design::concentric(design::ROW_RADIUS, LIST_PAD)
    );
    // On the springs from the resting pill to the list, for every row the keys reach.
    let screen_w = 1280.0;
    let at = [((screen_w - size[0]) / 2.0).round(), TOP];
    let middle = [screen_w / 2.0, TOP];
    let mut motion = IslandMotion::new([EMPTY_W, REST_H], None, &[]);
    motion.want([EMPTY_W, REST_H], Some((1, size)), &[]);
    for frame in 0..200 {
        let shown = motion.frame(middle);
        motion.step(&shown, |_| Pointer::default(), 1.0 / 144.0);
        let body = motion.frame(middle).body;
        let inner = design::inset(body, LIST_PAD);
        for (row, r) in rows.iter().enumerate() {
            let rect = [at[0] + r[0], at[1] + r[1], r[2], r[3]];
            let hl = Highlight::on(Some(row));
            let Some((shown, ..)) = highlight_fill(&hl, rect, rect, inner, 1.0, 1.0) else {
                continue;
            };
            let within = |a: [f32; 4], b: [f32; 4]| {
                a[0] >= b[0] - 1e-3
                    && a[1] >= b[1] - 1e-3
                    && a[0] + a[2] <= b[0] + b[2] + 1e-3
                    && a[1] + a[3] <= b[1] + b[3] + 1e-3
            };
            assert!(within(shown, inner), "frame {frame} row {row}");
            assert!(within(shown, rect), "frame {frame} row {row}: one row only");
        }
    }
}

/// Only the user's own pointer moves the panels' glint: input sent over IPC in a real session leaves
/// it where the user's is, or unlit.
#[test]
fn synthetic_input_in_a_real_session_moves_no_glint() {
    use crate::{BackendKind, input::may_grant};
    let (users, sent) = (Some(Point::from((10.0, 20.0))), Point::from((300.0, 40.0)));
    for was in [None, users] {
        let after = |synthetic, backend| lit_from(was, sent, may_grant(synthetic, backend));
        assert_eq!(after(true, BackendKind::Tty), was);
        assert_eq!(after(false, BackendKind::Tty), Some(sent));
        // The nested and headless backends, where tests stand in for the user.
        assert_eq!(after(true, BackendKind::Headless), Some(sent));
    }
}
