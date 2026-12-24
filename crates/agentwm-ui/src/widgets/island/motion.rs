//! The Island without its painting: its springs, shapes, opacities and glass. [`Node::Island`]
//! is built on it, and a host that paints each content once (the compositor) uses it alone.
//! It never reads input: the host passes the pointer of each part in, and decides whose it is.

use agentwm_gfx::liquid::{
    Blob, BlobMaterial, Button, Lens, Motion, Pointer, Spring, popup::morph, tokens::springs,
};
use agentwm_gfx::theme::PANEL_BLUR;

use super::{lerp, smoothstep};
use crate::lenses::{apply_material, resting};
use crate::*;

/// The largest corner once it grows: concentric with list rows LIST_INSET in.
const MAX_RADIUS: f32 = agentwm_gfx::design::LIST_RADIUS;
/// How soft the bridge to an islet is while it is close: it stretches into a neck and snaps.
const MELT: f32 = 16.0;
/// How wide a tinted islet's neck is where it thins.
const NECK: f32 = 10.0;
/// How far a tinted islet has parted when its own glass starts to show over its droplet, and when
/// it covers it. (Its neck is thin by the first.)
const OWN_GLASS: [f32; 2] = [0.8, 0.96];
/// Room kept around an islet on the lens's canvas.
const ISLET_ROOM: f32 = 12.0;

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
const SPLIT: Motion = Motion {
    omega: morph::SWING_SPEED,
    zeta: morph::SWING_DAMPING,
};

/// Parting on the kit's bud spring (the neck stretches before it snaps); melting back on the
/// swing.
fn part(on: bool) -> Motion {
    if on { springs::BUD_OUT } else { SPLIT }
}

/// How long one content takes to give way to the next, seconds.
const CROSSFADE: f32 = morph::CLOSE_FADE;
/// As it closes to its pill the texts follow its size instead: the content fades out and the label
/// in over these parts of the way there (the owner's choice, 2026-12-24).
const CLOSING_CONTENT: [f32; 2] = [0.60, 0.95];
const CLOSING_LABEL: [f32; 2] = [0.80, 0.98];
/// A content this near the pill's size, px, just crossfades: there is no way to follow.
const CLOSING_LEAST: f32 = 8.0;

/// How far `x` is through `part`, 0 to 1.
fn through(part: [f32; 2], x: f32) -> f32 {
    ((x - part[0]) / (part[1] - part[0])).clamp(0.0, 1.0)
}

/// The opacity of a text `share` of the way in. The shares of the two that change add up to 1:
/// where they meet both are at 0.4, and little before and after one clearly leads.
fn opacity(share: f32) -> f32 {
    smoothstep(0.0, 1.0, share).powf(4.0 / 3.0)
}

/// The glass is wholly a panel's once the body is this much higher than its pill, px, and the
/// pill's own once it is within `GLASS_NEAR`: the way up and down alike.
const GLASS_FULL: f32 = 24.0;
const GLASS_NEAR: f32 = 1.0;

/// An islet the host wants beside the island: [`Islet`] without its mark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IsletWant {
    pub id: u32,
    pub side: Side,
    /// Glass tinted wholly in this colour; `None` for the island's own glass.
    pub tint: Option<Rgb>,
}

/// An islet's shape in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IsletFrame {
    pub id: u32,
    pub side: Side,
    pub tint: Option<Rgb>,
    pub centre: [f32; 2],
    pub r: f32,
    /// How soft its bridge to the body is (0 once apart).
    pub soft: f32,
    /// How far it has parted (0 melted in, 1 apart).
    pub part: f32,
    /// Apart and still wanted: a button of its own.
    pub apart: bool,
}

impl IsletFrame {
    pub fn rect(&self) -> [f32; 4] {
        let [cx, cy] = self.centre;
        [cx - self.r, cy - self.r, 2.0 * self.r, 2.0 * self.r]
    }

    /// The opacity of its mark.
    pub fn mark_alpha(&self) -> f32 {
        smoothstep(0.35, 1.0, self.part)
    }
}

/// The island's shapes in one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct IslandFrame {
    pub body: [f32; 4],
    pub radius: f32,
    /// How far it has grown out of its resting pill (0 to 1), or shows content.
    pub grown: f32,
    /// Without content: a button.
    pub resting: bool,
    pub islets: Vec<IsletFrame>,
}

