//! The design rules of docs/TASARIM.md as numbers: the spacing grid, concentric corners, list
//! metrics, the type scale and how a list's highlight behaves. Every piece of UI in agentwm, the
//! shell and the compositor's own UI takes its numbers from here.

/// The spacing grid: every padding, gap and inset is a multiple of this.
pub const GRID: f32 = 4.0;

/// The spacing steps of the grid.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 20.0;
    pub const XXL: f32 = 24.0;
    pub const XXXL: f32 = 32.0;
}

/// A container's corner radius from the inside out: the radius of the control or row inside it
/// plus the inset between them, so both corners share one centre.
pub const fn concentric(inner: f32, inset: f32) -> f32 {
    inner + inset
}

/// How far a list's highlight sits from its container's edge, on every side.
pub const LIST_INSET: f32 = 8.0;
/// One list row (select, menu, search, island list).
pub const ROW_H: f32 = 40.0;
/// A row's highlight corner.
pub const ROW_RADIUS: f32 = 16.0;
/// The gap between list rows: none, so hit areas touch.
pub const ROW_GAP: f32 = 0.0;
/// A list's container corner: concentric with its rows.
pub const LIST_RADIUS: f32 = concentric(ROW_RADIUS, LIST_INSET);
/// How long a list's highlight takes to fade out once the pointer has left, seconds.
pub const HIGHLIGHT_FADE: f32 = 0.15;
/// How much stronger a pressed row's fill is than a hovered one's.
pub const PRESSED_STEP: f32 = 1.5;

/// A text style of the type scale: size and line height in logical pixels, and its weight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub line: f32,
    pub weight: u16,
}

impl TextStyle {
    /// The same size with another weight (the scale's emphasized variants).
    pub const fn weight(self, weight: u16) -> TextStyle {
        TextStyle { weight, ..self }
    }
}

/// The macOS type scale of Apple's HIG (Typography, "macOS built-in text styles").
pub mod text {
    use super::TextStyle;

    const fn s(size: f32, line: f32, weight: u16) -> TextStyle {
        TextStyle { size, line, weight }
    }

    pub const LARGE_TITLE: TextStyle = s(26.0, 32.0, 400);
    pub const TITLE1: TextStyle = s(22.0, 26.0, 400);
    pub const TITLE2: TextStyle = s(17.0, 22.0, 400);
    pub const TITLE3: TextStyle = s(15.0, 20.0, 400);
    pub const HEADLINE: TextStyle = s(13.0, 16.0, 700);
    pub const BODY: TextStyle = s(13.0, 16.0, 400);
    pub const CALLOUT: TextStyle = s(12.0, 15.0, 400);
    pub const SUBHEADLINE: TextStyle = s(11.0, 14.0, 400);
    pub const FOOTNOTE: TextStyle = s(10.0, 13.0, 400);
    pub const CAPTION: TextStyle = s(10.0, 13.0, 400);
    /// Display styles: big figures only (a clock, a counter, a card's number), outside the HIG
    /// table. Never for words.
    pub const DISPLAY: TextStyle = s(60.0, 72.0, 600);
    pub const DISPLAY_LARGE: TextStyle = s(72.0, 86.0, 600);
    /// A card's figure (the weather card's temperature, the calendar card's date).
    pub const DISPLAY_SMALL: TextStyle = s(44.0, 44.0, 300);
    pub const DISPLAY_MINI: TextStyle = s(34.0, 34.0, 600);
    /// The display styles, largest first.
    pub const DISPLAYS: [TextStyle; 4] = [DISPLAY_LARGE, DISPLAY, DISPLAY_SMALL, DISPLAY_MINI];
    /// The smallest size the scale allows.
    pub const MIN_SIZE: f32 = 10.0;

    pub const ALL: [TextStyle; 10] = [
        LARGE_TITLE,
        TITLE1,
        TITLE2,
        TITLE3,
        HEADLINE,
        BODY,
        CALLOUT,
        SUBHEADLINE,
        FOOTNOTE,
        CAPTION,
    ];
}

/// How a list row came to be highlighted, which picks its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reached {
    /// By the pointer: the neutral highlight.
    #[default]
    Pointer,
    /// By the keyboard: the neutral selection (`Tokens::selection`).
    Keyboard,
}

/// One list's highlight across frames: a single row at a time, which moves to a new row at once
/// and fades out when the pointer leaves the list.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Highlight {
    pub row: Option<usize>,
    pub alpha: f32,
    pub reached: Reached,
    pub pressed: bool,
    over: bool,
    fading: bool,
}

impl Highlight {
    /// Starts on `row`, a list's initially selected row: a keyboard selection.
    pub fn on(row: Option<usize>) -> Highlight {
        Highlight {
            row,
            alpha: if row.is_some() { 1.0 } else { 0.0 },
            reached: Reached::Keyboard,
            ..Highlight::default()
        }
    }

