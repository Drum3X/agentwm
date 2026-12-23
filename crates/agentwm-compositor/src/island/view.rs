//! Draws the island: paints what changed, moves the motion on by one frame, and says where
//! each picture and each glass goes.

use std::collections::HashMap;

use agentwm_gfx::{
    design::{self, Highlight, Reached},
    liquid::{Lens, Pointer},
    theme::Tokens,
};
use agentwm_ui::{
    Colour, IslandFades, IslandFrame, IslandMotion, IsletFrame, IsletWant, Material, Node, Side,
    highlight_fill, text_style, ts,
};
use smithay::output::Output;

use super::{
    BANG, Content, Hit, Hits, Picture, RED, SHARE, SIDE, Screen, TOP,
    content::{Built, CLOSE_ID, Key, LIST_PAD, build, build_lit, centred, disc, dot, text},
};
use crate::{own_ui::OwnUi, state::State};

/// The sheets one screen's island paints into.
#[derive(Clone, Copy)]
struct Sheets {
    title: [&'static str; 2],
    main: [&'static str; 2],
    lit: &'static str,
    bang: &'static str,
    share: &'static str,
    highlight: &'static str,
    panels: [&'static str; 3],
}

impl Sheets {
    fn of(output: &str) -> Sheets {
        static NAMES: std::sync::Mutex<Option<HashMap<String, Sheets>>> =
            std::sync::Mutex::new(None);
        let mut names = NAMES.lock().unwrap();
        *names
            .get_or_insert_with(HashMap::new)
            .entry(output.to_string())
            .or_insert_with(|| {
                let leak = |what: &str| -> &'static str {
                    Box::leak(format!("island-{what}-{output}").into_boxed_str())
                };
                Sheets {
                    title: [leak("title-a"), leak("title-b")],
                    main: [leak("a"), leak("b")],
                    lit: leak("lit"),
                    bang: leak("bang"),
                    share: leak("share"),
                    highlight: leak("highlight"),
                    panels: [leak("panel"), leak("bang-panel"), leak("share-panel")],
                }
            })
    }
}

/// A picture with its place, opacity and the rectangle it is cut to.
type Placed = (Picture, [f32; 4], f32, Option<[f32; 4]>);

/// What the island draws on a screen this frame, logical from the screen's corner.
pub struct IslandView {
    /// Pictures front to back, each with its place, opacity and the rectangle it is cut to.
    pub pictures: Vec<Placed>,
    /// The glass under them with its copy slots, when glass is on; else plain panels (front to
    /// back) with places.
    pub glass: Vec<(Lens, usize)>,
    pub plain: Vec<(Picture, [f32; 4])>,
}
/// The copy slot of the glass of the island's body (`None`) or of a side island apart from it,
/// after the switcher's three.
fn slot(part: Option<u32>) -> usize {
    crate::glass::OWN_UI + 3 + part.unwrap_or(0) as usize
}

/// What every step of one frame goes by.
struct Look {
    sheets: Sheets,
    screen_w: f32,
    scale: i32,
    /// How dark the theme is, and the tone things are painted in: 1 is dark.
    dark: f32,
    ink: u8,
    glass: bool,
    /// No motion: every frame is the last one.
    settle: bool,
}

impl Look {
    fn tone(&self) -> f32 {
        f32::from(self.ink)
    }

    /// Where `b` hangs: in the middle of the screen, on whole pixels.
    fn place(&self, b: &Built) -> [f32; 4] {
        let [w, h] = b.size;
        [((self.screen_w - w) / 2.0).round(), TOP, w, h]
    }

    /// The middle of the island's top edge.
    fn middle(&self) -> [f32; 2] {
        [self.screen_w / 2.0, TOP]
    }
}

/// The list as this frame shows it: its highlight, and the row selected with the keyboard.
struct List<'a> {
    /// Whether the content is a list at all.
    shown: bool,
    highlight: &'a mut Highlight,
    keyed: Option<usize>,
}

impl List<'_> {
    /// The row the highlight is on.
    fn row(&self) -> Option<usize> {
        let shown = self.highlight.shown().filter(|_| self.shown);
        shown.map(|(row, _)| row)
    }

    /// Whether a highlight the pointer left still fades out.
    fn fading(&self) -> bool {
        self.shown
            && self.highlight.reached == Reached::Pointer
            && !self.highlight.hovering()
            && self.highlight.shown().is_some()
    }
}

