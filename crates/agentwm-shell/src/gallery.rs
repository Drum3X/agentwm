use agentwm_text::Style;
use agentwm_ui::{Align, Colour, Node, text_style, ts};

use crate::{clock, today, wall_time};

fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

fn local_now() -> (i32, u8, u8, u8, u8) {
    // SAFETY: time and localtime_r only write into the struct given.
    unsafe {
        let now = wall_time();
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        (
            tm.tm_year + 1900,
            (tm.tm_mon + 1) as u8,
            tm.tm_mday as u8,
            tm.tm_hour as u8,
            tm.tm_min as u8,
        )
    }
}

pub(crate) fn at_days_09(days: i32) -> String {
    let (y, m, d, _, _) = local_now();
    let (y, m, d) = agentwm_gfx::liquid::date_reel::add_days(y, m, d, days);
    format!("{y:04}-{m:02}-{d:02}T09:00")
}

pub(crate) fn in_an_hour() -> String {
    let (y, m, d, h, _) = local_now();
    let hh = h.saturating_add(1).min(23);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:00")
}

pub(crate) fn next_monday_09() -> String {
    let (y, m, d, _, _) = local_now();
    let wday = agentwm_gfx::liquid::date_reel::weekday_sun0(y, m, d) as i32;
    let delta = match (8 - wday) % 7 {
        0 => 7,
        n => n,
    };
    at_days_09(delta)
}

/// A gallery of components as the kit's site shows them: `buttons`, its Button page's props
/// demo (material, tint and size rows).
pub(crate) fn gallery(name: &str) -> Node {
    gallery_with_readout(name, &at_days_09(1), None)
}

/// What of the time gallery page `name` shows: the minute, the day, or nothing.
pub(crate) fn time_shown(name: &str) -> Option<String> {
    match name {
        "slide" => Some(clock()),
        "cards" => Some(today().1.to_string()),
        _ => None,
    }
}

/// What a gallery shows that comes from its own state: the date reel's readout, or the
/// counter demo's range (the tab picked).
pub(crate) fn readout(name: &str, ui: &agentwm_ui::Ui) -> Option<String> {
    match name {
        "counter" => ui
            .tabs_selected(COUNTER_TABS)
            .and_then(|i| RANGES.get(i))
            .map(|r| r.0.to_string()),
        _ => ui.date_reel_readout(160),
    }
}

const COUNTER_TABS: u32 = 170;
const RANGES: [(&str, &str, f64); 4] = [
    ("day", "Day", 8.4),
    ("week", "Week", 52.1),
    ("month", "Month", 214.0),
    ("year", "Year", 2480.0),
];

