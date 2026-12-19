//! The recent windows switcher (Alt+Tab): the windows in the order they were last focused,
//! one per app unless only one app's are shown, as a row of icons across the screen with one
//! of them selected, as macOS Tahoe's app switcher.
//!
//! Adapted from niri (github.com/YaLTeR/niri, 87b8944), src/ui/mru.rs: the order, moving the
//! selection, scopes, the same-app filter and removing windows follow it; the look is macOS's.

use crate::{Rect, WindowId};

/// Which windows the switcher shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    #[default]
    All,
    /// Those on the focused workspace.
    Workspace,
    /// Those on the focused screen's workspaces.
    Output,
}

impl Scope {
    /// The next scope in the order they are cycled through.
    pub fn next(self) -> Scope {
        match self {
            Scope::All => Scope::Workspace,
            Scope::Workspace => Scope::Output,
            Scope::Output => Scope::All,
        }
    }
}

/// A window the switcher can show.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: WindowId,
    /// When it last kept the focus; windows that never did come last.
    pub stamp: Option<u64>,
    pub app_id: Option<String>,
    pub on_workspace: bool,
    pub on_output: bool,
    /// Its size in logical pixels.
    pub width: f64,
    pub height: f64,
}

/// An icon's size in logical pixels, as on macOS Tahoe's app switcher...
pub const ICON: f64 = 64.;
/// ...the room between two, as a share of it...
const GAP_SHARE: f64 = 0.32;
/// ...the band's height, as a share of it...
const BAND_SHARE: f64 = 1.75;
/// ...and the least room at the screen's sides.
const ICON_GAP: f64 = 24.;

#[derive(Debug, Clone, PartialEq)]
pub struct Switcher {
    /// Every window, most recent first.
    items: Vec<Candidate>,
    current: Option<WindowId>,
    scope: Scope,
    app_filter: Option<String>,
}