/// The opacities of what the island holds, now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IslandFades {
    pub label: f32,
    /// The replaced label's ([`IslandMotion::relabel`]), while it fades out.
    pub old_label: f32,
    /// The content's key and opacity.
    pub content: Option<(u64, f32)>,
    /// The replaced content's, while it fades out.
    pub leaving: Option<(u64, f32)>,
}

struct IsletAnim {
    want: IsletWant,
    part: Spring,
    present: bool,
    button: Button,
}

/// One island's motion across frames. The host says what it wants ([`IslandMotion::want`]),
/// moves it once a frame ([`IslandMotion::step`]) and reads it as often as it likes.
pub struct IslandMotion {
    w: Spring,
    h: Spring,
    rest: [f32; 2],
    target: [f32; 2],
    content: Option<u64>,
    /// How far in each text is, 0 to 1 (see [`opacity`]).
    shares: IslandFades,
    /// How much higher than its pill the body is a panel: `GLASS_FULL`, or all of a lower
    /// content's height. It stays as it is until the body is its pill again, so that turning round
    /// or back changes no glass.
    span: f32,
    /// The size it closes from, until the label is in.
    closing: Option<[f32; 2]>,
    islets: Vec<IsletAnim>,
    button: Button,
    /// The pointers of the last step, by part.
    pointers: Vec<(Option<u32>, Pointer)>,
    moving: bool,
}

impl IslandMotion {
    /// The gap an islet parts to.
    pub const GAP: f32 = 10.0;

    /// An island already as wanted (see [`IslandMotion::want`]), its islets apart.
    pub fn new(rest: [f32; 2], content: Option<(u64, [f32; 2])>, islets: &[IsletWant]) -> Self {
        let mut motion = IslandMotion {
            w: Spring::default(),
            h: Spring::default(),
            rest,
            target: rest,
            content: None,
            shares: IslandFades {
                label: 1.0,
                old_label: 0.0,
                content: None,
                leaving: None,
            },
            span: GLASS_FULL,
            closing: None,
            islets: Vec::new(),
            button: resting(),
            pointers: Vec::new(),
            moving: false,
        };
        motion.want(rest, content, islets);
        motion.jump();
        motion
    }

    /// What it should be: its size at rest, the content it holds (a key that tells contents
    /// apart, and its size) and its islets. An islet is as wide as the island is high at rest.
    pub fn want(&mut self, rest: [f32; 2], content: Option<(u64, [f32; 2])>, islets: &[IsletWant]) {
        let target = content.map_or(rest, |c| c.1);
        self.moving |= (self.rest, self.target) != (rest, target);
        self.rest = rest;
        self.target = target;
        if self.h.x - rest[1] <= GLASS_NEAR && target[1] - rest[1] > GLASS_NEAR {
            self.span = (target[1] - rest[1]).min(GLASS_FULL);
        }
        let key = content.map(|c| c.0);
        if self.content != key {
            let shares = &mut self.shares;
            let old = shares.content.take();
            let stays = staying(old, shares.leaving);
            if let Some(key) = key {
                // One that had barely come in hands its place to the next.
                let from = old.filter(|_| stays != old).map_or(0.0, |o| o.1);
                shares.content = Some((key, from));
                shares.leaving = stays;
            } else {
                shares.leaving = stays.or(old);
            }
            self.content = key;
            self.moving = true;
            // One that was hardly in just gives way again.
            let most = shares.leaving.is_some_and(|l| l.1 >= 0.5);
            let far = (self.w.x - rest[0]).abs().max((self.h.x - rest[1]).abs());
            let closes = key.is_none() && most && far >= CLOSING_LEAST;
            self.closing = closes.then_some([self.w.x, self.h.x]);
        }
        for a in &mut self.islets {
            let present = islets.iter().any(|i| i.id == a.want.id);
            self.moving |= a.present != present;
            a.present = present;
        }
        for i in islets {
            match self.islets.iter_mut().find(|a| a.want.id == i.id) {
                Some(a) => a.want = *i,
                None => {
                    self.islets.push(IsletAnim {
                        want: *i,
                        part: Spring::default(),
                        present: true,
                        button: resting(),
                    });
                    self.moving = true;
                }
            }
        }
    }