/// The largest rectangle inside the body's rounded outline that keeps its full width and height
/// but for the corners' reach (its corner lies on the corner's arc). Content is cut to it, so
/// that it never shows outside the glass.
fn clip_of(frame: &IslandFrame) -> [f32; 4] {
    let [x, y, w, h] = frame.body;
    let r = frame.radius.min(w / 2.0).min(h / 2.0);
    let inset = r * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
    [x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset]
}

/// `rect` on glass that is pulled goes along with it. It does not swell with it: the pictures
/// keep their own pixels, so words stay sharp.
fn along(motion: &IslandMotion, part: Option<u32>, rect: [f32; 4]) -> [f32; 4] {
    let [dx, dy] = motion
        .button(part)
        .map_or([0.0; 2], |b| b.transform(rect).0);
    let [x, y, w, h] = rect;
    [x + dx, y + dy, w, h]
}

fn islet(frame: &IslandFrame, id: u32) -> Option<&IsletFrame> {
    frame.islets.iter().find(|i| i.id == id)
}

fn islet_wants(bang: bool, share: bool) -> Vec<IsletWant> {
    let bang = bang.then_some(IsletWant {
        id: BANG,
        side: Side::Left,
        tint: Some(RED),
    });
    let share = share.then_some(IsletWant {
        id: SHARE,
        side: Side::Right,
        tint: None,
    });
    bang.into_iter().chain(share).collect()
}

impl State {
    /// The island to draw on `output`, one of the user's screens; `focused` says whether it is
    /// the screen notices show on.
    pub fn island_view(
        &mut self,
        output: &Output,
        scale: i32,
        focused: bool,
    ) -> Option<IslandView> {
        let screen_w = self.space.output_geometry(output)?.size.w as f32;
        let now = self.anim_now();
        let refresh = output
            .current_mode()
            .map_or(1.0 / 60.0, |m| 1000.0 / m.refresh.max(1000) as f32);
        let glass = cfg!(feature = "glass") && self.config.glass.enabled;
        let dark = self.config.theme.appearance.dark();
        let name = output.name();
        let look = Look {
            sheets: Sheets::of(&name),
            screen_w,
            scale,
            dark,
            ink: u8::from(dark > 0.5),
            glass,
            settle: !self.config.animations.enabled || !glass,
        };
        let max_w = (screen_w - 2.0 * (IslandMotion::GAP + SIDE + 16.0)).max(160.0) as u32;
        let title = Content::Rest {
            title: self.island_title(&name),
        };
        let wants = self.island_wants(output, focused);
        let key: Key = (wants.main, look.ink, max_w);

        // The list's row and the close button under the user's own pointer are pressed while
        // its button is held.
        let island = &mut self.island;
        let on_row = matches!(island.pointer, Some(Hit::Row(_)));
        island.highlight.pressed = island.pressed && on_row;
        let over_close =
            island.pointer == Some(Hit::Close) && matches!(key.0, Content::Error { .. });
        let close = (over_close, over_close && island.pressed);
        let felt = island.felt(&name);
        let own = &mut self.own_ui;
        let highlight = &mut island.highlight;
        let shown = key.0.is_list();
        let mut list = List {
            shown,
            keyed: highlight
                .row
                .filter(|_| shown && highlight.reached == Reached::Keyboard),
            highlight,
        };
        let screen = island.screens.entry(name).or_default();

        screen.paint_title(own, &look, (title, look.ink, max_w));
        let content = screen.paint_content(own, &look, key, &list, close);
        screen.paint_marks(own, &look, wants.bang, wants.share);

        // A second picture of the same frame (a screenshot, a screen copy) moves nothing.
        let again = screen.last == Some(now);
        let dt = if again {
            0.0
        } else {
            crate::switcher::refresh_step(&mut screen.last, screen.moving, now, refresh)
        };
        let islets = islet_wants(wants.bang, wants.share);
        let frame = screen.advance(&look, content, &islets, &mut list, felt, dt)?;
        let view = screen.view(own, &look, &frame, &list, (!again).then_some(dt));
        screen.frame = Some(frame);
        view
    }
}

impl Screen {
    /// Paints the title if it is another one; the old one stays while it fades out.
    fn paint_title(&mut self, own: &mut OwnUi, look: &Look, key: Key) {
        if self.title.as_ref().is_some_and(|b| b.key == key) {
            return;
        }
        let fades = self.motion.as_mut().is_some_and(|m| m.relabel());
        if fades {
            self.title_sheet = 1 - self.title_sheet;
        }
        let sheet = look.sheets.title[self.title_sheet];
        let close = (false, false);
        let new = build(own, sheet, key, look.screen_w, look.scale, None, close);
        let old = self.title.replace(new);
        if fades {
            self.old_title = old;
        }
    }