pub(crate) fn gallery_with_readout(
    name: &str,
    date_reel_default: &str,
    readout: Option<String>,
) -> Node {
    use agentwm_ui::{Material, Size, button};
    let white = Colour::Fixed([1.0; 3]);
    let ink = Colour::Fixed(rgb(23, 23, 23));
    let tinted = |r, g, b| Material::Tinted {
        fill: rgb(r, g, b),
        border: None,
    };
    let row = |children| Node::Row {
        children,
        gap: 10.0,
        pad: [0.0; 4],
        align: Align::Center,
    };
    match name {
        "buttons" => Node::Column {
            children: vec![
                row(vec![
                    button(1, "Clear", Size::Large, Material::CLEAR, Colour::TEXT, None),
                    button(2, "Save", Size::Large, tinted(21, 93, 252), white, None),
                    button(3, "Delete", Size::Large, tinted(236, 0, 63), white, None),
                    button(
                        4,
                        "Share",
                        Size::Large,
                        Material::Tinted {
                            fill: [1.0; 3],
                            border: Some([0.0, 0.0, 0.0, 0.15]),
                        },
                        ink,
                        None,
                    ),
                ]),
                row([0.0, 0.25, 0.5, 0.75, 1.0]
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        button(
                            10 + i as u32,
                            &format!("{t}"),
                            Size::Large,
                            Material::Clear { tint: *t },
                            Colour::TEXT,
                            Some(80.0),
                        )
                    })
                    .collect()),
                row(vec![
                    button(20, "sm", Size::Small, tinted(0, 153, 102), white, None),
                    button(21, "md", Size::Medium, tinted(0, 153, 102), white, None),
                    button(22, "lg", Size::Large, tinted(0, 153, 102), white, None),
                    button(23, "xl", Size::ExtraLarge, tinted(0, 153, 102), white, None),
                ]),
            ],
            gap: 40.0,
            pad: [0.0; 4],
            align: Align::Start,
        },
        "group" => {
            use agentwm_ui::{Icon, Open, group, item};
            let md = Size::Medium;
            let tinted_white = Material::Tinted {
                fill: [1.0; 3],
                border: None,
            };
            Node::Row {
                children: vec![
                    group(
                        30,
                        tinted(23, 23, 23),
                        md,
                        vec![item(31, Icon::ArrowLeft, "Back", Open::Hover, md, white)],
                    ),
                    group(
                        32,
                        tinted_white,
                        md,
                        vec![
                            item(33, Icon::Archive, "Archive", Open::Always, md, ink),
                            item(34, Icon::Flag, "Report", Open::Always, md, ink),
                        ],
                    ),
                    group(
                        35,
                        Material::CLEAR,
                        md,
                        vec![item(
                            36,
                            Icon::Clock,
                            "Snooze",
                            Open::Hover,
                            md,
                            Colour::TEXT,
                        )],
                    ),
                    group(
                        37,
                        tinted_white,
                        md,
                        vec![item(38, Icon::Ellipsis, "", Open::Always, md, ink)],
                    ),
                ],
                gap: 8.0,
                pad: [0.0; 4],
                align: Align::Center,
            }
        }
        "badge" => agentwm_ui::badge(40, "New", rgb(245, 73, 0), [1.0; 3]),
        "cards" => cards(),
        "select" => agentwm_ui::select(
            60,
            "Delivery",
            "Choose a speed",
            vec![
                agentwm_ui::SelectOption {
                    label: "Standard".into(),
                    disabled: false,
                    hint: None,
                },
                agentwm_ui::SelectOption {
                    label: "Express".into(),
                    disabled: false,
                    hint: None,
                },
                agentwm_ui::SelectOption {
                    label: "Same day".into(),
                    disabled: false,
                    hint: None,
                },
                agentwm_ui::SelectOption {
                    label: "Pickup (closed today)".into(),
                    disabled: true,
                    hint: None,
                },
            ],
        ),
        "menu" => {
            use agentwm_ui::{Icon, MenuEntry, dropdown_menu};
            dropdown_menu(
                70,
                "Actions",
                vec![
                    MenuEntry::Action {
                        icon: Some(Icon::Pencil),
                        label: "Rename".into(),
                        destructive: false,
                        disabled: false,
                    },
                    MenuEntry::Action {
                        icon: Some(Icon::Copy),
                        label: "Duplicate".into(),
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
            )
        }
        "tabs" => agentwm_ui::tabs(80, vec!["Day", "Week", "Month", "Year"], 1, Size::Large),
        "popover" => {
            use agentwm_ui::{Icon, PopoverAction, popover};
            popover(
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
            )
        }
        "grow-menu" => {
            use agentwm_ui::{Icon, MenuEntry, menu};
            menu(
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
                    MenuEntry::Action {
                        icon: Some(Icon::Download),
                        label: "Download".into(),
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
            )
        }
        "controls" => {
            use agentwm_ui::{Material, checkbox, slider, switch};
            let label = |text: &str| Node::Text {
                text: text.into(),
                style: text_style(ts::BODY, 500),
                colour: Colour::TEXT,
            };
            Node::Glass {
                id: 100,
                child: Box::new(Node::Column {
                    children: vec![
                        Node::Apart {
                            children: vec![
                                label("Notifications"),
                                switch(101, true, Size::Medium, None),
                            ],
                            length: 260.0,
                            vertical: false,
                            align: Align::Center,
                        },
                        Node::Apart {
                            children: vec![
                                label("Remember me"),
                                Node::Row {
                                    children: vec![
                                        checkbox(102, true, Size::Medium, false, None),
                                        checkbox(103, false, Size::Medium, true, None),
                                    ],
                                    gap: 14.0,
                                    pad: [0.0; 4],
                                    align: Align::Center,
                                },
                            ],
                            length: 260.0,
                            vertical: false,
                            align: Align::Center,
                        },
                        Node::Column {
                            children: vec![
                                label("Volume"),
                                slider(104, 0.5, 260.0, Size::Medium, None),
                            ],
                            gap: 8.0,
                            pad: [0.0; 4],
                            align: Align::Start,
                        },
                    ],
                    gap: 20.0,
                    pad: [22.0, 24.0, 22.0, 24.0],
                    align: Align::Start,
                }),
                radius: Some(28.0),
                min: [308.0, 0.0],
                material: Material::Card,
            }
        }
        "input" => {
            use agentwm_ui::{Icon, input};
            input(
                110,
                "you@example.com",
                Some(Icon::MailOpen),
                true,
                Size::Large,
                320.0,
            )
        }
        "search" => {
            use agentwm_ui::{Icon, SearchItem, SearchLayer, search};
            let item = |label: &str, desc: Option<&str>, kw: &[&str]| SearchItem {
                label: label.into(),
                description: desc.map(String::from),
                keywords: kw.iter().map(|s| (*s).into()).collect(),
            };
            search(
                120,
                "Search",
                vec![
                    SearchLayer {
                        label: "Apps".into(),
                        icon: Icon::Grid,
                        items: vec![
                            item("Calendar", None, &["hijri"]),
                            item("Maps", None, &[]),
                            item("Notes", None, &[]),
                            item("Prayer times", None, &["salah", "adhan"]),
                            item("Qibla", None, &["compass"]),
                            item("Quran", None, &["mushaf"]),
                        ],
                    },
                    SearchLayer {
                        label: "Files".into(),
                        icon: Icon::Folder,
                        items: vec![
                            item("Friday khutbah notes.md", Some("Documents"), &[]),
                            item("Hajj checklist.pdf", Some("Documents"), &[]),
                            item("Ramadan plan.md", Some("Documents"), &[]),
                            item("Zakat sheet.xlsx", Some("Documents"), &[]),
                        ],
                    },
                    SearchLayer {
                        label: "People".into(),
                        icon: Icon::Users,
                        items: vec![
                            item("Bilal ibn Rabah", Some("The first muezzin"), &[]),
                            item("Muadh ibn Jabal", Some("Teacher of Yemen"), &[]),
                            item("Musab ibn Umayr", Some("Envoy to Medina"), &[]),
                            item("Umar ibn al-Khattab", Some("Al-Faruq"), &[]),
                        ],
                    },
                    SearchLayer {
                        label: "Actions".into(),
                        icon: Icon::Zap,
                        items: vec![
                            item("New note", None, &["create", "write"]),
                            item("Give sadaqah", None, &["charity", "donate"]),
                            item("Mute for prayer", None, &["silence", "quiet"]),
                            item("Night mode", None, &["dark"]),
                        ],
                    },
                ],
                448.0,
                4,
            )
        }
        "dialog" => {
            use agentwm_ui::{Icon, dialog};
            dialog(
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
                [700.0, 460.0],
            )
        }
        "accordion" => {
            use agentwm_ui::{AccordionItem, accordion};
            accordion(
                131,
                vec![
                    AccordionItem {
                        question: "When does the fast begin and end?".into(),
                        answer: "It begins at dawn, with the call to the fajr prayer, and ends at sunset, with the call to maghrib.".into(),
                    },
                    AccordionItem {
                        question: "Who may leave the fast?".into(),
                        answer: "The sick and the traveller may leave it and make up the days later. Those who cannot fast at all feed a person in need for each day.".into(),
                    },
                    AccordionItem {
                        question: "What is zakat al-fitr?".into(),
                        answer: "A small charity given for every member of the household before the Eid prayer, so that no one goes without on the day of Eid.".into(),
                    },
                    AccordionItem {
                        question: "How is zakat worked out?".into(),
                        answer: "One fortieth of the savings above the nisab that have been held for a lunar year.".into(),
                    },
                ],
                Some(0),
                448.0,
            )
        }
        "toast" => {
            use agentwm_ui::{Icon, ToastSpec, toaster};
            toaster(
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
                        action: Some("Undo".into()),
                    },
                    ToastSpec {
                        title: "Hollis joined the board".into(),
                        description: "They can edit the launch plan".into(),
                        action: Some("Open".into()),
                    },
                    ToastSpec {
                        title: "Invoice sent".into(),
                        description: "Ines Moreau · $240.00".into(),
                        action: Some("View".into()),
                    },
                ],
                [760.0, 480.0],
            )
        }
        "action" => {
            use agentwm_ui::{ActionWork, Icon, action_button, action_reset};
            let basic = Node::Column {
                children: vec![
                    action_button(
                        140,
                        "Deploy to production",
                        Some("Deploying"),
                        Some("Deployed"),
                        None,
                        None,
                        Size::Large,
                        tinted(10, 108, 255),
                        white,
                        None,
                        false,
                        ActionWork::SucceedAfter(1.4),
                    ),
                    action_reset(141, 140, "Start over"),
                ],
                gap: 24.0,
                pad: [0.0; 4],
                align: Align::Center,
            };
            let reset_row = Node::Row {
                children: vec![
                    action_button(
                        142,
                        "Add to cart",
                        Some("Adding"),
                        Some("Added"),
                        None,
                        Some(Icon::Plus),
                        Size::Large,
                        tinted(21, 93, 252),
                        white,
                        Some(2.4),
                        false,
                        ActionWork::SucceedAfter(0.9),
                    ),
                    action_button(
                        143,
                        "Send (fails)",
                        Some("Sending"),
                        None,
                        Some("Not sent, retry"),
                        None,
                        Size::Large,
                        tinted(236, 0, 63),
                        white,
                        None,
                        false,
                        ActionWork::FailAfter(0.9),
                    ),
                ],
                gap: 32.0,
                pad: [0.0; 4],
                align: Align::Center,
            };
            Node::Column {
                children: vec![basic, reset_row],
                gap: 40.0,
                pad: [0.0; 4],
                align: Align::Center,
            }
        }
        "slide" => {
            use agentwm_ui::{
                ActionWork, Icon, SlideIcon, SlideSize, plain_button, slide_to_confirm,
            };
            let muted = Colour::SECONDARY;
            let display_style = Style {
                size: 18.0,
                weight: 600,
                families: vec!["Cal Sans".into(), "Geist".into()],
                tracking: 0.0,
                tabular_nums: false,
            };
            let mut clock_style = text_style(ts::DISPLAY_LARGE, 600);
            clock_style.tracking = -0.025;
            // Words straight on the page: their ink follows the page under them.
            let clock_col = Node::Column {
                children: vec![
                    Node::Row {
                        children: vec![
                            Node::Icon {
                                icon: Icon::AlarmClock,
                                size: 20.0,
                                colour: muted,
                                filled: false,
                            },
                            Node::Row {
                                children: vec![
                                    Node::Text {
                                        text: "Time to ".into(),
                                        style: text_style(ts::TITLE2, 300),
                                        colour: muted,
                                    },
                                    Node::Text {
                                        text: "wake up".into(),
                                        style: display_style,
                                        colour: muted,
                                    },
                                ],
                                gap: 0.0,
                                pad: [0.0; 4],
                                align: Align::Baseline,
                            },
                        ],
                        gap: 8.0,
                        pad: [0.0; 4],
                        align: Align::Center,
                    },
                    Node::Line {
                        text: clock(),
                        style: clock_style,
                        colour: Colour::TEXT,
                        height: 72.0,
                    },
                ],
                gap: 4.0,
                pad: [0.0; 4],
                align: Align::Start,
            };
            let clock_col = Node::OnPage {
                id: 153,
                child: Box::new(clock_col),
            };
            let right_col = Node::Column {
                children: vec![
                    plain_button(
                        150,
                        "Snooze",
                        [288.0, 96.0],
                        rgb(249, 115, 22),
                        [1.0; 3],
                        text_style(ts::TITLE1, 600),
                    ),
                    slide_to_confirm(
                        151,
                        "Slide to stop",
                        None,
                        Some("Stopped"),
                        None,
                        SlideIcon::RoundedSquare,
                        SlideSize::ExtraLarge,
                        288.0,
                        false,
                        true,
                        true,
                        true,
                        0.9,
                        Some(2.6),
                        Colour::TEXT,
                        Colour::INVERSE,
                        false,
                        ActionWork::SucceedAfter(0.0),
                    ),
                ],
                gap: 12.0,
                pad: [0.0; 4],
                align: Align::Center,
            };
            let mirror_demo = Node::Apart {
                children: vec![clock_col, right_col],
                length: 672.0,
                vertical: false,
                align: Align::Center,
            };
            let compact_demo = slide_to_confirm(
                152,
                "Send",
                Some("Sending"),
                Some("Sent"),
                None,
                SlideIcon::Chevron,
                SlideSize::ExtraLarge,
                256.0,
                true,
                false,
                true,
                true,
                0.9,
                Some(2.6),
                Colour::Fixed(rgb(50, 145, 255)),
                Colour::Fixed([1.0; 3]),
                false,
                ActionWork::SucceedAfter(1.4),
            );
            Node::Column {
                children: vec![mirror_demo, compact_demo],
                gap: 48.0,
                pad: [0.0; 4],
                align: Align::Center,
            }
        }
        "date-reel" => {
            use agentwm_ui::{DateReelLocale, DateReelMode, MinuteStep, date_reel};
            let mut readout_style = text_style(ts::BODY, 400);
            readout_style.tabular_nums = true;
            let readout_col = Colour::TERTIARY;
            Node::Column {
                children: vec![
                    date_reel(
                        160,
                        DateReelMode::DateTime,
                        Some(date_reel_default),
                        None,
                        None,
                        None,
                        DateReelLocale::EnUs,
                        MinuteStep::Five,
                        Vec::new(),
                        true,
                        false,
                        false,
                    ),
                    Node::Row {
                        children: vec![
                            button(
                                161,
                                "In an hour",
                                Size::Small,
                                tinted(255, 105, 0),
                                white,
                                None,
                            ),
                            button(
                                162,
                                "Tomorrow, 9:00",
                                Size::Small,
                                Material::CLEAR,
                                Colour::TEXT,
                                None,
                            ),
                            button(
                                163,
                                "Monday, 9:00",
                                Size::Small,
                                tinted(152, 16, 250),
                                white,
                                None,
                            ),
                        ],
                        gap: 8.0,
                        pad: [0.0; 4],
                        align: Align::Center,
                    },
                    Node::Line {
                        text: readout.unwrap_or_default(),
                        style: readout_style,
                        colour: readout_col,
                        height: 20.0,
                    },
                ],
                gap: 20.0,
                pad: [0.0; 4],
                align: Align::Center,
            }
        }
        "counter" => counter_demo(readout.as_deref().unwrap_or("week")),
        "sweep" => agentwm_ui::sweep_demo(0, 2, false, true),
        "island" => island_page(&IslandDemo::default()),
        _ => Node::Space { size: [0.0, 0.0] },
    }
}

