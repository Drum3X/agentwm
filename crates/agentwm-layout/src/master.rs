//! Master and stack: one or more main windows in a column on the left, the rest stacked on
//! the right. When the stacked windows cannot all be as short as their share, the stack
//! spreads over as many columns as it takes for each to get its smallest height.

use std::{collections::HashMap, ops::Range};

use crate::{Command, Direction, Layout, MinSizes, Placement, Rect, Settings, WindowId};

const MIN_RATIO: f64 = 0.1;
const MAX_RATIO: f64 = 0.9;
/// Smallest height a window gets when its neighbour is made taller with the mouse.
const MIN_HEIGHT: f64 = 50.0;

#[derive(Debug, Clone)]
pub struct Master {
    windows: Vec<WindowId>,
    active: usize,
    count: usize,
    ratio: f64,
    settings: Settings,
    /// Width the master ratio applies to, from the last arrange.
    last_width: f64,
    last_height: f64,
    /// Share of its column's height each window takes, relative to the others; 1 when absent.
    weights: HashMap<WindowId, f64>,
    mins: MinSizes,
    /// The windows of each column, from the last arrange: the masters, then the stack.
    columns: Vec<Range<usize>>,
}

impl Master {
    pub fn new(settings: Settings) -> Self {
        Self {
            windows: Vec::new(),
            active: 0,
            count: settings.master_count,
            ratio: settings.master_ratio,
            settings,
            last_width: 0.0,
            last_height: 0.0,
            weights: HashMap::new(),
            mins: MinSizes::new(),
            columns: Vec::new(),
        }
    }

    pub fn master_count(&self) -> usize {
        self.count
    }

    pub fn ratio(&self) -> f64 {
        self.ratio
    }

    fn masters(&self) -> usize {
        self.count.min(self.windows.len())
    }

    fn in_master(&self, i: usize) -> bool {
        i < self.masters()
    }

    fn weight(&self, id: WindowId) -> f64 {
        self.weights.get(&id).copied().unwrap_or(1.0)
    }

    fn min(&self, id: WindowId) -> (f64, f64) {
        self.mins.get(&id).copied().unwrap_or_default()
    }

    /// Heights at least as tall as each window allows, and the widest smallest width.
    fn column_mins(&self, ids: &[WindowId]) -> (Vec<f64>, f64) {
        let h = ids.iter().map(|id| self.min(*id).1).collect();
        let w = ids.iter().map(|id| self.min(*id).0).fold(0.0, f64::max);
        (h, w)
    }

    /// Moves the edge between the focused window and its neighbour above (`from_top`) or
    /// below by `dy` pixels, within the focused window's column.
    fn resize_height(&mut self, dy: f64, from_top: bool) -> bool {
        let (n, a) = (self.windows.len(), self.active);
        if dy == 0.0 || a >= n || self.last_height <= 0.0 {
            return false;
        }
        let Some(group) = self.column_ranges().into_iter().find(|c| c.contains(&a)) else {
            return false;
        };
        let b = if from_top {
            a.checked_sub(1)
        } else {
            Some(a + 1)
        };
        let Some(b) = b.filter(|b| group.contains(b)) else {
            return false;
        };
        let ids: Vec<WindowId> = self.windows[group].to_vec();
        let total: f64 = ids.iter().map(|id| self.weight(*id)).sum();
        let avail = self.last_height - (ids.len() as f64 - 1.0) * self.settings.gap;
        if avail <= 2.0 * MIN_HEIGHT {
            return false;
        }
        let px = |w: f64| w / total * avail;
        let (wa, wb) = (self.weight(self.windows[a]), self.weight(self.windows[b]));
        let pair = px(wa) + px(wb);
        let ha = (px(wa) + dy).clamp(
            MIN_HEIGHT.min(pair / 2.0),
            (pair - MIN_HEIGHT).max(pair / 2.0),
        );
        if (ha - px(wa)).abs() < 1e-9 {
            return false;
        }
        let to_weight = |h: f64| h / avail * total;
        self.weights.insert(self.windows[a], to_weight(ha));
        self.weights.insert(self.windows[b], to_weight(pair - ha));
        true
    }