    /// Paints the content `key` as far as it changed: its key in the motion and its size, or
    /// none at rest.
    fn paint_content(
        &mut self,
        own: &mut OwnUi,
        look: &Look,
        key: Key,
        list: &List,
        close: (bool, bool),
    ) -> Option<(u64, [f32; 2])> {
        let (screen_w, scale) = (look.screen_w, look.scale);
        let shown = self.motion.as_ref().and_then(|m| m.fades().content);
        let shown = shown.map(|(k, _)| k);
        // Content that goes now loses its selection, and with it the colour of that row's words:
        // painted once more, on this frame only, before it fades.
        if let Some(b) = shown.and_then(|k| self.contents.get_mut(k))
            && b.key != key
            && b.keyed.is_some()
            && !look.settle
        {
            *b = build(own, b.sheet, b.key.clone(), screen_w, scale, None, b.close);
        }
        if matches!(key.0, Content::Rest { .. }) {
            return None;
        }
        let same = shown.filter(|&k| self.contents.get(k).is_some_and(|b| b.key == key));
        let had = same.and_then(|k| self.contents.get(k));
        // The keys moving the selection, or the pointer coming onto or off the close button,
        // repaint the words in place, without the fade of a new content.
        let id = if had.is_none_or(|b| b.keyed != list.keyed || b.close != close) {
            let sheet = had.map_or_else(|| self.free_sheet(look), |b| b.sheet);
            own.set_icon_button(CLOSE_ID, close.0, close.1);
            let built = build(own, sheet, key, screen_w, scale, list.keyed, close);
            match same {
                Some(k) => {
                    *self.contents.get_mut(k)? = built;
                    k
                }
                None => self.contents.add(built),
            }
        } else {
            same?
        };
        let built = self.contents.get_mut(id)?;
        if list.row().is_some() && list.keyed.is_none() && built.lit.is_none() {
            built.lit = build_lit(own, look.sheets.lit, built, screen_w, scale);
        }
        Some((id, built.size))
    }

