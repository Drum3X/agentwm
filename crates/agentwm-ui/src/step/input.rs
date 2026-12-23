//! The wheel, the keys and losing focus.

use super::*;

impl Ui {
    /// Delivers a vertical wheel event (`dy` in browser pixels, positive scrolls forward/down)
    /// to any [`Node::DateReel`] column under `at`. `discrete` marks stepped mouse-wheel notches.
    pub fn wheel(&mut self, items: &[Item], at: [f32; 2], dy: f32, discrete: bool) -> bool {
        let modal_dialog_open = items.iter().any(|it| {
            matches!(it, Item::Dialog { id, .. }
                if self.dialogs.get(id).is_some_and(|s| s.motion.is_open()))
        });
        if modal_dialog_open {
            return false;
        }
        for item in items {
            if let Item::DateReel {
                id, rect, disabled, ..
            } = item
                && !*disabled
                && let Some(st) = self.date_reels.get_mut(id)
                && let Some(col_idx) = st.column_at(*rect, at[0], at[1])
            {
                return st.reel.wheel(col_idx, dy, discrete);
            }
        }
        false
    }

    /// Delivers a keyboard event to the focused [`Node::Input`], [`Node::Search`], or open [`Node::Dialog`].
    /// Returns `true` if state changed and a redraw is needed.
    pub fn key(&mut self, items: &[Item], key: Key) -> bool {
        if self.key_lists(items, key) {
            return true;
        }
        // Open modal dialog intercepts Escape, Enter, and text input when it has a field.
        for item in items {
            if let Item::Dialog {
                id,
                has_input,
                destructive,
                ..
            } = item
                && let Some(st) = self.dialogs.get_mut(id)
                && st.motion.is_open()
            {
                st.blink = 0.0;
                return match key {
                    Key::Escape => {
                        st.motion.close();
                        if self.focused == Some(*id) {
                            self.focused = None;
                        }
                        true
                    }
                    Key::Enter => {
                        if *destructive && !*has_input {
                            // Alert dialogs focus Cancel by default so Enter never auto-confirms.
                            st.motion.close();
                        } else {
                            if *has_input {
                                st.saved_value = st.buf.text.clone();
                            }
                            st.confirmed_count += 1;
                            st.motion.close();
                        }
                        if self.focused == Some(*id) {
                            self.focused = None;
                        }
                        true
                    }
                    other if *has_input => st.buf.handle(other),
                    _ => false,
                };
            }
        }
        // Escape dismisses any open Select, DropdownMenu, Popover, or Menu (`glass-popup.tsx:315`).
        if key == Key::Escape {
            let mut closed_popup = false;
            for item in items {
                match item {
                    Item::Select { id, .. } => {
                        if let Some(st) = self.selects.get_mut(id)
                            && st.popup.goal
                        {
                            st.popup.goal = false;
                            closed_popup = true;
                        }
                    }
                    Item::DropdownMenu { id, .. } => {
                        if let Some(st) = self.menus.get_mut(id)
                            && st.popup.goal
                        {
                            st.popup.goal = false;
                            closed_popup = true;
                        }
                    }
                    Item::Popover { id, .. } => {
                        if let Some(st) = self.popovers.get_mut(id)
                            && st.popup.goal
                        {
                            st.popup.goal = false;
                            closed_popup = true;
                        }
                    }
                    Item::Menu { id, .. } => {
                        if let Some(st) = self.grow_menus.get_mut(id)
                            && st.popup.goal
                        {
                            st.popup.goal = false;
                            closed_popup = true;
                        }
                    }
                    _ => {}
                }
            }
            if closed_popup {
                return true;
            }
        }
        if matches!(key, Key::Tab | Key::ShiftTab) {
            let search_consumes_tab = key == Key::Tab
                && self.focused.is_some_and(|fid| {
                    items.iter().any(|it| {
                        matches!(it, Item::Search { id, .. } if *id == fid)
                            && self
                                .searches
                                .get(&fid)
                                .is_some_and(|s| !s.buf.text.is_empty())
                    })
                });
            if !search_consumes_tab {
                #[derive(Clone, Copy, PartialEq, Eq)]
                enum FocusTarget {
                    Widget(u32),
                    DateReelCol(u32, usize),
                }
                let mut targets = Vec::new();
                for it in items {
                    match it {
                        Item::ActionButton { id, disabled, .. } if !*disabled => {
                            targets.push(FocusTarget::Widget(*id));
                        }
                        Item::SlideToConfirm { id, disabled, .. } if !*disabled => {
                            targets.push(FocusTarget::Widget(*id));
                        }
                        Item::PlainButton { id, .. } => {
                            targets.push(FocusTarget::Widget(*id));
                        }
                        Item::Glass { id, material, .. } if *material != Material::Card => {
                            targets.push(FocusTarget::Widget(*id));
                        }
                        Item::DateReel {
                            id,
                            columns,
                            disabled,
                            ..
                        } if !*disabled => {
                            for col in 0..columns.len() {
                                targets.push(FocusTarget::DateReelCol(*id, col));
                            }
                        }
                        _ => {}
                    }
                }
                if !targets.is_empty() {
                    let prev_id = self.focused;
                    let current = prev_id.map(|fid| {
                        if let Some(col) = self.date_reels.get(&fid).and_then(|s| s.focused_col) {
                            FocusTarget::DateReelCol(fid, col)
                        } else {
                            FocusTarget::Widget(fid)
                        }
                    });
                    let next = match current.and_then(|cur| targets.iter().position(|&t| t == cur))
                    {
                        Some(pos) => {
                            if key == Key::ShiftTab {
                                targets[(pos + targets.len() - 1) % targets.len()]
                            } else {
                                targets[(pos + 1) % targets.len()]
                            }
                        }
                        None => {
                            if key == Key::ShiftTab {
                                targets[targets.len() - 1]
                            } else {
                                targets[0]
                            }
                        }
                    };
                    let next_id = match next {
                        FocusTarget::Widget(id) | FocusTarget::DateReelCol(id, _) => id,
                    };
                    if let Some(p) = prev_id
                        && p != next_id
                    {
                        if let Some(st) = self.slides.get_mut(&p) {
                            st.blur();
                        }
                        if let Some(st) = self.actions.get_mut(&p) {
                            st.keyboard_focused = false;
                        }
                        if let Some(st) = self.plain_buttons.get_mut(&p) {
                            st.keyboard_focused = false;
                        }
                        if let Some(st) = self.date_reels.get_mut(&p) {
                            st.blur();
                        }
                    }
                    self.focused = Some(next_id);
                    self.glass_keyboard_focused = None;
                    match next {
                        FocusTarget::Widget(id) => {
                            if let Some(st) = self.actions.get_mut(&id) {
                                st.keyboard_focused = true;
                            } else if let Some(st) = self.slides.get_mut(&id) {
                                st.keyboard_focused = true;
                            } else if let Some(st) = self.plain_buttons.get_mut(&id) {
                                st.keyboard_focused = true;
                            } else {
                                self.glass_keyboard_focused = Some(id);
                            }
                        }
                        FocusTarget::DateReelCol(id, col) => {
                            if let Some(st) = self.date_reels.get_mut(&id) {
                                if prev_id == Some(id) && st.focused_col != Some(col) {
                                    st.reel.snap_minute_on_blur();
                                }
                                st.focused_col = Some(col);
                                st.pressed = false;
                            }
                        }
                    }
                    return true;
                }
            }
        }
        let Some(fid) = self.focused else {
            return false;
        };
        for item in items {
            if let Item::ActionButton { id, rect, .. } = item
                && *id == fid
                && matches!(key, Key::Enter | Key::Char(' '))
                && let Some(st) = self.actions.get_mut(id)
            {
                if st.activate(&mut self.fonts) {
                    st.motion.flash_center(*rect);
                    return true;
                }
                return false;
            }
            if let Item::SlideToConfirm { id, rect, .. } = item
                && *id == fid
                && let Some(st) = self.slides.get_mut(id)
            {
                let sk = match key {
                    Key::Left => Some(SlideKey::Left),
                    Key::Right => Some(SlideKey::Right),
                    Key::Up => Some(SlideKey::Up),
                    Key::Down => Some(SlideKey::Down),
                    Key::PageUp => Some(SlideKey::PageUp),
                    Key::PageDown => Some(SlideKey::PageDown),
                    Key::Home => Some(SlideKey::Home),
                    Key::End => Some(SlideKey::End),
                    Key::Enter | Key::Char(' ') => Some(SlideKey::Hold),
                    _ => None,
                };
                if let Some(sk) = sk {
                    return st.key_down(*rect, sk);
                }
                return false;
            }
            if let Item::Input { id, .. } = item
                && *id == fid
                && let Some(st) = self.inputs.get_mut(id)
            {
                st.blink = 0.0;
                if key == Key::Escape {
                    if !st.buf.text.is_empty() {
                        st.buf.clear();
                        return true;
                    }
                    self.focused = None;
                    return true;
                }
                return st.buf.handle(key);
            }
            if let Item::Search {
                id, layers, limit, ..
            } = item
                && *id == fid
                && let Some(st) = self.searches.get_mut(id)
            {
                st.blink = 0.0;
                let results = search_results(layers, &st.buf.text, st.active_layer, *limit);
                match key {
                    Key::Escape => {
                        if !st.buf.text.is_empty() {
                            st.buf.clear();
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                            return true;
                        }
                        if st.active_layer.is_some() {
                            st.active_layer = None;
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                            return true;
                        }
                        self.focused = None;
                        return true;
                    }
                    Key::Tab => {
                        if !st.buf.text.is_empty()
                            && let Some((first, _)) = results.first()
                            && fold_search(&first.label).starts_with(&fold_search(&st.buf.text))
                        {
                            st.buf.set(first.label.clone());
                            return true;
                        }
                        return false;
                    }
                    Key::Right
                        if !st.buf.text.is_empty()
                            && !st.buf.selected_all
                            && st.buf.cursor == st.buf.len_chars() =>
                    {
                        if let Some((first, _)) = results.first()
                            && fold_search(&first.label).starts_with(&fold_search(&st.buf.text))
                            && first.label.chars().count() > st.buf.text.chars().count()
                        {
                            st.buf.set(first.label.clone());
                            return true;
                        }
                        return st.buf.handle(Key::Right);
                    }
                    Key::Down => {
                        if !results.is_empty() {
                            if st.hl.shown().is_some() {
                                st.highlighted = (st.highlighted + 1) % results.len();
                            }
                            st.hl.key(Some(st.highlighted));
                            return true;
                        }
                        return false;
                    }
                    Key::Up => {
                        if !results.is_empty() {
                            if st.hl.shown().is_some() {
                                st.highlighted =
                                    (st.highlighted + results.len() - 1) % results.len();
                            }
                            st.hl.key(Some(st.highlighted));
                            return true;
                        }
                        return false;
                    }
                    Key::Enter => {
                        if let Some((picked, _)) = results.get(st.highlighted) {
                            st.last_opened = Some(picked.label.clone());
                            st.buf.clear();
                            st.active_layer = None;
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                            return true;
                        }
                        return false;
                    }
                    Key::Backspace if st.buf.text.is_empty() => {
                        if st.active_layer.take().is_some() {
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            return true;
                        }
                        return false;
                    }
                    other => {
                        let changed = st.buf.handle(other);
                        if changed {
                            st.highlighted = 0;
                            st.hl = agentwm_gfx::design::Highlight::on(Some(0));
                            st.wait_timer = 0.0;
                        }
                        return changed;
                    }
                }
            }
            if let Item::Glass { id, material, .. } = item
                && *id == fid
                && *material != Material::Card
                && matches!(key, Key::Enter | Key::Char(' '))
            {
                self.clicked_buttons.push(*id);
                return true;
            }
            if let Item::DateReel { id, .. } = item
                && *id == fid
                && let Some(st) = self.date_reels.get_mut(id)
            {
                st.pressed = false;
                let col = st.focused_col.unwrap_or(0);
                let dk = match key {
                    Key::Left => Some(DateReelKey::Left),
                    Key::Right => Some(DateReelKey::Right),
                    Key::Up => Some(DateReelKey::Up),
                    Key::Down => Some(DateReelKey::Down),
                    Key::PageUp => Some(DateReelKey::PageUp),
                    Key::PageDown => Some(DateReelKey::PageDown),
                    Key::Home => Some(DateReelKey::Home),
                    Key::End => Some(DateReelKey::End),
                    Key::Char(c) => Some(DateReelKey::Char(c)),
                    _ => None,
                };
                if let Some(dk) = dk {
                    let (handled, next_col) = st.reel.key(col, dk);
                    st.focused_col = Some(next_col);
                    return handled;
                }
                return false;
            }
        }
        false
    }

