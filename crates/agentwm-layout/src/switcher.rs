//! The recent windows switcher (Alt+Tab): the windows in the order they were last focused,
//! shown as a strip of previews across the screen, with one of them selected.
//!
//! Adapted from niri (github.com/YaLTeR/niri, 87b8944), src/ui/mru.rs: the order, moving the
//! selection, scopes, the same-app filter, removing windows, the preview sizes and the view
//! position follow it. Animations are left out.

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

/// Previews are no taller than this...
pub const MAX_HEIGHT: f64 = 480.;
/// ...nor larger than this part of their window or the screen.
pub const MAX_SCALE: f64 = 0.5;
/// Windows up to this size are not made any smaller.
const MIN_SIZE: f64 = 16.;
/// Room around the selected preview, which its highlight fills.
pub const PADDING: f64 = 30.;
/// Width of the selected preview's border.
pub const BORDER: f64 = 2.;
/// Space between two previews' highlights.
const GAP: f64 = 16.;
/// How much of the next preview always shows at the side of the screen.
const STRUT: f64 = 192.;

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

    fn matches(&self, c: &Candidate) -> bool {
        let in_scope = match self.scope {
            Scope::All => true,
            Scope::Workspace => c.on_workspace,
            Scope::Output => c.on_output,
        };
        in_scope
            && self
                .app_filter
                .as_deref()
                .is_none_or(|app| c.app_id.as_deref() == Some(app))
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
        self.items.is_empty()
    }

    /// Keeps a window's size current.
    pub fn resize(&mut self, id: WindowId, width: f64, height: f64) {
        if let Some(c) = self.items.iter_mut().find(|c| c.id == id) {
            c.width = width;
            c.height = height;
        }
    }

    /// The previews on a screen of `screen` size, scrolled by `view` (the strip's x at the
    /// screen's left edge), in screen coordinates: those at least partly on screen.
    pub fn previews(&self, screen: Rect, view: f64) -> Vec<(WindowId, Rect)> {
        self.strip(screen)
            .map(|(id, r)| (id, Rect::new(r.x - view + screen.x, r.y, r.w, r.h)))
            .filter(|(_, r)| r.right() > screen.x && r.x < screen.right())
            .collect()
    }

    /// Preview rectangles along the strip, which starts at x 0; y is on the screen.
    fn strip(&self, screen: Rect) -> impl Iterator<Item = (WindowId, Rect)> + '_ {
        let gap = PADDING + BORDER + GAP + PADDING + BORDER;
        let mut x = 0.;
        self.shown().map(move |c| {
            let (w, h) = preview_size(c.width, c.height, screen.w, screen.h);
            let r = Rect::new(x, screen.y + ((screen.h - h) / 2.).round(), w, h);
            x += w + gap;
            (c.id, r)
        })
    }

    /// Where the view should be so that the selected preview is on screen, moving it as little
    /// as possible from `view`; the whole strip is centred when it fits.
    pub fn view(&self, screen: Rect, view: f64) -> f64 {
        let Some(current) = self.current else {
            return 0.;
        };
        let working_x = STRUT + GAP;
        let working_w = (screen.w - working_x * 2.).max(0.);
        let mut selected = Rect::new(0., 0., 0., 0.);
        let mut strip_w = 0.;
        for (id, r) in self.strip(screen) {
            if id == current {
                selected = r;
            }
            strip_w = r.right();
        }
        if strip_w <= working_w {
            return -(screen.w - strip_w) / 2.;
        }
        let left = view + working_x;
        if left <= selected.x && selected.right() <= left + working_w {
            return view;
        }
        let to_left = (left - selected.x).abs();
        let to_right = (left + working_w - selected.right()).abs();
        if to_left <= to_right {
            selected.x - working_x
        } else {
            selected.right() - working_w - working_x
        }
    }

    /// The window whose preview (with its highlight) is under `point`.
    pub fn under(&self, screen: Rect, view: f64, x: f64, y: f64) -> Option<WindowId> {
        let pad = PADDING + BORDER;
        self.previews(screen, view)
            .into_iter()
            .find(|(_, r)| {
                x >= r.x - pad && x < r.right() + pad && y >= r.y - pad && y < r.bottom() + pad
            })
            .map(|(id, _)| id)
    }
}

