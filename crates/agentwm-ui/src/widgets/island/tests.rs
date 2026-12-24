use super::*;

const ID: u32 = 500;
const AREA: [f32; 2] = [800.0, 300.0];
const DT: f32 = 1.0 / 144.0;
const RED: Rgb = [0.9, 0.1, 0.1];

fn ui() -> Ui {
    Ui::new(agentwm_text::Fonts::from_env_dirs())
}

fn bang() -> Islet {
    Islet {
        id: 510,
        side: Side::Left,
        tint: Some(RED),
        mark: IsletMark::Word("!".into()),
    }
}

fn dot() -> Islet {
    Islet {
        id: 511,
        side: Side::Right,
        tint: None,
        mark: IsletMark::Dot(RED),
    }
}

fn message() -> Node {
    Node::Row {
        children: vec![
            Node::Text {
                text: "A long message that needs room".into(),
                style: text_style(ts::BODY, 500),
                colour: Colour::TEXT,
            },
            icon_button(520, Icon::Close, 32.0, Colour::TEXT),
        ],
        gap: 12.0,
        pad: [12.0, 12.0, 12.0, 20.0],
        align: Align::Center,
    }
}

fn list() -> Node {
    let opt = |l: &str, h: &str| SelectOption {
        label: l.into(),
        disabled: false,
        hint: Some(h.into()),
    };
    Node::Column {
        children: vec![select_list(
            530,
            vec![opt("Deny", "1"), opt("Once", "2"), opt("Always", "3")],
            300.0,
            1,
            true,
        )],
        gap: 0.0,
        pad: [agentwm_gfx::design::LIST_INSET; 4],
        align: Align::Start,
    }
}

fn node(content: Option<Node>, islets: Vec<Islet>) -> Node {
    island(
        ID,
        "A window title much longer than the island can ever hold at rest",
        200.0,
        Size::Small,
        Material::CLEAR,
        content,
        islets,
        AREA,
    )
}

fn body(items: &[Item]) -> [f32; 4] {
    items
        .iter()
        .find_map(|i| match i {
            Item::Island { body, .. } => Some(*body),
            _ => None,
        })
        .unwrap()
}

/// Lays out and steps `frames` times with `pointer`; true if the last step moved.
fn run(ui: &mut Ui, n: &Node, pointer: Pointer, frames: usize) -> bool {
    let mut moving = false;
    for _ in 0..frames {
        let items = ui.layout(n, [0.0, 0.0], 1.0);
        moving = ui.step(&items, pointer, DT);
    }
    moving
}

fn at(p: [f32; 2], down: bool) -> Pointer {
    Pointer { at: Some(p), down }
}

fn centre(b: [f32; 4]) -> [f32; 2] {
    [b[0] + b[2] / 2.0, b[1] + b[3] / 2.0]
}

#[test]
fn at_rest_it_is_the_kits_button_with_its_title_cut_short() {
    let mut ui = ui();
    let n = node(None, vec![]);
    let items = ui.layout(&n, [0.0, 0.0], 1.0);
    let b = body(&items);
    assert_eq!(b[3], 32.0);
    assert!(b[2] <= 200.0 + 2.0 * 17.0 + 0.5, "{b:?}");
    assert!((b[0] + b[2] / 2.0 - AREA[0] / 2.0).abs() < 1e-3);
    let word = items.iter().find_map(|i| match i {
        Item::Text { run, .. } => Some(run.width),
        _ => None,
    });
    assert!(word.unwrap() <= 200.0);
    // Hover swells it as a Button, a press presses and lights it, a release clicks it.
    run(&mut ui, &n, at(centre(b), false), 30);
    let [hover, _, _] = ui.button_feel(ID).unwrap();
    assert!(hover > 0.5, "hover {hover}");
    run(&mut ui, &n, at(centre(b), true), 6);
    let [_, press, light] = ui.button_feel(ID).unwrap();
    assert!(press > 0.1 && light > 0.3, "press {press} light {light}");
    run(&mut ui, &n, at(centre(b), false), 1);
    assert_eq!(ui.take_clicked_buttons(), vec![ID]);
    // Its lens is the Button's own lens for that body.
    let items = ui.layout(&n, [0.0, 0.0], 1.0);
    let lenses = ui.lenses_with_ids(&items, [0.5; 3]);
    let want = ui.islands[&ID]
        .motion
        .button(None)
        .unwrap()
        .lens(body(&items), None, [0.5; 3]);
    let got = &lenses.iter().find(|(id, _)| *id == ID).unwrap().1;
    assert_eq!(got.hx, want.hx);
    assert_eq!(got.light, want.light);
    // Once still, nothing moves.
    assert!(!run(&mut ui, &n, Pointer::default(), 400));
}

