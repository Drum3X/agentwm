//! Glass islands: rounded shapes that bend what is drawn under them like thick glass, move like
//! soft jelly and melt into one another when they come close. The shapes, the glass and the
//! motion come from `agentwm-gfx`, shared with the shell. To see what is under it, an island
//! copies that part of the screen at the moment it is drawn, when everything below it is
//! already there.
//!
//! Until the shell protocol exists, islands are set with `agentwm msg debug-glass`.

use std::{cell::RefCell, collections::HashMap, time::Duration};

use agentwm_gfx::{
    Glass, Group, MAX_SHAPES, Shape,
    jelly::{self, Body, Feel, Presence},
};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Frame, Offscreen,
            element::{Element, Id, Kind, RenderElement, UnderlyingStorage},
            gles::{
                GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName, UniformType, ffi,
            },
            utils::{CommitCounter, OpaqueRegions},
        },
    },
    utils::{Buffer, Logical, Physical, Point, Rectangle, Scale, Size, Transform},
};

use agentwm_ipc::GlassSpec as Spec;

use crate::{effects::AsGles, state::State};

mod controls;
mod liquid;
pub mod surface;
pub use controls::{ControlElement, View as ControlView};
pub use liquid::warm as warm_liquid;
mod probe;
mod sweep;

static TINT: std::sync::Mutex<agentwm_gfx::tint::Tint> = std::sync::Mutex::new(Tint {
    color: [0.5; 3],
    amount: 0.0,
    background: 0.0,
});
use agentwm_gfx::tint::Tint;

/// The theme's glass tint, for every glass drawn from now on.
pub fn set_tint(t: &agentwm_config::GlassTint) {
    *TINT.lock().unwrap_or_else(|e| e.into_inner()) = Tint {
        color: [t.color.r, t.color.g, t.color.b],
        amount: t.amount,
        background: t.background,
    };
}

pub(crate) fn tint() -> Tint {
    *TINT.lock().unwrap_or_else(|e| e.into_inner())
}

static LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The theme's appearance, for every glass drawn from now on: it picks light or dark glass.
pub fn set_appearance(a: agentwm_config::Appearance) {
    LIGHT.store(
        a == agentwm_config::Appearance::Light,
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub(crate) fn appearance() -> agentwm_gfx::theme::Appearance {
    if LIGHT.load(std::sync::atomic::Ordering::Relaxed) {
        agentwm_gfx::theme::Appearance::Light
    } else {
        agentwm_gfx::theme::Appearance::Dark
    }
}
pub use sweep::SweepElement;

pub use liquid::LiquidElement;
#[cfg(test)]
pub(crate) use liquid::tint_shift;

/// The liquid glass of a screen, one lens for each shape.
pub type Lenses = Vec<(agentwm_gfx::liquid::Lens, [f32; 2])>;

/// The liquid glass of `lenses` on a screen of `screen` physical size (as drawn) at `scale`.
pub fn liquid_elements<R: AsGles>(
    renderer: &mut R,
    lenses: &Lenses,
    scale: f64,
    screen: Size<i32, Physical>,
    turned: bool,
) -> Vec<LiquidElement> {
    let logical = screen.to_f64().to_logical(scale);
    let frames: Vec<_> = lenses
        .iter()
        .take(MAX_ISLANDS)
        .map(|(lens, [aim, mix])| {
            let mut frame =
                agentwm_gfx::liquid::Frame::new(scale as f32, [logical.w as f32, logical.h as f32]);
            frame.aim = *aim;
            frame.aim_mix = *mix;
            (lens.clone(), frame)
        })
        .collect();
    LiquidElement::of(renderer, &frames, scale, screen, 0, turned)
}

/// Glass of the compositor's own interface (`own_ui`) copies into slots from here, apart from
/// the islands', its panels' and programs'.
pub const OWN_UI: usize = 1 << 12;

/// Makes the glass copying into `slot` forget the page it read, for glass of the compositor's
/// own interface that shows again over what may be another page.
pub fn forget_reads<R: AsGles>(renderer: &mut R, slot: usize) {
    probe_for(renderer.gles(), slot).borrow_mut().forget();
}

/// One lens of the compositor's own interface, logical from the screen's corner, copying into
/// `slot` and faded in by `alpha` as a whole, and how light the page under it came out once
/// read. Each goes alone, so nearby pieces do not melt together.
pub fn own_elements<R: AsGles>(
    renderer: &mut R,
    lens: &agentwm_gfx::liquid::Lens,
    alpha: f32,
    slot: usize,
    scale: f64,
    screen: Size<i32, Physical>,
    turned: bool,
) -> (Vec<LiquidElement>, Option<f32>) {
    let logical = screen.to_f64().to_logical(scale);
    let frame = agentwm_gfx::liquid::Frame::new(scale as f32, [logical.w as f32, logical.h as f32]);
    let out: Vec<LiquidElement> = LiquidElement::of(
        renderer,
        &[(lens.clone(), frame)],
        scale,
        screen,
        slot,
        turned,
    )
    .into_iter()
    .map(|e| e.faded(alpha))
    .collect();
    let light = out.iter().find_map(LiquidElement::light).map(|(_, l)| l);
    (out, light)
}

fn glass_of(spec: &Spec) -> Glass {
    if spec.identity {
        return Glass::IDENTITY;
    }
    let mut glass = if spec.lens {
        Glass::lens()
    } else if spec.clear {
        Glass::clear()
    } else {
        Glass::default()
    };
    if let Some(t) = spec.thickness {
        glass.thickness = t as f32;
    }
    if let Some(b) = spec.bezel {
        glass.bezel = b as f32;
    }
    if let Some(f) = spec.frost {
        glass.frost = f as f32;
    }
    if let Some(t) = spec.tint {
        let t = t.clamp(0.0, 1.0) as f32;
        glass.tint = [t; 4];
    }
    if spec.dark {
        let t = spec.tint.unwrap_or(0.62).clamp(0.0, 1.0) as f32;
        glass.tint = [0.03 * t, 0.03 * t, 0.04 * t, t];
        glass.fixed_tint = true;
        glass.frost = spec.frost.unwrap_or(0.0) as f32;
    }
    if let Some(h) = spec.highlight {
        glass.highlight = h as f32;
        if h == 0.0 {
            glass.shadow = 0.0;
            glass.sheen = 0.0;
            glass.saturation = 1.0;
            glass.dispersion = 0.0;
        }
    }
    glass
}

/// One shape of an island: its soft body, its corner radius, and whether it is on its way
/// back into the island's first shape, to go once there.
struct Part {
    body: Body,
    radius: f32,
    leaving: bool,
    /// How it swells, presses, lights up and is pulled under the pointer.
    button: agentwm_gfx::liquid::Button,
    moving: bool,
}

/// A body of glass: its shapes as soft bodies on their way, appearing or going.
struct Island {
    parts: Vec<Part>,
    blend: f32,
    glass: Glass,
    presence: Presence,
    /// How much the shapes reach for each other now: up while they move, then slowly down so
    /// the necks between them thin and part.
    merge: Presence,
    /// Light from within after a touch or a change, fading.
    glow: Presence,
    /// Seconds since it was last lit up; its shapes start moving a moment after the light.
    lit: f32,
    /// Where its shapes go once they start.
    pending: Option<Vec<[f32; 4]>>,
    /// How far its shapes had to go when they last set off; once most of the way is done they
    /// let go of each other for good, bounce as they may.
    span: f32,
    joined: bool,
    /// Its time runs this many times slower, for watching it.
    slow: f32,
    /// How its shapes travel.
    travel: jelly::Spring,
    /// The screen edge it hangs from, if any.
    edge: Option<Edge>,
    /// Whether its thickness and rim follow its size; not when they were given.
    sized: bool,
    /// How much its tint covers what is behind, when it was given.
    tint: Option<f32>,
    /// Liquid Glass UI's card rather than its button.
    card: bool,
    /// Which way its bright lower edge faces now, eased toward `glint_to` as the pointer
    /// moves near.
    glint: Option<[f32; 2]>,
    glint_to: [f32; 2],
}

/// The islands of every screen, by screen name, and when they last moved on.
#[derive(Default)]
pub struct Islands {
    screens: HashMap<String, Vec<Island>>,
    last: Option<Duration>,
    /// The pointer buttons held down now.
    held: std::collections::HashSet<u32>,
    /// Liquid Glass UI's controls, while `debug-controls` shows them.
    controls: Option<controls::Shown>,
    /// The glass objects programs made for their surfaces (agentwm-glass-v1).
    objects: Vec<
        smithay::reexports::wayland_server::Weak<
            agentwm_protocols::server::agentwm_glass_v1::AgentwmGlassV1,
        >,
    >,
}

/// A body of glass as it is drawn now: logical, from the screen's corner.
#[derive(Debug, Clone)]
pub struct View {
    pub group: Group,
    pub glass: Glass,
    /// Light from within, 0 to 1.
    pub glow: f32,
    /// Which way its bright lower edge faces; straight down when None.
    pub glint: Option<[f32; 2]>,
    /// How many times what is behind is halved in size before the glass shows it, for a wide
    /// blur: 0 for glass, more for a frosted backdrop (Apple's standard materials).
    pub blur: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    fn parse(name: &str) -> Option<Edge> {
        Some(match name {
            "top" => Edge::Top,
            "bottom" => Edge::Bottom,
            "left" => Edge::Left,
            "right" => Edge::Right,
            _ => return None,
        })
    }

    /// `rect` just beyond this edge of a screen of `size`, smaller, about to come out.
    fn hidden(self, [x, y, w, h]: [f32; 4], size: (f32, f32)) -> [f32; 4] {
        let (sw, sh) = (w * 0.55, h * 0.55);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        match self {
            Edge::Top => [cx - sw / 2.0, -sh * 0.9, sw, sh],
            Edge::Bottom => [cx - sw / 2.0, size.1 - sh * 0.1, sw, sh],
            Edge::Left => [-sw * 0.9, cy - sh / 2.0, sw, sh],
            Edge::Right => [size.0 - sw * 0.1, cy - sh / 2.0, sw, sh],
        }
    }
}

/// Shapes closer than this to their places count as arrived.
const ARRIVED: f32 = 1.5;
/// How long glass stays lit after a touch, and how long after it its shapes start to move.
const LIT_FOR: f32 = 0.42;
const MOVE_AFTER: f32 = 0.16;
/// Shapes let go of each other once this much of their way is left.
const LET_GO: f32 = 0.2;

impl State {
    /// Puts `specs` on `output`. Shapes that were there move to their new places; new shapes
    /// come out of the island's first shape, and shapes no longer asked for go back into it.
    /// Islands no longer asked for go by their glass thinning away.
    pub fn set_glass(&mut self, output: String, specs: Vec<Spec>, slow: f64) {
        // After a quiet while, time starts from now rather than jumping ahead.
        if !self.glass_animating(Duration::ZERO) {
            self.glass.last = None;
        }
        let animate = self.config.animations.enabled;
        let size = screen_size(self, &output);
        let islands = self.glass.screens.entry(output).or_default();
        for (i, spec) in specs.iter().enumerate() {
            let edge = spec.edge.as_deref().and_then(Edge::parse);
            // The edge's liquid takes one of the shapes.
            let room = MAX_SHAPES - usize::from(edge.is_some());
            let wanted: Vec<([f32; 4], f32)> = spec
                .shapes
                .iter()
                .take(room)
                .map(|s| {
                    (
                        [s[0] as f32, s[1] as f32, s[2] as f32, s[3] as f32],
                        s[4] as f32,
                    )
                })
                .collect();
            if i == islands.len() {
                islands.push(Island {
                    parts: wanted
                        .iter()
                        .map(|(r, radius)| Part {
                            body: match (edge, animate) {
                                (Some(e), true) => {
                                    let mut b = Body::new(e.hidden(*r, size));
                                    b.target = *r;
                                    b
                                }
                                _ => Body::new(*r),
                            },
                            radius: *radius,
                            leaving: false,
                            button: agentwm_gfx::liquid::Button::new(),
                            moving: false,
                        })
                        .collect(),
                    blend: 0.0,
                    glass: Glass::default(),
                    presence: Presence::new(if animate { 0.0 } else { 1.0 }),
                    merge: Presence::new(0.0),
                    glow: Presence::new(0.0),
                    lit: f32::INFINITY,
                    pending: None,
                    span: 0.0,
                    joined: false,
                    slow: 1.0,
                    travel: Feel::default().travel,
                    edge: None,
                    sized: true,
                    glint: None,
                    glint_to: [0.0, 1.0],
                    tint: None,
                    card: false,
                });
            }
            let island = &mut islands[i];
            island.blend = spec.blend as f32;
            island.edge = edge;
            island.glass = glass_of(spec);
            island.tint = spec.tint.map(|t| t.clamp(0.0, 1.0) as f32);
            island.card = spec.card;
            island.slow = slow.clamp(0.1, 100.0) as f32;
            let default = Feel::default().travel;
            island.travel = jelly::Spring {
                response: spec
                    .response
                    .map_or(default.response, |r| r.clamp(0.05, 5.0) as f32),
                damping: spec
                    .damping
                    .map_or(default.damping, |d| d.clamp(0.05, 2.0) as f32),
            };
            island.sized = spec.thickness.is_none() && spec.bezel.is_none();
            island.presence.target = 1.0;
            island.parts.retain(|p| !p.leaving);
            let origin = island.parts.first().map(|p| p.body);
            for (j, (rect, radius)) in wanted.iter().enumerate() {
                if j == island.parts.len() {
                    let body = match edge {
                        Some(e) => Body::new(e.hidden(*rect, size)),
                        None => origin.map_or(Body::new(*rect), |o| Body::new(o.at)),
                    };
                    island.parts.push(Part {
                        body,
                        radius: *radius,
                        leaving: false,
                        button: agentwm_gfx::liquid::Button::new(),
                        moving: false,
                    });
                }
                let part = &mut island.parts[j];
                part.radius = *radius;
                if animate {
                    part.body.target = *rect;
                } else {
                    part.body.jump(*rect);
                }
            }
            let home = wanted.first().map(|w| w.0);
            for part in island.parts.iter_mut().skip(wanted.len()) {
                part.leaving = true;
                match (edge, home) {
                    (Some(e), _) => part.body.target = e.hidden(part.body.target, size),
                    (None, Some(home)) => part.body.target = tucked(home, island.blend),
                    (None, None) => {}
                }
            }
            island.set_off();
            if !animate {
                island.parts.truncate(wanted.len());
                island.presence = Presence::new(1.0);
            } else if spec.glow {
                // Lit first; the shapes stay where they are until the light is up.
                island.lit = 0.0;
                island.pending = Some(island.parts.iter().map(|p| p.body.target).collect());
                for part in island.parts.iter_mut() {
                    part.body.target = part.body.at;
                }
            }
        }
        for island in islands.iter_mut().skip(specs.len()) {
            match island.edge {
                // Held by an edge, it goes back into it.
                Some(e) => {
                    for part in island.parts.iter_mut() {
                        part.leaving = true;
                        part.body.target = e.hidden(part.body.target, size);
                    }
                    island.set_off();
                }
                None => island.presence.target = 0.0,
            }
        }
        if !animate {
            islands.truncate(specs.len());
        }
        self.redraw_requested = true;
    }

    /// Moves every island on to now.
    pub fn step_glass(&mut self) {
        let now = self.anim_now();
        let dt = self
            .glass
            .last
            .map_or(0.0, |last| now.saturating_sub(last).as_secs_f32());
        self.glass.last = Some(now);
        let feel = Feel::default();
        let pointer = self.seat.get_pointer().map(|p| p.current_location());
        let corners: HashMap<String, (f64, f64)> = self
            .space
            .outputs()
            .filter_map(|o| Some((o.name(), self.space.output_geometry(o)?.loc)))
            .map(|(n, l)| (n, (l.x as f64, l.y as f64)))
            .collect();
        let held = !self.glass.held.is_empty();
        for (name, islands) in self.glass.screens.iter_mut() {
            let near = pointer
                .zip(corners.get(name))
                .map(|(p, (x, y))| [(p.x - x) as f32, (p.y - y) as f32]);
            for island in islands.iter_mut() {
                let dt = dt / island.slow;
                island.follow_pointer(near, dt);
                for part in island.parts.iter_mut() {
                    let r = part.body.drawn();
                    let pointer = agentwm_gfx::liquid::Pointer {
                        at: near,
                        down: held,
                    };
                    part.moving = !island.card
                        && part
                            .button
                            .step([r.x, r.y, r.w, r.h], part.radius, pointer, dt);
                }
                island.lit += dt;
                island.glow.target = if island.lit < LIT_FOR { 1.0 } else { 0.0 };
                if island.lit >= MOVE_AFTER
                    && let Some(targets) = island.pending.take()
                {
                    for (part, t) in island.parts.iter_mut().zip(targets) {
                        part.body.target = t;
                    }
                    island.set_off();
                }
                let mut bodies: Vec<Body> = island.parts.iter().map(|p| p.body).collect();
                let feel_here = Feel {
                    travel: island.travel,
                    ..feel
                };
                jelly::step(&mut bodies, &feel_here, dt);
                for (part, body) in island.parts.iter_mut().zip(bodies) {
                    part.body = body;
                }
                // Shapes gone back in still swell the outline a little while the blend lasts.
                let blended = island.merge.value > 0.05 && island.edge.is_none();
                if island.pending.is_none() && !blended {
                    island
                        .parts
                        .retain(|p| !(p.leaving && p.body.remaining() < ARRIVED));
                }
                let left = island
                    .parts
                    .iter()
                    .map(|p| p.body.remaining())
                    .fold(0.0, f32::max);
                if island.joined && left < island.span * LET_GO {
                    island.joined = false;
                }
                island.merge.target = if island.joined { 1.0 } else { 0.0 };
                island.merge.step(&feel.merge, dt);
                island.presence.step(&feel.presence, dt);
                island.glow.step(&feel.glow, dt);
            }
            while islands.last().is_some_and(|i| {
                (i.presence.target == 0.0 && i.presence.value <= 0.001)
                    || (i.edge.is_some() && i.parts.is_empty())
            }) {
                islands.pop();
            }
        }
    }

    /// The pointer on `output`, logical from its corner; None when it is elsewhere.
    pub fn pointer_on(&self, output: &str) -> Option<[f32; 2]> {
        let p = self.seat.get_pointer()?.current_location();
        let g = self
            .space
            .outputs()
            .find(|o| o.name() == output)
            .and_then(|o| self.space.output_geometry(o))?;
        let (x, y) = (p.x - g.loc.x as f64, p.y - g.loc.y as f64);
        (x >= 0.0 && y >= 0.0 && x < g.size.w as f64 && y < g.size.h as f64)
            .then_some([x as f32, y as f32])
    }

    /// The islands of `output` as liquid glass: a lens for each of their shapes, white glass
    /// over light things and black over dark, as the kit picks it for its page.
    pub fn glass_lenses(&self, output: &str) -> Lenses {
        let local = self.pointer_on(output);
        let aim = |lens: &agentwm_gfx::liquid::Lens| aim_at(local, lens);
        let mut lenses = Vec::new();
        for island in self.glass.screens.get(output).into_iter().flatten() {
            let presence = island.presence.value.clamp(0.0, 1.0);
            if presence <= 0.01 || island.glass == Glass::IDENTITY {
                continue;
            }
            let surface = if island.glass.tint[3] > 0.0 && island.glass.fixed_tint {
                [0.1; 3]
            } else {
                [0.87, 0.875, 0.886]
            };
            for part in &island.parts {
                let r = part.body.drawn();
                if r.w < 2.0 || r.h < 2.0 {
                    continue;
                }
                let pill = part.radius >= r.w.min(r.h) / 2.0 - 0.5;
                let corner = (!pill).then_some(part.radius);
                let mut lens = if island.card {
                    agentwm_gfx::liquid::Lens::card(r.x, r.y, r.w, r.h, part.radius, surface)
                } else {
                    part.button.lens([r.x, r.y, r.w, r.h], corner, surface)
                };
                if let (Some(t), Some(refraction)) = (island.tint, lens.refraction.as_mut()) {
                    refraction.frost = t;
                }
                let aimed = aim(&lens);
                lenses.push((lens, aimed));
            }
        }
        lenses
    }

    /// A pointer button went down or up: glass under the pointer is pressed while one is held.
    pub fn glass_button(&mut self, button: u32, pressed: bool) {
        if pressed {
            self.glass.held.insert(button);
        } else {
            self.glass.held.remove(&button);
        }
    }

    /// Takes every island away at once, as when glass is turned off.
    pub fn glass_off(&mut self) {
        self.glass.screens.clear();
        self.redraw_requested = true;
    }

    pub fn glass_animating(&self, _now: Duration) -> bool {
        if probe::SETTLING.swap(false, std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        if self.controls_animating() {
            return true;
        }
        self.glass.screens.values().flatten().any(|i| {
            !i.presence.at_rest()
                || i.pending.is_some()
                || i.lit < LIT_FOR
                || !i.merge.at_rest()
                || !i.glow.at_rest()
                || i.glint.is_some_and(|l| {
                    (l[0] - i.glint_to[0]).abs() + (l[1] - i.glint_to[1]).abs() > 0.002
                })
                || i.parts.iter().any(|p| !p.body.at_rest() || p.moving)
        })
    }
}

const MAX_ISLANDS: usize = 8;
/// How far beyond its edge the pointer turns an island's light, in logical pixels, and how
/// long the light takes to follow it, in seconds.
const LIGHT_REACH: f32 = 400.0;
const LIGHT_EASE: f32 = 0.12;
const BACKDROPS: [&str; MAX_SHAPES] = ["backdrop0", "backdrop1", "backdrop2", "backdrop3"];

/// Glass of the compositor's own panels is numbered from here, after the islands.
pub const PANELS: usize = MAX_ISLANDS;
const ALL: usize = MAX_ISLANDS + 8;

/// The id of the glass drawn from copy `slot`.
pub(crate) fn slot_id(slot: usize) -> Id {
    static IDS: std::sync::OnceLock<std::sync::Mutex<HashMap<usize, Id>>> =
        std::sync::OnceLock::new();
    let mut ids = IDS.get_or_init(Default::default).lock().unwrap();
    ids.entry(slot).or_insert_with(Id::new).clone()
}

fn ids() -> &'static [Id; ALL] {
    static IDS: std::sync::OnceLock<[Id; ALL]> = std::sync::OnceLock::new();
    IDS.get_or_init(|| std::array::from_fn(|_| Id::new()))
}

/// The glass program of a GL context, compiled the first time it is asked for; None when it
/// did not compile or the context cannot copy what is on screen.
struct Program(Option<GlesTexProgram>);

fn program(renderer: &mut GlesRenderer) -> Option<GlesTexProgram> {
    if let Some(p) = renderer.egl_context().user_data().get::<Program>() {
        return p.0.clone();
    }
    let blit = renderer
        .with_context(|gl| gl.BlitFramebuffer.is_loaded())
        .unwrap_or(false);
    let compiled = if !blit {
        tracing::warn!("glass is off: this GL context cannot copy what is on screen");
        None
    } else {
        let f1 = |name| UniformName::new(name, UniformType::_1f);
        let f2 = |name| UniformName::new(name, UniformType::_2f);
        let f4 = |name| UniformName::new(name, UniformType::_4f);
        renderer
            .compile_custom_texture_shader(
                [
                    include_str!("effects/shaders/glass_head.frag"),
                    agentwm_gfx::SDF_GLSL,
                    agentwm_gfx::GLASS_GLSL,
                ]
                .concat(),
                &[
                    f2("size"),
                    f1("scale"),
                    f4("shape0"),
                    f4("shape1"),
                    f4("shape2"),
                    f4("shape3"),
                    f4("radii"),
                    f1("count"),
                    f1("blend"),
                    f1("thickness"),
                    f1("bezel"),
                    f1("curve"),
                    f1("lobe"),
                    f1("lobe_width"),
                    f1("sheen"),
                    f1("rim"),
                    f1("dispersion"),
                    f1("frost"),
                    f1("saturation"),
                    f4("glass_tint"),
                    f1("highlight"),
                    f2("light"),
                    f2("down"),
                    f1("shadow"),
                    f1("shadow_radius"),
                    f1("glow"),
                    f1("fixed_tint"),
                    UniformName::new(BACKDROPS[0], UniformType::_4f),
                    UniformName::new(BACKDROPS[1], UniformType::_4f),
                    UniformName::new(BACKDROPS[2], UniformType::_4f),
                    UniformName::new(BACKDROPS[3], UniformType::_4f),
                    UniformName::new("tex_x", UniformType::_3f),
                    UniformName::new("tex_y", UniformType::_3f),
                ],
            )
            .map_err(|e| tracing::warn!("glass is off, its shader did not compile: {e:?}"))
            .ok()
    };
    renderer
        .egl_context()
        .user_data()
        .insert_if_missing(|| Program(compiled.clone()));
    compiled
}

/// What lies under each island, read back as it changes, kept between frames.
#[derive(Default)]
struct Probes(RefCell<HashMap<usize, probe::Shared>>);

fn probe_for(renderer: &mut GlesRenderer, index: usize) -> probe::Shared {
    let data = renderer.egl_context().user_data();
    data.insert_if_missing(Probes::default);
    data.get::<Probes>()
        .map(|p| p.0.borrow_mut().entry(index).or_default().clone())
        .unwrap_or_default()
}

/// Textures that hold the screen under each island, kept between frames.
#[derive(Default)]
struct Copies(RefCell<HashMap<usize, GlesTexture>>);

fn copy_texture(
    renderer: &mut GlesRenderer,
    index: usize,
    size: Size<i32, Physical>,
) -> Option<GlesTexture> {
    let data = renderer.egl_context().user_data();
    data.insert_if_missing(Copies::default);
    let wanted = Size::<i32, Buffer>::from((size.w, size.h));
    if let Some(t) = data
        .get::<Copies>()
        .and_then(|c| c.0.borrow().get(&index).cloned())
        .filter(|t| smithay::backend::renderer::Texture::size(t) == wanted)
    {
        return Some(t);
    }
    let texture: GlesTexture = renderer
        .create_buffer(Fourcc::Abgr8888, wanted)
        .map_err(|e| tracing::warn!("cannot make a texture for glass: {e:?}"))
        .ok()?;
    if let Some(c) = renderer.egl_context().user_data().get::<Copies>() {
        c.0.borrow_mut().insert(index, texture.clone());
    }
    Some(texture)
}

#[derive(Debug, Clone)]
pub struct GlassElement {
    id: Id,
    commit: CommitCounter,
    area: Rectangle<i32, Physical>,
    texture: GlesTexture,
    program: GlesTexProgram,
    uniforms: Vec<Uniform<'static>>,
    /// Reads what is under the island for its adaptive tint, with the shapes to read it for.
    probe: Option<(probe::Shared, [f32; 2], Vec<probe::Outline>)>,
    blur: u32,
}

impl GlassElement {
    /// The islands of a screen of `screen` physical size, top one first.
    /// `first` numbers them, so glass of different kinds keeps its own copies.
    pub fn of<R: AsGles>(
        renderer: &mut R,
        views: &[View],
        scale: f64,
        screen: Size<i32, Physical>,
        first: usize,
        turned: bool,
    ) -> Vec<GlassElement> {
        static FRAME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let Some(program) = program(renderer.gles()) else {
            return Vec::new();
        };
        // What is under the glass may change without the glass itself changing: draw it anew
        // with every frame.
        let commit = CommitCounter::from(FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let whole = Rectangle::from_size(screen);
        let mut out = Vec::new();
        for (i, view) in views.iter().enumerate().take(if first == 0 {
            MAX_ISLANDS
        } else {
            ALL.saturating_sub(first)
        }) {
            let i = first + i;
            let Some(bounds) = view.group.bounds() else {
                continue;
            };
            let bounds = if view.glass.shadow > 0.0 {
                bounds.grown(view.glass.shadow_radius * 2.0)
            } else {
                bounds
            };
            let logical = Rectangle::<f64, Logical>::new(
                Point::from((bounds.x as f64, bounds.y as f64)),
                Size::from((bounds.w as f64, bounds.h as f64)),
            );
            let Some(area) = logical.to_physical_precise_round(scale).intersection(whole) else {
                continue;
            };
            // The copy keeps the screen's own orientation; the shader turns it back.
            let held = if turned {
                Size::from((area.size.h, area.size.w))
            } else {
                area.size
            };
            let Some(texture) = copy_texture(renderer.gles(), i, held) else {
                continue;
            };
            let origin = area.loc.to_f64().to_logical(scale);
            let size = area.size.to_f64().to_logical(scale);
            let mut shapes = [[0.0f32; 4]; MAX_SHAPES];
            let mut radii = [0.0f32; 4];
            for (j, s) in view.group.shapes.iter().take(MAX_SHAPES).enumerate() {
                shapes[j] = [
                    s.rect.x - origin.x as f32,
                    s.rect.y - origin.y as f32,
                    s.rect.w,
                    s.rect.h,
                ];
                radii[j] = s.radius;
            }
            let g = view.glass;
            let outlines: Vec<probe::Outline> = (0..view.group.shapes.len().min(MAX_SHAPES))
                .map(|j| (shapes[j], radii[j]))
                .collect();
            let own = {
                let a = g.light_angle.to_radians();
                [a.cos(), a.sin()]
            };
            let down = view.glint.unwrap_or([0.0, 1.0]);
            // The light turns with the bright edge, as far as it turned from straight down.
            let (c, s) = (down[1], -down[0]);
            let light = [own[0] * c - own[1] * s, own[0] * s + own[1] * c];
            let adaptive = g.tint[3] > 0.0 && !g.fixed_tint && view.blur == 0;
            let probe = adaptive.then(|| probe_for(renderer.gles(), i));
            let behind = probe
                .as_ref()
                .and_then(|p| p.borrow_mut().update(renderer.gles()));
            // Adaptive glass tints for the page the theme makes it for: what is behind only
            // nudges it, so it never turns light or dark by itself.
            let backdrop = |j: usize| {
                if !adaptive {
                    return [0.0; 4];
                }
                let c = agentwm_gfx::theme::surface(appearance(), behind.map(|c| c[j]));
                [c[0], c[1], c[2], 1.0]
            };
            let mut uniforms = vec![
                Uniform::new("size", [size.w as f32, size.h as f32]),
                Uniform::new("scale", scale as f32),
                Uniform::new("shape0", shapes[0]),
                Uniform::new("shape1", shapes[1]),
                Uniform::new("shape2", shapes[2]),
                Uniform::new("shape3", shapes[3]),
                Uniform::new("radii", radii),
                Uniform::new("count", view.group.shapes.len().min(MAX_SHAPES) as f32),
                Uniform::new("blend", view.group.blend),
                Uniform::new("thickness", g.thickness),
                Uniform::new("bezel", g.bezel),
                Uniform::new("curve", g.curve),
                Uniform::new("lobe", g.lobe),
                Uniform::new("lobe_width", g.lobe_width),
                Uniform::new("sheen", g.sheen),
                Uniform::new("rim", g.rim),
                Uniform::new("dispersion", g.dispersion),
                Uniform::new("frost", g.frost),
                Uniform::new("saturation", g.saturation),
                Uniform::new("glass_tint", g.tint),
                Uniform::new("highlight", g.highlight),
                Uniform::new("light", light),
                Uniform::new("down", down),
                Uniform::new("shadow", g.shadow),
                Uniform::new("shadow_radius", g.shadow_radius),
                Uniform::new("glow", view.glow),
                // 0 tints for what is behind, 1 as Siri's orb, 2 (materials) just as given.
                Uniform::new(
                    "fixed_tint",
                    if view.blur > 0 {
                        2.0f32
                    } else if g.fixed_tint {
                        1.0
                    } else {
                        0.0
                    },
                ),
            ];
            for (j, name) in BACKDROPS.iter().enumerate() {
                uniforms.push(Uniform::new(*name, backdrop(j)));
            }
            out.push(GlassElement {
                id: ids()[i].clone(),
                commit,
                area,
                texture,
                program: program.clone(),
                uniforms,
                probe: probe.map(|p| (p, [size.w as f32, size.h as f32], outlines)),
                blur: view.blur,
            });
        }
        out
    }
}

impl Element for GlassElement {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size(smithay::backend::renderer::Texture::size(&self.texture).to_f64())
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.area
    }
    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }
    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: AsGles> RenderElement<R> for GlassElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        let frame = R::gles_frame(frame);
        let turn = frame.transformation();
        let screen = frame.output_size();
        let held = smithay::backend::renderer::Texture::size(&self.texture);
        let fb = turn.transform_rect_in(dst, &screen);
        if (fb.size.w, fb.size.h) != (held.w, held.h) {
            return Ok(());
        }
        // Where a point of the area, 0 to 1 across it, lies in the copy, also 0 to 1.
        let at = |qx: f64, qy: f64| {
            let p = turn.transform_point_in(
                Point::<f64, Physical>::from((
                    dst.loc.x as f64 + qx * dst.size.w as f64,
                    dst.loc.y as f64 + qy * dst.size.h as f64,
                )),
                &screen.to_f64(),
            );
            [
                ((p.x - fb.loc.x as f64) / fb.size.w as f64) as f32,
                ((p.y - fb.loc.y as f64) / fb.size.h as f64) as f32,
            ]
        };
        let (o, ux, uy) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0));
        let tex_x = [ux[0] - o[0], uy[0] - o[0], o[0]];
        let tex_y = [ux[1] - o[1], uy[1] - o[1], o[1]];
        let tex = self.texture.tex_id();
        let (x, y, w, h) = (fb.loc.x, fb.loc.y, fb.size.w, fb.size.h);
        frame
            .with_context(|gl| unsafe {
                // smithay draws with y flipped: row 0 of the target is the top of the screen.
                let (mut read, mut draw) = (0, 0);
                gl.GetIntegerv(ffi::READ_FRAMEBUFFER_BINDING, &mut read);
                gl.GetIntegerv(ffi::DRAW_FRAMEBUFFER_BINDING, &mut draw);
                let scissor = gl.IsEnabled(ffi::SCISSOR_TEST) == ffi::TRUE;
                gl.Disable(ffi::SCISSOR_TEST);
                let mut fbo = 0;
                gl.GenFramebuffers(1, &mut fbo);
                gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, draw as u32);
                gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, fbo);
                gl.FramebufferTexture2D(
                    ffi::DRAW_FRAMEBUFFER,
                    ffi::COLOR_ATTACHMENT0,
                    ffi::TEXTURE_2D,
                    tex,
                    0,
                );
                gl.BlitFramebuffer(
                    x,
                    y,
                    x + w,
                    y + h,
                    0,
                    0,
                    w,
                    h,
                    ffi::COLOR_BUFFER_BIT,
                    ffi::NEAREST,
                );
                if self.blur > 0 {
                    soften(gl, tex, w, h, self.blur);
                }
                gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, read as u32);
                gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, draw as u32);
                gl.DeleteFramebuffers(1, &fbo);
                if let Some((probe, size, outlines)) = &self.probe {
                    // The probe reads the copy as it lies, so the shapes are turned with it.
                    let held_size = [
                        tex_x[0].abs() * size[0] + tex_x[1].abs() * size[1],
                        tex_y[0].abs() * size[0] + tex_y[1].abs() * size[1],
                    ];
                    let map = |px: f32, py: f32| {
                        let (qx, qy) = (px / size[0], py / size[1]);
                        [
                            (tex_x[0] * qx + tex_x[1] * qy + tex_x[2]) * held_size[0],
                            (tex_y[0] * qx + tex_y[1] * qy + tex_y[2]) * held_size[1],
                        ]
                    };
                    let turned: Vec<probe::Outline> = outlines
                        .iter()
                        .map(|([rx, ry, rw, rh], r)| {
                            let (a, b) = (map(*rx, *ry), map(rx + rw, ry + rh));
                            let corner = [a[0].min(b[0]), a[1].min(b[1])];
                            let span = [(a[0] - b[0]).abs(), (a[1] - b[1]).abs()];
                            ([corner[0], corner[1], span[0], span[1]], *r)
                        })
                        .collect();
                    probe.borrow_mut().read(gl, tex, w, h, held_size, &turned);
                }
                if scissor {
                    gl.Enable(ffi::SCISSOR_TEST);
                }
            })
            .map_err(R::from_gles)?;
        let mut uniforms = self.uniforms.clone();
        uniforms.push(Uniform::new("tex_x", tex_x));
        uniforms.push(Uniform::new("tex_y", tex_y));
        frame
            .render_texture_from_to(
                &self.texture,
                src,
                dst,
                damage,
                &[],
                Transform::Normal,
                1.0,
                Some(&self.program),
                &uniforms,
            )
            .map_err(R::from_gles)
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