/// The kit's Card demo: a weather card and a calendar card on glass.
fn cards() -> Node {
    use agentwm_ui::{Icon, Material};
    let ink = Colour::TEXT;
    let line =
        |text: &str, role: agentwm_ui::TextStyle, weight: u16, tracking: f32, height: f32| {
            let mut style = agentwm_ui::text_style(role, weight);
            style.tracking = tracking;
            Node::Line {
                text: text.into(),
                style,
                colour: ink,
                height,
            }
        };
    let dim = |node| Node::Dim {
        alpha: 0.6,
        child: Box::new(node),
    };
    let column = |children, gap| Node::Column {
        children,
        gap,
        pad: [0.0; 4],
        align: Align::Start,
    };
    // A card's content sits inside its padding and its pixel of border.
    let card = |id, size: [f32; 2], pad: f32, content: Node| {
        let inner = [size[0] - 2.0 * (pad + 1.0), size[1] - 2.0 * (pad + 1.0)];
        Node::Glass {
            id,
            child: Box::new(column(
                vec![
                    Node::Space {
                        size: [inner[0], 0.0],
                    },
                    Node::Apart {
                        children: match content {
                            Node::Column { children, .. } => children,
                            other => vec![other],
                        },
                        length: inner[1],
                        vertical: true,
                        align: Align::Start,
                    },
                ],
                0.0,
            )),
            radius: Some(28.0),
            min: size,
            material: Material::Card,
        }
    };
    let weather = card(
        50,
        [176.0, 176.0],
        16.0,
        column(
            vec![
                column(
                    vec![
                        Node::Row {
                            children: vec![
                                line("Istanbul", ts::CALLOUT, 600, 0.0, 19.5),
                                Node::Icon {
                                    icon: Icon::Navigation,
                                    size: 10.0,
                                    colour: ink,
                                    filled: true,
                                },
                            ],
                            gap: 4.0,
                            pad: [0.0; 4],
                            align: Align::Center,
                        },
                        Node::Space { size: [0.0, 2.0] },
                        line("16°", ts::DISPLAY_SMALL, 300, -0.04, 44.0),
                    ],
                    0.0,
                ),
                column(
                    vec![
                        Node::Icon {
                            icon: Icon::Cloud,
                            size: 16.0,
                            colour: ink,
                            filled: true,
                        },
                        Node::Space { size: [0.0, 4.0] },
                        line("Cloudy", ts::SUBHEADLINE, 600, 0.0, 16.5),
                        dim(line("H:19° L:15°", ts::SUBHEADLINE, 600, 0.0, 16.5)),
                    ],
                    0.0,
                ),
            ],
            0.0,
        ),
    );
    let (day, date) = today();
    let event = |title: &str, note: &str, colour| Node::Row {
        children: vec![
            Node::Fill {
                size: [4.0, 0.0],
                radius: 2.0,
                colour,
            },
            column(
                vec![
                    line(title, ts::CALLOUT, 600, 0.0, 16.25),
                    dim(line(note, ts::SUBHEADLINE, 500, 0.0, 16.5)),
                ],
                0.0,
            ),
        ],
        gap: 10.0,
        pad: [0.0; 4],
        align: Align::Start,
    };
    let calendar = card(
        51,
        [256.0, 176.0],
        20.0,
        column(
            vec![
                Node::Apart {
                    children: vec![
                        line(day, ts::BODY, 600, 0.0, 21.0),
                        line(&date.to_string(), ts::DISPLAY_MINI, 600, -0.05, 34.0),
                    ],
                    length: 214.0,
                    vertical: false,
                    align: Align::Baseline,
                },
                column(
                    vec![
                        event("Design review", "10:00 · Studio", rgb(10, 132, 255)),
                        event("Team standup", "14:30 · Room 4", rgb(255, 107, 61)),
                    ],
                    8.0,
                ),
            ],
            0.0,
        ),
    );
    Node::Row {
        children: vec![weather, calendar],
        gap: 20.0,
        pad: [0.0; 4],
        align: Align::Center,
    }
}