#[test]
fn it_grows_to_hold_content_on_the_morph_springs_and_shrinks_back() {
    let mut ui = ui();
    let rest = node(None, vec![]);
    run(&mut ui, &rest, Pointer::default(), 2);
    let r = body(&ui.layout(&rest, [0.0, 0.0], 1.0));
    let grown = node(Some(message()), vec![]);
    let target = ui.measure(&message());
    let mut widths = Vec::new();
    let mut alphas = Vec::new();
    for _ in 0..200 {
        let items = ui.layout(&grown, [0.0, 0.0], 1.0);
        widths.push(body(&items)[2]);
        if let Some(Item::Island {
            contents, label, ..
        }) = items.first()
        {
            alphas.push((contents.last().map_or(0.0, |c| c.1), label.1));
        }
        ui.step(&items, Pointer::default(), DT);
    }
    assert!(
        widths[1] > r[2] && widths[1] < target[0],
        "{:?}",
        &widths[..4]
    );
    // A little over and back: the kit's morph overshoots along its long side.
    let most = widths.iter().cloned().fold(0.0, f32::max);
    assert!(most > target[0] + 0.5, "most {most} target {}", target[0]);
    assert!((widths.last().unwrap() - target[0]).abs() < 0.01);
    // The content comes in as the label goes, long before the island has its size.
    assert!(alphas[4].0 > 0.01 && alphas[4].0 < 0.3, "{:?}", alphas[4]);
    assert!(alphas[1].1 < 1.0 && alphas[1].1 > 0.9);
    assert!(alphas[20].0 > 0.99);
    assert!(alphas[40].1 == 0.0);
    assert!((alphas.last().unwrap().0 - 1.0).abs() < 1e-3);
    // While grown it is not one big button: a press on its body clicks nothing.
    let items = ui.layout(&grown, [0.0, 0.0], 1.0);
    let b = body(&items);
    let spot = [b[0] + 8.0, b[1] + b[3] / 2.0];
    run(&mut ui, &grown, at(spot, true), 3);
    run(&mut ui, &grown, at(spot, false), 3);
    assert!(ui.take_clicked_buttons().is_empty());
    assert_eq!(ui.button_feel(ID).unwrap()[1], 0.0);
    // Its close button is a flat button of its own (no glass on glass), with its hover
    // and press.
    let close = items
        .iter()
        .find_map(|i| match i {
            Item::IconButton { id: 520, rect, .. } => Some(*rect),
            _ => None,
        })
        .unwrap();
    run(&mut ui, &grown, at(centre(close), false), 20);
    assert_eq!(ui.icon_button_state(520), Some((true, false)));
    assert_eq!(
        ui.button_feel(ID).unwrap()[0],
        0.0,
        "the island itself does not swell"
    );
    run(&mut ui, &grown, at(centre(close), true), 3);
    run(&mut ui, &grown, at(centre(close), false), 1);
    assert_eq!(ui.take_clicked_buttons(), vec![520]);
    // Shrinking back.
    assert!(!run(&mut ui, &rest, Pointer::default(), 400));
    let b = body(&ui.layout(&rest, [0.0, 0.0], 1.0));
    assert!((b[2] - r[2]).abs() < 0.01 && (b[3] - r[3]).abs() < 0.01);
}