/// Blurs the texture `tex` (`w` by `h`) widely and cheaply: halved `times` in size, each
/// halving averaging four pixels, then stretched back. The glass's own frost smooths the rest.
///
/// # Safety
/// Needs the renderer's GL context current, as inside `with_context`.
unsafe fn soften(gl: &ffi::Gles2, tex: u32, w: i32, h: i32, times: u32) {
    unsafe {
        let (mut read, mut draw) = (0, 0);
        gl.GetIntegerv(ffi::READ_FRAMEBUFFER_BINDING, &mut read);
        gl.GetIntegerv(ffi::DRAW_FRAMEBUFFER_BINDING, &mut draw);
        let mut fbos = [0u32; 2];
        gl.GenFramebuffers(2, fbos.as_mut_ptr());
        let mut steps: Vec<(u32, i32, i32)> = vec![(tex, w, h)];
        for _ in 0..times {
            let &(_, pw, ph) = steps.last().expect("starts with the copy");
            let (sw, sh) = ((pw / 2).max(1), (ph / 2).max(1));
            let mut small = 0;
            gl.GenTextures(1, &mut small);
            gl.BindTexture(ffi::TEXTURE_2D, small);
            gl.TexImage2D(
                ffi::TEXTURE_2D,
                0,
                ffi::RGBA8 as i32,
                sw,
                sh,
                0,
                ffi::RGBA,
                ffi::UNSIGNED_BYTE,
                std::ptr::null(),
            );
            steps.push((small, sw, sh));
        }
        gl.BindTexture(ffi::TEXTURE_2D, 0);
        let blit = |from: (u32, i32, i32), to: (u32, i32, i32)| {
            gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, fbos[0]);
            gl.FramebufferTexture2D(
                ffi::READ_FRAMEBUFFER,
                ffi::COLOR_ATTACHMENT0,
                ffi::TEXTURE_2D,
                from.0,
                0,
            );
            gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, fbos[1]);
            gl.FramebufferTexture2D(
                ffi::DRAW_FRAMEBUFFER,
                ffi::COLOR_ATTACHMENT0,
                ffi::TEXTURE_2D,
                to.0,
                0,
            );
            gl.BlitFramebuffer(
                0,
                0,
                from.1,
                from.2,
                0,
                0,
                to.1,
                to.2,
                ffi::COLOR_BUFFER_BIT,
                ffi::LINEAR,
            );
        };
        for pair in steps.windows(2) {
            blit(pair[0], pair[1]);
        }
        if let Some(&last) = steps.last() {
            blit(last, steps[0]);
        }
        gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, read as u32);
        gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, draw as u32);
        gl.DeleteFramebuffers(2, fbos.as_ptr());
        let smalls: Vec<u32> = steps[1..].iter().map(|s| s.0).collect();
        gl.DeleteTextures(smalls.len() as i32, smalls.as_ptr());
    }
}

