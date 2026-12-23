//! The Island: the kit's glass Button that holds a label at rest, grows to hold any content and
//! buds small round islets beside it as liquid droplets. The body is a Button (its springs,
//! hover swell, press, press light and lens); it grows on the kit's morph springs and its
//! islets part on the bud spring, as agentwm's L6c island did (crates/agentwm-compositor/src/
//! island.rs at 281d83e), whose shapes and numbers are taken from there.

use agentwm_gfx::liquid::{
    Blob, BlobMaterial, Button, Lens, Motion, Pointer, Spring, popup::morph, tokens::springs,
};
use agentwm_gfx::theme::{Material as Vibrancy, Tokens};
use agentwm_text::{Run, Style};

use crate::paint::{blit_transformed_clipped, fill_alpha, shape_truncated};
use crate::state::*;
use crate::*;

/// The largest corner once it grows: concentric with list rows LIST_INSET in.
pub(crate) const MAX_RADIUS: f32 = agentwm_gfx::design::LIST_RADIUS;
/// The gap an islet parts to.
pub(crate) const GAP: f32 = 10.0;
/// How soft the bridge to an islet is while it is close: it stretches into a neck and snaps.
const MELT: f32 = 16.0;
/// How wide a tinted islet's neck is where it thins.
const NECK: f32 = 10.0;
/// Room kept around an islet on the lens's canvas.
const ISLET_ROOM: f32 = 12.0;
/// The frosted panel's blur once it has grown (agentwm-compositor's `switcher::PANEL_BLUR`).
const PANEL_BLUR: f32 = 5.0;

/// It grows along its long side with a little bounce and down critically damped (the kit's
/// `MORPH`), and shrinks without one.
const GROW_W: Motion = Motion {
    omega: morph::CROSS_SPEED,
    zeta: morph::CROSS_DAMPING + 0.2,
};
const GROW_H: Motion = Motion {
    omega: morph::CROSS_SPEED,
    zeta: morph::OPEN_DAMPING,
};
const SHRINK: Motion = Motion {
    omega: morph::CLOSE_SPEED,
    zeta: 1.0,
};
/// An islet melting back: the morph's swing.
const SPLIT: Motion = Motion {
    omega: morph::SWING_SPEED,
    zeta: morph::SWING_DAMPING,
};

/// Parting on the kit's bud spring (the neck stretches before it snaps); melting back on the
/// swing.
fn part(on: bool) -> Motion {
    if on { springs::BUD_OUT } else { SPLIT }
}

/// How long content that is replaced takes to fade out, seconds.
const FADE_OUT: f32 = morph::CLOSE_FADE;

pub(crate) fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Content shows as the island reaches its size: its opacity when the island is `w` by `h` on
/// its way to `target`.
pub(crate) fn content_alpha([w, h]: [f32; 2], [tw, th]: [f32; 2]) -> f32 {
    let off = ((w - tw).abs() / tw.max(1.0)).max((h - th).abs() / th.max(1.0));
    1.0 - smoothstep(0.0, 0.2, off)
}

/// An islet as laid out this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct IsletItem {
    pub id: u32,
    pub side: Side,
    pub centre: [f32; 2],
    pub r: f32,
    /// How soft its bridge to the body is (0 once apart).
    pub soft: f32,
    /// How far it has parted (0 melted in, 1 apart).
    pub part: f32,
    /// Apart and still wanted: a button of its own.
    pub apart: bool,
    pub tint: Option<Rgb>,
    pub mark: IsletMark,
    pub mark_run: Option<Run>,
}

impl IsletItem {
    pub fn rect(&self) -> [f32; 4] {
        let [cx, cy] = self.centre;
        [cx - self.r, cy - self.r, 2.0 * self.r, 2.0 * self.r]
    }
}

