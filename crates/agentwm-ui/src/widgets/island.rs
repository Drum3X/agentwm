//! The Island: the kit's glass Button that holds a label at rest, grows to hold any content and
//! buds small round islets beside it as liquid droplets. The body is a Button (its springs,
//! hover swell, press, press light and lens); it grows on the kit's morph springs and its
//! islets part on the bud spring, as agentwm's L6c island did (crates/agentwm-compositor/src/
//! island.rs at 281d83e), whose shapes and numbers are taken from there.

use agentwm_gfx::liquid::{Button, Lens, Pointer};
use agentwm_gfx::theme::Tokens;
use agentwm_text::{Run, Style};

use crate::paint::{blit_transformed_clipped, fill_alpha, shape_truncated};
use crate::state::*;
use crate::*;

mod motion;

pub use motion::{IslandFades, IslandFrame, IslandMotion, IsletFrame, IsletWant};

pub(crate) fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// An islet as laid out this frame: its shape and its mark.
#[derive(Debug, Clone, PartialEq)]
pub struct IsletItem {
    pub shape: IsletFrame,
    pub mark: IsletMark,
    pub mark_run: Option<Run>,
}

impl std::ops::Deref for IsletItem {
    type Target = IsletFrame;

    fn deref(&self) -> &IsletFrame {
        &self.shape
    }
}

/// What the content keys of an [`IslandMotion`] stand for: the content shown and the one that
/// still fades out.
pub struct IslandContents<T> {
    kept: Vec<(u64, T)>,
    last_key: u64,
}

impl<T> Default for IslandContents<T> {
    fn default() -> Self {
        IslandContents {
            kept: Vec::new(),
            last_key: 0,
        }
    }
}

impl<T> IslandContents<T> {
    pub fn get(&self, key: u64) -> Option<&T> {
        self.kept.iter().find(|c| c.0 == key).map(|c| &c.1)
    }

    pub fn get_mut(&mut self, key: u64) -> Option<&mut T> {
        self.kept.iter_mut().find(|c| c.0 == key).map(|c| &mut c.1)
    }

    /// Another content, under a key of its own.
    pub fn add(&mut self, content: T) -> u64 {
        self.last_key += 1;
        self.kept.push((self.last_key, content));
        self.last_key
    }

    /// Lets go of every content the motion no longer shows.
    pub fn keep(&mut self, fades: IslandFades) {
        let used = [fades.content, fades.leaving].map(|f| f.map(|f| f.0));
        self.kept.retain(|(k, _)| used.contains(&Some(*k)));
    }
}

/// One [`Node::Island`] across frames: its motion, and the nodes and marks that its contents'
/// keys and its islets' ids stand for.
pub(crate) struct IslandState {
    pub(crate) motion: IslandMotion,
    contents: IslandContents<Node>,
    marks: Vec<(u32, IsletMark)>,
}

impl IslandState {
    /// What the node wants now; `state` is `None` for an island first laid out.
    fn want(
        state: Option<IslandState>,
        rest: [f32; 2],
        content: Option<(&Node, [f32; 2])>,
        islets: &[Islet],
    ) -> IslandState {
        let wants: Vec<IsletWant> = islets
            .iter()
            .map(|i| IsletWant {
                id: i.id,
                side: i.side,
                tint: i.tint,
            })
            .collect();
        let first = state.is_none();
        let mut state = state.unwrap_or_else(|| IslandState {
            motion: IslandMotion::new(rest, None, &[]),
            contents: IslandContents::default(),
            marks: Vec::new(),
        });
        let shown = state.motion.fades().content.map(|c| c.0);
        let content = content.map(|(node, size)| {
            let same = shown.filter(|&k| state.contents.get(k) == Some(node));
            let key = same.unwrap_or_else(|| state.contents.add(node.clone()));
            (key, size)
        });
        if first {
            state.motion = IslandMotion::new(rest, content, &wants);
        } else {
            state.motion.want(rest, content, &wants);
        }
        state.contents.keep(state.motion.fades());
        for i in islets {
            match state.marks.iter_mut().find(|m| m.0 == i.id) {
                Some(m) => m.1 = i.mark.clone(),
                None => state.marks.push((i.id, i.mark.clone())),
            }
        }
        state
    }
}