impl Island {
    /// Turns its bright edge toward the pointer at `near` (logical, from the screen's corner)
    /// the closer it comes, and eases it there.
    fn follow_pointer(&mut self, near: Option<[f32; 2]>, dt: f32) {
        let own = [0.0, 1.0];
        let mut to = own;
        if let (Some([px, py]), Some(r)) = (
            near,
            self.parts
                .iter()
                .map(|p| p.body.drawn())
                .reduce(agentwm_gfx::Rect::union),
        ) {
            let (dx, dy) = (px - (r.x + r.w / 2.0), py - (r.y + r.h / 2.0));
            let d = dx.hypot(dy);
            let reach = LIGHT_REACH + r.w.max(r.h) / 2.0;
            if d > 1.0 && d < reach {
                let pull = 1.5 * (1.0 - d / reach);
                to = [own[0] + pull * dx / d, own[1] + pull * dy / d];
            }
        }
        let len = to[0].hypot(to[1]).max(1e-3);
        self.glint_to = [to[0] / len, to[1] / len];
        let now = self.glint.unwrap_or(self.glint_to);
        let k = 1.0 - (-dt / LIGHT_EASE).exp();
        let mixed = [
            now[0] + (self.glint_to[0] - now[0]) * k,
            now[1] + (self.glint_to[1] - now[1]) * k,
        ];
        let len = mixed[0].hypot(mixed[1]).max(1e-3);
        self.glint = Some([mixed[0] / len, mixed[1] / len]);
    }