    /// The key of the content that stays, fading out, if another one comes now: the host must not
    /// paint over its picture.
    pub fn staying(&self) -> Option<u64> {
        staying(self.shares.content, self.shares.leaving).map(|c| c.0)
    }

    /// The label is another text from now on: the old one gives way to it. False if the old one
    /// was hardly in, and the new one just takes its place.
    pub fn relabel(&mut self) -> bool {
        let old = self.shares.label;
        if old < 0.5 {
            return false;
        }
        self.shares.old_label = old;
        self.shares.label = 0.0;
        self.closing = None;
        self.moving = true;
        true
    }

    /// Whether the body is so near its size that what it holds is where it is seen, and can be
    /// pressed.
    pub fn arrived(&self) -> bool {
        let far = |x: f32, t: f32| (x - t).abs() / t.max(1.0);
        far(self.w.x, self.target[0]).max(far(self.h.x, self.target[1])) < 0.1
    }

    /// Everything at its target at once, the glass at rest (animations off).
    pub fn jump(&mut self) {
        self.w = Spring::at(self.target[0]);
        self.h = Spring::at(self.target[1]);
        self.shares = IslandFades {
            label: if self.content.is_some() { 0.0 } else { 1.0 },
            old_label: 0.0,
            content: self.content.map(|k| (k, 1.0)),
            leaving: None,
        };
        self.closing = None;
        self.islets.retain(|a| a.present);
        for a in &mut self.islets {
            a.part = Spring::at(1.0);
            a.button = resting();
        }
        self.button = resting();
        self.pointers.clear();
        self.moving = false;
    }

    /// Whether anything still moves, as of the last step and wants.
    pub fn moving(&self) -> bool {
        self.moving
    }

    pub fn size(&self) -> [f32; 2] {
        [self.w.x, self.h.x]
    }

    pub fn fades(&self) -> IslandFades {
        let shares = self.shares;
        let seen = |c: Option<(u64, f32)>| c.map(|(key, share)| (key, opacity(share)));
        IslandFades {
            label: opacity(shares.label),
            old_label: opacity(shares.old_label),
            content: seen(shares.content),
            leaving: seen(shares.leaving),
        }
    }

    /// The button of the body (`None`) or of an islet: how its glass feels, and how what is
    /// painted on it moves along.
    pub fn button(&self, part: Option<u32>) -> Option<&Button> {
        match part {
            None => Some(&self.button),
            Some(id) => self
                .islets
                .iter()
                .find(|a| a.want.id == id)
                .map(|a| &a.button),
        }
    }

    /// Its shapes now, hanging from `at`: the middle of its top edge.
    pub fn frame(&self, at: [f32; 2]) -> IslandFrame {
        let [w, h] = self.size();
        let rest_h = self.rest[1];
        let body = [at[0] - w / 2.0, at[1], w, h];
        let grown = through([GLASS_NEAR, self.span.max(2.0 * GLASS_NEAR)], h - rest_h);
        // Content no higher than the resting pill frosts it too, as it takes over from the label;
        // one content giving way to another leaves the frost alone.
        let share = |c: Option<(u64, f32)>| c.map_or(0.0, |c| c.1);
        let held = share(self.shares.content) + share(self.shares.leaving);
        let labels = self.shares.label + self.shares.old_label;
        let grown = grown.max(smoothstep(0.0, 1.0, held / (held + labels).max(1e-6)));
        IslandFrame {
            body,
            radius: (h / 2.0).min(MAX_RADIUS),
            grown,
            resting: self.content.is_none(),
            islets: self
                .islets
                .iter()
                .map(|a| islet_frame(body, rest_h, a))
                .collect(),
        }
    }

