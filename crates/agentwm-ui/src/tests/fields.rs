use super::*;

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