/// The kit's first Tabs example (`glass-tabs-basic.tsx`), the one GlassCounter ships with: the
/// distance for the range picked, rolling to its new value.
fn counter_demo(range: &str) -> Node {
    use agentwm_ui::Size;
    let (pick, value) = RANGES
        .iter()
        .enumerate()
        .find(|(_, r)| r.0 == range)
        .map_or((1, 52.1), |(i, r)| (i, r.2));
    // `tracking-tight` on the paragraph: -0.025em of its 60 px, inherited as px.
    let tight = -0.025 * 60.0;
    let mut figure = text_style(ts::DISPLAY, 600);
    figure.tabular_nums = true;
    figure.tracking = tight / 60.0;
    let mut unit = text_style(ts::LARGE_TITLE, 500);
    unit.tabular_nums = true;
    unit.tracking = tight / 24.0;
    let label = text_style(ts::BODY, 400);
    Node::Column {
        children: vec![
            Node::Column {
                children: vec![
                    Node::Row {
                        children: vec![
                            agentwm_ui::counter(171, value, false, figure, Colour::TEXT),
                            Node::Space { size: [6.0, 0.0] },
                            Node::Line {
                                text: "km".into(),
                                style: unit,
                                colour: Colour::OnGlass {
                                    light: rgb(115, 115, 115),
                                    dark: rgb(115, 115, 115),
                                },
                                height: 32.0,
                            },
                        ],
                        gap: 0.0,
                        pad: [0.0; 4],
                        align: Align::Baseline,
                    },
                    Node::Line {
                        text: format!("Distance this {range}"),
                        style: label,
                        colour: Colour::SECONDARY,
                        height: 20.0,
                    },
                ],
                gap: 8.0,
                pad: [0.0; 4],
                align: Align::Center,
            },
            agentwm_ui::tabs(
                COUNTER_TABS,
                RANGES.iter().map(|r| r.1).collect(),
                pick,
                Size::Large,
            ),
        ],
        gap: 32.0,
        pad: [0.0; 4],
        align: Align::Center,
    }
}