impl Switcher {
    /// The windows sorted by when they last kept the focus, the first one selected.
    pub fn new(mut items: Vec<Candidate>) -> Switcher {
        items.sort_by_key(|c| std::cmp::Reverse(c.stamp));
        let current = items.first().map(|c| c.id);
        Switcher {
            items,
            current,
            scope: Scope::All,
            app_filter: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn current(&self) -> Option<WindowId> {
        self.current
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn app_filter(&self) -> Option<&str> {
        self.app_filter.as_deref()
    }

    /// The windows shown under the scope and filter, in order.
    pub fn shown(&self) -> impl DoubleEndedIterator<Item = &Candidate> {
        self.items.iter().filter(|c| self.matches(c))
    }

    fn in_scope(&self, c: &Candidate) -> bool {
        match self.scope {
            Scope::All => true,
            Scope::Workspace => c.on_workspace,
            Scope::Output => c.on_output,
        }
    }

    fn matches(&self, c: &Candidate) -> bool {
        if !self.in_scope(c) {
            return false;
        }
        match (self.app_filter.as_deref(), c.app_id.as_deref()) {
            (Some(app), id) => id == Some(app),
            // One per app: its most recent window stands for it.
            (None, Some(app)) => !self
                .items
                .iter()
                .take_while(|d| !std::ptr::eq(*d, c))
                .any(|d| self.in_scope(d) && d.app_id.as_deref() == Some(app)),
            (None, None) => true,
        }
    }

    fn first_id(&self) -> Option<WindowId> {
        self.shown().next().map(|c| c.id)
    }

    /// Selects the next window, after the last the first.
    pub fn forward(&mut self) {
        let Some(id) = self.current else { return };
        let next = self.shown().skip_while(|c| c.id != id).nth(1);
        self.current = next.map(|c| c.id).or_else(|| self.first_id());
    }

    /// Selects the previous window, before the first the last.
    pub fn backward(&mut self) {
        let Some(id) = self.current else { return };
        let next = self.shown().rev().skip_while(|c| c.id != id).nth(1);
        self.current = next
            .map(|c| c.id)
            .or_else(|| self.shown().next_back().map(|c| c.id));
    }

    pub fn first(&mut self) {
        self.current = self.first_id();
    }

    pub fn last(&mut self) {
        let last = self.shown().next_back().map(|c| c.id);
        self.current = last;
    }

    /// Selects `id` if it is shown.
    pub fn select(&mut self, id: WindowId) {
        if self.shown().any(|c| c.id == id) {
            self.current = Some(id);
        }
    }

    /// Selects the same window after the shown ones changed, or else the nearest one left of
    /// where it was, or else the first.
    fn reselect(&mut self, was: Option<usize>) {
        let Some(was) = was else {
            self.current = self.first_id();
            return;
        };
        let mut id = self.first_id();
        for (i, c) in self.items.iter().enumerate() {
            if i > was {
                break;
            }
            if self.matches(c) {
                id = Some(c.id);
            }
        }
        self.current = id;
    }

    fn current_index(&self) -> Option<usize> {
        let id = self.current?;
        self.items.iter().position(|c| c.id == id)
    }

    pub fn set_scope(&mut self, scope: Scope) {
        if self.scope == scope {
            return;
        }
        let was = self.current_index();
        self.scope = scope;
        self.reselect(was);
    }

    /// Shows only windows of the selected window's app, or with `false` all of them again.
    pub fn filter_same_app(&mut self, on: bool) {
        if self.app_filter.is_some() == on {
            return;
        }
        let was = self.current_index();
        if on {
            let Some(app) = was.and_then(|i| self.items[i].app_id.clone()) else {
                return;
            };
            self.app_filter = Some(app);
        } else {
            self.app_filter = None;
        }
        self.reselect(was);
    }

    /// Forgets a window that went away; true when none is left.
    pub fn remove(&mut self, id: WindowId) -> bool {
        let Some(i) = self.items.iter().position(|c| c.id == id) else {
            return self.items.is_empty();
        };
        if self.current == Some(id) {
            self.forward();
        }
        if self.current == Some(id) {
            self.current = None;
        }
        self.items.remove(i);
        // Another window of its app may stand for it now.
        if self.current.is_none() {
            self.current = self.first_id();
        }
        self.items.is_empty()
    }

    /// Keeps a window's size current.
    pub fn resize(&mut self, id: WindowId, width: f64, height: f64) {
        if let Some(c) = self.items.iter_mut().find(|c| c.id == id) {
            c.width = width;
            c.height = height;
        }
    }

    /// The icons on a screen of `screen` size: the panel they lie on, centred on the screen and
    /// as wide as its icons with their gaps and the same room at its sides as above and below
    /// them, their size, and where each one is. When the panel would not fit the screen less a
    /// margin at each side, the icons (and so the gaps and room) shrink until it does.
    pub fn strip(&self, screen: Rect) -> Strip {
        let count = self.shown().count() as f64;
        let room = (screen.w - 2. * ICON_GAP).max(1.);
        // The panel's width in icons: the icons, the gaps between them and its two sides.
        let units = count + (count - 1.).max(0.) * GAP_SHARE + (BAND_SHARE - 1.);
        let icon = ICON.min(room / units.max(1.)).floor().max(16.);
        let gap = icon * GAP_SHARE;
        let band_h = (icon * BAND_SHARE).round();
        let side = ((band_h - icon) / 2.).round();
        let band_w = (2. * side + count * icon + (count - 1.).max(0.) * gap).round();
        let band = Rect::new(
            screen.x + ((screen.w - band_w) / 2.).round(),
            screen.y + ((screen.h - band_h) / 2.).round(),
            band_w,
            band_h,
        );
        let icons = self
            .shown()
            .enumerate()
            .map(|(i, c)| {
                (
                    c.id,
                    Rect::new(
                        (band.x + side + (icon + gap) * i as f64).round(),
                        band.y + side,
                        icon,
                        icon,
                    ),
                )
            })
            .collect();
        Strip { band, icon, icons }
    }

    /// The window whose icon, with the room around it, is under `(x, y)`.
    pub fn under(&self, screen: Rect, x: f64, y: f64) -> Option<WindowId> {
        let strip = self.strip(screen);
        let half = strip.icon * GAP_SHARE / 2.;
        strip
            .icons
            .into_iter()
            .find(|(_, r)| {
                x >= r.x - half
                    && x < r.right() + half
                    && y >= strip.band.y
                    && y < strip.band.bottom()
            })
            .map(|(id, _)| id)
    }
}

/// The switcher's band and icons, in screen coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    pub band: Rect,
    /// The icons' size.
    pub icon: f64,
    pub icons: Vec<(WindowId, Rect)>,
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn window(id: u64, stamp: Option<u64>, app: &str, ws: bool, out: bool) -> Candidate {
        Candidate {
            id: WindowId(id),
            stamp,
            app_id: Some(app.into()),
            on_workspace: ws,
            on_output: out,
            width: 800.,
            height: 600.,
        }
    }

    fn ids(s: &Switcher) -> Vec<u64> {
        s.shown().map(|c| c.id.0).collect()
    }

    #[test]
    fn the_most_recent_comes_first_and_the_selection_wraps() {
        let mut s = Switcher::new(vec![
            window(1, Some(10), "a", true, true),
            window(2, None, "b", false, true),
            window(3, Some(30), "d", false, false),
            window(4, Some(20), "c", true, true),
        ]);
        assert_eq!(ids(&s), [3, 4, 1, 2]);
        assert_eq!(s.current(), Some(WindowId(3)));
        s.forward();
        assert_eq!(s.current(), Some(WindowId(4)));
        s.backward();
        s.backward();
        assert_eq!(s.current(), Some(WindowId(2)), "wrapped to the last");
        s.forward();
        assert_eq!(s.current(), Some(WindowId(3)), "and back to the first");
        s.last();
        assert_eq!(s.current(), Some(WindowId(2)));
        s.first();
        assert_eq!(s.current(), Some(WindowId(3)));
    }

    #[test]
    fn scopes_and_the_app_filter_keep_a_nearby_selection() {
        let mut s = Switcher::new(vec![
            window(1, Some(40), "a", true, true),
            window(2, Some(30), "b", false, true),
            window(3, Some(20), "c", false, false),
            window(4, Some(10), "b", true, true),
        ]);
        s.forward();
        s.forward();
        assert_eq!(s.current(), Some(WindowId(3)));
        s.set_scope(Scope::Workspace);
        assert_eq!(ids(&s), [1, 4]);
        assert_eq!(
            s.current(),
            Some(WindowId(1)),
            "the nearest one to the left"
        );
        s.set_scope(Scope::Output);
        assert_eq!(ids(&s), [1, 2], "one per app");
        s.set_scope(Scope::All);
        s.select(WindowId(2));
        s.filter_same_app(true);
        assert_eq!(ids(&s), [2, 4]);
        assert_eq!(s.app_filter(), Some("b"));
        s.forward();
        assert_eq!(s.current(), Some(WindowId(4)));
        s.filter_same_app(false);
        assert_eq!(ids(&s), [1, 2, 3]);
        assert_eq!(
            s.current(),
            Some(WindowId(3)),
            "its app stands for it again"
        );
        assert_eq!(Scope::All.next().next().next(), Scope::All);
    }

    #[test]
    fn removing_the_selected_window_selects_the_next() {
        let mut s = Switcher::new(vec![
            window(1, Some(2), "a", true, true),
            window(2, Some(1), "b", true, true),
        ]);
        s.forward();
        assert!(!s.remove(WindowId(2)));
        assert_eq!(s.current(), Some(WindowId(1)));
        assert!(s.remove(WindowId(1)));
        assert_eq!(s.current(), None);
    }

    #[test]
    fn icons_lie_in_a_row_across_the_middle_one_per_app_and_shrink_to_fit() {
        let screen = Rect::new(0., 0., 1920., 1080.);
        let s = Switcher::new(vec![
            window(1, Some(3), "a", true, true),
            window(2, Some(2), "b", true, true),
            window(3, Some(1), "a", true, true),
        ]);
        assert_eq!(ids(&s), [1, 2], "the older window of a is left out");
        let strip = s.strip(screen);
        assert_eq!(strip.icon, ICON);
        assert!(
            (strip.band.x + strip.band.w / 2. - 960.).abs() <= 1.,
            "centred"
        );
        assert!((strip.band.y + strip.band.h / 2. - 540.).abs() <= 1.);
        let [(a, ra), (b, rb)] = strip.icons[..] else {
            panic!("two icons: {strip:?}")
        };
        // Two icons, one gap, and the same room at the sides as above and below.
        let side = ra.y - strip.band.y;
        assert_eq!(ra.x - strip.band.x, side);
        assert_eq!(strip.band.right() - rb.right(), side);
        assert_eq!(strip.band.bottom() - ra.bottom(), side);
        assert!((strip.band.w - (2. * ICON + ICON * GAP_SHARE + 2. * side)).abs() <= 1.);
        let five = Switcher::new(
            (1..=5)
                .map(|i| window(i, Some(i), &format!("app{i}"), true, true))
                .collect(),
        );
        let wide = five.strip(screen);
        assert!(
            (wide.band.w - strip.band.w - 3. * ICON * (1. + GAP_SHARE)).abs() <= 1.,
            "each app widens the panel by an icon and a gap"
        );
        assert!((wide.band.x + wide.band.w / 2. - 960.).abs() <= 1.);
        assert_eq!((a, b), (WindowId(1), WindowId(2)));
        assert!(
            (ra.x - (1920. - rb.right())).abs() <= 1.,
            "centred: {ra:?} {rb:?}"
        );
        assert!(ra.y > strip.band.y && rb.bottom() < strip.band.bottom());
        assert_eq!(s.under(screen, rb.x + 5., rb.y + 5.), Some(WindowId(2)));
        assert_eq!(s.under(screen, rb.x + 5., 5.), None);

        let many = Switcher::new(
            (1..=60)
                .map(|i| window(i, Some(i), &format!("app{i}"), true, true))
                .collect(),
        );
        let strip = many.strip(screen);
        assert!(strip.icon < ICON);
        assert!(
            strip
                .icons
                .iter()
                .all(|(_, r)| r.x >= 0. && r.right() <= 1920.)
        );
        assert!(strip.band.x >= ICON_GAP - 1. && strip.band.right() <= 1920. - ICON_GAP + 1.);
    }

    #[derive(Debug, Clone)]
    enum Op {
        Forward,
        Backward,
        First,
        Last,
        Scope(u8),
        Filter(bool),
        Remove(usize),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            Just(Op::Forward),
            Just(Op::Backward),
            Just(Op::First),
            Just(Op::Last),
            (0u8..3).prop_map(Op::Scope),
            any::<bool>().prop_map(Op::Filter),
            (0usize..10).prop_map(Op::Remove),
        ]
    }

    fn candidate() -> impl Strategy<Value = (Option<u64>, Option<u8>, bool, bool)> {
        (
            any::<Option<u64>>(),
            proptest::option::of(0u8..2),
            any::<bool>(),
            any::<bool>(),
        )
    }

    proptest! {
        /// As niri's test: the selection is always one of the shown windows, or there is none.
        #[test]
        fn the_selection_is_always_shown(
            windows in proptest::collection::vec(candidate(), 1..10),
            ops in proptest::collection::vec(op(), 0..40),
        ) {
            let items = windows
                .into_iter()
                .enumerate()
                .map(|(i, (stamp, app, ws, out))| Candidate {
                    id: WindowId(i as u64),
                    stamp,
                    app_id: app.map(|a| format!("app-{a}")),
                    on_workspace: ws,
                    on_output: out,
                    width: 100.,
                    height: 100.,
                })
                .collect();
            let mut s = Switcher::new(items);
            for op in ops {
                match op {
                    Op::Forward => s.forward(),
                    Op::Backward => s.backward(),
                    Op::First => s.first(),
                    Op::Last => s.last(),
                    Op::Scope(n) => s.set_scope([Scope::All, Scope::Workspace, Scope::Output][n as usize]),
                    Op::Filter(on) => s.filter_same_app(on),
                    Op::Remove(i) => {
                        if let Some(id) = s.items.get(i).map(|c| c.id) {
                            s.remove(id);
                        }
                    }
                }
                match s.current() {
                    Some(id) => prop_assert!(s.shown().any(|c| c.id == id)),
                    None => prop_assert!(s.shown().next().is_none()),
                }
            }
        }
    }
}