#[test]
fn content_never_shows_outside_the_glass_while_it_grows() {
    let mut ui = ui();
    run(&mut ui, &node(None, vec![]), Pointer::default(), 2);
    let grown = node(Some(message()), vec![]);
    let (w, h) = (AREA[0] as usize, 120);
    let mut painted_any = false;
    for frame in 0..80 {
        let items = ui.layout(&grown, [0.0, 0.0], 1.0);
        ui.step(&items, Pointer::default(), DT);
        let items = ui.layout(&grown, [0.0, 0.0], 1.0);
        let Some(Item::Island { body, radius, .. }) = items.first().cloned() else {
            panic!()
        };
        let mut layer = vec![[0.0f32; 4]; w * h];
        ui.paint(&items, 1.0, &mut layer, w);
        for y in 0..h {
            for x in 0..w {
                if layer[y * w + x][3] <= 0.02 {
                    continue;
                }
                painted_any = true;
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                assert!(
                    Button::over(
                        [body[0] - 1.0, body[1] - 1.0, body[2] + 2.0, body[3] + 2.0],
                        radius + 1.0,
                        p
                    ),
                    "frame {frame}: ink at {p:?} outside {body:?}"
                );
            }
        }
    }
    assert!(painted_any);
}

#[test]
fn the_close_button_inside_the_glass_is_flat_with_no_glass_of_its_own() {
    let mut ui = ui();
    run(&mut ui, &node(None, vec![]), Pointer::default(), 2);
    let grown = node(Some(message()), vec![]);
    run(&mut ui, &grown, Pointer::default(), 300);
    let items = ui.layout(&grown, [0.0, 0.0], 1.0);
    let ids: Vec<u32> = ui
        .lenses_with_ids(&items, [0.5; 3])
        .iter()
        .map(|l| l.0)
        .collect();
    assert_eq!(ids, vec![ID]);
    let close = items
        .iter()
        .find_map(|i| match i {
            Item::IconButton { rect, .. } => Some(*rect),
            _ => None,
        })
        .unwrap();
    // At rest only its mark; under the pointer a faint round fill, stronger when pressed.
    let (w, h) = (AREA[0] as usize, 120);
    let fill_at = |ui: &mut Ui| {
        let items = ui.layout(&grown, [0.0, 0.0], 1.0);
        let mut layer = vec![[0.0f32; 4]; w * h];
        ui.paint(&items, 1.0, &mut layer, w);
        layer[(close[1] + 3.0) as usize * w + (close[0] + close[2] / 2.0) as usize][3]
    };
    let rest = fill_at(&mut ui);
    run(&mut ui, &grown, at(centre(close), false), 2);
    let hover = fill_at(&mut ui);
    run(&mut ui, &grown, at(centre(close), true), 2);
    let press = fill_at(&mut ui);
    assert!(
        rest < 0.005 && hover > rest + 0.02 && press > hover + 0.01,
        "{rest} {hover} {press}"
    );
}
#[test]
fn islets_bud_off_as_droplets_and_melt_back_in() {
    let mut ui = ui();
    let plain = node(None, vec![]);
    run(&mut ui, &plain, Pointer::default(), 2);
    let both = node(None, vec![bang(), dot()]);
    let mut necked = false;
    let mut dropped = false;
    let mut parts = Vec::new();
    for _ in 0..200 {
        let items = ui.layout(&both, [0.0, 0.0], 1.0);
        let lenses = ui.lenses_with_ids(&items, [0.5; 3]);
        let main = &lenses.iter().find(|l| l.0 == ID).unwrap().1;
        if let Some(b) = main.blob {
            necked |= b.neck.is_some() && b.material.unwrap().color == Some(RED);
            assert!(b.x < 0.0, "the bang is on the left");
        }
        dropped |= main.droplets.iter().any(|d| d[0] > 0.0);
        parts.push(ui.island_now(ID).unwrap().1);
        ui.step(&items, Pointer::default(), DT);
    }
    assert!(necked && dropped);
    assert!(
        parts[1].iter().all(|p| p.1 > 0.0 && p.1 < 0.2),
        "{:?}",
        parts[1]
    );
    assert!(parts.last().unwrap().iter().all(|p| p.1 == 1.0));
    // Apart, each islet is a button of its own with its own lens: red glass for the bang.
    let items = ui.layout(&both, [0.0, 0.0], 1.0);
    let lenses = ui.lenses_with_ids(&items, [0.5; 3]);
    let main = &lenses.iter().find(|l| l.0 == ID).unwrap().1;
    assert!(main.blob.is_none() && main.droplets.is_empty());
    let red = &lenses.iter().find(|l| l.0 == 510).unwrap().1;
    assert_eq!(red.color, RED);
    assert!(lenses.iter().any(|l| l.0 == 511));
    let Item::Island {
        islets, body: b, ..
    } = &items[0]
    else {
        panic!()
    };
    let left = islets.iter().find(|i| i.id == 510).unwrap();
    assert!(left.centre[0] + left.r <= b[0] - IslandMotion::GAP + 0.01);
    let c = left.centre;
    run(&mut ui, &both, at(c, false), 20);
    assert!(ui.button_feel(510).unwrap()[0] > 0.5);
    run(&mut ui, &both, at(c, true), 3);
    run(&mut ui, &both, at(c, false), 1);
    assert_eq!(ui.take_clicked_buttons(), vec![510]);
    // Taken away, it melts back into the body and is gone.
    let only_dot = node(None, vec![dot()]);
    run(&mut ui, &only_dot, Pointer::default(), 4);
    let (_, p) = ui.island_now(ID).unwrap();
    assert!(p.iter().any(|&(id, s)| id == 510 && s < 1.0 && s > 0.0));
    assert!(!run(&mut ui, &only_dot, Pointer::default(), 400));
    let (_, p) = ui.island_now(ID).unwrap();
    assert_eq!(p, vec![(511, 1.0)]);
    // Both islets stay beside it while it is grown.
    let grown = node(Some(message()), vec![bang(), dot()]);
    run(&mut ui, &grown, Pointer::default(), 400);
    let items = ui.layout(&grown, [0.0, 0.0], 1.0);
    let Item::Island {
        islets, body: b, ..
    } = &items[0]
    else {
        panic!()
    };
    assert_eq!(islets.len(), 2);
    assert!(islets.iter().all(|i| i.apart));
    let right = islets.iter().find(|i| i.id == 511).unwrap();
    assert!(right.centre[0] - right.r >= b[0] + b[2] + IslandMotion::GAP - 0.01);
}