    /// The sheet for a new content: not the one of the picture that still fades out.
    fn free_sheet(&self, look: &Look) -> &'static str {
        let stays = self.motion.as_ref().and_then(|m| m.staying());
        let taken = stays.and_then(|k| self.contents.get(k)).map(|b| b.sheet);
        look.sheets.main[usize::from(taken == Some(look.sheets.main[0]))]
    }

    /// Paints the marks of the side islands that are wanted, once per look.
    fn paint_marks(&mut self, own: &mut OwnUi, look: &Look, bang: bool, share: bool) {
        let had = |b: &(u8, bool, Picture)| (b.0, b.1) == (look.ink, look.glass);
        if bang && !self.bang.as_ref().is_some_and(had) {
            // On red glass the "!" alone; without glass a red disc.
            let mark = if look.glass {
                text("!", text_style(ts::TITLE2, 800), Colour::TEXT)
            } else {
                disc("!", RED, 24.0)
            };
            let node = centred(mark, [SIDE, SIDE], own);
            let painted = own.paint(look.sheets.bang, &node, look.scale, 1.0);
            self.bang = Some((look.ink, look.glass, painted.buffer));
        }
        if share && self.share.as_ref().is_none_or(|s| s.0 != look.ink) {
            let node = centred(dot(), [SIDE, SIDE], own);
            let painted = own.paint(look.sheets.share, &node, look.scale, look.tone());
            self.share = Some((look.ink, painted.buffer));
        }
    }

    /// Tells the motion what is wanted, moves it `dt` on (0 moves nothing) and lets go of what
    /// it no longer shows; its shapes now.
    fn advance(
        &mut self,
        look: &Look,
        content: Option<(u64, [f32; 2])>,
        islets: &[IsletWant],
        list: &mut List,
        felt: impl Fn(Option<u32>) -> Pointer,
        dt: f32,
    ) -> Option<IslandFrame> {
        let rest = self.title.as_ref()?.size;
        let motion = self
            .motion
            .get_or_insert_with(|| IslandMotion::new(rest, content, islets));
        motion.want(rest, content, islets);
        if look.settle {
            motion.jump();
            list.highlight.step(f32::INFINITY);
        } else if dt > 0.0 {
            let shown = motion.frame(look.middle());
            motion.step(&shown, felt, dt);
            if list.shown {
                list.highlight.step(dt);
            }
        }
        self.live = !look.settle;
        self.moving = motion.moving() || list.fading();
        let fades = motion.fades();
        if fades.old_label <= 0.0 {
            self.old_title = None;
        }
        self.contents.keep(fades);
        Some(motion.frame(look.middle()))
    }

    /// Everything to draw for `frame`, front to back, and where its controls are now. `moved` is
    /// the time it moved by, none for a second picture of the same frame.
    fn view(
        &mut self,
        own: &mut OwnUi,
        look: &Look,
        frame: &IslandFrame,
        list: &List,
        moved: Option<f32>,
    ) -> Option<IslandView> {
        let motion = self.motion.as_ref()?;
        let (fades, arrived) = (motion.fades(), motion.arrived());
        let alpha = fades.content.map_or(fades.label, |c| c.1);
        let (mut pictures, mut hits) = self.marks_drawn(motion, frame);
        let body = self.body_drawn(look, motion, frame, fades, list);
        if let Some(dt) = moved {
            let part = |id| islet(frame, id).map_or(0.0, |i| i.part);
            let [_, _, w, h] = frame.body;
            let shown = body.iter().map(|p| p.2).fold(0.0, f32::max);
            let dot = self.share.as_ref().and_then(|_| islet(frame, SHARE));
            let dot = dot.map_or(0.0, |i| i.mark_alpha());
            self.drawn = [dt, w, h, alpha, part(BANG), part(SHARE), shown, dot];
        }
        pictures.extend(body);
        // The controls of the content shown, from the screen's corner.
        let built = fades.content.and_then(|(k, _)| self.contents.get(k));
        let controls: Hits = built.map_or_else(Vec::new, |b| {
            let [left, top, ..] = look.place(b);
            let moved = |&(hit, [x, y, w, h]): &(Hit, [f32; 4])| (hit, [left + x, top + y, w, h]);
            b.hits.iter().map(moved).collect()
        });
        let row = list.row().map(Hit::Row);
        if let Some(&(_, place)) = controls.iter().find(|(hit, _)| Some(*hit) == row) {
            let highlight = self.highlight_drawn(own, look, frame, list.highlight, place, alpha);
            pictures.extend(highlight);
        }
        if arrived {
            hits.extend(controls);
        }
        hits.push((Hit::Body, frame.body));
        self.hits = hits;
        let (glass, plain) = if look.glass {
            (self.lenses(look, frame), Vec::new())
        } else {
            (Vec::new(), panels(own, look, frame))
        };
        Some(IslandView {
            pictures,
            glass,
            plain,
        })
    }

    /// The side islands' marks, and where those that are apart can be pressed.
    fn marks_drawn(&self, motion: &IslandMotion, frame: &IslandFrame) -> (Vec<Placed>, Hits) {
        let marks = [
            (BANG, Hit::Bang, self.bang.as_ref().map(|b| &b.2)),
            (SHARE, Hit::Share, self.share.as_ref().map(|s| &s.1)),
        ];
        let (mut pictures, mut hits) = (Vec::new(), Vec::new());
        for (id, hit, picture) in marks {
            if let (Some(i), Some(p)) = (islet(frame, id), picture) {
                let rect = i.rect();
                let at = along(motion, Some(id), rect);
                pictures.push((p.clone(), at, i.mark_alpha(), None));
                if i.apart {
                    hits.push((hit, rect));
                }
            }
        }
        (pictures, hits)
    }

    /// What the body holds: the content, the one on its way out, and the titles.
    fn body_drawn(
        &self,
        look: &Look,
        motion: &IslandMotion,
        frame: &IslandFrame,
        fades: IslandFades,
        list: &List,
    ) -> Vec<Placed> {
        let clip = clip_of(frame);
        let mut pictures = Vec::new();
        let kept = |c: Option<(u64, f32)>| c.and_then(|(k, a)| Some((self.contents.get(k)?, a)));
        if let Some((b, alpha)) = kept(fades.content) {
            let row = list.row().filter(|_| list.keyed.is_none());
            let row = row.and_then(|row| {
                let found = b.hits.iter().find(|(hit, _)| *hit == Hit::Row(row));
                found.map(|(_, [_, y, _, h])| (TOP + y, TOP + y + h))
            });
            let [x, y, w, h] = clip;
            let cut = |from: f32, to: f32| {
                let (from, to) = (from.max(y), to.min(y + h));
                Some([x, from, w, (to - from).max(0.0)])
            };
            let at = look.place(b);
            if let (Some((top, bottom)), Some(lit)) = (row, &b.lit) {
                pictures.push((lit.clone(), at, alpha, cut(top, bottom)));
                pictures.push((b.picture.clone(), at, alpha, cut(y, top)));
                pictures.push((b.picture.clone(), at, alpha, cut(bottom, y + h)));
            } else {
                pictures.push((b.picture.clone(), at, alpha, Some(clip)));
            }
        }
        if let Some((b, a)) = kept(fades.leaving) {
            let at = look.place(b);
            pictures.push((b.picture.clone(), at, a.clamp(0.0, 1.0), Some(clip)));
        }
        let titles = [
            self.title.as_ref().map(|b| (b, fades.label)),
            self.old_title.as_ref().map(|b| (b, fades.old_label)),
        ];
        for (b, a) in titles.into_iter().flatten() {
            let (rect, clip) = if frame.resting {
                let [dx, dy, ..] = along(motion, None, frame.body);
                let (dx, dy) = (dx - frame.body[0], dy - frame.body[1]);
                let moved = |[x, y, w, h]: [f32; 4]| [x + dx, y + dy, w, h];
                (moved(look.place(b)), moved(clip))
            } else {
                (look.place(b), clip)
            };
            pictures.push((b.picture.clone(), rect, a, Some(clip)));
        }
        pictures
    }

    /// The list's one highlight on the row at `place`, as the library's lists fill it: it moves
    /// to its row at once and never leaves the body, LIST_PAD in. It is painted once per colour
    /// and size (with the content, not while it grows) and drawn after the words, so it lies
    /// under them.
    fn highlight_drawn(
        &mut self,
        own: &mut OwnUi,
        look: &Look,
        frame: &IslandFrame,
        highlight: &Highlight,
        place: [f32; 4],
        alpha: f32,
    ) -> Vec<Placed> {
        let tone = look.tone();
        let size = [place[2], place[3]];
        // Its colour does not wait for the place to show, so growing paints nothing.
        let colour = highlight_fill(highlight, place, place, place, tone, 1.0).map(|f| f.1);
        if let Some(colour) = colour {
            let bits = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
            let [r, g, b] = colour.map(bits);
            let key = ((r << 16) | (g << 8) | b, size[0] as u32, size[1] as u32);
            if self.highlight_picture.as_ref().is_none_or(|p| p.0 != key) {
                let fill = Node::Fill {
                    size,
                    radius: design::ROW_RADIUS,
                    colour,
                };
                let sheet = look.sheets.highlight;
                let painted = own.paint(sheet, &fill, look.scale, tone);
                self.highlight_picture = Some((key, painted.buffer));
            }
        }
        let inner = design::inset(frame.body, LIST_PAD);
        let filled = highlight_fill(highlight, place, place, inner, tone, alpha);
        let (Some((shown, _, a, _)), Some((_, p))) = (filled, &self.highlight_picture) else {
            return Vec::new();
        };
        if shown[2] >= place[2] - 0.01 {
            return vec![(p.clone(), place, a, Some(shown))];
        }
        // While the body is narrower than the row, the picture's two ends stand at the ends of
        // what shows, so its corners stay round without painting it again.
        let [x, y, w, h] = shown;
        let half = (x + w / 2.0).round() - x;
        let end = [x + w - place[2], place[1], place[2], place[3]];
        let start = [x, place[1], place[2], place[3]];
        vec![
            (p.clone(), start, a, Some([x, y, half, h])),
            (p.clone(), end, a, Some([x + half, y, w - half, h])),
        ]
    }

    fn lenses(&self, look: &Look, frame: &IslandFrame) -> Vec<(Lens, usize)> {
        let page = Tokens::for_dark(look.dark).page;
        let made = self
            .motion
            .iter()
            .flat_map(|m| m.lenses(frame, Material::CLEAR, look.dark, page));
        made.map(|(part, lens)| (lens, slot(part))).collect()
    }
}

/// The plain panels under the body and the side islands when there is no glass.
fn panels(own: &mut OwnUi, look: &Look, frame: &IslandFrame) -> Vec<(Picture, [f32; 4])> {
    let kind = crate::own_ui::PanelLook::GlassFallback;
    let m = crate::own_ui::PANEL_MARGIN;
    let round = |i: &IsletFrame| (i.rect(), i.r);
    let shapes = [
        Some((frame.body, frame.radius)),
        islet(frame, BANG).map(round),
        islet(frame, SHARE).map(round),
    ];
    let mut plain = Vec::new();
    for (sheet, shape) in look.sheets.panels.into_iter().zip(shapes) {
        if let Some(([x, y, w, h], r)) = shape {
            let p = own.paint_panel(sheet, [w, h], r, look.scale, look.dark, kind);
            plain.push((p.buffer, [x - m, y - m, p.size[0], p.size[1]]));
        }
    }
    plain
}