    /// Moves it `dt` seconds on from `frame`, the shapes last shown; false once nothing moves.
    /// `pointer` gives the pointer of the body (`None`) and of each islet; it is asked only for
    /// parts that are buttons now. With `dt` 0 only a changed pointer is taken in.
    pub fn step(
        &mut self,
        frame: &IslandFrame,
        mut pointer: impl FnMut(Option<u32>) -> Pointer,
        dt: f32,
    ) -> bool {
        let still = dt <= 0.0;
        let mut pointers = Vec::with_capacity(1 + frame.islets.len());
        let mut moving = false;
        let parts = std::iter::once((None, frame.body, frame.radius, frame.resting)).chain(
            frame
                .islets
                .iter()
                .map(|i| (Some(i.id), i.rect(), i.r, i.apart)),
        );
        for (part, rect, r, live) in parts {
            let at = if live {
                pointer(part)
            } else {
                Pointer::default()
            };
            pointers.push((part, at));
            let last = self.pointers.iter().find(|p| p.0 == part);
            if still && last.map_or(Pointer::default(), |p| p.1) == at {
                continue;
            }
            let button = match part {
                None => Some(&mut self.button),
                Some(id) => self
                    .islets
                    .iter_mut()
                    .find(|a| a.want.id == id)
                    .map(|a| &mut a.button),
            };
            if let Some(button) = button {
                moving |= button.step(rect, r, at, dt);
            }
        }
        self.pointers = pointers;
        if still {
            self.moving |= moving;
            return self.moving;
        }
        moving |= self.step_shapes(dt);
        self.moving = moving;
        moving
    }

    fn step_shapes(&mut self, dt: f32) -> bool {
        let grow = |x: f32, t: f32, m: Motion| if t > x { m } else { SHRINK };
        let mw = grow(self.w.x, self.target[0], GROW_W);
        let mh = grow(self.h.x, self.target[1], GROW_H);
        let mut moving = self.w.step(self.target[0], mw, dt);
        moving |= self.h.step(self.target[1], mh, dt);
        moving |= self.step_shares(dt);
        for a in &mut self.islets {
            let on = a.present;
            moving |= a.part.step(if on { 1.0 } else { 0.0 }, part(on), dt);
        }
        self.islets
            .retain(|a| a.present || a.part.x > 0.0 || a.part.v.abs() > 0.0);
        moving
    }

    /// What is wanted comes in at its own pace, and the strongest of the rest gives way by just
    /// as much, so the body is never empty, whenever the change came. Any other fades by itself.
    /// While it closes they follow its size (see [`IslandMotion::step_closing`]).
    fn step_shares(&mut self, dt: f32) -> bool {
        let step = dt / CROSSFADE;
        if let Some(from) = self.closing {
            self.step_closing(from, step);
            return true;
        }
        let before = self.shares;
        let s = &mut self.shares;
        let resting = self.content.is_none();
        let wanted = match &mut s.content {
            Some((_, share)) => share,
            None => &mut s.label,
        };
        *wanted = (*wanted + step).min(1.0);
        let room = 1.0 - *wanted;
        let mut none = 0.0;
        let mut rest = [
            &mut s.old_label,
            s.leaving.as_mut().map_or(&mut none, |l| &mut l.1),
        ]
        .into_iter()
        .chain((!resting).then_some(&mut s.label))
        .collect::<Vec<_>>();
        rest.sort_by(|a, b| b.total_cmp(a));
        for (i, share) in rest.into_iter().enumerate() {
            let own = if i == 0 { *share } else { *share - step };
            *share = own.min(room).max(0.0);
        }
        s.leaving = s.leaving.filter(|l| l.1 > 0.0);
        self.shares != before
    }

    /// The old content goes and the label comes as the body shrinks from size `from` to its pill;
    /// neither ever turns back.
    fn step_closing(&mut self, from: [f32; 2], step: f32) {
        let left = |x: f32, from: f32, rest: f32| {
            let way = (from - rest).abs();
            if way < 1.0 {
                0.0
            } else {
                (x - rest).abs() / way
            }
        };
        let left_w = left(self.w.x, from[0], self.rest[0]);
        let way = 1.0 - left_w.max(left(self.h.x, from[1], self.rest[1]));
        let s = &mut self.shares;
        s.label = s.label.max(through(CLOSING_LABEL, way));
        s.old_label = (s.old_label - step).max(0.0);
        let most = 1.0 - through(CLOSING_CONTENT, way);
        s.leaving = s.leaving.map(|l| (l.0, l.1.min(most)));
        s.leaving = s.leaving.filter(|l| l.1 > 0.0);
        if s.label >= 1.0 {
            self.closing = None;
        }
    }