#[test]
fn the_list_is_the_selects_rows_answering_pointer_and_keys() {
    let mut ui = ui();
    run(&mut ui, &node(None, vec![]), Pointer::default(), 2);
    let n = node(Some(list()), vec![]);
    run(&mut ui, &n, Pointer::default(), 300);
    assert_eq!(ui.list_highlighted(530), Some(1));
    let items = ui.layout(&n, [0.0, 0.0], 1.0);
    let rows = items
        .iter()
        .find_map(|i| match i {
            Item::SelectList { rows, .. } => Some(rows.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(rows[0].3[3], SELECT_OPTION_H);
    assert!(rows.iter().all(|r| r.1.is_some()));
    // Hover moves the highlight; a click chooses.
    let third = centre(rows[2].3);
    run(&mut ui, &n, at(third, false), 2);
    assert_eq!(ui.list_highlighted(530), Some(2));
    run(&mut ui, &n, at(third, true), 2);
    run(&mut ui, &n, at(third, false), 1);
    assert_eq!(ui.take_chosen(), vec![(530, Some(2))]);
    // Keys: arrows move it (the resting pointer does not take it back), Enter chooses, a
    // number chooses its row, Escape dismisses.
    let items = ui.layout(&n, [0.0, 0.0], 1.0);
    assert!(ui.key(&items, Key::Up));
    run(&mut ui, &n, at(third, false), 2);
    assert_eq!(ui.list_highlighted(530), Some(1));
    let items = ui.layout(&n, [0.0, 0.0], 1.0);
    ui.key(&items, Key::Up);
    ui.key(&items, Key::Up);
    assert_eq!(ui.list_highlighted(530), Some(0));
    ui.key(&items, Key::Enter);
    ui.key(&items, Key::Char('3'));
    ui.key(&items, Key::Char('9'));
    ui.key(&items, Key::Escape);
    assert_eq!(
        ui.take_chosen(),
        vec![(530, Some(0)), (530, Some(2)), (530, None)]
    );
    // The highlighted row is painted with the Select's highlight pill.
    let items = ui.layout(&n, [0.0, 0.0], 1.0);
    let (w, h) = (AREA[0] as usize, 200);
    let mut layer = vec![[0.0f32; 4]; w * h];
    ui.paint(&items, 1.0, &mut layer, w);
    let items2 = ui.layout(&n, [0.0, 0.0], 1.0);
    let rows = items2
        .iter()
        .find_map(|i| match i {
            Item::SelectList { rows, .. } => Some(rows.clone()),
            _ => None,
        })
        .unwrap();
    let px = |r: [f32; 4]| layer[(r[1] + 4.0) as usize * w + (r[0] + 4.0) as usize][3];
    assert!(px(rows[2].3) > 0.02, "highlight on row 3");
    assert!(px(rows[0].3) < 0.005, "no highlight on row 1");
}

#[test]
fn a_hosted_list_paints_its_words_and_leaves_the_highlight_to_its_host() {
    let mut ui = ui();
    let n = list();
    let (w, h) = (316, 136);
    let mut painted = |hl: design::Highlight| {
        ui.set_list_highlight(530, hl, false);
        let items = ui.layout(&n, [0.0, 0.0], 0.0);
        let mut layer = vec![[0.0f32; 4]; w * h];
        ui.paint(&items, 1.0, &mut layer, w);
        assert!(ui.painted_highlights().is_empty());
        layer
    };
    let none = painted(design::Highlight::default());
    let mut over = design::Highlight::default();
    over.pointer(Some(1));
    assert_eq!(painted(over), none, "a hover changes no word");
    let keyed = painted(design::Highlight::on(Some(1)));
    let row = |l: &[[f32; 4]], i: usize| l[(8 + i * 40) * w..(48 + i * 40) * w].to_vec();
    assert_ne!(row(&keyed, 1), row(&none, 1), "the selection's ink");
    assert_eq!(row(&keyed, 0), row(&none, 0));
    let corner = row(&keyed, 1)[20 * w + 12];
    assert_eq!(corner[3], 0.0, "no fill under the words");
}

#[test]
fn a_new_content_fades_the_old_out_while_the_island_morphs() {
    let mut ui = ui();
    let a = node(Some(message()), vec![]);
    run(&mut ui, &a, Pointer::default(), 300);
    let b = node(Some(list()), vec![]);
    run(&mut ui, &b, Pointer::default(), 3);
    let items = ui.layout(&b, [0.0, 0.0], 1.0);
    let Item::Island { contents, .. } = &items[0] else {
        panic!()
    };
    assert!(contents[0].1 < 1.0 && contents[0].1 > 0.0);
    assert!(!run(&mut ui, &b, Pointer::default(), 400));
    let items = ui.layout(&b, [0.0, 0.0], 1.0);
    let Item::Island { contents, .. } = &items[0] else {
        panic!()
    };
    assert_eq!(contents.len(), 1);
}

fn list_with(id: u32, words: &[&str]) -> Node {
    Node::Column {
        children: vec![select_list(
            id,
            words
                .iter()
                .map(|w| SelectOption {
                    label: (*w).into(),
                    disabled: false,
                    hint: None,
                })
                .collect(),
            300.0,
            1,
            true,
        )],
        gap: 0.0,
        pad: [agentwm_gfx::design::LIST_INSET; 4],
        align: Align::Start,
    }
}

fn rows_of(items: &[Item]) -> Vec<[f32; 4]> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::SelectList { rows, .. } => Some(rows.iter().map(|r| r.3)),
            _ => None,
        })
        .flatten()
        .collect()
}