/// The Island page's buttons, the island's own ids and its content's.
pub(crate) const ISLAND: u32 = 600;
const ISLAND_MESSAGE: u32 = 601;
const ISLAND_LIST: u32 = 602;
const ISLAND_ERROR: u32 = 603;
const ISLAND_SHARE: u32 = 604;
const ISLAND_BANG: u32 = 610;
const ISLAND_DOT: u32 = 611;
const ISLAND_CLOSE: u32 = 620;
const ISLAND_ROWS: u32 = 630;
const ISLAND_ANSWERS: [(&str, &str); 4] = [
    ("Deny", "1"),
    ("Once", "2"),
    ("For 10 minutes", "3"),
    ("Always", "4"),
];

/// What the Island page shows: grown into a message or a list, its "!" islet, sharing.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct IslandDemo {
    message: bool,
    list: bool,
    bang: bool,
    sharing: bool,
    said: Option<String>,
}

impl IslandDemo {
    /// Takes the page's clicks and the list's choices; true if anything changed.
    pub(crate) fn take(&mut self, clicked: &[u32], chosen: &[(u32, Option<usize>)]) -> bool {
        let was = self.clone();
        for &id in clicked {
            match id {
                ISLAND_MESSAGE => {
                    self.message = !self.message;
                    self.list = false;
                }
                ISLAND_LIST => {
                    self.list = !self.list;
                    self.message = false;
                }
                ISLAND_ERROR | ISLAND_BANG => self.bang = !self.bang,
                ISLAND_SHARE => self.sharing = !self.sharing,
                ISLAND_CLOSE => self.message = false,
                ISLAND => self.said = Some("island pressed".into()),
                ISLAND_DOT => self.said = Some("share islet pressed".into()),
                _ => {}
            }
        }
        for &(list, row) in chosen {
            if list == ISLAND_ROWS {
                self.list = false;
                self.said = Some(match row {
                    Some(r) => format!("chose {}", ISLAND_ANSWERS[r].0),
                    None => "dismissed".into(),
                });
            }
        }
        *self != was
    }
}