/// The size of a window's preview on a screen of `screen_w` × `screen_h`.
pub fn preview_size(width: f64, height: f64, screen_w: f64, screen_h: f64) -> (f64, f64) {
    let (width, height) = (width.max(1.), height.max(1.));
    let max_h = MAX_HEIGHT.min(screen_h * MAX_SCALE).max(1.);
    let max_w = max_h * screen_w / screen_h.max(1.);
    let min_scale = (MIN_SIZE / width.max(height)).min(1.);
    let scale = (max_w / width)
        .min(max_h / height)
        .min(MAX_SCALE)
        .max(min_scale);
    ((width * scale).round(), (height * scale).round())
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
            window(3, Some(30), "a", false, false),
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
            window(3, Some(20), "a", false, false),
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
        assert_eq!(ids(&s), [1, 2, 4]);
        s.set_scope(Scope::All);
        s.select(WindowId(2));
        s.filter_same_app(true);
        assert_eq!(ids(&s), [2, 4]);
        assert_eq!(s.app_filter(), Some("b"));
        s.forward();
        assert_eq!(s.current(), Some(WindowId(4)));
        s.filter_same_app(false);
        assert_eq!(ids(&s), [1, 2, 3, 4]);
        assert_eq!(s.current(), Some(WindowId(4)));
        assert_eq!(Scope::All.next().next().next(), Scope::All);
    }

    #[test]
    fn removing_the_selected_window_selects_the_next() {
        let mut s = Switcher::new(vec![
            window(1, Some(2), "a", true, true),
            window(2, Some(1), "a", true, true),
        ]);
        s.forward();
        assert!(!s.remove(WindowId(2)));
        assert_eq!(s.current(), Some(WindowId(1)));
        assert!(s.remove(WindowId(1)));
        assert_eq!(s.current(), None);
    }

    #[test]
    fn previews_fit_the_screen_and_the_selection_stays_in_view() {
        assert_eq!(preview_size(1920., 1080., 1920., 1080.), (853., 480.));
        assert_eq!(preview_size(400., 300., 1920., 1080.), (200., 150.));
        assert_eq!(preview_size(10., 10., 1920., 1080.), (10., 10.));
        let screen = Rect::new(0., 0., 1920., 1080.);
        let few = Switcher::new(
            (1..=2)
                .map(|i| window(i, Some(i), "a", true, true))
                .collect(),
        );
        let view = few.view(screen, 0.);
        let shown = few.previews(screen, view);
        let left = shown[0].1.x;
        let right = 1920. - shown[1].1.right();
        assert!((left - right).abs() < 1., "centred: {shown:?}");
        assert!(
            shown
                .iter()
                .all(|(_, r)| (r.y + r.h / 2. - 540.).abs() < 1.)
        );

        let mut many = Switcher::new(
            (1..=12)
                .map(|i| window(i, Some(i), "a", true, true))
                .collect(),
        );
        let mut view = many.view(screen, 0.);
        for _ in 0..30 {
            many.forward();
            view = many.view(screen, view);
            let selected = many
                .previews(screen, view)
                .into_iter()
                .find(|(id, _)| Some(*id) == many.current())
                .expect("the selected preview is drawn");
            assert!(
                selected.1.x >= 0. && selected.1.right() <= 1920.,
                "{selected:?}"
            );
        }
        let (id, r) = many.previews(screen, view)[0];
        assert_eq!(many.under(screen, view, r.x + 5., r.y + 5.), Some(id));
        assert_eq!(many.under(screen, view, r.x + 5., 5.), None);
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