fn within(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] >= b[0] - 1e-3
        && a[1] >= b[1] - 1e-3
        && a[0] + a[2] <= b[0] + b[2] + 1e-3
        && a[1] + a[3] <= b[1] + b[3] + 1e-3
}

#[test]
fn the_highlight_lies_inside_the_body_on_one_row_while_it_opens_moves_and_crossfades() {
    let mut ui = ui();
    let a = node(Some(list_with(530, &["Deny", "Once", "Always"])), vec![]);
    let b = node(Some(list_with(531, &["Done", "Will not"])), vec![]);
    // Where the rows end up, to aim the pointer at.
    let mut probe = Ui::new(agentwm_text::Fonts::from_env_dirs());
    run(&mut probe, &a, Pointer::default(), 400);
    let aim = rows_of(&probe.layout(&a, [0.0, 0.0], 1.0));
    run(&mut ui, &node(None, vec![]), Pointer::default(), 2);
    let (w, h) = (AREA[0] as usize, 220);
    let mut seen = 0;
    let mut frames = 0;
    for (n, count) in [(&a, 240), (&b, 120), (&a, 120)] {
        for f in 0..count {
            // The pointer walks down the rows and back, a row every few frames.
            let row = (f / 6) % aim.len();
            let pointer = at(centre(aim[row]), false);
            let items = ui.layout(n, [0.0, 0.0], 1.0);
            ui.step(&items, pointer, DT);
            let items = ui.layout(n, [0.0, 0.0], 1.0);
            let body = body(&items);
            let inner = agentwm_gfx::design::inset(body, agentwm_gfx::design::LIST_INSET);
            let rows = rows_of(&items);
            let mut layer = vec![[0.0f32; 4]; w * h];
            ui.paint(&items, 1.0, &mut layer, w);
            let painted = ui.painted_highlights();
            assert!(painted.len() <= 1, "frame {frames}: {painted:?}");
            for p in painted {
                assert_eq!(p.inner, inner, "frame {frames}");
                assert!(
                    within(p.rect, inner),
                    "frame {frames}: {p:?} out of {inner:?}"
                );
                assert!(rows.contains(&p.slot), "frame {frames}: not a row");
                assert!(within(p.rect, p.slot), "frame {frames}: over two rows");
                seen += 1;
            }
            frames += 1;
        }
    }
    assert!(seen > 200, "{seen}");
}