    /// The columns of the last arrange, or the plain master and stack columns before one.
    fn column_ranges(&self) -> Vec<Range<usize>> {
        let n = self.windows.len();
        if self.columns.last().is_some_and(|c| c.end == n) {
            return self.columns.clone();
        }
        let m = self.masters();
        [0..m, m..n].into_iter().filter(|c| !c.is_empty()).collect()
    }

    /// Splits the stack into as few columns as lets every window have its smallest height
    /// in `height`; earlier columns take the extra window when they do not come out even.
    fn stack_columns(&self, stack: Range<usize>, height: f64) -> Vec<Range<usize>> {
        let gap = self.settings.gap;
        let fits = |c: &Range<usize>| {
            let mins: Vec<f64> = self.windows[c.clone()]
                .iter()
                .map(|id| self.min(*id).1)
                .collect();
            // (As `fit` gives them out: every window at least a pixel.)
            mins.iter().all(|h| *h <= 0.0)
                || mins.iter().map(|h| h.max(1.0)).sum::<f64>() + (c.len() as f64 - 1.0) * gap
                    <= height + 1e-6
        };
        (1..=stack.len())
            .map(|k| chunks(stack.clone(), k))
            .find(|cols| cols.iter().all(fits))
            .unwrap_or_else(|| vec![stack])
    }

    /// Focus moves to the column beside, to the window at the same place in it.
    fn focus_beside(&mut self, step: isize) -> bool {
        let cols = self.column_ranges();
        let a = self.active;
        let Some(c) = cols.iter().position(|c| c.contains(&a)) else {
            return false;
        };
        let Some(to) = c.checked_add_signed(step).and_then(|t| cols.get(t)) else {
            return false;
        };
        self.active = (to.start + (a - cols[c].start)).min(to.end - 1);
        true
    }

    fn swap_to(&mut self, j: usize) -> bool {
        if j >= self.windows.len() || j == self.active {
            return false;
        }
        self.windows.swap(self.active, j);
        self.active = j;
        true
    }
}

/// `r` cut into `k` runs, as even as can be, longer ones first.
fn chunks(r: Range<usize>, k: usize) -> Vec<Range<usize>> {
    let len = r.len();
    let mut start = r.start;
    (0..k)
        .map(|i| {
            let size = len / k + usize::from(i < len % k);
            let c = start..start + size;
            start += size;
            c
        })
        .collect()
}

/// Stacks windows in a column, each as tall as its share of the weights and at least its
/// smallest height.
fn split(x: f64, y: f64, w: f64, h: f64, weights: &[f64], mins: &[f64], gap: f64) -> Vec<Rect> {
    let avail = (h - (weights.len() as f64 - 1.0) * gap).max(0.0);
    let total: f64 = weights.iter().sum();
    let want: Vec<f64> = weights.iter().map(|wt| avail * wt / total).collect();
    let mut top = y;
    crate::fit(&want, mins, avail)
        .into_iter()
        .map(|each| {
            let each = each.max(1.0);
            let r = Rect::new(x, top, w, each);
            top += each + gap;
            r
        })
        .collect()
}

impl Layout for Master {
    fn add_window(&mut self, id: WindowId) {
        if self.windows.is_empty() {
            self.windows.push(id);
            self.active = 0;
        } else {
            self.active += 1;
            self.windows.insert(self.active, id);
        }
    }