    /// The pointer is over `under` (None: outside the list's rows). True if anything changed.
    pub fn pointer(&mut self, under: Option<usize>) -> bool {
        let before = *self;
        match under {
            Some(r) => {
                self.row = Some(r);
                self.alpha = 1.0;
                self.reached = Reached::Pointer;
                self.over = true;
                self.fading = false;
            }
            None => {
                if self.over {
                    self.pressed = false;
                    self.fading = true;
                }
                self.over = false;
            }
        }
        *self != before
    }

    /// The keyboard moved the highlight to `row`: it shows there at once, as the selection.
    pub fn key(&mut self, row: Option<usize>) {
        self.row = row;
        self.alpha = if row.is_some() { 1.0 } else { 0.0 };
        self.reached = Reached::Keyboard;
        self.fading = false;
    }

    /// Up, Down or Enter once the pointer has left the list, its fade included: the highlight
    /// comes back on its row as the keyboard's selection and the key does nothing else (true).
    /// False for a highlight that is showing, which the key moves or picks.
    pub fn wake(&mut self) -> bool {
        let gone = self.fading && self.row.is_some();
        if gone {
            self.key(self.row);
        }
        gone
    }

    /// True while the pointer is over one of the rows.
    pub fn hovering(&self) -> bool {
        self.over
    }

    /// Fades it out `dt` seconds on if the pointer has left; true while it changes.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.fading || self.alpha <= 0.0 {
            return false;
        }
        self.alpha = (self.alpha - dt / HIGHLIGHT_FADE).max(0.0);
        true
    }

    /// The row shown and how much of it: None once it has faded.
    pub fn shown(&self) -> Option<(usize, f32)> {
        self.row
            .filter(|_| self.alpha > 0.004)
            .map(|r| (r, self.alpha))
    }
}

/// The part of a highlight `rect` that may be drawn: inside its row's `slot` and inside the
/// container's inset rect `inner`. None if nothing of it is left.
pub fn clip_highlight(rect: [f32; 4], slot: [f32; 4], inner: [f32; 4]) -> Option<[f32; 4]> {
    let mut r = intersect(rect, slot)?;
    r = intersect(r, inner)?;
    Some(r)
}

/// `rect` shrunk by `by` on every side.
pub fn inset(rect: [f32; 4], by: f32) -> [f32; 4] {
    [
        rect[0] + by,
        rect[1] + by,
        (rect[2] - 2.0 * by).max(0.0),
        (rect[3] - 2.0 * by).max(0.0),
    ]
}

