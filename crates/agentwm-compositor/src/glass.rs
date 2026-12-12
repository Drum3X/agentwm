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

fn glass_of(spec: &Spec) -> Glass {
    if spec.clear {
        return Glass::CLEAR;
    }
    let mut glass = Glass::default();
    if let Some(t) = spec.thickness {
        glass.thickness = t as f32;
    }
    if let Some(f) = spec.frost {
        glass.frost = f as f32;
    }
    if let Some(h) = spec.highlight {
        glass.highlight = h as f32;
        if h == 0.0 {
            glass.shadow = 0.0;
            glass.saturation = 1.0;
            glass.dispersion = 0.0;
        }
    }
    glass
}

/// A body of glass: its shapes as soft bodies on their way, appearing or going.
struct Island {
    bodies: Vec<Body>,
    radii: Vec<f32>,
    blend: f32,
    glass: Glass,
    presence: Presence,
    /// Its time runs this many times slower, for watching it.
    slow: f32,
}

/// The islands of every screen, by screen name, and when they last moved on.
#[derive(Default)]
pub struct Islands {
    screens: HashMap<String, Vec<Island>>,
    last: Option<Duration>,
}

/// A body of glass as it is drawn now: logical, from the screen's corner.
#[derive(Debug, Clone)]
pub struct View {
    pub group: Group,
    pub glass: Glass,
}

impl State {
    /// Puts `specs` on `output`, moving shapes that were there already to their new places.
    /// Islands no longer asked for go by their glass thinning away.
    pub fn set_glass(&mut self, output: String, specs: Vec<Spec>, slow: f64) {
        // After a quiet while, time starts from now rather than jumping ahead.
        if !self.glass_animating(Duration::ZERO) {
            self.glass.last = None;
        }
        let animate = self.config.animations.enabled;
        let islands = self.glass.screens.entry(output).or_default();
        for (i, spec) in specs.iter().enumerate() {
            let rects: Vec<[f32; 4]> = spec
                .shapes
                .iter()
                .take(MAX_SHAPES)
                .map(|s| [s[0] as f32, s[1] as f32, s[2] as f32, s[3] as f32])
                .collect();
            if i == islands.len() {
                islands.push(Island {
                    bodies: rects.iter().map(|r| Body::new(*r)).collect(),
                    radii: Vec::new(),
                    blend: 0.0,
                    glass: Glass::default(),
                    presence: Presence::new(if animate { 0.0 } else { 1.0 }),
                    slow: 1.0,
                });
            }
            let island = &mut islands[i];
            island.blend = spec.blend as f32;
            island.glass = glass_of(spec);
            island.slow = slow.clamp(0.1, 20.0) as f32;
            island.radii = spec
                .shapes
                .iter()
                .take(MAX_SHAPES)
                .map(|s| s[4] as f32)
                .collect();
            island.presence.target = 1.0;
            island.bodies.truncate(rects.len());
            for (j, rect) in rects.iter().enumerate() {
                if j == island.bodies.len() {
                    island.bodies.push(Body::new(*rect));
                }
                if animate {
                    island.bodies[j].target = *rect;
                } else {
                    island.bodies[j].jump(*rect);
                }
            }
            if !animate {
                island.presence = Presence::new(1.0);
            }
        }
        for island in islands.iter_mut().skip(specs.len()) {
            island.presence.target = 0.0;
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
        for islands in self.glass.screens.values_mut() {
            for island in islands.iter_mut() {
                let dt = dt / island.slow;
                jelly::step(&mut island.bodies, &feel, dt);
                island.presence.step(&feel.presence, dt);
            }
            while islands
                .last()
                .is_some_and(|i| i.presence.target == 0.0 && i.presence.value <= 0.001)
            {
                islands.pop();
            }
        }
    }

    /// The islands of `output` as they are now.
    pub fn glass_views(&self, output: &str) -> Vec<View> {
        self.glass
            .screens
            .get(output)
            .into_iter()
            .flatten()
            .map(|island| {
                let remaining = island
                    .bodies
                    .iter()
                    .map(Body::remaining)
                    .fold(0.0, f32::max);
                let shapes: Vec<Shape> = island
                    .bodies
                    .iter()
                    .zip(&island.radii)
                    .map(|(b, r)| Shape::new(b.drawn(), *r))
                    .collect();
                let size = shapes.first().map_or(0.0, |s| s.rect.w.min(s.rect.h));
                View {
                    group: Group {
                        shapes,
                        blend: agentwm_gfx::sdf::settling_blend(island.blend, remaining, SETTLE),
                    },
                    glass: island.glass.sized(size).at(island.presence.value.max(0.0)),
                }
            })
            .collect()
    }

    pub fn glass_animating(&self, _now: Duration) -> bool {
        self.glass
            .screens
            .values()
            .flatten()
            .any(|i| !i.presence.at_rest() || i.bodies.iter().any(|b| !b.at_rest()))
    }
}

const MAX_ISLANDS: usize = 8;
/// Over the last this many pixels of their way, shapes let go of each other.
const SETTLE: f32 = 48.0;

fn ids() -> &'static [Id; MAX_ISLANDS] {
    static IDS: std::sync::OnceLock<[Id; MAX_ISLANDS]> = std::sync::OnceLock::new();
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
                    f1("ior"),
                    f1("dispersion"),
                    f1("frost"),
                    f1("saturation"),
                    f4("glass_tint"),
                    f1("highlight"),
                    f2("light"),
                    f1("shadow"),
                    f1("shadow_radius"),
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
}

impl GlassElement {
    /// The islands of a screen of `screen` physical size, top one first.
    pub fn of<R: AsGles>(
        renderer: &mut R,
        views: &[View],
        scale: f64,
        screen: Size<i32, Physical>,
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
        for (i, view) in views.iter().enumerate().take(MAX_ISLANDS) {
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
            let Some(texture) = copy_texture(renderer.gles(), i, area.size) else {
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
            let uniforms = vec![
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
                Uniform::new("ior", g.ior),
                Uniform::new("dispersion", g.dispersion),
                Uniform::new("frost", g.frost),
                Uniform::new("saturation", g.saturation),
                Uniform::new("glass_tint", g.tint),
                Uniform::new("highlight", g.highlight),
                Uniform::new("light", {
                    let a = g.light_angle.to_radians();
                    [a.cos(), a.sin()]
                }),
                Uniform::new("shadow", g.shadow),
                Uniform::new("shadow_radius", g.shadow_radius),
            ];
            out.push(GlassElement {
                id: ids()[i].clone(),
                commit,
                area,
                texture,
                program: program.clone(),
                uniforms,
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
        Rectangle::from_size((self.area.size.w as f64, self.area.size.h as f64).into())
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
        // Rotated screens are not handled yet: the copy would come out turned.
        if frame.transformation() != Transform::Normal {
            return Ok(());
        }
        let tex = self.texture.tex_id();
        let (x, y, w, h) = (dst.loc.x, dst.loc.y, dst.size.w, dst.size.h);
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
                gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, read as u32);
                gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, draw as u32);
                gl.DeleteFramebuffers(1, &fbo);
                if scissor {
                    gl.Enable(ffi::SCISSOR_TEST);
                }
            })
            .map_err(R::from_gles)?;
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
                &self.uniforms,
            )
            .map_err(R::from_gles)
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        None
    }
}