#[test]
fn the_highlight_fades_when_the_pointer_leaves_and_comes_back_on_a_key() {
    let mut ui = ui();
    let selection = Tokens::DARK.selection;
    let hover = Tokens::DARK.highlight;
    let n = node(Some(list()), vec![]);
    run(&mut ui, &n, Pointer::default(), 400);
    let rows = rows_of(&ui.layout(&n, [0.0, 0.0], 1.0));
    run(&mut ui, &n, at(centre(rows[2]), false), 2);
    assert_eq!(ui.list_highlighted(530), Some(2));
    let (w, h) = (AREA[0] as usize, 220);
    let paint = |ui: &mut Ui| {
        let items = ui.layout(&n, [0.0, 0.0], 1.0);
        let mut layer = vec![[0.0f32; 4]; w * h];
        ui.paint(&items, 1.0, &mut layer, w);
        ui.painted_highlights().to_vec()
    };
    let on = paint(&mut ui);
    assert_eq!(on.len(), 1);
    assert_eq!(on[0].alpha, hover.alpha, "the pointer's is the hover");
    // Off the list: it fades out within the fade time.
    let away = at([5.0, 200.0], false);
    run(&mut ui, &n, away, 3);
    let fading = paint(&mut ui);
    assert!(fading.len() == 1 && fading[0].alpha < on[0].alpha);
    run(&mut ui, &n, away, 30);
    assert_eq!(ui.list_highlighted(530), None);
    assert!(paint(&mut ui).is_empty());
    assert!(
        !run(&mut ui, &n, away, 2),
        "nothing moves once it has faded"
    );
    // An arrow brings it back on its row, as the soft neutral selection, stronger than hover.
    let items = ui.layout(&n, [0.0, 0.0], 1.0);
    assert!(ui.key(&items, Key::Down));
    assert_eq!(ui.list_highlighted(530), Some(2));
    let back = paint(&mut ui);
    assert_eq!(back.len(), 1);
    assert_eq!(
        (back[0].colour, back[0].alpha),
        (selection.color, selection.alpha)
    );
    assert!(back[0].alpha > on[0].alpha * 1.5);
    let [r, g, b] = back[0].colour;
    assert!(r == g && g == b);
    assert_eq!(back[0].slot, rows[2]);
    let items = ui.layout(&n, [0.0, 0.0], 1.0);
    ui.key(&items, Key::Up);
    assert_eq!(ui.list_highlighted(530), Some(1));
    // A press on a row is a step stronger than the hover.
    run(&mut ui, &n, at(centre(rows[0]), false), 2);
    let hover = paint(&mut ui)[0].alpha;
    run(&mut ui, &n, at(centre(rows[0]), true), 2);
    let pressed = paint(&mut ui)[0].alpha;
    assert!(pressed > hover * 1.4, "{hover} {pressed}");
}