    /// Its shapes set off: they reach for each other until most of the way is done.
    fn set_off(&mut self) {
        self.span = self
            .parts
            .iter()
            .map(|p| p.body.remaining())
            .fold(0.0, f32::max);
        self.joined = self.span > ARRIVED;
    }
}

/// Glass under one of the compositor's own panels: `shapes` are logical from the screen's
/// corner with their radii. A lens is the glass of something picked, as a control under a
/// finger.
pub fn panel(shapes: &[([f32; 4], f32)], lens: bool) -> Option<View> {
    let shapes: Vec<Shape> = shapes
        .iter()
        .take(MAX_SHAPES)
        .map(|([x, y, w, h], r)| Shape::new(agentwm_gfx::Rect::new(*x, *y, *w, *h), *r))
        .collect();
    let size = shapes
        .iter()
        .map(|s| s.rect.w.min(s.rect.h))
        .fold(f32::INFINITY, f32::min);
    let glass = if lens {
        Glass::lens()
    } else {
        Glass::default()
    };
    Some(View {
        glass: glass.sized(if size.is_finite() { size } else { 40.0 }),
        group: Group { shapes, blend: 0.0 },
        glow: 0.0,
        glint: None,
        blur: 0,
    })
}

/// The logical size of the screen called `output`.
fn screen_size(state: &State, output: &str) -> (f32, f32) {
    state
        .space
        .outputs()
        .find(|o| o.name() == output)
        .and_then(|o| state.space.output_geometry(o))
        .map_or((1920.0, 1080.0), |g| (g.size.w as f32, g.size.h as f32))
}