fn intersect(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    (x1 - x0 > 0.01 && y1 - y0 > 0.01).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// WCAG contrast ratio of two linear-ish sRGB colours (as the HIG asks: 4.5:1 for text up to
/// 17 pt, 3:1 for larger or bold text).
pub fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let lum = |c: [f32; 3]| {
        let ch = |v: f32| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
    };
    let (la, lb) = (lum(a), lum(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The contrast text needs against its background: 4.5:1, or 3:1 when large (18 px and up) or
/// bold.
pub fn contrast_needed(size: f32, weight: u16) -> f32 {
    if size >= 18.0 || weight >= 700 {
        3.0
    } else {
        4.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Tokens;

    #[test]
    fn concentric_corners_add_the_inset_to_the_inner_radius() {
        assert_eq!(concentric(16.0, 8.0), 24.0);
        assert_eq!(LIST_RADIUS, ROW_RADIUS + LIST_INSET);
        assert_eq!(concentric(24.0, 14.0), 38.0);
        assert_eq!(concentric(0.0, 8.0), 8.0);
        // The gap at the corner diagonal equals the gap at the edges.
        let gap_at_corner = (LIST_RADIUS - ROW_RADIUS) * 1.0;
        assert_eq!(gap_at_corner, LIST_INSET);
    }

    #[test]
    fn spacing_lives_on_the_grid() {
        use space::*;
        for v in [XS, S, M, L, XL, XXL, XXXL, LIST_INSET, ROW_H, ROW_RADIUS] {
            assert_eq!(v % GRID, 0.0, "{v}");
        }
        assert_eq!(ROW_GAP, 0.0);
    }

    #[test]
    fn the_type_scale_is_the_macos_table() {
        assert_eq!(text::BODY.size, 13.0);
        assert_eq!(text::BODY.line, 16.0);
        assert_eq!(text::HEADLINE.size, text::BODY.size);
        const { assert!(text::HEADLINE.weight > text::BODY.weight) };
        assert_eq!(
            [text::LARGE_TITLE.size, text::TITLE1.size, text::TITLE2.size],
            [26.0, 22.0, 17.0]
        );
        assert_eq!(text::TITLE3.size, 15.0);
        assert_eq!((text::CALLOUT.size, text::SUBHEADLINE.size), (12.0, 11.0));
        assert_eq!(text::FOOTNOTE, text::CAPTION);
        for w in text::ALL.windows(2) {
            assert!(w[0].size >= w[1].size, "{w:?}");
        }
        for t in text::ALL {
            assert!(t.size >= text::MIN_SIZE);
            assert!(t.line > t.size);
        }
        assert_eq!(text::BODY.weight(600).size, 13.0);
        assert_eq!(text::BODY.weight(600).weight, 600);
    }

    #[test]
    fn a_key_only_shows_a_highlight_the_pointer_left() {
        let mut h = Highlight::on(Some(1));
        assert!(!h.wake(), "the start row is showing");
        h.pointer(None);
        assert!(!h.wake(), "the pointer never was on the list");
        h.pointer(Some(4));
        assert!(!h.wake(), "a row under the pointer is showing");
        for faded in [0.0, HIGHLIGHT_FADE / 2.0, 1.0] {
            h.pointer(Some(4));
            h.pointer(None);
            h.step(faded);
            assert!(h.wake(), "left {faded} s ago");
            assert_eq!(h.shown(), Some((4, 1.0)));
            assert_eq!(h.reached, Reached::Keyboard);
            assert!(!h.step(1.0), "it stays");
            assert!(!h.wake(), "the next key acts");
        }
        assert!(!Highlight::default().wake(), "no row to show");
    }

    #[test]
    fn the_highlight_moves_at_once_fades_on_leave_and_comes_back_on_a_key() {
        let mut start = Highlight::on(Some(1));
        assert_eq!(
            start.reached,
            Reached::Keyboard,
            "the start row is a key selection"
        );
        assert!(!start.step(1.0));
        start.pointer(None);
        assert_eq!(
            start.shown(),
            Some((1, 1.0)),
            "it stays until the pointer has been in"
        );
        let mut h = Highlight::default();
        assert_eq!(h.shown(), None);
        h.pointer(Some(2));
        assert_eq!(h.shown(), Some((2, 1.0)));
        h.pointer(Some(3));
        assert_eq!(h.shown(), Some((3, 1.0)));
        h.pointer(None);
        let mut t = 0.0;
        while h.step(1.0 / 144.0) {
            t += 1.0 / 144.0;
            assert!(h.shown().is_none_or(|(r, _)| r == 3));
        }
        assert!((t - HIGHLIGHT_FADE).abs() < 0.02, "{t}");
        assert_eq!(h.shown(), None);
        h.key(Some(1));
        assert_eq!(h.shown(), Some((1, 1.0)));
        assert_eq!(h.reached, Reached::Keyboard);
        assert!(!h.step(0.5));
        assert_eq!(h.shown(), Some((1, 1.0)));
        h.pointer(Some(0));
        assert_eq!(h.reached, Reached::Pointer);
    }

    #[test]
    fn a_clipped_highlight_stays_in_its_row_and_its_container() {
        let inner = [8.0, 8.0, 100.0, 120.0];
        let slot = [8.0, 48.0, 100.0, 40.0];
        let moved = [8.0, 54.0, 100.0, 40.0];
        let c = clip_highlight(moved, slot, inner).unwrap();
        assert_eq!(c, [8.0, 54.0, 100.0, 34.0]);
        let narrow = [8.0, 8.0, 60.0, 120.0];
        assert_eq!(clip_highlight(slot, slot, narrow).unwrap()[2], 60.0);
        assert_eq!(clip_highlight(slot, slot, [200.0, 0.0, 10.0, 10.0]), None);
        assert_eq!(inset([0.0, 0.0, 40.0, 40.0], 8.0), [8.0, 8.0, 24.0, 24.0]);
    }

    #[test]
    fn display_sizes_are_the_big_figures() {
        assert_eq!(text::DISPLAYS.map(|t| t.size), [72.0, 60.0, 44.0, 34.0]);
        for t in text::DISPLAYS {
            assert!(t.size > text::LARGE_TITLE.size);
        }
    }

    #[test]
    fn text_meets_the_contrast_minimums_on_both_appearances() {
        assert!((contrast([0.0; 3], [1.0; 3]) - 21.0).abs() < 0.01);
        assert_eq!(contrast_needed(13.0, 400), 4.5);
        assert_eq!(contrast_needed(13.0, 700), 3.0);
        assert_eq!(contrast_needed(22.0, 400), 3.0);
        for t in [Tokens::DARK, Tokens::LIGHT] {
            assert!(contrast(t.text, t.page) >= 4.5, "{:?}", t.appearance);
            assert!(
                contrast(t.text_secondary, t.page) >= 4.5,
                "{:?}",
                t.appearance
            );
        }
    }
}
