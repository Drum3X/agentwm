//! The Island without its painting: its springs, shapes, opacities and glass. [`Node::Island`]
//! is built on it, and a host that paints each content once (the compositor) uses it alone.
//! It never reads input: the host passes the pointer of each part in, and decides whose it is.

use agentwm_gfx::liquid::{
    Blob, BlobMaterial, Button, Lens, Motion, Pointer, Spring, popup::morph, tokens::springs,
};
use agentwm_gfx::theme::Material as Vibrancy;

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

/// Content shows as the island reaches its size: its opacity when the island is `w` by `h` on
/// its way to `target`.
fn content_alpha([w, h]: [f32; 2], [tw, th]: [f32; 2]) -> f32 {
    let off = ((w - tw).abs() / tw.max(1.0)).max((h - th).abs() / th.max(1.0));
    1.0 - smoothstep(0.0, 0.2, off)
}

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
    fades: IslandFades,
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
            fades: IslandFades {
                label: 1.0,
                content: None,
                leaving: None,
            },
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
        let key = content.map(|c| c.0);
        if self.content != key {
            if let Some(old) = self.fades.content.take()
                && old.1 > 0.004
            {
                self.fades.leaving = Some(old);
            }
            self.content = key;
            self.fades.content = key.map(|k| (k, 0.0));
            self.moving = true;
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

    /// Everything at its target at once, the glass at rest (animations off).
    pub fn jump(&mut self) {
        self.w = Spring::at(self.target[0]);
        self.h = Spring::at(self.target[1]);
        self.fades = IslandFades {
            label: if self.content.is_some() { 0.0 } else { 1.0 },
            content: self.content.map(|k| (k, 1.0)),
            leaving: None,
        };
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
        self.fades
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
        let grown = ((h - rest_h) / (self.target[1].max(rest_h + 1.0) - rest_h))
            .clamp(0.0, 1.0)
            .max(((h - rest_h) / 24.0).clamp(0.0, 1.0));
        // Content no higher than the resting pill frosts it too, as it shows.
        let held = [self.fades.content, self.fades.leaving].map(|f| f.map_or(0.0, |f| f.1));
        let grown = grown.max(held[0]).max(held[1]).min(1.0);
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
        let size = self.size();
        let label = if self.content.is_none() {
            content_alpha(size, self.rest)
        } else {
            (self.fades.label - dt / FADE_OUT).max(0.0)
        };
        moving |= label != self.fades.label;
        self.fades.label = label;
        if let Some((_, a)) = &mut self.fades.content {
            let shown = content_alpha(size, self.target);
            moving |= shown != *a;
            *a = shown;
        }
        if let Some((_, a)) = &mut self.fades.leaving {
            *a -= dt / FADE_OUT;
            moving = true;
            if *a <= 0.0 {
                self.fades.leaving = None;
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

    /// The glass of `frame` on a page of colour `surface`, front to back: the body's lens (`None`)
    /// with the islets still melted into it, and one for each islet apart. A tinted islet's own
    /// lens fades in over its droplet, before the body's, as it comes apart, so that the two
    /// looks meet. The glass is `material` at rest and frosts as it grows.
    pub fn lenses(
        &self,
        frame: &IslandFrame,
        material: Material,
        dark: f32,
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
        let mut lens = frosted(apply_material(base, material), grown, dark);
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
                    None => frosted(apply_material(base, material), grown, dark),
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
    }
}

#[cfg(test)]
mod tests;