/// Where a shape going back into `home` ends up: inside it, `blend` in from its rim where it can,
/// so it no longer swells `home`'s outline by the time it is dropped.
fn tucked([x, y, w, h]: [f32; 4], blend: f32) -> [f32; 4] {
    let ix = blend.min((w - 2.0) / 2.0).max(0.0);
    let iy = blend.min((h - 2.0) / 2.0).max(0.0);
    [x + ix, y + iy, w - 2.0 * ix, h - 2.0 * iy]
}

/// Where a lens's rim light leans and how much: toward the pointer while it is on the screen,
/// as the kit's does toward a pointer on its page, turning in half-degree steps.
fn aim_at(pointer: Option<[f32; 2]>, lens: &agentwm_gfx::liquid::Lens) -> [f32; 2] {
    let rest = [-std::f32::consts::FRAC_PI_2, 0.0];
    let Some([px, py]) = pointer else {
        return rest;
    };
    let (dx, dy) = (px - (lens.left + lens.cx), py - (lens.top + lens.cy));
    if dx.hypot(dy) <= 0.5 {
        return rest;
    }
    let a = (dy.atan2(dx) * (360.0 / std::f32::consts::PI)).round();
    [a * std::f32::consts::PI / 360.0, 1.0]
}

/// The page a program is turning on `output` (agentwm-glass-v1 `set_sweep`), drawn over all of it.
pub fn sweep_on<R: AsGles>(
    renderer: &mut R,
    output: &smithay::output::Output,
    scale: f64,
    screen: Size<i32, Physical>,
) -> Option<SweepElement> {
    let map = smithay::desktop::layer_map_for_output(output);
    let frame = map
        .layers()
        .find_map(|layer| surface::sweep_of(layer.wl_surface()))?;
    drop(map);
    SweepElement::of(renderer, frame, scale, screen)
}