/// One select list's highlight across frames.
#[derive(Default)]
pub(crate) struct ListState {
    pub(crate) hl: agentwm_gfx::design::Highlight,
    pub(crate) selected: Option<usize>,
    /// Its host sets the highlight and draws the fill ([`Ui::set_list_highlight`]).
    pub(crate) hosted: bool,
    /// Its host wants every hint in the ink of a lit row.
    pub(crate) lit: bool,
    pressed: Option<usize>,
    last_at: Option<[f32; 2]>,
}

fn row_at(rows: &[(Run, Option<Run>, bool, [f32; 4])], at: Option<[f32; 2]>) -> Option<usize> {
    let [px, py] = at?;
    rows.iter().position(|(_, _, disabled, r)| {
        !*disabled && px >= r[0] && py >= r[1] && px < r[0] + r[2] && py < r[1] + r[3]
    })
}

/// The pointer for item `i`: none where the item lies in an island that has not grown over that
/// spot yet.
pub(crate) fn seen_at(items: &[Item], i: usize, at: Option<[f32; 2]>) -> Option<[f32; 2]> {
    let body = items[..i].iter().enumerate().rev().find_map(|(k, item)| {
        let Item::Island {
            body,
            label,
            contents,
            ..
        } = item
        else {
            return None;
        };
        let held = label.0 + contents.iter().map(|c| c.0).sum::<usize>();
        (i <= k + held).then_some(*body)
    });
    at.filter(|&[x, y]| body.is_none_or(|[l, t, w, h]| x >= l && y >= t && x < l + w && y < t + h))
}