    fn remove_window(&mut self, id: WindowId) -> bool {
        let Some(i) = self.windows.iter().position(|w| *w == id) else {
            return false;
        };
        self.windows.remove(i);
        self.weights.remove(&id);
        if i < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.windows.len().saturating_sub(1));
        true
    }

    fn focused(&self) -> Option<WindowId> {
        self.windows.get(self.active).copied()
    }

    fn focus_window(&mut self, id: WindowId) -> bool {
        match self.windows.iter().position(|w| *w == id) {
            Some(i) => {
                self.active = i;
                true
            }
            None => false,
        }
    }

    fn windows(&self) -> Vec<WindowId> {
        self.windows.clone()
    }

    fn apply(&mut self, cmd: Command) -> bool {
        let n = self.windows.len();
        match cmd {
            Command::AdjustMasterCount(delta) => {
                let next = (self.count as i64 + delta as i64).max(0) as usize;
                if next == self.count {
                    return false;
                }
                self.count = next;
                return true;
            }
            Command::Resize { dx, dy, from_top } => {
                let m = self.masters();
                let mut changed = self.resize_height(dy, from_top);
                if dx != 0.0 && m > 0 && m < n && self.last_width > 0.0 {
                    let grow = if self.active < m { dx } else { -dx };
                    changed |= self.apply(Command::AdjustWidth(grow / self.last_width));
                }
                return changed;
            }
            Command::AdjustWidth(delta) => {
                let next = (self.ratio + delta).clamp(MIN_RATIO, MAX_RATIO);
                if next == self.ratio {
                    return false;
                }
                self.ratio = next;
                return true;
            }
            _ => {}
        }
        if n == 0 {
            return false;
        }
        let a = self.active;
        let stack_start = self.masters();
        match cmd {
            Command::Focus(Direction::Up) if a > 0 => self.active -= 1,
            Command::Focus(Direction::Down) if a + 1 < n => self.active += 1,
            Command::Focus(Direction::Left) => return self.focus_beside(-1),
            Command::Focus(Direction::Right) => return self.focus_beside(1),
            Command::FocusFirst if a != 0 => self.active = 0,
            Command::FocusLast if a + 1 != n => self.active = n - 1,
            Command::Move(Direction::Up) if a > 0 => return self.swap_to(a - 1),
            Command::Move(Direction::Down) => return self.swap_to(a + 1),
            Command::Move(Direction::Left) | Command::Promote if a != 0 => {
                let id = self.windows.remove(a);
                self.windows.insert(0, id);
                self.active = 0;
            }
            Command::Promote if n > 1 => return self.swap_to(1),
            Command::Move(Direction::Right) if self.in_master(a) && stack_start < n => {
                return self.swap_to(stack_start);
            }
            _ => return false,
        }
        true
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        let gap = self.settings.gap;
        let work = area.shrink(self.settings.outer_gap);
        let n = self.windows.len();
        self.last_width = work.w + gap;
        self.last_height = work.h;
        let m = self.masters();
        let mut columns = Vec::new();
        if m > 0 {
            columns.push(0..m);
        }
        let stack = if m < n {
            self.stack_columns(m..n, work.h)
        } else {
            Vec::new()
        };
        // The master ratio sets the master column apart from the whole stack, whose columns
        // share the rest evenly.
        let mut want = Vec::new();
        if m > 0 && m < n {
            let mw = (self.ratio * (work.w + gap) - gap).max(1.0);
            let sw = work.w - mw - gap;
            let k = stack.len() as f64;
            want.push(mw);
            want.extend(stack.iter().map(|_| (sw - (k - 1.0) * gap) / k));
        }
        columns.extend(stack);
        let count = columns.len() as f64;
        let room = work.w - (count - 1.0) * gap;
        if want.len() != columns.len() {
            want = vec![room / count; columns.len()];
        }
        let widest: Vec<f64> = columns
            .iter()
            .map(|c| self.column_mins(&self.windows[c.clone()]).1)
            .collect();
        let widths = crate::fit(&want, &widest, room);

        let mut placements = Vec::with_capacity(n);
        let mut x = work.x;
        for (c, w) in columns.iter().zip(widths) {
            let w = w.max(1.0);
            let ids = &self.windows[c.clone()];
            let weights: Vec<f64> = ids.iter().map(|id| self.weight(*id)).collect();
            let (heights, _) = self.column_mins(ids);
            let rects = split(x, work.y, w, work.h, &weights, &heights, gap);
            placements.extend(ids.iter().zip(rects).map(|(id, rect)| Placement {
                id: *id,
                rect,
                visible: true,
            }));
            x += w + gap;
        }
        self.columns = columns;
        placements
    }

    fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
    }

    fn set_min_sizes(&mut self, mins: &MinSizes) {
        self.mins = mins.clone();
    }

    fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        if !crate::swap_in(&mut self.windows, a, b) {
            return false;
        }
        let (wa, wb) = (self.weight(a), self.weight(b));
        self.weights.insert(a, wb);
        self.weights.insert(b, wa);
        self.focus_window(a)
    }

    fn reorder(&mut self, order: &[WindowId]) {
        let focus = self.focused();
        self.windows.sort_by_key(crate::rank(order));
        if let Some(id) = focus {
            self.focus_window(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &[Placement], id: u64) -> Rect {
        p.iter().find(|p| p.id == WindowId(id)).unwrap().rect
    }

    #[test]
    fn stack_heights_move_with_the_shared_edge() {
        let area = Rect::new(0.0, 0.0, 1000.0, 816.0);
        let resize = |dy: f64, from_top: bool| Command::Resize {
            dx: 0.0,
            dy,
            from_top,
        };
        let mut l = layout(3);
        let p = l.arrange(area);
        let (s2, s3) = (at(&p, 2), at(&p, 3));
        assert_eq!((s2.h, s3.h), (396.0, 396.0));

        // Window 2 held by its bottom edge: the edge to window 3 moves, the outer edges stay.
        l.focus_window(WindowId(2));
        assert!(l.apply(resize(100.0, false)));
        let p = l.arrange(area);
        assert_eq!((at(&p, 2).y, at(&p, 2).h), (s2.y, 496.0));
        assert_eq!((at(&p, 3).y, at(&p, 3).h), (s3.y + 100.0, 296.0));
        assert_eq!(at(&p, 3).bottom(), s3.bottom());
        assert_eq!(at(&p, 1).h, 800.0);

        // Held by its top edge, the top window of the stack has nothing to push against.
        assert!(!l.apply(resize(50.0, true)));
        // The neighbour never shrinks below the minimum.
        assert!(l.apply(resize(5000.0, false)));
        assert_eq!(at(&l.arrange(area), 3).h, MIN_HEIGHT);

        // Swapping keeps the geometry; closing a window gives its height back.
        let before = l.arrange(area);
        assert!(l.swap_windows(WindowId(3), WindowId(2)));
        let after = l.arrange(area);
        assert_eq!(at(&after, 3), at(&before, 2));
        assert!(l.remove_window(WindowId(2)));
        assert!((at(&l.arrange(area), 3).h - 800.0).abs() < 1e-6);
    }

    fn layout(n: u64) -> Master {
        let mut l = Master::new(Settings {
            master_ratio: 0.5,
            ..Settings::default()
        });
        for i in 1..=n {
            l.add_window(WindowId(i));
        }
        l
    }

    fn rect(p: &[Placement], id: u64) -> Rect {
        p.iter().find(|p| p.id == WindowId(id)).unwrap().rect
    }

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1016.0,
        h: 616.0,
    };

    #[test]
    fn one_master_and_a_stack() {
        let mut l = layout(3);
        let p = l.arrange(AREA);
        // Work area 1000x600; half of (1000 + 8) minus the gap.
        assert_eq!(rect(&p, 1), Rect::new(8.0, 8.0, 496.0, 600.0));
        assert_eq!(rect(&p, 2), Rect::new(512.0, 8.0, 496.0, 296.0));
        assert_eq!(rect(&p, 3), Rect::new(512.0, 312.0, 496.0, 296.0));
    }

    #[test]
    fn single_window_fills_the_area() {
        let mut l = layout(1);
        assert_eq!(
            rect(&l.arrange(AREA), 1),
            Rect::new(8.0, 8.0, 1000.0, 600.0)
        );
    }

    #[test]
    fn promote_and_master_count() {
        let mut l = layout(3);
        assert_eq!(l.focused(), Some(WindowId(3)));
        assert!(l.apply(Command::Promote));
        assert_eq!(l.windows(), vec![WindowId(3), WindowId(1), WindowId(2)]);
        assert!(l.apply(Command::Promote));
        assert_eq!(l.windows(), vec![WindowId(1), WindowId(3), WindowId(2)]);

        assert!(l.apply(Command::AdjustMasterCount(1)));
        let p = l.arrange(AREA);
        assert_eq!(rect(&p, 1).h, 296.0);
        assert_eq!(rect(&p, 2).h, 600.0);
        assert!(l.apply(Command::AdjustMasterCount(-5)));
        assert_eq!(l.master_count(), 0);
        assert_eq!(rect(&l.arrange(AREA), 1).w, 1000.0);
    }

    #[test]
    fn focus_moves_between_areas() {
        let mut l = layout(3);
        assert!(l.apply(Command::Focus(Direction::Left)));
        assert_eq!(l.focused(), Some(WindowId(1)));
        assert!(!l.apply(Command::Focus(Direction::Left)));
        assert!(l.apply(Command::Focus(Direction::Right)));
        assert_eq!(l.focused(), Some(WindowId(2)));
        assert!(l.apply(Command::Focus(Direction::Down)));
        assert_eq!(l.focused(), Some(WindowId(3)));
    }

    #[test]
    fn removing_keeps_focus_near() {
        let mut l = layout(3);
        l.focus_window(WindowId(2));
        l.remove_window(WindowId(2));
        assert_eq!(l.focused(), Some(WindowId(3)));
        l.remove_window(WindowId(3));
        assert_eq!(l.focused(), Some(WindowId(1)));
    }

    #[test]
    fn a_stack_too_tall_for_one_column_spreads_over_more() {
        // Six GNOME windows (at least 360x294 each) in the stack of a 1920x1080 screen.
        let mut l = layout(7);
        l.set_min_sizes(&(1..=7).map(|i| (WindowId(i), (360.0, 294.0))).collect());
        let area = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let p = l.arrange(area);
        assert_eq!(rect(&p, 1), Rect::new(8.0, 8.0, 948.0, 1064.0));
        let xs = [2, 3, 4].map(|i| rect(&p, i).x);
        assert_eq!(xs, [964.0; 3]);
        assert_eq!([5, 6, 7].map(|i| rect(&p, i).x), [1442.0; 3]);
        for i in 2..=7 {
            let r = rect(&p, i);
            assert_eq!((r.w, r.h), (470.0, 349.3333333333333));
        }

        // Sideways focus keeps the row; up and down run through the stack in order.
        l.focus_window(WindowId(3));
        assert!(l.apply(Command::Focus(Direction::Right)));
        assert_eq!(l.focused(), Some(WindowId(6)));
        assert!(!l.apply(Command::Focus(Direction::Right)));
        assert!(l.apply(Command::Focus(Direction::Left)));
        assert!(l.apply(Command::Focus(Direction::Left)));
        assert_eq!(l.focused(), Some(WindowId(1)));
        l.focus_window(WindowId(4));
        assert!(l.apply(Command::Focus(Direction::Down)));
        assert_eq!(l.focused(), Some(WindowId(5)));

        // Windows that need no room of their own keep the one column.
        l.set_min_sizes(&MinSizes::new());
        let p = l.arrange(area);
        assert!((2..=7).all(|i| rect(&p, i).x == 964.0));
    }

    proptest::proptest! {
        #[test]
        fn stacked_windows_get_their_smallest_height(
            heights in proptest::collection::vec(0.0f64..1.0, 1..12),
            count in 0usize..3,
            w in 1000.0f64..4000.0,
            h in 300.0f64..2500.0,
        ) {
            let mut l = Master::new(Settings { master_count: count, ..Settings::default() });
            let work_h = h - 16.0;
            let mins: MinSizes = heights
                .iter()
                .enumerate()
                .map(|(i, f)| (WindowId(i as u64 + 1), (0.0, f * work_h)))
                .collect();
            for i in 1..=heights.len() {
                l.add_window(WindowId(i as u64));
            }
            l.set_min_sizes(&mins);
            let p = l.arrange(Rect::new(0.0, 0.0, w, h));
            for (i, a) in p.iter().enumerate() {
                if l.windows.iter().position(|id| *id == a.id).unwrap() >= l.masters() {
                    proptest::prop_assert!(a.rect.h >= mins[&a.id].1 - 1e-6, "{a:?}");
                }
                for b in &p[i + 1..] {
                    let ow = a.rect.right().min(b.rect.right()) - a.rect.x.max(b.rect.x);
                    let oh = a.rect.bottom().min(b.rect.bottom()) - a.rect.y.max(b.rect.y);
                    proptest::prop_assert!(ow <= 1e-6 || oh <= 1e-6, "{a:?} overlaps {b:?}");
                }
            }
        }
    }
}