/// Where an islet of diameter `side` is when it has parted by `s` from a body `[x, y, w, h]`:
/// its centre, radius and the softness of its bridge.
pub(crate) fn islet_shape(body: [f32; 4], side: f32, at: Side, s: f32) -> ([f32; 2], f32, f32) {
    let [x, y, w, _] = body;
    let soft = MELT * (1.0 - smoothstep(0.55, 1.0, s));
    let r = side / 2.0 * lerp(0.5, 1.0, s.clamp(0.0, 1.0));
    let cy = y + side / 2.0;
    let cx = match at {
        Side::Left => lerp(x + side / 2.0, x - GAP - side / 2.0, s),
        Side::Right => lerp(x + w - side / 2.0, x + w + GAP + side / 2.0, s),
    };
    ([cx, cy], r, soft)
}

struct IsletAnim {
    islet: Islet,
    part: Spring,
    present: bool,
}

/// One island's motion across frames.
pub(crate) struct IslandState {
    w: Spring,
    h: Spring,
    rest: [f32; 2],
    target: [f32; 2],
    shown: Option<Node>,
    shown_alpha: f32,
    leaving: Option<(Node, f32)>,
    label_alpha: f32,
    islets: Vec<IsletAnim>,
}

impl IslandState {
    fn new(rest: [f32; 2], target: [f32; 2], content: Option<&Node>, islets: &[Islet]) -> Self {
        IslandState {
            w: Spring::at(target[0]),
            h: Spring::at(target[1]),
            rest,
            target,
            shown: content.cloned(),
            shown_alpha: if content.is_some() { 1.0 } else { 0.0 },
            leaving: None,
            label_alpha: if content.is_some() { 0.0 } else { 1.0 },
            islets: islets
                .iter()
                .map(|i| IsletAnim {
                    islet: i.clone(),
                    part: Spring::at(1.0),
                    present: true,
                })
                .collect(),
        }
    }

    /// What the node wants now.
    fn want(&mut self, rest: [f32; 2], target: [f32; 2], content: Option<&Node>, islets: &[Islet]) {
        self.rest = rest;
        self.target = target;
        if self.shown.as_ref() != content {
            if let Some(old) = self.shown.take()
                && self.shown_alpha > 0.004
            {
                self.leaving = Some((old, self.shown_alpha));
            }
            self.shown = content.cloned();
            self.shown_alpha = 0.0;
        }
        for a in &mut self.islets {
            a.present = false;
        }
        for i in islets {
            match self.islets.iter_mut().find(|a| a.islet.id == i.id) {
                Some(a) => {
                    a.islet = i.clone();
                    a.present = true;
                }
                None => self.islets.push(IsletAnim {
                    islet: i.clone(),
                    part: Spring::default(),
                    present: true,
                }),
            }
        }
    }

    pub(crate) fn size(&self) -> [f32; 2] {
        [self.w.x, self.h.x]
    }

    /// At rest as a pill with its label: a button.
    pub(crate) fn resting(&self) -> bool {
        self.shown.is_none()
    }

    pub(crate) fn now(&self) -> ([f32; 2], Vec<(u32, f32)>) {
        (
            self.size(),
            self.islets.iter().map(|a| (a.islet.id, a.part.x)).collect(),
        )
    }

    /// Moves it `dt` seconds on; false once nothing moves.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let grow = |x: f32, t: f32, m: Motion| if t > x { m } else { SHRINK };
        let mw = grow(self.w.x, self.target[0], GROW_W);
        let mh = grow(self.h.x, self.target[1], GROW_H);
        let mut moving = self.w.step(self.target[0], mw, dt);
        moving |= self.h.step(self.target[1], mh, dt);
        let size = self.size();
        let label = if self.shown.is_none() {
            content_alpha(size, self.rest)
        } else {
            (self.label_alpha - dt / FADE_OUT).max(0.0)
        };
        moving |= label != self.label_alpha;
        self.label_alpha = label;
        let shown = if self.shown.is_some() {
            content_alpha(size, self.target)
        } else {
            0.0
        };
        moving |= shown != self.shown_alpha;
        self.shown_alpha = shown;
        if let Some((_, a)) = &mut self.leaving {
            *a -= dt / FADE_OUT;
            moving = true;
            if *a <= 0.0 {
                self.leaving = None;
            }
        }
        for a in &mut self.islets {
            let on = a.present;
            moving |= a.part.step(if on { 1.0 } else { 0.0 }, part(on), dt);
        }
        self.islets
            .retain(|a| a.present || a.part.x > 0.0 || a.part.v.abs() > 0.0);
        moving
    }
}