impl Ui {
    /// Lays out a [`Node::Island`] with the top left of its area at `at`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn place_island(
        &mut self,
        id: u32,
        label: &str,
        max_label: f32,
        size: Size,
        material: Material,
        content: Option<&Node>,
        islets: &[Islet],
        area: [f32; 2],
        at: [f32; 2],
        dark: f32,
        out: &mut Vec<Item>,
    ) {
        let dark = self.darks.get(&id).copied().unwrap_or(dark);
        let (rest_h, room, font) = size.metrics();
        let edge = match material {
            Material::Clear { .. } => 1.0,
            Material::Tinted { border, .. } => border.map_or(0.0, |_| 1.0),
            Material::Card => 0.0,
        };
        let run = shape_truncated(&mut self.fonts, label, &Style::new(font, 600), max_label);
        let rest = [(run.width + 2.0 * (room + edge)).max(rest_h), rest_h];
        let target = match content {
            Some(c) => {
                let s = self.measure(c);
                [s[0].max(rest_h), s[1].max(rest_h)]
            }
            None => rest,
        };
        let sized = content.map(|c| (c, target));
        let state = IslandState::want(self.islands.remove(&id), rest, sized, islets);
        let cx = at[0] + area[0] / 2.0;
        let IslandFrame {
            body,
            radius,
            grown,
            resting,
            islets: shapes,
        } = state.motion.frame([cx, at[1]]);
        let fades = state.motion.fades();
        let label_alpha = fades.label;
        let groups: Vec<(Node, f32)> = [fades.leaving, fades.content]
            .into_iter()
            .flatten()
            .filter_map(|(key, a)| Some((state.contents.get(key)?.clone(), a)))
            .collect();
        let parts: Vec<(IsletFrame, IsletMark)> = shapes
            .into_iter()
            .filter_map(|shape| {
                let mark = state.marks.iter().find(|m| m.0 == shape.id)?.1.clone();
                Some((shape, mark))
            })
            .collect();
        self.islands.insert(id, state);
        let start = out.len();
        out.push(Item::Probe {
            id: 0,
            body: [0.0; 4],
        });
        let text = Colour::TEXT.pick(dark);
        let mut label_n = 0;
        if label_alpha > 0.004 {
            out.push(Item::Text {
                x: cx - run.width / 2.0,
                baseline: at[1] + (rest_h - run.height()) / 2.0 + run.ascent,
                run,
                colour: text,
                alpha: 1.0,
            });
            label_n = 1;
        }
        let mut contents = Vec::new();
        for (node, alpha) in groups {
            if alpha <= 0.004 {
                continue;
            }
            let s = self.measure(&node);
            let from = out.len();
            let corner = [cx - s[0] / 2.0, at[1]];
            self.place(&node, corner, dark, out);
            contents.push((out.len() - from, alpha, [corner[0], corner[1], s[0], s[1]]));
        }
        let islets = parts
            .into_iter()
            .map(|(shape, mark)| {
                let mark_run = match &mark {
                    IsletMark::Word(word) => {
                        Some(self.fonts.shape(word, &Style::new(font + 2.0, 700)))
                    }
                    IsletMark::Dot(_) => None,
                };
                IsletItem {
                    shape,
                    mark,
                    mark_run,
                }
            })
            .collect();
        out[start] = Item::Island {
            id,
            body,
            radius,
            material,
            resting,
            grown,
            dark,
            label: (label_n, label_alpha),
            contents,
            islets,
        };
    }

    /// Lays out a [`Node::SelectList`] at `at`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn place_select_list(
        &mut self,
        id: u32,
        options: &[SelectOption],
        width: f32,
        start: usize,
        keys: bool,
        at: [f32; 2],
        dark: f32,
        out: &mut Vec<Item>,
    ) {
        let text_colour = Colour::TEXT.pick(dark);
        let state = self.lists.entry(id).or_insert_with(|| ListState {
            hl: agentwm_gfx::design::Highlight::on(Some(
                start.min(options.len().saturating_sub(1)),
            )),
            ..ListState::default()
        });
        let (highlighted, selected) = (state.hl.shown().map(|(r, _)| r), state.selected);
        let rows = options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let weight = if selected == Some(i) { 600 } else { 500 };
                let run = self.fonts.shape(&o.label, &text_style(ts::BODY, weight));
                let hint = o
                    .hint
                    .as_ref()
                    .map(|h| self.fonts.shape(h, &text_style(ts::CALLOUT, 500)));
                let rect = [
                    at[0],
                    at[1] + i as f32 * SELECT_OPTION_H,
                    width,
                    SELECT_OPTION_H,
                ];
                (run, hint, o.disabled, rect)
            })
            .collect();
        out.push(Item::SelectList {
            id,
            rows,
            highlighted,
            selected,
            keys,
            dark,
            text_colour,
        });
    }

    /// Moves the islands and their islets on, and the select lists' highlights.
    pub(crate) fn step_islands(
        &mut self,
        items: &[Item],
        pointer: Pointer,
        bg_pointer: Pointer,
        released: Option<u32>,
        dt: f32,
    ) -> bool {
        let mut moving = false;
        let began = bg_pointer.down && !self.was_down && self.grabbed_button.is_none();
        for (i, item) in items.iter().enumerate() {
            match item {
                Item::Island { id, .. } => {
                    let Some(frame) = island_frame(item) else {
                        continue;
                    };
                    // (Body first, then each islet apart: a button each.)
                    let body = frame.resting.then_some((*id, frame.body, frame.radius));
                    let islets = frame.islets.iter().filter(|i| i.apart);
                    for (bid, rect, r) in body
                        .into_iter()
                        .chain(islets.map(|i| (i.id, i.rect(), i.r)))
                    {
                        let over = |p: Pointer| p.at.is_some_and(|at| Button::over(rect, r, at));
                        if began && over(bg_pointer) {
                            self.grabbed_button = Some(bid);
                        }
                        if released == Some(bid) && over(pointer) {
                            self.clicked_buttons.push(bid);
                        }
                    }
                    let grabbed = self.grabbed_button;
                    if let Some(st) = self.islands.get_mut(id) {
                        let whose = |part: Option<u32>| {
                            if grabbed == Some(part.unwrap_or(*id)) {
                                pointer
                            } else {
                                bg_pointer
                            }
                        };
                        moving |= st.motion.step(&frame, whose, dt);
                    }
                }
                Item::SelectList { id, rows, .. } => {
                    let st = self.lists.entry(*id).or_default();
                    let under = row_at(rows, seen_at(items, i, bg_pointer.at));
                    // The pointer moves the highlight only when it moves, so keys keep theirs.
                    if bg_pointer.at != st.last_at {
                        st.last_at = bg_pointer.at;
                        moving |= st.hl.pointer(under);
                    }
                    if bg_pointer.down && !self.was_down {
                        st.pressed = under;
                    }
                    let pressed = bg_pointer.down && st.pressed.is_some() && st.pressed == under;
                    if st.hl.pressed != pressed {
                        st.hl.pressed = pressed;
                        moving = true;
                    }
                    if !bg_pointer.down
                        && self.was_down
                        && let Some(row) = st.pressed.take()
                        && under == Some(row)
                    {
                        st.selected = Some(row);
                        self.chosen.push((*id, Some(row)));
                        moving = true;
                    }
                    moving |= st.hl.step(dt);
                }
                _ => {}
            }
        }
        moving
    }

    /// A key for a select list that takes keys: Up, Down, Enter, a row's number, Escape.
    pub(crate) fn key_lists(&mut self, items: &[Item], key: Key) -> bool {
        for item in items {
            let Item::SelectList {
                id,
                rows,
                keys: true,
                ..
            } = item
            else {
                continue;
            };
            let st = self.lists.entry(*id).or_default();
            let enabled: Vec<usize> = (0..rows.len()).filter(|&i| !rows[i].2).collect();
            let at = st.hl.row.and_then(|h| enabled.iter().position(|&i| i == h));
            // A highlight the pointer left comes back on its row first.
            if matches!(key, Key::Down | Key::Up | Key::Enter) && st.hl.wake() {
                return true;
            }
            match key {
                Key::Down | Key::Up => {
                    let next = match (at, key) {
                        (None, _) => 0,
                        (Some(p), Key::Down) => (p + 1).min(enabled.len().saturating_sub(1)),
                        (Some(p), _) => p.saturating_sub(1),
                    };
                    st.hl.key(enabled.get(next).copied());
                    return true;
                }
                Key::Enter => {
                    if let Some((h, _)) = st.hl.shown() {
                        st.selected = Some(h);
                        self.chosen.push((*id, Some(h)));
                    }
                    return true;
                }
                Key::Escape => {
                    self.chosen.push((*id, None));
                    return true;
                }
                Key::Char(c) if c.is_ascii_digit() && c != '0' => {
                    let row = c as usize - '1' as usize;
                    if rows.get(row).is_some_and(|r| !r.2) {
                        st.hl.key(Some(row));
                        st.selected = Some(row);
                        self.chosen.push((*id, Some(row)));
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// The lenses of an island: its body (with the islets still melted into it) and each islet
    /// apart.
    pub(crate) fn island_lenses(&self, item: &Item, surface: Rgb) -> Vec<(u32, Lens)> {
        let Item::Island {
            id, material, dark, ..
        } = item
        else {
            return Vec::new();
        };
        let (Some(frame), Some(state)) = (island_frame(item), self.islands.get(id)) else {
            return Vec::new();
        };
        state
            .motion
            .lenses(&frame, *material, *dark, surface)
            .into_iter()
            .map(|(part, lens)| (part.unwrap_or(*id), lens))
            .collect()
    }

    /// Paints an island's label, content and islet marks; returns how many items after it were
    /// its own.
    pub(crate) fn paint_island(
        &mut self,
        items: &[Item],
        i: usize,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) -> usize {
        let Item::Island {
            id,
            body,
            radius,
            resting,
            label,
            contents,
            islets,
            ..
        } = &items[i]
        else {
            return 0;
        };
        let (off, stretch) = if *resting {
            self.islands
                .get(id)
                .and_then(|s| s.motion.button(None))
                .map_or(([0.0; 2], [1.0; 2]), |b| b.transform(*body))
        } else {
            ([0.0; 2], [1.0; 2])
        };
        let dst = |r: [f32; 4]| [r[0] - shift[0], r[1] - shift[1], r[2], r[3]];
        let clip = Some((dst(*body), *radius));
        let mut at = i + 1;
        let mut groups = vec![(label.0, label.1, *body, false, false)];
        let last = contents.len().saturating_sub(1);
        groups.extend(
            contents
                .iter()
                .enumerate()
                .map(|(k, &(n, a, r))| (n, a, r, true, k < last)),
        );
        for (n, alpha, rect, clipped, leaving) in groups {
            let end = (at + n).min(items.len());
            if n > 0 {
                let pad = 2.0;
                let lw = ((rect[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                let lh = ((rect[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
                let mut local = vec![[0.0f32; 4]; lw * lh];
                // Lists in the content keep their highlight inside the body, LIST_INSET in;
                // content on its way out shows none, so only one highlight is ever seen.
                self.list_clip = clipped
                    .then(|| agentwm_gfx::design::inset(*body, agentwm_gfx::design::LIST_INSET));
                self.list_muted = leaving;
                self.paint_shifted(
                    &items[at..end],
                    [rect[0] - pad, rect[1] - pad],
                    scale,
                    &mut local,
                    lw,
                    false,
                );
                self.list_clip = None;
                self.list_muted = false;
                let (o, s) = if clipped {
                    ([0.0; 2], [1.0; 2])
                } else {
                    (off, stretch)
                };
                blit_transformed_clipped(
                    &local,
                    lw,
                    lh,
                    pad,
                    dst(rect),
                    o,
                    s,
                    alpha,
                    if clipped { clip } else { None },
                    scale,
                    layer,
                    width,
                );
            }
            at = end;
        }
        for islet in islets {
            let alpha = islet.mark_alpha();
            if alpha <= 0.004 {
                continue;
            }
            let rect = islet.rect();
            let (o, s) = if islet.apart {
                self.islands
                    .get(id)
                    .and_then(|s| s.motion.button(Some(islet.id)))
                    .map_or(([0.0; 2], [1.0; 2]), |b| b.transform(rect))
            } else {
                ([0.0; 2], [1.0; 2])
            };
            let pad = 2.0;
            let lw = ((rect[2] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let lh = ((rect[3] + 2.0 * pad) * scale).ceil().max(1.0) as usize;
            let mut local = vec![[0.0f32; 4]; lw * lh];
            let c = [pad + islet.r, pad + islet.r];
            match (&islet.mark, &islet.mark_run) {
                (IsletMark::Word(_), Some(run)) => self.fonts.paint(
                    run,
                    c[0] - run.width / 2.0,
                    c[1] - run.height() / 2.0 + run.ascent,
                    scale,
                    [1.0; 3],
                    1.0,
                    &mut local,
                    lw,
                ),
                (IsletMark::Dot(colour), _) => {
                    let d = islet.r * 0.625;
                    fill_alpha(
                        [c[0] - d / 2.0, c[1] - d / 2.0, d, d],
                        d / 2.0,
                        *colour,
                        1.0,
                        scale,
                        &mut local,
                        lw,
                    );
                }
                _ => {}
            }
            blit_transformed_clipped(
                &local,
                lw,
                lh,
                pad,
                dst(rect),
                o,
                s,
                alpha,
                None,
                scale,
                layer,
                width,
            );
        }
        at - i - 1
    }

    /// Paints a select list's rows as the Select paints its own, and its one highlight.
    pub(crate) fn paint_select_list(
        &mut self,
        item: &Item,
        shift: [f32; 2],
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let Item::SelectList {
            id,
            rows,
            dark,
            text_colour,
            ..
        } = item
        else {
            return;
        };
        let (hl, hosted, all_lit) = self
            .lists
            .get(id)
            .map(|s| (s.hl, s.hosted, s.lit))
            .unwrap_or_default();
        let all = rows.iter().fold(None::<[f32; 4]>, |acc, r| {
            let r = r.3;
            Some(match acc {
                None => r,
                Some(a) => {
                    let x0 = a[0].min(r[0]);
                    let y0 = a[1].min(r[1]);
                    let x1 = (a[0] + a[2]).max(r[0] + r[2]);
                    let y1 = (a[1] + a[3]).max(r[1] + r[3]);
                    [x0, y0, x1 - x0, y1 - y0]
                }
            })
        });
        let inner = self.list_clip.or(all).unwrap_or_default();
        let mut shown_row = None;
        if !self.list_muted
            && let Some((row, _)) = hl.shown()
            && let Some((_, _, false, rect)) = rows.get(row)
        {
            let rect = *rect;
            let keyed = if hosted {
                hl.reached == agentwm_gfx::design::Reached::Keyboard
            } else {
                self.paint_highlight(
                    *id, &hl, rect, rect, inner, *dark, 1.0, shift, scale, layer, width,
                )
            };
            shown_row = Some((row, if keyed { RowInk::Selected } else { RowInk::Lit }));
        }
        for (idx, (run, hint, disabled, rect)) in rows.iter().enumerate() {
            let r = [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
            let ink = match shown_row {
                Some((row, ink)) if row == idx => ink,
                _ if all_lit => RowInk::Lit,
                _ => RowInk::Plain,
            };
            paint_option_row(
                &mut self.fonts,
                r,
                run,
                hint.as_ref(),
                ink,
                if *disabled { 0.4 } else { 1.0 },
                *dark,
                *text_colour,
                scale,
                layer,
                width,
            );
        }
    }
}

/// What a list row lies on, which picks its ink: the glass, the hover or press fill, or the
/// keyboard selection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowInk {
    Plain,
    Lit,
    Selected,
}

impl RowInk {
    /// The ink of a key hint beside a word in `text`, on glass `dark` of the way from light (0)
    /// to dark (1). The page moves it as it moves the word; on a lit row, where there is no
    /// contrast to spare, it stays, but never stronger than the word.
    pub(crate) fn hint(self, dark: f32, text: Rgb) -> Rgb {
        let tokens = Tokens::for_dark(dark);
        match self {
            RowInk::Plain => crate::Colour::SECONDARY.pick(dark),
            RowInk::Lit => std::array::from_fn(|i| {
                let ink = tokens.text_secondary_lit[i];
                if dark > 0.5 {
                    ink.min(text[i])
                } else {
                    ink.max(text[i])
                }
            }),
            RowInk::Selected => tokens.selection_text,
        }
    }
}

/// One of a Select's rows: its word and its key hint at the end; on the keyboard selection, in
/// `Tokens::selection_text`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_option_row(
    fonts: &mut agentwm_text::Fonts,
    rect: [f32; 4],
    run: &Run,
    hint: Option<&Run>,
    ink: RowInk,
    alpha: f32,
    dark: f32,
    text_colour: Rgb,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let hint_colour = ink.hint(dark, text_colour);
    let text_colour = if ink == RowInk::Selected {
        Tokens::for_dark(dark).selection_text
    } else {
        text_colour
    };
    let baseline = rect[1] + (rect[3] - run.height()) / 2.0 + run.ascent;
    fonts.paint(
        run,
        rect[0] + SELECT_OPTION_PAD_X,
        baseline,
        scale,
        text_colour,
        alpha,
        layer,
        width,
    );
    if let Some(h) = hint {
        let baseline = rect[1] + (rect[3] - h.height()) / 2.0 + h.ascent;
        fonts.paint(
            h,
            rect[0] + rect[2] - SELECT_OPTION_PAD_X - h.width,
            baseline,
            scale,
            hint_colour,
            alpha,
            layer,
            width,
        );
    }
}

/// The shapes an [`Item::Island`] was laid out with.
fn island_frame(item: &Item) -> Option<IslandFrame> {
    let Item::Island {
        body,
        radius,
        grown,
        resting,
        islets,
        ..
    } = item
    else {
        return None;
    };
    Some(IslandFrame {
        body: *body,
        radius: *radius,
        grown: *grown,
        resting: *resting,
        islets: islets.iter().map(|i| i.shape).collect(),
    })
}

#[cfg(test)]
mod tests;