    /// The glass of `frame` on a page of colour `surface`, front to back: the body's lens (`None`)
    /// with the islets still melted into it, and one for each islet apart. A tinted islet's own
    /// lens fades in over its droplet, before the body's, as it comes apart, so that the two
    /// looks meet. The glass is `material` at rest and frosts as it grows.
    pub fn lenses(
        &self,
        frame: &IslandFrame,
        material: Material,
        surface: Rgb,
    ) -> Vec<(Option<u32>, Lens)> {
        let IslandFrame {
            body,
            radius,
            grown,
            ..
        } = *frame;
        let corner = (radius < body[3] / 2.0 - 0.01).then_some(radius);
        let base = self.button.lens(body, corner, surface);
        let mut lens = apply_material(base, material)
            .as_panel(grown)
            .with_panel_shadow(grown);
        let centre = [lens.left + lens.cx, lens.top + lens.cy];
        let (l0, t0) = (lens.left, lens.top);
        let (mut x0, mut y0, mut x1, mut y1) = (l0, t0, l0 + lens.width, t0 + lens.height);
        let (mut front, mut out) = (Vec::new(), Vec::new());
        let mut blob_used = false;
        for i in &frame.islets {
            let own = || {
                let base = match self.button(Some(i.id)) {
                    Some(b) => b.lens(i.rect(), None, surface),
                    None => resting().lens(i.rect(), None, surface),
                };
                match i.tint {
                    Some(fill) => apply_material(base, Material::Tinted { fill, border: None }),
                    None => apply_material(base, material)
                        .as_panel(grown)
                        .keeping_its_light(),
                }
            };
            if i.apart {
                out.push((Some(i.id), own()));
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
                    let fade = smoothstep(OWN_GLASS[0], OWN_GLASS[1], i.part);
                    if fade > 0.0 {
                        let mut lens = own();
                        lens.fade = fade;
                        front.push((Some(i.id), lens));
                    }
                    // Under its own glass the droplet goes, and its shadow with it.
                    let r = r * (1.0 - smoothstep(OWN_GLASS[1], 0.999, i.part));
                    if r < 0.5 {
                        continue;
                    }
                    let (edge, towards) = match i.side {
                        Side::Left => (body[0], cx + r),
                        Side::Right => (body[0] + body[2], cx - r),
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
                        material: Some(tinted_glass(colour, i.part)),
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
        front.push((None, lens));
        front.extend(out);
        front
    }
}

/// Which of the content and the one already leaving stays to fade out when another comes: the
/// one that shows more.
fn staying(content: Option<(u64, f32)>, leaving: Option<(u64, f32)>) -> Option<(u64, f32)> {
    content.filter(|c| c.1 >= 0.5).or(leaving)
}

/// Where an islet of diameter `side` is beside `body`, as far as it has parted.
fn islet_frame(body: [f32; 4], side: f32, a: &IsletAnim) -> IsletFrame {
    let [x, y, w, _] = body;
    let s = a.part.x;
    let gap = IslandMotion::GAP;
    let cx = match a.want.side {
        Side::Left => lerp(x + side / 2.0, x - gap - side / 2.0, s),
        Side::Right => lerp(x + w - side / 2.0, x + w + gap + side / 2.0, s),
    };
    IsletFrame {
        id: a.want.id,
        side: a.want.side,
        tint: a.want.tint,
        centre: [cx, y + side / 2.0],
        r: side / 2.0 * lerp(0.5, 1.0, s.clamp(0.0, 1.0)),
        soft: MELT * (1.0 - smoothstep(0.55, 1.0, s)),
        part: s,
        apart: a.present && s >= 0.999,
    }
}

/// A tinted islet's glass while it is melted into the body: frosted glass wholly in `colour`
/// (the L6c island's `red_glass`), covering more as it parts, up to its own glass's plain colour.
fn tinted_glass(colour: Rgb, part: f32) -> BlobMaterial {
    BlobMaterial {
        frost: lerp(0.85, 1.0, smoothstep(0.2, OWN_GLASS[1], part)),
        blur: PANEL_BLUR,
        bend_curve: 4.0,
        bend_depth: 1.0,
        border_alpha: 0.3,
        border_width: 0.5,
        color: Some(colour),
        fixed_color: true,
        saturation: Some(1.4),
        border_shade: 1.0,
        panel: 0.0,
    }
}

#[cfg(test)]
mod tests;