    /// Delivers a key-release event to the focused widget (e.g. cancels Space/Enter hold glide
    /// on a [`Node::SlideToConfirm`]). Returns `true` if state changed.
    pub fn key_up(&mut self, items: &[Item], key: Key) -> bool {
        let Some(fid) = self.focused else {
            return false;
        };
        if !matches!(key, Key::Enter | Key::Char(' ')) {
            return false;
        }
        for item in items {
            if let Item::SlideToConfirm { id, .. } = item
                && *id == fid
                && let Some(st) = self.slides.get_mut(id)
            {
                return st.key_up(SlideKey::Hold);
            }
        }
        false
    }

    /// Cancels active keyboard hold/step state and clears focus on window/keyboard blur.
    pub fn blur(&mut self, _items: &[Item]) -> bool {
        let mut changed = false;
        for st in self.slides.values_mut() {
            changed |= st.blur();
        }
        self.glass_keyboard_focused = None;
        if let Some(fid) = self.focused.take() {
            if let Some(st) = self.actions.get_mut(&fid) {
                st.keyboard_focused = false;
            }
            if let Some(st) = self.plain_buttons.get_mut(&fid) {
                st.keyboard_focused = false;
            }
            if let Some(st) = self.date_reels.get_mut(&fid) {
                st.blur();
            }
            changed = true;
        }
        changed
    }
}