/// One select list's highlight across frames.
#[derive(Default)]
pub(crate) struct ListState {
    pub(crate) hl: agentwm_gfx::design::Highlight,
    pub(crate) selected: Option<usize>,
    pressed: Option<usize>,
    last_at: Option<[f32; 2]>,
}

fn row_at(rows: &[(Run, Option<Run>, bool, [f32; 4])], at: Option<[f32; 2]>) -> Option<usize> {
    let [px, py] = at?;
    rows.iter().position(|(_, _, disabled, r)| {
        !*disabled && px >= r[0] && py >= r[1] && px < r[0] + r[2] && py < r[1] + r[3]
    })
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
        let state = self
            .islands
            .entry(id)
            .or_insert_with(|| IslandState::new(rest, target, content, islets));
        state.want(rest, target, content, islets);
        let [w, h] = state.size();
        let resting = state.resting();
        let label_alpha = state.label_alpha;
        let mut groups: Vec<(Node, f32)> = Vec::new();
        if let Some((n, a)) = &state.leaving {
            groups.push((n.clone(), *a));
        }
        if let Some(n) = &state.shown {
            groups.push((n.clone(), state.shown_alpha));
        }
        let parts: Vec<(Islet, f32, bool)> = state
            .islets
            .iter()
            .map(|a| (a.islet.clone(), a.part.x, a.present))
            .collect();
        let cx = at[0] + area[0] / 2.0;
        let body = [cx - w / 2.0, at[1], w, h];
        let radius = (h / 2.0).min(MAX_RADIUS);
        let grown = ((h - rest_h) / (target[1].max(rest[1] + 1.0) - rest_h))
            .clamp(0.0, 1.0)
            .max(((h - rest_h) / 24.0).clamp(0.0, 1.0));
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
                baseline: at[1] + (h - run.height()) / 2.0 + run.ascent,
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
            .map(|(islet, s, present)| {
                let (centre, r, soft) = islet_shape(body, rest_h, islet.side, s);
                let mark_run = match &islet.mark {
                    IsletMark::Word(word) => {
                        Some(self.fonts.shape(word, &Style::new(font + 2.0, 700)))
                    }
                    IsletMark::Dot(_) => None,
                };
                IsletItem {
                    id: islet.id,
                    side: islet.side,
                    centre,
                    r,
                    soft,
                    part: s,
                    apart: present && s >= 0.999,
                    tint: islet.tint,
                    mark: islet.mark,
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
        for item in items {
            match item {
                Item::Island {
                    id,
                    body,
                    radius,
                    resting,
                    islets,
                    ..
                } => {
                    // (Body first, then each islet apart: a button each.)
                    let mut parts = vec![(*id, *body, *radius, *resting)];
                    for i in islets {
                        parts.push((i.id, i.rect(), i.r, i.apart));
                    }
                    for (bid, rect, r, live) in parts {
                        let over = live && pointer.at.is_some_and(|at| Button::over(rect, r, at));
                        if live
                            && began
                            && bg_pointer.at.is_some_and(|at| Button::over(rect, r, at))
                        {
                            self.grabbed_button = Some(bid);
                        }
                        if live && released == Some(bid) && over {
                            self.clicked_buttons.push(bid);
                        }
                        let ptr = if !live {
                            Pointer::default()
                        } else if self.grabbed_button == Some(bid) {
                            pointer
                        } else {
                            bg_pointer
                        };
                        moving |= self
                            .buttons
                            .entry(bid)
                            .or_insert_with(crate::lenses::resting)
                            .step(rect, r, ptr, dt);
                    }
                    if let Some(st) = self.islands.get_mut(id) {
                        moving |= st.step(dt);
                    }
                }
                Item::SelectList { id, rows, .. } => {
                    let st = self.lists.entry(*id).or_default();
                    let under = row_at(rows, bg_pointer.at);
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
            let shown = st.hl.shown().is_some();
            match key {
                Key::Down | Key::Up => {
                    // A faded highlight comes back on its row first.
                    let next = match (at, key) {
                        (None, _) => 0,
                        (Some(p), _) if !shown => p,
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
    pub(crate) fn island_lenses(&mut self, item: &Item, surface: Rgb) -> Vec<(u32, Lens)> {
        let Item::Island {
            id,
            body,
            radius,
            material,
            grown,
            dark,
            islets,
            ..
        } = item
        else {
            return Vec::new();
        };
        let corner = (*radius < body[3] / 2.0 - 0.01).then_some(*radius);
        let base = self
            .buttons
            .entry(*id)
            .or_insert_with(crate::lenses::resting)
            .lens(*body, corner, surface);
        let mut lens = frosted(
            crate::lenses::apply_material(base, *material),
            *grown,
            *dark,
        );
        let centre = [lens.left + lens.cx, lens.top + lens.cy];
        let (l0, t0) = (lens.left, lens.top);
        let (mut x0, mut y0, mut x1, mut y1) = (l0, t0, l0 + lens.width, t0 + lens.height);
        let mut out = Vec::new();
        let mut blob_used = false;
        for i in islets.iter() {
            if i.apart {
                let rect = i.rect();
                let base = self
                    .buttons
                    .entry(i.id)
                    .or_insert_with(crate::lenses::resting)
                    .lens(rect, None, surface);
                let l = match i.tint {
                    Some(fill) => {
                        crate::lenses::apply_material(base, Material::Tinted { fill, border: None })
                    }
                    None => frosted(
                        crate::lenses::apply_material(base, *material),
                        *grown,
                        *dark,
                    ),
                };
                out.push((i.id, l));
                continue;
            }
            let ([cx, cy], r) = (i.centre, i.r);
            x0 = x0.min(cx - r - ISLET_ROOM);
            y0 = y0.min(cy - r - ISLET_ROOM);
            x1 = x1.max(cx + r + ISLET_ROOM);
            y1 = y1.max(cy + r + ISLET_ROOM);
            let k = i.soft.max(0.01);
            match i.tint {
                Some(colour) if !blob_used => {
                    blob_used = true;
                    let edge = match i.side {
                        Side::Left => body[0],
                        Side::Right => body[0] + body[2],
                    };
                    let towards = match i.side {
                        Side::Left => cx + r,
                        Side::Right => cx - r,
                    };
                    lens.blob = Some(Blob {
                        x: cx - centre[0],
                        y: cy - centre[1],
                        hx: r,
                        hy: r,
                        r,
                        k,
                        neck: Some([(edge + towards) / 2.0 - centre[0], NECK]),
                        fade: None,
                        material: Some(tinted_glass(colour)),
                    });
                }
                _ => lens.droplets.push([cx - centre[0], cy - centre[1], r, k]),
            }
        }
        lens.left = x0;
        lens.top = y0;
        lens.width = x1 - x0;
        lens.height = y1 - y0;
        lens.cx += l0 - x0;
        lens.cy += t0 - y0;
        let mut all = vec![(*id, lens)];
        all.extend(out);
        all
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
            self.buttons
                .get(id)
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
            let alpha = smoothstep(0.35, 1.0, islet.part);
            if alpha <= 0.004 {
                continue;
            }
            let rect = islet.rect();
            let (o, s) = if islet.apart {
                self.buttons
                    .get(&islet.id)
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
        let hl = self.lists.get(id).map(|s| s.hl).unwrap_or_default();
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
        let mut keyed_row = None;
        if !self.list_muted
            && let Some((row, _)) = hl.shown()
            && let Some((_, _, false, rect)) = rows.get(row)
        {
            let rect = *rect;
            let keyed = self.paint_highlight(
                *id, &hl, rect, rect, inner, *dark, 1.0, shift, scale, layer, width,
            );
            if keyed {
                keyed_row = Some(row);
            }
        }
        for (idx, (run, hint, disabled, rect)) in rows.iter().enumerate() {
            let r = [rect[0] - shift[0], rect[1] - shift[1], rect[2], rect[3]];
            paint_option_row(
                &mut self.fonts,
                r,
                run,
                hint.as_ref(),
                keyed_row == Some(idx),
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

/// One of a Select's rows: its word and its key hint at the end; on the keyboard selection, in
/// `Tokens::selection_text`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_option_row(
    fonts: &mut agentwm_text::Fonts,
    rect: [f32; 4],
    run: &Run,
    hint: Option<&Run>,
    selected: bool,
    alpha: f32,
    dark: f32,
    text_colour: Rgb,
    scale: f32,
    layer: &mut [[f32; 4]],
    width: usize,
) {
    let tokens = Tokens::for_dark(dark);
    let (text_colour, hint_colour) = if selected {
        (tokens.selection_text, tokens.selection_text)
    } else {
        (text_colour, tokens.text_secondary)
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

/// The theme's frosted panel material over the glass as far as it has grown.
fn frosted(mut lens: Lens, grown: f32, dark: f32) -> Lens {
    if grown <= 0.0 {
        return lens;
    }
    let m = Vibrancy::eased(dark);
    lens.tune.saturation = lerp(lens.tune.saturation, m.saturation, grown);
    if let Some(r) = lens.refraction.as_mut() {
        r.frost = lerp(r.frost, r.frost.max(m.fill_alpha), grown);
        r.blur = lerp(r.blur, r.blur.max(PANEL_BLUR), grown);
    }
    lens
}

/// A tinted islet's glass while it is melted into the body: frosted glass wholly in `colour`
/// (the L6c island's `red_glass`).
fn tinted_glass(colour: Rgb) -> BlobMaterial {
    BlobMaterial {
        frost: 0.85,
        blur: PANEL_BLUR,
        bend_curve: 4.0,
        bend_depth: 1.0,
        border_alpha: 0.3,
        border_width: 0.5,
        color: Some(colour),
        saturation: Some(1.4),
        border_shade: 1.0,
    }
}

#[cfg(test)]
mod tests {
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
        let want = ui.buttons[&ID].lens(body(&items), None, [0.5; 3]);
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
        // The label fades out first; the content shows only as the island nears its size.
        assert_eq!(alphas[1].0, 0.0);
        assert!(alphas[1].1 < 1.0);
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
        assert!(left.centre[0] + left.r <= b[0] - GAP + 0.01);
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
        assert!(right.centre[0] - right.r >= b[0] + b[2] + GAP - 0.01);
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
        let selections = [Tokens::DARK.selection, Tokens::LIGHT.selection];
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
        assert!(
            !selections.contains(&on[0].colour),
            "the pointer's is the hover"
        );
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
        // An arrow brings it back on its row, as the neutral selection, opaque and with no hue.
        let items = ui.layout(&n, [0.0, 0.0], 1.0);
        assert!(ui.key(&items, Key::Down));
        assert_eq!(ui.list_highlighted(530), Some(2));
        let back = paint(&mut ui);
        assert_eq!(back.len(), 1);
        assert!(selections.contains(&back[0].colour) && back[0].alpha > on[0].alpha);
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
}