/// The Island page: the island over its area, and buttons that put it in each state.
pub(crate) fn island_page(demo: &IslandDemo) -> Node {
    use agentwm_ui::{
        Icon, Islet, IsletMark, Material, SelectOption, Side, Size, button, icon_button, island,
        select_list,
    };
    let red = agentwm_gfx::theme::Tokens::LIGHT.destructive;
    let close = icon_button(ISLAND_CLOSE, Icon::Close, 32.0, Colour::TEXT);
    let content = if demo.message {
        Some(Node::Row {
            children: vec![
                Node::Text {
                    text: "Config error: line 12, unknown key \"gaps\"".into(),
                    style: text_style(ts::BODY, 500),
                    colour: Colour::TEXT,
                },
                close,
            ],
            gap: 12.0,
            pad: [8.0, 8.0, 8.0, 20.0],
            align: Align::Center,
        })
    } else if demo.list {
        Some(Node::Column {
            children: vec![
                Node::Text {
                    text: "An agent asks to use your browser".into(),
                    style: text_style(ts::BODY, 600),
                    colour: Colour::TEXT,
                },
                select_list(
                    ISLAND_ROWS,
                    ISLAND_ANSWERS
                        .iter()
                        .map(|(label, key)| SelectOption {
                            label: (*label).into(),
                            disabled: false,
                            hint: Some((*key).into()),
                        })
                        .collect(),
                    320.0,
                    1,
                    true,
                ),
            ],
            gap: 8.0,
            pad: [16.0, 8.0, 8.0, 8.0],
            align: Align::Start,
        })
    } else {
        None
    };
    let mut islets = Vec::new();
    if demo.bang {
        islets.push(Islet {
            id: ISLAND_BANG,
            side: Side::Left,
            tint: Some(red),
            mark: IsletMark::Word("!".into()),
        });
    }
    if demo.sharing {
        islets.push(Islet {
            id: ISLAND_DOT,
            side: Side::Right,
            tint: None,
            mark: IsletMark::Dot(red),
        });
    }
    let toggle = |id, word: &str, on: bool| {
        button(
            id,
            word,
            Size::Medium,
            if on {
                Material::Tinted {
                    fill: [0.08, 0.36, 0.99],
                    border: None,
                }
            } else {
                Material::CLEAR
            },
            if on {
                Colour::Fixed([1.0; 3])
            } else {
                Colour::TEXT
            },
            None,
        )
    };
    Node::Column {
        children: vec![
            island(
                ISLAND,
                "agentwm — docs/LIQUIDGLASS.md: Island, a window title far too long to fit",
                240.0,
                Size::Small,
                Material::CLEAR,
                content,
                islets,
                [640.0, 240.0],
            ),
            Node::Row {
                children: vec![
                    toggle(ISLAND_MESSAGE, "Message", demo.message),
                    toggle(ISLAND_LIST, "List", demo.list),
                    toggle(ISLAND_ERROR, "Error (!)", demo.bang),
                    toggle(ISLAND_SHARE, "Sharing", demo.sharing),
                ],
                gap: 10.0,
                pad: [0.0; 4],
                align: Align::Center,
            },
            Node::Text {
                text: demo.said.clone().unwrap_or_default(),
                style: text_style(ts::BODY, 500),
                colour: Colour::TEXT,
            },
        ],
        gap: 16.0,
        pad: [0.0; 4],
        align: Align::Center,
    }
}