/// The glass and controls a program put on `surface` (agentwm-glass-v1), with the surface's
/// corner at `at` (logical, from the screen's corner): `(over_lenses, under_lenses, controls)`.
pub fn surface_elements<R: AsGles>(
    renderer: &mut R,
    surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    at: [f32; 2],
    pointer: Option<[f32; 2]>,
    scale: f64,
    screen: Size<i32, Physical>,
    turned: bool,
) -> (Vec<LiquidElement>, Vec<LiquidElement>, Vec<ControlElement>) {
    let control_views = surface::control_views_of(surface, at, pointer, scale as f32);
    let controls = if control_views.is_empty() {
        Vec::new()
    } else {
        ControlElement::of(renderer, &control_views, scale, screen)
    };
    let Some((lenses, first)) = surface::lenses_of(surface) else {
        return (Vec::new(), Vec::new(), controls);
    };
    let logical = screen.to_f64().to_logical(scale);
    let frames: Vec<_> = lenses
        .into_iter()
        .map(|mut lens| {
            lens.left += at[0];
            lens.top += at[1];
            let [aim, mix] = aim_at(pointer, &lens);
            let mut frame =
                agentwm_gfx::liquid::Frame::new(scale as f32, [logical.w as f32, logical.h as f32]);
            frame.aim = aim;
            frame.aim_mix = mix;
            (lens, frame)
        })
        .collect();
    let out = LiquidElement::of(renderer, &frames, scale, screen, first, turned);
    let lights: Vec<(usize, f32)> = out.iter().filter_map(LiquidElement::light).collect();
    surface::tell_lights(surface, &lights);
    let (over, under) = out.into_iter().partition(LiquidElement::over);
    (over, under, controls)
}

#[cfg(test)]
mod tests {
    use super::tucked;
    use agentwm_gfx::{Group, Rect, Shape};

    #[test]
    fn shapes_gone_back_in_leave_the_outline_as_it_is_so_dropping_them_does_not_jump() {
        let home = [810.0, 470.0, 300.0, 140.0];
        let blend = 90.0;
        let alone = Group {
            shapes: vec![Shape::new(
                Rect::new(home[0], home[1], home[2], home[3]),
                70.0,
            )],
            blend,
        };
        let [x, y, w, h] = tucked(home, blend);
        let mut with_two = alone.clone();
        for _ in 0..2 {
            with_two
                .shapes
                .push(Shape::new(Rect::new(x, y, w, h), 66.0));
        }
        for (px, py) in [
            (810.0, 540.0),
            (960.0, 470.0),
            (1110.0, 540.0),
            (960.0, 610.0),
        ] {
            let swell = alone.distance(px, py) - with_two.distance(px, py);
            // The button is too low for them to go `blend` deep; the rest goes with the blend.
            assert!(swell < 3.0, "swells the outline by {swell} at ({px}, {py})");
        }
    }
}