#[test]
fn the_islands_own_feel_is_off_while_its_content_is_open() {
    let mut ui = ui();
    let rest = node(None, vec![]);
    run(&mut ui, &rest, Pointer::default(), 2);
    let b = body(&ui.layout(&rest, [0.0, 0.0], 1.0));
    run(&mut ui, &rest, at(centre(b), false), 60);
    assert!(
        ui.button_feel(ID).unwrap()[0] > 0.5,
        "at rest it is a button"
    );
    let open = node(Some(list()), vec![]);
    run(&mut ui, &open, Pointer::default(), 400);
    let items = ui.layout(&open, [0.0, 0.0], 1.0);
    let b = body(&items);
    let rows = rows_of(&items);
    // Over the body's edge, then over a row and pressing: only the row answers.
    for spot in [[b[0] + 3.0, b[1] + b[3] / 2.0], centre(rows[0])] {
        for down in [false, true] {
            run(&mut ui, &open, at(spot, down), 30);
            assert_eq!(ui.button_feel(ID).unwrap(), [0.0; 3], "{spot:?} {down}");
        }
        run(&mut ui, &open, at(spot, false), 2);
    }
    ui.take_chosen();
}

#[test]
fn the_motion_alone_gives_the_nodes_shapes_glass_and_opacities() {
    let mut ui = ui();
    let rest = node(None, vec![]);
    let size = |b: [f32; 4]| [b[2], b[3]];
    let small = size(body(&ui.layout(&rest, [0.0, 0.0], 1.0)));
    let mut alone = IslandMotion::new(small, None, &[]);
    let hang = [AREA[0] / 2.0, 0.0];
    let over = at([AREA[0] / 2.0, 16.0], false);
    let mut seen = (false, false, false);
    for (key, content, islets, pointer, frames) in [
        (0, None, vec![], over, 40),
        (0, None, vec![bang(), dot()], over, 120),
        (1, Some(message()), vec![bang(), dot()], over, 200),
        (2, Some(list()), vec![dot()], Pointer::default(), 200),
        (0, None, vec![bang()], Pointer::default(), 300),
    ] {
        let big = content.as_ref().map(|c| (key, ui.measure(c)));
        let wants: Vec<IsletWant> = islets
            .iter()
            .map(|i| IsletWant {
                id: i.id,
                side: i.side,
                tint: i.tint,
            })
            .collect();
        let n = node(content, islets);
        for f in 0..frames {
            alone.want(small, big, &wants);
            let items = ui.layout(&n, [0.0, 0.0], 1.0);
            let Item::Island {
                label, contents, ..
            } = &items[0]
            else {
                panic!()
            };
            let frame = alone.frame(hang);
            assert_eq!(Some(&frame), island_frame(&items[0]).as_ref(), "{key} {f}");
            let fades = alone.fades();
            assert_eq!(label.1, fades.label, "{key} {f}");
            let shown: Vec<f32> = [fades.leaving, fades.content]
                .into_iter()
                .flatten()
                .map(|c| c.1)
                .filter(|a| *a > 0.004)
                .collect();
            let node_shown: Vec<f32> = contents.iter().map(|c| c.1).collect();
            assert_eq!(node_shown, shown, "{key} {f}");
            let lenses: Vec<(u32, Lens)> = alone
                .lenses(&frame, Material::CLEAR, [0.5; 3])
                .into_iter()
                .map(|(part, l)| (part.unwrap_or(ID), l))
                .collect();
            assert_eq!(ui.lenses_with_ids(&items, [0.5; 3]), lenses, "{key} {f}");
            seen.0 |= lenses[0].1.blob.is_some();
            seen.1 |= lenses.len() == 3;
            seen.2 |= fades.leaving.is_some();
            let moved = ui.step(&items, pointer, DT);
            assert_eq!(alone.step(&frame, |_| pointer, DT), moved, "{key} {f}");
        }
    }
    assert!(!alone.moving());
    assert_eq!(seen, (true, true, true));
}