/// One line about the Island page as drawn, for tests: where the island and the page's glass
/// are (surface px, and the page's corner `origin`), how its button feels, its islets, the
/// list's highlight and what was last said.
pub(crate) fn island_log(
    items: &[agentwm_ui::Item],
    ui: &agentwm_ui::Ui,
    demo: &IslandDemo,
    origin: [f32; 2],
) -> String {
    use agentwm_ui::Item;
    use std::fmt::Write;
    let r = |b: &[f32; 4]| format!("{:.1},{:.1},{:.1},{:.1}", b[0], b[1], b[2], b[3]);
    let mut out = format!("island origin={:.1},{:.1}", origin[0], origin[1]);
    for item in items {
        match item {
            Item::Island { body, islets, .. } => {
                let _ = write!(out, " body={}", r(body));
                for i in islets {
                    let _ = write!(out, " islet={}:{:.3}:{}", i.id, i.part, r(&i.rect()));
                }
            }
            Item::Glass { id, body, .. } => {
                let _ = write!(out, " glass={id}:{}", r(body));
            }
            Item::IconButton { id, rect, .. } => {
                let _ = write!(out, " icon={id}:{}", r(rect));
            }
            Item::SelectList { rows, .. } => {
                for (n, row) in rows.iter().enumerate() {
                    let _ = write!(out, " row={n}:{}", r(&row.3));
                }
            }
            _ => {}
        }
    }
    let f = ui.button_feel(ISLAND).unwrap_or_default();
    let _ = write!(out, " feel={:.3},{:.3},{:.3}", f[0], f[1], f[2]);
    if let Some((hover, press)) = ui.icon_button_state(ISLAND_CLOSE) {
        let _ = write!(out, " close={hover},{press}");
    }
    for id in [ISLAND_BANG, ISLAND_DOT] {
        if let Some(f) = ui.button_feel(id) {
            let _ = write!(out, " feel{id}={:.3},{:.3},{:.3}", f[0], f[1], f[2]);
        }
    }
    if let Some(h) = ui.list_highlighted(ISLAND_ROWS) {
        let _ = write!(out, " hl={h}");
    }
    let _ = write!(
        out,
        " said={}",
        demo.said.as_deref().unwrap_or("-").replace(' ', "_")
    );
    out
}

#[cfg(test)]
mod time_tests {
    use super::{clock, gallery, time_shown};

    #[test]
    fn only_a_page_with_the_clock_on_it_is_drawn_each_minute() {
        const PAGES: [&str; 18] = [
            "buttons",
            "group",
            "badge",
            "cards",
            "select",
            "menu",
            "tabs",
            "popover",
            "grow-menu",
            "controls",
            "input",
            "search",
            "dialog",
            "accordion",
            "toast",
            "action",
            "slide",
            "island",
        ];
        for page in PAGES {
            // Both read within one minute.
            let (now, has_clock, shown) = loop {
                let now = clock();
                let has = format!("{:?}", gallery(page)).contains(&format!("{now:?}"));
                let shown = time_shown(page);
                if clock() == now {
                    break (now, has, shown);
                }
            };
            assert_eq!(shown == Some(now), has_clock, "{page}");
        }
    }
}
